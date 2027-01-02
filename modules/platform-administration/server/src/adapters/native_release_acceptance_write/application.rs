//! Owner transaction ports and use cases for the native release-acceptance
//! writes. No SQL and no transport here. The orchestration mirrors the
//! retained `createReleaseAcceptanceApplication` exactly: reviewer authority,
//! command replay, current-input comparison, independent-review and
//! superseded checks, then the owner write. Attachment preparation for the
//! evidence bind belongs to the files owner (composition port), as in the
//! native system-evidence bind. Release *reads* stay in
//! `native_release_acceptance_read`; status assembly over them is unchanged.

use crate::public::native_release_acceptance_read::{
    ReleaseAcceptanceRead, ReleaseAcceptanceReadFuture, ReleaseEvidenceRow, ReleaseInputFacts,
    ReleaseReviewRow, ReleaseRow, source_invalid,
};
use crate::adapters::native_release_acceptance_write::domain::{
    EvidenceBindInput, ReleaseAcceptanceActor, ReviewInput, RevokeInput, SubmitInput,
    build_required, company_workspace_required, criterion_permission, criterion_scope,
    idempotency_conflict, independent_review_required, inputs_changed, not_found, parse_scope,
    require_reviewer, review_assignment_required, stale_version, superseded,
};
use crate::adapters::release_predicate::ReleaseScopeVersion;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{future::Future, pin::Pin};

pub type ReleaseAcceptanceWriteFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub const OP_SUBMIT: &str = "release.acceptance.submit";
pub const OP_REVIEW: &str = "release.acceptance.review";
pub const OP_REVOKE: &str = "release.acceptance.revoke";
pub const OP_EVIDENCE: &str = "release.acceptance.evidence.bind";

/// Current inputs (`currentReleaseInputs`) resolved from the read facts.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReleaseInputs {
    pub scope: ReleaseScopeVersion,
    pub software_version: String,
    pub configuration_revision: i64,
    pub setup_version: i64,
    pub setup_accepted: bool,
    pub establishment_count: i64,
    pub currency_compatible: bool,
}

/// `inputBlockers(row, inputs)` from the retained domain module.
pub fn input_blockers(row: &ReleaseRow, inputs: &ReleaseInputs) -> Vec<&'static str> {
    let mut blockers = Vec::new();
    if row.revoked_at.is_some() {
        blockers.push("Release acceptance was revoked.");
    }
    if inputs.software_version == "unbuilt" {
        blockers.push("Use an isolated production release build for release acceptance.");
    }
    if row.scope_version != inputs.scope.version() {
        blockers.push("The release scope changed.");
    }
    if row.software_version != inputs.software_version {
        blockers.push("The software build changed.");
    }
    if row.configuration_revision != inputs.configuration_revision {
        blockers.push("Material Company configuration changed.");
    }
    if !inputs.setup_accepted || row.setup_version != inputs.setup_version {
        blockers.push("Company setup needs current independent acceptance.");
    }
    if inputs.scope == ReleaseScopeVersion::Production && inputs.establishment_count != 1 {
        blockers.push("This release requires exactly one active establishment.");
    }
    if !inputs.currency_compatible {
        blockers.push("Company settings must use THB and Thai payroll jurisdiction.");
    }
    blockers
}

pub struct CommitEvidence<'a> {
    pub actor: &'a ReleaseAcceptanceActor,
    pub key: &'a str,
    pub release_id: &'a str,
    pub raw: &'a Value,
    pub version: i64,
    pub manifest: Value,
    pub now: i64,
}

