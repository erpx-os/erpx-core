#[path = "../../support/rust-account-revocation.rs"]
mod support;
use erpx_identity_access_server::public::{account_revocation::*, *};
use std::{collections::BTreeMap, sync::Arc};

#[tokio::test]
async fn selecting_the_current_saved_account_preserves_revision_and_both_holding_contexts() {
    with_system(|system| async move {
        let a = login(&system, "a@example.test", None).await;
        let live = children(&system, &a, "fixture-a").await;
        let state = system.scenario.auth.devices(&a).await.unwrap();
        let current = state
            .accounts
            .iter()
            .find(|account| account.current)
            .unwrap();
        let result = system
            .scenario
            .auth
            .select(&a, current.handle.clone(), state.revision)
            .await
            .unwrap();
        assert_eq!(result.devices.revision, state.revision);
        for (pool, child) in system.holdings.iter().zip(&live) {
            assert!(!fenced(pool, child, "fixture-a").await);
            let exists: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM active_work_contexts WHERE session_id=$1)",
            )
            .bind(&child.result.session_id)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert!(exists);
        }
    })
    .await;
}
use support::*;

#[tokio::test]
async fn actual_sso_switch_retires_both_holdings_before_ack_and_preserves_an_independent_device() {
    with_system(|system| async move {
        let a = login(&system, "a@example.test", None).await;
        let retired = children(&system, &a, "fixture-a").await;
        let sibling = login(&system, "a@example.test", None).await;
        let alive = children(&system, &sibling, "fixture-a").await;
        let switched = login(&system, "b@example.test", Some(a)).await;
        assert_fenced(&system, &retired, "fixture-a").await;
        assert_eq!(
            system
                .scenario
                .auth
                .devices(&switched)
                .await
                .unwrap()
                .revision,
            2
        );
        for (pool, child) in system.holdings.iter().zip(&alive) {
            assert!(!fenced(pool, child, "fixture-a").await);
            let count: i64 =
                sqlx::query_scalar("SELECT count(*) FROM active_work_contexts WHERE session_id=$1")
                    .bind(&child.result.session_id)
                    .fetch_one(pool.raw())
                    .await
                    .unwrap();
            assert_eq!(count, 1);
        }
    })
    .await;
}

#[tokio::test]
async fn inactive_saved_account_removal_does_not_retire_new_current_children() {
    with_system(|system| async move {
        let a = login(&system, "a@example.test", None).await;
        let a_handle = system.scenario.auth.devices(&a).await.unwrap().accounts[0]
            .handle
            .clone();
        let mut b = login(&system, "b@example.test", Some(a)).await;
        let b_handle = system
            .scenario
            .auth
            .devices(&b)
            .await
            .unwrap()
            .accounts
            .iter()
            .find(|a| a.current)
            .unwrap()
            .handle
            .clone();
        let old = children(&system, &b, "fixture-b").await;
        let selected = system.scenario.auth.select(&b, a_handle, 2).await.unwrap();
        b.active = Some(selected.session_secret);
        let current = children(&system, &b, "fixture-a").await;
        let result = system.scenario.auth.remove(&b, b_handle, 3).await.unwrap();
        assert_eq!(result.revision, 4);
        assert_eq!(result.accounts.len(), 1);
        assert_fenced(&system, &old, "fixture-b").await;
        for (pool, child) in system.holdings.iter().zip(&current) {
            assert!(!fenced(pool, child, "fixture-a").await);
        }
    })
    .await;
}

