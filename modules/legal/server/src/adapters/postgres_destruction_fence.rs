//! Owner-local concrete [`PgLegalDestructionExternalFence`] for retained Legal
//! destruction.
//!
//! The checks this crate owns run here, on the caller's serializable unit:
//! the queued-authority re-read (exact source hash/version, actor, assignment,
//! requester, approver) from `destruction_queued_authority`, the real
//! `iam_same_person` independent-review read from `retention_execution`, and
//! the item-kind to capability derivation from the Legal record-policy domain.
//! Stored actor JSON is never treated as authority: the queued image must
//! still capture exactly inside this unit.
//!
//! Three facts are cross-owner and sit behind nested ports:
//! live IAM assignment currency, the scheduled Legal release observation, and
//! the Commercial purchase/history inspection. Real Legal-local ports for
//! all three now live below ([`PgLegalDestructionIamPort`],
//! [`PgScheduledLegalReader`], [`PgCompanyPurchaseReader`]): the IAM port
//! runs Identity's connection-bound queued revalidation, and the release
//! and purchase readers execute the censused scheduled/history SQL shapes
//! this crate already owns. The fail-closed defaults remain for mounts
//! that supply nothing, so a fence built from the defaults still refuses
//! every operation instead of falling back to a successful interpretation.
//! Composition must construct the fence with the real ports (and real
//! release-mode/stamp/attestation facts); it must never supply a
//! permissive stand-in. [`LEGAL_DESTRUCTION_FENCE_BLOCKERS`] is the exact
//! remaining blocker list.
use erpx_identity_access_server::public::control_read_plan::{
    QueuedPermissionAuthority, QueuedWorkAuthority, queued_assignment_version,
    require_queued_permission_authority_pre_version,
};
use erpx_identity_access_server::public::effective_authority::QueuedWorkBinding;
use erpx_identity_access_server::public::queued_iam_authority::{
    CapturedIamAuthority, QueuedIamAuthority, require_queued_iam_authority,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};

use crate::adapters::destruction_queued_authority::{
    CurrentLegalQueuedAuthority, LegalQueuedIdentity, read_legal_queued_authority,
};
use crate::adapters::postgres_destruction_bridge::PgLegalDestructionExternalFence;
use crate::adapters::retention_execution::{PgIndependentReview, require_independent_review};
use crate::domain::record_policy::{
    LegalCommercialMode, LegalPurchaseObservation, LegalPurchasePurpose, LegalPurchaseRequirement,
    LegalReleaseObservation, legal_kind_capability,
};

type Error = PgTransactionError<BusinessError>;

/// Exact remaining blockers for this fence. The three cross-owner facts
/// now have real Legal-local ports below, so they are no longer blockers;
/// what remains is composition mounting them with real facts, plus the
/// manifest path, which carries no actor for this fence to revalidate.
/// Composition wiring is complete only when every entry is discharged.
pub const LEGAL_DESTRUCTION_FENCE_BLOCKERS: &[&str] = &[
    "composition_mount: PgLegalDestructionFence must be constructed with PgLegalDestructionIamPort, PgScheduledLegalReader (real production flag, artifact stamp and engineering attestation facts) and PgCompanyPurchaseReader; the fail_closed constructor and FailClosedDestruction* ports remain fail-closed and no default is permissive",
    "manifest_actor_iam: assert_manifest carries no actor or assignment, so current-actor IAM revalidation for manifest minting remains the caller's effective-authority / PgLegalRecordPolicy duty and is not decided by this fence",
];

fn fence_invalid() -> Error {
    BusinessError::invalid(
        "LEGAL_DESTRUCTION_FENCE_INVALID",
        "The destruction fence requires a company and a destruction or item.",
    )
    .into()
}

fn scope_changed() -> Error {
    BusinessError::invalid(
        "LEGAL_OWNER_SCOPE_CHANGED",
        "The actual Legal owner scope changed.",
    )
    .into()
}

fn source_unavailable() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "LEGAL_SOURCE_UNAVAILABLE",
        "The Legal source is unavailable.",
    )
    .into()
}

fn release_denied() -> Error {
    BusinessError::new(
        FailureKind::Forbidden,
        "LEGAL_DESTRUCTION_RELEASE_DENIED",
        "The current Legal release does not allow retained destruction.",
    )
    .into()
}

fn package_required() -> Error {
    BusinessError::new(
        FailureKind::Forbidden,
        "PACKAGE_REQUIRED",
        "This Legal source requires its purchased capability or retained history.",
    )
    .into()
}

fn iam_unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGAL_DESTRUCTION_IAM_UNAVAILABLE",
        "The current queued IAM assignment cannot be verified.",
    )
    .into()
}

fn release_unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGAL_DESTRUCTION_RELEASE_UNAVAILABLE",
        "The current Legal release cannot be verified.",
    )
    .into()
}

fn purchase_unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGAL_DESTRUCTION_PURCHASE_UNAVAILABLE",
        "The current Commercial purchase rights cannot be verified.",
    )
    .into()
}

/// Pure bind validation shared by both fence methods; runs before any SQL.
pub(crate) fn validate_destruction_binds(company: &str, destruction: &str) -> Result<(), Error> {
    if company.is_empty() || destruction.is_empty() {
        return Err(fence_invalid());
    }
    Ok(())
}

/// Pure bind validation for the manifest fence; runs before any SQL.
pub(crate) fn validate_manifest_binds(company: &str, item: &str) -> Result<(), Error> {
    if company.is_empty() || item.is_empty() {
        return Err(fence_invalid());
    }
    Ok(())
}

/// History-rights requirements for one item kind: the kind capability plus
/// `legal.documents`, both for retained history. This derivation is
/// Legal-owned (record-policy domain); inspecting the rights is not.
pub fn destruction_history_requirements(
    kind: &str,
) -> Result<Vec<LegalPurchaseRequirement>, Error> {
    let capability = legal_kind_capability(kind)?;
    Ok([
        LegalPurchaseRequirement {
            capability: capability.to_owned(),
            purpose: LegalPurchasePurpose::History,
        },
        LegalPurchaseRequirement {
            capability: "legal.documents".to_owned(),
            purpose: LegalPurchasePurpose::History,
        },
    ]
    .into_iter()
    .collect())
}

/// Nested port: prove the queued actor's assignment is still current.
pub trait LegalDestructionIamPort: Send {
    fn require_current_assignment(
        &mut self,
        c: &mut PgConnection,
        authority: &CurrentLegalQueuedAuthority,
        now: i64,
    ) -> impl Future<Output = Result<(), Error>> + Send;
}

/// Nested port: observe the current scheduled Legal release.
pub trait LegalDestructionReleasePort: Send {
    fn release(
        &mut self,
        c: &mut PgConnection,
        company: &CompanyId,
        now: i64,
    ) -> impl Future<Output = Result<LegalReleaseObservation, Error>> + Send;
}

/// Nested port: inspect current Commercial purchase/history rights.
pub trait LegalDestructionPurchasePort: Send {
    fn purchases(
        &mut self,
        c: &mut PgConnection,
        company: &CompanyId,
        requirements: &[LegalPurchaseRequirement],
        mode: LegalCommercialMode,
        now: i64,
    ) -> impl Future<Output = Result<LegalPurchaseObservation, Error>> + Send;
}

/// Fail-closed IAM port. Composition must replace it with live Identity
/// revalidation; until then every destruction fence refuses.
#[derive(Debug, Default, Clone, Copy)]
pub struct FailClosedDestructionIamPort;

impl LegalDestructionIamPort for FailClosedDestructionIamPort {
    async fn require_current_assignment(
        &mut self,
        _c: &mut PgConnection,
        _authority: &CurrentLegalQueuedAuthority,
        _now: i64,
    ) -> Result<(), Error> {
        Err(iam_unavailable())
    }
}

/// Fail-closed release port. Composition must replace it with the scheduled
/// Legal release reader; until then every fence refuses.
#[derive(Debug, Default, Clone, Copy)]
pub struct FailClosedDestructionReleasePort;

