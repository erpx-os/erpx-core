//! Workflow-owned legacy approval initialization write: exact Rust
//! port of the retained `initializeLegacyApproval` batch
//! (`workflow/application/approvals.ts` + the Wave3 statement
//! registry), on the caller's already-open connection.
//!
//! Census (write batch, in retained order, one savepoint-guarded
//! unit): route-blocked exits before any write; then guards —
//! `legacy-route` (instance still blocked at the proven version
//! with no steps), `legacy-record` (record still at the pending
//! state/version), staff guard for the requester, one snapshot
//! assertion per route check, and per step a staff guard plus a
//! role guard for `hr_admin`/`holding_owner` steps — then step
//! inserts (`wf_initializelegacyapproval`), the instance stamp
//! (`wf_initializelegacyapproval2`: pending + scope +
//! `blocked_reason=NULL` + version+1), the record scope stamp
//! (people-payroll `pp_approval_scope_*`: branch/department +
//! version+1; leave stamps `""` for a null branch, retained
//! quirk), the initialize decision, audit and outbox rows, the
//! first-step notification, and command-assertion cleanup. A
//! constraint/unique-class failure (guard denial or concurrent
//! init winning the race) rolls back to the savepoint and re-reads
//! the instance: initialized re-reads map to `AlreadyInitialized`,
//! anything else propagates — mirroring the retained
//! catch-and-re-read exit.
//!
//! Contract shape (field-identical to people-payroll's
//! `legacy_approval_init` request/outcome, which this crate must
//! not depend on): composition maps its
//! `LegacyApprovalInitRequest` 1:1 into
//! [`WorkflowLegacyApprovalInitRequest`], computes the route via
//! the people-payroll/organization route owners (this crate has no
//! owner-crate dependencies, so route computation stays
//! composition-side exactly as the retained `ports.requestRoute`
//! split), fetches guard conditions from the owner registries
//! (the same texts `approval_open_guards` binds), and supplies the
//! notification id. `expense_created_by`/`expense_prepared_by`
//! ride along for the 1:1 mapping; the route already consumed
//! them composition-side. The route-blocked report event
//! (`approval_route_blocked`) is likewise composition-side: this
//! fn returns the outcome and writes nothing on that exit.
use crate::domain::read_fragments::fragment;
use crate::domain::workflow_wave3::{
    WF_INITIALIZELEGACYAPPROVAL, WF_INITIALIZELEGACYAPPROVAL2, WF_INITIALIZELEGACYAPPROVAL4,
    WF_INITIALIZELEGACYAPPROVAL5, WF_INITIALIZELEGACYAPPROVAL6, WorkflowWave3Statement,
    assertion_statement, plan,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::{PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// Field-identical mirror of people-payroll's
/// `LegacyApprovalInitRequest` (composition maps 1:1; no dependency
/// in either direction).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowLegacyApprovalInitRequest {
    pub instance_id: String,
    pub record_type: String,
    pub record_id: String,
    pub company_id: String,
    pub requester_user_id: String,
    pub instance_version: i64,
    pub pending_state: String,
    pub record_version: i64,
    pub expense_created_by: Option<String>,
    pub expense_prepared_by: Option<String>,
}

/// Field-identical mirror of people-payroll's
/// `LegacyApprovalInitOutcome`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkflowLegacyApprovalInitOutcome {
    Initialized,
    AlreadyInitialized,
    RouteBlocked { blocked_reason: String },
}

/// One route-computation snapshot check (`guard18` descriptor):
/// condition SQL with `?` binds plus ordered args.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LegacyRouteCheck {
    pub query: String,
    pub args: Vec<Value>,
}

/// One routed step as the legacy batch consumes it: approver and
/// authority only (the legacy step insert carries neither pool nor
/// snapshot columns, unlike `openApproval`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LegacyApprovalRouteStep {
    pub user_id: String,
    pub authority: String,
}

/// Route computation result supplied by composition (retained
/// `ports.requestRoute`): scope, snapshot checks, ordered steps,
/// or the blocked verdict that exits before any write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LegacyApprovalRoute {
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub blocked_reason: Option<String>,
    pub checks: Vec<LegacyRouteCheck>,
    pub steps: Vec<LegacyApprovalRouteStep>,
}

