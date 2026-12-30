//! Native Work Projection snapshot source adapters.
//!
//! Owner crates already produce their bounded work-item facts. These mappings
//! only translate the existing public owner contracts into the shared
//! availability fact; they perform no SQL, authority or command work.

use crate::domain::work_card_availability::{WorkItemFact, WorkItemPresentation, WorkQueue};
use erpx_benefits_server::public::workspace::BenefitElectionRow;
use erpx_collaboration_server::public::collaboration_work::ActionWork;
use erpx_customer_authority_server::public::access::AccessBindingRow;
use erpx_customer_authority_server::public::duplicates::DuplicateReviewRow;
use erpx_customer_authority_server::public::identity::IdentityChangeRow;
use erpx_field_service_server::public::field_financial_work::{
    FieldFinancialWorkActor, FieldFinancialWorkRow, field_financial_work_item,
};
use erpx_field_service_server::public::work::FieldServiceWorkItem;
use erpx_finance_server::public::finance_expansion_work::{
    FinanceExpansionWorkActor, FinanceExpansionWorkBundle, FinanceExpansionWorkPurchaseAccess,
    finance_expansion_work_items,
};
use erpx_finance_server::public::refund_work::{
    RefundSourcePurchaseFact, RefundWorkActor, RefundWorkRow, refund_work_item,
};
use erpx_finance_server::public::supplier_bill_work::{
    SupplierBillFlowFact, SupplierBillWorkActor, SupplierBillWorkRow, supplier_bill_work_item,
};
use erpx_learning_server::public::learning::AssignmentRow;
use erpx_maintenance_server::public::read::{
    MaintenancePlanRow, MaintenanceProjectionMode, MaintenanceWorkRow,
};
use erpx_marketing_server::public::lead_candidate::MarketingLeadCandidateRow;
use erpx_operations_server::public::field_exceptions::ExceptionWork;
use erpx_organization_server::public::company_business_acceptance_work::{
    CompanyBusinessAcceptanceWorkActor, CompanyBusinessAcceptanceWorkRow,
    company_business_acceptance_work_item,
};
use erpx_organization_server::public::department_override_work::{
    DepartmentOverrideWorkRow, department_override_work_item,
};
use erpx_organization_server::public::organization_nodes::{
    ChangeRow, NodeChangeState, WorkspaceChange,
};
use erpx_quality_server::public::quality_alert_queue::{AlertPhase, QualityAlertRow};
use erpx_quality_server::public::quality_read::{HoldStatus, InspectionResult, QualityHold};
use erpx_support_server::public::incident::IncidentWorkItem;
use erpx_support_server::public::session::SessionWorkItem;
use erpx_support_server::public::sla_policy_read::SlaPolicyWorkItem;
use erpx_support_server::public::ticket::TicketWorkItem;
use erpx_workflow_server::public::approval_oversight::ApprovalQueueRow;
use serde_json::Value as JsonValue;

fn queue(value: &str) -> WorkQueue {
    match value {
        "todo" => WorkQueue::Todo,
        "completed" => WorkQueue::Completed,
        _ => WorkQueue::Waiting,
    }
}

#[allow(clippy::too_many_arguments)]
fn item(
    prefix: &str,
    kind: &str,
    id: &str,
    href: &str,
    queue_value: &str,
    can_act: bool,
    updated_at: i64,
) -> WorkItemFact {
    WorkItemFact {
        category: None,
        setup_reason: None,
        id: format!("{prefix}:{id}"),
        kind: kind.to_owned(),
        queue: queue(queue_value),
        can_act: Some(can_act),
        action_kind: None,
        relationships: Vec::new(),
        updated_at,
        source_id: Some(id.to_owned()),
        presentation: None,
        href: if href.is_empty() {
            format!("/{prefix}/{id}")
        } else {
            href.to_owned()
        },
    }
}

pub fn support_ticket_items(items: &[TicketWorkItem]) -> Vec<WorkItemFact> {
    items
        .iter()
        .map(|value| {
            let mut fact = item(
                "support_ticket",
                "support_ticket",
                &value.id,
                &value.href,
                &value.queue,
                value.can_act,
                0,
            );
            fact.relationships = value.relationships.clone();
            fact
        })
        .collect()
}

pub fn support_incident_items(items: &[IncidentWorkItem]) -> Vec<WorkItemFact> {
    items
        .iter()
        .map(|value| {
            let mut fact = item(
                "support_incident",
                "support_incident",
                &value.id,
                &value.href,
                &value.queue,
                value.can_act,
                0,
            );
            fact.relationships = value.relationships.clone();
            fact
        })
        .collect()
}

pub fn support_session_items(items: &[SessionWorkItem]) -> Vec<WorkItemFact> {
    items
        .iter()
        .map(|value| {
            item(
                "support_session",
                "support_session",
                &value.id,
                &value.href,
                &value.queue,
                value.can_act,
                0,
            )
        })
        .collect()
}

/// One Support SLA breach-alert row, typed here because the Support owner
/// exposes the alert read only as JSON rows (`read_sla_alerts` /
/// `RD_SLA_ALERTS`); these are exactly the fields the retained
/// `supportAlertWorkItems` mapping reads.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SupportAlertWorkRow {
    pub id: String,
    pub title: String,
    pub breached_at: i64,
    pub detected_at: i64,
    pub acknowledged_by: Option<String>,
    pub acknowledged_at: Option<i64>,
    pub can_ack: i64,
    pub recipients: i64,
}

/// One bound support-alert read: the visible alert rows plus the
/// `support.sla` purchase settle-existing fact. `None` is disabled mode or
/// no purchase requirement, which the retained adapter leaves untouched.
/// Rows under a purchase without history never reach this struct — the
/// retained adapter returns an empty queue in that case.
pub struct SupportAlertWorkRows {
    pub rows: Vec<SupportAlertWorkRow>,
    pub settle_existing: Option<bool>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SupportAlertAuthority {
    pub can_read: bool,
    pub can_manage: bool,
}

/// Mirrors `supportAlertWork`: an unacknowledged alert is actionable only
/// for a `support.manage` actor the owner row marks `can_ack`, intersected
/// with settle-existing purchase authority (the retained adapter also
/// zeroes `can_ack` without it, netting the same team relationship).
pub fn support_alert_items(
    work: &SupportAlertWorkRows,
    authority: &SupportAlertAuthority,
) -> Vec<WorkItemFact> {
    if !authority.can_read {
        return Vec::new();
    }
    let settle_existing = work.settle_existing.unwrap_or(true);
    work.rows
        .iter()
        .map(|row| {
            let done = row
                .acknowledged_by
                .as_deref()
                .is_some_and(|value| !value.is_empty());
            let can_act = !done && authority.can_manage && settle_existing && row.can_ack > 0;
            WorkItemFact {
                category: None,
                setup_reason: None,
                id: format!("support_sla_alert:{}", row.id),
                kind: "support_sla_alert".into(),
                queue: if done {
                    WorkQueue::Completed
                } else if can_act {
                    WorkQueue::Todo
                } else {
                    WorkQueue::Waiting
                },
                can_act: Some(can_act),
                action_kind: Some("work".into()),
                relationships: vec![if can_act { "approval" } else { "team" }.to_owned()],
                updated_at: row.acknowledged_at.unwrap_or(row.detected_at),
                source_id: Some(row.id.clone()),
                presentation: Some(WorkItemPresentation {
                    title: format!("Target breached · {}", row.title),
                    detail: "Record who will follow up; the breach and ticket state are retained."
                        .into(),
                    status: if done {
                        "acknowledged".to_owned()
                    } else {
                        "open".to_owned()
                    },
                    due_at: Some(row.breached_at),
                    responsible_queue: "Eligible Support manager".into(),
                    next_action: if done {
                        "Follow the recorded recovery plan on the source case".into()
                    } else {
                        "Take responsibility and record the follow-up plan".into()
                    },
                    blocker: (!done && row.recipients == 0).then(|| {
                        "No eligible Support manager: administrator coverage is required".into()
                    }),
                }),
                href: "/support/sla".into(),
            }
        })
        .collect()
}

/// Mirrors `supportPolicyWork` facts: the Support owner already applies the
/// independent-reviewer, `support.manage` and purchase new-work gates in
/// its pure `work_items` mapping, so this translation only carries the
/// complete owner item into the shared fact.
pub fn support_policy_items(items: &[SlaPolicyWorkItem]) -> Vec<WorkItemFact> {
    items
        .iter()
        .map(|value| {
            let mut fact = item(
                "support_policy",
                &value.kind,
                &value.id,
                &value.href,
                &value.queue,
                value.can_act,
                value.updated_at,
            );
            fact.relationships = value.relationships.clone();
            fact.presentation = Some(WorkItemPresentation {
                title: value.title.clone(),
                detail: value.detail.clone(),
                status: value.status.clone(),
                due_at: None,
                responsible_queue: value.responsible_queue.clone(),
                next_action: value.next_action.clone(),
                blocker: value.blocker.clone(),
            });
            fact
        })
        .collect()
}

pub fn field_service_items(items: &[FieldServiceWorkItem]) -> Vec<WorkItemFact> {
    items
        .iter()
        .map(|value| {
            let mut fact = item(
                "field_service",
                &value.kind,
                &value.id,
                &value.href,
                &value.queue,
                value.can_act,
                value.updated_at,
            );
            fact.relationships = value.relationships.clone();
            fact
        })
        .collect()
}

pub fn approval_items(rows: &[ApprovalQueueRow]) -> Vec<WorkItemFact> {
    rows.iter()
        .map(|row| {
            let mut fact = item(
                "workflow_approval",
                &row.record_type,
                &row.id,
                "",
                if matches!(row.state.as_str(), "pending" | "open") {
                    "todo"
                } else {
                    "waiting"
                },
                matches!(row.state.as_str(), "pending" | "open"),
                row.created_at,
            );
            fact.source_id = Some(row.record_id.clone());
            fact.action_kind = Some("approval".into());
            fact.relationships = vec!["approval".into()];
            fact
        })
        .collect()
}

/// Mirrors `operationsExceptionWork`: the owner row already carries the
/// retained title/detail/status/due/responsible/next-action presentation,
/// and the retained href is `/operations/{id}`.
pub fn operation_exception_items(items: &[ExceptionWork]) -> Vec<WorkItemFact> {
    items
        .iter()
        .map(|value| {
            let mut fact = item(
                "operations_exception",
                value.kind,
                &value.id,
                &format!("/operations/{}", value.id),
                value.queue,
                value.can_act,
                value.updated_at,
            );
            fact.relationships = value
                .relationships
                .iter()
                .map(|v| (*v).to_owned())
                .collect();
            fact.presentation = Some(WorkItemPresentation {
                title: value.title.clone(),
                detail: value.detail.clone(),
                status: value.status.clone(),
                due_at: (value.due_at != 0).then_some(value.due_at),
                responsible_queue: value.responsible_queue.to_owned(),
                next_action: value.next_action.to_owned(),
                blocker: None,
            });
            fact
        })
        .collect()
}

/// Mirrors `collaborationActionWork`: the owner row already carries the
/// retained presentation, and the retained item has no `actionKind` — the
/// display next-action belongs in presentation, never in `action_kind`.
pub fn collaboration_action_items(items: &[ActionWork]) -> Vec<WorkItemFact> {
    items
        .iter()
        .map(|value| {
            let mut fact = item(
                "collaboration_action",
                value.kind,
                &value.id,
                value.href,
                value.queue,
                value.can_act,
                value.updated_at,
            );
            fact.relationships = value
                .relationships
                .iter()
                .map(|v| (*v).to_owned())
                .collect();
            fact.presentation = Some(WorkItemPresentation {
                title: value.title.clone(),
                detail: value.detail.clone(),
                status: value.status.clone(),
                due_at: (value.due_at != 0).then_some(value.due_at),
                responsible_queue: value.responsible_queue.to_owned(),
                next_action: value.next_action.to_owned(),
                blocker: value.blocker.map(str::to_owned),
            });
            fact
        })
        .collect()
}

fn json_work_items(values: &[serde_json::Value], prefix: &str) -> Vec<WorkItemFact> {
    values
        .iter()
        .filter_map(|value| {
            let id = value.get("id")?.as_str()?;
            let kind = value.get("type")?.as_str()?;
            let queue_value = value.get("queue")?.as_str()?;
            let can_act = value.get("canAct")?.as_bool()?;
            let updated_at = value.get("updatedAt")?.as_i64()?;
            let href = value.get("href").and_then(|v| v.as_str()).unwrap_or("");
            let mut fact = item(prefix, kind, id, href, queue_value, can_act, updated_at);
            if let Some(action) = value.get("actionKind").and_then(|v| v.as_str()) {
                fact.action_kind = Some(action.to_owned());
            }
            if let Some(relationships) = value.get("relationships").and_then(|v| v.as_array()) {
                fact.relationships = relationships
                    .iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect();
            }
            Some(fact)
        })
        .collect()
}

pub fn field_financial_items(values: &[serde_json::Value]) -> Vec<WorkItemFact> {
    json_work_items(values, "field_financial")
}

pub fn customer_access_json_items(values: &[serde_json::Value]) -> Vec<WorkItemFact> {
    json_work_items(values, "customer_access")
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectedWorkRow {
    pub id: String,
    pub source_type: String,
    pub source_id: String,
    pub queue: String,
    pub updated_at: i64,
}

/// Maps the Workflow read-model rows without re-deriving their queue.
pub fn projected_work_items(rows: &[ProjectedWorkRow]) -> Vec<WorkItemFact> {
    rows.iter()
        .map(|row| WorkItemFact {
            category: None,
            setup_reason: None,
            id: format!("projected:{}", row.id),
            kind: row.source_type.clone(),
            queue: queue(&row.queue),
            can_act: None,
            action_kind: None,
            relationships: Vec::new(),
            updated_at: row.updated_at,
            source_id: Some(row.source_id.clone()),
            presentation: None,
            href: format!("/work/{}", row.id),
        })
        .collect()
}

pub fn maintenance_items(
    rows: &[MaintenanceWorkRow],
    actor_user_id: &str,
    can_review: bool,
    mode: MaintenanceProjectionMode,
) -> Vec<WorkItemFact> {
    if !mode.history {
        return Vec::new();
    }
    rows.iter()
        .map(|row| {
            let terminal = matches!(row.status.as_str(), "completed" | "cancelled");
            let manage = can_review && row.can_review > 0;
            let own = row.owner_id == actor_user_id && row.owner_eligible > 0;
            let can_act = !terminal && (own || manage) && mode.settle_existing;
            let relationships = if row.owner_id == actor_user_id {
                vec!["assigned".to_owned()]
            } else if row.created_by == actor_user_id {
                vec!["requested".to_owned()]
            } else {
                vec!["team".to_owned()]
            };
            WorkItemFact {
            category: None,
            setup_reason: None,
                id: format!("maintenance:{}", row.id),
                kind: "maintenance_work".into(),
                queue: if terminal {
                    WorkQueue::Completed
                } else if !mode.settle_existing {
                    WorkQueue::Waiting
                } else if can_act {
                    WorkQueue::Todo
                } else {
                    WorkQueue::Waiting
                },
                can_act: Some(can_act),
                action_kind: None,
                relationships,
                updated_at: row.updated_at,
                source_id: Some(row.id.clone()),
                presentation: Some(WorkItemPresentation {
                    title: format!("{} · {}", row.asset_code, row.title),
                    detail: format!("{} · {} priority", row.asset_name, row.priority),
                    status: row.status.clone(),
                    due_at: row.scheduled_at.filter(|value| *value != 0),
                    responsible_queue: "Assigned maintenance owner".into(),
                    next_action: match row.status.as_str() {
                        "blocked" => "Resolve blocker and resume",
                        "in_progress" => "Record completion evidence",
                        _ => "Schedule or start work",
                    }.into(),
                    blocker: if row.owner_eligible > 0 {
                        row.blocked_reason.clone()
                    } else {
                        Some("Assigned maintenance owner is no longer eligible; reviewer reassignment is required".into())
                    },
                }),
                href: format!("/maintenance/{}", row.id),
            }
        })
        .collect()
}

pub fn preventive_plan_items(
    rows: &[MaintenancePlanRow],
    actor_user_id: &str,
    can_write: bool,
    can_review: bool,
    now: i64,
    mode: MaintenanceProjectionMode,
) -> Vec<WorkItemFact> {
    if !mode.history {
        return Vec::new();
    }
    rows.iter()
        .map(|row| {
            let terminal = row.status == "cancelled";
            let own = row.owner_id == actor_user_id && row.owner_eligible > 0;
            let due = row.next_due_at
                <= now.saturating_add(i64::from(row.lead_days).saturating_mul(86_400_000));
            let can_act = can_write
                && mode.new_work
                && !terminal
                && if matches!(row.status.as_str(), "draft" | "paused") {
                    can_review && row.edited_by != actor_user_id
                } else {
                    row.status == "active" && due && (own || can_review)
                };
            let relationships = if row.owner_id == actor_user_id {
                vec!["assigned".to_owned()]
            } else if row.created_by == actor_user_id {
                vec!["requested".to_owned()]
            } else {
                vec!["team".to_owned()]
            };
            WorkItemFact {
            category: None,
            setup_reason: None,
                id: format!("maintenance_plan:{}", row.id),
                kind: "maintenance_plan".into(),
                queue: if terminal {
                    WorkQueue::Completed
                } else if can_act {
                    WorkQueue::Todo
                } else {
                    WorkQueue::Waiting
                },
                can_act: Some(can_act),
                action_kind: None,
                relationships,
                updated_at: row.updated_at,
                source_id: Some(row.id.clone()),
                presentation: Some(WorkItemPresentation {
                    title: format!("{} · {}", row.asset_code, row.title),
                    detail: format!("Preventive · every {} days · {}", row.interval_days, row.time_zone),
                    status: row.status.clone(),
                    due_at: Some(row.next_due_at),
                    responsible_queue: "Preventive maintenance owner".into(),
                    next_action: match row.status.as_str() {
                        "active" => "Generate due work",
                        "cancelled" => "No further action",
                        _ => "Review and activate preventive plan",
                    }.into(),
                    blocker: (row.owner_eligible == 0).then(|| {
                        "Assigned maintenance owner is no longer eligible; pause and reassign the plan".into()
                    }),
                }),
                href: format!("/maintenance/plans/{}", row.id),
            }
        })
        .collect()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalWorkRow {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub state: String,
    pub owner_id: String,
    pub updated_at: i64,
    /// Enforced-mode `filterLegalPurchasedWork` action fact for this row
    /// (purchase flags and interlocks, member-edit witness and permission).
    /// `None` when purchase enforcement does not apply. Rows missing from
    /// the enforced work-rows read are dropped by the binding, mirroring
    /// the retained filter.
    pub purchase_can_act: Option<bool>,
}

/// One per-category assigned Legal task row (`LegalAssignedTask`), after
/// the owner read has fanned out over every feature category in retained
/// category order. See [`LegalWorkRow::purchase_can_act`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalAssignedTaskWorkRow {
    pub id: String,
    pub item_id: String,
    pub title: String,
    pub record_title: String,
    pub state: String,
    pub updated_at: i64,
    pub purchase_can_act: Option<bool>,
}

/// One Legal approval row: the LegalItem subset the approvals branch maps.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalApprovalWorkRow {
    pub id: String,
    pub title: String,
    pub updated_at: i64,
    pub purchase_can_act: Option<bool>,
}

/// One bound `legalWork` fan-out read: records, per-category assigned
/// tasks, then pending approvals, already visibility- and
/// purchase-scoped by the owner reads.
pub struct LegalWorkRows {
    pub records: Vec<LegalWorkRow>,
    pub tasks: Vec<LegalAssignedTaskWorkRow>,
    pub approvals: Vec<LegalApprovalWorkRow>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LegalWorkAuthority {
    pub can_read: bool,
    pub can_edit: bool,
    pub can_approve: bool,
}

/// Final action fact after the enforced purchase filter: the application
/// branch fact intersected with the binding-supplied purchase fact. A
/// denied purchase fact also redacts the todo queue and the
/// assigned/approval relationships, exactly like the retained filter.
fn legal_can_act(base: bool, purchase_can_act: Option<bool>) -> bool {
    base && purchase_can_act.unwrap_or(true)
}

fn legal_redact_purchase(item: &mut WorkItemFact, purchase_can_act: Option<bool>) {
    if purchase_can_act == Some(false) {
        item.can_act = Some(false);
        if item.queue != WorkQueue::Completed {
            item.queue = WorkQueue::Waiting;
        }
        item.relationships
            .retain(|value| value != "assigned" && value != "approval");
    }
}

/// Records branch of `legalWork` after the owner has applied its visibility
/// and purchase filters.
pub fn legal_work_items(
    rows: &[LegalWorkRow],
    actor_user_id: &str,
    can_edit: bool,
) -> Vec<WorkItemFact> {
    rows.iter()
        .map(|row| {
            let own = row.owner_id == actor_user_id;
            let mut fact = WorkItemFact {
                category: None,
                setup_reason: None,
                id: format!("legal:{}", row.id),
                kind: "legal".into(),
                queue: if own {
                    WorkQueue::Todo
                } else {
                    WorkQueue::Waiting
                },
                can_act: Some(legal_can_act(own && can_edit, row.purchase_can_act)),
                action_kind: None,
                relationships: vec![if own {
                    "assigned".to_owned()
                } else {
                    "requested".to_owned()
                }],
                updated_at: row.updated_at,
                source_id: Some(row.id.clone()),
                presentation: None,
                href: format!("/legal?record={}", row.id),
            };
            legal_redact_purchase(&mut fact, row.purchase_can_act);
            fact
        })
        .collect()
}

/// Assigned-tasks branch of `legalWork`: every visible task is a todo
/// assigned to the actor, actionable only with `legal.edit`.
pub fn legal_task_items(rows: &[LegalAssignedTaskWorkRow], can_edit: bool) -> Vec<WorkItemFact> {
    rows.iter()
        .map(|row| {
            let mut fact = WorkItemFact {
                category: None,
                setup_reason: None,
                id: format!("legal-task:{}", row.id),
                kind: "legal".into(),
                queue: WorkQueue::Todo,
                can_act: Some(legal_can_act(can_edit, row.purchase_can_act)),
                action_kind: None,
                relationships: vec!["assigned".to_owned()],
                updated_at: row.updated_at,
                source_id: Some(row.id.clone()),
                presentation: None,
                href: format!("/legal?record={}", encode_uri_component(&row.item_id)),
            };
            legal_redact_purchase(&mut fact, row.purchase_can_act);
            fact
        })
        .collect()
}

/// Approvals branch of `legalWork`: every pending approval assigned to the
/// actor is a todo, actionable only with `legal.approve`.
pub fn legal_approval_items(rows: &[LegalApprovalWorkRow], can_approve: bool) -> Vec<WorkItemFact> {
    rows.iter()
        .map(|row| {
            let mut fact = WorkItemFact {
                category: None,
                setup_reason: None,
                id: format!("legal-approval:{}", row.id),
                kind: "legal".into(),
                queue: WorkQueue::Todo,
                can_act: Some(legal_can_act(can_approve, row.purchase_can_act)),
                action_kind: None,
                relationships: vec!["assigned".to_owned()],
                updated_at: row.updated_at,
                source_id: Some(row.id.clone()),
                presentation: None,
                href: format!("/legal?record={}", encode_uri_component(&row.id)),
            };
            legal_redact_purchase(&mut fact, row.purchase_can_act);
            fact
        })
        .collect()
}

/// Mirrors the retained `legalWork` application mapping: without
/// `legal.read` the source contributes nothing; otherwise the records,
/// per-category tasks and approvals branches concatenate in that order.
pub fn legal_items(
    work: &LegalWorkRows,
    actor_user_id: &str,
    authority: &LegalWorkAuthority,
) -> Vec<WorkItemFact> {
    if !authority.can_read {
        return Vec::new();
    }
    let mut items = legal_work_items(&work.records, actor_user_id, authority.can_edit);
    items.extend(legal_task_items(&work.tasks, authority.can_edit));
    items.extend(legal_approval_items(&work.approvals, authority.can_approve));
    items
}

pub struct QualityWorkAuthority<'a> {
    pub can_read: bool,
    pub department_scope: bool,
    pub can_inspect: bool,
    pub can_release: bool,
    /// Identity same-person predicate (exact user id or reviewed alias),
    /// injected exactly like the Quality owner's own work projection
    /// (`quality_work_from_workspace`): the alias set cannot be enumerated
    /// from the authorized context, only queried.
    pub same_person: &'a dyn Fn(&str) -> bool,
}

fn same_quality_person(authority: &QualityWorkAuthority<'_>, user: &str) -> bool {
    (authority.same_person)(user)
}

/// Mirrors the availability-affecting branches of `qualityWork`.
pub fn quality_hold_items(
    rows: &[QualityHold],
    authority: &QualityWorkAuthority<'_>,
) -> Vec<WorkItemFact> {
    if !authority.can_read || authority.department_scope {
        return Vec::new();
    }
    rows.iter()
        .map(|row| {
            let completed = row.status.is_terminal();
            let quality_review = matches!(
                row.status,
                HoldStatus::AwaitingRelease | HoldStatus::CancelPending
            );
            let creator = same_quality_person(authority, &row.created_by);
            let inspector = row
                .last_inspector
                .as_deref()
                .is_some_and(|value| same_quality_person(authority, value));
            let cancel_requester = row
                .cancel_requested_by
                .as_deref()
                .is_some_and(|value| same_quality_person(authority, value));
            let can_disposition = row.status == HoldStatus::Held
                && row.last_result == Some(InspectionResult::Fail)
                && authority.can_release
                && !creator
                && !inspector;
            let can_act = !completed
                && row.status != HoldStatus::DispositionPending
                && !creator
                && (if quality_review {
                    authority.can_release
                        && !inspector
                        && (row.status != HoldStatus::CancelPending || !cancel_requester)
                } else {
                    can_disposition || authority.can_inspect
                });
            let relationships = if creator {
                vec!["requested".to_owned()]
            } else if can_act {
                vec!["approval".to_owned()]
            } else {
                vec!["team".to_owned()]
            };
            WorkItemFact {
                category: None,
                setup_reason: None,
                id: format!("quality_hold:{}", row.id),
                kind: "quality_hold".into(),
                queue: if completed {
                    WorkQueue::Completed
                } else if can_act {
                    WorkQueue::Todo
                } else {
                    WorkQueue::Waiting
                },
                can_act: Some(can_act),
                action_kind: if quality_review && can_act {
                    Some("approval".into())
                } else {
                    Some("work".into())
                },
                relationships,
                updated_at: row.updated_at,
                source_id: Some(row.id.clone()),
                presentation: None,
                href: format!("/quality/{}", row.id),
            }
        })
        .collect()
}

/// Mirrors the availability branches of `learningWorkItems`.
pub fn learning_assignment_items(
    rows: &[AssignmentRow],
    actor_user_id: &str,
    can_review: bool,
) -> Vec<WorkItemFact> {
    rows.iter()
        .map(|row| {
            let terminal = matches!(row.status.as_str(), "completed" | "waived" | "cancelled");
            let own = row.learner_id == actor_user_id && row.learner_eligible;
            let can_act = !terminal && (own || can_review);
            WorkItemFact {
                category: None,
                setup_reason: None,
                id: format!("learning_assignment:{}", row.id),
                kind: "learning_assignment".into(),
                queue: if terminal {
                    WorkQueue::Completed
                } else if can_act {
                    WorkQueue::Todo
                } else {
                    WorkQueue::Waiting
                },
                can_act: Some(can_act),
                action_kind: None,
                relationships: vec![if own {
                    "assigned".to_owned()
                } else if row.created_by == actor_user_id {
                    "requested".to_owned()
                } else {
                    "team".to_owned()
                }],
                updated_at: row.updated_at,
                source_id: Some(row.id.clone()),
                presentation: None,
                href: format!("/learning/{}", row.id),
            }
        })
        .collect()
}

/// Mirrors `marketingWorkItems`: a creator waits for another reviewer and a
/// non-creator receives the actionable consent/handoff review.
pub fn marketing_candidate_items(
    rows: &[MarketingLeadCandidateRow],
    actor_user_id: &str,
) -> Vec<WorkItemFact> {
    rows.iter()
        .map(|row| {
            let own = row.created_by == actor_user_id;
            WorkItemFact {
                category: None,
                setup_reason: None,
                id: format!("marketing_candidate:{}", row.id),
                kind: "marketing_candidate".into(),
                queue: if own {
                    WorkQueue::Waiting
                } else {
                    WorkQueue::Todo
                },
                can_act: Some(!own),
                action_kind: None,
                relationships: vec![if own {
                    "requested".to_owned()
                } else {
                    "approval".to_owned()
                }],
                updated_at: row.updated_at,
                source_id: Some(row.id.clone()),
                presentation: None,
                href: format!("/marketing/{}", row.id),
            }
        })
        .collect()
}

pub struct OrganizationChangeWorkRow {
    pub change: ChangeRow,
    pub company_id: String,
}

/// Mirrors `organizationChangeWorkItems`.
pub fn organization_change_items(
    rows: &[OrganizationChangeWorkRow],
    actor_user_id: &str,
    actor_user_ids: &[&str],
) -> Vec<WorkItemFact> {
    rows.iter()
        .map(|row| {
            let change = &row.change;
            let requested_by = change.requested_by.as_str();
            let own = requested_by == actor_user_id;
            let same = actor_user_ids.contains(&requested_by);
            let review = change.state == NodeChangeState::Submitted && !same;
            let correct = own && matches!(change.state, NodeChangeState::Draft | NodeChangeState::Rejected);
            let completed = matches!(change.state, NodeChangeState::Applied | NodeChangeState::Cancelled);
            let can_act = review || correct;
            let href = format!(
                "/people/organization?view=legacy&company={}&tab=changes&changeId={}#organization-change-{}",
                row.company_id, change.id, change.id
            );
            WorkItemFact {
            category: None,
            setup_reason: None,
                id: format!("organization_change:{}", change.id),
                kind: "organization_change".into(),
                queue: if completed {
                    WorkQueue::Completed
                } else if review || correct {
                    WorkQueue::Todo
                } else {
                    WorkQueue::Waiting
                },
                can_act: Some(can_act),
                action_kind: None,
                relationships: vec![if own {
                    "requested".to_owned()
                } else if review {
                    "approval".to_owned()
                } else {
                    "team".to_owned()
                }],
                updated_at: change.updated_at,
                source_id: Some(change.id.clone()),
                presentation: None,
                href,
            }
        })
        .collect()
}

/// Mirrors `organizationChangeWorkItems` from the owner workspace rows. The
/// owner read already computed `can_review` with retained same-person facts.
pub fn organization_workspace_change_items(
    changes: &[WorkspaceChange],
    actor_user_id: &str,
    company_id: &str,
) -> Vec<WorkItemFact> {
    changes
        .iter()
        .map(|change| {
            let own = change.requested_by == actor_user_id;
            let review = change.can_review;
            let correct = own && matches!(change.state.as_str(), "draft" | "rejected");
            let completed = matches!(change.state.as_str(), "applied" | "cancelled");
            let can_act = review || correct;
            WorkItemFact {
            category: None,
            setup_reason: None,
                id: format!("organization_change:{}", change.id),
                kind: "organization_change".into(),
                queue: if completed {
                    WorkQueue::Completed
                } else if can_act {
                    WorkQueue::Todo
                } else {
                    WorkQueue::Waiting
                },
                can_act: Some(can_act),
                action_kind: None,
                relationships: vec![if own {
                    "requested".to_owned()
                } else if review {
                    "approval".to_owned()
                } else {
                    "team".to_owned()
                }],
                updated_at: change.updated_at,
                source_id: Some(change.id.clone()),
                presentation: Some(WorkItemPresentation {
                    title: format!("{} {}: {}", change.action, change.node_kind, change.display_name),
                    detail: change.review_reason.clone().unwrap_or_else(|| change.reason.clone()),
                    status: change.state.clone(),
                    due_at: None,
                    responsible_queue: if completed { "Company HR" } else if change.state == "submitted" {
                        "Independent Company HR administrator"
                    } else { "Requester" }.into(),
                    next_action: if completed { "Read the retained decision history" } else if review {
                        "Review the proposed organization change"
                    } else if correct {
                        "Correct and submit the organization change"
                    } else {
                        "Wait for independent Company HR review"
                    }.into(),
                    blocker: (change.state == "submitted" && !review)
                        .then(|| "An independent Company HR administrator must review this request.".into()),
                }),
                href: format!(
                    "/people/organization?view=legacy&company={company_id}&tab=changes&changeId={}#organization-change-{}",
                    change.id, change.id
                ),
            }
        })
        .collect()
}

/// Mirrors `companyBusinessAcceptanceWork`: the owner port already carries
/// the retained presentation (title/detail/status/queue/canAct/responsible/
/// nextAction/relationships, no blocker, due date or action kind); the
/// retained row id is the Company id. Draft/revoked rows were already
/// filtered owner-side and are dropped again by the retained mapper.
pub fn company_business_acceptance_items(
    rows: &[CompanyBusinessAcceptanceWorkRow],
    actor: &CompanyBusinessAcceptanceWorkActor,
) -> Vec<WorkItemFact> {
    rows.iter()
        .filter_map(|row| company_business_acceptance_work_item(row, actor))
        .map(|item| WorkItemFact {
            category: None,
            setup_reason: None,
            id: format!("{}:{}", item.kind, item.id),
            kind: item.kind.into(),
            queue: queue(item.queue.as_str()),
            can_act: Some(item.can_act),
            action_kind: None,
            relationships: item
                .relationships
                .iter()
                .map(|value| value.to_string())
                .collect(),
            updated_at: item.updated_at,
            source_id: Some(item.id.clone()),
            presentation: Some(WorkItemPresentation {
                title: item.title.into(),
                detail: item.detail,
                status: item.status,
                due_at: None,
                responsible_queue: item.responsible_queue.into(),
                next_action: item.next_action.into(),
                blocker: None,
            }),
            href: item.href.into(),
        })
        .collect()
}

/// One bound `refundWork` read: the obligation rows already read by the
/// Finance owner port, each paired with its resolved per-row source
/// purchase fact (`None` exactly when package enforcement is disabled,
/// admitting the row unchanged; a fact whose settle-existing axis is
/// false redacts actionability in the retained presentation).
pub struct RefundWorkRows {
    pub rows: Vec<(RefundWorkRow, Option<RefundSourcePurchaseFact>)>,
}

/// Mirrors `refundWork` plus the retained adapter source-purchase
/// post-map: presentation is the Finance owner mapper, unchanged.
pub fn refund_items(work: &RefundWorkRows, actor: &RefundWorkActor) -> Vec<WorkItemFact> {
    work.rows
        .iter()
        .map(|(row, fact)| refund_work_item(row, actor, fact.as_ref()))
        .map(|item| WorkItemFact {
            category: None,
            setup_reason: None,
            id: format!("{}:{}", item.kind, item.id),
            kind: item.kind.into(),
            queue: queue(item.queue.as_str()),
            can_act: Some(item.can_act),
            action_kind: Some(item.action_kind.as_str().into()),
            relationships: item
                .relationships
                .iter()
                .map(|value| value.to_string())
                .collect(),
            updated_at: item.updated_at,
            source_id: Some(item.id.clone()),
            presentation: Some(WorkItemPresentation {
                title: item.title,
                detail: item.detail,
                status: item.status,
                due_at: None,
                responsible_queue: item.responsible_queue.into(),
                next_action: item.next_action.into(),
                blocker: None,
            }),
            href: item.href,
        })
        .collect()
}

/// One bound `supplierBillWork` read: the workspace rows already read by
/// the Finance owner port, each paired with the retained invoicing-step
/// flow fact resolved for its order (`None` is the retained all-`None`
/// fact for a missing step).
pub struct SupplierBillWorkRows {
    pub rows: Vec<(SupplierBillWorkRow, Option<SupplierBillFlowFact>)>,
}

/// Mirrors `supplierBillWork`: presentation is the Finance owner mapper,
/// unchanged (including the returned-row latest-bill suppression and
/// the settle-existing post-map flattened onto the row).
pub fn supplier_bill_items(
    work: &SupplierBillWorkRows,
    actor: &SupplierBillWorkActor,
) -> Vec<WorkItemFact> {
    work.rows
        .iter()
        .filter_map(|(row, flow)| supplier_bill_work_item(row, actor, flow.as_ref()))
        .map(|item| WorkItemFact {
            category: None,
            setup_reason: None,
            id: format!("{}:{}", item.kind, item.id),
            kind: item.kind.into(),
            queue: queue(item.queue.as_str()),
            can_act: Some(item.can_act),
            action_kind: Some(item.action_kind.into()),
            relationships: item
                .relationships
                .iter()
                .map(|value| value.to_string())
                .collect(),
            updated_at: item.updated_at,
            source_id: Some(item.id.clone()),
            presentation: Some(WorkItemPresentation {
                title: item.title,
                detail: item.detail,
                status: item.status,
                due_at: (item.due_at != 0).then_some(item.due_at),
                responsible_queue: item.responsible_queue,
                next_action: item.next_action.into(),
                blocker: item.blocker,
            }),
            href: item.href,
        })
        .collect()
}

/// One bound `financeExpansionWork` read: the Finance owner bundle plus
/// the resolved aggregate purchase fact the retained presentation reads
/// (`None` exactly when package enforcement is disabled).
pub struct FinanceExpansionWorkRows {
    pub bundle: FinanceExpansionWorkBundle,
    pub access: Option<FinanceExpansionWorkPurchaseAccess>,
}

/// Mirrors `financeExpansionWork`: presentation is the Finance owner
/// mapper over the whole bundle, unchanged.
pub fn finance_expansion_items(
    work: &FinanceExpansionWorkRows,
    actor: &FinanceExpansionWorkActor,
) -> Vec<WorkItemFact> {
    finance_expansion_work_items(&work.bundle, actor, work.access.as_ref())
        .into_iter()
        .map(|item| WorkItemFact {
            category: None,
            setup_reason: None,
            id: format!("{}:{}", item.kind, item.id),
            kind: item.kind.into(),
            queue: queue(item.queue.as_str()),
            can_act: Some(item.can_act),
            action_kind: Some(item.action_kind.as_str().into()),
            relationships: item
                .relationships
                .iter()
                .map(|value| value.to_string())
                .collect(),
            updated_at: item.updated_at,
            source_id: Some(item.id.clone()),
            presentation: Some(WorkItemPresentation {
                title: item.title,
                detail: item.detail,
                status: item.status,
                due_at: None,
                responsible_queue: item.responsible_queue.into(),
                next_action: item.next_action.into(),
                blocker: None,
            }),
            href: item.href,
        })
        .collect()
}

/// One already-presented overtime row. Work Projection does not depend
/// on the People Payroll crate, so the composition binding converts the
/// owner `OvertimeWorkItem` field-for-field into this transport row
/// (owner presentation — queue, canAct, purchase redaction, permitted
/// actions — is already applied upstream; `permitted_actions` is not
/// carried because the availability fact does not consume it).
pub struct OvertimeWorkPresentationRow {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: String,
    pub can_act: bool,
    pub next_action: Option<String>,
    pub responsible_queue: String,
    pub blocker: Option<String>,
    pub relationships: Vec<String>,
}

/// Mirrors `overtimeWork` presentation rows into availability facts.
pub fn overtime_items(rows: &[OvertimeWorkPresentationRow]) -> Vec<WorkItemFact> {
    rows.iter()
        .map(|row| WorkItemFact {
            category: None,
            setup_reason: None,
            id: format!("{}:{}", row.kind, row.id),
            kind: row.kind.clone(),
            queue: queue(&row.queue),
            can_act: Some(row.can_act),
            action_kind: None,
            relationships: row.relationships.clone(),
            updated_at: row.updated_at,
            source_id: Some(row.id.clone()),
            presentation: Some(WorkItemPresentation {
                title: row.title.clone(),
                detail: row.detail.clone(),
                status: row.status.clone(),
                due_at: None,
                responsible_queue: row.responsible_queue.clone(),
                next_action: row.next_action.clone().unwrap_or_default(),
                blocker: row.blocker.clone(),
            }),
            href: row.href.clone(),
        })
        .collect()
}

/// One already-presented Project handoff row. Work Projection does not
/// depend on the Projects crate: the composition binding reads the
/// owner rows, applies the retained presentation plus the
/// `projects.handover` purchase overlay (`purchase_can_act` /
/// `purchase_queue`), and converts field-for-field into this transport
/// row (`action_kind` is the retained `"approval"`; the retained
/// `source.version` has no availability-fact field and is not carried).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectHandoffWorkPresentationRow {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: String,
    pub can_act: bool,
    pub action_kind: String,
    pub responsible_queue: String,
    pub next_action: String,
    pub relationships: Vec<String>,
}

