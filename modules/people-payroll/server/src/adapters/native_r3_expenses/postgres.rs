//! sqlx execution for the native R3 expenses reads. This is the only layer
//! in this slice that touches PostgreSQL. Every statement is the exact
//! People-owned registry literal (`native_read_sql`) the retired TypeScript
//! adapters planned, renumbered from `?` to `$n` and bound in the retired
//! order; cross-owner facts (approval views, payers, staff, purchase) arrive
//! through `ExpenseCrossPorts`.
//!
//! Census of the retired `GET /expenses/{...path}` handler:
//! - `[]` → `listExpenses` + `expenseOptions` (implemented below);
//! - `[{id}]` → `expenseDetail` bundle (implemented below);
//! - `[{id}, "ai"]` → `readExpenseAiStatus` (implemented below);
//! - anything else → 404 `NOT_FOUND` "Expense route not found." (domain).
//! `POST /expenses/preview` → `previewExpense` (native in application.rs;
//! its `staff` / `route` ports are the Pg ports below). Legacy draft
//! decoration's department blocker is the Pg department port below.
//! Every `POST /expenses/{...path}` branch is a write and stays with the
//! retired TypeScript handlers behind `ExpenseCommandPort` / AI request.

use super::application::{
    AiStatusFacts, ExpenseAiPort, ExpenseCrossPorts, ExpenseDepartmentPort, ExpenseOptionsPort,
    ExpenseOwnerRead, ExpensePeoplePort, ExpensePreviewRoutePort, ExpensePurchasePort,
    ExpenseStaffPort, OwnerFuture, StaffFacts, assemble_ai_status, employment_facts,
};
use super::domain::{
    ExpenseActor, apply_legacy_fields, apply_purchase_presentation, apply_setup_fields,
    apply_workflow_fields, expense_not_found_claim, expense_not_found_workspace,
    filter_permitted_actions, invalid, missing_requirements, payment_changed,
    receipt_missing_message, ts_permitted_actions, unavailable, valid_id, vbool, vnum, vstr,
};
#[allow(unused_imports)]
use crate::adapters::expense_ports::PgExpenseDepartmentPort;
use crate::adapters::expense_route::{
    ExpenseDepartmentPort as RouteExpenseDepartmentPort, ExpensePurchasedAccess, RouteStepFact,
    SpendingKind, expense_purchased_access, expense_route,
};
use crate::adapters::native_read_sql as rd;
use crate::adapters::staff_facts::{StaffPersonFact, staff_people};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::{AssertSqlSafe, Column as _, PgConnection, Row};
use std::collections::BTreeMap;

/// Renumber sequential registry placeholders (`?`, `?::text`, …) to the
/// `$1..$n` form sqlx prepares. Registry literals contain no string-literal
/// `?` (pinned by the registry bind-count tests).
pub fn renumber(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut next = 1usize;
    for ch in sql.chars() {
        if ch == '?' {
            out.push('$');
            out.push_str(&next.to_string());
            next += 1;
        } else {
            out.push(ch);
        }
    }
    out
}

#[derive(Clone, Debug)]
enum OwnedBind {
    Text(String),
    OptText(Option<String>),
    Int(i64),
}

fn text(value: &str) -> OwnedBind {
    OwnedBind::Text(value.to_owned())
}

