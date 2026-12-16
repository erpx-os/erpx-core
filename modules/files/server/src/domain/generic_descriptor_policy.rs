//! Pure Files policy for the generic attachment descriptor fallback.
//!
//! Rust port of `descriptorScope` in the TypeScript dispatcher
//! (`application/attachments/policy.ts`), restricted to its reachable
//! residual set. The TypeScript `descriptors` table lists 22 target
//! types, but 11 never reach the fallback in `authorizeAttachmentTarget`:
//! `asset`, `maintenance_work` and `production_run` and
//! `planning_scenario` are claimed by the remaining-operational
//! module-scoped branch, `quality_hold` / `inventory_quality_hold` by
//! the Quality branch, `commerce_order_delivery`, `product` and
//! `project` by their dedicated branches, `inventory_transit` by the
//! transit branch (source/target Branch by purpose), and
//! `field_service_visit` by the adapter's native-required refusal
//! (its `readDescriptor` case does not exist either). Three residual
//! types are only partly reachable: `purchase_order` purposes
//! `delivery_note` / `packing_list` / `damage_photo` take the
//! dedicated purchase-order branch and `supplier_promise` the
//! remaining-operational branch; `commerce_order` purposes
//! `purchase_receipt` and `signed_quote` are claimed the same way;
//! `inventory_transfer` purpose `direct_receipt_evidence` is claimed
//! by remaining-operational. [`target_kind`] encodes exactly that
//! reachable set; every other `(target_type, purpose_key)` falls
//! through so composition keeps the TypeScript branch order.
//!
//! The fallback itself is purpose-blind in TypeScript: permission is
//! selected from the [`GenericDescriptorTargetKind`] table by
//! operation only (`read` vs every other operation), checked before
//! the owner row is considered, and the Branch/Department checks fire
//! only when both the actor selector and the row value are present
//! and non-empty (TypeScript truthiness — a branchless row allows any
//! actor selector, unlike the exact-scope specialized branches).
//! This layer is transport- and persistence-independent: the caller
//! fetches owner facts through the application port (see
//! `crate::application::generic_descriptor_policy`), then applies
//! [`generic_descriptor_scope`]. No owner SQL lives here. Owner
//! source/purchase witnesses stay composition's responsibility.
//!
//! The version is carried as the exact `i64` bigint, following the
//! landed `quality_hold_policy` precedent; TypeScript's
//! `Number(row.version)` rounding above 2^53-1 is deliberately not
//! reproduced (see `version_is_carried_exactly`).
use crate::domain::quality_hold_policy::Operation;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// The 11 descriptor target types that reach the TypeScript fallback.
/// Any other `(target_type, purpose_key)` is not handled here and the
/// caller falls through to the claimed branch or terminal refusal.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GenericDescriptorTargetKind {
    ProcurementRfq,
    PurchaseOrder,
    SupplierBill,
    LandedCost,
    StockCount,
    InventoryStockCount,
    StockTransfer,
    InventoryTransfer,
    InventoryLot,
    CommerceOrder,
    CommerceReturn,
}

impl GenericDescriptorTargetKind {
    /// Registered Files target type spelling.
    pub fn target_type(self) -> &'static str {
        match self {
            Self::ProcurementRfq => "procurement_rfq",
            Self::PurchaseOrder => "purchase_order",
            Self::SupplierBill => "supplier_bill",
            Self::LandedCost => "landed_cost",
            Self::StockCount => "stock_count",
            Self::InventoryStockCount => "inventory_stock_count",
            Self::StockTransfer => "stock_transfer",
            Self::InventoryTransfer => "inventory_transfer",
            Self::InventoryLot => "inventory_lot",
            Self::CommerceOrder => "commerce_order",
            Self::CommerceReturn => "commerce_return",
        }
    }

    /// `(readPermission, writePermission)` from the TypeScript
    /// `descriptors` table for this kind.
    pub fn permissions(self) -> (&'static str, &'static str) {
        match self {
            Self::ProcurementRfq | Self::PurchaseOrder => ("commerce.read", "commerce.purchase"),
            Self::SupplierBill => ("finance.read", "finance.write"),
            Self::LandedCost
            | Self::StockCount
            | Self::InventoryStockCount
            | Self::StockTransfer
            | Self::InventoryTransfer
            | Self::InventoryLot => ("inventory.read", "inventory.prepare"),
            Self::CommerceOrder | Self::CommerceReturn => ("commerce.read", "commerce.sales"),
        }
    }
}

