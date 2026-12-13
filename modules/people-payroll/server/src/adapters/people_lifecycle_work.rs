//! Owner-local people-lifecycle work-rows port for Work Projection F4.
//!
//! Rust port of the retained TypeScript `peopleLifecycleWork` read
//! (`adapters/people-lifecycle.ts` over
//! `application/people-lifecycle.ts` `peopleLifecycleWork` +
//! `peopleLifecycleData`):
//!
//! * gate: actors with none of `people.manage` / `iam.read` /
//!   `organization.manage` return an empty queue without reading —
//!   exactly the retained first line; beta-skip and the production
//!   `identity_access` module gate stay Work Projection
//!   job-construction concerns and are not re-decided here;
//! * sources, in retained item order, all executed unchanged on the
//!   caller's connection through this crate's registered plans:
//!   preparation tasks ([`RD_LIFECYCLE_PREPARATION_TASKS`] in HR view,
//!   [`RD_LIFECYCLE_PREPARATION_TASKS_DIRECTORY`] otherwise — the
//!   retained `hrView` variant selection), lifecycle cases
//!   ([`RD_IAM_LIFECYCLE_CASES_HR`] / [`RD_IAM_LIFECYCLE_CASES_RESTRICTED`]
//!   by the same view), IAM reviews through the injected
//!   [`PeopleLifecycleReviewPort`] (the retained read is the
//!   identity-access `pc_lifecycle_work_reviews` control plan, which
//!   this crate does not register; the binding executes it — see
//!   [`read_people_lifecycle_work_items`]), and directory operations
//!   ([`RD_LIFECYCLE_DIRECTORY_OPERATIONS`]). Task visibility follows
//!   the retained `peopleLifecycleData` filter (position tasks via
//!   the visible-positions set read from
//!   [`RD_ORG_POSITION_PACKAGES_BY_POSITION`], application tasks via
//!   unscoped `iam.directory.manage`, case tasks via the scoped case
//!   list), and each source keeps its retained presentation verbatim
//!   in [`people_lifecycle_work_items`];
//! * the enforced purchase stage (`filterPeopleLifecycleWork` in the
//!   retained adapter) is kept as the pure
//!   [`filter_people_lifecycle_items`] rewrite: `None` (disabled/
//!   shadow access) leaves items untouched; otherwise rows the
//!   people-work source read does not return drop, history-less rows
//!   drop, granted rows keep, and every other row is rewritten to
//!   not-actable. The binding resolves that source read on the same
//!   connection (see [`read_people_lifecycle_work_items`]).
//!
//! No SQL text is retyped here: every statement is resolved from the
//! owner registry by kind and only its `?` markers are renumbered.
//!
//! Census verdict (2026-12-10 slice): lifecycle cases are **not**
//! approval-backed and deliberately have no `*ApprovalFull` port.
//! The retained TS application never calls `approvalView` for
//! lifecycle (no `getLifecycleCase` approval read; reviews are the
//! `iam.manage` access-review state machine over case
//! `pending_review` status), `approval_instances.record_type`
//! cannot hold `people_lifecycle` (constraint admits only
//! expense/leave/leave_cancellation/task/overtime/legal), and no
//! approval trait is consumed here — case queueing derives from
//! plan rows + `canReview` exactly as retained above. Do not bind
//! `approval_view_for`/`Pg*ApprovalFull` to lifecycle cases;
//! composition's enforced source filter
//! (`filter_people_lifecycle_items`) remains the only post-filter.
use crate::adapters::native_read_sql::{
    RD_IAM_LIFECYCLE_CASES_HR, RD_IAM_LIFECYCLE_CASES_RESTRICTED,
    RD_LIFECYCLE_DIRECTORY_OPERATIONS, RD_LIFECYCLE_PREPARATION_TASKS,
    RD_LIFECYCLE_PREPARATION_TASKS_DIRECTORY, RD_ORG_POSITION_PACKAGES_BY_POSITION, read_statement,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, UserId};
use sqlx::{PgConnection, Row};
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::pin::Pin;

type Error = PgTransactionError<BusinessError>;

/// A caller-connection review-future (identity-access binds).
pub type PeopleLifecycleReviewFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, Error>> + Send + 'a>>;

/// Contract version of this work-rows port.
pub const CONTRACT_VERSION: &str = "people-payroll.people-lifecycle-work.v1";

/// The WorkItem `type` the retained mapper stamps on every row.
pub const PEOPLE_LIFECYCLE_WORK_TYPE: &str = "people_lifecycle";

/// The actor facts the retained owner reads bind, projected by the
/// binding from its authorized work context.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PeopleLifecycleWorkActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub permissions: Vec<String>,
}

impl PeopleLifecycleWorkActor {
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    /// Retained gate: any of `people.manage`, `iam.read`,
    /// `organization.manage`.
    pub fn can_read_work(&self) -> bool {
        ["people.manage", "iam.read", "organization.manage"]
            .iter()
            .any(|permission| self.has_permission(permission))
    }

    /// Retained `data.canPrepare`: `iam.directory.manage` from an
    /// unscoped (no branch, no department) context.
    pub fn can_prepare(&self) -> bool {
        self.has_permission("iam.directory.manage")
            && self.branch_id.is_none()
            && self.department_id.is_none()
    }

    /// Retained `data.canReview`: `iam.manage`.
    pub fn can_review(&self) -> bool {
        self.has_permission("iam.manage")
    }

    fn unscoped(&self) -> bool {
        self.branch_id.is_none() && self.department_id.is_none()
    }
}

fn invalid_actor() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_LIFECYCLE_WORK_ACTOR_INVALID",
        "Use one bounded people lifecycle work context.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_LIFECYCLE_WORK_UNAVAILABLE",
        "The people lifecycle work rows are unavailable.",
    )
}