fn opt_text(value: Option<&str>) -> OwnedBind {
    OwnedBind::OptText(value.map(str::to_owned))
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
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
        "INT8" | "INT4" | "INT2" | "OID" => {
            let value = row
                .try_get::<Option<i64>, _>(index)
                .ok()
                .flatten()
                .or_else(|| {
                    row.try_get::<Option<i32>, _>(index)
                        .ok()
                        .flatten()
                        .map(i64::from)
                });
            match value {
                Some(number) => Ok(json!(number)),
                None => {
                    row.try_get::<Option<i64>, _>(index)
                        .map_err(|_| unavailable())?;
                    Ok(Value::Null)
                }
            }
        }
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
                        serde_json::from_str::<Value>(&raw).unwrap_or_else(|_| Value::String(raw))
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

/// Pack rows into JSON objects in column order; a later duplicate column
/// (the registry `COALESCE(... claimant_user_id)` alias) wins, matching the
/// retired driver row shape.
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
    binds: &[OwnedBind],
) -> Result<Vec<Value>, BusinessError> {
    let statement = rd::read_statement(kind).ok_or_else(unavailable)?;
    if statement.bind_count != binds.len() {
        return Err(unavailable());
    }
    let sql = renumber(statement.sql);
    let mut query = sqlx::query(AssertSqlSafe(sql.as_str()));
    for bind in binds {
        query = match bind {
            OwnedBind::Text(value) => query.bind(value.as_str()),
            OwnedBind::OptText(value) => query.bind(value.as_deref()),
            OwnedBind::Int(value) => query.bind(*value),
        };
    }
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

/// Exact retired `visibility(actor)` binds for the visible-list statement.
fn visibility_binds(actor: &ExpenseActor, now: i64) -> Vec<OwnedBind> {
    vec![
        text(&actor.company_id),
        text(&actor.user_id),
        text(&actor.user_id),
        text(&actor.user_id),
        text(&actor.user_id),
        text(&actor.assignment_id),
        opt_text(actor.branch_id.as_deref()),
        opt_text(actor.branch_id.as_deref()),
        opt_text(actor.department_id.as_deref()),
        opt_text(actor.department_id.as_deref()),
        OwnedBind::Int(i64::from(actor.account_read)),
        text(&actor.assignment_id),
        OwnedBind::Int(now),
        OwnedBind::Int(now),
        text(&actor.assignment_id),
        text(&actor.user_id),
    ]
}

fn check_actor(actor: &ExpenseActor) -> Result<(), BusinessError> {
    if !valid_id(&actor.company_id) || actor.user_id.is_empty() || actor.user_id.len() > 200 {
        return Err(invalid());
    }
    Ok(())
}

fn people_binds(actor: &ExpenseActor) -> Vec<OwnedBind> {
    vec![
        text(&actor.company_id),
        text(&actor.user_id),
        opt_text(actor.branch_id.as_deref()),
        opt_text(actor.branch_id.as_deref()),
        opt_text(actor.department_id.as_deref()),
        opt_text(actor.department_id.as_deref()),
        OwnedBind::Int(i64::from(actor.can_manage_people)),
    ]
}

async fn fetch_people(
    connection: &mut PgConnection,
    actor: &ExpenseActor,
) -> Result<Vec<Value>, BusinessError> {
    fetch(
        connection,
        rd::RD_EXPENSE_PEOPLE_OPTIONS,
        &people_binds(actor),
    )
    .await
}

async fn visible_rows(
    connection: &mut PgConnection,
    actor: &ExpenseActor,
    now: i64,
) -> Result<Vec<Value>, BusinessError> {
    fetch(
        connection,
        rd::RD_EXPENSE_VISIBLE_LIST,
        &visibility_binds(actor, now),
    )
    .await
}

async fn visible_row(
    connection: &mut PgConnection,
    actor: &ExpenseActor,
    id: &str,
    now: i64,
) -> Result<Option<Value>, BusinessError> {
    let mut binds = vec![text(id)];
    binds.extend(visibility_binds(actor, now));
    Ok(fetch(connection, rd::RD_EXPENSE_VISIBLE_ROW, &binds)
        .await?
        .into_iter()
        .next())
}

/// Retired `currentExpenseReader`: requesters and legacy rows always pass;
/// workflow-version-2 rows need audit assignment, participation, or a
/// current approval decision.
async fn can_read(
    connection: &mut PgConnection,
    actor: &ExpenseActor,
    row: &Value,
    cross: &ExpenseCrossPorts,
    now: i64,
) -> Result<bool, BusinessError> {
    if vnum(row, "workflow_version") != Some(2) {
        return Ok(true);
    }
    let user = actor.user_id.as_str();
    if [
        vstr(row, "claimant_user_id"),
        vstr(row, "created_by"),
        vstr(row, "approved_by"),
    ]
    .iter()
    .any(|value| *value == Some(user))
    {
        return Ok(true);
    }
    let audit = fetch(
        connection,
        rd::RD_EXPENSE_AUDIT_ASSIGNMENT,
        &[
            text(&actor.company_id),
            text(&actor.assignment_id),
            OwnedBind::Int(now),
            OwnedBind::Int(now),
            opt_text(vstr(row, "branch_id")),
            opt_text(vstr(row, "department_id")),
        ],
    )
    .await?;
    if !audit.is_empty() {
        return Ok(true);
    }
    let participant = fetch(
        connection,
        rd::RD_EXPENSE_PARTICIPANT,
        &[
            text(vstr(row, "id").unwrap_or_default()),
            text(&actor.company_id),
            text(user),
        ],
    )
    .await?;
    if !participant.is_empty() {
        return Ok(true);
    }
    let id = vstr(row, "id").unwrap_or_default().to_owned();
    Ok(vbool(&cross.approval.view(actor, &id).await?, "canDecide"))
}

/// The receipt registry statements are bare `EXISTS(...)` fragments;
/// wrap them so sqlx can prepare them, keeping the exact predicate.
async fn fetch_exists(
    connection: &mut PgConnection,
    kind: &str,
    binds: &[OwnedBind],
) -> Result<bool, BusinessError> {
    let statement = rd::read_statement(kind).ok_or_else(unavailable)?;
    if statement.bind_count != binds.len() {
        return Err(unavailable());
    }
    let sql = format!("SELECT ({}) present", renumber(statement.sql));
    let mut query = sqlx::query(AssertSqlSafe(sql.as_str()));
    for bind in binds {
        query = match bind {
            OwnedBind::Text(value) => query.bind(value.as_str()),
            OwnedBind::OptText(value) => query.bind(value.as_deref()),
            OwnedBind::Int(value) => query.bind(*value),
        };
    }
    let rows = query
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let values = rows_to_values(&rows)?;
    Ok(values.first().is_some_and(|row| vbool(row, "present")))
}

async fn has_receipt(
    connection: &mut PgConnection,
    id: &str,
    readable_v2: bool,
) -> Result<bool, BusinessError> {
    let kind = if readable_v2 {
        rd::RD_EXPENSE_ATTACHMENTS_RECEIPT_CURRENT
    } else {
        rd::RD_EXPENSE_ATTACHMENTS_RECEIPT_LEGACY
    };
    fetch_exists(connection, kind, &[text(id)]).await
}

/// Retired `approvalFields` decoration for one visible row.
async fn decorate(
    connection: &mut PgConnection,
    actor: &ExpenseActor,
    row: Value,
    cross: &ExpenseCrossPorts,
) -> Result<Value, BusinessError> {
    let (readable_v2, _read_only_v2) = cross.attachments.flags(actor).await?;
    let cancelled = !row.get("cancelled_at").is_none_or(Value::is_null);
    let draft_like = matches!(vstr(&row, "status"), Some("draft" | "rejected")) && !cancelled;
    if vnum(&row, "workflow_version") == Some(2) && draft_like {
        let claimant = vstr(&row, "claimant_user_id").unwrap_or("null").to_owned();
        let staff = cross.staff.facts(actor, &claimant).await;
        let employment = employment_facts(match &staff {
            Ok(facts) => Ok(facts),
            Err(error) => Err(error),
        });
        let mut missing = missing_requirements(&row, &employment);
        let id = vstr(&row, "id").unwrap_or_default().to_owned();
        if !has_receipt(connection, &id, readable_v2).await? {
            missing.push(receipt_missing_message(&row));
        }
        return Ok(apply_setup_fields(row, &missing));
    }
    let id = vstr(&row, "id").unwrap_or_default().to_owned();
    if vnum(&row, "workflow_version") == Some(2) {
        let view = cross.approval.view(actor, &id).await?;
        let payers = if vstr(&row, "workflow_stage") == Some("payment") {
            cross.payers.payers(actor, &row).await?
        } else {
            Vec::new()
        };
        let flow = cross.approval.flow(actor, &id).await?;
        return Ok(apply_workflow_fields(
            row,
            &actor.user_id,
            &view,
            &payers,
            &flow,
        ));
    }
    let view = cross.approval.view(actor, &id).await?;
    let blocked = if draft_like {
        cross.department.blocked_reason(actor, &row).await?
    } else {
        vstr(&view, "blockedReason").map(str::to_owned)
    };
    Ok(apply_legacy_fields(row, &view, blocked))
}

async fn legacy_init(
    actor: &ExpenseActor,
    cross: &ExpenseCrossPorts,
    ids: &[Value],
) -> Result<(), BusinessError> {
    for row in ids {
        if let Some(id) = vstr(row, "id") {
            cross.approval.view(actor, id).await?;
        }
    }
    Ok(())
}

/// Clone the port bundle so transaction closures own their captures.
fn owned_cross(cross: &ExpenseCrossPorts) -> std::sync::Arc<ExpenseCrossPorts> {
    std::sync::Arc::new(ExpenseCrossPorts {
        approval: cross.approval.clone(),
        payers: cross.payers.clone(),
        purchase: cross.purchase.clone(),
        department: cross.department.clone(),
        staff: cross.staff.clone(),
        route: cross.route.clone(),
        provider: cross.provider.clone(),
        heartbeat: cross.heartbeat.clone(),
        ai_allowed: cross.ai_allowed.clone(),
        attachments: cross.attachments.clone(),
    })
}

pub struct PgExpenseOwnerRead {
    pool: DatabasePool,
}

impl PgExpenseOwnerRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

async fn decorated_row(
    connection: &mut PgConnection,
    actor: &ExpenseActor,
    id: &str,
    cross: &ExpenseCrossPorts,
    now: i64,
) -> Result<Value, BusinessError> {
    let legacy = fetch(
        connection,
        rd::RD_EXPENSE_LEGACY_VERSION_ROW,
        &[text(id), text(&actor.company_id)],
    )
    .await?;
    if !legacy.is_empty() {
        cross.approval.view(actor, id).await?;
    }
    let Some(row) = visible_row(connection, actor, id, now).await? else {
        return Err(expense_not_found_workspace());
    };
    if !can_read(connection, actor, &row, cross, now).await? {
        return Err(expense_not_found_workspace());
    }
    decorate(connection, actor, row, cross).await
}

impl ExpenseOwnerRead for PgExpenseOwnerRead {
    fn list<'a>(
        &'a self,
        actor: &'a ExpenseActor,
        cross: &'a ExpenseCrossPorts,
    ) -> OwnerFuture<'a, Vec<Value>> {
        let checked = check_actor(actor);
        let actor = actor.clone();
        let cross_owned = owned_cross(cross);
        Box::pin(async move {
            checked?;
            let now = now_ms();
            let unit = PgUnitOfWork::new(self.pool.clone());
            let unit_actor = actor.clone();
            let unit_cross = cross_owned.clone();
            let rows = business(
                unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let actor = unit_actor.clone();
                    let cross = unit_cross.clone();
                    Box::pin(async move {
                        let legacy_ids = fetch(
                            connection,
                            rd::RD_EXPENSE_LEGACY_IDS,
                            &[text(&actor.company_id)],
                        )
                        .await
                        .map_err(PgTransactionError::Business)?;
                        legacy_init(&actor, &cross, &legacy_ids)
                            .await
                            .map_err(PgTransactionError::Business)?;
                        let visible = visible_rows(connection, &actor, now)
                            .await
                            .map_err(PgTransactionError::Business)?;
                        let mut decorated = Vec::new();
                        for row in visible {
                            if can_read(connection, &actor, &row, &cross, now)
                                .await
                                .map_err(PgTransactionError::Business)?
                            {
                                decorated.push(
                                    decorate(connection, &actor, row, &cross)
                                        .await
                                        .map_err(PgTransactionError::Business)?,
                                );
                            }
                        }
                        Ok(decorated)
                    })
                })
                .await,
            )?;
            let access = cross_owned.purchase.access(&actor).await?;
            Ok(apply_purchase_presentation(rows, access))
        })
    }

    fn detail<'a>(
        &'a self,
        actor: &'a ExpenseActor,
        id: &'a str,
        cross: &'a ExpenseCrossPorts,
    ) -> OwnerFuture<'a, Value> {
        let checked = check_actor(actor);
        let actor = actor.clone();
        let id = id.to_owned();
        let cross_owned = owned_cross(cross);
        Box::pin(async move {
            checked?;
            if !valid_id(&id) {
                return Err(invalid());
            }
            let now = now_ms();
            let unit = PgUnitOfWork::new(self.pool.clone());
            let unit_actor = actor.clone();
            let unit_id = id.clone();
            let unit_cross = cross_owned.clone();
            let row = business(
                unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let actor = unit_actor.clone();
                    let id = unit_id.clone();
                    let cross = unit_cross.clone();
                    Box::pin(async move {
                        decorated_row(connection, &actor, &id, &cross, now)
                            .await
                            .map_err(PgTransactionError::Business)
                    })
                })
                .await,
            )?;
            let access = cross_owned.purchase.access(&actor).await?;
            Ok(apply_purchase_presentation(vec![row], access).remove(0))
        })
    }

    fn detail_bundle<'a>(
        &'a self,
        actor: &'a ExpenseActor,
        id: &'a str,
        cross: &'a ExpenseCrossPorts,
    ) -> OwnerFuture<'a, Value> {
        let checked = check_actor(actor);
        let actor = actor.clone();
        let id = id.to_owned();
        let cross_owned = owned_cross(cross);
        Box::pin(async move {
            checked?;
            if !valid_id(&id) {
                return Err(invalid());
            }
            let now = now_ms();
            let unit = PgUnitOfWork::new(self.pool.clone());
            let actor_inner = actor.clone();
            let id_inner = id.clone();
            let unit_cross = cross_owned.clone();
            let parts = business(
                unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let actor = actor_inner.clone();
                    let id = id_inner.clone();
                    let cross = unit_cross.clone();
                    Box::pin(async move {
                        let expense = decorated_row(connection, &actor, &id, &cross, now)
                            .await
                            .map_err(PgTransactionError::Business)?;
                        let (readable_v2, read_only_v2) = cross
                            .attachments
                            .flags(&actor)
                            .await
                            .map_err(PgTransactionError::Business)?;
                        let claim_kind = if readable_v2 {
                            rd::RD_EXPENSE_ATTACHMENTS_CLAIM_CURRENT
                        } else {
                            rd::RD_EXPENSE_ATTACHMENTS_CLAIM_LEGACY
                        };
                        let attachments = fetch(connection, claim_kind, &[text(&id)])
                            .await
                            .map_err(PgTransactionError::Business)?;
                        let invoice_id =
                            expense.get("invoice_id").filter(|v| !v.is_null()).cloned();
                        let history = fetch(
                            connection,
                            rd::RD_EXPENSE_HISTORY,
                            &[
                                text(&actor.company_id),
                                text(&id),
                                OwnedBind::OptText(
                                    invoice_id
                                        .as_ref()
                                        .and_then(Value::as_str)
                                        .map(str::to_owned),
                                ),
                            ],
                        )
                        .await
                        .map_err(PgTransactionError::Business)?;
                        let payments = fetch(
                            connection,
                            rd::RD_EXPENSE_PAYMENTS,
                            &[OwnedBind::OptText(
                                invoice_id
                                    .as_ref()
                                    .and_then(Value::as_str)
                                    .map(str::to_owned),
                            )],
                        )
                        .await
                        .map_err(PgTransactionError::Business)?;
                        let decisions = fetch(
                            connection,
                            rd::RD_EXPENSE_DECISIONS,
                            &[text(&actor.company_id), text(&id)],
                        )
                        .await
                        .map_err(PgTransactionError::Business)?;
                        let payment_drafts = fetch(
                            connection,
                            rd::RD_EXPENSE_PAYMENT_DRAFTS,
                            &[text(&id), text(&actor.company_id)],
                        )
                        .await
                        .map_err(PgTransactionError::Business)?;
                        let payment_kind = if !readable_v2 {
                            rd::RD_EXPENSE_ATTACHMENTS_PAYMENT_LEGACY
                        } else if read_only_v2 {
                            rd::RD_EXPENSE_ATTACHMENTS_PAYMENT_BOUND
                        } else {
                            rd::RD_EXPENSE_ATTACHMENTS_PAYMENT_DRAFT
                        };
                        let payment_attachments = fetch(
                            connection,
                            payment_kind,
                            &[text(&id), text(&actor.company_id)],
                        )
                        .await
                        .map_err(PgTransactionError::Business)?;
                        let treasury = fetch(
                            connection,
                            rd::RD_EXPENSE_TREASURY_AUTHORITY,
                            &[
                                text(&id),
                                text(&actor.company_id),
                                text(&actor.assignment_id),
                                text(&actor.user_id),
                            ],
                        )
                        .await
                        .map_err(PgTransactionError::Business)?;
                        Ok((
                            expense,
                            attachments,
                            history,
                            payments,
                            decisions,
                            payment_drafts,
                            payment_attachments,
                            !treasury.is_empty(),
                        ))
                    })
                })
                .await,
            )?;
            let (
                expense,
                attachments,
                history,
                payments,
                decisions,
                mut payment_drafts,
                payment_attachments,
                treasury_ok,
            ) = parts;
            let access = cross_owned.purchase.access(&actor).await?;
            let presented = apply_purchase_presentation(vec![expense.clone()], access).remove(0);
            let settle_existing = access.is_none_or(|(_, settle)| settle);
            let mut can_cancel = vnum(&expense, "workflow_version") == Some(2)
                && matches!(
                    vstr(&expense, "status"),
                    Some("posted" | "reimbursed" | "cancelled")
                )
                && !expense.get("invoice_id").is_none_or(Value::is_null)
                && !expense.get("journal_id").is_none_or(Value::is_null)
                && actor.can_pay
                && settle_existing;
            if can_cancel {
                let payers = cross_owned.payers.payers(&actor, &expense).await?;
                can_cancel = payers.iter().any(|payer| payer == &actor.user_id) && treasury_ok;
            }
            for draft in &mut payment_drafts {
                let flag = can_cancel
                    && vnum(draft, "native_preparation") == Some(1)
                    && vstr(draft, "status") == Some("draft")
                    && draft.get("payment_id").is_none_or(Value::is_null);
                if let Some(object) = draft.as_object_mut() {
                    object.insert("can_cancel_payment".to_owned(), json!(i64::from(flag)));
                }
            }
            let permitted =
                filter_permitted_actions(ts_permitted_actions(&actor.user_id, &presented), access);
            let approval = cross_owned.approval.view(&actor, &id).await?;
            Ok(json!({
                "paymentDrafts": payment_drafts,
                "paymentAttachments": payment_attachments,
                "approval": approval,
                "permittedActions": permitted,
                "expense": presented,
                "attachments": attachments,
                "history": history,
                "payments": payments,
                "decisions": decisions,
            }))
        })
    }
}