impl LegalDestructionReleasePort for FailClosedDestructionReleasePort {
    async fn release(
        &mut self,
        _c: &mut PgConnection,
        _company: &CompanyId,
        _now: i64,
    ) -> Result<LegalReleaseObservation, Error> {
        Err(release_unavailable())
    }
}

/// Fail-closed purchase port. Composition must replace it with the Commercial
/// purchase reader; until then every fence refuses.
#[derive(Debug, Default, Clone, Copy)]
pub struct FailClosedDestructionPurchasePort;

impl LegalDestructionPurchasePort for FailClosedDestructionPurchasePort {
    async fn purchases(
        &mut self,
        _c: &mut PgConnection,
        _company: &CompanyId,
        _requirements: &[LegalPurchaseRequirement],
        _mode: LegalCommercialMode,
        _now: i64,
    ) -> Result<LegalPurchaseObservation, Error> {
        Err(purchase_unavailable())
    }
}

/// Permission the queued actor must still hold, exactly as retained
/// destruction captured it (`retention-execution.ts`).
const DESTRUCTION_PERMISSION: &str = "legal.destroy";

fn queued_changed(message: &'static str) -> Error {
    BusinessError::new(FailureKind::Forbidden, "QUEUED_AUTHORITY_CHANGED", message).into()
}

/// Native binding sanity mirrored from Identity's `QueuedWorkBinding::request`
/// (crate-private there): a stale-versioned, expired or malformed binding
/// never reaches the live revalidation reads.
fn validate_native_binding(binding: &QueuedWorkBinding, now: i64) -> Result<(), Error> {
    if binding.version != 1
        || binding.assignment_version < 1
        || binding.role_revision < 1
        || binding.identity_version < 0
        || binding.selection_revision < 0
        || binding.role.is_empty()
        || binding.expires_at <= now
        || binding
            .hr_appointment_version
            .is_some_and(|version| version < 1)
        || binding.department_slug.is_some() && binding.department_id.is_none()
        || binding.branch_slug.is_some() && binding.branch_id.is_none()
    {
        return Err(queued_changed(
            "The original queued authority is no longer current.",
        ));
    }
    Ok(())
}

/// Live assignment scope kind for the step-7 scope gate: the current
/// assignment row's own `scope_kind` (the `assignmentScope` the retained
/// check evaluates); a missing row leaves the gate open exactly like an
/// absent TS scope, and the plan step has already denied that case.
async fn assignment_scope_kind(
    c: &mut PgConnection,
    assignment_id: &str,
    company_id: &str,
) -> Result<Option<String>, Error> {
    Ok(sqlx::query_scalar(
        "SELECT scope_kind FROM assignments WHERE id=$1 AND company_id=$2 FOR SHARE",
    )
    .bind(assignment_id)
    .bind(company_id)
    .fetch_optional(&mut *c)
    .await?)
}

#[derive(Debug)]
struct LegacyWorkAuthority {
    session_id: String,
    revision: i64,
    assignment_version: i64,
}

/// Facts extracted from one legacy (pre-native) queued WorkContext snapshot
/// for Identity's connection-bound queued revalidation.
#[derive(Debug)]
struct LegacyIamInputs {
    company_id: String,
    branch_id: Option<String>,
    department_id: Option<String>,
    role: String,
    authority: Option<LegacyWorkAuthority>,
    captured: CapturedIamAuthority,
    queued_assignment_version: Option<i64>,
    scope_hint: Option<String>,
}

fn legacy_optional_text(value: &Value, field: &str) -> Result<Option<String>, Error> {
    match value.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if !text.is_empty() => Ok(Some(text.clone())),
        _ => Err(iam_unavailable()),
    }
}

fn legacy_int_field(
    object: &serde_json::Map<String, Value>,
    field: &str,
) -> Result<Option<i64>, Error> {
    // Present-but-null is not absent in TS (`!== undefined`): the sentinel
    // -1 mismatches every real current version, so it fails closed.
    match object.get(field) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(-1)),
        Some(value) => value.as_i64().map(Some).ok_or_else(iam_unavailable),
    }
}

/// Extract the queued-revalidation inputs from a legacy WorkContext snapshot
/// whose actor/assignment/company binding `parse_identity` already proved.
/// Malformed authority/IAM shapes fail closed as unavailable.
fn legacy_iam_inputs(value: &Value) -> Result<LegacyIamInputs, Error> {
    let company_id = legacy_optional_text(value, "companyId")?.ok_or_else(iam_unavailable)?;
    let role = legacy_optional_text(value, "role")?.ok_or_else(iam_unavailable)?;
    let authority = match value.get("authority") {
        None | Some(Value::Null) => None,
        Some(authority) => {
            let session_id =
                legacy_optional_text(authority, "sessionId")?.ok_or_else(iam_unavailable)?;
            let revision = authority
                .get("revision")
                .and_then(Value::as_i64)
                .ok_or_else(iam_unavailable)?;
            let assignment_version = authority
                .get("assignmentVersion")
                .and_then(Value::as_i64)
                .ok_or_else(iam_unavailable)?;
            Some(LegacyWorkAuthority {
                session_id,
                revision,
                assignment_version,
            })
        }
    };
    let mut captured = CapturedIamAuthority::default();
    let mut queued_assignment_version = None;
    if let Some(iam) = value.get("iam").filter(|iam| !iam.is_null()) {
        let iam = iam.as_object().ok_or_else(iam_unavailable)?;
        captured.identity_version = legacy_int_field(iam, "identityVersion")?;
        captured.role_revision = legacy_int_field(iam, "roleRevision")?;
        captured.hr_appointment_version = match iam.get("hrAppointmentVersion") {
            None => None,
            Some(Value::Null) => Some(0),
            Some(hr) => Some(hr.as_i64().ok_or_else(iam_unavailable)?),
        };
        captured.emergency_until = match iam.get("emergencyUntil") {
            None => None,
            Some(Value::Null) => Some(None),
            Some(until) => Some(Some(until.as_i64().ok_or_else(iam_unavailable)?)),
        };
        queued_assignment_version = match iam.get("queuedAssignmentVersion") {
            None | Some(Value::Null) => None,
            Some(version) => Some(version.as_i64().ok_or_else(iam_unavailable)?),
        };
    }
    let scope_hint = match value.get("scope") {
        Some(Value::String(kind)) if !kind.is_empty() => Some(kind.clone()),
        Some(scope) => scope
            .get("kind")
            .and_then(Value::as_str)
            .filter(|kind| !kind.is_empty())
            .map(str::to_owned),
        None => None,
    }
    .or_else(|| {
        value
            .get("assignmentScope")
            .and_then(Value::as_str)
            .filter(|kind| !kind.is_empty())
            .map(str::to_owned)
    });
    Ok(LegacyIamInputs {
        company_id,
        branch_id: legacy_optional_text(value, "branchId")?,
        department_id: legacy_optional_text(value, "departmentId")?,
        role,
        authority,
        captured,
        queued_assignment_version,
        scope_hint,
    })
}

/// Real IAM port: live revalidation of the queued native/legacy identity
/// against current Identity assignments on the caller's connection,
/// mirroring retained `requireQueuedCommandAuthority(db, actor,
/// 'legal.destroy')` in order — queued plan + active Work context
/// (steps 1–2), captured IAM field comparisons + permission re-check
/// (steps 6–7), assignment-version stamp (step 8). Read-only: the caller
/// retains the queued-command source leases before its snapshot. Any
/// stale, revoked or mismatched fact propagates Identity's denial.
#[derive(Debug, Default, Clone, Copy)]
pub struct PgLegalDestructionIamPort;