fn bounded_text(value: &str) -> bool {
    !value.is_empty() && value.len() <= 512 && !value.chars().any(char::is_control)
}

const MAX_SAFE: i64 = 9_007_199_254_740_991;

/// One preparation-task row, as projected by the lifecycle
/// preparation-tasks plans. Only the columns the retained work
/// mapping and visibility filter read are retained.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PeopleLifecycleTaskRow {
    pub id: String,
    pub position_id: Option<String>,
    pub case_id: Option<String>,
    pub application_id: Option<String>,
    pub clearance_type: Option<String>,
    pub title: String,
    pub status: String,
    pub assignee_id: Option<String>,
    pub updated_at: i64,
}

impl PeopleLifecycleTaskRow {
    pub fn validate_source(&self) -> Result<(), BusinessError> {
        let valid = bounded_text(&self.id)
            && bounded_text(&self.title)
            && matches!(
                self.status.as_str(),
                "pending" | "completed" | "cancelled" | "not_required"
            )
            && (0..=MAX_SAFE).contains(&self.updated_at)
            && self.assignee_id.as_deref().is_none_or(bounded_text);
        if valid { Ok(()) } else { Err(unavailable()) }
    }
}

/// One lifecycle case row, as projected by the IAM lifecycle-cases
/// plans. `definition_reason` is `Some` only in HR view (the
/// restricted projection carries no definition, exactly as retained).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PeopleLifecycleCaseRow {
    pub id: String,
    pub kind: String,
    pub status: String,
    pub effective_at: i64,
    pub updated_at: i64,
    pub created_by: Option<String>,
    pub last_error: Option<String>,
    pub definition_reason: Option<String>,
}

impl PeopleLifecycleCaseRow {
    pub fn validate_source(&self) -> Result<(), BusinessError> {
        let valid = bounded_text(&self.id)
            && bounded_text(&self.kind)
            && bounded_text(&self.status)
            && (0..=MAX_SAFE).contains(&self.effective_at)
            && (0..=MAX_SAFE).contains(&self.updated_at);
        if valid { Ok(()) } else { Err(unavailable()) }
    }
}

/// One pending IAM lifecycle review row, as projected by the
/// identity-access `pc_lifecycle_work_reviews` control plan.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PeopleLifecycleReviewRow {
    pub id: String,
    pub reason: String,
    pub created_at: i64,
}

impl PeopleLifecycleReviewRow {
    pub fn validate_source(&self) -> Result<(), BusinessError> {
        if bounded_text(&self.id)
            && bounded_text(&self.reason)
            && (0..=MAX_SAFE).contains(&self.created_at)
        {
            Ok(())
        } else {
            Err(unavailable())
        }
    }
}

/// One directory-operation row, as projected by the lifecycle
/// directory-operations plan (definition reason/action flattened).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PeopleLifecycleOperationRow {
    pub id: String,
    pub status: String,
    pub reason: String,
    pub action_kind: String,
    pub last_error: Option<String>,
    pub updated_at: i64,
    pub created_by: String,
}

impl PeopleLifecycleOperationRow {
    pub fn validate_source(&self) -> Result<(), BusinessError> {
        let valid = bounded_text(&self.id)
            && bounded_text(&self.status)
            && bounded_text(&self.reason)
            && bounded_text(&self.action_kind)
            && bounded_text(&self.created_by)
            && (0..=MAX_SAFE).contains(&self.updated_at);
        if valid { Ok(()) } else { Err(unavailable()) }
    }
}

/// Review-source port for the pending IAM lifecycle reviews segment.
/// Composition binds the identity-access control-plan execution
/// (`pc_lifecycle_work_reviews`, bind `[company]`) on the caller's
/// connection; [`NoPeopleLifecycleReviewPort`] fails loud so an
/// unbound composition degrades the source instead of
/// mis-presenting rows.
pub trait PeopleLifecycleReviewPort: Send {
    fn reviews<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        company_id: &'a str,
    ) -> PeopleLifecycleReviewFuture<'a, Vec<PeopleLifecycleReviewRow>>;
}

/// Fail-loud review port for unbound compositions.
pub struct NoPeopleLifecycleReviewPort;

impl PeopleLifecycleReviewPort for NoPeopleLifecycleReviewPort {
    fn reviews<'a>(
        &'a mut self,
        _unit: Option<&'a mut PgConnection>,
        _company_id: &'a str,
    ) -> PeopleLifecycleReviewFuture<'a, Vec<PeopleLifecycleReviewRow>> {
        Box::pin(async move { Err(Error::from(unavailable())) })
    }
}

/// One unified people-lifecycle work item, carrying every fact the
/// retained mappings emitted across the four sources. Fields a
/// source never sets stay unset (`can_act` for cases/reviews/
/// operations, `category`/`setup_reason` outside tasks, `due_at`
/// outside cases, `blocker` outside cases/operations,
/// `next_action`/`action_kind` until the enforced filter rewrite).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PeopleLifecycleWorkItem {
    pub id: String,
    pub kind: &'static str,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: &'static str,
    pub can_act: Option<bool>,
    pub action_kind: Option<&'static str>,
    pub category: Option<&'static str>,
    pub setup_reason: Option<String>,
    pub responsible_queue: String,
    pub next_action: Option<String>,
    pub due_at: Option<i64>,
    pub blocker: Option<String>,
    pub relationships: Vec<&'static str>,
}

fn visible_scope(
    actor: &PeopleLifecycleWorkActor,
    branch: Option<&str>,
    department: Option<&str>,
) -> bool {
    actor
        .branch_id
        .as_deref()
        .is_none_or(|value| branch == Some(value))
        && actor
            .department_id
            .as_deref()
            .is_none_or(|value| department == Some(value))
}