pub struct PgExpensePeople {
    pool: DatabasePool,
}

impl PgExpensePeople {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl ExpensePeoplePort for PgExpensePeople {
    fn people<'a>(&'a self, actor: &'a ExpenseActor) -> OwnerFuture<'a, Vec<Value>> {
        let checked = check_actor(actor);
        let actor = actor.clone();
        Box::pin(async move {
            checked?;
            let unit = PgUnitOfWork::new(self.pool.clone());
            business(
                unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let actor = actor.clone();
                    Box::pin(async move {
                        fetch_people(connection, &actor)
                            .await
                            .map_err(PgTransactionError::Business)
                    })
                })
                .await,
            )
        })
    }
}

/// Retained `activeStaff` link failure (`STAFF_LINK_REQUIRED` 409).
fn staff_link_error(multiple: bool) -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "STAFF_LINK_REQUIRED",
        if multiple {
            "Multiple active engagements need correction before this action."
        } else {
            "An active employee or contractor engagement and account are required in this company."
        },
    )
}

/// The one active staff row for a claimant (`activeStaff` exactly-one
/// rule over the retained `staff_people` roster).
fn pick_staff<'a>(
    people: &'a [StaffPersonFact],
    claimant: &str,
) -> Result<&'a StaffPersonFact, BusinessError> {
    let mut rows = people.iter().filter(|person| person.user_id == claimant);
    match (rows.next(), rows.next()) {
        (Some(one), None) => Ok(one),
        (Some(_), Some(_)) => Err(staff_link_error(true)),
        _ => Err(staff_link_error(false)),
    }
}

