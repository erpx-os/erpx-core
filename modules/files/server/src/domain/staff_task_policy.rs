//! Pure Files policy for Staff-task attachment targets.
//!
//! Rust port of the Staff-task branch in the TypeScript dispatcher
//! `application/attachments/policy.ts` (`staff_task`): the thick
//! owner helper (`taskOwner` = Operations `getTask` visibility/purchase
//! read plus the pure `canAttachTask` state rule) runs first and
//! throws its own errors; this layer then applies the single
//! remaining decision — writes require `canAttach` — and maps the
//! row to the target scope. There is no permission check in this
//! branch: visibility and purchase are the owner read's predicates.
//! This layer is transport- and persistence-independent: the caller
//! fetches the owner facts through the application port (see
//! `crate::application::staff_task_policy`), then applies
//! `staff_task_scope`. No owner SQL lives in this module.
//!
//! Failure codes and messages are exact; the `FailureKind` mapping is
//! 403 -> Forbidden.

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

/// The single Staff-task target type the TypeScript branch routes
/// here. Any other target type is not handled here and the caller
/// falls through to the next branch (TypeScript returns `null` from
/// the internal policies and never enters this branch).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StaffTaskTargetKind {
    StaffTask,
}

impl StaffTaskTargetKind {
    /// Registered Files target type spelling.
    pub fn target_type(self) -> &'static str {
        match self {
            Self::StaffTask => "staff_task",
        }
    }
}

/// Pure target routing for the Staff-task branch.
pub fn target_kind(target_type: &str) -> Option<StaffTaskTargetKind> {
    match target_type {
        "staff_task" => Some(StaffTaskTargetKind::StaffTask),
        _ => None,
    }
}

/// Current selected-work actor facts the owner read needs. The actor
/// carries no permission list for this branch: authority is the
/// owner read's visibility/purchase witness plus `can_attach`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaffTaskActor {
    pub user_id: String,
    pub company_id: String,
    pub assignment_id: String,
    pub role: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub permissions: Vec<String>,
    pub modules: Vec<String>,
    pub holding_id: String,
    pub session_id: String,
    pub branch_slug: Option<String>,
    pub department_slug: Option<String>,
    pub expires_at: i64,
}

/// Owner result projected to the facts this branch reads (TypeScript
/// `taskOwner` result `{ row, canAttach }`): the task row fields the
/// scope is built from, plus the Operations pure `canAttachTask`
/// verdict for this actor (draft configurators, and in-progress/
/// rework/ready assignees or active delegates). The owner port
/// throws its own errors (task not found / not visible / purchase
/// unavailable) instead of returning a widened row, so a returned
/// value always carries a present row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaffTaskOwnerFacts {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub can_attach: bool,
}

/// Files target scope returned on allow (TypeScript
/// `AttachmentTargetScope`): the row's exact company/version, with
/// branch/department passed through TypeScript truthiness (empty
/// string becomes `null`), editable on every non-read operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaffTaskScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub editable: bool,
}

fn selected(value: Option<&str>) -> Option<String> {
    value.filter(|value| !value.is_empty()).map(str::to_owned)
}

