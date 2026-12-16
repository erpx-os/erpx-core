//! Pure Files policy for the dedicated purchase-order receipt
//! attachment branch.
//!
//! Rust port of the branch in the TypeScript dispatcher
//! (`application/attachments/policy.ts`) that claims
//! `purchase_order` purposes `delivery_note` / `packing_list` /
//! `damage_photo` and `commerce_order` purpose `purchase_receipt`,
//! reading the purchase order through `readPurchaseOrder`:
//!
//! * the row is read first; a missing row **or** a missing
//!   permission both refuse under the single
//!   `ATTACHMENT_TARGET_NOT_FOUND` code (*"Purchase order not found
//!   or unavailable."*) — 404 when the row is absent, 403 when it
//!   is present but the grant is missing;
//! * reads require `commerce.read`; every other operation requires
//!   `inventory.prepare` **or** `commerce.purchase`;
//! * the Branch check is actor-only (`actor.branchId &&
//!   actor.branchId !== row.branch_id`): a branchless row denies a
//!   branch-scoped actor, unlike the descriptor fallback's
//!   both-present rule. There is no Department check; the row's
//!   `department_id` is carried into the scope verbatim;
//! * `editable` is every non-read operation.
//!
//! Neighbouring claims stay put, in TypeScript evaluation order:
//! `supplier_promise` (purchase_order) and `signed_quote`
//! (commerce_order) are claimed earlier by the
//! remaining-operational branch; every non-receipt purpose falls
//! through to the generic descriptor fallback. The specialized
//! Commerce plan for this branch is `RD_POLICY_PURCHASE_ORDER`
//! (`commerce_rd_policy_purchase_order`, real department) — not
//! the generic `RD_POLICY_PURCHASE_ORDER_DESCRIPTOR` (department
//! forced NULL).
//!
//! This layer is transport- and persistence-independent: the
//! caller fetches owner facts through the application port (see
//! `crate::application::purchase_order_receipt_policy`), then
//! applies `purchase_order_receipt_scope`. No owner SQL lives in
//! this module. Owner source/purchase witnesses stay
//! composition's responsibility. The actor permission list is the
//! caller's *current* effective intersection (TypeScript
//! `hasPermission`), supplied by composition; never a request claim.
use crate::domain::quality_hold_policy::Operation;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// The two target types whose receipt purposes route here.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PurchaseOrderReceiptTargetKind {
    PurchaseOrder,
    CommerceOrder,
}

impl PurchaseOrderReceiptTargetKind {
    /// Registered Files target type spelling.
    pub fn target_type(self) -> &'static str {
        match self {
            Self::PurchaseOrder => "purchase_order",
            Self::CommerceOrder => "commerce_order",
        }
    }

    /// The receipt purposes this branch claims for the kind
    /// (TypeScript purpose lists, verbatim).
    pub fn receipt_purposes(self) -> &'static [&'static str] {
        match self {
            Self::PurchaseOrder => &["delivery_note", "packing_list", "damage_photo"],
            Self::CommerceOrder => &["purchase_receipt"],
        }
    }
}

/// Pure `(target_type, purpose_key)` routing for this branch. Any
/// other pair — including the remaining-operational claims
/// (`supplier_promise`, `signed_quote`) and every fallback purpose
/// — falls through to the next dispatcher branch.
pub fn target_kind(target_type: &str, purpose_key: &str) -> Option<PurchaseOrderReceiptTargetKind> {
    let kind = match target_type {
        "purchase_order" => PurchaseOrderReceiptTargetKind::PurchaseOrder,
        "commerce_order" => PurchaseOrderReceiptTargetKind::CommerceOrder,
        _ => return None,
    };
    kind.receipt_purposes()
        .contains(&purpose_key)
        .then_some(kind)
}

/// Current selected-work actor facts the branch needs. Only the
/// Branch selector and the permission list are consulted; an empty
/// branch string is no selector (TypeScript truthiness).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PurchaseOrderReceiptActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub permissions: Vec<String>,
}