/// Owner Pg staff port: retained `activeStaff` scope/dates (exactly one
/// current engagement, else `STAFF_LINK_REQUIRED`) plus the active-level
/// fact behind the draft setup decoration (`nativeExpenseEmployment`:
/// engagement dates and the `people_payroll_rd_expense_active_level`
/// plan over the staff level).
pub struct PgExpenseStaff {
    pool: DatabasePool,
}

impl PgExpenseStaff {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl ExpenseStaffPort for PgExpenseStaff {
    fn facts<'a>(
        &'a self,
        actor: &'a ExpenseActor,
        claimant: &'a str,
    ) -> OwnerFuture<'a, StaffFacts> {
        let checked = check_actor(actor);
        let actor = actor.clone();
        let claimant = claimant.to_owned();
        Box::pin(async move {
            checked?;
            let unit = PgUnitOfWork::new(self.pool.clone());
            business(
                unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let actor = actor.clone();
                    let claimant = claimant.clone();
                    Box::pin(async move {
                        let people = staff_people(connection, &actor.company_id)
                            .await
                            .map_err(|_| PgTransactionError::Business(unavailable()))?;
                        let staff = pick_staff(&people, &claimant)
                            .map_err(PgTransactionError::Business)?
                            .clone();
                        let row = sqlx::query(
                            "SELECT start_date::text start_date,end_date::text end_date FROM hr_engagements WHERE id=$1 AND company_id=$2",
                        )
                        .bind(&staff.engagement_id)
                        .bind(&actor.company_id)
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| PgTransactionError::Business(unavailable()))?
                        .ok_or_else(|| PgTransactionError::Business(unavailable()))?;
                        let level_active = match staff.level_id.as_deref() {
                            None => false,
                            Some(level) => {
                                let statement = rd::read_statement(rd::RD_EXPENSE_ACTIVE_LEVEL)
                                    .ok_or_else(|| PgTransactionError::Business(unavailable()))?;
                                if statement.bind_count != 2 {
                                    return Err(PgTransactionError::Business(unavailable()));
                                }
                                sqlx::query(sqlx::AssertSqlSafe(renumber(statement.sql)))
                                    .bind(level)
                                    .bind(&actor.company_id)
                                    .fetch_optional(&mut *connection)
                                    .await
                                    .map_err(|_| PgTransactionError::Business(unavailable()))?
                                    .is_some()
                            }
                        };
                        Ok(StaffFacts {
                            branch_id: staff.branch_id.clone(),
                            department_id: staff.department_id.clone(),
                            start_date: Some(
                                row.try_get("start_date")
                                    .map_err(|_| PgTransactionError::Business(unavailable()))?,
                            ),
                            end_date: row
                                .try_get("end_date")
                                .map_err(|_| PgTransactionError::Business(unavailable()))?,
                            level_active,
                        })
                    })
                })
                .await,
            )
        })
    }
}

/// `encodeURIComponent`, as used by the retained setup path.
fn encode_uri_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Retained `namedRoute` assembly (`records-server` request-preview):
/// label from stage (or authority) with underscores as spaces, legal
/// name or "Eligible reviewer", one blocker for a blocked route, and
/// the actor profile path.
fn named_route_value(
    actor_user_id: &str,
    steps: &[RouteStepFact],
    names: &BTreeMap<String, String>,
    blocked_reason: Option<&str>,
) -> Value {
    json!({
        "steps": steps
            .iter()
            .map(|step| json!({
                "label": step.stage.as_deref().unwrap_or(step.authority.as_str()).replace('_', " "),
                "person": names
                    .get(&step.user_id)
                    .cloned()
                    .unwrap_or_else(|| "Eligible reviewer".to_owned()),
            }))
            .collect::<Vec<_>>(),
        "blockers": blocked_reason
            .filter(|reason| !reason.is_empty())
            .map(|reason| vec![json!(reason)])
            .unwrap_or_default(),
        "setupPath": format!("/profiles/{}", encode_uri_component(actor_user_id)),
    })
}

/// Legal-names statement: the Records request-preview owner read
/// `people_payroll_rd_records_request_legal_names_any` (company, then
/// comma-joined step user ids).
const SQL_LEGAL_NAMES: &str = "SELECT user_id,legal_name FROM hr_people \
 WHERE company_id=$1 AND merged_into_id IS NULL AND user_id = ANY(string_to_array($2::text,','))";

/// Owner Pg preview-route port: retained `expenseRoute` (modern
/// spending route over the owner `PgExpenseDepartmentPort`) followed
/// by the retained `namedRoute` assembly.
pub struct PgExpensePreviewRoute {
    pool: DatabasePool,
}

