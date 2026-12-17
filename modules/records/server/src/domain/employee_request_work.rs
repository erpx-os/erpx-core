//! Pure Records presentation policy for the native employee-request work
//! projection (`employeeRequestWork` in
//! `modules/records/server/src/application/employee-requests.ts`).
//!
//! This module owns only the owner-local half of that retained job:
//! the row facts every later decision reads, the detail blocker/actions/
//! responsible-queue/next-action derivations, the routing-exception skip
//! rule, and the exact `WorkItem` presentation. Visibility itself
//! (`requestAccess`: designated approver or superior override, service
//! workspace and membership, service owner, team handlers, approval
//! pool) needs Support, Organization, People/Payroll and Workflow facts
//! plus the caller's same-person identity semantics, so the decision
//! flow lives in `application::request_access` over binding-injected
//! sub-ports (`EmployeeRequestAccessPorts`); composition binds those
//! ports on the same connection, runs the use case per candidate to
//! fill [`EmployeeRequestWorkAccess`], and feeds it with these
//! [`EmployeeRequestWorkFacts`] to
//! [`employee_request_work_item`]; `None` is the retained skip
//! (owners see routing exceptions, not every colleague's routine work).
//!
//! Beta-skip (`work-items.ts` builds the "Employee requests" job for
//! every actor) and the production `people_payroll` module gate are
//! Work Projection job-construction concerns, not re-decided here.
use crate::domain::employee_request_source::EmployeeRequestRow;

pub const CONTRACT_VERSION: &str = "records.employee-request-work.v1";

/// Retained `terminal` states (`domain/employee-requests.ts`).
pub const TERMINAL_STATES: &[&str] = &["closed", "cancelled", "rejected"];
/// Retained `editable` states.
pub const EDITABLE_STATES: &[&str] = &["draft", "returned"];
/// Detail actions that never make a row actionable on their own
/// (retained `employeeRequestWork` exclusion list).
pub const NON_ACTIONABLE_ACTIONS: &[&str] =
    &["repair", "resource-request", "link-order", "comment"];

pub const BLOCKED_APPROVER_UNAVAILABLE: &str =
    "The independent approver is unavailable. Resolve the approval issue.";
pub const BLOCKED_TEAM_UNAVAILABLE: &str =
    "The assigned team or handler is unavailable. Reassign this request in Administration.";

/// Retained `employee_requests` facts for one work-projection row.
///
/// These are Records-owned row facts: they prove the retained row shape
/// and the selected-work scope (through the scoped source read), not
/// visibility. `approval_json` is retained verbatim so the caller can
/// run its `requestAccess` pool/decision/route checks on the same
/// connection before filling [`EmployeeRequestWorkAccess`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmployeeRequestWorkFacts {
    pub id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub kind: String,
    pub category: String,
    pub state: String,
    pub title: String,
    pub needed_date: Option<String>,
    pub blocked_reason: Option<String>,
    pub updated_at: i64,
    pub requester_user_id: String,
    pub created_by: String,
    pub team_id: Option<String>,
    pub assignee_user_id: Option<String>,
    pub approval_json: String,
}

impl EmployeeRequestWorkFacts {
    pub fn from_row(row: &EmployeeRequestRow) -> Self {
        Self {
            id: row.id.clone(),
            company_id: row.company_id.clone(),
            branch_id: row.branch_id.clone(),
            department_id: row.department_id.clone(),
            kind: row.kind.clone(),
            category: row.category.clone(),
            state: row.state.clone(),
            title: row.title.clone(),
            needed_date: row.needed_date.clone(),
            blocked_reason: row.blocked_reason.clone(),
            updated_at: row.updated_at,
            requester_user_id: row.requester_user_id.clone(),
            created_by: row.created_by.clone(),
            team_id: row.team_id.clone(),
            assignee_user_id: row.assignee_user_id.clone(),
            approval_json: row.approval_json.clone(),
        }
    }

    pub fn terminal(&self) -> bool {
        TERMINAL_STATES.contains(&self.state.as_str())
    }

    pub fn editable(&self) -> bool {
        EDITABLE_STATES.contains(&self.state.as_str())
    }
}