impl PurchaseOrderReceiptActor {
    /// Current effective permission check (TypeScript `hasPermission`).
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    pub fn has_branch_selector(&self) -> bool {
        self.branch_id
            .as_deref()
            .is_some_and(|value| !value.is_empty())
    }
}

/// Owner target row projected to the facts the branch reads
/// (TypeScript `readPurchaseOrder` result over the specialized
/// `RD_POLICY_PURCHASE_ORDER` plan). The owner port returns `None`
/// when no purchase order is found in the actor's Company.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PurchaseOrderReceiptFacts {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
}

/// Files target scope returned on allow (TypeScript
/// `AttachmentTargetScope`) with the exact bigint version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PurchaseOrderReceiptScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub editable: bool,
}

/// The branch grant rule: reads need `commerce.read`; every other
/// operation needs `inventory.prepare` or `commerce.purchase`.
pub fn purchase_order_receipt_allowed(
    actor: &PurchaseOrderReceiptActor,
    operation: Operation,
) -> bool {
    if operation.is_read() {
        actor.has_permission("commerce.read")
    } else {
        actor.has_permission("inventory.prepare") || actor.has_permission("commerce.purchase")
    }
}

fn not_found_or_forbidden(row_present: bool) -> BusinessError {
    BusinessError::new(
        if row_present {
            FailureKind::Forbidden
        } else {
            FailureKind::NotFound
        },
        "ATTACHMENT_TARGET_NOT_FOUND",
        "Purchase order not found or unavailable.",
    )
}