/// Guard condition texts fetched from the owner registries
/// (identity staff / scoped-role), the same texts
/// `approval_open_guards` binds for opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LegacyApprovalGuardConditions {
    /// Staff guard condition (binds: user, company, user, company,
    /// now, now).
    pub staff: String,
    /// Role guard condition (binds: approver, company, permission,
    /// now, now, authority, branch, department).
    pub role: String,
}

/// Retained role permission mapping (`roleGuard`): department and
/// named reviewers exercise the people-manager permission.
fn guard_permission(authority: &str) -> &str {
    if authority == "department" || authority == "named" {
        "people_manager"
    } else {
        authority
    }
}

fn number(value: i64) -> Value {
    Value::Number(value.into())
}

fn optional(value: &Option<String>) -> Value {
    match value {
        Some(text) => Value::String(text.clone()),
        None => Value::Null,
    }
}

fn assertion(
    key: &str,
    step: String,
    condition: &str,
    args: Vec<Value>,
) -> Result<WorkflowWave3Statement, BusinessError> {
    assertion_statement(key, &step, condition, args)
}

/// `legacy-route` guard condition: `${approvalInstanceStatePrefix}blocked') AND ${noApprovalStepExistsPrefix} WHERE instance_id=?)`
/// over the native fragment contract (binds: instance id, version,
/// instance id).
fn legacy_route_condition() -> String {
    let prefix = fragment("approvalInstanceStatePrefix").expect("approval fragment must exist");
    let no_steps = fragment("noApprovalStepExists").expect("approval fragment must exist");
    format!("{prefix}blocked') AND {no_steps} WHERE instance_id=?)")
}

/// `legacy-record` guard condition via the shared table-exists
/// fragment and the retained closed record mapping (binds: record
/// id, company, pending state, record version).
fn legacy_record_condition(record_type: &str) -> String {
    let (table, column) = match record_type {
        "leave" | "leave_cancellation" => ("leave_requests", "state"),
        "overtime" => ("overtime_requests", "state"),
        "task" => ("staff_tasks", "state"),
        _ => ("finance_expenses", "status"),
    };
    let template = fragment("tableExistsGuard").expect("approval fragment must exist");
    // The fragment is an open EXISTS head; close it here so the
    // planner's parenthesized CASE WHEN stays balanced (the TS
    // assertion render closes the same head at its template
    // boundary — identical SQL semantics).
    format!(
        "{})",
        template.replace("{table}", table).replace(
            "{tail}",
            &format!("id=? AND company_id=? AND {column}=? AND version=?"),
        )
    )
}

/// Record scope stamp (people-payroll `pp_approval_scope_*`
/// registered statements, verbatim SQL and bind order: branch,
/// department, now, record id). The retained leave arm stamps
/// `""` for a null route branch.
fn record_scope_statement(
    record_type: &str,
    branch: &Option<String>,
    department: &Option<String>,
    now: i64,
    record_id: &str,
) -> WorkflowWave3Statement {
    let (sql, branch_value) = if record_type == "leave" {
        (
            "UPDATE leave_requests SET branch_id=?,department_id=?,version=version+1,updated_at=? WHERE id=?",
            Value::String(branch.clone().unwrap_or_default()),
        )
    } else {
        (
            "UPDATE finance_expenses SET branch_id=?,department_id=?,version=version+1,updated_at=? WHERE id=?",
            optional(branch),
        )
    };
    WorkflowWave3Statement {
        sql: sql.to_owned(),
        values: vec![
            branch_value,
            optional(department),
            number(now),
            Value::String(record_id.to_owned()),
        ],
    }
}

fn notification_statement(
    notification_id: &str,
    request: &WorkflowLegacyApprovalInitRequest,
    route: &LegacyApprovalRoute,
    now: i64,
) -> WorkflowWave3Statement {
    WorkflowWave3Statement {
        sql: "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) VALUES(?,?,?,?,?,?,?,?) ON CONFLICT DO NOTHING".to_owned(),
        values: vec![
            Value::String(notification_id.to_owned()),
            Value::String(request.company_id.clone()),
            Value::String(route.steps[0].user_id.clone()),
            Value::String(request.record_type.clone()),
            Value::String(request.record_id.clone()),
            number(request.instance_version),
            Value::String("Request approval needs your decision".to_owned()),
            number(now),
        ],
    }
}

