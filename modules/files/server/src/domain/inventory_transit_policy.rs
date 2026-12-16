//! Pure Files policy for inventory-transit attachment targets.
//!
//! Rust port of the inventory-transit branch in the TypeScript
//! dispatcher `application/attachments/policy.ts` (`inventory_transit`):
//! the owner row is read first, the responsible Branch is the
//! purpose-dependent warehouse Branch (`source_branch_id` for
//! `dispatch_evidence`, otherwise `target_branch_id` — registered
//! purposes are `dispatch_evidence` (action) and
//! `receipt_evidence` / `loss_evidence` (event)), then the
//! purpose-independent permission (`inventory.read` for reads,
//! otherwise `inventory.prepare`), then the Branch scope check
//! against the selected responsible Branch. This layer is transport-
//! and persistence-independent: the caller fetches the owner facts
//! through the application port (see
//! `crate::application::inventory_transit_policy`), then applies
//! `inventory_transit_scope`. No owner SQL lives in this module.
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

/// The single inventory-transit target type the TypeScript branch
/// routes here. Any other target type is not handled here and the
/// caller falls through to the next branch (TypeScript returns `null`
/// from the internal policies and never enters this branch).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InventoryTransitTargetKind {
    InventoryTransit,
}

impl InventoryTransitTargetKind {
    /// Registered Files target type spelling.
    pub fn target_type(self) -> &'static str {
        match self {
            Self::InventoryTransit => "inventory_transit",
        }
    }
}

/// Pure target routing for the transit branch.
pub fn target_kind(target_type: &str) -> Option<InventoryTransitTargetKind> {
    match target_type {
        "inventory_transit" => Some(InventoryTransitTargetKind::InventoryTransit),
        _ => None,
    }
}

/// Current selected-work actor facts the transit branch needs.
/// `branch_id` is the selected work scope (`None` or empty means no
/// selector, matching TypeScript truthiness); `permissions` is the
/// current effective list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InventoryTransitActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub permissions: Vec<String>,
}

impl InventoryTransitActor {
    /// Current effective permission check (TypeScript `hasPermission`).
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    /// Whether the actor carries an active Branch selector (TypeScript
    /// truthiness: an empty string is no selector).
    pub fn has_branch_selector(&self) -> bool {
        self.branch_id
            .as_deref()
            .is_some_and(|value| !value.is_empty())
    }
}

/// Owner target row projected to the facts the branch reads (TypeScript
/// `readTransit` result). Both warehouse Branch ids are non-null
/// (`inventory_transit.source_branch_id` / `target_branch_id` are
/// `TEXT NOT NULL`), so they are carried as exact strings. The owner
/// port returns `None` when the transit is not found in the actor's
/// Company.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InventoryTransitFacts {
    pub company_id: String,
    pub source_branch_id: String,
    pub target_branch_id: String,
    pub version: i64,
}

/// Files target scope returned on allow (TypeScript
/// `AttachmentTargetScope`). `branch_id` is the purpose-selected
/// responsible Branch; `department_id` is always `None`: the
/// TypeScript branch returns `departmentId: null` unconditionally.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InventoryTransitScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub editable: bool,
}

/// The permission the branch requires (TypeScript permission
/// selection). Unlike the Quality branch it does not vary by purpose.
pub fn inventory_transit_required_permission(read: bool) -> &'static str {
    if read {
        "inventory.read"
    } else {
        "inventory.prepare"
    }
}

/// The responsible warehouse Branch for a purpose (TypeScript branch
/// selection): `dispatch_evidence` is the source Branch; every other
/// purpose (`receipt_evidence`, `loss_evidence`) uses the target
/// Branch.
pub fn inventory_transit_responsible_branch<'a>(
    purpose_key: &str,
    row: &'a InventoryTransitFacts,
) -> &'a str {
    if purpose_key == "dispatch_evidence" {
        &row.source_branch_id
    } else {
        &row.target_branch_id
    }
}

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