/// The composition-resolved `employeeRequestDetail` access facts for one
/// row, projected onto the exact inputs the retained detail derivation
/// reads. All booleans are resolved by the binding's `requestAccess`
/// run on the same connection:
/// `own` = `requestOwn` (requester-or-creator, same-person),
/// `assigned` = team member who is also the retained assignee,
/// `approval` = the retained approver flag, `team` = team-member
/// presence, `member_is_lead` = the member's responsibility is `lead`,
/// `owner` = service owner, `requester_is_actor` = direct user-id
/// equality with the requester (the retained confirm/reopen check does
/// not use same-person aliases). A binding that cannot prove visibility
/// must not call the mapper at all (the retained list drops the row on
/// a 404 `requestAccess`); these facts only shape presentation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EmployeeRequestWorkAccess {
    pub own: bool,
    pub assigned: bool,
    pub approval: bool,
    pub team: bool,
    pub owner: bool,
    pub member_is_lead: bool,
    pub requester_is_actor: bool,
    /// `access.pool` is empty (only consulted while `awaiting_approval`).
    pub approval_pool_empty: bool,
    /// `access.route?.blockedReason`, retained verbatim when present.
    pub route_blocked_reason: Option<String>,
    /// Some retained handler carries the `lead` responsibility.
    pub handlers_have_lead: bool,
    /// Some retained handler is the current assignee (only consulted
    /// when an assignee is retained).
    pub handlers_contain_assignee: bool,
    /// Stage of the retained current approval step, when routed.
    pub approval_stage: Option<String>,
    /// Retained service-team name (`team?.name`), when resolvable.
    pub team_name: Option<String>,
}

/// The retained work queue vocabulary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EmployeeRequestWorkQueue {
    Todo,
    Waiting,
    Completed,
}

impl EmployeeRequestWorkQueue {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Todo => "todo",
            Self::Waiting => "waiting",
            Self::Completed => "completed",
        }
    }
}

/// The exact presentation row of the retained `employeeRequestWork`
/// mapper, field-for-field against the TS `WorkItem` it builds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmployeeRequestWorkItem {
    pub id: String,
    pub work_type: &'static str,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub can_act: bool,
    pub action_kind: &'static str,
    pub queue: EmployeeRequestWorkQueue,
    pub responsible_queue: String,
    pub next_action: String,
    pub blocker: Option<String>,
    pub due_at: Option<i64>,
    pub relationships: Vec<&'static str>,
}

/// Retained type mapping: `service` and `equipment` keep their names,
/// every other retained kind is a purchase request.
pub fn work_type(kind: &str) -> &'static str {
    match kind {
        "service" => "service_request",
        "equipment" => "equipment_request",
        _ => "purchase_request",
    }
}

fn truthy(value: &Option<String>) -> bool {
    value.as_deref().is_some_and(|text| !text.is_empty())
}

/// Retained detail blocker derivation (`employeeRequestDetail`):
/// an approval pool with nobody in it blocks on the route reason (or
/// the retained default); otherwise a retained team whose handlers have
/// no lead — or who do not include the assignee — blocks on the
/// retained reassignment copy; otherwise the retained row blocker.
pub fn blocked_reason(
    facts: &EmployeeRequestWorkFacts,
    access: &EmployeeRequestWorkAccess,
) -> Option<String> {
    if facts.state == "awaiting_approval" && access.approval_pool_empty {
        return Some(
            access
                .route_blocked_reason
                .clone()
                .unwrap_or_else(|| BLOCKED_APPROVER_UNAVAILABLE.to_owned()),
        );
    }
    if facts.team_id.is_some()
        && !facts.terminal()
        && !facts.editable()
        && facts.state != "awaiting_approval"
        && (!access.handlers_have_lead
            || (facts.assignee_user_id.is_some() && !access.handlers_contain_assignee))
    {
        return Some(BLOCKED_TEAM_UNAVAILABLE.to_owned());
    }
    facts.blocked_reason.clone()
}

