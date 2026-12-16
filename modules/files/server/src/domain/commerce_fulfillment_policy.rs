//! Pure Files policy for the commerce-fulfillment attachment target.
//!
//! Rust port of the `commerce_fulfillment` branch in the TypeScript
//! dispatcher `application/attachments/policy.ts`: the owner row is
//! read first through the application port (see
//! `crate::application::commerce_fulfillment_policy`), then the
//! permission is selected — `commerce.read` for reads, and for every
//! other operation the row's own `kind` decides: `purchase`
//! fulfillments require `commerce.purchase`, every other kind
//! requires `commerce.sales`. There is no Branch/Department selector
//! check on this branch; the scope echoes the row's branch exactly.
//! No owner SQL lives in this module.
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
pub enum CommerceFulfillmentTargetKind {
    CommerceFulfillment,
}

impl CommerceFulfillmentTargetKind {
    /// Registered Files target type spelling.
    pub fn target_type(self) -> &'static str {
        "commerce_fulfillment"
    }
}

/// Pure target routing for the fulfillment branch. Purpose-independent:
/// the registered `return_condition` purpose is the only entry today,
/// and the branch would intercept any future purpose the same way.
pub fn target_kind(target_type: &str) -> Option<CommerceFulfillmentTargetKind> {
    match target_type {
        "commerce_fulfillment" => Some(CommerceFulfillmentTargetKind::CommerceFulfillment),
        _ => None,
    }
}

/// Current selected-work actor facts the branch needs. The branch
/// binds only `(target_id, company_id)` and checks only permissions,
/// so no Branch/Department selector is carried; `permissions` is the
/// current effective list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommerceFulfillmentActor {
    pub user_id: String,
    pub company_id: String,
    pub permissions: Vec<String>,
}

impl CommerceFulfillmentActor {
    /// Current effective permission check (TypeScript `hasPermission`).
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }
}

/// The permission the branch requires (TypeScript selection): reads
/// always require `commerce.read`; writes require
/// `commerce.purchase` when the row's kind is `purchase` and
/// `commerce.sales` for every other kind (including unknown kinds).
pub fn commerce_fulfillment_required_permission(read: bool, kind: &str) -> &'static str {
    if read {
        "commerce.read"
    } else if kind == "purchase" {
        "commerce.purchase"
    } else {
        "commerce.sales"
    }
}

/// Owner target row projected to the facts the branch reads
/// (TypeScript `readFulfillment` result: the fulfillment's Company,
/// its order's Branch and kind, and the fulfillment version). The
/// owner port returns `None` when the fulfillment is not found in
/// the actor's Company. The TypeScript read always projects
/// `department_id: null`, so it is not carried here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommerceFulfillmentFacts {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub kind: String,
    pub version: i64,
}

/// Files target scope returned on allow (TypeScript
/// `AttachmentTargetScope`). `branch_id` echoes the row's Branch
/// exactly (no actor-selector comparison happens on this branch);
/// `department_id` is always `None`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommerceFulfillmentScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub editable: bool,
}

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

