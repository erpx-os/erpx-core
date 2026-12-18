//! Identity Access user-administration use cases.
//!
//! Suspend, restore-proposal and company-session revocation for one target
//! user. Ports supply the current authority, the owning serializable
//! transaction, replay and persisted readback. This layer never opens a
//! transaction or reads an HTTP request.
use crate::domain::user_access::{
    MemberLockRow, RESTORE_OPERATION, ReceiptSnapshot, RestorePlan, SESSIONS_OPERATION,
    SUSPEND_OPERATION, SessionsPlan, SuspendPlan, UserAccessActor, ValidatedVersionedUserCommand,
    VersionedUserCommand, access_changed, company_scope_required, fresh_mfa_required,
    idempotency_conflict, identity_changed, protected_administrator, protected_identity,
    readback_invalid, request_invalid, restore_identity, review_id, self_access_change,
    sessions_identity, suspend_identity, user_not_found,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, RecordId};
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;

pub type UserAccessFuture<'a, T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait UserAccessRepository {
    type Error: From<BusinessError>;

    fn current_authority<'a>(
        &'a mut self,
        actor: &'a UserAccessActor,
        now: i64,
    ) -> UserAccessFuture<'a, bool, Self::Error>;
    fn digest<'a>(&'a mut self, value: &'a str) -> UserAccessFuture<'a, String, Self::Error>;
    fn receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> UserAccessFuture<'a, Option<ReceiptSnapshot>, Self::Error>;
    fn grant_roles_for_update<'a>(
        &'a mut self,
        company_id: &'a str,
        user_id: &'a str,
    ) -> UserAccessFuture<'a, Vec<String>, Self::Error>;
    fn member_for_update<'a>(
        &'a mut self,
        company_id: &'a str,
        user_id: &'a str,
    ) -> UserAccessFuture<'a, Option<MemberLockRow>, Self::Error>;
    fn suspended_member_exists<'a>(
        &'a mut self,
        company_id: &'a str,
        user_id: &'a str,
        version: i64,
    ) -> UserAccessFuture<'a, bool, Self::Error>;
    fn user_assignment_exists<'a>(
        &'a mut self,
        company_id: &'a str,
        user_id: &'a str,
    ) -> UserAccessFuture<'a, bool, Self::Error>;
    fn commit_suspend<'a>(
        &'a mut self,
        actor: &'a UserAccessActor,
        key: &'a str,
        plan: &'a SuspendPlan,
        request_hash: &'a str,
    ) -> UserAccessFuture<'a, Value, Self::Error>;
    fn commit_restore<'a>(
        &'a mut self,
        actor: &'a UserAccessActor,
        key: &'a str,
        plan: &'a RestorePlan,
        request_hash: &'a str,
    ) -> UserAccessFuture<'a, Value, Self::Error>;
    fn commit_sessions<'a>(
        &'a mut self,
        actor: &'a UserAccessActor,
        key: &'a str,
        plan: &'a SessionsPlan,
        request_hash: &'a str,
    ) -> UserAccessFuture<'a, Value, Self::Error>;
}

async fn require_current<R: UserAccessRepository>(
    repository: &mut R,
    actor: &UserAccessActor,
    now: i64,
) -> Result<(), R::Error> {
    if !repository.current_authority(actor, now).await? {
        return Err(access_changed().into());
    }
    Ok(())
}

async fn digest<R: UserAccessRepository>(
    repository: &mut R,
    identity: &str,
) -> Result<String, R::Error> {
    let hash = repository.digest(identity).await?;
    if hash.chars().count() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(readback_invalid().into());
    }
    Ok(hash)
}

