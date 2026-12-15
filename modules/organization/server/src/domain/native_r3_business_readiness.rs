//! Pure types and invariants for the native business-readiness read.
//!
//! This module owns no SQL and no transport. It describes the exact payload
//! of the retained `GET /api/v1/holdings/{holdingSlug}/business-readiness`
//! handler — the platform-runtime `businessReadiness` application fed by the
//! Organization company-acceptance read and the Platform Administration
//! release status — plus the release-scope catalogue facts the status
//! assembly spreads into its gates.

use crate::adapters::native_acceptance_read::{
    AcceptanceFacts, AcceptanceQuery, AcceptanceResult,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Serialize;
use serde_json::Value;

pub const MAX_REVIEWS: usize = 512;
pub const PRODUCTION_SCOPE: &str = "thai-hotel-v1-crm-analytics";
pub const LEGAL_SCOPE: &str = "legal-th-operations-v1";

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "ORGANIZATION_BUSINESS_READINESS_READ_INVALID",
        "Use one bounded business-readiness read.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ORGANIZATION_BUSINESS_READINESS_READ_UNAVAILABLE",
        "The native business-readiness read is unavailable.",
    )
}

fn forbidden_readiness() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_READINESS_ACCESS_REQUIRED",
        "Use an active Company organization-management assignment to review readiness.",
    )
}

fn forbidden_company_scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_AUTHORITY_REQUIRED",
        "Open the Company workspace to review Company acceptance.",
    )
}

/// Bounded-id validation only. The Holding-scope fence is applied by the
/// application in retained-handler order (readiness gate first, then the
/// company-acceptance scope fence), so it is not folded in here.
pub fn validate_query(query: &AcceptanceQuery) -> Result<(), BusinessError> {
    use crate::adapters::native_acceptance_read::valid_id;
    if !valid_id(&query.company)
        || !valid_id(&query.user)
        || !valid_id(&query.assignment)
        || !valid_id(&query.scope)
        || query.permissions.len() > 128
        || query.person_ids.len() > 128
        || query
            .permissions
            .iter()
            .chain(query.person_ids.iter())
            .any(|value| !valid_id(value))
        || query.branch.as_deref().is_some_and(|value| !valid_id(value))
        || query.department.as_deref().is_some_and(|value| !valid_id(value))
    {
        return Err(invalid());
    }
    Ok(())
}

/// The two retained 403 fences in handler order: the readiness gate
/// (`COMPANY_READINESS_ACCESS_REQUIRED`) before the company-acceptance
/// Holding-scope fence (`COMPANY_AUTHORITY_REQUIRED`).
pub fn require_readiness_scope(
    query: &AcceptanceQuery,
    authority: bool,
) -> Result<(), BusinessError> {
    if query.branch.is_some() || query.department.is_some() || !authority {
        return Err(forbidden_readiness());
    }
    if query.scope != "holding" {
        return Err(forbidden_company_scope());
    }
    Ok(())
}

/// Release scopes use the exact catalogue version strings; anything else is
/// a malformed stored release row.
pub fn parse_scope(value: &str) -> Result<&'static str, BusinessError> {
    if value == PRODUCTION_SCOPE {
        Ok(PRODUCTION_SCOPE)
    } else if value == LEGAL_SCOPE {
        Ok(LEGAL_SCOPE)
    } else {
        Err(unavailable())
    }
}

/// `(id, label, owner, permission)` criteria in retained order, from
/// `criteriaForScope(scope)` in `platform/catalogue/src/production-scope.ts`.
pub fn criteria_for_scope(scope: &str) -> &'static [(&'static str, &'static str, &'static str, &'static str)] {
    if scope == LEGAL_SCOPE {
        LEGAL_CRITERION_DETAILS
    } else {
        PRODUCTION_CRITERION_DETAILS
    }
}