/// One owner transaction's ports. `&mut self` keeps the replay lookup, reads,
/// lock and writes on the same connection/unit, as in the retained
/// transaction. Each write port also stores the command receipt the retained
/// `executeReleaseCommand` ledger wrote, so replay is durable.
pub trait ReleaseAcceptanceWritePorts {
    fn authorize<'a>(
        &'a mut self,
        actor: &'a ReleaseAcceptanceActor,
        permission: &'a str,
    ) -> ReleaseAcceptanceWriteFuture<'a, ()>;

    fn replay<'a>(
        &'a mut self,
        actor: &'a ReleaseAcceptanceActor,
        key: &'a str,
        operation: &str,
        record_id: &str,
        input: &'a Value,
    ) -> ReleaseAcceptanceWriteFuture<'a, Option<Value>>;

    fn input_facts<'a>(
        &'a mut self,
        actor: &'a ReleaseAcceptanceActor,
        scope: ReleaseScopeVersion,
    ) -> ReleaseAcceptanceWriteFuture<'a, ReleaseInputFacts>;

    fn row<'a>(
        &'a mut self,
        actor: &'a ReleaseAcceptanceActor,
        release_id: Option<&'a str>,
        scope: ReleaseScopeVersion,
    ) -> ReleaseAcceptanceWriteFuture<'a, Option<ReleaseRow>>;

    fn latest<'a>(
        &'a mut self,
        actor: &'a ReleaseAcceptanceActor,
        scope: ReleaseScopeVersion,
    ) -> ReleaseAcceptanceWriteFuture<'a, Option<String>>;

    fn evidence_row<'a>(
        &'a mut self,
        actor: &'a ReleaseAcceptanceActor,
        release_id: &'a str,
    ) -> ReleaseAcceptanceWriteFuture<'a, Option<ReleaseEvidenceRow>>;

    #[allow(clippy::too_many_arguments)]
    fn submit_write<'a>(
        &'a mut self,
        actor: &'a ReleaseAcceptanceActor,
        key: &'a str,
        raw: &'a Value,
        input: &'a SubmitInput,
        release_id: &'a str,
        evidence_json: &'a str,
        digest: &'a str,
        now: i64,
    ) -> ReleaseAcceptanceWriteFuture<'a, Value>;

    #[allow(clippy::too_many_arguments)]
    fn review_write<'a>(
        &'a mut self,
        actor: &'a ReleaseAcceptanceActor,
        key: &'a str,
        release_id: &'a str,
        raw: &'a Value,
        input: &'a ReviewInput,
        permission: &'a str,
        version: i64,
        now: i64,
    ) -> ReleaseAcceptanceWriteFuture<'a, Value>;

    fn revoke_write<'a>(
        &'a mut self,
        actor: &'a ReleaseAcceptanceActor,
        key: &'a str,
        release_id: &'a str,
        raw: &'a Value,
        version: i64,
        now: i64,
    ) -> ReleaseAcceptanceWriteFuture<'a, Value>;

    fn prepare_evidence<'a>(
        &'a mut self,
        actor: &'a ReleaseAcceptanceActor,
        key: &'a str,
        release_id: &'a str,
        input: &'a EvidenceBindInput,
        version: i64,
    ) -> ReleaseAcceptanceWriteFuture<'a, Value>;

    fn commit_evidence<'a>(
        &'a mut self,
        request: CommitEvidence<'a>,
    ) -> ReleaseAcceptanceWriteFuture<'a, Value>;
}

/// Default authorize port for adapters holding only the actor facts.
pub fn authorize(actor: &ReleaseAcceptanceActor, permission: &str) -> Result<(), BusinessError> {
    require_reviewer(actor, permission)
}

/// The retained receipt fingerprint over the actor facts this owner holds,
/// the operation, the record and the parsed input. A stored receipt whose
/// fingerprint differs is `IDEMPOTENCY_CONFLICT`, as in `replayCommand`.
pub fn fingerprint(
    actor: &ReleaseAcceptanceActor,
    operation: &str,
    record_id: &str,
    input: &Value,
) -> String {
    let canonical = json!({
        "userId": actor.user_id,
        "assignmentId": actor.assignment_id,
        "companyId": actor.company_id,
        "operation": operation,
        "recordId": record_id,
        "input": input,
    })
    .to_string();
    hex::encode(Sha256::digest(canonical.as_bytes()))
}

