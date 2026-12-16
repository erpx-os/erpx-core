//! Owner-local leave work-rows port for Work Projection F4.
//!
//! Rust port of the retained TypeScript leave work read
//! (`application/work.ts` `getWork` over the people-payroll facts:
//! pending-leave approval warm-up, visible-leave list, per-row
//! `getLeave` decorate):
//!
//! * visibility is the registered `RD_WORK_VISIBLE_LEAVE_*` plan
//!   executed unchanged with the retained binds
//!   `[company, user, user, user, user, assignment, assignment]`
//!   (open variant in shadow/disabled mode, enforced variant when
//!   a purchase fact is resolved), preceded by the retained
//!   pending-approval warm-up over `RD_WORK_PENDING_LEAVE_*`
//!   (bind `[company]`, LIMIT 250) — errors propagate, exactly as
//!   retained;
//! * approval facts (permitted actions, current approver, blocked
//!   reason) come through the injected [`LeaveApprovalPort`],
//!   mirroring the retained `getLeave` ports. [`PgLeaveApproval`]
//!   is the owner-local PG fallback proving only the narrow facts
//!   (named-step approval state for `leave` /
//!   `leave_cancellation` instances, own draft/rejected actions);
//!   `super::leave_approval::PgLeaveApprovalFull` is the
//!   full-parity owner-local approval port (assignment-scope
//!   eligibility, route/policy steps, department override actions,
//!   and the organization people-request-route blocked reason —
//!   see that module's provenance and binding contract);
//! * purchase: a resolved `people.leave` fact whose `history`
//!   axis is false returns no rows (the retained purchased-read
//!   gate throws there and the Work snapshot skips 403 owner
//!   refusals, so the native owner read arrives empty, never an
//!   error); `None` is the enforcement-disabled fact and admits,
//!   with every action unfiltered. The retained per-action
//!   purchase filter (`save`/`submit` → new-work, everything else
//!   → settle-existing) is applied here before queue derivation;
//! * [`LeaveWorkRow`] output is the WP transport row verbatim
//!   (see `work_snapshot_sources::LeaveWorkRow`): the binding
//!   copies fields across unchanged.
//!
//! Beta-skip and the production `people_payroll` module gate are
//! Work Projection job-construction concerns; they are not
//! re-decided here.
use crate::adapters::native_read_sql::{
    RD_WORK_PENDING_LEAVE_ENFORCED, RD_WORK_PENDING_LEAVE_OPEN, RD_WORK_VISIBLE_LEAVE_ENFORCED,
    RD_WORK_VISIBLE_LEAVE_OPEN, read_statement,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use sqlx::{PgConnection, Row};
use std::future::Future;
use std::pin::Pin;

type Error = PgTransactionError<BusinessError>;

/// A caller-connection approval future (Workflow binds).
pub type LeaveApprovalFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, Error>> + Send + 'a>>;

/// Contract version of this work-rows port.
pub const CONTRACT_VERSION: &str = "people-payroll.leave-work.v1";

/// The WorkItem `type` the retained mapper stamps on every row.
pub const LEAVE_WORK_TYPE: &str = "leave";

/// The actor facts the retained owner reads bind, projected by the
/// binding from its authorized work context.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LeaveWorkActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub assignment_id: String,
    pub role: String,
    pub permissions: Vec<String>,
}

impl LeaveWorkActor {
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }
}

/// The resolved `people.leave` purchase axes the retained adapter
/// reads. The binding resolves this fact on the same connection
/// (enforcement mode + current-assignment revalidation + purchased
/// access); `None` means enforcement is disabled: actions stay
/// unfiltered and the open plan variants run, exactly as retained.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LeaveWorkPurchase {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
    /// Package enforcement mode: enforced selects the enforced plan
    /// variants; shadow (purchase present but not enforced) selects
    /// the open variants with axes still applied.
    pub enforced: bool,
}

/// Retained history gate: a purchase without history contributes no
/// rows at all.
pub fn purchase_visible(purchase: Option<&LeaveWorkPurchase>) -> bool {
    purchase.is_none_or(|purchase| purchase.history)
}

fn invalid_actor() -> BusinessError {
    BusinessError::invalid(
        "LEAVE_WORK_ACTOR_INVALID",
        "Use one bounded leave work context.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEAVE_WORK_UNAVAILABLE",
        "The leave work rows are unavailable.",
    )
}

fn bounded_text(value: &str) -> bool {
    !value.is_empty() && value.len() <= 512 && !value.chars().any(char::is_control)
}

