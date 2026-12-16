//! Pure Records facts for the Work review detail ports
//! (`requestDetail` / `taskDetail` in the retained Work Projection
//! `getWorkReview`), mirroring the work-projection domain fact shapes
//! field-for-field so composition can adapt them 1:1 onto
//! `WorkIntakeReviewBackend::request_detail` / `task_detail`.
//!
//! Request derivations reuse the retained `employeeRequestDetail`
//! policy in [`super::employee_request_work`] (`blocked_reason`,
//! `detail_actions`, `responsible_queue`, `next_action`); visibility
//! itself (`requestAccess`) is decided by the composition binding on
//! the same connection and arrives here as
//! [`EmployeeRequestWorkAccess`], exactly as for the work facts.
//!
//! Task derivations mirror the retained `taskWorkState`
//! (`modules/operations/server/src/application/staff-tasks.ts`):
//! the approval view and the start/completion route blocked reasons
//! are Workflow-owned caller facts; `manage`/`assigned` are the
//! retained same-person derivations (`canConfigureTask`,
//! assignee-or-active-delegate), resolved by the adapter's SQL so no
//! identity aliasing is re-decided here.
use crate::domain::employee_request_source::EmployeeRequestRow;
use crate::domain::employee_request_work::{
    EmployeeRequestWorkAccess, EmployeeRequestWorkFacts, blocked_reason, detail_actions,
    next_action, responsible_queue,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

pub const CONTRACT_VERSION: &str = "records.work-review-detail.v1";

fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "REQUEST_SOURCE_INVALID",
        "The request source is not available.",
    )
}

fn task_state_invalid() -> BusinessError {
    BusinessError::invalid("TASK_STATE_INVALID", "The task approval route is invalid.")
}

/// One evidence attachment row across the detail ports, mirroring the
/// work-projection `AttachmentFact` field-for-field. Request/task
/// reads carry no attachment-set facts, so `set_id`/`preview_available`
/// stay `None`/`false` (the retained review evidence mapping for these
/// kinds reads only id/name/media/bytes).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AttachmentFacts {
    pub id: String,
    pub original_name: String,
    pub media_type: Option<String>,
    pub bytes: i64,
    pub set_id: Option<String>,
    pub preview_available: bool,
}

/// One requested line of the employee-request detail, mirroring the
/// work-projection `RequestItemFact`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RequestItemFacts {
    pub description: String,
    pub quantity: String,
    pub unit: Option<String>,
    pub estimated_cost: Option<String>,
}

/// The retained `employee_requests` row for the review detail: the
/// validated source row plus the two detail-only columns
/// (`description`, `impact`) the shared source read does not carry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestDetailRow {
    pub source: EmployeeRequestRow,
    pub description: String,
    pub impact: String,
}

impl RequestDetailRow {
    pub fn work_facts(&self) -> EmployeeRequestWorkFacts {
        EmployeeRequestWorkFacts::from_row(&self.source)
    }
}

/// Parse the retained `items_json` document exactly as the review
/// assembly consumes it: description defaults to empty, quantity is
/// the stored string (numbers take JS `String(...)` form), unit and
/// estimated cost are optional text. A non-array document or a
/// non-object line fails closed as `REQUEST_SOURCE_INVALID` (the
/// row-shape validation has already proven the array).
pub fn request_items(items_json: &str) -> Result<Vec<RequestItemFacts>, BusinessError> {
    let value: serde_json::Value =
        serde_json::from_str(items_json).map_err(|_| source_invalid())?;
    let Some(items) = value.as_array() else {
        return Err(source_invalid());
    };
    let text = |item: &serde_json::Value, key: &str| -> Option<String> {
        match item.get(key) {
            Some(serde_json::Value::String(text)) if !text.is_empty() => Some(text.clone()),
            Some(serde_json::Value::String(_)) => None,
            Some(serde_json::Value::Number(number)) => Some(number.to_string()),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        if !item.is_object() {
            return Err(source_invalid());
        }
        out.push(RequestItemFacts {
            description: text(item, "description").unwrap_or_default(),
            quantity: text(item, "quantity").unwrap_or_default(),
            unit: text(item, "unit"),
            estimated_cost: text(item, "estimatedCost"),
        });
    }
    Ok(out)
}

/// `requestDetail` facts read by the Work review assembly, mirroring
/// the work-projection `RequestDetailFact` field-for-field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestDetailFacts {
    pub kind: String,
    pub title: String,
    pub requester_user_id: String,
    pub state: String,
    pub version: i64,
    pub description: String,
    pub impact: String,
    pub needed_date: Option<String>,
    pub currency: String,
    pub blocked_reason: Option<String>,
    pub responsible_queue: String,
    pub next_action: String,
    pub items: Vec<RequestItemFacts>,
    pub attachments: Vec<AttachmentFacts>,
    pub actions: Vec<String>,
    pub approval_json: String,
}

