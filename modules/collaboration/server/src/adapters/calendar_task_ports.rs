//! Owner-local Slice 4 calendar task ports (OC613, packet OC604 §1):
//! retirement notice, clearance plan/completion gates and the expense
//! flow-access check, executed on the caller's Holding connection.
//! Composition binds [`CollaborationTaskPorts`]; attachment binding
//! delegates to the bound [`ClearanceAttachmentBinder`] (the Files
//! binder lives in `erpx-files-server`, which depends on this crate,
//! so this crate owns the narrow port and Files implements it) and
//! fails closed `CALENDAR_COMMAND_UNAVAILABLE` while unbound.
//! `reschedule_roster_shift` (§1.5) delegates to the bound
//! [`RosterShiftRescheduler`] and fails closed while unbound.
//! Clearance references of kind payroll/journal/invoice delegate to
//! the bound [`ClearancePayrollAccess`], [`ClearanceJournalAccess`]
//! and [`ClearanceInvoiceAccess`] ports (their owners live in the
//! people-payroll/finance crates, which this crate must not depend
//! on) and fail closed `CALENDAR_COMMAND_UNAVAILABLE` while unbound.
use crate::adapters::notification_statement::{NotificationStatementInput, notification_statement};
use crate::application::calendar::{
    CalendarActor, CalendarShiftReschedule, CalendarTaskPortFuture, CalendarTaskPorts,
    CalendarTaskView, command_unavailable,
};
use crate::domain::calendar_command::{
    CalendarCommandReceipt, ClearanceReference, ClearanceReferenceKind, TaskCompletionStatus,
};
use erpx_identity_access_server::public::control_read_plan::{PC_RETIREMENT_CLEARANCE_OWNER, plan};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use serde_json::Value;
use sqlx::{PgConnection, Row};
use std::sync::Arc;

/// Retained `clearancePermissions[kind]` (people-payroll
/// `retirement_work.rs:78-86`): kinds without a mapped permission
/// (`handover`, `equipment`, unknown) need none.
pub fn clearance_permission(kind: &str) -> Option<&'static str> {
    match kind {
        "hr" => Some("people.manage"),
        "directory" => Some("iam.directory.manage"),
        "payroll" => Some("payroll.prepare"),
        "finance" => Some("finance.write"),
        _ => None,
    }
}

/// Kinds the retained completion rule restricts to unscoped contexts.
fn company_scoped_kind(kind: &str) -> bool {
    matches!(kind, "payroll" | "finance" | "directory")
}

/// Retained `canCompleteClearance` (`retirement_work.rs:213-219`):
/// assignee only, kind permission when mapped, and
/// payroll/finance/directory kinds only from an unscoped context.
pub fn can_complete_clearance(
    kind: &str,
    assignee_id: Option<&str>,
    actor: &CalendarActor,
) -> bool {
    assignee_id == Some(actor.user_id.as_str())
        && clearance_permission(kind).is_none_or(|permission| actor.has_permission(permission))
        && (!company_scoped_kind(kind)
            || (actor.branch_id.is_none() && actor.department_id.is_none()))
}

fn tx_err(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(business) => business,
        PgTransactionError::Persistence(_) => command_unavailable(),
    }
}

/// Sequential `?` -> `$n` numbering for pinned plan statements
/// (precedent: people-payroll `retirement_work.rs` `numbered`).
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

type PlannedQuery<'q> =
    sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>;

/// Bind one planned JSON value (string / integer / null closed set;
/// precedent: runtime `executive_reads::bind_value`).
fn bind_value<'q>(
    mut query: PlannedQuery<'q>,
    value: Value,
) -> Result<PlannedQuery<'q>, BusinessError> {
    query = match value {
        Value::String(text) => query.bind(text),
        Value::Number(number) => query.bind(number.as_i64().ok_or_else(command_unavailable)?),
        Value::Null => query.bind(None::<String>),
        _ => return Err(command_unavailable()),
    };
    Ok(query)
}

/// Connection clock in epoch milliseconds (the trait carries no `now`
/// for the clearance methods; packet §2 note).
pub(crate) async fn now_on(connection: &mut PgConnection) -> Result<i64, BusinessError> {
    sqlx::query_scalar::<_, i64>("SELECT (extract(epoch FROM clock_timestamp())*1000)::bigint")
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| command_unavailable())
}

/// Eligible-clearance-owner probe over the pinned identity plan
/// (`pc_retirement_clearance_owner`, binds company, user, now,
/// permission, permission, kind).
async fn eligible_owner(
    connection: &mut PgConnection,
    actor: &CalendarActor,
    user_id: &str,
    kind: &str,
    now: i64,
) -> Result<bool, BusinessError> {
    let permission = clearance_permission(kind)
        .map_or(Value::Null, |value| Value::String(value.to_owned()));
    let values = vec![
        Value::String(actor.company_id.clone()),
        Value::String(user_id.to_owned()),
        Value::Number(now.into()),
        permission.clone(),
        permission,
        Value::String(kind.to_owned()),
    ];
    let planned = plan(PC_RETIREMENT_CLEARANCE_OWNER, &values)?;
    let mut query = sqlx::query(sqlx::AssertSqlSafe(numbered(planned.sql)));
    for value in &planned.values {
        query = bind_value(query, value.clone())?;
    }
    let row = query
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| command_unavailable())?;
    Ok(row.is_some())
}