/// Retained `data.tasks` visibility filter: position tasks need a
/// visible position, application tasks need the unscoped directory
/// permission, case tasks need their case in the scoped case list.
fn task_visible(
    task: &PeopleLifecycleTaskRow,
    actor: &PeopleLifecycleWorkActor,
    visible_position_ids: &BTreeSet<String>,
    visible_case_ids: &BTreeSet<String>,
) -> bool {
    if let Some(position_id) = task.position_id.as_deref() {
        visible_position_ids.contains(position_id)
    } else if task.application_id.is_some() {
        actor.unscoped() && actor.has_permission("iam.directory.manage")
    } else {
        task.case_id
            .as_deref()
            .is_some_and(|case_id| visible_case_ids.contains(case_id))
    }
}

/// Compose the four retained sources into work items in retained
/// order (tasks, cases, reviews, operations), applying the retained
/// gate and task visibility filter. `visible_position_ids` is the
/// scoped position set the adapter reads (see module docs).
pub fn people_lifecycle_work_items(
    tasks: &[PeopleLifecycleTaskRow],
    cases: &[PeopleLifecycleCaseRow],
    reviews: &[PeopleLifecycleReviewRow],
    operations: &[PeopleLifecycleOperationRow],
    actor: &PeopleLifecycleWorkActor,
    visible_position_ids: &BTreeSet<String>,
) -> Vec<PeopleLifecycleWorkItem> {
    if !actor.can_read_work() {
        return Vec::new();
    }
    let visible_case_ids: BTreeSet<String> = cases.iter().map(|row| row.id.clone()).collect();
    let mut items = Vec::new();
    for task in tasks
        .iter()
        .filter(|task| task.status == "pending" && task.clearance_type.is_none())
        .filter(|task| task_visible(task, actor, visible_position_ids, &visible_case_ids))
    {
        let assigned = task.assignee_id.is_some();
        let can_act =
            actor.can_prepare() && task.assignee_id.as_deref() == Some(actor.user_id.as_str());
        items.push(PeopleLifecycleWorkItem {
            id: task.id.clone(),
            kind: PEOPLE_LIFECYCLE_WORK_TYPE,
            title: task.title.clone(),
            detail: if assigned {
                "IT preparation".to_owned()
            } else {
                "Unassigned IT queue".to_owned()
            },
            href: match task.position_id.as_deref() {
                Some(position_id) => {
                    format!("/people/organization?position={position_id}")
                }
                None => format!(
                    "/people?case={}",
                    task.case_id.as_deref().unwrap_or_default()
                ),
            },
            status: task.status.clone(),
            updated_at: task.updated_at,
            queue: if actor.can_prepare()
                && (task.assignee_id.is_none()
                    || task.assignee_id.as_deref() == Some(actor.user_id.as_str()))
            {
                "todo"
            } else {
                "waiting"
            },
            can_act: Some(can_act),
            action_kind: None,
            category: Some(if assigned { "operational" } else { "setup" }),
            setup_reason: if assigned {
                None
            } else {
                Some("Assign an IT owner".to_owned())
            },
            responsible_queue: task
                .assignee_id
                .clone()
                .unwrap_or_else(|| "Unassigned IT".to_owned()),
            next_action: None,
            due_at: None,
            blocker: None,
            relationships: vec![
                if task.assignee_id.as_deref() == Some(actor.user_id.as_str()) {
                    "assigned"
                } else {
                    "team"
                },
            ],
        });
    }
    for case in cases
        .iter()
        .filter(|case| !matches!(case.status.as_str(), "completed" | "cancelled"))
    {
        let pending_review = case.status == "pending_review";
        items.push(PeopleLifecycleWorkItem {
            id: case.id.clone(),
            kind: PEOPLE_LIFECYCLE_WORK_TYPE,
            title: match case.definition_reason.as_deref() {
                Some(reason) => format!("{} · {}", case.kind, reason),
                None => format!("{} · IT preparation", case.kind),
            },
            detail: if case.status == "waiting_it" {
                "Waiting for position preparation or verified identity".to_owned()
            } else {
                case.status.replace('_', " ")
            },
            href: format!("/people?case={}", case.id),
            status: case.status.clone(),
            updated_at: case.updated_at,
            queue: if pending_review && actor.can_review() {
                "todo"
            } else {
                "waiting"
            },
            can_act: None,
            action_kind: None,
            category: None,
            setup_reason: None,
            responsible_queue: if pending_review {
                "Access reviewers".to_owned()
            } else {
                "HR / IT".to_owned()
            },
            next_action: None,
            due_at: Some(case.effective_at),
            blocker: case.last_error.clone(),
            relationships: vec![
                if case.created_by.as_deref() == Some(actor.user_id.as_str()) {
                    "requested"
                } else {
                    "team"
                },
            ],
        });
    }
    for review in reviews {
        items.push(PeopleLifecycleWorkItem {
            id: review.id.clone(),
            kind: PEOPLE_LIFECYCLE_WORK_TYPE,
            title: review.reason.clone(),
            detail: "Independent access review".to_owned(),
            href: "/people/settings?section=reviews".to_owned(),
            status: "pending_review".to_owned(),
            updated_at: review.created_at,
            queue: "todo",
            can_act: None,
            action_kind: None,
            category: None,
            setup_reason: None,
            responsible_queue: "Access reviewers".to_owned(),
            next_action: None,
            due_at: None,
            blocker: None,
            relationships: vec!["approval"],
        });
    }
    for operation in operations {
        items.push(PeopleLifecycleWorkItem {
            id: operation.id.clone(),
            kind: PEOPLE_LIFECYCLE_WORK_TYPE,
            title: operation.reason.clone(),
            detail: format!(
                "Directory · {} · {}",
                operation.action_kind, operation.status
            ),
            href: "/people/access?view=devices".to_owned(),
            status: operation.status.clone(),
            updated_at: operation.updated_at,
            queue: if operation.status == "blocked" && actor.can_prepare() {
                "todo"
            } else {
                "waiting"
            },
            can_act: None,
            action_kind: None,
            category: None,
            setup_reason: None,
            responsible_queue: if operation.status == "pending_review" {
                "Access reviewers".to_owned()
            } else {
                "IT directory".to_owned()
            },
            next_action: None,
            due_at: None,
            blocker: operation.last_error.clone(),
            relationships: vec![if operation.created_by == actor.user_id {
                "requested"
            } else {
                "team"
            }],
        });
    }
    items
}

