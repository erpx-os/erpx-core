//! Pure Files policy for finance-operations attachment targets.
//!
//! Rust port of the TypeScript internal policy in
//! `domain/attachments/finance-operations-policy.ts` (registry data) and
//! `application/attachments/finance-operations-policy.ts` (decisions).
//! This layer is transport- and persistence-independent: the caller fetches
//! the owner facts through the application ports (see
//! `crate::application::finance_operations_policy`), then applies one of
//! the decision functions here. No owner SQL lives in this module.
//!
//! The actor permission list is the caller's *current* effective
//! intersection (TypeScript `hasPermission`), supplied by composition from
//! the retained assignment. It is never a request claim. Failure codes and
//! messages are exact; the `FailureKind` mapping is
//! 403 -> Forbidden, 404 -> NotFound, 409 -> Conflict, 422 -> InvalidInput.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// Attachment operation, mirroring the TypeScript `AttachmentOperation`
/// union. Every non-`read` operation follows the TypeScript write branch.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Operation {
    Read,
    Write,
    Bind,
    Publish,
    Withdraw,
    Revoke,
    RevokeHistory,
}

impl Operation {
    pub fn is_read(self) -> bool {
        matches!(self, Self::Read)
    }

    /// Wire spelling used by the TypeScript policy surface.
    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "read" => Some(Self::Read),
            "write" => Some(Self::Write),
            "bind" => Some(Self::Bind),
            "publish" => Some(Self::Publish),
            "withdraw" => Some(Self::Withdraw),
            "revoke" => Some(Self::Revoke),
            "revoke-history" => Some(Self::RevokeHistory),
            _ => None,
        }
    }
}

/// Current selected-work actor facts the policy needs. `branch_id` /
/// `department_id` are the selected work scope (`None` or empty means no
/// selector, matching TypeScript truthiness). `assignment_scope` is the
/// TypeScript `assignmentScope` wire value (`platform` / `holding` /
/// `branch` / `department`); `scope_kind` is the TypeScript `scope.kind`
/// (`holding` / `branch` / `department` for a work context). The policy
/// checks the two independently, exactly as in TypeScript.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinanceOperationsActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    /// Current effective permission list.
    pub permissions: Vec<String>,
    pub assignment_scope: String,
    pub scope_kind: String,
}

impl FinanceOperationsActor {
    /// Current effective permission check (TypeScript `hasPermission`).
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    /// Whether a Branch selector is selected (TypeScript truthiness).
    pub fn has_branch_selector(&self) -> bool {
        selected(self.branch_id.as_deref()).is_some()
    }

    /// Whether a Department selector is selected (TypeScript truthiness).
    pub fn has_department_selector(&self) -> bool {
        selected(self.department_id.as_deref()).is_some()
    }

    /// Whether any work-scope selector is selected.
    pub fn has_work_scope_selector(&self) -> bool {
        self.has_branch_selector() || self.has_department_selector()
    }

    /// TypeScript `assignmentScope === "holding"`.
    pub fn assignment_is_holding(&self) -> bool {
        self.assignment_scope == "holding"
    }

    /// TypeScript `scope.kind === "holding"`.
    pub fn scope_is_holding(&self) -> bool {
        self.scope_kind == "holding"
    }
}

/// Owner target row projected to the facts this policy reads (TypeScript
/// `Row`). The owner port returns `None` when the target is not found in
/// the actor's Company. `party_id: None` is SQL NULL (the tax-identity
/// rule is `row.party_id !== null`); the port must select the column.
/// `status: None` behaves like the TypeScript absent field
/// (`String(undefined)` is a member of no allow-list).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinanceOperationsOwnerFacts {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub kind: Option<String>,
    pub status: Option<String>,
    pub party_id: Option<String>,
    pub submitted_by: Option<String>,
}

/// Overtime detail row (TypeScript `db.overtime(actor, targetId)` result):
/// the owner facts plus the requester identity and approval eligibility.
/// The port owns the visibility decision and errors propagate unchanged;
/// this policy applies no workspace-scope check to the returned scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OvertimeFacts {
    pub created_by: String,
    /// TypeScript `approval.canDecide`.
    pub can_decide: bool,
    /// TypeScript `approval.canOverride`.
    pub can_override: bool,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
}

/// Files target scope returned on allow (TypeScript `AttachmentTargetScope`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinanceOperationsScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub editable: bool,
}

/// One Finance record family and its write permission (TypeScript
/// `financeRecords`): `finance.write` everywhere except payment evidence,
/// which is `finance.pay`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FinanceRecord {
    pub target_type: &'static str,
    pub write_permission: &'static str,
}

const fn fin_record(target_type: &'static str, write_permission: &'static str) -> FinanceRecord {
    FinanceRecord {
        target_type,
        write_permission,
    }
}

const FINANCE_RECORDS: [FinanceRecord; 30] = [
    fin_record("finance_billing_correction", "finance.write"),
    fin_record("finance_business_bill", "finance.write"),
    fin_record("finance_plan_edition", "finance.write"),
    fin_record("finance_book_rule", "finance.write"),
    fin_record("finance_book_adjustment", "finance.write"),
    fin_record("finance_bank_match_group", "finance.write"),
    fin_record("finance_collection_case", "finance.write"),
    fin_record("finance_business_contract", "finance.write"),
    fin_record("finance_recognition_run", "finance.write"),
    fin_record("finance_instrument", "finance.write"),
    fin_record("finance_instrument_run", "finance.write"),
    fin_record("finance_asset_policy", "finance.write"),
    fin_record("finance_asset_policy_run", "finance.write"),
    fin_record("finance_group_report", "finance.write"),
    fin_record("finance_ownership_interest", "finance.write"),
    fin_record("finance_acquisition", "finance.write"),
    fin_record("finance_intercompany_pair", "finance.write"),
    fin_record("finance_journal", "finance.write"),
    fin_record("finance_bank_statement", "finance.write"),
    fin_record("finance_bank_transaction", "finance.write"),
    fin_record("finance_period", "finance.write"),
    fin_record("finance_accrual_schedule", "finance.write"),
    fin_record("finance_asset", "finance.write"),
    fin_record("finance_tax_identity", "finance.write"),
    fin_record("finance_lease", "finance.write"),
    fin_record("finance_loan", "finance.write"),
    fin_record("finance_revenue_contract", "finance.write"),
    fin_record("finance_payment", "finance.pay"),
    fin_record("finance_refund_obligation", "finance.pay"),
    fin_record("finance_supplier_batch", "finance.pay"),
];

/// The Finance record for a target type, if this policy owns it.
pub fn finance_record(target_type: &str) -> Option<FinanceRecord> {
    FINANCE_RECORDS
        .iter()
        .copied()
        .find(|record| record.target_type == target_type)
}

/// POS target families (TypeScript `pos_sale` / `pos_refund` / `pos_shift`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PosTarget {
    Sale,
    Refund,
    Shift,
}

impl PosTarget {
    pub fn target_type(self) -> &'static str {
        match self {
            Self::Sale => "pos_sale",
            Self::Refund => "pos_refund",
            Self::Shift => "pos_shift",
        }
    }

    /// Write permission: sales evidence needs `pos.sell`; refunds and
    /// shifts need `pos.approve`.
    pub fn write_permission(self) -> &'static str {
        match self {
            Self::Sale => "pos.sell",
            Self::Refund | Self::Shift => "pos.approve",
        }
    }
}

/// The POS target for a target type.
pub fn pos_target(target_type: &str) -> Option<PosTarget> {
    match target_type {
        "pos_sale" => Some(PosTarget::Sale),
        "pos_refund" => Some(PosTarget::Refund),
        "pos_shift" => Some(PosTarget::Shift),
        _ => None,
    }
}

/// Hospitality (PMS) kind families (TypeScript `pmsKinds`): the owner row
/// kind must match exactly or the target reads as not found.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PmsKindTarget {
    RoomType,
    Guest,
    Reservation,
    Stay,
    Task,
    LostProperty,
}

impl PmsKindTarget {
    pub fn target_type(self) -> &'static str {
        match self {
            Self::RoomType => "pms_room_type",
            Self::Guest => "pms_guest",
            Self::Reservation => "pms_reservation",
            Self::Stay => "pms_stay",
            Self::Task => "pms_task",
            Self::LostProperty => "pms_lost_property",
        }
    }

    /// The owner-row `kind` this target type requires.
    pub fn expected_kind(self) -> &'static str {
        match self {
            Self::RoomType => "room_type",
            Self::Guest => "guest",
            Self::Reservation => "reservation",
            Self::Stay => "stay",
            Self::Task => "task",
            Self::LostProperty => "lost",
        }
    }
}

/// The PMS kind target for a target type.
pub fn pms_kind_target(target_type: &str) -> Option<PmsKindTarget> {
    match target_type {
        "pms_room_type" => Some(PmsKindTarget::RoomType),
        "pms_guest" => Some(PmsKindTarget::Guest),
        "pms_reservation" => Some(PmsKindTarget::Reservation),
        "pms_stay" => Some(PmsKindTarget::Stay),
        "pms_task" => Some(PmsKindTarget::Task),
        "pms_lost_property" => Some(PmsKindTarget::LostProperty),
        _ => None,
    }
}

/// Sanitized IAM evidence targets (TypeScript `iam_review` / `iam_migration`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IamEvidenceTarget {
    Review,
    Migration,
}

impl IamEvidenceTarget {
    pub fn target_type(self) -> &'static str {
        match self {
            Self::Review => "iam_review",
            Self::Migration => "iam_migration",
        }
    }
}

/// Pure target routing for the families this policy covers, in TypeScript
/// evaluation order. Any other target type is not handled here and the
/// caller falls through to the next internal policy (TypeScript returns
/// `null`). Routing is by target type only, exactly as TypeScript; the
/// caller validates the registered `(target_type, purpose_key,
/// component_kind)` policy entry before calling.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinanceOperationsTargetKind {
    Finance(FinanceRecord),
    Pos(PosTarget),
    PmsKind(PmsKindTarget),
    PmsProperty,
    OvertimeRequest,
    TimeEntry,
    OrganizationNode,
    OrganizationChange,
    IamEvidence(IamEvidenceTarget),
    CompanyReleaseAcceptance,
    PeopleProvisionOperation,
    CompanyProvisioning,
}