/// Dedicated receipt-branch decision, in TypeScript order: row
/// and grant collapse into one refusal (404 absent row, 403
/// present row without grant), then the actor-only Branch check.
/// `editable` is every non-read operation.
pub fn purchase_order_receipt_scope(
    actor: &PurchaseOrderReceiptActor,
    operation: Operation,
    row: Option<&PurchaseOrderReceiptFacts>,
) -> Result<PurchaseOrderReceiptScope, BusinessError> {
    let Some(row) = row else {
        return Err(not_found_or_forbidden(false));
    };
    if !purchase_order_receipt_allowed(actor, operation) {
        return Err(not_found_or_forbidden(true));
    }
    if actor.has_branch_selector() && actor.branch_id.as_deref() != row.branch_id.as_deref() {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ATTACHMENT_SCOPE_FORBIDDEN",
            "The purchase receipt is outside your Branch scope.",
        ));
    }
    Ok(PurchaseOrderReceiptScope {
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

    fn actor(branch: Option<&str>, permissions: &[&str]) -> PurchaseOrderReceiptActor {
        PurchaseOrderReceiptActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            branch_id: branch.map(str::to_owned),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
        }
    }

    fn facts(
        branch: Option<&str>,
        department: Option<&str>,
        version: i64,
    ) -> PurchaseOrderReceiptFacts {
        PurchaseOrderReceiptFacts {
            company_id: "company".into(),
            branch_id: branch.map(str::to_owned),
            department_id: department.map(str::to_owned),
            version,
        }
    }

    #[test]
    fn only_receipt_purposes_route_here() {
        for (target, purpose, kind) in [
            (
                "purchase_order",
                "delivery_note",
                PurchaseOrderReceiptTargetKind::PurchaseOrder,
            ),
            (
                "purchase_order",
                "packing_list",
                PurchaseOrderReceiptTargetKind::PurchaseOrder,
            ),
            (
                "purchase_order",
                "damage_photo",
                PurchaseOrderReceiptTargetKind::PurchaseOrder,
            ),
            (
                "commerce_order",
                "purchase_receipt",
                PurchaseOrderReceiptTargetKind::CommerceOrder,
            ),
        ] {
            assert_eq!(target_kind(target, purpose), Some(kind));
            assert!(kind.receipt_purposes().contains(&purpose));
        }
        // Remaining-operational claims and generic fallbacks fall through.
        assert_eq!(target_kind("purchase_order", "supplier_promise"), None);
        assert_eq!(target_kind("purchase_order", "order_document"), None);
        assert_eq!(
            target_kind("purchase_order", "supplier_acknowledgement"),
            None
        );
        assert_eq!(target_kind("commerce_order", "signed_quote"), None);
        assert_eq!(target_kind("commerce_order", "contract"), None);
        assert_eq!(target_kind("purchase_receipt", "delivery_note"), None);
        assert_eq!(target_kind("supplier_bill", "invoice_document"), None);
    }

    #[test]
    fn row_and_grant_collapse_into_one_refusal() {
        // Missing row: 404 even with the grant.
        let error =
            purchase_order_receipt_scope(&actor(None, &["commerce.read"]), Operation::Read, None)
                .unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");
        assert_eq!(error.message, "Purchase order not found or unavailable.");
        // Present row without grant: same code, 403.
        let error = purchase_order_receipt_scope(
            &actor(None, &[]),
            Operation::Read,
            Some(&facts(None, None, 1)),
        )
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");
        assert_eq!(error.message, "Purchase order not found or unavailable.");
    }

    #[test]
    fn grant_rule_reads_commerce_read_writes_prepare_or_purchase() {
        let row = facts(Some("branch"), Some("dept"), 5);
        // Read with commerce.purchase only: denied (no fallback grant).
        let error = purchase_order_receipt_scope(
            &actor(Some("branch"), &["commerce.purchase"]),
            Operation::Read,
            Some(&row),
        )
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        // Read with commerce.read: allowed, not editable, dept carried.
        let scope = purchase_order_receipt_scope(
            &actor(Some("branch"), &["commerce.read"]),
            Operation::Read,
            Some(&row),
        )
        .unwrap();
        assert_eq!(scope.department_id, Some("dept".into()));
        assert!(!scope.editable);
        // Write with either grant: allowed and editable.
        for permissions in [&["inventory.prepare"][..], &["commerce.purchase"][..]] {
            let scope = purchase_order_receipt_scope(
                &actor(Some("branch"), permissions),
                Operation::Bind,
                Some(&row),
            )
            .unwrap();
            assert!(scope.editable);
        }
        // Write with only commerce.read: denied.
        assert!(
            purchase_order_receipt_scope(
                &actor(Some("branch"), &["commerce.read"]),
                Operation::Write,
                Some(&row),
            )
            .is_err()
        );
    }

    #[test]
    fn branch_check_is_actor_only_and_department_is_never_checked() {
        let read = &["commerce.read"];
        // Branchless row denies a branch-scoped actor (unlike the
        // descriptor fallback's both-present rule).
        let error = purchase_order_receipt_scope(
            &actor(Some("branch"), read),
            Operation::Read,
            Some(&facts(None, None, 1)),
        )
        .unwrap_err();
        assert_eq!(error.code, "ATTACHMENT_SCOPE_FORBIDDEN");
        assert_eq!(
            error.message,
            "The purchase receipt is outside your Branch scope."
        );
        // No selector (or empty) allows any row branch.
        let row = facts(Some("branch"), Some("dept"), 1);
        assert!(
            purchase_order_receipt_scope(&actor(None, read), Operation::Read, Some(&row)).is_ok()
        );
        assert!(
            purchase_order_receipt_scope(&actor(Some(""), read), Operation::Read, Some(&row))
                .is_ok()
        );
        // Matching selector allows; department is carried, not checked.
        let scope =
            purchase_order_receipt_scope(&actor(Some("branch"), read), Operation::Read, Some(&row))
                .unwrap();
        assert_eq!(scope.department_id, Some("dept".into()));
    }

    #[test]
    fn version_is_carried_exactly() {
        let scope = purchase_order_receipt_scope(
            &actor(None, &["commerce.read"]),
            Operation::Read,
            Some(&facts(None, None, i64::MAX)),
        )
        .unwrap();
        assert_eq!(scope.version, i64::MAX);
    }

    #[test]
    fn receipt_branch_matches_typescript_purchase_order_branch() {
        // Oracle over the inner dispatcher (`policy.ts`): receipt
        // purposes only — non-receipt purposes fall through to the
        // generic fallback (covered by generic_descriptor_policy's
        // oracle) and remaining-operational claims never reach
        // this branch. Versions stay within the JS safe-integer
        // range; >2^53-1 rounding is covered by the exact test.
        let cases = json!([
            {"target":"purchase_order","purpose":"delivery_note","operation":"read","permissions":["commerce.read"],"branch":null,"row":{"company_id":"c","branch_id":"b","department_id":"d","version":3}},
            {"target":"purchase_order","purpose":"packing_list","operation":"bind","permissions":["inventory.prepare"],"branch":"b","row":{"company_id":"c","branch_id":"b","department_id":"d","version":7}},
            {"target":"purchase_order","purpose":"damage_photo","operation":"write","permissions":["commerce.purchase"],"branch":"","row":{"company_id":"c","branch_id":null,"department_id":null,"version":9}},
            {"target":"commerce_order","purpose":"purchase_receipt","operation":"read","permissions":["commerce.purchase"],"branch":null,"row":{"company_id":"c","branch_id":"b","department_id":"d","version":1}},
            {"target":"commerce_order","purpose":"purchase_receipt","operation":"read","permissions":["commerce.read"],"branch":"b","row":{"company_id":"c","branch_id":null,"department_id":null,"version":1}},
            {"target":"purchase_order","purpose":"delivery_note","operation":"read","permissions":[],"branch":null,"row":{"company_id":"c","branch_id":"b","department_id":"d","version":1}},
            {"target":"purchase_order","purpose":"delivery_note","operation":"read","permissions":["commerce.read"],"branch":null,"row":null},
            {"target":"commerce_order","purpose":"purchase_receipt","operation":"read","permissions":["commerce.read"],"branch":"x","row":{"company_id":"c","branch_id":"b","department_id":"d","version":9007199254740991_i64}}
        ]);
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let application = root.join("modules/files/server/src/application/attachments/policy.ts");
        let script = r#"if(Bun.version!=='1.4.3')throw Error('PINNED_BUN_REQUIRED');const {createAttachmentPolicy}=await import(process.argv[1]);const cases=JSON.parse(process.argv[2]);const out=[];for(const c of cases){const api=createAttachmentPolicy({clock:{now:()=>1},error:(status,code,message)=>Object.assign(new Error(message),{status,code})});const db={readCurrentAssignment:async()=>({permissions:JSON.stringify(c.permissions),modules_json:'[]',role_permissions:'[]'}),authorizePortalCollaborationAttachmentTarget:async()=>null,authorizeSensitiveAttachmentTarget:async()=>null,authorizeFinanceOperationsAttachmentTarget:async()=>null,authorizeRemainingOperationalAttachmentTarget:async()=>null,readPurchaseOrder:async()=>c.row};const actor={userId:'u',companyId:'c',assignmentId:'a',role:'custom_test',permissions:c.permissions,modules:[],branchId:c.branch,departmentId:null};try{const policy=api.attachmentPolicy(c.target,c.purpose,'action');out.push({scope:await api.authorizeAttachmentTarget(db,actor,policy,'po-1',c.operation)})}catch(e){out.push({error:{status:e.status,code:e.code,message:e.message}})}}process.stdout.write(JSON.stringify(out));"#;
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
            let row = (!value.is_null()).then(|| PurchaseOrderReceiptFacts {
                company_id: value["company_id"].as_str().unwrap().into(),
                branch_id: value["branch_id"].as_str().map(str::to_owned),
                department_id: value["department_id"].as_str().map(str::to_owned),
                version: value["version"].as_i64().unwrap(),
            });
            let operation = Operation::from_wire(case["operation"].as_str().unwrap()).unwrap();
            let actor = PurchaseOrderReceiptActor {
                user_id: "u".into(),
                company_id: "c".into(),
                branch_id: case["branch"].as_str().map(str::to_owned),
                permissions: case["permissions"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|permission| permission.as_str().unwrap().to_owned())
                    .collect(),
            };
            match purchase_order_receipt_scope(&actor, operation, row.as_ref()) {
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
