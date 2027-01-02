#![allow(dead_code)]
#[path = "../../support/rust-effective-authority.rs"]
mod auth;
#[path = "../../support/rust-postgres.rs"]
mod fixture;
use auth::{MutableClock, NOW, setup_with_permissions};
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, Response, StatusCode};
use erpx_billing_server::public::admin_command::RevisePlan;
use erpx_billing_server::public::admin_command_http::{
    BillingAdminCommand, BillingAdminCommandHttpBackend, BillingAdminCommandHttpResponse,
    BillingAdminCommandHttpTarget, billing_admin_command_router,
};
use erpx_billing_server::public::billing_http::BillingHttpResponse;
use erpx_identity_access_server::public::{
    AuthenticationSecrets, OpaqueSecret, SecretPurpose, SystemAuthenticationSecrets,
};
use erpx_platform_composition::billing::{
    BillingAdminBackend, BillingConfiguration, BillingService,
};
use erpx_platform_composition::http_scope::BusinessScopeSlugs;
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, HoldingId};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use tower::ServiceExt;

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        other => panic!("expected a business denial, got {other:?}"),
    }
}

async fn seed_billing(control: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO billing_accounts(holding_id,version,customer_id,payment_mode,created_at) VALUES \
         ('h001',4,'customer-1','manual',100);\
         INSERT INTO billing_enrollments(id,holding_id,plan_id,started_at) VALUES \
         ('enrollment-1','h001','standard',1770000000000);\
         INSERT INTO billing_periods\
         (id,holding_id,enrollment_id,month,start_at,end_at,plan_id,plan_revision,support_satang,costs_complete) VALUES \
         ('period-10','h001','enrollment-1','2026-10',1778000000000,1780000000000,'standard',1,50000,true);",
    )
    .execute(control.raw())
    .await
    .unwrap();
}

async fn seed_platform(control: &DatabasePool, role: &str) {
    sqlx::query(
        "INSERT INTO iam_members(company_id,user_id,principal_id,status,login_policy) \
         VALUES('platform','user','principal-user','active','local') ON CONFLICT DO NOTHING",
    )
    .execute(control.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO platform_assignments(id,user_id,role,modules_json,valid_from,valid_until,version) \
         VALUES('platform-split-assignment','user',$1,'[]',$2,$3,1)",
    )
    .bind(role)
    .bind(NOW - 1000)
    .bind(NOW + 3_600_000)
    .execute(control.raw())
    .await
    .unwrap();
}

async fn setup_billing(
    control: &DatabasePool,
    holding: &DatabasePool,
    permissions: &[&str],
) -> (BillingService<MutableClock>, Arc<MutableClock>) {
    setup_billing_for(
        control,
        holding,
        permissions,
        HoldingId::new("h001").unwrap(),
    )
    .await
}

async fn setup_billing_for(
    control: &DatabasePool,
    holding: &DatabasePool,
    permissions: &[&str],
    configured: HoldingId,
) -> (BillingService<MutableClock>, Arc<MutableClock>) {
    let (authorizer, clock) = setup_with_permissions(control, holding, permissions).await;
    sqlx::raw_sql(
        "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) \
         VALUES('*','fixture_reader','Fixture reader',false,1,'active')",
    )
    .execute(holding.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) \
         VALUES('*','fixture_reader',1,$1,'[]','[\"holding\",\"branch\",\"department\"]','fixture',0)",
    )
    .bind(sqlx::types::Json(permissions))
    .execute(holding.raw())
    .await
    .unwrap();
    sqlx::query(
        "UPDATE assignments SET role='fixture_reader',modules_json='[\"billing\"]' WHERE id='grant'",
    )
        .execute(holding.raw())
        .await
        .unwrap();
    seed_billing(control).await;
    (
        BillingService::new(
            authorizer,
            BillingConfiguration::new(configured, CompanyId::new("company").unwrap()),
            clock.clone(),
            control.clone(),
        ),
        clock,
    )
}

async fn count(control: &DatabasePool, query: &'static str) -> i64 {
    sqlx::query_scalar(query)
        .fetch_one(control.raw())
        .await
        .unwrap()
}