fn inputs_from_facts(
    actor: &ReleaseAcceptanceActor,
    scope: ReleaseScopeVersion,
    facts: ReleaseInputFacts,
) -> ReleaseInputs {
    ReleaseInputs {
        scope,
        software_version: actor.software_version.clone(),
        configuration_revision: facts.revision.map(|fact| fact.revision).unwrap_or(0),
        setup_version: facts.setup.as_ref().map(|fact| fact.version).unwrap_or(0),
        setup_accepted: facts.setup.as_ref().is_some_and(|fact| fact.status == "accepted"),
        establishment_count: facts.branches.map(|fact| fact.count).unwrap_or(0),
        currency_compatible: scope == ReleaseScopeVersion::Legal
            || facts.currency.as_ref().is_some_and(|fact| fact.compatible),
    }
}

async fn current_inputs<P: ReleaseAcceptanceWritePorts + ?Sized>(
    ports: &mut P,
    actor: &ReleaseAcceptanceActor,
    scope: ReleaseScopeVersion,
) -> Result<ReleaseInputs, BusinessError> {
    let facts = ports.input_facts(actor, scope).await?;
    Ok(inputs_from_facts(actor, scope, facts))
}

/// Retained `submitReleaseAcceptance`. Returns `{id, version: 1, state}`.
pub async fn submit_release_acceptance<P: ReleaseAcceptanceWritePorts + ?Sized>(
    ports: &mut P,
    actor: &ReleaseAcceptanceActor,
    raw: &Value,
    key: &str,
    new_release_id: &str,
    now: i64,
) -> Result<Value, BusinessError> {
    ports.authorize(actor, "organization.manage").await?;
    let input = SubmitInput::parse(raw)?;
    if let Some(prior) = ports
        .replay(actor, key, OP_SUBMIT, &actor.company_id, raw)
        .await?
    {
        return Ok(prior);
    }
    let current = current_inputs(ports, actor, input.scope).await?;
    if current.software_version == "unbuilt" {
        return Err(build_required());
    }
    if input.software_version != current.software_version
        || input.expected_configuration_revision != current.configuration_revision
        || input.expected_setup_version != current.setup_version
        || !current.setup_accepted
        || (input.scope == ReleaseScopeVersion::Production && current.establishment_count != 1)
        || !current.currency_compatible
    {
        return Err(inputs_changed());
    }
    let evidence_json = input.evidence_json();
    let digest = hex::encode(Sha256::digest(evidence_json.as_bytes()));
    ports
        .submit_write(actor, key, raw, &input, new_release_id, &evidence_json, &digest, now)
        .await
}

/// Retained `reviewReleaseAcceptance`. Returns
/// `{id, version, criterionId, state}`.
pub async fn review_release_acceptance<P: ReleaseAcceptanceWritePorts + ?Sized>(
    ports: &mut P,
    actor: &ReleaseAcceptanceActor,
    release_id: &str,
    raw: &Value,
    key: &str,
    now: i64,
) -> Result<Value, BusinessError> {
    let input = ReviewInput::parse(raw)?;
    let permission = criterion_permission(&input.criterion_id)
        .ok_or_else(crate::adapters::native_release_acceptance_write::domain::input_invalid)?;
    ports.authorize(actor, permission).await?;
    if let Some(prior) = ports
        .replay(actor, key, OP_REVIEW, release_id, raw)
        .await?
    {
        return Ok(prior);
    }
    let row = ports
        .row(actor, Some(release_id), ReleaseScopeVersion::Production)
        .await?
        .ok_or_else(not_found)?;
    let scope = parse_scope(&row.scope_version)?;
    if !scope.criteria().iter().any(|(id, _)| *id == input.criterion_id) {
        return Err(criterion_scope());
    }
    let latest = ports.latest(actor, scope).await?;
    if latest.as_deref() != Some(release_id) {
        return Err(superseded());
    }
    if actor.same_person(&row.requested_by) {
        return Err(independent_review_required());
    }
    if row.version != input.expected_version {
        return Err(stale_version());
    }
    let inputs = current_inputs(ports, actor, scope).await?;
    if !input_blockers(&row, &inputs).is_empty() {
        return Err(BusinessError::new(
            erpx_platform_shared_server::public::FailureKind::Conflict,
            "RELEASE_INPUTS_CHANGED",
            "Submit a new release after build, scope or configuration changes.",
        ));
    }
    ports
        .review_write(
            actor, key, release_id, raw, &input, permission,
            input.expected_version + 1, now,
        )
        .await
}

