//! Pure Files policy for the POS product-image attachment target.
//!
//! Rust port of the `product` / `product_image` fallback branch in the
//! TypeScript dispatcher `application/attachments/policy.ts`: the
//! branch applies only when the actor does **not** hold the commerce
//! permission for the operation and **does** hold the POS permission
//! (`pos.read` to read, `pos.configure` otherwise). Outside that
//! permission-negative condition the branch does not deny — the
//! caller falls through to the generic product branch / descriptor,
//! exactly as in TypeScript. When it applies, the owner row is read
//! through the application port (see
//! `crate::application::pos_product_image_policy`), whose registered
//! statement binds the assignment/permission witness; a missing row
//! is the branch's only denial. This layer is transport- and
//! persistence-independent and contains no owner SQL.
//!
//! The actor permission list is the caller's *current* effective
//! intersection (TypeScript `hasPermission`), supplied by composition
//! from the retained assignment. It is never a request claim. Failure
//! codes and messages are exact; the `FailureKind` mapping is
//! 404 -> NotFound.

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

/// The single target/purpose pair this fallback branch routes. Any
/// other pair is not handled here and the caller falls through
/// (TypeScript never enters the branch).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PosProductImageTargetKind {
    ProductImage,
}

impl PosProductImageTargetKind {
    /// Registered Files target type spelling.
    pub fn target_type(self) -> &'static str {
        "product"
    }

    /// Registered Files purpose spelling.
    pub fn purpose_key(self) -> &'static str {
        "product_image"
    }
}

/// Pure target routing for the POS fallback branch.
pub fn target_kind(target_type: &str, purpose_key: &str) -> Option<PosProductImageTargetKind> {
    match (target_type, purpose_key) {
        ("product", "product_image") => Some(PosProductImageTargetKind::ProductImage),
        _ => None,
    }
}

/// Current selected-work actor facts the branch needs. `branch_id` /
/// `department_id` are the selected work scope (carried into the
/// owner read exactly as TypeScript binds them; the scope itself
/// never echoes them); `permissions` is the current effective list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PosProductImageActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub assignment_id: String,
    pub role: String,
    pub permissions: Vec<String>,
}

impl PosProductImageActor {
    /// Current effective permission check (TypeScript `hasPermission`).
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }
}

/// The POS permission the branch requires and binds into the owner
/// read (TypeScript `permission` selection).
pub fn pos_product_image_required_permission(read: bool) -> &'static str {
    if read { "pos.read" } else { "pos.configure" }
}

/// The commerce permission whose **absence** routes here: an actor
/// holding it is served by the generic product branch instead
/// (TypeScript permission-negative condition).
pub fn pos_product_image_commerce_permission(read: bool) -> &'static str {
    if read {
        "commerce.read"
    } else {
        "commerce.purchase"
    }
}

/// The dispatcher branch condition, exactly as in TypeScript: the
/// actor lacks the commerce permission for this operation and holds
/// the POS permission for it. When false the caller falls through —
/// this family never denies for permission.
pub fn pos_product_image_applies(actor: &PosProductImageActor, operation: Operation) -> bool {
    let read = operation.is_read();
    !actor.has_permission(pos_product_image_commerce_permission(read))
        && actor.has_permission(pos_product_image_required_permission(read))
}

/// Owner target row projected to the facts the branch reads
/// (TypeScript `readPosProduct` result). The owner port returns
/// `None` when the product/catalog/assignment/register witness does
/// not hold in the actor's scope; a returned row is data, not a grant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PosProductImageFacts {
    pub company_id: String,
    pub version: i64,
}

/// Files target scope returned on allow (TypeScript
/// `AttachmentTargetScope`). `branch_id` / `department_id` are always
/// `None`: the TypeScript branch returns both null unconditionally,
/// whatever the actor selector or row carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PosProductImageScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub editable: bool,
}