async fn assert_counts(
    control: &DatabasePool,
    plans: i64,
    version: i64,
    audit: i64,
    receipts: i64,
) {
    assert_eq!(
        count(
            control,
            "SELECT count(*)::bigint FROM billing_plans WHERE id='standard' AND revision=2"
        )
        .await,
        plans
    );
    assert_eq!(
        count(
            control,
            "SELECT version::bigint FROM billing_accounts WHERE holding_id='h001'"
        )
        .await,
        version
    );
    assert_eq!(
        count(
            control,
            "SELECT count(*)::bigint FROM billing_audit WHERE holding_id='h001' AND action='revise-plan'"
        )
        .await,
        audit
    );
    assert_eq!(
        count(
            control,
            "SELECT count(*)::bigint FROM billing_receipts WHERE id LIKE 'billing:revise-plan:split-%'"
        )
        .await,
        receipts
    );
}

fn revise(key: &str, plan_revision: i64, support_satang: i64) -> RevisePlan {
    RevisePlan {
        key: CommandKey::new(key).unwrap(),
        expected_version: 4,
        reason: "Revised support price".into(),
        plan_id: Some("standard".into()),
        support_satang: Some(support_satang),
        plan_revision: Some(plan_revision),
    }
}

async fn call_revise(
    service: &BillingService<MutableClock>,
    key: &str,
    plan_revision: i64,
    support_satang: i64,
) -> Result<BillingAdminCommandHttpResponse, PgTransactionError<BusinessError>> {
    service
        .admin_command(
            "acme.example.test",
            auth::proof(),
            || Ok(auth::input()),
            BillingAdminCommand::RevisePlan(revise(key, plan_revision, support_satang)),
        )
        .await
}

