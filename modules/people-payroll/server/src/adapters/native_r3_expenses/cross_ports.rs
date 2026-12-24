//! Native cross-owner ports for the R3 expenses receipt reads and
//! the AI request, over the landed in-crate owner facades.
//!
//! Implemented here over People-owned stores/facades:
//! - approval view: full retained `approvalView` JSON
//!   (`expense_approval::approval_view_value`); flow: the owner-local
//!   narrow step read (`expense_work::PgExpenseApproval`), matching
//!   the `NarrowExpenseFlow` fallback composition binds when the
//!   workflow flow resolver is unavailable. Role/permissions are
//!   resolved from `assignments` + the published `iam_roles`
//!   revision because [`ExpenseActor`] is header-derived and carries
//!   neither (the sealed WorkContext stays with composition).
//! - payers: landed `PgExpenseApproval::payers` (approved people +
//!   treasury role users minus the forbidden set).
//! - heartbeat: `runtime_health` jobs row on the control pool
//!   (composition passes the control `DatabasePool`), fresh iff
//!   `now - heartbeat_at < 45_000`, exactly as retained.
//! - ai_allowed: retained `createExpenseAiAllowed` stages over the
//!   registry actor probe, approval view, draft-payment and
//!   approver reads, and treasury role users. `samePerson` is plain
//!   user-id equality (merged identity ids ride the sealed actor's
//!   `iam`, which the native actor does not carry); the IAM mutation
//!   guards of the TS current-actor read are not replayed.
//! - attachments flags: process-env verdicts mirroring the Files
//!   feature domain (`ERPX_ATTACHMENTS_V2` / `ERPX_ATTACHMENTS_READ_ONLY`).
//!
//! Blocked fail-closed:
//! - provider: resolution (deployment env, BYOK connections,
//!   simulation holdings, snapshot guards) is owned by the agent
//!   server (`resolve_ai_provider`), which this crate does not
//!   depend on; fabricating a snapshot would corrupt proposal
//!   matching. `(None, Some(default unavailable))` is exactly the
//!   retained status degradation when resolution throws.
//!
//! [`expense_ai_request`] is the retained `createQueueExpenseAi`
//! flow over one serializable Holding unit: actor capture from the
//! assignments row (403 `ASSIGNMENT_UNAVAILABLE` when absent),
//! advisory-locked replay, finance policy, source re-read, version
//! and eligibility gates, provider configuration, existing-proposal
//! reuse, evidence pages, quota, purchase new-work gate, budget and
//! quota guards re-checked at commit under the company AI budget
//! lock, then proposal + usage reservation + receipt/audit/outbox
//! ledger. Skipped retained guards with no in-crate facade (noted,
//! fail-closed direction where they matter): production module
//! enablement (people_payroll/finance), provider snapshot guards,
//! source/authority snapshot guards (the serializable re-read
//! inside the commit unit covers source; authority is the captured
//! assignments row). `actor_json` carries the captured assignment
//! version as `iam.queuedAssignmentVersion` so the TS worker's
//! `requireJobAuthority` passes; session/authority revision fields
//! of the sealed actor are not captured.

use super::application::{
    ExpenseAiAllowedPort, ExpenseApprovalPort, ExpenseAttachmentsPort, ExpenseCrossPorts,
    ExpenseHeartbeatPort, ExpensePayersPort, ExpenseProviderPort, OwnerFuture,
};
use super::domain::{
    ExpenseActor, ai_documents, expense_not_found_claim, invalid, payment_changed, unavailable,
    valid_id, vbool, vnum, vstr,
};
use super::postgres::renumber;
use crate::adapters::expense_approval::approval_view_value;
use crate::adapters::expense_route::{expense_purchased_access, role_user_ids};
use crate::adapters::expense_work::{
    ExpenseApprovalPort as WorkApprovalPort, ExpenseWorkActor, ExpenseWorkSourceRow,
    PgExpenseApproval as NarrowPgApproval,
};
use crate::adapters::native_command_sql as cmd;
use crate::adapters::native_guard_sql as grd;
use crate::adapters::native_read_sql as rd;
use crate::adapters::spending_users::SpendingScope;
use crate::domain::expense::{command_incomplete, idempotency_conflict};
use erpx_platform_runtime_server::public::native_r3_ready::{FRESH_MILLIS, READY_HEARTBEAT_SQL};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::{AssertSqlSafe, Column as _, PgConnection, Row};

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

fn biz(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

fn check_actor(actor: &ExpenseActor) -> Result<(), BusinessError> {
    if !valid_id(&actor.company_id) || actor.user_id.is_empty() || actor.user_id.len() > 200 {
        return Err(invalid());
    }
    Ok(())
}

fn sha256_hex(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// UTC `YYYY-MM` for an epoch-ms instant (retained `month(now)`).
fn month_of(now: i64) -> String {
    let days = now.div_euclid(86_400_000);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}")
}

#[derive(Clone)]
enum Bind {
    Text(String),
    OptText(Option<String>),
    Int(i64),
    OptInt(Option<i64>),
}

fn text(value: &str) -> Bind {
    Bind::Text(value.to_owned())
}
fn opt_text(value: Option<&str>) -> Bind {
    Bind::OptText(value.map(str::to_owned))
}
fn int(value: i64) -> Bind {
    Bind::Int(value)
}

fn bind_query<'q>(
    mut query: sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>,
    binds: &[Bind],
) -> sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments> {
    for bind in binds {
        query = match bind {
            Bind::Text(value) => query.bind(value.as_str()),
            Bind::OptText(value) => query.bind(value.as_deref()),
            Bind::Int(value) => query.bind(*value),
            Bind::OptInt(value) => query.bind(*value),
        };
    }
    query
}