#[tokio::test]
async fn second_holding_failure_keeps_first_fence_without_ack_then_retries_idempotently() {
    with_system(|system| async move {
        let a = login(&system, "a@example.test", None).await;
        let retired = children(&system, &a, "fixture-a").await;
        sqlx::query("ALTER TABLE active_work_contexts RENAME TO fixture_unavailable_contexts")
            .execute(system.holdings[1].raw())
            .await
            .unwrap();
        let result = system
            .scenario
            .auth
            .sign_in("b@example.test", fixture::PASSWORD.into(), &a, Some(1))
            .await;
        fixture::account::assert_error(result, "DEVICE_ACCOUNT_REENTRY_REQUIRED");
        assert!(fenced(&system.holdings[0], &retired[0], "fixture-a").await);
        assert_eq!(system.scenario.auth.devices(&a).await.unwrap().revision, 1);
        let live: i64 = sqlx::query_scalar("SELECT count(*) FROM session WHERE id=ANY($1::text[])")
            .bind(
                retired
                    .iter()
                    .map(|c| c.result.session_id.clone())
                    .collect::<Vec<_>>(),
            )
            .fetch_one(system.control.raw())
            .await
            .unwrap();
        assert_eq!(live, 2);
        sqlx::query("ALTER TABLE fixture_unavailable_contexts RENAME TO active_work_contexts")
            .execute(system.holdings[1].raw())
            .await
            .unwrap();
        let b = login(&system, "b@example.test", Some(a)).await;
        assert_eq!(system.scenario.auth.devices(&b).await.unwrap().revision, 2);
        assert_fenced(&system, &retired, "fixture-a").await;
    })
    .await;
}

#[tokio::test]
async fn deferred_control_serialization_failure_never_replays_a_committed_holding_callback() {
    with_system(|system|async move{
 let a=login(&system,"a@example.test",None).await;let retired=children(&system,&a,"fixture-a").await;
 sqlx::raw_sql("CREATE SEQUENCE fixture_control_attempts; CREATE FUNCTION fixture_control_failure() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM nextval('fixture_control_attempts'); RAISE EXCEPTION 'Synthetic late Control serialization' USING ERRCODE='40001'; END $$; CREATE CONSTRAINT TRIGGER fixture_control_failure AFTER UPDATE ON account_device_browsers DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN(NEW.revision=2) EXECUTE FUNCTION fixture_control_failure()").execute(system.control.raw()).await.unwrap();
 fixture::account::assert_error(system.scenario.auth.sign_in("b@example.test",fixture::PASSWORD.into(),&a,Some(1)).await,"ACCOUNT_PERSISTENCE_UNAVAILABLE");
 let attempts:i64=sqlx::query_scalar("SELECT last_value FROM fixture_control_attempts").fetch_one(system.control.raw()).await.unwrap();assert_eq!(attempts,1);assert_eq!(system.scenario.auth.devices(&a).await.unwrap().revision,1);assert_fenced(&system,&retired,"fixture-a").await;
}).await;
}

struct AdvanceAfterInvalidation {
    inner: Arc<dyn AccountWorkContextInvalidation>,
    clock: Arc<fixture::MutableClock>,
    millis: i64,
}
impl AccountWorkContextInvalidation for AdvanceAfterInvalidation {
    fn invalidate<'a>(
        &'a self,
        targets: &'a [AccountRevocationTarget],
        children: &'a [RetiredAccountChild],
    ) -> AccountFuture<'a, ()> {
        Box::pin(async move {
            self.inner.invalidate(targets, children).await?;
            self.clock.advance(self.millis);
            Ok(())
        })
    }
}
fn auth_with(
    system: &System,
    invalidation: Arc<dyn AccountWorkContextInvalidation>,
) -> AccountAuthentication {
    AccountAuthentication::new(
        fixture::account::policy(),
        Arc::new(
            PostgresAccountRepository::from_control_database(
                system.control.clone(),
                "development".into(),
                true,
                invalidation,
                system.scenario.clock.clone(),
                fixture::account::holding_registry(),
            )
            .unwrap(),
        ),
        Arc::new(Argon2Passwords::new(2).unwrap()),
        Arc::new(SystemAuthenticationSecrets),
        system.scenario.clock.clone(),
    )
    .unwrap()
}
#[tokio::test]
async fn reservation_expiring_after_real_holding_commits_cannot_ack_a_selection() {
    with_system(|system| async move {
        let a = login(&system, "a@example.test", None).await;
        let retired = children(&system, &a, "fixture-a").await;
        let auth = auth_with(
            &system,
            Arc::new(AdvanceAfterInvalidation {
                inner: invalidator(&system.holdings, system.scenario.clock.clone()),
                clock: system.scenario.clock.clone(),
                millis: 120_001,
            }),
        );
        fixture::account::assert_error(
            auth.sign_in("b@example.test", fixture::PASSWORD.into(), &a, Some(1))
                .await,
            "DEVICE_ACCOUNTS_CHANGED",
        );
        assert_eq!(system.scenario.auth.devices(&a).await.unwrap().revision, 1);
        assert_fenced(&system, &retired, "fixture-a").await;
        // The unchanged Account can recover using an ordinary fresh SSO transaction.
        let fresh = child(&system, &a, ACME).await;
        assert_ne!(fresh.result.session_id, retired[0].result.session_id);
    })
    .await;
}