impl PgExpensePreviewRoute {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl ExpensePreviewRoutePort for PgExpensePreviewRoute {
    fn route<'a>(
        &'a self,
        actor: &'a ExpenseActor,
        claimant: &'a str,
        preparers: &'a [String],
        request_kind: &'a str,
    ) -> OwnerFuture<'a, Value> {
        let checked = check_actor(actor);
        let kind = SpendingKind::parse(request_kind).ok_or_else(invalid);
        let actor = actor.clone();
        let claimant = claimant.to_owned();
        let preparers = preparers.to_vec();
        Box::pin(async move {
            checked?;
            let kind = kind?;
            let unit = PgUnitOfWork::new(self.pool.clone());
            business(
                unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let actor = actor.clone();
                    let claimant = claimant.clone();
                    let preparers = preparers.clone();
                    Box::pin(async move {
                        let mut department = PgExpenseDepartmentPort;
                        let route = expense_route(
                            connection,
                            &mut department,
                            &actor.company_id,
                            &claimant,
                            &preparers,
                            false,
                            kind,
                            TimestampMillis::new(now_ms()),
                        )
                        .await?;
                        let ids: Vec<String> = route
                            .steps
                            .iter()
                            .map(|step| step.user_id.clone())
                            .collect();
                        let mut names = BTreeMap::new();
                        if !ids.is_empty() {
                            let rows = sqlx::query(AssertSqlSafe(SQL_LEGAL_NAMES))
                                .bind(&actor.company_id)
                                .bind(ids.join(","))
                                .fetch_all(&mut *connection)
                                .await
                                .map_err(|_| PgTransactionError::Business(unavailable()))?;
                            for row in &rows {
                                names.insert(
                                    row.try_get::<String, _>("user_id")
                                        .map_err(|_| PgTransactionError::Business(unavailable()))?,
                                    row.try_get::<String, _>("legal_name")
                                        .map_err(|_| PgTransactionError::Business(unavailable()))?,
                                );
                            }
                        }
                        Ok(named_route_value(
                            &actor.user_id,
                            &route.steps,
                            &names,
                            route.blocked_reason.as_deref(),
                        ))
                    })
                })
                .await,
            )
        })
    }
}

/// Retained department-route facts for one row (`expense-read.ts`):
/// claimant (else creator) is the requester, preparer (else creator)
/// is excluded.
fn dept_facts(row: &Value) -> Result<(String, Vec<String>), BusinessError> {
    let created = vstr(row, "created_by");
    let user = vstr(row, "claimant_user_id")
        .or(created)
        .ok_or_else(unavailable)?;
    let excluded = vstr(row, "prepared_by")
        .or(created)
        .map(str::to_owned)
        .into_iter()
        .collect();
    Ok((user.to_owned(), excluded))
}

/// Owner Pg department port: retained `departmentRoute` blocked
/// reason for legacy draft/rejected decoration, over the owner
/// `PgExpenseDepartmentPort` department route.
pub struct PgExpenseDepartment {
    pool: DatabasePool,
}

impl PgExpenseDepartment {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl ExpenseDepartmentPort for PgExpenseDepartment {
    fn blocked_reason<'a>(
        &'a self,
        actor: &'a ExpenseActor,
        row: &'a Value,
    ) -> OwnerFuture<'a, Option<String>> {
        let checked = check_actor(actor);
        let actor = actor.clone();
        let facts = dept_facts(row);
        Box::pin(async move {
            checked?;
            let (user, excluded) = facts?;
            let unit = PgUnitOfWork::new(self.pool.clone());
            business(
                unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let actor = actor.clone();
                    let user = user.clone();
                    let excluded = excluded.clone();
                    Box::pin(async move {
                        let mut department = PgExpenseDepartmentPort;
                        let route = department
                            .department_route(connection, &actor.company_id, &user, &excluded)
                            .await?;
                        Ok(route.blocked_reason)
                    })
                })
                .await,
            )
        })
    }
}

/// Retained `people.expenses` purchased access for one company
/// (`expensePurchaseControls`): enforcement disabled reads `None`
/// (unrestricted), shadow admits every purpose, and enforced
/// evaluates the Commercial catalogue over the owner
/// [`expense_purchased_access`] fact, refusing a denied history
/// purpose exactly as the retained purchased read did. The port
/// signature carries no connection, so each call runs its own
/// short unit over the Holding pool.
fn purchase_tuple(access: Option<ExpensePurchasedAccess>) -> Option<(bool, bool)> {
    access.map(|fact| (fact.new_work, fact.settle_existing))
}

pub struct PgExpensePurchase {
    pool: DatabasePool,
}

impl PgExpensePurchase {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl ExpensePurchasePort for PgExpensePurchase {
    fn access<'a>(&'a self, actor: &'a ExpenseActor) -> OwnerFuture<'a, Option<(bool, bool)>> {
        let checked = check_actor(actor);
        let actor = actor.clone();
        Box::pin(async move {
            checked?;
            let now = TimestampMillis::new(now_ms());
            let company = actor.company_id.clone();
            let unit = PgUnitOfWork::new(self.pool.clone());
            business(
                unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let company = company.clone();
                    Box::pin(async move {
                        let access = expense_purchased_access(connection, &company, now).await?;
                        Ok(purchase_tuple(access))
                    })
                })
                .await,
            )
        })
    }
}

pub struct PgExpenseOptions {
    pool: DatabasePool,
}

impl PgExpenseOptions {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl ExpenseOptionsPort for PgExpenseOptions {
    fn options<'a>(&'a self, actor: &'a ExpenseActor) -> OwnerFuture<'a, Value> {
        let checked = check_actor(actor);
        let actor = actor.clone();
        Box::pin(async move {
            checked?;
            let now = now_ms();
            let unit = PgUnitOfWork::new(self.pool.clone());
            let unit_actor = actor.clone();
            let (people, accounts, periods, payees) = business(
                unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let actor = unit_actor.clone();
                    Box::pin(async move {
                        let people = fetch_people(connection, &actor)
                            .await
                            .map_err(PgTransactionError::Business)?;
                        let accounts = fetch(
                            connection,
                            rd::RD_EXPENSE_ACCOUNTS,
                            &[text(&actor.company_id)],
                        )
                        .await
                        .map_err(PgTransactionError::Business)?;
                        let periods = fetch(
                            connection,
                            rd::RD_EXPENSE_OPEN_PERIODS,
                            &[
                                text(&actor.company_id),
                                text(&actor.company_id),
                                text(&actor.assignment_id),
                                OwnedBind::Int(now),
                                OwnedBind::Int(now),
                            ],
                        )
                        .await
                        .map_err(PgTransactionError::Business)?;
                        let payees = fetch(
                            connection,
                            rd::RD_EXPENSE_PAYEES,
                            &[text(&actor.company_id)],
                        )
                        .await
                        .map_err(PgTransactionError::Business)?;
                        Ok((people, accounts, periods, payees))
                    })
                })
                .await,
            )?;
            Ok(json!({
                "people": people,
                "accounts": accounts,
                "periods": periods,
                "payees": payees,
                "selfUserId": actor.user_id,
                "companyId": actor.company_id,
                "assignmentId": actor.assignment_id,
            }))
        })
    }
}

pub struct PgExpenseAiStatus {
    pool: DatabasePool,
    cross: std::sync::Arc<ExpenseCrossPorts>,
}

impl PgExpenseAiStatus {
    pub fn new(pool: DatabasePool, cross: std::sync::Arc<ExpenseCrossPorts>) -> Self {
        Self { pool, cross }
    }
}

