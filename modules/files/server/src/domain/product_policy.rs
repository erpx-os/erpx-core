//! Pure Files policy for the generic product attachment target.
//!
//! Rust port of the `product` branch in the TypeScript dispatcher
//! `application/attachments/policy.ts`: the owner row is read first,
//! then either/or permission (`commerce.read` or `inventory.read` to
//! read; `commerce.purchase` or `inventory.prepare` otherwise) gates
//! the scope. The branch is purpose-independent and intercepts every
//! `product` target that reaches it — including `product_image` when
//! the POS fallback's permission-negative condition does not hold
//! (see `crate::domain::pos_product_image_policy`, which the caller
//! tries first). No owner SQL lives in this module: the caller
//! fetches the row through the application port (see
//! `crate::application::product_policy`).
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

/// The single target type this branch routes. Any other target type
/// is not handled here and the caller falls through to the next
/// branch (TypeScript returns `null` from the internal policies and
/// never enters this branch).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProductTargetKind {
    Product,
}

impl ProductTargetKind {
    /// Registered Files target type spelling.
    pub fn target_type(self) -> &'static str {
        "product"
    }
}

/// Pure target routing for the product branch. Purpose-independent:
/// every `product` purpose reaches this branch when the POS fallback
/// above it does not apply.
pub fn target_kind(target_type: &str) -> Option<ProductTargetKind> {
    match target_type {
        "product" => Some(ProductTargetKind::Product),
        _ => None,
    }
}

/// Current selected-work actor facts the product branch needs. The
/// branch binds only `(target_id, company_id)` and checks only
/// permissions, so no Branch/Department selector is carried;
/// `permissions` is the current effective list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProductActor {
    pub user_id: String,
    pub company_id: String,
    pub permissions: Vec<String>,
}

impl ProductActor {
    /// Current effective permission check (TypeScript `hasPermission`).
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }
}

/// Either/or permission for the operation (TypeScript `allowed`):
/// reads accept `commerce.read` or `inventory.read`; every other
/// operation accepts `commerce.purchase` or `inventory.prepare`.
/// Either side alone suffices — no module or scope check rides along.
pub fn product_permission_allowed(actor: &ProductActor, operation: Operation) -> bool {
    if operation.is_read() {
        actor.has_permission("commerce.read") || actor.has_permission("inventory.read")
    } else {
        actor.has_permission("commerce.purchase") || actor.has_permission("inventory.prepare")
    }
}

/// Owner target row projected to the facts the branch reads
/// (TypeScript `readProduct` result). The owner port returns `None`
/// when the product is not found in the actor's Company. The
/// TypeScript read always projects `branch_id: null,
/// department_id: null`, so they are not carried here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProductFacts {
    pub company_id: String,
    pub version: i64,
}

/// Files target scope returned on allow (TypeScript
/// `AttachmentTargetScope`). `branch_id` / `department_id` are always
/// `None`: the TypeScript branch returns both null unconditionally —
/// there is no Branch/Department selector check on this branch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProductScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub editable: bool,
}

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

fn not_found() -> BusinessError {
    err(
        FailureKind::NotFound,
        "ATTACHMENT_TARGET_NOT_FOUND",
        "Product not found or unavailable.",
    )
}