async fn credential_revocation(system: System, reset: bool) {
    let a = login(&system, "a@example.test", None).await;
    let retired = children(&system, &a, "fixture-a").await;
    let sibling = login(&system, "a@example.test", None).await;
    let sibling_children = children(&system, &sibling, "fixture-a").await;
    let other = login(&system, "b@example.test", None).await;
    let untouched = children(&system, &other, "fixture-b").await;
    if reset {
        system
            .scenario
            .credentials
            .request(CredentialProofKind::PasswordReset, "a@example.test", None)
            .await
            .unwrap();
        let mail = fixture::mail(
            &system.control,
            &system.scenario,
            CredentialProofKind::PasswordReset,
            "a@example.test",
        )
        .await;
        system
            .scenario
            .credentials
            .reset_password(mail.token.expose().into(), fixture::NEW_PASSWORD.into())
            .await
            .unwrap();
    } else {
        system
            .scenario
            .credentials
            .change_password(&a, fixture::PASSWORD.into(), fixture::NEW_PASSWORD.into())
            .await
            .unwrap();
    }
    assert_fenced(&system, &retired, "fixture-a").await;
    assert_fenced(&system, &sibling_children, "fixture-a").await;
    for (pool, child) in system.holdings.iter().zip(&untouched) {
        assert!(!fenced(pool, child, "fixture-b").await);
    }
    assert!(
        system
            .scenario
            .auth
            .session(&a, RequestAudience::Account)
            .await
            .unwrap()
            .is_none()
    );
}
#[tokio::test]
async fn reset_password_fences_all_own_devices_in_both_holdings() {
    with_system(|system| credential_revocation(system, true)).await;
}
#[tokio::test]
async fn current_password_change_fences_all_own_devices_in_both_holdings() {
    with_system(|system| credential_revocation(system, false)).await;
}

#[tokio::test]
async fn email_verification_selection_uses_the_same_mandatory_holding_fences() {
    with_system(|system| async move {
        let a = login(&system, "a@example.test", None).await;
        let retired = children(&system, &a, "fixture-a").await;
        system
            .scenario
            .credentials
            .request(
                CredentialProofKind::EmailVerification,
                "unverified@example.test",
                None,
            )
            .await
            .unwrap();
        let mail = fixture::mail(
            &system.control,
            &system.scenario,
            CredentialProofKind::EmailVerification,
            "unverified@example.test",
        )
        .await;
        let verified = system
            .scenario
            .credentials
            .verify_email(mail.token.expose().into(), &a, Some(1))
            .await
            .unwrap();
        assert_eq!(verified.result.devices.revision, 2);
        assert_eq!(verified.result.session.user.id, "fixture-unverified");
        assert_fenced(&system, &retired, "fixture-a").await;
    })
    .await;
}

#[tokio::test]
async fn holding_signout_fences_the_whole_parent_family_and_preserves_an_independent_device() {
    with_system(|system| async move {
        let a = login(&system, "a@example.test", None).await;
        let retired = children(&system, &a, "fixture-a").await;
        let sibling = login(&system, "a@example.test", None).await;
        let alive = children(&system, &sibling, "fixture-a").await;
        system
            .scenario
            .auth
            .sign_out(
                &PresentedSecrets {
                    browser: None,
                    active: Some(retired[0].token.clone()),
                    saved: vec![],
                },
                RequestAudience::Holding {
                    audience: ACME.into(),
                },
            )
            .await
            .unwrap();
        assert_fenced(&system, &retired, "fixture-a").await;
        assert!(
            system
                .scenario
                .auth
                .session(&a, RequestAudience::Account)
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            system
                .scenario
                .auth
                .session(&sibling, RequestAudience::Account)
                .await
                .unwrap()
                .is_some()
        );
        for (pool, child) in system.holdings.iter().zip(&alive) {
            assert!(!fenced(pool, child, "fixture-a").await);
        }
    })
    .await;
}

