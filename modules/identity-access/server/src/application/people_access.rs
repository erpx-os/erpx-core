//! People relationship preview/apply use cases.
//!
//! Ports supply current authority, the serializable owner transaction, replay,
//! the reviewed snapshot and persisted readback. This layer never opens a
//! transaction or reads an HTTP request.
use crate::domain::people_access::{
    MAX_ORGANIZATIONS, MAX_SUBJECTS, MAX_TEAMS, MAX_UNITS, PREVIEW_LIFETIME_MS, PeopleAccessActor,
    RELATIONSHIP_APPLY_OPERATION, RELATIONSHIP_MANAGE_PERMISSION, RELATIONSHIP_READ_PERMISSION,
    RelationshipApplyPlan, RelationshipChange, RelationshipPreviewPlan, RelationshipPreviewRow,
    RelationshipReceipt, RelationshipSnapshot, access_object_changed, access_object_unavailable,
    idempotency_conflict, preview_changed, preview_expired, preview_summary, protected_account,
    readback_invalid, relationship_apply_identity, relationship_id, self_access_change,
    source_invalid, sponsor_unavailable, valid_token, validate_change, validate_snapshot,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey};
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;

pub type PeopleAccessFuture<'a, T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait PeopleRelationshipRepository {
    type Error: From<BusinessError>;

    fn current_authority<'a>(
        &'a mut self,
        actor: &'a PeopleAccessActor,
        permission: &'a str,
        now: i64,
    ) -> PeopleAccessFuture<'a, bool, Self::Error>;
    fn digest<'a>(&'a mut self, value: &'a str) -> PeopleAccessFuture<'a, String, Self::Error>;
    fn snapshot<'a>(
        &'a mut self,
        actor: &'a PeopleAccessActor,
    ) -> PeopleAccessFuture<'a, RelationshipSnapshot, Self::Error>;
    /// Render snapshot for the Company-scoped GET: the classified subject
    /// projection (`subjects`, `organizations`, `teams`, `units`) plus
    /// `canManage`. Grants, roles, permissions, assignments and
    /// `authorizingUntil` never leave through this port.
    fn relationships_snapshot<'a>(
        &'a mut self,
        actor: &'a PeopleAccessActor,
        now: i64,
    ) -> PeopleAccessFuture<'a, Value, Self::Error>;
    fn active_employee<'a>(
        &'a mut self,
        actor: &'a PeopleAccessActor,
        person_id: &'a str,
    ) -> PeopleAccessFuture<'a, bool, Self::Error>;
    fn same_person_subject<'a>(
        &'a mut self,
        actor: &'a PeopleAccessActor,
        user_id: Option<&'a str>,
        person_id: Option<&'a str>,
    ) -> PeopleAccessFuture<'a, bool, Self::Error>;
    fn protected_account<'a>(
        &'a mut self,
        actor: &'a PeopleAccessActor,
        user_id: &'a str,
    ) -> PeopleAccessFuture<'a, bool, Self::Error>;
    fn receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> PeopleAccessFuture<'a, Option<RelationshipReceipt>, Self::Error>;
    fn commit_preview<'a>(
        &'a mut self,
        actor: &'a PeopleAccessActor,
        plan: &'a RelationshipPreviewPlan,
    ) -> PeopleAccessFuture<'a, String, Self::Error>;
    fn preview_for_update<'a>(
        &'a mut self,
        actor: &'a PeopleAccessActor,
        token: &'a str,
        now: i64,
    ) -> PeopleAccessFuture<'a, Option<RelationshipPreviewRow>, Self::Error>;
    fn consume_preview<'a>(
        &'a mut self,
        actor: &'a PeopleAccessActor,
        token: &'a str,
    ) -> PeopleAccessFuture<'a, (), Self::Error>;
    fn commit_apply<'a>(
        &'a mut self,
        actor: &'a PeopleAccessActor,
        key: &'a str,
        plan: &'a RelationshipApplyPlan,
        request_hash: &'a str,
    ) -> PeopleAccessFuture<'a, Value, Self::Error>;
}

