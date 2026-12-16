//! Owner-local overtime work-rows port for Work Projection F4.
//!
//! Rust port of the retained TypeScript `overtimeWork` read
//! (`adapters/overtime.ts` over `application/overtime.ts`
//! `listOvertime`/`getOvertime`/`overtimeWork`):
//!
//! * visibility is the registered owner plans, executed unchanged: the
//!   [`RD_OVERTIME_LIST`] company/user/assignment binds select the visible
//!   ids (`created_by` or an approval participant/scope match, newest
//!   first, plan LIMIT 100), then [`RD_OVERTIME_ROW`] re-reads each row
//!   under the same predicate exactly as the retained `getOvertime` per
//!   list row. A stranger therefore reads no rows: visibility is
//!   deny-to-empty at the owner SQL, never caller-side filtering;
//! * approval facts (can-decide / current approver name / blocked reason)
//!   come through the injected [`OvertimeApprovalPort`], mirroring the
//!   retained `approvalView('overtime', …)` port. [`PgOvertimeApproval`]
//!   is the owner-local PG impl proving only the named-step facts; the
//!   full Workflow view (active assignment scope, department/HR policy
//!   steps, person-identity eligibility, workflow-permission and
//!   step-block rules) stays a composition-supplied port duty (see
//!   [`read_overtime_work_rows`] binding contract);
//! * purchase: a resolved workforce purchase fact whose `history` axis is
//!   false returns no rows — the retained `withWorkforcePurchasedRead`
//!   throws a 403 there and the Work snapshot skips 403/404 owner
//!   refusals, so the native owner read arrives empty, never an error.
//!   `None` is the enforcement-disabled fact and admits, with every
//!   presentation purchase axis unset (`purchase?.<axis> !== false`);
//! * [`overtime_work_item`] / [`OvertimeWorkRow::permitted_actions`] are
//!   the byte-exact presentation mapper of the retained `overtimeWork`:
//!   title/detail/href, queue/canAct from the permitted actions, the
//!   `overtimeLabels` next-action wording, responsible queue and
//!   relationships, plus the retained purchase redaction (draft/rejected
//!   consult `newWork`, every other state `settleExisting`; a denied axis
//!   forces `canAct: false` and drops the queue to `waiting` unless it
//!   already was `completed`).
//!
//! Beta-skip (`if (!actor.beta)`) and the production `people_payroll`
//! module gate are Work Projection job-construction concerns; they are
//! not re-decided here.
use crate::adapters::native_read_sql::{RD_OVERTIME_LIST, RD_OVERTIME_ROW, read_statement};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, FailureKind, UserId,
};
use sqlx::{PgConnection, Row};
use std::future::Future;
use std::pin::Pin;

type Error = PgTransactionError<BusinessError>;

/// A caller-connection approval-view future (Workflow binds).
pub type OvertimeApprovalFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, Error>> + Send + 'a>>;

/// Contract version of this work-rows port.
pub const CONTRACT_VERSION: &str = "people-payroll.overtime-work.v1";

/// The WorkItem `type` the retained mapper stamps on every row.
pub const OVERTIME_WORK_TYPE: &str = "overtime";

/// The retained overtime-list plan executed for the visible ids (binds:
/// Company, actor user, actor user, assignment).
pub const OVERTIME_LIST_KIND: &str = RD_OVERTIME_LIST;

/// The retained single-row plan re-read per visible id (binds: id,
/// Company, actor user, actor user, assignment).
pub const OVERTIME_ROW_KIND: &str = RD_OVERTIME_ROW;

/// The actor facts both retained owner reads bind, projected by the
/// binding from its authorized work context. `role`/`permissions`
/// mirror the expense/leave work actors: the full approval view
/// binds the assignment role (active-scope read) and evaluates
/// `workflow.<role>` against the projected effective permissions.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OvertimeWorkActor {
    pub user_id: String,
    pub company_id: String,
    pub assignment_id: String,
    pub role: String,
    pub permissions: Vec<String>,
}

impl OvertimeWorkActor {
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }
}

/// The resolved workforce purchase axes the retained adapter reads
/// (`workforcePurchaseControls` over `people.workforce`). The binding
/// resolves this fact on the same connection (enforcement mode +
/// current-assignment revalidation + purchased accesses), exactly as
/// the retained read wrapper does; `None` means enforcement is disabled.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OvertimeWorkPurchase {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
}

/// The narrow approval facts the retained `overtimeWork` presentation
/// consumes from `approvalView('overtime', id, actor)`: whether the
/// actor may decide, the current step's approver display name (only
/// while the instance is pending, mirroring `currentApprover`), and the
/// view's blocked reason.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OvertimeApprovalFact {
    pub can_decide: bool,
    pub current_approver_name: Option<String>,
    pub blocked_reason: Option<String>,
}

impl OvertimeApprovalFact {
    pub const NONE: Self = Self {
        can_decide: false,
        current_approver_name: None,
        blocked_reason: None,
    };
}

/// Approval-view port for one overtime record on the caller's
/// connection. Composition binds the full Workflow view for exact
/// retained parity; [`PgOvertimeApproval`] is the narrow owner-local
/// fallback and [`NoOvertimeApprovalPort`] fails loud so an unbound
/// composition degrades the source instead of mis-presenting rows.
pub trait OvertimeApprovalPort: Send {
    fn view<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        company_id: &'a str,
        record_id: &'a str,
        actor: &'a OvertimeWorkActor,
    ) -> OvertimeApprovalFuture<'a, OvertimeApprovalFact>;
}