/// Route one target type, exactly as the TypeScript
/// `authorizeFinanceOperationsAttachmentTarget` branch order does.
pub fn target_kind(target_type: &str) -> Option<FinanceOperationsTargetKind> {
    if let Some(record) = finance_record(target_type) {
        return Some(FinanceOperationsTargetKind::Finance(record));
    }
    if let Some(pos) = pos_target(target_type) {
        return Some(FinanceOperationsTargetKind::Pos(pos));
    }
    if let Some(pms) = pms_kind_target(target_type) {
        return Some(FinanceOperationsTargetKind::PmsKind(pms));
    }
    match target_type {
        "pms_property" => Some(FinanceOperationsTargetKind::PmsProperty),
        "overtime_request" => Some(FinanceOperationsTargetKind::OvertimeRequest),
        "time_entry" => Some(FinanceOperationsTargetKind::TimeEntry),
        "organization_node" => Some(FinanceOperationsTargetKind::OrganizationNode),
        "organization_change" => Some(FinanceOperationsTargetKind::OrganizationChange),
        "iam_review" => Some(FinanceOperationsTargetKind::IamEvidence(
            IamEvidenceTarget::Review,
        )),
        "iam_migration" => Some(FinanceOperationsTargetKind::IamEvidence(
            IamEvidenceTarget::Migration,
        )),
        "company_release_acceptance" => Some(FinanceOperationsTargetKind::CompanyReleaseAcceptance),
        "people_provision_operation" => Some(FinanceOperationsTargetKind::PeopleProvisionOperation),
        "company_provisioning" => Some(FinanceOperationsTargetKind::CompanyProvisioning),
        _ => None,
    }
}

/// Minimal registered-policy projection (TypeScript
/// `financeOperationsAttachmentPolicies`): media types, byte caps and
/// required counts (notably the signer-signature image-only, one-file,
/// one-required rule) stay in the Files attachment registry, which owns
/// them. `portal_upload` is always `false` in this registry.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FinanceOperationsPolicy {
    pub target_type: &'static str,
    pub purpose_key: &'static str,
    pub component_kinds: &'static [&'static str],
    pub classification: &'static str,
    pub max_files: u32,
    pub publication: bool,
}

const fn policy(
    target_type: &'static str,
    purpose_key: &'static str,
    component_kinds: &'static [&'static str],
    classification: &'static str,
    max_files: u32,
    publication: bool,
) -> FinanceOperationsPolicy {
    FinanceOperationsPolicy {
        target_type,
        purpose_key,
        component_kinds,
        classification,
        max_files,
        publication,
    }
}

const RECORD: &[&str] = &["record"];
const ACTION: &[&str] = &["action"];
const RECORD_ACTION: &[&str] = &["record", "action"];

const POLICIES: [FinanceOperationsPolicy; 60] = [
    policy(
        "finance_billing_correction",
        "finance_support",
        RECORD,
        "confidential",
        50,
        false,
    ),
    policy(
        "finance_business_bill",
        "finance_support",
        RECORD,
        "confidential",
        50,
        false,
    ),
    policy(
        "finance_plan_edition",
        "finance_support",
        RECORD,
        "confidential",
        50,
        false,
    ),
    policy(
        "finance_book_rule",
        "finance_support",
        RECORD,
        "confidential",
        50,
        false,
    ),
    policy(
        "finance_book_adjustment",
        "finance_support",
        RECORD,
        "confidential",
        50,
        false,
    ),
    policy(
        "finance_bank_match_group",
        "finance_support",
        RECORD,
        "confidential",
        50,
        false,
    ),
    policy(
        "finance_collection_case",
        "finance_support",
        RECORD,
        "confidential",
        50,
        false,
    ),
    policy(
        "finance_business_contract",
        "finance_support",
        RECORD,
        "confidential",
        50,
        false,
    ),
    policy(
        "finance_recognition_run",
        "finance_support",
        RECORD,
        "confidential",
        50,
        false,
    ),
    policy(
        "finance_instrument",
        "finance_support",
        RECORD,
        "confidential",
        50,
        false,
    ),
    policy(
        "finance_instrument_run",
        "finance_support",
        RECORD,
        "confidential",
        50,
        false,
    ),
    policy(
        "finance_asset_policy",
        "finance_support",
        RECORD,
        "confidential",
        50,
        false,
    ),
    policy(
        "finance_asset_policy_run",
        "finance_support",
        RECORD,
        "confidential",
        50,
        false,
    ),
    policy(
        "finance_group_report",
        "finance_support",
        RECORD,
        "confidential",
        50,
        false,
    ),
    policy(
        "finance_ownership_interest",
        "finance_support",
        RECORD,
        "confidential",
        50,
        false,
    ),
    policy(
        "finance_acquisition",
        "finance_support",
        RECORD,
        "confidential",
        50,
        false,
    ),
    policy(
        "finance_intercompany_pair",
        "finance_support",
        RECORD,
        "confidential",
        50,
        false,
    ),
    policy(
        "finance_journal",
        "journal_support",
        RECORD,
        "confidential",
        50,
        false,
    ),
    policy(
        "finance_bank_statement",
        "bank_statement",
        RECORD,
        "confidential",
        50,
        false,
    ),
    policy(
        "finance_bank_transaction",
        "reconciliation_workpaper",
        ACTION,
        "confidential",
        10,
        false,
    ),
    policy(
        "finance_period",
        "close_workpaper",
        ACTION,
        "confidential",
        50,
        false,
    ),
    policy(
        "finance_accrual_schedule",
        "accrual_support",
        RECORD,
        "confidential",
        50,
        false,
    ),
    policy(
        "finance_asset",
        "asset_support",
        RECORD,
        "confidential",
        50,
        false,
    ),
    policy(
        "finance_tax_identity",
        "signer_signature",
        RECORD,
        "restricted",
        1,
        false,
    ),
    policy(
        "finance_lease",
        "lease_support",
        RECORD,
        "confidential",
        50,
        false,
    ),
    policy(
        "finance_loan",
        "loan_support",
        RECORD,
        "confidential",
        50,
        false,
    ),
    policy(
        "finance_revenue_contract",
        "revenue_support",
        RECORD,
        "confidential",
        50,
        false,
    ),
    policy(
        "finance_payment",
        "payment_proof",
        ACTION,
        "confidential",
        10,
        false,
    ),
    policy(
        "finance_refund_obligation",
        "refund_support",
        RECORD,
        "confidential",
        10,
        false,
    ),
    policy(
        "finance_refund_obligation",
        "refund_proof",
        ACTION,
        "confidential",
        10,
        false,
    ),
    policy(
        "finance_supplier_batch",
        "payment_batch_support",
        RECORD,
        "confidential",
        10,
        false,
    ),
    policy(
        "finance_supplier_batch",
        "payment_proof",
        ACTION,
        "confidential",
        10,
        false,
    ),
    policy(
        "pos_sale",
        "void_evidence",
        ACTION,
        "confidential",
        10,
        false,
    ),
    policy(
        "pos_refund",
        "refund_evidence",
        ACTION,
        "confidential",
        10,
        false,
    ),
    policy(
        "pos_shift",
        "cash_variance",
        ACTION,
        "confidential",
        10,
        false,
    ),
    policy(
        "pms_guest",
        "identity_document",
        RECORD,
        "restricted",
        10,
        false,
    ),
    policy("pms_guest", "consent", RECORD, "restricted", 10, false),
    policy(
        "pms_reservation",
        "voucher",
        RECORD,
        "confidential",
        10,
        false,
    ),
    policy(
        "pms_stay",
        "signed_registration",
        RECORD,
        "restricted",
        10,
        false,
    ),
    policy("pms_stay", "transfer_slip", RECORD, "restricted", 10, false),
    policy("pms_task", "room_photo", ACTION, "confidential", 10, false),
    policy(
        "pms_task",
        "damage_photo",
        ACTION,
        "confidential",
        10,
        false,
    ),
    policy(
        "pms_lost_property",
        "lost_property_photo",
        RECORD_ACTION,
        "confidential",
        10,
        false,
    ),
    policy(
        "pms_lost_property",
        "handover_evidence",
        ACTION,
        "restricted",
        10,
        false,
    ),
    policy(
        "pms_property",
        "ota_reconciliation",
        ACTION,
        "confidential",
        50,
        false,
    ),
    policy(
        "pms_property",
        "booking_media",
        RECORD,
        "internal",
        24,
        true,
    ),
    policy(
        "pms_room_type",
        "booking_media",
        RECORD,
        "internal",
        24,
        true,
    ),
    policy(
        "overtime_request",
        "planned_evidence",
        ACTION,
        "confidential",
        10,
        false,
    ),
    policy(
        "overtime_request",
        "actual_evidence",
        ACTION,
        "confidential",
        10,
        false,
    ),
    policy(
        "overtime_request",
        "exception_evidence",
        ACTION,
        "confidential",
        10,
        false,
    ),
    policy(
        "time_entry",
        "corrected_entry_proof",
        ACTION,
        "confidential",
        10,
        false,
    ),
    policy(
        "organization_node",
        "registration",
        RECORD,
        "confidential",
        50,
        false,
    ),
    policy(
        "organization_node",
        "license",
        RECORD,
        "confidential",
        50,
        false,
    ),
    policy(
        "organization_node",
        "branch_permit",
        RECORD,
        "confidential",
        50,
        false,
    ),
    policy(
        "organization_change",
        "org_change_proof",
        ACTION,
        "restricted",
        10,
        false,
    ),
    policy(
        "iam_review",
        "sanitized_review_evidence",
        RECORD_ACTION,
        "restricted",
        10,
        false,
    ),
    policy(
        "iam_migration",
        "migration_evidence",
        RECORD_ACTION,
        "restricted",
        10,
        false,
    ),
    policy(
        "company_release_acceptance",
        "sanitized_release_evidence",
        RECORD_ACTION,
        "restricted",
        10,
        false,
    ),
    policy(
        "people_provision_operation",
        "sanitized_provisioning_evidence",
        RECORD_ACTION,
        "restricted",
        10,
        false,
    ),
    policy(
        "company_provisioning",
        "sanitized_provisioning_evidence",
        RECORD,
        "restricted",
        10,
        false,
    ),
];

pub fn finance_operations_policies() -> &'static [FinanceOperationsPolicy] {
    &POLICIES
}

/// Purpose keys that must never be registered for attachment evidence
/// (TypeScript `forbiddenAttachmentPurposeKeys`).
pub const FORBIDDEN_ATTACHMENT_PURPOSE_KEYS: [&str; 5] = [
    "password",
    "private_key",
    "secret",
    "config_dump",
    "database_dump",
];

/// Targets whose uploads must be sanitized review artifacts
/// (TypeScript `sanitizedEvidenceTargets`).
pub const SANITIZED_EVIDENCE_TARGETS: [&str; 5] = [
    "iam_review",
    "iam_migration",
    "company_release_acceptance",
    "people_provision_operation",
    "company_provisioning",
];

