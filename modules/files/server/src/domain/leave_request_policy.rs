//! Pure Files policy for leave-request attachment targets.
//!
//! Rust port of the `leave_request` branch in the TypeScript
//! dispatcher `application/attachments/policy.ts` (after
//! `legal_item`, before the POS product-image branch). The branch
//! delegates the whole access decision to the thick optional owner
//! fn `leaveAccess(actor, {leaveRequestId, purposeKey, operation})`
//! (people-payroll `assertLeaveAttachmentAccess`): purpose
//! validation, the company-scoped target read, the
//! requester/editable and reader/approver decisions, and the
//! returned scope are all owner-side. Files owns only the routing,
//! the purpose-to-operation remap, and the scope projection:
//!
//! * `publish` reaches the owner as `read` (publication reads the
//!   reviewed evidence);
//! * `withdraw` / `revoke` / `revoke-history` reach it as `write`;
//! * `read` / `write` / `bind` pass through unchanged.
//!
//! The returned scope is the owner's verbatim: `branchId` /
//! `departmentId` collapse empty strings to `null` (owner
//! `|| null`), and `editable` is the owner's proven flag — **not**
//! operation-derived, unlike the permission-checked families (a
//! requester reading their own draft gets `editable: true`). When
//! the owner fn is unbound the TypeScript branch refuses with
//! `503 LEAVE_ATTACHMENT_ADAPTER_UNAVAILABLE`; in Rust the port is
//! always supplied by composition, so that refusal is composition's
//! to return through the port — [`leave_request_adapter_unavailable`]
//! carries its exact shape. Registered purposes are
//! `medical_certificate` and `leave_supporting_photo`; purpose
//! validation stays owner-side. This layer is transport- and
//! persistence-independent (see
//! `crate::application::leave_request_policy`); no owner SQL lives
//! here.
//!
//! The version is carried as the exact `i64` bigint, following the
//! landed `quality_hold_policy` precedent; TypeScript's
//! `Number(row.version)` rounding above 2^53-1 is deliberately not
//! reproduced (see `version_is_carried_exactly`).

use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// Attachment operation, mirroring the TypeScript `AttachmentOperation`
/// union. Every non-`read` operation follows the TypeScript write branch
/// in the wider dispatcher; this branch remaps before the owner read.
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

/// The operation the leave-evidence owner fn accepts (TypeScript
/// `"read" | "write" | "bind"`), after the Files branch remap.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LeaveAccessOperation {
    Read,
    Write,
    Bind,
}

impl LeaveAccessOperation {
    /// The exact branch remap: `publish` is a read, the three
    /// removal operations are writes, everything else passes through.
    pub fn from_operation(operation: Operation) -> Self {
        match operation {
            Operation::Publish => Self::Read,
            Operation::Withdraw | Operation::Revoke | Operation::RevokeHistory => Self::Write,
            Operation::Read => Self::Read,
            Operation::Write => Self::Write,
            Operation::Bind => Self::Bind,
        }
    }

    /// Wire spelling handed to the owner fn.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::Bind => "bind",
        }
    }
}

/// The single leave-request target type the TypeScript branch
/// routes here. Any other target type is not handled here and the
/// caller falls through to the next branch.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LeaveRequestTargetKind {
    LeaveRequest,
}

impl LeaveRequestTargetKind {
    /// Registered Files target type spelling.
    pub fn target_type(self) -> &'static str {
        match self {
            Self::LeaveRequest => "leave_request",
        }
    }
}

/// Pure target routing for the leave-request branch.
pub fn target_kind(target_type: &str) -> Option<LeaveRequestTargetKind> {
    match target_type {
        "leave_request" => Some(LeaveRequestTargetKind::LeaveRequest),
        _ => None,
    }
}

/// Current selected-work actor facts the owner fn binds: company
/// (target read) and user (requester / recorded-decision identity).
/// Permission and approval facts are read owner-side from the full
/// retained actor composition supplies to the facade.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveRequestActor {
    pub user_id: String,
    pub company_id: String,
}

/// Owner-proven scope facts (TypeScript `assertLeaveAttachmentAccess`
/// result): company/branch/department/version plus the owner's
/// derived `editable`. There is no missing-row outcome: the owner
/// fn throws its exact denial instead, so every denial arrives as
/// an `Err` from the port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveRequestFacts {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub editable: bool,
}

/// Files target scope returned on allow (TypeScript
/// `AttachmentTargetScope`) with the exact bigint version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveRequestScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub editable: bool,
}

/// The unbound-owner refusal (TypeScript dispatcher branch and the
/// files adapter both throw `503 LEAVE_ATTACHMENT_ADAPTER_UNAVAILABLE`
/// when `leaveAccess` / `assertLeaveAttachmentAccess` is missing).
/// Composition returns this through its port implementation when the
/// people-payroll facade is unavailable.
pub fn leave_request_adapter_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEAVE_ATTACHMENT_ADAPTER_UNAVAILABLE",
        "Leave evidence access is not ready.",
    )
}