fn column_value(row: &sqlx::postgres::PgRow, index: usize) -> Result<Value, BusinessError> {
    let column = &row.columns()[index];
    let kind = column.type_info().to_string().to_ascii_uppercase();
    let null = |value: Option<Value>| value.unwrap_or(Value::Null);
    match kind.as_str() {
        "TEXT" | "VARCHAR" | "BPCHAR" | "CHAR" | "NAME" | "DATE" | "TIME" | "TIMESTAMP"
        | "TIMESTAMPTZ" => Ok(null(
            row.try_get::<Option<String>, _>(index)
                .map_err(|_| unavailable())?
                .map(Value::String),
        )),
        "INT8" => match row.try_get::<Option<i64>, _>(index).map_err(|_| unavailable())? {
            Some(number) => Ok(json!(number)),
            None => Ok(Value::Null),
        },
        "INT4" => match row.try_get::<Option<i32>, _>(index).map_err(|_| unavailable())? {
            Some(number) => Ok(json!(i64::from(number))),
            None => Ok(Value::Null),
        },
        "INT2" => match row.try_get::<Option<i16>, _>(index).map_err(|_| unavailable())? {
            Some(number) => Ok(json!(i64::from(number))),
            None => Ok(Value::Null),
        },
        "OID" => match row.try_get::<Option<i64>, _>(index).map_err(|_| unavailable())? {
            Some(number) => Ok(json!(number)),
            None => Ok(Value::Null),
        },
        "FLOAT8" | "FLOAT4" => Ok(null(
            row.try_get::<Option<f64>, _>(index)
                .map_err(|_| unavailable())?
                .and_then(|number| serde_json::Number::from_f64(number).map(Value::Number)),
        )),
        "BOOL" => Ok(null(
            row.try_get::<Option<bool>, _>(index)
                .map_err(|_| unavailable())?
                .map(Value::Bool),
        )),
        "JSON" | "JSONB" => {
            if let Ok(value) = row.try_get::<Option<Value>, _>(index) {
                return Ok(null(value));
            }
            Ok(null(
                row.try_get::<Option<String>, _>(index)
                    .map_err(|_| unavailable())?
                    .map(|raw| {
                        serde_json::from_str::<Value>(&raw).unwrap_or(Value::String(raw))
                    }),
            ))
        }
        "NUMERIC" | "DECIMAL" => {
            if let Ok(Some(raw)) = row.try_get::<Option<String>, _>(index) {
                return Ok(raw
                    .parse::<f64>()
                    .ok()
                    .and_then(serde_json::Number::from_f64)
                    .map_or_else(|| json!(raw), Value::Number));
            }
            if let Ok(Some(number)) = row.try_get::<Option<f64>, _>(index) {
                return serde_json::Number::from_f64(number)
                    .map(Value::Number)
                    .ok_or_else(unavailable);
            }
            Ok(Value::Null)
        }
        _ => {
            if let Ok(value) = row.try_get::<Option<String>, _>(index) {
                return Ok(null(value.map(Value::String)));
            }
            if let Ok(value) = row.try_get::<Option<Value>, _>(index) {
                return Ok(null(value));
            }
            Err(unavailable())
        }
    }
}

fn rows_to_values(rows: &[sqlx::postgres::PgRow]) -> Result<Vec<Value>, BusinessError> {
    let mut values = Vec::with_capacity(rows.len());
    for row in rows {
        let mut object = Map::new();
        for (index, column) in row.columns().iter().enumerate() {
            object.insert(column.name().to_owned(), column_value(row, index)?);
        }
        values.push(Value::Object(object));
    }
    Ok(values)
}

async fn fetch(
    connection: &mut PgConnection,
    kind: &str,
    binds: &[Bind],
) -> Result<Vec<Value>, BusinessError> {
    let statement = rd::read_statement(kind).ok_or_else(unavailable)?;
    if statement.bind_count != binds.len() {
        return Err(unavailable());
    }
    let sql = renumber(statement.sql);
    let query = bind_query(sqlx::query(AssertSqlSafe(sql.as_str())), binds);
    let rows = query
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    rows_to_values(&rows)
}

fn business<T>(result: Result<T, PgTransactionError<BusinessError>>) -> Result<T, BusinessError> {
    match result {
        Ok(value) => Ok(value),
        Err(PgTransactionError::Business(error)) => Err(error),
        Err(PgTransactionError::Persistence(_)) => Err(unavailable()),
    }
}

fn tx<T>(result: Result<T, BusinessError>) -> Result<T, PgTransactionError<BusinessError>> {
    result.map_err(PgTransactionError::Business)
}

/// Sealed-actor facts resolved from the assignments store: role,
/// assignment version, and the published role-revision permissions.
struct ActorAuth {
    role: String,
    version: i64,
    permissions: Vec<String>,
}