#[tokio::test]
async fn absent_or_changed_trusted_writer_bindings_fail_before_any_holding_mutation() {
    with_system(|system| async move {
        let a=login(&system,"a@example.test",None).await;
        let retired=children(&system,&a,"fixture-a").await;
        let absent=Arc::new(PostgresAccountWorkContextInvalidation::new(BTreeMap::new(),system.scenario.clock.clone()).unwrap());
        fixture::account::assert_error(auth_with(&system,absent).sign_in("b@example.test",fixture::PASSWORD.into(),&a,Some(1)).await,"DEVICE_ACCOUNT_REENTRY_REQUIRED");
        sqlx::query("UPDATE holding_bindings SET write_binding='HOLDING_CHANGED_DB' WHERE holding_id='h002'").execute(system.control.raw()).await.unwrap();
        fixture::account::assert_error(system.scenario.auth.sign_in("b@example.test",fixture::PASSWORD.into(),&a,Some(1)).await,"DEVICE_ACCOUNT_REENTRY_REQUIRED");
        assert_eq!(system.scenario.auth.devices(&a).await.unwrap().revision,1);
        for (pool,child) in system.holdings.iter().zip(&retired){assert!(!fenced(pool,child,"fixture-a").await);let count:i64=sqlx::query_scalar("SELECT count(*) FROM active_work_contexts WHERE session_id=$1").bind(&child.result.session_id).fetch_one(pool.raw()).await.unwrap();assert_eq!(count,1);}
    }).await;
}

#[tokio::test]
async fn reset_proof_expiry_after_real_holding_commits_rolls_back_control_without_resurrection() {
    with_system(|system| async move {
        let a=login(&system,"a@example.test",None).await;
        let retired=children(&system,&a,"fixture-a").await;
        system.scenario.credentials.request(CredentialProofKind::PasswordReset,"a@example.test",None).await.unwrap();
        let mail=fixture::mail(&system.control,&system.scenario,CredentialProofKind::PasswordReset,"a@example.test").await;
        let delayed=Arc::new(AdvanceAfterInvalidation{inner:invalidator(&system.holdings,system.scenario.clock.clone()),clock:system.scenario.clock.clone(),millis:CREDENTIAL_PROOF_LIFETIME_MS+1});
        let credentials=AccountCredentials::new(fixture::account::policy(),Arc::new(PostgresAccountCredentials::from_control_database(system.control.clone(),"development".into(),Arc::new(UnavailableInvitationCredentialAuthority),delayed,system.scenario.clock.clone(),
fixture::account::holding_registry(),
).unwrap()),Arc::new(Argon2Passwords::new(2).unwrap()),Arc::new(SystemAuthenticationSecrets),system.scenario.keyring.clone(),system.scenario.clock.clone()).unwrap();
        fixture::account::assert_error(credentials.reset_password(mail.token.expose().into(),fixture::NEW_PASSWORD.into()).await,"ACCOUNT_PROOF_UNAVAILABLE");
        assert_fenced(&system,&retired,"fixture-a").await;
        assert_eq!(system.scenario.auth.devices(&a).await.unwrap().revision,1);
        let remains:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM native_account_proofs WHERE kind='password_reset' AND consumed_at IS NULL)").fetch_one(system.control.raw()).await.unwrap();assert!(remains);
        // Current old credential remains usable; no staged reset was committed.
        system.scenario.auth.sign_in("a@example.test",fixture::PASSWORD.into(),&fixture::account::empty(),None).await.unwrap();
    }).await;
}