const PRODUCTION_CRITERION_DETAILS: &[(&str, &str, &str, &str)] = &[
    ("documentation", "Current plan, contracts, links and evidence checksums", "Engineering", "organization.manage"),
    ("hotel", "Staff booking through Night Audit, corrections and checkout", "Hotel manager", "pms.approve"),
    ("crm_analytics", "Reviewed identities, lead to confirmed Sales or PMS outcome, posted net revenue, repeat business and scoped CRM reports", "Sales / Hotel manager", "commerce.approve"),
    ("marketing_analytics", "Form intake, campaign/source evidence, first and last touch, explicit posted costs and scoped Marketing reports", "Marketing / Finance", "records.write"),
    ("restaurant", "Kitchen, stock, verified tenders, room charge, refunds and shift close", "Restaurant manager / Finance", "pos.approve"),
    ("procurement", "Request, RFQ, PO, partial receipt, invoice match and supplier reconciliation", "Purchasing / Finance", "organization.manage"),
    ("hr", "Employment, reporting manager, access, roster, time, leave, OT and payroll handoff", "HR", "people.manage"),
    ("thai_payroll", "Independent Thai statutory expected results for every agreed employee group", "Thai payroll specialist", "payroll.approve"),
    ("ai", "Human-confirmed purchase drafts and source-linked day-close assistance, including provider failure", "AI / Source owners", "organization.manage"),
    ("money_access", "Independent approval, stale/repeated commands, revoked access and cross-company denial", "Finance / IT", "finance.approve"),
    ("release", "Lint, typecheck, integration, migration upgrade and production browser acceptance", "Engineering / QA", "organization.manage"),
    ("operations", "Off-machine restore (RPO 1h / RTO 4h), rollback and failed-job alerts", "Operations / IT", "organization.manage"),
    ("hotel_signoff", "Real hotel configuration and two consecutive reconciled day closes", "Hotel manager", "pms.approve"),
    ("payroll_signoff", "HR and Payroll sign-off after one independently reconciled full payroll cycle", "HR / Payroll", "payroll.approve"),
    ("finance_signoff", "Finance sign-off on accounting, settlement and external filing controls", "Finance", "finance.approve"),
];

const LEGAL_CRITERION_DETAILS: &[(&str, &str, &str, &str)] = &[
    ("legal_workflows", "Scoped Legal UAT journeys, independent review and executed copies", "Legal owner / QA", "legal.manage"),
    ("legal_content", "Named legal specialist accepts rules, templates, applicability and Company policy", "Thai legal specialist", "legal.manage"),
    ("legal_access", "Current assignments, confidential membership and cross-Company denial", "IT / Legal reviewer", "organization.manage"),
    ("legal_documents", "Quarantine, scanner, OCR, provenance, private files and legal holds", "IT / Legal reviewer", "legal.manage"),
    ("legal_ai", "Company provider policy, citation evaluation, insufficient evidence and provider failure", "Legal specialist / AI owner", "legal.manage"),
    ("legal_release", "Lint, typecheck, migration upgrade and isolated production browser acceptance", "Engineering / QA", "organization.manage"),
    ("legal_operations", "Jobs, email, off-machine restore (RPO 1h / RTO 4h), rollback and alerts", "Operations / IT", "organization.manage"),
];