/// Map one validated row plus the caller's `requestAccess` facts and
/// evidence attachments onto the review detail facts, applying the
/// retained blocker/actions/responsible/next derivations verbatim.
pub fn request_detail(
    row: &RequestDetailRow,
    access: &EmployeeRequestWorkAccess,
    attachments: Vec<AttachmentFacts>,
) -> Result<RequestDetailFacts, BusinessError> {
    let facts = row.work_facts();
    let blocked = blocked_reason(&facts, access);
    let responsible = responsible_queue(&facts, access);
    let next = next_action(&facts, access, &blocked);
    Ok(RequestDetailFacts {
        kind: row.source.kind.clone(),
        title: row.source.title.clone(),
        requester_user_id: row.source.requester_user_id.clone(),
        state: row.source.state.clone(),
        version: row.source.version,
        description: row.description.clone(),
        impact: row.impact.clone(),
        needed_date: row.source.needed_date.clone(),
        currency: row.source.currency.clone(),
        blocked_reason: blocked,
        responsible_queue: responsible,
        next_action: next,
        items: request_items(&row.source.items_json)?,
        attachments,
        actions: detail_actions(&facts, access)
            .into_iter()
            .map(str::to_owned)
            .collect(),
        approval_json: row.source.approval_json.clone(),
    })
}

/// One `ApprovalView` step, mirroring the work-projection
/// `ApprovalStepFact`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ApprovalStepFacts {
    pub stage: Option<String>,
    pub authority: String,
    pub approver_name: Option<String>,
    pub state: String,
    pub ordinal: i64,
}

/// The Workflow approval projection carried by the task detail,
/// mirroring the work-projection `ApprovalViewFact`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ApprovalViewFacts {
    pub steps: Vec<ApprovalStepFacts>,
    pub blocked_reason: Option<String>,
    pub current_approver_name: Option<String>,
    pub current_approver_ordinal: Option<i64>,
}

/// Caller-supplied Workflow facts for the task detail: the approval
/// view (when any), whether the actor may decide it, and the
/// start/completion route blocked reasons from the retained
/// `taskRoute` read. `None` reasons mean no route block was reported.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TaskApprovalFacts {
    pub view: Option<ApprovalViewFacts>,
    pub can_decide: bool,
    pub blocked_reason: Option<String>,
    pub start_route_blocked: Option<String>,
    pub completion_route_blocked: Option<String>,
}

/// The retained same-person access derivations for one actor/task:
/// `manage` is `canConfigureTask` (creator or project owner),
/// `assigned` is assignee-or-active-delegate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TaskDetailAccess {
    pub manage: bool,
    pub assigned: bool,
}

/// The retained `staff_tasks` row facts the review detail reads,
/// including the joined project title and display names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskDetailRow {
    pub title: String,
    pub creator_name: String,
    pub state: String,
    pub version: i64,
    pub description: String,
    pub assignee_name: String,
    pub project_title: Option<String>,
    pub completion_note: String,
    pub blocked_reason: Option<String>,
    pub start_approvers_json: String,
    pub completion_approvers_json: String,
    pub template_id: Option<String>,
    pub schedule_id: Option<String>,
}

impl TaskDetailRow {
    fn approvers(&self) -> Result<(Vec<String>, Vec<String>), BusinessError> {
        let start: Vec<String> =
            serde_json::from_str(&self.start_approvers_json).map_err(|_| task_state_invalid())?;
        let completion: Vec<String> = serde_json::from_str(&self.completion_approvers_json)
            .map_err(|_| task_state_invalid())?;
        Ok((start, completion))
    }

    /// Retained `isOrdinaryTask`: no template, no schedule and no
    /// approval route on either phase.
    fn is_ordinary(&self) -> Result<bool, BusinessError> {
        let (start, completion) = self.approvers()?;
        Ok(self.template_id.is_none()
            && self.schedule_id.is_none()
            && start.is_empty()
            && completion.is_empty())
    }

    fn terminal(&self) -> bool {
        matches!(self.state.as_str(), "completed" | "cancelled")
    }
}

