//! Pure Files policy for commerce-order-delivery attachment targets.
//!
//! Rust port of the `commerce_order_delivery` branch in the
//! TypeScript dispatcher `application/attachments/policy.ts` (sit
//! between the POS product-image branch and the `purchase_receipt`
//! branch): the warehouse permission/module gate runs **before** the
//! owner row is read (`commerce.read` to read; `inventory.prepare`
//! plus `inventory` module access otherwise), then a missing row is
//! `404`, then the exact Branch/Department selector checks (a
//! branchless row does **not** allow a Branch selector, unlike the
//! generic descriptor fallback). The branch is purpose-blind — the
//! registered purpose is `proof_of_delivery` (action) — and
//! permission does not vary by purpose beyond the read/write split.
//! This layer is transport- and persistence-independent: the caller
//! fetches the owner facts through the application port (see
//! `crate::application::commerce_order_delivery_policy`), then
//! applies [`commerce_order_delivery_scope`]. No owner SQL lives
//! here.
//!
//! The actor permission/module lists are the caller's *current*
//! effective intersection (TypeScript `hasPermission` /
//! `hasModuleAccess`), supplied by composition from the retained
//! assignment. They are never request claims. Failure codes and
//! messages are exact; the `FailureKind` mapping is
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

/// The single commerce-order-delivery target type the TypeScript
/// branch routes here. Any other target type is not handled here and
/// the caller falls through to the next branch (the preceding POS
/// product-image branch and the following `purchase_receipt` branch
/// are target-disjoint neighbours).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommerceOrderDeliveryTargetKind {
    CommerceOrderDelivery,
}

impl CommerceOrderDeliveryTargetKind {
    /// Registered Files target type spelling.
    pub fn target_type(self) -> &'static str {
        match self {
            Self::CommerceOrderDelivery => "commerce_order_delivery",
        }
    }
}

/// Pure target routing for the delivery branch.
pub fn target_kind(target_type: &str) -> Option<CommerceOrderDeliveryTargetKind> {
    match target_type {
        "commerce_order_delivery" => Some(CommerceOrderDeliveryTargetKind::CommerceOrderDelivery),
        _ => None,
    }
}

/// Current selected-work actor facts the delivery branch needs.
/// `branch_id` / `department_id` are the selected work scope (`None`
/// or empty means no selector, matching TypeScript truthiness);
/// `permissions` and `modules` are the current effective lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommerceOrderDeliveryActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub permissions: Vec<String>,
    pub modules: Vec<String>,
}

impl CommerceOrderDeliveryActor {
    /// Current effective permission check (TypeScript `hasPermission`).
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    /// Current module-access check (TypeScript `hasModuleAccess`).
    pub fn has_module(&self, module: &str) -> bool {
        self.modules.iter().any(|value| value == module)
    }

    /// Whether the actor carries an active Branch selector (TypeScript
    /// truthiness: an empty string is no selector).
    pub fn has_branch_selector(&self) -> bool {
        self.branch_id
            .as_deref()
            .is_some_and(|value| !value.is_empty())
    }

    /// Whether the actor carries an active Department selector.
    pub fn has_department_selector(&self) -> bool {
        self.department_id
            .as_deref()
            .is_some_and(|value| !value.is_empty())
    }
}

/// Owner target row projected to the facts the branch reads
/// (TypeScript `readSalesDelivery` result). The owner port returns
/// `None` when the sales delivery is not found in the actor's
/// Company.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommerceOrderDeliveryFacts {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
}

/// Files target scope returned on allow (TypeScript
/// `AttachmentTargetScope`) with the exact bigint version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommerceOrderDeliveryScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub editable: bool,
}

/// The permission the branch requires (TypeScript permission
/// selection): reads need `commerce.read`; every other operation
/// needs `inventory.prepare` (and module access, see
/// [`commerce_order_delivery_allowed`]).
pub fn commerce_order_delivery_required_permission(read: bool) -> &'static str {
    if read {
        "commerce.read"
    } else {
        "inventory.prepare"
    }
}