/// Mirrors `projectHandoffWork` presentation rows into availability facts.
pub fn project_handoff_items(rows: &[ProjectHandoffWorkPresentationRow]) -> Vec<WorkItemFact> {
    rows.iter()
        .map(|row| WorkItemFact {
            category: None,
            setup_reason: None,
            id: format!("{}:{}", row.kind, row.id),
            kind: row.kind.clone(),
            queue: queue(&row.queue),
            can_act: Some(row.can_act),
            action_kind: Some(row.action_kind.clone()),
            relationships: row.relationships.clone(),
            updated_at: row.updated_at,
            source_id: Some(row.id.clone()),
            presentation: Some(WorkItemPresentation {
                title: row.title.clone(),
                detail: row.detail.clone(),
                status: row.status.clone(),
                due_at: None,
                responsible_queue: row.responsible_queue.clone(),
                next_action: row.next_action.clone(),
                blocker: None,
            }),
            href: row.href.clone(),
        })
        .collect()
}

/// One already-presented landed-cost row. Work Projection does not
/// depend on the Inventory crate: the composition binding reads the
/// owner rows, applies `landed_cost_work_item`, and converts
/// field-for-field into this transport row (`due_at` is the owner
/// epoch-millis fact; `0` means unparseable and maps to no due date).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LandedCostWorkPresentationRow {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: String,
    pub can_act: bool,
    pub action_kind: String,
    pub due_at: i64,
    pub responsible_queue: String,
    pub next_action: String,
    pub relationships: Vec<String>,
}

/// Mirrors `landedCostWork` presentation rows into availability facts.
pub fn landed_cost_items(rows: &[LandedCostWorkPresentationRow]) -> Vec<WorkItemFact> {
    rows.iter()
        .map(|row| WorkItemFact {
            category: None,
            setup_reason: None,
            id: format!("{}:{}", row.kind, row.id),
            kind: row.kind.clone(),
            queue: queue(&row.queue),
            can_act: Some(row.can_act),
            action_kind: Some(row.action_kind.clone()),
            relationships: row.relationships.clone(),
            updated_at: row.updated_at,
            source_id: Some(row.id.clone()),
            presentation: Some(WorkItemPresentation {
                title: row.title.clone(),
                detail: row.detail.clone(),
                status: row.status.clone(),
                due_at: (row.due_at != 0).then_some(row.due_at),
                responsible_queue: row.responsible_queue.clone(),
                next_action: row.next_action.clone(),
                blocker: None,
            }),
            href: row.href.clone(),
        })
        .collect()
}

/// One already-presented talent application row. Work Projection does
/// not depend on the Talent crate: the composition binding applies the
/// `recruit.applications` history gate and purchase overlay
/// (`talent_work_items`) and converts field-for-field. The retained
/// item carries no responsible queue, due date or action kind, so
/// `responsible_queue` is the empty string and none is invented.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TalentWorkPresentationRow {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: String,
    pub can_act: bool,
    pub next_action: String,
    pub responsible_queue: String,
    pub blocker: Option<String>,
    pub relationships: Vec<String>,
}

/// Mirrors `talentWork` presentation rows into availability facts.
pub fn talent_items(rows: &[TalentWorkPresentationRow]) -> Vec<WorkItemFact> {
    rows.iter()
        .map(|row| WorkItemFact {
            category: None,
            setup_reason: None,
            id: format!("{}:{}", row.kind, row.id),
            kind: row.kind.clone(),
            queue: queue(&row.queue),
            can_act: Some(row.can_act),
            action_kind: None,
            relationships: row.relationships.clone(),
            updated_at: row.updated_at,
            source_id: Some(row.id.clone()),
            presentation: Some(WorkItemPresentation {
                title: row.title.clone(),
                detail: row.detail.clone(),
                status: row.status.clone(),
                due_at: None,
                responsible_queue: row.responsible_queue.clone(),
                next_action: row.next_action.clone(),
                blocker: row.blocker.clone(),
            }),
            href: row.href.clone(),
        })
        .collect()
}

/// One already-presented manufacturing order row. Work Projection does
/// not depend on the Manufacturing crate: the composition binding
/// applies both retained purchase-history stages
/// (`manufacturing_work_items`) and converts field-for-field. The
/// retained item carries no responsible queue, due date or action
/// kind, so `responsible_queue` is the empty string and none is
/// invented.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManufacturingWorkPresentationRow {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: String,
    pub can_act: bool,
    pub next_action: String,
    pub responsible_queue: String,
    pub blocker: Option<String>,
    pub relationships: Vec<String>,
}

/// Mirrors `manufacturingWork` presentation rows into availability facts.
pub fn manufacturing_items(rows: &[ManufacturingWorkPresentationRow]) -> Vec<WorkItemFact> {
    rows.iter()
        .map(|row| WorkItemFact {
            category: None,
            setup_reason: None,
            id: format!("{}:{}", row.kind, row.id),
            kind: row.kind.clone(),
            queue: queue(&row.queue),
            can_act: Some(row.can_act),
            action_kind: None,
            relationships: row.relationships.clone(),
            updated_at: row.updated_at,
            source_id: Some(row.id.clone()),
            presentation: Some(WorkItemPresentation {
                title: row.title.clone(),
                detail: row.detail.clone(),
                status: row.status.clone(),
                due_at: None,
                responsible_queue: row.responsible_queue.clone(),
                next_action: row.next_action.clone(),
                blocker: row.blocker.clone(),
            }),
            href: row.href.clone(),
        })
        .collect()
}

/// One already-presented POS row. Work Projection does not depend on
/// the POS crate: the composition binding applies `pos_work_items`
/// (history gate + settle-existing drain overlay) and converts
/// field-for-field. `category` is the retained queue discriminator
/// (`cash`/`refund`/`shift`/`job`); the availability fact has no
/// category field, so the WP mapper does not consume it — it is
/// carried only to keep the transport contract explicit. The retained
/// item carries no blocker, due date, next action, responsible queue
/// or action kind, so none is invented here.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosWorkPresentationRow {
    pub id: String,
    pub kind: String,
    pub category: String,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: String,
    pub can_act: bool,
    pub relationships: Vec<String>,
}

/// One bound `posWork` read: the POS owner rows already presented,
/// followed by the composition-appended room-charge-reversal rows in
/// the same transport shape. Append contract: the binding reads the
/// separate `native_room_charges` port (pool-backed) with the actor's
/// `pos.approve` fact, person aliases, no department and the `pos.sales`
/// package decision; keeps only `stage == "pos"` rows; maps each as
/// kind `"pos"`, category `"room-charge"` (transport-only), title
/// `"Review Guest Account charge reversal"`, href
/// `"/pos?tab=history&queue=approval"`, queue from its possibly
/// pre-drained `canAct`, relationships `["approval"]`, with
/// status/detail/updated_at from the room-charge record — then applies
/// the same settle-existing drain overlay to the combined list
/// (`canAct=false` + `waiting` on both halves when drained) before
/// handing rows to WP. WP emits `rows` first, then
/// `room_charge_reversals`, preserving retained order.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PosWorkRows {
    pub rows: Vec<PosWorkPresentationRow>,
    pub room_charge_reversals: Vec<PosWorkPresentationRow>,
}

/// Mirrors `posWork` presentation rows (POS owner half, then the
/// composition-appended room-charge half) into availability facts.
pub fn pos_items(work: &PosWorkRows) -> Vec<WorkItemFact> {
    work.rows
        .iter()
        .chain(work.room_charge_reversals.iter())
        .map(|row| pos_fact(row, row.queue.as_str(), row.can_act))
        .collect()
}

/// One already-presented PMS work row. Work Projection does not depend
/// on the PMS crate: the composition binding reads the owner rows,
/// applies the retained `PmsWorkRow::view` presentation, and converts
/// field-for-field into this transport row (`kind` is the retained
/// WorkItem type `"pms"`, not the PMS record kind).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PmsWorkPresentationRow {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: String,
    pub can_act: bool,
    pub action_kind: String,
    pub responsible_queue: Option<String>,
    pub next_action: String,
    pub blocker: Option<String>,
    pub relationships: Vec<String>,
}

/// The resolved `pms.front-desk` purchase axes the retained adapter
/// consulted, transported for the WP-side overlay (`None` at the call
/// site means enforcement is disabled and leaves rows untouched;
/// `new_work` is never consulted by the retained overlay and is not
/// carried).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PmsWorkPurchaseTransport {
    pub history: bool,
    pub settle_existing: bool,
}

/// One bound `pmsWork` read: the PMS owner rows already presented,
/// the composition-appended POS room-charge-reversal rows
/// (`stage == "pms"`, in the shared POS transport shape with kind
/// `"pms"` — retained type is the stage — title
/// `"Review Guest Account charge reversal"`, href
/// `"/pms/guest-accounts?property={property_id}&queue=approval"`,
/// status/detail/updated_at from the room-charge record), and the
/// resolved purchase fact. The WP mapper applies the retained
/// overlay to the combined list: a purchase without `history`
/// contributes no items at all; a purchase that cannot settle
/// existing work drains every item (`canAct=false`, queue `waiting`)
/// on both halves.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PmsWorkRows {
    pub rows: Vec<PmsWorkPresentationRow>,
    pub room_charge_reversals: Vec<PosWorkPresentationRow>,
    pub purchase: Option<PmsWorkPurchaseTransport>,
}

/// Mirrors `pmsWork` presentation rows plus the retained purchase
/// overlay (history skip + settle-existing drain) over PMS rows and
/// appended room-charge rows alike.
pub fn pms_items(work: &PmsWorkRows) -> Vec<WorkItemFact> {
    let Some(purchase) = work.purchase.as_ref() else {
        return work
            .rows
            .iter()
            .map(|row| pms_fact(row, row.queue.as_str(), row.can_act))
            .chain(
                work.room_charge_reversals
                    .iter()
                    .map(|row| pos_fact(row, row.queue.as_str(), row.can_act)),
            )
            .collect();
    };
    if !purchase.history {
        return Vec::new();
    }
    let drained = !purchase.settle_existing;
    work.rows
        .iter()
        .map(|row| {
            pms_fact(
                row,
                if drained {
                    "waiting"
                } else {
                    row.queue.as_str()
                },
                if drained { false } else { row.can_act },
            )
        })
        .chain(work.room_charge_reversals.iter().map(|row| {
            pos_fact(
                row,
                if drained {
                    "waiting"
                } else {
                    row.queue.as_str()
                },
                if drained { false } else { row.can_act },
            )
        }))
        .collect()
}

fn pms_fact(row: &PmsWorkPresentationRow, queue_value: &str, can_act: bool) -> WorkItemFact {
    WorkItemFact {
        category: None,
        setup_reason: None,
        id: format!("{}:{}", row.kind, row.id),
        kind: row.kind.clone(),
        queue: queue(queue_value),
        can_act: Some(can_act),
        action_kind: Some(row.action_kind.clone()),
        relationships: row.relationships.clone(),
        updated_at: row.updated_at,
        source_id: Some(row.id.clone()),
        presentation: Some(WorkItemPresentation {
            title: row.title.clone(),
            detail: row.detail.clone(),
            status: row.status.clone(),
            due_at: None,
            responsible_queue: row.responsible_queue.clone().unwrap_or_default(),
            next_action: row.next_action.clone(),
            blocker: row.blocker.clone(),
        }),
        href: row.href.clone(),
    }
}

fn pos_fact(row: &PosWorkPresentationRow, queue_value: &str, can_act: bool) -> WorkItemFact {
    WorkItemFact {
        category: None,
        setup_reason: None,
        id: format!("{}:{}", row.kind, row.id),
        kind: row.kind.clone(),
        queue: queue(queue_value),
        can_act: Some(can_act),
        action_kind: None,
        relationships: row.relationships.clone(),
        updated_at: row.updated_at,
        source_id: Some(row.id.clone()),
        presentation: Some(WorkItemPresentation {
            title: row.title.clone(),
            detail: row.detail.clone(),
            status: row.status.clone(),
            due_at: None,
            responsible_queue: String::new(),
            next_action: String::new(),
            blocker: None,
        }),
        href: row.href.clone(),
    }
}

/// One already-presented employee-request row. Work Projection does not
/// depend on the Records crate, so the bundle cannot carry owner
/// `(facts, access)` pairs: the composition binding enumerates
/// candidate ids from the retained list read, runs `requestAccess` per
/// candidate on the same connection (dropping NOT_FOUND rows,
/// propagating other failures), reads the facts batch, applies
/// `employee_request_work_item` (its `None` routing skip drops the
/// row composition-side), and converts the presented item
/// field-for-field into this transport row.
pub struct EmployeeRequestWorkPresentationRow {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: String,
    pub can_act: bool,
    pub action_kind: String,
    pub responsible_queue: String,
    pub next_action: String,
    pub blocker: Option<String>,
    pub due_at: Option<i64>,
    pub relationships: Vec<String>,
}

