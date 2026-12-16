//! Pure Files policy for the Asset attachment descriptor fallback.
//!
//! Rust port of the generic descriptor fallback in the TypeScript
//! dispatcher (`descriptorScope` in
//! `application/attachments/policy.ts`), restricted to the `asset`
//! target type — the descriptor-kind entry
//! `{readPermission: "records.read", writePermission: "records.write"}`.
//! Asset has no dedicated dispatcher branch: it reaches the fallback
//! after every owner branch declines. Unlike the Quality branch, the
//! fallback checks the permission **before** reading the owner row,
//! and its Branch/Department checks fire only when both the actor
//! selector and the row value are present (TypeScript truthiness).
//! `editable` is every non-read operation.
//!
//! This normalized owned/i64 shape follows the landed
//! `quality_hold_policy` precedent. The legacy borrowed/f64
//! `asset_descriptor_read_scope` in `domain::attachment_read` is
//! retained unchanged for its existing consumer
//! (`adapters::asset_descriptor_binding`, a read-only projection);
//! the two shapes intentionally differ where the retained
//! descriptor fallback differs from that projection (permission
//! selection, both-present scope checks, write `editable`).
//!
//! This layer is transport- and persistence-independent: the caller
//! fetches owner facts through the application port (see
//! `crate::application::asset_descriptor_policy`), then applies
//! `asset_descriptor_scope`. No owner SQL lives here. Asset
//! source/purchase hooks stay composition's responsibility.
use crate::domain::quality_hold_policy::Operation;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// The single descriptor target type this family routes here. Any
/// other target type falls through to the next dispatcher branch.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AssetTargetKind {
    Asset,
}

impl AssetTargetKind {
    /// Registered Files target type spelling.
    pub fn target_type(self) -> &'static str {
        "asset"
    }
}

/// Pure target routing for the Asset descriptor fallback.
pub fn target_kind(target_type: &str) -> Option<AssetTargetKind> {
    match target_type {
        "asset" => Some(AssetTargetKind::Asset),
        _ => None,
    }
}

/// Current selected-work actor facts the fallback needs. Empty
/// branch/department strings are no selector (TypeScript
/// truthiness); `permissions` is the current effective list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub permissions: Vec<String>,
}

impl AssetActor {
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
/// (TypeScript `readDescriptor` result for `asset`). The owner port
/// returns `None` when the asset is not found in the actor's Company.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetDescriptorFacts {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
}

/// Files target scope returned on allow (TypeScript
/// `AttachmentTargetScope`) with the exact bigint version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetDescriptorScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub editable: bool,
}

/// The fallback permission for the Asset descriptor kind: reads are
/// `records.read`, every other operation is `records.write`.
pub fn asset_descriptor_required_permission(read: bool) -> &'static str {
    if read {
        "records.read"
    } else {
        "records.write"
    }
}

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