/// POS fallback decision once the branch applies: a missing owner row
/// is the branch's only denial (`404`), and the scope carries the
/// row's exact Company/version with `editable` on every non-read
/// operation. Permission is not rechecked here — the dispatcher gate
/// (`pos_product_image_applies`) and the owner statement's bound
/// permission witness already held before the row was read.
pub fn pos_product_image_scope(
    operation: Operation,
    row: Option<&PosProductImageFacts>,
) -> Result<PosProductImageScope, BusinessError> {
    let Some(row) = row else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "Product image is unavailable in this POS scope.",
        ));
    };
    Ok(PosProductImageScope {
        company_id: row.company_id.clone(),
        branch_id: None,
        department_id: None,
        version: row.version,
        editable: !operation.is_read(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn actor(permissions: &[&str]) -> PosProductImageActor {
        PosProductImageActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: None,
            assignment_id: "assignment-1".into(),
            role: "cashier".into(),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
        }
    }

    fn facts(version: i64) -> PosProductImageFacts {
        PosProductImageFacts {
            company_id: "company".into(),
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
    fn only_product_image_routes_here() {
        assert_eq!(
            target_kind("product", "product_image"),
            Some(PosProductImageTargetKind::ProductImage)
        );
        assert_eq!(
            PosProductImageTargetKind::ProductImage.target_type(),
            "product"
        );
        assert_eq!(
            PosProductImageTargetKind::ProductImage.purpose_key(),
            "product_image"
        );
        assert_eq!(target_kind("product", "specification"), None);
        assert_eq!(target_kind("pos_product", "product_image"), None);
        assert_eq!(target_kind("quality_hold", "product_image"), None);
    }

    #[test]
    fn permissions_select_by_operation() {
        assert_eq!(pos_product_image_required_permission(true), "pos.read");
        assert_eq!(
            pos_product_image_required_permission(false),
            "pos.configure"
        );
        assert_eq!(pos_product_image_commerce_permission(true), "commerce.read");
        assert_eq!(
            pos_product_image_commerce_permission(false),
            "commerce.purchase"
        );
    }

    #[test]
    fn branch_applies_only_without_commerce_and_with_pos_permission() {
        // Read: POS-only actor applies; commerce holder falls through
        // to the generic product branch even with POS granted too.
        assert!(pos_product_image_applies(
            &actor(&["pos.read"]),
            Operation::Read
        ));
        assert!(!pos_product_image_applies(
            &actor(&["pos.read", "commerce.read"]),
            Operation::Read
        ));
        assert!(!pos_product_image_applies(
            &actor(&["commerce.read"]),
            Operation::Read
        ));
        assert!(!pos_product_image_applies(&actor(&[]), Operation::Read));
        // Inventory permission does not substitute for either side.
        assert!(!pos_product_image_applies(
            &actor(&["inventory.read"]),
            Operation::Read
        ));
        assert!(pos_product_image_applies(
            &actor(&["pos.read", "inventory.read"]),
            Operation::Read
        ));
        // Write follows the write pair, never the read pair.
        assert!(pos_product_image_applies(
            &actor(&["pos.configure"]),
            Operation::Bind
        ));
        assert!(!pos_product_image_applies(
            &actor(&["pos.read"]),
            Operation::Bind
        ));
        assert!(!pos_product_image_applies(
            &actor(&["pos.configure", "commerce.purchase"]),
            Operation::Bind
        ));
        // The read commerce grant does not block the write branch:
        // only the write pair's commerce permission gates it.
        assert!(pos_product_image_applies(
            &actor(&["pos.configure", "commerce.read"]),
            Operation::Bind
        ));
        assert!(pos_product_image_applies(
            &actor(&["pos.configure", "commerce.read"]),
            Operation::Write
        ));
    }

    #[test]
    fn read_allow_carries_exact_row_scope_without_selector_echo() {
        let scope = pos_product_image_scope(Operation::Read, Some(&facts(3))).unwrap();
        assert_eq!(scope.company_id, "company");
        assert_eq!(scope.branch_id, None);
        assert_eq!(scope.department_id, None);
        assert_eq!(scope.version, 3);
        assert!(!scope.editable);
    }

    #[test]
    fn write_allow_is_editable() {
        let scope = pos_product_image_scope(Operation::Bind, Some(&facts(7))).unwrap();
        assert_eq!(scope.version, 7);
        assert!(scope.editable);
        let published = pos_product_image_scope(Operation::Publish, Some(&facts(7))).unwrap();
        assert!(published.editable);
    }

    #[test]
    fn missing_row_is_the_only_denial_and_is_not_found() {
        let error = pos_product_image_scope(Operation::Read, None).unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");
        assert_eq!(
            error.message,
            "Product image is unavailable in this POS scope."
        );
    }

    #[test]
    fn version_is_carried_exactly() {
        // Every landed internal scope carries the exact bigint; the
        // JavaScript `Number(row.version)` rounding above 2^53-1 is
        // deliberately not reproduced (see the oracle test).
        let scope = pos_product_image_scope(Operation::Read, Some(&facts(i64::MAX))).unwrap();
        assert_eq!(scope.version, i64::MAX);
    }

    #[test]
    fn pos_branch_matches_typescript_dispatcher() {
        // Oracle over the full TS dispatcher (not just the inner
        // branch): the POS row and the generic product row carry
        // different versions, so the returned scope version proves
        // which branch served — including every fall-through. Versions
        // stay within the JS safe-integer range: the Rust scope
        // carries the exact bigint, so >2^53-1 Number-rounding cases
        // are covered by `version_is_carried_exactly` instead.
        let cases = json!([
            {"operation":"read","permissions":["pos.read"],"posRow":{"company_id":"c","version":3},"productRow":{"company_id":"c","branch_id":null,"department_id":null,"version":5}},
            {"operation":"read","permissions":["pos.read","commerce.read"],"posRow":{"company_id":"c","version":3},"productRow":{"company_id":"c","branch_id":null,"department_id":null,"version":5}},
            {"operation":"read","permissions":[],"posRow":{"company_id":"c","version":3},"productRow":{"company_id":"c","branch_id":null,"department_id":null,"version":5}},
            {"operation":"read","permissions":["pos.read"],"posRow":null,"productRow":{"company_id":"c","branch_id":null,"department_id":null,"version":5}},
            {"operation":"bind","permissions":["pos.configure"],"posRow":{"company_id":"c","version":7},"productRow":{"company_id":"c","branch_id":null,"department_id":null,"version":9}},
            {"operation":"bind","permissions":["pos.configure","commerce.purchase"],"posRow":{"company_id":"c","version":7},"productRow":{"company_id":"c","branch_id":null,"department_id":null,"version":9}},
            {"operation":"bind","permissions":["pos.read"],"posRow":{"company_id":"c","version":7},"productRow":{"company_id":"c","branch_id":null,"department_id":null,"version":9}},
            {"operation":"read","permissions":["pos.read","inventory.read"],"posRow":{"company_id":"c","version":3},"productRow":{"company_id":"c","branch_id":null,"department_id":null,"version":5}},
            {"operation":"read","permissions":["pos.read"],"posRow":{"company_id":"c","version":9007199254740991_i64},"productRow":{"company_id":"c","branch_id":null,"department_id":null,"version":5}}
        ]);
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let application = root.join("modules/files/server/src/application/attachments/policy.ts");
        let script = r#"if(Bun.version!=='1.4.3')throw Error('PINNED_BUN_REQUIRED');const {createAttachmentPolicy}=await import(process.argv[1]);const cases=JSON.parse(process.argv[2]);const out=[];for(const c of cases){const api=createAttachmentPolicy({clock:{now:()=>1},error:(status,code,message)=>Object.assign(new Error(message),{status,code})});const db={readCurrentAssignment:async()=>({permissions:JSON.stringify(c.permissions),modules_json:'[]',role_permissions:'[]'}),authorizePortalCollaborationAttachmentTarget:async()=>null,authorizeSensitiveAttachmentTarget:async()=>null,authorizeFinanceOperationsAttachmentTarget:async()=>null,authorizeRemainingOperationalAttachmentTarget:async()=>null,readPosProduct:async()=>c.posRow,readProduct:async()=>c.productRow};const actor={userId:'u',companyId:'c',assignmentId:'a',role:'cashier',permissions:c.permissions,modules:[],branchId:'branch',departmentId:null};try{const policy=api.attachmentPolicy('product','product_image','record');out.push({scope:await api.authorizeAttachmentTarget(db,actor,policy,'product-1',c.operation)})}catch(e){out.push({error:{status:e.status,code:e.code,message:e.message}})}}process.stdout.write(JSON.stringify(out));"#;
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
            let operation = Operation::from_wire(case["operation"].as_str().unwrap()).unwrap();
            let actor = PosProductImageActor {
                user_id: "u".into(),
                company_id: "c".into(),
                branch_id: Some("branch".into()),
                department_id: None,
                assignment_id: "a".into(),
                role: "cashier".into(),
                permissions: case["permissions"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|permission| permission.as_str().unwrap().to_owned())
                    .collect(),
            };
            // Mirror the TS dispatcher fall-through to the generic
            // product branch for every case this family does not serve.
            let served = pos_product_image_applies(&actor, operation);
            let result = if served {
                let value = &case["posRow"];
                let row = (!value.is_null()).then(|| PosProductImageFacts {
                    company_id: value["company_id"].as_str().unwrap().into(),
                    version: value["version"].as_i64().unwrap(),
                });
                pos_product_image_scope(operation, row.as_ref()).map(|scope| {
                    json!({"companyId":scope.company_id,"branchId":scope.branch_id,"departmentId":scope.department_id,"version":scope.version as f64,"editable":scope.editable})
                })
            } else {
                // Generic product branch (policy.ts): commerce/inventory
                // read or purchase/prepare write pair, row-present 403.
                let value = &case["productRow"];
                let allowed = if operation.is_read() {
                    actor.has_permission("commerce.read") || actor.has_permission("inventory.read")
                } else {
                    actor.has_permission("commerce.purchase")
                        || actor.has_permission("inventory.prepare")
                };
                if value.is_null() || !allowed {
                    Err(BusinessError::new(
                        if value.is_null() {
                            FailureKind::NotFound
                        } else {
                            FailureKind::Forbidden
                        },
                        "ATTACHMENT_TARGET_NOT_FOUND",
                        "Product not found or unavailable.",
                    ))
                } else {
                    Ok(json!({"companyId":value["company_id"].as_str().unwrap(),"branchId":value["branch_id"].as_str(),"departmentId":value["department_id"].as_str(),"version":value["version"].as_i64().unwrap() as f64,"editable":!operation.is_read()}))
                }
            };
            match result {
                Ok(scope) => json!({"scope": scope}),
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