/// Fulfillment decision, in TypeScript order: the row is read first
/// (by the authorize fn); a missing row is `404` even when the
/// permission is also absent; a present row without the
/// kind-selected permission is `403` under the same
/// `ATTACHMENT_TARGET_NOT_FOUND` code and message.
pub fn commerce_fulfillment_scope(
    actor: &CommerceFulfillmentActor,
    operation: Operation,
    row: Option<&CommerceFulfillmentFacts>,
) -> Result<CommerceFulfillmentScope, BusinessError> {
    let Some(row) = row else {
        return Err(err(
            FailureKind::NotFound,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "Fulfillment not found or unavailable.",
        ));
    };
    if !actor.has_permission(&commerce_fulfillment_required_permission(
        operation.is_read(),
        &row.kind,
    )) {
        return Err(err(
            FailureKind::Forbidden,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "Fulfillment not found or unavailable.",
        ));
    }
    Ok(CommerceFulfillmentScope {
        company_id: row.company_id.clone(),
        branch_id: row.branch_id.clone(),
        department_id: None,
        version: row.version,
        editable: !operation.is_read(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn actor(permissions: &[&str]) -> CommerceFulfillmentActor {
        CommerceFulfillmentActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
        }
    }

    fn facts(kind: &str, branch: Option<&str>, version: i64) -> CommerceFulfillmentFacts {
        CommerceFulfillmentFacts {
            company_id: "company".into(),
            branch_id: branch.map(str::to_owned),
            kind: kind.into(),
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
    fn only_commerce_fulfillment_routes_here() {
        assert_eq!(
            target_kind("commerce_fulfillment"),
            Some(CommerceFulfillmentTargetKind::CommerceFulfillment)
        );
        assert_eq!(
            CommerceFulfillmentTargetKind::CommerceFulfillment.target_type(),
            "commerce_fulfillment"
        );
        assert_eq!(target_kind("purchase_receipt"), None);
        assert_eq!(target_kind("commerce_order"), None);
        assert_eq!(target_kind("product"), None);
    }

    #[test]
    fn required_permission_selects_by_operation_and_row_kind() {
        // Reads never consult kind.
        assert_eq!(
            commerce_fulfillment_required_permission(true, "purchase"),
            "commerce.read"
        );
        assert_eq!(
            commerce_fulfillment_required_permission(true, "sales"),
            "commerce.read"
        );
        // Writes: purchase kind demands the purchase grant, every
        // other kind (sales, return, unknown) demands sales.
        assert_eq!(
            commerce_fulfillment_required_permission(false, "purchase"),
            "commerce.purchase"
        );
        assert_eq!(
            commerce_fulfillment_required_permission(false, "sales"),
            "commerce.sales"
        );
        assert_eq!(
            commerce_fulfillment_required_permission(false, "return"),
            "commerce.sales"
        );
        assert_eq!(
            commerce_fulfillment_required_permission(false, ""),
            "commerce.sales"
        );
    }

    #[test]
    fn read_allows_any_kind_with_commerce_read_and_echoes_branch() {
        for kind in ["purchase", "sales"] {
            let scope = commerce_fulfillment_scope(
                &actor(&["commerce.read"]),
                Operation::Read,
                Some(&facts(kind, Some("branch-1"), 4)),
            )
            .unwrap();
            assert_eq!(scope.company_id, "company");
            assert_eq!(scope.branch_id, Some("branch-1".into()));
            assert_eq!(scope.department_id, None);
            assert_eq!(scope.version, 4);
            assert!(!scope.editable);
        }
        // A branchless row echoes None; no selector is consulted.
        let scope = commerce_fulfillment_scope(
            &actor(&["commerce.read"]),
            Operation::Read,
            Some(&facts("sales", None, 4)),
        )
        .unwrap();
        assert_eq!(scope.branch_id, None);
    }

    #[test]
    fn write_permission_follows_row_kind() {
        let purchase = facts("purchase", Some("branch-1"), 6);
        let sales = facts("sales", Some("branch-1"), 6);
        // Purchase fulfillment: only commerce.purchase writes.
        assert!(
            commerce_fulfillment_scope(
                &actor(&["commerce.purchase"]),
                Operation::Bind,
                Some(&purchase),
            )
            .is_ok()
        );
        assert!(
            commerce_fulfillment_scope(
                &actor(&["commerce.sales"]),
                Operation::Bind,
                Some(&purchase),
            )
            .is_err()
        );
        // Sales fulfillment: only commerce.sales writes.
        assert!(
            commerce_fulfillment_scope(&actor(&["commerce.sales"]), Operation::Bind, Some(&sales),)
                .is_ok()
        );
        assert!(
            commerce_fulfillment_scope(
                &actor(&["commerce.purchase"]),
                Operation::Bind,
                Some(&sales),
            )
            .is_err()
        );
        // The read grant never writes, whatever the kind.
        assert!(
            commerce_fulfillment_scope(&actor(&["commerce.read"]), Operation::Bind, Some(&sales),)
                .is_err()
        );
        // Write scopes are editable.
        let scope = commerce_fulfillment_scope(
            &actor(&["commerce.sales"]),
            Operation::Publish,
            Some(&sales),
        )
        .unwrap();
        assert!(scope.editable);
    }

    #[test]
    fn missing_row_is_not_found_even_without_permission() {
        let error = commerce_fulfillment_scope(&actor(&[]), Operation::Read, None).unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");
        assert_eq!(error.message, "Fulfillment not found or unavailable.");
        let error = commerce_fulfillment_scope(&actor(&["commerce.read"]), Operation::Read, None)
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
    }

    #[test]
    fn present_row_without_permission_is_forbidden_same_code() {
        let error = commerce_fulfillment_scope(
            &actor(&[]),
            Operation::Read,
            Some(&facts("sales", None, 1)),
        )
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");
        assert_eq!(error.message, "Fulfillment not found or unavailable.");
    }

    #[test]
    fn version_is_carried_exactly() {
        // Every landed internal scope carries the exact bigint; the
        // JavaScript `Number(row.version)` rounding above 2^53-1 is
        // deliberately not reproduced (see the oracle test).
        let scope = commerce_fulfillment_scope(
            &actor(&["commerce.read"]),
            Operation::Read,
            Some(&facts("sales", None, i64::MAX)),
        )
        .unwrap();
        assert_eq!(scope.version, i64::MAX);
    }

    #[test]
    fn fulfillment_branch_matches_typescript_dispatcher() {
        // Oracle over the full TS dispatcher: rows carry the
        // kind-dependent write cases (purchase row needs
        // commerce.purchase, sales/other rows need commerce.sales),
        // read-permission indifference to kind, missing-row 404
        // precedence, and branch echo. Versions stay within the JS
        // safe-integer range: the Rust scope carries the exact
        // bigint, so >2^53-1 Number-rounding cases are covered by
        // `version_is_carried_exactly` instead.
        let cases = json!([
            {"operation":"read","permissions":["commerce.read"],"row":{"company_id":"c","branch_id":"b1","department_id":null,"kind":"purchase","version":4}},
            {"operation":"read","permissions":["commerce.read"],"row":{"company_id":"c","branch_id":null,"department_id":null,"kind":"sales","version":4}},
            {"operation":"read","permissions":[],"row":{"company_id":"c","branch_id":"b1","department_id":null,"kind":"sales","version":4}},
            {"operation":"read","permissions":["commerce.read"],"row":null},
            {"operation":"bind","permissions":["commerce.purchase"],"row":{"company_id":"c","branch_id":"b1","department_id":null,"kind":"purchase","version":6}},
            {"operation":"bind","permissions":["commerce.sales"],"row":{"company_id":"c","branch_id":"b1","department_id":null,"kind":"purchase","version":6}},
            {"operation":"bind","permissions":["commerce.sales"],"row":{"company_id":"c","branch_id":"b1","department_id":null,"kind":"sales","version":6}},
            {"operation":"bind","permissions":["commerce.purchase"],"row":{"company_id":"c","branch_id":"b1","department_id":null,"kind":"sales","version":6}},
            {"operation":"bind","permissions":["commerce.sales"],"row":{"company_id":"c","branch_id":"b2","department_id":null,"kind":"return","version":8}},
            {"operation":"bind","permissions":["commerce.read"],"row":{"company_id":"c","branch_id":"b1","department_id":null,"kind":"sales","version":6}},
            {"operation":"publish","permissions":["commerce.purchase"],"row":{"company_id":"c","branch_id":"b1","department_id":null,"kind":"purchase","version":9007199254740991_i64}}
        ]);
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let application = root.join("modules/files/server/src/application/attachments/policy.ts");
        let script = r#"if(Bun.version!=='1.4.3')throw Error('PINNED_BUN_REQUIRED');const {createAttachmentPolicy}=await import(process.argv[1]);const cases=JSON.parse(process.argv[2]);const out=[];for(const c of cases){const api=createAttachmentPolicy({clock:{now:()=>1},error:(status,code,message)=>Object.assign(new Error(message),{status,code})});const db={readCurrentAssignment:async()=>({permissions:JSON.stringify(c.permissions),modules_json:'[]',role_permissions:'[]'}),authorizePortalCollaborationAttachmentTarget:async()=>null,authorizeSensitiveAttachmentTarget:async()=>null,authorizeFinanceOperationsAttachmentTarget:async()=>null,authorizeRemainingOperationalAttachmentTarget:async()=>null,readFulfillment:async()=>c.row};const actor={userId:'u',companyId:'c',assignmentId:'a',role:'custom_test',permissions:c.permissions,modules:[],branchId:'branch',departmentId:'dept'};try{const policy=api.attachmentPolicy('commerce_fulfillment','return_condition','action');out.push({scope:await api.authorizeAttachmentTarget(db,actor,policy,'fulfillment-1',c.operation)})}catch(e){out.push({error:{status:e.status,code:e.code,message:e.message}})}}process.stdout.write(JSON.stringify(out));"#;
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
            let row = (!value.is_null()).then(|| CommerceFulfillmentFacts {
                company_id: value["company_id"].as_str().unwrap().into(),
                branch_id: value["branch_id"].as_str().map(str::to_owned),
                kind: value["kind"].as_str().unwrap().into(),
                version: value["version"].as_i64().unwrap(),
            });
            let operation = Operation::from_wire(case["operation"].as_str().unwrap()).unwrap();
            let actor = CommerceFulfillmentActor {
                user_id: "u".into(),
                company_id: "c".into(),
                permissions: case["permissions"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|permission| permission.as_str().unwrap().to_owned())
                    .collect(),
            };
            match commerce_fulfillment_scope(&actor, operation, row.as_ref()) {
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