/// Retained plan authority gate (`retirement-clearance.ts:26`):
/// `people.manage`, or the kind permission, from the actor snapshot.
fn plan_authority(actor: &CalendarActor, kind: &str) -> Result<(), BusinessError> {
    let allowed = actor.has_permission("people.manage")
        || clearance_permission(kind).is_some_and(|permission| actor.has_permission(permission));
    if allowed {
        Ok(())
    } else {
        Err(BusinessError::new(
            FailureKind::Forbidden,
            "CLEARANCE_AUTHORITY",
            "HR or the responsible department must assign this task.",
        ))
    }
}

/// Retained `requireClearancePlan` (packet §1.1): authority gate,
/// then the supplied assignee must be an eligible clearance owner.
pub async fn require_clearance_plan_on(
    connection: &mut PgConnection,
    actor: &CalendarActor,
    clearance_type: &str,
    assignee_id: Option<&str>,
    now: i64,
) -> Result<(), BusinessError> {
    plan_authority(actor, clearance_type)?;
    if let Some(assignee) = assignee_id
        && !eligible_owner(connection, actor, assignee, clearance_type, now).await?
    {
        return Err(BusinessError::invalid(
            "CLEARANCE_ASSIGNEE",
            "Choose an eligible colleague in the responsible department.",
        ));
    }
    Ok(())
}

/// Retained reason/evidence gates (`retirement-clearance.ts:17-18`).
fn reason_and_evidence_gates(
    clearance_type: &str,
    status: TaskCompletionStatus,
    reason: &str,
    references: &[ClearanceReference],
) -> Result<(), BusinessError> {
    if reason.trim().chars().count() < 3 {
        return Err(BusinessError::invalid(
            "CLEARANCE_REASON",
            "Record the review or explain why this task is not required.",
        ));
    }
    if status != TaskCompletionStatus::NotRequired
        && matches!(clearance_type, "finance" | "payroll")
        && references.is_empty()
    {
        return Err(BusinessError::invalid(
            "CLEARANCE_EVIDENCE",
            "Link the source documents reviewed, or mark not required with a reason.",
        ));
    }
    Ok(())
}

/// Retained completion gates without reference source access
/// (packet §1.2 split): `canCompleteClearance` plus the actor's own
/// eligible-owner probe (short-circuited exactly as retained), then
/// the reason and evidence-presence gates.
pub struct ClearanceGates<'a> {
    pub actor: &'a CalendarActor,
    pub clearance_type: &'a str,
    pub assignee_id: Option<&'a str>,
    pub status: TaskCompletionStatus,
    pub reason: &'a str,
    pub references: &'a [ClearanceReference],
    pub now: i64,
}

pub async fn require_clearance_completion_gates_on(
    connection: &mut PgConnection,
    gates: ClearanceGates<'_>,
) -> Result<(), BusinessError> {
    let ClearanceGates {
        actor,
        clearance_type,
        assignee_id,
        status,
        reason,
        references,
        now,
    } = gates;
    if !can_complete_clearance(clearance_type, assignee_id, actor)
        || !eligible_owner(connection, actor, &actor.user_id.clone(), clearance_type, now).await?
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "CLEARANCE_AUTHORITY",
            "Only the assigned colleague with current department authority can close this clearance task.",
        ));
    }
    reason_and_evidence_gates(clearance_type, status, reason, references)
}

/// Expense flow access: the visibility predicate of
/// `PgExpenseReader::expense_row` (people-payroll `expense.rs:1054`)
/// reduced to existence (`EXPENSE_FROM`'s left join cannot filter).
/// `reviewer_read` is the snapshot `people.manage` fact.
async fn expense_flow_access(
    connection: &mut PgConnection,
    actor: &CalendarActor,
    id: &str,
) -> Result<(), BusinessError> {
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM finance_expenses x WHERE x.id=$1 AND x.company_id=$2 \
         AND (x.claimant_user_id=$3 OR x.created_by=$3 OR x.prepared_by=$3 OR x.approved_by=$3 \
           OR $4::boolean OR ($5::text IS NOT NULL AND x.branch_id=$5) \
           OR ($6::text IS NOT NULL AND x.department_id=$6)))",
    )
    .bind(id)
    .bind(&actor.company_id)
    .bind(&actor.user_id)
    .bind(actor.has_permission("people.manage"))
    .bind(actor.branch_id.as_deref())
    .bind(actor.department_id.as_deref())
    .fetch_one(&mut *connection)
    .await
    .map_err(|_| command_unavailable())?;
    if exists {
        Ok(())
    } else {
        Err(BusinessError::new(
            FailureKind::NotFound,
            "NOT_FOUND",
            "Source document not found.",
        ))
    }
}

/// The retained preparation-task row (`people_payroll_rd_people_
/// preparation_task`, native_read_sql.rs verbatim): the clearance
/// kind, privileged flag and lifecycle case the people-preparation
/// purchase boundary keys its capability and permission on.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PreparationTaskRow {
    pub case_id: Option<String>,
    pub clearance_type: Option<String>,
    pub privileged: bool,
}

const PREPARATION_TASK_SQL: &str = "SELECT case_id,clearance_type,privileged FROM people_preparation_tasks WHERE id=$1 AND company_id=$2";

/// Read the preparation task for this Company, or `None` outside it.
pub(crate) async fn preparation_task_on(
    connection: &mut PgConnection,
    id: &str,
    company_id: &str,
) -> Result<Option<PreparationTaskRow>, BusinessError> {
    let row = sqlx::query(PREPARATION_TASK_SQL)
        .bind(id)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| command_unavailable())?;
    row.map(|row| {
        Ok(PreparationTaskRow {
            case_id: row.try_get("case_id").map_err(|_| command_unavailable())?,
            clearance_type: row
                .try_get("clearance_type")
                .map_err(|_| command_unavailable())?,
            privileged: row.try_get("privileged").map_err(|_| command_unavailable())?,
        })
    })
    .transpose()
}