fn sha256_hex(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

impl ExpenseAiPort for PgExpenseAiStatus {
    fn status<'a>(
        &'a self,
        actor: &'a ExpenseActor,
        id: &'a str,
        payment: Option<&'a str>,
    ) -> OwnerFuture<'a, Value> {
        let checked = check_actor(actor);
        let actor = actor.clone();
        let id = id.to_owned();
        let payment_owned = payment.map(str::to_owned);
        let cross = self.cross.clone();
        Box::pin(async move {
            checked?;
            if !valid_id(&id) {
                return Err(invalid());
            }
            let (readable_v2, read_only_v2) = cross.attachments.flags(&actor).await?;
            let now = now_ms();
            let unit = PgUnitOfWork::new(self.pool.clone());
            let actor_inner = actor.clone();
            let id_inner = id.clone();
            let payment_inner = payment_owned.clone();
            let facts = business(
                unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let actor = actor_inner.clone();
                    let id = id_inner.clone();
                    let payment = payment_inner.clone();
                    Box::pin(async move {
                        if visible_row(connection, &actor, &id, now)
                            .await
                            .map_err(PgTransactionError::Business)?
                            .is_none()
                        {
                            return Err(PgTransactionError::Business(expense_not_found_workspace()));
                        }
                        let claim_rows = fetch(
                            connection,
                            rd::RD_EXPENSE_AI_CLAIM,
                            &[text(&id), text(&actor.company_id)],
                        )
                        .await
                        .map_err(PgTransactionError::Business)?;
                        let Some(claim) = claim_rows.into_iter().next() else {
                            return Err(PgTransactionError::Business(expense_not_found_claim()));
                        };
                        let payment_version = match &payment {
                            Some(payment_id) => {
                                let rows = fetch(
                                    connection,
                                    rd::RD_EXPENSE_AI_PAYMENT,
                                    &[
                                        text(payment_id),
                                        text(&id),
                                        text(&actor.company_id),
                                    ],
                                )
                                .await
                                .map_err(PgTransactionError::Business)?;
                                let Some(row) = rows.into_iter().next() else {
                                    return Err(PgTransactionError::Business(payment_changed()));
                                };
                                vnum(&row, "version")
                            }
                            None => None,
                        };
                        let (evidence_kind, evidence_binds): (&str, Vec<OwnedBind>) = if !readable_v2 {
                            (
                                rd::RD_EXPENSE_AI_EVIDENCE_V1,
                                vec![text(&id), opt_text(payment.as_deref())],
                            )
                        } else if read_only_v2 {
                            (
                                rd::RD_EXPENSE_AI_EVIDENCE_V2_BOUND,
                                vec![text(&id), opt_text(payment.as_deref()), text(&actor.company_id)],
                            )
                        } else {
                            (
                                rd::RD_EXPENSE_AI_EVIDENCE_V2_DRAFT,
                                vec![text(&id), opt_text(payment.as_deref()), text(&actor.company_id)],
                            )
                        };
                        let manifest_rows = fetch(connection, evidence_kind, &evidence_binds)
                            .await
                            .map_err(PgTransactionError::Business)?;
                        let raw = manifest_rows
                            .first()
                            .and_then(|row| vstr(row, "manifest"))
                            .ok_or_else(unavailable)
                            .map_err(PgTransactionError::Business)?;
                        let raw_owned = raw.to_owned();
                        let evidence: Vec<Value> = serde_json::from_str(&raw_owned)
                            .map_err(|_| unavailable())
                            .map_err(PgTransactionError::Business)?;
                        let claim_version = vnum(&claim, "version").unwrap_or(0);
                        let payment_json = payment_version
                            .map(|version| version.to_string())
                            .unwrap_or_else(|| "null".to_owned());
                        let raw_json =
                            serde_json::to_string(&raw_owned).map_err(|_| unavailable()).map_err(PgTransactionError::Business)?;
                        let digest_input =
                            format!("{{\"raw\":{raw_json},\"version\":{claim_version},\"paymentVersion\":{payment_json}}}");
                        let proposals = fetch(
                            connection,
                            rd::RD_EXPENSE_AI_PROPOSALS,
                            &[text(&id), text(&actor.company_id), opt_text(payment.as_deref())],
                        )
                        .await
                        .map_err(PgTransactionError::Business)?;
                        let policy_rows = fetch(
                            connection,
                            rd::RD_EXPENSE_AI_POLICY_VERSION,
                            &[text(&actor.company_id)],
                        )
                        .await
                        .map_err(PgTransactionError::Business)?;
                        let finance_policy_version = policy_rows
                            .first()
                            .and_then(|row| vnum(row, "version"));
                        Ok(AiStatusFacts {
                            source_version: payment_version.unwrap_or(claim_version),
                            digest: sha256_hex(&digest_input),
                            claim,
                            evidence,
                            proposals,
                            finance_policy_version,
                        })
                    })
                })
                .await,
            )?;
            let allowed = cross
                .ai_allowed
                .allowed(&actor, &facts.claim, payment_owned.as_deref())
                .await?;
            let (snapshot, unavailable_message) = cross.provider.configuration(&actor).await?;
            let purchase = cross.purchase.access(&actor).await?;
            let worker_ready = cross.heartbeat.ready(&actor).await?;
            assemble_ai_status(
                &facts,
                allowed,
                snapshot.as_deref(),
                unavailable_message,
                purchase,
                payment_owned.as_deref(),
                worker_ready,
            )
        })
    }

    fn request<'a>(
        &'a self,
        actor: &'a ExpenseActor,
        id: &'a str,
        body: &'a Value,
        key: &'a str,
    ) -> OwnerFuture<'a, Value> {
        let pool = self.pool.clone();
        let cross = self.cross.clone();
        Box::pin(async move {
            super::cross_ports::expense_ai_request(pool, cross, actor, id, body, key).await
        })
    }
}

pub const MAX_ROWS: usize = 250;