impl LegalDestructionIamPort for PgLegalDestructionIamPort {
    async fn require_current_assignment(
        &mut self,
        c: &mut PgConnection,
        authority: &CurrentLegalQueuedAuthority,
        now: i64,
    ) -> Result<(), Error> {
        match authority.identity()? {
            LegalQueuedIdentity::Native(binding) => {
                validate_native_binding(&binding, now)?;
                let work = QueuedWorkAuthority {
                    session_id: binding.session_id.as_str(),
                    revision: binding.selection_revision,
                    assignment_version: binding.assignment_version,
                };
                require_queued_permission_authority_pre_version(
                    c,
                    &QueuedPermissionAuthority {
                        assignment_id: binding.assignment_id.as_str(),
                        user_id: binding.user_id.as_str(),
                        role: &binding.role,
                        permission: DESTRUCTION_PERMISSION,
                        queued_assignment_version: Some(binding.assignment_version),
                        company_id: binding.company_id.as_str(),
                        branch_id: binding.branch_id.as_ref().map(|id| id.as_str()),
                        department_id: binding.department_id.as_ref().map(|id| id.as_str()),
                        authority: Some(work),
                    },
                    now,
                )
                .await?;
                let scope_kind = assignment_scope_kind(
                    c,
                    binding.assignment_id.as_str(),
                    binding.company_id.as_str(),
                )
                .await?;
                require_queued_iam_authority(
                    c,
                    &QueuedIamAuthority {
                        company_id: binding.company_id.as_str(),
                        user_id: binding.user_id.as_str(),
                        role: &binding.role,
                        session_id: Some(binding.session_id.as_str()),
                        captured: CapturedIamAuthority {
                            identity_version: Some(binding.identity_version),
                            role_revision: Some(binding.role_revision),
                            hr_appointment_version: binding.hr_appointment_version,
                            emergency_until: Some(binding.emergency_until),
                        },
                        permission: Some(DESTRUCTION_PERMISSION),
                        scope: scope_kind.as_deref(),
                    },
                    now,
                )
                .await?;
                let current = queued_assignment_version(
                    c,
                    binding.assignment_id.as_str(),
                    binding.company_id.as_str(),
                    binding.user_id.as_str(),
                    &binding.role,
                )
                .await?;
                if current != binding.assignment_version {
                    return Err(queued_changed(
                        "The original queued assignment is unavailable.",
                    ));
                }
                Ok(())
            }
            LegalQueuedIdentity::LegacyWorkContext(value) => {
                let inputs = legacy_iam_inputs(&value)?;
                let work = inputs
                    .authority
                    .as_ref()
                    .map(|captured| QueuedWorkAuthority {
                        session_id: &captured.session_id,
                        revision: captured.revision,
                        assignment_version: captured.assignment_version,
                    });
                require_queued_permission_authority_pre_version(
                    c,
                    &QueuedPermissionAuthority {
                        assignment_id: authority.assignment_id(),
                        user_id: authority.actor_id(),
                        role: &inputs.role,
                        permission: DESTRUCTION_PERMISSION,
                        queued_assignment_version: inputs.queued_assignment_version,
                        company_id: &inputs.company_id,
                        branch_id: inputs.branch_id.as_deref(),
                        department_id: inputs.department_id.as_deref(),
                        authority: work,
                    },
                    now,
                )
                .await?;
                let scope_kind = match &inputs.scope_hint {
                    Some(kind) => Some(kind.clone()),
                    None => {
                        assignment_scope_kind(c, authority.assignment_id(), &inputs.company_id)
                            .await?
                    }
                };
                require_queued_iam_authority(
                    c,
                    &QueuedIamAuthority {
                        company_id: &inputs.company_id,
                        user_id: authority.actor_id(),
                        role: &inputs.role,
                        session_id: inputs
                            .authority
                            .as_ref()
                            .map(|captured| captured.session_id.as_str()),
                        captured: inputs.captured,
                        permission: Some(DESTRUCTION_PERMISSION),
                        scope: scope_kind.as_deref(),
                    },
                    now,
                )
                .await?;
                // Step 8 stamps (never compares) the current version; a
                // missing/zero version is Identity's denial.
                queued_assignment_version(
                    c,
                    authority.assignment_id(),
                    &inputs.company_id,
                    authority.actor_id(),
                    &inputs.role,
                )
                .await?;
                Ok(())
            }
        }
    }
}

fn is_lower_hex(value: &str, len: usize) -> bool {
    value.chars().count() == len
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn valid_release_stamp(value: &str) -> bool {
    value
        .strip_prefix("release-")
        .is_some_and(|hex| is_lower_hex(hex, 64))
}

/// One native-roster database lease: its 32-hex token and database oid.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalRosterEntry {
    pub token: String,
    pub oid: u32,
}

/// Database identity behind an engineering attestation: either the three
/// isolated browser databases for the run, or the native roster fence.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LegalEngineeringIdentity {
    BrowserDatabases,
    NativeRoster {
        postmaster_started_ms: u64,
        entries: Vec<LegalRosterEntry>,
    },
}

/// Engineering attestation facts composition supplies from the
/// platform-administration attestation reader: a 12-hex run, 64-hex
/// source fingerprint and manifest digest, and `software_version`
/// bound to the fingerprint.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalEngineeringAttestation {
    pub run: String,
    pub source_fingerprint: String,
    pub software_version: String,
    pub file_manifest_sha256: String,
    pub identity: LegalEngineeringIdentity,
}

fn valid_roster_identity(identity: &LegalEngineeringIdentity) -> bool {
    match identity {
        LegalEngineeringIdentity::BrowserDatabases => true,
        LegalEngineeringIdentity::NativeRoster {
            postmaster_started_ms,
            entries,
        } => {
            if !(1..=9007199254740991).contains(postmaster_started_ms) || entries.len() != 3 {
                return false;
            }
            let mut tokens: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
            let mut oids: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
            entries.iter().all(|entry| {
                is_lower_hex(&entry.token, 32)
                    && (1..=4294967295_u32).contains(&entry.oid)
                    && tokens.insert(entry.token.as_str())
                    && oids.insert(entry.oid)
            })
        }
    }
}

fn valid_attestation(attestation: &LegalEngineeringAttestation) -> bool {
    is_lower_hex(&attestation.run, 12)
        && is_lower_hex(&attestation.source_fingerprint, 64)
        && is_lower_hex(&attestation.file_manifest_sha256, 64)
        && attestation.software_version == format!("release-{}", attestation.source_fingerprint)
        && valid_roster_identity(&attestation.identity)
}

/// Unbuilt production scheduled probe, byte-equal to the segment censused
/// by the native read plan for `i.company_id` with the company bound as
/// `$1`: the legal FAIL tail makes it always false until a real artifact
/// stamp (or engineering attestation) exists.
const PROD_SCHEDULED_SQL: &str = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=$1 AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))";

/// Legal release gate criteria censused in the platform-administration
/// legal-release catalogue (`legal-release.v1.json`, scope
/// `legal-th-operations-v1`) and in the native read plan built form.
const LEGAL_RELEASE_CRITERIA_SQL: &str = "(VALUES ('legal_workflows','legal.manage'),('legal_content','legal.manage'),('legal_access','organization.manage'),('legal_documents','legal.manage'),('legal_ai','legal.manage'),('legal_release','organization.manage'),('legal_operations','organization.manage'))";

/// Accepted-release probe for the legal module: pilot/available rollout
/// plus the latest unrevoked acceptance for the validated artifact stamp,
/// matching configuration revision and accepted business setup, with every
/// catalogue gate passed by a still-current holding reviewer who is not
/// the requester. This is the legal branch of the censused built rollout
/// CASE, executed directly with `$1` company and `$2` now; the stamp is a
/// validated `release-<64hex>` literal, never caller text.
fn accepted_release_sql(stamp: &str) -> String {
    let criteria = LEGAL_RELEASE_CRITERIA_SQL;
    format!(
        "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=$1 AND f.module_id='legal' AND f.rollout_state IN ('pilot','available') AND EXISTS(SELECT 1 FROM company_release_acceptances release JOIN company_legal_release_revisions revision ON revision.company_id=release.company_id JOIN company_business_acceptance setup ON setup.company_id=release.company_id WHERE release.company_id=f.company_id AND release.revoked_at IS NULL AND release.scope_version='legal-th-operations-v1' AND release.software_version='{stamp}' AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1) AND NOT EXISTS(SELECT 1 FROM {criteria} AS required(id,permission) WHERE NOT EXISTS(SELECT 1 FROM company_release_gate_reviews gate JOIN assignments reviewer ON reviewer.id=gate.assignment_id WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding' AND iam_assignment_active(reviewer.id,$2) AND iam_principal_active(reviewer.user_id,reviewer.company_id,$2) AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission) AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))))"
    )
}

