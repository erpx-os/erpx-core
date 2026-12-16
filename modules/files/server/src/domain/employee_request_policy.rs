//! Pure Files policy for the employee-request attachment target.
//!
//! Rust port of the `employee_request` branch in the TypeScript
//! dispatcher `application/attachments/policy.ts`: the branch reads
//! the Records detail row first, then — for non-read operations
//! only — runs the upload-policy check (`employeeRequestUpload`:
//! evidence locked, or purpose invalid for the request's stage),
//! and finally projects the row onto the Files scope. Visibility,
//! relationship (`own`/`assigned`) and the upload-policy decision
//! itself are Records-owned and arrive through the application port
//! (see `crate::application::employee_request_policy`); their
//! denials propagate unchanged. This layer therefore contains only
//! the scope projection: branch/department echo with TypeScript
//! truthiness and the exact version. No owner SQL lives here.
//!
//! The actor facts are the caller's current selected work context,
//! supplied by composition from the retained assignment after the
//! current-actor freshness recheck. They are never request claims.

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
pub enum EmployeeRequestTargetKind {
    EmployeeRequest,
}

impl EmployeeRequestTargetKind {
    /// Registered Files target type spelling.
    pub fn target_type(self) -> &'static str {
        "employee_request"
    }
}

/// Pure target routing for the employee-request branch.
/// Purpose-independent: all three registered purposes
/// (`request_evidence`, `it_request_evidence`, `fulfillment`) reach
/// this branch the same way; the caller has already validated the
/// registered Files policy entry, and the upload port rechecks the
/// purpose against the request stage for writes.
pub fn target_kind(target_type: &str) -> Option<EmployeeRequestTargetKind> {
    match target_type {
        "employee_request" => Some(EmployeeRequestTargetKind::EmployeeRequest),
        _ => None,
    }
}

/// Current selected-work actor facts the owner detail read binds.
/// `branch_id` / `department_id` are the selected work scope passed
/// verbatim into the visibility predicates; `role` is part of the
/// detail actor the owner visibility rules consult.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmployeeRequestActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub role: String,
}

/// Owner target row projected to the facts the branch reads
/// (TypeScript `employeeRequest` detail `request` row): the
/// visibility-proven Company/Branch/Department and version. The port
/// returns this row only after the detail visibility decision held;
/// every owner denial (detail errors, upload locked/purpose) is an
/// `Err` from the port instead, so there is no missing-row case in
/// this layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmployeeRequestFacts {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
}

/// Files target scope returned on allow (TypeScript
/// `AttachmentTargetScope`). Branch/Department echo the row exactly,
/// with TypeScript truthiness: an empty string projects to `None`,
/// as `row.branch_id ? String(row.branch_id) : null` does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmployeeRequestScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub editable: bool,
}

fn scope_selector(value: &Option<String>) -> Option<String> {
    value.clone().filter(|selector| !selector.is_empty())
}

