//! Pure Files policy for the remaining operational attachment targets.
//!
//! Rust port of the TypeScript internal policy in
//! `domain/attachments/remaining-operational-policy.ts` (registry data) and
//! `application/attachments/remaining-operational-policy.ts` (decisions).
//! This layer is transport- and persistence-independent: the caller fetches
//! the owner facts through the application ports (see
//! `crate::application::remaining_operational_policy`), then applies one of
//! the decision functions here. No owner SQL lives in this module.
//!
//! The actor permission/module lists are the caller's *current* effective
//! intersection (TypeScript `hasPermission` / `hasModuleAccess`), supplied
//! by composition from the retained assignment. They are never request
//! claims. Failure codes and messages are exact; the `FailureKind` mapping
//! is 403 -> Forbidden, 404 -> NotFound, 409 -> Conflict, 422 -> InvalidInput.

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

/// One of the four module-scoped target types (TypeScript
/// `moduleScopedTargets`): routed through the module-access check, then the
/// owner read for that module.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ModuleScopedTarget {
    Asset,
    MaintenanceWork,
    ProductionRun,
    PlanningScenario,
}

impl ModuleScopedTarget {
    /// Module id the actor must hold access to (TypeScript `module`).
    pub fn module(self) -> &'static str {
        match self {
            Self::Asset => "assets",
            Self::MaintenanceWork => "maintenance",
            Self::ProductionRun => "manufacturing",
            Self::PlanningScenario => "planning",
        }
    }

    pub fn target_type(self) -> &'static str {
        match self {
            Self::Asset => "asset",
            Self::MaintenanceWork => "maintenance_work",
            Self::ProductionRun => "production_run",
            Self::PlanningScenario => "planning_scenario",
        }
    }

    fn forbidden(self) -> BusinessError {
        err(
            FailureKind::Forbidden,
            "ATTACHMENT_FORBIDDEN",
            match self {
                Self::Asset => "Your current assignment cannot access assets files.",
                Self::MaintenanceWork => "Your current assignment cannot access maintenance files.",
                Self::ProductionRun => "Your current assignment cannot access manufacturing files.",
                Self::PlanningScenario => "Your current assignment cannot access planning files.",
            },
        )
    }
}

/// Pure target routing for the nine families this policy covers, in
/// TypeScript evaluation order. Any other `(target_type, purpose_key)` is
/// not handled here and the caller falls through to the next internal
/// policy (TypeScript returns `null`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RemainingOperationalTargetKind {
    /// `inventory_transfer` + `direct_receipt_evidence` only.
    InventoryTransferDirectReceipt,
    /// `asset`, `maintenance_work`, `production_run`, `planning_scenario`
    /// (any purpose).
    ModuleScoped(ModuleScopedTarget),
    /// `purchase_order` + `supplier_promise` only.
    PurchaseOrderSupplierPromise,
    /// `commerce_order` + `signed_quote` only.
    CommerceOrderSignedQuote,
    /// Owned targets (any purpose): read through the owning module.
    SupplierBillMatch,
    InventoryQualitySpec,
    EcommerceListing,
    MarketingAsset,
    ManufacturingSpec,
}

/// The module-scoped target for a target type, regardless of purpose.
pub fn module_scoped_target(target_type: &str) -> Option<ModuleScopedTarget> {
    match target_type {
        "asset" => Some(ModuleScopedTarget::Asset),
        "maintenance_work" => Some(ModuleScopedTarget::MaintenanceWork),
        "production_run" => Some(ModuleScopedTarget::ProductionRun),
        "planning_scenario" => Some(ModuleScopedTarget::PlanningScenario),
        _ => None,
    }
}

/// Route one `(target_type, purpose_key)` pair, exactly as the TypeScript
/// `authorizeRemainingOperationalAttachmentTarget` branch order does:
/// direct-receipt transfer, module-scoped, supplier promise, signed quote,
/// then the five owned targets.
pub fn target_kind(target_type: &str, purpose_key: &str) -> Option<RemainingOperationalTargetKind> {
    if target_type == "inventory_transfer" && purpose_key == "direct_receipt_evidence" {
        return Some(RemainingOperationalTargetKind::InventoryTransferDirectReceipt);
    }
    if let Some(module_target) = module_scoped_target(target_type) {
        return Some(RemainingOperationalTargetKind::ModuleScoped(module_target));
    }
    if target_type == "purchase_order" && purpose_key == "supplier_promise" {
        return Some(RemainingOperationalTargetKind::PurchaseOrderSupplierPromise);
    }
    if target_type == "commerce_order" && purpose_key == "signed_quote" {
        return Some(RemainingOperationalTargetKind::CommerceOrderSignedQuote);
    }
    match target_type {
        "supplier_bill_match" => Some(RemainingOperationalTargetKind::SupplierBillMatch),
        "inventory_quality_spec" => Some(RemainingOperationalTargetKind::InventoryQualitySpec),
        "ecommerce_listing" => Some(RemainingOperationalTargetKind::EcommerceListing),
        "marketing_asset" => Some(RemainingOperationalTargetKind::MarketingAsset),
        "manufacturing_spec" => Some(RemainingOperationalTargetKind::ManufacturingSpec),
        _ => None,
    }
}

/// Current selected-work actor facts the policy needs. `branch_id` /
/// `department_id` are the selected work scope (`None` or empty means no
/// selector, matching TypeScript truthiness). `permissions` and `modules`
/// are the current effective lists; `person_user_ids` carries the verified
/// person aliases used by TypeScript `samePerson`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemainingOperationalActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub permissions: Vec<String>,
    pub modules: Vec<String>,
    pub person_user_ids: Vec<String>,
}

impl RemainingOperationalActor {
    /// Current effective permission check (TypeScript `hasPermission`).
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    /// Current module-access check (TypeScript `hasModuleAccess`).
    pub fn has_module(&self, module: &str) -> bool {
        self.modules.iter().any(|value| value == module)
    }

    /// TypeScript `samePerson`: the actor's own user id or one of its
    /// verified person aliases matches the persisted user reference.
    pub fn same_person(&self, user_id: &str) -> bool {
        self.user_id == user_id || self.person_user_ids.iter().any(|alias| alias == user_id)
    }
}

/// Owner target row projected to the facts most families read (TypeScript
/// `TargetRow`). The owner port returns `None` when the target is not found
/// in the actor's Company.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperationalTargetFacts {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
}

