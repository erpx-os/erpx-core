//! Identity Access assignment use cases.
//!
//! Ports supply the current assigning authority, the owning serializable
//! transaction, replay and persisted readback. This layer never opens a
//! transaction or reads an HTTP request.
use crate::domain::assignment::{
    AssignmentActor, AssignmentGuardFacts, AssignmentReceipt, AssignmentRevocation,
    AssignmentRoleRow, AssignmentRow, MAX_WORKSPACE_ROWS, REVOKE_OPERATION, ReceiptSnapshot,
    RevocationPlan, access_changed, assignment_changed, assignment_not_found, idempotency_conflict,
    last_administrator, last_recovery_administrator, readback_invalid, request_invalid,
    revocation_identity, scope_forbidden, self_access_change, source_invalid,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, RecordId};
use serde_json::Value;
use std::collections::BTreeSet;
use std::future::Future;
use std::pin::Pin;

pub type AssignmentFuture<'a, T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

fn receipt_value(
    actor: &AssignmentActor,
    id: &str,
    operation: &str,
    request_hash: &str,
    receipt: Option<ReceiptSnapshot>,
) -> Result<Option<Value>, BusinessError> {
    let Some(receipt) = receipt else {
        return Ok(None);
    };
    if receipt.request_hash != request_hash
        || receipt.operation != operation
        || receipt.actor_id != actor.user_id.as_str()
        || receipt.record_id != id
    {
        return Err(idempotency_conflict());
    }
    let authority: Value =
        serde_json::from_str(&receipt.authority_json).map_err(|_| readback_invalid())?;
    if authority["assignmentId"].as_str() != Some(actor.assignment_id.as_str())
        || authority["companyId"].as_str() != Some(actor.company_id.as_str())
    {
        return Err(idempotency_conflict());
    }
    let result_json = receipt.result_json.ok_or_else(readback_invalid)?;
    let parsed: AssignmentReceipt =
        serde_json::from_str(&result_json).map_err(|_| readback_invalid())?;
    if parsed.id != id || parsed.status != "revoked" || parsed.version < 2 {
        return Err(readback_invalid());
    }
    Ok(Some(parsed.to_wire()))
}

fn require_scope(row: &AssignmentRow, actor: &AssignmentActor) -> Result<(), BusinessError> {
    if !actor.can_withdraw(row) {
        return Err(scope_forbidden());
    }
    Ok(())
}

fn validate_workspace_roles(rows: Vec<AssignmentRoleRow>) -> Result<Vec<Value>, BusinessError> {
    if rows.len() > MAX_WORKSPACE_ROWS {
        return Err(source_invalid());
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        row.validate_source()?;
        if !seen.insert(row.id.clone()) {
            return Err(source_invalid());
        }
        out.push(row.to_wire());
    }
    Ok(out)
}

fn validate_workspace_rows(
    rows: Vec<AssignmentRow>,
    actor: &AssignmentActor,
) -> Result<Vec<Value>, BusinessError> {
    if rows.len() > MAX_WORKSPACE_ROWS {
        return Err(source_invalid());
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        row.validate_source()?;
        if row.company_id != actor.company_id.as_str() || !actor.can_withdraw(&row) {
            return Err(source_invalid());
        }
        if !seen.insert(row.id.clone()) {
            return Err(source_invalid());
        }
        out.push(row.to_wire());
    }
    Ok(out)
}

pub trait AssignmentRepository {
    type Error: From<BusinessError>;