/// Employee-request branch scope projection. Infallible by
/// construction: the port has already proven detail visibility and,
/// for non-read operations, the upload-policy gate before the row
/// is returned; its denials propagate unchanged through the port
/// and never reach here.
pub fn employee_request_scope(
    operation: Operation,
    row: &EmployeeRequestFacts,
) -> EmployeeRequestScope {
    EmployeeRequestScope {
        company_id: row.company_id.clone(),
        branch_id: scope_selector(&row.branch_id),
        department_id: scope_selector(&row.department_id),
        version: row.version,
        editable: !operation.is_read(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn facts(branch: Option<&str>, department: Option<&str>, version: i64) -> EmployeeRequestFacts {
        EmployeeRequestFacts {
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
    fn only_employee_request_routes_here() {
        assert_eq!(
            target_kind("employee_request"),
            Some(EmployeeRequestTargetKind::EmployeeRequest)
        );
        assert_eq!(
            EmployeeRequestTargetKind::EmployeeRequest.target_type(),
            "employee_request"
        );
        assert_eq!(target_kind("leave_request"), None);
        assert_eq!(target_kind("expense_claim"), None);
    }

    #[test]
    fn read_scope_echoes_row_and_is_not_editable() {
        let scope =
            employee_request_scope(Operation::Read, &facts(Some("branch-1"), Some("dept-1"), 4));
        assert_eq!(scope.company_id, "company");
        assert_eq!(scope.branch_id, Some("branch-1".into()));
        assert_eq!(scope.department_id, Some("dept-1".into()));
        assert_eq!(scope.version, 4);
        assert!(!scope.editable);
    }

    #[test]
    fn write_scope_is_editable() {
        let scope = employee_request_scope(Operation::Bind, &facts(None, Some("dept-1"), 6));
        assert!(scope.editable);
        assert_eq!(scope.branch_id, None);
        assert_eq!(scope.department_id, Some("dept-1".into()));
    }

    #[test]
    fn empty_selectors_project_to_none_like_typescript_truthiness() {
        let scope = employee_request_scope(Operation::Read, &facts(Some(""), Some(""), 1));
        assert_eq!(scope.branch_id, None);
        assert_eq!(scope.department_id, None);
    }

    #[test]
    fn version_is_carried_exactly() {
        // Every landed family scope carries the exact bigint; the
        // JavaScript `Number(row.version)` rounding above 2^53-1 is
        // deliberately not reproduced (see the oracle test).
        let scope = employee_request_scope(Operation::Read, &facts(None, None, i64::MAX));
        assert_eq!(scope.version, i64::MAX);
    }

    #[test]
    fn employee_request_branch_matches_typescript_dispatcher() {
        // Oracle over the full TS dispatcher: the stub detail reads
        // record whether the upload helper ran and with which
        // purpose, and either return the row or throw the exact
        // owner/adapter denial, so each case proves read-vs-write
        // upload invocation, purpose forwarding, and unchanged
        // propagation. Versions stay within the JS safe-integer
        // range: the Rust scope carries the exact bigint, so
        // >2^53-1 Number-rounding cases are covered by
        // `version_is_carried_exactly` instead.
        let cases = json!([
            {"purpose":"request_evidence","operation":"read","row":{"company_id":"c","branch_id":"b1","department_id":"d1","version":4},"readError":null,"uploadError":{"status":403,"code":"REQUEST_EVIDENCE_LOCKED","message":"Files can be added while preparing the request or carrying out the assigned work."}},
            {"purpose":"it_request_evidence","operation":"bind","row":{"company_id":"c","branch_id":null,"department_id":"d1","version":6},"readError":null,"uploadError":null},
            {"purpose":"fulfillment","operation":"bind","row":{"company_id":"c","branch_id":"b1","department_id":null,"version":7},"readError":null,"uploadError":null},
            {"purpose":"request_evidence","operation":"bind","row":{"company_id":"c","branch_id":"b1","department_id":"d1","version":4},"readError":null,"uploadError":{"status":403,"code":"REQUEST_EVIDENCE_LOCKED","message":"Files can be added while preparing the request or carrying out the assigned work."}},
            {"purpose":"fulfillment","operation":"bind","row":{"company_id":"c","branch_id":"b1","department_id":"d1","version":4},"readError":null,"uploadError":{"status":422,"code":"EVIDENCE_PURPOSE_INVALID","message":"Use request evidence for this stage."}},
            {"purpose":"request_evidence","operation":"write","row":{"company_id":"c","branch_id":"b1","department_id":"d1","version":4},"readError":null,"uploadError":{"status":503,"code":"RECORDS_NATIVE_REQUEST_RESPONSE_INVALID","message":"The native employee-request upload policy is unavailable."}},
            {"purpose":"request_evidence","operation":"read","row":null,"readError":{"status":404,"code":"REQUEST_NOT_FOUND","message":"Request not found."},"uploadError":null}
        ]);
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let application = root.join("modules/files/server/src/application/attachments/policy.ts");
        let script = r#"if(Bun.version!=='1.4.3')throw Error('PINNED_BUN_REQUIRED');const {createAttachmentPolicy}=await import(process.argv[1]);const cases=JSON.parse(process.argv[2]);const out=[];for(const c of cases){const api=createAttachmentPolicy({clock:{now:()=>1},error:(status,code,message)=>Object.assign(new Error(message),{status,code})});let uploadPurpose='not-called';const db={readCurrentAssignment:async()=>({permissions:'[]',modules_json:'[]',role_permissions:'[]'}),authorizePortalCollaborationAttachmentTarget:async()=>null,authorizeSensitiveAttachmentTarget:async()=>null,authorizeFinanceOperationsAttachmentTarget:async()=>null,authorizeRemainingOperationalAttachmentTarget:async()=>null,employeeRequest:async()=>{if(c.readError)throw Object.assign(new Error(c.readError.message),c.readError);return c.row},employeeRequestUpload:async(_a,_id,purpose)=>{uploadPurpose=purpose;if(c.uploadError)throw Object.assign(new Error(c.uploadError.message),c.uploadError);return c.row}};const actor={userId:'u',companyId:'c',assignmentId:'a',role:'employee',permissions:[],modules:[],branchId:'branch',departmentId:'dept'};try{const policy=api.attachmentPolicy('employee_request',c.purpose,'record');out.push({scope:await api.authorizeAttachmentTarget(db,actor,policy,'request-1',c.operation),uploadPurpose})}catch(e){out.push({error:{status:e.status,code:e.code,message:e.message},uploadPurpose})}}process.stdout.write(JSON.stringify(out));"#;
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
            let purpose = case["purpose"].as_str().unwrap();
            let upload_purpose: Value = if operation.is_read() {
                json!("not-called")
            } else {
                json!(purpose)
            };
            let read_error = &case["readError"];
            if !read_error.is_null() {
                return json!({"error":{"status":read_error["status"].as_i64().unwrap(),"code":read_error["code"].as_str().unwrap(),"message":read_error["message"].as_str().unwrap()},"uploadPurpose":upload_purpose});
            }
            if !operation.is_read() {
                let upload_error = &case["uploadError"];
                if !upload_error.is_null() {
                    return json!({"error":{"status":upload_error["status"].as_i64().unwrap(),"code":upload_error["code"].as_str().unwrap(),"message":upload_error["message"].as_str().unwrap()},"uploadPurpose":upload_purpose});
                }
            }
            let value = &case["row"];
            let row = EmployeeRequestFacts {
                company_id: value["company_id"].as_str().unwrap().into(),
                branch_id: value["branch_id"].as_str().map(str::to_owned),
                department_id: value["department_id"].as_str().map(str::to_owned),
                version: value["version"].as_i64().unwrap(),
            };
            let scope = employee_request_scope(operation, &row);
            json!({"scope":{"companyId":scope.company_id,"branchId":scope.branch_id,"departmentId":scope.department_id,"version":scope.version as f64,"editable":scope.editable},"uploadPurpose":upload_purpose})
        }).collect();
        assert_eq!(actual, expected);
    }
}