/// Inventory transfer row (TypeScript `readInventoryTransfers1` result).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InventoryTransferFacts {
    pub target: OperationalTargetFacts,
    pub source_branch_id: String,
    pub target_branch_id: String,
    pub status: String,
    pub created_by: String,
    pub prepared_by: String,
    pub delivery_mode: String,
}

/// Purchase-order row (TypeScript `readCommerceOrders1` result).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PurchaseOrderFacts {
    pub target: OperationalTargetFacts,
    pub state: String,
}

/// Marketing asset row (TypeScript `readMarketingAssets1` result).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarketingAssetFacts {
    pub target: OperationalTargetFacts,
    pub kind: String,
}

/// Files target scope returned on allow (TypeScript `AttachmentTargetScope`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemainingOperationalScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub editable: bool,
}

/// Minimal registered-policy projection (TypeScript
/// `remainingOperationalAttachmentPolicies`): the uniform defaults
/// (version 1, 10 MiB max bytes, zero required count, no retention key, no
/// portal upload, document media types except `listing_media` images) stay
/// with the Files attachment registry, which owns them.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RemainingOperationalPolicy {
    pub target_type: &'static str,
    pub purpose_key: &'static str,
    pub component_kind: &'static str,
    pub classification: &'static str,
    pub max_files: u32,
    pub publication: bool,
}

const fn policy(
    target_type: &'static str,
    purpose_key: &'static str,
    component_kind: &'static str,
    classification: &'static str,
    max_files: u32,
    publication: bool,
) -> RemainingOperationalPolicy {
    RemainingOperationalPolicy {
        target_type,
        purpose_key,
        component_kind,
        classification,
        max_files,
        publication,
    }
}

const POLICIES: [RemainingOperationalPolicy; 29] = [
    policy(
        "purchase_order",
        "supplier_promise",
        "action",
        "confidential",
        10,
        false,
    ),
    policy(
        "supplier_bill_match",
        "invoice_document",
        "record",
        "confidential",
        50,
        false,
    ),
    policy(
        "supplier_bill_match",
        "tax_document",
        "record",
        "confidential",
        50,
        false,
    ),
    policy(
        "supplier_bill_match",
        "bill_match_support",
        "record",
        "confidential",
        50,
        false,
    ),
    policy(
        "commerce_order",
        "signed_quote",
        "record",
        "confidential",
        10,
        false,
    ),
    policy(
        "inventory_transfer",
        "direct_receipt_evidence",
        "action",
        "confidential",
        10,
        false,
    ),
    policy(
        "inventory_quality_spec",
        "controlled_specification",
        "record",
        "confidential",
        50,
        false,
    ),
    policy("asset", "acceptance", "record", "internal", 50, false),
    policy("asset", "handover", "record", "internal", 50, false),
    policy("asset", "data_wipe", "record", "confidential", 50, false),
    policy(
        "maintenance_work",
        "checklist",
        "record",
        "internal",
        10,
        false,
    ),
    policy(
        "maintenance_work",
        "agreement",
        "record",
        "confidential",
        10,
        false,
    ),
    policy(
        "maintenance_work",
        "sla",
        "record",
        "confidential",
        10,
        false,
    ),
    policy(
        "maintenance_work",
        "warranty",
        "record",
        "internal",
        10,
        false,
    ),
    policy(
        "ecommerce_listing",
        "listing_media",
        "record",
        "internal",
        50,
        true,
    ),
    policy(
        "ecommerce_listing",
        "channel_document",
        "record",
        "confidential",
        50,
        false,
    ),
    policy(
        "ecommerce_listing",
        "compliance_document",
        "record",
        "confidential",
        50,
        false,
    ),
    policy(
        "marketing_asset",
        "creative",
        "record",
        "internal",
        50,
        true,
    ),
    policy(
        "marketing_asset",
        "source",
        "record",
        "confidential",
        50,
        false,
    ),
    policy(
        "marketing_asset",
        "consent",
        "record",
        "confidential",
        50,
        false,
    ),
    policy(
        "manufacturing_spec",
        "drawing",
        "record",
        "confidential",
        50,
        false,
    ),
    policy(
        "manufacturing_spec",
        "sop",
        "record",
        "confidential",
        50,
        false,
    ),
    policy(
        "manufacturing_spec",
        "formula",
        "record",
        "restricted",
        50,
        false,
    ),
    policy(
        "manufacturing_spec",
        "controlled_specification",
        "record",
        "confidential",
        50,
        false,
    ),
    policy(
        "production_run",
        "run_report_evidence",
        "action",
        "confidential",
        10,
        false,
    ),
    policy(
        "production_run",
        "qc_evidence",
        "action",
        "confidential",
        10,
        false,
    ),
    policy(
        "production_run",
        "rework_action_evidence",
        "action",
        "confidential",
        10,
        false,
    ),
    policy(
        "planning_scenario",
        "assumption_source",
        "record",
        "confidential",
        50,
        false,
    ),
    policy(
        "planning_scenario",
        "capacity_source",
        "record",
        "confidential",
        50,
        false,
    ),
];

pub fn remaining_operational_policies() -> &'static [RemainingOperationalPolicy] {
    &POLICIES
}

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

fn not_found(message: &'static str) -> BusinessError {
    err(
        FailureKind::NotFound,
        "ATTACHMENT_TARGET_NOT_FOUND",
        message,
    )
}

fn owner_not_found() -> BusinessError {
    not_found("The file owner was not found in this Company.")
}

fn branch_scope_forbidden() -> BusinessError {
    err(
        FailureKind::Forbidden,
        "ATTACHMENT_SCOPE_FORBIDDEN",
        "The file owner is outside your Branch scope.",
    )
}

fn department_scope_forbidden() -> BusinessError {
    err(
        FailureKind::Forbidden,
        "ATTACHMENT_SCOPE_FORBIDDEN",
        "The file owner is outside your Department scope.",
    )
}

fn forbidden(message: &'static str) -> BusinessError {
    err(FailureKind::Forbidden, "ATTACHMENT_FORBIDDEN", message)
}

fn purpose_owner(message: &'static str) -> BusinessError {
    err(
        FailureKind::InvalidInput,
        "ATTACHMENT_PURPOSE_OWNER",
        message,
    )
}

/// Selected work scope selector: `None` or empty means no selector,
/// matching TypeScript truthiness in the scope checks.
fn selected(selector: Option<&str>) -> Option<&str> {
    selector.filter(|value| !value.is_empty())
}