fn valid_hash(hash: &str) -> bool {
    hash.chars().count() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Bound the reviewed source so a preview cannot fingerprint an unbounded scan.
fn bounded(snapshot: &RelationshipSnapshot) -> Result<(), BusinessError> {
    if snapshot.organizations.len() > MAX_ORGANIZATIONS
        || snapshot.teams.len() > MAX_TEAMS
        || snapshot.subjects.len() > MAX_SUBJECTS
        || snapshot.units.len() > MAX_UNITS
    {
        return Err(source_invalid());
    }
    Ok(())
}

async fn require_current<R: PeopleRelationshipRepository>(
    repository: &mut R,
    actor: &PeopleAccessActor,
    permission: &str,
    now: i64,
) -> Result<(), R::Error> {
    if !repository.current_authority(actor, permission, now).await? {
        return Err(access_object_changed().into());
    }
    Ok(())
}

/// Exact render keys of the relationships-only snapshot, matching the
/// TypeScript `relationshipsOnly` projection.
const RENDER_KEYS: [&str; 5] = ["subjects", "organizations", "teams", "units", "canManage"];

fn valid_render(value: &Value) -> bool {
    let Some(object) = value.as_object() else {
        return false;
    };
    object.len() == RENDER_KEYS.len()
        && RENDER_KEYS.iter().all(|key| object.contains_key(*key))
        && ["subjects", "organizations", "teams", "units"]
            .iter()
            .all(|key| object.get(*key).is_some_and(Value::is_array))
        && object.get("canManage").is_some_and(Value::is_boolean)
}

/// Company-scoped relationships render snapshot (the native GET). Requires
/// the read permission only; `canManage` reports the separate manage
/// permission without granting it.
pub async fn relationships_snapshot<R: PeopleRelationshipRepository>(
    repository: &mut R,
    actor: &PeopleAccessActor,
    now: i64,
) -> Result<Value, R::Error> {
    actor.require(RELATIONSHIP_READ_PERMISSION, now)?;
    require_current(repository, actor, RELATIONSHIP_READ_PERMISSION, now).await?;
    let snapshot = repository.relationships_snapshot(actor, now).await?;
    if !valid_render(&snapshot) {
        return Err(readback_invalid().into());
    }
    Ok(snapshot)
}

/// Relationship-specific guards: an external sponsor must be an active
/// employee, and an administrator may not edit their own or a protected
/// recovery relationship.
async fn guard_subject<R: PeopleRelationshipRepository>(
    repository: &mut R,
    actor: &PeopleAccessActor,
    change: &RelationshipChange,
    snapshot: &RelationshipSnapshot,
) -> Result<(), R::Error> {
    let RelationshipChange::Subject {
        id,
        sponsor_person_id,
        ..
    } = change
    else {
        return Ok(());
    };
    if let Some(person_id) = sponsor_person_id
        && !repository.active_employee(actor, person_id).await?
    {
        return Err(sponsor_unavailable().into());
    }
    let Some(existing) = id
        .as_deref()
        .map(|id| {
            snapshot
                .subjects
                .iter()
                .find(|row| row.id == id)
                .ok_or_else(access_object_unavailable)
        })
        .transpose()?
    else {
        return Ok(());
    };
    let user_id = existing.user_id.as_deref();
    if repository
        .same_person_subject(actor, user_id, existing.person_id.as_deref())
        .await?
    {
        return Err(self_access_change().into());
    }
    if let Some(user_id) = user_id
        && repository.protected_account(actor, user_id).await?
    {
        return Err(protected_account().into());
    }
    Ok(())
}

/// Validate, fingerprint and persist a reviewed relationship change. The token
/// is generated by the owner adapter and bound to this actor, assignment,
/// session and snapshot.
pub async fn preview_relationship<R: PeopleRelationshipRepository>(
    repository: &mut R,
    actor: &PeopleAccessActor,
    input: Value,
    now: i64,
) -> Result<Value, R::Error> {
    actor.require(RELATIONSHIP_MANAGE_PERMISSION, now)?;
    let change = validate_change(
        serde_json::from_value::<RelationshipChange>(input)
            .map_err(|_| crate::domain::people_access::request_invalid())?,
    )?;
    require_current(repository, actor, RELATIONSHIP_MANAGE_PERMISSION, now).await?;
    let snapshot = repository.snapshot(actor).await?;
    bounded(&snapshot)?;
    validate_snapshot(&snapshot, &change)?;
    guard_subject(repository, actor, &change, &snapshot).await?;
    let change_json = serde_json::to_string(&change).map_err(|_| readback_invalid())?;
    let fingerprint = repository.digest(&snapshot.fingerprint_input()?).await?;
    if !valid_hash(&fingerprint) {
        return Err(readback_invalid().into());
    }
    let expires_at = now + PREVIEW_LIFETIME_MS;
    let plan = RelationshipPreviewPlan {
        company_id: actor.company_id.as_str().to_owned(),
        actor_id: actor.user_id.as_str().to_owned(),
        assignment_id: actor.assignment_id.as_str().to_owned(),
        session_id: actor.session_id.as_str().to_owned(),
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
        "summary": preview_summary(&change),
        "affected": [],
        "expiresAt": expires_at,
    }))
}