/// TypeScript `requiresSanitizedEvidenceAttestation`.
pub fn requires_sanitized_evidence_attestation(target_type: &str) -> bool {
    SANITIZED_EVIDENCE_TARGETS.contains(&target_type)
}

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

fn forbidden(message: &'static str) -> BusinessError {
    err(FailureKind::Forbidden, "ATTACHMENT_FORBIDDEN", message)
}

fn forbidden_default() -> BusinessError {
    forbidden("Your current assignment cannot access files for this record.")
}

fn owner_not_found() -> BusinessError {
    err(
        FailureKind::NotFound,
        "ATTACHMENT_TARGET_NOT_FOUND",
        "The file owner was not found in this Company.",
    )
}

/// Selected work scope selector: `None` or empty means no selector,
/// matching TypeScript truthiness in the scope checks.
fn selected(selector: Option<&str>) -> Option<&str> {
    selector.filter(|value| !value.is_empty())
}

/// Loose workspace scope (TypeScript `assertWorkspaceScope`): a selected
/// branch/department only conflicts with a row that carries a different
/// one.
fn assert_workspace_scope(
    actor: &FinanceOperationsActor,
    row: &FinanceOperationsOwnerFacts,
) -> Result<(), BusinessError> {
    if let Some(branch) = selected(actor.branch_id.as_deref()) {
        if let Some(row_branch) = selected(row.branch_id.as_deref()) {
            if branch != row_branch {
                return Err(err(
                    FailureKind::Forbidden,
                    "ATTACHMENT_SCOPE_FORBIDDEN",
                    "The file owner is outside your Branch scope.",
                ));
            }
        }
    }
    if let Some(department) = selected(actor.department_id.as_deref()) {
        if let Some(row_department) = selected(row.department_id.as_deref()) {
            if department != row_department {
                return Err(err(
                    FailureKind::Forbidden,
                    "ATTACHMENT_SCOPE_FORBIDDEN",
                    "The file owner is outside your Department scope.",
                ));
            }
        }
    }
    Ok(())
}

/// TypeScript `ownerRow`: not-found first, then workspace scope.
fn owner_row<'a>(
    actor: &FinanceOperationsActor,
    row: Option<&'a FinanceOperationsOwnerFacts>,
) -> Result<&'a FinanceOperationsOwnerFacts, BusinessError> {
    let row = row.ok_or_else(owner_not_found)?;
    assert_workspace_scope(actor, row)?;
    Ok(row)
}

fn target_scope(row: &FinanceOperationsOwnerFacts, operation: Operation) -> FinanceOperationsScope {
    FinanceOperationsScope {
        company_id: row.company_id.clone(),
        branch_id: row.branch_id.clone(),
        department_id: row.department_id.clone(),
        version: row.version,
        editable: !operation.is_read(),
    }
}

/// Shared scope for the families that only need the owner row on allow.
fn owner_scope(
    actor: &FinanceOperationsActor,
    operation: Operation,
    row: Option<&FinanceOperationsOwnerFacts>,
) -> Result<FinanceOperationsScope, BusinessError> {
    Ok(target_scope(owner_row(actor, row)?, operation))
}

/// Permission a Finance write requires: the supplier-batch support record
/// takes `finance.write` even though the batch family otherwise pays with
/// `finance.pay`.
pub fn finance_required_permission(
    record: FinanceRecord,
    purpose_key: &str,
    operation: Operation,
) -> &'static str {
    if operation.is_read() {
        "finance.read"
    } else if record.target_type == "finance_supplier_batch"
        && purpose_key == "payment_batch_support"
    {
        "finance.write"
    } else {
        record.write_permission
    }
}

/// Finance permission pre-check (TypeScript first branch): runs before the
/// owner read. Writes to period, payment and supplier-batch evidence —
/// and refund proof — additionally require a Company Finance assignment
/// (no selected Branch or Department).
pub fn finance_precheck(
    actor: &FinanceOperationsActor,
    record: FinanceRecord,
    purpose_key: &str,
    operation: Operation,
) -> Result<(), BusinessError> {
    if !actor.has_permission(finance_required_permission(record, purpose_key, operation)) {
        return Err(forbidden_default());
    }
    let company_scoped_write = matches!(
        record.target_type,
        "finance_period" | "finance_payment" | "finance_supplier_batch"
    ) || (record.target_type == "finance_refund_obligation"
        && purpose_key == "refund_proof");
    if !operation.is_read() && company_scoped_write && actor.has_work_scope_selector() {
        return Err(forbidden(
            "Use a Company Finance assignment to manage this evidence.",
        ));
    }
    Ok(())
}

fn is_group_finance_target(target_type: &str) -> bool {
    matches!(
        target_type,
        "finance_group_report"
            | "finance_ownership_interest"
            | "finance_acquisition"
            | "finance_intercompany_pair"
    )
}

/// Finance scope after [`finance_precheck`]: owner row, then the
/// `finance_support` group-holding and retained-evidence lock rules, the
/// tax-identity signer rules, and finally the period readiness rule — in
/// TypeScript order.
pub fn finance_scope(
    actor: &FinanceOperationsActor,
    record: FinanceRecord,
    purpose_key: &str,
    operation: Operation,
    row: Option<&FinanceOperationsOwnerFacts>,
) -> Result<FinanceOperationsScope, BusinessError> {
    let row = owner_row(actor, row)?;
    if purpose_key == "finance_support" {
        if is_group_finance_target(record.target_type) && !actor.scope_is_holding() {
            return Err(forbidden(
                "Use Holding Finance authority to manage group evidence.",
            ));
        }
        let unlocked = row.status.as_deref() == Some("draft")
            || (record.target_type == "finance_bank_match_group"
                && row.status.as_deref() == Some("proposed"));
        if !operation.is_read() && !unlocked {
            return Err(err(
                FailureKind::Conflict,
                "ATTACHMENT_TARGET_LOCKED",
                "Retained Finance evidence is locked after review. Prepare a corrected owner edition before changing its documents.",
            ));
        }
    }
    if record.target_type == "finance_tax_identity" {
        if actor.has_work_scope_selector() || row.party_id.is_some() {
            return Err(forbidden(
                "Scanned signer evidence belongs to the Company payer's tax identity.",
            ));
        }
        if !operation.is_read() && row.status.as_deref() != Some("draft") {
            return Err(err(
                FailureKind::Conflict,
                "ATTACHMENT_TARGET_LOCKED",
                "Prepare a new tax identity revision to change an approved signer source.",
            ));
        }
    }
    if record.target_type == "finance_period" && row.version < 1 {
        return Err(err(
            FailureKind::Conflict,
            "ATTACHMENT_TARGET_NOT_READY",
            "Begin the period close before attaching close workpapers.",
        ));
    }
    Ok(target_scope(row, operation))
}

/// POS permission pre-check: `pos.read` to read, the family's write
/// permission otherwise. Runs before the owner read.
pub fn pos_precheck(
    actor: &FinanceOperationsActor,
    target: PosTarget,
    operation: Operation,
) -> Result<(), BusinessError> {
    let permission = if operation.is_read() {
        "pos.read"
    } else {
        target.write_permission()
    };
    if !actor.has_permission(permission) {
        return Err(forbidden_default());
    }
    Ok(())
}

/// POS scope after [`pos_precheck`]. The TypeScript `readOwner2` /
/// `readOwner3` ternary reads the same owner row for every POS target.
pub fn pos_scope(
    actor: &FinanceOperationsActor,
    operation: Operation,
    row: Option<&FinanceOperationsOwnerFacts>,
) -> Result<FinanceOperationsScope, BusinessError> {
    owner_scope(actor, operation, row)
}

/// TypeScript `pmsWritePermission`: booking media is configuration
/// authority for every hotel target; the OTA-reconciliation property
/// purpose is cashier authority; anything else audited falls back to
/// `pms.audit`.
pub fn pms_write_permission(target_type: &str, purpose_key: &str) -> &'static str {
    if purpose_key == "booking_media" {
        "pms.configure"
    } else if matches!(target_type, "pms_guest" | "pms_reservation") {
        "pms.reservations"
    } else if target_type == "pms_stay" {
        "pms.frontdesk"
    } else if target_type == "pms_task" {
        "pms.housekeeping"
    } else if target_type == "pms_lost_property" {
        "pms.housekeeping"
    } else if target_type == "pms_property" && purpose_key == "ota_reconciliation" {
        "pms.cashier"
    } else {
        "pms.audit"
    }
}

fn pms_permission(
    actor: &FinanceOperationsActor,
    target_type: &str,
    purpose_key: &str,
    operation: Operation,
) -> Result<(), BusinessError> {
    let permission = if operation.is_read() {
        "pms.read"
    } else {
        pms_write_permission(target_type, purpose_key)
    };
    if !actor.has_permission(permission) {
        return Err(forbidden_default());
    }
    Ok(())
}

/// PMS-kind permission pre-check: `pms.read` to read, the write permission
/// for the purpose otherwise. Runs before the owner read.
pub fn pms_kind_precheck(
    actor: &FinanceOperationsActor,
    target: PmsKindTarget,
    purpose_key: &str,
    operation: Operation,
) -> Result<(), BusinessError> {
    pms_permission(actor, target.target_type(), purpose_key, operation)
}

/// PMS-kind scope after [`pms_kind_precheck`]: the owner row kind must
/// match the target family or the record reads as not found.
pub fn pms_kind_scope(
    actor: &FinanceOperationsActor,
    target: PmsKindTarget,
    operation: Operation,
    row: Option<&FinanceOperationsOwnerFacts>,
) -> Result<FinanceOperationsScope, BusinessError> {
    let row = owner_row(actor, row)?;
    if row.kind.as_deref() != Some(target.expected_kind()) {
        return Err(err(
            FailureKind::NotFound,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "The selected hotel record does not match this file owner type.",
        ));
    }
    Ok(target_scope(row, operation))
}

/// PMS-property permission pre-check (same permission rule as the kind
/// families). Runs before the owner read.
pub fn pms_property_precheck(
    actor: &FinanceOperationsActor,
    purpose_key: &str,
    operation: Operation,
) -> Result<(), BusinessError> {
    pms_permission(actor, "pms_property", purpose_key, operation)
}

/// PMS-property scope after [`pms_property_precheck`]: no kind check.
pub fn pms_property_scope(
    actor: &FinanceOperationsActor,
    operation: Operation,
    row: Option<&FinanceOperationsOwnerFacts>,
) -> Result<FinanceOperationsScope, BusinessError> {
    owner_scope(actor, operation, row)
}