const MAX_SAFE: i64 = 9_007_199_254_740_991;

fn stamp_ok(value: i64) -> bool {
    (0..=MAX_SAFE).contains(&value)
}

/// One raw visible-leave row as projected by the registered
/// visible plans, before per-row decorate.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LeaveWorkSourceRow {
    pub id: String,
    pub number: String,
    pub state: String,
    pub start_date: String,
    pub days: i64,
    pub handover_note: String,
    pub created_by: String,
    pub updated_at: i64,
    pub cancellation_state: Option<String>,
}

impl LeaveWorkSourceRow {
    pub fn validate_source(&self) -> Result<(), BusinessError> {
        let valid = bounded_text(&self.id)
            && bounded_text(&self.number)
            && bounded_text(&self.state)
            && bounded_text(&self.start_date)
            && stamp_ok(self.updated_at)
            && (0..=MAX_SAFE).contains(&self.days);
        if valid { Ok(()) } else { Err(unavailable()) }
    }
}

/// The decorated output row: exactly the WP transport shape
/// (`work_snapshot_sources::LeaveWorkRow`), field for field.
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

/// The effective approval facts the retained decorate consumes from
/// `getLeave` (`(cancellationApproval ?? approval)` after the
/// draft/rejected route-blocked override): permitted actions in
/// retained order (pre-purchase-filter), the current approver
/// display name, and the effective blocked reason.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LeaveApprovalFacts {
    pub permitted_actions: Vec<String>,
    pub current_approver_name: Option<String>,
    pub blocked_reason: Option<String>,
}

impl LeaveApprovalFacts {
    pub const NONE: Self = Self {
        permitted_actions: Vec::new(),
        current_approver_name: None,
        blocked_reason: None,
    };
}

/// Approval warm-up/view port for leave rows on the caller's
/// connection. Composition binds the full retained views
/// (Workflow `approvalView` for `leave`/`leave_cancellation`
/// initialization + `getLeave` permitted actions incl. the
/// organization people-request-route blocked reason) for exact
/// retained parity — owner-side as
/// `super::leave_approval::PgLeaveApprovalFull`, or the workflow
/// view itself where its write-side legacy initialization is
/// wanted; [`PgLeaveApproval`] is the owner-local narrow fallback
/// and [`NoLeaveApprovalPort`] fails loud so an unbound
/// composition degrades the source instead of mis-presenting rows.
pub trait LeaveApprovalPort: Send {
    /// Retained pending warm-up: `approvalView("leave", id, actor)`
    /// for every pending-approval id (initializes legacy routing;
    /// errors propagate exactly as retained).
    fn warm_pending<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a LeaveWorkActor,
        id: &'a str,
    ) -> LeaveApprovalFuture<'a, ()>;
    /// Retained `getLeave` decorate facts for one visible row.
    fn leave_view<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a LeaveWorkActor,
        row: &'a LeaveWorkSourceRow,
    ) -> LeaveApprovalFuture<'a, LeaveApprovalFacts>;
}

/// Fail-loud approval port for unbound compositions.
pub struct NoLeaveApprovalPort;

macro_rules! unavailable_port {
    () => {
        Box::pin(async move {
            Err(Error::from(BusinessError::new(
                FailureKind::Unavailable,
                "LEAVE_WORK_APPROVAL_PORT_UNAVAILABLE",
                "The leave approval view is unavailable.",
            )))
        })
    };
}

impl LeaveApprovalPort for NoLeaveApprovalPort {
    fn warm_pending<'a>(
        &'a mut self,
        _unit: Option<&'a mut PgConnection>,
        _actor: &'a LeaveWorkActor,
        _id: &'a str,
    ) -> LeaveApprovalFuture<'a, ()> {
        unavailable_port!()
    }

    fn leave_view<'a>(
        &'a mut self,
        _unit: Option<&'a mut PgConnection>,
        _actor: &'a LeaveWorkActor,
        _row: &'a LeaveWorkSourceRow,
    ) -> LeaveApprovalFuture<'a, LeaveApprovalFacts> {
        unavailable_port!()
    }
}