/// The retained preparation source image (`people_payroll_rd_people_
/// preparation_source[_complete]`, native_read_sql.rs verbatim):
/// compared before and after the dispatch so a source mutated
/// mid-command fails closed. `assignee_id` rides only the complete
/// variant; it is `None` for the plan variant.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PreparationSource {
    pub id: String,
    pub company_id: String,
    pub person_id: Option<String>,
    pub engagement_id: Option<String>,
    pub case_id: Option<String>,
    pub position_id: Option<String>,
    pub kind: String,
    pub clearance_type: Option<String>,
    pub privileged: bool,
    pub assignee_id: Option<String>,
}

const PREPARATION_SOURCE_SQL: &str = "SELECT t.id,t.company_id,c.person_id,c.engagement_id,t.case_id,t.position_id,t.kind,t.clearance_type,t.privileged FROM people_preparation_tasks t LEFT JOIN people_lifecycle_cases c ON c.id=t.case_id AND c.company_id=t.company_id WHERE t.id=$1";
const PREPARATION_SOURCE_COMPLETE_SQL: &str = "SELECT t.id,t.company_id,c.person_id,c.engagement_id,t.case_id,t.position_id,t.kind,t.clearance_type,t.privileged,t.assignee_id FROM people_preparation_tasks t LEFT JOIN people_lifecycle_cases c ON c.id=t.case_id AND c.company_id=t.company_id WHERE t.id=$1";

/// Read the preparation source by id only (the Company is compared
/// by the caller, exactly as retained), or `None` when absent.
pub(crate) async fn preparation_source_on(
    connection: &mut PgConnection,
    id: &str,
    complete: bool,
) -> Result<Option<PreparationSource>, BusinessError> {
    let sql = if complete {
        PREPARATION_SOURCE_COMPLETE_SQL
    } else {
        PREPARATION_SOURCE_SQL
    };
    let row = sqlx::query(sql)
        .bind(id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| command_unavailable())?;
    row.map(|row| {
        Ok(PreparationSource {
            id: row.try_get("id").map_err(|_| command_unavailable())?,
            company_id: row
                .try_get("company_id")
                .map_err(|_| command_unavailable())?,
            person_id: row
                .try_get("person_id")
                .map_err(|_| command_unavailable())?,
            engagement_id: row
                .try_get("engagement_id")
                .map_err(|_| command_unavailable())?,
            case_id: row.try_get("case_id").map_err(|_| command_unavailable())?,
            position_id: row
                .try_get("position_id")
                .map_err(|_| command_unavailable())?,
            kind: row.try_get("kind").map_err(|_| command_unavailable())?,
            clearance_type: row
                .try_get("clearance_type")
                .map_err(|_| command_unavailable())?,
            privileged: row
                .try_get("privileged")
                .map_err(|_| command_unavailable())?,
            assignee_id: if complete {
                row.try_get("assignee_id").map_err(|_| command_unavailable())?
            } else {
                None
            },
        })
    })
    .transpose()
}

/// Retained `people_payroll_rd_people_current_allowed` (verbatim,
/// `?`->$n): the selected assignment is current in the scope frame.
const PEOPLE_CURRENT_ALLOWED_SQL: &str = "SELECT EXISTS(SELECT 1 FROM assignments a WHERE a.id=$1 AND a.user_id=$2 AND a.role=$3 AND a.company_id=people_owner_scope.company_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=a.role AND role.company_id IN ('*',a.company_id) AND role.status='active') AND (a.scope_kind='holding' OR a.scope_kind='branch' AND a.scope_node_id=people_owner_scope.branch_id OR a.scope_kind='department' AND a.scope_node_id=people_owner_scope.department_id)) allowed FROM (SELECT $4::text company_id,$5::text branch_id,$6::text department_id) people_owner_scope";

/// The permission variant: retained `assignmentReadSql(
/// "people_owner_scope", permission)` inside the
/// `people_payroll_rd_people_current_allowed_frag` wrapper, with the
/// permission param-bound (`ROLE_ALLOWS_SQL` precedent,
/// calendar_write_pg.rs; the permission is a closed internal set).
const PEOPLE_CURRENT_ALLOWED_FRAG_SQL: &str = "SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=$1 AND g.user_id=$2 AND g.role=$3 AND g.company_id=people_owner_scope.company_id AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(g.role,g.company_id,$7) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=people_owner_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=people_owner_scope.department_id)) allowed FROM (SELECT $4::text company_id,$5::text branch_id,$6::text department_id) people_owner_scope";