/// Replay only when the stored receipt binds this actor, operation, record
/// and hash. A mismatched key reuse is a conflict, never a silent replay.
fn receipt_value<E>(
    actor: &UserAccessActor,
    record_id: &str,
    operation: &str,
    request_hash: &str,
    receipt: Option<ReceiptSnapshot>,
) -> Result<Option<Value>, E>
where
    E: From<BusinessError>,
{
    let Some(receipt) = receipt else {
        return Ok(None);
    };
    if receipt.request_hash != request_hash
        || receipt.operation != operation
        || receipt.actor_id != actor.user_id.as_str()
        || receipt.record_id != record_id
    {
        return Err(idempotency_conflict().into());
    }
    let authority: Value =
        serde_json::from_str(&receipt.authority_json).map_err(|_| readback_invalid())?;
    if authority["assignmentId"].as_str() != Some(actor.assignment_id.as_str())
        || authority["companyId"].as_str() != Some(actor.company_id.as_str())
    {
        return Err(idempotency_conflict().into());
    }
    let result_json = receipt.result_json.ok_or_else(readback_invalid)?;
    let parsed: Value =
        serde_json::from_str(&result_json).map_err(|_| readback_invalid())?;
    Ok(Some(parsed))
}

fn valid_user_id(user_id: &str) -> bool {
    RecordId::new(user_id.to_owned()).is_ok()
        && user_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

pub async fn suspend_user<R: UserAccessRepository>(
    repository: &mut R,
    actor: &UserAccessActor,
    key: &CommandKey,
    user_id: &str,
    input: &VersionedUserCommand,
    now: i64,
) -> Result<Value, R::Error> {
    actor.require_write(now)?;
    actor.require_company_scope()?;
    let input: ValidatedVersionedUserCommand = input.clone().validate()?;
    if !valid_user_id(user_id) {
        return Err(user_not_found().into());
    }
    if user_id == actor.user_id.as_str() {
        return Err(self_access_change().into());
    }
    require_current(repository, actor, now).await?;
    let hash = digest(
        repository,
        &suspend_identity(actor, key.as_str(), user_id, &input),
    )
    .await?;
    if let Some(prior) = receipt_value(
        actor,
        user_id,
        SUSPEND_OPERATION,
        &hash,
        repository.receipt(key.as_str()).await?,
    )? {
        if prior["suspended"].as_bool() != Some(true) {
            return Err(readback_invalid().into());
        }
        return Ok(prior);
    }
    let roles = repository
        .grant_roles_for_update(actor.company_id.as_str(), user_id)
        .await?;
    if roles.is_empty() {
        return Err(company_scope_required().into());
    }
    if roles
        .iter()
        .any(|role| matches!(role.as_str(), "holding_owner" | "platform_admin"))
    {
        return Err(protected_administrator().into());
    }
    let member = repository
        .member_for_update(actor.company_id.as_str(), user_id)
        .await?;
    let (version, login_policy) = match &member {
        Some(row) => (row.version, row.login_policy.as_deref()),
        None => (1, None),
    };
    if version != input.expected_version {
        return Err(identity_changed("The identity changed.").into());
    }
    if login_policy == Some("emergency") {
        return Err(protected_identity().into());
    }
    let plan = SuspendPlan {
        user_id: user_id.to_owned(),
        company_id: actor.company_id.as_str().to_owned(),
        expected_version: input.expected_version,
        reason: input.reason.clone(),
        now,
    };
    repository
        .commit_suspend(actor, key.as_str(), &plan, &hash)
        .await
}

pub async fn restore_user<R: UserAccessRepository>(
    repository: &mut R,
    actor: &UserAccessActor,
    key: &CommandKey,
    user_id: &str,
    input: &VersionedUserCommand,
    now: i64,
) -> Result<Value, R::Error> {
    actor.require_write(now)?;
    actor.require_company_scope()?;
    if !actor.fresh_mfa {
        return Err(fresh_mfa_required().into());
    }
    let input: ValidatedVersionedUserCommand = input.clone().validate()?;
    if !valid_user_id(user_id) {
        return Err(user_not_found().into());
    }
    require_current(repository, actor, now).await?;
    let hash = digest(
        repository,
        &restore_identity(actor, key.as_str(), user_id, &input),
    )
    .await?;
    let review = review_id(key.as_str());
    if let Some(prior) = receipt_value(
        actor,
        &review,
        RESTORE_OPERATION,
        &hash,
        repository.receipt(key.as_str()).await?,
    )? {
        if prior["id"].as_str() != Some(review.as_str())
            || prior["status"].as_str() != Some("pending")
        {
            return Err(readback_invalid().into());
        }
        return Ok(prior);
    }
    if !repository
        .suspended_member_exists(actor.company_id.as_str(), user_id, input.expected_version)
        .await?
    {
        return Err(identity_changed("Only suspended identities can be restored.").into());
    }
    let plan = RestorePlan {
        review_id: review,
        user_id: user_id.to_owned(),
        company_id: actor.company_id.as_str().to_owned(),
        version: input.expected_version,
        reason: input.reason.clone(),
        now,
    };
    repository
        .commit_restore(actor, key.as_str(), &plan, &hash)
        .await
}

/// `session_ids` are read by the composition backend from the Control
/// session store (the retained TypeScript route reads them there too); this
/// owner unit only persists their revocation in the Holding transaction.
pub async fn revoke_user_sessions<R: UserAccessRepository>(
    repository: &mut R,
    actor: &UserAccessActor,
    key: &CommandKey,
    user_id: &str,
    session_ids: &[String],
    now: i64,
) -> Result<Value, R::Error> {
    actor.require_write(now)?;
    actor.require_company_scope()?;
    if !valid_user_id(user_id) {
        return Err(user_not_found().into());
    }
    if session_ids.len() > crate::domain::user_access::MAX_SESSIONS
        || session_ids.iter().any(|id| !valid_user_id(id))
    {
        return Err(request_invalid().into());
    }
    require_current(repository, actor, now).await?;
    let hash = digest(repository, &sessions_identity(actor, key.as_str(), user_id)).await?;
    if let Some(prior) = receipt_value(
        actor,
        user_id,
        SESSIONS_OPERATION,
        &hash,
        repository.receipt(key.as_str()).await?,
    )? {
        if prior["revoked"].as_u64() != Some(session_ids.len() as u64) {
            return Err(readback_invalid().into());
        }
        return Ok(prior);
    }
    if !repository
        .user_assignment_exists(actor.company_id.as_str(), user_id)
        .await?
    {
        return Err(user_not_found().into());
    }
    let plan = SessionsPlan {
        user_id: user_id.to_owned(),
        company_id: actor.company_id.as_str().to_owned(),
        session_ids: session_ids.to_vec(),
        now,
    };
    repository
        .commit_sessions(actor, key.as_str(), &plan, &hash)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::user_access::MAX_SESSIONS;
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId, HoldingId, UserId};
    use serde_json::json;

    const NOW: i64 = 500;

    fn actor() -> UserAccessActor {
        UserAccessActor {
            user_id: UserId::new("actor".to_owned()).unwrap(),
            session_id: RecordId::new("session-1".to_owned()).unwrap(),
            holding_id: HoldingId::new("holding-1".to_owned()).unwrap(),
            company_id: CompanyId::new("company".to_owned()).unwrap(),
            assignment_id: AssignmentId::new("assignment-actor".to_owned()).unwrap(),
            scope_kind: "holding".into(),
            role: Some("it_admin".into()),
            role_revision: Some(99),
            assignment_version: Some(1),
            identity_version: Some(2),
            authority_revision: Some(9),
            permissions: vec!["iam.manage".into()],
            person_id: None,
            platform: false,
            emergency_until: None,
            expires_at: 1_000_000,
            fresh_mfa: true,
        }
    }

    #[derive(Default)]
    struct Fake {
        current: bool,
        roles: Vec<String>,
        member: Option<MemberLockRow>,
        suspended: bool,
        assigned: bool,
        receipt: Option<ReceiptSnapshot>,
        committed: Vec<&'static str>,
    }

    impl UserAccessRepository for Fake {
        type Error = BusinessError;
        fn current_authority<'a>(
            &'a mut self,
            _actor: &'a UserAccessActor,
            _now: i64,
        ) -> UserAccessFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(self.current) })
        }
        fn digest<'a>(&'a mut self, value: &'a str) -> UserAccessFuture<'a, String, Self::Error> {
            Box::pin(async move {
                // Deterministic stand-in: the use case only checks shape.
                let mut hash = String::new();
                for byte in value.bytes() {
                    hash.push_str(&format!("{byte:02x}"));
                    if hash.len() >= 64 {
                        break;
                    }
                }
                while hash.len() < 64 {
                    hash.push('0');
                }
                Ok(hash)
            })
        }
        fn receipt<'a>(
            &'a mut self,
            _key: &'a str,
        ) -> UserAccessFuture<'a, Option<ReceiptSnapshot>, Self::Error> {
            Box::pin(async move { Ok(self.receipt.clone()) })
        }
        fn grant_roles_for_update<'a>(
            &'a mut self,
            _company_id: &'a str,
            _user_id: &'a str,
        ) -> UserAccessFuture<'a, Vec<String>, Self::Error> {
            Box::pin(async move { Ok(self.roles.clone()) })
        }
        fn member_for_update<'a>(
            &'a mut self,
            _company_id: &'a str,
            _user_id: &'a str,
        ) -> UserAccessFuture<'a, Option<MemberLockRow>, Self::Error> {
            Box::pin(async move { Ok(self.member.clone()) })
        }
        fn suspended_member_exists<'a>(
            &'a mut self,
            _company_id: &'a str,
            _user_id: &'a str,
            _version: i64,
        ) -> UserAccessFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(self.suspended) })
        }
        fn user_assignment_exists<'a>(
            &'a mut self,
            _company_id: &'a str,
            _user_id: &'a str,
        ) -> UserAccessFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(self.assigned) })
        }
        fn commit_suspend<'a>(
            &'a mut self,
            _actor: &'a UserAccessActor,
            _key: &'a str,
            plan: &'a SuspendPlan,
            _hash: &'a str,
        ) -> UserAccessFuture<'a, Value, Self::Error> {
            Box::pin(async move {
                self.committed.push("suspend");
                Ok(json!({"suspended": true}))
            })
        }
        fn commit_restore<'a>(
            &'a mut self,
            _actor: &'a UserAccessActor,
            _key: &'a str,
            plan: &'a RestorePlan,
            _hash: &'a str,
        ) -> UserAccessFuture<'a, Value, Self::Error> {
            Box::pin(async move {
                self.committed.push("restore");
                Ok(plan.result())
            })
        }
        fn commit_sessions<'a>(
            &'a mut self,
            _actor: &'a UserAccessActor,
            _key: &'a str,
            plan: &'a SessionsPlan,
            _hash: &'a str,
        ) -> UserAccessFuture<'a, Value, Self::Error> {
            Box::pin(async move {
                self.committed.push("sessions");
                Ok(plan.result())
            })
        }
    }

    fn input(version: i64) -> VersionedUserCommand {
        VersionedUserCommand {
            expected_version: version,
            reason: "Administrator action".into(),
        }
    }
    fn key() -> CommandKey {
        CommandKey::new("command-key-1".to_owned()).unwrap()
    }
    fn base() -> Fake {
        Fake {
            current: true,
            roles: vec!["employee".into()],
            member: Some(MemberLockRow {
                version: 3,
                login_policy: Some("local".into()),
            }),
            suspended: true,
            assigned: true,
            receipt: None,
            committed: Vec::new(),
        }
    }
    fn code(error: &BusinessError) -> &str {
        error.code
    }

    #[tokio::test]
    async fn suspend_happy_and_guards() {
        let mut repo = base();
        let value = suspend_user(&mut repo, &actor(), &key(), "target", &input(3), NOW)
            .await
            .unwrap();
        assert_eq!(value, json!({"suspended": true}));
        assert_eq!(repo.committed, ["suspend"]);

        let mut repo = base();
        let error = suspend_user(&mut repo, &actor(), &key(), "actor", &input(3), NOW)
            .await
            .unwrap_err();
        assert_eq!(code(&error), "SELF_ACCESS_CHANGE");

        let mut repo = Fake {
            roles: vec!["holding_owner".into()],
            ..base()
        };
        let error = suspend_user(&mut repo, &actor(), &key(), "target", &input(3), NOW)
            .await
            .unwrap_err();
        assert_eq!(code(&error), "PROTECTED_ADMINISTRATOR");

        let mut repo = Fake {
            roles: Vec::new(),
            ..base()
        };
        let error = suspend_user(&mut repo, &actor(), &key(), "target", &input(3), NOW)
            .await
            .unwrap_err();
        assert_eq!(code(&error), "COMPANY_SCOPE_REQUIRED");

        let mut repo = base();
        let error = suspend_user(&mut repo, &actor(), &key(), "target", &input(2), NOW)
            .await
            .unwrap_err();
        assert_eq!(code(&error), "IDENTITY_CHANGED");

        let mut repo = Fake {
            member: Some(MemberLockRow {
                version: 3,
                login_policy: Some("emergency".into()),
            }),
            ..base()
        };
        let error = suspend_user(&mut repo, &actor(), &key(), "target", &input(3), NOW)
            .await
            .unwrap_err();
        assert_eq!(code(&error), "PROTECTED_IDENTITY");
    }

    #[tokio::test]
    async fn restore_requires_fresh_mfa_and_a_suspended_member() {
        let mut stale = actor();
        stale.fresh_mfa = false;
        let mut repo = base();
        let error = restore_user(&mut repo, &stale, &key(), "target", &input(3), NOW)
            .await
            .unwrap_err();
        assert_eq!(code(&error), "FRESH_MFA_REQUIRED");

        let mut repo = Fake {
            suspended: false,
            ..base()
        };
        let error = restore_user(&mut repo, &actor(), &key(), "target", &input(3), NOW)
            .await
            .unwrap_err();
        assert_eq!(code(&error), "IDENTITY_CHANGED");

        let mut repo = base();
        let value = restore_user(&mut repo, &actor(), &key(), "target", &input(3), NOW)
            .await
            .unwrap();
        assert_eq!(value["status"], "pending");
        assert_eq!(value["id"], "iam-review-command-key-1");
        assert_eq!(repo.committed, ["restore"]);
    }

    #[tokio::test]
    async fn sessions_require_a_company_assignment_and_bound_the_set() {
        let mut repo = Fake {
            assigned: false,
            ..base()
        };
        let error =
            revoke_user_sessions(&mut repo, &actor(), &key(), "target", &["s-1".into()], NOW)
                .await
                .unwrap_err();
        assert_eq!(code(&error), "USER_NOT_FOUND");

        let mut repo = base();
        let too_many = vec!["s-1".to_owned(); MAX_SESSIONS + 1];
        let error = revoke_user_sessions(&mut repo, &actor(), &key(), "target", &too_many, NOW)
            .await
            .unwrap_err();
        assert_eq!(code(&error), "IAM_USER_ACCESS_REQUEST_INVALID");

        let mut repo = base();
        let value = revoke_user_sessions(
            &mut repo,
            &actor(),
            &key(),
            "target",
            &["s-1".into(), "s-2".into()],
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(value["revoked"], 2);
        assert_eq!(repo.committed, ["sessions"]);
    }

    #[tokio::test]
    async fn stale_authority_fails_before_any_commit() {
        let mut repo = Fake {
            current: false,
            ..base()
        };
        let error = suspend_user(&mut repo, &actor(), &key(), "target", &input(3), NOW)
            .await
            .unwrap_err();
        assert_eq!(code(&error), "IAM_ACCESS_CHANGED");
        assert!(repo.committed.is_empty());
    }

    fn platform_actor(permissions: &[&str]) -> UserAccessActor {
        let mut actor = actor();
        actor.company_id = CompanyId::new("platform".to_owned()).unwrap();
        actor.assignment_id = AssignmentId::new("platform-assignment".to_owned()).unwrap();
        actor.scope_kind = "platform".into();
        actor.role = Some("platform_admin".into());
        actor.identity_version = None;
        actor.authority_revision = None;
        actor.permissions = permissions.iter().map(|value| value.to_string()).collect();
        actor.platform = true;
        actor
    }

    #[tokio::test]
    async fn platform_actor_runs_all_three_user_access_commands() {
        let admin = platform_actor(&["platform.iam.manage"]);

        let mut repo = base();
        let value = suspend_user(&mut repo, &admin, &key(), "target", &input(3), NOW)
            .await
            .unwrap();
        assert_eq!(value, json!({"suspended": true}));
        assert_eq!(repo.committed, ["suspend"]);

        let mut repo = base();
        let value = restore_user(&mut repo, &admin, &key(), "target", &input(3), NOW)
            .await
            .unwrap();
        assert_eq!(value["status"], "pending");
        assert_eq!(repo.committed, ["restore"]);

        let mut repo = base();
        let value = revoke_user_sessions(&mut repo, &admin, &key(), "target", &[], NOW)
            .await
            .unwrap();
        assert_eq!(value["revoked"], 0);
        assert_eq!(repo.committed, ["sessions"]);

        let mut stale = admin.clone();
        stale.fresh_mfa = false;
        let mut repo = base();
        let error = restore_user(&mut repo, &stale, &key(), "target", &input(3), NOW)
            .await
            .unwrap_err();
        assert_eq!(code(&error), "FRESH_MFA_REQUIRED");
    }

    #[tokio::test]
    async fn platform_auditor_fails_closed_on_all_three_commands() {
        for permissions in [
            vec!["platform.iam.read", "platform.iam.export"],
            vec!["iam.manage"],
            Vec::<&str>::new(),
        ] {
            let auditor = platform_actor(&permissions);

            let mut repo = base();
            let error = suspend_user(&mut repo, &auditor, &key(), "target", &input(3), NOW)
                .await
                .unwrap_err();
            assert_eq!(code(&error), "PERMISSION_REQUIRED");
            assert!(repo.committed.is_empty());

            let mut repo = base();
            let error = restore_user(&mut repo, &auditor, &key(), "target", &input(3), NOW)
                .await
                .unwrap_err();
            assert_eq!(code(&error), "PERMISSION_REQUIRED");

            let mut repo = base();
            let error = revoke_user_sessions(&mut repo, &auditor, &key(), "target", &[], NOW)
                .await
                .unwrap_err();
            assert_eq!(code(&error), "PERMISSION_REQUIRED");
        }
    }

    #[tokio::test]
    async fn platform_receipt_replay_binds_actor_assignment() {
        let admin = platform_actor(&["platform.iam.manage"]);
        let validated = input(3).validate().unwrap();
        let identity = suspend_identity(&admin, key().as_str(), "target", &validated);
        let snapshot = |authority: String| ReceiptSnapshot {
            request_hash: digest_of(&identity),
            result_json: Some(json!({"suspended": true}).to_string()),
            operation: SUSPEND_OPERATION.to_owned(),
            actor_id: "actor".into(),
            record_id: "target".into(),
            authority_json: authority,
        };

        let mut repo = Fake {
            receipt: Some(snapshot(admin.authority_json())),
            ..base()
        };
        let value = suspend_user(&mut repo, &admin, &key(), "target", &input(3), NOW)
            .await
            .unwrap();
        assert_eq!(value, json!({"suspended": true}));
        assert!(repo.committed.is_empty());

        let mut changed = admin.clone();
        changed.assignment_id = AssignmentId::new("platform-assignment-other".to_owned()).unwrap();
        let mut repo = Fake {
            receipt: Some(snapshot(changed.authority_json())),
            ..base()
        };
        let error = suspend_user(&mut repo, &admin, &key(), "target", &input(3), NOW)
            .await
            .unwrap_err();
        assert_eq!(code(&error), "IDEMPOTENCY_CONFLICT");
    }

    fn digest_of(value: &str) -> String {
        let mut hash = String::new();
        for byte in value.bytes() {
            hash.push_str(&format!("{byte:02x}"));
            if hash.len() >= 64 {
                break;
            }
        }
        while hash.len() < 64 {
            hash.push('0');
        }
        hash
    }
}