/// Retained detail actions, in the retained push order.
pub fn detail_actions(
    facts: &EmployeeRequestWorkFacts,
    access: &EmployeeRequestWorkAccess,
) -> Vec<&'static str> {
    let mut actions = Vec::new();
    if access.own && facts.editable() {
        actions.extend(["edit", "submit", "cancel"]);
    }
    if access.own && facts.state == "blocked" {
        actions.push("cancel");
    }
    if access.approval {
        actions.extend(["approve", "return", "reject"]);
    }
    if access.member_is_lead
        && matches!(
            facts.state.as_str(),
            "queued" | "in_progress" | "waiting_requester"
        )
    {
        actions.push("assign");
    }
    if !facts.terminal() && !facts.editable() {
        actions.push("comment");
    }
    if access.assigned && facts.state == "queued" {
        actions.push("start");
    }
    if access.assigned && facts.state == "in_progress" {
        actions.extend(["ask", "resolve"]);
        if facts.kind == "purchase" {
            actions.push("link-order");
        }
    }
    if access.own && facts.state == "waiting_requester" {
        actions.push("reply");
    }
    if access.requester_is_actor && matches!(facts.state.as_str(), "resolved" | "fulfilled") {
        actions.extend(["confirm", "reopen"]);
    }
    if access.owner && !facts.terminal() && !facts.editable() {
        actions.push("repair");
    }
    if access.team && facts.kind == "service" && !facts.terminal() {
        actions.push("resource-request");
    }
    actions
}

fn approval_label(stage: Option<&str>) -> &'static str {
    match stage {
        Some("accounts_review") => "Accounting preparation",
        Some("accounts_approval") => "Accounting approval (Level 1–4)",
        _ => "Supervisor approval",
    }
}

pub fn responsible_queue(
    facts: &EmployeeRequestWorkFacts,
    access: &EmployeeRequestWorkAccess,
) -> String {
    if facts.state == "awaiting_approval" {
        return approval_label(access.approval_stage.as_deref()).to_owned();
    }
    if matches!(
        facts.state.as_str(),
        "waiting_requester" | "resolved" | "fulfilled"
    ) || facts.editable()
    {
        return "Requester".to_owned();
    }
    access
        .team_name
        .clone()
        .unwrap_or_else(|| "Service setup".to_owned())
}

pub fn next_action(
    facts: &EmployeeRequestWorkFacts,
    access: &EmployeeRequestWorkAccess,
    blocked: &Option<String>,
) -> String {
    if truthy(blocked) {
        return "Resolve routing issue".to_owned();
    }
    let text = match facts.state.as_str() {
        "awaiting_approval" => match access.approval_stage.as_deref() {
            Some("accounts_review") => "Prepare planned spending details",
            Some("accounts_approval") => "Approve planned spending before ordering",
            _ => "Review purpose and requested resources",
        },
        "queued" => {
            if facts.assignee_user_id.is_some() {
                "Start work"
            } else {
                "Assign a handler"
            }
        }
        "in_progress" => match facts.kind.as_str() {
            "purchase" => "Prepare the purchase order and record fulfillment",
            "equipment" => "Record the equipment handover",
            _ => "Resolve the issue",
        },
        "waiting_requester" => "Reply to the team",
        "resolved" | "fulfilled" => "Confirm completion or reopen",
        _ if facts.editable() => "Complete and submit your request",
        _ if facts.terminal() => "No further action",
        _ => "Resolve routing issue",
    };
    text.to_owned()
}