async fn load_auth(
    connection: &mut PgConnection,
    actor: &ExpenseActor,
) -> Result<Option<ActorAuth>, BusinessError> {
    let row = sqlx::query(
        "SELECT role,version::bigint version FROM assignments \
         WHERE id=$1 AND company_id=$2 AND user_id=$3 AND revoked_at IS NULL",
    )
    .bind(&actor.assignment_id)
    .bind(&actor.company_id)
    .bind(&actor.user_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    let Some(row) = row else { return Ok(None) };
    let role: String = row.try_get("role").map_err(|_| unavailable())?;
    let version: i64 = row.try_get("version").map_err(|_| unavailable())?;
    let perm_row = sqlx::query(
        "SELECT rv.permissions_json::text pj FROM iam_roles r \
         JOIN iam_role_revisions rv ON rv.company_id=r.company_id AND rv.role_id=r.id \
         AND rv.revision=r.published_revision \
         WHERE r.id=$1 AND r.company_id IN ('*',$2) AND r.status='active'",
    )
    .bind(&role)
    .bind(&actor.company_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    let permissions: Vec<String> = perm_row
        .and_then(|found| found.try_get::<String, _>("pj").ok())
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    Ok(Some(ActorAuth {
        role,
        version,
        permissions,
    }))
}

/// Work-row source shape from a decorated expense row value. Only
/// the fields the narrow approval/payers reads bind are consumed.
fn source_row(row: &Value, company: &str) -> ExpenseWorkSourceRow {
    let accounting_json = match row.get("accounting_json") {
        Some(Value::String(text)) => text.clone(),
        Some(other @ Value::Object(_)) => other.to_string(),
        _ => "{}".to_owned(),
    };
    ExpenseWorkSourceRow {
        id: vstr(row, "id").unwrap_or_default().to_owned(),
        company_id: vstr(row, "company_id").unwrap_or(company).to_owned(),
        legal_name: vstr(row, "legal_name")
            .or_else(|| vstr(row, "merchant"))
            .unwrap_or("")
            .to_owned(),
        merchant: vstr(row, "merchant").map(str::to_owned),
        currency: vstr(row, "currency").map(str::to_owned),
        amount_minor: vnum(row, "amount_minor"),
        tax_minor: vnum(row, "tax_minor").unwrap_or(0),
        outstanding_minor: vnum(row, "outstanding_minor"),
        status: vstr(row, "status").unwrap_or("draft").to_owned(),
        workflow_version: vnum(row, "workflow_version").unwrap_or(2),
        workflow_stage: vstr(row, "workflow_stage").map(str::to_owned),
        created_by: vstr(row, "created_by").unwrap_or_default().to_owned(),
        prepared_by: vstr(row, "prepared_by").map(str::to_owned),
        claimant_user_id: vstr(row, "claimant_user_id").map(str::to_owned),
        approved_by: vstr(row, "approved_by").map(str::to_owned),
        cancelled_at: vnum(row, "cancelled_at"),
        updated_at: vnum(row, "updated_at").unwrap_or(0),
        branch_id: vstr(row, "branch_id").map(str::to_owned),
        department_id: vstr(row, "department_id").map(str::to_owned),
        expense_date: vstr(row, "expense_date").map(str::to_owned),
        receipt_reference: vstr(row, "receipt_reference").map(str::to_owned),
        business_purpose: vstr(row, "business_purpose").unwrap_or("").to_owned(),
        category_account_id: vstr(row, "category_account_id").map(str::to_owned),
        request_kind: vstr(row, "request_kind").unwrap_or("expense").to_owned(),
        accounting_json,
    }
}

/// `attachmentsV2ReadOnly()` over the process env: v2 disabled
/// and `ERPX_ATTACHMENTS_READ_ONLY=true`. Single source for the
/// flags port below and the expense remove commands.
pub fn expense_attachments_read_only() -> bool {
    std::env::var("ERPX_ATTACHMENTS_V2").as_deref() != Ok("true")
        && std::env::var("ERPX_ATTACHMENTS_READ_ONLY").as_deref() == Ok("true")
}

/// Files attachments-v2 feature verdicts over the process env.
/// `(readable, read_only)` exactly as retained
/// `attachmentsV2Readable()` / `attachmentsV2ReadOnly()`.
pub struct PgExpenseAttachmentsFlags;

impl ExpenseAttachmentsPort for PgExpenseAttachmentsFlags {
    fn flags<'a>(&'a self, actor: &'a ExpenseActor) -> OwnerFuture<'a, (bool, bool)> {
        let checked = check_actor(actor);
        Box::pin(async move {
            checked?;
            let enabled = std::env::var("ERPX_ATTACHMENTS_V2").as_deref() == Ok("true");
            let read_only = expense_attachments_read_only();
            Ok((enabled || read_only, read_only))
        })
    }
}

/// Runtime jobs heartbeat over the control pool (composition
/// passes the control `DatabasePool`; the row does not live in the
/// Holding database). Ready iff a row exists and is fresher than
/// 45s, exactly as retained `readExpenseAiStatus`.
pub struct PgExpenseHeartbeat {
    pool: DatabasePool,
}

impl PgExpenseHeartbeat {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl ExpenseHeartbeatPort for PgExpenseHeartbeat {
    fn ready<'a>(&'a self, actor: &'a ExpenseActor) -> OwnerFuture<'a, bool> {
        let checked = check_actor(actor);
        Box::pin(async move {
            checked?;
            let at = sqlx::query_scalar::<_, i64>(READY_HEARTBEAT_SQL)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(at.is_some_and(|at| now_ms().saturating_sub(at) < FRESH_MILLIS))
        })
    }
}

/// Fail-closed provider: agent-owned resolution is not reachable
/// from this crate (no agent dependency). Returns the retained
/// degradation shape `(no snapshot, default unavailable message)`.
pub struct PgExpenseProvider;

impl ExpenseProviderPort for PgExpenseProvider {
    fn configuration<'a>(
        &'a self,
        actor: &'a ExpenseActor,
    ) -> OwnerFuture<'a, (Option<String>, Option<String>)> {
        let checked = check_actor(actor);
        Box::pin(async move {
            checked?;
            Ok((
                None,
                Some("AI is unavailable. Continue manually.".to_owned()),
            ))
        })
    }
}

/// Workflow approval view + narrow flow over the Holding pool.
/// View is the full retained `approvalView` JSON; flow is the
/// owner-local narrow step read (`can_act` = narrow decide,
/// primary = pending step approver name, blocker = instance
/// blocked reason), the in-crate fallback composition narrows to
/// when no workflow flow resolver is bound. The retained flow
/// reader's purchase decoration is not applied here.
pub struct PgExpenseApproval {
    pool: DatabasePool,
}

impl PgExpenseApproval {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

async fn approval_view_on(
    connection: &mut PgConnection,
    actor: &ExpenseActor,
    id: &str,
) -> Result<Value, BusinessError> {
    let auth = load_auth(connection, actor)
        .await?
        .ok_or_else(unavailable)?;
    approval_view_value(
        connection,
        &actor.user_id,
        &actor.assignment_id,
        &auth.role,
        &actor.company_id,
        &auth.permissions,
        id,
    )
    .await
    .map_err(|error| match error {
        PgTransactionError::Business(inner) => inner,
        PgTransactionError::Persistence(_) => unavailable(),
    })
}

impl ExpenseApprovalPort for PgExpenseApproval {
    fn view<'a>(&'a self, actor: &'a ExpenseActor, id: &'a str) -> OwnerFuture<'a, Value> {
        let checked = check_actor(actor);
        let actor = actor.clone();
        let id = id.to_owned();
        Box::pin(async move {
            checked?;
            if !valid_id(&id) {
                return Err(invalid());
            }
            let unit_actor = actor.clone();
            let unit_id = id.clone();
            business(
                PgUnitOfWork::new(self.pool.clone())
                    .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                        let actor = unit_actor.clone();
                        let id = unit_id.clone();
                        Box::pin(async move { tx(approval_view_on(connection, &actor, &id).await) })
                    })
                    .await,
            )
        })
    }

    fn flow<'a>(&'a self, actor: &'a ExpenseActor, id: &'a str) -> OwnerFuture<'a, Value> {
        let checked = check_actor(actor);
        let actor = actor.clone();
        let id = id.to_owned();
        Box::pin(async move {
            checked?;
            if !valid_id(&id) {
                return Err(invalid());
            }
            let unit_actor = actor.clone();
            let unit_id = id.clone();
            business(
                PgUnitOfWork::new(self.pool.clone())
                    .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                        let actor = unit_actor.clone();
                        let id = unit_id.clone();
                        Box::pin(async move {
                            tx(async move {
                                let work = ExpenseWorkActor {
                                    user_id: actor.user_id.clone(),
                                    company_id: actor.company_id.clone(),
                                    branch_id: actor.branch_id.clone(),
                                    department_id: actor.department_id.clone(),
                                    assignment_id: actor.assignment_id.clone(),
                                    role: String::new(),
                                    permissions: Vec::new(),
                                };
                                let row = source_row(&json!({"id": id}), &actor.company_id);
                                let mut narrow = NarrowPgApproval;
                                let fact = narrow
                                    .flow(Some(connection), &work, &row)
                                    .await
                                    .map_err(|error| match error {
                                        PgTransactionError::Business(inner) => inner,
                                        PgTransactionError::Persistence(_) => unavailable(),
                                    })?;
                                let current = fact
                                    .primary_name
                                    .map(|name| json!({"primary": {"name": name}}))
                                    .unwrap_or(Value::Null);
                                Ok(json!({
                                    "canAct": fact.can_act,
                                    "blocker": fact.blocker,
                                    "current": current,
                                }))
                            }
                            .await)
                        })
                    })
                    .await,
            )
        })
    }
}