/// Loose scope (TypeScript `requireScope`): a selected branch/department
/// only conflicts with a row that carries a different one.
fn require_scope(
    actor: &RemainingOperationalActor,
    row: &OperationalTargetFacts,
) -> Result<(), BusinessError> {
    if let Some(branch) = selected(actor.branch_id.as_deref()) {
        if let Some(row_branch) = selected(row.branch_id.as_deref()) {
            if branch != row_branch {
                return Err(branch_scope_forbidden());
            }
        }
    }
    if let Some(department) = selected(actor.department_id.as_deref()) {
        if let Some(row_department) = selected(row.department_id.as_deref()) {
            if department != row_department {
                return Err(department_scope_forbidden());
            }
        }
    }
    Ok(())
}

/// Exact scope (TypeScript `requireExactScope`): a selected
/// branch/department must equal the row's, including when the row carries
/// none.
fn require_exact_scope(
    actor: &RemainingOperationalActor,
    row: &OperationalTargetFacts,
) -> Result<(), BusinessError> {
    if let Some(branch) = selected(actor.branch_id.as_deref()) {
        if Some(branch) != row.branch_id.as_deref() {
            return Err(branch_scope_forbidden());
        }
    }
    if let Some(department) = selected(actor.department_id.as_deref()) {
        if Some(department) != row.department_id.as_deref() {
            return Err(department_scope_forbidden());
        }
    }
    Ok(())
}

fn target_scope(row: &OperationalTargetFacts, operation: Operation) -> RemainingOperationalScope {
    RemainingOperationalScope {
        company_id: row.company_id.clone(),
        branch_id: row.branch_id.clone(),
        department_id: row.department_id.clone(),
        version: row.version,
        editable: !operation.is_read(),
    }
}

fn permission(
    actor: &RemainingOperationalActor,
    operation: Operation,
    read: &'static str,
    write: &'static str,
) -> bool {
    actor.has_permission(if operation.is_read() { read } else { write })
}

/// Direct warehouse-transfer receipt evidence (TypeScript first branch).
/// The caller fetches first: not-found and delivery-mode failures precede
/// every permission check. Reads need `inventory.read` outside any
/// Department scope and inside the source or target Branch; writes need
/// the independent receiving reviewer (`inventory.transfer.review`, a
/// `submitted` transfer, neither creator nor preparer, and — for a
/// Branch-scoped actor — `inventory.prepare` at the target Branch). The
/// scope branch is always the target Branch and department is always none.
pub fn inventory_transfer_scope(
    actor: &RemainingOperationalActor,
    operation: Operation,
    row: Option<&InventoryTransferFacts>,
) -> Result<RemainingOperationalScope, BusinessError> {
    let row =
        row.ok_or_else(|| not_found("The warehouse transfer was not found in this Company."))?;
    if row.delivery_mode != "direct" {
        return Err(purpose_owner(
            "Direct receipt evidence belongs only to a direct warehouse transfer.",
        ));
    }
    let branch = selected(actor.branch_id.as_deref());
    let department = selected(actor.department_id.as_deref());
    if operation.is_read() {
        if !actor.has_permission("inventory.read") || department.is_some() {
            return Err(forbidden(
                "Inventory read authority is required for transfer evidence.",
            ));
        }
        if let Some(branch) = branch {
            if branch != row.source_branch_id && branch != row.target_branch_id {
                return Err(err(
                    FailureKind::Forbidden,
                    "ATTACHMENT_SCOPE_FORBIDDEN",
                    "The transfer is outside your Branch scope.",
                ));
            }
        }
    } else {
        let branch_denied = branch.is_some_and(|branch| {
            !actor.has_permission("inventory.prepare") || branch != row.target_branch_id
        });
        if department.is_some()
            || !actor.has_permission("inventory.transfer.review")
            || row.status != "submitted"
            || actor.same_person(&row.created_by)
            || actor.same_person(&row.prepared_by)
            || branch_denied
        {
            return Err(forbidden(
                "The current independent receiving reviewer is required for direct transfer evidence.",
            ));
        }
    }
    Ok(RemainingOperationalScope {
        company_id: row.target.company_id.clone(),
        branch_id: Some(row.target_branch_id.clone()),
        department_id: None,
        version: row.target.version,
        editable: !operation.is_read(),
    })
}

/// Module-scoped permission pre-check (TypeScript second branch): runs
/// before the owner read. Reads need `records.read`, every other operation
/// `records.write`, plus access to the target's module.
pub fn module_scoped_precheck(
    actor: &RemainingOperationalActor,
    operation: Operation,
    target: ModuleScopedTarget,
) -> Result<(), BusinessError> {
    if !permission(actor, operation, "records.read", "records.write")
        || !actor.has_module(target.module())
    {
        return Err(target.forbidden());
    }
    Ok(())
}

/// Module-scoped scope after [`module_scoped_precheck`]: exact
/// branch/department scope against the owner row.
pub fn module_scoped_scope(
    actor: &RemainingOperationalActor,
    operation: Operation,
    row: Option<&OperationalTargetFacts>,
) -> Result<RemainingOperationalScope, BusinessError> {
    let row = row.ok_or_else(owner_not_found)?;
    require_exact_scope(actor, row)?;
    Ok(target_scope(row, operation))
}

/// Supplier-promise permission pre-check: `commerce.read` to read,
/// `commerce.purchase` otherwise. Runs before the owner read.
pub fn purchase_order_precheck(
    actor: &RemainingOperationalActor,
    operation: Operation,
) -> Result<(), BusinessError> {
    if !permission(actor, operation, "commerce.read", "commerce.purchase") {
        return Err(forbidden(
            "Procurement authority is required for supplier promise evidence.",
        ));
    }
    Ok(())
}

/// Supplier-promise scope after [`purchase_order_precheck`]: exact scope,
/// and writes require an approved outstanding order (`confirmed` or
/// `partially_fulfilled`).
pub fn purchase_order_scope(
    actor: &RemainingOperationalActor,
    operation: Operation,
    row: Option<&PurchaseOrderFacts>,
) -> Result<RemainingOperationalScope, BusinessError> {
    let row = row.ok_or_else(|| not_found("The purchase order was not found in this Company."))?;
    require_exact_scope(actor, &row.target)?;
    if !operation.is_read() && !matches!(row.state.as_str(), "confirmed" | "partially_fulfilled") {
        return Err(err(
            FailureKind::Conflict,
            "ATTACHMENT_TARGET_STATE",
            "Supplier promise evidence requires an approved outstanding purchase order.",
        ));
    }
    Ok(target_scope(&row.target, operation))
}