/// Mirrors `employeeRequestWork` presentation rows into availability facts.
pub fn employee_request_items(rows: &[EmployeeRequestWorkPresentationRow]) -> Vec<WorkItemFact> {
    rows.iter()
        .map(|row| WorkItemFact {
            category: None,
            setup_reason: None,
            id: format!("{}:{}", row.kind, row.id),
            kind: row.kind.clone(),
            queue: queue(&row.queue),
            can_act: Some(row.can_act),
            action_kind: Some(row.action_kind.clone()),
            relationships: row.relationships.clone(),
            updated_at: row.updated_at,
            source_id: Some(row.id.clone()),
            presentation: Some(WorkItemPresentation {
                title: row.title.clone(),
                detail: row.detail.clone(),
                status: row.status.clone(),
                due_at: row.due_at,
                responsible_queue: row.responsible_queue.clone(),
                next_action: row.next_action.clone(),
                blocker: row.blocker.clone(),
            }),
            href: row.href.clone(),
        })
        .collect()
}

/// Mirrors `departmentOverrideWork` owner rows through the retained
/// Organization presentation mapper, unchanged. (The native snapshot
/// never consults this source — see `department_override_applicable`
/// in `work_snapshot_read.rs` — so this mapper is exercised by unit
/// tests and ready for a future applicable binding.)
pub fn department_override_items(rows: &[DepartmentOverrideWorkRow]) -> Vec<WorkItemFact> {
    rows.iter()
        .filter_map(department_override_work_item)
        .map(|item| WorkItemFact {
            category: None,
            setup_reason: None,
            id: format!("{}:{}", item.kind, item.id),
            kind: item.kind.clone(),
            queue: queue(item.queue),
            can_act: Some(item.can_act),
            action_kind: Some(item.action_kind.into()),
            relationships: item
                .relationships
                .iter()
                .map(|value| value.to_string())
                .collect(),
            updated_at: item.updated_at,
            source_id: Some(item.id.clone()),
            presentation: Some(WorkItemPresentation {
                title: item.title,
                detail: item.detail,
                status: item.status.to_owned(),
                due_at: None,
                responsible_queue: item.responsible_queue,
                next_action: item.next_action.into(),
                blocker: None,
            }),
            href: item.href,
        })
        .collect()
}

/// One bound `fieldFinancialWork` read: Field-owned financial
/// candidates paired with the binding's per-row owner record and Flow
/// view values, already scope-checked by the per-row invoice-history /
/// journal-flow reads (Forbidden/NotFound rows never reach WP).
pub struct FieldFinancialWorkRows {
    pub rows: Vec<(FieldFinancialWorkRow, JsonValue, JsonValue)>,
}

/// Mirrors `fieldFinancialWork` presentation through the Field Service
/// owner mapper. A record/flow mismatch is the owner's `Conflict`
/// (`FIELD_FINANCIAL_WORK_SOURCE_CHANGED`) and propagates as an error
/// — source drift must fail the snapshot closed, never degrade to an
/// empty source. The retained Flow view, `category` and `setupReason`
/// have no availability-fact field and are not carried (queue,
/// canAct, blocker and responsible queue already encode their
/// retained decisions).
pub fn field_financial_work_items(
    work: &FieldFinancialWorkRows,
    actor: &FieldFinancialWorkActor,
) -> Result<Vec<WorkItemFact>, erpx_platform_shared_server::public::BusinessError> {
    let mut items = Vec::with_capacity(work.rows.len());
    for (row, record, flow) in &work.rows {
        let Some(item) = field_financial_work_item(row, actor, record, flow)? else {
            continue;
        };
        items.push(WorkItemFact {
            category: None,
            setup_reason: None,
            id: format!("{}:{}", item.kind, item.id),
            kind: item.kind.into(),
            queue: queue(item.queue),
            can_act: Some(item.can_act),
            action_kind: Some(item.action_kind.into()),
            relationships: item
                .relationships
                .iter()
                .map(|value| value.to_string())
                .collect(),
            updated_at: item.updated_at,
            source_id: Some(item.id.clone()),
            presentation: Some(WorkItemPresentation {
                title: item.title,
                detail: item.detail,
                status: item.status,
                due_at: None,
                responsible_queue: item.responsible_queue,
                next_action: item.next_action,
                blocker: item.blocker,
            }),
            href: item.href,
        });
    }
    Ok(items)
}

/// One already-presented CRM work entry. Work Projection does not
/// depend on the CRM crate: the composition binding runs the owner
/// read, applies the retained drain, executes the binding-side
/// analytics work-filter stage (8 plan variants by
/// `commerce.sales`/`commerce.read`/`pms.read`), finishes with
/// `filter_crm_work_entries`, and converts field-for-field into this
/// transport row. Activity entries carry no `canAct` before the
/// filter stage; whatever the finished entry carries is transported
/// verbatim (`can_act: None` stays `None` on the fact).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CrmWorkPresentationRow {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: String,
    pub can_act: Option<bool>,
    pub action_kind: Option<String>,
    pub responsible_queue: String,
    pub next_action: String,
    pub due_at: i64,
    pub blocker: Option<String>,
    pub relationships: Vec<String>,
}

/// Mirrors `crmWork` presentation rows into availability facts.
pub fn crm_items(rows: &[CrmWorkPresentationRow]) -> Vec<WorkItemFact> {
    rows.iter()
        .map(|row| WorkItemFact {
            category: None,
            setup_reason: None,
            id: format!("{}:{}", row.kind, row.id),
            kind: row.kind.clone(),
            queue: queue(&row.queue),
            can_act: row.can_act,
            action_kind: row.action_kind.clone(),
            relationships: row.relationships.clone(),
            updated_at: row.updated_at,
            source_id: Some(row.id.clone()),
            presentation: Some(WorkItemPresentation {
                title: row.title.clone(),
                detail: row.detail.clone(),
                status: row.status.clone(),
                due_at: (row.due_at != 0).then_some(row.due_at),
                responsible_queue: row.responsible_queue.clone(),
                next_action: row.next_action.clone(),
                blocker: row.blocker.clone(),
            }),
            href: row.href.clone(),
        })
        .collect()
}

/// One already-presented customer follow-up row. Work Projection does
/// not depend on the Sales crate: the composition binding constructs
/// `PgCustomerFollowupWork` with the commerce enforcement mode,
/// resolves purchase/filter owner-side through the port, and converts
/// each returned presented item verbatim into this transport row.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CustomerFollowupWorkPresentationRow {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: String,
    pub can_act: bool,
    pub action_kind: Option<String>,
    pub responsible_queue: String,
    pub next_action: String,
    pub due_at: Option<i64>,
    pub blocker: Option<String>,
    pub relationships: Vec<String>,
}

/// Mirrors `customerFollowupWork` presentation rows into availability facts.
pub fn customer_followup_items(rows: &[CustomerFollowupWorkPresentationRow]) -> Vec<WorkItemFact> {
    rows.iter()
        .map(|row| WorkItemFact {
            category: None,
            setup_reason: None,
            id: format!("{}:{}", row.kind, row.id),
            kind: row.kind.clone(),
            queue: queue(&row.queue),
            can_act: Some(row.can_act),
            action_kind: row.action_kind.clone(),
            relationships: row.relationships.clone(),
            updated_at: row.updated_at,
            source_id: Some(row.id.clone()),
            presentation: Some(WorkItemPresentation {
                title: row.title.clone(),
                detail: row.detail.clone(),
                status: row.status.clone(),
                due_at: row.due_at,
                responsible_queue: row.responsible_queue.clone(),
                next_action: row.next_action.clone(),
                blocker: row.blocker.clone(),
            }),
            href: row.href.clone(),
        })
        .collect()
}

/// One already-presented inventory transit row. Work Projection does
/// not depend on the Inventory crate: the composition binding
/// resolves the `transferSourceAccess` axes, reads the owner rows,
/// applies `transit_work_item`, and converts field-for-field into
/// this transport row (`due_at` is the owner epoch-millis fact; `0`
/// means unparseable and maps to no due date). The retained item
/// carries no action kind, so none is invented.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransitWorkPresentationRow {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: String,
    pub can_act: bool,
    pub due_at: i64,
    pub responsible_queue: String,
    pub next_action: String,
    pub blocker: Option<String>,
    pub relationships: Vec<String>,
}

/// Mirrors `transitWork` presentation rows into availability facts.
pub fn transit_items(rows: &[TransitWorkPresentationRow]) -> Vec<WorkItemFact> {
    rows.iter()
        .map(|row| WorkItemFact {
            category: None,
            setup_reason: None,
            id: format!("{}:{}", row.kind, row.id),
            kind: row.kind.clone(),
            queue: queue(&row.queue),
            can_act: Some(row.can_act),
            action_kind: None,
            relationships: row.relationships.clone(),
            updated_at: row.updated_at,
            source_id: Some(row.id.clone()),
            presentation: Some(WorkItemPresentation {
                title: row.title.clone(),
                detail: row.detail.clone(),
                status: row.status.clone(),
                due_at: (row.due_at != 0).then_some(row.due_at),
                responsible_queue: row.responsible_queue.clone(),
                next_action: row.next_action.clone(),
                blocker: row.blocker.clone(),
            }),
            href: row.href.clone(),
        })
        .collect()
}

/// One already-presented RFQ work row. Work Projection does not
/// depend on the Procurement crate: the composition binding resolves
/// the `supply.purchasing` purchase and current `commerce.read`
/// authority, reads the owner rows, applies `rfq_work_items` (history
/// gate + new-work drain), and converts field-for-field into this
/// transport row. Retained drain quirk: when the purchase drains,
/// `action_kind` and `relationships` are **not** rewritten — the
/// transport carries whatever the owner item already reflects.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RfqWorkPresentationRow {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: String,
    pub can_act: bool,
    pub action_kind: String,
    pub due_at: i64,
    pub responsible_queue: String,
    pub next_action: String,
    pub blocker: Option<String>,
    pub relationships: Vec<String>,
}

/// Mirrors `rfqWork` presentation rows into availability facts.
pub fn rfq_items(rows: &[RfqWorkPresentationRow]) -> Vec<WorkItemFact> {
    rows.iter()
        .map(|row| WorkItemFact {
            category: None,
            setup_reason: None,
            id: format!("{}:{}", row.kind, row.id),
            kind: row.kind.clone(),
            queue: queue(&row.queue),
            can_act: Some(row.can_act),
            action_kind: Some(row.action_kind.clone()),
            relationships: row.relationships.clone(),
            updated_at: row.updated_at,
            source_id: Some(row.id.clone()),
            presentation: Some(WorkItemPresentation {
                title: row.title.clone(),
                detail: row.detail.clone(),
                status: row.status.clone(),
                due_at: (row.due_at != 0).then_some(row.due_at),
                responsible_queue: row.responsible_queue.clone(),
                next_action: row.next_action.clone(),
                blocker: row.blocker.clone(),
            }),
            href: row.href.clone(),
        })
        .collect()
}

/// One already-presented supplier-promise row. Work Projection does
/// not depend on the Procurement crate: the composition binding
/// resolves the `supply.purchasing` purchase and current
/// `commerce.read` authority, reads the owner rows, applies
/// `supplier_promise_work_items` (history gate + settle-existing
/// drain), and converts field-for-field into this transport row.
/// The retained item carries **no action kind**, so none is invented.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SupplierPromiseWorkPresentationRow {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: String,
    pub can_act: bool,
    pub due_at: i64,
    pub responsible_queue: String,
    pub next_action: String,
    pub blocker: Option<String>,
    pub relationships: Vec<String>,
}

/// Mirrors `supplierPromiseWork` presentation rows into availability facts.
pub fn supplier_promise_items(rows: &[SupplierPromiseWorkPresentationRow]) -> Vec<WorkItemFact> {
    rows.iter()
        .map(|row| WorkItemFact {
            category: None,
            setup_reason: None,
            id: format!("{}:{}", row.kind, row.id),
            kind: row.kind.clone(),
            queue: queue(&row.queue),
            can_act: Some(row.can_act),
            action_kind: None,
            relationships: row.relationships.clone(),
            updated_at: row.updated_at,
            source_id: Some(row.id.clone()),
            presentation: Some(WorkItemPresentation {
                title: row.title.clone(),
                detail: row.detail.clone(),
                status: row.status.clone(),
                due_at: (row.due_at != 0).then_some(row.due_at),
                responsible_queue: row.responsible_queue.clone(),
                next_action: row.next_action.clone(),
                blocker: row.blocker.clone(),
            }),
            href: row.href.clone(),
        })
        .collect()
}

/// One already-presented retirement-clearance work row. Work
/// Projection does not depend on the People Payroll crate: the
/// composition binding reads the owner items (visibility filter
/// owner-side), applies the enforced people-lifecycle filter stage
/// when forced, and converts field-for-field into this transport
/// row. The retained `category`/`setupReason` fields have no
/// WorkItemFact slot and are not carried.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RetirementWorkPresentationRow {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: String,
    pub can_act: bool,
    pub action_kind: Option<String>,
    pub responsible_queue: String,
    pub next_action: Option<String>,
    pub due_at: Option<i64>,
    pub relationships: Vec<String>,
}

/// Mirrors `retirementWork` presentation rows into availability facts.
pub fn retirement_items(rows: &[RetirementWorkPresentationRow]) -> Vec<WorkItemFact> {
    rows.iter()
        .map(|row| WorkItemFact {
            category: None,
            setup_reason: None,
            id: format!("{}:{}", row.kind, row.id),
            kind: row.kind.clone(),
            queue: queue(&row.queue),
            can_act: Some(row.can_act),
            action_kind: row.action_kind.clone(),
            relationships: row.relationships.clone(),
            updated_at: row.updated_at,
            source_id: Some(row.id.clone()),
            presentation: Some(WorkItemPresentation {
                title: row.title.clone(),
                detail: row.detail.clone(),
                status: row.status.clone(),
                due_at: row.due_at,
                responsible_queue: row.responsible_queue.clone(),
                next_action: row.next_action.clone().unwrap_or_default(),
                blocker: None,
            }),
            href: row.href.clone(),
        })
        .collect()
}

/// One already-presented supplier-payment-batch work row. Work
/// Projection does not depend on the Finance crate: the composition
/// binding resolves the aggregate purchase fact + source-only flag,
/// reads the owner rows, applies `supplier_batch_work_items`
/// (history gate + settle drain), and converts field-for-field
/// into this transport row.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SupplierBatchWorkPresentationRow {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: String,
    pub can_act: bool,
    pub action_kind: String,
    pub responsible_queue: String,
    pub next_action: String,
    pub relationships: Vec<String>,
}

/// Mirrors `supplierBatchWork` presentation rows into availability facts.
pub fn supplier_batch_items(rows: &[SupplierBatchWorkPresentationRow]) -> Vec<WorkItemFact> {
    rows.iter()
        .map(|row| WorkItemFact {
            category: None,
            setup_reason: None,
            id: format!("{}:{}", row.kind, row.id),
            kind: row.kind.clone(),
            queue: queue(&row.queue),
            can_act: Some(row.can_act),
            action_kind: Some(row.action_kind.clone()),
            relationships: row.relationships.clone(),
            updated_at: row.updated_at,
            source_id: Some(row.id.clone()),
            presentation: Some(WorkItemPresentation {
                title: row.title.clone(),
                detail: row.detail.clone(),
                status: row.status.clone(),
                due_at: None,
                responsible_queue: row.responsible_queue.clone(),
                next_action: row.next_action.clone(),
                blocker: None,
            }),
            href: row.href.clone(),
        })
        .collect()
}

/// One already-presented people-lifecycle row. Work Projection does
/// not depend on the People Payroll crate: the composition binding
/// projects the actor, binds the Identity reviews read, reads the
/// owner items, applies the enforced purchase filter stage, and
/// converts field-for-field into this transport row. The retained
/// item's `category` and `setupReason` have no availability-fact
/// slot and are dropped here (exactly as `fieldFinancialWork`);
/// queue/canAct/blocker/responsible already encode their retained
/// decisions.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PeopleLifecycleWorkPresentationRow {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: String,
    pub can_act: Option<bool>,
    pub action_kind: Option<String>,
    pub responsible_queue: String,
    pub next_action: Option<String>,
    pub due_at: Option<i64>,
    pub blocker: Option<String>,
    pub relationships: Vec<String>,
}

/// Mirrors `peopleLifecycleWork` presentation rows into availability facts.
pub fn people_lifecycle_items(rows: &[PeopleLifecycleWorkPresentationRow]) -> Vec<WorkItemFact> {
    rows.iter()
        .map(|row| WorkItemFact {
            category: None,
            setup_reason: None,
            id: format!("{}:{}", row.kind, row.id),
            kind: row.kind.clone(),
            queue: queue(&row.queue),
            can_act: row.can_act,
            action_kind: row.action_kind.clone(),
            relationships: row.relationships.clone(),
            updated_at: row.updated_at,
            source_id: Some(row.id.clone()),
            presentation: Some(WorkItemPresentation {
                title: row.title.clone(),
                detail: row.detail.clone(),
                status: row.status.clone(),
                due_at: row.due_at,
                responsible_queue: row.responsible_queue.clone(),
                next_action: row.next_action.clone().unwrap_or_default(),
                blocker: row.blocker.clone(),
            }),
            href: row.href.clone(),
        })
        .collect()
}

pub struct BenefitElectionWorkRow {
    pub election: BenefitElectionRow,
    /// Owner read fact; the workspace election row does not carry it.
    pub acknowledged_by: Option<String>,
}

/// Mirrors `benefitWorkItems` for the workspace election rows.
pub fn benefit_election_items(
    rows: &[BenefitElectionWorkRow],
    actor_person_id: &str,
    actor_user_id: &str,
    can_review: bool,
) -> Vec<WorkItemFact> {
    rows.iter()
        .map(|row| {
            let election = &row.election;
            let review = matches!(election.status.as_str(), "submitted" | "acknowledged");
            let own = election.person_id == actor_person_id;
            let can_act = if review {
                can_review
                    && (election.status != "acknowledged"
                        || row.acknowledged_by.as_deref() != Some(actor_user_id))
            } else {
                own
            };
            WorkItemFact {
                category: None,
                setup_reason: None,
                id: format!("benefit_enrollment:{}", election.id),
                kind: "benefit_enrollment".into(),
                queue: if can_act {
                    WorkQueue::Todo
                } else {
                    WorkQueue::Waiting
                },
                can_act: Some(can_act),
                action_kind: None,
                relationships: {
                    let mut values = vec![if own {
                        "requested".to_owned()
                    } else {
                        "team".to_owned()
                    }];
                    if review {
                        values.push("approval".to_owned());
                    }
                    values
                },
                updated_at: election.updated_at,
                source_id: Some(election.id.clone()),
                presentation: None,
                href: format!("/benefits/{}", election.id),
            }
        })
        .collect()
}

/// One bound benefit read: the active election rows (the retained
/// `benefitWork` filters out `released`/`cancelled` before mapping) plus
/// the workspace purchase settle-existing fact. `None` is disabled mode or
/// no purchase requirement, which the retained redaction leaves untouched.
pub struct BenefitWorkRows {
    pub rows: Vec<BenefitElectionWorkRow>,
    pub settle_existing: Option<bool>,
}

/// Mirrors the retained purchase redaction in `benefitWork`: without
/// settle-existing authority the items stay visible as history but lose
/// their action fact, their todo queue and their approval relationship.
pub fn redact_benefit_items(items: &mut [WorkItemFact], settle_existing: Option<bool>) {
    if settle_existing == Some(false) {
        for item in items {
            item.can_act = Some(false);
            item.queue = WorkQueue::Waiting;
            item.relationships.retain(|value| value != "approval");
        }
    }
}

/// Percent-encodes one path segment exactly like the retained
/// `encodeURIComponent` calls in the domain-work hrefs.
fn encode_uri_component(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            )
        {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// Exact retained `minorToDecimal` at scale 2.
fn minor_to_decimal(value: i64) -> String {
    let negative = value < 0;
    let absolute = value.unsigned_abs();
    format!(
        "{}{}.{:02}",
        if negative { "-" } else { "" },
        absolute / 100,
        absolute % 100
    )
}

fn presentation(
    title: String,
    detail: String,
    status: &str,
    responsible_queue: &str,
    next_action: &str,
    blocker: Option<String>,
    due_at: Option<i64>,
) -> Option<WorkItemPresentation> {
    Some(WorkItemPresentation {
        title,
        detail,
        status: status.to_owned(),
        due_at,
        responsible_queue: responsible_queue.to_owned(),
        next_action: next_action.to_owned(),
        blocker,
    })
}

/// One People-owned expense read row plus the presentation/purchase facts the
/// retained TypeScript expense read model attaches (`can_post`, `can_pay`,
/// `can_decide`, `current_approver_id`, `approval_blocked_reason` and the
/// `expense_purchase_*` markers). A missing (`None`) purchase marker retains
/// the original disabled-mode policy, exactly like the TypeScript
/// `!== 0` checks.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpenseWorkRow {
    pub id: String,
    pub legal_name: String,
    pub merchant: Option<String>,
    pub currency: Option<String>,
    pub amount_minor: Option<i64>,
    pub tax_minor: i64,
    pub outstanding_minor: Option<i64>,
    pub status: String,
    pub workflow_version: i64,
    pub workflow_stage: Option<String>,
    pub created_by: String,
    pub prepared_by: Option<String>,
    pub claimant_user_id: Option<String>,
    pub approved_by: Option<String>,
    pub cancelled_at: Option<i64>,
    pub current_approver_id: Option<String>,
    pub can_decide: i64,
    pub can_post: i64,
    pub can_pay: i64,
    pub approval_blocked_reason: Option<String>,
    pub expense_purchase_new_work: Option<i64>,
    pub expense_purchase_settle_existing: Option<i64>,
    pub updated_at: i64,
}

#[derive(Clone)]
pub struct ExpenseWorkAuthority<'a> {
    pub actor_user_id: &'a str,
    pub can_post_expenses: bool,
    pub can_pay: bool,
    pub can_manage_iam: bool,
    pub finance_scope: bool,
    /// Alias-aware identity (owner `samePerson`): the edit/review
    /// predicates consult it, while application-level independence
    /// and ownership stay exact-actor as retained.
    pub same_person: &'a dyn Fn(&str) -> bool,
}

impl std::fmt::Debug for ExpenseWorkAuthority<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExpenseWorkAuthority")
            .field("actor_user_id", &self.actor_user_id)
            .field("can_post_expenses", &self.can_post_expenses)
            .field("can_pay", &self.can_pay)
            .field("can_manage_iam", &self.can_manage_iam)
            .field("finance_scope", &self.finance_scope)
            .field("same_person", &"Fn")
            .finish()
    }
}

/// Mirrors the expense branch of `getDomainWork`
/// (`application/domain-work.ts`): exact-actor (no alias) independence and
/// ownership, the retained post/reimburse posting rules and the
/// new-work/settle-existing purchase markers.
pub fn expense_items(
    rows: &[ExpenseWorkRow],
    authority: &ExpenseWorkAuthority<'_>,
) -> Vec<WorkItemFact> {
    let actor = authority.actor_user_id;
    let matches_actor = |value: &Option<String>| value.as_deref() == Some(actor);
    rows.iter()
        .filter_map(|row| {
            let independent = row.created_by != actor
                && !matches_actor(&row.prepared_by)
                && !matches_actor(&row.claimant_user_id);
            let own = !independent;
            // Missing markers retain the original disabled-mode policy.
            let may_settle = row.expense_purchase_settle_existing != Some(0);
            let post = may_settle
                && (row.can_post == 1
                    || (row.workflow_version != 2
                        && authority.finance_scope
                        && independent
                        && authority.can_post_expenses
                        && row.status == "approved"));
            let reimburse = may_settle
                && (if row.workflow_version == 2 {
                    row.can_pay == 1
                } else {
                    authority.finance_scope
                        && independent
                        && authority.can_pay
                        && row.status == "posted"
                });
            let same = authority.same_person;
            let may_edit = row.cancelled_at.is_none()
                && matches!(row.status.as_str(), "draft" | "rejected")
                && (same(&row.created_by)
                    || row.claimant_user_id.as_deref().is_some_and(same));
            let can_edit = row.expense_purchase_new_work != Some(0) && may_edit;
            let review_independent = !same(&row.created_by)
                && !row.prepared_by.as_deref().is_some_and(same)
                && !row.claimant_user_id.as_deref().is_some_and(same);
            // `canReviewExpense` = settle-existing marker && `mayReviewExpense`.
            let may_review = may_settle
                && row.can_decide == 1
                && (row.workflow_version == 2
                    || row
                        .current_approver_id
                        .as_deref()
                        .is_some_and(same))
                && row.status == "in_review"
                && review_independent;
            let actionable = can_edit || may_review || post || reimburse;
            let blocked_for_manager = row
                .approval_blocked_reason
                .as_deref()
                .is_some_and(|reason| !reason.is_empty())
                && authority.can_manage_iam;
            let settled_history = row.approved_by.as_deref() == Some(actor)
                && matches!(row.status.as_str(), "reimbursed" | "cancelled");
            if !actionable && !own && !blocked_for_manager && !settled_history {
                return None;
            }
            let terminal = matches!(row.status.as_str(), "reimbursed" | "cancelled");
            let stage = row.workflow_stage.as_deref().unwrap_or("");
            let next_action = if matches!(row.status.as_str(), "draft" | "rejected") {
                "Complete and submit claim"
            } else if stage == "accounts_review" {
                "Verify documents and prepare accounting details"
            } else if stage == "gl_posting" {
                "Review Debit / Credit and post GL"
            } else if stage == "accounts_approval" {
                "Approve accounting for GL review"
            } else if stage == "payment" || reimburse {
                "Record payment with a bank slip"
            } else if row.status == "in_review" {
                "Review receipt and business purpose"
            } else if terminal {
                "No further action"
            } else {
                "Wait for the responsible queue"
            };
            let responsible_queue = if stage == "accounts_review" {
                "Accounts review"
            } else if stage == "accounts_approval" {
                "Accounts manager"
            } else if stage == "payment" || reimburse {
                "Treasury"
            } else if row.status == "in_review" {
                "Department approval"
            } else if own {
                "Claimant"
            } else {
                "Expense processing"
            };
            let mut relationships = Vec::new();
            if own {
                relationships.push("requested".to_owned());
            }
            if may_review || post {
                relationships.push("approval".to_owned());
            }
            if reimburse {
                relationships.push("assigned".to_owned());
            }
            let outstanding = row
                .outstanding_minor
                .unwrap_or_else(|| row.amount_minor.unwrap_or(0) + row.tax_minor);
            let detail_lead = if actionable {
                if row.status == "in_review" {
                    "Review receipt and business purpose"
                } else if post {
                    "Post approved obligation"
                } else if reimburse {
                    "Record reimbursement"
                } else {
                    "Complete and submit claim"
                }
            } else if terminal {
                "Expense completed"
            } else {
                "Waiting for expense processing"
            };
            let merchant = row
                .merchant
                .as_deref()
                .filter(|value| !value.is_empty())
                .unwrap_or("Expense draft");
            let title = format!("{} · {}", row.legal_name, merchant);
            let detail = format!(
                "{} · {} {}",
                detail_lead,
                row.currency.as_deref().unwrap_or(""),
                minor_to_decimal(outstanding)
            );
            Some(WorkItemFact {
                category: None,
                setup_reason: None,
                id: format!("expense:{}", row.id),
                kind: "expense".into(),
                queue: if actionable {
                    WorkQueue::Todo
                } else if terminal {
                    WorkQueue::Completed
                } else {
                    WorkQueue::Waiting
                },
                can_act: Some(actionable),
                action_kind: Some(
                    if may_review && stage != "accounts_review" {
                        "approval"
                    } else {
                        "work"
                    }
                    .into(),
                ),
                relationships,
                updated_at: row.updated_at,
                source_id: Some(row.id.clone()),
                presentation: presentation(
                    title,
                    detail,
                    &row.status,
                    responsible_queue,
                    next_action,
                    None,
                    None,
                ),
                href: format!("/expenses/{}", row.id),
            })
        })
        .collect()
}