/// `taskDetail` facts read by the Work review assembly, mirroring
/// the work-projection `TaskDetailFact` field-for-field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskDetailFacts {
    pub title: String,
    pub creator_name: String,
    pub state: String,
    pub version: i64,
    pub description: String,
    pub assignee_name: String,
    pub project_title: Option<String>,
    pub completion_note: Option<String>,
    pub attachments: Vec<AttachmentFacts>,
    pub approval: Option<ApprovalViewFacts>,
    pub permitted_actions: Vec<String>,
    pub blocked_reason: Option<String>,
}

/// Map one visible task row plus caller access/Workflow facts onto
/// the review detail facts, applying the retained `taskWorkState`
/// derivation verbatim: approval blocker first, then the retained
/// row blocker, then (for non-terminal tasks) the start/completion
/// route blockers in phase order; permitted actions in the retained
/// push order.
pub fn task_detail(
    row: &TaskDetailRow,
    access: TaskDetailAccess,
    approval: TaskApprovalFacts,
    attachments: Vec<AttachmentFacts>,
) -> Result<TaskDetailFacts, BusinessError> {
    let mut blocked = approval
        .blocked_reason
        .clone()
        .or_else(|| row.blocked_reason.clone());
    if !row.terminal() {
        let phases: Vec<Option<String>> = match row.state.as_str() {
            "draft" => vec![
                approval.start_route_blocked.clone(),
                approval.completion_route_blocked.clone(),
            ],
            "ready" | "in_progress" | "rework" | "start_approval" => {
                vec![approval.completion_route_blocked.clone()]
            }
            _ => vec![],
        };
        for phase in phases {
            if blocked.is_none() {
                blocked = phase;
            }
        }
    }
    let ordinary = row.is_ordinary()?;
    let has_blocker = blocked.is_some();
    let manage = access.manage;
    let assigned = access.assigned;
    let mut actions = Vec::new();
    if assigned && row.state == "ready" && ordinary && !has_blocker {
        actions.push("complete".to_owned());
    }
    if manage && row.state == "draft" {
        actions.push("edit".to_owned());
        if !has_blocker {
            actions.push("submit".to_owned());
        }
    }
    if manage && !row.terminal() {
        actions.push("revise".to_owned());
        actions.push("cancel".to_owned());
    }
    if manage && !row.terminal() {
        actions.push("delegate".to_owned());
    }
    if assigned && row.state == "ready" && !has_blocker {
        actions.push("start".to_owned());
    }
    if assigned && matches!(row.state.as_str(), "in_progress" | "rework") {
        actions.push("save-progress".to_owned());
        if !has_blocker {
            actions.push("complete".to_owned());
        }
    }
    if approval.can_decide {
        actions.push("approve".to_owned());
        actions.push("reject".to_owned());
    }
    Ok(TaskDetailFacts {
        title: row.title.clone(),
        creator_name: row.creator_name.clone(),
        state: row.state.clone(),
        version: row.version,
        description: row.description.clone(),
        assignee_name: row.assignee_name.clone(),
        project_title: row.project_title.clone(),
        completion_note: (!row.completion_note.is_empty()).then(|| row.completion_note.clone()),
        attachments,
        approval: approval.view,
        permitted_actions: actions,
        blocked_reason: blocked,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::employee_request_source::EmployeeRequestRow;

    fn request_row() -> RequestDetailRow {
        RequestDetailRow {
            source: EmployeeRequestRow {
                id: "req-1".into(),
                company_id: "company".into(),
                branch_id: Some("branch-1".into()),
                department_id: Some("dept-1".into()),
                kind: "purchase".into(),
                category: "purchasing".into(),
                state: "awaiting_approval".into(),
                version: 3,
                evidence_version: 1,
                items_json: "[{\"description\":\"Cable\",\"quantity\":\"2\",\"unit\":\"each\",\"estimatedCost\":\"4500\"},{\"quantity\":3}]".into(),
                approval_json: "{\"decision\":\"pending\"}".into(),
                title: "Cables".into(),
                currency: "THB".into(),
                requester_user_id: "requester-1".into(),
                created_by: "creator-1".into(),
                team_id: None,
                assignee_user_id: None,
                purchase_order_id: None,
                updated_at: 111,
                needed_date: Some("2026-11-10".into()),
                blocked_reason: None,
            },
            description: "Need cables".into(),
            impact: "urgent".into(),
        }
    }

    fn task_row(state: &str) -> TaskDetailRow {
        TaskDetailRow {
            title: "Fix pump".into(),
            creator_name: "Creator One".into(),
            state: state.into(),
            version: 2,
            description: "Desc".into(),
            assignee_name: "Assignee One".into(),
            project_title: None,
            completion_note: String::new(),
            blocked_reason: None,
            start_approvers_json: "[]".into(),
            completion_approvers_json: "[]".into(),
            template_id: None,
            schedule_id: None,
        }
    }

    #[test]
    fn request_items_parse_retained_shape() {
        let items = request_items(&request_row().source.items_json).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].description, "Cable");
        assert_eq!(items[0].quantity, "2");
        assert_eq!(items[0].unit.as_deref(), Some("each"));
        assert_eq!(items[0].estimated_cost.as_deref(), Some("4500"));
        assert_eq!(items[1].description, "");
        assert_eq!(items[1].quantity, "3");
        assert_eq!(items[1].unit, None);
        assert_eq!(items[1].estimated_cost, None);
        assert_eq!(
            request_items("{}").unwrap_err().code,
            "REQUEST_SOURCE_INVALID"
        );
        assert_eq!(
            request_items("[1]").unwrap_err().code,
            "REQUEST_SOURCE_INVALID"
        );
    }

    #[test]
    fn request_detail_derives_blocker_actions_and_queues() {
        let access = EmployeeRequestWorkAccess {
            approval_pool_empty: true,
            approval_stage: Some("accounts_review".into()),
            ..Default::default()
        };
        let detail = request_detail(&request_row(), &access, vec![]).unwrap();
        assert_eq!(detail.kind, "purchase");
        assert_eq!(detail.version, 3);
        assert_eq!(detail.description, "Need cables");
        assert_eq!(detail.impact, "urgent");
        assert_eq!(
            detail.blocked_reason.as_deref(),
            Some(crate::domain::employee_request_work::BLOCKED_APPROVER_UNAVAILABLE)
        );
        assert_eq!(detail.responsible_queue, "Accounting preparation");
        assert_eq!(detail.next_action, "Resolve routing issue");
        assert!(detail.actions.contains(&"comment".to_owned()));
        assert_eq!(detail.items.len(), 2);
    }

    #[test]
    fn task_detail_ready_assigned_ordinary_actions() {
        let detail = task_detail(
            &task_row("ready"),
            TaskDetailAccess {
                manage: false,
                assigned: true,
            },
            TaskApprovalFacts::default(),
            vec![],
        )
        .unwrap();
        assert_eq!(detail.permitted_actions, ["complete", "start"]);
        assert_eq!(detail.blocked_reason, None);
        assert_eq!(detail.completion_note, None);
    }

    #[test]
    fn task_detail_draft_route_blocker_suppresses_submit() {
        let approval = TaskApprovalFacts {
            start_route_blocked: Some("Start approver unavailable".into()),
            ..Default::default()
        };
        let detail = task_detail(
            &task_row("draft"),
            TaskDetailAccess {
                manage: true,
                assigned: false,
            },
            approval,
            vec![],
        )
        .unwrap();
        assert_eq!(
            detail.blocked_reason.as_deref(),
            Some("Start approver unavailable")
        );
        assert_eq!(
            detail.permitted_actions,
            ["edit", "revise", "cancel", "delegate"]
        );
    }

    #[test]
    fn task_detail_approval_blocker_precedes_row_and_route() {
        let mut row = task_row("in_progress");
        row.blocked_reason = Some("Row blocker".into());
        let approval = TaskApprovalFacts {
            blocked_reason: Some("Approval blocker".into()),
            completion_route_blocked: Some("Route blocker".into()),
            can_decide: true,
            ..Default::default()
        };
        let detail = task_detail(
            &row,
            TaskDetailAccess {
                manage: false,
                assigned: true,
            },
            approval,
            vec![],
        )
        .unwrap();
        assert_eq!(detail.blocked_reason.as_deref(), Some("Approval blocker"));
        assert_eq!(
            detail.permitted_actions,
            ["save-progress", "approve", "reject"]
        );
    }

    #[test]
    fn task_detail_terminal_never_routes() {
        let approval = TaskApprovalFacts {
            completion_route_blocked: Some("Route blocker".into()),
            ..Default::default()
        };
        let detail = task_detail(
            &task_row("completed"),
            TaskDetailAccess {
                manage: true,
                assigned: true,
            },
            approval,
            vec![],
        )
        .unwrap();
        assert_eq!(detail.blocked_reason, None);
        assert!(detail.permitted_actions.is_empty());
    }

    #[test]
    fn task_detail_malformed_route_json_fails_closed() {
        let mut row = task_row("ready");
        row.start_approvers_json = "not-json".into();
        assert_eq!(
            task_detail(
                &row,
                TaskDetailAccess::default(),
                TaskApprovalFacts::default(),
                vec![]
            )
            .unwrap_err()
            .code,
            "TASK_STATE_INVALID"
        );
    }
}