/// Narrow named-step approval read (the `leave` instance shape of
/// the expense port's `APPROVAL_SQL`, binds record_type, record_id,
/// company, viewer).
const APPROVAL_SQL: &str = "SELECT i.state instance_state,i.phase,i.blocked_reason,s.state step_state,s.approver_user_id approver_id,p.legal_name approver_name,COALESCE(iam_same_person(s.approver_user_id,$4,i.company_id),false) is_approver,COALESCE(iam_same_person(i.requester_user_id,$4,i.company_id),false) is_requester,COALESCE(iam_same_person(i.assignee_user_id,$4,i.company_id),false) is_assignee,EXISTS(SELECT 1 FROM erpx_json_each(COALESCE(s.approver_pool_json,'[]')) pool_member WHERE COALESCE(iam_same_person(pool_member.value,$4,i.company_id),false)) in_pool FROM approval_instances i LEFT JOIN approval_steps s ON s.instance_id=i.id AND s.ordinal=i.current_step LEFT JOIN hr_people p ON p.user_id=s.approver_user_id AND p.company_id=i.company_id AND p.merged_into_id IS NULL WHERE i.record_type=$1 AND i.record_id=$2 AND i.company_id=$3 ORDER BY i.insertion_order DESC LIMIT 1";

#[derive(Clone, Debug, Default)]
struct NarrowApproval {
    can_decide: bool,
    blocked_reason: Option<String>,
    approver_name: Option<String>,
}

fn narrow_from_row(row: Option<&sqlx::postgres::PgRow>) -> Result<NarrowApproval, Error> {
    let Some(row) = row else {
        return Ok(NarrowApproval::default());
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
    Ok(NarrowApproval {
        can_decide,
        blocked_reason,
        approver_name: if pending {
            row.try_get("approver_name")?
        } else {
            None
        },
    })
}

async fn narrow_approval(
    connection: &mut PgConnection,
    actor: &LeaveWorkActor,
    record_type: &str,
    record_id: &str,
) -> Result<NarrowApproval, Error> {
    let found = sqlx::query(APPROVAL_SQL)
        .bind(record_type)
        .bind(record_id)
        .bind(&actor.company_id)
        .bind(&actor.user_id)
        .fetch_optional(&mut *connection)
        .await?;
    narrow_from_row(found.as_ref())
}

/// Owner-local PG impl of the narrow leave approval facts.
///
/// `can_decide` proves only the named-step facts (pending instance
/// and step, no blocked reason, actor is the approver or in its
/// pool, not the assignee, not the requester outside the completion
/// phase) — the same narrowing the expense PG port documents. The
/// retained view additionally requires assignment-scope eligibility,
/// route-snapshot/policy steps, superior override and the
/// organization people-request-route blocked reason; those are
/// supplied owner-side by `super::leave_approval::PgLeaveApprovalFull`.
/// Permitted
/// actions here: cancellation approve/reject when the cancellation
/// instance decides, own save/submit (submit gated on the narrow
/// blocked reason), own cancel, approve/reject when the leave
/// instance decides; override actions are never emitted narrowly.
pub struct PgLeaveApproval;

fn narrow_facts(
    actor: &LeaveWorkActor,
    row: &LeaveWorkSourceRow,
    approval: &NarrowApproval,
    cancellation: Option<&NarrowApproval>,
) -> LeaveApprovalFacts {
    let own = row.created_by == actor.user_id;
    let mut actions: Vec<String> = Vec::new();
    if let Some(cancellation) = cancellation {
        if cancellation.can_decide {
            actions.push("approve_cancellation".into());
            actions.push("reject_cancellation".into());
        }
    }
    if own && matches!(row.state.as_str(), "draft" | "rejected") {
        actions.push("save".into());
        if approval.blocked_reason.is_none() {
            actions.push("submit".into());
        }
    }
    if own
        && matches!(
            row.state.as_str(),
            "draft" | "rejected" | "pending_approval" | "approved"
        )
        && row.cancellation_state.as_deref() != Some("pending_review")
    {
        actions.push("cancel".into());
    }
    if approval.can_decide && row.state == "pending_approval" {
        actions.push("approve".into());
        actions.push("reject".into());
    }
    let (current_approver_name, blocked_reason) = match cancellation {
        Some(cancellation) => (
            cancellation.approver_name.clone(),
            cancellation.blocked_reason.clone(),
        ),
        None => (
            approval.approver_name.clone(),
            approval.blocked_reason.clone(),
        ),
    };
    LeaveApprovalFacts {
        permitted_actions: actions,
        current_approver_name,
        blocked_reason,
    }
}

impl LeaveApprovalPort for PgLeaveApproval {
    fn warm_pending<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a LeaveWorkActor,
        id: &'a str,
    ) -> LeaveApprovalFuture<'a, ()> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(Error::from(unavailable()));
            };
            // Narrow read-only warm-up: the retained view initializes
            // legacy routing; the fallback only proves the instance
            // read (composition's full port performs the init).
            narrow_approval(connection, actor, "leave", id).await?;
            Ok(())
        })
    }

    fn leave_view<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a LeaveWorkActor,
        row: &'a LeaveWorkSourceRow,
    ) -> LeaveApprovalFuture<'a, LeaveApprovalFacts> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(Error::from(unavailable()));
            };
            let approval = narrow_approval(connection, actor, "leave", &row.id).await?;
            let cancellation = if row.cancellation_state.as_deref() == Some("pending_review") {
                Some(narrow_approval(connection, actor, "leave_cancellation", &row.id).await?)
            } else {
                None
            };
            Ok(narrow_facts(actor, row, &approval, cancellation.as_ref()))
        })
    }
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