/// One row of the enforced people-work source read
/// (`peopleWorkSourceAccess`): whether the source carries history
/// for the item and whether the current assignment may act on it.
/// Rows the source read does not return are dropped upstream.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PeopleLifecycleSourceFact {
    pub history: bool,
    pub can_act: bool,
}

/// Retained `filterPeopleLifecycleWork` rewrite stage. `None` means
/// enforcement is disabled or shadow (the retained access read
/// returns `null`) and leaves items untouched. Otherwise: items
/// whose id is absent from `visible` or whose fact lacks history
/// drop; granted items keep untouched; every other item is rewritten
/// to not-actable (`canAct=false`, `actionKind="work"`, queue
/// completed-stays-else-waiting, next action
/// `"Review retained People work"`, `assigned`/`approval`
/// relationships removed).
pub fn filter_people_lifecycle_items(
    items: Vec<PeopleLifecycleWorkItem>,
    visible: Option<&BTreeMap<String, PeopleLifecycleSourceFact>>,
) -> Vec<PeopleLifecycleWorkItem> {
    let Some(visible) = visible else {
        return items;
    };
    items
        .into_iter()
        .filter_map(|mut item| {
            let fact = visible.get(&item.id)?;
            if !fact.history {
                return None;
            }
            if fact.can_act {
                return Some(item);
            }
            item.can_act = Some(false);
            item.action_kind = Some("work");
            if item.queue != "completed" {
                item.queue = "waiting";
            }
            item.next_action = Some("Review retained People work".to_owned());
            item.relationships
                .retain(|value| !matches!(*value, "assigned" | "approval"));
            Some(item)
        })
        .collect()
}

fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0_usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

fn plan_sql(kind: &str, binds: usize) -> Result<String, Error> {
    let statement = read_statement(kind).ok_or_else(|| Error::from(unavailable()))?;
    if statement.bind_count != binds {
        return Err(unavailable().into());
    }
    Ok(numbered(statement.sql))
}

async fn fetch_rows(
    connection: &mut PgConnection,
    kind: &str,
    binds: Vec<Option<String>>,
) -> Result<Vec<sqlx::postgres::PgRow>, Error> {
    let sql = plan_sql(kind, binds.len())?;
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
    for value in &binds {
        query = query.bind(value.as_deref());
    }
    Ok(query.fetch_all(&mut *connection).await?)
}

fn map_task(row: sqlx::postgres::PgRow) -> Result<PeopleLifecycleTaskRow, Error> {
    let mapped = PeopleLifecycleTaskRow {
        id: row.try_get("id")?,
        position_id: row.try_get("position_id")?,
        case_id: row.try_get("case_id")?,
        application_id: row.try_get("application_id")?,
        clearance_type: row.try_get("clearance_type")?,
        title: row.try_get("title")?,
        status: row.try_get("status")?,
        assignee_id: row.try_get("assignee_id")?,
        updated_at: row.try_get("updated_at")?,
    };
    mapped.validate_source()?;
    Ok(mapped)
}

fn definition_reason(definition: &serde_json::Value) -> String {
    definition
        .get("reason")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn map_case(row: sqlx::postgres::PgRow, hr_view: bool) -> Result<PeopleLifecycleCaseRow, Error> {
    let definition_reason = if hr_view {
        let definition: serde_json::Value = row.try_get("definition")?;
        Some(definition_reason(&definition))
    } else {
        None
    };
    let mapped = PeopleLifecycleCaseRow {
        id: row.try_get("id")?,
        kind: row.try_get("kind")?,
        status: row.try_get("status")?,
        effective_at: row.try_get("effective_at")?,
        updated_at: row.try_get("updated_at")?,
        created_by: if hr_view {
            row.try_get("created_by")?
        } else {
            None
        },
        last_error: row.try_get("last_error")?,
        definition_reason,
    };
    mapped.validate_source()?;
    Ok(mapped)
}

fn map_operation(row: sqlx::postgres::PgRow) -> Result<PeopleLifecycleOperationRow, Error> {
    let definition: serde_json::Value = row.try_get("definition")?;
    let reason = definition
        .get("reason")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| Error::from(unavailable()))?
        .to_owned();
    let action_kind = definition
        .get("action")
        .and_then(|action| action.get("kind"))
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| Error::from(unavailable()))?
        .to_owned();
    let mapped = PeopleLifecycleOperationRow {
        id: row.try_get("id")?,
        status: row.try_get("status")?,
        reason,
        action_kind,
        last_error: row.try_get("last_error")?,
        updated_at: row.try_get("updated_at")?,
        created_by: row.try_get("created_by")?,
    };
    mapped.validate_source()?;
    Ok(mapped)
}