fn engineering_identity_sql(attestation: &LegalEngineeringAttestation) -> String {
    match &attestation.identity {
        LegalEngineeringIdentity::BrowserDatabases => {
            let run = &attestation.run;
            format!(
                "current_database() IN ('erpx_browser_{run}_h001_db','erpx_browser_{run}_h002_db','erpx_browser_{run}_h003_db')"
            )
        }
        LegalEngineeringIdentity::NativeRoster {
            postmaster_started_ms,
            entries,
        } => {
            let allowed: Vec<String> = entries
                .iter()
                .map(|entry| {
                    format!(
                        "(d.datname='erpx_dev_rust_{}' AND d.oid={}::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:{}')",
                        entry.token, entry.oid, entry.token
                    )
                })
                .collect();
            format!(
                "/*erpx-native-engineering-fence*/ (current_user='erpx_test_admin' AND session_user='erpx_test_admin' AND floor(extract(epoch FROM pg_postmaster_start_time())*1000)::bigint={postmaster_started_ms} AND EXISTS(SELECT 1 FROM pg_database d JOIN pg_roles role ON role.rolname=current_user WHERE d.datname=current_database() AND pg_get_userbyid(d.datdba)='erpx_test_admin' AND NOT role.rolsuper AND NOT role.rolcreaterole AND NOT role.rolreplication AND NOT role.rolbypassrls AND role.rolcanlogin AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','TRUNCATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','TRUNCATE') AND NOT EXISTS(SELECT 1 FROM aclexplode(COALESCE(d.datacl,acldefault('d',d.datdba))) acl WHERE acl.grantee=0 AND acl.privilege_type='CONNECT') AND ({})))",
                allowed.join(" OR ")
            )
        }
    }
}

fn development_revision(company: &str) -> String {
    format!(
        "{:x}",
        Sha256::digest(format!("scheduled-legal-development-v1:{company}").as_bytes())
    )
}

fn scheduled_revision(
    company: &str,
    kind: &str,
    rollout: Option<&str>,
    latest: Option<&str>,
    engineering: Option<&str>,
    allowed: bool,
) -> String {
    format!(
        "{:x}",
        Sha256::digest(
            format!(
                "legal-scheduled-release/v1|{company}|{kind}|{rollout:?}|{latest:?}|{engineering:?}|{allowed}"
            )
            .as_bytes()
        )
    )
}