/// Purposes claimed by an earlier specialized branch; the fallback
/// never sees them (see module docs).
fn claimed_elsewhere(target_type: &str, purpose_key: &str) -> bool {
    match target_type {
        "purchase_order" => matches!(
            purpose_key,
            "delivery_note" | "packing_list" | "damage_photo" | "supplier_promise"
        ),
        "commerce_order" => matches!(purpose_key, "purchase_receipt" | "signed_quote"),
        "inventory_transfer" => purpose_key == "direct_receipt_evidence",
        _ => false,
    }
}

/// Pure target routing for the fallback's reachable set, in
/// TypeScript evaluation order: a claimed purpose falls through even
/// for a residual target type, and the 11 shadowed descriptor-table
/// types never route here.
pub fn target_kind(target_type: &str, purpose_key: &str) -> Option<GenericDescriptorTargetKind> {
    let kind = match target_type {
        "procurement_rfq" => GenericDescriptorTargetKind::ProcurementRfq,
        "purchase_order" => GenericDescriptorTargetKind::PurchaseOrder,
        "supplier_bill" => GenericDescriptorTargetKind::SupplierBill,
        "landed_cost" => GenericDescriptorTargetKind::LandedCost,
        "stock_count" => GenericDescriptorTargetKind::StockCount,
        "inventory_stock_count" => GenericDescriptorTargetKind::InventoryStockCount,
        "stock_transfer" => GenericDescriptorTargetKind::StockTransfer,
        "inventory_transfer" => GenericDescriptorTargetKind::InventoryTransfer,
        "inventory_lot" => GenericDescriptorTargetKind::InventoryLot,
        "commerce_order" => GenericDescriptorTargetKind::CommerceOrder,
        "commerce_return" => GenericDescriptorTargetKind::CommerceReturn,
        _ => return None,
    };
    (!claimed_elsewhere(target_type, purpose_key)).then_some(kind)
}

/// Current selected-work actor facts the fallback needs. Empty
/// branch/department strings are no selector (TypeScript
/// truthiness); `permissions` is the current effective list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GenericDescriptorActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub permissions: Vec<String>,
}

impl GenericDescriptorActor {
    /// Current effective permission check (TypeScript `hasPermission`).
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    pub fn has_branch_selector(&self) -> bool {
        self.branch_id
            .as_deref()
            .is_some_and(|value| !value.is_empty())
    }

    pub fn has_department_selector(&self) -> bool {
        self.department_id
            .as_deref()
            .is_some_and(|value| !value.is_empty())
    }
}

/// Owner target row projected to the facts the fallback reads
/// (TypeScript `readDescriptor` result). The owner port returns
/// `None` when the target is not found in the actor's Company.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GenericDescriptorFacts {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
}

/// Files target scope returned on allow (TypeScript
/// `AttachmentTargetScope`) with the exact bigint version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GenericDescriptorScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub editable: bool,
}

/// The permission the fallback requires for `kind`: reads are the
/// kind's read permission, every other operation its write permission.
pub fn generic_descriptor_required_permission(
    kind: GenericDescriptorTargetKind,
    read: bool,
) -> &'static str {
    let (read_permission, write_permission) = kind.permissions();
    if read {
        read_permission
    } else {
        write_permission
    }
}

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