/// The branch gate (TypeScript `allowed`): reads need `commerce.read`
/// (no module requirement); writes need both `inventory.prepare`
/// and access to the `inventory` module.
pub fn commerce_order_delivery_allowed(
    actor: &CommerceOrderDeliveryActor,
    operation: Operation,
) -> bool {
    if operation.is_read() {
        actor.has_permission("commerce.read")
    } else {
        actor.has_permission("inventory.prepare") && actor.has_module("inventory")
    }
}

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

/// Permission/module pre-check, run before the owner read exactly
/// where the TypeScript branch checks it (the application port calls
/// this first; [`commerce_order_delivery_scope`] re-checks so the
/// pure decision keeps the same precedence standalone).
pub fn commerce_order_delivery_precheck(
    actor: &CommerceOrderDeliveryActor,
    operation: Operation,
) -> Result<(), BusinessError> {
    if !commerce_order_delivery_allowed(actor, operation) {
        return Err(err(
            FailureKind::Forbidden,
            "ATTACHMENT_FORBIDDEN",
            "Use your current warehouse assignment to prepare delivery evidence.",
        ));
    }
    Ok(())
}

/// Delivery branch decision, in TypeScript order: the
/// permission/module gate first (a denied actor gets `403` even when
/// the row is also missing), then the missing row (`404`), then the
/// exact Branch and Department selector checks. `editable` is every
/// non-read operation.
pub fn commerce_order_delivery_scope(
    actor: &CommerceOrderDeliveryActor,
    operation: Operation,
    row: Option<&CommerceOrderDeliveryFacts>,
) -> Result<CommerceOrderDeliveryScope, BusinessError> {
    commerce_order_delivery_precheck(actor, operation)?;
    let Some(row) = row else {
        return Err(err(
            FailureKind::NotFound,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "Sales delivery not found in this Company.",
        ));
    };
    if actor.has_branch_selector() && actor.branch_id.as_deref() != row.branch_id.as_deref() {
        return Err(err(
            FailureKind::Forbidden,
            "ATTACHMENT_SCOPE_FORBIDDEN",
            "The delivery is outside your Branch scope.",
        ));
    }
    if actor.has_department_selector()
        && actor.department_id.as_deref() != row.department_id.as_deref()
    {
        return Err(err(
            FailureKind::Forbidden,
            "ATTACHMENT_SCOPE_FORBIDDEN",
            "The delivery is outside your Department scope.",
        ));
    }
    Ok(CommerceOrderDeliveryScope {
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
        modules: &[&str],
    ) -> CommerceOrderDeliveryActor {
        CommerceOrderDeliveryActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            branch_id: branch.map(str::to_owned),
            department_id: department.map(str::to_owned),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
            modules: modules.iter().map(|value| value.to_string()).collect(),
        }
    }

    fn facts(
        branch: Option<&str>,
        department: Option<&str>,
        version: i64,
    ) -> CommerceOrderDeliveryFacts {
        CommerceOrderDeliveryFacts {
            company_id: "company".into(),
            branch_id: branch.map(str::to_owned),
            department_id: department.map(str::to_owned),
            version,
        }
    }

    fn reader() -> CommerceOrderDeliveryActor {
        actor(None, None, &["commerce.read"], &[])
    }

    fn writer() -> CommerceOrderDeliveryActor {
        actor(None, None, &["inventory.prepare"], &["inventory"])
    }

    #[test]
    fn only_commerce_order_delivery_routes_here() {
        assert_eq!(
            target_kind("commerce_order_delivery"),
            Some(CommerceOrderDeliveryTargetKind::CommerceOrderDelivery)
        );
        assert_eq!(
            CommerceOrderDeliveryTargetKind::CommerceOrderDelivery.target_type(),
            "commerce_order_delivery"
        );
        // Target-disjoint neighbours stay with their own branches:
        // the preceding POS product-image branch (`product`) and the
        // following `purchase_receipt` branch must fall through.
        assert_eq!(target_kind("product"), None);
        assert_eq!(target_kind("purchase_receipt"), None);
        assert_eq!(target_kind("commerce_order"), None);
        assert_eq!(target_kind("commerce_fulfillment"), None);
    }

    #[test]
    fn required_permission_selects_by_operation() {
        assert_eq!(
            commerce_order_delivery_required_permission(true),
            "commerce.read"
        );
        assert_eq!(
            commerce_order_delivery_required_permission(false),
            "inventory.prepare"
        );
    }

    #[test]
    fn gate_requires_exact_permission_and_module_matrix() {
        let row = facts(Some("branch"), Some("dept"), 1);
        // Reads need commerce.read; no module requirement.
        assert!(commerce_order_delivery_allowed(&reader(), Operation::Read));
        assert!(!commerce_order_delivery_allowed(
            &actor(None, None, &["inventory.prepare"], &["inventory"]),
            Operation::Read
        ));
        assert!(!commerce_order_delivery_allowed(
            &actor(None, None, &["pos.read"], &[]),
            Operation::Read
        ));
        // Writes need inventory.prepare AND the inventory module.
        assert!(commerce_order_delivery_allowed(&writer(), Operation::Bind));
        assert!(!commerce_order_delivery_allowed(
            &actor(None, None, &["inventory.prepare"], &[]),
            Operation::Bind
        ));
        assert!(!commerce_order_delivery_allowed(
            &actor(None, None, &["commerce.read"], &["inventory"]),
            Operation::Bind
        ));
        // The POS configure grant does not satisfy the warehouse gate
        // even with the inventory module (POS branch is product-only).
        assert!(!commerce_order_delivery_allowed(
            &actor(None, None, &["pos.configure"], &["inventory"]),
            Operation::Bind
        ));
        assert!(commerce_order_delivery_scope(&writer(), Operation::Bind, Some(&row)).is_ok());
    }

    #[test]
    fn gate_is_checked_before_the_row() {
        // No permission + no row is the warehouse refusal, not the
        // 404: TypeScript checks the gate before reading the row.
        let denied = actor(None, None, &[], &[]);
        let error = commerce_order_delivery_scope(&denied, Operation::Read, None).unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "ATTACHMENT_FORBIDDEN");
        assert_eq!(
            error.message,
            "Use your current warehouse assignment to prepare delivery evidence."
        );
        assert!(commerce_order_delivery_precheck(&denied, Operation::Read).is_err());
        // Write gate failures carry the same message.
        let error = commerce_order_delivery_scope(
            &actor(None, None, &["inventory.prepare"], &[]),
            Operation::Write,
            Some(&facts(None, None, 1)),
        )
        .unwrap_err();
        assert_eq!(error.code, "ATTACHMENT_FORBIDDEN");
        assert_eq!(
            error.message,
            "Use your current warehouse assignment to prepare delivery evidence."
        );
        // With the gate satisfied, the missing row is the 404.
        let error = commerce_order_delivery_scope(&reader(), Operation::Read, None).unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");
        assert_eq!(error.message, "Sales delivery not found in this Company.");
    }

    #[test]
    fn read_allow_carries_exact_row_scope() {
        let scope = commerce_order_delivery_scope(
            &reader(),
            Operation::Read,
            Some(&facts(Some("branch"), Some("dept"), 3)),
        )
        .unwrap();
        assert_eq!(scope.company_id, "company");
        assert_eq!(scope.branch_id, Some("branch".into()));
        assert_eq!(scope.department_id, Some("dept".into()));
        assert_eq!(scope.version, 3);
        assert!(!scope.editable);
        // Every non-read operation is editable.
        let scope = commerce_order_delivery_scope(
            &writer(),
            Operation::RevokeHistory,
            Some(&facts(None, None, 9)),
        )
        .unwrap();
        assert!(scope.editable);
    }

    #[test]
    fn selector_scope_is_exact() {
        let row = facts(Some("branch"), Some("dept"), 1);
        // Matching or absent/empty selectors allow.
        assert!(
            commerce_order_delivery_scope(
                &actor(Some("branch"), Some("dept"), &["commerce.read"], &[]),
                Operation::Read,
                Some(&row),
            )
            .is_ok()
        );
        assert!(commerce_order_delivery_scope(&reader(), Operation::Read, Some(&row)).is_ok());
        assert!(
            commerce_order_delivery_scope(
                &actor(Some(""), Some(""), &["commerce.read"], &[]),
                Operation::Read,
                Some(&row),
            )
            .is_ok()
        );
        // A different selector denies with the scope code.
        let error = commerce_order_delivery_scope(
            &actor(Some("other"), None, &["commerce.read"], &[]),
            Operation::Read,
            Some(&row),
        )
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "ATTACHMENT_SCOPE_FORBIDDEN");
        assert_eq!(error.message, "The delivery is outside your Branch scope.");
        let error = commerce_order_delivery_scope(
            &actor(None, Some("other"), &["commerce.read"], &[]),
            Operation::Read,
            Some(&row),
        )
        .unwrap_err();
        assert_eq!(error.code, "ATTACHMENT_SCOPE_FORBIDDEN");
        assert_eq!(
            error.message,
            "The delivery is outside your Department scope."
        );
        // Exact check: a selector against a null row value also denies
        // (unlike the generic fallback's both-present rule).
        assert!(
            commerce_order_delivery_scope(
                &actor(Some("branch"), None, &["commerce.read"], &[]),
                Operation::Read,
                Some(&facts(None, None, 1)),
            )
            .is_err()
        );
        assert!(
            commerce_order_delivery_scope(
                &actor(None, Some("dept"), &["commerce.read"], &[]),
                Operation::Read,
                Some(&facts(Some("branch"), None, 1)),
            )
            .is_err()
        );
    }

    #[test]
    fn version_is_carried_exactly() {
        // The Rust scope carries the exact bigint; JavaScript
        // `Number(row.version)` rounding above 2^53-1 is deliberately
        // not reproduced (see the oracle test).
        let scope = commerce_order_delivery_scope(
            &reader(),
            Operation::Read,
            Some(&facts(None, None, i64::MAX)),
        )
        .unwrap();
        assert_eq!(scope.version, i64::MAX);
    }

    #[test]
    fn delivery_branch_matches_typescript_branch() {
        // This oracle stubs assignment and the earlier internal-policy
        // hooks (all decline), proving the inner delivery branch only,
        // not installed-policy authorization. Versions stay within the
        // JS safe-integer range: the Rust scope carries the exact
        // bigint, so the >2^53-1 Number-rounding cases of the retired
        // shape are covered by `version_is_carried_exactly` instead.
        // The POS-only write case proves the preceding product/POS
        // branch never intercepts this target: the warehouse gate
        // applies verbatim.
        let cases = json!([
            {"purpose":"proof_of_delivery","operation":"read","permissions":["commerce.read"],"modules":[],"branch":null,"department":null,"row":{"company_id":"c","branch_id":"b","department_id":"d","version":3}},
            {"purpose":"proof_of_delivery","operation":"bind","permissions":["inventory.prepare"],"modules":["inventory"],"branch":"b","department":"d","row":{"company_id":"c","branch_id":"b","department_id":"d","version":7}},
            {"purpose":"proof_of_delivery","operation":"write","permissions":["inventory.prepare"],"modules":[],"branch":null,"department":null,"row":{"company_id":"c","branch_id":"b","department_id":"d","version":1}},
            {"purpose":"proof_of_delivery","operation":"write","permissions":[],"modules":["inventory"],"branch":null,"department":null,"row":{"company_id":"c","branch_id":"b","department_id":"d","version":1}},
            {"purpose":"proof_of_delivery","operation":"write","permissions":["commerce.read"],"modules":["inventory"],"branch":null,"department":null,"row":{"company_id":"c","branch_id":"b","department_id":"d","version":1}},
            {"purpose":"proof_of_delivery","operation":"write","permissions":["pos.configure"],"modules":["inventory"],"branch":null,"department":null,"row":{"company_id":"c","branch_id":"b","department_id":"d","version":1}},
            {"purpose":"proof_of_delivery","operation":"read","permissions":[],"modules":[],"branch":null,"department":null,"row":null},
            {"purpose":"proof_of_delivery","operation":"read","permissions":["commerce.read"],"modules":[],"branch":null,"department":null,"row":null},
            {"purpose":"proof_of_delivery","operation":"read","permissions":["commerce.read"],"modules":[],"branch":"b","department":null,"row":{"company_id":"c","branch_id":null,"department_id":null,"version":1}},
            {"purpose":"proof_of_delivery","operation":"read","permissions":["commerce.read"],"modules":[],"branch":null,"department":"x","row":{"company_id":"c","branch_id":"b","department_id":"d","version":1}},
            {"purpose":"proof_of_delivery","operation":"read","permissions":["commerce.read"],"modules":[],"branch":"","department":"","row":{"company_id":"c","branch_id":"b","department_id":"d","version":2}},
            {"purpose":"proof_of_delivery","operation":"revoke-history","permissions":["inventory.prepare"],"modules":["inventory"],"branch":null,"department":null,"row":{"company_id":"c","branch_id":"b","department_id":null,"version":9007199254740991_i64}}
        ]);
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let application = root.join("modules/files/server/src/application/attachments/policy.ts");
        let script = r#"if(Bun.version!=='1.4.3')throw Error('PINNED_BUN_REQUIRED');const {createAttachmentPolicy}=await import(process.argv[1]);const cases=JSON.parse(process.argv[2]);const out=[];for(const c of cases){const api=createAttachmentPolicy({clock:{now:()=>1},error:(status,code,message)=>Object.assign(new Error(message),{status,code})});const db={readCurrentAssignment:async()=>({permissions:JSON.stringify(c.permissions),modules_json:'[]',role_permissions:JSON.stringify(c.modules.map(m=>'module.'+m))}),authorizePortalCollaborationAttachmentTarget:async()=>null,authorizeSensitiveAttachmentTarget:async()=>null,authorizeFinanceOperationsAttachmentTarget:async()=>null,authorizeRemainingOperationalAttachmentTarget:async()=>null,readSalesDelivery:async()=>c.row};const actor={userId:'u',companyId:'c',assignmentId:'a',role:'custom_test',permissions:c.permissions,modules:c.modules,branchId:c.branch,departmentId:c.department};try{const policy=api.attachmentPolicy('commerce_order_delivery',c.purpose,'action');out.push({scope:await api.authorizeAttachmentTarget(db,actor,policy,'delivery-1',c.operation)})}catch(e){out.push({error:{status:e.status,code:e.code,message:e.message}})}}process.stdout.write(JSON.stringify(out));"#;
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
            let row = (!value.is_null()).then(|| CommerceOrderDeliveryFacts {
                company_id: value["company_id"].as_str().unwrap().into(),
                branch_id: value["branch_id"].as_str().map(str::to_owned),
                department_id: value["department_id"].as_str().map(str::to_owned),
                version: value["version"].as_i64().unwrap(),
            });
            let operation = Operation::from_wire(case["operation"].as_str().unwrap()).unwrap();
            let actor = CommerceOrderDeliveryActor {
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
                modules: case["modules"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|module| module.as_str().unwrap().to_owned())
                    .collect(),
            };
            match commerce_order_delivery_scope(&actor, operation, row.as_ref()) {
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