/// One Inventory count row plus its per-row purchase axes
/// (`countSourceAccess(id)` new-work/settle-existing; `None` is a disabled
/// mode or a map miss, which the retained ports treat as admitted).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StockCountWorkRow {
    pub id: String,
    pub number: String,
    pub warehouse_name: String,
    pub status: String,
    pub created_by: String,
    pub prepared_by: Option<String>,
    pub approved_by: Option<String>,
    pub initial_physical_source: bool,
    pub manufacturing_initial_physical_source: bool,
    pub purchase_new_work: Option<bool>,
    pub purchase_settle_existing: Option<bool>,
    pub updated_at: i64,
}

pub struct StockCountWorkAuthority<'a> {
    pub actor_user_id: &'a str,
    pub can_prepare: bool,
    pub can_approve: bool,
    pub same_person: &'a dyn Fn(&str) -> bool,
}

/// Mirrors the stock-count branch of `getDomainWork`: edit/review predicates
/// from the Inventory count domain, intersected with the per-row purchase
/// axes, then the retained own/approved-posted retention rule.
pub fn stock_count_items(
    rows: &[StockCountWorkRow],
    authority: &StockCountWorkAuthority<'_>,
) -> Vec<WorkItemFact> {
    let same = authority.same_person;
    rows.iter()
        .filter_map(|row| {
            let own = same(&row.created_by)
                || row.prepared_by.as_deref().is_some_and(same);
            let editable = authority.can_prepare
                && matches!(row.status.as_str(), "draft" | "rejected")
                && own
                && row.purchase_new_work.unwrap_or(true);
            let review = authority.can_approve
                && matches!(row.status.as_str(), "submitted" | "approved")
                && !own
                && row.purchase_settle_existing.unwrap_or(true);
            if !editable
                && !review
                && !own
                && !(row.approved_by.as_deref() == Some(authority.actor_user_id)
                    && row.status == "posted")
            {
                return None;
            }
            let terminal = matches!(row.status.as_str(), "posted" | "cancelled");
            let detail = if review {
                "Review physical count and post inventory adjustment"
            } else if editable {
                "Complete and submit physical count"
            } else if terminal {
                "Stock count completed"
            } else {
                "Waiting for independent finance review"
            };
            let mut relationships = Vec::new();
            if own {
                relationships.push("requested".to_owned());
            }
            if review {
                relationships.push("approval".to_owned());
            }
            if editable {
                relationships.push("assigned".to_owned());
            }
            let href = if row.manufacturing_initial_physical_source {
                format!(
                    "/production/manufacturing/settings/initial-stock/{}",
                    encode_uri_component(&row.id)
                )
            } else if row.initial_physical_source {
                format!(
                    "/customers-sales/sales/settings/initial-stock/{}",
                    encode_uri_component(&row.id)
                )
            } else {
                format!("/stock-counts/{}", row.id)
            };
            let title = format!("{} · {}", row.number, row.warehouse_name);
            Some(WorkItemFact {
                category: None,
                setup_reason: None,
                id: format!("stock_count:{}", row.id),
                kind: "stock_count".into(),
                queue: if editable || review {
                    WorkQueue::Todo
                } else if terminal {
                    WorkQueue::Completed
                } else {
                    WorkQueue::Waiting
                },
                can_act: Some(editable || review),
                action_kind: Some(
                    if review && row.status == "submitted" {
                        "approval"
                    } else {
                        "work"
                    }
                    .into(),
                ),
                relationships,
                updated_at: row.updated_at,
                source_id: Some(row.id.clone()),
                presentation: presentation(
                    title,
                    detail.to_owned(),
                    &row.status,
                    if review {
                        "Finance review"
                    } else {
                        "Warehouse"
                    },
                    detail,
                    None,
                    None,
                ),
                href,
            })
        })
        .collect()
}

/// One Inventory transfer row plus its source-level purchase axes
/// (`transferSourceAccess` new-work/settle-existing; `None` admits).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransferWorkRow {
    pub id: String,
    pub number: String,
    pub source_warehouse_name: String,
    pub target_warehouse_name: String,
    pub source_branch_id: Option<String>,
    pub target_branch_id: Option<String>,
    pub delivery_mode: Option<String>,
    pub status: String,
    pub created_by: String,
    pub prepared_by: Option<String>,
    pub approved_by: Option<String>,
    pub purchase_new_work: Option<bool>,
    pub purchase_settle_existing: Option<bool>,
    pub updated_at: i64,
}

pub struct TransferWorkAuthority<'a> {
    pub actor_user_id: &'a str,
    pub branch_id: Option<&'a str>,
    pub can_prepare: bool,
    pub can_review: bool,
    pub same_person: &'a dyn Fn(&str) -> bool,
}

/// Mirrors the transfer branch of `getDomainWork`: edit/review predicates
/// from the Inventory transfer domain intersected with the purchase axes,
/// then the retained own/approved-terminal retention rule.
pub fn transfer_items(
    rows: &[TransferWorkRow],
    authority: &TransferWorkAuthority<'_>,
) -> Vec<WorkItemFact> {
    let same = authority.same_person;
    rows.iter()
        .filter_map(|row| {
            let own = same(&row.created_by)
                || row.prepared_by.as_deref().is_some_and(same);
            let editable = authority.can_prepare
                && authority
                    .branch_id
                    .is_none_or(|branch| row.source_branch_id.as_deref() == Some(branch))
                && matches!(row.status.as_str(), "draft" | "rejected")
                && own
                && row.purchase_new_work.unwrap_or(true);
            let review = authority.can_review
                && authority.branch_id.is_none_or(|branch| {
                    authority.can_prepare && row.target_branch_id.as_deref() == Some(branch)
                })
                && row.status == "submitted"
                && !own
                && row.purchase_settle_existing.unwrap_or(true);
            let terminal = matches!(row.status.as_str(), "posted" | "cancelled");
            if !editable
                && !review
                && !own
                && !(row.approved_by.as_deref() == Some(authority.actor_user_id) && terminal)
            {
                return None;
            }
            let detail = if review {
                "Confirm receiving quantities and post transfer"
            } else if editable {
                "Complete and submit warehouse transfer"
            } else if terminal {
                "Warehouse transfer completed"
            } else {
                "Waiting for receiving review"
            };
            let mut relationships = Vec::new();
            if own {
                relationships.push("requested".to_owned());
            }
            if review {
                relationships.push("approval".to_owned());
            }
            if editable {
                relationships.push("assigned".to_owned());
            }
            let title = format!(
                "{} · {} → {}",
                row.number, row.source_warehouse_name, row.target_warehouse_name
            );
            Some(WorkItemFact {
                category: None,
                setup_reason: None,
                id: format!("transfer:{}", row.id),
                kind: "transfer".into(),
                queue: if editable || review {
                    WorkQueue::Todo
                } else if terminal {
                    WorkQueue::Completed
                } else {
                    WorkQueue::Waiting
                },
                can_act: Some(editable || review),
                action_kind: Some(
                    if review
                        && row.status == "submitted"
                        && row.delivery_mode.as_deref() == Some("transit")
                    {
                        "approval"
                    } else {
                        "work"
                    }
                    .into(),
                ),
                relationships,
                updated_at: row.updated_at,
                source_id: Some(row.id.clone()),
                presentation: presentation(
                    title,
                    detail.to_owned(),
                    &row.status,
                    if review {
                        "Receiving warehouse"
                    } else {
                        "Source warehouse"
                    },
                    detail,
                    None,
                    None,
                ),
                href: format!("/stock-transfers/{}", row.id),
            })
        })
        .collect()
}

/// One Operations staff-task row plus its retained `taskWorkState` facts
/// (permitted actions, blocked reason and current approver name).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StaffTaskWorkRow {
    pub id: String,
    pub title: String,
    pub state: String,
    pub assignee_name: String,
    pub assignee_user_id: String,
    pub creator_user_id: String,
    pub project_title: Option<String>,
    pub due_at: Option<i64>,
    pub updated_at: i64,
    pub permitted_actions: Vec<String>,
    pub blocked_reason: Option<String>,
    pub current_approver_name: Option<String>,
}

/// Mirrors `getStaffWork`: every visible task is retained; the queue follows
/// actionable permitted actions, then terminal state.
pub fn staff_task_items(rows: &[StaffTaskWorkRow], actor_user_id: &str) -> Vec<WorkItemFact> {
    rows.iter()
        .map(|row| {
            let actionable = row.permitted_actions.iter().any(|action| {
                matches!(
                    action.as_str(),
                    "edit"
                        | "submit"
                        | "start"
                        | "save-progress"
                        | "complete"
                        | "approve"
                        | "reject"
                )
            });
            let terminal = matches!(row.state.as_str(), "completed" | "cancelled");
            let can_approve = row
                .permitted_actions
                .iter()
                .any(|action| action == "approve");
            let responsible_queue = row
                .current_approver_name
                .clone()
                .unwrap_or_else(|| row.assignee_name.clone());
            let detail = if let Some(blocked) = &row.blocked_reason {
                format!("Blocked: {blocked}")
            } else if let Some(approver) = &row.current_approver_name {
                format!("Awaiting {approver}")
            } else {
                format!(
                    "{} · {}",
                    row.assignee_name,
                    row.project_title.as_deref().unwrap_or("Operational task")
                )
            };
            let mut relationships = Vec::new();
            if row.creator_user_id == actor_user_id {
                relationships.push("requested".to_owned());
            }
            if row.assignee_user_id == actor_user_id {
                relationships.push("assigned".to_owned());
            }
            if can_approve {
                relationships.push("approval".to_owned());
            }
            WorkItemFact {
                category: None,
                setup_reason: None,
                id: format!("staff_task:{}", row.id),
                kind: "staff_task".into(),
                queue: if actionable {
                    WorkQueue::Todo
                } else if terminal {
                    WorkQueue::Completed
                } else {
                    WorkQueue::Waiting
                },
                can_act: Some(actionable),
                action_kind: Some(if can_approve { "approval" } else { "work" }.into()),
                relationships,
                updated_at: row.updated_at,
                source_id: Some(row.id.clone()),
                presentation: presentation(
                    row.title.clone(),
                    detail,
                    &row.state,
                    &responsible_queue,
                    // Retained staff items carry no nextAction field.
                    "",
                    row.blocked_reason.clone(),
                    row.due_at,
                ),
                href: format!("/staff-tasks/{}", row.id),
            }
        })
        .collect()
}

/// One People leave row as the retained `getWork` read shapes it: queue and
/// approval facts are already decided by that read, so this mapping only
/// applies the `work-items.ts` leave projection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LeaveWorkRow {
    pub id: String,
    pub number: String,
    pub state: String,
    pub start_date: String,
    pub days: i64,
    pub handover_note: String,
    pub queue: String,
    pub is_approval: bool,
    pub current_approver: Option<String>,
    pub blocked_reason: Option<String>,
    pub created_by: String,
    pub updated_at: i64,
}

/// Mirrors the leave job in `application/work-items.ts`. The retained item
/// carries no `canAct` fact, so `can_act` stays `None`.
pub fn leave_items(rows: &[LeaveWorkRow], actor_user_id: &str) -> Vec<WorkItemFact> {
    rows.iter()
        .map(|row| {
            let detail = if let Some(blocked) = &row.blocked_reason {
                blocked.clone()
            } else if let Some(approver) = &row.current_approver {
                format!("Awaiting {approver}")
            } else {
                format!(
                    "{} · {} days · {}",
                    row.start_date, row.days, row.handover_note
                )
            };
            let responsible_queue = row
                .current_approver
                .clone()
                .unwrap_or_else(|| "Requester".to_owned());
            let mut relationships = Vec::new();
            if row.created_by == actor_user_id {
                relationships.push("requested".to_owned());
            }
            if row.is_approval {
                relationships.push("approval".to_owned());
            }
            WorkItemFact {
                category: None,
                setup_reason: None,
                id: format!("leave:{}", row.id),
                kind: "leave".into(),
                queue: queue(&row.queue),
                can_act: None,
                action_kind: Some(if row.is_approval { "approval" } else { "work" }.into()),
                relationships,
                updated_at: row.updated_at,
                source_id: Some(row.id.clone()),
                presentation: presentation(
                    format!("Leave request · {}", row.number),
                    detail,
                    &row.state,
                    &responsible_queue,
                    // Retained leave items carry no nextAction field.
                    "",
                    row.blocked_reason.clone(),
                    None,
                ),
                href: format!("/tasks/people_payroll/{}", row.id),
            }
        })
        .collect()
}

pub struct CustomerDuplicateAuthority {
    pub can_read: bool,
    pub can_sales: bool,
    pub can_approve: bool,
}

/// Mirrors `customerDuplicateWork`: review/merge eligibility is per-row
/// (pending/duplicate status, active unmerged pair, independence from the
/// creator, and the owner row's actor-eligible fact), gated globally by
/// `commerce.approve`. This matches both the retained TypeScript workspace
/// mapping and the Rust owner's own `can_review`/`can_merge` row methods.
pub fn customer_duplicate_items(
    rows: &[DuplicateReviewRow],
    actor_user_id: &str,
    authority: &CustomerDuplicateAuthority,
) -> Vec<WorkItemFact> {
    if !authority.can_read || !authority.can_sales {
        return Vec::new();
    }
    rows.iter()
        .map(|row| {
            let eligible = authority.can_approve && row.actor_eligible;
            let independent = row.created_by != actor_user_id;
            let can_review = row.status == "pending" && independent && eligible;
            let pair_active = row.left_status == "active"
                && row.right_status == "active"
                && row.left_merged_into_id.is_none()
                && row.right_merged_into_id.is_none();
            let can_merge = row.status == "duplicate" && pair_active && independent && eligible;
            let can_act = can_review || can_merge;
            let completed = row.status != "pending";
            WorkItemFact {
                category: None,
                setup_reason: None,
                id: format!("customer_duplicate:{}", row.id),
                kind: "customer_duplicate".into(),
                queue: if can_act {
                    WorkQueue::Todo
                } else if !completed {
                    WorkQueue::Waiting
                } else {
                    WorkQueue::Completed
                },
                can_act: Some(can_act),
                action_kind: Some(if can_review { "approval" } else { "work" }.into()),
                relationships: vec![if row.created_by == actor_user_id {
                    "requested".to_owned()
                } else if can_act {
                    "approval".to_owned()
                } else {
                    "team".to_owned()
                }],
                updated_at: row.updated_at,
                source_id: Some(row.id.clone()),
                presentation: None,
                href: format!("/customer-duplicates/{}", row.id),
            }
        })
        .collect()
}

pub struct CustomerAccessAuthority {
    pub can_read: bool,
    pub can_sales: bool,
    pub can_approve: bool,
}

/// One bound customer-access read: the binding rows plus the Portal
/// purchase new-work fact. `None` is disabled mode (no redaction). Rows
/// the purchase gate refuses on history never reach this struct — the
/// retained adapter returns an empty queue in that case.
pub struct CustomerAccessWorkRows {
    pub rows: Vec<AccessBindingRow>,
    pub purchase_new_work: Option<bool>,
}

/// Mirrors the per-row rules of `customerAccessWork`: reviewability is
/// pending + actor-eligible + `commerce.approve`; a pending row past its
/// expiry is completed history displayed as `expired`, while its
/// relationship still follows the raw reviewability fact.
pub fn customer_access_items(
    rows: &[AccessBindingRow],
    actor_user_id: &str,
    authority: &CustomerAccessAuthority,
    now: i64,
) -> Vec<WorkItemFact> {
    if !authority.can_read || !authority.can_sales {
        return Vec::new();
    }
    rows.iter()
        .map(|row| {
            let can_review = row.status == "pending" && row.actor_eligible && authority.can_approve;
            let pending_live = row.status == "pending" && row.expires_at > now;
            let status = if row.expires_at <= now {
                "expired".to_owned()
            } else {
                row.status.clone()
            };
            let can_act = pending_live && can_review;
            let title = format!("Customer access · {}", row.order_number);
            let detail = "Verify the recipient and authority evidence before sharing this source."
                .to_owned();
            WorkItemFact {
                category: None,
                setup_reason: None,
                id: format!("customer_access:{}", row.id),
                kind: "customer_access".into(),
                queue: if pending_live {
                    if can_review {
                        WorkQueue::Todo
                    } else {
                        WorkQueue::Waiting
                    }
                } else {
                    WorkQueue::Completed
                },
                can_act: Some(can_act),
                action_kind: Some("work".into()),
                relationships: vec![
                    if row.created_by == actor_user_id {
                        "requested"
                    } else if can_review {
                        "approval"
                    } else {
                        "team"
                    }
                    .to_owned(),
                ],
                updated_at: row.updated_at,
                source_id: Some(row.id.clone()),
                presentation: Some(WorkItemPresentation {
                    title,
                    detail,
                    status: status.clone(),
                    due_at: None,
                    responsible_queue: "Independent sales manager".into(),
                    next_action: if pending_live {
                        "Review or revoke the access request"
                    } else {
                        "Read retained access evidence"
                    }
                    .into(),
                    blocker: (pending_live && row.reviewers == 0).then(|| {
                        "No eligible independent sales manager; administrator coverage is required"
                            .into()
                    }),
                }),
                href: format!("/customer-access/{}", encode_uri_component(&row.id)),
            }
        })
        .collect()
}

/// Mirrors the retained Portal purchase redaction in the owner adapter:
/// without new-work authority the items stay visible as history but lose
/// their action fact, their todo queue and their approval relationship.
pub fn redact_customer_access_items(items: &mut [WorkItemFact], purchase_new_work: Option<bool>) {
    if purchase_new_work == Some(false) {
        for item in items {
            item.can_act = Some(false);
            if item.queue != WorkQueue::Completed {
                item.queue = WorkQueue::Waiting;
            }
            item.relationships.retain(|value| value != "approval");
        }
    }
}

pub struct CustomerIdentityAuthority {
    pub can_read: bool,
    pub can_sales: bool,
    pub can_approve: bool,
}

/// Mirrors `customerIdentityWork`: reviewability is pending + independent
/// of the creator + actor-eligible + `commerce.approve`. The workspace
/// resubmit fact (`canResubmit`) is a detail/read fact only; the retained
/// work listing never actions a rejected row, so it is not surfaced here.
pub fn customer_identity_items(
    rows: &[IdentityChangeRow],
    actor_user_id: &str,
    authority: &CustomerIdentityAuthority,
) -> Vec<WorkItemFact> {
    if !authority.can_read || !authority.can_sales {
        return Vec::new();
    }
    rows.iter()
        .map(|row| {
            let pending = row.status == "pending";
            let can_review = pending
                && row.created_by != actor_user_id
                && row.actor_eligible
                && authority.can_approve;
            WorkItemFact {
            category: None,
            setup_reason: None,
                id: format!("customer_identity:{}", row.id),
                kind: "customer_identity".into(),
                queue: if pending {
                    if can_review {
                        WorkQueue::Todo
                    } else {
                        WorkQueue::Waiting
                    }
                } else {
                    WorkQueue::Completed
                },
                can_act: Some(can_review),
                action_kind: Some(if can_review { "approval" } else { "work" }.into()),
                relationships: vec![
                    if row.created_by == actor_user_id {
                        "requested"
                    } else if can_review {
                        "approval"
                    } else {
                        "team"
                    }
                    .to_owned(),
                ],
                updated_at: row.updated_at,
                source_id: Some(row.id.clone()),
                presentation: Some(WorkItemPresentation {
                    title: format!("Identity change · {}", row.customer_name),
                    detail:
                        "Review the before/after identity snapshot before changing the customer master."
                            .into(),
                    status: row.status.clone(),
                    due_at: None,
                    responsible_queue: "Independent Company sales manager".into(),
                    next_action: if pending {
                        "Review the identity change"
                    } else {
                        "Read retained identity evidence"
                    }
                    .into(),
                    blocker: (pending && !can_review)
                        .then(|| "Awaiting an eligible independent Company sales manager".into()),
                }),
                href: format!("/customer-identity/{}", encode_uri_component(&row.id)),
            }
        })
        .collect()
}