/// Independent Treasury operators for a claim row: landed
/// `expense_payers` over approved people + treasury role users.
pub struct PgExpensePayers {
    pool: DatabasePool,
}

impl PgExpensePayers {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl ExpensePayersPort for PgExpensePayers {
    fn payers<'a>(
        &'a self,
        actor: &'a ExpenseActor,
        row: &'a Value,
    ) -> OwnerFuture<'a, Vec<String>> {
        let checked = check_actor(actor);
        let actor = actor.clone();
        let row = row.clone();
        Box::pin(async move {
            checked?;
            let unit_actor = actor.clone();
            let unit_row = row.clone();
            business(
                PgUnitOfWork::new(self.pool.clone())
                    .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                        let actor = unit_actor.clone();
                        let row = unit_row.clone();
                        Box::pin(async move {
                            tx(async move {
                                let work = ExpenseWorkActor {
                                    user_id: actor.user_id.clone(),
                                    company_id: actor.company_id.clone(),
                                    branch_id: actor.branch_id.clone(),
                                    department_id: actor.department_id.clone(),
                                    assignment_id: actor.assignment_id.clone(),
                                    role: String::new(),
                                    permissions: Vec::new(),
                                };
                                let source = source_row(&row, &actor.company_id);
                                let mut narrow = NarrowPgApproval;
                                narrow
                                    .payers(
                                        Some(connection),
                                        &work,
                                        &source,
                                        TimestampMillis::new(now_ms()),
                                    )
                                    .await
                                    .map_err(|error| match error {
                                        PgTransactionError::Business(inner) => inner,
                                        PgTransactionError::Persistence(_) => unavailable(),
                                    })
                            }
                            .await)
                        })
                    })
                    .await,
            )
        })
    }
}

fn same_person(actor: &ExpenseActor, user: Option<&str>) -> bool {
    user.is_some_and(|user| user == actor.user_id)
}

fn accounting_preparer(claim: &Value) -> Option<String> {
    match claim.get("accounting_json") {
        Some(Value::String(text)) => serde_json::from_str::<Value>(text)
            .ok()
            .and_then(|parsed| vstr(&parsed, "preparedBy").map(str::to_owned)),
        Some(other @ Value::Object(_)) => vstr(other, "preparedBy").map(str::to_owned),
        _ => None,
    }
}

/// Retained `createExpenseAiAllowed` over one connection. The
/// current-actor probe binds the DB-resolved role and current
/// assignment version (the sealed actor's values, which the
/// native actor does not carry); see module docs.
async fn ai_allowed_on(
    connection: &mut PgConnection,
    actor: &ExpenseActor,
    claim: &Value,
    payment: Option<&str>,
) -> Result<bool, BusinessError> {
    let now = now_ms();
    let Some(auth) = load_auth(connection, actor).await? else {
        return Ok(false);
    };
    let probe = fetch(
        connection,
        rd::RD_EXPENSE_AI_ACTOR,
        &[
            text(&actor.company_id),
            text(&actor.assignment_id),
            text(&actor.user_id),
            text(&auth.role),
            int(auth.version),
            int(auth.version),
            int(now),
            int(now),
        ],
    )
    .await?;
    if probe.is_empty() {
        return Ok(false);
    }
    if !claim.get("cancelled_at").is_none_or(Value::is_null)
        || vstr(claim, "company_id") != Some(actor.company_id.as_str())
    {
        return Ok(false);
    }
    let stage = vstr(claim, "workflow_stage").unwrap_or_default();
    if stage == "draft" {
        return Ok(payment.is_none()
            && (same_person(actor, vstr(claim, "claimant_user_id"))
                || same_person(actor, vstr(claim, "created_by"))));
    }
    if [
        "department_approval",
        "accounts_review",
        "accounts_approval",
    ]
    .contains(&stage)
    {
        if payment.is_some() {
            return Ok(false);
        }
        let view = approval_view_value(
            connection,
            &actor.user_id,
            &actor.assignment_id,
            &auth.role,
            &actor.company_id,
            &auth.permissions,
            vstr(claim, "id").unwrap_or_default(),
        )
        .await
        .map_err(|error| match error {
            PgTransactionError::Business(inner) => inner,
            PgTransactionError::Persistence(_) => unavailable(),
        })?;
        return Ok(vbool(&view, "canDecide"));
    }
    if stage != "payment" || payment.is_none() {
        return Ok(false);
    }
    let payment_id = payment.unwrap_or_default();
    let claim_id = vstr(claim, "id").unwrap_or_default();
    let draft = fetch(
        connection,
        rd::RD_EXPENSE_AI_DRAFT_PAYMENT,
        &[text(payment_id), text(claim_id), text(&actor.company_id)],
    )
    .await?;
    if draft.is_empty() || !actor.can_pay {
        return Ok(false);
    }
    let approvers = fetch(
        connection,
        rd::RD_EXPENSE_AI_APPROVERS,
        &[text(claim_id), text(&actor.company_id), text(claim_id)],
    )
    .await?;
    let forbidden = [
        vstr(claim, "claimant_user_id"),
        vstr(claim, "created_by"),
        vstr(claim, "prepared_by"),
    ]
    .into_iter()
    .flatten()
    .map(str::to_owned)
    .chain(accounting_preparer(claim))
    .chain(
        approvers
            .iter()
            .filter_map(|row| vstr(row, "approver_user_id").map(str::to_owned)),
    )
    .collect::<Vec<_>>();
    if forbidden.iter().any(|id| same_person(actor, Some(id))) {
        return Ok(false);
    }
    let scope = SpendingScope {
        company_id: actor.company_id.clone(),
        branch_id: vstr(claim, "branch_id").map(str::to_owned),
        department_id: vstr(claim, "department_id").map(str::to_owned),
    };
    let treasury = role_user_ids(
        connection,
        &scope,
        Some("treasury"),
        TimestampMillis::new(now),
    )
    .await
    .map_err(|error| match error {
        PgTransactionError::Business(inner) => inner,
        PgTransactionError::Persistence(_) => unavailable(),
    })?;
    Ok(treasury.iter().any(|user| user == &actor.user_id))
}