fn unavailable(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, code, message)
}

/// Fail-loud default: no approval view is bound.
pub struct NoOvertimeApprovalPort;

impl OvertimeApprovalPort for NoOvertimeApprovalPort {
    fn view<'a>(
        &'a mut self,
        _unit: Option<&'a mut PgConnection>,
        _company_id: &'a str,
        _record_id: &'a str,
        _actor: &'a OvertimeWorkActor,
    ) -> OvertimeApprovalFuture<'a, OvertimeApprovalFact> {
        Box::pin(async {
            Err(Error::from(unavailable(
                "PEOPLE_OVERTIME_APPROVAL_PORT_UNAVAILABLE",
                "The overtime approval view is unavailable.",
            )))
        })
    }
}

/// One narrow PG approval read: the latest `overtime` instance, its
/// current step and the step approver's People legal name, plus the
/// same-person facts the retained self-approval rules consume
/// (`iam_same_person` resolves merged-person aliases).
const APPROVAL_SQL: &str = "SELECT i.state instance_state,i.phase,i.blocked_reason,s.state step_state,p.legal_name approver_name,COALESCE(iam_same_person(s.approver_user_id,$3,i.company_id),false) is_approver,COALESCE(iam_same_person(i.requester_user_id,$3,i.company_id),false) is_requester,COALESCE(iam_same_person(i.assignee_user_id,$3,i.company_id),false) is_assignee,EXISTS(SELECT 1 FROM erpx_json_each(COALESCE(s.approver_pool_json,'[]')) pool_member WHERE COALESCE(iam_same_person(pool_member.value,$3,i.company_id),false)) in_pool FROM approval_instances i LEFT JOIN approval_steps s ON s.instance_id=i.id AND s.ordinal=i.current_step LEFT JOIN hr_people p ON p.user_id=s.approver_user_id AND p.company_id=i.company_id AND p.merged_into_id IS NULL WHERE i.record_type='overtime' AND i.record_id=$1 AND i.company_id=$2 ORDER BY i.insertion_order DESC LIMIT 1";

/// Owner-local PG impl of the narrow facts on the caller's connection.
///
/// `can_decide` proves only the named-step facts (pending instance and
/// step, no blocked reason, actor is the approver or in its pool, not
/// the assignee, not the requester outside the completion phase) — the
/// same narrowing the leave-evidence PG port documents. The full
/// retained view additionally requires the actor's active assignment
/// scope, person-identity eligibility (pool candidates are already
/// alias-resolved here via `iam_same_person`), department/HR policy
/// steps, the `workflow.*` permission for the step's required role or
/// authority, and the step-block rules (self-approval through the
/// assignee/requester principals, HR authority repair); those stay
/// with a composition-supplied [`OvertimeApprovalPort`]. A missing
/// connection is the unavailable-port error, never a silent `false`.
pub struct PgOvertimeApproval;

impl OvertimeApprovalPort for PgOvertimeApproval {
    fn view<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        company_id: &'a str,
        record_id: &'a str,
        actor: &'a OvertimeWorkActor,
    ) -> OvertimeApprovalFuture<'a, OvertimeApprovalFact> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(Error::from(unavailable(
                    "PEOPLE_OVERTIME_APPROVAL_PORT_UNAVAILABLE",
                    "The overtime approval view is unavailable.",
                )));
            };
            let Some(row) = sqlx::query(APPROVAL_SQL)
                .bind(record_id)
                .bind(company_id)
                .bind(&actor.user_id)
                .fetch_optional(connection)
                .await?
            else {
                return Ok(OvertimeApprovalFact::NONE);
            };
            let instance_state: String = row.try_get("instance_state")?;
            let blocked_reason: Option<String> = row.try_get("blocked_reason")?;
            let pending = instance_state == "pending";
            let can_decide = pending
                && blocked_reason.is_none()
                && row.try_get::<Option<String>, _>("step_state")?.as_deref() == Some("pending")
                && (row.try_get::<bool, _>("is_approver")? || row.try_get::<bool, _>("in_pool")?)
                && !row.try_get::<bool, _>("is_assignee")?
                && (row.try_get::<String, _>("phase")? == "completion"
                    || !row.try_get::<bool, _>("is_requester")?);
            Ok(OvertimeApprovalFact {
                can_decide,
                // `currentApprover` exists only while the instance is
                // pending; its name is otherwise absent (`?? 'Requester'`).
                current_approver_name: if pending {
                    row.try_get("approver_name")?
                } else {
                    None
                },
                blocked_reason,
            })
        })
    }
}

/// One permitted overtime action (retained `permittedActions` strings).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OvertimeWorkAction {
    Save,
    Submit,
    Actuals,
    Withdraw,
    Authorize,
    Reject,
    Verify,
    Return,
    Approve,
}

impl OvertimeWorkAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Save => "save",
            Self::Submit => "submit",
            Self::Actuals => "actuals",
            Self::Withdraw => "withdraw",
            Self::Authorize => "authorize",
            Self::Reject => "reject",
            Self::Verify => "verify",
            Self::Return => "return",
            Self::Approve => "approve",
        }
    }
}

