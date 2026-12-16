//! Pure Files policy for purchase-receipt attachment targets.
//!
//! Rust port of the purchase-receipt branch in the TypeScript
//! dispatcher `application/attachments/policy.ts`
//! (`purchase_receipt`): the owner row is read first, then the
//! dual-permission check is applied in its exact TypeScript
//! precedence form —
//!
//! ```text
//! !row || !hasPermission(actor, primary) && !hasPermission(actor, "commerce.purchase")
//! ```
//!
//! where `primary` is `commerce.read` for reads and
//! `inventory.prepare` otherwise. Because `&&` binds tighter than
//! `||`, the branch denies only when the row is missing or when
//! *both* the primary permission and `commerce.purchase` are absent;
//! equivalently it allows when either grant is present. The
//! `commerce.purchase` grant therefore also satisfies reads, exactly
//! as in TypeScript; this quirk is preserved, not repaired. The
//! branch is purpose-independent (registered purposes
//! `delivery_note` / `packing_list` / `damage_photo` are all action
//! purposes and none is consulted) and performs no Branch or
//! Department selector check, unlike its neighbours
//! `commerce_order_delivery` and the purchase-order receipt branch —
//! the row's `branch_id` / `department_id` are carried into the
//! scope verbatim. This layer is transport- and
//! persistence-independent: the caller fetches the owner facts
//! through the application port (see
//! `crate::application::purchase_receipt_policy`), then applies
//! `purchase_receipt_scope`. No owner SQL lives in this module.
//!
//! The actor permission list is the caller's *current* effective
//! intersection (TypeScript `hasPermission`), supplied by composition
//! from the retained assignment. It is never a request claim. Failure
//! codes and messages are exact; the `FailureKind` mapping is
//! 403 -> Forbidden, 404 -> NotFound.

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

/// The single purchase-receipt target type the TypeScript branch
/// routes here. Any other target type is not handled here and the
/// caller falls through to the next branch (TypeScript returns `null`
/// from the internal policies and never enters this branch).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PurchaseReceiptTargetKind {
    PurchaseReceipt,
}

impl PurchaseReceiptTargetKind {
    /// Registered Files target type spelling.
    pub fn target_type(self) -> &'static str {
        match self {
            Self::PurchaseReceipt => "purchase_receipt",
        }
    }
}

/// Pure target routing for the purchase-receipt branch.
pub fn target_kind(target_type: &str) -> Option<PurchaseReceiptTargetKind> {
    match target_type {
        "purchase_receipt" => Some(PurchaseReceiptTargetKind::PurchaseReceipt),
        _ => None,
    }
}

/// Current selected-work actor facts the purchase-receipt branch
/// needs. Only the permission list is consulted: the branch performs
/// no Branch or Department selector check, so no selector fields are
/// carried. `permissions` is the current effective list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PurchaseReceiptActor {
    pub user_id: String,
    pub company_id: String,
    pub permissions: Vec<String>,
}

impl PurchaseReceiptActor {
    /// Current effective permission check (TypeScript `hasPermission`).
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }
}

/// Owner target row projected to the facts the branch reads
/// (TypeScript `readPurchaseReceipt` result: the purchase order row
/// `id=? AND company_id=? AND kind='purchase'`). The owner port
/// returns `None` when no such purchase order is found in the actor's
/// Company.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PurchaseReceiptFacts {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
}

/// Files target scope returned on allow (TypeScript
/// `AttachmentTargetScope`): the row's Branch and Department verbatim.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PurchaseReceiptScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub editable: bool,
}

/// The primary permission of the dual check (TypeScript permission
/// selection), before the `commerce.purchase` alternative.
pub fn purchase_receipt_primary_permission(read: bool) -> &'static str {
    if read {
        "commerce.read"
    } else {
        "inventory.prepare"
    }
}

/// Dual-permission allowance in exact TypeScript precedence form:
/// the primary permission *or* `commerce.purchase` allows (for reads
/// and writes alike); only the absence of both denies.
pub fn purchase_receipt_allowed(actor: &PurchaseReceiptActor, operation: Operation) -> bool {
    actor.has_permission(purchase_receipt_primary_permission(operation.is_read()))
        || actor.has_permission("commerce.purchase")
}

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