/// Transit branch decision, in TypeScript order: a missing row is
/// `404` even when the permission is also absent; a present row
/// without the required permission is `403` under the same
/// `ATTACHMENT_TARGET_NOT_FOUND` code; the Branch selector check
/// against the purpose-selected responsible Branch runs last.
/// `editable` is every non-read operation.
pub fn inventory_transit_scope(
    actor: &InventoryTransitActor,
    purpose_key: &str,
    operation: Operation,
    row: Option<&InventoryTransitFacts>,
) -> Result<InventoryTransitScope, BusinessError> {
    let Some(row) = row else {
        return Err(err(
            FailureKind::NotFound,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "Transit record not found or unavailable.",
        ));
    };
    if !actor.has_permission(&inventory_transit_required_permission(operation.is_read())) {
        return Err(err(
            FailureKind::Forbidden,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "Transit record not found or unavailable.",
        ));
    }
    let branch = inventory_transit_responsible_branch(purpose_key, row);
    if actor.has_branch_selector() && actor.branch_id.as_deref() != Some(branch) {
        return Err(err(
            FailureKind::Forbidden,
            "ATTACHMENT_SCOPE_FORBIDDEN",
            "Use the responsible warehouse Branch for this transit evidence.",
        ));
    }
    Ok(InventoryTransitScope {
        company_id: row.company_id.clone(),
        branch_id: Some(branch.to_owned()),
        department_id: None,
        version: row.version,
        editable: !operation.is_read(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn actor(branch: Option<&str>, permissions: &[&str]) -> InventoryTransitActor {
        InventoryTransitActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            branch_id: branch.map(str::to_owned),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
        }
    }

    fn facts(source: &str, target: &str, version: i64) -> InventoryTransitFacts {
        InventoryTransitFacts {
            company_id: "company".into(),
            source_branch_id: source.into(),
            target_branch_id: target.into(),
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
    fn only_inventory_transit_routes_here() {
        assert_eq!(
            target_kind("inventory_transit"),
            Some(InventoryTransitTargetKind::InventoryTransit)
        );
        assert_eq!(
            InventoryTransitTargetKind::InventoryTransit.target_type(),
            "inventory_transit"
        );
        // The transfer family and the Quality family are different
        // branches and must fall through, never widen here.
        assert_eq!(target_kind("inventory_transfer"), None);
        assert_eq!(target_kind("stock_transfer"), None);
        assert_eq!(target_kind("quality_hold"), None);
    }

    #[test]
    fn required_permission_selects_by_operation_only() {
        assert_eq!(
            inventory_transit_required_permission(true),
            "inventory.read"
        );
        assert_eq!(
            inventory_transit_required_permission(false),
            "inventory.prepare"
        );
    }

    #[test]
    fn responsible_branch_selects_by_purpose() {
        let row = facts("source", "target", 1);
        assert_eq!(
            inventory_transit_responsible_branch("dispatch_evidence", &row),
            "source"
        );
        assert_eq!(
            inventory_transit_responsible_branch("receipt_evidence", &row),
            "target"
        );
        assert_eq!(
            inventory_transit_responsible_branch("loss_evidence", &row),
            "target"
        );
        // TypeScript selects the target for every non-dispatch
        // purpose spelling, so the helper does too.
        assert_eq!(
            inventory_transit_responsible_branch("anything_else", &row),
            "target"
        );
    }

    #[test]
    fn dispatch_read_allow_carries_source_branch_scope() {
        let scope = inventory_transit_scope(
            &actor(None, &["inventory.read"]),
            "dispatch_evidence",
            Operation::Read,
            Some(&facts("source", "target", 3)),
        )
        .unwrap();
        assert_eq!(scope.company_id, "company");
        assert_eq!(scope.branch_id, Some("source".into()));
        assert_eq!(scope.department_id, None);
        assert_eq!(scope.version, 3);
        assert!(!scope.editable);
    }

    #[test]
    fn receipt_and_loss_writes_carry_target_branch_scope() {
        let row = facts("source", "target", 7);
        for purpose in ["receipt_evidence", "loss_evidence"] {
            let scope = inventory_transit_scope(
                &actor(Some("target"), &["inventory.prepare"]),
                purpose,
                Operation::Write,
                Some(&row),
            )
            .unwrap();
            assert_eq!(scope.branch_id, Some("target".into()));
            assert!(scope.editable);
        }
    }

    #[test]
    fn missing_row_is_not_found_even_without_permission() {
        let error = inventory_transit_scope(
            &actor(None, &[]),
            "dispatch_evidence",
            Operation::Read,
            None,
        )
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");
        assert_eq!(error.message, "Transit record not found or unavailable.");
    }

    #[test]
    fn present_row_without_required_permission_is_forbidden_same_code() {
        let error = inventory_transit_scope(
            &actor(None, &["inventory.prepare"]),
            "dispatch_evidence",
            Operation::Read,
            Some(&facts("source", "target", 1)),
        )
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");
        assert_eq!(error.message, "Transit record not found or unavailable.");
        // Writes require inventory.prepare specifically; the read
        // grant does not satisfy them, nor vice versa above.
        assert!(
            inventory_transit_scope(
                &actor(None, &["inventory.read"]),
                "receipt_evidence",
                Operation::Bind,
                Some(&facts("source", "target", 1)),
            )
            .is_err()
        );
    }

    #[test]
    fn branch_selector_must_match_responsible_branch_not_either_branch() {
        let row = facts("source", "target", 1);
        // Dispatch: source selector allows, target selector denies
        // even though it is the transit's other warehouse Branch.
        assert!(
            inventory_transit_scope(
                &actor(Some("source"), &["inventory.prepare"]),
                "dispatch_evidence",
                Operation::Write,
                Some(&row),
            )
            .is_ok()
        );
        let error = inventory_transit_scope(
            &actor(Some("target"), &["inventory.prepare"]),
            "dispatch_evidence",
            Operation::Write,
            Some(&row),
        )
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "ATTACHMENT_SCOPE_FORBIDDEN");
        assert_eq!(
            error.message,
            "Use the responsible warehouse Branch for this transit evidence."
        );
        // Receipt/loss: the mirror image.
        assert!(
            inventory_transit_scope(
                &actor(Some("source"), &["inventory.prepare"]),
                "receipt_evidence",
                Operation::Write,
                Some(&row),
            )
            .is_err()
        );
        assert!(
            inventory_transit_scope(
                &actor(Some("target"), &["inventory.prepare"]),
                "loss_evidence",
                Operation::Write,
                Some(&row),
            )
            .is_ok()
        );
    }

    #[test]
    fn branch_selector_scope_matches_typescript_truthiness() {
        let row = facts("source", "target", 1);
        // No selector allows any responsible Branch; empty string is
        // no selector, exactly as in TypeScript.
        assert!(
            inventory_transit_scope(
                &actor(None, &["inventory.read"]),
                "dispatch_evidence",
                Operation::Read,
                Some(&row),
            )
            .is_ok()
        );
        assert!(
            inventory_transit_scope(
                &actor(Some(""), &["inventory.read"]),
                "receipt_evidence",
                Operation::Read,
                Some(&row),
            )
            .is_ok()
        );
    }

    #[test]
    fn version_is_carried_exactly() {
        // Every landed internal scope carries the exact bigint; the
        // JavaScript `Number(row.version)` rounding above 2^53-1 is
        // deliberately not reproduced (see the oracle test).
        let scope = inventory_transit_scope(
            &actor(None, &["inventory.read"]),
            "dispatch_evidence",
            Operation::Read,
            Some(&facts("source", "target", i64::MAX)),
        )
        .unwrap();
        assert_eq!(scope.version, i64::MAX);
    }

    #[test]
    fn transit_branch_matches_typescript_target_scope() {
        // This oracle stubs assignment, target and internal-policy
        // hooks. It proves the inner target-scope branch only, not
        // installed-policy authorization. Versions stay within the JS
        // safe-integer range: the Rust scope carries the exact bigint,
        // so the >2^53-1 Number-rounding cases of the retired f64
        // shape are covered by `version_is_carried_exactly` instead.
        let cases = json!([
            {"target":"inventory_transit","purpose":"dispatch_evidence","operation":"read","permissions":["inventory.read"],"branch":null,"row":{"company_id":"c","source_branch_id":"sb","target_branch_id":"tb","version":3}},
            {"target":"inventory_transit","purpose":"dispatch_evidence","operation":"write","permissions":["inventory.prepare"],"branch":"sb","row":{"company_id":"c","source_branch_id":"sb","target_branch_id":"tb","version":7}},
            {"target":"inventory_transit","purpose":"receipt_evidence","operation":"bind","permissions":["inventory.prepare"],"branch":"tb","row":{"company_id":"c","source_branch_id":"sb","target_branch_id":"tb","version":9}},
            {"target":"inventory_transit","purpose":"loss_evidence","operation":"write","permissions":["inventory.prepare"],"branch":"","row":{"company_id":"c","source_branch_id":"sb","target_branch_id":"tb","version":1}},
            {"target":"inventory_transit","purpose":"receipt_evidence","operation":"read","permissions":["inventory.read"],"branch":"sb","row":{"company_id":"c","source_branch_id":"sb","target_branch_id":"tb","version":1}},
            {"target":"inventory_transit","purpose":"dispatch_evidence","operation":"write","permissions":["inventory.read"],"branch":"sb","row":{"company_id":"c","source_branch_id":"sb","target_branch_id":"tb","version":1}},
            {"target":"inventory_transit","purpose":"dispatch_evidence","operation":"write","permissions":[],"branch":null,"row":null},
            {"target":"inventory_transit","purpose":"loss_evidence","operation":"read","permissions":["inventory.read"],"branch":null,"row":{"company_id":"c","source_branch_id":"sb","target_branch_id":"tb","version":9007199254740991_i64}}
        ]);
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let application = root.join("modules/files/server/src/application/attachments/policy.ts");
        let script = r#"if(Bun.version!=='1.4.3')throw Error('PINNED_BUN_REQUIRED');const {createAttachmentPolicy}=await import(process.argv[1]);const cases=JSON.parse(process.argv[2]);const out=[];for(const c of cases){const api=createAttachmentPolicy({clock:{now:()=>1},error:(status,code,message)=>Object.assign(new Error(message),{status,code})});const db={readCurrentAssignment:async()=>({permissions:JSON.stringify(c.permissions),modules_json:'[]',role_permissions:'[]'}),authorizePortalCollaborationAttachmentTarget:async()=>null,authorizeSensitiveAttachmentTarget:async()=>null,authorizeFinanceOperationsAttachmentTarget:async()=>null,authorizeRemainingOperationalAttachmentTarget:async()=>null,readTransit:async()=>c.row};const actor={userId:'u',companyId:'c',assignmentId:'a',role:'custom_test',permissions:c.permissions,modules:[],branchId:c.branch,departmentId:null};try{const policy=api.attachmentPolicy(c.target,c.purpose,c.purpose==='dispatch_evidence'?'action':'event');out.push({scope:await api.authorizeAttachmentTarget(db,actor,policy,'transit',c.operation)})}catch(e){out.push({error:{status:e.status,code:e.code,message:e.message}})}}process.stdout.write(JSON.stringify(out));"#;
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
            let row = (!value.is_null()).then(|| InventoryTransitFacts {
                company_id: value["company_id"].as_str().unwrap().into(),
                source_branch_id: value["source_branch_id"].as_str().unwrap().into(),
                target_branch_id: value["target_branch_id"].as_str().unwrap().into(),
                version: value["version"].as_i64().unwrap(),
            });
            let operation = Operation::from_wire(case["operation"].as_str().unwrap()).unwrap();
            let actor = InventoryTransitActor {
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
            match inventory_transit_scope(
                &actor,
                case["purpose"].as_str().unwrap(),
                operation,
                row.as_ref(),
            ) {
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