/// The retained queue vocabulary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OvertimeWorkQueue {
    Todo,
    Waiting,
    Completed,
}

impl OvertimeWorkQueue {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Todo => "todo",
            Self::Waiting => "waiting",
            Self::Completed => "completed",
        }
    }
}

/// One typed overtime work row: every field the retained mapper reads,
/// the approval facts flattened onto the row, plus the source-level
/// purchase axes (`None` admits, mirroring `purchase?.<axis> !== false`
/// through the retained redaction).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OvertimeWorkRow {
    pub id: String,
    pub state: String,
    pub start_local: String,
    pub minutes: i64,
    pub created_by: String,
    pub updated_at: i64,
    pub can_decide: bool,
    pub current_approver_name: Option<String>,
    pub blocked_reason: Option<String>,
    pub purchase_new_work: Option<bool>,
    pub purchase_settle_existing: Option<bool>,
}

impl OvertimeWorkRow {
    /// Retained `getOvertime` permitted actions for this actor, in the
    /// retained order: own save/submit or save/actuals, own withdraw,
    /// then the deciding actions for the pending stage.
    pub fn permitted_actions(&self, actor_user_id: &str) -> Vec<OvertimeWorkAction> {
        let own = self.created_by == actor_user_id;
        let mut actions = Vec::new();
        if own && matches!(self.state.as_str(), "draft" | "rejected") {
            actions.push(OvertimeWorkAction::Save);
            actions.push(OvertimeWorkAction::Submit);
        }
        if own && matches!(self.state.as_str(), "authorized" | "returned") {
            actions.push(OvertimeWorkAction::Save);
            actions.push(OvertimeWorkAction::Actuals);
        }
        if own && !matches!(self.state.as_str(), "approved" | "withdrawn") {
            actions.push(OvertimeWorkAction::Withdraw);
        }
        if self.can_decide {
            match self.state.as_str() {
                "pending_authorization" => {
                    actions.push(OvertimeWorkAction::Authorize);
                    actions.push(OvertimeWorkAction::Reject);
                }
                "pending_verification" => {
                    actions.push(OvertimeWorkAction::Verify);
                    actions.push(OvertimeWorkAction::Return);
                }
                "pending_hr" => {
                    actions.push(OvertimeWorkAction::Approve);
                    actions.push(OvertimeWorkAction::Return);
                }
                _ => {}
            }
        }
        actions
    }
}

/// The retained `overtimeLabels` next-action wording; an unknown state
/// (never written by the retained writers) is `None`, mirroring the
/// retained `undefined`.
pub fn overtime_label(state: &str) -> Option<&'static str> {
    Some(match state {
        "draft" => "Draft",
        "pending_authorization" => "Manager authorization",
        "authorized" => "Submit actual hours",
        "pending_verification" => "Manager verification",
        "pending_hr" => "HR approval",
        "returned" => "Correct actual hours",
        "rejected" => "Rejected",
        "withdrawn" => "Withdrawn",
        "approved" => "Approved · payroll handoff ready",
        _ => return None,
    })
}

/// The exact presentation row of the retained `overtimeWork` mapper,
/// after the purchase redaction the retained adapter applies on top.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OvertimeWorkItem {
    pub id: String,
    pub kind: &'static str,
    pub title: &'static str,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: OvertimeWorkQueue,
    pub can_act: bool,
    pub next_action: Option<&'static str>,
    pub responsible_queue: String,
    pub blocker: Option<String>,
    pub relationships: Vec<&'static str>,
    pub permitted_actions: Vec<OvertimeWorkAction>,
}

/// Byte-exact Rust port of the retained `overtimeWork` presentation:
/// queue/canAct derive from the permitted actions (any action other
/// than `withdraw`), then the purchase axis for the row's state family
/// (`draft`/`rejected` → new-work, everything else → settle-existing)
/// redacts a denied row to `canAct: false` and a `waiting` queue
/// unless the queue already was `completed`.
pub fn overtime_work_item(row: &OvertimeWorkRow, actor_user_id: &str) -> OvertimeWorkItem {
    let permitted_actions = row.permitted_actions(actor_user_id);
    let can_act_raw = permitted_actions
        .iter()
        .any(|action| *action != OvertimeWorkAction::Withdraw);
    let queue_raw = if can_act_raw {
        OvertimeWorkQueue::Todo
    } else if matches!(row.state.as_str(), "approved" | "withdrawn" | "rejected") {
        OvertimeWorkQueue::Completed
    } else {
        OvertimeWorkQueue::Waiting
    };
    let purchase_allows = if matches!(row.state.as_str(), "draft" | "rejected") {
        row.purchase_new_work
    } else {
        row.purchase_settle_existing
    }
    .unwrap_or(true);
    let (can_act, queue) = if purchase_allows {
        (can_act_raw, queue_raw)
    } else {
        (
            false,
            if queue_raw == OvertimeWorkQueue::Completed {
                OvertimeWorkQueue::Completed
            } else {
                OvertimeWorkQueue::Waiting
            },
        )
    };
    let mut relationships = Vec::new();
    if row.created_by == actor_user_id {
        relationships.push("requested");
    }
    if row.can_decide {
        relationships.push("approval");
    }
    OvertimeWorkItem {
        id: row.id.clone(),
        kind: OVERTIME_WORK_TYPE,
        title: "Overtime request",
        detail: format!(
            "{} · {:.2} hours",
            row.start_local
                .get(..10)
                .unwrap_or(row.start_local.as_str()),
            row.minutes as f64 / 60.0
        ),
        href: format!("/overtime/{}", row.id),
        status: row.state.clone(),
        updated_at: row.updated_at,
        queue,
        can_act,
        next_action: overtime_label(&row.state),
        responsible_queue: row
            .current_approver_name
            .clone()
            .unwrap_or_else(|| "Requester".to_owned()),
        blocker: row.blocked_reason.clone(),
        relationships,
        permitted_actions,
    }
}