async fn call_workspace(
    service: &BillingService<MutableClock>,
) -> Result<BillingHttpResponse, PgTransactionError<BusinessError>> {
    service
        .workspace("acme.example.test", auth::proof(), || Ok(auth::input()))
        .await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn platform_admin_workspace_and_revise_replay_single_effect() {
    fixture::with_database(3, |control| async move {
        fixture::with_database(2, move |holding| async move {
            let (service, _) = setup_billing(&control, &holding, &["records.read"]).await;
            seed_platform(&control, "platform_admin").await;
            assert_counts(&control, 0, 4, 0, 0).await;
            let workspace = call_workspace(&service).await.unwrap();
            assert_eq!(workspace.context["platform"], serde_json::json!(true));
            assert_eq!(
                workspace.context["role"],
                serde_json::json!("platform_admin")
            );
            let key = "billing:revise-plan:split-ok";
            let first = call_revise(&service, key, 1, 51_000).await.unwrap();
            assert_eq!(first.data, serde_json::json!({"ok": true}));
            assert_counts(&control, 1, 5, 1, 1).await;
            call_revise(&service, key, 1, 51_000).await.unwrap();
            assert_counts(&control, 1, 5, 1, 1).await;
            let conflict = call_revise(&service, key, 1, 52_000).await.unwrap_err();
            assert_eq!(business(conflict).code, "KEY_CONFLICT");
            assert_counts(&control, 1, 5, 1, 1).await;
        })
        .await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn holding_owner_reads_but_cannot_revise() {
    fixture::with_database(3, |control| async move {
        fixture::with_database(2, move |holding| async move {
            let (service, _) = setup_billing(&control, &holding, &["records.read"]).await;
            seed_owner(&holding).await;
            let workspace = call_workspace(&service).await.unwrap();
            assert_eq!(workspace.context["platform"], serde_json::json!(false));
            assert_eq!(
                workspace.context["role"],
                serde_json::json!("holding_owner")
            );
            let denied = call_revise(&service, "billing:revise-plan:split-owner", 1, 51_000)
                .await
                .unwrap_err();
            assert_eq!(business(denied).code, "FORBIDDEN");
            assert_counts(&control, 0, 4, 0, 0).await;
        })
        .await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn platform_auditor_reads_but_cannot_revise() {
    fixture::with_database(3, |control| async move {
        fixture::with_database(2, move |holding| async move {
            let (service, _) = setup_billing(&control, &holding, &["records.read"]).await;
            seed_platform(&control, "platform_auditor").await;
            let workspace = call_workspace(&service).await.unwrap();
            assert_eq!(workspace.context["platform"], serde_json::json!(true));
            assert_eq!(
                workspace.context["role"],
                serde_json::json!("platform_auditor")
            );
            let denied = call_revise(&service, "billing:revise-plan:split-auditor", 1, 51_000)
                .await
                .unwrap_err();
            assert_eq!(business(denied).code, "FORBIDDEN");
            assert_counts(&control, 0, 4, 0, 0).await;
        })
        .await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn missing_module_denies_before_replay() {
    fixture::with_database(3, |control| async move {
        fixture::with_database(2, move |holding| async move {
            let (service, _) = setup_billing(&control, &holding, &["records.read"]).await;
            seed_platform(&control, "platform_admin").await;
            let key = "billing:revise-plan:split-ok";
            call_revise(&service, key, 1, 51_000).await.unwrap();
            assert_counts(&control, 1, 5, 1, 1).await;
            sqlx::query("UPDATE assignments SET modules_json='[\"finance\"]' WHERE id='grant'")
                .execute(holding.raw())
                .await
                .unwrap();
            let replay = call_revise(&service, key, 1, 51_000).await.unwrap_err();
            assert_eq!(business(replay).code, "MODULE_UNAVAILABLE");
            let fresh = call_revise(&service, "billing:revise-plan:split-module", 2, 52_000)
                .await
                .unwrap_err();
            assert_eq!(business(fresh).code, "MODULE_UNAVAILABLE");
            let read = call_workspace(&service).await.unwrap_err();
            assert_eq!(business(read).code, "MODULE_UNAVAILABLE");
            assert_counts(&control, 1, 5, 1, 1).await;
        })
        .await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn missing_permission_denies_without_effects() {
    fixture::with_database(3, |control| async move {
        fixture::with_database(2, move |holding| async move {
            let (service, _) = setup_billing(&control, &holding, &["finance.read"]).await;
            seed_platform(&control, "platform_admin").await;
            let read = call_workspace(&service).await.unwrap_err();
            assert_eq!(business(read).code, "PERMISSION_REQUIRED");
            let denied = call_revise(&service, "billing:revise-plan:split-permission", 1, 51_000)
                .await
                .unwrap_err();
            assert_eq!(business(denied).code, "PERMISSION_REQUIRED");
            assert_counts(&control, 0, 4, 0, 0).await;
        })
        .await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn revoked_then_expired_assignment_denies_before_replay() {
    fixture::with_database(3, |control| async move {
        fixture::with_database(2, move |holding| async move {
            let (service, _) = setup_billing(&control, &holding, &["records.read"]).await;
            seed_platform(&control, "platform_admin").await;
            let key = "billing:revise-plan:split-ok";
            call_revise(&service, key, 1, 51_000).await.unwrap();
            assert_counts(&control, 1, 5, 1, 1).await;
            sqlx::query(
                "UPDATE platform_assignments SET revoked_at=$1 WHERE id='platform-split-assignment'",
            )
            .bind(NOW)
            .execute(control.raw())
            .await
            .unwrap();
            let replay = call_revise(&service, key, 1, 51_000).await.unwrap_err();
            assert_eq!(business(replay).code, "FORBIDDEN");
            let fresh = call_revise(&service, "billing:revise-plan:split-revoked", 2, 52_000)
                .await
                .unwrap_err();
            assert_eq!(business(fresh).code, "FORBIDDEN");
            let read = call_workspace(&service).await.unwrap_err();
            assert_eq!(business(read).code, "FORBIDDEN");
            assert_counts(&control, 1, 5, 1, 1).await;
            sqlx::query(
                "UPDATE platform_assignments SET revoked_at=NULL WHERE id='platform-split-assignment'",
            )
            .execute(control.raw())
            .await
            .unwrap();
            call_revise(&service, key, 1, 51_000).await.unwrap();
            assert_counts(&control, 1, 5, 1, 1).await;
            sqlx::query(
                "UPDATE platform_assignments SET valid_from=$1,valid_until=$2 \
                 WHERE id='platform-split-assignment'",
            )
            .bind(NOW - 2000)
            .bind(NOW - 1000)
            .execute(control.raw())
            .await
            .unwrap();
            let expired = call_revise(&service, key, 1, 51_000).await.unwrap_err();
            assert_eq!(business(expired).code, "FORBIDDEN");
            assert_counts(&control, 1, 5, 1, 1).await;
        })
        .await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn revoked_then_expired_session_denies_before_replay() {
    fixture::with_database(3, |control| async move {
        fixture::with_database(2, move |holding| async move {
            let (service, clock) = setup_billing(&control, &holding, &["records.read"]).await;
            seed_platform(&control, "platform_admin").await;
            let key = "billing:revise-plan:split-ok";
            call_revise(&service, key, 1, 51_000).await.unwrap();
            assert_counts(&control, 1, 5, 1, 1).await;
            sqlx::query(
                "INSERT INTO iam_revoked_sessions(session_id,company_id,user_id,revoked_at) \
                 VALUES('session','platform','user',$1)",
            )
            .bind(NOW)
            .execute(control.raw())
            .await
            .unwrap();
            let replay = call_revise(&service, key, 1, 51_000).await.unwrap_err();
            assert_eq!(business(replay).code, "FORBIDDEN");
            let read = call_workspace(&service).await.unwrap_err();
            assert_eq!(business(read).code, "FORBIDDEN");
            assert_counts(&control, 1, 5, 1, 1).await;
            sqlx::query(
                "DELETE FROM iam_revoked_sessions WHERE session_id='session' AND company_id='platform'",
            )
            .execute(control.raw())
            .await
            .unwrap();
            call_revise(&service, key, 1, 51_000).await.unwrap();
            assert_counts(&control, 1, 5, 1, 1).await;
            clock.0.store(NOW + 7_200_001, Ordering::SeqCst);
            assert!(call_workspace(&service).await.is_err());
            assert!(call_revise(&service, key, 1, 51_000).await.is_err());
            assert_counts(&control, 1, 5, 1, 1).await;
        })
        .await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn stale_plan_revision_has_no_effects() {
    fixture::with_database(3, |control| async move {
        fixture::with_database(2, move |holding| async move {
            let (service, _) = setup_billing(&control, &holding, &["records.read"]).await;
            seed_platform(&control, "platform_admin").await;
            let stale = call_revise(&service, "billing:revise-plan:split-stale", 99, 51_000)
                .await
                .unwrap_err();
            assert_eq!(business(stale).code, "PLAN_VERSION_CONFLICT");
            assert_counts(&control, 0, 4, 0, 0).await;
        })
        .await;
    })
    .await;
}

async fn seed_owner(holding: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) \
         SELECT r.company_id,r.id,(SELECT max(v2.revision)+1 FROM iam_role_revisions v2 \
         WHERE v2.company_id=r.company_id AND v2.role_id=r.id),\
         v.permissions_json||'[\"records.read\"]'::jsonb,v.grantable_json,v.scopes_json,'fixture',0 \
         FROM iam_roles r JOIN iam_role_revisions v \
         ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision \
         WHERE r.company_id='*' AND r.id='holding_owner' \
         AND NOT EXISTS(SELECT 1 FROM iam_role_revisions p \
         WHERE p.company_id='*' AND p.role_id='holding_owner' \
         AND p.revision=r.published_revision \
         AND p.permissions_json @> '[\"records.read\"]'::jsonb);\
         UPDATE iam_roles SET published_revision=(SELECT max(revision) FROM iam_role_revisions v \
         WHERE v.company_id='*' AND v.role_id='holding_owner') \
         WHERE company_id='*' AND id='holding_owner' \
         AND NOT EXISTS(SELECT 1 FROM iam_role_revisions p \
         WHERE p.company_id='*' AND p.role_id='holding_owner' \
         AND p.revision=iam_roles.published_revision \
         AND p.permissions_json @> '[\"records.read\"]'::jsonb);",
    )
    .execute(holding.raw())
    .await
    .unwrap();
    sqlx::query("UPDATE assignments SET role='holding_owner' WHERE id='grant'")
        .execute(holding.raw())
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn revoked_then_expired_platform_falls_back_to_holding_owner() {
    fixture::with_database(3, |control| async move {
        fixture::with_database(2, move |holding| async move {
            let (service, _) = setup_billing(&control, &holding, &["records.read"]).await;
            seed_owner(&holding).await;
            seed_platform(&control, "platform_admin").await;
            let key = "billing:revise-plan:split-ok";
            call_revise(&service, key, 1, 51_000).await.unwrap();
            assert_counts(&control, 1, 5, 1, 1).await;
            sqlx::query(
                "UPDATE platform_assignments SET revoked_at=$1 WHERE id='platform-split-assignment'",
            )
            .bind(NOW)
            .execute(control.raw())
            .await
            .unwrap();
            let workspace = call_workspace(&service).await.unwrap();
            assert_eq!(workspace.context["platform"], serde_json::json!(false));
            assert_eq!(
                workspace.context["role"],
                serde_json::json!("holding_owner")
            );
            let replay = call_revise(&service, key, 1, 51_000).await.unwrap_err();
            assert_eq!(business(replay).code, "FORBIDDEN");
            let fresh = call_revise(&service, "billing:revise-plan:split-owner-revoked", 2, 52_000)
                .await
                .unwrap_err();
            assert_eq!(business(fresh).code, "FORBIDDEN");
            assert_counts(&control, 1, 5, 1, 1).await;
            sqlx::query(
                "UPDATE platform_assignments SET revoked_at=NULL WHERE id='platform-split-assignment'",
            )
            .execute(control.raw())
            .await
            .unwrap();
            call_revise(&service, key, 1, 51_000).await.unwrap();
            assert_counts(&control, 1, 5, 1, 1).await;
            sqlx::query(
                "UPDATE platform_assignments SET valid_from=$1,valid_until=$2 \
                 WHERE id='platform-split-assignment'",
            )
            .bind(NOW - 2000)
            .bind(NOW - 1000)
            .execute(control.raw())
            .await
            .unwrap();
            let workspace = call_workspace(&service).await.unwrap();
            assert_eq!(workspace.context["platform"], serde_json::json!(false));
            assert_eq!(
                workspace.context["role"],
                serde_json::json!("holding_owner")
            );
            let replay = call_revise(&service, key, 1, 51_000).await.unwrap_err();
            assert_eq!(business(replay).code, "FORBIDDEN");
            assert_counts(&control, 1, 5, 1, 1).await;
        })
        .await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn inactive_principal_then_future_platform_falls_back_to_holding_owner() {
    fixture::with_database(3, |control| async move {
        fixture::with_database(2, move |holding| async move {
            let (service, _) = setup_billing(&control, &holding, &["records.read"]).await;
            seed_owner(&holding).await;
            seed_platform(&control, "platform_admin").await;
            let key = "billing:revise-plan:split-ok";
            call_revise(&service, key, 1, 51_000).await.unwrap();
            assert_counts(&control, 1, 5, 1, 1).await;
            sqlx::query(
                "UPDATE iam_members SET status='suspended' \
                 WHERE company_id='platform' AND user_id='user'",
            )
            .execute(control.raw())
            .await
            .unwrap();
            let workspace = call_workspace(&service).await.unwrap();
            assert_eq!(workspace.context["platform"], serde_json::json!(false));
            assert_eq!(
                workspace.context["role"],
                serde_json::json!("holding_owner")
            );
            let replay = call_revise(&service, key, 1, 51_000).await.unwrap_err();
            assert_eq!(business(replay).code, "FORBIDDEN");
            let fresh = call_revise(
                &service,
                "billing:revise-plan:split-owner-inactive",
                2,
                52_000,
            )
            .await
            .unwrap_err();
            assert_eq!(business(fresh).code, "FORBIDDEN");
            assert_counts(&control, 1, 5, 1, 1).await;
            sqlx::query(
                "UPDATE iam_members SET status='active' \
                 WHERE company_id='platform' AND user_id='user'",
            )
            .execute(control.raw())
            .await
            .unwrap();
            sqlx::query(
                "UPDATE platform_assignments SET valid_from=$1,valid_until=$2 \
                 WHERE id='platform-split-assignment'",
            )
            .bind(NOW + 1000)
            .bind(NOW + 3_600_000)
            .execute(control.raw())
            .await
            .unwrap();
            let workspace = call_workspace(&service).await.unwrap();
            assert_eq!(workspace.context["platform"], serde_json::json!(false));
            assert_eq!(
                workspace.context["role"],
                serde_json::json!("holding_owner")
            );
            let replay = call_revise(&service, key, 1, 51_000).await.unwrap_err();
            assert_eq!(business(replay).code, "FORBIDDEN");
            assert_counts(&control, 1, 5, 1, 1).await;
        })
        .await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn holding_assignment_future_or_revoked_denies_despite_platform() {
    fixture::with_database(3, |control| async move {
        fixture::with_database(2, move |holding| async move {
            let (service, _) = setup_billing(&control, &holding, &["records.read"]).await;
            seed_owner(&holding).await;
            seed_platform(&control, "platform_admin").await;
            sqlx::query("UPDATE assignments SET valid_from=$1 WHERE id='grant'")
                .bind(NOW + 1000)
                .execute(holding.raw())
                .await
                .unwrap();
            assert!(call_workspace(&service).await.is_err());
            assert!(
                call_revise(&service, "billing:revise-plan:split-future", 1, 51_000)
                    .await
                    .is_err()
            );
            assert_counts(&control, 0, 4, 0, 0).await;
            sqlx::query("UPDATE assignments SET valid_from=$1,revoked_at=$2 WHERE id='grant'")
                .bind(NOW - 1000)
                .bind(NOW)
                .execute(holding.raw())
                .await
                .unwrap();
            assert!(call_workspace(&service).await.is_err());
            assert!(
                call_revise(&service, "billing:revise-plan:split-hrevoked", 1, 51_000)
                    .await
                    .is_err()
            );
            assert_counts(&control, 0, 4, 0, 0).await;
            sqlx::query("UPDATE assignments SET revoked_at=NULL WHERE id='grant'")
                .execute(holding.raw())
                .await
                .unwrap();
            let workspace = call_workspace(&service).await.unwrap();
            assert_eq!(workspace.context["platform"], serde_json::json!(true));
            assert_counts(&control, 0, 4, 0, 0).await;
        })
        .await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn suspended_holding_principal_denies_despite_platform() {
    fixture::with_database(3, |control| async move {
        fixture::with_database(2, move |holding| async move {
            let (service, _) = setup_billing(&control, &holding, &["records.read"]).await;
            seed_owner(&holding).await;
            seed_platform(&control, "platform_admin").await;
            sqlx::query(
                "INSERT INTO iam_members(company_id,user_id,principal_id,status,login_policy) \
                 VALUES('company','user','principal-holding','suspended','local')",
            )
            .execute(holding.raw())
            .await
            .unwrap();
            assert!(call_workspace(&service).await.is_err());
            assert!(
                call_revise(&service, "billing:revise-plan:split-suspended", 1, 51_000)
                    .await
                    .is_err()
            );
            assert_counts(&control, 0, 4, 0, 0).await;
            sqlx::query(
                "UPDATE iam_members SET status='active' \
                 WHERE company_id='company' AND user_id='user'",
            )
            .execute(holding.raw())
            .await
            .unwrap();
            let workspace = call_workspace(&service).await.unwrap();
            assert_eq!(workspace.context["platform"], serde_json::json!(true));
            assert_counts(&control, 0, 4, 0, 0).await;
        })
        .await;
    })
    .await;
}

fn revise_at(
    key: &str,
    expected_version: i64,
    plan_revision: i64,
    support_satang: i64,
) -> RevisePlan {
    RevisePlan {
        key: CommandKey::new(key).unwrap(),
        expected_version,
        reason: "Revised support price".into(),
        plan_id: Some("standard".into()),
        support_satang: Some(support_satang),
        plan_revision: Some(plan_revision),
    }
}

async fn call_revise_at(
    service: &BillingService<MutableClock>,
    key: &str,
    expected_version: i64,
    plan_revision: i64,
    support_satang: i64,
) -> Result<BillingAdminCommandHttpResponse, PgTransactionError<BusinessError>> {
    service
        .admin_command(
            "acme.example.test",
            auth::proof(),
            || Ok(auth::input()),
            BillingAdminCommand::RevisePlan(revise_at(
                key,
                expected_version,
                plan_revision,
                support_satang,
            )),
        )
        .await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn revise_rolls_back_plan_version_audit_when_receipt_insert_fails() {
    fixture::with_database(3, |control| async move {
        fixture::with_database(2, move |holding| async move {
            let (service, _) = setup_billing(&control, &holding, &["records.read"]).await;
            seed_platform(&control, "platform_admin").await;
            sqlx::raw_sql(
                "CREATE OR REPLACE FUNCTION bill639_fail_receipt() RETURNS trigger AS $$ \
                 BEGIN RAISE EXCEPTION 'bill639 synthetic receipt failure'; END; $$ LANGUAGE plpgsql;\
                 CREATE TRIGGER bill639_fail_receipt BEFORE INSERT ON billing_receipts \
                 FOR EACH ROW EXECUTE FUNCTION bill639_fail_receipt();",
            )
            .execute(control.raw())
            .await
            .unwrap();
            let key = "billing:revise-plan:split-rollback";
            assert!(call_revise(&service, key, 1, 51_000).await.is_err());
            assert_counts(&control, 0, 4, 0, 0).await;
            sqlx::raw_sql(
                "DROP TRIGGER bill639_fail_receipt ON billing_receipts;\
                 DROP FUNCTION bill639_fail_receipt();",
            )
            .execute(control.raw())
            .await
            .unwrap();
            call_revise(&service, key, 1, 51_000).await.unwrap();
            assert_counts(&control, 1, 5, 1, 1).await;
        })
        .await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn revise_rejects_wrong_expected_account_version_without_effects() {
    fixture::with_database(3, |control| async move {
        fixture::with_database(2, move |holding| async move {
            let (service, _) = setup_billing(&control, &holding, &["records.read"]).await;
            seed_platform(&control, "platform_admin").await;
            for (key, expected_version) in [
                ("billing:revise-plan:split-version-low", 3),
                ("billing:revise-plan:split-version-high", 5),
            ] {
                let denied = call_revise_at(&service, key, expected_version, 1, 51_000)
                    .await
                    .unwrap_err();
                assert_eq!(business(denied).code, "VERSION_CONFLICT");
                assert_counts(&control, 0, 4, 0, 0).await;
            }
            let key = "billing:revise-plan:split-version-ok";
            call_revise(&service, key, 1, 51_000).await.unwrap();
            assert_counts(&control, 1, 5, 1, 1).await;
        })
        .await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn revise_denies_stale_expected_work_selection_without_effects() {
    fixture::with_database(3, |control| async move {
        fixture::with_database(2, move |holding| async move {
            let (service, _) = setup_billing(&control, &holding, &["records.read"]).await;
            seed_platform(&control, "platform_admin").await;
            let mut request = auth::input();
            request.expected.as_mut().unwrap().assignment_version = 99;
            let denied = service
                .admin_command(
                    "acme.example.test",
                    auth::proof(),
                    || Ok(request),
                    BillingAdminCommand::RevisePlan(revise(
                        "billing:revise-plan:split-stale-selection",
                        1,
                        51_000,
                    )),
                )
                .await
                .unwrap_err();
            let _ = business(denied);
            assert_counts(&control, 0, 4, 0, 0).await;
        })
        .await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn revise_denies_unknown_host_without_effects() {
    fixture::with_database(3, |control| async move {
        fixture::with_database(2, move |holding| async move {
            let (service, _) = setup_billing(&control, &holding, &["records.read"]).await;
            seed_platform(&control, "platform_admin").await;
            let denied = service
                .admin_command(
                    "unknown.example.test",
                    auth::proof(),
                    || Ok(auth::input()),
                    BillingAdminCommand::RevisePlan(revise(
                        "billing:revise-plan:split-unknown-host",
                        1,
                        51_000,
                    )),
                )
                .await
                .unwrap_err();
            let _ = business(denied);
            assert_counts(&control, 0, 4, 0, 0).await;
        })
        .await;
    })
    .await;
}

struct NoSlugs;

impl BusinessScopeSlugs for NoSlugs {
    fn slugs(
        &self,
        _headers: &HeaderMap,
    ) -> Result<(Option<String>, Option<String>), BusinessError> {
        Ok((None, None))
    }
}

fn revise_http_request(key: &str, cookie: Option<String>) -> Request<Body> {
    let mut builder = Request::builder()
        .method("POST")
        .uri("/api/v1/holdings/acme/billing/plans/revise")
        .header("host", "acme.example.test")
        .header("origin", "https://acme.example.test")
        .header("content-type", "application/json")
        .header("idempotency-key", key);
    if let Some(cookie) = cookie {
        builder = builder.header("cookie", cookie);
    }
    builder
        .body(Body::from(
            r#"{"version":4,"reason":"Revised support price","planId":"standard","supportSatang":51000,"planRevision":1}"#,
        ))
        .unwrap()
}

async fn http_denied(response: Response<Body>) -> (StatusCode, String) {
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    (status, body["error"]["code"].as_str().unwrap().to_owned())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn revise_http_rejects_missing_auth_and_nonplatform_without_effects() {
    fixture::with_database(3, |control| async move {
        fixture::with_database(2, move |holding| async move {
            let (service, _) = setup_billing(&control, &holding, &["records.read"]).await;
            let wire = OpaqueSecret::new("a".repeat(64)).unwrap();
            let digest = SystemAuthenticationSecrets.digest(SecretPurpose::Session, &wire);
            sqlx::query("UPDATE session SET token=$1 WHERE id='session'")
                .bind(digest.as_str())
                .execute(control.raw())
                .await
                .unwrap();
            let cookie = format!("__Host-erpx-product={}", wire.expose());
            let service = Arc::new(service);
            let backend =
                BillingAdminBackend::new(Arc::new(auth::policy()), Arc::new(NoSlugs), service);
            let router = billing_admin_command_router(vec![BillingAdminCommandHttpTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                company_id: "company".into(),
                origin: "https://acme.example.test".into(),
                backend: Arc::new(backend) as Arc<dyn BillingAdminCommandHttpBackend>,
            }])
            .unwrap();
            seed_owner(&holding).await;
            let nonplatform = router
                .clone()
                .oneshot(revise_http_request(
                    "billing:revise-plan:split-http-owner",
                    Some(cookie.clone()),
                ))
                .await
                .unwrap();
            let (status, code) = http_denied(nonplatform).await;
            assert_eq!(status, StatusCode::FORBIDDEN);
            assert_eq!(code, "FORBIDDEN");
            assert_counts(&control, 0, 4, 0, 0).await;
            let missing = router
                .clone()
                .oneshot(revise_http_request(
                    "billing:revise-plan:split-http-missing",
                    None,
                ))
                .await
                .unwrap();
            let (status, code) = http_denied(missing).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED);
            assert_eq!(code, "UNAUTHENTICATED");
            assert_counts(&control, 0, 4, 0, 0).await;
            seed_platform(&control, "platform_admin").await;
            let created = router
                .oneshot(revise_http_request(
                    "billing:revise-plan:split-http-ok",
                    Some(cookie),
                ))
                .await
                .unwrap();
            assert_eq!(created.status(), StatusCode::OK);
            let bytes = to_bytes(created.into_body(), 64 * 1024).await.unwrap();
            let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(body["data"], serde_json::json!({"ok": true}));
            assert_counts(&control, 1, 5, 1, 1).await;
        })
        .await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn revise_denies_mismatched_holding_selection_without_effects() {
    fixture::with_database(3, |control| async move {
        fixture::with_database(2, move |holding| async move {
            let (service, _) = setup_billing_for(
                &control,
                &holding,
                &["records.read"],
                HoldingId::new("h002").unwrap(),
            )
            .await;
            seed_platform(&control, "platform_admin").await;
            let read = call_workspace(&service).await.unwrap_err();
            assert_eq!(business(read).code, "BILLING_SCOPE_REQUIRED");
            let denied = call_revise(&service, "billing:revise-plan:split-h002", 1, 51_000)
                .await
                .unwrap_err();
            assert_eq!(business(denied).code, "BILLING_SCOPE_REQUIRED");
            assert_counts(&control, 0, 4, 0, 0).await;
        })
        .await;
    })
    .await;
}