/// Outbox payload with the retained key order (`id, state,
/// companyId, branchId, departmentId, version`).
fn outbox_payload(
    request: &WorkflowLegacyApprovalInitRequest,
    route: &LegacyApprovalRoute,
) -> String {
    fn text(value: &Option<String>) -> String {
        match value {
            Some(text) => serde_json::to_string(text).unwrap_or_else(|_| "\"\"".to_owned()),
            None => "null".to_owned(),
        }
    }
    format!(
        "{{\"id\":{},\"state\":{},\"companyId\":{},\"branchId\":{},\"departmentId\":{},\"version\":{}}}",
        serde_json::to_string(&request.record_id).unwrap_or_else(|_| "\"\"".to_owned()),
        serde_json::to_string(&request.pending_state).unwrap_or_else(|_| "\"\"".to_owned()),
        serde_json::to_string(&request.company_id).unwrap_or_else(|_| "\"\"".to_owned()),
        text(&route.branch_id),
        text(&route.department_id),
        request.record_version + 1,
    )
}

/// The retained init batch in exact statement order. Pure
/// planning: guards first (route, record, requester staff, route
/// snapshot checks, per-step staff/role), then step inserts,
/// instance stamp, record scope stamp, decision, audit, outbox,
/// notification, and assertion cleanup.
fn plan_init_batch(
    request: &WorkflowLegacyApprovalInitRequest,
    route: &LegacyApprovalRoute,
    conditions: &LegacyApprovalGuardConditions,
    now: i64,
    notification_id: &str,
) -> Result<Vec<WorkflowWave3Statement>, BusinessError> {
    let key = format!("initialize-{}", request.instance_id);
    let mut statements = Vec::new();
    statements.push(assertion(
        &key,
        "legacy-route".to_owned(),
        &legacy_route_condition(),
        vec![
            Value::String(request.instance_id.clone()),
            number(request.instance_version),
            Value::String(request.instance_id.clone()),
        ],
    )?);
    statements.push(assertion(
        &key,
        "legacy-record".to_owned(),
        &legacy_record_condition(&request.record_type),
        vec![
            Value::String(request.record_id.clone()),
            Value::String(request.company_id.clone()),
            Value::String(request.pending_state.clone()),
            number(request.record_version),
        ],
    )?);
    let staff_args = |user_id: &str| {
        vec![
            Value::String(user_id.to_owned()),
            Value::String(request.company_id.clone()),
            Value::String(user_id.to_owned()),
            Value::String(request.company_id.clone()),
            number(now),
            number(now),
        ]
    };
    statements.push(assertion(
        &key,
        "legacy-requester".to_owned(),
        &conditions.staff,
        staff_args(&request.requester_user_id),
    )?);
    for (index, check) in route.checks.iter().enumerate() {
        statements.push(assertion(
            &key,
            format!("legacy-snapshot-{index}"),
            &check.query,
            check.args.clone(),
        )?);
    }
    for (ordinal, step) in route.steps.iter().enumerate() {
        statements.push(assertion(
            &key,
            format!("eligible-{ordinal}"),
            &conditions.staff,
            staff_args(&step.user_id),
        )?);
        if step.authority == "hr_admin" || step.authority == "holding_owner" {
            statements.push(assertion(
                &key,
                format!("legacy-role-{ordinal}"),
                &conditions.role,
                vec![
                    Value::String(step.user_id.clone()),
                    Value::String(request.company_id.clone()),
                    Value::String(guard_permission(&step.authority).to_owned()),
                    number(now),
                    number(now),
                    Value::String(step.authority.clone()),
                    optional(&route.branch_id),
                    optional(&route.department_id),
                ],
            )?);
        }
    }
    for (ordinal, step) in route.steps.iter().enumerate() {
        statements.push(plan(
            WF_INITIALIZELEGACYAPPROVAL,
            vec![
                Value::String(format!("{}-{ordinal}", request.instance_id)),
                Value::String(request.instance_id.clone()),
                number(ordinal as i64),
                Value::String(step.user_id.clone()),
                Value::String(step.authority.clone()),
            ],
        )?);
    }
    statements.push(plan(
        WF_INITIALIZELEGACYAPPROVAL2,
        vec![
            optional(&route.branch_id),
            optional(&route.department_id),
            number(now),
            Value::String(request.instance_id.clone()),
        ],
    )?);
    statements.push(record_scope_statement(
        &request.record_type,
        &route.branch_id,
        &route.department_id,
        now,
        &request.record_id,
    ));
    statements.push(plan(
        WF_INITIALIZELEGACYAPPROVAL4,
        vec![
            Value::String(key.clone()),
            Value::String(request.instance_id.clone()),
            number(request.record_version),
            Value::String(key.clone()),
            number(now),
        ],
    )?);
    statements.push(plan(
        WF_INITIALIZELEGACYAPPROVAL5,
        vec![
            Value::String(key.clone()),
            Value::String(key.clone()),
            Value::String("system".to_owned()),
            Value::String("system".to_owned()),
            Value::String("approval.initialize".to_owned()),
            Value::String(request.record_type.clone()),
            Value::String(request.record_id.clone()),
            number(request.record_version + 1),
            Value::String("Initialize route; no historical approval inferred".to_owned()),
            number(now),
        ],
    )?);
    statements.push(plan(
        WF_INITIALIZELEGACYAPPROVAL6,
        vec![
            Value::String(key.clone()),
            Value::String(key.clone()),
            Value::String(format!("{}.approval.initialize", request.record_type)),
            Value::String(request.record_type.clone()),
            Value::String(request.record_id.clone()),
            number(request.record_version + 1),
            Value::String(outbox_payload(request, route)),
            number(now),
        ],
    )?);
    statements.push(notification_statement(notification_id, request, route, now));
    statements.push(WorkflowWave3Statement {
        sql: "DELETE FROM command_assertions WHERE command_id=?".to_owned(),
        values: vec![Value::String(key)],
    });
    Ok(statements)
}