/// Staff-task branch decision, in TypeScript order: writes require
/// `can_attach`; reads always allow once the owner read returned a
/// row. Purpose-independent (`task_evidence` is the only registered
/// purpose and the branch never consults it).
pub fn staff_task_scope(
    operation: Operation,
    owner: &StaffTaskOwnerFacts,
) -> Result<StaffTaskScope, BusinessError> {
    if !operation.is_read() && !owner.can_attach {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ATTACHMENT_FORBIDDEN",
            "This task no longer accepts evidence from your assignment.",
        ));
    }
    Ok(StaffTaskScope {
        company_id: owner.company_id.clone(),
        branch_id: selected(owner.branch_id.as_deref()),
        department_id: selected(owner.department_id.as_deref()),
        version: owner.version,
        editable: !operation.is_read(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn owner(can_attach: bool) -> StaffTaskOwnerFacts {
        StaffTaskOwnerFacts {
            company_id: "company".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
            version: 6,
            can_attach,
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
    fn only_the_staff_task_target_type_routes_here() {
        assert_eq!(
            target_kind("staff_task"),
            Some(StaffTaskTargetKind::StaffTask)
        );
        assert_eq!(StaffTaskTargetKind::StaffTask.target_type(), "staff_task");
        assert_eq!(target_kind("staff_task_attachment"), None);
        assert_eq!(target_kind("project"), None);
    }

    #[test]
    fn read_allows_regardless_of_can_attach_and_carries_exact_scope() {
        let scope = staff_task_scope(Operation::Read, &owner(false)).unwrap();
        assert_eq!(scope.company_id, "company");
        assert_eq!(scope.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(scope.department_id.as_deref(), Some("dept-1"));
        assert_eq!(scope.version, 6);
        assert!(!scope.editable);
    }

    #[test]
    fn write_without_can_attach_is_forbidden() {
        for op in [Operation::Write, Operation::Bind, Operation::Publish] {
            let error = staff_task_scope(op, &owner(false)).unwrap_err();
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(error.code, "ATTACHMENT_FORBIDDEN");
            assert_eq!(
                error.message,
                "This task no longer accepts evidence from your assignment."
            );
        }
    }

    #[test]
    fn write_with_can_attach_allows_and_is_editable() {
        let scope = staff_task_scope(Operation::Write, &owner(true)).unwrap();
        assert!(scope.editable);
        assert_eq!(scope.version, 6);
    }

    #[test]
    fn empty_branch_and_department_become_none() {
        // TypeScript truthiness in the scope return:
        // `row.branch_id ? String(row.branch_id) : null`.
        let mut row = owner(true);
        row.branch_id = Some(String::new());
        row.department_id = Some(String::new());
        let scope = staff_task_scope(Operation::Read, &row).unwrap();
        assert_eq!(scope.branch_id, None);
        assert_eq!(scope.department_id, None);
    }

    #[test]
    fn version_is_carried_exactly() {
        // The Rust scope carries the exact bigint; the JavaScript
        // `Number(row.version)` rounding above 2^53-1 is deliberately
        // not reproduced, exactly as in the Quality branch.
        let mut row = owner(true);
        row.version = i64::MAX;
        let scope = staff_task_scope(Operation::Read, &row).unwrap();
        assert_eq!(scope.version, i64::MAX);
    }

    #[test]
    fn staff_task_branch_matches_typescript_target_scope() {
        // This oracle stubs assignment and the thick `taskOwner`
        // hook. It proves the inner target-scope branch only, not
        // Operations visibility/purchase. Versions stay within the
        // JS safe-integer range; the >2^53-1 Number-rounding cases
        // are covered by `version_is_carried_exactly` instead.
        let cases = json!([
            {"operation":"read","canAttach":false,"row":{"company_id":"c","branch_id":"b1","department_id":"d1","version":3}},
            {"operation":"write","canAttach":false,"row":{"company_id":"c","branch_id":"b1","department_id":null,"version":4}},
            {"operation":"write","canAttach":true,"row":{"company_id":"c","branch_id":"","department_id":null,"version":9007199254740991_i64}},
            {"operation":"publish","canAttach":true,"row":{"company_id":"c","branch_id":null,"department_id":"d2","version":1}},
            {"operation":"revoke-history","canAttach":false,"row":{"company_id":"c","branch_id":null,"department_id":null,"version":2}}
        ]);
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let application = root.join("modules/files/server/src/application/attachments/policy.ts");
        let script = r#"if(Bun.version!=='1.4.3')throw Error('PINNED_BUN_REQUIRED');const {createAttachmentPolicy}=await import(process.argv[1]);const cases=JSON.parse(process.argv[2]);const out=[];for(const c of cases){const api=createAttachmentPolicy({clock:{now:()=>1},error:(status,code,message)=>Object.assign(new Error(message),{status,code})});const db={readCurrentAssignment:async()=>({permissions:'[]',modules_json:'[]',role_permissions:'[]'}),authorizePortalCollaborationAttachmentTarget:async()=>null,authorizeSensitiveAttachmentTarget:async()=>null,authorizeFinanceOperationsAttachmentTarget:async()=>null,authorizeRemainingOperationalAttachmentTarget:async()=>null,taskOwner:async()=>({row:c.row,canAttach:c.canAttach})};const actor={userId:'u',companyId:'c',assignmentId:'a',role:'custom_test',permissions:[],modules:[],branchId:null,departmentId:null};try{const policy=api.attachmentPolicy('staff_task','task_evidence','action');out.push({scope:await api.authorizeAttachmentTarget(db,actor,policy,'task-1',c.operation)})}catch(e){out.push({error:{status:e.status,code:e.code,message:e.message}})}}process.stdout.write(JSON.stringify(out));"#;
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
        let actual: Vec<Value> = cases
            .as_array()
            .unwrap()
            .iter()
            .map(|case| {
                let value = &case["row"];
                let owner = StaffTaskOwnerFacts {
                    company_id: value["company_id"].as_str().unwrap().into(),
                    branch_id: value["branch_id"].as_str().map(str::to_owned),
                    department_id: value["department_id"].as_str().map(str::to_owned),
                    version: value["version"].as_i64().unwrap(),
                    can_attach: case["canAttach"].as_bool().unwrap(),
                };
                let operation = Operation::from_wire(case["operation"].as_str().unwrap()).unwrap();
                match staff_task_scope(operation, &owner) {
                    Ok(scope) => json!({"scope":{"companyId":scope.company_id,"branchId":scope.branch_id,"departmentId":scope.department_id,"version":scope.version as f64,"editable":scope.editable}}),
                    Err(error) => {
                        let status = match error.kind {
                            FailureKind::Forbidden => 403,
                            FailureKind::NotFound => 404,
                            FailureKind::Conflict => 409,
                            _ => 500,
                        };
                        json!({"error":{"status":status,"code":error.code,"message":error.message}})
                    }
                }
            })
            .collect();
        assert_eq!(actual, expected);
    }
}