/// Retained `current()` read half (`people-purchases.ts:34-38`):
/// the snapshot permission (when one is derived) plus the live
/// assignment EXISTS over binds `[assignment_id, user_id, role,
/// company_id, branch_id, department_id]` (NULLs fail closed to a
/// miss). A snapshot or live miss is the same 403
/// `PEOPLE_ACCESS_CHANGED`. The retained guard-write batch has no
/// native writer and stays read-equivalent-skipped (OC761).
pub(crate) async fn require_people_current_on(
    connection: &mut PgConnection,
    actor: &CalendarActor,
    permission: Option<&str>,
) -> Result<(), BusinessError> {
    if permission.is_some_and(|permission| !actor.has_permission(permission)) {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "PEOPLE_ACCESS_CHANGED",
            "Choose a current authorized People work role.",
        ));
    }
    let query = if let Some(permission) = permission {
        sqlx::query_scalar::<_, bool>(PEOPLE_CURRENT_ALLOWED_FRAG_SQL)
            .bind(actor.assignment_id.as_deref())
            .bind(&actor.user_id)
            .bind(actor.role.as_deref())
            .bind(&actor.company_id)
            .bind(actor.branch_id.as_deref())
            .bind(actor.department_id.as_deref())
            .bind(permission)
    } else {
        sqlx::query_scalar::<_, bool>(PEOPLE_CURRENT_ALLOWED_SQL)
            .bind(actor.assignment_id.as_deref())
            .bind(&actor.user_id)
            .bind(actor.role.as_deref())
            .bind(&actor.company_id)
            .bind(actor.branch_id.as_deref())
            .bind(actor.department_id.as_deref())
    };
    let allowed = query
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| command_unavailable())?
        .unwrap_or(false);
    if allowed {
        Ok(())
    } else {
        Err(BusinessError::new(
            FailureKind::Forbidden,
            "PEOPLE_ACCESS_CHANGED",
            "Choose a current authorized People work role.",
        ))
    }
}

/// Retained permission derivation (`people-purchases.ts:111`, `&&`
/// binds tighter than `||`): a clearance kind resolves through
/// `clearance_permission` (plan + `people.manage` shortcuts to
/// `people.manage`); a kindless task resolves by the privileged
/// flag and the organization/directory snapshot permissions.
pub(crate) fn preparation_permission(
    actor: &CalendarActor,
    action_complete: bool,
    row: &PreparationTaskRow,
) -> Option<&'static str> {
    if let Some(kind) = row.clearance_type.as_deref() {
        if !action_complete && actor.has_permission("people.manage") {
            Some("people.manage")
        } else {
            clearance_permission(kind)
        }
    } else if row.privileged
        || (!action_complete && !actor.has_permission("organization.manage"))
    {
        Some("iam.directory.manage")
    } else if !action_complete {
        Some("organization.manage")
    } else if actor.has_permission("iam.directory.manage") {
        Some("iam.directory.manage")
    } else {
        None
    }
}

/// Retained `write9` retirement-clearance assignment notice (§1.4):
/// plan via `notification_statement` and execute on this unit.
/// Business errors pass through; persistence maps to
/// `CALENDAR_COMMAND_UNAVAILABLE` (service `write_err` convention).
pub async fn execute_retirement_notice(
    connection: &mut PgConnection,
    actor: &CalendarActor,
    task: &CalendarTaskView,
    assignee_id: &str,
    new_version: i64,
    now: i64,
) -> Result<(), BusinessError> {
    let company = CompanyId::new(actor.company_id.clone()).map_err(|_| command_unavailable())?;
    let input = NotificationStatementInput {
        company_id: actor.company_id.clone(),
        user_id: assignee_id.to_owned(),
        record_type: "retirement_clearance".to_owned(),
        record_id: task.id.clone(),
        record_version: new_version,
        message: task.title.clone(),
        now,
        idempotency_key: format!("{}-assignment-{}", task.id, new_version),
        ..Default::default()
    };
    let stmt = notification_statement(connection, &company, &input)
        .await
        .map_err(tx_err)?;
    let mut query = sqlx::query(sqlx::AssertSqlSafe(numbered(&stmt.sql)));
    for value in &stmt.values {
        query = bind_value(query, value.clone())?;
    }
    query
        .execute(&mut *connection)
        .await
        .map_err(|_| command_unavailable())?;
    Ok(())
}

/// Narrow attachment-binding port owned by this crate (the Files
/// binder in `erpx-files-server` cannot be named here: that crate
/// depends on this one). Composition binds the Files implementation
/// via [`CollaborationTaskPorts::with_clearance_attachment_binder`];
/// `now` is the on-connection clock the caller reads before binding.
pub trait ClearanceAttachmentBinder: Send + Sync {
    fn bind_clearance_attachments<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a CalendarActor,
        task: &'a CalendarTaskView,
        attachment_set_ids: &'a [String],
        command_id: &'a str,
        now: i64,
    ) -> CalendarTaskPortFuture<'a, ()>;
}

/// Narrow roster-reschedule port owned by this crate (the
/// people-payroll roster engine must not be depended on here:
/// composition binds its implementation via
/// [`CollaborationTaskPorts::with_roster_shift_rescheduler`]);
/// `now` is the on-connection clock the caller reads before
/// delegating.
pub trait RosterShiftRescheduler: Send + Sync {
    fn reschedule_roster_shift<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a CalendarActor,
        shift: &'a CalendarShiftReschedule,
        now: i64,
    ) -> CalendarTaskPortFuture<'a, CalendarCommandReceipt>;
}

/// Narrow payroll-run access port owned by this crate (the
/// people-payroll detail read must not be depended on here:
/// composition binds its implementation via
/// [`CollaborationTaskPorts::with_clearance_payroll_access`]);
/// `now` is the on-connection clock the caller reads before
/// delegating.
pub trait ClearancePayrollAccess: Send + Sync {
    fn require_payroll_run_access<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a CalendarActor,
        run_id: &'a str,
        now: i64,
    ) -> CalendarTaskPortFuture<'a, ()>;
}

/// Narrow journal access port owned by this crate (the finance
/// journal read must not be depended on here: composition binds its
/// implementation via
/// [`CollaborationTaskPorts::with_clearance_journal_access`]).
pub trait ClearanceJournalAccess: Send + Sync {
    fn require_journal_access<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a CalendarActor,
        journal_id: &'a str,
        now: i64,
    ) -> CalendarTaskPortFuture<'a, ()>;
}