/// Retained `revokeReleaseAcceptance`. Returns `{id, version, state}`.
pub async fn revoke_release_acceptance<P: ReleaseAcceptanceWritePorts + ?Sized>(
    ports: &mut P,
    actor: &ReleaseAcceptanceActor,
    release_id: &str,
    raw: &Value,
    key: &str,
    now: i64,
) -> Result<Value, BusinessError> {
    ports.authorize(actor, "organization.manage").await?;
    let input = RevokeInput::parse(raw)?;
    if let Some(prior) = ports
        .replay(actor, key, OP_REVOKE, release_id, raw)
        .await?
    {
        return Ok(prior);
    }
    ports
        .revoke_write(actor, key, release_id, raw, input.expected_version + 1, now)
        .await
}

/// Retained `bindReleaseEvidence`. Returns `{id, version, manifest}`.
pub async fn bind_release_evidence<P: ReleaseAcceptanceWritePorts + ?Sized>(
    ports: &mut P,
    actor: &ReleaseAcceptanceActor,
    release_id: &str,
    raw: &Value,
    key: &str,
    now: i64,
) -> Result<Value, BusinessError> {
    ports.authorize(actor, "organization.manage").await?;
    let input = EvidenceBindInput::parse(raw)?;
    if let Some(prior) = ports
        .replay(actor, key, OP_EVIDENCE, release_id, raw)
        .await?
    {
        return Ok(prior);
    }
    let row = ports.evidence_row(actor, release_id).await?;
    match &row {
        Some(row) if row.revoked_at.is_none() => {}
        _ => return Err(not_found()),
    }
    let row = row.unwrap();
    if row.version != input.expected_version {
        return Err(stale_version());
    }
    let version = input.expected_version + 1;
    let manifest = ports
        .prepare_evidence(actor, key, release_id, &input, version)
        .await?;
    ports
        .commit_evidence(CommitEvidence {
            actor,
            key,
            release_id,
            raw,
            version,
            manifest,
            now,
        })
        .await
}

/// Read ports behind the retained `releaseAcceptance` GET assembly. The
/// native read family (`ReleaseAcceptanceRead`) satisfies this trait
/// through the blanket impl below, so the composition backend serves the
/// status from the same pool-backed reader as the private reads.
pub trait ReleaseAcceptanceStatusPorts: Send + Sync {
    fn input_facts<'a>(
        &'a self,
        company: &'a str,
        scope: ReleaseScopeVersion,
    ) -> ReleaseAcceptanceReadFuture<'a, ReleaseInputFacts>;

    fn row<'a>(
        &'a self,
        company: &'a str,
        release_id: Option<&'a str>,
        scope: ReleaseScopeVersion,
    ) -> ReleaseAcceptanceReadFuture<'a, Option<ReleaseRow>>;

    fn latest<'a>(
        &'a self,
        company: &'a str,
        scope: ReleaseScopeVersion,
    ) -> ReleaseAcceptanceReadFuture<'a, Option<String>>;

    fn reviews<'a>(
        &'a self,
        company: &'a str,
        release_id: &'a str,
        requested_by: &'a str,
    ) -> ReleaseAcceptanceReadFuture<'a, Vec<ReleaseReviewRow>>;
}

impl<P: ReleaseAcceptanceRead + ?Sized> ReleaseAcceptanceStatusPorts for P {
    fn input_facts<'a>(
        &'a self,
        company: &'a str,
        scope: ReleaseScopeVersion,
    ) -> ReleaseAcceptanceReadFuture<'a, ReleaseInputFacts> {
        ReleaseAcceptanceRead::input_facts(self, company, scope)
    }

    fn row<'a>(
        &'a self,
        company: &'a str,
        release_id: Option<&'a str>,
        scope: ReleaseScopeVersion,
    ) -> ReleaseAcceptanceReadFuture<'a, Option<ReleaseRow>> {
        ReleaseAcceptanceRead::row(self, company, release_id, scope)
    }

    fn latest<'a>(
        &'a self,
        company: &'a str,
        scope: ReleaseScopeVersion,
    ) -> ReleaseAcceptanceReadFuture<'a, Option<String>> {
        ReleaseAcceptanceRead::latest(self, company, scope)
    }

    fn reviews<'a>(
        &'a self,
        company: &'a str,
        release_id: &'a str,
        requested_by: &'a str,
    ) -> ReleaseAcceptanceReadFuture<'a, Vec<ReleaseReviewRow>> {
        ReleaseAcceptanceRead::reviews(self, company, release_id, requested_by)
    }
}