/// Execute staged statements on the caller's connection in order,
/// renumbering `?` binds to `$n` (the composition executor shape
/// from `approval_open_guards`).
async fn execute_statements(
    connection: &mut PgConnection,
    statements: &[WorkflowWave3Statement],
) -> Result<(), Error> {
    for statement in statements {
        let mut index = 0usize;
        let sql = statement
            .sql
            .chars()
            .map(|ch| {
                if ch == '?' {
                    index += 1;
                    format!("${index}")
                } else {
                    ch.to_string()
                }
            })
            .collect::<String>();
        let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
        for value in &statement.values {
            query = match value {
                Value::String(text) => query.bind(text.clone()),
                Value::Number(number) => {
                    let integer = number
                        .as_i64()
                        .or_else(|| {
                            number
                                .as_u64()
                                .and_then(|unsigned| i64::try_from(unsigned).ok())
                        })
                        .ok_or_else(|| {
                            Error::Business(BusinessError::invalid(
                                "LEGACY_APPROVAL_INIT_INVALID",
                                "Guard binds must be exact integers.",
                            ))
                        })?;
                    query.bind(integer)
                }
                Value::Bool(flag) => query.bind(*flag),
                Value::Null => query.bind(Option::<String>::None),
                Value::Array(_) | Value::Object(_) => {
                    return Err(Error::Business(BusinessError::invalid(
                        "LEGACY_APPROVAL_INIT_INVALID",
                        "Guard binds must be scalars.",
                    )));
                }
            };
        }
        query.execute(&mut *connection).await?;
    }
    Ok(())
}

/// Retained catch classification (`/constraint|UNIQUE/i` on the PG
/// error): unique violations and guard check violations (23514,
/// the `command_assertions` ok-check) count as init races.
fn is_constraint_race(error: &Error) -> bool {
    match error {
        // Sanitized persistence errors retain the SQLSTATE: unique
        // violations (23505) and guard check violations (23514,
        // the command_assertions ok-check) are the retained
        // /constraint|UNIQUE/i race class.
        Error::Persistence(persistence) => {
            matches!(persistence.sql_state(), Some("23505" | "23514"))
        }
        _ => false,
    }
}

/// Re-read the latest instance state/steps after a race rollback:
/// the retained swallow returns the re-read current instance, so
/// `AlreadyInitialized` requires the re-read to prove the trigger
/// no longer holds.
async fn reread_initialized(
    connection: &mut PgConnection,
    instance_id: &str,
) -> Result<bool, Error> {
    let row = sqlx::query(
        "SELECT state FROM approval_instances WHERE id = $1 ORDER BY insertion_order DESC LIMIT 1",
    )
    .bind(instance_id)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(row) = row else {
        return Ok(false);
    };
    let state: String = row.try_get("state")?;
    if state != "blocked" {
        return Ok(true);
    }
    let has_steps = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM approval_steps WHERE instance_id = $1)",
    )
    .bind(instance_id)
    .fetch_one(&mut *connection)
    .await?;
    Ok(has_steps)
}