#[cfg(test)]
#[path = "../../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renumber_is_sequential_and_cast_safe() {
        assert_eq!(
            renumber("a=? AND b=?::text AND c=?::integer"),
            "a=$1 AND b=$2::text AND c=$3::integer"
        );
        assert_eq!(renumber("SELECT 1"), "SELECT 1");
    }

    #[test]
    fn registry_statements_are_pinned() {
        for (kind, binds) in [
            (rd::RD_EXPENSE_VISIBLE_LIST, 16usize),
            (rd::RD_EXPENSE_VISIBLE_ROW, 17),
            (rd::RD_EXPENSE_LEGACY_IDS, 1),
            (rd::RD_EXPENSE_LEGACY_VERSION_ROW, 2),
            (rd::RD_EXPENSE_AUDIT_ASSIGNMENT, 6),
            (rd::RD_EXPENSE_PARTICIPANT, 3),
            (rd::RD_EXPENSE_PEOPLE_OPTIONS, 7),
            (rd::RD_EXPENSE_ACCOUNTS, 1),
            (rd::RD_EXPENSE_OPEN_PERIODS, 5),
            (rd::RD_EXPENSE_PAYEES, 1),
            (rd::RD_EXPENSE_ATTACHMENTS_CLAIM_CURRENT, 1),
            (rd::RD_EXPENSE_ATTACHMENTS_CLAIM_LEGACY, 1),
            (rd::RD_EXPENSE_ATTACHMENTS_PAYMENT_DRAFT, 2),
            (rd::RD_EXPENSE_ATTACHMENTS_PAYMENT_BOUND, 2),
            (rd::RD_EXPENSE_ATTACHMENTS_PAYMENT_LEGACY, 2),
            (rd::RD_EXPENSE_ATTACHMENTS_RECEIPT_CURRENT, 1),
            (rd::RD_EXPENSE_ATTACHMENTS_RECEIPT_LEGACY, 1),
            (rd::RD_EXPENSE_HISTORY, 3),
            (rd::RD_EXPENSE_PAYMENTS, 1),
            (rd::RD_EXPENSE_DECISIONS, 2),
            (rd::RD_EXPENSE_PAYMENT_DRAFTS, 2),
            (rd::RD_EXPENSE_TREASURY_AUTHORITY, 4),
            (rd::RD_EXPENSE_AI_CLAIM, 2),
            (rd::RD_EXPENSE_AI_PAYMENT, 3),
            (rd::RD_EXPENSE_AI_PROPOSALS, 3),
            (rd::RD_EXPENSE_AI_POLICY_VERSION, 1),
            (rd::RD_EXPENSE_AI_EVIDENCE_V1, 2),
            (rd::RD_EXPENSE_AI_EVIDENCE_V2_BOUND, 3),
            (rd::RD_EXPENSE_AI_EVIDENCE_V2_DRAFT, 3),
        ] {
            let statement = rd::read_statement(kind).expect("registry kind");
            assert_eq!(statement.bind_count, binds, "{kind}");
            assert_eq!(statement.sql.matches('?').count(), binds, "{kind}");
            let upper = statement.sql.to_ascii_uppercase();
            assert!(
                upper.starts_with("SELECT") || upper.starts_with("EXISTS"),
                "{kind}"
            );
            let numbered = renumber(statement.sql);
            assert_eq!(
                numbered.matches('$').count(),
                numbered.split('$').count() - 1,
                "{kind}"
            );
            assert!(
                numbered.contains(&format!("${binds}")) || binds == 0,
                "{kind}"
            );
        }
    }

    #[test]
    fn digest_input_matches_json_stringify_shape() {
        let raw = "{\"a\":1}";
        let input = format!(
            "{{\"raw\":{},\"version\":{},\"paymentVersion\":{}}}",
            serde_json::to_string(raw).unwrap(),
            2,
            "null"
        );
        assert_eq!(
            input,
            "{\"raw\":\"{\\\"a\\\":1}\",\"version\":2,\"paymentVersion\":null}"
        );
        assert_eq!(
            sha256_hex(""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    fn staff_person(user: &str) -> StaffPersonFact {
        StaffPersonFact {
            user_id: user.into(),
            person_id: format!("p-{user}"),
            legal_name: user.into(),
            branch_id: Some("b-1".into()),
            department_id: Some("dept-1".into()),
            position_id: None,
            level_id: Some("l-1".into()),
            level_number: Some(1),
            manager_person_id: None,
            engagement_id: format!("e-{user}"),
            engagement_version: 1,
        }
    }

    #[test]
    fn pick_staff_requires_exactly_one_active_engagement() {
        let people = vec![staff_person("u-1"), staff_person("u-2")];
        assert_eq!(pick_staff(&people, "u-2").unwrap().user_id, "u-2");
        let missing = pick_staff(&people, "ghost").unwrap_err();
        assert_eq!(missing.code, "STAFF_LINK_REQUIRED");
        assert_eq!(missing.kind, FailureKind::Conflict);
        assert_eq!(
            missing.message,
            "An active employee or contractor engagement and account are required in this company."
        );
        let duplicated = vec![staff_person("u-1"), staff_person("u-1")];
        let multiple = pick_staff(&duplicated, "u-1").unwrap_err();
        assert_eq!(multiple.code, "STAFF_LINK_REQUIRED");
        assert_eq!(
            multiple.message,
            "Multiple active engagements need correction before this action."
        );
    }

    #[test]
    fn named_route_assembly_mirrors_retained_preview() {
        let step = |user: &str, authority: &str, stage: Option<&str>| RouteStepFact {
            user_id: user.into(),
            authority: authority.into(),
            candidate_user_ids: vec![user.into()],
            required_role: None,
            stage: stage.map(str::to_owned),
            snapshot: None,
        };
        let steps = vec![
            step("boss", "department", Some("department_approval")),
            step("hr", "hr_admin", None),
        ];
        let names = BTreeMap::from([("boss".to_owned(), "Boss User".to_owned())]);
        let wire = named_route_value("u/1 x", &steps, &names, Some("Blocked."));
        assert_eq!(
            wire["steps"],
            json!([
                {"label": "department approval", "person": "Boss User"},
                {"label": "hr admin", "person": "Eligible reviewer"},
            ])
        );
        assert_eq!(wire["blockers"], json!(["Blocked."]));
        assert_eq!(wire["setupPath"], json!("/profiles/u%2F1%20x"));
        let open = named_route_value("u-1", &steps, &names, None);
        assert_eq!(open["blockers"], json!([]));
        assert_eq!(open["setupPath"], json!("/profiles/u-1"));
        let empty = named_route_value("u-1", &[], &BTreeMap::new(), Some(""));
        assert_eq!(empty["steps"], json!([]));
        assert_eq!(empty["blockers"], json!([]));
    }

    #[test]
    fn dept_facts_mirror_retained_row_binding() {
        let full = json!({
            "claimant_user_id": "claimant",
            "created_by": "creator",
            "prepared_by": "preparer",
        });
        assert_eq!(
            dept_facts(&full).unwrap(),
            ("claimant".into(), vec!["preparer".into()])
        );
        let legacy = json!({
            "claimant_user_id": null,
            "created_by": "creator",
            "prepared_by": null,
        });
        assert_eq!(
            dept_facts(&legacy).unwrap(),
            ("creator".into(), vec!["creator".into()])
        );
        let no_preparer = json!({"claimant_user_id": "claimant"});
        assert_eq!(
            dept_facts(&no_preparer).unwrap(),
            ("claimant".into(), Vec::<String>::new())
        );
        let missing = dept_facts(&json!({})).unwrap_err();
        assert_eq!(missing.code, "PEOPLE_PAYROLL_EXPENSES_READ_UNAVAILABLE");
        assert_eq!(missing.kind, FailureKind::Unavailable);
    }

    #[test]
    fn purchase_tuple_maps_only_new_work_and_settle_existing() {
        assert_eq!(purchase_tuple(None), None);
        assert_eq!(
            purchase_tuple(Some(ExpensePurchasedAccess {
                new_work: true,
                settle_existing: false,
                history: true,
            })),
            Some((true, false))
        );
        assert_eq!(
            purchase_tuple(Some(ExpensePurchasedAccess {
                new_work: false,
                settle_existing: true,
                history: false,
            })),
            Some((false, true))
        );
    }

    async fn setup_preview(pool: &DatabasePool) {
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
             ('branch','branch','main','Main branch','company','branch'),\
             ('dept-a','department','dept-a','Department A','company','branch');\
             INSERT INTO staff_levels(id,company_id,code,name,rank,active,version,created_at,updated_at,level_number) VALUES \
             ('l1','company','L1','CEO',60,1,1,0,0,1),\
             ('l2','company','L2','Executive',50,1,1,0,0,2),\
             ('l3','company','L3','Manager',40,1,1,0,0,3),\
             ('l4','company','L4','Senior',30,1,1,0,0,4),\
             ('l6','company','L6','Staff',10,1,1,0,0,6);\
             INSERT INTO organization_positions(id,company_id,branch_id,department_id,title,level_id,reports_to_position_id,is_ceo,active,version,created_by,created_at,updated_at,requirements,roster_required) VALUES \
             ('pos-ceo','company','branch','dept-a','Chief Executive','l1',NULL,1,1,1,'system',0,0,'',0),\
             ('pos-staff','company','branch','dept-a','Specialist','l3',NULL,0,1,1,'system',0,0,'',0);\
             INSERT INTO spending_approval_templates(company_id,version,exceptions_json,reason,updated_by,updated_at) VALUES \
             ('company',2,'[]','Template reason','system',0);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('p-boss','boss-user','company','Boss User','TH','active',1,'system',0,0),\
             ('p-claim','claimant-user','company','Claimant User','TH','active',1,'system',0,0),\
             ('p-pre','preparer-user','company','Preparer A','TH','active',1,'system',0,0),\
             ('p-rev','reviewer-user','company','Reviewer User','TH','active',1,'system',0,0),\
             ('p-pay','payer-user','company','Payer User','TH','active',1,'system',0,0);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,manager_person_id,job_title,currency,version,created_by,created_at,updated_at,level_id,position_id) VALUES \
             ('e-boss','p-boss','company','branch','dept-a','employee','salaried','active','2020-01-01',NULL,NULL,'Executive','THB',1,'system',0,0,'l1','pos-ceo'),\
             ('e-claim','p-claim','company','branch','dept-a','employee','salaried','active','2020-01-01',NULL,'p-boss','Claimant','THB',1,'system',0,0,'l4','pos-staff'),\
             ('e-pre','p-pre','company','branch','dept-a','employee','salaried','active','2020-01-01',NULL,'p-boss','Preparer','THB',1,'system',0,0,'l3','pos-staff'),\
             ('e-rev','p-rev','company','branch','dept-a','employee','salaried','active','2020-01-01',NULL,'p-boss','Reviewer','THB',1,'system',0,0,'l2','pos-staff'),\
             ('e-pay','p-pay','company','branch','dept-a','employee','salaried','active','2020-01-01',NULL,'p-boss','Payer','THB',1,'system',0,0,'l6','pos-staff');\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-boss','boss-user','holding_owner','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-claim','claimant-user','employee','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-pre','preparer-user','finance_preparer','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-rev','reviewer-user','finance_approver','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-pay','payer-user','treasury','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL);\
             INSERT INTO authority_seats(company_id,kind,scope_id,person_id,effective_at) VALUES \
             ('company','head','dept-a','p-boss',0),\
             ('company','ceo','company','p-boss',0) ON CONFLICT (company_id,kind,scope_id) DO UPDATE SET person_id=EXCLUDED.person_id,effective_at=EXCLUDED.effective_at;",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn preview_staff_and_route_ports_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        super::fixture::with_database(2, |pool| async move {
            setup_preview(&pool).await;
            let actor = ExpenseActor {
                company_id: "company".into(),
                user_id: "claimant-user".into(),
                assignment_id: "a-claim".into(),
                branch_id: Some("branch".into()),
                department_id: Some("dept-a".into()),
                reviewer_read: false,
                account_read: false,
                can_manage_people: false,
                can_pay: false,
            };
            let staff = PgExpenseStaff::new(pool.clone());
            let facts = staff.facts(&actor, "claimant-user").await.unwrap();
            assert_eq!(facts.branch_id.as_deref(), Some("branch"));
            assert_eq!(facts.department_id.as_deref(), Some("dept-a"));
            assert_eq!(facts.start_date.as_deref(), Some("2020-01-01"));
            assert_eq!(facts.end_date, None);
            assert!(facts.level_active);
            let missing = staff.facts(&actor, "ghost-user").await.unwrap_err();
            assert_eq!(missing.code, "STAFF_LINK_REQUIRED");
            assert_eq!(missing.kind, FailureKind::Conflict);

            let route = PgExpensePreviewRoute::new(pool);
            let preview = route.route(&actor, "claimant-user", &[], "expense").await.unwrap();
            assert_eq!(
                preview["steps"],
                json!([
                    {"label": "department approval", "person": "Boss User"},
                    {"label": "accounts review", "person": "Preparer A"},
                    {"label": "accounts approval", "person": "Reviewer User"},
                ])
            );
            assert_eq!(preview["blockers"], json!([]));
            assert_eq!(preview["setupPath"], json!("/profiles/claimant-user"));
            let payment = route.route(&actor, "claimant-user", &[], "payment").await.unwrap();
            assert_eq!(payment["steps"].as_array().unwrap().len(), 3);
            let blocked = route.route(&actor, "ghost-user", &[], "expense").await.unwrap();
            assert_eq!(blocked["steps"], json!([]));
            assert_eq!(
                blocked["blockers"],
                json!(["An active employee or contractor engagement and account are required in this company."])
            );
            assert_eq!(blocked["setupPath"], json!("/profiles/claimant-user"));
        })
        .await;
    }

    #[tokio::test]
    async fn department_blocker_port_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        super::fixture::with_database(2, |pool| async move {
            setup_preview(&pool).await;
            let actor = ExpenseActor {
                company_id: "company".into(),
                user_id: "claimant-user".into(),
                assignment_id: "a-claim".into(),
                branch_id: Some("branch".into()),
                department_id: Some("dept-a".into()),
                reviewer_read: false,
                account_read: false,
                can_manage_people: false,
                can_pay: false,
            };
            let department = PgExpenseDepartment::new(pool);
            // Department head seat resolves for the claimant.
            let open = json!({
                "claimant_user_id": "claimant-user",
                "created_by": "claimant-user",
                "prepared_by": "preparer-user",
            });
            assert_eq!(
                department.blocked_reason(&actor, &open).await.unwrap(),
                None
            );
            // Legacy row: creator is requester and the excluded preparer.
            let legacy = json!({"created_by": "claimant-user"});
            assert_eq!(
                department.blocked_reason(&actor, &legacy).await.unwrap(),
                None
            );
            // Excluding the head (and CEO seat, same person) blocks.
            let blocked_row = json!({
                "claimant_user_id": "claimant-user",
                "created_by": "claimant-user",
                "prepared_by": "boss-user",
            });
            assert_eq!(
                department
                    .blocked_reason(&actor, &blocked_row)
                    .await
                    .unwrap(),
                Some(
                    "Appoint a higher reporting manager or independent CEO for this request."
                        .into()
                )
            );
            let ghost = json!({"claimant_user_id": "ghost-user", "created_by": "ghost-user"});
            let missing = department.blocked_reason(&actor, &ghost).await.unwrap_err();
            assert_eq!(missing.code, "STAFF_LINK_REQUIRED");
            assert_eq!(missing.kind, FailureKind::Conflict);
            let no_creator = department
                .blocked_reason(&actor, &json!({}))
                .await
                .unwrap_err();
            assert_eq!(no_creator.code, "PEOPLE_PAYROLL_EXPENSES_READ_UNAVAILABLE");
        })
        .await;
    }

    #[tokio::test]
    async fn purchase_port_disabled_mode_is_unrestricted_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        // The port reads the retained process enforcement mode; this
        // proof covers the default disabled mode only (shadow and
        // enforced are pinned owner-side by `expense_route` tests).
        match std::env::var("ERPX_PEOPLE_PACKAGE_ENFORCEMENT")
            .ok()
            .as_deref()
        {
            None | Some("disabled") => {}
            _ => return,
        }
        super::fixture::with_database(2, |pool| async move {
            setup_preview(&pool).await;
            let actor = ExpenseActor {
                company_id: "company".into(),
                user_id: "claimant-user".into(),
                assignment_id: "a-claim".into(),
                branch_id: Some("branch".into()),
                department_id: Some("dept-a".into()),
                reviewer_read: false,
                account_read: false,
                can_manage_people: false,
                can_pay: false,
            };
            let purchase = PgExpensePurchase::new(pool);
            assert_eq!(purchase.access(&actor).await.unwrap(), None);
            let bad_actor = ExpenseActor {
                company_id: String::new(),
                ..actor.clone()
            };
            let invalid = purchase.access(&bad_actor).await.unwrap_err();
            assert_eq!(invalid.code, "PEOPLE_PAYROLL_EXPENSES_REQUEST_INVALID");
            assert_eq!(invalid.kind, FailureKind::InvalidInput);
        })
        .await;
    }
}