/// Mirrors the retained TypeScript `ReleaseRow` shape field for field.
#[derive(Clone, Debug, PartialEq)]
pub struct ReleaseRow {
    pub id: String,
    pub company_id: String,
    pub scope_version: String,
    pub software_version: String,
    pub configuration_revision: i64,
    pub setup_version: i64,
    pub evidence_sha256: String,
    pub evidence_json: String,
    pub requested_by: String,
    pub version: i64,
    pub revoked_at: Option<i64>,
    pub reason: String,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Mirrors the retained TypeScript `ReviewRow` shape field for field.
#[derive(Clone, Debug, PartialEq)]
pub struct ReviewRow {
    pub criterion_id: String,
    pub state: String,
    pub reviewer_id: String,
    pub reason: String,
    pub reviewed_at: i64,
    pub authority_current: bool,
}

/// All facts the release-status assembly needs, gathered in one read unit.
#[derive(Clone, Debug)]
pub struct ReleaseFacts {
    pub row: Option<ReleaseRow>,
    pub revision: Option<i64>,
    pub setup: Option<(i64, String)>,
    pub branches: Option<i64>,
    pub currency_compatible: Option<bool>,
    pub reviews: Vec<ReviewRow>,
}

/// All facts needed by the readiness decision, gathered in one read unit.
#[derive(Clone, Debug)]
pub struct ReadinessFacts {
    pub acceptance: AcceptanceFacts,
    pub release: ReleaseFacts,
}

impl ReadinessFacts {
    pub fn validate(&self) -> Result<(), BusinessError> {
        self.acceptance.validate()?;
        if self.release.reviews.len() > MAX_REVIEWS {
            return Err(unavailable());
        }
        Ok(())
    }
}

/// Mirrors the retained TypeScript `ReleaseInputs` shape field for field.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseInputs {
    pub scope_version: String,
    pub software_version: String,
    pub configuration_revision: i64,
    pub setup_version: i64,
    pub setup_accepted: bool,
    pub establishment_count: i64,
    pub currency_compatible: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseRecord {
    pub id: String,
    pub version: i64,
    pub requested_by: String,
    pub reason: String,
    pub scope_version: String,
    pub software_version: String,
    pub configuration_revision: i64,
    pub setup_version: i64,
    pub evidence_sha256: String,
    pub evidence: Value,
    pub revoked_at: Option<i64>,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Gate {
    pub id: String,
    pub label: String,
    pub owner: String,
    pub permission: String,
    pub state: String,
    pub reviewer_id: Option<String>,
    pub reason: Option<String>,
    pub reviewed_at: Option<i64>,
}

/// Mirrors the retained TypeScript `companyReleaseStatus` result.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ReleaseStatus {
    pub state: String,
    pub inputs: ReleaseInputs,
    pub release: Option<ReleaseRecord>,
    pub gates: Vec<Gate>,
    pub blockers: Vec<String>,
}

/// Field-for-field successor of the retained `inputBlockers(row, inputs)`.
pub fn input_blockers(row: &ReleaseRow, inputs: &ReleaseInputs) -> Vec<String> {
    let mut blockers = Vec::new();
    if matches!(row.revoked_at, Some(value) if value != 0) {
        blockers.push("Release acceptance was revoked.".to_owned());
    }
    if inputs.software_version == "unbuilt" {
        blockers.push("Use an isolated production release build for release acceptance.".to_owned());
    }
    if row.scope_version != inputs.scope_version {
        blockers.push("The release scope changed.".to_owned());
    }
    if row.software_version != inputs.software_version {
        blockers.push("The software build changed.".to_owned());
    }
    if row.configuration_revision != inputs.configuration_revision {
        blockers.push("Material Company configuration changed.".to_owned());
    }
    if !inputs.setup_accepted || row.setup_version != inputs.setup_version {
        blockers.push("Company setup needs current independent acceptance.".to_owned());
    }
    if inputs.scope_version == PRODUCTION_SCOPE && inputs.establishment_count != 1 {
        blockers.push("This release requires exactly one active establishment.".to_owned());
    }
    if !inputs.currency_compatible {
        blockers.push("Company settings must use THB and Thai payroll jurisdiction.".to_owned());
    }
    blockers
}

/// Complete payload of the retained `businessReadiness` read.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadinessResult {
    pub scope: &'static str,
    pub company_sign_off: bool,
    pub setup_sign_off: bool,
    pub release_sign_off: bool,
    pub release_acceptance: ReleaseStatus,
    pub company_acceptance: AcceptanceResult,
    pub evidence_ledger_sha256: String,
    pub capabilities: Value,
    pub scenarios: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadinessEnvelope {
    pub data: ReadinessResult,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query() -> AcceptanceQuery {
        AcceptanceQuery {
            company: "acme-co".into(),
            user: "user-1".into(),
            assignment: "assignment-1".into(),
            permissions: vec!["organization.manage".into()],
            person_ids: vec![],
            scope: "holding".into(),
            branch: None,
            department: None,
        }
    }

    #[test]
    fn readiness_gate_precedes_company_scope_fence() {
        let mut branched = query();
        branched.branch = Some("branch-1".into());
        branched.scope = "branch".into();
        let error = require_readiness_scope(&branched, true).unwrap_err();
        assert_eq!(error.code, "COMPANY_READINESS_ACCESS_REQUIRED");
        let error = require_readiness_scope(&query(), false).unwrap_err();
        assert_eq!(error.code, "COMPANY_READINESS_ACCESS_REQUIRED");
        let mut narrow = query();
        narrow.scope = "branch".into();
        let error = require_readiness_scope(&narrow, true).unwrap_err();
        assert_eq!(error.code, "COMPANY_AUTHORITY_REQUIRED");
        assert!(require_readiness_scope(&query(), true).is_ok());
    }

    #[test]
    fn criteria_match_the_catalogue_counts() {
        assert_eq!(criteria_for_scope(PRODUCTION_SCOPE).len(), 15);
        assert_eq!(criteria_for_scope(LEGAL_SCOPE).len(), 7);
        assert_eq!(criteria_for_scope(PRODUCTION_SCOPE)[0].0, "documentation");
        assert_eq!(criteria_for_scope(LEGAL_SCOPE)[0].0, "legal_workflows");
    }

    #[test]
    fn unbounded_or_malformed_ids_fail_validation() {
        assert!(validate_query(&query()).is_ok());
        let mut bad = query();
        bad.company = "../bad".into();
        assert_eq!(validate_query(&bad), Err(invalid()));
    }
}