/// Execute the retained legacy initialization write for one
/// detected request, mirroring `initializeLegacyApproval`'s batch
/// and exits exactly:
///
/// - route `blocked_reason` present -> [`RouteBlocked`], no writes
///   (composition emits the retained route-blocked report);
/// - otherwise the guard/effect batch runs inside a savepoint on
///   the caller's connection (which must be in a transaction, as
///   for every owner read/write here): success ->
///   [`Initialized`]; a constraint/unique-class failure rolls back
///   to the savepoint and re-reads — initialized proofs map to
///   [`AlreadyInitialized`], everything else propagates unchanged.
///
/// `now` is the caller's clock reading (retained `ports.clock.now()`
/// at batch assembly); `notification_id` is the caller-minted
/// staff-notification id (retained `identifiers.next()`).
pub async fn initialize_legacy_approval(
    connection: &mut PgConnection,
    request: &WorkflowLegacyApprovalInitRequest,
    route: &LegacyApprovalRoute,
    conditions: &LegacyApprovalGuardConditions,
    now: i64,
    notification_id: &str,
) -> Result<WorkflowLegacyApprovalInitOutcome, Error> {
    if matches!(
        request.record_type.as_str(),
        "task" | "overtime" | "leave_cancellation" | "legal"
    ) {
        return Ok(WorkflowLegacyApprovalInitOutcome::AlreadyInitialized);
    }
    if reread_initialized(connection, &request.instance_id).await? {
        return Ok(WorkflowLegacyApprovalInitOutcome::AlreadyInitialized);
    }
    if let Some(blocked_reason) = &route.blocked_reason {
        return Ok(WorkflowLegacyApprovalInitOutcome::RouteBlocked {
            blocked_reason: blocked_reason.clone(),
        });
    }
    if route.steps.is_empty() {
        return Err(BusinessError::invalid(
            "LEGACY_APPROVAL_ROUTE_INVALID",
            "The legacy approval route has no steps.",
        )
        .into());
    }
    let statements = plan_init_batch(request, route, conditions, now, notification_id)?;
    sqlx::query("SAVEPOINT legacy_approval_init")
        .execute(&mut *connection)
        .await?;
    match execute_statements(connection, &statements).await {
        Ok(()) => {
            sqlx::query("RELEASE SAVEPOINT legacy_approval_init")
                .execute(&mut *connection)
                .await?;
            Ok(WorkflowLegacyApprovalInitOutcome::Initialized)
        }
        Err(error) => {
            let raced = is_constraint_race(&error);
            let _ = sqlx::query("ROLLBACK TO SAVEPOINT legacy_approval_init")
                .execute(&mut *connection)
                .await;
            let _ = sqlx::query("RELEASE SAVEPOINT legacy_approval_init")
                .execute(&mut *connection)
                .await;
            if raced && reread_initialized(connection, &request.instance_id).await? {
                Ok(WorkflowLegacyApprovalInitOutcome::AlreadyInitialized)
            } else {
                Err(error)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conditions() -> LegacyApprovalGuardConditions {
        LegacyApprovalGuardConditions {
            staff: "EXISTS(SELECT 1 FROM hr_people WHERE user_id=? AND company_id=?) AND ?::text IS NOT NULL AND ?::text IS NOT NULL AND ?::bigint IS NOT NULL AND ?::bigint IS NOT NULL".into(),
            role: "?::text IS NOT NULL AND ?::text IS NOT NULL AND ? IN ('people_manager','hr_admin','holding_owner') AND ?::bigint IS NOT NULL AND ?::bigint IS NOT NULL AND ?::text IS NOT NULL AND (?::text IS NULL OR TRUE) AND (?::text IS NULL OR TRUE)".into(),
        }
    }

    fn expense_request() -> WorkflowLegacyApprovalInitRequest {
        WorkflowLegacyApprovalInitRequest {
            instance_id: "inst-legacy".into(),
            record_type: "expense".into(),
            record_id: "expense-legacy".into(),
            company_id: "company".into(),
            requester_user_id: "requester-1".into(),
            instance_version: 3,
            pending_state: "in_review".into(),
            record_version: 7,
            expense_created_by: Some("creator-x".into()),
            expense_prepared_by: Some("preparer-x".into()),
        }
    }

    fn route() -> LegacyApprovalRoute {
        LegacyApprovalRoute {
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
            blocked_reason: None,
            checks: vec![LegacyRouteCheck {
                query: "TRUE".into(),
                args: vec![],
            }],
            steps: vec![LegacyApprovalRouteStep {
                user_id: "approver-1".into(),
                authority: "named".into(),
            }],
        }
    }

    #[test]
    fn planned_batch_order_and_guard_conditions_match_retained() {
        let statements =
            plan_init_batch(&expense_request(), &route(), &conditions(), 42, "notif-1").unwrap();
        // guards: legacy-route, legacy-record, legacy-requester,
        // legacy-snapshot-0, eligible-0; then step insert, instance
        // stamp, record stamp, decision, audit, outbox,
        // notification, clear.
        assert_eq!(statements.len(), 13);
        assert!(
            statements[0]
                .sql
                .contains("state='blocked') AND NOT EXISTS(SELECT 1 FROM approval_steps")
        );
        assert!(statements[1].sql.contains(
            "FROM finance_expenses WHERE id=? AND company_id=? AND status=? AND version=?"
        ));
        assert!(statements[5].sql.starts_with(
            "INSERT INTO approval_steps(id,instance_id,ordinal,approver_user_id,authority)"
        ));
        assert_eq!(
            statements[5].values[0],
            Value::String("inst-legacy-0".into())
        );
        assert!(
            statements[6]
                .sql
                .starts_with("UPDATE approval_instances SET state='pending'")
        );
        assert!(
            statements[7]
                .sql
                .starts_with("UPDATE finance_expenses SET branch_id=?")
        );
        assert_eq!(
            statements[9].values[8],
            Value::String("Initialize route; no historical approval inferred".into())
        );
        // Outbox payload: exact retained key order and values.
        assert_eq!(
            statements[10].values[6],
            Value::String(
                "{\"id\":\"expense-legacy\",\"state\":\"in_review\",\"companyId\":\"company\",\"branchId\":\"branch-1\",\"departmentId\":\"dept-1\",\"version\":8}"
                    .into()
            )
        );
        assert_eq!(
            statements[11].values[6],
            Value::String("Request approval needs your decision".into())
        );
        assert_eq!(
            statements[12].sql,
            "DELETE FROM command_assertions WHERE command_id=?"
        );
    }

    #[test]
    fn leave_record_stamp_uses_empty_branch_for_null_scope() {
        let mut request = expense_request();
        request.record_type = "leave".into();
        request.record_id = "leave-legacy".into();
        request.pending_state = "pending_approval".into();
        let mut leave_route = route();
        leave_route.branch_id = None;
        let statements =
            plan_init_batch(&request, &leave_route, &conditions(), 42, "notif-1").unwrap();
        assert!(
            statements[7]
                .sql
                .starts_with("UPDATE leave_requests SET branch_id=?")
        );
        // Retained quirk: leave stamps "" for a null branch.
        assert_eq!(statements[7].values[0], Value::String(String::new()));
        // Guard17 maps leave to leave_requests/state.
        assert!(
            statements[1].sql.contains(
                "FROM leave_requests WHERE id=? AND company_id=? AND state=? AND version=?"
            )
        );
    }

    async fn setup(pool: &erpx_platform_runtime_server::public::postgres::DatabasePool) {
        use erpx_platform_runtime_server::public::postgres::{
            MigrationTrack, load_migrations, migrate_database,
        };
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(&root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,branch_id) VALUES \
             ('company','company','main-company','Company','company',NULL),\
             ('branch-1','branch','main','Main branch','company','branch-1'),\
             ('dept-1','department','ops','Operations','company','branch-1');\
             INSERT INTO employees(id,company_id,branch_id,display_name,created_at) VALUES \
             ('emp-1','company','branch-1','Employee One',1);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('p-1','requester-1','company','Requester One','TH','active',1,'system',0,0),\
             ('p-2','approver-1','company','Approver One','TH','active',1,'system',0,0);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,manager_person_id,job_title,currency,version,created_by,created_at,updated_at) VALUES \
             ('e-1','p-1','company',NULL,NULL,'employee','salaried','active','2020-01-01',NULL,NULL,'Finance','THB',1,'system',0,0),\
             ('e-2','p-2','company',NULL,NULL,'employee','salaried','active','2020-01-01',NULL,NULL,'Finance','THB',1,'system',0,0);\
             INSERT INTO finance_expenses(id,company_id,created_by,prepared_by,status,version,created_at,updated_at,claimant_user_id,business_purpose,workflow_version,workflow_stage,accounting_json) VALUES \
             ('expense-legacy','company','creator-x','preparer-x','in_review',7,1,1,'creator-x','Team reference books',1,'department_approval','{}'),\
             ('expense-legacy2','company','creator-x',NULL,'in_review',2,1,1,'creator-x','Team reference books',1,'department_approval','{}');\
             INSERT INTO leave_requests(id,number,employee_id,person_id,engagement_id,company_id,branch_id,start_date,days,state,created_by,created_at,updated_at,version) VALUES \
             ('leave-legacy','L1','emp-1','p-1','e-1','company','branch-1','2026-02-01',2,'pending_approval','requester-1',1,1,4);\
             INSERT INTO approval_instances(id,company_id,record_type,record_id,phase,cycle,requester_user_id,assignee_user_id,state,current_step,blocked_reason,version,created_at,updated_at) VALUES \
             ('inst-legacy','company','expense','expense-legacy','request',1,'requester-1',NULL,'blocked',0,'No route',3,1,1),\
             ('inst-leave','company','leave','leave-legacy','request',1,'requester-1',NULL,'blocked',0,'No route',2,1,1),\
             ('inst-race','company','expense','expense-legacy2','request',2,'requester-1',NULL,'blocked',0,'No route',1,1,1);\
             INSERT INTO approval_steps(id,instance_id,ordinal,approver_user_id,authority,state) VALUES \
             ('inst-race-0','inst-race',0,'approver-1','named','pending');",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn legacy_init_write_batch_over_postgres() {
        use sqlx::Connection as _;
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        crate::pg_fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let now = 42i64;

            // Happy expense init: full retained batch lands.
            let outcome = initialize_legacy_approval(
                &mut transaction,
                &expense_request(),
                &route(),
                &conditions(),
                now,
                "notif-legacy",
            )
            .await
            .unwrap();
            assert_eq!(outcome, WorkflowLegacyApprovalInitOutcome::Initialized);
            let row = sqlx::query(
                "SELECT state,branch_id,department_id,blocked_reason,version FROM approval_instances WHERE id='inst-legacy'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(row.try_get::<String, _>("state").unwrap(), "pending");
            assert_eq!(
                row.try_get::<String, _>("branch_id").unwrap(),
                "branch-1"
            );
            assert_eq!(
                row.try_get::<Option<String>, _>("blocked_reason").unwrap(),
                None
            );
            assert_eq!(row.try_get::<i64, _>("version").unwrap(), 4);
            let step_count: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM approval_steps WHERE instance_id='inst-legacy' AND approver_user_id='approver-1' AND authority='named'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(step_count, 1);
            let record_version: i64 = sqlx::query_scalar(
                "SELECT version FROM finance_expenses WHERE id='expense-legacy'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(record_version, 8);
            let decisions: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM approval_decisions WHERE instance_id='inst-legacy' AND action='initialize' AND actor_user_id='system'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(decisions, 1);
            let audits: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM audit_events WHERE action='approval.initialize' AND record_id='expense-legacy' AND record_version=8",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(audits, 1);
            let outbox: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM outbox_events WHERE event_type='expense.approval.initialize' AND aggregate_id='expense-legacy' AND aggregate_version=8",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(outbox, 1);
            let notifications: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM staff_notifications WHERE id='notif-legacy' AND user_id='approver-1' AND record_version=3",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(notifications, 1);
            let assertions: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM command_assertions WHERE command_id='initialize-inst-legacy'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(assertions, 0);

            // Second init after cutover (stale and fresh binds):
            // already-pending instance returns AlreadyInitialized
            // and keeps its state, version, steps, decision,
            // notification, and record version untouched.
            let outcome = initialize_legacy_approval(
                &mut transaction,
                &expense_request(),
                &route(),
                &conditions(),
                now,
                "notif-second",
            )
            .await
            .unwrap();
            assert_eq!(
                outcome,
                WorkflowLegacyApprovalInitOutcome::AlreadyInitialized
            );
            let mut fresh_request = expense_request();
            fresh_request.instance_version = 4;
            fresh_request.record_version = 8;
            let outcome = initialize_legacy_approval(
                &mut transaction,
                &fresh_request,
                &route(),
                &conditions(),
                now,
                "notif-third",
            )
            .await
            .unwrap();
            assert_eq!(
                outcome,
                WorkflowLegacyApprovalInitOutcome::AlreadyInitialized
            );
            let second_row = sqlx::query(
                "SELECT state,version FROM approval_instances WHERE id='inst-legacy'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(second_row.try_get::<String, _>("state").unwrap(), "pending");
            assert_eq!(second_row.try_get::<i64, _>("version").unwrap(), 4);
            let steps_after: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM approval_steps WHERE instance_id='inst-legacy'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(steps_after, 1);
            let decisions_after: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM approval_decisions WHERE instance_id='inst-legacy' AND action='initialize'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(decisions_after, 1);
            let notifications_after: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM staff_notifications WHERE record_id='expense-legacy'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(notifications_after, 1);
            let record_after: i64 = sqlx::query_scalar(
                "SELECT version FROM finance_expenses WHERE id='expense-legacy'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(record_after, 8);

            // Excluded record types never initialize.
            let mut task_request = expense_request();
            task_request.record_type = "task".into();
            task_request.instance_id = "inst-missing".into();
            let outcome = initialize_legacy_approval(
                &mut transaction,
                &task_request,
                &route(),
                &conditions(),
                now,
                "notif-task",
            )
            .await
            .unwrap();
            assert_eq!(
                outcome,
                WorkflowLegacyApprovalInitOutcome::AlreadyInitialized
            );

            // Route-blocked: no writes at all.
            let mut blocked_route = route();
            blocked_route.blocked_reason = Some("No eligible route".into());
            let mut leave_request = expense_request();
            leave_request.instance_id = "inst-leave".into();
            leave_request.record_type = "leave".into();
            leave_request.record_id = "leave-legacy".into();
            leave_request.instance_version = 2;
            leave_request.pending_state = "pending_approval".into();
            leave_request.record_version = 4;
            let outcome = initialize_legacy_approval(
                &mut transaction,
                &leave_request,
                &blocked_route,
                &conditions(),
                now,
                "notif-blocked",
            )
            .await
            .unwrap();
            assert_eq!(
                outcome,
                WorkflowLegacyApprovalInitOutcome::RouteBlocked {
                    blocked_reason: "No eligible route".to_owned()
                }
            );
            let leave_state: String = sqlx::query_scalar(
                "SELECT state FROM approval_instances WHERE id='inst-leave'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(leave_state, "blocked");

            // Race swallow: a step already exists for the instance
            // (guard16 denies) -> AlreadyInitialized via re-read,
            // and the instance is left exactly as found.
            let mut race_request = expense_request();
            race_request.instance_id = "inst-race".into();
            race_request.record_id = "expense-legacy2".into();
            race_request.instance_version = 1;
            race_request.record_version = 2;
            let outcome = initialize_legacy_approval(
                &mut transaction,
                &race_request,
                &route(),
                &conditions(),
                now,
                "notif-race",
            )
            .await
            .unwrap();
            assert_eq!(
                outcome,
                WorkflowLegacyApprovalInitOutcome::AlreadyInitialized
            );
            let race_state: String = sqlx::query_scalar(
                "SELECT state FROM approval_instances WHERE id='inst-race'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(race_state, "blocked");

            // Happy leave init: same batch, leave record stamp.
            let outcome = initialize_legacy_approval(
                &mut transaction,
                &leave_request,
                &route(),
                &conditions(),
                now,
                "notif-leave",
            )
            .await
            .unwrap();
            assert_eq!(outcome, WorkflowLegacyApprovalInitOutcome::Initialized);
            let leave_row = sqlx::query(
                "SELECT state,version FROM approval_instances WHERE id='inst-leave'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(leave_row.try_get::<String, _>("state").unwrap(), "pending");
            assert_eq!(leave_row.try_get::<i64, _>("version").unwrap(), 3);
            let leave_record_version: i64 = sqlx::query_scalar(
                "SELECT version FROM leave_requests WHERE id='leave-legacy'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(leave_record_version, 5);
            let leave_stamp: String = sqlx::query_scalar(
                "SELECT branch_id FROM leave_requests WHERE id='leave-legacy'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(leave_stamp, "branch-1");

            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