/// Narrow invoice access port owned by this crate (the finance
/// invoice flow read must not be depended on here: composition binds
/// its implementation via
/// [`CollaborationTaskPorts::with_clearance_invoice_access`]).
pub trait ClearanceInvoiceAccess: Send + Sync {
    fn require_invoice_access<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a CalendarActor,
        invoice_id: &'a str,
        now: i64,
    ) -> CalendarTaskPortFuture<'a, ()>;
}

/// Production Slice 4 ports owned by this crate. Attachment
/// binding, roster reschedule and payroll/journal/invoice
/// clearance access delegate to their bound ports when composition
/// binds them and fail closed while unbound (packet §2).
#[derive(Clone, Default)]
pub struct CollaborationTaskPorts {
    clearance_attachment_binder: Option<Arc<dyn ClearanceAttachmentBinder>>,
    roster_shift_rescheduler: Option<Arc<dyn RosterShiftRescheduler>>,
    clearance_payroll_access: Option<Arc<dyn ClearancePayrollAccess>>,
    clearance_journal_access: Option<Arc<dyn ClearanceJournalAccess>>,
    clearance_invoice_access: Option<Arc<dyn ClearanceInvoiceAccess>>,
}

impl CollaborationTaskPorts {
    /// Bind the Files clearance-evidence binder (composition only;
    /// the default unbound ports keep attachment binding fail-closed).
    pub fn with_clearance_attachment_binder(
        mut self,
        binder: Arc<dyn ClearanceAttachmentBinder>,
    ) -> Self {
        self.clearance_attachment_binder = Some(binder);
        self
    }

    /// Bind the people-payroll roster reschedule engine
    /// (composition only; the default unbound ports keep roster
    /// reschedule fail-closed).
    pub fn with_roster_shift_rescheduler(
        mut self,
        rescheduler: Arc<dyn RosterShiftRescheduler>,
    ) -> Self {
        self.roster_shift_rescheduler = Some(rescheduler);
        self
    }

    /// Bind the people-payroll run access checker (composition
    /// only; the default unbound ports keep payroll clearance
    /// references fail-closed).
    pub fn with_clearance_payroll_access(
        mut self,
        checker: Arc<dyn ClearancePayrollAccess>,
    ) -> Self {
        self.clearance_payroll_access = Some(checker);
        self
    }

    /// Bind the finance journal access checker (composition only;
    /// the default unbound ports keep journal clearance references
    /// fail-closed).
    pub fn with_clearance_journal_access(
        mut self,
        checker: Arc<dyn ClearanceJournalAccess>,
    ) -> Self {
        self.clearance_journal_access = Some(checker);
        self
    }

    /// Bind the finance invoice access checker (composition only;
    /// the default unbound ports keep invoice clearance references
    /// fail-closed).
    pub fn with_clearance_invoice_access(
        mut self,
        checker: Arc<dyn ClearanceInvoiceAccess>,
    ) -> Self {
        self.clearance_invoice_access = Some(checker);
        self
    }
}