/// Product branch decision, in TypeScript order: the row is read
/// first (by the authorize fn), a missing row is `404` even when the
/// permission is also absent, and a present row without either side
/// of the permission pair is `403` under the same
/// `ATTACHMENT_TARGET_NOT_FOUND` code and message.
pub fn product_scope(
    actor: &ProductActor,
    operation: Operation,
    row: Option<&ProductFacts>,
) -> Result<ProductScope, BusinessError> {
    let Some(row) = row else {
        return Err(not_found());
    };
    if !product_permission_allowed(actor, operation) {
        return Err(err(
            FailureKind::Forbidden,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "Product not found or unavailable.",
        ));
    }
    Ok(ProductScope {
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

    fn actor(permissions: &[&str]) -> ProductActor {
        ProductActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
        }
    }

    fn facts(version: i64) -> ProductFacts {
        ProductFacts {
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
    fn only_product_routes_here() {
        assert_eq!(target_kind("product"), Some(ProductTargetKind::Product));
        assert_eq!(ProductTargetKind::Product.target_type(), "product");
        assert_eq!(target_kind("pos_product"), None);
        assert_eq!(target_kind("crm_account"), None);
        assert_eq!(target_kind("quality_hold"), None);
    }

    #[test]
    fn either_side_of_each_pair_allows() {
        let row = facts(5);
        for permissions in [&["commerce.read"][..], &["inventory.read"][..]] {
            let scope = product_scope(&actor(permissions), Operation::Read, Some(&row)).unwrap();
            assert_eq!(scope.version, 5);
            assert!(!scope.editable);
        }
        for permissions in [&["commerce.purchase"][..], &["inventory.prepare"][..]] {
            let scope = product_scope(&actor(permissions), Operation::Bind, Some(&row)).unwrap();
            assert!(scope.editable);
        }
        // Both sides together also allow.
        assert!(
            product_scope(
                &actor(&["commerce.read", "inventory.read"]),
                Operation::Read,
                Some(&row),
            )
            .is_ok()
        );
    }

    #[test]
    fn wrong_side_permissions_do_not_allow() {
        let row = facts(5);
        // Write permissions do not read; read permissions do not write.
        for (permissions, operation) in [
            (&["commerce.purchase"][..], Operation::Read),
            (&["inventory.prepare"][..], Operation::Read),
            (&["commerce.read"][..], Operation::Bind),
            (&["inventory.read"][..], Operation::Bind),
            // POS permissions belong to the fallback branch, never here.
            (&["pos.read"][..], Operation::Read),
            (&["pos.configure"][..], Operation::Bind),
            (&[][..], Operation::Read),
        ] {
            let error = product_scope(&actor(permissions), operation, Some(&row)).unwrap_err();
            assert_eq!(error.kind, FailureKind::Forbidden, "{permissions:?}");
            assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");
            assert_eq!(error.message, "Product not found or unavailable.");
        }
    }

    #[test]
    fn missing_row_is_not_found_even_without_permission() {
        let error = product_scope(&actor(&[]), Operation::Read, None).unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");
        assert_eq!(error.message, "Product not found or unavailable.");
        // A permitted actor sees the same 404 for a missing row.
        let error = product_scope(&actor(&["commerce.read"]), Operation::Read, None).unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
    }

    #[test]
    fn read_allow_carries_exact_row_scope_with_null_selectors() {
        let scope = product_scope(
            &actor(&["inventory.read"]),
            Operation::Read,
            Some(&facts(3)),
        )
        .unwrap();
        assert_eq!(scope.company_id, "company");
        assert_eq!(scope.branch_id, None);
        assert_eq!(scope.department_id, None);
        assert_eq!(scope.version, 3);
        assert!(!scope.editable);
    }

    #[test]
    fn version_is_carried_exactly() {
        // Every landed internal scope carries the exact bigint; the
        // JavaScript `Number(row.version)` rounding above 2^53-1 is
        // deliberately not reproduced (see the oracle test).
        let scope = product_scope(
            &actor(&["commerce.read"]),
            Operation::Read,
            Some(&facts(i64::MAX)),
        )
        .unwrap();
        assert_eq!(scope.version, i64::MAX);
    }

    #[test]
    fn product_branch_matches_typescript_dispatcher() {
        // Oracle over the full TS dispatcher: POS row and product row
        // carry different versions, so the returned scope version
        // proves which branch served each case — POS fallback, this
        // product branch (either permission side), or a deny. The
        // Rust side mirrors the POS gate with the landed POS domain
        // fn, exactly as the POS slice's oracle mirrored this branch.
        // Versions stay within the JS safe-integer range: the Rust
        // scope carries the exact bigint, so >2^53-1 Number-rounding
        // cases are covered by `version_is_carried_exactly` instead.
        let cases = json!([
            {"purpose":"product_image","operation":"read","permissions":["pos.read"],"posRow":{"company_id":"c","version":3},"productRow":{"company_id":"c","branch_id":null,"department_id":null,"version":5}},
            {"purpose":"product_image","operation":"read","permissions":["pos.read","commerce.read"],"posRow":{"company_id":"c","version":3},"productRow":{"company_id":"c","branch_id":null,"department_id":null,"version":5}},
            {"purpose":"product_image","operation":"read","permissions":["commerce.read"],"posRow":{"company_id":"c","version":3},"productRow":{"company_id":"c","branch_id":null,"department_id":null,"version":5}},
            {"purpose":"product_image","operation":"read","permissions":["inventory.read"],"posRow":{"company_id":"c","version":3},"productRow":{"company_id":"c","branch_id":null,"department_id":null,"version":5}},
            {"purpose":"product_image","operation":"read","permissions":[],"posRow":{"company_id":"c","version":3},"productRow":{"company_id":"c","branch_id":null,"department_id":null,"version":5}},
            {"purpose":"product_image","operation":"read","permissions":["commerce.read"],"posRow":null,"productRow":null},
            {"purpose":"product_image","operation":"bind","permissions":["pos.configure","commerce.purchase"],"posRow":{"company_id":"c","version":7},"productRow":{"company_id":"c","branch_id":null,"department_id":null,"version":9}},
            {"purpose":"product_image","operation":"bind","permissions":["inventory.prepare"],"posRow":{"company_id":"c","version":7},"productRow":{"company_id":"c","branch_id":null,"department_id":null,"version":9}},
            {"purpose":"product_image","operation":"bind","permissions":["pos.read"],"posRow":{"company_id":"c","version":7},"productRow":{"company_id":"c","branch_id":null,"department_id":null,"version":9}},
            {"purpose":"specification","operation":"read","permissions":["pos.read"],"posRow":{"company_id":"c","version":3},"productRow":{"company_id":"c","branch_id":null,"department_id":null,"version":5}},
            {"purpose":"product_image","operation":"read","permissions":["commerce.read"],"posRow":null,"productRow":{"company_id":"c","branch_id":null,"department_id":null,"version":5}},
            {"purpose":"product_image","operation":"read","permissions":["commerce.read"],"posRow":{"company_id":"c","version":3},"productRow":{"company_id":"c","branch_id":null,"department_id":null,"version":9007199254740991_i64}}
        ]);
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let application = root.join("modules/files/server/src/application/attachments/policy.ts");
        let script = r#"if(Bun.version!=='1.4.3')throw Error('PINNED_BUN_REQUIRED');const {createAttachmentPolicy}=await import(process.argv[1]);const cases=JSON.parse(process.argv[2]);const out=[];for(const c of cases){const api=createAttachmentPolicy({clock:{now:()=>1},error:(status,code,message)=>Object.assign(new Error(message),{status,code})});const db={readCurrentAssignment:async()=>({permissions:JSON.stringify(c.permissions),modules_json:'[]',role_permissions:'[]'}),authorizePortalCollaborationAttachmentTarget:async()=>null,authorizeSensitiveAttachmentTarget:async()=>null,authorizeFinanceOperationsAttachmentTarget:async()=>null,authorizeRemainingOperationalAttachmentTarget:async()=>null,readPosProduct:async()=>c.posRow,readProduct:async()=>c.productRow};const actor={userId:'u',companyId:'c',assignmentId:'a',role:'cashier',permissions:c.permissions,modules:[],branchId:'branch',departmentId:null};try{const policy=api.attachmentPolicy('product',c.purpose,'record');out.push({scope:await api.authorizeAttachmentTarget(db,actor,policy,'product-1',c.operation)})}catch(e){out.push({error:{status:e.status,code:e.code,message:e.message}})}}process.stdout.write(JSON.stringify(out));"#;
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
            let permissions: Vec<String> = case["permissions"]
                .as_array()
                .unwrap()
                .iter()
                .map(|permission| permission.as_str().unwrap().to_owned())
                .collect();
            // Mirror the TS dispatcher fall-through from the POS
            // fallback branch above this one.
            let pos_actor = crate::domain::pos_product_image_policy::PosProductImageActor {
                user_id: "u".into(),
                company_id: "c".into(),
                branch_id: Some("branch".into()),
                department_id: None,
                assignment_id: "a".into(),
                role: "cashier".into(),
                permissions: permissions.clone(),
            };
            let pos_applies = crate::domain::pos_product_image_policy::target_kind(
                "product",
                case["purpose"].as_str().unwrap(),
            )
            .is_some()
                && crate::domain::pos_product_image_policy::pos_product_image_applies(
                    &pos_actor,
                    crate::domain::pos_product_image_policy::Operation::from_wire(
                        case["operation"].as_str().unwrap(),
                    )
                    .unwrap(),
                );
            let actor = ProductActor {
                user_id: "u".into(),
                company_id: "c".into(),
                permissions,
            };
            let result = if pos_applies {
                let value = &case["posRow"];
                let row = (!value.is_null()).then(|| {
                    crate::domain::pos_product_image_policy::PosProductImageFacts {
                        company_id: value["company_id"].as_str().unwrap().into(),
                        version: value["version"].as_i64().unwrap(),
                    }
                });
                crate::domain::pos_product_image_policy::pos_product_image_scope(
                    crate::domain::pos_product_image_policy::Operation::from_wire(
                        case["operation"].as_str().unwrap(),
                    )
                    .unwrap(),
                    row.as_ref(),
                )
                .map(|scope| {
                    json!({"companyId":scope.company_id,"branchId":scope.branch_id,"departmentId":scope.department_id,"version":scope.version as f64,"editable":scope.editable})
                })
            } else {
                let value = &case["productRow"];
                let row = (!value.is_null()).then(|| ProductFacts {
                    company_id: value["company_id"].as_str().unwrap().into(),
                    version: value["version"].as_i64().unwrap(),
                });
                product_scope(&actor, operation, row.as_ref()).map(|scope| {
                    json!({"companyId":scope.company_id,"branchId":scope.branch_id,"departmentId":scope.department_id,"version":scope.version as f64,"editable":scope.editable})
                })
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
