//! Pure Files policy for Support ticket attachment targets.
//!
//! Rust port of the `support_ticket` branch in the TypeScript
//! dispatcher `application/attachments/policy.ts` plus the
//! retained Support evidence guard it invokes
//! (`createSupportEvidenceGuard` in Support's
//! `application/support-evidence.ts`): the ticket row comes from
//! the owner read (which itself authorizes `support.read` /
//! `records.read`, 404s/403s invisible rows and hides invisible
//! linked sources — the caller fetches facts through the
//! application port, see `crate::application::support_ticket_policy`),
//! then, in TypeScript order:
//!
//! 1. `internal_evidence` is limited to a Support manager or the
//!    current eligible assigned owner (all operations);
//! 2. writes: `field_service` tickets refuse (`409`), only a
//!    Support manager stages `customer_shareable`, and any other
//!    writer must be manager or eligible assigned owner;
//! 3. writes then run the evidence guard decision: field-service
//!    again, safe version, manager-or-owner (without the
//!    eligibility counter — eligibility is the separate witness),
//!    current eligibility witness, and an active status
//!    (`open` / `in_progress` / `waiting_customer`); the guard
//!    statement execution itself is the port's duty.
//!
//! Failure codes and messages are exact; the `FailureKind` mapping
//! is 403 -> Forbidden, 404 -> NotFound, 409 -> Conflict,
//! 422 -> InvalidInput. The actor permission list is the caller's
//! current effective intersection (TypeScript `hasPermission`).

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

/// The single Support ticket target type the TypeScript branch
/// routes here. Any other target type falls through to the next
/// branch (the caller never enters this decision).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SupportTicketTargetKind {
    SupportTicket,
}

impl SupportTicketTargetKind {
    pub fn target_type(self) -> &'static str {
        match self {
            Self::SupportTicket => "support_ticket",
        }
    }
}

/// Pure target routing for the Support ticket branch.
pub fn target_kind(target_type: &str) -> Option<SupportTicketTargetKind> {
    match target_type {
        "support_ticket" => Some(SupportTicketTargetKind::SupportTicket),
        _ => None,
    }
}

/// Current selected-work actor facts the branch needs, including
/// the branch/department scope the evidence guard binds.
/// `permissions` is the current effective list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SupportTicketActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub permissions: Vec<String>,
}

impl SupportTicketActor {
    /// Current effective permission check (TypeScript `hasPermission`).
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }
}

/// Support ticket owner row projected to the facts the branch and
/// guard read (TypeScript `getSupportTicket` result).
/// `owner_eligible` is the retained `Number(row.owner_eligible) > 0`
/// counter projection; `source_visible` is the owner read's
/// linked-source visibility verdict (false hides the ticket as
/// unavailable). The port returns `None` for an absent row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SupportTicketFacts {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub owner_id: Option<String>,
    pub owner_eligible: bool,
    pub source_kind: String,
    pub status: String,
    pub source_visible: bool,
}

/// Files target scope returned on allow (TypeScript
/// `AttachmentTargetScope`): the row's exact
/// company/branch/department/version, editable on every non-read
/// operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SupportTicketScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub editable: bool,
}

/// Retained `supportEvidenceActive(status)`: evidence changes are
/// frozen once a resolution is proposed or the case is closed.
pub fn support_evidence_active(status: &str) -> bool {
    matches!(status, "open" | "in_progress" | "waiting_customer")
}

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

fn is_manager(actor: &SupportTicketActor) -> bool {
    actor.has_permission("support.manage")
}

/// Policy-branch assigned owner: work permission, same owner, and
/// the owner-eligibility counter positive (the guard's owner rule
/// deliberately does not repeat the counter check; eligibility is
/// its separate witness).
fn is_assigned(actor: &SupportTicketActor, row: &SupportTicketFacts) -> bool {
    actor.has_permission("support.work")
        && row.owner_id.as_deref() == Some(actor.user_id.as_str())
        && row.owner_eligible
}