/// Purchase-receipt branch decision, in TypeScript order: a missing
/// row is `404` even when a permission is present; a present row
/// satisfying neither permission is `403` under the same
/// `ATTACHMENT_TARGET_NOT_FOUND` code. There is no selector check
/// after the permission check. `editable` is every non-read
/// operation.
pub fn purchase_receipt_scope(
    actor: &PurchaseReceiptActor,
    operation: Operation,
    row: Option<&PurchaseReceiptFacts>,
) -> Result<PurchaseReceiptScope, BusinessError> {
    let Some(row) = row else {
        return Err(err(
            FailureKind::NotFound,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "Purchase receipt not found or unavailable.",
        ));
    };
    if !purchase_receipt_allowed(actor, operation) {
        return Err(err(
            FailureKind::Forbidden,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "Purchase receipt not found or unavailable.",
        ));
    }
    Ok(PurchaseReceiptScope {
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

    fn actor(permissions: &[&str]) -> PurchaseReceiptActor {
        PurchaseReceiptActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
        }
    }

    fn facts(branch: Option<&str>, department: Option<&str>, version: i64) -> PurchaseReceiptFacts {
        PurchaseReceiptFacts {
            company_id: "company".into(),
            branch_id: branch.map(str::to_owned),
            department_id: department.map(str::to_owned),
            version,
        }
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
        assert!(!Operation::Bind.is_read());
    }

    #[test]
    fn only_purchase_receipt_routes_here() {
        assert_eq!(
            target_kind("purchase_receipt"),
            Some(PurchaseReceiptTargetKind::PurchaseReceipt)
        );
        assert_eq!(
            PurchaseReceiptTargetKind::PurchaseReceipt.target_type(),
            "purchase_receipt"
        );
        // Neighbouring branches are different targets and must fall
        // through, never widen here. `commerce_order` with purpose
        // `purchase_receipt` is the separate purchase-order branch.
        assert_eq!(target_kind("commerce_order_delivery"), None);
        assert_eq!(target_kind("commerce_fulfillment"), None);
        assert_eq!(target_kind("purchase_order"), None);
        assert_eq!(target_kind("commerce_order"), None);
    }

    #[test]
    fn primary_permission_selects_by_operation_only() {
        assert_eq!(
            purchase_receipt_primary_permission(true),
            "commerce.read"
        );
        assert_eq!(
            purchase_receipt_primary_permission(false),
            "inventory.prepare"
        );
    }

    #[test]
    fn dual_permission_quirk_matches_typescript_precedence() {
        // `!row || !primary && !commerce.purchase`: deny only when
        // both grants are absent — so commerce.purchase alone allows
        // reads as well as writes, exactly as in TypeScript.
        let row = facts(Some("branch"), Some("dept"), 1);
        // Reads: commerce.read or commerce.purchase allow;
        // inventory.prepare alone does not.
        assert!(purchase_receipt_allowed(&actor(&["commerce.read"]), Operation::Read));
        assert!(purchase_receipt_allowed(
            &actor(&["commerce.purchase"]),
            Operation::Read
        ));
        assert!(!purchase_receipt_allowed(
            &actor(&["inventory.prepare"]),
            Operation::Read
        ));
        assert!(!purchase_receipt_allowed(&actor(&[]), Operation::Read));
        // Writes: inventory.prepare or commerce.purchase allow;
        // commerce.read alone does not.
        for operation in [Operation::Write, Operation::Bind, Operation::Publish] {
            assert!(purchase_receipt_allowed(
                &actor(&["inventory.prepare"]),
                operation
            ));
            assert!(purchase_receipt_allowed(
                &actor(&["commerce.purchase"]),
                operation
            ));
            assert!(!purchase_receipt_allowed(
                &actor(&["commerce.read"]),
                operation
            ));
            assert!(purchase_receipt_scope(&actor(&["inventory.prepare"]), operation, Some(&row)).is_ok());
        }
    }

    #[test]
    fn read_allow_carries_exact_row_scope() {
        let scope = purchase_receipt_scope(
            &actor(&["commerce.read"]),
            Operation::Read,
            Some(&facts(Some("branch"), Some("dept"), 3)),
        )
        .unwrap();
        assert_eq!(scope.company_id, "company");
        assert_eq!(scope.branch_id, Some("branch".into()));
        assert_eq!(scope.department_id, Some("dept".into()));
        assert_eq!(scope.version, 3);
        assert!(!scope.editable);
        // Branchless/departmentless rows carry None verbatim.
        let scope = purchase_receipt_scope(
            &actor(&["commerce.purchase"]),
            Operation::Read,
            Some(&facts(None, None, 1)),
        )
        .unwrap();
        assert_eq!(scope.branch_id, None);
        assert_eq!(scope.department_id, None);
    }

    #[test]
    fn missing_row_is_not_found_even_with_permission() {
        let error = purchase_receipt_scope(
            &actor(&["commerce.read", "commerce.purchase"]),
            Operation::Read,
            None,
        )
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");
        assert_eq!(error.message, "Purchase receipt not found or unavailable.");
    }

    #[test]
    fn present_row_without_either_permission_is_forbidden_same_code() {
        let row = facts(Some("branch"), None, 1);
        let error =
            purchase_receipt_scope(&actor(&["inventory.read"]), Operation::Write, Some(&row))
                .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");
        assert_eq!(error.message, "Purchase receipt not found or unavailable.");
    }

    #[test]
    fn version_is_carried_exactly() {
        // Every landed internal scope carries the exact bigint; the
        // JavaScript `Number(row.version)` rounding above 2^53-1 is
        // deliberately not reproduced (see the oracle test).
        let scope = purchase_receipt_scope(
            &actor(&["commerce.read"]),
            Operation::Read,
            Some(&facts(None, None, i64::MAX)),
        )
        .unwrap();
        assert_eq!(scope.version, i64::MAX);
    }

    #[test]
    fn purchase_receipt_branch_matches_typescript_target_scope() {
        // This oracle stubs assignment, target and internal-policy
        // hooks. It proves the inner target-scope branch only, not
        // installed-policy authorization. Versions stay within the JS
        // safe-integer range: the Rust scope carries the exact bigint,
        // so the >2^53-1 Number-rounding cases of the retired f64
        // shape are covered by `version_is_carried_exactly` instead.
        // The actor carries a Branch selector that never matches the
        // row: the TypeScript branch performs no selector check, so
        // allows must survive it (unlike the neighbouring branches).
        let cases = json!([
            {"target":"purchase_receipt","purpose":"delivery_note","operation":"read","permissions":["commerce.read"],"branch":"other","row":{"company_id":"c","branch_id":"b","department_id":"d","version":3}},
            {"target":"purchase_receipt","purpose":"packing_list","operation":"read","permissions":["commerce.purchase"],"branch":"other","row":{"company_id":"c","branch_id":"b","department_id":null,"version":7}},
            {"target":"purchase_receipt","purpose":"damage_photo","operation":"write","permissions":["inventory.prepare"],"branch":"other","row":{"company_id":"c","branch_id":null,"department_id":"d","version":9}},
            {"target":"purchase_receipt","purpose":"delivery_note","operation":"bind","permissions":["commerce.purchase"],"branch":null,"row":{"company_id":"c","branch_id":"b","department_id":"d","version":1}},
            {"target":"purchase_receipt","purpose":"packing_list","operation":"read","permissions":["inventory.prepare"],"branch":"b","row":{"company_id":"c","branch_id":"b","department_id":"d","version":1}},
            {"target":"purchase_receipt","purpose":"damage_photo","operation":"write","permissions":["commerce.read"],"branch":"b","row":{"company_id":"c","branch_id":"b","department_id":"d","version":1}},
            {"target":"purchase_receipt","purpose":"delivery_note","operation":"read","permissions":["commerce.read","commerce.purchase"],"branch":null,"row":null},
            {"target":"purchase_receipt","purpose":"delivery_note","operation":"write","permissions":[],"branch":null,"row":null},
            {"target":"purchase_receipt","purpose":"damage_photo","operation":"read","permissions":["commerce.read"],"branch":null,"row":{"company_id":"c","branch_id":null,"department_id":null,"version":9007199254740991_i64}}
        ]);
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let application = root.join("modules/files/server/src/application/attachments/policy.ts");
        let script = r#"if(Bun.version!=='1.4.3')throw Error('PINNED_BUN_REQUIRED');const {createAttachmentPolicy}=await import(process.argv[1]);const cases=JSON.parse(process.argv[2]);const out=[];for(const c of cases){const api=createAttachmentPolicy({clock:{now:()=>1},error:(status,code,message)=>Object.assign(new Error(message),{status,code})});const db={readCurrentAssignment:async()=>({permissions:JSON.stringify(c.permissions),modules_json:'[]',role_permissions:'[]'}),authorizePortalCollaborationAttachmentTarget:async()=>null,authorizeSensitiveAttachmentTarget:async()=>null,authorizeFinanceOperationsAttachmentTarget:async()=>null,authorizeRemainingOperationalAttachmentTarget:async()=>null,readPurchaseReceipt:async()=>c.row};const actor={userId:'u',companyId:'c',assignmentId:'a',role:'custom_test',permissions:c.permissions,modules:[],branchId:c.branch,departmentId:null};try{const policy=api.attachmentPolicy(c.target,c.purpose,'action');out.push({scope:await api.authorizeAttachmentTarget(db,actor,policy,'receipt',c.operation)})}catch(e){out.push({error:{status:e.status,code:e.code,message:e.message}})}}process.stdout.write(JSON.stringify(out));"#;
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
        // Normalize both JSON numbers as IEEE-754 values; comparing JSON's
        // integer representation would obscure JavaScript Number rounding.
        for item in &mut expected {
            if let Some(scope) = item.get_mut("scope") {
                let number = scope["version"].as_f64().unwrap();
                scope["version"] = json!(number);
            }
        }
        let actual: Vec<Value> = cases.as_array().unwrap().iter().map(|case| {
            let value = &case["row"];
            let row = (!value.is_null()).then(|| PurchaseReceiptFacts {
                company_id: value["company_id"].as_str().unwrap().into(),
                branch_id: value["branch_id"].as_str().map(str::to_owned),
                department_id: value["department_id"].as_str().map(str::to_owned),
                version: value["version"].as_i64().unwrap(),
            });
            let operation = Operation::from_wire(case["operation"].as_str().unwrap()).unwrap();
            let actor = PurchaseReceiptActor {
                user_id: "u".into(),
                company_id: "c".into(),
                permissions: case["permissions"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|permission| permission.as_str().unwrap().to_owned())
                    .collect(),
            };
            match purchase_receipt_scope(&actor, operation, row.as_ref()) {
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