/// Overtime scope: the detail is fetched first (the port owns visibility)
/// and writes require the requester or a currently eligible reviewer.
/// Unlike the other families there is no workspace-scope check and no
/// permission check here — the returned scope is the detail's own scope.
pub fn overtime_scope(
    actor: &FinanceOperationsActor,
    operation: Operation,
    detail: &OvertimeFacts,
) -> Result<FinanceOperationsScope, BusinessError> {
    let own = detail.created_by == actor.user_id;
    if !operation.is_read() && !own && !detail.can_decide && !detail.can_override {
        return Err(forbidden(
            "Only the requester or current eligible reviewer can manage overtime evidence.",
        ));
    }
    Ok(FinanceOperationsScope {
        company_id: detail.company_id.clone(),
        branch_id: detail.branch_id.clone(),
        department_id: detail.department_id.clone(),
        version: detail.version,
        editable: !operation.is_read(),
    })
}

/// Time-entry scope: the owner row is fetched first (including workspace
/// scope), then reads need the submitter or `people.time.manage`, and
/// writes need the submitter on an editable (`draft` / `submitted` /
/// `rejected`) entry.
pub fn time_entry_scope(
    actor: &FinanceOperationsActor,
    operation: Operation,
    row: Option<&FinanceOperationsOwnerFacts>,
) -> Result<FinanceOperationsScope, BusinessError> {
    let row = owner_row(actor, row)?;
    let owner = row.submitted_by.as_deref() == Some(actor.user_id.as_str());
    if operation.is_read() {
        if !owner && !actor.has_permission("people.time.manage") {
            return Err(forbidden_default());
        }
    } else if !owner
        || !matches!(
            row.status.as_deref(),
            Some("draft" | "submitted" | "rejected")
        )
    {
        return Err(forbidden(
            "Only the employee who submitted an editable time entry can attach correction proof.",
        ));
    }
    Ok(target_scope(row, operation))
}

/// Organization-node permission pre-check: `organization.manage` for
/// every operation, plus a holding assignment for writes. Runs before
/// the owner read.
pub fn organization_node_precheck(
    actor: &FinanceOperationsActor,
    operation: Operation,
) -> Result<(), BusinessError> {
    if !actor.has_permission("organization.manage") {
        return Err(forbidden_default());
    }
    if !operation.is_read() && !actor.assignment_is_holding() {
        return Err(forbidden(
            "Use Company Organization authority to manage official organization documents.",
        ));
    }
    Ok(())
}

/// Organization-node scope after [`organization_node_precheck`]: a
/// `branch_permit` purpose belongs only to a Branch or Headquarters
/// record.
pub fn organization_node_scope(
    actor: &FinanceOperationsActor,
    purpose_key: &str,
    operation: Operation,
    row: Option<&FinanceOperationsOwnerFacts>,
) -> Result<FinanceOperationsScope, BusinessError> {
    let row = owner_row(actor, row)?;
    if purpose_key == "branch_permit"
        && !matches!(row.kind.as_deref(), Some("branch" | "headquarters"))
    {
        return Err(err(
            FailureKind::InvalidInput,
            "ATTACHMENT_PURPOSE_OWNER",
            "A branch permit may be attached only to a Branch or Headquarters record.",
        ));
    }
    Ok(target_scope(row, operation))
}

/// Organization-change permission pre-check: `organization.manage` and a
/// holding assignment for every operation. Runs before the owner read.
pub fn organization_change_precheck(actor: &FinanceOperationsActor) -> Result<(), BusinessError> {
    if !actor.has_permission("organization.manage") || !actor.assignment_is_holding() {
        return Err(forbidden(
            "Use Company Organization authority to manage organization-change evidence.",
        ));
    }
    Ok(())
}

/// Organization-change scope after [`organization_change_precheck`].
pub fn organization_change_scope(
    actor: &FinanceOperationsActor,
    operation: Operation,
    row: Option<&FinanceOperationsOwnerFacts>,
) -> Result<FinanceOperationsScope, BusinessError> {
    owner_scope(actor, operation, row)
}

/// IAM-evidence permission pre-check: `iam.manage` and a holding
/// assignment for every operation. Runs before the owner read.
pub fn iam_evidence_precheck(actor: &FinanceOperationsActor) -> Result<(), BusinessError> {
    if !actor.has_permission("iam.manage") || !actor.assignment_is_holding() {
        return Err(forbidden(
            "Company IAM authority is required for sanitized access evidence.",
        ));
    }
    Ok(())
}

/// IAM-evidence scope after [`iam_evidence_precheck`].
pub fn iam_evidence_scope(
    actor: &FinanceOperationsActor,
    operation: Operation,
    row: Option<&FinanceOperationsOwnerFacts>,
) -> Result<FinanceOperationsScope, BusinessError> {
    owner_scope(actor, operation, row)
}

/// Company-release permission pre-check: `records.read` to read,
/// `organization.manage` otherwise, plus a holding assignment. Runs
/// before the owner read.
pub fn company_release_precheck(
    actor: &FinanceOperationsActor,
    operation: Operation,
) -> Result<(), BusinessError> {
    let permission = if operation.is_read() {
        "records.read"
    } else {
        "organization.manage"
    };
    if !actor.has_permission(permission) || !actor.assignment_is_holding() {
        return Err(forbidden(
            "Company release evidence requires Company authority.",
        ));
    }
    Ok(())
}

/// Company-release scope after [`company_release_precheck`].
pub fn company_release_scope(
    actor: &FinanceOperationsActor,
    operation: Operation,
    row: Option<&FinanceOperationsOwnerFacts>,
) -> Result<FinanceOperationsScope, BusinessError> {
    owner_scope(actor, operation, row)
}

/// People-provisioning permission pre-check: `iam.read` to read,
/// `iam.directory.apply` otherwise, plus a holding assignment. Runs
/// before the owner read.
pub fn people_provision_precheck(
    actor: &FinanceOperationsActor,
    operation: Operation,
) -> Result<(), BusinessError> {
    let permission = if operation.is_read() {
        "iam.read"
    } else {
        "iam.directory.apply"
    };
    if !actor.has_permission(permission) || !actor.assignment_is_holding() {
        return Err(forbidden("Company IT provisioning authority is required."));
    }
    Ok(())
}

/// People-provisioning scope after [`people_provision_precheck`].
pub fn people_provision_scope(
    actor: &FinanceOperationsActor,
    operation: Operation,
    row: Option<&FinanceOperationsOwnerFacts>,
) -> Result<FinanceOperationsScope, BusinessError> {
    owner_scope(actor, operation, row)
}

/// Company-provisioning permission pre-check: `organization.manage` and
/// a holding assignment for every operation. Runs before the owner read.
pub fn company_provisioning_precheck(actor: &FinanceOperationsActor) -> Result<(), BusinessError> {
    if !actor.has_permission("organization.manage") || !actor.assignment_is_holding() {
        return Err(forbidden(
            "Company provisioning evidence requires Company authority.",
        ));
    }
    Ok(())
}

/// Company-provisioning scope after [`company_provisioning_precheck`].
pub fn company_provisioning_scope(
    actor: &FinanceOperationsActor,
    operation: Operation,
    row: Option<&FinanceOperationsOwnerFacts>,
) -> Result<FinanceOperationsScope, BusinessError> {
    owner_scope(actor, operation, row)
}

/// NFKC's ASCII-relevant part (fullwidth ASCII and ideographic space)
/// followed by Unicode lowercase, matching the TypeScript
/// `normalize("NFKC").toLocaleLowerCase()` for the ASCII vocabulary the
/// metadata patterns match.
fn metadata_label(filename: &str, caption: Option<&str>) -> String {
    format!("{filename}\n{}", caption.unwrap_or(""))
        .chars()
        .map(|character| {
            let code = character as u32;
            if (0xff01..=0xff5e).contains(&code) {
                char::from_u32(code - 0xfee0).unwrap_or(character)
            } else if character == '\u{3000}' {
                ' '
            } else {
                character
            }
        })
        .collect::<String>()
        .to_lowercase()
}

fn is_lower(byte: u8) -> bool {
    byte.is_ascii_lowercase()
}

fn is_separator(byte: u8) -> bool {
    matches!(
        byte,
        b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c | b'_' | b'.' | b'-'
    )
}

fn find_from(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.len() > haystack.len() || from > haystack.len() - needle.len() {
        return None;
    }
    (from..=haystack.len() - needle.len())
        .find(|start| &haystack[*start..start + needle.len()] == needle)
}

fn skip_separators(label: &[u8], mut index: usize) -> usize {
    while index < label.len() && is_separator(label[index]) {
        index += 1;
    }
    index
}

fn starts_with(label: &[u8], index: usize, word: &[u8]) -> bool {
    label.len() >= index + word.len() && &label[index..index + word.len()] == word
}

/// `/(^|[^a-z])(password|passwd|secret|credential)s?([^a-z]|$)/`
fn has_credential_word(label: &[u8]) -> bool {
    for word in [
        &b"password"[..],
        &b"passwd"[..],
        &b"secret"[..],
        &b"credential"[..],
    ] {
        let mut from = 0;
        while let Some(start) = find_from(label, word, from) {
            let before_ok = start == 0 || !is_lower(label[start - 1]);
            let after = start + word.len();
            let direct_ok = label.get(after).is_none_or(|byte| !is_lower(*byte));
            let plural_ok = label.get(after) == Some(&b's')
                && label.get(after + 1).is_none_or(|byte| !is_lower(*byte));
            if before_ok && (direct_ok || plural_ok) {
                return true;
            }
            from = start + 1;
        }
    }
    false
}

/// `/private[\s_.-]*key/`
fn has_private_key(label: &[u8]) -> bool {
    let mut from = 0;
    while let Some(start) = find_from(label, b"private", from) {
        if starts_with(label, skip_separators(label, start + 7), b"key") {
            return true;
        }
        from = start + 1;
    }
    false
}

/// `/(^|[/\\._-])id_(rsa|dsa|ecdsa|ed25519)([^a-z]|$)/`
fn has_key_file(label: &[u8]) -> bool {
    for kind in [&b"rsa"[..], &b"dsa"[..], &b"ecdsa"[..], &b"ed25519"[..]] {
        let mut needle = b"id_".to_vec();
        needle.extend_from_slice(kind);
        let mut from = 0;
        while let Some(start) = find_from(label, &needle, from) {
            let before_ok =
                start == 0 || matches!(label[start - 1], b'/' | b'\\' | b'.' | b'_' | b'-');
            let after = start + needle.len();
            let after_ok = label.get(after).is_none_or(|byte| !is_lower(*byte));
            if before_ok && after_ok {
                return true;
            }
            from = start + 1;
        }
    }
    false
}