fn plan_sql(kind: &str, bind_count: usize) -> Result<String, Error> {
    let statement = read_statement(kind).ok_or_else(|| Error::from(unavailable()))?;
    if statement.bind_count != bind_count {
        return Err(Error::from(unavailable()));
    }
    Ok(numbered(statement.sql))
}

fn map_source_row(row: &sqlx::postgres::PgRow) -> Result<LeaveWorkSourceRow, Error> {
    let mapped = LeaveWorkSourceRow {
        id: row.try_get("id")?,
        number: row.try_get("number")?,
        state: row.try_get("state")?,
        start_date: row.try_get("start_date")?,
        days: row.try_get("days")?,
        handover_note: row.try_get("handover_note")?,
        created_by: row.try_get("created_by")?,
        updated_at: row.try_get("updated_at")?,
        cancellation_state: row.try_get("cancellation_state").unwrap_or_default(),
    };
    mapped.validate_source().map_err(Error::from)?;
    Ok(mapped)
}

/// Retained action filter + queue derivation
/// (`application/work.ts` getWork decorate): actions are filtered
/// by the purchase axes (`save`/`submit` → new-work, everything
/// else → settle-existing; no purchase admits all), then
/// actionable actions decide todo/waiting/completed.
fn decorate(
    row: &LeaveWorkSourceRow,
    facts: &LeaveApprovalFacts,
    purchase: Option<&LeaveWorkPurchase>,
) -> LeaveWorkRow {
    let actions: Vec<&String> = facts
        .permitted_actions
        .iter()
        .filter(|action| {
            purchase.is_none_or(|purchase| {
                if matches!(action.as_str(), "save" | "submit") {
                    purchase.new_work
                } else {
                    purchase.settle_existing
                }
            })
        })
        .collect();
    let actionable = actions.iter().any(|action| {
        matches!(
            action.as_str(),
            "save"
                | "submit"
                | "approve"
                | "reject"
                | "approve_cancellation"
                | "reject_cancellation"
        )
    });
    let queue = if actionable {
        "todo"
    } else if row.cancellation_state.as_deref() == Some("pending_review") {
        "waiting"
    } else if matches!(row.state.as_str(), "approved" | "cancelled") {
        "completed"
    } else {
        "waiting"
    };
    LeaveWorkRow {
        id: row.id.clone(),
        number: row.number.clone(),
        state: row.state.clone(),
        start_date: row.start_date.clone(),
        days: row.days,
        handover_note: row.handover_note.clone(),
        queue: queue.to_owned(),
        is_approval: actions
            .iter()
            .any(|action| matches!(action.as_str(), "approve" | "approve_cancellation")),
        current_approver: facts.current_approver_name.clone(),
        blocked_reason: facts.blocked_reason.clone(),
        created_by: row.created_by.clone(),
        updated_at: row.updated_at,
    }
}