/// One bound quality-alert read row: the owner alert row plus its
/// per-hold purchase settle-existing fact (`None` is disabled mode). Rows
/// without purchase history are dropped by the binding, mirroring the
/// retained adapter's per-source history gate.
pub struct QualityAlertWorkRow {
    pub alert: QualityAlertRow,
    pub settle_existing: Option<bool>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct QualityAlertAuthority {
    pub can_read: bool,
    pub department_scope: bool,
    pub can_inspect: bool,
    pub can_release: bool,
}

/// Days-from-civil (Howard Hinnant's algorithm) for a `YYYY-MM-DD` date.
fn due_date_epoch_ms(value: &str) -> Option<i64> {
    let mut parts = value.split('-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: i64 = parts.next()?.parse().ok()?;
    let day: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let shifted_year = if month <= 2 { year - 1 } else { year };
    let era = if shifted_year >= 0 {
        shifted_year
    } else {
        shifted_year - 399
    } / 400;
    let year_of_era = shifted_year - era * 400;
    let day_of_year = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    Some((era * 146_097 + day_of_era - 719_468) * 86_400_000)
}

/// Mirrors `qualityAlertWork`, designed against `merge_work_items`: the
/// alert fact's `source_id` is the prefixed native hold key
/// (`quality_hold:{hold_id}`) the merge looks up, its id stays the alert's
/// own prefixed id, and a settled-out row loses its action fact and its
/// assigned/approval relationships exactly like the retained adapter.
pub fn quality_alert_items(
    rows: &[QualityAlertWorkRow],
    authority: &QualityAlertAuthority,
) -> Vec<WorkItemFact> {
    if !authority.can_read || authority.department_scope {
        return Vec::new();
    }
    rows.iter()
        .map(|row| {
            let alert = &row.alert;
            let completed = alert.is_complete();
            let overdue = alert.phase == AlertPhase::Overdue;
            let mut can_act = !completed
                && alert.can_ack != 0
                && (authority.can_inspect || authority.can_release);
            let mut relationships = vec![if can_act { "assigned" } else { "team" }.to_owned()];
            if row.settle_existing == Some(false) {
                can_act = false;
                relationships.retain(|value| value != "assigned" && value != "approval");
            }
            WorkItemFact {
            category: None,
            setup_reason: None,
                id: format!("quality_alert:{}", alert.id),
                kind: "quality_alert".into(),
                queue: if completed {
                    WorkQueue::Completed
                } else if can_act {
                    WorkQueue::Todo
                } else {
                    WorkQueue::Waiting
                },
                can_act: Some(can_act),
                action_kind: Some("work".into()),
                relationships,
                updated_at: alert.acknowledged_at.unwrap_or(alert.detected_at),
                source_id: Some(format!("quality_hold:{}", alert.hold_id)),
                presentation: Some(WorkItemPresentation {
                    title: format!(
                        "{} · {}",
                        if overdue {
                            "Overdue quality hold"
                        } else {
                            "Quality hold due soon"
                        },
                        alert.product_name
                    ),
                    detail: format!("{} · due {}", alert.warehouse_name, alert.due_date),
                    status: if completed {
                        "acknowledged".to_owned()
                    } else {
                        alert.phase.as_str().to_owned()
                    },
                    due_at: due_date_epoch_ms(&alert.due_date),
                    responsible_queue: "Eligible Quality inspector or manager".into(),
                    next_action: if completed {
                        "Follow the recorded quality recovery plan"
                    } else if overdue {
                        "Take responsibility and record the overdue follow-up plan"
                    } else {
                        "Prepare the next inspection or release action"
                    }
                    .into(),
                    blocker: (!completed && alert.recipients == 0).then(|| {
                        "No eligible Quality recipient; Company administrator must assign quality authority"
                            .into()
                    }),
                }),
                href: format!("/quality/{}", encode_uri_component(&alert.hold_id)),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_field_service_server::public::work::FieldServiceWorkItem;
    use erpx_support_server::public::incident::IncidentWorkItem;
    use erpx_support_server::public::session::SessionWorkItem;
    use erpx_support_server::public::ticket::TicketWorkItem;

    #[test]
    fn retirement_and_supplier_batch_rows_map_to_facts() {
        let retirement = retirement_items(&[RetirementWorkPresentationRow {
            id: "case-1".into(),
            kind: "people_lifecycle".into(),
            title: "Ada · Finance clearance".into(),
            detail: "Finance clearance".into(),
            href: "/people/clearance/case-1".into(),
            status: "pending".into(),
            updated_at: 42,
            queue: "todo".into(),
            can_act: true,
            action_kind: None,
            responsible_queue: "Finance".into(),
            next_action: None,
            due_at: Some(99),
            relationships: vec!["assigned".into()],
        }]);
        assert_eq!(retirement[0].id, "people_lifecycle:case-1");
        assert_eq!(retirement[0].queue, WorkQueue::Todo);
        assert_eq!(retirement[0].can_act, Some(true));
        assert_eq!(
            retirement[0].presentation.as_ref().unwrap().due_at,
            Some(99)
        );
        assert_eq!(retirement[0].presentation.as_ref().unwrap().next_action, "");

        let batches = supplier_batch_items(&[SupplierBatchWorkPresentationRow {
            id: "batch-1".into(),
            kind: "supplier_batch".into(),
            title: "Batch B-1".into(),
            detail: "3 payments".into(),
            href: "/finance/supplier-batches/batch-1".into(),
            status: "draft".into(),
            updated_at: 7,
            queue: "todo".into(),
            can_act: true,
            action_kind: "approval".into(),
            responsible_queue: "Finance approver".into(),
            next_action: "Approve batch".into(),
            relationships: vec!["approval".into()],
        }]);
        assert_eq!(batches[0].id, "supplier_batch:batch-1");
        assert_eq!(batches[0].action_kind.as_deref(), Some("approval"));
        assert!(batches[0].presentation.as_ref().unwrap().due_at.is_none());
    }

    #[test]
    fn legal_records_follow_owner_and_edit_rules() {
        let row = LegalWorkRow {
            id: "legal-1".into(),
            title: "Contract".into(),
            kind: "contract".into(),
            state: "draft".into(),
            owner_id: "owner".into(),
            updated_at: 11,
            purchase_can_act: None,
        };
        let own = legal_work_items(&[row.clone()], "owner", true);
        assert_eq!(own[0].id, "legal:legal-1");
        assert_eq!(own[0].queue, WorkQueue::Todo);
        assert_eq!(own[0].can_act, Some(true));
        assert_eq!(own[0].relationships, ["assigned"]);
        assert_eq!(own[0].href, "/legal?record=legal-1");
        let other = legal_work_items(&[row], "someone", true);
        assert_eq!(other[0].queue, WorkQueue::Waiting);
        assert_eq!(other[0].can_act, Some(false));
        assert_eq!(other[0].relationships, ["requested"]);
    }

    #[test]
    fn preventive_plans_follow_due_review_and_edited_by_rules() {
        let plan = erpx_maintenance_server::public::read::MaintenancePlanRow {
            id: "plan-1".into(),
            company_id: "company".into(),
            branch_id: "branch".into(),
            department_id: None,
            asset_id: "asset-1".into(),
            title: "Quarterly".into(),
            priority: "high".into(),
            owner_id: "owner".into(),
            interval_days: 90,
            time_zone: "Asia/Bangkok".into(),
            first_due_local: "2026-01-01".into(),
            next_due_local: "2026-04-01".into(),
            next_due_at: 1_000_000,
            lead_days: 0,
            status: "active".into(),
            version: 1,
            created_by: "creator".into(),
            edited_by: "editor".into(),
            approved_by: Some("approver".into()),
            approved_at: Some(1),
            created_at: 1,
            updated_at: 9,
            asset_code: "A-1".into(),
            asset_name: "Asset".into(),
            owner_name: None,
            owner_eligible: 1,
        };
        let items = preventive_plan_items(
            &[plan.clone()],
            "owner",
            true,
            false,
            2_000_000,
            MaintenanceProjectionMode::default(),
        );
        assert_eq!(items[0].queue, WorkQueue::Todo);
        assert_eq!(items[0].can_act, Some(true));
        assert_eq!(items[0].relationships, ["assigned"]);
        let not_due = preventive_plan_items(
            &[plan.clone()],
            "owner",
            true,
            false,
            0,
            MaintenanceProjectionMode::default(),
        );
        assert_eq!(not_due[0].queue, WorkQueue::Waiting);
        let draft = erpx_maintenance_server::public::read::MaintenancePlanRow {
            status: "draft".into(),
            edited_by: "owner".into(),
            ..plan.clone()
        };
        let self_edit = preventive_plan_items(
            &[draft],
            "owner",
            true,
            true,
            10,
            MaintenanceProjectionMode::default(),
        );
        assert_eq!(self_edit[0].queue, WorkQueue::Waiting);
        let hidden = preventive_plan_items(
            &[plan.clone()],
            "owner",
            true,
            false,
            2_000_000,
            MaintenanceProjectionMode {
                history: false,
                ..Default::default()
            },
        );
        assert!(hidden.is_empty());
        let draining = preventive_plan_items(
            &[plan.clone()],
            "owner",
            true,
            false,
            2_000_000,
            MaintenanceProjectionMode {
                new_work: false,
                ..Default::default()
            },
        );
        assert_eq!(draining[0].can_act, Some(false));
        assert_eq!(draining[0].queue, WorkQueue::Waiting);
        let cancelled = erpx_maintenance_server::public::read::MaintenancePlanRow {
            status: "cancelled".into(),
            ..plan
        };
        let terminal_draining = preventive_plan_items(
            &[cancelled],
            "owner",
            true,
            false,
            2_000_000,
            MaintenanceProjectionMode {
                new_work: false,
                ..Default::default()
            },
        );
        assert_eq!(terminal_draining[0].can_act, Some(false));
        assert_eq!(terminal_draining[0].queue, WorkQueue::Completed);
    }

    #[test]
    fn maintenance_rows_follow_schedule_owner_and_reviewer_rules() {
        let row = erpx_maintenance_server::public::read::MaintenanceWorkRow {
            id: "work-1".into(),
            company_id: "company".into(),
            branch_id: "branch".into(),
            department_id: None,
            asset_id: "asset-1".into(),
            title: "Service".into(),
            priority: "high".into(),
            status: "scheduled".into(),
            owner_id: "owner".into(),
            scheduled_at: Some(1),
            downtime_started_at: None,
            downtime_ended_at: None,
            blocked_reason: None,
            completion_evidence: None,
            resulting_condition: None,
            version: 1,
            created_by: "creator".into(),
            created_at: 1,
            updated_at: 9,
            asset_code: "A-1".into(),
            asset_name: "Asset".into(),
            owner_name: None,
            owner_eligible: 1,
            can_review: 0,
        };
        let items = maintenance_items(
            &[row.clone()],
            "owner",
            false,
            MaintenanceProjectionMode::default(),
        );
        assert_eq!(items[0].id, "maintenance:work-1");
        assert_eq!(items[0].queue, WorkQueue::Todo);
        assert_eq!(items[0].relationships, ["assigned"]);
        assert_eq!(items[0].updated_at, 9);
        let waiting = maintenance_items(
            &[row.clone()],
            "someone",
            false,
            MaintenanceProjectionMode::default(),
        );
        assert_eq!(waiting[0].queue, WorkQueue::Waiting);
        assert_eq!(waiting[0].relationships, ["team"]);
        let hidden = maintenance_items(
            &[row.clone()],
            "owner",
            false,
            MaintenanceProjectionMode {
                history: false,
                ..Default::default()
            },
        );
        assert!(hidden.is_empty());
        let draining = maintenance_items(
            &[row.clone()],
            "owner",
            false,
            MaintenanceProjectionMode {
                settle_existing: false,
                ..Default::default()
            },
        );
        assert_eq!(draining[0].can_act, Some(false));
        assert_eq!(draining[0].queue, WorkQueue::Waiting);
        for status in ["cancelled", "completed"] {
            let terminal = erpx_maintenance_server::public::read::MaintenanceWorkRow {
                status: status.into(),
                ..row.clone()
            };
            let terminal_draining = maintenance_items(
                &[terminal],
                "owner",
                false,
                MaintenanceProjectionMode {
                    settle_existing: false,
                    ..Default::default()
                },
            );
            assert_eq!(terminal_draining[0].can_act, Some(false));
            assert_eq!(terminal_draining[0].queue, WorkQueue::Completed);
        }
    }

    #[test]
    fn company_business_acceptance_rows_follow_owner_presentation() {
        use erpx_organization_server::public::company_business_acceptance_work::{
            CompanyBusinessAcceptanceWorkActor, CompanyBusinessAcceptanceWorkRow,
        };
        let actor = CompanyBusinessAcceptanceWorkActor {
            user_id: "reviewer".into(),
            company_id: "company".into(),
            assignment_id: "grant".into(),
            branch_id: None,
            department_id: None,
            scope_kind: "holding".into(),
            beta: false,
            has_organization_manage: true,
            person_user_ids: Vec::new(),
        };
        let row = CompanyBusinessAcceptanceWorkRow {
            company_id: "company".into(),
            status: "submitted".into(),
            version: 2,
            requested_by: "owner".into(),
            reviewed_by: None,
            requested_at: 100,
            reviewed_at: None,
            reason: "Readiness reviewed".into(),
            review_reason: None,
            updated_at: 100,
        };
        let items = company_business_acceptance_items(&[row.clone()], &actor);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "company_business_acceptance:company");
        assert_eq!(items[0].kind, "company_business_acceptance");
        assert_eq!(items[0].queue, WorkQueue::Todo);
        assert_eq!(items[0].can_act, Some(true));
        assert_eq!(items[0].action_kind, None);
        assert_eq!(items[0].relationships, ["approval"]);
        assert_eq!(items[0].updated_at, 100);
        assert_eq!(items[0].source_id.as_deref(), Some("company"));
        assert_eq!(
            items[0].href,
            "/settings/business-readiness#company-setup-acceptance"
        );
        let presentation = items[0].presentation.as_ref().unwrap();
        assert_eq!(presentation.title, "Company setup acceptance");
        assert_eq!(
            presentation.detail,
            "Review the Company setup evidence and accept or return it."
        );
        assert_eq!(presentation.status, "submitted");
        assert_eq!(presentation.due_at, None);
        assert_eq!(presentation.responsible_queue, "Company administrator");
        assert_eq!(presentation.next_action, "Accept or return Company setup");
        assert_eq!(presentation.blocker, None);

        // Draft rows are filtered by the retained mapper owner-side.
        let mut draft = row.clone();
        draft.status = "draft".into();
        assert!(company_business_acceptance_items(&[draft], &actor).is_empty());

        // The requester sees their rejected row as correction work.
        let mut requester = actor.clone();
        requester.user_id = "owner".into();
        let mut rejected = row;
        rejected.status = "rejected".into();
        let items = company_business_acceptance_items(&[rejected], &requester);
        assert_eq!(items[0].queue, WorkQueue::Todo);
        assert_eq!(items[0].relationships, ["requested"]);
        assert_eq!(
            items[0].presentation.as_ref().unwrap().next_action,
            "Correct the Company setup evidence"
        );
    }

    #[test]
    fn refund_rows_follow_owner_presentation() {
        use erpx_finance_server::public::refund_work::{RefundWorkActor, RefundWorkRow};
        let actor = RefundWorkActor {
            user_id: "payer-a".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            person_user_ids: Vec::new(),
            has_finance_read: true,
            has_finance_approve: true,
            has_finance_pay: true,
        };
        let row = RefundWorkRow {
            id: "refund-1".into(),
            status: "pending".into(),
            currency: "THB".into(),
            outstanding_minor: 10_000,
            updated_at: 42,
            created_by: "creator-a".into(),
            approved_by: None,
            return_requested_by: Some("requester-a".into()),
            return_number: Some("R-1".into()),
            party_name: "Party One".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
            uncertain_count: 0,
            reviewable_exceptions: 0,
        };
        let work = RefundWorkRows {
            rows: vec![(row, None)],
        };
        let items = refund_items(&work, &actor);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "refund:refund-1");
        assert_eq!(items[0].kind, "refund");
        assert_eq!(items[0].queue, WorkQueue::Todo);
        assert_eq!(items[0].can_act, Some(true));
        assert_eq!(items[0].action_kind.as_deref(), Some("approval"));
        assert_eq!(items[0].relationships, ["approval"]);
        assert_eq!(items[0].href, "/finance/refunds/refund-1");
        let presentation = items[0].presentation.as_ref().unwrap();
        assert_eq!(presentation.title, "Refund · R-1");
        assert_eq!(presentation.detail, "Party One · THB 100.00 remaining");
        assert_eq!(presentation.status, "pending");
        assert_eq!(presentation.due_at, None);
        assert_eq!(
            presentation.responsible_queue,
            "Independent Finance approver"
        );
        assert_eq!(
            presentation.next_action,
            "Review source, amount and beneficiary"
        );
        assert_eq!(presentation.blocker, None);
    }

    #[test]
    fn supplier_bill_rows_follow_owner_presentation() {
        use erpx_finance_server::public::supplier_bill_work::{
            SupplierBillWorkActor, SupplierBillWorkRow,
        };
        let actor = SupplierBillWorkActor {
            user_id: "reviewer-a".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            person_user_ids: Vec::new(),
            has_finance_read: true,
            has_finance_write: true,
            has_finance_approve: true,
            has_commerce_read: true,
        };
        let row = SupplierBillWorkRow {
            id: "bill-1".into(),
            reference: "BILL-1".into(),
            order_id: "order-1".into(),
            order_number: "PO-1".into(),
            receipt_count: 1,
            currency: "THB".into(),
            subtotal_minor: 10_000,
            tax_minor: 700,
            status: "review".into(),
            quantity_matches: true,
            branch_id: "branch-1".into(),
            department_id: None,
            fulfillment_id: "ful-1".into(),
            created_by: "creator-a".into(),
            due_date: "2026-11-20".into(),
            updated_at: 42,
            eligible_reviewers: Some(1),
            latest_bill_id: None,
            latest_bill_status: None,
            purchase_settle_existing: None,
        };
        let work = SupplierBillWorkRows {
            rows: vec![(row, None)],
        };
        let items = supplier_bill_items(&work, &actor);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "supplier_bill:bill-1");
        assert_eq!(items[0].kind, "supplier_bill");
        assert_eq!(items[0].queue, WorkQueue::Todo);
        assert_eq!(items[0].can_act, Some(true));
        assert_eq!(items[0].action_kind.as_deref(), Some("approval"));
        assert_eq!(items[0].relationships, ["assigned"]);
        assert_eq!(items[0].href, "/supplier-bills/bill-1");
        let presentation = items[0].presentation.as_ref().unwrap();
        assert_eq!(presentation.title, "Supplier invoice · BILL-1");
        assert_eq!(presentation.detail, "PO-1 · 1 receipt(s) · THB 107.00");
        assert_eq!(presentation.status, "review");
        assert_eq!(presentation.due_at, Some(1_795_132_800_000));
        assert_eq!(
            presentation.responsible_queue,
            "Independent Finance reviewer"
        );
        assert_eq!(
            presentation.next_action,
            "Review invoice and purchase price variance"
        );
        assert_eq!(presentation.blocker, None);
    }

    #[test]
    fn finance_expansion_rows_follow_owner_presentation() {
        use erpx_finance_server::public::finance_expansion_work::{
            FinanceExpansionWorkActor, FinanceExpansionWorkBundle, FinanceExpansionWorkRow,
        };
        let actor = FinanceExpansionWorkActor {
            user_id: "approver-a".into(),
            company_id: "company".into(),
            scope_kind: "holding".into(),
            person_user_ids: Vec::new(),
            has_finance_read: true,
            has_finance_write: true,
            has_finance_approve: true,
        };
        let work = FinanceExpansionWorkRows {
            bundle: FinanceExpansionWorkBundle {
                rows: vec![FinanceExpansionWorkRow {
                    id: "exp-1".into(),
                    title: "Monthly calculation".into(),
                    kind: "calculation".into(),
                    chart_id: Some("chart-1".into()),
                    status: "prepared".into(),
                    prepared_by: "preparer-a".into(),
                    updated_at: 42,
                }],
                due: Vec::new(),
                periods: Vec::new(),
                pending_by_period: Vec::new(),
            },
            access: None,
        };
        let items = finance_expansion_items(&work, &actor);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "finance_review:exp-1");
        assert_eq!(items[0].kind, "finance_review");
        assert_eq!(items[0].queue, WorkQueue::Todo);
        assert_eq!(items[0].can_act, Some(true));
        assert_eq!(items[0].action_kind.as_deref(), Some("approval"));
        assert_eq!(items[0].relationships, ["approval", "team"]);
        assert_eq!(items[0].href, "/finance/engines");
        let presentation = items[0].presentation.as_ref().unwrap();
        assert_eq!(presentation.title, "Monthly calculation");
        assert_eq!(
            presentation.detail,
            "Review calculation source evidence before approval"
        );
        assert_eq!(presentation.status, "prepared");
        assert_eq!(presentation.due_at, None);
        assert_eq!(presentation.responsible_queue, "Company Finance");
        assert_eq!(presentation.next_action, "Review and approve");
        assert_eq!(presentation.blocker, None);
    }

    #[test]
    fn overtime_rows_follow_presented_row_facts() {
        let row = OvertimeWorkPresentationRow {
            id: "ot-1".into(),
            kind: "overtime".into(),
            title: "Overtime request".into(),
            detail: "2026-11-04 · 2.00 hours".into(),
            href: "/overtime/ot-1".into(),
            status: "pending_hr".into(),
            updated_at: 42,
            queue: "todo".into(),
            can_act: true,
            next_action: Some("HR approval".into()),
            responsible_queue: "HR".into(),
            blocker: None,
            relationships: vec!["approval".into()],
        };
        let items = overtime_items(&[row]);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "overtime:ot-1");
        assert_eq!(items[0].kind, "overtime");
        assert_eq!(items[0].queue, WorkQueue::Todo);
        assert_eq!(items[0].can_act, Some(true));
        assert_eq!(items[0].action_kind, None);
        assert_eq!(items[0].relationships, ["approval"]);
        assert_eq!(items[0].href, "/overtime/ot-1");
        let presentation = items[0].presentation.as_ref().unwrap();
        assert_eq!(presentation.title, "Overtime request");
        assert_eq!(presentation.next_action, "HR approval");
        assert_eq!(presentation.responsible_queue, "HR");
        assert_eq!(presentation.due_at, None);
        assert_eq!(presentation.blocker, None);
    }