/// Support ticket branch up to (but excluding) the evidence guard:
/// the owner-read authorize/missing/source rules, the
/// internal-evidence gate, and the write gates, in TypeScript
/// order. Writes reaching `Ok` must still run
/// [`support_evidence_guard_decision`] and the port guard in the
/// application layer before the scope is usable for a write.
pub fn support_ticket_scope(
    actor: &SupportTicketActor,
    operation: Operation,
    purpose_key: &str,
    read: Option<&SupportTicketFacts>,
) -> Result<SupportTicketScope, BusinessError> {
    let support_read = actor.has_permission("support.read");
    if !support_read && !actor.has_permission("records.read") {
        return Err(err(
            FailureKind::Forbidden,
            "SUPPORT_TICKET_NOT_FOUND",
            "Ticket not found in this scope.",
        ));
    }
    let Some(row) = read else {
        return Err(err(
            if support_read {
                FailureKind::NotFound
            } else {
                FailureKind::Forbidden
            },
            "SUPPORT_TICKET_NOT_FOUND",
            "Ticket not found in this scope.",
        ));
    };
    if !row.source_visible {
        return Err(err(
            FailureKind::NotFound,
            "SUPPORT_TICKET_NOT_FOUND",
            "Ticket source is unavailable in this scope.",
        ));
    }
    let manager = is_manager(actor);
    let assigned = is_assigned(actor, row);
    if purpose_key == "internal_evidence" && !manager && !assigned {
        return Err(err(
            FailureKind::Forbidden,
            "ATTACHMENT_FORBIDDEN",
            "Internal evidence is limited to the current assigned Support colleague and Support managers.",
        ));
    }
    if !operation.is_read() {
        if row.source_kind == "field_service" {
            return Err(err(
                FailureKind::Conflict,
                "SOURCE_WORKSPACE_REQUIRED",
                "Continue this case in Field Service.",
            ));
        }
        if purpose_key == "customer_shareable" && !manager {
            return Err(err(
                FailureKind::Forbidden,
                "ATTACHMENT_CUSTOMER_SHARE_REVIEW",
                "Only a Support manager may stage customer-shareable evidence.",
            ));
        }
        if !manager && !assigned {
            return Err(err(
                FailureKind::Forbidden,
                "ATTACHMENT_FORBIDDEN",
                "Current Support responsibility is required.",
            ));
        }
    }
    Ok(SupportTicketScope {
        company_id: row.company_id.clone(),
        branch_id: row.branch_id.clone(),
        department_id: row.department_id.clone(),
        version: row.version,
        editable: !operation.is_read(),
    })
}