/// `/(^|[/\\._-])?\.env(?:[^a-z0-9]|$)/` — the prefix group is optional,
/// so any `.env` at a non-alphanumeric boundary matches.
fn has_env_file(label: &[u8]) -> bool {
    let mut from = 0;
    while let Some(start) = find_from(label, b".env", from) {
        let after = start + 4;
        if label
            .get(after)
            .is_none_or(|byte| !byte.is_ascii_alphanumeric())
        {
            return true;
        }
        from = start + 1;
    }
    false
}

fn has_dump_word(label: &[u8], mut index: usize) -> bool {
    index = skip_separators(label, index);
    [&b"dump"[..], &b"export"[..], &b"backup"[..]]
        .iter()
        .any(|word| starts_with(label, index, word))
}

/// `/(config|configuration)[\s_.-]*(dump|export|backup)/`
fn has_config_dump(label: &[u8]) -> bool {
    let mut from = 0;
    while let Some(start) = find_from(label, b"config", from) {
        if has_dump_word(label, start + 6)
            || (starts_with(label, start, b"configuration") && has_dump_word(label, start + 13))
        {
            return true;
        }
        from = start + 1;
    }
    false
}

/// `/(database|db)[\s_.-]*(dump|export|backup)/`
fn has_database_dump(label: &[u8]) -> bool {
    for word in [&b"database"[..], &b"db"[..]] {
        let mut from = 0;
        while let Some(start) = find_from(label, word, from) {
            if has_dump_word(label, start + word.len()) {
                return true;
            }
            from = start + 1;
        }
    }
    false
}

/// `/\.(pem|key|p12|pfx|sql|dump|bak|sqlite|sqlite3|db)([^a-z0-9]|$)/`
fn has_sensitive_extension(label: &[u8]) -> bool {
    for extension in [
        &b"pem"[..],
        &b"key"[..],
        &b"p12"[..],
        &b"pfx"[..],
        &b"sql"[..],
        &b"dump"[..],
        &b"bak"[..],
        &b"sqlite"[..],
        &b"sqlite3"[..],
        &b"db"[..],
    ] {
        let mut needle = vec![b'.'];
        needle.extend_from_slice(extension);
        let mut from = 0;
        while let Some(start) = find_from(label, &needle, from) {
            let after = start + needle.len();
            if label
                .get(after)
                .is_none_or(|byte| !byte.is_ascii_alphanumeric())
            {
                return true;
            }
            from = start + 1;
        }
    }
    false
}