/// Signed-quote permission pre-check: `commerce.read` to read,
/// `commerce.sales` otherwise. Runs before the owner read.
pub fn signed_quote_precheck(
    actor: &RemainingOperationalActor,
    operation: Operation,
) -> Result<(), BusinessError> {
    if !permission(actor, operation, "commerce.read", "commerce.sales") {
        return Err(forbidden(
            "Sales authority is required for signed quotation documents.",
        ));
    }
    Ok(())
}

/// Signed-quote scope after [`signed_quote_precheck`]: exact scope.
pub fn signed_quote_scope(
    actor: &RemainingOperationalActor,
    operation: Operation,
    row: Option<&OperationalTargetFacts>,
) -> Result<RemainingOperationalScope, BusinessError> {
    let row = row
        .ok_or_else(|| not_found("The quotation or sales order was not found in this Company."))?;
    require_exact_scope(actor, row)?;
    Ok(target_scope(row, operation))
}

/// Supplier-bill-match permission pre-check: `finance.read` to read,
/// `finance.write` otherwise. Runs before the owner read.
pub fn supplier_bill_match_precheck(
    actor: &RemainingOperationalActor,
    operation: Operation,
) -> Result<(), BusinessError> {
    if !permission(actor, operation, "finance.read", "finance.write") {
        return Err(forbidden(
            "Finance authority is required for supplier invoice documents.",
        ));
    }
    Ok(())
}

/// Supplier-bill-match scope after [`supplier_bill_match_precheck`]: exact
/// scope (the only owned target that uses exact scope).
pub fn supplier_bill_match_scope(
    actor: &RemainingOperationalActor,
    operation: Operation,
    row: Option<&OperationalTargetFacts>,
) -> Result<RemainingOperationalScope, BusinessError> {
    let row = row.ok_or_else(owner_not_found)?;
    require_exact_scope(actor, row)?;
    Ok(target_scope(row, operation))
}

/// Controlled-specification permission pre-check: `quality.read` to read,
/// `quality.release` otherwise; writes additionally require a Company
/// Quality assignment (no selected Branch or Department). Runs before the
/// owner read.
pub fn inventory_quality_spec_precheck(
    actor: &RemainingOperationalActor,
    operation: Operation,
) -> Result<(), BusinessError> {
    if !permission(actor, operation, "quality.read", "quality.release") {
        return Err(forbidden(
            "Quality authority is required for controlled specification documents.",
        ));
    }
    if !operation.is_read()
        && (selected(actor.branch_id.as_deref()).is_some()
            || selected(actor.department_id.as_deref()).is_some())
    {
        return Err(err(
            FailureKind::Forbidden,
            "ATTACHMENT_SCOPE_FORBIDDEN",
            "Use a Company Quality assignment to manage controlled specifications.",
        ));
    }
    Ok(())
}

/// Controlled-specification scope after
/// [`inventory_quality_spec_precheck`]: loose scope.
pub fn inventory_quality_spec_scope(
    actor: &RemainingOperationalActor,
    operation: Operation,
    row: Option<&OperationalTargetFacts>,
) -> Result<RemainingOperationalScope, BusinessError> {
    let row = row.ok_or_else(owner_not_found)?;
    require_scope(actor, row)?;
    Ok(target_scope(row, operation))
}

/// Ecommerce-listing permission pre-check: `commerce.read` to read,
/// `commerce.sales` otherwise, plus `ecommerce` module access. Runs before
/// the owner read.
pub fn ecommerce_listing_precheck(
    actor: &RemainingOperationalActor,
    operation: Operation,
) -> Result<(), BusinessError> {
    if !permission(actor, operation, "commerce.read", "commerce.sales")
        || !actor.has_module("ecommerce")
    {
        return Err(forbidden(
            "E-commerce authority is required for listing files.",
        ));
    }
    Ok(())
}

/// Ecommerce-listing scope after [`ecommerce_listing_precheck`]: loose
/// scope.
pub fn ecommerce_listing_scope(
    actor: &RemainingOperationalActor,
    operation: Operation,
    row: Option<&OperationalTargetFacts>,
) -> Result<RemainingOperationalScope, BusinessError> {
    let row = row.ok_or_else(owner_not_found)?;
    require_scope(actor, row)?;
    Ok(target_scope(row, operation))
}

/// Marketing-asset permission pre-check: `records.read` to read,
/// `records.write` otherwise, plus `marketing` module access. Runs before
/// the owner read.
pub fn marketing_asset_precheck(
    actor: &RemainingOperationalActor,
    operation: Operation,
) -> Result<(), BusinessError> {
    if !permission(actor, operation, "records.read", "records.write")
        || !actor.has_module("marketing")
    {
        return Err(forbidden(
            "Marketing authority is required for asset files.",
        ));
    }
    Ok(())
}

/// Marketing-asset scope after [`marketing_asset_precheck`]: `creative`
/// and `consent` purposes require a `content` asset (checked before the
/// not-found and scope rules, as in TypeScript), then loose scope.
pub fn marketing_asset_scope(
    actor: &RemainingOperationalActor,
    purpose_key: &str,
    operation: Operation,
    row: Option<&MarketingAssetFacts>,
) -> Result<RemainingOperationalScope, BusinessError> {
    if let Some(row) = row {
        if matches!(purpose_key, "creative" | "consent") && row.kind != "content" {
            return Err(purpose_owner(
                "Creative media and rights evidence belong to a content marketing asset.",
            ));
        }
    }
    let row = row.ok_or_else(owner_not_found)?;
    require_scope(actor, &row.target)?;
    Ok(target_scope(&row.target, operation))
}

/// Manufacturing-spec permission pre-check: `records.read` to read,
/// `records.write` otherwise, plus `manufacturing` module access. Runs
/// before the owner read.
pub fn manufacturing_spec_precheck(
    actor: &RemainingOperationalActor,
    operation: Operation,
) -> Result<(), BusinessError> {
    if !permission(actor, operation, "records.read", "records.write")
        || !actor.has_module("manufacturing")
    {
        return Err(forbidden(
            "Manufacturing authority is required for controlled specification files.",
        ));
    }
    Ok(())
}