/// Owner-side deny-to-empty gate: the retained read wrapper throws a
/// 403 where the resolved purchase fact carries no `history`, and the
/// Work snapshot skips such owner refusals, so the row list is empty.
fn denied(purchase: Option<&OvertimeWorkPurchase>) -> bool {
    purchase.is_some_and(|purchase| !purchase.history)
}

fn invalid_actor() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_OVERTIME_WORK_ACTOR_INVALID",
        "Use one bounded People overtime work context.",
    )
}

fn work_unavailable() -> BusinessError {
    unavailable(
        "PEOPLE_OVERTIME_WORK_UNAVAILABLE",
        "The People overtime work rows are unavailable.",
    )
}

/// Convert a registered plan's `?` markers to Postgres `$n` binds, in
/// placeholder order (the same conversion the expense-route port uses;
/// neither overtime plan carries a literal `?`).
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

fn map_row(
    row: sqlx::postgres::PgRow,
    fact: OvertimeApprovalFact,
    purchase: Option<&OvertimeWorkPurchase>,
) -> Result<OvertimeWorkRow, Error> {
    Ok(OvertimeWorkRow {
        id: row.try_get("id")?,
        state: row.try_get("state")?,
        start_local: row.try_get("start_local")?,
        minutes: i64::from(row.try_get::<i32, _>("minutes")?),
        created_by: row.try_get("created_by")?,
        updated_at: row.try_get("updated_at")?,
        can_decide: fact.can_decide,
        current_approver_name: fact.current_approver_name,
        blocked_reason: fact.blocked_reason,
        purchase_new_work: purchase.map(|purchase| purchase.new_work),
        purchase_settle_existing: purchase.map(|purchase| purchase.settle_existing),
    })
}

/// Read the typed overtime work rows for one actor on the caller's
/// connection (the caller owns the Holding transaction; no transaction
/// is opened, locked or committed here), in retained list order.
///
/// Binding contract for Work Projection: resolve `purchase` on this
/// same connection before calling — `None` only when package
/// enforcement is disabled, otherwise the `people.workforce` axes
/// (new-work/settle-existing/history) with the retained
/// current-assignment revalidation. Bind `approval` for exact
/// retained parity: a composition port over the full Workflow
/// `approvalView('overtime', …)` (active scope, policy steps,
/// person-identity eligibility, workflow permission, step blocks);
/// [`read_overtime_work_rows_pg`] is the narrow owner-local fallback.
/// A history-denied actor returns an empty vec, never an error; an
/// unbound approval port or a persistence failure returns
/// `Unavailable` so the snapshot degrades this source by its label.
/// Beta/module applicability is decided by the caller before invoking
/// this port. A listed id whose row read misses under the same
/// snapshot (unreachable in one transaction) is skipped, never
/// fabricated.
pub async fn read_overtime_work_rows<A: OvertimeApprovalPort>(
    connection: &mut PgConnection,
    actor: &OvertimeWorkActor,
    purchase: Option<&OvertimeWorkPurchase>,
    approval: &mut A,
) -> Result<Vec<OvertimeWorkRow>, Error> {
    if denied(purchase) {
        return Ok(Vec::new());
    }
    CompanyId::new(actor.company_id.clone()).map_err(Error::from)?;
    UserId::new(actor.user_id.clone()).map_err(Error::from)?;
    AssignmentId::new(actor.assignment_id.clone()).map_err(|_| Error::from(invalid_actor()))?;

    let list = read_statement(OVERTIME_LIST_KIND).expect("overtime list plan is registered");
    let row_plan = read_statement(OVERTIME_ROW_KIND).expect("overtime row plan is registered");
    if list.bind_count != 4 || row_plan.bind_count != 5 {
        return Err(Error::from(work_unavailable()));
    }
    let ids: Vec<String> =
        sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(numbered(list.sql).as_str()))
            .bind(&actor.company_id)
            .bind(&actor.user_id)
            .bind(&actor.user_id)
            .bind(&actor.assignment_id)
            .fetch_all(&mut *connection)
            .await?;

    let row_sql = numbered(row_plan.sql);
    let mut rows = Vec::with_capacity(ids.len());
    for id in &ids {
        let Some(raw) = sqlx::query(sqlx::AssertSqlSafe(row_sql.as_str()))
            .bind(id)
            .bind(&actor.company_id)
            .bind(&actor.user_id)
            .bind(&actor.user_id)
            .bind(&actor.assignment_id)
            .fetch_optional(&mut *connection)
            .await?
        else {
            continue;
        };
        let fact = approval
            .view(Some(&mut *connection), &actor.company_id, id, actor)
            .await?;
        rows.push(map_row(raw, fact, purchase)?);
    }
    Ok(rows)
}

