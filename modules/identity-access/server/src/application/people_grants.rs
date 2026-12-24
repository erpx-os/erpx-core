//! People access preview/apply use cases.
//!
//! Ports supply current authority, the serializable owner transaction, replay,
//! the reviewed snapshot, delegation facts and persisted readback. This layer
//! never opens a transaction or reads an HTTP request.
use crate::domain::people_grants::{
    ACCESS_APPLY_PERMISSION, GRANT_APPLY_OPERATION, ROLE_MANAGE_PERMISSION, GrantApplyPlan,
    GrantAssignmentRow, GrantPreviewPlan, GrantPreviewRow, GrantReceipt, GrantSnapshot,
    MAX_ASSIGNMENTS, MAX_ROLES, MAX_SUBJECTS, MAX_UNITS, PREVIEW_LIFETIME_MS, PeopleGrantActor,
    PeopleGrantChange, access_object_changed, access_object_unavailable, grant_apply_identity,
    grant_id, idempotency_conflict, invitation_id, preview_changed, preview_expired,
    preview_summary, readback_invalid, request_invalid, scope_forbidden, source_invalid,
    valid_token, validate_change, validate_snapshot,
};
use crate::domain::permission_catalog::PermissionCatalog;
use erpx_platform_shared_server::public::{BusinessError, CommandKey};
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;

pub type PeopleGrantFuture<'a, T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait PeopleGrantRepository {
    type Error: From<BusinessError>;

    fn current_authority<'a>(
        &'a mut self,
        actor: &'a PeopleGrantActor,
        permission: &'a str,
        now: i64,
    ) -> PeopleGrantFuture<'a, bool, Self::Error>;
    fn digest<'a>(&'a mut self, value: &'a str) -> PeopleGrantFuture<'a, String, Self::Error>;
    fn snapshot<'a>(
        &'a mut self,
        actor: &'a PeopleGrantActor,
    ) -> PeopleGrantFuture<'a, GrantSnapshot, Self::Error>;
    /// Alias-aware self check the reviewed snapshot cannot decide on its own.
    fn same_person<'a>(
        &'a mut self,
        actor: &'a PeopleGrantActor,
        user_id: &'a str,
    ) -> PeopleGrantFuture<'a, bool, Self::Error>;
    fn receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> PeopleGrantFuture<'a, Option<GrantReceipt>, Self::Error>;
    fn commit_preview<'a>(
        &'a mut self,
        actor: &'a PeopleGrantActor,
        plan: &'a GrantPreviewPlan,
    ) -> PeopleGrantFuture<'a, String, Self::Error>;
    fn preview_for_update<'a>(
        &'a mut self,
        actor: &'a PeopleGrantActor,
        token: &'a str,
        now: i64,
    ) -> PeopleGrantFuture<'a, Option<GrantPreviewRow>, Self::Error>;
    fn consume_preview<'a>(
        &'a mut self,
        actor: &'a PeopleGrantActor,
        token: &'a str,
    ) -> PeopleGrantFuture<'a, (), Self::Error>;
    fn commit_apply<'a>(
        &'a mut self,
        actor: &'a PeopleGrantActor,
        key: &'a str,
        plan: &'a GrantApplyPlan,
        request_hash: &'a str,
    ) -> PeopleGrantFuture<'a, Value, Self::Error>;
}