fn scope_selector(value: &Option<String>) -> Option<String> {
    // Owner projects `branch_id || null`: empty collapses to none.
    value.clone().filter(|selector| !selector.is_empty())
}

/// Leave-request branch projection: the owner-proven facts carry the
/// scope verbatim (selectors normalized like the owner), including
/// the owner-derived `editable`. This fn cannot deny — authorization
/// is entirely the owner fn's, and its denials propagate unchanged
/// through the port. Operation is irrelevant here precisely because
/// the remap already happened before the owner read.
pub fn leave_request_scope(row: &LeaveRequestFacts) -> LeaveRequestScope {
    LeaveRequestScope {
        company_id: row.company_id.clone(),
        branch_id: scope_selector(&row.branch_id),
        department_id: scope_selector(&row.department_id),
        version: row.version,
        editable: row.editable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn facts(editable: bool) -> LeaveRequestFacts {
        LeaveRequestFacts {
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: Some("dept".into()),
            version: 3,
            editable,
        }
    }

    #[test]
    fn operation_wire_spellings_match_typescript() {
        assert_eq!(Operation::from_wire("read"), Some(Operation::Read));
        assert_eq!(Operation::from_wire("publish"), Some(Operation::Publish));
        assert_eq!(
            Operation::from_wire("revoke-history"),
            Some(Operation::RevokeHistory)
        );
        assert_eq!(Operation::from_wire("delete"), None);
        assert!(!Operation::Publish.is_read());
    }

    #[test]
    fn only_leave_request_routes_here() {
        assert_eq!(
            target_kind("leave_request"),
            Some(LeaveRequestTargetKind::LeaveRequest)
        );
        assert_eq!(
            LeaveRequestTargetKind::LeaveRequest.target_type(),
            "leave_request"
        );
        // Immediate neighbours: previous branch and next branch.
        assert_eq!(target_kind("legal_item"), None);
        assert_eq!(target_kind("messaging_room"), None);
        assert_eq!(target_kind("product"), None);
    }

    #[test]
    fn operation_remap_matches_typescript_branch_exactly() {
        let cases = [
            (Operation::Read, LeaveAccessOperation::Read, "read"),
            (Operation::Write, LeaveAccessOperation::Write, "write"),
            (Operation::Bind, LeaveAccessOperation::Bind, "bind"),
            (Operation::Publish, LeaveAccessOperation::Read, "read"),
            (Operation::Withdraw, LeaveAccessOperation::Write, "write"),
            (Operation::Revoke, LeaveAccessOperation::Write, "write"),
            (
                Operation::RevokeHistory,
                LeaveAccessOperation::Write,
                "write",
            ),
        ];
        for (operation, mapped, spelling) in cases {
            assert_eq!(
                LeaveAccessOperation::from_operation(operation),
                mapped,
                "{operation:?}"
            );
            assert_eq!(mapped.as_str(), spelling);
        }
    }

    #[test]
    fn scope_echoes_owner_facts_including_editable() {
        // `editable` is the owner's proven flag, not derived from the
        // operation: a requester read of a draft is editable.
        let scope = leave_request_scope(&facts(true));
        assert_eq!(scope.company_id, "company");
        assert_eq!(scope.branch_id, Some("branch".into()));
        assert_eq!(scope.department_id, Some("dept".into()));
        assert_eq!(scope.version, 3);
        assert!(scope.editable);
        let scope = leave_request_scope(&facts(false));
        assert!(!scope.editable);
    }

    #[test]
    fn empty_selectors_project_to_none_like_owner_truthiness() {
        let row = LeaveRequestFacts {
            company_id: "company".into(),
            branch_id: Some(String::new()),
            department_id: Some(String::new()),
            version: 1,
            editable: false,
        };
        let scope = leave_request_scope(&row);
        assert_eq!(scope.branch_id, None);
        assert_eq!(scope.department_id, None);
    }

    #[test]
    fn version_is_carried_exactly() {
        let row = LeaveRequestFacts {
            version: i64::MAX,
            ..facts(false)
        };
        assert_eq!(leave_request_scope(&row).version, i64::MAX);
    }

    #[test]
    fn unbound_owner_refusal_is_the_exact_503() {
        let error = leave_request_adapter_unavailable();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "LEAVE_ATTACHMENT_ADAPTER_UNAVAILABLE");
        assert_eq!(error.message, "Leave evidence access is not ready.");
    }

    #[test]
    fn leave_branch_matches_typescript_dispatcher() {
        // Oracle over the full TS dispatcher: the stub `leaveAccess`
        // records the exact input it was handed (proving the remap)
        // and either returns the owner scope or throws the exact
        // owner denial; the `unbound` case omits `leaveAccess` from
        // the unit entirely, proving the dispatcher's own 503. The
        // Rust side models denials as the port's passthrough `Err`
        // and the unbound case via `leave_request_adapter_unavailable`.
        // Versions stay within the JS safe-integer range: the Rust
        // scope carries the exact bigint, so >2^53-1 Number-rounding
        // cases are covered by `version_is_carried_exactly` instead.
        let cases = json!([
            {"purpose":"medical_certificate","operation":"read","scope":{"companyId":"c","branchId":"b","departmentId":"d","version":3,"editable":true},"error":null,"unbound":false},
            {"purpose":"medical_certificate","operation":"publish","scope":{"companyId":"c","branchId":"b","departmentId":"d","version":4,"editable":false},"error":null,"unbound":false},
            {"purpose":"leave_supporting_photo","operation":"bind","scope":{"companyId":"c","branchId":null,"departmentId":"d","version":6,"editable":false},"error":null,"unbound":false},
            {"purpose":"leave_supporting_photo","operation":"write","scope":{"companyId":"c","branchId":"b","departmentId":null,"version":1,"editable":true},"error":null,"unbound":false},
            {"purpose":"medical_certificate","operation":"withdraw","scope":{"companyId":"c","branchId":"b","departmentId":"d","version":2,"editable":true},"error":null,"unbound":false},
            {"purpose":"medical_certificate","operation":"revoke","scope":null,"error":{"status":403,"code":"LEAVE_EVIDENCE_REQUESTER_REQUIRED","message":"Only the requester can add or withdraw leave evidence before final approval."},"unbound":false},
            {"purpose":"leave_supporting_photo","operation":"revoke-history","scope":{"companyId":"c","branchId":"b","departmentId":"d","version":9007199254740991_i64,"editable":true},"error":null,"unbound":false},
            {"purpose":"medical_certificate","operation":"read","scope":null,"error":null,"unbound":true}
        ]);
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let application = root.join("modules/files/server/src/application/attachments/policy.ts");
        let script = r#"if(Bun.version!=='1.4.3')throw Error('PINNED_BUN_REQUIRED');const {createAttachmentPolicy}=await import(process.argv[1]);const cases=JSON.parse(process.argv[2]);const out=[];for(const c of cases){const api=createAttachmentPolicy({clock:{now:()=>1},error:(status,code,message)=>Object.assign(new Error(message),{status,code})});let seen=null;const db={readCurrentAssignment:async()=>({permissions:'[]',modules_json:'[]',role_permissions:'[]'}),authorizePortalCollaborationAttachmentTarget:async()=>null,authorizeSensitiveAttachmentTarget:async()=>null,authorizeFinanceOperationsAttachmentTarget:async()=>null,authorizeRemainingOperationalAttachmentTarget:async()=>null};if(!c.unbound)db.leaveAccess=async(_actor,input)=>{seen=input;if(c.error)throw Object.assign(new Error(c.error.message),c.error);return c.scope};const actor={userId:'u',companyId:'c',assignmentId:'a',role:'custom_test',permissions:[],modules:[],branchId:null,departmentId:null};try{const policy=api.attachmentPolicy('leave_request',c.purpose,'record');out.push({scope:await api.authorizeAttachmentTarget(db,actor,policy,'leave-1',c.operation),seen})}catch(e){out.push({error:{status:e.status,code:e.code,message:e.message},seen})}}process.stdout.write(JSON.stringify(out));"#;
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
            let operation = Operation::from_wire(case["operation"].as_str().unwrap()).unwrap();
            let mapped = LeaveAccessOperation::from_operation(operation);
            let seen = json!({"leaveRequestId":"leave-1","purposeKey":case["purpose"],"operation":mapped.as_str()});
            if case["unbound"].as_bool().unwrap() {
                let error = leave_request_adapter_unavailable();
                return json!({"error":{"status":503,"code":error.code,"message":error.message},"seen":Value::Null});
            }
            let error = &case["error"];
            if !error.is_null() {
                return json!({"error":{"status":error["status"].as_i64().unwrap(),"code":error["code"].as_str().unwrap(),"message":error["message"].as_str().unwrap()},"seen":seen});
            }
            let value = &case["scope"];
            let row = LeaveRequestFacts {
                company_id: value["companyId"].as_str().unwrap().into(),
                branch_id: value["branchId"].as_str().map(str::to_owned),
                department_id: value["departmentId"].as_str().map(str::to_owned),
                version: value["version"].as_i64().unwrap(),
                editable: value["editable"].as_bool().unwrap(),
            };
            let scope = leave_request_scope(&row);
            json!({"scope":{"companyId":scope.company_id,"branchId":scope.branch_id,"departmentId":scope.department_id,"version":scope.version as f64,"editable":scope.editable},"seen":seen})
        }).collect();
        assert_eq!(actual, expected);
    }
}