/// Retained IAM eligibility for the AI status/request reads.
pub struct PgExpenseAiAllowed {
    pool: DatabasePool,
}

impl PgExpenseAiAllowed {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl ExpenseAiAllowedPort for PgExpenseAiAllowed {
    fn allowed<'a>(
        &'a self,
        actor: &'a ExpenseActor,
        claim: &'a Value,
        payment: Option<&'a str>,
    ) -> OwnerFuture<'a, bool> {
        let checked = check_actor(actor);
        let actor = actor.clone();
        let claim = claim.clone();
        let payment = payment.map(str::to_owned);
        Box::pin(async move {
            checked?;
            let unit_actor = actor.clone();
            let unit_claim = claim.clone();
            let unit_payment = payment.clone();
            business(
                PgUnitOfWork::new(self.pool.clone())
                    .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                        let actor = unit_actor.clone();
                        let claim = unit_claim.clone();
                        let payment = unit_payment.clone();
                        Box::pin(async move {
                            tx(ai_allowed_on(connection, &actor, &claim, payment.as_deref()).await)
                        })
                    })
                    .await,
            )
        })
    }
}

#[derive(Clone)]
struct AiInput {
    payment: Option<String>,
    expected_version: i64,
    retry: bool,
    finance_policy_version: Option<i64>,
}

fn parse_ai_input(body: &Value) -> Result<AiInput, BusinessError> {
    let object = body.as_object().ok_or_else(invalid)?;
    let expected_version = object
        .get("expectedVersion")
        .and_then(Value::as_i64)
        .filter(|version| *version > 0)
        .ok_or_else(invalid)?;
    if object.get("contentAccessConsent") != Some(&Value::Bool(true)) {
        return Err(invalid());
    }
    let payment = match object.get("paymentId") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) if valid_id(text) => Some(text.clone()),
        _ => return Err(invalid()),
    };
    let retry = match object.get("retry") {
        None => false,
        Some(Value::Bool(flag)) => *flag,
        _ => return Err(invalid()),
    };
    let finance_policy_version = match object.get("financePolicyVersion") {
        None | Some(Value::Null) => None,
        Some(value) => Some(value.as_i64().ok_or_else(invalid)?),
    };
    Ok(AiInput {
        payment,
        expected_version,
        retry,
        finance_policy_version,
    })
}

async fn guard_ok(
    connection: &mut PgConnection,
    kind: &str,
    binds: &[Bind],
) -> Result<bool, BusinessError> {
    let statement = grd::guard_statement(kind).ok_or_else(unavailable)?;
    if statement.bind_count != binds.len() {
        return Err(unavailable());
    }
    let sql = format!("SELECT ({}) ok", renumber(statement.condition));
    let query = bind_query(sqlx::query(AssertSqlSafe(sql.as_str())), binds);
    let row = query
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    row.try_get::<bool, _>("ok").map_err(|_| unavailable())
}