fn inputs_value(inputs: &ReleaseInputs) -> Value {
    json!({
        "scopeVersion": inputs.scope.version(),
        "softwareVersion": inputs.software_version,
        "configurationRevision": inputs.configuration_revision,
        "setupVersion": inputs.setup_version,
        "setupAccepted": inputs.setup_accepted,
        "establishmentCount": inputs.establishment_count,
        "currencyCompatible": inputs.currency_compatible,
    })
}

type CriterionDetail = (&'static str, &'static str, &'static str, &'static str);

fn gate_value(
    criterion: CriterionDetail,
    state: &str,
    reviewer_id: Option<&str>,
    reason: Option<&str>,
    reviewed_at: Option<i64>,
) -> Value {
    json!({
        "id": criterion.0,
        "label": criterion.1,
        "owner": criterion.2,
        "permission": criterion.3,
        "state": state,
        "reviewerId": reviewer_id,
        "reason": reason,
        "reviewedAt": reviewed_at,
    })
}

/// Retained `releaseAcceptance` over `companyReleaseStatus`: the GET
/// payload with gates, blockers and release row, behind the Company-scope
/// and any-criterion-permission authority checks, in that order.
pub async fn release_acceptance_status<P: ReleaseAcceptanceStatusPorts + ?Sized>(
    ports: &P,
    actor: &ReleaseAcceptanceActor,
    release_id: Option<&str>,
) -> Result<Value, BusinessError> {
    if !actor.company_scope {
        return Err(company_workspace_required());
    }
    let result = release_acceptance_status_value(
        ports,
        &actor.company_id,
        &actor.software_version,
        release_id,
        ReleaseScopeVersion::Production,
    )
    .await?;
    let scope = parse_scope(
        result["inputs"]["scopeVersion"]
            .as_str()
            .ok_or_else(inputs_changed)?,
    )?;
    let mut permissions: Vec<&str> = Vec::new();
    for criterion in scope.criterion_details() {
        if !permissions.contains(&criterion.3) {
            permissions.push(criterion.3);
        }
    }
    if !permissions.iter().any(|permission| actor.has_permission(permission)) {
        return Err(review_assignment_required());
    }
    if release_id.is_some() && result["release"].is_null() {
        return Err(not_found());
    }
    Ok(result)
}