/// Epoch milliseconds for `Date.parse(needed_date + 'T23:59:59Z')`.
/// An absent, empty or malformed retained date (never produced by the
/// retained writers) maps to `None` where the TS value would be
/// `NaN`/unset for the native snapshot.
pub fn due_at_millis(needed_date: Option<&str>) -> Option<i64> {
    let due = needed_date.filter(|text| !text.is_empty())?;
    let chars: Vec<char> = due.chars().collect();
    if chars.len() != 10 || chars[4] != '-' || chars[7] != '-' {
        return None;
    }
    if chars
        .iter()
        .enumerate()
        .any(|(index, c)| !matches!(index, 4 | 7) && !c.is_ascii_digit())
    {
        return None;
    }
    let year: i64 = due[0..4].parse().ok()?;
    let month: i64 = due[5..7].parse().ok()?;
    let day: i64 = due[8..10].parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // Days-from-civil (Howard Hinnant), epoch 1970-01-01.
    let shifted_year = if month <= 2 { year - 1 } else { year };
    let era = if shifted_year >= 0 {
        shifted_year
    } else {
        shifted_year - 399
    } / 400;
    let year_of_era = shifted_year - era * 400;
    let month_prime = (month + 9) % 12;
    let day_of_year = (153 * month_prime + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    Some((days * 86_400 + 86_399) * 1_000)
}

/// Byte-exact Rust port of the retained per-row `employeeRequestWork`
/// mapping, including the routing-exception skip: a row with no
/// requested/assigned/approval/team relationship is published only
/// when a (truthy) blocker makes it a routing exception for its
/// owner. Actionability mirrors the retained rule (any action beyond
/// repair/resource-request/link-order/comment, or a blocked repair).
pub fn employee_request_work_item(
    facts: &EmployeeRequestWorkFacts,
    access: &EmployeeRequestWorkAccess,
) -> Option<EmployeeRequestWorkItem> {
    let blocked = blocked_reason(facts, access);
    if !access.own && !access.assigned && !access.approval && !access.team && !truthy(&blocked) {
        return None;
    }
    let terminal = facts.terminal();
    let actions = detail_actions(facts, access);
    let actionable = actions
        .iter()
        .any(|action| !NON_ACTIONABLE_ACTIONS.contains(action))
        || (truthy(&blocked) && actions.contains(&"repair"));
    let responsible = responsible_queue(facts, access);
    let next = next_action(facts, access, &blocked);
    let mut relationships = Vec::new();
    if access.own {
        relationships.push("requested");
    }
    if access.assigned {
        relationships.push("assigned");
    }
    if access.approval {
        relationships.push("approval");
    }
    if access.team {
        relationships.push("team");
    }
    Some(EmployeeRequestWorkItem {
        id: facts.id.clone(),
        work_type: work_type(&facts.kind),
        title: if facts.title.is_empty() {
            "Untitled request".to_owned()
        } else {
            facts.title.clone()
        },
        detail: next.clone(),
        href: format!("/requests/{}", facts.id),
        status: facts.state.clone(),
        updated_at: facts.updated_at,
        can_act: actionable,
        action_kind: if actions.contains(&"approve") && responsible != "Accounting preparation" {
            "approval"
        } else {
            "work"
        },
        queue: if terminal {
            EmployeeRequestWorkQueue::Completed
        } else if actionable {
            EmployeeRequestWorkQueue::Todo
        } else {
            EmployeeRequestWorkQueue::Waiting
        },
        responsible_queue: responsible,
        next_action: next,
        blocker: blocked,
        due_at: due_at_millis(facts.needed_date.as_deref()),
        relationships,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(state: &str) -> EmployeeRequestWorkFacts {
        EmployeeRequestWorkFacts {
            id: "request-1".into(),
            company_id: "company".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
            kind: "purchase".into(),
            category: "purchasing".into(),
            state: state.into(),
            title: "Cables".into(),
            needed_date: Some("2026-11-10".into()),
            blocked_reason: None,
            updated_at: 42,
            requester_user_id: "requester".into(),
            created_by: "creator".into(),
            team_id: Some("team-1".into()),
            assignee_user_id: Some("handler".into()),
            approval_json: "{\"decision\":\"pending\"}".into(),
        }
    }

    #[test]
    fn presentation_is_exact_for_an_approver_awaiting_decision() {
        let mut access = EmployeeRequestWorkAccess {
            approval: true,
            approval_stage: Some("accounts_approval".into()),
            ..Default::default()
        };
        let item = employee_request_work_item(&facts("awaiting_approval"), &access).unwrap();
        assert_eq!(item.id, "request-1");
        assert_eq!(item.work_type, "purchase_request");
        assert_eq!(item.title, "Cables");
        assert_eq!(item.detail, "Approve planned spending before ordering");
        assert_eq!(item.href, "/requests/request-1");
        assert_eq!(item.status, "awaiting_approval");
        assert_eq!(item.updated_at, 42);
        assert!(item.can_act);
        assert_eq!(item.action_kind, "approval");
        assert_eq!(item.queue, EmployeeRequestWorkQueue::Todo);
        assert_eq!(item.responsible_queue, "Accounting approval (Level 1–4)");
        assert_eq!(item.next_action, "Approve planned spending before ordering");
        assert_eq!(item.blocker, None);
        assert_eq!(item.due_at, Some(1_794_355_199_000));
        assert_eq!(item.relationships, ["approval"]);

        // The retained quirk: an approver in Accounting preparation is
        // still actionable, but the action kind stays plain work.
        access.approval_stage = Some("accounts_review".into());
        let item = employee_request_work_item(&facts("awaiting_approval"), &access).unwrap();
        assert_eq!(item.action_kind, "work");
        assert_eq!(item.responsible_queue, "Accounting preparation");
        assert_eq!(item.next_action, "Prepare planned spending details");
    }

    #[test]
    fn own_editable_and_assigned_work_are_actionable_in_their_queues() {
        let own = EmployeeRequestWorkAccess {
            own: true,
            ..Default::default()
        };
        let item = employee_request_work_item(&facts("draft"), &own).unwrap();
        assert!(item.can_act);
        assert_eq!(item.queue, EmployeeRequestWorkQueue::Todo);
        assert_eq!(item.responsible_queue, "Requester");
        assert_eq!(item.next_action, "Complete and submit your request");
        assert_eq!(item.relationships, ["requested"]);

        let mut assigned_facts = facts("in_progress");
        let handler = EmployeeRequestWorkAccess {
            assigned: true,
            team: true,
            handlers_have_lead: true,
            handlers_contain_assignee: true,
            team_name: Some("Facilities".into()),
            ..Default::default()
        };
        let item = employee_request_work_item(&assigned_facts, &handler).unwrap();
        assert!(item.can_act);
        assert_eq!(
            item.next_action,
            "Prepare the purchase order and record fulfillment"
        );
        assert_eq!(item.responsible_queue, "Facilities");
        assert_eq!(item.relationships, ["assigned", "team"]);

        assigned_facts.kind = "equipment".into();
        let item = employee_request_work_item(&assigned_facts, &handler).unwrap();
        assert_eq!(item.work_type, "equipment_request");
        assert_eq!(item.next_action, "Record the equipment handover");

        let queued = EmployeeRequestWorkAccess {
            team: true,
            member_is_lead: true,
            handlers_have_lead: true,
            ..Default::default()
        };
        let mut queued_facts = facts("queued");
        queued_facts.kind = "service".into();
        queued_facts.assignee_user_id = None;
        let item = employee_request_work_item(&queued_facts, &queued).unwrap();
        assert_eq!(item.work_type, "service_request");
        assert_eq!(item.next_action, "Assign a handler");
        assert_eq!(item.responsible_queue, "Service setup");
        assert!(item.can_act);
    }

    #[test]
    fn rows_without_a_relationship_are_skipped_unless_blocked() {
        // Stranger facts: no relationship and no blocker -> backfill skip.
        let mut stranger_facts = facts("queued");
        stranger_facts.team_id = None;
        assert!(employee_request_work_item(&stranger_facts, &Default::default()).is_none());

        // Owner routing exception: only the retained row blocker, but a
        // blocked repair makes the row actionable for the owner.
        let mut blocked_facts = facts("queued");
        blocked_facts.blocked_reason = Some("No handler coverage".into());
        let owner = EmployeeRequestWorkAccess {
            owner: true,
            handlers_have_lead: true,
            handlers_contain_assignee: true,
            ..Default::default()
        };
        let item = employee_request_work_item(&blocked_facts, &owner).unwrap();
        assert!(item.can_act);
        assert_eq!(item.queue, EmployeeRequestWorkQueue::Todo);
        assert_eq!(item.blocker.as_deref(), Some("No handler coverage"));
        assert_eq!(item.next_action, "Resolve routing issue");
        assert!(item.relationships.is_empty());

        // An empty-string retained blocker is falsy in the retained
        // skip/next-action checks, even though it is preserved verbatim.
        let mut empty_blocked = facts("queued");
        empty_blocked.blocked_reason = Some(String::new());
        let no_relationship = EmployeeRequestWorkAccess {
            handlers_have_lead: true,
            handlers_contain_assignee: true,
            ..Default::default()
        };
        assert!(employee_request_work_item(&empty_blocked, &no_relationship).is_none());
        let own = EmployeeRequestWorkAccess {
            own: true,
            handlers_have_lead: true,
            handlers_contain_assignee: true,
            ..Default::default()
        };
        let item = employee_request_work_item(&empty_blocked, &own).unwrap();
        assert_eq!(item.blocker, Some(String::new()));
        assert_eq!(item.next_action, "Start work");
    }

    #[test]
    fn derived_blockers_follow_the_retained_priority() {
        // Approval pool empty: default copy, or the route's own reason.
        let mut access = EmployeeRequestWorkAccess {
            owner: true,
            approval_pool_empty: true,
            ..Default::default()
        };
        let item = employee_request_work_item(&facts("awaiting_approval"), &access).unwrap();
        assert_eq!(item.blocker.as_deref(), Some(BLOCKED_APPROVER_UNAVAILABLE));
        assert_eq!(item.next_action, "Resolve routing issue");
        assert_eq!(item.responsible_queue, "Supervisor approval");
        assert!(item.can_act);

        access.route_blocked_reason = Some("Route suspended".into());
        let item = employee_request_work_item(&facts("awaiting_approval"), &access).unwrap();
        assert_eq!(item.blocker.as_deref(), Some("Route suspended"));

        // Team without a lead: retained reassignment copy wins over the
        // row blocker, and the team member still sees the row.
        let mut team_facts = facts("in_progress");
        team_facts.blocked_reason = Some("Row copy".into());
        let team_access = EmployeeRequestWorkAccess {
            team: true,
            ..Default::default()
        };
        let item = employee_request_work_item(&team_facts, &team_access).unwrap();
        assert_eq!(item.blocker.as_deref(), Some(BLOCKED_TEAM_UNAVAILABLE));
        assert_eq!(item.queue, EmployeeRequestWorkQueue::Waiting);
        assert!(!item.can_act);
    }

    #[test]
    fn terminal_waiting_and_resolved_presentations_match_the_retained_mapper() {
        let own = EmployeeRequestWorkAccess {
            own: true,
            handlers_have_lead: true,
            handlers_contain_assignee: true,
            ..Default::default()
        };
        let item = employee_request_work_item(&facts("closed"), &own).unwrap();
        assert_eq!(item.queue, EmployeeRequestWorkQueue::Completed);
        assert!(!item.can_act);
        assert_eq!(item.next_action, "No further action");

        let item = employee_request_work_item(&facts("waiting_requester"), &own).unwrap();
        assert!(item.can_act);
        assert_eq!(item.responsible_queue, "Requester");
        assert_eq!(item.next_action, "Reply to the team");

        let requester = EmployeeRequestWorkAccess {
            own: true,
            requester_is_actor: true,
            handlers_have_lead: true,
            handlers_contain_assignee: true,
            ..Default::default()
        };
        let item = employee_request_work_item(&facts("resolved"), &requester).unwrap();
        assert!(item.can_act);
        assert_eq!(item.next_action, "Confirm completion or reopen");
        assert_eq!(item.responsible_queue, "Requester");
    }

    #[test]
    fn type_title_and_due_date_edges_match_the_retained_mapper() {
        assert_eq!(work_type("service"), "service_request");
        assert_eq!(work_type("equipment"), "equipment_request");
        assert_eq!(work_type("purchase"), "purchase_request");
        assert_eq!(work_type("other"), "purchase_request");

        assert_eq!(due_at_millis(Some("1970-01-01")), Some(86_399_000));
        assert_eq!(due_at_millis(Some("2026-11-10")), Some(1_794_355_199_000));
        assert_eq!(due_at_millis(None), None);
        assert_eq!(due_at_millis(Some("")), None);
        assert_eq!(due_at_millis(Some("2026-13-01")), None);
        assert_eq!(due_at_millis(Some("10/11/2026")), None);
        assert_eq!(due_at_millis(Some("2026-1\u{00e9}-10")), None);
        assert_eq!(due_at_millis(Some("\u{1f600}026-11-10")), None);

        let mut untitled = facts("draft");
        untitled.title = String::new();
        let own = EmployeeRequestWorkAccess {
            own: true,
            ..Default::default()
        };
        let item = employee_request_work_item(&untitled, &own).unwrap();
        assert_eq!(item.title, "Untitled request");
    }

    #[test]
    fn repetitive_comment_and_repair_actions_alone_are_not_actionable() {
        // Team member on a service row: comment + resource-request only.
        let mut service = facts("queued");
        service.kind = "service".into();
        let member = EmployeeRequestWorkAccess {
            team: true,
            handlers_have_lead: true,
            handlers_contain_assignee: true,
            ..Default::default()
        };
        let actions = detail_actions(&service, &member);
        assert_eq!(actions, ["comment", "resource-request"]);
        let item = employee_request_work_item(&service, &member).unwrap();
        assert!(!item.can_act);
        assert_eq!(item.queue, EmployeeRequestWorkQueue::Waiting);
        assert_eq!(item.relationships, ["team"]);
    }
}