async fn exec_stmt(
    connection: &mut PgConnection,
    kind: &str,
    binds: &[Bind],
) -> Result<u64, BusinessError> {
    let statement = cmd::statement(kind).ok_or_else(unavailable)?;
    if statement.bind_count != binds.len() {
        return Err(unavailable());
    }
    let query = bind_query(sqlx::query(statement.sql), binds);
    let result = query
        .execute(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    Ok(result.rows_affected())
}

async fn lock_tx(connection: &mut PgConnection, key: &str) -> Result<(), BusinessError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(key)
        .execute(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    Ok(())
}

const AI_STALE_POLICY: (&str, &str) = (
    "AI_STALE",
    "The Company Finance AI policy changed. Prepare receipt suggestions manually or review the policy.",
);

fn receipt_scope_matches(
    operation: Option<&str>,
    actor_id: Option<&str>,
    record_id: Option<&str>,
    authority_json: Option<&str>,
    actor: &ExpenseActor,
    id: &str,
) -> bool {
    if operation != Some("expense.ai.prepare")
        || actor_id != Some(actor.user_id.as_str())
        || record_id != Some(id)
    {
        return false;
    }
    match authority_json {
        None => true,
        Some(text) => serde_json::from_str::<Value>(text)
            .ok()
            .and_then(|value| {
                value
                    .get("companyId")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .is_some_and(|company_id| company_id == actor.company_id),
    }
}

#[allow(clippy::too_many_arguments)]
async fn ai_request_on(
    connection: &mut PgConnection,
    cross: &ExpenseCrossPorts,
    actor: &ExpenseActor,
    id: &str,
    input: &AiInput,
    key: &str,
    flags: (bool, bool),
) -> Result<Value, BusinessError> {
    let now = now_ms();
    let auth = load_auth(connection, actor).await?.ok_or_else(|| {
        biz(
            FailureKind::Forbidden,
            "ASSIGNMENT_UNAVAILABLE",
            "The authorizing assignment is unavailable.",
        )
    })?;
    let actor_json = json!({
        "userId": actor.user_id,
        "assignmentId": actor.assignment_id,
        "role": auth.role,
        "companyId": actor.company_id,
        "branchId": actor.branch_id,
        "departmentId": actor.department_id,
        "authority": {"assignmentVersion": auth.version},
        "iam": {"queuedAssignmentVersion": auth.version},
    })
    .to_string();
    lock_tx(connection, &format!("people-expense-command:{key}")).await?;
    let identity = json!({
        "user_id": actor.user_id,
        "assignment_id": actor.assignment_id,
        "company_id": actor.company_id,
        "branch_id": actor.branch_id,
        "department_id": actor.department_id,
        "operation": "expense.ai.prepare",
        "record_id": id,
        "input": {
            "paymentId": input.payment,
            "expectedVersion": input.expected_version,
            "retry": input.retry,
            "financePolicyVersion": input.finance_policy_version,
        },
    });
    let request_hash = sha256_hex(&serde_json::to_string(&identity).map_err(|_| invalid())?);
    let receipt = sqlx::query(
        "SELECT request_hash,result_json,operation,actor_id,record_id,authority_json \
         FROM command_receipts WHERE command_id=$1",
    )
    .bind(key)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    if let Some(row) = receipt {
        let operation: Option<String> = row.try_get("operation").map_err(|_| unavailable())?;
        let actor_id: Option<String> = row.try_get("actor_id").map_err(|_| unavailable())?;
        let record_id: Option<String> = row.try_get("record_id").map_err(|_| unavailable())?;
        let authority: Option<String> =
            row.try_get("authority_json").map_err(|_| unavailable())?;
        if !receipt_scope_matches(
            operation.as_deref(),
            actor_id.as_deref(),
            record_id.as_deref(),
            authority.as_deref(),
            actor,
            id,
        ) {
            return Err(idempotency_conflict());
        }
        let stored: String = row.try_get("request_hash").map_err(|_| unavailable())?;
        if stored != request_hash {
            return Err(idempotency_conflict());
        }
        return match row
            .try_get::<Option<String>, _>("result_json")
            .map_err(|_| unavailable())?
        {
            Some(raw) => serde_json::from_str(&raw).map_err(|_| {
                biz(
                    FailureKind::Unavailable,
                    "PEOPLE_EXPENSE_RECEIPT_INVALID",
                    "The expense command receipt is invalid.",
                )
            }),
            None => Err(command_incomplete()),
        };
    }
    let policy = match input.finance_policy_version {
        None => None,
        Some(version) => {
            let rows = fetch(
                connection,
                rd::RD_EXPENSE_AI_POLICY,
                &[text(&actor.company_id), int(version)],
            )
            .await?;
            let row = rows
                .into_iter()
                .next()
                .ok_or_else(|| biz(FailureKind::Conflict, AI_STALE_POLICY.0, AI_STALE_POLICY.1))?;
            Some((
                vstr(&row, "timezone").unwrap_or_default().to_owned(),
                vnum(&row, "daily_limit").unwrap_or(0),
                vnum(&row, "monthly_limit").unwrap_or(0),
            ))
        }
    };
    let claim_rows = fetch(
        connection,
        rd::RD_EXPENSE_AI_CLAIM,
        &[text(id), text(&actor.company_id)],
    )
    .await?;
    let claim = claim_rows
        .into_iter()
        .next()
        .ok_or_else(expense_not_found_claim)?;
    let payment_version = match &input.payment {
        Some(payment_id) => {
            let rows = fetch(
                connection,
                rd::RD_EXPENSE_AI_PAYMENT,
                &[text(payment_id), text(id), text(&actor.company_id)],
            )
            .await?;
            let row = rows.into_iter().next().ok_or_else(payment_changed)?;
            vnum(&row, "version")
        }
        None => None,
    };
    let (readable_v2, read_only_v2) = flags;
    let (evidence_kind, evidence_binds): (&str, Vec<Bind>) = if !readable_v2 {
        (
            rd::RD_EXPENSE_AI_EVIDENCE_V1,
            vec![text(id), opt_text(input.payment.as_deref())],
        )
    } else if read_only_v2 {
        (
            rd::RD_EXPENSE_AI_EVIDENCE_V2_BOUND,
            vec![
                text(id),
                opt_text(input.payment.as_deref()),
                text(&actor.company_id),
            ],
        )
    } else {
        (
            rd::RD_EXPENSE_AI_EVIDENCE_V2_DRAFT,
            vec![
                text(id),
                opt_text(input.payment.as_deref()),
                text(&actor.company_id),
            ],
        )
    };
    let manifest_rows = fetch(connection, evidence_kind, &evidence_binds).await?;
    let raw = manifest_rows
        .first()
        .and_then(|row| vstr(row, "manifest"))
        .ok_or_else(unavailable)?
        .to_owned();
    let evidence: Vec<Value> = serde_json::from_str(&raw).map_err(|_| unavailable())?;
    let claim_version = vnum(&claim, "version").unwrap_or(0);
    let payment_json = payment_version
        .map(|version| version.to_string())
        .unwrap_or_else(|| "null".to_owned());
    let raw_json = serde_json::to_string(&raw).map_err(|_| unavailable())?;
    let digest_input = format!(
        "{{\"raw\":{raw_json},\"version\":{claim_version},\"paymentVersion\":{payment_json}}}"
    );
    let digest = sha256_hex(&digest_input);
    let source_version = payment_version.unwrap_or(claim_version);
    let stage = vstr(&claim, "workflow_stage")
        .unwrap_or_default()
        .to_owned();
    if source_version != input.expected_version {
        return Err(biz(
            FailureKind::Conflict,
            "EXPENSE_CHANGED",
            "Review the current stage before preparing AI suggestions.",
        ));
    }
    if !ai_allowed_on(connection, actor, &claim, input.payment.as_deref()).await? {
        return Err(biz(
            FailureKind::Forbidden,
            "AI_STAGE_FORBIDDEN",
            "Only a person responsible for the current stage can prepare suggestions.",
        ));
    }
    let (snapshot, _message) = cross.provider.configuration(actor).await?;
    let snapshot = snapshot.ok_or_else(unavailable)?;
    let existing_rows = fetch(
        connection,
        rd::RD_EXPENSE_AI_EXISTING,
        &[
            text(&actor.company_id),
            text(id),
            opt_text(input.payment.as_deref()),
            text(&stage),
            int(source_version),
            text(&digest),
            text(&snapshot),
            text(&actor_json),
        ],
    )
    .await?;
    let existing = existing_rows.first().map(|row| {
        (
            vstr(row, "id").unwrap_or_default().to_owned(),
            vstr(row, "state").unwrap_or_default().to_owned(),
        )
    });
    if let Some((existing_id, existing_state)) = &existing
        && (!input.retry || !["failed", "stale", "ready"].contains(&existing_state.as_str()))
    {
        return Ok(json!({
            "id": id,
            "proposalId": existing_id,
            "state": existing_state,
        }));
    }
    let mut page_count: i64 = 0;
    for doc in ai_documents(&evidence, input.payment.as_deref()) {
        let kind = vstr(doc, "type").unwrap_or_default();
        let pages = doc
            .get("pages")
            .and_then(Value::as_array)
            .map_or(0, Vec::len) as i64;
        let declared = vnum(doc, "pageCount");
        if kind == "application/pdf" && declared.is_none_or(|count| count == 0 || pages != count) {
            return Err(biz(
                FailureKind::InvalidInput,
                "PDF_PREPARATION_REQUIRED",
                "Prepare all PDF pages in the claim page, or complete the fields manually.",
            ));
        }
        if kind == "text/csv" {
            return Err(biz(
                FailureKind::InvalidInput,
                "AI_DOCUMENT_UNSUPPORTED",
                "CSV evidence requires manual review. Upload a photo or PDF to use document AI.",
            ));
        }
        if pages > 0 {
            page_count += pages;
        } else if kind.starts_with("image/")
            && vnum(doc, "bytes").unwrap_or(i64::MAX) <= 2 * 1024 * 1024
        {
            page_count += 1;
        } else {
            return Err(biz(
                FailureKind::InvalidInput,
                "IMAGE_PREPARATION_REQUIRED",
                "Prepare the image in the claim page, or complete the fields manually.",
            ));
        }
    }
    if page_count == 0 {
        return Err(biz(
            FailureKind::InvalidInput,
            "RECEIPT_REQUIRED",
            "Attach and prepare receipt pages before using AI.",
        ));
    }
    let month = month_of(now);
    let quota_rows = fetch(
        connection,
        rd::RD_EXPENSE_AI_QUOTA,
        &[
            text(&actor.company_id),
            text(&month),
            text(&actor.company_id),
            text(&month),
            text(&actor.company_id),
            text(&actor.company_id),
            int(now),
        ],
    )
    .await?;
    let quota = quota_rows.first().cloned().unwrap_or_else(|| json!({}));
    let used = vnum(&quota, "used").unwrap_or(0);
    let allowance = vnum(&quota, "allowance").unwrap_or(0);
    let busy = vnum(&quota, "busy").unwrap_or(0);
    if used >= allowance {
        return Err(biz(
            FailureKind::Conflict,
            "AI_QUOTA_EXCEEDED",
            "The company AI allowance has been reached. Your draft is safe; complete it manually or review Usage & billing.",
        ));
    }
    if busy >= 2 {
        return Err(biz(
            FailureKind::Conflict,
            "AI_BUSY",
            "Two company preparations are already running. Continue editing and retry shortly.",
        ));
    }
    let access = expense_purchased_access(connection, &actor.company_id, TimestampMillis::new(now))
        .await
        .map_err(|error| match error {
            PgTransactionError::Business(inner) => inner,
            PgTransactionError::Persistence(_) => unavailable(),
        })?;
    if access.is_some_and(|fact| !fact.new_work) {
        return Err(biz(
            FailureKind::Forbidden,
            "PACKAGE_REQUIRED",
            "This package does not permit the requested work.",
        ));
    }
    lock_tx(
        connection,
        &format!("ai-request-budget:{}", actor.company_id),
    )
    .await?;
    if let Some((timezone, daily_limit, monthly_limit)) = &policy {
        let local_date: String = sqlx::query_scalar(
            "SELECT to_char(to_timestamp($1::bigint/1000.0) AT TIME ZONE $2,'YYYY-MM-DD')",
        )
        .bind(now)
        .bind(timezone.as_str())
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
        let within = guard_ok(
            connection,
            grd::PP_GUARD_EXPENSE_AI_BUDGET,
            &[
                text(timezone),
                text(&actor.company_id),
                text(&local_date),
                int(*daily_limit),
                text(&actor.company_id),
                text(&month),
                int(*monthly_limit),
            ],
        )
        .await?;
        if !within {
            return Err(biz(
                FailureKind::Conflict,
                AI_STALE_POLICY.0,
                AI_STALE_POLICY.1,
            ));
        }
    }
    let quota_within = guard_ok(
        connection,
        grd::PP_GUARD_EXPENSE_AI_QUOTA,
        &[
            text(&actor.company_id),
            text(&month),
            text(&actor.company_id),
            text(&month),
            text(&actor.company_id),
            text(&actor.company_id),
            int(now),
            text(&actor.user_id),
            int(now - 60_000),
        ],
    )
    .await?;
    if !quota_within {
        return Err(if used >= allowance {
            biz(
                FailureKind::Conflict,
                "AI_QUOTA_EXCEEDED",
                "The company AI allowance has been reached. Your draft is safe; complete it manually or review Usage & billing.",
            )
        } else {
            biz(
                FailureKind::Conflict,
                "AI_BUSY",
                "Two company preparations are already running. Continue editing and retry shortly.",
            )
        });
    }
    if input.retry && existing.as_ref().is_some_and(|(_, state)| state == "ready") {
        let existing_id = &existing
            .as_ref()
            .map(|(id, _)| id.clone())
            .unwrap_or_default();
        exec_stmt(
            connection,
            "pp_expense_ai_stmt_1",
            &[int(now), text(existing_id), text(&actor.company_id)],
        )
        .await?;
    }
    let proposal_id = format!("expense-ai-{key}");
    exec_stmt(
        connection,
        "pp_expense_ai_stmt_2",
        &[
            text(&proposal_id),
            text(&actor.company_id),
            text(id),
            opt_text(input.payment.as_deref()),
            text(&stage),
            int(source_version),
            text(&digest),
            text(&snapshot),
            text(&actor.user_id),
            int(now),
            int(now),
            text(&actor_json),
            Bind::OptInt(input.finance_policy_version),
        ],
    )
    .await?;
    exec_stmt(
        connection,
        "pp_expense_ai_stmt_3",
        &[
            text(&proposal_id),
            text(&actor.company_id),
            text(&actor.user_id),
            text(&month),
            int(now + 15 * 60_000),
            int(now),
        ],
    )
    .await?;
    let result = json!({"id": id, "proposalId": proposal_id, "state": "queued"});
    let inserted = sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,\
         result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) \
         ON CONFLICT(command_id) DO NOTHING",
    )
    .bind(key)
    .bind("expense.ai.prepare")
    .bind(&actor.user_id)
    .bind(&request_hash)
    .bind(id)
    .bind(result.to_string())
    .bind(now)
    .bind(&actor_json)
    .execute(&mut *connection)
    .await
    .map_err(|_| unavailable())?
    .rows_affected();
    if inserted != 1 {
        return Err(idempotency_conflict());
    }
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,\
         record_id,record_version,purpose,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$5,$9,$10) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("people-expense-audit-{key}"))
    .bind(key)
    .bind(&actor.user_id)
    .bind(&actor.assignment_id)
    .bind("expense.ai.prepare")
    .bind("expense")
    .bind(id)
    .bind(claim_version)
    .bind(now)
    .bind(&actor_json)
    .execute(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    let authority: Value = serde_json::from_str(&actor_json).unwrap_or(Value::Null);
    let payload = json!({
        "authority": authority,
        "id": id,
        "state": "queued",
        "companyId": actor.company_id,
        "version": claim_version,
    })
    .to_string();
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,\
         aggregate_version,payload_json,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("people-expense-outbox-{key}"))
    .bind(key)
    .bind("expense.ai.prepare")
    .bind("expense")
    .bind(id)
    .bind(claim_version)
    .bind(payload)
    .bind(now)
    .execute(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    Ok(result)
}