#[tokio::test]
async fn current_native_account_unit_blocks_switch_then_rejects_its_retired_child_before_consumers()
{
    use erpx_identity_access_server::public::{
        effective_authority::HoldingWorkSourcePreparation,
        work_context::HoldingWorkContextInspector,
    };
    use erpx_platform_runtime_server::public::postgres::PgWorkFuture;
    use erpx_platform_shared_server::public::{BusinessError, HoldingId};
    #[derive(Clone)]
    struct AccountReadSources;
    impl HoldingWorkSourcePreparation for AccountReadSources {
        fn prepare<'c>(
            &'c self,
            _c: &'c mut sqlx::PgConnection,
        ) -> PgWorkFuture<'c, (), BusinessError> {
            Box::pin(async { Ok(()) })
        }
    }
    with_system(|system|async move{
  let a=login(&system,"a@example.test",None).await;
  let handle=system.scenario.auth.devices(&a).await.unwrap().accounts[0].handle.clone();
  let b=login(&system,"b@example.test",Some(a)).await;
  let child=child(&system,&b,ACME).await;
  let proof=PresentedSecrets{active:Some(child.token),browser:None,saved:vec![]}.proof(&SystemAuthenticationSecrets);
  let inspector=Arc::new(HoldingWorkContextInspector::new(system.control.clone(),system.holdings[0].clone(),HoldingId::new("h001").unwrap(),fixture::account::policy(),system.scenario.clock.clone(),fixture::account::holding_registry()).unwrap());
  let ready=Arc::new(tokio::sync::Notify::new());let release=Arc::new(tokio::sync::Notify::new());
  let held={let inspector=inspector.clone();let proof=proof.clone();let ready=ready.clone();let release=release.clone();tokio::spawn(async move{
   inspector.with_holding_account("acme.example.test",proof,AccountReadSources,move |_c,account|{let ready=ready.clone();let release=release.clone();Box::pin(async move{assert_eq!(account.user_id().as_str(),"fixture-b");ready.notify_one();release.notified().await;Ok("committed-under-original-account")})}).await
  })};
  ready.notified().await;
  let switch={let auth=system.scenario.auth.clone();tokio::spawn(async move{auth.select(&b,handle,2).await})};
  let waiting=tokio::time::timeout(std::time::Duration::from_secs(5),async{loop{
   let waiting:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pg_locks WHERE relation='session'::regclass AND mode='ExclusiveLock' AND NOT granted AND database=(SELECT oid FROM pg_database WHERE datname=current_database()))").fetch_one(system.control.raw()).await.unwrap();
   if waiting{break true;}else if switch.is_finished(){break false;}else{tokio::time::sleep(std::time::Duration::from_millis(10)).await;}
  }}).await.unwrap_or(false);
  let premature=switch.is_finished();release.notify_one();
  assert_eq!(held.await.unwrap().unwrap(),"committed-under-original-account");assert!(switch.await.unwrap().is_ok());assert!(waiting&&!premature,"native session writer must wait for the borrowed Account unit");
  let stale=inspector.with_holding_account("acme.example.test",proof,AccountReadSources,|_c,_scope|Box::pin(async move{panic!("retired child reached an Account consumer");#[allow(unreachable_code)]Ok(())})).await;
  assert!(stale.is_err());
 }).await;
}

#[tokio::test]
async fn revoked_assignment_cannot_regain_access_on_old_session_after_role_switch() {
    use erpx_identity_access_server::public::work_context::{
        ExpectedWorkSelection, HoldingWorkContextInspector, HoldingWorkspaceRequest,
    };
    use erpx_platform_runtime_server::public::postgres::PgTransactionError;
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId, HoldingId};
    with_system(|system| async move {
        let now = fixture::account::NOW;
        let a = login(&system, "a@example.test", None).await;
        let old = child(&system, &a, ACME).await;
        context(&system.holdings[0], &old, "fixture-a").await;
        let holding = &system.holdings[0];
        sqlx::query("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES('synthetic-company','company','acme','Synthetic Acme',NULL,'synthetic-company',NULL,'active')").execute(holding.raw()).await.unwrap();
        sqlx::query("INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','fixture_revocation_role','Fixture revocation',false,1,'active')").execute(holding.raw()).await.unwrap();
        sqlx::query("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','fixture_revocation_role',1,'[]','[]','[\"holding\"]','fixture',0)").execute(holding.raw()).await.unwrap();
        sqlx::query("INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) VALUES('fixture-grant','fixture-a','fixture_revocation_role','[]','synthetic-company',$1,$2,1,'holding')").bind(now - 1000).bind(now + 3600000).execute(holding.raw()).await.unwrap();
        sqlx::query("UPDATE active_work_contexts SET assignment_id='fixture-grant',assignment_version=1 WHERE session_id=$1").bind(&old.result.session_id).execute(holding.raw()).await.unwrap();
        let proof = PresentedSecrets { active: Some(old.token.clone()), browser: None, saved: vec![] }.proof(&SystemAuthenticationSecrets);
        let inspector = HoldingWorkContextInspector::new(system.control.clone(), system.holdings[0].clone(), HoldingId::new("h001").unwrap(), fixture::account::policy(), system.scenario.clock.clone(), fixture::account::holding_registry()).unwrap();
        let request = |revision: i64, assignment: &str, version: i64| HoldingWorkspaceRequest {
            company_id: CompanyId::new("synthetic-company").unwrap(),
            branch_slug: None,
            department_slug: None,
            expected: Some(ExpectedWorkSelection { revision, assignment_id: AssignmentId::new(assignment).unwrap(), assignment_version: version }),
            mutation: true,
        };
        let current = inspector.inspect("acme.example.test", proof.clone(), request(1, "fixture-grant", 1)).await.unwrap();
        assert_eq!(current.assignment().id.as_str(), "fixture-grant");
        assert_eq!(current.revision(), 1);
        let revoked = sqlx::query("UPDATE assignments SET revoked_at=$3,version=version+1 WHERE id=$1 AND company_id=$2 AND version=1 AND revoked_at IS NULL").bind("fixture-grant").bind("synthetic-company").bind(now).execute(holding.raw()).await.unwrap().rows_affected();
        assert_eq!(revoked, 1);
        let cleared = sqlx::query("UPDATE active_work_contexts SET assignment_id=NULL,assignment_version=NULL,revision=revision+1,updated_at=$3 WHERE company_id=$1 AND assignment_id=$2").bind("synthetic-company").bind("fixture-grant").bind(now).execute(holding.raw()).await.unwrap().rows_affected();
        assert_eq!(cleared, 1);
        match inspector.inspect("acme.example.test", proof.clone(), request(1, "fixture-grant", 1)).await {
            Err(PgTransactionError::Business(e)) => assert_eq!(e.code, "WORK_ROLE_UNAVAILABLE"),
            other => panic!("revoked assignment must not pass: {other:?}"),
        }
        sqlx::query("INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) VALUES('fixture-grant-2','fixture-a','fixture_revocation_role','[]','synthetic-company',$1,$2,1,'holding')").bind(now - 1000).bind(now + 3600000).execute(holding.raw()).await.unwrap();
        let switched = sqlx::query("UPDATE active_work_contexts SET assignment_id=$1,assignment_version=1,revision=revision+1,updated_at=$2 WHERE session_id=$3 AND user_id='fixture-a' AND company_id='synthetic-company' AND revision=2").bind("fixture-grant-2").bind(now).bind(&old.result.session_id).execute(holding.raw()).await.unwrap().rows_affected();
        assert_eq!(switched, 1);
        match inspector.inspect("acme.example.test", proof.clone(), request(1, "fixture-grant", 1)).await {
            Err(PgTransactionError::Business(e)) => assert_eq!(e.code, "WORK_CONTEXT_CHANGED"),
            other => panic!("old stamps must not pass after role switch: {other:?}"),
        }
        let current = inspector.inspect("acme.example.test", proof, request(3, "fixture-grant-2", 1)).await.unwrap();
        assert_eq!(current.assignment().id.as_str(), "fixture-grant-2");
        assert_eq!(current.revision(), 3);
    }).await;
}