/// Permission pre-check, run before the owner read exactly where the
/// TypeScript fallback checks it (the application port calls this
/// first; [`generic_descriptor_scope`] re-checks so the pure decision
/// keeps the same precedence standalone).
pub fn generic_descriptor_precheck(
    actor: &GenericDescriptorActor,
    kind: GenericDescriptorTargetKind,
    operation: Operation,
) -> Result<(), BusinessError> {
    if !actor.has_permission(&generic_descriptor_required_permission(
        kind,
        operation.is_read(),
    )) {
        return Err(err(
            FailureKind::Forbidden,
            "ATTACHMENT_FORBIDDEN",
            "Your current assignment cannot access files for this record.",
        ));
    }
    Ok(())
}

/// Generic fallback decision, in TypeScript `descriptorScope` order:
/// permission first (a missing permission is `403` even when the row
/// is also missing), then the missing row (`404`), then the
/// both-present Branch and Department selector checks. `editable` is
/// every non-read operation.
pub fn generic_descriptor_scope(
    actor: &GenericDescriptorActor,
    kind: GenericDescriptorTargetKind,
    operation: Operation,
    row: Option<&GenericDescriptorFacts>,
) -> Result<GenericDescriptorScope, BusinessError> {
    generic_descriptor_precheck(actor, kind, operation)?;
    let Some(row) = row else {
        return Err(err(
            FailureKind::NotFound,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "The file owner was not found in this Company.",
        ));
    };
    if actor.has_branch_selector()
        && row
            .branch_id
            .as_deref()
            .is_some_and(|value| !value.is_empty())
        && actor.branch_id.as_deref() != row.branch_id.as_deref()
    {
        return Err(err(
            FailureKind::Forbidden,
            "ATTACHMENT_SCOPE_FORBIDDEN",
            "The file owner is outside your Branch scope.",
        ));
    }
    if actor.has_department_selector()
        && row
            .department_id
            .as_deref()
            .is_some_and(|value| !value.is_empty())
        && actor.department_id.as_deref() != row.department_id.as_deref()
    {
        return Err(err(
            FailureKind::Forbidden,
            "ATTACHMENT_SCOPE_FORBIDDEN",
            "The file owner is outside your Department scope.",
        ));
    }
    Ok(GenericDescriptorScope {
        company_id: row.company_id.clone(),
        branch_id: row.branch_id.clone(),
        department_id: row.department_id.clone(),
        version: row.version,
        editable: !operation.is_read(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn actor(
        branch: Option<&str>,
        department: Option<&str>,
        permissions: &[&str],
    ) -> GenericDescriptorActor {
        GenericDescriptorActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            branch_id: branch.map(str::to_owned),
            department_id: department.map(str::to_owned),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
        }
    }

    fn facts(
        branch: Option<&str>,
        department: Option<&str>,
        version: i64,
    ) -> GenericDescriptorFacts {
        GenericDescriptorFacts {
            company_id: "company".into(),
            branch_id: branch.map(str::to_owned),
            department_id: department.map(str::to_owned),
            version,
        }
    }

    #[test]
    fn residual_kinds_route_with_exact_table_permissions() {
        // (target type, a residual purpose, read permission, write permission)
        let cases = [
            (
                "procurement_rfq",
                "supplier_quotation",
                "commerce.read",
                "commerce.purchase",
            ),
            (
                "purchase_order",
                "order_document",
                "commerce.read",
                "commerce.purchase",
            ),
            (
                "supplier_bill",
                "invoice_document",
                "finance.read",
                "finance.write",
            ),
            (
                "landed_cost",
                "freight_document",
                "inventory.read",
                "inventory.prepare",
            ),
            (
                "stock_count",
                "count_sheet",
                "inventory.read",
                "inventory.prepare",
            ),
            (
                "inventory_stock_count",
                "count_evidence",
                "inventory.read",
                "inventory.prepare",
            ),
            (
                "stock_transfer",
                "dispatch_evidence",
                "inventory.read",
                "inventory.prepare",
            ),
            (
                "inventory_transfer",
                "loss_evidence",
                "inventory.read",
                "inventory.prepare",
            ),
            (
                "inventory_lot",
                "coa",
                "inventory.read",
                "inventory.prepare",
            ),
            (
                "commerce_order",
                "customer_po",
                "commerce.read",
                "commerce.sales",
            ),
            (
                "commerce_return",
                "condition_photo",
                "commerce.read",
                "commerce.sales",
            ),
        ];
        for (target, purpose, read, write) in cases {
            let kind = target_kind(target, purpose).unwrap();
            assert_eq!(kind.target_type(), target);
            assert_eq!(kind.permissions(), (read, write));
            assert_eq!(generic_descriptor_required_permission(kind, true), read);
            assert_eq!(generic_descriptor_required_permission(kind, false), write);
        }
    }

    #[test]
    fn shadowed_descriptor_table_types_never_route_here() {
        // The other 11 `descriptors` entries are claimed by earlier
        // specialized branches (or the field native refusal); widening
        // the fallback to them would change codes/messages/scope rules.
        for target in [
            "inventory_transit",
            "product",
            "quality_hold",
            "inventory_quality_hold",
            "commerce_order_delivery",
            "asset",
            "maintenance_work",
            "field_service_visit",
            "production_run",
            "planning_scenario",
            "project",
            "purchase_receipt",
            "commerce_fulfillment",
            "unknown_target",
            "",
        ] {
            assert_eq!(target_kind(target, "any_purpose"), None, "{target}");
        }
    }

    #[test]
    fn claimed_purposes_fall_through_for_partly_residual_types() {
        for (target, purpose) in [
            ("purchase_order", "delivery_note"),
            ("purchase_order", "packing_list"),
            ("purchase_order", "damage_photo"),
            ("purchase_order", "supplier_promise"),
            ("commerce_order", "purchase_receipt"),
            ("commerce_order", "signed_quote"),
            ("inventory_transfer", "direct_receipt_evidence"),
        ] {
            assert_eq!(target_kind(target, purpose), None, "{target}:{purpose}");
        }
        // The remaining registered purposes of those types stay residual.
        assert_eq!(
            target_kind("purchase_order", "supplier_acknowledgement"),
            Some(GenericDescriptorTargetKind::PurchaseOrder)
        );
        assert_eq!(
            target_kind("commerce_order", "specification"),
            Some(GenericDescriptorTargetKind::CommerceOrder)
        );
        assert_eq!(
            target_kind("inventory_transfer", "receipt_evidence"),
            Some(GenericDescriptorTargetKind::InventoryTransfer)
        );
        assert_eq!(
            target_kind("stock_transfer", "receipt_evidence"),
            Some(GenericDescriptorTargetKind::StockTransfer)
        );
    }

    #[test]
    fn permission_is_checked_before_the_row() {
        let kind = GenericDescriptorTargetKind::ProcurementRfq;
        // No permission + no row is the permission refusal, not the 404:
        // TypeScript checks permission before reading the owner row.
        let error = generic_descriptor_scope(&actor(None, None, &[]), kind, Operation::Read, None)
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "ATTACHMENT_FORBIDDEN");
        assert_eq!(
            error.message,
            "Your current assignment cannot access files for this record."
        );
        assert!(
            generic_descriptor_precheck(&actor(None, None, &[]), kind, Operation::Read).is_err()
        );
        // With permission, the missing row is the 404.
        let error = generic_descriptor_scope(
            &actor(None, None, &["commerce.read"]),
            kind,
            Operation::Read,
            None,
        )
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");
        assert_eq!(
            error.message,
            "The file owner was not found in this Company."
        );
    }

    #[test]
    fn write_purposes_require_their_exact_permission() {
        let row = facts(Some("branch"), None, 7);
        // Supplier bill writes are finance.write, not finance.read.
        let bill = GenericDescriptorTargetKind::SupplierBill;
        assert!(
            generic_descriptor_scope(
                &actor(Some("branch"), None, &["finance.read"]),
                bill,
                Operation::Write,
                Some(&row),
            )
            .is_err()
        );
        assert!(
            generic_descriptor_scope(
                &actor(Some("branch"), None, &["finance.write"]),
                bill,
                Operation::Write,
                Some(&row),
            )
            .is_ok()
        );
        // Commerce-order writes are commerce.sales, not commerce.purchase.
        let order = GenericDescriptorTargetKind::CommerceOrder;
        assert!(
            generic_descriptor_scope(
                &actor(Some("branch"), None, &["commerce.purchase"]),
                order,
                Operation::Bind,
                Some(&row),
            )
            .is_err()
        );
        let scope = generic_descriptor_scope(
            &actor(Some("branch"), None, &["commerce.sales"]),
            order,
            Operation::Bind,
            Some(&row),
        )
        .unwrap();
        assert!(scope.editable);
        // Inventory writes are inventory.prepare on every stock kind.
        for kind in [
            GenericDescriptorTargetKind::LandedCost,
            GenericDescriptorTargetKind::StockCount,
            GenericDescriptorTargetKind::InventoryStockCount,
            GenericDescriptorTargetKind::StockTransfer,
            GenericDescriptorTargetKind::InventoryTransfer,
            GenericDescriptorTargetKind::InventoryLot,
        ] {
            assert!(
                generic_descriptor_scope(
                    &actor(Some("branch"), None, &["inventory.prepare"]),
                    kind,
                    Operation::Withdraw,
                    Some(&row),
                )
                .is_ok()
            );
            assert!(
                generic_descriptor_scope(
                    &actor(Some("branch"), None, &["inventory.read"]),
                    kind,
                    Operation::Withdraw,
                    Some(&row),
                )
                .is_err()
            );
        }
    }

    #[test]
    fn read_allow_carries_exact_row_scope() {
        let scope = generic_descriptor_scope(
            &actor(None, None, &["commerce.read"]),
            GenericDescriptorTargetKind::CommerceReturn,
            Operation::Read,
            Some(&facts(Some("branch"), None, 3)),
        )
        .unwrap();
        assert_eq!(scope.company_id, "company");
        assert_eq!(scope.branch_id, Some("branch".into()));
        assert_eq!(scope.department_id, None);
        assert_eq!(scope.version, 3);
        assert!(!scope.editable);
    }

    #[test]
    fn scope_checks_fire_only_when_both_sides_are_present() {
        let row = facts(Some("branch"), Some("dept"), 1);
        let read = &["inventory.read"];
        let kind = GenericDescriptorTargetKind::LandedCost;
        // Matching selectors allow; empty/missing selectors allow.
        assert!(
            generic_descriptor_scope(
                &actor(Some("branch"), Some("dept"), read),
                kind,
                Operation::Read,
                Some(&row)
            )
            .is_ok()
        );
        assert!(
            generic_descriptor_scope(&actor(None, None, read), kind, Operation::Read, Some(&row))
                .is_ok()
        );
        assert!(
            generic_descriptor_scope(
                &actor(Some(""), Some(""), read),
                kind,
                Operation::Read,
                Some(&row)
            )
            .is_ok()
        );
        // A branchless/departmentless row allows any actor selector: the
        // fallback's both-present rule, unlike exact-scope branches.
        assert!(
            generic_descriptor_scope(
                &actor(Some("branch"), Some("dept"), read),
                kind,
                Operation::Read,
                Some(&facts(None, None, 1)),
            )
            .is_ok()
        );
        // Mismatched present selector denies with the scope code.
        let error = generic_descriptor_scope(
            &actor(Some("other"), None, read),
            kind,
            Operation::Read,
            Some(&row),
        )
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "ATTACHMENT_SCOPE_FORBIDDEN");
        assert_eq!(
            error.message,
            "The file owner is outside your Branch scope."
        );
        let error = generic_descriptor_scope(
            &actor(None, Some("other"), read),
            kind,
            Operation::Read,
            Some(&row),
        )
        .unwrap_err();
        assert_eq!(error.code, "ATTACHMENT_SCOPE_FORBIDDEN");
        assert_eq!(
            error.message,
            "The file owner is outside your Department scope."
        );
    }

    #[test]
    fn version_is_carried_exactly() {
        let scope = generic_descriptor_scope(
            &actor(None, None, &["commerce.read"]),
            GenericDescriptorTargetKind::ProcurementRfq,
            Operation::Read,
            Some(&facts(None, None, i64::MAX)),
        )
        .unwrap();
        assert_eq!(scope.version, i64::MAX);
    }

    #[test]
    fn fallback_matches_typescript_descriptor_scope() {
        // This oracle stubs assignment and the earlier internal-policy
        // hooks (all decline), proving the inner fallback branch only,
        // not installed-policy authorization. Versions stay within the
        // JS safe-integer range: the Rust scope carries the exact
        // bigint, so the >2^53-1 Number-rounding cases of the retired
        // shape are covered by `version_is_carried_exactly` instead.
        let cases = json!([
            {"target":"procurement_rfq","purpose":"supplier_quotation","kind":"action","operation":"read","permissions":["commerce.read"],"branch":null,"department":null,"row":{"company_id":"c","branch_id":"b","department_id":"d","version":3}},
            {"target":"procurement_rfq","purpose":"supplier_quotation","kind":"record","operation":"write","permissions":["commerce.purchase"],"branch":"b","department":"d","row":{"company_id":"c","branch_id":"b","department_id":"d","version":7}},
            {"target":"purchase_order","purpose":"order_document","kind":"record","operation":"bind","permissions":["commerce.purchase"],"branch":"","department":"","row":{"company_id":"c","branch_id":null,"department_id":null,"version":9}},
            {"target":"supplier_bill","purpose":"tax_document","kind":"record","operation":"read","permissions":["finance.read"],"branch":"b","department":"d","row":{"company_id":"c","branch_id":null,"department_id":null,"version":1}},
            {"target":"landed_cost","purpose":"freight_document","kind":"record","operation":"write","permissions":["inventory.prepare"],"branch":"b","department":null,"row":{"company_id":"c","branch_id":"b","department_id":null,"version":2}},
            {"target":"stock_count","purpose":"count_sheet","kind":"action","operation":"read","permissions":["inventory.read"],"branch":null,"department":null,"row":{"company_id":"c","branch_id":"b","department_id":null,"version":4}},
            {"target":"inventory_stock_count","purpose":"count_evidence","kind":"action","operation":"withdraw","permissions":["inventory.prepare"],"branch":"x","department":null,"row":{"company_id":"c","branch_id":"b","department_id":null,"version":5}},
            {"target":"stock_transfer","purpose":"dispatch_evidence","kind":"action","operation":"read","permissions":["inventory.read"],"branch":null,"department":null,"row":{"company_id":"c","branch_id":"b","department_id":null,"version":6}},
            {"target":"inventory_transfer","purpose":"loss_evidence","kind":"action","operation":"read","permissions":["inventory.read"],"branch":null,"department":null,"row":{"company_id":"c","branch_id":"b","department_id":null,"version":6}},
            {"target":"inventory_lot","purpose":"certificate","kind":"record","operation":"publish","permissions":["inventory.prepare"],"branch":null,"department":null,"row":{"company_id":"c","branch_id":null,"department_id":null,"version":8}},
            {"target":"commerce_order","purpose":"customer_po","kind":"record","operation":"read","permissions":["commerce.read"],"branch":null,"department":null,"row":{"company_id":"c","branch_id":"b","department_id":null,"version":9007199254740991_i64}},
            {"target":"commerce_return","purpose":"condition_photo","kind":"action","operation":"write","permissions":["commerce.sales"],"branch":null,"department":null,"row":{"company_id":"c","branch_id":"b","department_id":null,"version":11}},
            {"target":"supplier_bill","purpose":"invoice_document","kind":"record","operation":"read","permissions":[],"branch":null,"department":null,"row":{"company_id":"c","branch_id":null,"department_id":null,"version":1}},
            {"target":"landed_cost","purpose":"customs_document","kind":"record","operation":"read","permissions":[],"branch":null,"department":null,"row":null},
            {"target":"stock_count","purpose":"count_photo","kind":"action","operation":"read","permissions":["inventory.read"],"branch":null,"department":null,"row":null}
        ]);
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let application = root.join("modules/files/server/src/application/attachments/policy.ts");
        let script = r#"if(Bun.version!=='1.4.3')throw Error('PINNED_BUN_REQUIRED');const {createAttachmentPolicy}=await import(process.argv[1]);const cases=JSON.parse(process.argv[2]);const out=[];for(const c of cases){const api=createAttachmentPolicy({clock:{now:()=>1},error:(status,code,message)=>Object.assign(new Error(message),{status,code})});const db={readCurrentAssignment:async()=>({permissions:JSON.stringify(c.permissions),modules_json:'[]',role_permissions:'[]'}),authorizePortalCollaborationAttachmentTarget:async()=>null,authorizeSensitiveAttachmentTarget:async()=>null,authorizeFinanceOperationsAttachmentTarget:async()=>null,authorizeRemainingOperationalAttachmentTarget:async()=>null,readDescriptor:async()=>c.row};const actor={userId:'u',companyId:'c',assignmentId:'a',role:'custom_test',permissions:c.permissions,modules:[],branchId:c.branch,departmentId:c.department};try{const policy=api.attachmentPolicy(c.target,c.purpose,c.kind);out.push({scope:await api.authorizeAttachmentTarget(db,actor,policy,'target-1',c.operation)})}catch(e){out.push({error:{status:e.status,code:e.code,message:e.message}})}}process.stdout.write(JSON.stringify(out));"#;
        let output =
            std::process::Command::new(std::env::var("ERPX_BUN_BIN").expect("pinned Bun required"))
                .current_dir(root)
                .args(["--conditions=react-server", "-e", script])
                .arg(application)
                .arg(cases.to_string())
                .output()
                .unwrap();
        assert!(
            output.status.success(),
            "TS oracle: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let mut expected: Vec<Value> = serde_json::from_slice(&output.stdout).unwrap();
        for item in &mut expected {
            if let Some(scope) = item.get_mut("scope") {
                let number = scope["version"].as_f64().unwrap();
                scope["version"] = json!(number);
            }
        }
        let actual: Vec<Value> = cases.as_array().unwrap().iter().map(|case| {
            let value = &case["row"];
            let row = (!value.is_null()).then(|| GenericDescriptorFacts {
                company_id: value["company_id"].as_str().unwrap().into(),
                branch_id: value["branch_id"].as_str().map(str::to_owned),
                department_id: value["department_id"].as_str().map(str::to_owned),
                version: value["version"].as_i64().unwrap(),
            });
            let kind = target_kind(
                case["target"].as_str().unwrap(),
                case["purpose"].as_str().unwrap(),
            )
            .unwrap();
            let operation = Operation::from_wire(case["operation"].as_str().unwrap()).unwrap();
            let actor = GenericDescriptorActor {
                user_id: "u".into(),
                company_id: "c".into(),
                branch_id: case["branch"].as_str().map(str::to_owned),
                department_id: case["department"].as_str().map(str::to_owned),
                permissions: case["permissions"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|permission| permission.as_str().unwrap().to_owned())
                    .collect(),
            };
            match generic_descriptor_scope(&actor, kind, operation, row.as_ref()) {
                Ok(scope) => json!({"scope":{"companyId":scope.company_id,"branchId":scope.branch_id,"departmentId":scope.department_id,"version":scope.version as f64,"editable":scope.editable}}),
                Err(error) => {
                    let status = match error.kind {
                        FailureKind::Forbidden => 403,
                        FailureKind::NotFound => 404,
                        _ => 500,
                    };
                    json!({"error":{"status":status,"code":error.code,"message":error.message}})
                }
            }
        }).collect();
        assert_eq!(actual, expected);
    }
}