/// Pure evidence-guard decision (`createSupportEvidenceGuard`
/// order, with the ticket re-read, eligibility witness and guard
/// statement execution supplied by the application port). Returns
/// the manager flag the guard statement kind rechecks. `eligible`
/// is the retained `SUPPORT_RD_EVIDENCE_ELIGIBILITY` witness for
/// the requesting user.
pub fn support_evidence_guard_decision(
    actor: &SupportTicketActor,
    row: &SupportTicketFacts,
    expected_version: i64,
    eligible: bool,
) -> Result<bool, BusinessError> {
    if row.source_kind == "field_service" {
        return Err(err(
            FailureKind::Conflict,
            "SOURCE_WORKSPACE_REQUIRED",
            "Continue this case in Field Service.",
        ));
    }
    if !(1..=9_007_199_254_740_991).contains(&expected_version) {
        return Err(err(
            FailureKind::InvalidInput,
            "VERSION_REQUIRED",
            "Support evidence requires the current case version.",
        ));
    }
    let manager = is_manager(actor);
    let owner = actor.has_permission("support.work")
        && row.owner_id.as_deref() == Some(actor.user_id.as_str());
    if !manager && !owner {
        return Err(err(
            FailureKind::Forbidden,
            "SUPPORT_EVIDENCE_OWNER",
            "Only the assigned colleague or a Support manager may change case evidence.",
        ));
    }
    if !eligible {
        return Err(err(
            FailureKind::Conflict,
            "SUPPORT_EVIDENCE_ASSIGNMENT",
            "Your current employment and assignment no longer permit changes to this case evidence.",
        ));
    }
    if !support_evidence_active(&row.status) {
        return Err(err(
            FailureKind::Conflict,
            "SUPPORT_EVIDENCE_LOCKED",
            "Evidence is frozen once a resolution is proposed. Return the case for rework before changing it.",
        ));
    }
    Ok(manager)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn actor(permissions: &[&str]) -> SupportTicketActor {
        SupportTicketActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            branch_id: Some("branch-1".into()),
            department_id: None,
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
        }
    }

    fn facts() -> SupportTicketFacts {
        SupportTicketFacts {
            company_id: "company".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
            version: 7,
            owner_id: Some("user-1".into()),
            owner_eligible: true,
            source_kind: "sales_order".into(),
            status: "open".into(),
            source_visible: true,
        }
    }

    #[test]
    fn only_the_support_ticket_target_type_routes_here() {
        assert_eq!(
            target_kind("support_ticket"),
            Some(SupportTicketTargetKind::SupportTicket)
        );
        assert_eq!(
            SupportTicketTargetKind::SupportTicket.target_type(),
            "support_ticket"
        );
        assert_eq!(target_kind("employee_request"), None);
        assert_eq!(target_kind("project"), None);
        assert_eq!(target_kind(""), None);
    }

    #[test]
    fn read_authorize_missing_and_source_rules_match_owner_read() {
        let row = facts();
        // Neither read permission: authorize refuses first.
        let error = support_ticket_scope(&actor(&[]), Operation::Read, "support_evidence", Some(&row))
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "SUPPORT_TICKET_NOT_FOUND");
        // Records-only reader, missing row: 403 under the same code.
        let error = support_ticket_scope(
            &actor(&["records.read"]),
            Operation::Read,
            "support_evidence",
            None,
        )
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "SUPPORT_TICKET_NOT_FOUND");
        // Support reader, missing row: 404.
        let error = support_ticket_scope(
            &actor(&["support.read"]),
            Operation::Read,
            "support_evidence",
            None,
        )
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        // Invisible linked source: 404 with the unavailable message.
        let mut hidden = facts();
        hidden.source_visible = false;
        let error = support_ticket_scope(
            &actor(&["support.read"]),
            Operation::Read,
            "support_evidence",
            Some(&hidden),
        )
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "SUPPORT_TICKET_NOT_FOUND");
        assert_eq!(error.message, "Ticket source is unavailable in this scope.");
    }

    #[test]
    fn internal_evidence_gate_precedes_write_rules() {
        let row = facts();
        // Stranger reader: internal gate refuses, any operation.
        for operation in [Operation::Read, Operation::Write] {
            let error = support_ticket_scope(
                &actor(&["support.read"]),
                operation,
                "internal_evidence",
                Some(&row),
            )
            .unwrap_err();
            assert_eq!(error.kind, FailureKind::Forbidden, "{operation:?}");
            assert_eq!(error.code, "ATTACHMENT_FORBIDDEN");
            assert_eq!(
                error.message,
                "Internal evidence is limited to the current assigned Support colleague and Support managers."
            );
        }
        // Eligible assigned owner passes; ineligible counter does not.
        let scope = support_ticket_scope(
            &actor(&["support.read", "support.work"]),
            Operation::Read,
            "internal_evidence",
            Some(&row),
        )
        .unwrap();
        assert!(!scope.editable);
        let mut ineligible = facts();
        ineligible.owner_eligible = false;
        let error = support_ticket_scope(
            &actor(&["support.read", "support.work"]),
            Operation::Read,
            "internal_evidence",
            Some(&ineligible),
        )
        .unwrap_err();
        assert_eq!(error.code, "ATTACHMENT_FORBIDDEN");
        // Manager bypasses the gate entirely.
        assert!(support_ticket_scope(
            &actor(&["support.read", "support.manage"]),
            Operation::Read,
            "internal_evidence",
            Some(&ineligible),
        )
        .is_ok());
        // Non-internal purposes carry no read gate.
        assert!(support_ticket_scope(
            &actor(&["support.read"]),
            Operation::Read,
            "customer_shareable",
            Some(&ineligible),
        )
        .is_ok());
    }

    #[test]
    fn write_gates_run_field_service_customer_then_responsibility() {
        let manager = actor(&["support.read", "support.manage"]);
        let mut field = facts();
        field.source_kind = "field_service".into();
        let error = support_ticket_scope(
            &manager,
            Operation::Write,
            "customer_shareable",
            Some(&field),
        )
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "SOURCE_WORKSPACE_REQUIRED");

        let assigned = actor(&["support.read", "support.work"]);
        let error = support_ticket_scope(
            &assigned,
            Operation::Publish,
            "customer_shareable",
            Some(&facts()),
        )
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "ATTACHMENT_CUSTOMER_SHARE_REVIEW");
        assert_eq!(
            error.message,
            "Only a Support manager may stage customer-shareable evidence."
        );

        let stranger = actor(&["support.read", "support.work"]);
        let mut foreign = facts();
        foreign.owner_id = Some("someone-else".into());
        let error = support_ticket_scope(
            &stranger,
            Operation::Write,
            "support_evidence",
            Some(&foreign),
        )
        .unwrap_err();
        assert_eq!(error.code, "ATTACHMENT_FORBIDDEN");
        assert_eq!(error.message, "Current Support responsibility is required.");

        // Reads never hit the write gates.
        let scope = support_ticket_scope(
            &actor(&["support.read"]),
            Operation::Read,
            "customer_shareable",
            Some(&field),
        )
        .unwrap();
        assert!(!scope.editable);
        assert_eq!(scope.version, 7);
    }

    #[test]
    fn guard_decision_order_version_owner_eligible_status() {
        let row = facts();
        let manager = actor(&["support.manage"]);
        // Field service repeats first inside the guard.
        let mut field = facts();
        field.source_kind = "field_service".into();
        let error = support_evidence_guard_decision(&manager, &field, 7, true).unwrap_err();
        assert_eq!(error.code, "SOURCE_WORKSPACE_REQUIRED");
        assert_eq!(error.kind, FailureKind::Conflict);
        // Version second: 0 and beyond the JS safe integer refuse.
        for version in [0, -1, 9_007_199_254_740_992] {
            let error = support_evidence_guard_decision(&manager, &row, version, true).unwrap_err();
            assert_eq!(error.kind, FailureKind::InvalidInput, "{version}");
            assert_eq!(error.code, "VERSION_REQUIRED");
        }
        // Owner rule: work permission + same owner, no eligibility
        // counter (that is the separate witness below).
        let owner = actor(&["support.work"]);
        let mut ineligible_counter = facts();
        ineligible_counter.owner_eligible = false;
        assert_eq!(
            support_evidence_guard_decision(&owner, &ineligible_counter, 7, true).unwrap(),
            false
        );
        let stranger = actor(&["support.work"]);
        let mut other_owner = facts();
        other_owner.owner_id = Some("someone-else".into());
        let error = support_evidence_guard_decision(&stranger, &other_owner, 7, true).unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "SUPPORT_EVIDENCE_OWNER");
        // Eligibility witness next, then the active-status freeze.
        let error = support_evidence_guard_decision(&manager, &row, 7, false).unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "SUPPORT_EVIDENCE_ASSIGNMENT");
        for status in ["open", "in_progress", "waiting_customer"] {
            let mut active = facts();
            active.status = status.into();
            assert!(support_evidence_active(status));
            assert!(support_evidence_guard_decision(&manager, &active, 7, true).is_ok(), "{status}");
        }
        for status in ["resolved", "closed", "cancelled", "proposed", ""] {
            let mut frozen = facts();
            frozen.status = status.into();
            assert!(!support_evidence_active(status));
            let error = support_evidence_guard_decision(&manager, &frozen, 7, true).unwrap_err();
            assert_eq!(error.code, "SUPPORT_EVIDENCE_LOCKED", "{status}");
        }
        assert_eq!(support_evidence_guard_decision(&manager, &row, 7, true).unwrap(), true);
    }

    #[test]
    fn support_ticket_branch_matches_typescript_oracle() {
        // This oracle stubs assignment, the internal policies, the
        // ticket read (owner-read authorize/missing/source rules)
        // and runs the real retained evidence-guard application
        // with stubbed eligibility/guard statement. It proves the
        // inner support_ticket branch only, not installed-policy
        // authorization. Versions stay within the JS safe-integer
        // range.
        let owner_row = |overrides: Value| {
            let mut row = json!({
                "company_id":"c","branch_id":"b","department_id":"d","version":3,
                "owner_id":"u","owner_eligible":1,"source_kind":"sales_order","status":"open"
            });
            row.as_object_mut().unwrap().extend(overrides.as_object().unwrap().clone());
            row
        };
        let cases = json!([
            {"purpose":"support_evidence","operation":"read","permissions":["support.read"],"userId":"u","row":owner_row(json!({})),"sourceVisible":true,"eligible":true},
            {"purpose":"internal_evidence","operation":"read","permissions":["support.read","support.work"],"userId":"u","row":owner_row(json!({})),"sourceVisible":true,"eligible":true},
            {"purpose":"internal_evidence","operation":"read","permissions":["support.read"],"userId":"u","row":owner_row(json!({"owner_id":"other"})),"sourceVisible":true,"eligible":true},
            {"purpose":"internal_evidence","operation":"publish","permissions":["support.manage"],"userId":"u","row":owner_row(json!({"owner_id":"other","owner_eligible":0})),"sourceVisible":true,"eligible":true},
            {"purpose":"support_evidence","operation":"read","permissions":[],"userId":"u","row":owner_row(json!({})),"sourceVisible":true,"eligible":true},
            {"purpose":"support_evidence","operation":"read","permissions":["records.read"],"userId":"u","row":null,"sourceVisible":true,"eligible":true},
            {"purpose":"support_evidence","operation":"read","permissions":["support.read"],"userId":"u","row":null,"sourceVisible":true,"eligible":true},
            {"purpose":"support_evidence","operation":"read","permissions":["support.read"],"userId":"u","row":owner_row(json!({})),"sourceVisible":false,"eligible":true},
            {"purpose":"support_evidence","operation":"write","permissions":["support.read","support.work"],"userId":"u","row":owner_row(json!({})),"sourceVisible":true,"eligible":true},
            {"purpose":"support_evidence","operation":"write","permissions":["support.read","support.manage"],"userId":"u","row":owner_row(json!({"source_kind":"field_service"})),"sourceVisible":true,"eligible":true},
            {"purpose":"customer_shareable","operation":"write","permissions":["support.read","support.work"],"userId":"u","row":owner_row(json!({})),"sourceVisible":true,"eligible":true},
            {"purpose":"support_evidence","operation":"write","permissions":["support.read","support.work"],"userId":"other","row":owner_row(json!({})),"sourceVisible":true,"eligible":true},
            {"purpose":"internal_evidence","operation":"write","permissions":["support.read","support.work"],"userId":"u","row":owner_row(json!({"owner_eligible":0})),"sourceVisible":true,"eligible":true},
            {"purpose":"support_evidence","operation":"write","permissions":["support.read","support.manage"],"userId":"u","row":owner_row(json!({"status":"resolved"})),"sourceVisible":true,"eligible":true},
            {"purpose":"support_evidence","operation":"write","permissions":["support.read","support.manage"],"userId":"u","row":owner_row(json!({})),"sourceVisible":true,"eligible":false},
            {"purpose":"support_evidence","operation":"write","permissions":["support.read","support.manage"],"userId":"u","row":owner_row(json!({"version":0})),"sourceVisible":true,"eligible":true}
        ]);
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let application = root.join("modules/files/server/src/application/attachments/policy.ts");
        let guard_application =
            root.join("modules/support/server/src/application/support-evidence.ts");
        let script = r#"if(Bun.version!=='1.4.3')throw Error('PINNED_BUN_REQUIRED');const {createAttachmentPolicy}=await import(process.argv[1]);const {createSupportEvidenceGuard}=await import(process.argv[2]);const {hasPermission}=await import('@erpx/identity-access-ui/lib/permissions');const cases=JSON.parse(process.argv[3]);const out=[];const mkerr=(status,code,message)=>Object.assign(new Error(message),{status,code});for(const c of cases){const api=createAttachmentPolicy({clock:{now:()=>1},error:mkerr});const ticket=async(actor,id)=>{if(!hasPermission(actor,'support.read')&&!hasPermission(actor,'records.read'))throw mkerr(403,'SUPPORT_TICKET_NOT_FOUND','Ticket not found in this scope.');if(!c.row)throw mkerr(hasPermission(actor,'support.read')?404:403,'SUPPORT_TICKET_NOT_FOUND','Ticket not found in this scope.');if(!c.sourceVisible)throw mkerr(404,'SUPPORT_TICKET_NOT_FOUND','Ticket source is unavailable in this scope.');return c.row;};const guard=createSupportEvidenceGuard({error:mkerr,ticket,eligible:async()=>c.eligible,guard:async()=>({native:[]})});const db={readCurrentAssignment:async()=>({permissions:JSON.stringify(c.permissions),modules_json:'[]',role_permissions:'[]'}),authorizePortalCollaborationAttachmentTarget:async()=>null,authorizeSensitiveAttachmentTarget:async()=>null,authorizeFinanceOperationsAttachmentTarget:async()=>null,authorizeRemainingOperationalAttachmentTarget:async()=>null,supportTicket:ticket,supportEvidenceGuard:(actor,id,version,key)=>guard(actor,id,version,key)};const actor={userId:c.userId,companyId:'c',assignmentId:'a',role:'custom_test',permissions:c.permissions,modules:[],branchId:null,departmentId:null};try{const policy=api.attachmentPolicy('support_ticket',c.purpose,'action');out.push({scope:await api.authorizeAttachmentTarget(db,actor,policy,'ticket-1',c.operation)})}catch(e){out.push({error:{status:e.status,code:e.code,message:e.message}})}}process.stdout.write(JSON.stringify(out));"#;
        let output =
            std::process::Command::new(std::env::var("ERPX_BUN_BIN").expect("pinned Bun required"))
                .current_dir(root)
                .args(["--conditions=react-server", "-e", script])
                .arg(application)
                .arg(guard_application)
                .arg(cases.to_string())
                .output()
                .unwrap();
        assert!(
            output.status.success(),
            "TS oracle: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let expected: Vec<Value> = serde_json::from_slice(&output.stdout).unwrap();
        let actual: Vec<Value> = cases
            .as_array()
            .unwrap()
            .iter()
            .map(|case| {
                let value = &case["row"];
                let row = (!value.is_null()).then(|| SupportTicketFacts {
                    company_id: value["company_id"].as_str().unwrap().into(),
                    branch_id: value["branch_id"].as_str().map(str::to_owned),
                    department_id: value["department_id"].as_str().map(str::to_owned),
                    version: value["version"].as_i64().unwrap(),
                    owner_id: value["owner_id"].as_str().map(str::to_owned),
                    owner_eligible: value["owner_eligible"].as_i64().unwrap() > 0,
                    source_kind: value["source_kind"].as_str().unwrap().into(),
                    status: value["status"].as_str().unwrap().into(),
                    source_visible: case["sourceVisible"].as_bool().unwrap(),
                });
                let operation = Operation::from_wire(case["operation"].as_str().unwrap()).unwrap();
                let actor = SupportTicketActor {
                    user_id: case["userId"].as_str().unwrap().into(),
                    company_id: "c".into(),
                    branch_id: None,
                    department_id: None,
                    permissions: case["permissions"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|permission| permission.as_str().unwrap().to_owned())
                        .collect(),
                };
                let decided = (|| -> Result<SupportTicketScope, BusinessError> {
                    let scope = support_ticket_scope(
                        &actor,
                        operation,
                        case["purpose"].as_str().unwrap(),
                        row.as_ref(),
                    )?;
                    if !operation.is_read() {
                        let row = row.as_ref().unwrap();
                        support_evidence_guard_decision(
                            &actor,
                            row,
                            row.version,
                            case["eligible"].as_bool().unwrap(),
                        )?;
                    }
                    Ok(scope)
                })();
                match decided {
                    Ok(scope) => json!({"scope":{"companyId":scope.company_id,"branchId":scope.branch_id,"departmentId":scope.department_id,"version":scope.version,"editable":scope.editable}}),
                    Err(error) => {
                        let status = match error.kind {
                            FailureKind::Forbidden => 403,
                            FailureKind::NotFound => 404,
                            FailureKind::Conflict => 409,
                            FailureKind::InvalidInput => 422,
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