/// Filename/caption defense for sanitized-evidence targets, mirroring
/// TypeScript `assertSanitizedEvidenceMetadata`. The defense is
/// intentionally stricter than MIME validation: ordinary documents with
/// sensitive system-material names or captions are rejected with the
/// exact 422 failure. Non-sanitized targets are not checked.
pub fn assert_sanitized_evidence_metadata(
    target_type: &str,
    filename: &str,
    caption: Option<&str>,
) -> Result<(), BusinessError> {
    if !requires_sanitized_evidence_attestation(target_type) {
        return Ok(());
    }
    let label = metadata_label(filename, caption).into_bytes();
    let unsafe_metadata = has_credential_word(&label)
        || has_private_key(&label)
        || has_key_file(&label)
        || has_env_file(&label)
        || has_config_dump(&label)
        || has_database_dump(&label)
        || has_sensitive_extension(&label);
    if unsafe_metadata {
        return Err(err(
            FailureKind::InvalidInput,
            "ATTACHMENT_SENSITIVE_SYSTEM_MATERIAL",
            "Passwords, private keys, secrets, configuration exports and database dumps must never be uploaded. Attach only a sanitized review artifact.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> FinanceOperationsActor {
        FinanceOperationsActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            permissions: vec![],
            assignment_scope: "holding".into(),
            scope_kind: "holding".into(),
        }
    }

    fn grant(actor: &mut FinanceOperationsActor, permissions: &[&str]) {
        actor.permissions = permissions.iter().map(|value| value.to_string()).collect();
    }

    fn row() -> FinanceOperationsOwnerFacts {
        FinanceOperationsOwnerFacts {
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: Some("dept".into()),
            version: 3,
            kind: Some("branch".into()),
            status: Some("draft".into()),
            party_id: None,
            submitted_by: Some("user-1".into()),
        }
    }

    fn assert_err(error: BusinessError, kind: FailureKind, code: &str, message: &str) {
        assert_eq!(error.kind, kind, "kind for {code}");
        assert_eq!(error.code, code);
        assert_eq!(error.message, message);
    }

    const DEFAULT_FORBIDDEN: (FailureKind, &str, &str) = (
        FailureKind::Forbidden,
        "ATTACHMENT_FORBIDDEN",
        "Your current assignment cannot access files for this record.",
    );

    #[test]
    fn routing_covers_each_family_and_rejects_unknown_targets() {
        use FinanceOperationsTargetKind as K;
        let journal = finance_record("finance_journal").unwrap();
        assert_eq!(journal.write_permission, "finance.write");
        assert_eq!(target_kind("finance_journal"), Some(K::Finance(journal)));
        assert_eq!(
            finance_record("finance_payment").unwrap().write_permission,
            "finance.pay"
        );
        assert_eq!(
            finance_record("finance_supplier_batch")
                .unwrap()
                .write_permission,
            "finance.pay"
        );
        assert!(target_kind("finance_payment").is_some());
        assert_eq!(target_kind("pos_sale"), Some(K::Pos(PosTarget::Sale)));
        assert_eq!(target_kind("pos_refund"), Some(K::Pos(PosTarget::Refund)));
        assert_eq!(target_kind("pos_shift"), Some(K::Pos(PosTarget::Shift)));
        assert_eq!(
            target_kind("pms_guest"),
            Some(K::PmsKind(PmsKindTarget::Guest))
        );
        assert_eq!(
            target_kind("pms_room_type"),
            Some(K::PmsKind(PmsKindTarget::RoomType))
        );
        assert_eq!(target_kind("pms_property"), Some(K::PmsProperty));
        assert_eq!(target_kind("overtime_request"), Some(K::OvertimeRequest));
        assert_eq!(target_kind("time_entry"), Some(K::TimeEntry));
        assert_eq!(target_kind("organization_node"), Some(K::OrganizationNode));
        assert_eq!(
            target_kind("organization_change"),
            Some(K::OrganizationChange)
        );
        assert_eq!(
            target_kind("iam_review"),
            Some(K::IamEvidence(IamEvidenceTarget::Review))
        );
        assert_eq!(
            target_kind("iam_migration"),
            Some(K::IamEvidence(IamEvidenceTarget::Migration))
        );
        assert_eq!(
            target_kind("company_release_acceptance"),
            Some(K::CompanyReleaseAcceptance)
        );
        assert_eq!(
            target_kind("people_provision_operation"),
            Some(K::PeopleProvisionOperation)
        );
        assert_eq!(
            target_kind("company_provisioning"),
            Some(K::CompanyProvisioning)
        );
        assert_eq!(target_kind("project"), None);
        assert_eq!(target_kind("finance_private_anything"), None);
        assert_eq!(target_kind(""), None);

        // Every registered policy target type routes somewhere.
        for policy in finance_operations_policies() {
            assert!(
                target_kind(policy.target_type).is_some(),
                "{}",
                policy.target_type
            );
        }
        assert_eq!(PmsKindTarget::LostProperty.expected_kind(), "lost");
        assert_eq!(PosTarget::Sale.write_permission(), "pos.sell");
        assert_eq!(PosTarget::Shift.write_permission(), "pos.approve");
    }

    #[test]
    fn operation_wire_spellings_match_typescript() {
        assert_eq!(Operation::from_wire("read"), Some(Operation::Read));
        assert_eq!(Operation::from_wire("bind"), Some(Operation::Bind));
        assert_eq!(
            Operation::from_wire("revoke-history"),
            Some(Operation::RevokeHistory)
        );
        assert_eq!(Operation::from_wire("delete"), None);
        assert!(Operation::Read.is_read());
        assert!(!Operation::Publish.is_read());
    }

    #[test]
    fn registered_policies_match_typescript_registry() {
        let actual = finance_operations_policies()
            .iter()
            .map(|p| {
                (
                    p.target_type,
                    p.purpose_key,
                    p.component_kinds.join("+"),
                    p.classification,
                    p.max_files,
                    p.publication,
                )
            })
            .collect::<Vec<_>>();
        let expected_raw: [(&str, &str, &str, &str, u32, bool); 60] = [
            (
                "finance_billing_correction",
                "finance_support",
                "record",
                "confidential",
                50,
                false,
            ),
            (
                "finance_business_bill",
                "finance_support",
                "record",
                "confidential",
                50,
                false,
            ),
            (
                "finance_plan_edition",
                "finance_support",
                "record",
                "confidential",
                50,
                false,
            ),
            (
                "finance_book_rule",
                "finance_support",
                "record",
                "confidential",
                50,
                false,
            ),
            (
                "finance_book_adjustment",
                "finance_support",
                "record",
                "confidential",
                50,
                false,
            ),
            (
                "finance_bank_match_group",
                "finance_support",
                "record",
                "confidential",
                50,
                false,
            ),
            (
                "finance_collection_case",
                "finance_support",
                "record",
                "confidential",
                50,
                false,
            ),
            (
                "finance_business_contract",
                "finance_support",
                "record",
                "confidential",
                50,
                false,
            ),
            (
                "finance_recognition_run",
                "finance_support",
                "record",
                "confidential",
                50,
                false,
            ),
            (
                "finance_instrument",
                "finance_support",
                "record",
                "confidential",
                50,
                false,
            ),
            (
                "finance_instrument_run",
                "finance_support",
                "record",
                "confidential",
                50,
                false,
            ),
            (
                "finance_asset_policy",
                "finance_support",
                "record",
                "confidential",
                50,
                false,
            ),
            (
                "finance_asset_policy_run",
                "finance_support",
                "record",
                "confidential",
                50,
                false,
            ),
            (
                "finance_group_report",
                "finance_support",
                "record",
                "confidential",
                50,
                false,
            ),
            (
                "finance_ownership_interest",
                "finance_support",
                "record",
                "confidential",
                50,
                false,
            ),
            (
                "finance_acquisition",
                "finance_support",
                "record",
                "confidential",
                50,
                false,
            ),
            (
                "finance_intercompany_pair",
                "finance_support",
                "record",
                "confidential",
                50,
                false,
            ),
            (
                "finance_journal",
                "journal_support",
                "record",
                "confidential",
                50,
                false,
            ),
            (
                "finance_bank_statement",
                "bank_statement",
                "record",
                "confidential",
                50,
                false,
            ),
            (
                "finance_bank_transaction",
                "reconciliation_workpaper",
                "action",
                "confidential",
                10,
                false,
            ),
            (
                "finance_period",
                "close_workpaper",
                "action",
                "confidential",
                50,
                false,
            ),
            (
                "finance_accrual_schedule",
                "accrual_support",
                "record",
                "confidential",
                50,
                false,
            ),
            (
                "finance_asset",
                "asset_support",
                "record",
                "confidential",
                50,
                false,
            ),
            (
                "finance_tax_identity",
                "signer_signature",
                "record",
                "restricted",
                1,
                false,
            ),
            (
                "finance_lease",
                "lease_support",
                "record",
                "confidential",
                50,
                false,
            ),
            (
                "finance_loan",
                "loan_support",
                "record",
                "confidential",
                50,
                false,
            ),
            (
                "finance_revenue_contract",
                "revenue_support",
                "record",
                "confidential",
                50,
                false,
            ),
            (
                "finance_payment",
                "payment_proof",
                "action",
                "confidential",
                10,
                false,
            ),
            (
                "finance_refund_obligation",
                "refund_support",
                "record",
                "confidential",
                10,
                false,
            ),
            (
                "finance_refund_obligation",
                "refund_proof",
                "action",
                "confidential",
                10,
                false,
            ),
            (
                "finance_supplier_batch",
                "payment_batch_support",
                "record",
                "confidential",
                10,
                false,
            ),
            (
                "finance_supplier_batch",
                "payment_proof",
                "action",
                "confidential",
                10,
                false,
            ),
            (
                "pos_sale",
                "void_evidence",
                "action",
                "confidential",
                10,
                false,
            ),
            (
                "pos_refund",
                "refund_evidence",
                "action",
                "confidential",
                10,
                false,
            ),
            (
                "pos_shift",
                "cash_variance",
                "action",
                "confidential",
                10,
                false,
            ),
            (
                "pms_guest",
                "identity_document",
                "record",
                "restricted",
                10,
                false,
            ),
            ("pms_guest", "consent", "record", "restricted", 10, false),
            (
                "pms_reservation",
                "voucher",
                "record",
                "confidential",
                10,
                false,
            ),
            (
                "pms_stay",
                "signed_registration",
                "record",
                "restricted",
                10,
                false,
            ),
            (
                "pms_stay",
                "transfer_slip",
                "record",
                "restricted",
                10,
                false,
            ),
            (
                "pms_task",
                "room_photo",
                "action",
                "confidential",
                10,
                false,
            ),
            (
                "pms_task",
                "damage_photo",
                "action",
                "confidential",
                10,
                false,
            ),
            (
                "pms_lost_property",
                "lost_property_photo",
                "record+action",
                "confidential",
                10,
                false,
            ),
            (
                "pms_lost_property",
                "handover_evidence",
                "action",
                "restricted",
                10,
                false,
            ),
            (
                "pms_property",
                "ota_reconciliation",
                "action",
                "confidential",
                50,
                false,
            ),
            (
                "pms_property",
                "booking_media",
                "record",
                "internal",
                24,
                true,
            ),
            (
                "pms_room_type",
                "booking_media",
                "record",
                "internal",
                24,
                true,
            ),
            (
                "overtime_request",
                "planned_evidence",
                "action",
                "confidential",
                10,
                false,
            ),
            (
                "overtime_request",
                "actual_evidence",
                "action",
                "confidential",
                10,
                false,
            ),
            (
                "overtime_request",
                "exception_evidence",
                "action",
                "confidential",
                10,
                false,
            ),
            (
                "time_entry",
                "corrected_entry_proof",
                "action",
                "confidential",
                10,
                false,
            ),
            (
                "organization_node",
                "registration",
                "record",
                "confidential",
                50,
                false,
            ),
            (
                "organization_node",
                "license",
                "record",
                "confidential",
                50,
                false,
            ),
            (
                "organization_node",
                "branch_permit",
                "record",
                "confidential",
                50,
                false,
            ),
            (
                "organization_change",
                "org_change_proof",
                "action",
                "restricted",
                10,
                false,
            ),
            (
                "iam_review",
                "sanitized_review_evidence",
                "record+action",
                "restricted",
                10,
                false,
            ),
            (
                "iam_migration",
                "migration_evidence",
                "record+action",
                "restricted",
                10,
                false,
            ),
            (
                "company_release_acceptance",
                "sanitized_release_evidence",
                "record+action",
                "restricted",
                10,
                false,
            ),
            (
                "people_provision_operation",
                "sanitized_provisioning_evidence",
                "record+action",
                "restricted",
                10,
                false,
            ),
            (
                "company_provisioning",
                "sanitized_provisioning_evidence",
                "record",
                "restricted",
                10,
                false,
            ),
        ];
        let expected: Vec<(&str, &str, String, &str, u32, bool)> = expected_raw
            .into_iter()
            .map(|e| (e.0, e.1, e.2.to_string(), e.3, e.4, e.5))
            .collect();
        assert_eq!(actual.len(), 60);
        assert_eq!(actual, expected);
        // No duplicate (target, purpose) registration.
        let mut pairs: Vec<(&str, &str)> = actual.iter().map(|p| (p.0, p.1)).collect();
        pairs.sort();
        pairs.dedup();
        assert_eq!(pairs.len(), actual.len());
    }

    #[test]
    fn finance_permissions_follow_read_write_and_pay_families() {
        let journal = finance_record("finance_journal").unwrap();
        let payment = finance_record("finance_payment").unwrap();
        let batch = finance_record("finance_supplier_batch").unwrap();
        assert_eq!(
            finance_required_permission(journal, "journal_support", Operation::Read),
            "finance.read"
        );
        assert_eq!(
            finance_required_permission(journal, "journal_support", Operation::Write),
            "finance.write"
        );
        assert_eq!(
            finance_required_permission(payment, "payment_proof", Operation::Bind),
            "finance.pay"
        );
        // Supplier-batch support writes take finance.write; proof takes pay.
        assert_eq!(
            finance_required_permission(batch, "payment_batch_support", Operation::Write),
            "finance.write"
        );
        assert_eq!(
            finance_required_permission(batch, "payment_proof", Operation::Write),
            "finance.pay"
        );

        let mut reader = actor();
        grant(&mut reader, &["finance.read"]);
        assert!(finance_precheck(&reader, journal, "journal_support", Operation::Read).is_ok());
        assert_err(
            finance_precheck(&reader, journal, "journal_support", Operation::Write).unwrap_err(),
            DEFAULT_FORBIDDEN.0,
            DEFAULT_FORBIDDEN.1,
            DEFAULT_FORBIDDEN.2,
        );

        let mut writer = actor();
        grant(&mut writer, &["finance.write"]);
        let scope = finance_scope(
            &writer,
            journal,
            "journal_support",
            Operation::Write,
            Some(&row()),
        )
        .unwrap();
        assert!(scope.editable);
        assert_eq!(scope.version, 3);
        // finance.write does not satisfy a finance.pay family.
        assert_err(
            finance_precheck(&writer, payment, "payment_proof", Operation::Write).unwrap_err(),
            DEFAULT_FORBIDDEN.0,
            DEFAULT_FORBIDDEN.1,
            DEFAULT_FORBIDDEN.2,
        );
        grant(&mut writer, &["finance.pay"]);
        assert!(finance_precheck(&writer, payment, "payment_proof", Operation::Write).is_ok());
    }

    #[test]
    fn finance_company_scoped_writes_reject_branch_and_department_assignments() {
        let period = finance_record("finance_period").unwrap();
        let refund = finance_record("finance_refund_obligation").unwrap();
        let batch = finance_record("finance_supplier_batch").unwrap();
        let mut scoped = actor();
        grant(&mut scoped, &["finance.write", "finance.pay"]);
        scoped.branch_id = Some("branch".into());
        let denied = (
            FailureKind::Forbidden,
            "ATTACHMENT_FORBIDDEN",
            "Use a Company Finance assignment to manage this evidence.",
        );
        assert_err(
            finance_precheck(&scoped, period, "close_workpaper", Operation::Write).unwrap_err(),
            denied.0,
            denied.1,
            denied.2,
        );
        assert_err(
            finance_precheck(&scoped, batch, "payment_proof", Operation::Write).unwrap_err(),
            denied.0,
            denied.1,
            denied.2,
        );
        // Reads are not restricted, supporting refund records are not
        // restricted, and an empty selector is no selector.
        assert!(finance_precheck(&scoped, period, "close_workpaper", Operation::Read).is_err()); // finance.read not granted above
        grant(
            &mut scoped,
            &["finance.read", "finance.write", "finance.pay"],
        );
        assert!(finance_precheck(&scoped, period, "close_workpaper", Operation::Read).is_ok());
        scoped.department_id = Some("dept".into());
        assert!(finance_precheck(&scoped, refund, "refund_support", Operation::Write).is_ok());
        assert_err(
            finance_precheck(&scoped, refund, "refund_proof", Operation::Write).unwrap_err(),
            denied.0,
            denied.1,
            denied.2,
        );
        let mut empty = actor();
        grant(&mut empty, &["finance.write"]);
        empty.branch_id = Some(String::new());
        assert!(finance_precheck(&empty, period, "close_workpaper", Operation::Write).is_ok());
    }

    #[test]
    fn finance_support_group_holding_and_retained_lock_rules() {
        let group = finance_record("finance_group_report").unwrap();
        let match_group = finance_record("finance_bank_match_group").unwrap();
        let correction = finance_record("finance_billing_correction").unwrap();
        let mut writer = actor();
        grant(&mut writer, &["finance.write"]);
        // Group evidence needs a holding workspace scope.
        writer.scope_kind = "branch".into();
        assert_err(
            finance_scope(
                &writer,
                group,
                "finance_support",
                Operation::Write,
                Some(&row()),
            )
            .unwrap_err(),
            FailureKind::Forbidden,
            "ATTACHMENT_FORBIDDEN",
            "Use Holding Finance authority to manage group evidence.",
        );
        writer.scope_kind = "holding".into();
        assert!(
            finance_scope(
                &writer,
                group,
                "finance_support",
                Operation::Write,
                Some(&row())
            )
            .is_ok()
        );

        // Retained evidence locks after draft; a proposed bank-match group
        // is the one exception, and reads always continue.
        let locked = (
            FailureKind::Conflict,
            "ATTACHMENT_TARGET_LOCKED",
            "Retained Finance evidence is locked after review. Prepare a corrected owner edition before changing its documents.",
        );
        let mut proposed = row();
        proposed.status = Some("proposed".into());
        assert!(
            finance_scope(
                &writer,
                match_group,
                "finance_support",
                Operation::Write,
                Some(&proposed)
            )
            .is_ok()
        );
        assert_err(
            finance_scope(
                &writer,
                correction,
                "finance_support",
                Operation::Write,
                Some(&proposed),
            )
            .unwrap_err(),
            locked.0,
            locked.1,
            locked.2,
        );
        let mut approved = row();
        approved.status = Some("approved".into());
        assert_err(
            finance_scope(
                &writer,
                match_group,
                "finance_support",
                Operation::Bind,
                Some(&approved),
            )
            .unwrap_err(),
            locked.0,
            locked.1,
            locked.2,
        );
        let mut no_status = row();
        no_status.status = None;
        assert_err(
            finance_scope(
                &writer,
                correction,
                "finance_support",
                Operation::Write,
                Some(&no_status),
            )
            .unwrap_err(),
            locked.0,
            locked.1,
            locked.2,
        );
        assert!(
            finance_scope(
                &writer,
                correction,
                "finance_support",
                Operation::Read,
                Some(&approved)
            )
            .is_ok()
        );
        // Non-finance_support purposes skip the lock entirely.
        let journal = finance_record("finance_journal").unwrap();
        assert!(
            finance_scope(
                &writer,
                journal,
                "journal_support",
                Operation::Write,
                Some(&approved)
            )
            .is_ok()
        );
    }

    #[test]
    fn finance_tax_identity_and_period_readiness_rules() {
        let tax = finance_record("finance_tax_identity").unwrap();
        let period = finance_record("finance_period").unwrap();
        let mut writer = actor();
        grant(&mut writer, &["finance.write", "finance.read"]);

        // A Branch selector forbids signer evidence even before party checks.
        writer.branch_id = Some("branch".into());
        assert_err(
            finance_scope(
                &writer,
                tax,
                "signer_signature",
                Operation::Read,
                Some(&row()),
            )
            .unwrap_err(),
            FailureKind::Forbidden,
            "ATTACHMENT_FORBIDDEN",
            "Scanned signer evidence belongs to the Company payer's tax identity.",
        );
        writer.branch_id = None;
        let mut with_party = row();
        with_party.party_id = Some("party-1".into());
        assert_err(
            finance_scope(
                &writer,
                tax,
                "signer_signature",
                Operation::Write,
                Some(&with_party),
            )
            .unwrap_err(),
            FailureKind::Forbidden,
            "ATTACHMENT_FORBIDDEN",
            "Scanned signer evidence belongs to the Company payer's tax identity.",
        );
        assert!(
            finance_scope(
                &writer,
                tax,
                "signer_signature",
                Operation::Write,
                Some(&row())
            )
            .is_ok()
        );
        let mut approved = row();
        approved.status = Some("approved".into());
        assert_err(
            finance_scope(
                &writer,
                tax,
                "signer_signature",
                Operation::Write,
                Some(&approved),
            )
            .unwrap_err(),
            FailureKind::Conflict,
            "ATTACHMENT_TARGET_LOCKED",
            "Prepare a new tax identity revision to change an approved signer source.",
        );
        assert!(
            finance_scope(
                &writer,
                tax,
                "signer_signature",
                Operation::Read,
                Some(&approved)
            )
            .is_ok()
        );

        let mut unstarted = row();
        unstarted.version = 0;
        assert_err(
            finance_scope(
                &writer,
                period,
                "close_workpaper",
                Operation::Read,
                Some(&unstarted),
            )
            .unwrap_err(),
            FailureKind::Conflict,
            "ATTACHMENT_TARGET_NOT_READY",
            "Begin the period close before attaching close workpapers.",
        );
        let mut started = row();
        started.version = 1;
        assert!(
            finance_scope(
                &writer,
                period,
                "close_workpaper",
                Operation::Write,
                Some(&started)
            )
            .is_ok()
        );
    }

    #[test]
    fn owner_not_found_and_loose_workspace_scope_are_exact() {
        let journal = finance_record("finance_journal").unwrap();
        let mut actor = actor();
        grant(&mut actor, &["finance.read"]);
        assert_err(
            finance_scope(&actor, journal, "journal_support", Operation::Read, None).unwrap_err(),
            FailureKind::NotFound,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "The file owner was not found in this Company.",
        );
        actor.branch_id = Some("other-branch".into());
        assert_err(
            finance_scope(
                &actor,
                journal,
                "journal_support",
                Operation::Read,
                Some(&row()),
            )
            .unwrap_err(),
            FailureKind::Forbidden,
            "ATTACHMENT_SCOPE_FORBIDDEN",
            "The file owner is outside your Branch scope.",
        );
        actor.branch_id = None;
        actor.department_id = Some("other-dept".into());
        assert_err(
            finance_scope(
                &actor,
                journal,
                "journal_support",
                Operation::Read,
                Some(&row()),
            )
            .unwrap_err(),
            FailureKind::Forbidden,
            "ATTACHMENT_SCOPE_FORBIDDEN",
            "The file owner is outside your Department scope.",
        );
        // Loose scope: a row without the selected scope does not conflict,
        // and empty selectors impose nothing.
        let mut scopeless = row();
        scopeless.branch_id = None;
        scopeless.department_id = None;
        assert!(
            finance_scope(
                &actor,
                journal,
                "journal_support",
                Operation::Read,
                Some(&scopeless)
            )
            .is_ok()
        );
        let mut empty = actor.clone();
        empty.department_id = Some(String::new());
        assert!(
            finance_scope(
                &empty,
                journal,
                "journal_support",
                Operation::Read,
                Some(&row())
            )
            .is_ok()
        );
    }

    #[test]
    fn pos_permissions_differ_for_sale_refund_and_shift() {
        let mut seller = actor();
        grant(&mut seller, &["pos.sell"]);
        assert!(pos_precheck(&seller, PosTarget::Sale, Operation::Write).is_ok());
        assert_err(
            pos_precheck(&seller, PosTarget::Refund, Operation::Write).unwrap_err(),
            DEFAULT_FORBIDDEN.0,
            DEFAULT_FORBIDDEN.1,
            DEFAULT_FORBIDDEN.2,
        );
        assert_err(
            pos_precheck(&seller, PosTarget::Sale, Operation::Read).unwrap_err(),
            DEFAULT_FORBIDDEN.0,
            DEFAULT_FORBIDDEN.1,
            DEFAULT_FORBIDDEN.2,
        );
        let mut approver = actor();
        grant(&mut approver, &["pos.approve", "pos.read"]);
        assert!(pos_precheck(&approver, PosTarget::Refund, Operation::Bind).is_ok());
        assert!(pos_precheck(&approver, PosTarget::Shift, Operation::Write).is_ok());
        let scope = pos_scope(&approver, Operation::Write, Some(&row())).unwrap();
        assert!(scope.editable);
        assert_err(
            pos_scope(&approver, Operation::Read, None).unwrap_err(),
            FailureKind::NotFound,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "The file owner was not found in this Company.",
        );
    }

    #[test]
    fn pms_write_permissions_and_kind_mismatch_are_exact() {
        assert_eq!(
            pms_write_permission("pms_guest", "booking_media"),
            "pms.configure"
        );
        assert_eq!(
            pms_write_permission("pms_guest", "identity_document"),
            "pms.reservations"
        );
        assert_eq!(
            pms_write_permission("pms_reservation", "voucher"),
            "pms.reservations"
        );
        assert_eq!(
            pms_write_permission("pms_stay", "transfer_slip"),
            "pms.frontdesk"
        );
        assert_eq!(
            pms_write_permission("pms_task", "room_photo"),
            "pms.housekeeping"
        );
        assert_eq!(
            pms_write_permission("pms_lost_property", "handover_evidence"),
            "pms.housekeeping"
        );
        assert_eq!(
            pms_write_permission("pms_property", "ota_reconciliation"),
            "pms.cashier"
        );
        assert_eq!(
            pms_write_permission("pms_property", "booking_media"),
            "pms.configure"
        );
        assert_eq!(pms_write_permission("pms_property", "other"), "pms.audit");
        assert_eq!(
            pms_write_permission("pms_room_type", "booking_media"),
            "pms.configure"
        );

        let mut frontdesk = actor();
        grant(&mut frontdesk, &["pms.frontdesk"]);
        assert!(
            pms_kind_precheck(
                &frontdesk,
                PmsKindTarget::Stay,
                "transfer_slip",
                Operation::Write
            )
            .is_ok()
        );
        assert_err(
            pms_kind_precheck(
                &frontdesk,
                PmsKindTarget::Guest,
                "consent",
                Operation::Write,
            )
            .unwrap_err(),
            DEFAULT_FORBIDDEN.0,
            DEFAULT_FORBIDDEN.1,
            DEFAULT_FORBIDDEN.2,
        );
        grant(&mut frontdesk, &["pms.read"]);
        assert!(
            pms_kind_precheck(&frontdesk, PmsKindTarget::Guest, "consent", Operation::Read).is_ok()
        );

        let mut guest = row();
        guest.kind = Some("guest".into());
        let scope = pms_kind_scope(
            &frontdesk,
            PmsKindTarget::Guest,
            Operation::Read,
            Some(&guest),
        )
        .unwrap();
        assert!(!scope.editable);
        assert_err(
            pms_kind_scope(
                &frontdesk,
                PmsKindTarget::Reservation,
                Operation::Read,
                Some(&guest),
            )
            .unwrap_err(),
            FailureKind::NotFound,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "The selected hotel record does not match this file owner type.",
        );
        let mut no_kind = row();
        no_kind.kind = None;
        assert_err(
            pms_kind_scope(
                &frontdesk,
                PmsKindTarget::Guest,
                Operation::Read,
                Some(&no_kind),
            )
            .unwrap_err(),
            FailureKind::NotFound,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "The selected hotel record does not match this file owner type.",
        );

        let mut cashier = actor();
        grant(&mut cashier, &["pms.cashier"]);
        assert!(pms_property_precheck(&cashier, "ota_reconciliation", Operation::Write).is_ok());
        assert!(pms_property_scope(&cashier, Operation::Write, Some(&row())).is_ok());
    }

    fn overtime() -> OvertimeFacts {
        OvertimeFacts {
            created_by: "user-1".into(),
            can_decide: false,
            can_override: false,
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: None,
            version: 5,
        }
    }

    #[test]
    fn overtime_writes_require_requester_or_eligible_reviewer() {
        let detail = overtime();
        let scope = overtime_scope(&actor(), Operation::Write, &detail).unwrap();
        assert!(scope.editable);
        assert_eq!(scope.branch_id.as_deref(), Some("branch"));

        let mut other = actor();
        other.user_id = "reviewer-1".into();
        // Reads are unrestricted by this policy and keep the detail scope
        // even when the reader is scoped elsewhere.
        other.branch_id = Some("elsewhere".into());
        let read = overtime_scope(&other, Operation::Read, &detail).unwrap();
        assert!(!read.editable);
        assert_eq!(read.branch_id.as_deref(), Some("branch"));
        assert_err(
            overtime_scope(&other, Operation::Write, &detail).unwrap_err(),
            FailureKind::Forbidden,
            "ATTACHMENT_FORBIDDEN",
            "Only the requester or current eligible reviewer can manage overtime evidence.",
        );
        let mut decidable = detail.clone();
        decidable.can_decide = true;
        assert!(overtime_scope(&other, Operation::Bind, &decidable).is_ok());
        let mut overridable = detail.clone();
        overridable.can_override = true;
        assert!(overtime_scope(&other, Operation::Bind, &overridable).is_ok());
    }

    #[test]
    fn time_entry_read_and_write_ownership_rules_are_exact() {
        let mut entry = row();
        entry.status = Some("submitted".into());
        let submitter = actor();
        assert!(time_entry_scope(&submitter, Operation::Read, Some(&entry)).is_ok());
        assert!(time_entry_scope(&submitter, Operation::Write, Some(&entry)).is_ok());

        let mut manager = actor();
        manager.user_id = "manager-1".into();
        assert_err(
            time_entry_scope(&manager, Operation::Read, Some(&entry)).unwrap_err(),
            DEFAULT_FORBIDDEN.0,
            DEFAULT_FORBIDDEN.1,
            DEFAULT_FORBIDDEN.2,
        );
        grant(&mut manager, &["people.time.manage"]);
        assert!(time_entry_scope(&manager, Operation::Read, Some(&entry)).is_ok());
        // A time manager who is not the submitter still cannot write proof.
        assert_err(
            time_entry_scope(&manager, Operation::Write, Some(&entry)).unwrap_err(),
            FailureKind::Forbidden,
            "ATTACHMENT_FORBIDDEN",
            "Only the employee who submitted an editable time entry can attach correction proof.",
        );

        for status in ["draft", "rejected"] {
            let mut editable = entry.clone();
            editable.status = Some(status.into());
            assert!(time_entry_scope(&submitter, Operation::Bind, Some(&editable)).is_ok());
        }
        let mut approved = entry.clone();
        approved.status = Some("approved".into());
        assert_err(
            time_entry_scope(&submitter, Operation::Write, Some(&approved)).unwrap_err(),
            FailureKind::Forbidden,
            "ATTACHMENT_FORBIDDEN",
            "Only the employee who submitted an editable time entry can attach correction proof.",
        );
        assert_err(
            time_entry_scope(&submitter, Operation::Read, None).unwrap_err(),
            FailureKind::NotFound,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "The file owner was not found in this Company.",
        );
    }

    #[test]
    fn organization_node_permission_assignment_and_branch_permit_rules() {
        let mut nobody = actor();
        assert_err(
            organization_node_precheck(&nobody, Operation::Read).unwrap_err(),
            DEFAULT_FORBIDDEN.0,
            DEFAULT_FORBIDDEN.1,
            DEFAULT_FORBIDDEN.2,
        );
        grant(&mut nobody, &["organization.manage"]);
        assert!(organization_node_precheck(&nobody, Operation::Read).is_ok());
        // Writes need the holding assignment; reads do not.
        nobody.assignment_scope = "branch".into();
        assert!(organization_node_precheck(&nobody, Operation::Read).is_ok());
        assert_err(
            organization_node_precheck(&nobody, Operation::Write).unwrap_err(),
            FailureKind::Forbidden,
            "ATTACHMENT_FORBIDDEN",
            "Use Company Organization authority to manage official organization documents.",
        );
        nobody.assignment_scope = "holding".into();

        let mut headquarters = row();
        headquarters.kind = Some("headquarters".into());
        assert!(
            organization_node_scope(
                &nobody,
                "branch_permit",
                Operation::Write,
                Some(&headquarters)
            )
            .is_ok()
        );
        let mut branch = row();
        branch.kind = Some("branch".into());
        assert!(
            organization_node_scope(&nobody, "branch_permit", Operation::Write, Some(&branch))
                .is_ok()
        );
        let mut company = row();
        company.kind = Some("company".into());
        assert_err(
            organization_node_scope(&nobody, "branch_permit", Operation::Write, Some(&company))
                .unwrap_err(),
            FailureKind::InvalidInput,
            "ATTACHMENT_PURPOSE_OWNER",
            "A branch permit may be attached only to a Branch or Headquarters record.",
        );
        // Other purposes carry no kind restriction.
        assert!(
            organization_node_scope(&nobody, "registration", Operation::Write, Some(&company))
                .is_ok()
        );
    }

    #[test]
    fn holding_assignment_families_require_permission_and_holding_assignment() {
        let denied = |error: BusinessError, message: &str| {
            assert_err(
                error,
                FailureKind::Forbidden,
                "ATTACHMENT_FORBIDDEN",
                message,
            );
        };
        let mut actor = actor();
        denied(
            organization_change_precheck(&actor).unwrap_err(),
            "Use Company Organization authority to manage organization-change evidence.",
        );
        denied(
            iam_evidence_precheck(&actor).unwrap_err(),
            "Company IAM authority is required for sanitized access evidence.",
        );
        denied(
            company_release_precheck(&actor, Operation::Read).unwrap_err(),
            "Company release evidence requires Company authority.",
        );
        denied(
            people_provision_precheck(&actor, Operation::Write).unwrap_err(),
            "Company IT provisioning authority is required.",
        );
        denied(
            company_provisioning_precheck(&actor).unwrap_err(),
            "Company provisioning evidence requires Company authority.",
        );

        grant(
            &mut actor,
            &[
                "organization.manage",
                "iam.manage",
                "records.read",
                "iam.read",
                "iam.directory.apply",
            ],
        );
        assert!(organization_change_precheck(&actor).is_ok());
        assert!(iam_evidence_precheck(&actor).is_ok());
        assert!(company_release_precheck(&actor, Operation::Read).is_ok());
        assert!(company_release_precheck(&actor, Operation::Write).is_ok());
        assert!(people_provision_precheck(&actor, Operation::Read).is_ok());
        assert!(people_provision_precheck(&actor, Operation::Write).is_ok());
        assert!(company_provisioning_precheck(&actor).is_ok());
        assert!(organization_change_scope(&actor, Operation::Write, Some(&row())).is_ok());
        assert!(iam_evidence_scope(&actor, Operation::Read, Some(&row())).is_ok());
        assert!(company_release_scope(&actor, Operation::Read, Some(&row())).is_ok());
        assert!(people_provision_scope(&actor, Operation::Write, Some(&row())).is_ok());
        assert!(company_provisioning_scope(&actor, Operation::Write, Some(&row())).is_ok());

        // Holding assignment is required even for reads in these families,
        // and company_release writes take organization.manage, not records.read.
        actor.assignment_scope = "branch".into();
        denied(
            iam_evidence_precheck(&actor).unwrap_err(),
            "Company IAM authority is required for sanitized access evidence.",
        );
        denied(
            company_provisioning_precheck(&actor).unwrap_err(),
            "Company provisioning evidence requires Company authority.",
        );
        actor.assignment_scope = "holding".into();
        let mut release_only = actor.clone();
        grant(&mut release_only, &["records.read"]);
        assert!(company_release_precheck(&release_only, Operation::Read).is_ok());
        denied(
            company_release_precheck(&release_only, Operation::Write).unwrap_err(),
            "Company release evidence requires Company authority.",
        );
        let mut provision_only = actor.clone();
        grant(&mut provision_only, &["iam.read"]);
        assert!(people_provision_precheck(&provision_only, Operation::Read).is_ok());
        denied(
            people_provision_precheck(&provision_only, Operation::Bind).unwrap_err(),
            "Company IT provisioning authority is required.",
        );
    }

    #[test]
    fn sanitized_evidence_metadata_matches_typescript_defense() {
        assert_eq!(
            FORBIDDEN_ATTACHMENT_PURPOSE_KEYS,
            [
                "password",
                "private_key",
                "secret",
                "config_dump",
                "database_dump"
            ]
        );
        for target in [
            "iam_review",
            "iam_migration",
            "company_release_acceptance",
            "people_provision_operation",
            "company_provisioning",
        ] {
            assert!(requires_sanitized_evidence_attestation(target), "{target}");
        }
        for target in ["finance_journal", "organization_change", "iam_other", ""] {
            assert!(!requires_sanitized_evidence_attestation(target), "{target}");
        }

        let sensitive = (
            FailureKind::InvalidInput,
            "ATTACHMENT_SENSITIVE_SYSTEM_MATERIAL",
            "Passwords, private keys, secrets, configuration exports and database dumps must never be uploaded. Attach only a sanitized review artifact.",
        );
        for (filename, caption) in [
            ("production.env", Some("sanitized review")),
            ("id_rsa.pem", Some("review artifact")),
            ("migration.pdf", Some("database dump backup")),
            ("config-export.pdf", Some("configuration dump")),
            ("access-review.pdf", Some("contains passwords")),
            ("notes.pdf", Some("my private_key file")),
            ("credentials.pdf", None),
            ("store.sqlite3", Some("sanitized")),
            ("db_backup.pdf", Some("sanitized")),
        ] {
            let error =
                assert_sanitized_evidence_metadata("iam_review", filename, caption).unwrap_err();
            assert_err(error, sensitive.0, sensitive.1, sensitive.2);
        }
        // Fullwidth spellings normalize to the same ASCII vocabulary.
        assert!(
            assert_sanitized_evidence_metadata("iam_migration", "ＰＡＳＳＷＯＲＤ.pdf", None)
                .is_err()
        );
        assert!(
            assert_sanitized_evidence_metadata(
                "iam_review",
                "access-review.pdf",
                Some("Identifiers redacted; sanitized findings only")
            )
            .is_ok()
        );
        // Non-sanitized targets are unchecked, even for dangerous names.
        assert!(
            assert_sanitized_evidence_metadata("finance_journal", "production.env", None).is_ok()
        );
        // Near-misses: plurals inside words and benign `db` fragments.
        assert!(
            assert_sanitized_evidence_metadata(
                "iam_review",
                "passwordless-flow.pdf",
                Some("review")
            )
            .is_ok()
        );
    }
}