/// Manufacturing-spec scope after [`manufacturing_spec_precheck`]: loose
/// scope.
pub fn manufacturing_spec_scope(
    actor: &RemainingOperationalActor,
    operation: Operation,
    row: Option<&OperationalTargetFacts>,
) -> Result<RemainingOperationalScope, BusinessError> {
    let row = row.ok_or_else(owner_not_found)?;
    require_scope(actor, row)?;
    Ok(target_scope(row, operation))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn targets() -> OperationalTargetFacts {
        OperationalTargetFacts {
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: Some("dept".into()),
            version: 4,
        }
    }

    fn actor() -> RemainingOperationalActor {
        RemainingOperationalActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            permissions: vec![],
            modules: vec![],
            person_user_ids: vec![],
        }
    }

    fn grant(actor: &mut RemainingOperationalActor, permissions: &[&str], modules: &[&str]) {
        actor.permissions = permissions.iter().map(|value| value.to_string()).collect();
        actor.modules = modules.iter().map(|value| value.to_string()).collect();
    }

    fn assert_err(error: BusinessError, kind: FailureKind, code: &str, message: &str) {
        assert_eq!(error.kind, kind, "kind for {code}");
        assert_eq!(error.code, code);
        assert_eq!(error.message, message);
    }

    fn transfer() -> InventoryTransferFacts {
        InventoryTransferFacts {
            target: OperationalTargetFacts {
                company_id: "company".into(),
                branch_id: Some("source".into()),
                department_id: Some("dept".into()),
                version: 3,
            },
            source_branch_id: "source".into(),
            target_branch_id: "target".into(),
            status: "submitted".into(),
            created_by: "creator".into(),
            prepared_by: "preparer".into(),
            delivery_mode: "direct".into(),
        }
    }

    #[test]
    fn routing_covers_each_family_in_typescript_order() {
        use RemainingOperationalTargetKind as K;
        assert_eq!(
            target_kind("inventory_transfer", "direct_receipt_evidence"),
            Some(K::InventoryTransferDirectReceipt)
        );
        assert_eq!(
            target_kind("asset", "anything"),
            Some(K::ModuleScoped(ModuleScopedTarget::Asset))
        );
        assert_eq!(
            target_kind("maintenance_work", "checklist"),
            Some(K::ModuleScoped(ModuleScopedTarget::MaintenanceWork))
        );
        assert_eq!(
            target_kind("production_run", "qc_evidence"),
            Some(K::ModuleScoped(ModuleScopedTarget::ProductionRun))
        );
        assert_eq!(
            target_kind("planning_scenario", "capacity_source"),
            Some(K::ModuleScoped(ModuleScopedTarget::PlanningScenario))
        );
        assert_eq!(
            target_kind("purchase_order", "supplier_promise"),
            Some(K::PurchaseOrderSupplierPromise)
        );
        assert_eq!(
            target_kind("commerce_order", "signed_quote"),
            Some(K::CommerceOrderSignedQuote)
        );
        assert_eq!(
            target_kind("supplier_bill_match", "tax_document"),
            Some(K::SupplierBillMatch)
        );
        assert_eq!(
            target_kind("inventory_quality_spec", "controlled_specification"),
            Some(K::InventoryQualitySpec)
        );
        assert_eq!(
            target_kind("ecommerce_listing", "listing_media"),
            Some(K::EcommerceListing)
        );
        assert_eq!(
            target_kind("marketing_asset", "creative"),
            Some(K::MarketingAsset)
        );
        assert_eq!(
            target_kind("manufacturing_spec", "formula"),
            Some(K::ManufacturingSpec)
        );
        // Purpose-specific families fall through for other purposes, and
        // unknown targets are not handled here.
        assert_eq!(target_kind("inventory_transfer", "receipt_note"), None);
        assert_eq!(target_kind("purchase_order", "delivery_note"), None);
        assert_eq!(target_kind("commerce_order", "invoice"), None);
        assert_eq!(target_kind("project", "drawing"), None);
        assert_eq!(target_kind("", ""), None);
        assert_eq!(
            module_scoped_target("asset"),
            Some(ModuleScopedTarget::Asset)
        );
        assert_eq!(module_scoped_target("supplier_bill_match"), None);
        assert_eq!(ModuleScopedTarget::ProductionRun.module(), "manufacturing");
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
        let actual = remaining_operational_policies()
            .iter()
            .map(|p| {
                (
                    p.target_type,
                    p.purpose_key,
                    p.component_kind,
                    p.classification,
                    p.max_files,
                    p.publication,
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            actual,
            vec![
                (
                    "purchase_order",
                    "supplier_promise",
                    "action",
                    "confidential",
                    10,
                    false
                ),
                (
                    "supplier_bill_match",
                    "invoice_document",
                    "record",
                    "confidential",
                    50,
                    false
                ),
                (
                    "supplier_bill_match",
                    "tax_document",
                    "record",
                    "confidential",
                    50,
                    false
                ),
                (
                    "supplier_bill_match",
                    "bill_match_support",
                    "record",
                    "confidential",
                    50,
                    false
                ),
                (
                    "commerce_order",
                    "signed_quote",
                    "record",
                    "confidential",
                    10,
                    false
                ),
                (
                    "inventory_transfer",
                    "direct_receipt_evidence",
                    "action",
                    "confidential",
                    10,
                    false
                ),
                (
                    "inventory_quality_spec",
                    "controlled_specification",
                    "record",
                    "confidential",
                    50,
                    false
                ),
                ("asset", "acceptance", "record", "internal", 50, false),
                ("asset", "handover", "record", "internal", 50, false),
                ("asset", "data_wipe", "record", "confidential", 50, false),
                (
                    "maintenance_work",
                    "checklist",
                    "record",
                    "internal",
                    10,
                    false
                ),
                (
                    "maintenance_work",
                    "agreement",
                    "record",
                    "confidential",
                    10,
                    false
                ),
                (
                    "maintenance_work",
                    "sla",
                    "record",
                    "confidential",
                    10,
                    false
                ),
                (
                    "maintenance_work",
                    "warranty",
                    "record",
                    "internal",
                    10,
                    false
                ),
                (
                    "ecommerce_listing",
                    "listing_media",
                    "record",
                    "internal",
                    50,
                    true
                ),
                (
                    "ecommerce_listing",
                    "channel_document",
                    "record",
                    "confidential",
                    50,
                    false
                ),
                (
                    "ecommerce_listing",
                    "compliance_document",
                    "record",
                    "confidential",
                    50,
                    false
                ),
                (
                    "marketing_asset",
                    "creative",
                    "record",
                    "internal",
                    50,
                    true
                ),
                (
                    "marketing_asset",
                    "source",
                    "record",
                    "confidential",
                    50,
                    false
                ),
                (
                    "marketing_asset",
                    "consent",
                    "record",
                    "confidential",
                    50,
                    false
                ),
                (
                    "manufacturing_spec",
                    "drawing",
                    "record",
                    "confidential",
                    50,
                    false
                ),
                (
                    "manufacturing_spec",
                    "sop",
                    "record",
                    "confidential",
                    50,
                    false
                ),
                (
                    "manufacturing_spec",
                    "formula",
                    "record",
                    "restricted",
                    50,
                    false
                ),
                (
                    "manufacturing_spec",
                    "controlled_specification",
                    "record",
                    "confidential",
                    50,
                    false
                ),
                (
                    "production_run",
                    "run_report_evidence",
                    "action",
                    "confidential",
                    10,
                    false
                ),
                (
                    "production_run",
                    "qc_evidence",
                    "action",
                    "confidential",
                    10,
                    false
                ),
                (
                    "production_run",
                    "rework_action_evidence",
                    "action",
                    "confidential",
                    10,
                    false
                ),
                (
                    "planning_scenario",
                    "assumption_source",
                    "record",
                    "confidential",
                    50,
                    false
                ),
                (
                    "planning_scenario",
                    "capacity_source",
                    "record",
                    "confidential",
                    50,
                    false
                ),
            ]
        );
    }

    #[test]
    fn transfer_read_requires_inventory_read_outside_department_scope() {
        let row = transfer();
        let mut reviewer = actor();
        grant(&mut reviewer, &["inventory.read"], &[]);
        let scope = inventory_transfer_scope(&reviewer, Operation::Read, Some(&row)).unwrap();
        assert_eq!(scope.branch_id.as_deref(), Some("target"));
        assert_eq!(scope.department_id, None);
        assert_eq!(scope.version, 3);
        assert!(!scope.editable);
        // Source branch is also in read scope; a foreign branch is not.
        reviewer.branch_id = Some("source".into());
        assert!(inventory_transfer_scope(&reviewer, Operation::Read, Some(&row)).is_ok());
        reviewer.branch_id = Some("elsewhere".into());
        assert_err(
            inventory_transfer_scope(&reviewer, Operation::Read, Some(&row)).unwrap_err(),
            FailureKind::Forbidden,
            "ATTACHMENT_SCOPE_FORBIDDEN",
            "The transfer is outside your Branch scope.",
        );
        // Department-scoped actors and missing permission share one denial.
        let mut department = actor();
        department.department_id = Some("dept".into());
        grant(&mut department, &["inventory.read"], &[]);
        assert_err(
            inventory_transfer_scope(&department, Operation::Read, Some(&row)).unwrap_err(),
            FailureKind::Forbidden,
            "ATTACHMENT_FORBIDDEN",
            "Inventory read authority is required for transfer evidence.",
        );
        let nobody = actor();
        assert_err(
            inventory_transfer_scope(&nobody, Operation::Read, Some(&row)).unwrap_err(),
            FailureKind::Forbidden,
            "ATTACHMENT_FORBIDDEN",
            "Inventory read authority is required for transfer evidence.",
        );
    }

    #[test]
    fn transfer_write_requires_the_independent_receiving_reviewer() {
        let row = transfer();
        let mut reviewer = actor();
        reviewer.branch_id = Some("target".into());
        grant(
            &mut reviewer,
            &["inventory.transfer.review", "inventory.prepare"],
            &[],
        );
        let scope = inventory_transfer_scope(&reviewer, Operation::Bind, Some(&row)).unwrap();
        assert!(scope.editable);
        // Without a Branch selector, `inventory.prepare` is not required.
        let mut company_reviewer = actor();
        grant(&mut company_reviewer, &["inventory.transfer.review"], &[]);
        assert!(inventory_transfer_scope(&company_reviewer, Operation::Write, Some(&row)).is_ok());

        let denied = |actor: &RemainingOperationalActor, row: &InventoryTransferFacts| {
            assert_err(
                inventory_transfer_scope(actor, Operation::Write, Some(row)).unwrap_err(),
                FailureKind::Forbidden,
                "ATTACHMENT_FORBIDDEN",
                "The current independent receiving reviewer is required for direct transfer evidence.",
            );
        };
        // Creator and preparer (the latter via a person alias) are excluded.
        let mut creator = reviewer.clone();
        creator.user_id = "creator".into();
        denied(&creator, &row);
        let mut preparer = reviewer.clone();
        preparer.person_user_ids = vec!["preparer".into()];
        denied(&preparer, &row);
        // Only a submitted transfer qualifies.
        let mut draft = row.clone();
        draft.status = "draft".into();
        denied(&reviewer, &draft);
        // Department scope, missing review permission, a foreign Branch and
        // a Branch without prepare authority all deny identically.
        let mut department = reviewer.clone();
        department.department_id = Some("dept".into());
        denied(&department, &row);
        let mut no_review = reviewer.clone();
        grant(&mut no_review, &["inventory.prepare"], &[]);
        denied(&no_review, &row);
        let mut foreign = reviewer.clone();
        foreign.branch_id = Some("source".into());
        denied(&foreign, &row);
        let mut unprepared = reviewer.clone();
        grant(&mut unprepared, &["inventory.transfer.review"], &[]);
        denied(&unprepared, &row);
    }

    #[test]
    fn transfer_not_found_and_delivery_mode_precede_permissions() {
        assert_err(
            inventory_transfer_scope(&actor(), Operation::Read, None).unwrap_err(),
            FailureKind::NotFound,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "The warehouse transfer was not found in this Company.",
        );
        let mut indirect = transfer();
        indirect.delivery_mode = "indirect".into();
        // No permissions at all: the purpose-owner failure still wins.
        assert_err(
            inventory_transfer_scope(&actor(), Operation::Read, Some(&indirect)).unwrap_err(),
            FailureKind::InvalidInput,
            "ATTACHMENT_PURPOSE_OWNER",
            "Direct receipt evidence belongs only to a direct warehouse transfer.",
        );
    }

    #[test]
    fn module_scoped_precheck_gates_records_permission_and_module() {
        let mut reader = actor();
        grant(&mut reader, &["records.read"], &["assets"]);
        assert!(
            module_scoped_precheck(&reader, Operation::Read, ModuleScopedTarget::Asset).is_ok()
        );
        // Non-read operations take the write permission.
        assert!(
            module_scoped_precheck(&reader, Operation::Write, ModuleScopedTarget::Asset).is_err()
        );
        grant(&mut reader, &["records.write"], &["assets"]);
        assert!(
            module_scoped_precheck(&reader, Operation::RevokeHistory, ModuleScopedTarget::Asset)
                .is_ok()
        );
        // The module in the message is the target's module.
        assert_err(
            module_scoped_precheck(
                &reader,
                Operation::Write,
                ModuleScopedTarget::MaintenanceWork,
            )
            .unwrap_err(),
            FailureKind::Forbidden,
            "ATTACHMENT_FORBIDDEN",
            "Your current assignment cannot access maintenance files.",
        );
        let mut nobody = actor();
        grant(&mut nobody, &["records.read"], &["planning"]);
        assert_err(
            module_scoped_precheck(&nobody, Operation::Read, ModuleScopedTarget::ProductionRun)
                .unwrap_err(),
            FailureKind::Forbidden,
            "ATTACHMENT_FORBIDDEN",
            "Your current assignment cannot access manufacturing files.",
        );
    }

    #[test]
    fn module_scoped_scope_is_exact_and_reports_not_found() {
        let row = targets();
        let mut scoped = actor();
        scoped.branch_id = Some("branch".into());
        scoped.department_id = Some("dept".into());
        let scope = module_scoped_scope(&scoped, Operation::Write, Some(&row)).unwrap();
        assert_eq!(scope.branch_id.as_deref(), Some("branch"));
        assert!(scope.editable);
        // Exact scope: a row without the selected Branch is outside scope.
        let mut scopeless = row.clone();
        scopeless.branch_id = None;
        assert_err(
            module_scoped_scope(&scoped, Operation::Read, Some(&scopeless)).unwrap_err(),
            FailureKind::Forbidden,
            "ATTACHMENT_SCOPE_FORBIDDEN",
            "The file owner is outside your Branch scope.",
        );
        let mut department = actor();
        department.department_id = Some("other".into());
        assert_err(
            module_scoped_scope(&department, Operation::Read, Some(&row)).unwrap_err(),
            FailureKind::Forbidden,
            "ATTACHMENT_SCOPE_FORBIDDEN",
            "The file owner is outside your Department scope.",
        );
        assert_err(
            module_scoped_scope(&actor(), Operation::Read, None).unwrap_err(),
            FailureKind::NotFound,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "The file owner was not found in this Company.",
        );
        // An empty-string selector is no selector.
        let mut empty = actor();
        empty.branch_id = Some(String::new());
        assert!(module_scoped_scope(&empty, Operation::Read, Some(&scopeless)).is_ok());
    }

    #[test]
    fn purchase_order_requires_procurement_authority_and_outstanding_state() {
        let mut buyer = actor();
        grant(&mut buyer, &["commerce.read"], &[]);
        assert!(purchase_order_precheck(&buyer, Operation::Read).is_ok());
        assert!(purchase_order_precheck(&buyer, Operation::Write).is_err());
        grant(&mut buyer, &["commerce.purchase"], &[]);
        assert!(purchase_order_precheck(&buyer, Operation::Bind).is_ok());
        assert_err(
            purchase_order_precheck(&actor(), Operation::Write).unwrap_err(),
            FailureKind::Forbidden,
            "ATTACHMENT_FORBIDDEN",
            "Procurement authority is required for supplier promise evidence.",
        );

        let confirmed = PurchaseOrderFacts {
            target: targets(),
            state: "confirmed".into(),
        };
        assert!(purchase_order_scope(&actor(), Operation::Write, Some(&confirmed)).is_ok());
        let mut fulfilled = confirmed.clone();
        fulfilled.state = "partially_fulfilled".into();
        assert!(purchase_order_scope(&actor(), Operation::Write, Some(&fulfilled)).is_ok());
        // Reads ignore state; writes demand an approved outstanding order.
        let mut draft = confirmed.clone();
        draft.state = "draft".into();
        assert!(purchase_order_scope(&actor(), Operation::Read, Some(&draft)).is_ok());
        assert_err(
            purchase_order_scope(&actor(), Operation::Write, Some(&draft)).unwrap_err(),
            FailureKind::Conflict,
            "ATTACHMENT_TARGET_STATE",
            "Supplier promise evidence requires an approved outstanding purchase order.",
        );
        assert_err(
            purchase_order_scope(&actor(), Operation::Read, None).unwrap_err(),
            FailureKind::NotFound,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "The purchase order was not found in this Company.",
        );
        // Exact scope precedes the state check.
        let mut scoped = actor();
        scoped.branch_id = Some("other".into());
        assert_err(
            purchase_order_scope(&scoped, Operation::Write, Some(&draft)).unwrap_err(),
            FailureKind::Forbidden,
            "ATTACHMENT_SCOPE_FORBIDDEN",
            "The file owner is outside your Branch scope.",
        );
    }

    #[test]
    fn signed_quote_requires_sales_authority_and_exact_scope() {
        let mut sales = actor();
        grant(&mut sales, &["commerce.sales"], &[]);
        assert!(signed_quote_precheck(&sales, Operation::Publish).is_ok());
        assert_err(
            signed_quote_precheck(&sales, Operation::Read).unwrap_err(),
            FailureKind::Forbidden,
            "ATTACHMENT_FORBIDDEN",
            "Sales authority is required for signed quotation documents.",
        );
        let row = targets();
        assert!(signed_quote_scope(&actor(), Operation::Write, Some(&row)).is_ok());
        assert_err(
            signed_quote_scope(&actor(), Operation::Read, None).unwrap_err(),
            FailureKind::NotFound,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "The quotation or sales order was not found in this Company.",
        );
        let mut department = actor();
        department.department_id = Some("other".into());
        assert_err(
            signed_quote_scope(&department, Operation::Read, Some(&row)).unwrap_err(),
            FailureKind::Forbidden,
            "ATTACHMENT_SCOPE_FORBIDDEN",
            "The file owner is outside your Department scope.",
        );
    }

    #[test]
    fn supplier_bill_match_uses_finance_authority_and_exact_scope() {
        let mut finance = actor();
        grant(&mut finance, &["finance.write"], &[]);
        assert!(supplier_bill_match_precheck(&finance, Operation::Write).is_ok());
        assert_err(
            supplier_bill_match_precheck(&finance, Operation::Read).unwrap_err(),
            FailureKind::Forbidden,
            "ATTACHMENT_FORBIDDEN",
            "Finance authority is required for supplier invoice documents.",
        );
        let row = targets();
        let mut scoped = actor();
        scoped.branch_id = Some("branch".into());
        assert!(supplier_bill_match_scope(&scoped, Operation::Read, Some(&row)).is_ok());
        let mut scopeless = row.clone();
        scopeless.branch_id = None;
        assert_err(
            supplier_bill_match_scope(&scoped, Operation::Read, Some(&scopeless)).unwrap_err(),
            FailureKind::Forbidden,
            "ATTACHMENT_SCOPE_FORBIDDEN",
            "The file owner is outside your Branch scope.",
        );
    }

    #[test]
    fn quality_spec_write_needs_a_company_assignment_and_loose_scope() {
        let mut releaser = actor();
        grant(&mut releaser, &["quality.release"], &[]);
        assert!(inventory_quality_spec_precheck(&releaser, Operation::Write).is_ok());
        assert_err(
            inventory_quality_spec_precheck(&releaser, Operation::Read).unwrap_err(),
            FailureKind::Forbidden,
            "ATTACHMENT_FORBIDDEN",
            "Quality authority is required for controlled specification documents.",
        );
        let mut branch_writer = releaser.clone();
        branch_writer.branch_id = Some("branch".into());
        assert_err(
            inventory_quality_spec_precheck(&branch_writer, Operation::Write).unwrap_err(),
            FailureKind::Forbidden,
            "ATTACHMENT_SCOPE_FORBIDDEN",
            "Use a Company Quality assignment to manage controlled specifications.",
        );
        let mut dept_writer = releaser.clone();
        dept_writer.department_id = Some("dept".into());
        assert!(inventory_quality_spec_precheck(&dept_writer, Operation::Write).is_err());
        // Reads keep loose scope: a selected Branch against a row without
        // one is allowed here (unlike the exact-scope families).
        let mut reader = actor();
        reader.branch_id = Some("branch".into());
        grant(&mut reader, &["quality.read"], &[]);
        assert!(inventory_quality_spec_precheck(&reader, Operation::Read).is_ok());
        let mut scopeless = targets();
        scopeless.branch_id = None;
        assert!(inventory_quality_spec_scope(&reader, Operation::Read, Some(&scopeless)).is_ok());
        assert_err(
            inventory_quality_spec_scope(&actor(), Operation::Read, None).unwrap_err(),
            FailureKind::NotFound,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "The file owner was not found in this Company.",
        );
    }

    #[test]
    fn ecommerce_listing_needs_sales_authority_and_module() {
        let mut seller = actor();
        grant(
            &mut seller,
            &["commerce.read", "commerce.sales"],
            &["ecommerce"],
        );
        assert!(ecommerce_listing_precheck(&seller, Operation::Read).is_ok());
        assert!(ecommerce_listing_precheck(&seller, Operation::Write).is_ok());
        let mut no_module = seller.clone();
        no_module.modules = vec![];
        assert_err(
            ecommerce_listing_precheck(&no_module, Operation::Read).unwrap_err(),
            FailureKind::Forbidden,
            "ATTACHMENT_FORBIDDEN",
            "E-commerce authority is required for listing files.",
        );
        let row = targets();
        let mut foreign = actor();
        foreign.branch_id = Some("other".into());
        assert_err(
            ecommerce_listing_scope(&foreign, Operation::Read, Some(&row)).unwrap_err(),
            FailureKind::Forbidden,
            "ATTACHMENT_SCOPE_FORBIDDEN",
            "The file owner is outside your Branch scope.",
        );
    }

    #[test]
    fn marketing_asset_purpose_owner_check_precedes_scope() {
        let mut marketer = actor();
        grant(&mut marketer, &["records.read"], &["marketing"]);
        assert!(marketing_asset_precheck(&marketer, Operation::Read).is_ok());
        assert_err(
            marketing_asset_precheck(&marketer, Operation::Write).unwrap_err(),
            FailureKind::Forbidden,
            "ATTACHMENT_FORBIDDEN",
            "Marketing authority is required for asset files.",
        );

        let brand_asset = MarketingAssetFacts {
            target: targets(),
            kind: "brand".into(),
        };
        for purpose in ["creative", "consent"] {
            assert_err(
                marketing_asset_scope(&actor(), purpose, Operation::Read, Some(&brand_asset))
                    .unwrap_err(),
                FailureKind::InvalidInput,
                "ATTACHMENT_PURPOSE_OWNER",
                "Creative media and rights evidence belong to a content marketing asset.",
            );
        }
        // Other purposes accept any asset kind; content accepts creative.
        assert!(
            marketing_asset_scope(&actor(), "source", Operation::Read, Some(&brand_asset)).is_ok()
        );
        let content = MarketingAssetFacts {
            kind: "content".into(),
            ..brand_asset.clone()
        };
        assert!(
            marketing_asset_scope(&actor(), "creative", Operation::Read, Some(&content)).is_ok()
        );
        // A missing row is not-found even for a purpose-bound asset.
        assert_err(
            marketing_asset_scope(&actor(), "creative", Operation::Read, None).unwrap_err(),
            FailureKind::NotFound,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "The file owner was not found in this Company.",
        );
        // The kind check precedes scope: a foreign Branch still sees 422.
        let mut foreign = actor();
        foreign.branch_id = Some("other".into());
        assert_err(
            marketing_asset_scope(&foreign, "creative", Operation::Read, Some(&brand_asset))
                .unwrap_err(),
            FailureKind::InvalidInput,
            "ATTACHMENT_PURPOSE_OWNER",
            "Creative media and rights evidence belong to a content marketing asset.",
        );
    }

    #[test]
    fn manufacturing_spec_needs_records_authority_and_module() {
        let mut engineer = actor();
        grant(&mut engineer, &["records.write"], &["manufacturing"]);
        assert!(manufacturing_spec_precheck(&engineer, Operation::Write).is_ok());
        assert_err(
            manufacturing_spec_precheck(&engineer, Operation::Read).unwrap_err(),
            FailureKind::Forbidden,
            "ATTACHMENT_FORBIDDEN",
            "Manufacturing authority is required for controlled specification files.",
        );
        let row = targets();
        assert!(manufacturing_spec_scope(&actor(), Operation::Read, Some(&row)).is_ok());
        let mut foreign = actor();
        foreign.department_id = Some("other".into());
        assert_err(
            manufacturing_spec_scope(&foreign, Operation::Read, Some(&row)).unwrap_err(),
            FailureKind::Forbidden,
            "ATTACHMENT_SCOPE_FORBIDDEN",
            "The file owner is outside your Department scope.",
        );
        assert_err(
            manufacturing_spec_scope(&actor(), Operation::Read, None).unwrap_err(),
            FailureKind::NotFound,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "The file owner was not found in this Company.",
        );
    }
}