/// Convenience form with the narrow owner-local PG approval impl —
/// the bare-connection binding for composition:
/// `read_overtime_work_rows_pg(connection, actor, purchase)`.
pub async fn read_overtime_work_rows_pg(
    connection: &mut PgConnection,
    actor: &OvertimeWorkActor,
    purchase: Option<&OvertimeWorkPurchase>,
) -> Result<Vec<OvertimeWorkRow>, Error> {
    read_overtime_work_rows(connection, actor, purchase, &mut PgOvertimeApproval).await
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(user: &str) -> OvertimeWorkActor {
        OvertimeWorkActor {
            user_id: user.into(),
            company_id: "company".into(),
            assignment_id: "assignment".into(),
            role: "work_role".into(),
            permissions: Vec::new(),
        }
    }

    fn row(state: &str, created_by: &str) -> OvertimeWorkRow {
        OvertimeWorkRow {
            id: "ot-1".into(),
            state: state.into(),
            start_local: "2026-01-05T18:00".into(),
            minutes: 90,
            created_by: created_by.into(),
            updated_at: 42,
            can_decide: false,
            current_approver_name: None,
            blocked_reason: None,
            purchase_new_work: None,
            purchase_settle_existing: None,
        }
    }

    fn actions(row: &OvertimeWorkRow, user: &str) -> Vec<&'static str> {
        row.permitted_actions(user)
            .iter()
            .map(|action| action.as_str())
            .collect()
    }

    #[test]
    fn presentation_is_exact_for_an_own_draft() {
        let item = overtime_work_item(&row("draft", "requester"), "requester");
        assert_eq!(item.id, "ot-1");
        assert_eq!(item.kind, "overtime");
        assert_eq!(item.title, "Overtime request");
        assert_eq!(item.detail, "2026-01-05 · 1.50 hours");
        assert_eq!(item.href, "/overtime/ot-1");
        assert_eq!(item.status, "draft");
        assert_eq!(item.updated_at, 42);
        assert_eq!(item.queue.as_str(), "todo");
        assert!(item.can_act);
        assert_eq!(item.next_action, Some("Draft"));
        assert_eq!(item.responsible_queue, "Requester");
        assert_eq!(item.blocker, None);
        assert_eq!(item.relationships, ["requested"]);
        assert_eq!(
            actions(&row("draft", "requester"), "requester"),
            ["save", "submit", "withdraw"]
        );
    }

    #[test]
    fn own_actions_follow_the_retained_state_matrix() {
        let cases: &[(&str, &[&str])] = &[
            ("draft", &["save", "submit", "withdraw"]),
            ("rejected", &["save", "submit", "withdraw"]),
            ("authorized", &["save", "actuals", "withdraw"]),
            ("returned", &["save", "actuals", "withdraw"]),
            ("pending_authorization", &["withdraw"]),
            ("pending_verification", &["withdraw"]),
            ("pending_hr", &["withdraw"]),
            ("approved", &[]),
            ("withdrawn", &[]),
        ];
        for (state, expected) in cases {
            assert_eq!(
                actions(&row(state, "requester"), "requester"),
                *expected,
                "{state}"
            );
            // A non-requester without a deciding approval may do nothing.
            assert_eq!(
                actions(&row(state, "requester"), "stranger"),
                Vec::<&str>::new(),
                "{state} stranger"
            );
        }
    }

    #[test]
    fn approver_actions_follow_the_pending_stage_matrix() {
        let pending = |state: &str| {
            let mut row = row(state, "requester");
            row.can_decide = true;
            row.current_approver_name = Some("Approver One".into());
            row
        };
        assert_eq!(
            actions(&pending("pending_authorization"), "approver"),
            ["authorize", "reject"]
        );
        assert_eq!(
            actions(&pending("pending_verification"), "approver"),
            ["verify", "return"]
        );
        assert_eq!(
            actions(&pending("pending_hr"), "approver"),
            ["approve", "return"]
        );
        // Deciding facts on a non-pending state grant no actions.
        assert_eq!(
            actions(&pending("authorized"), "approver"),
            Vec::<&str>::new()
        );

        // The retained pending presentation for the decider.
        let item = overtime_work_item(&pending("pending_authorization"), "approver");
        assert_eq!(item.queue.as_str(), "todo");
        assert!(item.can_act);
        assert_eq!(item.next_action, Some("Manager authorization"));
        assert_eq!(item.responsible_queue, "Approver One");
        assert_eq!(item.relationships, ["approval"]);

        // The requester of the same pending row only tracks it: their
        // actor-specific approval fact carries no deciding power.
        let mut own = pending("pending_authorization");
        own.can_decide = false;
        let item = overtime_work_item(&own, "requester");
        assert_eq!(item.queue.as_str(), "waiting");
        assert!(!item.can_act);
        assert_eq!(item.relationships, ["requested"]);
        assert_eq!(item.responsible_queue, "Approver One");
    }

    #[test]
    fn terminal_and_withdraw_only_rows_are_not_actionable() {
        for state in ["approved", "withdrawn"] {
            let item = overtime_work_item(&row(state, "requester"), "requester");
            assert_eq!(item.queue.as_str(), "completed", "{state}");
            assert!(!item.can_act, "{state}");
        }
        // Rejected is terminal for the queue only through the retained
        // completed list when nothing else is actionable; the owner
        // itself stays actionable (save/submit), so it reads todo.
        let item = overtime_work_item(&row("rejected", "requester"), "requester");
        assert_eq!(item.queue.as_str(), "todo");
        assert!(item.can_act);
        // A decided stranger on a rejected row sees completed.
        let item = overtime_work_item(&row("rejected", "requester"), "stranger");
        assert_eq!(item.queue.as_str(), "completed");
        assert!(!item.can_act);
    }

    #[test]
    fn labels_are_exact_and_unknown_states_are_absent() {
        let cases: &[(&str, Option<&str>)] = &[
            ("draft", Some("Draft")),
            ("pending_authorization", Some("Manager authorization")),
            ("authorized", Some("Submit actual hours")),
            ("pending_verification", Some("Manager verification")),
            ("pending_hr", Some("HR approval")),
            ("returned", Some("Correct actual hours")),
            ("rejected", Some("Rejected")),
            ("withdrawn", Some("Withdrawn")),
            ("approved", Some("Approved · payroll handoff ready")),
            ("unknown", None),
            ("", None),
        ];
        for (state, expected) in cases {
            assert_eq!(overtime_label(state), *expected, "{state}");
        }
    }

    #[test]
    fn detail_uses_the_retained_date_and_two_decimal_hours() {
        let mut one = row("draft", "requester");
        one.minutes = 1;
        assert_eq!(
            overtime_work_item(&one, "requester").detail,
            "2026-01-05 · 0.02 hours"
        );
        one.minutes = 45;
        assert_eq!(
            overtime_work_item(&one, "requester").detail,
            "2026-01-05 · 0.75 hours"
        );
        one.minutes = 7;
        assert_eq!(
            overtime_work_item(&one, "requester").detail,
            "2026-01-05 · 0.12 hours"
        );
        // A short persisted start_local is kept whole, never panics.
        one.start_local = "2026".into();
        one.minutes = 60;
        assert_eq!(
            overtime_work_item(&one, "requester").detail,
            "2026 · 1.00 hours"
        );
    }

    #[test]
    fn purchase_redaction_consults_new_work_only_for_draft_and_rejected() {
        // Draft: new-work denied drops todo to waiting; settle denied is inert.
        let mut draft = row("draft", "requester");
        draft.purchase_new_work = Some(false);
        let item = overtime_work_item(&draft, "requester");
        assert!(!item.can_act);
        assert_eq!(item.queue.as_str(), "waiting");

        let mut draft = row("draft", "requester");
        draft.purchase_settle_existing = Some(false);
        let item = overtime_work_item(&draft, "requester");
        assert!(item.can_act);
        assert_eq!(item.queue.as_str(), "todo");

        // Pending verification for the decider: settle-existing is the axis.
        let mut pending = row("pending_verification", "requester");
        pending.can_decide = true;
        pending.purchase_new_work = Some(false);
        assert!(overtime_work_item(&pending, "approver").can_act);
        pending.purchase_settle_existing = Some(false);
        let item = overtime_work_item(&pending, "approver");
        assert!(!item.can_act);
        assert_eq!(item.queue.as_str(), "waiting");

        // A completed queue survives either denial.
        let mut approved = row("approved", "requester");
        approved.purchase_settle_existing = Some(false);
        let item = overtime_work_item(&approved, "requester");
        assert!(!item.can_act);
        assert_eq!(item.queue.as_str(), "completed");

        // Rejected consults new-work: denied drops its todo to waiting,
        // it does not become completed.
        let mut rejected = row("rejected", "requester");
        rejected.purchase_new_work = Some(false);
        let item = overtime_work_item(&rejected, "requester");
        assert!(!item.can_act);
        assert_eq!(item.queue.as_str(), "waiting");
    }

    #[test]
    fn deny_to_empty_covers_only_the_history_axis() {
        assert!(!denied(None));
        assert!(!denied(Some(&OvertimeWorkPurchase {
            new_work: false,
            settle_existing: false,
            history: true,
        })));
        assert!(denied(Some(&OvertimeWorkPurchase {
            new_work: true,
            settle_existing: true,
            history: false,
        })));
    }

    #[test]
    fn statements_reuse_the_registered_overtime_plans() {
        let list = read_statement(OVERTIME_LIST_KIND).expect("registered list plan");
        assert_eq!(list.kind, "people_payroll_rd_overtime_list");
        assert_eq!(list.bind_count, 4);
        assert!(list.sql.contains("FROM overtime_requests o"));
        assert!(list.sql.contains("ORDER BY o.updated_at DESC LIMIT 100"));
        let numbered_list = numbered(list.sql);
        assert!(numbered_list.contains("o.company_id=$1"));
        assert!(numbered_list.contains("o.created_by=$2"));
        assert!(!numbered_list.contains('?'));

        let single = read_statement(OVERTIME_ROW_KIND).expect("registered row plan");
        assert_eq!(single.kind, "people_payroll_rd_overtime_row");
        assert_eq!(single.bind_count, 5);
        assert!(single.sql.contains("SELECT o.* FROM overtime_requests o"));
        let numbered_row = numbered(single.sql);
        assert!(numbered_row.contains("o.id=$1"));
        assert!(numbered_row.contains("o.company_id=$2"));
        assert!(!numbered_row.contains('?'));
    }

    #[tokio::test]
    async fn unbound_and_connectionless_approval_ports_fail_loud() {
        let mut no_port = NoOvertimeApprovalPort;
        let error = no_port
            .view(None, "company", "ot-1", &actor("requester"))
            .await
            .unwrap_err();
        match error {
            PgTransactionError::Business(error) => {
                assert_eq!(error.kind, FailureKind::Unavailable);
                assert_eq!(error.code, "PEOPLE_OVERTIME_APPROVAL_PORT_UNAVAILABLE");
            }
            other => panic!("expected business error, got {other:?}"),
        }
        let mut pg = PgOvertimeApproval;
        let error = pg
            .view(None, "company", "ot-1", &actor("requester"))
            .await
            .unwrap_err();
        match error {
            PgTransactionError::Business(error) => {
                assert_eq!(error.code, "PEOPLE_OVERTIME_APPROVAL_PORT_UNAVAILABLE");
            }
            other => panic!("expected business error, got {other:?}"),
        }
    }

    // -- DB-gated leased-Postgres coverage -------------------------------

    use super::fixture;
    use sqlx::Connection;

    async fn setup(pool: &erpx_platform_runtime_server::public::postgres::DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = erpx_platform_runtime_server::public::postgres::load_migrations(
            &root,
            erpx_platform_runtime_server::public::postgres::MigrationTrack::HoldingWrite,
        )
        .await
        .unwrap();
        erpx_platform_runtime_server::public::postgres::migrate_database(
            pool,
            erpx_platform_runtime_server::public::postgres::MigrationTrack::HoldingWrite,
            &files,
        )
        .await
        .unwrap();
        sqlx::raw_sql(
            "INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,merged_into_id,created_by,created_at,updated_at) VALUES \
             ('person-requester','requester-user','company','Requester One','TH','active',NULL,'fixture',0,0),\
             ('person-approver','approver-user','company','Approver One','TH','active',NULL,'fixture',0,0),\
             ('person-stranger','stranger-user','company','Stranger One','TH','active',NULL,'fixture',0,0),\
             ('person-foreign','foreign-requester-user','foreign-company','Foreign Requester','TH','active',NULL,'fixture',0,0);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,created_by,created_at,updated_at) VALUES \
             ('engagement-requester','person-requester','company','branch','department','employee','salaried','active','2000-01-01',NULL,'Worker','THB','fixture',0,0),\
             ('engagement-foreign','person-foreign','foreign-company','branch','department','employee','salaried','active','2000-01-01',NULL,'Worker','THB','fixture',0,0);\
             INSERT INTO overtime_requests(id,company_id,engagement_id,person_id,branch_id,department_id,created_by,mode,state,timezone,start_local,end_local,starts_at,ends_at,break_minutes,minutes,reason,version,created_at,updated_at) VALUES \
             ('ot-draft','company','engagement-requester','person-requester','branch','department','requester-user','advance','draft','Asia/Bangkok','2026-01-05T18:00','2026-01-05T19:30',1000,6400000,0,90,'Release',1,0,300),\
             ('ot-pending','company','engagement-requester','person-requester','branch','department','requester-user','advance','pending_authorization','Asia/Bangkok','2026-01-06T18:00','2026-01-06T18:45',1000,3700000,0,45,'Release',1,0,200),\
             ('ot-blocked','company','engagement-requester','person-requester','branch','department','requester-user','retrospective','pending_verification','Asia/Bangkok','2026-01-04T18:00','2026-01-04T19:00',1000,4600000,0,60,'Release',2,0,150),\
             ('ot-approved','company','engagement-requester','person-requester','branch','department','requester-user','retrospective','approved','Asia/Bangkok','2026-01-03T18:00','2026-01-03T19:00',1000,4600000,0,60,'Release',3,0,100),\
             ('ot-foreign','foreign-company','engagement-foreign','person-foreign','branch','department','foreign-requester-user','advance','draft','Asia/Bangkok','2026-01-05T18:00','2026-01-05T19:00',1000,4600000,0,60,'Release',1,0,300);\
             INSERT INTO approval_instances(id,company_id,branch_id,department_id,record_type,record_id,phase,cycle,requester_user_id,assignee_user_id,state,current_step,blocked_reason,version,created_at,updated_at) VALUES \
             ('inst-pending','company','branch','department','overtime','ot-pending','start',1,'requester-user',NULL,'pending',0,NULL,1,0,0),\
             ('inst-blocked','company','branch','department','overtime','ot-blocked','request',1,'requester-user',NULL,'pending',0,'Route broken',1,0,0);\
             INSERT INTO approval_steps(id,instance_id,ordinal,approver_user_id,authority,state,approver_pool_json,required_role,stage,route_snapshot_json) VALUES \
             ('step-pending','inst-pending',0,'approver-user','department','pending',NULL,NULL,'department_approval','{\"departmentPolicyVersion\":1}'),\
             ('step-blocked','inst-blocked',0,'approver-user','department','pending',NULL,NULL,'department_approval','{\"departmentPolicyVersion\":1}');",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn overtime_work_rows_scope_approver_and_presentation_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();

            // Requester scope: own rows in retained updated-at order.
            let requester = actor("requester-user");
            let rows = read_overtime_work_rows_pg(&mut transaction, &requester, None)
                .await
                .unwrap();
            let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
            assert_eq!(ids, ["ot-draft", "ot-pending", "ot-blocked", "ot-approved"]);

            let draft = overtime_work_item(&rows[0], "requester-user");
            assert_eq!(draft.detail, "2026-01-05 · 1.50 hours");
            assert_eq!(draft.queue.as_str(), "todo");
            assert!(draft.can_act);
            assert_eq!(draft.next_action, Some("Draft"));
            assert_eq!(draft.responsible_queue, "Requester");
            assert_eq!(draft.blocker, None);
            assert_eq!(draft.relationships, ["requested"]);
            assert_eq!(rows[0].purchase_new_work, None);

            let pending = overtime_work_item(&rows[1], "requester-user");
            assert_eq!(pending.queue.as_str(), "waiting");
            assert!(!pending.can_act);
            assert_eq!(pending.next_action, Some("Manager authorization"));
            assert_eq!(pending.responsible_queue, "Approver One");
            assert!(!rows[1].can_decide);

            let blocked = overtime_work_item(&rows[2], "requester-user");
            assert_eq!(blocked.blocker.as_deref(), Some("Route broken"));
            assert_eq!(blocked.responsible_queue, "Approver One");

            let approved = overtime_work_item(&rows[3], "requester-user");
            assert_eq!(approved.queue.as_str(), "completed");
            assert!(!approved.can_act);
            assert_eq!(
                approved.next_action,
                Some("Approved · payroll handoff ready")
            );

            // Approver scope (policy-step participation): pending +
            // blocked rows only, deciding presentation on the live step.
            let approver = actor("approver-user");
            let rows = read_overtime_work_rows_pg(&mut transaction, &approver, None)
                .await
                .unwrap();
            let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
            assert_eq!(ids, ["ot-pending", "ot-blocked"]);
            assert!(rows[0].can_decide);
            let item = overtime_work_item(&rows[0], "approver-user");
            assert_eq!(item.queue.as_str(), "todo");
            assert!(item.can_act);
            assert_eq!(item.relationships, ["approval"]);
            assert_eq!(
                item.permitted_actions
                    .iter()
                    .map(|action| action.as_str())
                    .collect::<Vec<_>>(),
                ["authorize", "reject"]
            );
            // The blocked step never decides, but its reason presents.
            assert!(!rows[1].can_decide);
            let item = overtime_work_item(&rows[1], "approver-user");
            assert_eq!(item.queue.as_str(), "waiting");
            assert_eq!(item.blocker.as_deref(), Some("Route broken"));

            // Stranger and foreign-company isolation.
            let stranger = actor("stranger-user");
            assert!(
                read_overtime_work_rows_pg(&mut transaction, &stranger, None)
                    .await
                    .unwrap()
                    .is_empty()
            );
            let mut foreign = requester.clone();
            foreign.user_id = "foreign-requester-user".into();
            foreign.company_id = "foreign-company".into();
            let rows = read_overtime_work_rows_pg(&mut transaction, &foreign, None)
                .await
                .unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].id, "ot-foreign");

            // History-denied purchase reads empty; draining axes redact.
            let historyless = OvertimeWorkPurchase {
                new_work: true,
                settle_existing: true,
                history: false,
            };
            assert!(
                read_overtime_work_rows_pg(&mut transaction, &requester, Some(&historyless))
                    .await
                    .unwrap()
                    .is_empty()
            );
            let no_new_work = OvertimeWorkPurchase {
                new_work: false,
                settle_existing: true,
                history: true,
            };
            let rows = read_overtime_work_rows_pg(&mut transaction, &requester, Some(&no_new_work))
                .await
                .unwrap();
            assert_eq!(rows.len(), 4);
            assert_eq!(rows[0].purchase_new_work, Some(false));
            assert!(!overtime_work_item(&rows[0], "requester-user").can_act);
            assert_eq!(
                overtime_work_item(&rows[0], "requester-user")
                    .queue
                    .as_str(),
                "waiting"
            );

            let no_settle = OvertimeWorkPurchase {
                new_work: true,
                settle_existing: false,
                history: true,
            };
            let rows = read_overtime_work_rows_pg(&mut transaction, &approver, Some(&no_settle))
                .await
                .unwrap();
            assert!(rows[0].can_decide);
            let item = overtime_work_item(&rows[0], "approver-user");
            assert!(!item.can_act);
            assert_eq!(item.queue.as_str(), "waiting");

            // An unbound approval port fails loud, never empty facts.
            match read_overtime_work_rows(
                &mut transaction,
                &requester,
                None,
                &mut NoOvertimeApprovalPort,
            )
            .await
            .unwrap_err()
            {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Unavailable);
                    assert_eq!(error.code, "PEOPLE_OVERTIME_APPROVAL_PORT_UNAVAILABLE");
                }
                PgTransactionError::Persistence(_) => {
                    panic!("business error must stay business")
                }
            }

            // A malformed actor fails closed instead of reaching SQL.
            let mut malformed = requester.clone();
            malformed.company_id = String::new();
            match read_overtime_work_rows_pg(&mut transaction, &malformed, None)
                .await
                .unwrap_err()
            {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::InvalidInput);
                    assert_eq!(error.code, "INVALID_IDENTIFIER");
                }
                PgTransactionError::Persistence(_) => {
                    panic!("business error must stay business")
                }
            }

            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