/// Read the visible people-lifecycle work items for the actor on the
/// caller's connection: the four source reads (tasks in the view
/// matching `people.manage`, cases likewise, reviews and operations
/// only from unscoped contexts with their retained permissions),
/// then the retained visibility filter and presentation mapping.
///
/// Binding contract for Work Projection: project the authorized work
/// context onto [`PeopleLifecycleWorkActor`], bind
/// [`PeopleLifecycleReviewPort`] to the identity-access
/// `pc_lifecycle_work_reviews` control-plan execution on this same
/// connection ([`NoPeopleLifecycleReviewPort`] fails loud), call
/// this on the Holding transaction, then apply the enforced
/// purchase stage ([`filter_people_lifecycle_items`]) with the
/// people-work source read resolved on the same connection
/// (`peopleWorkSourceAccess` equivalent: enforced mode only, the
/// lifecycle/clearance/preparation/review/operation fragments with
/// their history + assignment-scope predicates; disabled/shadow
/// passes `None`). Beta-skip and the production `identity_access`
/// module gate are decided by the caller before invoking this port.
pub async fn read_people_lifecycle_work_items<R: PeopleLifecycleReviewPort>(
    connection: &mut PgConnection,
    actor: &PeopleLifecycleWorkActor,
    reviews: &mut R,
) -> Result<Vec<PeopleLifecycleWorkItem>, Error> {
    if !actor.can_read_work() {
        return Ok(Vec::new());
    }
    CompanyId::new(actor.company_id.clone()).map_err(Error::from)?;
    UserId::new(actor.user_id.clone()).map_err(Error::from)?;
    if actor.user_id.is_empty() {
        return Err(invalid_actor().into());
    }
    let hr_view = actor.has_permission("people.manage");
    let branch = actor.branch_id.clone();
    let department = actor.department_id.clone();
    let scoped: Vec<Option<String>> = vec![
        Some(actor.company_id.clone()),
        branch.clone(),
        branch.clone(),
        department.clone(),
        department.clone(),
    ];

    let case_kind = if hr_view {
        RD_IAM_LIFECYCLE_CASES_HR
    } else {
        RD_IAM_LIFECYCLE_CASES_RESTRICTED
    };
    let mut cases = Vec::new();
    for row in fetch_rows(connection, case_kind, scoped.clone()).await? {
        cases.push(map_case(row, hr_view)?);
    }
    for case in &cases {
        case.validate_source()?;
    }

    // Visible positions for the retained task filter, read from the
    // registered organization-positions plan (id/scope columns only).
    let mut visible_position_ids = BTreeSet::new();
    for row in fetch_rows(
        connection,
        RD_ORG_POSITION_PACKAGES_BY_POSITION,
        vec![Some(actor.company_id.clone())],
    )
    .await?
    {
        let id: String = row.try_get("id")?;
        let pos_branch: Option<String> = row.try_get("branch_id")?;
        let pos_department: Option<String> = row.try_get("department_id")?;
        if visible_scope(actor, pos_branch.as_deref(), pos_department.as_deref()) {
            visible_position_ids.insert(id);
        }
    }

    let task_kind = if hr_view {
        RD_LIFECYCLE_PREPARATION_TASKS
    } else {
        RD_LIFECYCLE_PREPARATION_TASKS_DIRECTORY
    };
    let mut tasks = Vec::new();
    for row in fetch_rows(connection, task_kind, vec![Some(actor.company_id.clone())]).await? {
        tasks.push(map_task(row)?);
    }

    let mut review_rows = Vec::new();
    if actor.has_permission("iam.review") && actor.unscoped() {
        review_rows = match reviews
            .reviews(Some(&mut *connection), &actor.company_id)
            .await
        {
            Ok(rows) => rows,
            Err(PgTransactionError::Business(error)) => return Err(error.into()),
            Err(PgTransactionError::Persistence(_)) => return Err(unavailable().into()),
        };
        for review in &review_rows {
            review.validate_source()?;
        }
    }

    let mut operations = Vec::new();
    if actor.has_permission("iam.read") && actor.unscoped() {
        for row in fetch_rows(
            connection,
            RD_LIFECYCLE_DIRECTORY_OPERATIONS,
            vec![Some(actor.company_id.clone())],
        )
        .await?
        {
            operations.push(map_operation(row)?);
        }
    }

    Ok(people_lifecycle_work_items(
        &tasks,
        &cases,
        &review_rows,
        &operations,
        actor,
        &visible_position_ids,
    ))
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(permissions: &[&str]) -> PeopleLifecycleWorkActor {
        PeopleLifecycleWorkActor {
            user_id: "owner".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
        }
    }

    fn task(id: &str, assignee: Option<&str>) -> PeopleLifecycleTaskRow {
        PeopleLifecycleTaskRow {
            id: id.into(),
            position_id: None,
            case_id: Some("case-1".into()),
            application_id: None,
            clearance_type: None,
            title: "Prepare access".into(),
            status: "pending".into(),
            assignee_id: assignee.map(str::to_owned),
            updated_at: 100,
        }
    }

    fn case(status: &str) -> PeopleLifecycleCaseRow {
        PeopleLifecycleCaseRow {
            id: "case-1".into(),
            kind: "onboarding".into(),
            status: status.into(),
            effective_at: 500,
            updated_at: 100,
            created_by: Some("owner".into()),
            last_error: None,
            definition_reason: Some("Start work".into()),
        }
    }

    fn review() -> PeopleLifecycleReviewRow {
        PeopleLifecycleReviewRow {
            id: "review-1".into(),
            reason: "Grant access".into(),
            created_at: 90,
        }
    }

    fn operation(status: &str, created_by: &str) -> PeopleLifecycleOperationRow {
        PeopleLifecycleOperationRow {
            id: "op-1".into(),
            status: status.into(),
            reason: "Sync account".into(),
            action_kind: "account.create".into(),
            last_error: Some("provider down".into()),
            updated_at: 80,
            created_by: created_by.into(),
        }
    }

    #[test]
    fn gate_requires_one_of_the_retained_permissions() {
        let empty = BTreeSet::new();
        let rows = vec![task("task-1", Some("owner"))];
        let cases = vec![case("scheduled")];
        assert!(
            people_lifecycle_work_items(&rows, &cases, &[], &[], &actor(&[]), &empty).is_empty()
        );
        assert!(
            !people_lifecycle_work_items(&rows, &cases, &[], &[], &actor(&["iam.read"]), &empty)
                .is_empty()
        );
        assert!(
            !people_lifecycle_work_items(
                &rows,
                &cases,
                &[],
                &[],
                &actor(&["organization.manage"]),
                &empty
            )
            .is_empty()
        );
    }

    #[test]
    fn task_items_match_the_retained_mapping_and_visibility() {
        let it_actor = actor(&["iam.read", "iam.directory.manage"]);
        let cases = vec![case("scheduled")];
        let visible_positions = BTreeSet::new();

        let own = task("task-own", Some("owner"));
        let shown = people_lifecycle_work_items(
            &[own.clone()],
            &cases,
            &[],
            &[],
            &it_actor,
            &visible_positions,
        );
        // Task item first, then the scoped case item.
        assert_eq!(shown.len(), 2);
        let shown = &shown[0];
        assert_eq!(shown.kind, "people_lifecycle");
        assert_eq!(shown.title, "Prepare access");
        assert_eq!(shown.detail, "IT preparation");
        assert_eq!(shown.href, "/people?case=case-1");
        assert_eq!(shown.queue, "todo");
        assert_eq!(shown.can_act, Some(true));
        assert_eq!(shown.category, Some("operational"));
        assert_eq!(shown.setup_reason, None);
        assert_eq!(shown.responsible_queue, "owner");
        assert_eq!(shown.due_at, None);
        assert_eq!(shown.relationships, ["assigned"]);

        let unassigned = task("task-free", None);
        let shown = people_lifecycle_work_items(
            &[unassigned],
            &cases,
            &[],
            &[],
            &it_actor,
            &visible_positions,
        );
        assert_eq!(shown[0].category, Some("setup"));
        assert_eq!(shown[0].setup_reason.as_deref(), Some("Assign an IT owner"));
        assert_eq!(shown[0].detail, "Unassigned IT queue");
        assert_eq!(shown[0].queue, "todo");
        assert_eq!(shown[0].responsible_queue, "Unassigned IT");

        // Position tasks need a visible position; application tasks
        // need the unscoped directory permission; unseen cases hide
        // their tasks.
        let mut positioned = own.clone();
        positioned.position_id = Some("pos-1".into());
        positioned.case_id = None;
        assert!(
            people_lifecycle_work_items(
                &[positioned.clone()],
                &cases,
                &[],
                &[],
                &it_actor,
                &visible_positions
            )
            .iter()
            .all(|item| item.id != "task-own")
        );
        let mut visible_positions = BTreeSet::new();
        visible_positions.insert("pos-1".to_owned());
        let shown = people_lifecycle_work_items(
            &[positioned],
            &cases,
            &[],
            &[],
            &it_actor,
            &visible_positions,
        );
        assert_eq!(shown[0].href, "/people/organization?position=pos-1");

        let mut applied = own.clone();
        applied.application_id = Some("app-1".into());
        applied.case_id = None;
        assert!(
            people_lifecycle_work_items(
                &[applied.clone()],
                &cases,
                &[],
                &[],
                &it_actor,
                &visible_positions
            )
            .iter()
            .any(|item| item.id == "task-own")
        );
        let scoped_it = PeopleLifecycleWorkActor {
            branch_id: Some("branch".into()),
            ..it_actor.clone()
        };
        assert!(
            people_lifecycle_work_items(
                &[applied],
                &cases,
                &[],
                &[],
                &scoped_it,
                &visible_positions
            )
            .iter()
            .all(|item| item.id != "task-own")
        );

        let mut clearance = own.clone();
        clearance.clearance_type = Some("hr".into());
        assert!(
            people_lifecycle_work_items(
                &[clearance],
                &cases,
                &[],
                &[],
                &it_actor,
                &visible_positions
            )
            .iter()
            .all(|item| item.id != "task-own")
        );
    }

    #[test]
    fn case_review_and_operation_items_match_the_retained_mapping() {
        let reviewer = actor(&["iam.read", "iam.manage", "iam.directory.manage"]);
        let items = people_lifecycle_work_items(
            &[],
            &[
                case("pending_review"),
                case("completed"),
                case("waiting_it"),
            ],
            &[review()],
            &[
                operation("blocked", "owner"),
                operation("pending_review", "other"),
            ],
            &reviewer,
            &BTreeSet::new(),
        );
        // Completed cases drop out (retained filter).
        let case_items: Vec<_> = items.iter().filter(|item| item.id == "case-1").collect();
        assert_eq!(case_items.len(), 2);
        let pending = case_items[0];
        assert_eq!(pending.title, "onboarding · Start work");
        assert_eq!(pending.queue, "todo");
        assert_eq!(pending.responsible_queue, "Access reviewers");
        assert_eq!(pending.due_at, Some(500));
        assert_eq!(pending.can_act, None);
        assert_eq!(pending.relationships, ["requested"]);
        let waiting_it = case_items[1];
        assert_eq!(
            waiting_it.detail,
            "Waiting for position preparation or verified identity"
        );
        assert_eq!(waiting_it.responsible_queue, "HR / IT");

        let review_item = items.iter().find(|item| item.id == "review-1").unwrap();
        assert_eq!(review_item.title, "Grant access");
        assert_eq!(review_item.detail, "Independent access review");
        assert_eq!(review_item.href, "/people/settings?section=reviews");
        assert_eq!(review_item.status, "pending_review");
        assert_eq!(review_item.queue, "todo");
        assert_eq!(review_item.relationships, ["approval"]);

        let blocked = items.iter().find(|item| item.id == "op-1").unwrap();
        assert_eq!(blocked.detail, "Directory · account.create · blocked");
        assert_eq!(blocked.blocker.as_deref(), Some("provider down"));
        assert_eq!(blocked.href, "/people/access?view=devices");
        // canPrepare (unscoped directory manager) makes blocked todo.
        assert_eq!(blocked.queue, "todo");
        assert_eq!(blocked.relationships, ["requested"]);
    }

    #[test]
    fn enforced_filter_stage_matches_filter_people_lifecycle_work() {
        let holder = actor(&["people.manage"]);
        let items = people_lifecycle_work_items(
            &[task("task-1", Some("owner"))],
            &[case("scheduled")],
            &[],
            &[],
            &holder,
            &BTreeSet::new(),
        );
        assert_eq!(filter_people_lifecycle_items(items.clone(), None), items);

        let visible: BTreeMap<String, PeopleLifecycleSourceFact> = BTreeMap::from([
            (
                "task-1".to_owned(),
                PeopleLifecycleSourceFact {
                    history: true,
                    can_act: false,
                },
            ),
            (
                "case-1".to_owned(),
                PeopleLifecycleSourceFact {
                    history: true,
                    can_act: true,
                },
            ),
        ]);
        let kept = filter_people_lifecycle_items(items, Some(&visible));
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0].can_act, Some(false));
        assert_eq!(kept[0].action_kind, Some("work"));
        assert_eq!(kept[0].queue, "waiting");
        assert_eq!(
            kept[0].next_action.as_deref(),
            Some("Review retained People work")
        );
        assert!(kept[0].relationships.is_empty());
        // Granted case item keeps untouched (canAct stays absent).
        assert_eq!(kept[1].can_act, None);
        assert_eq!(kept[1].action_kind, None);

        let historyless: BTreeMap<String, PeopleLifecycleSourceFact> = [(
            "task-1".to_owned(),
            PeopleLifecycleSourceFact {
                history: false,
                can_act: true,
            },
        )]
        .into_iter()
        .collect();
        assert!(filter_people_lifecycle_items(kept, Some(&historyless)).is_empty());
    }

    #[test]
    fn source_validation_rejects_malformed_rows() {
        assert!(task("task-1", Some("owner")).validate_source().is_ok());
        assert!(
            PeopleLifecycleTaskRow {
                status: "archived".into(),
                ..task("task-1", Some("owner"))
            }
            .validate_source()
            .is_err()
        );
        assert!(
            PeopleLifecycleOperationRow {
                reason: String::new(),
                ..operation("blocked", "owner")
            }
            .validate_source()
            .is_err()
        );
    }

    #[test]
    fn source_plans_are_reused_verbatim_with_their_bind_counts() {
        for (kind, binds) in [
            (RD_LIFECYCLE_PREPARATION_TASKS, 1),
            (RD_LIFECYCLE_PREPARATION_TASKS_DIRECTORY, 1),
            (RD_IAM_LIFECYCLE_CASES_HR, 5),
            (RD_IAM_LIFECYCLE_CASES_RESTRICTED, 5),
            (RD_LIFECYCLE_DIRECTORY_OPERATIONS, 1),
            (RD_ORG_POSITION_PACKAGES_BY_POSITION, 1),
        ] {
            let statement = read_statement(kind).expect("registered lifecycle plan");
            assert_eq!(statement.kind, kind);
            assert_eq!(statement.bind_count, binds, "{kind}");
            assert_eq!(statement.sql.matches('?').count(), binds, "{kind}");
        }
        assert!(numbered("SELECT ?::text IS NULL OR x=?") == "SELECT $1::text IS NULL OR x=$2");
    }

    // -- DB-gated leased-Postgres coverage -------------------------------

    use super::fixture;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Connection;
    use std::sync::Mutex;

    struct FakeReviews {
        rows: Vec<PeopleLifecycleReviewRow>,
        calls: Mutex<usize>,
    }

    impl PeopleLifecycleReviewPort for FakeReviews {
        fn reviews<'a>(
            &'a mut self,
            _unit: Option<&'a mut PgConnection>,
            _company_id: &'a str,
        ) -> PeopleLifecycleReviewFuture<'a, Vec<PeopleLifecycleReviewRow>> {
            *self.calls.lock().unwrap() += 1;
            let rows = self.rows.clone();
            Box::pin(async move { Ok(rows) })
        }
    }

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
             ('company','company','main-company','Company',NULL,'company',NULL,'active',1),\
             ('branch','branch','one','Branch One','company','company','branch','active',1),\
             ('dept','department','two','Dept Two','branch','company','branch','active',1),\
             ('branch-other','branch','three','Branch Other','company','company','branch-other','active',1);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('person-1','person-user','company','Niran Retiree','TH','active',1,'fixture',0,0),\
             ('person-2','person-user-2','company','Second Retiree','TH','active',1,'fixture',0,0);\
             INSERT INTO staff_levels(id,company_id,code,name,rank,active,version,created_at,updated_at,level_number) VALUES \
             ('level-1','company','L1','Level 1',1,1,1,0,0,1);\
             INSERT INTO organization_positions(id,company_id,branch_id,department_id,title,level_id,active,version,created_by,created_at,updated_at) VALUES \
             ('pos-1','company','branch','dept','Analyst','level-1',1,1,'fixture',0,0),\
             ('pos-other','company','branch-other',NULL,'Other role','level-1',1,1,'fixture',0,0);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,version,created_by,created_at,updated_at) VALUES \
             ('eng-1','person-1','company','branch','dept','employee','salaried','active','2000-01-01',NULL,'Worker','THB',1,'fixture',0,0),\
             ('eng-2','person-2','company','branch','dept','employee','salaried','active','2000-01-01',NULL,'Worker','THB',1,'fixture',0,0),\
             ('eng-other','person-1','company','branch-other',NULL,'employee','salaried','active','2000-01-01',NULL,'Worker','THB',1,'fixture',0,0);\
             INSERT INTO people_lifecycle_cases(id,company_id,person_id,engagement_id,kind,status,version,effective_at,definition,created_by,updated_at) VALUES \
             ('case-open','company','person-1','eng-1','onboarding','scheduled',1,500,'{\"reason\":\"Start work\"}','owner',100),\
             ('case-review','company','person-2','eng-2','onboarding','pending_review',1,600,'{\"reason\":\"Review access\"}','owner',100),\
             ('case-done','company','person-1','eng-1','onboarding','completed',1,700,'{\"reason\":\"Finished\"}','owner',100),\
             ('case-other','company','person-1','eng-other','onboarding','draft',1,800,'{\"reason\":\"Other branch\"}','owner',100);\
             INSERT INTO people_preparation_tasks(id,company_id,case_id,position_id,kind,title,status,assignee_id,version,updated_at,privileged,clearance_type) VALUES \
             ('task-case','company','case-open',NULL,'lifecycle','Prepare access','pending','owner',1,300,false,NULL),\
             ('task-clearance','company','case-open',NULL,'lifecycle','Collect equipment','pending','owner',1,250,false,'hr'),\
             ('task-done','company','case-open',NULL,'lifecycle','Wrapped task','completed','owner',1,50,false,NULL);\
             INSERT INTO iam_connections(id,company_id,name,provider,config,status,created_by,created_at) VALUES \
             ('conn-1','company','Main directory','active_directory','{}','active','fixture',0);\
             INSERT INTO people_directory_operations(id,company_id,connection_id,connection_version,state_version,status,definition,evidence,created_by,assignment_id,created_at,updated_at,last_error) VALUES \
             ('op-blocked','company','conn-1',1,1,'blocked','{\"reason\":\"Sync account\",\"action\":{\"kind\":\"account.create\"}}','{}','owner','assignment-1',10,80,'provider down'),\
             ('op-review','company','conn-1',1,1,'pending_review','{\"reason\":\"Review directory\",\"action\":{\"kind\":\"account.disable\"}}','{}','other','assignment-1',10,70,NULL)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    fn db_actor(
        branch: Option<&str>,
        department: Option<&str>,
        permissions: &[&str],
    ) -> PeopleLifecycleWorkActor {
        PeopleLifecycleWorkActor {
            user_id: "owner".into(),
            company_id: "company".into(),
            branch_id: branch.map(str::to_owned),
            department_id: department.map(str::to_owned),
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
        }
    }

    #[tokio::test]
    async fn people_lifecycle_work_items_scope_and_sources_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let mut reviews = FakeReviews {
                rows: vec![PeopleLifecycleReviewRow {
                    id: "review-1".into(),
                    reason: "Grant access".into(),
                    created_at: 90,
                }],
                calls: Mutex::new(0),
            };

            // Holding-scope manager with every gate permission: tasks
            // (HR view), cases (HR view), reviews, operations.
            let manager = db_actor(
                None,
                None,
                &[
                    "people.manage",
                    "iam.read",
                    "iam.review",
                    "iam.directory.manage",
                    "iam.manage",
                ],
            );
            let items = read_people_lifecycle_work_items(&mut transaction, &manager, &mut reviews)
                .await
                .unwrap();
            let by_id = |id: &str| items.iter().find(|item| item.id == id).unwrap().clone();
            let task = by_id("task-case");
            assert_eq!(task.title, "Prepare access");
            assert_eq!(task.queue, "todo");
            assert_eq!(task.can_act, Some(true));
            assert_eq!(task.relationships, ["assigned"]);
            // Position tasks are auto-created by trigger on position
            // insert with id position-prep-<position>.
            let positioned = by_id("position-prep-pos-1");
            assert_eq!(positioned.href, "/people/organization?position=pos-1");
            assert_eq!(positioned.title, "Prepare access · Analyst");
            assert_eq!(positioned.category, Some("setup"));
            assert_eq!(positioned.queue, "todo");
            assert!(items.iter().all(|item| item.id != "task-clearance"));
            assert!(items.iter().all(|item| item.id != "task-done"));
            let review_case = by_id("case-review");
            assert_eq!(review_case.title, "onboarding · Review access");
            assert_eq!(review_case.queue, "todo");
            assert_eq!(review_case.responsible_queue, "Access reviewers");
            assert_eq!(review_case.due_at, Some(600));
            assert!(items.iter().all(|item| item.id != "case-done"));
            let review_item = by_id("review-1");
            assert_eq!(review_item.queue, "todo");
            assert_eq!(review_item.relationships, ["approval"]);
            let blocked = by_id("op-blocked");
            assert_eq!(blocked.detail, "Directory · account.create · blocked");
            assert_eq!(blocked.blocker.as_deref(), Some("provider down"));
            assert_eq!(blocked.queue, "todo");
            assert_eq!(*reviews.calls.lock().unwrap(), 1);

            // Branch-scoped actor: scoped cases/tasks only, and the
            // reviews/operations sources are never read.
            let branched = db_actor(
                Some("branch"),
                None,
                &["people.manage", "iam.read", "iam.review"],
            );
            let items = read_people_lifecycle_work_items(&mut transaction, &branched, &mut reviews)
                .await
                .unwrap();
            assert!(items.iter().all(|item| item.id != "case-other"));
            assert!(
                items
                    .iter()
                    .all(|item| item.id != "position-prep-pos-other")
            );
            assert!(items.iter().all(|item| item.id != "review-1"));
            assert!(items.iter().all(|item| item.id != "op-blocked"));
            assert_eq!(*reviews.calls.lock().unwrap(), 1);

            // No retained gate permission: empty without reading.
            let nobody = db_actor(None, None, &["commerce.read"]);
            assert!(
                read_people_lifecycle_work_items(&mut transaction, &nobody, &mut reviews)
                    .await
                    .unwrap()
                    .is_empty()
            );
            assert_eq!(*reviews.calls.lock().unwrap(), 1);

            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