fn valid_hash(hash: &str) -> bool {
    hash.chars().count() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn bounded(snapshot: &GrantSnapshot) -> Result<(), BusinessError> {
    if snapshot.subjects.len() > MAX_SUBJECTS
        || snapshot.roles.len() > MAX_ROLES
        || snapshot.assignments.len() > MAX_ASSIGNMENTS
        || snapshot.units.len() > MAX_UNITS
    {
        return Err(source_invalid());
    }
    Ok(())
}

async fn require_current<R: PeopleGrantRepository>(
    repository: &mut R,
    actor: &PeopleGrantActor,
    permission: &str,
    now: i64,
) -> Result<(), R::Error> {
    if !repository.current_authority(actor, permission, now).await? {
        return Err(access_object_changed().into());
    }
    Ok(())
}

/// Refuse a command for a platform or unselected Company actor before any read.
fn require_scope(actor: &PeopleGrantActor) -> Result<(), BusinessError> {
    if actor.platform || actor.company_id.is_empty() {
        return Err(crate::domain::people_grants::company_scope_required());
    }
    Ok(())
}

fn target_branch(snapshot: &GrantSnapshot, row: &GrantAssignmentRow) -> Option<String> {
    match row.scope_kind.as_str() {
        "branch" => row.scope_node_id.clone(),
        "department" => snapshot
            .units
            .iter()
            .find(|unit| {
                unit.kind == "department"
                    && Some(unit.id.as_str()) == row.scope_node_id.as_deref()
            })
            .and_then(|unit| unit.branch_id.clone()),
        _ => None,
    }
}

fn within_parent(
    parent_kind: &str,
    parent_node: Option<&str>,
    row: &GrantAssignmentRow,
    branch: Option<&str>,
) -> bool {
    match parent_kind {
        "holding" => true,
        "branch" => parent_node.is_some() && branch == parent_node,
        "department" => {
            parent_node.is_some()
                && row.scope_kind == "department"
                && row.scope_node_id.as_deref() == parent_node
        }
        _ => false,
    }
}

fn require_parent_scope(
    snapshot: &GrantSnapshot,
    actor: &PeopleGrantActor,
    change: &PeopleGrantChange,
) -> Result<(), BusinessError> {
    match change {
        PeopleGrantChange::Role { scopes, .. } => {
            let inside = |parent: &str| {
                scopes.iter().all(|scope| match parent {
                    "holding" => matches!(scope.as_str(), "holding" | "branch" | "department"),
                    "branch" => matches!(scope.as_str(), "branch" | "department"),
                    "department" => scope == "department",
                    _ => false,
                })
            };
            if inside(&snapshot.authorizing_scope_kind) && inside(&actor.scope_kind) {
                Ok(())
            } else {
                Err(scope_forbidden())
            }
        }
        PeopleGrantChange::Revoke { assignment_id, .. } => {
            let row = snapshot
                .assignment(assignment_id)
                .ok_or_else(access_object_unavailable)?;
            let branch = target_branch(snapshot, row);
            let parent = snapshot.authorizing_scope_node_id.as_deref();
            if within_parent(&snapshot.authorizing_scope_kind, parent, row, branch.as_deref())
                && within_parent(&actor.scope_kind, parent, row, branch.as_deref())
            {
                Ok(())
            } else {
                Err(scope_forbidden())
            }
        }
        _ => Ok(()),
    }
}

async fn require_not_self<R: PeopleGrantRepository>(
    repository: &mut R,
    actor: &PeopleGrantActor,
    snapshot: &GrantSnapshot,
    change: &PeopleGrantChange,
) -> Result<(), R::Error> {
    let mut users: Vec<&str> = Vec::new();
    match change {
        PeopleGrantChange::Grant { subject_id, .. } => {
            if let Some(user_id) = snapshot
                .subject(subject_id)
                .and_then(|row| row.user_id.as_deref())
            {
                users.push(user_id);
            }
        }
        PeopleGrantChange::Revoke { assignment_id, .. } => {
            if let Some(row) = snapshot.assignment(assignment_id) {
                users.push(row.user_id.as_str());
            }
        }
        PeopleGrantChange::Role {
            id: Some(role_id), ..
        } => {
            for row in snapshot
                .assignments
                .iter()
                .filter(|row| row.role_id == *role_id)
            {
                let user_id = row.user_id.as_str();
                if !users.contains(&user_id) {
                    users.push(user_id);
                }
            }
        }
        _ => {}
    }
    for user_id in users {
        if user_id == actor.user_id || repository.same_person(actor, user_id).await? {
            return Err(crate::domain::people_grants::self_access_change().into());
        }
    }
    Ok(())
}

/// Validate, fingerprint and persist a reviewed access change.
pub async fn preview_grant_change<R: PeopleGrantRepository>(
    repository: &mut R,
    actor: &PeopleGrantActor,
    catalog: &PermissionCatalog,
    input: Value,
    now: i64,
) -> Result<Value, R::Error> {
    require_scope(actor)?;
    let change = validate_change(
        serde_json::from_value::<PeopleGrantChange>(input).map_err(|_| request_invalid())?,
    )?;
    let permission = change.required_permission();
    if !actor.has(permission) {
        return Err(crate::domain::people_grants::permission_required().into());
    }
    require_current(repository, actor, permission, now).await?;
    let snapshot = repository.snapshot(actor).await?;
    bounded(&snapshot)?;
    validate_snapshot(&snapshot, actor, catalog, &change, now)?;
    require_parent_scope(&snapshot, actor, &change)?;
    require_not_self(repository, actor, &snapshot, &change).await?;
    let change_json = serde_json::to_string(&change).map_err(|_| readback_invalid())?;
    let fingerprint = repository.digest(&snapshot.fingerprint_input()?).await?;
    if !valid_hash(&fingerprint) {
        return Err(readback_invalid().into());
    }
    let summary = preview_summary(&snapshot, &change);
    let expires_at = now + PREVIEW_LIFETIME_MS;
    let plan = GrantPreviewPlan {
        company_id: actor.company_id.clone(),
        actor_id: actor.user_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        session_id: actor.session_id.clone(),
        change_json,
        fingerprint,
        expires_at,
        now,
    };
    let token = repository.commit_preview(actor, &plan).await?;
    if !valid_token(&token) {
        return Err(readback_invalid().into());
    }
    Ok(serde_json::json!({
        "token": token,
        "change": change,
        "summary": summary,
        "affected": [],
        "expiresAt": expires_at,
    }))
}

/// A consumed preview cannot be re-read, so the recorded receipt is the only
/// replay source. The same Idempotency-Key with the same request identity
/// returns the recorded result; any other reuse is a conflict.
fn receipt_value(
    actor: &PeopleGrantActor,
    request_hash: &str,
    receipt: Option<GrantReceipt>,
) -> Result<Option<Value>, BusinessError> {
    let Some(receipt) = receipt else {
        return Ok(None);
    };
    if receipt.request_hash != request_hash
        || receipt.operation != GRANT_APPLY_OPERATION
        || receipt.actor_id != actor.user_id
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
    let parsed: Value =
        serde_json::from_str(&result_json).map_err(|_| readback_invalid())?;
    if parsed["id"].as_str() != Some(receipt.record_id.as_str()) {
        return Err(readback_invalid());
    }
    Ok(Some(parsed))
}

/// Apply exactly one reviewed access change. The preview token is single-use:
/// the row is consumed in the same serializable unit that writes the account,
/// role, assignment, invitation, receipt, audit and outbox records.
pub async fn apply_grant_change<R: PeopleGrantRepository>(
    repository: &mut R,
    actor: &PeopleGrantActor,
    catalog: &PermissionCatalog,
    key: &CommandKey,
    token: &str,
    now: i64,
) -> Result<Value, R::Error> {
    require_scope(actor)?;
    if !valid_token(token) {
        return Err(preview_expired().into());
    }
    let identity = grant_apply_identity(actor, key.as_str(), token);
    let hash = repository.digest(&identity).await?;
    if !valid_hash(&hash) {
        return Err(readback_invalid().into());
    }
    if let Some(prior) = receipt_value(actor, &hash, repository.receipt(key.as_str()).await?)? {
        return Ok(prior);
    }
    let Some(preview) = repository.preview_for_update(actor, token, now).await? else {
        return Err(preview_expired().into());
    };
    let change = validate_change(
        serde_json::from_str::<PeopleGrantChange>(&preview.change_json)
            .map_err(|_| readback_invalid())?,
    )?;
    let permission = change.required_permission();
    if !actor.has(permission) {
        return Err(crate::domain::people_grants::permission_required().into());
    }
    require_current(repository, actor, permission, now).await?;
    let snapshot = repository.snapshot(actor).await?;
    bounded(&snapshot)?;
    let fingerprint = repository.digest(&snapshot.fingerprint_input()?).await?;
    if fingerprint != preview.fingerprint {
        return Err(preview_changed().into());
    }
    validate_snapshot(&snapshot, actor, catalog, &change, now)?;
    require_parent_scope(&snapshot, actor, &change)?;
    require_not_self(repository, actor, &snapshot, &change).await?;
    let plan = apply_plan(&snapshot, &change, token, &hash, now)?;
    let result = repository
        .commit_apply(actor, key.as_str(), &plan, &hash)
        .await?;
    repository.consume_preview(actor, token).await?;
    if result["id"].as_str() != Some(plan.id.as_str()) {
        return Err(readback_invalid().into());
    }
    Ok(result)
}

/// Resolve the concrete write plan for one reviewed change.
fn apply_plan(
    snapshot: &GrantSnapshot,
    change: &PeopleGrantChange,
    token: &str,
    hash: &str,
    now: i64,
) -> Result<GrantApplyPlan, BusinessError> {
    let mut plan = GrantApplyPlan {
        token: token.to_owned(),
        id: change
            .caps_id()
            .map(str::to_owned)
            .unwrap_or_else(|| grant_id(change, hash)),
        subject_id: None,
        subject: None,
        assignment_id: None,
        invitation_id: None,
        role_revision: None,
        valid_until: None,
        scope_kind: None,
        scope_node_id: None,
        expected_version: 0,
        change: change.clone(),
        now,
    };
    match change {
        PeopleGrantChange::Account { .. } => {}
        PeopleGrantChange::Role {
            id,
            expected_version,
            ..
        } => {
            plan.expected_version = *expected_version;
            plan.id = id.clone().unwrap_or(plan.id);
        }
        PeopleGrantChange::Grant {
            subject_id,
            role_id,
            scope_kind,
            scope_node_id,
            valid_until,
            ..
        }
        | PeopleGrantChange::Invite {
            subject_id,
            role_id,
            scope_kind,
            scope_node_id,
            valid_until,
            ..
        } => {
            plan.subject_id = Some(subject_id.clone());
            plan.subject = snapshot.subject(subject_id).cloned();
            plan.valid_until = Some(*valid_until);
            plan.scope_kind = Some(scope_kind.clone());
            plan.scope_node_id = scope_node_id.clone();
            plan.role_revision = snapshot.role(role_id).map(|row| row.revision);
            plan.id = subject_id.clone();
            if matches!(change, PeopleGrantChange::Invite { .. }) {
                plan.invitation_id = Some(invitation_id(change, hash));
            }
        }
        PeopleGrantChange::Revoke {
            assignment_id,
            expected_version,
            ..
        } => {
            plan.id = assignment_id.clone();
            plan.assignment_id = Some(assignment_id.clone());
            plan.expected_version = *expected_version;
        }
    }
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::permission_catalog::permission_catalog;
    use crate::domain::people_grants::{GrantRoleRow, GrantSubjectRow, GrantUnitRow};

    const NOW: i64 = 1_000;

    fn actor(kind: &str, _node: Option<&str>) -> PeopleGrantActor {
        PeopleGrantActor {
            user_id: "actor".into(),
            session_id: "session-1".into(),
            company_id: "company".into(),
            assignment_id: "assignment-actor".into(),
            scope_kind: kind.into(),
            permissions: vec![
                ACCESS_APPLY_PERMISSION.into(),
                ROLE_MANAGE_PERMISSION.into(),
            ],
            platform: false,
            expires_at: 1_000_000,
        }
    }

    fn assignment(id: &str, user_id: &str, kind: &str, node: Option<&str>) -> GrantAssignmentRow {
        GrantAssignmentRow {
            id: id.into(),
            user_id: user_id.into(),
            role_id: "custom_read".into(),
            scope_kind: kind.into(),
            scope_node_id: node.map(str::to_owned),
            valid_until: 900_000,
            version: 1,
            active: true,
        }
    }

    fn snapshot() -> GrantSnapshot {
        GrantSnapshot {
            subjects: vec![GrantSubjectRow {
                id: "subject-1".into(),
                name: "Visitor".into(),
                email: "visitor@example.invalid".into(),
                kind: "external".into(),
                user_id: Some("linked".into()),
                person_id: None,
                organization_id: Some("org-1".into()),
                sponsor_person_id: Some("person-1".into()),
                expires_at: Some(900_000),
                status: "active".into(),
                version: 1,
            }],
            roles: vec![GrantRoleRow {
                id: "custom_read".into(),
                name: "Read".into(),
                revision: 2,
                built_in: false,
                permissions: vec!["module.collaboration.read".into()],
                grantable_permissions: vec![],
                scopes: vec!["holding".into(), "branch".into(), "department".into()],
            }],
            assignments: vec![
                assignment("target-holding", "other", "holding", None),
                assignment("target-branch-1", "other", "branch", Some("branch-1")),
                assignment("target-department-1", "other", "department", Some("department-1")),
                assignment("target-department-2", "other", "department", Some("department-2")),
            ],
            units: vec![
                GrantUnitRow {
                    id: "branch-1".into(),
                    kind: "branch".into(),
                    branch_id: Some("branch-1".into()),
                },
                GrantUnitRow {
                    id: "branch-2".into(),
                    kind: "branch".into(),
                    branch_id: Some("branch-2".into()),
                },
                GrantUnitRow {
                    id: "department-1".into(),
                    kind: "department".into(),
                    branch_id: Some("branch-1".into()),
                },
                GrantUnitRow {
                    id: "department-2".into(),
                    kind: "department".into(),
                    branch_id: Some("branch-2".into()),
                },
            ],
            authorizing_until: 950_000,
            authorizing_scope_kind: "branch".into(),
            authorizing_scope_node_id: Some("branch-1".into()),
            grantable_permissions: vec!["module.collaboration.read".into()],
        }
    }

    struct Fake {
        data: GrantSnapshot,
        same: bool,
        same_calls: usize,
        saved: Option<GrantPreviewRow>,
        committed: bool,
    }

    impl Fake {
        fn new(data: GrantSnapshot) -> Self {
            Self {
                data,
                same: false,
                same_calls: 0,
                saved: None,
                committed: false,
            }
        }
    }

    impl PeopleGrantRepository for Fake {
        type Error = BusinessError;

        fn current_authority<'a>(
            &'a mut self,
            _actor: &'a PeopleGrantActor,
            _permission: &'a str,
            _now: i64,
        ) -> PeopleGrantFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(true) })
        }

        fn digest<'a>(
            &'a mut self,
            _value: &'a str,
        ) -> PeopleGrantFuture<'a, String, Self::Error> {
            Box::pin(async move { Ok("a".repeat(64)) })
        }

        fn snapshot<'a>(
            &'a mut self,
            _actor: &'a PeopleGrantActor,
        ) -> PeopleGrantFuture<'a, GrantSnapshot, Self::Error> {
            Box::pin(async move { Ok(self.data.clone()) })
        }

        fn same_person<'a>(
            &'a mut self,
            _actor: &'a PeopleGrantActor,
            _user_id: &'a str,
        ) -> PeopleGrantFuture<'a, bool, Self::Error> {
            Box::pin(async move {
                self.same_calls += 1;
                Ok(self.same)
            })
        }

        fn receipt<'a>(
            &'a mut self,
            _key: &'a str,
        ) -> PeopleGrantFuture<'a, Option<GrantReceipt>, Self::Error> {
            Box::pin(async move { Ok(None) })
        }

        fn commit_preview<'a>(
            &'a mut self,
            _actor: &'a PeopleGrantActor,
            plan: &'a GrantPreviewPlan,
        ) -> PeopleGrantFuture<'a, String, Self::Error> {
            Box::pin(async move {
                self.saved = Some(GrantPreviewRow {
                    change_json: plan.change_json.clone(),
                    fingerprint: plan.fingerprint.clone(),
                });
                Ok("3f2504e0-4f89-11d3-9a0c-0305e82c3301".into())
            })
        }

        fn preview_for_update<'a>(
            &'a mut self,
            _actor: &'a PeopleGrantActor,
            _token: &'a str,
            _now: i64,
        ) -> PeopleGrantFuture<'a, Option<GrantPreviewRow>, Self::Error> {
            Box::pin(async move { Ok(self.saved.clone()) })
        }

        fn consume_preview<'a>(
            &'a mut self,
            _actor: &'a PeopleGrantActor,
            _token: &'a str,
        ) -> PeopleGrantFuture<'a, (), Self::Error> {
            Box::pin(async move { Ok(()) })
        }

        fn commit_apply<'a>(
            &'a mut self,
            _actor: &'a PeopleGrantActor,
            _key: &'a str,
            plan: &'a GrantApplyPlan,
            _request_hash: &'a str,
        ) -> PeopleGrantFuture<'a, Value, Self::Error> {
            Box::pin(async move {
                self.committed = true;
                Ok(serde_json::json!({"id": plan.id}))
            })
        }
    }

    fn grant() -> PeopleGrantChange {
        PeopleGrantChange::Grant {
            subject_id: "subject-1".into(),
            role_id: "custom_read".into(),
            scope_kind: "branch".into(),
            scope_node_id: Some("branch-1".into()),
            valid_until: 800_000,
            reason: "Grant read access".into(),
        }
    }

    fn revoke(id: &str) -> PeopleGrantChange {
        PeopleGrantChange::Revoke {
            assignment_id: id.into(),
            expected_version: 1,
            reason: "Withdraw access".into(),
        }
    }

    fn role(scopes: Vec<&str>) -> PeopleGrantChange {
        PeopleGrantChange::Role {
            id: None,
            expected_version: 0,
            name: "Scoped role".into(),
            permissions: vec!["module.collaboration.read".into()],
            scopes: scopes.into_iter().map(str::to_owned).collect(),
            reason: "Publish a scoped role".into(),
        }
    }

    async fn preview(
        fake: &mut Fake,
        actor: &PeopleGrantActor,
        change: PeopleGrantChange,
    ) -> Result<Value, BusinessError> {
        preview_grant_change(
            fake,
            actor,
            permission_catalog().unwrap(),
            serde_json::to_value(change).unwrap(),
            NOW,
        )
        .await
    }

    fn code(error: &BusinessError) -> &str {
        error.code
    }

    #[tokio::test]
    async fn branch_actor_revokes_only_within_parent_scope() {
        let mut fake = Fake::new(snapshot());
        let branch = actor("branch", Some("branch-1"));
        assert_eq!(
            code(&preview(&mut fake, &branch, revoke("target-holding"))
                .await
                .unwrap_err()),
            "SCOPE_FORBIDDEN"
        );
        assert_eq!(
            code(&preview(&mut fake, &branch, revoke("target-department-2"))
                .await
                .unwrap_err()),
            "SCOPE_FORBIDDEN"
        );
        preview(&mut fake, &branch, revoke("target-department-1"))
            .await
            .unwrap();
        preview(&mut fake, &branch, revoke("target-branch-1"))
            .await
            .unwrap();
        let mut holding_data = snapshot();
        holding_data.authorizing_scope_kind = "holding".into();
        holding_data.authorizing_scope_node_id = None;
        let mut holding_fake = Fake::new(holding_data);
        let holding = actor("holding", None);
        preview(&mut holding_fake, &holding, revoke("target-holding"))
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn department_actor_revokes_only_own_department() {
        let mut data = snapshot();
        data.authorizing_scope_kind = "department".into();
        data.authorizing_scope_node_id = Some("department-1".into());
        let mut fake = Fake::new(data);
        let department = actor("department", Some("department-1"));
        assert_eq!(
            code(&preview(&mut fake, &department, revoke("target-branch-1"))
                .await
                .unwrap_err()),
            "SCOPE_FORBIDDEN"
        );
        assert_eq!(
            code(&preview(&mut fake, &department, revoke("target-department-2"))
                .await
                .unwrap_err()),
            "SCOPE_FORBIDDEN"
        );
        preview(&mut fake, &department, revoke("target-department-1"))
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn branch_actor_cannot_publish_role_beyond_parent_scope() {
        let mut fake = Fake::new(snapshot());
        let branch = actor("branch", Some("branch-1"));
        assert_eq!(
            code(&preview(&mut fake, &branch, role(vec!["holding"]))
                .await
                .unwrap_err()),
            "SCOPE_FORBIDDEN"
        );
        preview(&mut fake, &branch, role(vec!["branch", "department"]))
            .await
            .unwrap();
        let mut data = snapshot();
        data.authorizing_scope_kind = "department".into();
        data.authorizing_scope_node_id = Some("department-1".into());
        let mut department_fake = Fake::new(data);
        let department = actor("department", Some("department-1"));
        assert_eq!(
            code(&preview(&mut department_fake, &department, role(vec!["branch"]))
                .await
                .unwrap_err()),
            "SCOPE_FORBIDDEN"
        );
        preview(&mut department_fake, &department, role(vec!["department"]))
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn apply_rejects_alias_self_revoke() {
        let mut data = snapshot();
        data.assignments = vec![assignment(
            "target-alias",
            "alias-user",
            "department",
            Some("department-1"),
        )];
        let mut fake = Fake::new(data);
        let branch = actor("branch", Some("branch-1"));
        let reviewed = preview(&mut fake, &branch, revoke("target-alias"))
            .await
            .unwrap();
        let token = reviewed["token"].as_str().unwrap().to_owned();
        fake.same = true;
        let key = CommandKey::new("command-1".to_owned()).unwrap();
        let error = apply_grant_change(
            &mut fake,
            &branch,
            permission_catalog().unwrap(),
            &key,
            &token,
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(code(&error), "SELF_ACCESS_CHANGE");
        assert!(!fake.committed);
    }

    #[tokio::test]
    async fn preview_rejects_role_assigned_to_alias_self() {
        let mut data = snapshot();
        data.assignments = vec![assignment(
            "target-alias",
            "alias-user",
            "department",
            Some("department-1"),
        )];
        let mut fake = Fake::new(data);
        fake.same = true;
        let branch = actor("branch", Some("branch-1"));
        let change = PeopleGrantChange::Role {
            id: Some("custom_read".into()),
            expected_version: 2,
            name: "Read".into(),
            permissions: vec!["module.collaboration.read".into()],
            scopes: vec!["department".into()],
            reason: "Republish the role".into(),
        };
        assert_eq!(
            code(&preview(&mut fake, &branch, change).await.unwrap_err()),
            "SELF_ACCESS_CHANGE"
        );
    }

    #[tokio::test]
    async fn preview_rejects_direct_self_grant() {
        let mut data = snapshot();
        data.subjects[0].user_id = Some("actor".into());
        let mut fake = Fake::new(data);
        let branch = actor("branch", Some("branch-1"));
        assert_eq!(
            code(&preview(&mut fake, &branch, grant()).await.unwrap_err()),
            "SELF_ACCESS_CHANGE"
        );
    }

    #[tokio::test]
    async fn apply_rejects_alias_self_grant() {
        let mut fake = Fake::new(snapshot());
        let branch = actor("branch", Some("branch-1"));
        let reviewed = preview(&mut fake, &branch, grant()).await.unwrap();
        let token = reviewed["token"].as_str().unwrap().to_owned();
        fake.same = true;
        let key = CommandKey::new("command-1".to_owned()).unwrap();
        let error = apply_grant_change(
            &mut fake,
            &branch,
            permission_catalog().unwrap(),
            &key,
            &token,
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(code(&error), "SELF_ACCESS_CHANGE");
        assert!(!fake.committed);
    }

    #[tokio::test]
    async fn role_self_check_deduplicates_assignees() {
        let mut fake = Fake::new(snapshot());
        let branch = actor("branch", Some("branch-1"));
        let change = PeopleGrantChange::Role {
            id: Some("custom_read".into()),
            expected_version: 2,
            name: "Read".into(),
            permissions: vec!["module.collaboration.read".into()],
            scopes: vec!["department".into()],
            reason: "Republish the role".into(),
        };
        preview(&mut fake, &branch, change).await.unwrap();
        assert_eq!(fake.same_calls, 1);
    }
}