    fn current_authority<'a>(
        &'a mut self,
        actor: &'a AssignmentActor,
        write: bool,
        now: i64,
    ) -> AssignmentFuture<'a, bool, Self::Error>;
    fn digest<'a>(&'a mut self, value: &'a str) -> AssignmentFuture<'a, String, Self::Error>;
    fn receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> AssignmentFuture<'a, Option<ReceiptSnapshot>, Self::Error>;
    fn workspace_rows<'a>(
        &'a mut self,
        actor: &'a AssignmentActor,
        now: i64,
    ) -> AssignmentFuture<'a, Vec<AssignmentRow>, Self::Error>;
    fn workspace_roles<'a>(
        &'a mut self,
        actor: &'a AssignmentActor,
        role_ids: &'a [String],
    ) -> AssignmentFuture<'a, Vec<AssignmentRoleRow>, Self::Error>;
    fn assignment_for_update<'a>(
        &'a mut self,
        actor: &'a AssignmentActor,
        id: &'a str,
        now: i64,
    ) -> AssignmentFuture<'a, Option<AssignmentRow>, Self::Error>;
    fn guard_facts<'a>(
        &'a mut self,
        actor: &'a AssignmentActor,
        row: &'a AssignmentRow,
        now: i64,
    ) -> AssignmentFuture<'a, AssignmentGuardFacts, Self::Error>;
    fn commit_revoke<'a>(
        &'a mut self,
        actor: &'a AssignmentActor,
        key: &'a str,
        plan: &'a RevocationPlan,
        request_hash: &'a str,
    ) -> AssignmentFuture<'a, Value, Self::Error>;
}

async fn require_current<R: AssignmentRepository>(
    repository: &mut R,
    actor: &AssignmentActor,
    write: bool,
    now: i64,
) -> Result<(), R::Error> {
    if !repository.current_authority(actor, write, now).await? {
        return Err(access_changed().into());
    }
    Ok(())
}