async fn require_release_transaction(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("LEGAL_RELEASE_TRANSACTION_REQUIRED").into());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?
        != "serializable"
    {
        return Err(PersistenceError::new("LEGAL_RELEASE_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

/// Real scheduled Legal release reader over the censused scheduled shapes
/// in this crate (`scheduledFeaturePredicate` TRUE / unbuilt-prod / built /
/// engineering forms), mirroring PMS `PgScheduledLegalReader` +
/// platform-administration `PgLegalReleaseReader` decisions without a PMS
/// dependency: development always allows, production allows on an accepted
/// built release for pilot/available rollout or on a proven engineering
/// attestation, and the unbuilt production shape never allows. The
/// production flag, artifact stamp and attestation facts are
/// composition-supplied trusted configuration (validated at construction,
/// hostile facts rejected fail-closed); source locks stay with the caller.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PgScheduledLegalReader {
    production: bool,
    stamp: Option<String>,
    engineering: Option<LegalEngineeringAttestation>,
}

impl PgScheduledLegalReader {
    pub fn new(
        production: bool,
        stamp: Option<String>,
        engineering: Option<LegalEngineeringAttestation>,
    ) -> Option<Self> {
        if stamp
            .as_deref()
            .is_some_and(|value| !valid_release_stamp(value))
        {
            return None;
        }
        if let Some(attestation) = &engineering
            && (!valid_attestation(attestation)
                || stamp
                    .as_deref()
                    .is_some_and(|value| value != attestation.software_version))
            {
                return None;
            }
        Some(Self {
            production,
            stamp,
            engineering,
        })
    }

    /// Non-production (development) release: always allowed, mirroring
    /// `ScheduledReleaseMode::Development`.
    pub fn development() -> Self {
        Self {
            production: false,
            stamp: None,
            engineering: None,
        }
    }

    /// Production with no artifact stamp and no attestation: the unbuilt
    /// shape serves and never allows.
    pub fn production_unbuilt() -> Self {
        Self {
            production: true,
            stamp: None,
            engineering: None,
        }
    }

    fn kind(&self) -> &'static str {
        if self.engineering.is_some() {
            "engineering"
        } else if self.stamp.is_some() {
            "built"
        } else {
            "prod"
        }
    }

    /// The `SELECT <probe>` statement for the current shape (`$1` company,
    /// `$2` now, engineering binds `$3`..`$6`). Pure and byte-stable:
    /// the fragment-rendering tests pin it without a database.
    fn probe_sql(&self) -> String {
        if let Some(attestation) = &self.engineering {
            let accepted = accepted_release_sql(&attestation.software_version);
            let identity = engineering_identity_sql(attestation);
            format!(
                "SELECT (({accepted}) OR ({identity} AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=$1 AND engineering.run_id=$3 AND engineering.source_fingerprint=$4 AND engineering.software_version=$5 AND engineering.release_manifest_sha256=$6 AND engineering.enabled AND engineering.expires_at>$2)))"
            )
        } else if let Some(stamp) = &self.stamp {
            format!("SELECT {}", accepted_release_sql(stamp))
        } else {
            format!("SELECT {PROD_SCHEDULED_SQL}")
        }
    }
}

impl LegalDestructionReleasePort for PgScheduledLegalReader {
    async fn release(
        &mut self,
        c: &mut PgConnection,
        company: &CompanyId,
        now: i64,
    ) -> Result<LegalReleaseObservation, Error> {
        if !self.production {
            return Ok(LegalReleaseObservation {
                allowed: true,
                revision: development_revision(company.as_str()),
            });
        }
        require_release_transaction(c).await?;
        let sql = self.probe_sql();
        let allowed: bool = if let Some(attestation) = &self.engineering {
            sqlx::query_scalar(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(company.as_str())
                .bind(now)
                .bind(&attestation.run)
                .bind(&attestation.source_fingerprint)
                .bind(&attestation.software_version)
                .bind(&attestation.file_manifest_sha256)
                .fetch_one(&mut *c)
                .await?
        } else if self.stamp.is_some() {
            sqlx::query_scalar(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(company.as_str())
                .bind(now)
                .fetch_one(&mut *c)
                .await?
        } else {
            sqlx::query_scalar(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(company.as_str())
                .fetch_one(&mut *c)
                .await?
        };
        let rollout: Option<String> = sqlx::query_scalar(
            "SELECT rollout_state FROM company_feature_rollouts WHERE company_id=$1 AND module_id='legal' FOR SHARE",
        )
        .bind(company.as_str())
        .fetch_optional(&mut *c)
        .await?;
        let latest: Option<String> = sqlx::query_scalar(
            "SELECT id||'|'||software_version||'|'||configuration_revision||'|'||setup_version||'|'||(revoked_at IS NOT NULL) FROM company_release_acceptances WHERE company_id=$1 AND scope_version='legal-th-operations-v1' ORDER BY created_at DESC,id DESC LIMIT 1 FOR SHARE",
        )
        .bind(company.as_str())
        .fetch_optional(&mut *c)
        .await?;
        let engineering: Option<String> = match &self.engineering {
            Some(attestation) => {
                sqlx::query_scalar(
                    "SELECT run_id||'|'||source_fingerprint||'|'||software_version||'|'||release_manifest_sha256||'|'||enabled||'|'||expires_at FROM engineering_verification_contexts WHERE company_id=$1 AND run_id=$2 AND source_fingerprint=$3 AND software_version=$4 AND release_manifest_sha256=$5 FOR SHARE",
                )
                .bind(company.as_str())
                .bind(&attestation.run)
                .bind(&attestation.source_fingerprint)
                .bind(&attestation.software_version)
                .bind(&attestation.file_manifest_sha256)
                .fetch_optional(&mut *c)
                .await?
            }
            None => None,
        };
        Ok(LegalReleaseObservation {
            allowed,
            revision: scheduled_revision(
                company.as_str(),
                self.kind(),
                rollout.as_deref(),
                latest.as_deref(),
                engineering.as_deref(),
                allowed,
            ),
        })
    }
}

/// The five Legal purchase capabilities, censused in this crate's
/// purchase-history plans (`purchases.ts`, portal purchase ports): every
/// one is offered by package `legal` version 1 with no dependencies.
pub const LEGAL_PURCHASE_CAPABILITIES: &[&str] = &[
    "legal.contracts",
    "legal.matters",
    "legal.obligations",
    "legal.documents",
    "legal.access",
];

const LEGAL_PACKAGE_ID: &str = "legal";
const LEGAL_PACKAGE_VERSION: i64 = 1;
const LEGAL_CATALOGUE_FINGERPRINT: &str = "legal-package-v1/no-dependencies";
const MAX_SAFE_INTEGER: i64 = 9007199254740991;

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
struct PurchaseGrantRow {
    company_id: String,
    package_id: String,
    package_version: i64,
    state: String,
    starts_at: i64,
    ends_at: Option<i64>,
    version: i64,
    reason: Option<String>,
    evidence: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
struct PurchaseHistoryRow {
    company_id: String,
    package_id: String,
    package_version: i64,
    source_grant_version: i64,
    source_event_id: String,
    retained_at: i64,
}

/// Fail-closed requirement validation: bounded, and only the five Legal
/// capabilities this reader's censused catalogue can decide. An unknown
/// capability is unavailable, never a guessed denial or grant.
fn validate_purchase_requirements(requirements: &[LegalPurchaseRequirement]) -> Result<(), Error> {
    if requirements.is_empty()
        || requirements.len() > 256
        || requirements.iter().any(|requirement| {
            requirement.capability.is_empty()
                || requirement.capability.chars().count() > 128
                || !LEGAL_PURCHASE_CAPABILITIES.contains(&requirement.capability.as_str())
        })
    {
        return Err(purchase_unavailable());
    }
    Ok(())
}

fn grant_usable(grant: &PurchaseGrantRow, now: i64) -> bool {
    grant.state == "active" && grant.ends_at.is_none_or(|end| end > now)
}

/// Pure decision mirroring Commercial `purchased_capability` over the
/// censused Legal catalogue (package `legal` v1 offers all five
/// capabilities, no dependencies): history reads the grants/history
/// union, new work needs a usable grant, settle-existing needs a started
/// non-inactive grant.
fn purchase_granted(
    grants: &[PurchaseGrantRow],
    history: &[PurchaseHistoryRow],
    company: &str,
    capability: &str,
    purpose: LegalPurchasePurpose,
    now: i64,
) -> bool {
    if !LEGAL_PURCHASE_CAPABILITIES.contains(&capability) {
        return false;
    }
    let started = |grant: &PurchaseGrantRow| {
        grant.company_id == company
            && grant.starts_at <= now
            && grant.package_id == LEGAL_PACKAGE_ID
            && grant.package_version == LEGAL_PACKAGE_VERSION
    };
    match purpose {
        LegalPurchasePurpose::History => {
            grants
                .iter()
                .any(|grant| started(grant) && grant.state != "inactive")
                || history.iter().any(|right| {
                    right.company_id == company
                        && right.package_id == LEGAL_PACKAGE_ID
                        && right.package_version == LEGAL_PACKAGE_VERSION
                        && (0..=MAX_SAFE_INTEGER).contains(&right.retained_at)
                        && right.retained_at <= now
                        && (1..=MAX_SAFE_INTEGER).contains(&right.source_grant_version)
                        && !right.source_event_id.is_empty()
                })
        }
        LegalPurchasePurpose::NewWork => grants
            .iter()
            .any(|grant| started(grant) && grant_usable(grant, now)),
        LegalPurchasePurpose::SettleExisting => grants
            .iter()
            .any(|grant| started(grant) && grant.state != "inactive"),
    }
}

fn mode_permits(mode: LegalCommercialMode, granted: bool) -> bool {
    mode != LegalCommercialMode::Enforced || granted
}

/// Witness revision over the exact facts read, mirroring Commercial's:
/// clock ticks alone do not invalidate evidence, but start/expiry and
/// retention boundaries do.
fn purchase_revision(
    company: &str,
    grants: &[PurchaseGrantRow],
    history: &[PurchaseHistoryRow],
    now: i64,
) -> Result<String, Error> {
    let phases: Vec<&str> = grants
        .iter()
        .map(|grant| {
            if grant.starts_at > now {
                "future"
            } else if grant.ends_at.is_some_and(|end| end <= now) {
                "expired"
            } else {
                "current"
            }
        })
        .collect();
    let retained: Vec<bool> = history
        .iter()
        .map(|right| right.retained_at <= now)
        .collect();
    let bytes = serde_json::to_vec(&(
        "legal-company-purchase/v1",
        company,
        LEGAL_CATALOGUE_FINGERPRINT,
        grants,
        history,
        phases,
        retained,
    ))
    .map_err(|_| PersistenceError::new("LEGAL_PURCHASE_REVISION_ENCODING"))?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

async fn require_purchase_transaction(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("LEGAL_PURCHASE_TRANSACTION_REQUIRED").into());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?
        != "serializable"
    {
        return Err(PersistenceError::new("LEGAL_PURCHASE_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

/// Real Commercial purchase/history port over the purchase-history plans
/// censused in this crate: reads the company's grants and retained
/// history rights `FOR SHARE` on the caller's serializable unit and
/// decides each Legal capability/purpose exactly like Commercial's
/// catalogue decision for package `legal` v1 (see [`purchase_granted`]).
/// Disabled/shadow modes permit (observation only), enforced requires
/// every right. Read-only: the caller retains the Commercial source
/// locks before its snapshot.
#[derive(Debug, Default, Clone, Copy)]
pub struct PgCompanyPurchaseReader;

impl LegalDestructionPurchasePort for PgCompanyPurchaseReader {
    async fn purchases(
        &mut self,
        c: &mut PgConnection,
        company: &CompanyId,
        requirements: &[LegalPurchaseRequirement],
        mode: LegalCommercialMode,
        now: i64,
    ) -> Result<LegalPurchaseObservation, Error> {
        validate_purchase_requirements(requirements)?;
        require_purchase_transaction(c).await?;
        let grant_rows = sqlx::query(
            "SELECT company_id,package_id,package_version::bigint AS package_version,state,starts_at,ends_at,version::bigint AS version,reason,evidence FROM company_package_grants WHERE company_id=$1 ORDER BY package_id FOR SHARE",
        )
        .bind(company.as_str())
        .fetch_all(&mut *c)
        .await?;
        let mut grants = Vec::with_capacity(grant_rows.len());
        for row in &grant_rows {
            grants.push(PurchaseGrantRow {
                company_id: row.try_get("company_id")?,
                package_id: row.try_get("package_id")?,
                package_version: row.try_get("package_version")?,
                state: row.try_get("state")?,
                starts_at: row.try_get("starts_at")?,
                ends_at: row.try_get("ends_at")?,
                version: row.try_get("version")?,
                reason: row.try_get("reason")?,
                evidence: row.try_get("evidence")?,
            });
        }
        let history_rows = sqlx::query(
            "SELECT company_id,package_id,package_version::bigint AS package_version,source_grant_version::bigint AS source_grant_version,source_event_id,retained_at FROM company_package_history_rights WHERE company_id=$1 ORDER BY package_id,package_version FOR SHARE",
        )
        .bind(company.as_str())
        .fetch_all(&mut *c)
        .await?;
        let mut history = Vec::with_capacity(history_rows.len());
        for row in &history_rows {
            history.push(PurchaseHistoryRow {
                company_id: row.try_get("company_id")?,
                package_id: row.try_get("package_id")?,
                package_version: row.try_get("package_version")?,
                source_grant_version: row.try_get("source_grant_version")?,
                source_event_id: row.try_get("source_event_id")?,
                retained_at: row.try_get("retained_at")?,
            });
        }
        let granted = requirements.iter().all(|requirement| {
            purchase_granted(
                &grants,
                &history,
                company.as_str(),
                &requirement.capability,
                requirement.purpose,
                now,
            )
        });
        Ok(LegalPurchaseObservation {
            allowed: mode_permits(mode, granted),
            revision: purchase_revision(company.as_str(), &grants, &history, now)?,
        })
    }
}

/// Owner-local destruction fence. Generic only over the three cross-owner
/// ports; every Legal-owned fact is re-read here on the caller's unit.
#[derive(Debug)]
pub struct PgLegalDestructionFence<I, R, P> {
    company_id: CompanyId,
    now: i64,
    mode: LegalCommercialMode,
    iam: I,
    release: R,
    purchases: P,
}

impl<I, R, P> PgLegalDestructionFence<I, R, P> {
    pub fn new(
        company_id: CompanyId,
        now: i64,
        mode: LegalCommercialMode,
        iam: I,
        release: R,
        purchases: P,
    ) -> Self {
        Self {
            company_id,
            now,
            mode,
            iam,
            release,
            purchases,
        }
    }

    fn scope(&self, company: &str) -> Result<(), Error> {
        if company != self.company_id.as_str() {
            return Err(scope_changed());
        }
        Ok(())
    }

    /// Legal-owned item kind read. A missing item fails closed as unavailable,
    /// mirroring the manifest bridge existence gate.
    async fn kind(
        &mut self,
        c: &mut PgConnection,
        company: &str,
        item: &str,
    ) -> Result<String, Error> {
        let kind: Option<String> =
            sqlx::query_scalar("SELECT kind FROM legal_items WHERE id=$1 AND company_id=$2")
                .bind(item)
                .bind(company)
                .fetch_optional(&mut *c)
                .await?;
        kind.ok_or_else(source_unavailable)
    }

    async fn require_release_and_purchases(
        &mut self,
        c: &mut PgConnection,
        kind: &str,
    ) -> Result<(), Error>
    where
        R: LegalDestructionReleasePort,
        P: LegalDestructionPurchasePort,
    {
        if !self
            .release
            .release(c, &self.company_id, self.now)
            .await?
            .allowed
        {
            return Err(release_denied());
        }
        let requirements = destruction_history_requirements(kind)?;
        let observation = self
            .purchases
            .purchases(c, &self.company_id, &requirements, self.mode, self.now)
            .await?;
        if !observation.allowed {
            return Err(package_required());
        }
        Ok(())
    }
}

impl
    PgLegalDestructionFence<
        FailClosedDestructionIamPort,
        FailClosedDestructionReleasePort,
        FailClosedDestructionPurchasePort,
    >
{
    /// Fence with every cross-owner port fail-closed. It runs the Legal-owned
    /// re-reads and then refuses at the first nested port; composition must
    /// use [`PgLegalDestructionFence::new`] with real ports to authorize.
    pub fn fail_closed(company: &str, now: i64, mode: LegalCommercialMode) -> Result<Self, Error> {
        Ok(Self::new(
            CompanyId::new(company)?,
            now,
            mode,
            FailClosedDestructionIamPort,
            FailClosedDestructionReleasePort,
            FailClosedDestructionPurchasePort,
        ))
    }
}

impl<I, R, P> PgLegalDestructionExternalFence for PgLegalDestructionFence<I, R, P>
where
    I: LegalDestructionIamPort,
    R: LegalDestructionReleasePort,
    P: LegalDestructionPurchasePort,
{
    async fn assert_destruction(
        &mut self,
        c: &mut PgConnection,
        company: &str,
        destruction: &str,
    ) -> Result<(), Error> {
        validate_destruction_binds(company, destruction)?;
        self.scope(company)?;
        let authority = read_legal_queued_authority(c, company, destruction).await?;
        require_independent_review(
            &mut PgIndependentReview::new(c),
            authority.actor_id(),
            authority.requested_by(),
            company,
        )
        .await?;
        self.iam
            .require_current_assignment(c, &authority, self.now)
            .await?;
        let kind = self.kind(c, company, authority.item_id()).await?;
        self.require_release_and_purchases(c, &kind).await
    }

    async fn assert_manifest(
        &mut self,
        c: &mut PgConnection,
        company: &str,
        item: &str,
    ) -> Result<(), Error> {
        validate_manifest_binds(company, item)?;
        self.scope(company)?;
        let kind = self.kind(c, company, item).await?;
        self.require_release_and_purchases(c, &kind).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn business_code(error: &Error) -> (&str, FailureKind) {
        match error {
            Error::Business(business) => (business.code, business.kind),
            Error::Persistence(_) => panic!("expected a business error"),
        }
    }

    #[test]
    fn empty_binds_fail_closed_before_any_sql() {
        for (company, destruction) in [("", "d1"), ("co1", ""), ("", "")] {
            assert_eq!(
                business_code(&validate_destruction_binds(company, destruction).unwrap_err()),
                ("LEGAL_DESTRUCTION_FENCE_INVALID", FailureKind::InvalidInput),
                "{company}/{destruction}"
            );
        }
        for (company, item) in [("", "i1"), ("co1", ""), ("", "")] {
            assert_eq!(
                business_code(&validate_manifest_binds(company, item).unwrap_err()),
                ("LEGAL_DESTRUCTION_FENCE_INVALID", FailureKind::InvalidInput),
                "{company}/{item}"
            );
        }
        assert!(validate_destruction_binds("co1", "d1").is_ok());
        assert!(validate_manifest_binds("co1", "i1").is_ok());
    }

    #[test]
    fn history_requirements_derive_kind_capability_plus_documents() {
        let cases = [
            ("contract", "legal.contracts"),
            ("template", "legal.contracts"),
            ("request", "legal.matters"),
            ("matter", "legal.matters"),
            ("counsel", "legal.matters"),
            ("ip", "legal.matters"),
            ("obligation", "legal.obligations"),
            ("compliance", "legal.obligations"),
            ("license", "legal.obligations"),
            ("corporate", "legal.obligations"),
            ("privacy", "legal.obligations"),
            ("rule", "legal.obligations"),
        ];
        for (kind, capability) in cases {
            let requirements = destruction_history_requirements(kind).unwrap();
            assert_eq!(requirements.len(), 2, "{kind}");
            assert_eq!(requirements[0].capability, capability, "{kind}");
            assert_eq!(
                requirements[0].purpose,
                LegalPurchasePurpose::History,
                "{kind}"
            );
            assert_eq!(requirements[1].capability, "legal.documents", "{kind}");
            assert_eq!(
                requirements[1].purpose,
                LegalPurchasePurpose::History,
                "{kind}"
            );
        }
    }

    #[test]
    fn unknown_kind_fails_closed_with_source_invalid() {
        assert_eq!(
            business_code(&destruction_history_requirements("user-selected-unknown").unwrap_err()),
            ("LEGAL_SOURCE_INVALID", FailureKind::Unavailable)
        );
    }

    #[test]
    fn fail_closed_ports_refuse_with_distinct_unavailable_codes() {
        assert_eq!(
            business_code(&iam_unavailable()),
            (
                "LEGAL_DESTRUCTION_IAM_UNAVAILABLE",
                FailureKind::Unavailable
            )
        );
        assert_eq!(
            business_code(&release_unavailable()),
            (
                "LEGAL_DESTRUCTION_RELEASE_UNAVAILABLE",
                FailureKind::Unavailable
            )
        );
        assert_eq!(
            business_code(&purchase_unavailable()),
            (
                "LEGAL_DESTRUCTION_PURCHASE_UNAVAILABLE",
                FailureKind::Unavailable
            )
        );
        let fence = PgLegalDestructionFence::fail_closed("co1", 1, LegalCommercialMode::Enforced);
        assert!(fence.is_ok());
        assert!(
            PgLegalDestructionFence::fail_closed("", 1, LegalCommercialMode::Enforced).is_err()
        );
    }

    #[test]
    fn denial_codes_match_record_policy_conventions() {
        assert_eq!(
            business_code(&package_required()),
            ("PACKAGE_REQUIRED", FailureKind::Forbidden)
        );
        assert_eq!(
            business_code(&release_denied()),
            ("LEGAL_DESTRUCTION_RELEASE_DENIED", FailureKind::Forbidden)
        );
        assert_eq!(
            business_code(&scope_changed()),
            ("LEGAL_OWNER_SCOPE_CHANGED", FailureKind::InvalidInput)
        );
        assert_eq!(
            business_code(&source_unavailable()),
            ("LEGAL_SOURCE_UNAVAILABLE", FailureKind::NotFound)
        );
    }

    #[test]
    fn blocker_list_names_only_mount_and_manifest_actor() {
        assert_eq!(LEGAL_DESTRUCTION_FENCE_BLOCKERS.len(), 2);
        let joined = LEGAL_DESTRUCTION_FENCE_BLOCKERS.join("\n");
        for needle in [
            "composition_mount",
            "PgLegalDestructionIamPort",
            "PgScheduledLegalReader",
            "PgCompanyPurchaseReader",
            "manifest_actor_iam",
        ] {
            assert!(joined.contains(needle), "missing {needle}");
        }
        for gone in [
            "iam_assignment_current",
            "scheduled_legal_release",
            "commercial_purchase_history",
        ] {
            assert!(!joined.contains(gone), "resolved blocker remains {gone}");
        }
    }

    fn native_binding(expires_at: i64) -> QueuedWorkBinding {
        use erpx_platform_shared_server::public::{AssignmentId, HoldingId, RecordId, UserId};
        QueuedWorkBinding {
            version: 1,
            holding_id: HoldingId::new("h1").unwrap(),
            company_id: CompanyId::new("co1").unwrap(),
            user_id: UserId::new("u1").unwrap(),
            branch_id: None,
            department_id: None,
            branch_slug: None,
            department_slug: None,
            assignment_id: AssignmentId::new("a1").unwrap(),
            assignment_version: 3,
            role: "manager".to_owned(),
            session_id: RecordId::new("s1").unwrap(),
            selection_revision: 9,
            identity_version: 2,
            role_revision: 4,
            hr_appointment_version: None,
            emergency_until: None,
            expires_at,
        }
    }

    #[test]
    fn native_binding_sanity_rejects_expired_and_malformed() {
        let binding = native_binding(2_000);
        assert!(validate_native_binding(&binding, 1_000).is_ok());
        assert_eq!(
            business_code(&validate_native_binding(&binding, 2_000).unwrap_err()),
            ("QUEUED_AUTHORITY_CHANGED", FailureKind::Forbidden)
        );
        let mut stale = native_binding(2_000);
        stale.assignment_version = 0;
        assert!(validate_native_binding(&stale, 1_000).is_err());
        let mut orphan_slug = native_binding(2_000);
        orphan_slug.branch_slug = Some("main".to_owned());
        assert!(validate_native_binding(&orphan_slug, 1_000).is_err());
    }

    #[test]
    fn legacy_extraction_maps_captured_fields_and_tri_state_emergency() {
        let value = serde_json::json!({
            "holdingId":"h1","companyId":"co1","userId":"u1","assignmentId":"a1",
            "role":"manager","branchId":null,"departmentId":"d1",
            "scope":{"kind":"department"},
            "authority":{"sessionId":"s1","revision":9,"assignmentVersion":3},
            "iam":{"identityVersion":2,"roleRevision":4,"hrAppointmentVersion":7,
                   "emergencyUntil":null,"queuedAssignmentVersion":3}
        });
        let inputs = legacy_iam_inputs(&value).unwrap();
        assert_eq!(inputs.company_id, "co1");
        assert_eq!(inputs.role, "manager");
        assert_eq!(inputs.branch_id, None);
        assert_eq!(inputs.department_id.as_deref(), Some("d1"));
        let authority = inputs.authority.as_ref().unwrap();
        assert_eq!(authority.session_id, "s1");
        assert_eq!(authority.revision, 9);
        assert_eq!(authority.assignment_version, 3);
        assert_eq!(inputs.captured.identity_version, Some(2));
        assert_eq!(inputs.captured.role_revision, Some(4));
        assert_eq!(inputs.captured.hr_appointment_version, Some(7));
        assert_eq!(inputs.captured.emergency_until, Some(None));
        assert_eq!(inputs.queued_assignment_version, Some(3));
        assert_eq!(inputs.scope_hint.as_deref(), Some("department"));
        // Absent IAM block skips every captured comparison; a present-null
        // emergency matches only a current null.
        let bare = serde_json::json!({
            "companyId":"co1","userId":"u1","assignmentId":"a1","role":"manager","scope":{}
        });
        let bare = legacy_iam_inputs(&bare).unwrap();
        assert_eq!(bare.captured, CapturedIamAuthority::default());
        assert_eq!(bare.queued_assignment_version, None);
        assert_eq!(bare.authority.is_none(), true);
    }

    #[test]
    fn legacy_extraction_rejects_malformed_shapes_fail_closed() {
        for value in [
            serde_json::json!({"companyId":"co1","role":"manager","authority":{"sessionId":"s1"}}),
            serde_json::json!({"companyId":"co1","role":"manager","branchId":42}),
            serde_json::json!({"companyId":"co1","role":"manager","iam":{"identityVersion":"x"}}),
            serde_json::json!({"companyId":"co1","role":"manager","iam":{"emergencyUntil":true}}),
            serde_json::json!({"role":"manager"}),
        ] {
            assert_eq!(
                business_code(&legacy_iam_inputs(&value).unwrap_err()),
                (
                    "LEGAL_DESTRUCTION_IAM_UNAVAILABLE",
                    FailureKind::Unavailable
                ),
                "{value}"
            );
        }
    }

    fn engineering_attestation(identity: LegalEngineeringIdentity) -> LegalEngineeringAttestation {
        LegalEngineeringAttestation {
            run: "0123456789ab".to_owned(),
            source_fingerprint: "a".repeat(64),
            software_version: format!("release-{}", "a".repeat(64)),
            file_manifest_sha256: "b".repeat(64),
            identity,
        }
    }

    #[test]
    fn scheduled_probes_are_byte_exact_and_hostile_facts_rejected() {
        let prod = PgScheduledLegalReader::production_unbuilt();
        assert_eq!(
            prod.probe_sql(),
            "SELECT EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=$1 AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))"
        );
        let stamp = format!("release-{}", "f".repeat(64));
        let built = PgScheduledLegalReader::new(true, Some(stamp.clone()), None).unwrap();
        let built_sql = built.probe_sql();
        assert_eq!(built_sql.matches(&stamp).count(), 1);
        for marker in [
            "company_id=$1",
            "scope_version='legal-th-operations-v1'",
            "company_legal_release_revisions",
            "company_business_acceptance",
            "setup.status='accepted'",
            "('legal_workflows','legal.manage')",
            "('legal_operations','organization.manage')",
            "iam_assignment_active(reviewer.id,$2)",
            "iam_principal_active(reviewer.user_id,reviewer.company_id,$2)",
            "iam_role_allows(reviewer.role,reviewer.company_id,required.permission)",
            "NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)",
        ] {
            assert!(built_sql.contains(marker), "{marker}");
        }
        let eng = PgScheduledLegalReader::new(
            true,
            None,
            Some(engineering_attestation(
                LegalEngineeringIdentity::BrowserDatabases,
            )),
        )
        .unwrap();
        let eng_sql = eng.probe_sql();
        assert!(eng_sql.contains("current_database() IN ('erpx_browser_0123456789ab_h001_db'"));
        assert!(eng_sql.contains("engineering_verification_contexts engineering"));
        assert!(eng_sql.contains("engineering.run_id=$3"));
        for ((production, stamp, attestation), label) in [
            ((true, Some("unbuilt".to_owned()), None), "unbuilt stamp"),
            (
                (true, Some("release-XYZ".to_owned()), None),
                "hostile stamp",
            ),
            (
                (
                    true,
                    Some(format!("release-{}", "c".repeat(64))),
                    Some(engineering_attestation(
                        LegalEngineeringIdentity::BrowserDatabases,
                    )),
                ),
                "stamp/attestation mismatch",
            ),
        ] {
            assert!(
                PgScheduledLegalReader::new(production, stamp, attestation).is_none(),
                "{label}"
            );
        }
        let mut hostile = engineering_attestation(LegalEngineeringIdentity::BrowserDatabases);
        hostile.software_version = "release-".to_owned();
        assert!(PgScheduledLegalReader::new(true, None, Some(hostile)).is_none());
        let roster = PgScheduledLegalReader::new(
            true,
            None,
            Some(engineering_attestation(
                LegalEngineeringIdentity::NativeRoster {
                    postmaster_started_ms: 1750000000000,
                    entries: vec![
                        LegalRosterEntry {
                            token: "1".repeat(32),
                            oid: 16384,
                        },
                        LegalRosterEntry {
                            token: "2".repeat(32),
                            oid: 16385,
                        },
                        LegalRosterEntry {
                            token: "3".repeat(32),
                            oid: 16386,
                        },
                    ],
                },
            )),
        )
        .unwrap();
        assert!(
            roster
                .probe_sql()
                .contains("/*erpx-native-engineering-fence*/")
        );
        assert!(roster.probe_sql().contains("d.oid=16384::oid"));
    }

    #[test]
    fn scheduled_development_revision_is_deterministic_and_company_scoped() {
        assert_eq!(development_revision("co1"), development_revision("co1"));
        assert_ne!(development_revision("co1"), development_revision("co2"));
        assert_eq!(development_revision("co1").len(), 64);
        let reader = PgScheduledLegalReader::development();
        assert_eq!(reader.kind(), "prod");
        assert_eq!(
            scheduled_revision("co1", "prod", Some("pilot"), None, None, false),
            scheduled_revision("co1", "prod", Some("pilot"), None, None, false)
        );
        assert_ne!(
            scheduled_revision("co1", "prod", Some("pilot"), None, None, false),
            scheduled_revision("co1", "prod", Some("available"), None, None, false)
        );
    }

    fn grant(state: &str, starts_at: i64, ends_at: Option<i64>) -> PurchaseGrantRow {
        PurchaseGrantRow {
            company_id: "co1".to_owned(),
            package_id: "legal".to_owned(),
            package_version: 1,
            state: state.to_owned(),
            starts_at,
            ends_at,
            version: 1,
            reason: None,
            evidence: None,
        }
    }

    fn history_right(retained_at: i64) -> PurchaseHistoryRow {
        PurchaseHistoryRow {
            company_id: "co1".to_owned(),
            package_id: "legal".to_owned(),
            package_version: 1,
            source_grant_version: 1,
            source_event_id: "evt-1".to_owned(),
            retained_at,
        }
    }

    #[test]
    fn purchase_decisions_mirror_commercial_purposes() {
        let now = 1_000;
        let active = vec![grant("active", 0, None)];
        for capability in LEGAL_PURCHASE_CAPABILITIES {
            for purpose in [
                LegalPurchasePurpose::History,
                LegalPurchasePurpose::NewWork,
                LegalPurchasePurpose::SettleExisting,
            ] {
                assert!(
                    purchase_granted(&active, &[], "co1", capability, purpose, now),
                    "{capability}/{purpose:?}"
                );
            }
        }
        // Retained history alone grants history, never new work.
        let retained = vec![history_right(500)];
        assert!(purchase_granted(
            &[],
            &retained,
            "co1",
            "legal.contracts",
            LegalPurchasePurpose::History,
            now
        ));
        assert!(!purchase_granted(
            &[],
            &retained,
            "co1",
            "legal.contracts",
            LegalPurchasePurpose::NewWork,
            now
        ));
        // Draining (expired) grant: settle-existing only.
        let draining = vec![grant("active", 0, Some(500))];
        assert!(purchase_granted(
            &draining,
            &[],
            "co1",
            "legal.matters",
            LegalPurchasePurpose::SettleExisting,
            now
        ));
        assert!(!purchase_granted(
            &draining,
            &[],
            "co1",
            "legal.matters",
            LegalPurchasePurpose::NewWork,
            now
        ));
        assert!(purchase_granted(
            &draining,
            &[],
            "co1",
            "legal.matters",
            LegalPurchasePurpose::History,
            now
        ));
        // Future, inactive, wrong-company and malformed history never grant.
        assert!(!purchase_granted(
            &[grant("active", 2_000, None)],
            &[],
            "co1",
            "legal.access",
            LegalPurchasePurpose::History,
            now
        ));
        assert!(!purchase_granted(
            &[grant("inactive", 0, None)],
            &[],
            "co1",
            "legal.access",
            LegalPurchasePurpose::History,
            now
        ));
        let mut foreign = grant("active", 0, None);
        foreign.company_id = "co2".to_owned();
        assert!(!purchase_granted(
            &[foreign],
            &[],
            "co1",
            "legal.access",
            LegalPurchasePurpose::History,
            now
        ));
        let mut malformed = history_right(500);
        malformed.source_event_id = String::new();
        assert!(!purchase_granted(
            &[],
            &[malformed],
            "co1",
            "legal.access",
            LegalPurchasePurpose::History,
            now
        ));
        assert!(!purchase_granted(
            &active,
            &[],
            "co1",
            "finance.accounting",
            LegalPurchasePurpose::History,
            now
        ));
    }

    #[test]
    fn real_ports_construct_a_fence_alongside_fail_closed_defaults() {
        let fence = PgLegalDestructionFence::new(
            CompanyId::new("co1").unwrap(),
            1_000,
            LegalCommercialMode::Enforced,
            PgLegalDestructionIamPort,
            PgScheduledLegalReader::development(),
            PgCompanyPurchaseReader,
        );
        assert!(format!("{fence:?}").contains("PgScheduledLegalReader"));
        let built =
            PgScheduledLegalReader::new(true, Some(format!("release-{}", "f".repeat(64))), None)
                .unwrap();
        assert_eq!(built.kind(), "built");
        assert_eq!(PgScheduledLegalReader::production_unbuilt().kind(), "prod");
    }

    #[test]
    fn purchase_validation_and_mode_permits_fail_closed() {
        let requirement = |capability: &str| LegalPurchaseRequirement {
            capability: capability.to_owned(),
            purpose: LegalPurchasePurpose::History,
        };
        assert!(validate_purchase_requirements(&[]).is_err());
        assert_eq!(
            business_code(
                &validate_purchase_requirements(&[requirement("finance.accounting")]).unwrap_err()
            ),
            (
                "LEGAL_DESTRUCTION_PURCHASE_UNAVAILABLE",
                FailureKind::Unavailable
            )
        );
        assert!(
            validate_purchase_requirements(&[
                requirement("legal.contracts"),
                requirement("legal.documents"),
            ])
            .is_ok()
        );
        assert!(mode_permits(LegalCommercialMode::Disabled, false));
        assert!(mode_permits(LegalCommercialMode::Shadow, false));
        assert!(!mode_permits(LegalCommercialMode::Enforced, false));
        assert!(mode_permits(LegalCommercialMode::Enforced, true));
        let revision = purchase_revision("co1", &[grant("active", 0, None)], &[], 1_000).unwrap();
        assert_eq!(revision.len(), 64);
        assert_eq!(
            revision,
            purchase_revision("co1", &[grant("active", 0, None)], &[], 2_000).unwrap()
        );
        assert_ne!(
            revision,
            purchase_revision("co1", &[grant("active", 0, Some(500))], &[], 1_000).unwrap()
        );
    }
}