impl CalendarTaskPorts for CollaborationTaskPorts {
    fn clearance_plan<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a CalendarActor,
        task: &'a CalendarTaskView,
        assignee_id: Option<&'a str>,
    ) -> CalendarTaskPortFuture<'a, ()> {
        Box::pin(async move {
            let kind = task.clearance_type.as_deref().ok_or_else(command_unavailable)?;
            let now = now_on(&mut *connection).await?;
            require_clearance_plan_on(connection, actor, kind, assignee_id, now).await
        })
    }

    fn clearance_completion<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a CalendarActor,
        task: &'a CalendarTaskView,
        status: TaskCompletionStatus,
        reason: &'a str,
        references: &'a [ClearanceReference],
    ) -> CalendarTaskPortFuture<'a, ()> {
        Box::pin(async move {
            let kind = task
                .clearance_type
                .as_deref()
                .ok_or_else(command_unavailable)?
                .to_owned();
            let now = now_on(&mut *connection).await?;
            require_clearance_completion_gates_on(
                connection,
                ClearanceGates {
                    actor,
                    clearance_type: &kind,
                    assignee_id: task.assignee_id.as_deref(),
                    status,
                    reason,
                    references,
                    now,
                },
            )
            .await?;
            // Retained order (`retirement-clearance.ts:19-22`): per
            // reference, the payroll-kind rule, then source access.
            for reference in references {
                if kind == "payroll"
                    && reference.kind != ClearanceReferenceKind::Payroll
                {
                    return Err(BusinessError::invalid(
                        "CLEARANCE_EVIDENCE",
                        "Final payroll must reference a payroll run.",
                    ));
                }
                match reference.kind {
                    ClearanceReferenceKind::Expense => {
                        expense_flow_access(connection, actor, &reference.id).await?
                    }
                    ClearanceReferenceKind::Payroll => {
                        let checker = self
                            .clearance_payroll_access
                            .as_ref()
                            .ok_or_else(command_unavailable)?;
                        checker
                            .require_payroll_run_access(connection, actor, &reference.id, now)
                            .await?
                    }
                    ClearanceReferenceKind::Journal => {
                        let checker = self
                            .clearance_journal_access
                            .as_ref()
                            .ok_or_else(command_unavailable)?;
                        checker
                            .require_journal_access(connection, actor, &reference.id, now)
                            .await?
                    }
                    ClearanceReferenceKind::Invoice => {
                        let checker = self
                            .clearance_invoice_access
                            .as_ref()
                            .ok_or_else(command_unavailable)?;
                        checker
                            .require_invoice_access(connection, actor, &reference.id, now)
                            .await?
                    }
                }
            }
            Ok(())
        })
    }

    fn bind_clearance_attachments<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a CalendarActor,
        task: &'a CalendarTaskView,
        attachment_set_ids: &'a [String],
        command_id: &'a str,
    ) -> CalendarTaskPortFuture<'a, ()> {
        Box::pin(async move {
            let binder = self
                .clearance_attachment_binder
                .as_ref()
                .ok_or_else(command_unavailable)?;
            let now = now_on(&mut *connection).await?;
            binder
                .bind_clearance_attachments(
                    connection,
                    actor,
                    task,
                    attachment_set_ids,
                    command_id,
                    now,
                )
                .await
        })
    }

    fn retirement_notice<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a CalendarActor,
        task: &'a CalendarTaskView,
        assignee_id: &'a str,
        new_version: i64,
        now: i64,
    ) -> CalendarTaskPortFuture<'a, ()> {
        Box::pin(async move {
            execute_retirement_notice(connection, actor, task, assignee_id, new_version, now).await
        })
    }

    fn reschedule_roster_shift<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a CalendarActor,
        shift: &'a CalendarShiftReschedule,
    ) -> CalendarTaskPortFuture<'a, CalendarCommandReceipt> {
        Box::pin(async move {
            let rescheduler = self
                .roster_shift_rescheduler
                .as_ref()
                .ok_or_else(command_unavailable)?;
            let now = now_on(&mut *connection).await?;
            rescheduler
                .reschedule_roster_shift(connection, actor, shift, now)
                .await
        })
    }
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::Connection as _;

    fn actor(permissions: &[&str]) -> CalendarActor {
        CalendarActor {
            company_id: "company-1".into(),
            user_id: "owner-1".into(),
            branch_id: None,
            department_id: None,
            permissions: permissions.iter().map(|value| (*value).to_owned()).collect(),
            ..Default::default()
        }
    }

    fn task(kind: &str) -> CalendarTaskView {
        CalendarTaskView {
            id: "task-1".into(),
            kind: "clearance".into(),
            status: "pending".into(),
            version: 3,
            privileged: false,
            assignee_id: Some("owner-1".into()),
            clearance_type: Some(kind.into()),
            title: "Exit interview".into(),
        }
    }

    #[test]
    fn clearance_permission_matches_retirement_work_map() {
        assert_eq!(clearance_permission("hr"), Some("people.manage"));
        assert_eq!(clearance_permission("directory"), Some("iam.directory.manage"));
        assert_eq!(clearance_permission("payroll"), Some("payroll.prepare"));
        assert_eq!(clearance_permission("finance"), Some("finance.write"));
        assert_eq!(clearance_permission("handover"), None);
        assert_eq!(clearance_permission("equipment"), None);
        assert_eq!(clearance_permission("unknown"), None);
    }

    #[test]
    fn can_complete_requires_assignee_permission_and_unscoped_company_kinds() {
        let hr_holder = actor(&["people.manage"]);
        assert!(can_complete_clearance("hr", Some("owner-1"), &hr_holder));
        assert!(!can_complete_clearance("hr", Some("other"), &hr_holder));
        assert!(!can_complete_clearance("hr", None, &hr_holder));
        // Unmapped kinds need no permission.
        assert!(can_complete_clearance("equipment", Some("owner-1"), &actor(&[])));
        // Payroll needs its permission and an unscoped context.
        let payroll = actor(&["payroll.prepare"]);
        assert!(can_complete_clearance("payroll", Some("owner-1"), &payroll));
        let mut scoped = actor(&["payroll.prepare"]);
        scoped.branch_id = Some("branch-1".into());
        assert!(!can_complete_clearance("payroll", Some("owner-1"), &scoped));
        assert!(!can_complete_clearance("payroll", Some("owner-1"), &actor(&[])));
        // A header actor (empty snapshot, no fallback roles for these
        // permissions) completes nothing.
        assert!(!can_complete_clearance("hr", Some("owner-1"), &actor(&[])));
    }

    #[test]
    fn preparation_permission_matches_retained_derivation() {
        let row = |kind: Option<&str>, privileged: bool| PreparationTaskRow {
            case_id: None,
            clearance_type: kind.map(str::to_owned),
            privileged,
        };
        let people_manage = actor(&["people.manage"]);
        let organization = actor(&["organization.manage"]);
        let directory = actor(&["iam.directory.manage"]);
        let none = actor(&["unrelated.permission"]);
        // Clearance kinds: plan + people.manage shortcuts; complete
        // always resolves through the retained kind map.
        assert_eq!(
            preparation_permission(&people_manage, false, &row(Some("directory"), false)),
            Some("people.manage")
        );
        assert_eq!(
            preparation_permission(&people_manage, true, &row(Some("directory"), false)),
            Some("iam.directory.manage")
        );
        assert_eq!(
            preparation_permission(&none, false, &row(Some("hr"), false)),
            Some("people.manage")
        );
        assert_eq!(
            preparation_permission(&none, true, &row(Some("payroll"), false)),
            Some("payroll.prepare")
        );
        assert_eq!(
            preparation_permission(&none, false, &row(Some("finance"), true)),
            Some("finance.write")
        );
        // Unmapped kinds need no permission (plan still shortcuts).
        assert_eq!(
            preparation_permission(&people_manage, false, &row(Some("handover"), false)),
            Some("people.manage")
        );
        assert_eq!(
            preparation_permission(&none, true, &row(Some("handover"), false)),
            None
        );
        assert_eq!(
            preparation_permission(&none, false, &row(Some("equipment"), false)),
            None
        );
        // Kindless tasks: privileged wins; plan without
        // organization.manage takes the directory permission; plan
        // with it takes organization.manage; complete takes the
        // directory permission only when held.
        assert_eq!(
            preparation_permission(&organization, false, &row(None, true)),
            Some("iam.directory.manage")
        );
        assert_eq!(
            preparation_permission(&none, false, &row(None, true)),
            Some("iam.directory.manage")
        );
        assert_eq!(
            preparation_permission(&none, false, &row(None, false)),
            Some("iam.directory.manage")
        );
        assert_eq!(
            preparation_permission(&organization, false, &row(None, false)),
            Some("organization.manage")
        );
        assert_eq!(
            preparation_permission(&directory, true, &row(None, false)),
            Some("iam.directory.manage")
        );
        assert_eq!(preparation_permission(&none, true, &row(None, false)), None);
        assert_eq!(
            preparation_permission(&none, true, &row(None, true)),
            Some("iam.directory.manage")
        );
    }

    #[test]
    fn plan_authority_pins_retained_error() {
        assert!(plan_authority(&actor(&["people.manage"]), "finance").is_ok());
        assert!(plan_authority(&actor(&["finance.write"]), "finance").is_ok());
        // people.manage does not stand in for an unmapped kind check
        // beyond itself; directory needs its own permission.
        let error = plan_authority(&actor(&["finance.write"]), "directory").unwrap_err();
        assert_eq!(error.code, "CLEARANCE_AUTHORITY");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(
            error.message,
            "HR or the responsible department must assign this task."
        );
    }

    #[test]
    fn reason_and_evidence_gates_pin_retained_errors() {
        let references = vec![ClearanceReference {
            kind: ClearanceReferenceKind::Expense,
            id: "exp-1".into(),
        }];
        let short = reason_and_evidence_gates(
            "hr",
            TaskCompletionStatus::Completed,
            " no ",
            &references,
        )
        .unwrap_err();
        assert_eq!(short.code, "CLEARANCE_REASON");
        let missing = reason_and_evidence_gates(
            "payroll",
            TaskCompletionStatus::Completed,
            "Reviewed the run",
            &[],
        )
        .unwrap_err();
        assert_eq!(missing.code, "CLEARANCE_EVIDENCE");
        assert!(
            reason_and_evidence_gates(
                "payroll",
                TaskCompletionStatus::NotRequired,
                "Reviewed the run",
                &[],
            )
            .is_ok()
        );
        assert!(
            reason_and_evidence_gates(
                "payroll",
                TaskCompletionStatus::Completed,
                "Reviewed the run",
                &references,
            )
            .is_ok()
        );
    }

    #[test]
    fn attachment_binder_defaults_unbound_and_builder_binds() {
        struct StubBinder;
        impl ClearanceAttachmentBinder for StubBinder {
            fn bind_clearance_attachments<'a>(
                &'a self,
                _connection: &'a mut PgConnection,
                _actor: &'a CalendarActor,
                _task: &'a CalendarTaskView,
                _attachment_set_ids: &'a [String],
                _command_id: &'a str,
                _now: i64,
            ) -> CalendarTaskPortFuture<'a, ()> {
                Box::pin(async move { Ok(()) })
            }
        }
        let unbound = CollaborationTaskPorts::default();
        assert!(unbound.clearance_attachment_binder.is_none());
        let bound = unbound.with_clearance_attachment_binder(Arc::new(StubBinder));
        assert!(bound.clearance_attachment_binder.is_some());
    }

    #[test]
    fn roster_rescheduler_defaults_unbound_and_builder_binds() {
        struct StubRescheduler;
        impl RosterShiftRescheduler for StubRescheduler {
            fn reschedule_roster_shift<'a>(
                &'a self,
                _connection: &'a mut PgConnection,
                _actor: &'a CalendarActor,
                _shift: &'a CalendarShiftReschedule,
                _now: i64,
            ) -> CalendarTaskPortFuture<'a, CalendarCommandReceipt> {
                Box::pin(async move {
                    Ok(CalendarCommandReceipt {
                        id: "shift-1".into(),
                        version: 2,
                        status: "active".into(),
                        warnings: Vec::new(),
                    })
                })
            }
        }
        let unbound = CollaborationTaskPorts::default();
        assert!(unbound.roster_shift_rescheduler.is_none());
        let bound = unbound.with_roster_shift_rescheduler(Arc::new(StubRescheduler));
        assert!(bound.roster_shift_rescheduler.is_some());
    }

    #[test]
    fn payroll_access_defaults_unbound_and_builder_binds() {
        struct StubChecker;
        impl ClearancePayrollAccess for StubChecker {
            fn require_payroll_run_access<'a>(
                &'a self,
                _connection: &'a mut PgConnection,
                _actor: &'a CalendarActor,
                _run_id: &'a str,
                _now: i64,
            ) -> CalendarTaskPortFuture<'a, ()> {
                Box::pin(async move { Ok(()) })
            }
        }
        let unbound = CollaborationTaskPorts::default();
        assert!(unbound.clearance_payroll_access.is_none());
        let bound = unbound.with_clearance_payroll_access(Arc::new(StubChecker));
        assert!(bound.clearance_payroll_access.is_some());
    }

    #[test]
    fn journal_access_defaults_unbound_and_builder_binds() {
        struct StubChecker;
        impl ClearanceJournalAccess for StubChecker {
            fn require_journal_access<'a>(
                &'a self,
                _connection: &'a mut PgConnection,
                _actor: &'a CalendarActor,
                _journal_id: &'a str,
                _now: i64,
            ) -> CalendarTaskPortFuture<'a, ()> {
                Box::pin(async move { Ok(()) })
            }
        }
        let unbound = CollaborationTaskPorts::default();
        assert!(unbound.clearance_journal_access.is_none());
        let bound = unbound.with_clearance_journal_access(Arc::new(StubChecker));
        assert!(bound.clearance_journal_access.is_some());
    }

    #[test]
    fn invoice_access_defaults_unbound_and_builder_binds() {
        struct StubChecker;
        impl ClearanceInvoiceAccess for StubChecker {
            fn require_invoice_access<'a>(
                &'a self,
                _connection: &'a mut PgConnection,
                _actor: &'a CalendarActor,
                _invoice_id: &'a str,
                _now: i64,
            ) -> CalendarTaskPortFuture<'a, ()> {
                Box::pin(async move { Ok(()) })
            }
        }
        let unbound = CollaborationTaskPorts::default();
        assert!(unbound.clearance_invoice_access.is_none());
        let bound = unbound.with_clearance_invoice_access(Arc::new(StubChecker));
        assert!(bound.clearance_invoice_access.is_some());
    }

    #[test]
    fn numbered_placeholders_are_sequential() {
        assert_eq!(numbered("a=? AND b=?::text AND c=?"), "a=$1 AND b=$2::text AND c=$3");
        assert_eq!(numbered("plain"), "plain");
    }

    /// PG-gated port exercise on a minimal schema (eligible-owner
    /// plan, notice insert, expense existence). Early-returns when
    /// `ERPX_TEST_ADMIN_URL` is unset (env-unset unit runs).
    #[tokio::test]
    async fn pg_gated_ports_run_on_minimal_schema() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(1, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            sqlx::raw_sql(sqlx::AssertSqlSafe(
                "CREATE TABLE assignments(id text PRIMARY KEY,company_id text,user_id text,role text,scope_kind text);\
                 CREATE FUNCTION iam_assignment_active(text,bigint) RETURNS boolean LANGUAGE sql AS $$SELECT true$$;\
                 CREATE FUNCTION iam_role_allows(text,text,text) RETURNS boolean LANGUAGE sql AS $$SELECT true$$;\
                 CREATE TABLE staff_notifications(id text PRIMARY KEY,company_id text,user_id text,record_type text,record_id text,record_version bigint,message text,created_at bigint);\
                 CREATE TABLE finance_expenses(id text PRIMARY KEY,company_id text,claimant_user_id text,created_by text,prepared_by text,approved_by text,branch_id text,department_id text);\
                 INSERT INTO assignments VALUES('a1','company-1','owner-1','hr_admin','holding');\
                 INSERT INTO finance_expenses VALUES('exp-1','company-1','someone',NULL,NULL,NULL,NULL,NULL)",
            ))
            .execute(&mut *connection)
            .await
            .unwrap();

            let ports = CollaborationTaskPorts::default();
            let hr_actor = actor(&["people.manage"]);
            let view = task("hr");

            // Roster reschedule fails closed while no rescheduler
            // is bound (composition binds the people-payroll engine).
            let shift = CalendarShiftReschedule {
                id: "shift-1".into(),
                expected_version: 1,
                date: "2026-01-27".into(),
                start_time: "09:00".into(),
                end_time: "17:00".into(),
                reason: "Coverage change".into(),
            };
            let error = ports
                .reschedule_roster_shift(&mut *connection, &hr_actor, &shift)
                .await
                .unwrap_err();
            assert_eq!(error.code, "CALENDAR_COMMAND_UNAVAILABLE");

            // Plan: eligible assignee passes; ineligible fails 422.
            ports
                .clearance_plan(&mut *connection, &hr_actor, &view, Some("owner-1"))
                .await
                .unwrap();
            let error = ports
                .clearance_plan(&mut *connection, &hr_actor, &view, Some("ghost"))
                .await
                .unwrap_err();
            assert_eq!(error.code, "CLEARANCE_ASSIGNEE");

            // Notice executes the notification planner in a
            // serializable unit.
            let mut tx = connection
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            ports
                .retirement_notice(&mut *tx, &hr_actor, &view, "owner-1", 4, 1_700_000_000_000)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            let notice_id: String = sqlx::query_scalar(
                "SELECT id FROM staff_notifications WHERE record_id='task-1'",
            )
            .fetch_one(&mut *connection)
            .await
            .unwrap();
            assert_eq!(notice_id, "ntf-task-1-assignment-4-owner-1");

            // Completion: expense reference resolves for a
            // people.manage reviewer; a payroll reference fails
            // closed (no expiry fact on this actor).
            let expense_refs = vec![ClearanceReference {
                kind: ClearanceReferenceKind::Expense,
                id: "exp-1".into(),
            }];
            ports
                .clearance_completion(
                    &mut *connection,
                    &hr_actor,
                    &view,
                    TaskCompletionStatus::Completed,
                    "Reviewed the expense",
                    &expense_refs,
                )
                .await
                .unwrap();
            let payroll_refs = vec![ClearanceReference {
                kind: ClearanceReferenceKind::Payroll,
                id: "run-1".into(),
            }];
            let error = ports
                .clearance_completion(
                    &mut *connection,
                    &hr_actor,
                    &view,
                    TaskCompletionStatus::Completed,
                    "Reviewed the run",
                    &payroll_refs,
                )
                .await
                .unwrap_err();
            assert_eq!(error.code, "CALENDAR_COMMAND_UNAVAILABLE");
        })
        .await;
    }
}