pub async fn assignment_workspace<R: AssignmentRepository>(
    repository: &mut R,
    actor: &AssignmentActor,
    now: i64,
) -> Result<Value, R::Error> {
    actor.require_read(now)?;
    require_current(repository, actor, false, now).await?;
    let rows = repository.workspace_rows(actor, now).await?;
    let role_ids = rows
        .iter()
        .map(|row| row.role.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let role_rows = if role_ids.is_empty() {
        Vec::new()
    } else {
        repository.workspace_roles(actor, &role_ids).await?
    };
    let assignments = validate_workspace_rows(rows, actor)?;
    let roles = validate_workspace_roles(role_rows)?;
    Ok(serde_json::json!({
        "assignments": assignments,
        "roles": roles,
        "evaluatedAt": now,
        "currentAssignmentId": actor.assignment_id.as_str(),
        "currentUserId": actor.user_id.as_str(),
        "scopeKind": actor.scope_kind,
        "scopeNodeId": actor.scope_node_id.as_ref().map(RecordId::as_str),
    }))
}

pub async fn revoke_assignment<R: AssignmentRepository>(
    repository: &mut R,
    actor: &AssignmentActor,
    key: &CommandKey,
    id: &str,
    input: &AssignmentRevocation,
    now: i64,
) -> Result<Value, R::Error> {
    actor.require_write(now)?;
    let input = input.clone().validate()?;
    if RecordId::new(id.to_owned()).is_err() {
        return Err(assignment_not_found().into());
    }
    require_current(repository, actor, true, now).await?;
    let identity = revocation_identity(actor, key.as_str(), id, &input, REVOKE_OPERATION);
    let hash = repository.digest(&identity).await?;
    if hash.chars().count() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(readback_invalid().into());
    }
    if let Some(prior) = receipt_value(
        actor,
        id,
        REVOKE_OPERATION,
        &hash,
        repository.receipt(key.as_str()).await?,
    )? {
        return Ok(prior);
    }
    let row = repository
        .assignment_for_update(actor, id, now)
        .await?
        .ok_or_else(assignment_not_found)?;
    row.validate_source()?;
    if !actor.platform && row.company_id != actor.company_id.as_str() {
        return Err(assignment_not_found().into());
    }
    require_scope(&row, actor)?;
    if let Some(prior) = receipt_value(
        actor,
        id,
        REVOKE_OPERATION,
        &hash,
        repository.receipt(key.as_str()).await?,
    )? {
        return Ok(prior);
    }
    let facts = repository.guard_facts(actor, &row, now).await?;
    if actor.same_person_user(&row.user_id) || facts.same_person {
        return Err(self_access_change().into());
    }
    if row.revoked_at.is_some()
        || row.valid_until <= now
        || row.version != input.expected_version
    {
        return Err(assignment_changed().into());
    }
    if facts.recovery_member && !facts.other_recovery_administrator {
        return Err(last_recovery_administrator().into());
    }
    if row.role == "holding_owner" && !facts.other_administrator {
        return Err(last_administrator().into());
    }
    if input.reason.trim().is_empty() {
        return Err(request_invalid().into());
    }
    let plan = RevocationPlan {
        id: row.id.clone(),
        user_id: row.user_id.clone(),
        role: row.role.clone(),
        company_id: row.company_id.clone(),
        branch_id: row.branch_id.clone(),
        department_id: if row.scope_kind == "department" {
            row.scope_node_id.clone()
        } else {
            None
        },
        assignment_version: input.expected_version + 1,
        expected_version: input.expected_version,
        scope_kind: row.scope_kind.clone(),
        scope_node_id: row.scope_node_id.clone(),
        reason: input.reason.clone(),
        revoked_at: now,
    };
    repository
        .commit_revoke(actor, key.as_str(), &plan, &hash)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId, HoldingId, UserId};
    use serde_json::json;

    const NOW: i64 = 500;

    fn actor(permissions: &[&str], platform: bool) -> AssignmentActor {
        AssignmentActor {
            user_id: UserId::new("actor".to_owned()).unwrap(),
            session_id: RecordId::new("session-1".to_owned()).unwrap(),
            holding_id: HoldingId::new("holding-1".to_owned()).unwrap(),
            company_id: CompanyId::new(if platform {
                "platform".to_owned()
            } else {
                "company".to_owned()
            })
            .unwrap(),
            branch_id: None,
            department_id: None,
            assignment_id: AssignmentId::new("assignment-actor".to_owned()).unwrap(),
            scope_kind: if platform {
                "platform".into()
            } else {
                "holding".into()
            },
            scope_node_id: None,
            role: Some("it_admin".into()),
            role_revision: Some(1),
            assignment_version: Some(1),
            identity_version: None,
            authority_revision: None,
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
            person_user_ids: Vec::new(),
            platform,
            emergency_until: None,
            expires_at: 1_000_000,
        }
    }

    fn row(company_id: &str, user_id: &str) -> AssignmentRow {
        AssignmentRow {
            id: "assignment-target".into(),
            user_id: user_id.into(),
            role: "employee".into(),
            modules_json: "{}".into(),
            company_id: company_id.into(),
            branch_id: None,
            valid_from: 0,
            valid_until: 2_000_000,
            revoked_at: None,
            version: 1,
            scope_kind: "holding".into(),
            scope_node_id: None,
            parent_id: None,
            source: "manual".into(),
            source_id: None,
            identity_status: None,
            login_policy: None,
            person_id: None,
            connection_id: None,
            identity_version: None,
            group_name: None,
            mapping_connection_id: None,
            directory_enabled: None,
            observed_at: None,
            connection_status: None,
            active: true,
        }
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

    #[derive(Default)]
    struct Fake {
        current: bool,
        target: Option<AssignmentRow>,
        facts: Option<AssignmentGuardFacts>,
        receipt: Option<ReceiptSnapshot>,
        committed: Vec<&'static str>,
    }

    impl AssignmentRepository for Fake {
        type Error = BusinessError;
        fn current_authority<'a>(
            &'a mut self,
            _actor: &'a AssignmentActor,
            _write: bool,
            _now: i64,
        ) -> AssignmentFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(self.current) })
        }
        fn digest<'a>(&'a mut self, value: &'a str) -> AssignmentFuture<'a, String, Self::Error> {
            Box::pin(async move { Ok(digest_of(value)) })
        }
        fn receipt<'a>(
            &'a mut self,
            _key: &'a str,
        ) -> AssignmentFuture<'a, Option<ReceiptSnapshot>, Self::Error> {
            Box::pin(async move { Ok(self.receipt.clone()) })
        }
        fn workspace_rows<'a>(
            &'a mut self,
            _actor: &'a AssignmentActor,
            _now: i64,
        ) -> AssignmentFuture<'a, Vec<AssignmentRow>, Self::Error> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn workspace_roles<'a>(
            &'a mut self,
            _actor: &'a AssignmentActor,
            _role_ids: &'a [String],
        ) -> AssignmentFuture<'a, Vec<AssignmentRoleRow>, Self::Error> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn assignment_for_update<'a>(
            &'a mut self,
            _actor: &'a AssignmentActor,
            _id: &'a str,
            _now: i64,
        ) -> AssignmentFuture<'a, Option<AssignmentRow>, Self::Error> {
            Box::pin(async move { Ok(self.target.clone()) })
        }
        fn guard_facts<'a>(
            &'a mut self,
            _actor: &'a AssignmentActor,
            _row: &'a AssignmentRow,
            _now: i64,
        ) -> AssignmentFuture<'a, AssignmentGuardFacts, Self::Error> {
            Box::pin(async move {
                Ok(self.facts.clone().unwrap_or(AssignmentGuardFacts {
                    same_person: false,
                    recovery_member: false,
                    other_recovery_administrator: false,
                    other_administrator: true,
                }))
            })
        }
        fn commit_revoke<'a>(
            &'a mut self,
            _actor: &'a AssignmentActor,
            _key: &'a str,
            plan: &'a RevocationPlan,
            _hash: &'a str,
        ) -> AssignmentFuture<'a, Value, Self::Error> {
            Box::pin(async move {
                self.committed.push("revoke");
                Ok(AssignmentReceipt::revoked(plan.id.clone(), plan.assignment_version).to_wire())
            })
        }
    }

    fn input() -> AssignmentRevocation {
        AssignmentRevocation {
            expected_version: 1,
            reason: "Administrator action".into(),
        }
    }
    fn key() -> CommandKey {
        CommandKey::new("command-key-1".to_owned()).unwrap()
    }
    fn base(company_id: &str) -> Fake {
        Fake {
            current: true,
            target: Some(row(company_id, "target")),
            facts: None,
            receipt: None,
            committed: Vec::new(),
        }
    }
    fn code(error: &BusinessError) -> &str {
        error.code
    }

    #[tokio::test]
    async fn platform_actor_revokes_a_cross_company_row() {
        let mut repo = base("other-company");
        let value = revoke_assignment(
            &mut repo,
            &actor(&["platform.iam.manage"], true),
            &key(),
            "assignment-target",
            &input(),
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(
            value,
            json!({"id": "assignment-target", "status": "revoked", "version": 2})
        );
        assert_eq!(repo.committed, ["revoke"]);
    }

    #[tokio::test]
    async fn stale_expected_version_conflicts_without_committing() {
        for expected_version in [2, 99] {
            let mut repo = base("company");
            let stale = AssignmentRevocation {
                expected_version,
                reason: "Administrator action".into(),
            };
            let error = revoke_assignment(
                &mut repo,
                &actor(&["iam.manage"], false),
                &key(),
                "assignment-target",
                &stale,
                NOW,
            )
            .await
            .unwrap_err();
            assert_eq!(code(&error), "ASSIGNMENT_CHANGED");
            assert!(repo.committed.is_empty());
        }
    }

    #[tokio::test]
    async fn expired_assignment_conflicts_without_committing() {
        for valid_until in [NOW - 1, NOW] {
            let mut repo = base("company");
            repo.target.as_mut().unwrap().valid_until = valid_until;
            let error = revoke_assignment(
                &mut repo,
                &actor(&["iam.manage"], false),
                &key(),
                "assignment-target",
                &input(),
                NOW,
            )
            .await
            .unwrap_err();
            assert_eq!(code(&error), "ASSIGNMENT_CHANGED");
            assert!(repo.committed.is_empty());
        }
    }

    #[tokio::test]
    async fn workspace_read_needs_no_expected_stamps() {
        let mut repo = base("company");
        let value = assignment_workspace(&mut repo, &actor(&["iam.read"], false), NOW)
            .await
            .unwrap();
        assert_eq!(value["assignments"], json!([]));
        assert_eq!(value["roles"], json!([]));
        assert_eq!(value["evaluatedAt"], NOW);
        assert_eq!(value["currentAssignmentId"], "assignment-actor");
    }

    #[tokio::test]
    async fn holding_actor_still_requires_the_row_company() {
        let mut repo = base("other-company");
        let error = revoke_assignment(
            &mut repo,
            &actor(&["iam.manage"], false),
            &key(),
            "assignment-target",
            &input(),
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(code(&error), "ASSIGNMENT_NOT_FOUND");
        assert!(repo.committed.is_empty());

        let mut repo = base("company");
        assert!(
            revoke_assignment(
                &mut repo,
                &actor(&["iam.manage"], false),
                &key(),
                "assignment-target",
                &input(),
                NOW,
            )
            .await
            .is_ok()
        );
    }

    #[tokio::test]
    async fn platform_auditor_and_holding_permission_fail_closed() {
        for permissions in [
            vec!["platform.iam.read"],
            vec!["iam.manage"],
            Vec::<&str>::new(),
        ] {
            let mut repo = base("other-company");
            let error = revoke_assignment(
                &mut repo,
                &actor(&permissions, true),
                &key(),
                "assignment-target",
                &input(),
                NOW,
            )
            .await
            .unwrap_err();
            assert_eq!(code(&error), "PERMISSION_REQUIRED");
            assert!(repo.committed.is_empty());
        }
    }

    #[tokio::test]
    async fn platform_self_access_guard_still_applies() {
        let mut repo = Fake {
            target: Some(row("other-company", "actor")),
            ..base("other-company")
        };
        let error = revoke_assignment(
            &mut repo,
            &actor(&["platform.iam.manage"], true),
            &key(),
            "assignment-target",
            &input(),
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(code(&error), "SELF_ACCESS_CHANGE");
    }

    #[tokio::test]
    async fn receipt_replay_binds_actor_assignment_and_company() {
        let platform = actor(&["platform.iam.manage"], true);
        let validated = input().clone().validate().unwrap();
        let identity = revocation_identity(
            &platform,
            key().as_str(),
            "assignment-target",
            &validated,
            REVOKE_OPERATION,
        );
        let snapshot = |authority: String| ReceiptSnapshot {
            request_hash: digest_of(&identity),
            result_json: Some(
                AssignmentReceipt::revoked("assignment-target".into(), 2)
                    .to_wire()
                    .to_string(),
            ),
            operation: REVOKE_OPERATION.to_owned(),
            actor_id: "actor".into(),
            record_id: "assignment-target".into(),
            authority_json: authority,
        };

        let mut repo = Fake {
            receipt: Some(snapshot(platform.authority_json())),
            ..base("other-company")
        };
        let value = revoke_assignment(
            &mut repo,
            &platform,
            &key(),
            "assignment-target",
            &input(),
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(value["status"], "revoked");
        assert!(repo.committed.is_empty());

        let mut changed = platform.clone();
        changed.assignment_id = AssignmentId::new("assignment-other".to_owned()).unwrap();
        let mut repo = Fake {
            receipt: Some(snapshot(changed.authority_json())),
            ..base("other-company")
        };
        let error = revoke_assignment(
            &mut repo,
            &platform,
            &key(),
            "assignment-target",
            &input(),
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(code(&error), "IDEMPOTENCY_CONFLICT");
    }
}