/// Read the decorated leave work rows for the actor on the
/// caller's connection: pending warm-up, the visible-leave plan,
/// per-row approval decorate, and the retained purchase action
/// filter.
///
/// Binding contract for Work Projection: project the authorized
/// context onto [`LeaveWorkActor`] (assignment triplet + scope +
/// permissions), resolve the `people.leave` purchase fact on this
/// same connection (enforcement mode + current-assignment
/// revalidation + purchased access; `None` = disabled), bind
/// [`LeaveApprovalPort`] to the full Workflow `approvalView` +
/// `getLeave` reads — owner-side
/// `super::leave_approval::PgLeaveApprovalFull` (unit struct, no
/// bool selection inputs) — or [`PgLeaveApproval`] for the narrow
/// owner-local fallback, and call this on the Holding
/// transaction. History-less purchases arrive empty; unavailable
/// failures propagate for snapshot degradation.
pub async fn read_leave_work_rows<P: LeaveApprovalPort>(
    connection: &mut PgConnection,
    actor: &LeaveWorkActor,
    purchase: Option<&LeaveWorkPurchase>,
    port: &mut P,
    _now: TimestampMillis,
) -> Result<Vec<LeaveWorkRow>, Error> {
    if !purchase_visible(purchase) {
        return Ok(Vec::new());
    }
    {
        use erpx_platform_shared_server::public::AssignmentId;
        let _ = erpx_platform_shared_server::public::CompanyId::new(actor.company_id.clone())
            .map_err(Error::from)?;
        let _ = erpx_platform_shared_server::public::UserId::new(actor.user_id.clone())
            .map_err(Error::from)?;
        let _ = AssignmentId::new(actor.assignment_id.clone())
            .map_err(|_| Error::from(invalid_actor()))?;
    }
    let enforced = purchase.is_some_and(|purchase| purchase.enforced);
    // Retained pending warm-up over every pending-approval id.
    let pending_sql = plan_sql(
        if enforced {
            RD_WORK_PENDING_LEAVE_ENFORCED
        } else {
            RD_WORK_PENDING_LEAVE_OPEN
        },
        1,
    )?;
    let pending_ids: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(pending_sql))
        .bind(&actor.company_id)
        .fetch_all(&mut *connection)
        .await?;
    for id in &pending_ids {
        port.warm_pending(Some(&mut *connection), actor, id).await?;
    }
    let sql = plan_sql(
        if enforced {
            RD_WORK_VISIBLE_LEAVE_ENFORCED
        } else {
            RD_WORK_VISIBLE_LEAVE_OPEN
        },
        7,
    )?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(&actor.company_id)
        .bind(&actor.user_id)
        .bind(&actor.user_id)
        .bind(&actor.user_id)
        .bind(&actor.assignment_id)
        .bind(&actor.user_id)
        .bind(&actor.assignment_id)
        .fetch_all(&mut *connection)
        .await?;
    let mut source_rows = Vec::with_capacity(rows.len());
    for row in &rows {
        source_rows.push(map_source_row(row)?);
    }
    let mut out = Vec::with_capacity(source_rows.len());
    for row in &source_rows {
        let facts = port.leave_view(Some(&mut *connection), actor, row).await?;
        out.push(decorate(row, &facts, purchase));
    }
    Ok(out)
}