    #[test]
    fn project_handoff_rows_follow_presented_facts() {
        let row = ProjectHandoffWorkPresentationRow {
            id: "handoff-1".into(),
            kind: "project_handoff".into(),
            title: "Project Alpha".into(),
            detail: "Awaiting handoff acceptance".into(),
            href: "/projects/project-1/handoffs/handoff-1".into(),
            status: "pending".into(),
            updated_at: 100,
            queue: "todo".into(),
            can_act: true,
            action_kind: "approval".into(),
            responsible_queue: "Project recipient".into(),
            next_action: "Review and accept the handoff".into(),
            relationships: vec!["approval".into()],
        };
        let items = project_handoff_items(&[row]);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "project_handoff:handoff-1");
        assert_eq!(items[0].kind, "project_handoff");
        assert_eq!(items[0].queue, WorkQueue::Todo);
        assert_eq!(items[0].can_act, Some(true));
        assert_eq!(items[0].action_kind.as_deref(), Some("approval"));
        assert_eq!(items[0].relationships, ["approval"]);
        assert_eq!(items[0].source_id.as_deref(), Some("handoff-1"));
        assert_eq!(items[0].href, "/projects/project-1/handoffs/handoff-1");
        let presentation = items[0].presentation.as_ref().unwrap();
        assert_eq!(presentation.title, "Project Alpha");
        assert_eq!(presentation.status, "pending");
        assert_eq!(presentation.due_at, None);
        assert_eq!(presentation.responsible_queue, "Project recipient");
        assert_eq!(presentation.next_action, "Review and accept the handoff");
        assert_eq!(presentation.blocker, None);
    }

    #[test]
    fn landed_cost_rows_follow_presented_facts_and_due_filter() {
        let row = LandedCostWorkPresentationRow {
            id: "lc-1".into(),
            kind: "landed_cost".into(),
            title: "Landed cost · LC-1".into(),
            detail: "PO-1 · FUL-1 · THB 107.00".into(),
            href: "/landed-costs/lc-1".into(),
            status: "submitted".into(),
            updated_at: 42,
            queue: "todo".into(),
            can_act: true,
            action_kind: "approval".into(),
            due_at: 1_795_219_199_000,
            responsible_queue: "Independent Company Finance approver".into(),
            next_action: "Review allocation evidence and approve or reject".into(),
            relationships: vec!["approval".into(), "team".into()],
        };
        let mut undated = row.clone();
        undated.id = "lc-2".into();
        undated.due_at = 0;
        let items = landed_cost_items(&[row, undated]);
        assert_eq!(items[0].id, "landed_cost:lc-1");
        assert_eq!(items[0].kind, "landed_cost");
        assert_eq!(items[0].queue, WorkQueue::Todo);
        assert_eq!(items[0].can_act, Some(true));
        assert_eq!(items[0].action_kind.as_deref(), Some("approval"));
        assert_eq!(items[0].relationships, ["approval", "team"]);
        assert_eq!(items[0].href, "/landed-costs/lc-1");
        let presentation = items[0].presentation.as_ref().unwrap();
        assert_eq!(presentation.title, "Landed cost · LC-1");
        assert_eq!(presentation.due_at, Some(1_795_219_199_000));
        assert_eq!(presentation.blocker, None);
        // Owner due_at 0 (unparseable date) maps to no due date.
        assert_eq!(items[1].presentation.as_ref().unwrap().due_at, None);
    }

    #[test]
    fn talent_rows_follow_presented_facts() {
        let row = TalentWorkPresentationRow {
            id: "app-1".into(),
            kind: "talent_application".into(),
            title: "Anong Candidate".into(),
            detail: "Service specialist".into(),
            href: "/talent/applications/app-1".into(),
            status: "applied".into(),
            updated_at: 7,
            queue: "todo".into(),
            can_act: true,
            next_action: "Review application".into(),
            responsible_queue: String::new(),
            blocker: None,
            relationships: vec!["approval".into()],
        };
        let items = talent_items(&[row]);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "talent_application:app-1");
        assert_eq!(items[0].kind, "talent_application");
        assert_eq!(items[0].queue, WorkQueue::Todo);
        assert_eq!(items[0].can_act, Some(true));
        assert_eq!(items[0].action_kind, None);
        assert_eq!(items[0].relationships, ["approval"]);
        let presentation = items[0].presentation.as_ref().unwrap();
        assert_eq!(presentation.title, "Anong Candidate");
        assert_eq!(presentation.responsible_queue, "");
        assert_eq!(presentation.next_action, "Review application");
        assert_eq!(presentation.due_at, None);
        assert_eq!(presentation.blocker, None);
    }

    #[test]
    fn manufacturing_rows_follow_presented_facts() {
        let row = ManufacturingWorkPresentationRow {
            id: "order-1".into(),
            kind: "manufacturing_order".into(),
            title: "Widget".into(),
            detail: "10 units".into(),
            href: "/manufacturing/orders/order-1".into(),
            status: "planned".into(),
            updated_at: 9,
            queue: "todo".into(),
            can_act: true,
            next_action: "Start production".into(),
            responsible_queue: String::new(),
            blocker: None,
            relationships: vec!["team".into()],
        };
        let items = manufacturing_items(&[row]);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "manufacturing_order:order-1");
        assert_eq!(items[0].kind, "manufacturing_order");
        assert_eq!(items[0].queue, WorkQueue::Todo);
        assert_eq!(items[0].can_act, Some(true));
        assert_eq!(items[0].action_kind, None);
        assert_eq!(items[0].relationships, ["team"]);
        let presentation = items[0].presentation.as_ref().unwrap();
        assert_eq!(presentation.title, "Widget");
        assert_eq!(presentation.responsible_queue, "");
        assert_eq!(presentation.next_action, "Start production");
        assert_eq!(presentation.due_at, None);
        assert_eq!(presentation.blocker, None);
    }

    #[test]
    fn pos_rows_then_room_charge_rows_follow_presented_facts() {
        let cash = PosWorkPresentationRow {
            id: "move-1".into(),
            kind: "pos".into(),
            category: "cash".into(),
            title: "Cash movement".into(),
            detail: "float".into(),
            href: "/pos/movements/move-1".into(),
            status: "open".into(),
            updated_at: 100,
            queue: "todo".into(),
            can_act: true,
            relationships: vec!["approval".into()],
        };
        let room_charge = PosWorkPresentationRow {
            id: "rc-1".into(),
            kind: "pos".into(),
            category: "room-charge".into(),
            title: "Review Guest Account charge reversal".into(),
            detail: "Guest account reversal".into(),
            href: "/pos?tab=history&queue=approval".into(),
            status: "pending".into(),
            updated_at: 200,
            queue: "waiting".into(),
            can_act: false,
            relationships: vec!["approval".into()],
        };
        let work = PosWorkRows {
            rows: vec![cash],
            room_charge_reversals: vec![room_charge],
        };
        let items = pos_items(&work);
        assert_eq!(items.len(), 2);
        // Retained append order: POS owner rows first, room charges after.
        assert_eq!(items[0].id, "pos:move-1");
        assert_eq!(items[0].queue, WorkQueue::Todo);
        assert_eq!(items[0].can_act, Some(true));
        assert_eq!(items[1].id, "pos:rc-1");
        assert_eq!(items[1].kind, "pos");
        assert_eq!(items[1].queue, WorkQueue::Waiting);
        assert_eq!(items[1].can_act, Some(false));
        assert_eq!(items[1].action_kind, None);
        assert_eq!(items[1].href, "/pos?tab=history&queue=approval");
        let presentation = items[1].presentation.as_ref().unwrap();
        assert_eq!(presentation.title, "Review Guest Account charge reversal");
        assert_eq!(presentation.responsible_queue, "");
        assert_eq!(presentation.next_action, "");
        assert_eq!(presentation.due_at, None);
        assert_eq!(presentation.blocker, None);
    }

    #[test]
    fn pms_rows_apply_history_skip_and_settle_drain_to_both_halves() {
        let row = PmsWorkPresentationRow {
            id: "rec-1".into(),
            kind: "pms".into(),
            title: "Check-in".into(),
            detail: "Arrival".into(),
            href: "/pms/stays?property=prop-1&record=rec-1".into(),
            status: "pending".into(),
            updated_at: 10,
            queue: "todo".into(),
            can_act: true,
            action_kind: "work".into(),
            responsible_queue: Some("Front desk".into()),
            next_action: "Check in guest".into(),
            blocker: None,
            relationships: vec!["assigned".into()],
        };
        let room_charge = PosWorkPresentationRow {
            id: "rc-1".into(),
            kind: "pms".into(),
            category: "room-charge".into(),
            title: "Review Guest Account charge reversal".into(),
            detail: "Guest account reversal".into(),
            href: "/pms/guest-accounts?property=prop-1&queue=approval".into(),
            status: "pending".into(),
            updated_at: 20,
            queue: "todo".into(),
            can_act: true,
            relationships: vec!["approval".into()],
        };
        let bundle = |purchase: Option<PmsWorkPurchaseTransport>| PmsWorkRows {
            rows: vec![row.clone()],
            room_charge_reversals: vec![room_charge.clone()],
            purchase,
        };
        // Enforcement disabled: untouched, appended order preserved.
        let items = pms_items(&bundle(None));
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, "pms:rec-1");
        assert_eq!(items[0].queue, WorkQueue::Todo);
        assert_eq!(items[0].can_act, Some(true));
        assert_eq!(items[0].action_kind.as_deref(), Some("work"));
        assert_eq!(
            items[0].presentation.as_ref().unwrap().responsible_queue,
            "Front desk"
        );
        assert_eq!(items[1].id, "pms:rc-1");
        assert_eq!(items[1].queue, WorkQueue::Todo);
        // Drained settle-existing: both halves lose actionability.
        let drained = pms_items(&bundle(Some(PmsWorkPurchaseTransport {
            history: true,
            settle_existing: false,
        })));
        assert_eq!(drained.len(), 2);
        assert_eq!(drained[0].queue, WorkQueue::Waiting);
        assert_eq!(drained[0].can_act, Some(false));
        assert_eq!(drained[1].queue, WorkQueue::Waiting);
        assert_eq!(drained[1].can_act, Some(false));
        // No history axis: the whole source contributes nothing.
        assert!(
            pms_items(&bundle(Some(PmsWorkPurchaseTransport {
                history: false,
                settle_existing: true,
            })))
            .is_empty()
        );
    }

    #[test]
    fn employee_request_presented_rows_follow_facts() {
        let row = EmployeeRequestWorkPresentationRow {
            id: "req-1".into(),
            kind: "purchase_request".into(),
            title: "New chair".into(),
            detail: "Office".into(),
            href: "/requests/req-1".into(),
            status: "submitted".into(),
            updated_at: 42,
            queue: "todo".into(),
            can_act: true,
            action_kind: "work".into(),
            responsible_queue: "Approver team".into(),
            next_action: "Review request".into(),
            blocker: None,
            due_at: Some(1_795_132_800_000),
            relationships: vec!["requested".into()],
        };
        let items = employee_request_items(&[row]);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "purchase_request:req-1");
        assert_eq!(items[0].kind, "purchase_request");
        assert_eq!(items[0].queue, WorkQueue::Todo);
        assert_eq!(items[0].can_act, Some(true));
        assert_eq!(items[0].action_kind.as_deref(), Some("work"));
        assert_eq!(items[0].relationships, ["requested"]);
        let presentation = items[0].presentation.as_ref().unwrap();
        assert_eq!(presentation.title, "New chair");
        assert_eq!(presentation.due_at, Some(1_795_132_800_000));
        assert_eq!(presentation.responsible_queue, "Approver team");
        assert_eq!(presentation.blocker, None);
    }

    #[test]
    fn department_override_rows_follow_owner_presentation() {
        use erpx_organization_server::public::department_override_work::{
            DepartmentOverrideApprovalWorkRow, DepartmentOverrideRequestWorkRow,
            DepartmentOverrideWorkRow,
        };
        let approval = DepartmentOverrideWorkRow::Approval(DepartmentOverrideApprovalWorkRow {
            kind: "shift_swap".into(),
            id: "ovr-1".into(),
            updated_at: 11,
            can_override: true,
            current_ordinal: Some(1),
            approver_name: Some("Manager A".into()),
        });
        let request = DepartmentOverrideWorkRow::Request(DepartmentOverrideRequestWorkRow {
            id: "req-9".into(),
            kind: "purchase".into(),
            updated_at: 12,
            can_override: true,
            current_step: Some(2),
            assigned_user_id: Some("approver-b".into()),
        });
        let mut blocked = approval.clone();
        if let DepartmentOverrideWorkRow::Approval(row) = &mut blocked {
            row.can_override = false;
        }
        let items = department_override_items(&[approval, request, blocked]);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, "shift_swap:ovr-1");
        assert_eq!(items[0].kind, "shift_swap");
        assert_eq!(items[0].queue, WorkQueue::Todo);
        assert_eq!(items[0].can_act, Some(true));
        assert_eq!(items[0].action_kind.as_deref(), Some("override"));
        assert_eq!(items[0].href, "/work/department-approvals/shift_swap/ovr-1");
        assert_eq!(
            items[0].presentation.as_ref().unwrap().responsible_queue,
            "Manager A"
        );
        assert_eq!(items[1].id, "purchase_request:req-9");
        assert_eq!(items[1].kind, "purchase_request");
        assert_eq!(items[1].href, "/work/department-approvals/request/req-9");
    }

    #[test]
    fn field_financial_rows_map_and_propagate_conflict() {
        use erpx_field_service_server::public::field_financial_work::{
            FieldFinancialKind, FieldFinancialWorkActor, FieldFinancialWorkRow,
        };
        use serde_json::json;
        let actor = FieldFinancialWorkActor {
            user_id: "actor-a".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            has_finance_read: true,
            has_module_finance_read: true,
        };
        let row = FieldFinancialWorkRow {
            kind: FieldFinancialKind::Invoice,
            id: "field-invoice-1".into(),
            billing_release_id: Some("field-billing-1".into()),
        };
        let record = json!({
            "id": "field-invoice-1",
            "version": 3,
            "status": "draft",
            "invoice_number": "INV-1",
            "updated_at": 42,
            "created_by": "actor-a",
        });
        let flow = json!({
            "kind": "invoice",
            "recordId": "field-invoice-1",
            "recordVersion": 3,
            "state": "draft",
            "canAct": true,
            "canManage": false,
            "blocker": JsonValue::Null,
            "steps": [],
            "current": {"action":"Post invoice","teamName":"Finance","primary":{"userId":"actor-a","name":"Actor A"}},
            "next": JsonValue::Null,
            "history": [],
        });
        let work = FieldFinancialWorkRows {
            rows: vec![(row.clone(), record.clone(), flow.clone())],
        };
        let items = field_financial_work_items(&work, &actor).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "invoice:field-invoice-1");
        assert_eq!(items[0].kind, "invoice");
        assert_eq!(items[0].queue, WorkQueue::Todo);
        assert_eq!(items[0].can_act, Some(true));
        assert_eq!(items[0].action_kind.as_deref(), Some("work"));
        assert_eq!(items[0].relationships, ["requested", "assigned"]);
        assert_eq!(items[0].href, "/finance/invoices/field-invoice-1");
        let presentation = items[0].presentation.as_ref().unwrap();
        assert_eq!(presentation.title, "INV-1");
        assert_eq!(presentation.responsible_queue, "Finance / Actor A");
        assert_eq!(presentation.blocker, None);

        // Record/flow drift is a Conflict the caller must propagate,
        // never a degraded empty source.
        let mut drifted = flow;
        drifted["state"] = json!("posted");
        let work = FieldFinancialWorkRows {
            rows: vec![(row, record, drifted)],
        };
        let error = field_financial_work_items(&work, &actor).unwrap_err();
        assert_eq!(
            error.kind,
            erpx_platform_shared_server::public::FailureKind::Conflict
        );
        assert_eq!(error.code, "FIELD_FINANCIAL_WORK_SOURCE_CHANGED");
    }

    #[test]
    fn crm_rows_follow_presented_facts() {
        let lead = CrmWorkPresentationRow {
            id: "lead-1".into(),
            kind: "crm_lead".into(),
            title: "Lead · Anong".into(),
            detail: "Service specialist".into(),
            href: "/crm/leads/lead-1".into(),
            status: "open".into(),
            updated_at: 42,
            queue: "todo".into(),
            can_act: Some(true),
            action_kind: Some("work".into()),
            responsible_queue: "Sales owner".into(),
            next_action: "Contact lead".into(),
            due_at: 1_795_132_800_000,
            blocker: None,
            relationships: vec!["assigned".into()],
        };
        let mut activity = lead.clone();
        activity.id = "act-1".into();
        activity.kind = "crm_activity".into();
        activity.can_act = None;
        activity.action_kind = None;
        activity.due_at = 0;
        let items = crm_items(&[lead, activity]);
        assert_eq!(items[0].id, "crm_lead:lead-1");
        assert_eq!(items[0].kind, "crm_lead");
        assert_eq!(items[0].queue, WorkQueue::Todo);
        assert_eq!(items[0].can_act, Some(true));
        assert_eq!(items[0].action_kind.as_deref(), Some("work"));
        assert_eq!(
            items[0].presentation.as_ref().unwrap().due_at,
            Some(1_795_132_800_000)
        );
        // Activity entries carry no canAct before the filter stage;
        // the finished transport value passes through verbatim.
        assert_eq!(items[1].can_act, None);
        assert_eq!(items[1].action_kind, None);
        assert_eq!(items[1].presentation.as_ref().unwrap().due_at, None);
    }

    #[test]
    fn customer_followup_rows_follow_presented_facts() {
        let row = CustomerFollowupWorkPresentationRow {
            id: "fu-1".into(),
            kind: "customer_followup".into(),
            title: "Customer follow-up · Acme".into(),
            detail: "Call about renewal".into(),
            href: "/customer-followups/fu-1".into(),
            status: "open".into(),
            updated_at: 7,
            queue: "todo".into(),
            can_act: true,
            action_kind: None,
            responsible_queue: "Assigned sales colleague".into(),
            next_action: "Call customer".into(),
            due_at: Some(1_795_132_800_000),
            blocker: None,
            relationships: vec!["assigned".into()],
        };
        let items = customer_followup_items(&[row]);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "customer_followup:fu-1");
        assert_eq!(items[0].kind, "customer_followup");
        assert_eq!(items[0].queue, WorkQueue::Todo);
        assert_eq!(items[0].can_act, Some(true));
        assert_eq!(items[0].action_kind, None);
        assert_eq!(items[0].relationships, ["assigned"]);
        let presentation = items[0].presentation.as_ref().unwrap();
        assert_eq!(presentation.title, "Customer follow-up · Acme");
        assert_eq!(presentation.due_at, Some(1_795_132_800_000));
        assert_eq!(presentation.responsible_queue, "Assigned sales colleague");
        assert_eq!(presentation.blocker, None);
    }

    #[test]
    fn transit_rows_follow_presented_facts() {
        let row = TransitWorkPresentationRow {
            id: "tr-1".into(),
            kind: "inventory_transit".into(),
            title: "In transit · TR-1".into(),
            detail: "Warehouse A to Warehouse B".into(),
            href: "/inventory/transfers/tr-1".into(),
            status: "in_transit".into(),
            updated_at: 9,
            queue: "todo".into(),
            can_act: true,
            due_at: 1_795_132_800_000,
            responsible_queue: "Receiving warehouse".into(),
            next_action: "Receive transfer".into(),
            blocker: None,
            relationships: vec!["assigned".into()],
        };
        let items = transit_items(&[row]);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "inventory_transit:tr-1");
        assert_eq!(items[0].kind, "inventory_transit");
        assert_eq!(items[0].queue, WorkQueue::Todo);
        assert_eq!(items[0].can_act, Some(true));
        assert_eq!(items[0].action_kind, None);
        assert_eq!(items[0].relationships, ["assigned"]);
        let presentation = items[0].presentation.as_ref().unwrap();
        assert_eq!(presentation.title, "In transit · TR-1");
        assert_eq!(presentation.due_at, Some(1_795_132_800_000));
        assert_eq!(presentation.next_action, "Receive transfer");
        assert_eq!(presentation.blocker, None);
    }

    #[test]
    fn rfq_rows_follow_presented_facts() {
        let row = RfqWorkPresentationRow {
            id: "rfq-1".into(),
            kind: "procurement_rfq".into(),
            title: "RFQ-1".into(),
            detail: "Steel plates".into(),
            href: "/procurement/rfqs/rfq-1".into(),
            status: "open".into(),
            updated_at: 42,
            queue: "todo".into(),
            can_act: true,
            action_kind: "approval".into(),
            due_at: 1_795_132_800_000,
            responsible_queue: "Buyer".into(),
            next_action: "Review quotations".into(),
            blocker: None,
            relationships: vec!["approval".into()],
        };
        let items = rfq_items(&[row]);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "procurement_rfq:rfq-1");
        assert_eq!(items[0].kind, "procurement_rfq");
        assert_eq!(items[0].queue, WorkQueue::Todo);
        assert_eq!(items[0].can_act, Some(true));
        assert_eq!(items[0].action_kind.as_deref(), Some("approval"));
        assert_eq!(items[0].relationships, ["approval"]);
        let presentation = items[0].presentation.as_ref().unwrap();
        assert_eq!(presentation.title, "RFQ-1");
        assert_eq!(presentation.due_at, Some(1_795_132_800_000));
        assert_eq!(presentation.responsible_queue, "Buyer");
        assert_eq!(presentation.next_action, "Review quotations");
        assert_eq!(presentation.blocker, None);
    }

    #[test]
    fn supplier_promise_rows_follow_presented_facts_without_action_kind() {
        let row = SupplierPromiseWorkPresentationRow {
            id: "po-1".into(),
            kind: "supplier_promise".into(),
            title: "PO-1".into(),
            detail: "Partially fulfilled".into(),
            href: "/procurement/orders/po-1".into(),
            status: "confirmed".into(),
            updated_at: 7,
            queue: "todo".into(),
            can_act: true,
            due_at: 1_795_132_800_000,
            responsible_queue: "Supplier".into(),
            next_action: "Follow up delivery".into(),
            blocker: None,
            relationships: vec!["assigned".into()],
        };
        let items = supplier_promise_items(&[row]);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "supplier_promise:po-1");
        assert_eq!(items[0].kind, "supplier_promise");
        assert_eq!(items[0].queue, WorkQueue::Todo);
        assert_eq!(items[0].can_act, Some(true));
        assert_eq!(items[0].action_kind, None);
        assert_eq!(items[0].relationships, ["assigned"]);
        let presentation = items[0].presentation.as_ref().unwrap();
        assert_eq!(presentation.title, "PO-1");
        assert_eq!(presentation.due_at, Some(1_795_132_800_000));
        assert_eq!(presentation.next_action, "Follow up delivery");
        assert_eq!(presentation.blocker, None);
    }

    #[test]
    fn people_lifecycle_rows_follow_presented_facts() {
        let task = PeopleLifecycleWorkPresentationRow {
            id: "task-1".into(),
            kind: "people_lifecycle".into(),
            title: "Prepare laptop".into(),
            detail: "IT preparation".into(),
            href: "/people?case=case-1".into(),
            status: "pending".into(),
            updated_at: 42,
            queue: "todo".into(),
            can_act: Some(true),
            action_kind: Some("work".into()),
            responsible_queue: "IT preparation".into(),
            next_action: Some("Prepare directory account".into()),
            due_at: Some(1_795_132_800_000),
            blocker: None,
            relationships: vec!["assigned".into()],
        };
        let mut review = task.clone();
        review.id = "review-1".into();
        review.title = "Access review".into();
        review.queue = "waiting".into();
        review.can_act = None;
        review.action_kind = None;
        review.next_action = None;
        review.due_at = None;
        review.responsible_queue = "Access reviewers".into();
        review.relationships = vec!["approval".into()];
        let items = people_lifecycle_items(&[task, review]);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, "people_lifecycle:task-1");
        assert_eq!(items[0].kind, "people_lifecycle");
        assert_eq!(items[0].queue, WorkQueue::Todo);
        assert_eq!(items[0].can_act, Some(true));
        assert_eq!(items[0].action_kind.as_deref(), Some("work"));
        assert_eq!(items[0].relationships, ["assigned"]);
        let presentation = items[0].presentation.as_ref().unwrap();
        assert_eq!(presentation.title, "Prepare laptop");
        assert_eq!(presentation.due_at, Some(1_795_132_800_000));
        assert_eq!(presentation.next_action, "Prepare directory account");
        assert_eq!(presentation.blocker, None);
        // Review rows carry no canAct/actionKind pre-filter; the
        // transported values pass through verbatim.
        assert_eq!(items[1].can_act, None);
        assert_eq!(items[1].action_kind, None);
        assert_eq!(items[1].queue, WorkQueue::Waiting);
        assert_eq!(
            items[1].presentation.as_ref().unwrap().responsible_queue,
            "Access reviewers"
        );
    }

    #[test]
    fn organization_workspace_rows_use_owner_review_and_requester_facts() {
        let base = WorkspaceChange {
            id: "change".into(),
            target_node_id: None,
            action: "create".into(),
            node_kind: "branch".into(),
            slug: Some("branch".into()),
            display_name: "Branch".into(),
            branch_id: None,
            source_branch_id: None,
            expected_node_version: None,
            state: "submitted".into(),
            version: 1,
            requested_by: "other".into(),
            reviewed_by: None,
            reason: "reason".into(),
            review_reason: None,
            created_at: 1,
            updated_at: 2,
            reviewed_at: None,
            applied_at: None,
            can_review: true,
            events: Vec::new(),
        };
        let review = organization_workspace_change_items(&[base.clone()], "user", "company");
        assert_eq!(review[0].queue, WorkQueue::Todo);
        assert_eq!(review[0].can_act, Some(true));
        assert_eq!(review[0].relationships, ["approval"]);
        assert!(review[0].href.contains("changeId=change"));

        let own = organization_workspace_change_items(
            &[WorkspaceChange {
                requested_by: "user".into(),
                can_review: false,
                state: "draft".into(),
                ..base.clone()
            }],
            "user",
            "company",
        );
        assert_eq!(own[0].queue, WorkQueue::Todo);
        assert_eq!(own[0].relationships, ["requested"]);

        let waiting = organization_workspace_change_items(
            &[WorkspaceChange {
                can_review: false,
                ..base
            }],
            "user",
            "company",
        );
        assert_eq!(waiting[0].queue, WorkQueue::Waiting);
        assert_eq!(waiting[0].can_act, Some(false));
        assert_eq!(waiting[0].relationships, ["team"]);
    }

    #[test]
    fn projected_work_rows_preserve_source_type_and_queue() {
        let rows = [
            ProjectedWorkRow {
                id: "work-1".into(),
                source_type: "staff_task".into(),
                source_id: "task-1".into(),
                queue: "todo".into(),
                updated_at: 5,
            },
            ProjectedWorkRow {
                id: "work-2".into(),
                source_type: "leave_request".into(),
                source_id: "leave-1".into(),
                queue: "completed".into(),
                updated_at: 6,
            },
        ];
        let items = projected_work_items(&rows);
        assert_eq!(items[0].id, "projected:work-1");
        assert_eq!(items[0].kind, "staff_task");
        assert_eq!(items[0].queue, WorkQueue::Todo);
        assert_eq!(items[0].updated_at, 5);
        assert_eq!(items[1].queue, WorkQueue::Completed);
        assert_eq!(items[1].source_id.as_deref(), Some("leave-1"));
    }

    #[test]
    fn maps_operations_collaboration_and_field_financial_values() {
        let exception = erpx_operations_server::public::field_exceptions::ExceptionWork {
            id: "exception-1".into(),
            kind: "operational_exception",
            title: "Exception".into(),
            detail: "Issue".into(),
            status: "open".into(),
            updated_at: 11,
            due_at: 12,
            can_act: true,
            queue: "todo",
            responsible_queue: "Assigned exception owner",
            next_action: "Acknowledge the exception",
            relationships: vec!["assigned"],
        };
        let action = erpx_collaboration_server::public::collaboration_work::ActionWork {
            id: "action-1".into(),
            kind: "collaboration_action",
            title: "Action".into(),
            detail: "Detail".into(),
            href: "/field-service/collaboration",
            status: "open".into(),
            updated_at: 21,
            due_at: 22,
            queue: "todo",
            can_act: true,
            responsible_queue: "Assigned action owner",
            next_action: "Complete with evidence",
            blocker: None,
            relationships: vec!["assigned"],
        };
        let field = serde_json::json!({
            "id":"invoice-1","type":"invoice","actionKind":"work",
            "title":"INV-1","href":"/finance/invoices/invoice-1","status":"draft",
            "updatedAt":31,"queue":"todo","canAct":true,
            "relationships":["requested","assigned"]
        });
        let operation = operation_exception_items(&[exception]);
        assert_eq!(operation[0].queue, WorkQueue::Todo);
        assert_eq!(operation[0].updated_at, 11);
        assert_eq!(operation[0].href, "/operations/exception-1");
        let presentation = operation[0].presentation.as_ref().unwrap();
        assert_eq!(presentation.title, "Exception");
        assert_eq!(presentation.next_action, "Acknowledge the exception");
        assert_eq!(presentation.due_at, Some(12));
        assert!(operation_exception_items(&[]).is_empty());
        let collaboration = collaboration_action_items(&[action]);
        // The retained item carries no actionKind: the display next-action
        // is presentation, never an action kind.
        assert_eq!(collaboration[0].action_kind, None);
        let presentation = collaboration[0].presentation.as_ref().unwrap();
        assert_eq!(presentation.next_action, "Complete with evidence");
        assert_eq!(presentation.responsible_queue, "Assigned action owner");
        assert_eq!(presentation.due_at, Some(22));
        assert_eq!(collaboration[0].relationships, ["assigned"]);
        assert!(collaboration_action_items(&[]).is_empty());
        let blocked = erpx_collaboration_server::public::collaboration_work::ActionWork {
            id: "action-2".into(),
            kind: "collaboration_action",
            title: "Blocked".into(),
            detail: "Detail".into(),
            href: "/collaboration".into(),
            status: "open".into(),
            updated_at: 23,
            due_at: 0,
            queue: "waiting",
            can_act: false,
            responsible_queue: "Assigned action owner",
            next_action: "Review routing and source context",
            blocker: Some(
                "Assigned owner is no longer eligible; reviewer reassignment is required",
            ),
            relationships: vec!["team"],
        };
        let blocked = collaboration_action_items(&[blocked]);
        let presentation = blocked[0].presentation.as_ref().unwrap();
        assert_eq!(
            presentation.blocker.as_deref(),
            Some("Assigned owner is no longer eligible; reviewer reassignment is required")
        );
        assert_eq!(presentation.due_at, None, "zero due sentinel stays unset");
        assert_eq!(blocked[0].queue, WorkQueue::Waiting);
        let financial = field_financial_items(&[field]);
        assert_eq!(financial[0].id, "field_financial:invoice-1");
        assert_eq!(financial[0].kind, "invoice");
        assert_eq!(financial[0].action_kind.as_deref(), Some("work"));
        assert_eq!(financial[0].relationships, ["requested", "assigned"]);
        let access = customer_access_json_items(&[serde_json::json!({
            "id":"access-1","type":"customer_access","title":"Customer access",
            "href":"/customer-access/access-1","status":"pending","updatedAt":41,
            "queue":"todo","canAct":true,"relationships":["approval"]
        })]);
        assert_eq!(access[0].id, "customer_access:access-1");
        assert_eq!(access[0].relationships, ["approval"]);
        assert_eq!(access[0].queue, WorkQueue::Todo);
    }

    fn quality_hold(status: HoldStatus) -> erpx_quality_server::public::quality_read::QualityHold {
        erpx_quality_server::public::quality_read::QualityHold {
            id: "hold-1".into(),
            company_id: "company".into(),
            branch_id: "branch".into(),
            warehouse_id: "warehouse".into(),
            product_id: "product".into(),
            lot_id: None,
            reason: "Reason".into(),
            due_date: "2026-11-10".into(),
            status,
            created_by: "creator".into(),
            last_inspector: None,
            last_result: None,
            released_by: None,
            release_reason: None,
            released_at: None,
            version: 1,
            created_at: 1,
            updated_at: 9,
            spec_id: None,
            spec_version: None,
            quantity_scope: "all".into(),
            held_quantity_milli: Some(1000),
            source_type: None,
            source_id: None,
            cancel_requested_by: None,
            cancel_reason: None,
            cancelled_by: None,
            cancelled_at: None,
            disposition_kind: None,
            disposition_reason: None,
            disposition_requested_by: None,
            disposition_count_id: None,
            disposition_quantity_milli: None,
            disposed_by: None,
            disposed_at: None,
            inspection_count: 0,
        }
    }

    fn learning_assignment(
        status: &str,
        learner_eligible: bool,
    ) -> erpx_learning_server::public::learning::AssignmentRow {
        erpx_learning_server::public::learning::AssignmentRow {
            id: "assignment-1".into(),
            company_id: "company".into(),
            branch_id: "branch".into(),
            department_id: None,
            course_id: "course".into(),
            course_version: 1,
            learner_id: "learner".into(),
            due_date: "2026-11-10".into(),
            status: status.into(),
            attendance: None,
            score_bps: None,
            result_evidence: None,
            completion_reason: None,
            created_by: "creator".into(),
            version: 1,
            created_at: 1,
            updated_at: 9,
            course_title: "Safety".into(),
            required_for: None,
            person_id: None,
            learner_name: None,
            learner_eligible,
        }
    }

    fn marketing_candidate(
        created_by: &str,
    ) -> erpx_marketing_server::public::lead_candidate::MarketingLeadCandidateRow {
        erpx_marketing_server::public::lead_candidate::MarketingLeadCandidateRow {
            id: "candidate-1".into(),
            company_id: "company".into(),
            branch_id: "branch".into(),
            department_id: None,
            form_id: "form".into(),
            form_version: 1,
            form_name: "Contact".into(),
            contact_name: "Fictional contact".into(),
            contact_detail: "contact@example.test".into(),
            consent_evidence: "Consent recorded".into(),
            attribution_json: "{}".into(),
            brief: "Review consent".into(),
            status: "pending".into(),
            crm_lead_id: None,
            created_by: created_by.into(),
            reviewed_by: None,
            version: 1,
            created_at: 1,
            updated_at: 9,
        }
    }

    fn organization_change(
        state: erpx_organization_server::public::organization_nodes::NodeChangeState,
    ) -> erpx_organization_server::public::organization_nodes::ChangeRow {
        use erpx_organization_server::public::organization_nodes::{
            NodeChangeAction, NodeLifecycleKind,
        };
        erpx_organization_server::public::organization_nodes::ChangeRow {
            id: "change-1".into(),
            target_node_id: None,
            action: NodeChangeAction::Create,
            node_kind: NodeLifecycleKind::Branch,
            slug: Some("branch".into()),
            display_name: "Branch".into(),
            branch_id: None,
            source_branch_id: None,
            expected_node_version: None,
            state,
            version: 1,
            requested_by: erpx_platform_shared_server::public::UserId::new("requester").unwrap(),
            reviewed_by: None,
            reason: "Reason".into(),
            review_reason: None,
            created_at: 1,
            updated_at: 9,
            reviewed_at: None,
            applied_at: None,
        }
    }

    fn benefit_election(
        status: &str,
        person_id: &str,
    ) -> erpx_benefits_server::public::workspace::BenefitElectionRow {
        erpx_benefits_server::public::workspace::BenefitElectionRow {
            id: "election-1".into(),
            company_id: "company".into(),
            person_id: person_id.into(),
            engagement_id: "engagement".into(),
            plan_id: "plan".into(),
            plan_name: "Health".into(),
            employee_name: "Fictional employee".into(),
            plan_version: 1,
            window_id: "window".into(),
            window_version: 1,
            coverage_type: "employee".into(),
            currency: "THB".into(),
            employee_deduction_minor: 100,
            employer_cost_minor: 200,
            effective_from: "2026-11-01".into(),
            effective_to: None,
            status: status.into(),
            version: 1,
            created_at: 1,
            updated_at: 9,
        }
    }

    fn duplicate_review(
        status: &str,
        created_by: &str,
    ) -> erpx_customer_authority_server::public::duplicates::DuplicateReviewRow {
        erpx_customer_authority_server::public::duplicates::DuplicateReviewRow {
            id: "duplicate-1".into(),
            company_id: "company".into(),
            left_customer_id: "left".into(),
            right_customer_id: "right".into(),
            left_name: "Left".into(),
            right_name: "Right".into(),
            left_code: "C-LEFT".into(),
            right_code: "C-RIGHT".into(),
            left_tax_registration: None,
            right_tax_registration: None,
            left_status: "active".into(),
            right_status: "active".into(),
            left_merged_into_id: None,
            right_merged_into_id: None,
            status: status.into(),
            canonical_customer_id: None,
            evidence: "Evidence".into(),
            created_by: created_by.into(),
            reviewed_by: None,
            version: 1,
            created_at: 1,
            updated_at: 9,
            actor_eligible: true,
        }
    }

    #[test]
    fn customer_duplicates_follow_review_and_merge_authority() {
        let authority = CustomerDuplicateAuthority {
            can_read: true,
            can_sales: true,
            can_approve: true,
        };
        let reviewer = customer_duplicate_items(
            &[duplicate_review("pending", "creator")],
            "reviewer",
            &authority,
        );
        assert_eq!(reviewer[0].queue, WorkQueue::Todo);
        assert_eq!(reviewer[0].relationships, ["approval"]);
        assert_eq!(reviewer[0].action_kind.as_deref(), Some("approval"));
        let creator = customer_duplicate_items(
            &[duplicate_review("pending", "creator")],
            "creator",
            &authority,
        );
        assert_eq!(creator[0].relationships, ["requested"]);
        let closed = customer_duplicate_items(
            &[duplicate_review("duplicate", "creator")],
            "reviewer",
            &authority,
        );
        assert_eq!(closed[0].queue, WorkQueue::Todo);
        // Eligibility is per-row: the creator is never independent, and an
        // inactive pair can never merge even for an eligible approver.
        let own_duplicate = customer_duplicate_items(
            &[duplicate_review("duplicate", "creator")],
            "creator",
            &authority,
        );
        assert_eq!(own_duplicate[0].can_act, Some(false));
        assert_eq!(own_duplicate[0].queue, WorkQueue::Completed);
        let mut inactive = duplicate_review("duplicate", "creator");
        inactive.left_status = "blocked".into();
        let blocked_merge = customer_duplicate_items(&[inactive], "reviewer", &authority);
        assert_eq!(blocked_merge[0].can_act, Some(false));
        let denied = customer_duplicate_items(
            &[duplicate_review("pending", "creator")],
            "reviewer",
            &CustomerDuplicateAuthority {
                can_read: false,
                ..authority
            },
        );
        assert!(denied.is_empty());
    }

    #[test]
    fn benefit_elections_keep_employee_submit_and_independent_review() {
        let row = BenefitElectionWorkRow {
            election: benefit_election("elected", "person-1"),
            acknowledged_by: None,
        };
        let own = benefit_election_items(&[row], "person-1", "user-1", false);
        assert_eq!(own[0].queue, WorkQueue::Todo);
        assert_eq!(own[0].relationships, ["requested"]);
        let row = BenefitElectionWorkRow {
            election: benefit_election("submitted", "person-2"),
            acknowledged_by: None,
        };
        let reviewer = benefit_election_items(&[row], "person-1", "reviewer", true);
        assert_eq!(reviewer[0].queue, WorkQueue::Todo);
        assert_eq!(reviewer[0].relationships, ["team", "approval"]);
        let row = BenefitElectionWorkRow {
            election: benefit_election("acknowledged", "person-2"),
            acknowledged_by: Some("reviewer".into()),
        };
        let same_reviewer = benefit_election_items(&[row], "person-1", "reviewer", true);
        assert_eq!(same_reviewer[0].queue, WorkQueue::Waiting);
        assert_eq!(same_reviewer[0].can_act, Some(false));
    }

    #[test]
    fn benefit_purchase_redaction_strips_actions_without_settle_existing() {
        let row = BenefitElectionWorkRow {
            election: benefit_election("submitted", "person-2"),
            acknowledged_by: None,
        };
        let mut items = benefit_election_items(&[row], "person-1", "reviewer", true);
        redact_benefit_items(&mut items, Some(true));
        assert_eq!(items[0].can_act, Some(true));
        redact_benefit_items(&mut items, None);
        assert_eq!(items[0].can_act, Some(true));
        redact_benefit_items(&mut items, Some(false));
        assert_eq!(items[0].can_act, Some(false));
        assert_eq!(items[0].queue, WorkQueue::Waiting);
        assert_eq!(items[0].relationships, ["team"]);
    }

    #[test]
    fn organization_changes_follow_independent_review_rules() {
        use erpx_organization_server::public::organization_nodes::NodeChangeState;
        let row = OrganizationChangeWorkRow {
            change: organization_change(NodeChangeState::Submitted),
            company_id: "company".into(),
        };
        let reviewer = organization_change_items(&[row], "reviewer", &["reviewer"]);
        assert_eq!(reviewer[0].queue, WorkQueue::Todo);
        assert_eq!(reviewer[0].relationships, ["approval"]);
        assert!(reviewer[0].href.contains("changeId=change-1"));
        let row = OrganizationChangeWorkRow {
            change: organization_change(NodeChangeState::Submitted),
            company_id: "company".into(),
        };
        let requester = organization_change_items(&[row], "requester", &["requester"]);
        assert_eq!(requester[0].queue, WorkQueue::Waiting);
        assert_eq!(requester[0].can_act, Some(false));
        let row = OrganizationChangeWorkRow {
            change: organization_change(NodeChangeState::Applied),
            company_id: "company".into(),
        };
        let completed = organization_change_items(&[row], "reviewer", &["reviewer"]);
        assert_eq!(completed[0].queue, WorkQueue::Completed);
    }

    #[test]
    fn marketing_candidates_separate_creator_from_reviewer() {
        let own = marketing_candidate_items(&[marketing_candidate("creator")], "creator");
        assert_eq!(own[0].id, "marketing_candidate:candidate-1");
        assert_eq!(own[0].queue, WorkQueue::Waiting);
        assert_eq!(own[0].can_act, Some(false));
        assert_eq!(own[0].relationships, ["requested"]);
        let reviewer = marketing_candidate_items(&[marketing_candidate("creator")], "reviewer");
        assert_eq!(reviewer[0].queue, WorkQueue::Todo);
        assert_eq!(reviewer[0].can_act, Some(true));
        assert_eq!(reviewer[0].relationships, ["approval"]);
    }

    #[test]
    fn learning_assignments_follow_learner_and_reviewer_rules() {
        let own =
            learning_assignment_items(&[learning_assignment("assigned", true)], "learner", false);
        assert_eq!(own[0].id, "learning_assignment:assignment-1");
        assert_eq!(own[0].queue, WorkQueue::Todo);
        assert_eq!(own[0].relationships, ["assigned"]);
        let reviewer =
            learning_assignment_items(&[learning_assignment("assigned", false)], "reviewer", true);
        assert_eq!(reviewer[0].can_act, Some(true));
        assert_eq!(reviewer[0].relationships, ["team"]);
        let completed =
            learning_assignment_items(&[learning_assignment("completed", true)], "learner", false);
        assert_eq!(completed[0].queue, WorkQueue::Completed);
        assert_eq!(completed[0].can_act, Some(false));
    }

    #[test]
    fn quality_holds_follow_independence_and_terminal_rules() {
        let authority = QualityWorkAuthority {
            can_read: true,
            department_scope: false,
            can_inspect: true,
            can_release: true,
            same_person: &|id: &str| id == "inspector",
        };
        let items = quality_hold_items(&[quality_hold(HoldStatus::Held)], &authority);
        assert_eq!(items[0].id, "quality_hold:hold-1");
        assert_eq!(items[0].queue, WorkQueue::Todo);
        assert_eq!(items[0].relationships, ["approval"]);
        assert_eq!(items[0].action_kind.as_deref(), Some("work"));
        let unreviewable = QualityWorkAuthority {
            can_inspect: false,
            can_release: false,
            department_scope: true,
            ..authority
        };
        assert!(quality_hold_items(&[quality_hold(HoldStatus::Held)], &unreviewable).is_empty());
        let released = quality_hold_items(&[quality_hold(HoldStatus::Released)], &authority);
        assert_eq!(released[0].queue, WorkQueue::Completed);
        assert_eq!(released[0].can_act, Some(false));
    }

    #[test]
    fn approval_rows_become_actionable_approval_items() {
        let rows = vec![
            erpx_workflow_server::public::approval_oversight::ApprovalQueueRow {
                id: "approval-1".into(),
                company_id: "company".into(),
                branch_id: None,
                department_id: None,
                record_type: "expense".into(),
                record_id: "expense-1".into(),
                state: "pending".into(),
                blocked_reason: None,
                version: 1,
                created_at: 7,
            },
            erpx_workflow_server::public::approval_oversight::ApprovalQueueRow {
                id: "approval-2".into(),
                company_id: "company".into(),
                branch_id: None,
                department_id: None,
                record_type: "leave_request".into(),
                record_id: "leave-1".into(),
                state: "blocked".into(),
                blocked_reason: Some("Evidence".into()),
                version: 1,
                created_at: 8,
            },
        ];
        let items = approval_items(&rows);
        assert_eq!(items[0].queue, WorkQueue::Todo);
        assert_eq!(items[0].action_kind.as_deref(), Some("approval"));
        assert_eq!(items[0].source_id.as_deref(), Some("expense-1"));
        assert_eq!(items[1].queue, WorkQueue::Waiting);
        assert_eq!(items[1].can_act, Some(false));
        assert_eq!(items[1].relationships, ["approval"]);
    }

    #[test]
    fn approval_items_make_the_approvals_card_available() {
        use crate::domain::navigation_destinations::NavigationShortcutFacts;
        use crate::domain::work_card_availability::{WorkCapabilitiesFact, WorkSnapshotFact};
        use crate::domain::work_card_selection::available_work_cards;
        let rows = [
            erpx_workflow_server::public::approval_oversight::ApprovalQueueRow {
                id: "approval-1".into(),
                company_id: "company".into(),
                branch_id: None,
                department_id: None,
                record_type: "expense".into(),
                record_id: "expense-1".into(),
                state: "pending".into(),
                blocked_reason: None,
                version: 1,
                created_at: 7,
            },
        ];
        let available = available_work_cards(
            &WorkSnapshotFact {
                items: approval_items(&rows),
            },
            &WorkCapabilitiesFact::default(),
            &NavigationShortcutFacts {
                beta: false,
                scope_is_department: false,
                executive_visible: false,
                commerce_read: false,
                inventory_read: false,
                finance_read: false,
                support_read: false,
                quality_read: false,
                records_read: false,
                active_modules: &[],
            },
        );
        assert!(available.contains("approvals"));
        assert!(available.contains("expenses"));
    }

    #[test]
    fn preserves_owner_queue_action_relationships_and_href() {
        let ticket = TicketWorkItem {
            id: "ticket-1".into(),
            title: "Ticket".into(),
            detail: "Detail".into(),
            href: "/support/ticket-1".into(),
            status: "open".into(),
            queue: "todo".into(),
            can_act: true,
            responsible_queue: "Support agent".into(),
            relationships: vec!["assigned".into()],
        };
        let incident = IncidentWorkItem {
            id: "incident-1".into(),
            title: "Incident".into(),
            detail: "Detail".into(),
            href: "/support/incidents/incident-1".into(),
            status: "open".into(),
            queue: "waiting".into(),
            can_act: false,
            responsible_queue: "Incident owner".into(),
            relationships: vec!["requested".into()],
        };
        let session = SessionWorkItem {
            id: "session-1".into(),
            title: "Session".into(),
            href: "/support/sessions/session-1".into(),
            status: "pending".into(),
            queue: "completed".into(),
            can_act: false,
        };
        let field = FieldServiceWorkItem {
            id: "order-1".into(),
            kind: "field_service".into(),
            title: "Order".into(),
            detail: "Detail".into(),
            href: "/field-service/order-1".into(),
            status: "open".into(),
            updated_at: 42,
            queue: "todo".into(),
            can_act: true,
            responsible_queue: "Dispatcher".into(),
            relationships: vec!["team".into()],
            next_action: Some("dispatch".into()),
            due_at: None,
            blocker: None,
        };
        assert_eq!(
            support_ticket_items(&[ticket])[0],
            WorkItemFact {
                category: None,
                setup_reason: None,
                id: "support_ticket:ticket-1".into(),
                kind: "support_ticket".into(),
                queue: WorkQueue::Todo,
                can_act: Some(true),
                action_kind: None,
                relationships: vec!["assigned".into()],
                updated_at: 0,
                source_id: Some("ticket-1".into()),
                presentation: None,
                href: "/support/ticket-1".into(),
            }
        );
        assert_eq!(
            support_incident_items(&[incident])[0].queue,
            WorkQueue::Waiting
        );
        assert_eq!(
            support_session_items(&[session])[0].queue,
            WorkQueue::Completed
        );
        let mapped = &field_service_items(&[field])[0];
        assert_eq!(mapped.id, "field_service:order-1");
        assert_eq!(mapped.updated_at, 42);
        assert_eq!(mapped.relationships, ["team"]);
        assert_eq!(mapped.queue, WorkQueue::Todo);
    }

    fn expense_row(status: &str, created_by: &str) -> ExpenseWorkRow {
        ExpenseWorkRow {
            id: "expense-1".into(),
            legal_name: "Acme Co".into(),
            merchant: None,
            currency: Some("THB".into()),
            amount_minor: Some(1000),
            tax_minor: 70,
            outstanding_minor: None,
            status: status.into(),
            workflow_version: 2,
            workflow_stage: Some("department_approval".into()),
            created_by: created_by.into(),
            prepared_by: None,
            claimant_user_id: None,
            approved_by: None,
            cancelled_at: None,
            current_approver_id: None,
            can_decide: 0,
            can_post: 0,
            can_pay: 0,
            approval_blocked_reason: None,
            expense_purchase_new_work: None,
            expense_purchase_settle_existing: None,
            updated_at: 9,
        }
    }

    fn expense_authority<'a>(
        actor: &'a str,
        same: &'a dyn Fn(&str) -> bool,
    ) -> ExpenseWorkAuthority<'a> {
        ExpenseWorkAuthority {
            actor_user_id: actor,
            can_post_expenses: true,
            can_pay: true,
            can_manage_iam: false,
            finance_scope: true,
            same_person: same,
        }
    }

    #[test]
    fn expenses_keep_own_editable_claims_and_drop_unrelated_waiting_rows() {
        let own = expense_items(
            &[expense_row("draft", "claimant")],
            &expense_authority("claimant", &|id| id == "claimant"),
        );
        assert_eq!(own.len(), 1);
        assert_eq!(own[0].id, "expense:expense-1");
        assert_eq!(own[0].kind, "expense");
        assert_eq!(own[0].queue, WorkQueue::Todo);
        assert_eq!(own[0].can_act, Some(true));
        assert_eq!(own[0].relationships, ["requested"]);
        assert_eq!(own[0].href, "/expenses/expense-1");
        assert_eq!(
            own[0].presentation.as_ref().unwrap().detail,
            "Complete and submit claim · THB 10.70"
        );
        // A stranger's non-actionable claim is retained nowhere.
        let mut stranger = expense_row("approved", "someone");
        stranger.workflow_stage = Some("payment".into());
        assert!(
            expense_items(
                &[stranger],
                &expense_authority("claimant", &|id| id == "claimant")
            )
            .is_empty()
        );
        assert!(
            expense_items(&[], &expense_authority("claimant", &|id| id == "claimant")).is_empty()
        );
    }

    #[test]
    fn expenses_follow_review_independence_and_purchase_markers() {
        let mut review = expense_row("in_review", "creator");
        review.can_decide = 1;
        let items = expense_items(
            &[review.clone()],
            &expense_authority("approver", &|id| id == "approver"),
        );
        assert_eq!(items[0].queue, WorkQueue::Todo);
        assert_eq!(items[0].action_kind.as_deref(), Some("approval"));
        assert_eq!(items[0].relationships, ["approval"]);
        assert_eq!(
            items[0].presentation.as_ref().unwrap().responsible_queue,
            "Department approval"
        );
        // The creator cannot review their own claim; as its owner they still
        // retain the waiting claim row (the retained own-claim retention).
        let own_view = expense_items(
            &[review.clone()],
            &expense_authority("creator", &|id| id == "creator"),
        );
        assert_eq!(own_view.len(), 1);
        assert_eq!(own_view[0].can_act, Some(false));
        assert_eq!(own_view[0].queue, WorkQueue::Waiting);
        review.expense_purchase_settle_existing = Some(0);
        assert!(
            expense_items(
                &[review],
                &expense_authority("approver", &|id| id == "approver")
            )
            .is_empty()
        );
        // new-work=0 removes the edit fact but the own claim stays visible.
        let mut own = expense_row("draft", "claimant");
        own.expense_purchase_new_work = Some(0);
        let items = expense_items(
            &[own],
            &expense_authority("claimant", &|id| id == "claimant"),
        );
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].can_act, Some(false));
        assert_eq!(items[0].queue, WorkQueue::Waiting);
    }

    #[test]
    fn expenses_edit_and_review_use_same_person_aliases() {
        // Owner `mayEditExpense`/`mayReviewExpense` consult
        // `samePerson` (alias-aware); application-level independence
        // and own-retention stay exact-actor.
        let same_alias = |id: &str| id == "user-1" || id == "alias-1";
        let authority = expense_authority("user-1", &same_alias);

        let mut aliased_draft = expense_row("draft", "alias-1");
        aliased_draft.claimant_user_id = None;
        let items = expense_items(&[aliased_draft.clone()], &authority);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].can_act, Some(true));
        assert_eq!(items[0].queue, WorkQueue::Todo);
        // Exact-only identity cannot edit the aliased draft and the
        // row is not retained (not own under exact ownership).
        let exact = expense_authority("user-1", &|id| id == "user-1");
        assert!(expense_items(&[aliased_draft], &exact).is_empty());

        let mut aliased_review = expense_row("in_review", "creator-x");
        aliased_review.can_decide = 1;
        aliased_review.current_approver_id = Some("alias-1".into());
        let items = expense_items(&[aliased_review.clone()], &authority);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].action_kind.as_deref(), Some("approval"));
        // v1 selects the reviewer by `samePerson(current_approver_id)`;
        // v2 trusts the upstream actor-specific `can_decide` fact
        // (approver-or-pool via `iam_same_person`), so rechecking the
        // named approver there would hide pool members.
        let mut aliased_review_v1 = aliased_review;
        aliased_review_v1.workflow_version = 1;
        assert!(expense_items(&[aliased_review_v1], &exact).is_empty());
    }

    #[test]
    fn staff_and_leave_items_carry_no_invented_next_action() {
        // Retained staff/leave items have no nextAction field; the
        // native presentation stays vacant instead of inventing one.
        let task = StaffTaskWorkRow {
            id: "task-1".into(),
            title: "Inspect pump".into(),
            state: "in_progress".into(),
            assignee_name: "Niran".into(),
            assignee_user_id: "assignee".into(),
            creator_user_id: "creator".into(),
            project_title: None,
            due_at: None,
            updated_at: 3,
            permitted_actions: vec!["complete".into()],
            blocked_reason: None,
            current_approver_name: None,
        };
        let items = staff_task_items(&[task], "assignee");
        assert_eq!(items[0].presentation.as_ref().unwrap().next_action, "");

        let row = LeaveWorkRow {
            id: "leave-1".into(),
            number: "LV-1".into(),
            state: "submitted".into(),
            start_date: "2026-12-01".into(),
            days: 3,
            handover_note: "Cover arranged".into(),
            queue: "todo".into(),
            is_approval: true,
            current_approver: Some("Boss".into()),
            blocked_reason: None,
            created_by: "requester".into(),
            updated_at: 8,
        };
        let items = leave_items(&[row], "manager");
        assert_eq!(items[0].presentation.as_ref().unwrap().next_action, "");
    }

    #[test]
    fn expenses_follow_legacy_post_and_reimburse_rules() {
        // workflow_version 1 + approved + finance scope + independent +
        // expense.approve => postable (approval relationship).
        let mut postable = expense_row("approved", "creator");
        postable.workflow_version = 1;
        postable.workflow_stage = Some("gl_posting".into());
        let items = expense_items(
            &[postable],
            &expense_authority("finance", &|id| id == "finance"),
        );
        assert_eq!(items[0].can_act, Some(true));
        assert_eq!(items[0].relationships, ["approval"]);
        assert_eq!(
            items[0].presentation.as_ref().unwrap().detail,
            "Post approved obligation · THB 10.70"
        );
        // workflow_version 2 posted claim payable only through can_pay.
        let mut payable = expense_row("posted", "creator");
        payable.workflow_stage = Some("payment".into());
        payable.can_pay = 1;
        let items = expense_items(
            &[payable],
            &expense_authority("treasury", &|id| id == "treasury"),
        );
        assert_eq!(items[0].relationships, ["assigned"]);
        assert_eq!(
            items[0].presentation.as_ref().unwrap().responsible_queue,
            "Treasury"
        );
    }

    fn count_row(status: &str, created_by: &str) -> StockCountWorkRow {
        StockCountWorkRow {
            id: "count-1".into(),
            number: "CNT-1".into(),
            warehouse_name: "Main".into(),
            status: status.into(),
            created_by: created_by.into(),
            prepared_by: None,
            approved_by: None,
            initial_physical_source: false,
            manufacturing_initial_physical_source: false,
            purchase_new_work: None,
            purchase_settle_existing: None,
            updated_at: 7,
        }
    }

    #[test]
    fn stock_counts_follow_edit_review_and_purchase_axes() {
        let same = |id: &str| id == "warehouse-user";
        let authority = StockCountWorkAuthority {
            actor_user_id: "warehouse-user",
            can_prepare: true,
            can_approve: false,
            same_person: &same,
        };
        let own = stock_count_items(&[count_row("draft", "warehouse-user")], &authority);
        assert_eq!(own.len(), 1);
        assert_eq!(own[0].kind, "stock_count");
        assert_eq!(own[0].queue, WorkQueue::Todo);
        assert_eq!(own[0].relationships, ["requested", "assigned"]);
        assert_eq!(own[0].href, "/stock-counts/count-1");
        // Independent reviewer shape.
        let reviewer = StockCountWorkAuthority {
            actor_user_id: "finance-user",
            can_prepare: false,
            can_approve: true,
            same_person: &|id: &str| id == "finance-user",
        };
        let review = stock_count_items(&[count_row("submitted", "warehouse-user")], &reviewer);
        assert_eq!(review[0].action_kind.as_deref(), Some("approval"));
        assert_eq!(review[0].relationships, ["approval"]);
        assert_eq!(
            review[0].presentation.as_ref().unwrap().responsible_queue,
            "Finance review"
        );
        // settle-existing=0 removes the review fact; an unrelated submitted
        // count is then retained nowhere.
        let mut denied = count_row("submitted", "warehouse-user");
        denied.purchase_settle_existing = Some(false);
        assert!(stock_count_items(&[denied], &reviewer).is_empty());
        assert!(stock_count_items(&[], &authority).is_empty());
    }

    #[test]
    fn stock_counts_route_initial_physical_sources_to_their_landings() {
        let same = |id: &str| id == "user";
        let authority = StockCountWorkAuthority {
            actor_user_id: "user",
            can_prepare: true,
            can_approve: false,
            same_person: &same,
        };
        let mut initial = count_row("draft", "user");
        initial.initial_physical_source = true;
        initial.id = "count 1".into();
        let items = stock_count_items(&[initial], &authority);
        assert_eq!(
            items[0].href,
            "/customers-sales/sales/settings/initial-stock/count%201"
        );
        let mut manufacturing = count_row("draft", "user");
        manufacturing.manufacturing_initial_physical_source = true;
        let items = stock_count_items(&[manufacturing], &authority);
        assert_eq!(
            items[0].href,
            "/production/manufacturing/settings/initial-stock/count-1"
        );
    }

    fn transfer_row(status: &str, created_by: &str) -> TransferWorkRow {
        TransferWorkRow {
            id: "transfer-1".into(),
            number: "TR-1".into(),
            source_warehouse_name: "Source".into(),
            target_warehouse_name: "Target".into(),
            source_branch_id: Some("branch-a".into()),
            target_branch_id: Some("branch-b".into()),
            delivery_mode: Some("transit".into()),
            status: status.into(),
            created_by: created_by.into(),
            prepared_by: None,
            approved_by: None,
            purchase_new_work: None,
            purchase_settle_existing: None,
            updated_at: 5,
        }
    }

    #[test]
    fn transfers_follow_branch_scope_review_and_terminal_retention() {
        let same = |id: &str| id == "source-user";
        let authority = TransferWorkAuthority {
            actor_user_id: "source-user",
            branch_id: Some("branch-a"),
            can_prepare: true,
            can_review: false,
            same_person: &same,
        };
        let own = transfer_items(&[transfer_row("draft", "source-user")], &authority);
        assert_eq!(own.len(), 1);
        assert_eq!(own[0].kind, "transfer");
        assert_eq!(own[0].queue, WorkQueue::Todo);
        assert_eq!(own[0].href, "/stock-transfers/transfer-1");
        assert_eq!(own[0].relationships, ["requested", "assigned"]);
        // A branch-scoped actor cannot edit another branch's transfer.
        let other_branch = TransferWorkAuthority {
            actor_user_id: "source-user",
            branch_id: Some("branch-b"),
            can_prepare: true,
            can_review: false,
            same_person: &same,
        };
        // Another branch's actor cannot edit it, but as its creator they
        // still retain the waiting row (the retained own-row retention).
        let retained = transfer_items(&[transfer_row("draft", "source-user")], &other_branch);
        assert_eq!(retained.len(), 1);
        assert_eq!(retained[0].can_act, Some(false));
        assert_eq!(retained[0].queue, WorkQueue::Waiting);
        // Transit review is an approval for the receiving branch reviewer.
        let receiver = TransferWorkAuthority {
            actor_user_id: "receiver",
            branch_id: Some("branch-b"),
            can_prepare: true,
            can_review: true,
            same_person: &|id: &str| id == "receiver",
        };
        let review = transfer_items(&[transfer_row("submitted", "source-user")], &receiver);
        assert_eq!(review[0].action_kind.as_deref(), Some("approval"));
        assert_eq!(
            review[0].presentation.as_ref().unwrap().responsible_queue,
            "Receiving warehouse"
        );
        assert!(transfer_items(&[], &authority).is_empty());
    }

    #[test]
    fn staff_tasks_follow_permitted_actions_blockers_and_approvers() {
        let mut task = StaffTaskWorkRow {
            id: "task-1".into(),
            title: "Inspect pump".into(),
            state: "in_progress".into(),
            assignee_name: "Niran".into(),
            assignee_user_id: "assignee".into(),
            creator_user_id: "creator".into(),
            project_title: None,
            due_at: Some(42),
            updated_at: 3,
            permitted_actions: vec!["complete".into()],
            blocked_reason: None,
            current_approver_name: None,
        };
        let items = staff_task_items(&[task.clone()], "assignee");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kind, "staff_task");
        assert_eq!(items[0].queue, WorkQueue::Todo);
        assert_eq!(items[0].relationships, ["assigned"]);
        assert_eq!(items[0].href, "/staff-tasks/task-1");
        assert_eq!(
            items[0].presentation.as_ref().unwrap().detail,
            "Niran · Operational task"
        );
        assert_eq!(items[0].presentation.as_ref().unwrap().due_at, Some(42));
        task.permitted_actions = vec!["approve".into()];
        task.blocked_reason = Some("Waiting on parts".into());
        task.current_approver_name = Some("Manager".into());
        let items = staff_task_items(&[task], "creator");
        assert_eq!(items[0].action_kind.as_deref(), Some("approval"));
        assert_eq!(items[0].relationships, ["requested", "approval"]);
        assert_eq!(
            items[0].presentation.as_ref().unwrap().detail,
            "Blocked: Waiting on parts"
        );
        assert_eq!(
            items[0].presentation.as_ref().unwrap().responsible_queue,
            "Manager"
        );
        assert!(staff_task_items(&[], "anyone").is_empty());
    }

    #[test]
    fn leave_rows_project_queue_approval_and_relationships() {
        let row = LeaveWorkRow {
            id: "leave-1".into(),
            number: "LV-1".into(),
            state: "submitted".into(),
            start_date: "2026-12-01".into(),
            days: 3,
            handover_note: "Cover arranged".into(),
            queue: "todo".into(),
            is_approval: true,
            current_approver: Some("Boss".into()),
            blocked_reason: None,
            created_by: "requester".into(),
            updated_at: 8,
        };
        let items = leave_items(&[row], "manager");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kind, "leave");
        assert_eq!(items[0].queue, WorkQueue::Todo);
        assert_eq!(items[0].can_act, None);
        assert_eq!(items[0].action_kind.as_deref(), Some("approval"));
        assert_eq!(items[0].relationships, ["approval"]);
        assert_eq!(items[0].href, "/tasks/people_payroll/leave-1");
        assert_eq!(
            items[0].presentation.as_ref().unwrap().title,
            "Leave request · LV-1"
        );
        assert_eq!(
            items[0].presentation.as_ref().unwrap().detail,
            "Awaiting Boss"
        );
        let own_row = LeaveWorkRow {
            id: "leave-1".into(),
            number: "LV-1".into(),
            state: "submitted".into(),
            start_date: "2026-12-01".into(),
            days: 3,
            handover_note: "Cover arranged".into(),
            queue: "waiting".into(),
            is_approval: false,
            current_approver: None,
            blocked_reason: None,
            created_by: "requester".into(),
            updated_at: 8,
        };
        let own = leave_items(&[own_row], "requester");
        assert_eq!(own[0].relationships, ["requested"]);
        assert_eq!(own[0].queue, WorkQueue::Waiting);
        assert!(leave_items(&[], "anyone").is_empty());
    }

    fn access_row(status: &str, expires_at: i64, reviewers: i64) -> AccessBindingRow {
        AccessBindingRow {
            id: "access-1".into(),
            company_id: "company".into(),
            order_id: "order-1".into(),
            customer_id: "customer-1".into(),
            email: "buyer@example.test".into(),
            expires_at,
            status: status.into(),
            reason: "Share".into(),
            created_by: "creator".into(),
            approved_by: None,
            reviewed_at: None,
            version: 1,
            created_at: 1,
            updated_at: 9,
            order_number: "SO-1".into(),
            order_state: "confirmed".into(),
            order_kind: "sales".into(),
            branch_id: None,
            department_id: None,
            actor_eligible: true,
            reviewers,
            identity_exists: false,
        }
    }

    #[test]
    fn customer_access_follows_review_expiry_and_purchase_redaction() {
        let authority = CustomerAccessAuthority {
            can_read: true,
            can_sales: true,
            can_approve: true,
        };
        let now = 1_000;
        let live = customer_access_items(
            &[access_row("pending", 2_000, 1)],
            "reviewer",
            &authority,
            now,
        );
        assert_eq!(live.len(), 1);
        assert_eq!(live[0].kind, "customer_access");
        assert_eq!(live[0].queue, WorkQueue::Todo);
        assert_eq!(live[0].can_act, Some(true));
        assert_eq!(live[0].relationships, ["approval"]);
        assert_eq!(live[0].href, "/customer-access/access-1");
        assert_eq!(live[0].presentation.as_ref().unwrap().status, "pending");
        // Expired pending rows are completed history shown as `expired`;
        // the relationship still follows raw reviewability (TS parity).
        let expired = customer_access_items(
            &[access_row("pending", 500, 1)],
            "reviewer",
            &authority,
            now,
        );
        assert_eq!(expired[0].queue, WorkQueue::Completed);
        assert_eq!(expired[0].can_act, Some(false));
        assert_eq!(expired[0].presentation.as_ref().unwrap().status, "expired");
        assert_eq!(expired[0].relationships, ["approval"]);
        // No eligible reviewer anywhere: live pending waits with the blocker.
        let unstaffed = customer_access_items(
            &[access_row("pending", 2_000, 0)],
            "reviewer",
            &authority,
            now,
        );
        assert_eq!(
            unstaffed[0]
                .presentation
                .as_ref()
                .unwrap()
                .blocker
                .as_deref(),
            Some("No eligible independent sales manager; administrator coverage is required")
        );
        // The creator never reviews; without approve authority nobody does.
        let own = customer_access_items(
            &[access_row("pending", 2_000, 1)],
            "creator",
            &authority,
            now,
        );
        assert_eq!(own[0].relationships, ["requested"]);
        let no_approve = CustomerAccessAuthority {
            can_approve: false,
            ..authority
        };
        let waiting = customer_access_items(
            &[access_row("pending", 2_000, 1)],
            "reviewer",
            &no_approve,
            now,
        );
        assert_eq!(waiting[0].queue, WorkQueue::Waiting);
        assert_eq!(waiting[0].can_act, Some(false));
        // Purchase redaction without new-work: history stays, actions go.
        let mut redacted = customer_access_items(
            &[access_row("pending", 2_000, 1)],
            "reviewer",
            &authority,
            now,
        );
        redact_customer_access_items(&mut redacted, Some(false));
        assert_eq!(redacted[0].can_act, Some(false));
        assert_eq!(redacted[0].queue, WorkQueue::Waiting);
        assert!(
            redacted[0].relationships.is_empty(),
            "approval is stripped, nothing remains"
        );
        let mut settled = customer_access_items(
            &[access_row("approved", 500, 1)],
            "reviewer",
            &authority,
            now,
        );
        redact_customer_access_items(&mut settled, Some(false));
        assert_eq!(
            settled[0].queue,
            WorkQueue::Completed,
            "completed rows keep their queue"
        );
        assert!(customer_access_items(&[], "reviewer", &authority, now).is_empty());
        let denied = CustomerAccessAuthority {
            can_sales: false,
            ..authority
        };
        assert!(
            customer_access_items(&[access_row("pending", 2_000, 1)], "reviewer", &denied, now)
                .is_empty()
        );
    }

    fn identity_row(status: &str, created_by: &str) -> IdentityChangeRow {
        IdentityChangeRow {
            id: "identity-1".into(),
            company_id: "company".into(),
            customer_id: "customer-1".into(),
            customer_name: "Acme".into(),
            customer_code: "C-1".into(),
            current_customer_version: 1,
            expected_customer_version: 1,
            previous: serde_json::json!({}),
            proposed: serde_json::json!({}),
            status: status.into(),
            evidence: "Evidence".into(),
            created_by: created_by.into(),
            reviewed_by: None,
            version: 1,
            created_at: 1,
            updated_at: 9,
            actor_eligible: true,
        }
    }

    #[test]
    fn customer_identity_follows_independent_review_rules() {
        let authority = CustomerIdentityAuthority {
            can_read: true,
            can_sales: true,
            can_approve: true,
        };
        let review = customer_identity_items(
            &[identity_row("pending", "creator")],
            "reviewer",
            &authority,
        );
        assert_eq!(review[0].kind, "customer_identity");
        assert_eq!(review[0].queue, WorkQueue::Todo);
        assert_eq!(review[0].can_act, Some(true));
        assert_eq!(review[0].action_kind.as_deref(), Some("approval"));
        assert_eq!(review[0].relationships, ["approval"]);
        assert_eq!(review[0].href, "/customer-identity/identity-1");
        assert_eq!(review[0].presentation.as_ref().unwrap().blocker, None);
        // The creator waits without a blocker-free approval relationship,
        // and a rejected row is completed history even when resubmittable
        // (the retained work listing never actions resubmission).
        let own =
            customer_identity_items(&[identity_row("pending", "creator")], "creator", &authority);
        assert_eq!(own[0].queue, WorkQueue::Waiting);
        assert_eq!(own[0].relationships, ["requested"]);
        assert_eq!(
            own[0].presentation.as_ref().unwrap().blocker.as_deref(),
            Some("Awaiting an eligible independent Company sales manager")
        );
        let rejected = customer_identity_items(
            &[identity_row("rejected", "creator")],
            "creator",
            &authority,
        );
        assert_eq!(rejected[0].queue, WorkQueue::Completed);
        assert_eq!(rejected[0].can_act, Some(false));
        let denied = CustomerIdentityAuthority {
            can_read: false,
            ..authority
        };
        assert!(
            customer_identity_items(&[identity_row("pending", "creator")], "reviewer", &denied)
                .is_empty()
        );
        assert!(customer_identity_items(&[], "reviewer", &authority).is_empty());
    }

    fn alert_row(phase: AlertPhase, can_ack: i64, recipients: i64) -> QualityAlertRow {
        QualityAlertRow {
            id: "alert-1".into(),
            hold_id: "hold-1".into(),
            phase,
            source_version: 1,
            hold_version: 1,
            due_date: "2026-12-10".into(),
            detected_at: 1_000,
            version: 1,
            acknowledged_by: None,
            acknowledged_at: None,
            reason: None,
            company_id: "company".into(),
            branch_id: "branch".into(),
            status: "held".into(),
            product_name: "Packaged goods".into(),
            warehouse_name: "Main warehouse".into(),
            can_ack,
            recipients,
        }
    }

    #[test]
    fn quality_alerts_follow_ack_now_rules_and_fold_into_holds() {
        let authority = QualityAlertAuthority {
            can_read: true,
            department_scope: false,
            can_inspect: true,
            can_release: false,
        };
        let row = QualityAlertWorkRow {
            alert: alert_row(AlertPhase::Overdue, 1, 2),
            settle_existing: None,
        };
        let alerts = quality_alert_items(&[row], &authority);
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].kind, "quality_alert");
        assert_eq!(alerts[0].id, "quality_alert:alert-1");
        assert_eq!(alerts[0].source_id.as_deref(), Some("quality_hold:hold-1"));
        assert_eq!(alerts[0].queue, WorkQueue::Todo);
        assert_eq!(alerts[0].can_act, Some(true));
        assert_eq!(alerts[0].relationships, ["assigned"]);
        assert_eq!(alerts[0].href, "/quality/hold-1");
        assert_eq!(alerts[0].updated_at, 1_000);
        let presentation = alerts[0].presentation.as_ref().unwrap();
        assert_eq!(presentation.title, "Overdue quality hold · Packaged goods");
        assert_eq!(presentation.status, "overdue");
        assert_eq!(presentation.due_at, Some(1_796_860_800_000));
        assert_eq!(
            presentation.next_action,
            "Take responsibility and record the overdue follow-up plan"
        );
        // Cannot ack (no inspect/release or can_ack=0) → waiting team row.
        let waiting_authority = QualityAlertAuthority {
            can_inspect: false,
            ..authority
        };
        let waiting = quality_alert_items(
            &[QualityAlertWorkRow {
                alert: alert_row(AlertPhase::DueSoon, 1, 2),
                settle_existing: None,
            }],
            &waiting_authority,
        );
        assert_eq!(waiting[0].queue, WorkQueue::Waiting);
        assert_eq!(waiting[0].relationships, ["team"]);
        // No recipients → the administrator blocker.
        let unstaffed = quality_alert_items(
            &[QualityAlertWorkRow {
                alert: alert_row(AlertPhase::DueSoon, 1, 0),
                settle_existing: None,
            }],
            &authority,
        );
        assert_eq!(
            unstaffed[0]
                .presentation
                .as_ref()
                .unwrap()
                .blocker
                .as_deref(),
            Some(
                "No eligible Quality recipient; Company administrator must assign quality authority"
            )
        );
        // Acknowledged alerts are completed with the recovery next-action.
        let mut done = alert_row(AlertPhase::DueSoon, 1, 2);
        done.acknowledged_by = Some("inspector".into());
        done.acknowledged_at = Some(2_000);
        let completed = quality_alert_items(
            &[QualityAlertWorkRow {
                alert: done,
                settle_existing: None,
            }],
            &authority,
        );
        assert_eq!(completed[0].queue, WorkQueue::Completed);
        assert_eq!(completed[0].updated_at, 2_000);
        assert_eq!(
            completed[0].presentation.as_ref().unwrap().status,
            "acknowledged"
        );
        // Purchase redaction removes the action and assigned relationship.
        let redacted = quality_alert_items(
            &[QualityAlertWorkRow {
                alert: alert_row(AlertPhase::Overdue, 1, 2),
                settle_existing: Some(false),
            }],
            &authority,
        );
        assert_eq!(redacted[0].can_act, Some(false));
        assert_eq!(redacted[0].queue, WorkQueue::Waiting);
        assert!(redacted[0].relationships.is_empty());
        // Department scope / unreadable authority read empty (owner gate).
        let dept = QualityAlertAuthority {
            department_scope: true,
            ..authority
        };
        assert!(
            quality_alert_items(
                &[QualityAlertWorkRow {
                    alert: alert_row(AlertPhase::Overdue, 1, 2),
                    settle_existing: None
                }],
                &dept,
            )
            .is_empty()
        );
        assert!(quality_alert_items(&[], &authority).is_empty());
        // Merge contract: an actionable alert folds into its hold and
        // disappears; without the hold it is retained on its own.
        let hold_authority = QualityWorkAuthority {
            can_read: true,
            department_scope: false,
            can_inspect: true,
            can_release: true,
            same_person: &|_| false,
        };
        let mut merged_input =
            quality_hold_items(&[quality_hold(HoldStatus::Held)], &hold_authority);
        merged_input.extend(quality_alert_items(
            &[QualityAlertWorkRow {
                alert: alert_row(AlertPhase::Overdue, 1, 2),
                settle_existing: None,
            }],
            &authority,
        ));
        let merged = crate::domain::work_card_availability::merge_work_items(&merged_input);
        assert_eq!(merged.len(), 1, "alert folds into its hold: {merged:?}");
        assert_eq!(merged[0].kind, "quality_hold");
        assert!(merged[0].relationships.contains(&"assigned".to_owned()));
    }

    fn legal_record(owner_id: &str, purchase_can_act: Option<bool>) -> LegalWorkRow {
        LegalWorkRow {
            id: "record-1".into(),
            title: "Contract".into(),
            kind: "contract".into(),
            state: "draft".into(),
            owner_id: owner_id.into(),
            updated_at: 11,
            purchase_can_act,
        }
    }

    #[test]
    fn legal_work_follows_read_edit_approve_and_purchase_rules() {
        let authority = LegalWorkAuthority {
            can_read: true,
            can_edit: true,
            can_approve: true,
        };
        let work = LegalWorkRows {
            records: vec![legal_record("owner", None)],
            tasks: vec![LegalAssignedTaskWorkRow {
                id: "task-1".into(),
                item_id: "record-1".into(),
                title: "File evidence".into(),
                record_title: "Contract".into(),
                state: "open".into(),
                updated_at: 12,
                purchase_can_act: None,
            }],
            approvals: vec![LegalApprovalWorkRow {
                id: "record-2".into(),
                title: "Signature pack".into(),
                updated_at: 13,
                purchase_can_act: None,
            }],
        };
        let items = legal_items(&work, "owner", &authority);
        assert_eq!(items.len(), 3);
        // Records branch: own record is a todo the owner can act on.
        assert_eq!(items[0].id, "legal:record-1");
        assert_eq!(items[0].kind, "legal");
        assert_eq!(items[0].queue, WorkQueue::Todo);
        assert_eq!(items[0].can_act, Some(true));
        assert_eq!(items[0].relationships, ["assigned"]);
        assert_eq!(items[0].href, "/legal?record=record-1");
        // Assigned tasks branch: always todo, actionable with legal.edit.
        assert_eq!(items[1].id, "legal-task:task-1");
        assert_eq!(items[1].queue, WorkQueue::Todo);
        assert_eq!(items[1].can_act, Some(true));
        assert_eq!(items[1].relationships, ["assigned"]);
        assert_eq!(items[1].source_id.as_deref(), Some("task-1"));
        assert_eq!(items[1].href, "/legal?record=record-1");
        assert_eq!(items[1].updated_at, 12);
        // Approvals branch: always todo, actionable with legal.approve.
        assert_eq!(items[2].id, "legal-approval:record-2");
        assert_eq!(items[2].queue, WorkQueue::Todo);
        assert_eq!(items[2].can_act, Some(true));
        assert_eq!(items[2].relationships, ["assigned"]);
        assert_eq!(items[2].href, "/legal?record=record-2");
        // Another actor's record waits as requested work.
        let other = legal_items(
            &LegalWorkRows {
                records: vec![legal_record("owner", None)],
                tasks: vec![],
                approvals: vec![],
            },
            "someone",
            &authority,
        );
        assert_eq!(other[0].queue, WorkQueue::Waiting);
        assert_eq!(other[0].can_act, Some(false));
        assert_eq!(other[0].relationships, ["requested"]);
        // Without legal.edit tasks stay todo but are not actionable;
        // without legal.approve approvals behave the same.
        let no_edit = LegalWorkAuthority {
            can_edit: false,
            ..authority
        };
        let items = legal_items(&work, "owner", &no_edit);
        assert_eq!(items[1].queue, WorkQueue::Todo);
        assert_eq!(items[1].can_act, Some(false));
        let no_approve = LegalWorkAuthority {
            can_approve: false,
            ..authority
        };
        let items = legal_items(&work, "owner", &no_approve);
        assert_eq!(items[2].queue, WorkQueue::Todo);
        assert_eq!(items[2].can_act, Some(false));
        // A denied enforced purchase fact redacts queue and assignment.
        let denied = LegalWorkRows {
            records: vec![legal_record("owner", Some(false))],
            tasks: vec![LegalAssignedTaskWorkRow {
                id: "task-1".into(),
                item_id: "record-1".into(),
                title: "File evidence".into(),
                record_title: "Contract".into(),
                state: "open".into(),
                updated_at: 12,
                purchase_can_act: Some(false),
            }],
            approvals: vec![],
        };
        let items = legal_items(&denied, "owner", &authority);
        assert_eq!(items[0].queue, WorkQueue::Waiting);
        assert_eq!(items[0].can_act, Some(false));
        assert!(items[0].relationships.is_empty());
        assert_eq!(items[1].queue, WorkQueue::Waiting);
        assert!(items[1].relationships.is_empty());
        // Without legal.read the whole source is empty, as is an empty read.
        let unreadable = LegalWorkAuthority {
            can_read: false,
            ..authority
        };
        assert!(legal_items(&work, "owner", &unreadable).is_empty());
        assert!(
            legal_items(
                &LegalWorkRows {
                    records: vec![],
                    tasks: vec![],
                    approvals: vec![],
                },
                "owner",
                &authority,
            )
            .is_empty()
        );
    }

    fn support_alert(
        acknowledged_by: Option<&str>,
        acknowledged_at: Option<i64>,
        can_ack: i64,
        recipients: i64,
    ) -> SupportAlertWorkRow {
        SupportAlertWorkRow {
            id: "alert-1".into(),
            title: "Order response".into(),
            breached_at: 500,
            detected_at: 1_000,
            acknowledged_by: acknowledged_by.map(str::to_owned),
            acknowledged_at,
            can_ack,
            recipients,
        }
    }

    #[test]
    fn support_alerts_follow_manage_ack_and_settle_rules() {
        let authority = SupportAlertAuthority {
            can_read: true,
            can_manage: true,
        };
        let work = SupportAlertWorkRows {
            rows: vec![support_alert(None, None, 1, 2)],
            settle_existing: None,
        };
        let items = support_alert_items(&work, &authority);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kind, "support_sla_alert");
        assert_eq!(items[0].id, "support_sla_alert:alert-1");
        assert_eq!(items[0].queue, WorkQueue::Todo);
        assert_eq!(items[0].can_act, Some(true));
        assert_eq!(items[0].action_kind.as_deref(), Some("work"));
        assert_eq!(items[0].relationships, ["approval"]);
        assert_eq!(items[0].href, "/support/sla");
        assert_eq!(items[0].updated_at, 1_000);
        let presentation = items[0].presentation.as_ref().unwrap();
        assert_eq!(presentation.title, "Target breached · Order response");
        assert_eq!(presentation.status, "open");
        assert_eq!(presentation.due_at, Some(500));
        assert_eq!(presentation.blocker, None);
        assert_eq!(
            presentation.next_action,
            "Take responsibility and record the follow-up plan"
        );
        // Acknowledged alerts are completed history.
        let done = support_alert_items(
            &SupportAlertWorkRows {
                rows: vec![support_alert(Some("manager"), Some(2_000), 1, 2)],
                settle_existing: None,
            },
            &authority,
        );
        assert_eq!(done[0].queue, WorkQueue::Completed);
        assert_eq!(done[0].can_act, Some(false));
        assert_eq!(done[0].relationships, ["team"]);
        assert_eq!(done[0].updated_at, 2_000);
        assert_eq!(
            done[0].presentation.as_ref().unwrap().status,
            "acknowledged"
        );
        // can_ack=0 or no support.manage leaves an open waiting alert.
        let cannot_ack = support_alert_items(
            &SupportAlertWorkRows {
                rows: vec![support_alert(None, None, 0, 2)],
                settle_existing: None,
            },
            &authority,
        );
        assert_eq!(cannot_ack[0].queue, WorkQueue::Waiting);
        assert_eq!(cannot_ack[0].can_act, Some(false));
        let reader = SupportAlertAuthority {
            can_manage: false,
            ..authority
        };
        let waiting = support_alert_items(&work, &reader);
        assert_eq!(waiting[0].queue, WorkQueue::Waiting);
        assert_eq!(waiting[0].relationships, ["team"]);
        // No eligible recipient surfaces the administrator blocker.
        let unstaffed = support_alert_items(
            &SupportAlertWorkRows {
                rows: vec![support_alert(None, None, 1, 0)],
                settle_existing: None,
            },
            &authority,
        );
        assert_eq!(
            unstaffed[0]
                .presentation
                .as_ref()
                .unwrap()
                .blocker
                .as_deref(),
            Some("No eligible Support manager: administrator coverage is required")
        );
        // Without settle-existing purchase authority the alert stays
        // visible as waiting team work.
        let redacted = support_alert_items(
            &SupportAlertWorkRows {
                rows: vec![support_alert(None, None, 1, 2)],
                settle_existing: Some(false),
            },
            &authority,
        );
        assert_eq!(redacted[0].queue, WorkQueue::Waiting);
        assert_eq!(redacted[0].can_act, Some(false));
        assert_eq!(redacted[0].relationships, ["team"]);
        // Without support.read the source reads empty.
        let unreadable = SupportAlertAuthority {
            can_read: false,
            ..authority
        };
        assert!(support_alert_items(&work, &unreadable).is_empty());
        assert!(
            support_alert_items(
                &SupportAlertWorkRows {
                    rows: vec![],
                    settle_existing: None,
                },
                &authority,
            )
            .is_empty()
        );
    }

    #[test]
    fn support_policy_items_translate_owner_work_items() {
        let items = support_policy_items(&[SlaPolicyWorkItem {
            id: "policy-1".into(),
            kind: "support_policy".into(),
            title: "Resolution-time policy · Standard".into(),
            detail: "Review the proposed working calendar and target before use.".into(),
            href: "/support/sla".into(),
            status: "draft".into(),
            updated_at: 42,
            queue: "todo".into(),
            can_act: true,
            responsible_queue: "Independent Company Support manager".into(),
            next_action: "Review or retire the proposed policy".into(),
            blocker: None,
            relationships: vec!["approval".into()],
        }]);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "support_policy:policy-1");
        assert_eq!(items[0].kind, "support_policy");
        assert_eq!(items[0].queue, WorkQueue::Todo);
        assert_eq!(items[0].can_act, Some(true));
        assert_eq!(items[0].relationships, ["approval"]);
        assert_eq!(items[0].source_id.as_deref(), Some("policy-1"));
        assert_eq!(items[0].href, "/support/sla");
        assert_eq!(items[0].updated_at, 42);
        let presentation = items[0].presentation.as_ref().unwrap();
        assert_eq!(presentation.title, "Resolution-time policy · Standard");
        assert_eq!(presentation.status, "draft");
        assert_eq!(
            presentation.responsible_queue,
            "Independent Company Support manager"
        );
        assert_eq!(presentation.blocker, None);
        // Completed owner items keep their queue and lose the action.
        let completed = support_policy_items(&[SlaPolicyWorkItem {
            id: "policy-1".into(),
            kind: "support_policy".into(),
            title: "Resolution-time policy · Standard".into(),
            detail: "Review the proposed working calendar and target before use.".into(),
            href: "/support/sla".into(),
            status: "approved".into(),
            updated_at: 43,
            queue: "completed".into(),
            can_act: false,
            responsible_queue: "Independent Company Support manager".into(),
            next_action: "Read the retained policy snapshot".into(),
            blocker: None,
            relationships: vec!["team".into()],
        }]);
        assert_eq!(completed[0].queue, WorkQueue::Completed);
        assert_eq!(completed[0].can_act, Some(false));
        assert!(support_policy_items(&[]).is_empty());
    }
}