/// Retained `companyReleaseStatus` without the reviewer authority gate:
/// the same GET payload for one scope, for composition fact reads that
/// only need `state === 'passed'` (retained TS `companyReleaseStatus`
/// carries no actor gate; the gate lives in `releaseAcceptance`).
pub async fn release_acceptance_status_value<P: ReleaseAcceptanceStatusPorts + ?Sized>(
    ports: &P,
    company: &str,
    software_version: &str,
    release_id: Option<&str>,
    scope_version: ReleaseScopeVersion,
) -> Result<Value, BusinessError> {
    let row = ports.row(company, release_id, scope_version).await?;
    let scope = match &row {
        Some(row) => parse_scope(&row.scope_version)?,
        None => scope_version,
    };
    let facts = ports.input_facts(company, scope).await?;
    let inputs = ReleaseInputs {
        scope,
        software_version: software_version.to_owned(),
        configuration_revision: facts.revision.map(|fact| fact.revision).unwrap_or(0),
        setup_version: facts.setup.as_ref().map(|fact| fact.version).unwrap_or(0),
        setup_accepted: facts.setup.as_ref().is_some_and(|fact| fact.status == "accepted"),
        establishment_count: facts.branches.map(|fact| fact.count).unwrap_or(0),
        currency_compatible: scope == ReleaseScopeVersion::Legal
            || facts.currency.as_ref().is_some_and(|fact| fact.compatible),
    };
    let details = scope.criterion_details();
    let result = match &row {
        None => {
            let gates: Vec<Value> = details
                .iter()
                .map(|criterion| gate_value(*criterion, "pending", None, None, None))
                .collect();
            let mut blockers: Vec<Value> = vec![json!("No release has been submitted for independent review.")];
            if inputs.software_version == "unbuilt" {
                blockers.push(json!("Use an isolated production release build for release acceptance."));
            }
            if !inputs.setup_accepted {
                blockers.push(json!("Company setup needs current independent acceptance."));
            }
            if scope == ReleaseScopeVersion::Production && inputs.establishment_count != 1 {
                blockers.push(json!("This release requires exactly one active establishment."));
            }
            if !inputs.currency_compatible {
                blockers.push(json!("Company settings must use THB and Thai payroll jurisdiction."));
            }
            json!({
                "state": "pending",
                "inputs": inputs_value(&inputs),
                "release": Value::Null,
                "gates": gates,
                "blockers": blockers,
            })
        }
        Some(row) => {
            let latest_id: Option<String> = if release_id.is_some() {
                ports.latest(company, scope).await?
            } else {
                Some(row.id.clone())
            };
            let reviews = ports.reviews(company, &row.id, &row.requested_by).await?;
            let gates: Vec<Value> = details
                .iter()
                .map(|criterion| {
                    let review = reviews.iter().find(|entry| entry.criterion_id == criterion.0);
                    let state = match review {
                        Some(review) if review.authority_current => review.state.as_str(),
                        _ => "pending",
                    };
                    gate_value(
                        *criterion,
                        state,
                        review.map(|entry| entry.reviewer_id.as_str()),
                        review.map(|entry| entry.reason.as_str()),
                        review.map(|entry| entry.reviewed_at),
                    )
                })
                .collect();
            let mut blockers: Vec<Value> = Vec::new();
            if latest_id.as_deref() != Some(row.id.as_str()) {
                blockers.push(json!("A newer release superseded this acceptance."));
            }
            blockers.extend(input_blockers(row, &inputs).into_iter().map(|text| json!(text)));
            blockers.extend(gates.iter().filter(|gate| gate["state"] != "passed").map(|gate| {
                json!(format!("{}: independent acceptance pending.", gate["label"].as_str().unwrap_or_default()))
            }));
            let evidence: Value =
                serde_json::from_str(&row.evidence_json).map_err(|_| source_invalid())?;
            json!({
                "state": if blockers.is_empty() { "passed" } else { "pending" },
                "inputs": inputs_value(&inputs),
                "release": {
                    "id": row.id,
                    "version": row.version,
                    "requestedBy": row.requested_by,
                    "reason": row.reason,
                    "scopeVersion": row.scope_version,
                    "softwareVersion": row.software_version,
                    "configurationRevision": row.configuration_revision,
                    "setupVersion": row.setup_version,
                    "evidenceSha256": row.evidence_sha256,
                    "evidence": evidence,
                    "revokedAt": row.revoked_at,
                    "createdAt": row.created_at,
                },
                "gates": gates,
                "blockers": blockers,
            })
        }
    };
    Ok(result)
}