/// Convenience entry binding the narrow owner-local PG approval port.
pub async fn read_leave_work_rows_pg(
    connection: &mut PgConnection,
    actor: &LeaveWorkActor,
    purchase: Option<&LeaveWorkPurchase>,
    now: TimestampMillis,
) -> Result<Vec<LeaveWorkRow>, Error> {
    read_leave_work_rows(connection, actor, purchase, &mut PgLeaveApproval, now).await
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Connection;

    fn actor(user: &str) -> LeaveWorkActor {
        LeaveWorkActor {
            user_id: user.into(),
            company_id: "company".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
            assignment_id: if user == "manager-user" {
                "a-manager".into()
            } else {
                "a-agent".into()
            },
            role: "support-role".into(),
            permissions: vec!["workflow.people_manager".into(), "support.read".into()],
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
            "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('*','support-role','Support',true,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','support-role',1,'[\"support.read\",\"support.work\",\"workflow.people_manager\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
             INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,branch_id) VALUES \
             ('company','company','main-company','Company','company',NULL),\
             ('branch-1','branch','main','Main branch','company','branch-1'),\
             ('dept-1','department','dept-one','Dept One','company','branch-1');\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('p-agent','agent-user','company','Agent','TH','active',1,'fixture',0,0),\
             ('p-requester','requester-user','company','Requester','TH','active',1,'fixture',0,0),\
             ('p-manager','manager-user','company','Manager','TH','active',1,'fixture',0,0);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-agent','agent-user','support-role','[]','company','branch-1',0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-manager','manager-user','support-role','[]','company','branch-1',0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL);\
             INSERT INTO employees(id,company_id,branch_id,display_name,created_at) VALUES \
             ('emp-1','company','branch-1','Employee One',1);\
             INSERT INTO leave_types(id,company_id,code,name,effective_from,created_by,created_at,updated_at) VALUES \
             ('type-1','company','ANNUAL','Annual Leave','2000-01-01','fixture',0,0);\
             INSERT INTO leave_policy_versions(id,company_id,policy_key,version,name,status,effective_from,created_by,created_at) VALUES \
             ('policy-1','company','annual',1,'Annual Policy','active','2000-01-01','fixture',0);\
             INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version) VALUES \
             ('company','agent-user','local:agent-user','p-agent','active','local',1),\
             ('company','manager-user','local:manager-user','p-manager','active','local',1),\
             ('company','requester-user','local:requester-user','p-requester','active','local',1);\
             INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,version,created_by,created_at,updated_at) VALUES \
             ('e-req','p-requester','company','employee','salaried','active','2000-01-01','2999-12-31','Staff','THB',1,'fixture',0,0);\
             INSERT INTO leave_requests(id,number,employee_id,company_id,branch_id,department_id,person_id,engagement_id,start_date,end_date,days,calculated_units,handover_note,leave_type_id,policy_version_id,state,version,created_by,prepared_by,decided_by,cancellation_state,submitted_at,created_at,updated_at) VALUES \
             ('leave-draft','LV-1','emp-1','company','branch-1','dept-1','p-requester','e-req','2026-11-10','2026-11-12',3,3,'Handover note','type-1','policy-1','draft',1,'agent-user','agent-user',NULL,NULL,NULL,10,100),\
             ('leave-pending','LV-2','emp-1','company','branch-1','dept-1','p-requester','e-req','2026-11-11','2026-11-12',2,2,'Note','type-1','policy-1','pending_approval',1,'requester-user','requester-user',NULL,NULL,50,10,90),\
             ('leave-foreign','LV-9','emp-1','other-co','branch-1','dept-1','p-requester','e-req','2026-11-11','2026-11-12',2,2,'Note','type-1','policy-1','draft',1,'agent-user','agent-user',NULL,NULL,NULL,10,80);\
             INSERT INTO approval_instances(id,company_id,branch_id,department_id,record_type,record_id,phase,cycle,requester_user_id,assignee_user_id,state,current_step,blocked_reason,version,created_at,updated_at) VALUES \
             ('inst-pending','company','branch-1','dept-1','leave','leave-pending','request',1,'requester-user',NULL,'pending',0,NULL,1,1,1);\
             INSERT INTO approval_steps(id,instance_id,ordinal,approver_user_id,authority,state,approver_pool_json,required_role,stage,route_snapshot_json) VALUES \
             ('step-pending','inst-pending',0,'manager-user','named','pending','[]',NULL,'supervisor','{}')",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn leave_work_visible_queue_purchase_and_warmup_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            let now = TimestampMillis::new(1_700_000_000_000);

            // Own draft: save/submit actions make it todo.
            let rows = read_leave_work_rows_pg(&mut tx, &actor("agent-user"), None, now)
                .await
                .unwrap();
            let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
            assert_eq!(ids, ["leave-draft"]);
            assert_eq!(rows[0].queue, "todo");
            assert!(!rows[0].is_approval);
            assert_eq!(rows[0].current_approver, None);

            // Manager of the pending row: approval action, todo queue,
            // approver name from the step.
            let rows = read_leave_work_rows_pg(&mut tx, &actor("manager-user"), None, now)
                .await
                .unwrap();
            // manager assignment id differs; point actor at its own.
            assert!(
                rows.iter().any(|row| row.id == "leave-pending"),
                "pending row visible to its approver: {:?}",
                rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>()
            );
            let pending = rows.iter().find(|row| row.id == "leave-pending").unwrap();
            assert_eq!(pending.queue, "todo");
            assert!(pending.is_approval);
            assert_eq!(pending.current_approver.as_deref(), Some("Manager"));

            // History-less enforced purchase: empty, never an error.
            let historyless = LeaveWorkPurchase {
                new_work: true,
                settle_existing: true,
                history: false,
                enforced: true,
            };
            let denied =
                read_leave_work_rows_pg(&mut tx, &actor("agent-user"), Some(&historyless), now)
                    .await
                    .unwrap();
            assert!(denied.is_empty());

            // New-work=false filters save/submit out of the own draft.
            let drained = LeaveWorkPurchase {
                new_work: false,
                settle_existing: true,
                history: true,
                enforced: false,
            };
            let rows = read_leave_work_rows_pg(&mut tx, &actor("agent-user"), Some(&drained), now)
                .await
                .unwrap();
            assert!(rows.iter().all(|row| row.id == "leave-draft"));
            assert_eq!(rows[0].queue, "waiting");
            tx.rollback().await.unwrap();
        })
        .await;
    }
}