/// Retained `queueExpenseAi` entry: parse, resolve attachment
/// flags, then run the whole queue in one serializable unit.
pub(crate) async fn expense_ai_request(
    pool: DatabasePool,
    cross: std::sync::Arc<ExpenseCrossPorts>,
    actor: &ExpenseActor,
    id: &str,
    body: &Value,
    key: &str,
) -> Result<Value, BusinessError> {
    check_actor(actor)?;
    if !valid_id(id) || !valid_id(key) {
        return Err(invalid());
    }
    let input = parse_ai_input(body)?;
    let flags = cross.attachments.flags(actor).await?;
    let unit_actor = actor.clone();
    let unit_id = id.to_owned();
    let unit_key = key.to_owned();
    business(
        PgUnitOfWork::new(pool)
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = unit_actor.clone();
                let id = unit_id.clone();
                let key = unit_key.clone();
                let cross = cross.clone();
                let input = input.clone();
                Box::pin(async move {
                    tx(ai_request_on(connection, &cross, &actor, &id, &input, &key, flags).await)
                })
            })
            .await,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn month_matches_js_iso_slice() {
        assert_eq!(month_of(0), "1970-01");
        assert_eq!(month_of(1_735_689_600_000), "2025-01");
        assert_eq!(month_of(1_735_689_600_000 + 31 * 86_400_000), "2025-02");
        assert_eq!(month_of(951_782_400_000), "2000-02");
    }

    #[test]
    fn ai_input_parses_route_schema() {
        let ok = parse_ai_input(&json!({
            "expectedVersion": 3,
            "paymentId": null,
            "retry": true,
            "contentAccessConsent": true,
        }))
        .unwrap();
        assert_eq!(ok.expected_version, 3);
        assert_eq!(ok.payment, None);
        assert!(ok.retry);
        assert!(
            parse_ai_input(&json!({"expectedVersion": 0, "contentAccessConsent": true})).is_err()
        );
        assert!(parse_ai_input(&json!({"expectedVersion": 1})).is_err());
        assert!(
            parse_ai_input(
                &json!({"expectedVersion": 1, "contentAccessConsent": true, "paymentId": "Bad Id"})
            )
            .is_err()
        );
    }

    #[tokio::test]
    async fn attachments_flags_mirror_env_verdicts() {
        let actor = ExpenseActor {
            company_id: "company".into(),
            user_id: "u-1".into(),
            assignment_id: "a-1".into(),
            branch_id: None,
            department_id: None,
            reviewer_read: false,
            account_read: false,
            can_manage_people: false,
            can_pay: false,
        };
        let flags = PgExpenseAttachmentsFlags;
        let (readable, read_only) = flags.flags(&actor).await.unwrap();
        let enabled = std::env::var("ERPX_ATTACHMENTS_V2").as_deref() == Ok("true");
        let expect_ro =
            !enabled && std::env::var("ERPX_ATTACHMENTS_READ_ONLY").as_deref() == Ok("true");
        assert_eq!(read_only, expect_ro);
        assert_eq!(readable, enabled || expect_ro);
    }

    #[tokio::test]
    async fn provider_fails_closed_with_retained_message() {
        let actor = ExpenseActor {
            company_id: "company".into(),
            user_id: "u-1".into(),
            assignment_id: "a-1".into(),
            branch_id: None,
            department_id: None,
            reviewer_read: false,
            account_read: false,
            can_manage_people: false,
            can_pay: false,
        };
        let (snapshot, message) = PgExpenseProvider.configuration(&actor).await.unwrap();
        assert_eq!(snapshot, None);
        assert_eq!(
            message.as_deref(),
            Some("AI is unavailable. Continue manually.")
        );
    }

    #[test]
    fn receipt_scope_binds_operation_actor_record_and_company() {
        let actor = ExpenseActor {
            company_id: "company-1".into(),
            user_id: "user-1".into(),
            assignment_id: "a-1".into(),
            branch_id: None,
            department_id: None,
            reviewer_read: false,
            account_read: false,
            can_manage_people: false,
            can_pay: false,
        };
        let authority = r#"{"userId":"user-1","assignmentId":"a-1","companyId":"company-1"}"#;
        assert!(receipt_scope_matches(
            Some("expense.ai.prepare"),
            Some("user-1"),
            Some("e-1"),
            Some(authority),
            &actor,
            "e-1",
        ));
        assert!(receipt_scope_matches(
            Some("expense.ai.prepare"),
            Some("user-1"),
            Some("e-1"),
            None,
            &actor,
            "e-1",
        ));
        assert!(!receipt_scope_matches(
            Some("expense.submit"),
            Some("user-1"),
            Some("e-1"),
            Some(authority),
            &actor,
            "e-1",
        ));
        assert!(!receipt_scope_matches(
            Some("expense.ai.prepare"),
            Some("other-user"),
            Some("e-1"),
            Some(authority),
            &actor,
            "e-1",
        ));
        assert!(!receipt_scope_matches(
            Some("expense.ai.prepare"),
            Some("user-1"),
            Some("e-2"),
            Some(authority),
            &actor,
            "e-1",
        ));
        assert!(!receipt_scope_matches(
            Some("expense.ai.prepare"),
            Some("user-1"),
            Some("e-1"),
            Some(r#"{"userId":"user-1","assignmentId":"a-1","companyId":"company-2"}"#),
            &actor,
            "e-1",
        ));
        assert!(!receipt_scope_matches(
            Some("expense.ai.prepare"),
            Some("user-1"),
            Some("e-1"),
            Some("not-json"),
            &actor,
            "e-1",
        ));
    }
}