pub fn conflict_error() -> BusinessError {
    idempotency_conflict()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public::native_release_acceptance_read::{
        BranchesFact, CurrencyFact, FinanceOwnerRow, ReleaseAcceptanceReadFuture, RevisionFact,
        SetupFact, unavailable,
    };

    struct FakeReader {
        row: Option<ReleaseRow>,
        latest: Option<String>,
        reviews: Vec<ReleaseReviewRow>,
        facts: ReleaseInputFacts,
    }

    impl FakeReader {
        fn new(row: Option<ReleaseRow>) -> Self {
            Self {
                row,
                latest: None,
                reviews: Vec::new(),
                facts: ReleaseInputFacts {
                    revision: Some(RevisionFact { revision: 3 }),
                    setup: Some(SetupFact { version: 2, status: "accepted".into() }),
                    branches: Some(BranchesFact { count: 1 }),
                    currency: Some(CurrencyFact { compatible: true }),
                },
            }
        }
    }

    impl ReleaseAcceptanceRead for FakeReader {
        fn input_facts<'a>(
            &'a self,
            _company: &'a str,
            _scope: ReleaseScopeVersion,
        ) -> ReleaseAcceptanceReadFuture<'a, ReleaseInputFacts> {
            Box::pin(async { Ok(self.facts.clone()) })
        }

        fn row<'a>(
            &'a self,
            _company: &'a str,
            release_id: Option<&'a str>,
            _scope: ReleaseScopeVersion,
        ) -> ReleaseAcceptanceReadFuture<'a, Option<ReleaseRow>> {
            Box::pin(async move {
                Ok(match release_id {
                    Some(id) => self.row.clone().filter(|row| row.id == id),
                    None => self.row.clone(),
                })
            })
        }

        fn latest<'a>(
            &'a self,
            _company: &'a str,
            _scope: ReleaseScopeVersion,
        ) -> ReleaseAcceptanceReadFuture<'a, Option<String>> {
            Box::pin(async { Ok(self.latest.clone()) })
        }

        fn reviews<'a>(
            &'a self,
            _company: &'a str,
            _release_id: &'a str,
            _requested_by: &'a str,
        ) -> ReleaseAcceptanceReadFuture<'a, Vec<ReleaseReviewRow>> {
            Box::pin(async { Ok(self.reviews.clone()) })
        }

        fn evidence_row<'a>(
            &'a self,
            _company: &'a str,
            _release_id: &'a str,
        ) -> ReleaseAcceptanceReadFuture<'a, Option<ReleaseEvidenceRow>> {
            Box::pin(async { Err(unavailable()) })
        }

        fn finance_owner<'a>(
            &'a self,
            _company: &'a str,
            _target_id: &'a str,
        ) -> ReleaseAcceptanceReadFuture<'a, Option<FinanceOwnerRow>> {
            Box::pin(async { Err(unavailable()) })
        }
    }

    fn actor() -> ReleaseAcceptanceActor {
        ReleaseAcceptanceActor {
            company_id: "company-001".into(),
            user_id: "user-1".into(),
            assignment_id: "assignment-1".into(),
            company_scope: true,
            permissions: vec!["organization.manage".into()],
            software_version: "release-1".into(),
        }
    }

    fn release_row() -> ReleaseRow {
        ReleaseRow {
            id: "release-1".into(),
            company_id: "company-001".into(),
            scope_version: "thai-hotel-v1-crm-analytics".into(),
            software_version: "release-1".into(),
            configuration_revision: 3,
            setup_version: 2,
            evidence_sha256: "a".repeat(64),
            evidence_json: "[{\"criterionId\":\"hotel\"}]".into(),
            requested_by: "user-9".into(),
            version: 1,
            revoked_at: None,
            reason: "Ready for review.".into(),
            created_at: 10,
            updated_at: 10,
        }
    }

    #[test]
    fn blockers_mirror_the_retained_domain() {
        let row = ReleaseRow {
            id: "release-1".into(), company_id: "company-001".into(),
            scope_version: "thai-hotel-v1-crm-analytics".into(),
            software_version: "release-old".into(), configuration_revision: 1,
            setup_version: 1, evidence_sha256: "x".into(), evidence_json: "[]".into(),
            requested_by: "user-1".into(), version: 1, revoked_at: None,
            reason: "A release reason.".into(), created_at: 1, updated_at: 1,
        };
        let inputs = ReleaseInputs {
            scope: ReleaseScopeVersion::Production,
            software_version: "release-new".into(), configuration_revision: 1,
            setup_version: 1, setup_accepted: true, establishment_count: 1,
            currency_compatible: true,
        };
        assert_eq!(input_blockers(&row, &inputs), vec!["The software build changed."]);
    }

    #[tokio::test]
    async fn status_without_row_is_pending_with_all_gates() {
        let reader = FakeReader::new(None);
        let result = release_acceptance_status(&reader, &actor(), None).await.unwrap();
        assert_eq!(result["state"], "pending");
        assert!(result["release"].is_null());
        assert_eq!(result["inputs"]["scopeVersion"], "thai-hotel-v1-crm-analytics");
        assert_eq!(result["inputs"]["softwareVersion"], "release-1");
        assert_eq!(result["inputs"]["configurationRevision"], 3);
        assert_eq!(result["inputs"]["setupVersion"], 2);
        assert_eq!(result["inputs"]["setupAccepted"], true);
        assert_eq!(result["inputs"]["establishmentCount"], 1);
        assert_eq!(result["inputs"]["currencyCompatible"], true);
        assert_eq!(result["gates"].as_array().unwrap().len(), 15);
        assert_eq!(result["gates"][1]["id"], "hotel");
        assert_eq!(result["gates"][1]["label"], "Staff booking through Night Audit, corrections and checkout");
        assert_eq!(result["gates"][1]["owner"], "Hotel manager");
        assert_eq!(result["gates"][1]["permission"], "pms.approve");
        assert_eq!(result["gates"][1]["state"], "pending");
        assert!(result["gates"][1]["reviewerId"].is_null());
        assert!(result["gates"][1]["reason"].is_null());
        assert!(result["gates"][1]["reviewedAt"].is_null());
        assert_eq!(result["blockers"], json!(["No release has been submitted for independent review."]));
    }

    #[tokio::test]
    async fn status_passed_when_every_gate_currently_passed() {
        let row = release_row();
        let mut reader = FakeReader::new(Some(row.clone()));
        reader.latest = Some(row.id.clone());
        reader.reviews = ReleaseScopeVersion::Production
            .criterion_details()
            .iter()
            .map(|(id, _, _, _)| ReleaseReviewRow {
                criterion_id: (*id).to_owned(),
                state: "passed".into(),
                reviewer_id: "user-2".into(),
                reason: "Accepted.".into(),
                reviewed_at: 11,
                authority_current: true,
            })
            .collect();
        let result = release_acceptance_status(&reader, &actor(), Some("release-1")).await.unwrap();
        assert_eq!(result["state"], "passed");
        assert_eq!(result["blockers"], json!([]));
        assert_eq!(result["release"]["id"], "release-1");
        assert_eq!(result["release"]["version"], 1);
        assert_eq!(result["release"]["requestedBy"], "user-9");
        assert_eq!(result["release"]["evidence"][0]["criterionId"], "hotel");
        assert!(result["release"]["revokedAt"].is_null());
        assert_eq!(result["gates"][0]["state"], "passed");
        assert_eq!(result["gates"][0]["reviewerId"], "user-2");
    }

    #[tokio::test]
    async fn status_superseded_and_pending_gate_blockers() {
        let row = release_row();
        let mut reader = FakeReader::new(Some(row.clone()));
        reader.latest = Some("release-newer".into());
        let result = release_acceptance_status(&reader, &actor(), Some("release-1")).await.unwrap();
        assert_eq!(result["state"], "pending");
        assert_eq!(result["blockers"][0], "A newer release superseded this acceptance.");
        assert_eq!(
            result["blockers"][1],
            "Current plan, contracts, links and evidence checksums: independent acceptance pending."
        );
        assert_eq!(result["blockers"].as_array().unwrap().len(), 16);
    }

    #[tokio::test]
    async fn status_authority_and_missing_release() {
        let reader = FakeReader::new(None);
        let mut scoped_out = actor();
        scoped_out.company_scope = false;
        let error = release_acceptance_status(&reader, &scoped_out, None).await.unwrap_err();
        assert_eq!(error.code, "RELEASE_REVIEW_AUTHORITY_REQUIRED");
        assert_eq!(error.message, "Open the Company workspace.");

        let mut unprivileged = actor();
        unprivileged.permissions = Vec::new();
        let error = release_acceptance_status(&reader, &unprivileged, None).await.unwrap_err();
        assert_eq!(error.code, "RELEASE_REVIEW_AUTHORITY_REQUIRED");
        assert_eq!(error.message, "A release review assignment is required.");

        let error = release_acceptance_status(&reader, &actor(), Some("release-404"))
            .await
            .unwrap_err();
        assert_eq!(error.code, "RELEASE_NOT_FOUND");
        assert_eq!(error.message, "Release not found.");
    }
}