/// A consumed preview cannot be re-read, so the recorded receipt is the only
/// replay source. The same Idempotency-Key with the same request identity
/// returns the recorded result; any other reuse is a conflict.
fn receipt_value(
    actor: &PeopleAccessActor,
    request_hash: &str,
    receipt: Option<RelationshipReceipt>,
) -> Result<Option<Value>, BusinessError> {
    let Some(receipt) = receipt else {
        return Ok(None);
    };
    if receipt.request_hash != request_hash
        || receipt.operation != RELATIONSHIP_APPLY_OPERATION
        || receipt.actor_id != actor.user_id.as_str()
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

/// Apply exactly one reviewed relationship change. The preview token is
/// single-use: the row is consumed inside the same serializable unit that
/// writes the relationship, receipt, audit and outbox records.
pub async fn apply_relationship<R: PeopleRelationshipRepository>(
    repository: &mut R,
    actor: &PeopleAccessActor,
    key: &CommandKey,
    token: &str,
    now: i64,
) -> Result<Value, R::Error> {
    actor.require(RELATIONSHIP_MANAGE_PERMISSION, now)?;
    if !valid_token(token) {
        return Err(preview_expired().into());
    }
    require_current(repository, actor, RELATIONSHIP_MANAGE_PERMISSION, now).await?;
    let identity = relationship_apply_identity(actor, key.as_str(), token);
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
        serde_json::from_str::<RelationshipChange>(&preview.change_json)
            .map_err(|_| readback_invalid())?,
    )?;
    let id = change
        .id()
        .map(str::to_owned)
        .unwrap_or_else(|| relationship_id(&change, &hash));
    let snapshot = repository.snapshot(actor).await?;
    bounded(&snapshot)?;
    let fingerprint = repository.digest(&snapshot.fingerprint_input()?).await?;
    if fingerprint != preview.fingerprint {
        return Err(preview_changed().into());
    }
    validate_snapshot(&snapshot, &change)?;
    guard_subject(repository, actor, &change, &snapshot).await?;
    let retained = change
        .id()
        .and_then(|id| snapshot.subjects.iter().find(|row| row.id == id));
    let expected_version = change.expected_version();
    let plan = RelationshipApplyPlan {
        token: token.to_owned(),
        id: id.clone(),
        change: change.clone(),
        expected_version,
        resulting_version: expected_version + 1,
        retained_user_id: retained.and_then(|row| row.user_id.clone()),
        retained_person_id: retained.and_then(|row| row.person_id.clone()),
        now,
    };
    let result = repository
        .commit_apply(actor, key.as_str(), &plan, &hash)
        .await?;
    repository.consume_preview(actor, token).await?;
    if result["id"].as_str() != Some(id.as_str())
        || result["version"].as_i64() != Some(expected_version + 1)
    {
        return Err(readback_invalid().into());
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::{
        PeopleAccessActor, PeopleAccessFuture, PeopleRelationshipRepository, apply_relationship,
        preview_relationship, relationships_snapshot,
    };
    use crate::domain::people_access::{
        OrganizationRow, PREVIEW_LIFETIME_MS, RELATIONSHIP_APPLY_OPERATION, RelationshipApplyPlan,
        RelationshipChange, RelationshipPreviewRow, RelationshipReceipt, RelationshipSnapshot,
        SubjectRow, TeamRow, UnitRow, relationship_apply_result, valid_token,
    };
    use erpx_platform_shared_server::public::{
        AssignmentId, BusinessError, CommandKey, CompanyId, HoldingId, RecordId, UserId,
    };
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};
    use std::collections::{BTreeMap, BTreeSet};

    const NOW: i64 = 5_000;

    fn actor(permissions: &[&str]) -> PeopleAccessActor {
        PeopleAccessActor {
            user_id: UserId::new("actor").unwrap(),
            session_id: RecordId::new("session-1").unwrap(),
            holding_id: HoldingId::new("h001").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            assignment_id: AssignmentId::new("assignment-1").unwrap(),
            scope_kind: "holding".into(),
            permissions: permissions.iter().map(|v| (*v).to_owned()).collect(),
            platform: false,
            expires_at: 1_000_000,
        }
    }

    fn snapshot() -> RelationshipSnapshot {
        RelationshipSnapshot {
            organizations: vec![
                OrganizationRow {
                    id: "org-1".into(),
                    name: "Vendor".into(),
                    kind: "organization".into(),
                    version: 1,
                },
                OrganizationRow {
                    id: "org-2".into(),
                    name: "Other".into(),
                    kind: "independent".into(),
                    version: 1,
                },
            ],
            teams: vec![
                TeamRow {
                    id: "team-1".into(),
                    name: "Support".into(),
                    organization_id: "org-1".into(),
                    department_id: Some("dept-1".into()),
                    version: 1,
                },
                TeamRow {
                    id: "team-2".into(),
                    name: "Other team".into(),
                    organization_id: "org-2".into(),
                    department_id: None,
                    version: 1,
                },
            ],
            subjects: vec![],
            units: vec![UnitRow {
                id: "dept-1".into(),
                name: "Operations".into(),
                kind: "department".into(),
                branch_id: Some("branch-1".into()),
            }],
            authorizing_until: 9_999_999,
        }
    }

    fn render() -> Value {
        json!({
            "subjects": [{"id": "employee:person-1", "kind": "internal", "classification": "employee"}],
            "organizations": [{"id": "org-1", "name": "Vendor", "kind": "organization", "version": 1}],
            "teams": [{"id": "team-1", "name": "Support", "organizationId": "org-1", "departmentId": "dept-1", "version": 1}],
            "units": [{"id": "dept-1", "name": "Operations", "kind": "department", "branchId": "branch-1"}],
            "canManage": false,
        })
    }

    struct Fake {
        authority: bool,
        snapshot: RelationshipSnapshot,
        render: Value,
        previews: BTreeMap<String, (RelationshipPreviewRow, i64)>,
        receipts: BTreeMap<String, RelationshipReceipt>,
        employees: BTreeSet<String>,
        counter: u64,
    }

    impl Fake {
        fn new() -> Self {
            Self {
                authority: true,
                snapshot: snapshot(),
                render: render(),
                previews: BTreeMap::new(),
                receipts: BTreeMap::new(),
                employees: BTreeSet::new(),
                counter: 0,
            }
        }
    }

    impl PeopleRelationshipRepository for Fake {
        type Error = BusinessError;

        fn current_authority<'a>(
            &'a mut self,
            _actor: &'a PeopleAccessActor,
            _permission: &'a str,
            _now: i64,
        ) -> PeopleAccessFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(self.authority) })
        }

        fn digest<'a>(&'a mut self, value: &'a str) -> PeopleAccessFuture<'a, String, Self::Error> {
            Box::pin(async move { Ok(hex::encode(Sha256::digest(value.as_bytes()))) })
        }

        fn snapshot<'a>(
            &'a mut self,
            _actor: &'a PeopleAccessActor,
        ) -> PeopleAccessFuture<'a, RelationshipSnapshot, Self::Error> {
            Box::pin(async move { Ok(self.snapshot.clone()) })
        }

        fn relationships_snapshot<'a>(
            &'a mut self,
            _actor: &'a PeopleAccessActor,
            _now: i64,
        ) -> PeopleAccessFuture<'a, Value, Self::Error> {
            Box::pin(async move { Ok(self.render.clone()) })
        }

        fn active_employee<'a>(
            &'a mut self,
            _actor: &'a PeopleAccessActor,
            person_id: &'a str,
        ) -> PeopleAccessFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(self.employees.contains(person_id)) })
        }

        fn same_person_subject<'a>(
            &'a mut self,
            _actor: &'a PeopleAccessActor,
            _user_id: Option<&'a str>,
            _person_id: Option<&'a str>,
        ) -> PeopleAccessFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(false) })
        }

        fn protected_account<'a>(
            &'a mut self,
            _actor: &'a PeopleAccessActor,
            _user_id: &'a str,
        ) -> PeopleAccessFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(false) })
        }

        fn receipt<'a>(
            &'a mut self,
            key: &'a str,
        ) -> PeopleAccessFuture<'a, Option<RelationshipReceipt>, Self::Error> {
            Box::pin(async move { Ok(self.receipts.get(key).cloned()) })
        }

        fn commit_preview<'a>(
            &'a mut self,
            _actor: &'a PeopleAccessActor,
            plan: &'a crate::domain::people_access::RelationshipPreviewPlan,
        ) -> PeopleAccessFuture<'a, String, Self::Error> {
            Box::pin(async move {
                self.counter += 1;
                let token = format!("00000000-0000-4000-8000-{:012}", self.counter);
                self.previews.insert(
                    token.clone(),
                    (
                        RelationshipPreviewRow {
                            change_json: plan.change_json.clone(),
                            fingerprint: plan.fingerprint.clone(),
                        },
                        plan.expires_at,
                    ),
                );
                Ok(token)
            })
        }

        fn preview_for_update<'a>(
            &'a mut self,
            _actor: &'a PeopleAccessActor,
            token: &'a str,
            now: i64,
        ) -> PeopleAccessFuture<'a, Option<RelationshipPreviewRow>, Self::Error> {
            Box::pin(async move {
                Ok(self
                    .previews
                    .get(token)
                    .filter(|(_, expires_at)| *expires_at > now)
                    .map(|(row, _)| row.clone()))
            })
        }

        fn consume_preview<'a>(
            &'a mut self,
            _actor: &'a PeopleAccessActor,
            token: &'a str,
        ) -> PeopleAccessFuture<'a, (), Self::Error> {
            Box::pin(async move {
                self.previews.remove(token);
                Ok(())
            })
        }

        fn commit_apply<'a>(
            &'a mut self,
            actor: &'a PeopleAccessActor,
            key: &'a str,
            plan: &'a RelationshipApplyPlan,
            request_hash: &'a str,
        ) -> PeopleAccessFuture<'a, Value, Self::Error> {
            Box::pin(async move {
                let result =
                    relationship_apply_result(&plan.id, plan.resulting_version, &plan.change)?;
                self.receipts.insert(
                    key.to_owned(),
                    RelationshipReceipt {
                        request_hash: request_hash.to_owned(),
                        operation: RELATIONSHIP_APPLY_OPERATION.into(),
                        actor_id: actor.user_id.as_str().to_owned(),
                        record_id: plan.id.clone(),
                        result_json: Some(result.to_string()),
                        authority_json: actor.authority_json(),
                    },
                );
                match &plan.change {
                    RelationshipChange::Organization { name, kind, .. } => {
                        self.snapshot.organizations.push(OrganizationRow {
                            id: plan.id.clone(),
                            name: name.clone(),
                            kind: kind.clone(),
                            version: plan.resulting_version,
                        });
                    }
                    RelationshipChange::Team {
                        name,
                        organization_id,
                        department_id,
                        ..
                    } => {
                        self.snapshot.teams.push(TeamRow {
                            id: plan.id.clone(),
                            name: name.clone(),
                            organization_id: organization_id.clone(),
                            department_id: department_id.clone(),
                            version: plan.resulting_version,
                        });
                    }
                    RelationshipChange::Subject {
                        name,
                        email,
                        organization_id,
                        team_id,
                        sponsor_person_id,
                        expires_at,
                        status,
                        ..
                    } => {
                        self.snapshot.subjects.push(SubjectRow {
                            id: plan.id.clone(),
                            name: name.clone(),
                            email: email.clone(),
                            kind: "external".into(),
                            user_id: plan.retained_user_id.clone(),
                            person_id: plan.retained_person_id.clone(),
                            organization_id: Some(organization_id.clone()),
                            team_id: team_id.clone(),
                            sponsor_person_id: sponsor_person_id.clone(),
                            expires_at: *expires_at,
                            status: status.clone(),
                            version: plan.resulting_version,
                        });
                    }
                }
                Ok(result)
            })
        }
    }

    fn organization_change() -> Value {
        json!({
            "operation": "organization",
            "expectedVersion": 0,
            "name": "Partner",
            "kind": "independent",
            "reason": "Record the contractor relationship",
        })
    }

    #[tokio::test]
    async fn snapshot_read_only_actor_gets_relationships_render_without_grants() {
        let mut fake = Fake::new();
        let reader = actor(&["people.relationships.read"]);
        let data = relationships_snapshot(&mut fake, &reader, NOW)
            .await
            .unwrap();
        let object = data.as_object().unwrap();
        assert_eq!(object.len(), 5);
        for key in ["subjects", "organizations", "teams", "units", "canManage"] {
            assert!(object.contains_key(key), "missing {key}");
        }
        for key in ["roles", "permissions", "assignments", "authorizingUntil"] {
            assert!(!object.contains_key(key), "leaked {key}");
        }
        assert_eq!(data["canManage"], json!(false));
        assert_eq!(data["subjects"][0]["id"], "employee:person-1");
    }

    #[tokio::test]
    async fn snapshot_requires_read_permission_company_scope_and_current_authority() {
        let mut fake = Fake::new();
        let manage_only = actor(&["people.relationships.manage"]);
        let error = relationships_snapshot(&mut fake, &manage_only, NOW)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PERMISSION_REQUIRED");

        let mut fake = Fake::new();
        let mut platform = actor(&["people.relationships.read"]);
        platform.platform = true;
        let error = relationships_snapshot(&mut fake, &platform, NOW)
            .await
            .unwrap_err();
        assert_eq!(error.code, "COMPANY_SCOPE_REQUIRED");

        let mut fake = Fake::new();
        let mut expired = actor(&["people.relationships.read"]);
        expired.expires_at = NOW;
        let error = relationships_snapshot(&mut fake, &expired, NOW)
            .await
            .unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");

        let mut fake = Fake::new();
        fake.authority = false;
        let reader = actor(&["people.relationships.read"]);
        let error = relationships_snapshot(&mut fake, &reader, NOW)
            .await
            .unwrap_err();
        assert_eq!(error.code, "ACCESS_OBJECT_CHANGED");
    }

    #[tokio::test]
    async fn snapshot_rejects_render_with_grant_keys() {
        let mut fake = Fake::new();
        fake.render["roles"] = json!([]);
        let reader = actor(&["people.relationships.read"]);
        let error = relationships_snapshot(&mut fake, &reader, NOW)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PEOPLE_ACCESS_READBACK_INVALID");
    }

    #[tokio::test]
    async fn preview_then_apply_and_idempotent_replay() {
        let mut fake = Fake::new();
        let manager = actor(&["people.relationships.manage"]);
        let reviewed = preview_relationship(&mut fake, &manager, organization_change(), NOW)
            .await
            .unwrap();
        let token = reviewed["token"].as_str().unwrap().to_owned();
        assert!(valid_token(&token));
        assert_eq!(reviewed["summary"], "organization: Partner");
        assert_eq!(reviewed["affected"], json!([]));
        assert_eq!(reviewed["expiresAt"], NOW + PREVIEW_LIFETIME_MS);
        assert_eq!(reviewed["change"]["operation"], "organization");

        let key = CommandKey::new("apply-key-1").unwrap();
        let applied = apply_relationship(&mut fake, &manager, &key, &token, NOW)
            .await
            .unwrap();
        assert!(
            applied["id"]
                .as_str()
                .unwrap()
                .starts_with("iam-organization-")
        );
        assert_eq!(applied["version"], 1);
        assert_eq!(applied["change"]["operation"], "organization");

        let replayed = apply_relationship(&mut fake, &manager, &key, &token, NOW)
            .await
            .unwrap();
        assert_eq!(replayed, applied);

        let other_key = CommandKey::new("apply-key-2").unwrap();
        let error = apply_relationship(&mut fake, &manager, &other_key, &token, NOW)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PREVIEW_EXPIRED");
    }

    #[tokio::test]
    async fn apply_rejects_when_snapshot_changed_since_preview() {
        let mut fake = Fake::new();
        let manager = actor(&["people.relationships.manage"]);
        let reviewed = preview_relationship(&mut fake, &manager, organization_change(), NOW)
            .await
            .unwrap();
        let token = reviewed["token"].as_str().unwrap().to_owned();
        fake.snapshot.organizations.push(OrganizationRow {
            id: "org-3".into(),
            name: "Changed".into(),
            kind: "organization".into(),
            version: 1,
        });
        let key = CommandKey::new("apply-key-9").unwrap();
        let error = apply_relationship(&mut fake, &manager, &key, &token, NOW)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PREVIEW_CHANGED");
    }

    #[tokio::test]
    async fn preview_rejects_team_mismatch_stale_version_and_bad_token() {
        let mut fake = Fake::new();
        let manager = actor(&["people.relationships.manage"]);
        let subject = json!({
            "operation": "subject",
            "expectedVersion": 0,
            "name": "External technician",
            "email": "tech@example.test",
            "organizationId": "org-1",
            "teamId": "team-2",
            "sponsorPersonId": null,
            "expiresAt": null,
            "status": "active",
            "reason": "Record the contractor relationship",
        });
        let error = preview_relationship(&mut fake, &manager, subject, NOW)
            .await
            .unwrap_err();
        assert_eq!(error.code, "TEAM_ORGANIZATION_MISMATCH");

        let mut fake = Fake::new();
        let stale = json!({
            "operation": "organization",
            "id": "org-1",
            "expectedVersion": 7,
            "name": "Vendor renamed",
            "kind": "organization",
            "reason": "Record the contractor relationship",
        });
        let error = preview_relationship(&mut fake, &manager, stale, NOW)
            .await
            .unwrap_err();
        assert_eq!(error.code, "ACCESS_OBJECT_CHANGED");

        let mut fake = Fake::new();
        let key = CommandKey::new("apply-key-3").unwrap();
        let error = apply_relationship(&mut fake, &manager, &key, "not-a-token", NOW)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PREVIEW_EXPIRED");
    }
}