/// Asset descriptor fallback decision, in TypeScript `descriptorScope`
/// order: permission first (a missing permission is `403` even when
/// the row is also missing), then the missing row (`404`), then the
/// both-present Branch and Department selector checks. `editable` is
/// every non-read operation.
pub fn asset_descriptor_scope(
    actor: &AssetActor,
    operation: Operation,
    row: Option<&AssetDescriptorFacts>,
) -> Result<AssetDescriptorScope, BusinessError> {
    if !actor.has_permission(&asset_descriptor_required_permission(operation.is_read())) {
        return Err(err(
            FailureKind::Forbidden,
            "ATTACHMENT_FORBIDDEN",
            "Your current assignment cannot access files for this record.",
        ));
    }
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
    Ok(AssetDescriptorScope {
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

    fn actor(branch: Option<&str>, department: Option<&str>, permissions: &[&str]) -> AssetActor {
        AssetActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            branch_id: branch.map(str::to_owned),
            department_id: department.map(str::to_owned),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
        }
    }

    fn facts(branch: Option<&str>, department: Option<&str>, version: i64) -> AssetDescriptorFacts {
        AssetDescriptorFacts {
            company_id: "company".into(),
            branch_id: branch.map(str::to_owned),
            department_id: department.map(str::to_owned),
            version,
        }
    }

    #[test]
    fn only_asset_routes_here() {
        assert_eq!(target_kind("asset"), Some(AssetTargetKind::Asset));
        assert_eq!(AssetTargetKind::Asset.target_type(), "asset");
        // Sibling descriptor kinds stay in the generic family for
        // their own slices; they must fall through, never widen here.
        assert_eq!(target_kind("maintenance_work"), None);
        assert_eq!(target_kind("quality_hold"), None);
        assert_eq!(target_kind("project"), None);
    }

    #[test]
    fn required_permission_is_records_read_or_write() {
        assert_eq!(asset_descriptor_required_permission(true), "records.read");
        assert_eq!(asset_descriptor_required_permission(false), "records.write");
    }

    #[test]
    fn permission_is_checked_before_the_row() {
        // Descriptor fallback order: no permission + no row is the
        // permission refusal, not the 404.
        let error =
            asset_descriptor_scope(&actor(None, None, &[]), Operation::Read, None).unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "ATTACHMENT_FORBIDDEN");
        assert_eq!(
            error.message,
            "Your current assignment cannot access files for this record."
        );
        // With permission, the missing row is the 404.
        let error =
            asset_descriptor_scope(&actor(None, None, &["records.read"]), Operation::Read, None)
                .unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");
        assert_eq!(
            error.message,
            "The file owner was not found in this Company."
        );
    }

    #[test]
    fn read_allow_carries_exact_row_scope_and_write_is_editable() {
        let scope = asset_descriptor_scope(
            &actor(None, None, &["records.read"]),
            Operation::Read,
            Some(&facts(Some("branch"), Some("dept"), 3)),
        )
        .unwrap();
        assert_eq!(scope.company_id, "company");
        assert_eq!(scope.branch_id, Some("branch".into()));
        assert_eq!(scope.department_id, Some("dept".into()));
        assert_eq!(scope.version, 3);
        assert!(!scope.editable);

        let scope = asset_descriptor_scope(
            &actor(None, None, &["records.write"]),
            Operation::Bind,
            Some(&facts(None, None, 9)),
        )
        .unwrap();
        assert!(scope.editable);
        // Write permission does not satisfy a read.
        assert!(
            asset_descriptor_scope(
                &actor(None, None, &["records.write"]),
                Operation::Read,
                Some(&facts(None, None, 1)),
            )
            .is_err()
        );
    }

    #[test]
    fn scope_checks_fire_only_when_both_sides_are_present() {
        let row = facts(Some("branch"), Some("dept"), 1);
        let read = &["records.read"];
        // Matching selectors allow; empty/missing selectors allow.
        assert!(
            asset_descriptor_scope(
                &actor(Some("branch"), Some("dept"), read),
                Operation::Read,
                Some(&row)
            )
            .is_ok()
        );
        assert!(
            asset_descriptor_scope(&actor(None, None, read), Operation::Read, Some(&row)).is_ok()
        );
        assert!(
            asset_descriptor_scope(
                &actor(Some(""), Some(""), read),
                Operation::Read,
                Some(&row)
            )
            .is_ok()
        );
        // A branchless row allows any actor selector (both-present rule).
        assert!(
            asset_descriptor_scope(
                &actor(Some("branch"), Some("dept"), read),
                Operation::Read,
                Some(&facts(None, None, 1)),
            )
            .is_ok()
        );
        // Mismatched present selector denies with the scope code.
        let error = asset_descriptor_scope(
            &actor(Some("other"), None, read),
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
        let error = asset_descriptor_scope(
            &actor(None, Some("other"), read),
            Operation::Read,
            Some(&row),
        )
        .unwrap_err();
        assert_eq!(
            error.message,
            "The file owner is outside your Department scope."
        );
    }

    #[test]
    fn version_is_carried_exactly() {
        let scope = asset_descriptor_scope(
            &actor(None, None, &["records.read"]),
            Operation::Read,
            Some(&facts(None, None, i64::MAX)),
        )
        .unwrap();
        assert_eq!(scope.version, i64::MAX);
    }

    #[test]
    fn asset_branch_matches_typescript_descriptor_scope() {
        // This oracle stubs assignment, target and purchase hooks. It proves
        // the inner descriptor fallback branch only, not installed-policy
        // authorization. Versions stay within the JS safe-integer range:
        // the Rust scope carries the exact bigint, so the >2^53-1
        // Number-rounding cases are covered by `version_is_carried_exactly`.
        let cases = json!([
            {"purpose":"nameplate_photo","operation":"read","permissions":["records.read"],"branch":null,"department":null,"row":{"company_id":"c","branch_id":"b","department_id":"d","version":3}},
            {"purpose":"manual","operation":"write","permissions":["records.write"],"branch":"b","department":"d","row":{"company_id":"c","branch_id":"b","department_id":"d","version":7}},
            {"purpose":"condition_photo","operation":"bind","permissions":["records.write"],"branch":"","department":"","row":{"company_id":"c","branch_id":null,"department_id":null,"version":9}},
            {"purpose":"warranty","operation":"read","permissions":["records.read"],"branch":"b","department":"d","row":{"company_id":"c","branch_id":null,"department_id":null,"version":1}},
            {"purpose":"manual","operation":"read","permissions":[],"branch":null,"department":null,"row":{"company_id":"c","branch_id":"b","department_id":"d","version":1}},
            {"purpose":"manual","operation":"read","permissions":[],"branch":null,"department":null,"row":null},
            {"purpose":"manual","operation":"read","permissions":["records.read"],"branch":null,"department":null,"row":null},
            {"purpose":"acquisition_document","operation":"read","permissions":["records.read"],"branch":"x","department":null,"row":{"company_id":"c","branch_id":"b","department_id":"d","version":9007199254740991_i64}}
        ]);
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let application = root.join("modules/files/server/src/application/attachments/policy.ts");
        let script = r#"if(Bun.version!=='1.4.3')throw Error('PINNED_BUN_REQUIRED');const {createAttachmentPolicy}=await import(process.argv[1]);const cases=JSON.parse(process.argv[2]);const out=[];for(const c of cases){const api=createAttachmentPolicy({clock:{now:()=>1},error:(status,code,message)=>Object.assign(new Error(message),{status,code})});const db={readCurrentAssignment:async()=>({permissions:JSON.stringify(c.permissions),modules_json:'[]',role_permissions:'[]'}),authorizePortalCollaborationAttachmentTarget:async()=>null,authorizeSensitiveAttachmentTarget:async()=>null,authorizeFinanceOperationsAttachmentTarget:async()=>null,authorizeRemainingOperationalAttachmentTarget:async()=>null,readDescriptor:async()=>c.row};const actor={userId:'u',companyId:'c',assignmentId:'a',role:'custom_test',permissions:c.permissions,modules:[],branchId:c.branch,departmentId:c.department};try{const policy=api.attachmentPolicy('asset',c.purpose,'record');out.push({scope:await api.authorizeAttachmentTarget(db,actor,policy,'asset-1',c.operation)})}catch(e){out.push({error:{status:e.status,code:e.code,message:e.message}})}}process.stdout.write(JSON.stringify(out));"#;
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
            let row = (!value.is_null()).then(|| AssetDescriptorFacts {
                company_id: value["company_id"].as_str().unwrap().into(),
                branch_id: value["branch_id"].as_str().map(str::to_owned),
                department_id: value["department_id"].as_str().map(str::to_owned),
                version: value["version"].as_i64().unwrap(),
            });
            let operation = Operation::from_wire(case["operation"].as_str().unwrap()).unwrap();
            let actor = AssetActor {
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
            match asset_descriptor_scope(&actor, operation, row.as_ref()) {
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
