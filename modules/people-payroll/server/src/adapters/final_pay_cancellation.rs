//! Native final-pay cancellation read and cancel commands.
//!
//! Runs on the caller-owned serializable connection and writes the
//! preparation/run cancellation plus the command receipt, audit event and
//! outbox event in that same unit. It never opens a pool or mints authority:
//! composition supplies the authorized Holding actor and enforces the
//! `people.payroll` purchase boundary.
use crate::adapters::native_guard_sql::{guard_statement, PP_GUARD_FINAL_PAY_CANCELLATION_SOURCE};
use crate::adapters::native_lock_sql::{
    lock_statement, PP_LOCK_TABLE_FINAL_PAY_RUN, PP_LOCK_TABLE_FINAL_PAY_SETTLEMENT,
    PP_LOCK_TABLE_QUEUED_AUTHORITY, PP_LOCK_TABLE_RECEIPTS,
};
use crate::adapters::native_read_sql::{
    read_statement, RD_FINAL_PAY_CANCELLATION_SCHEMA_AVAILABLE, RD_FINAL_PAY_CANCELLATION_SOURCE,
    RD_FINAL_PAY_CANCELLATION_TERMINAL, RD_FINAL_PAY_VALID,
};
use crate::domain::final_pay_cancellation::{
    cancellation_blocker, cancellation_unavailable, grant_forbidden, parse_input,
    preparation_not_found, schema_required, scope_required, source_changed, versions_changed,
    FinalPayCancellationInput, FinalPayCancellationResult, FinalPayCancellationView,
    CANCELLATION_OPERATION,
};
// Lead land fix: people->finance crate dep would cycle
// (finance->collaboration->identity->organization->people), so the single
// finance money-image read is inlined owner-locally with its exact
// registered SQL (FINANCE_RD_PAYROLL_FINAL_PAY_CANCELLATION_MONEY).
const SQL_FINANCE_MONEY: &str = "SELECT count(*)>0 present,COALESCE(jsonb_agg(to_jsonb(j) ORDER BY j.id),'[]'::jsonb)::text image FROM finance_journals j WHERE j.company_id=? AND j.source_type='payroll' AND j.source_id=?";
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// Current command identity after the retained Holding proof.
#[derive(Clone, Debug)]
pub struct FinalPayCancellationActor {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub company_id: String,
    pub holding_id: String,
    /// Must be `"holding"`; branch/department assignments are refused.
    pub scope_kind: String,
    /// Same-person alias user ids (TS `actor.iam.personUserIds`).
    pub person_user_ids: Vec<String>,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_FINAL_PAY_CANCELLATION_UNAVAILABLE",
        "The final-pay cancellation is unavailable.",
    )
    .into()
}

fn refusal(error: BusinessError) -> Error {
    error.into()
}

async fn serializable(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("PAYROLL_COMMAND_TRANSACTION_REQUIRED").into());
    }
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?;
    if isolation != "serializable" {
        return Err(PersistenceError::new("PAYROLL_COMMAND_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

/// Rewrite registry `?` binds to `$n`, skipping `?` inside string literals.
fn bind_sql(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0usize;
    let mut chars = sql.chars().peekable();
    let mut quoted = false;
    while let Some(ch) = chars.next() {
        if quoted {
            out.push(ch);
            if ch == '\'' {
                if chars.peek() == Some(&'\'') {
                    out.push(chars.next().unwrap());
                } else {
                    quoted = false;
                }
            }
        } else if ch == '\'' {
            quoted = true;
            out.push(ch);
        } else if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

fn hash(value: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(value.as_bytes());
    hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect()
}

fn string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".into())
}

fn require_holding_scope(actor: &FinalPayCancellationActor) -> Result<(), Error> {
    if actor.scope_kind != "holding"
        || actor.company_id.is_empty()
        || actor.holding_id.is_empty()
        || actor.user_id.is_empty()
        || actor.assignment_id.is_empty()
        || actor.role.is_empty()
    {
        return Err(refusal(scope_required()));
    }
    Ok(())
}

/// Retained cancellation grant (`pc_payroll_cancellation_grant`): an active
/// holding-scope assignment whose role allows `payroll.prepare` in an active
/// Company node. Literal from identity-access control_read_plan.rs:1357.
const SQL_CANCELLATION_GRANT: &str = r#"SELECT 1 WHERE EXISTS(SELECT 1 FROM assignments a
  WHERE a.id=$1 AND a.company_id=$2 AND a.user_id=$3 AND a.role=$4 AND a.scope_kind='holding'
  AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
  AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
  AND iam_role_allows(a.role,a.company_id,'payroll.prepare')
  AND EXISTS(SELECT 1 FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) c WHERE c.id=a.company_id AND c.status='active'))"#;

pub async fn cancellation_grant(
    c: &mut PgConnection,
    actor: &FinalPayCancellationActor,
) -> Result<bool, Error> {
    let row = sqlx::query(SQL_CANCELLATION_GRANT)
        .bind(&actor.assignment_id)
        .bind(&actor.company_id)
        .bind(&actor.user_id)
        .bind(&actor.role)
        .fetch_optional(&mut *c)
        .await?;
    Ok(row.is_some())
}

async fn require_grant(
    c: &mut PgConnection,
    actor: &FinalPayCancellationActor,
) -> Result<(), Error> {
    if !cancellation_grant(c, actor).await? {
        return Err(refusal(grant_forbidden()));
    }
    Ok(())
}

/// Retained writer/read fences, in TS `leases -> ppLockRows` order: receipts,
/// final-pay run, final-pay settlement, queued authority, Finance journals
/// share, and the Files record-version sources. Package-settlement and
/// purchase read locks are composition preparations (file 05).
pub async fn lock_final_pay_cancellation_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    for kind in [
        PP_LOCK_TABLE_RECEIPTS,
        PP_LOCK_TABLE_FINAL_PAY_RUN,
        PP_LOCK_TABLE_FINAL_PAY_SETTLEMENT,
        PP_LOCK_TABLE_QUEUED_AUTHORITY,
    ] {
        let sql = lock_statement(kind).map(|statement| statement.sql).ok_or_else(unavailable)?;
        sqlx::query(sqlx::AssertSqlSafe(bind_sql(sql))).execute(&mut *c).await?;
    }
    sqlx::query("LOCK TABLE finance_journals IN SHARE MODE")
        .execute(&mut *c)
        .await?;
    sqlx::query("LOCK TABLE attachment_sets,attachment_events,command_receipts IN SHARE MODE")
        .execute(&mut *c)
        .await?;
    Ok(())
}

/// Private owner source image. Nothing here is accepted from a request body.
#[derive(Clone, Debug)]
struct SourceRow {
    id: String,
    company_id: String,
    run_id: String,
    task_id: String,
    case_id: String,
    engagement_id: String,
    version: i64,
    run_version: i64,
    task_version: i64,
    case_version: i64,
    status: String,
    run_status: String,
    mode: String,
    prepared_by: String,
    assignee_id: Option<String>,
    task_status: String,
    case_status: String,
    clearance_type: Option<String>,
    reviewed: bool,
    original_preparation: bool,
    original_parent_cancellation: bool,
    preparation_image: String,
    run_image: String,
    task_image: String,
    case_image: String,
    engagement_image: String,
    children_image: String,
    events_image: String,
    no_money_effects: bool,
    image: String,
}

fn text(row: &sqlx::postgres::PgRow, column: &str) -> Result<String, Error> {
    row.try_get::<String, _>(column).map_err(|_| unavailable())
}

fn opt_text(row: &sqlx::postgres::PgRow, column: &str) -> Result<Option<String>, Error> {
    row.try_get::<Option<String>, _>(column).map_err(|_| unavailable())
}

fn int(row: &sqlx::postgres::PgRow, column: &str) -> Result<i64, Error> {
    row.try_get::<i64, _>(column).map_err(|_| unavailable())
}

fn flag(row: &sqlx::postgres::PgRow, column: &str) -> Result<bool, Error> {
    row.try_get::<bool, _>(column).map_err(|_| unavailable())
}

async fn money_image(
    c: &mut PgConnection,
    actor: &FinalPayCancellationActor,
    run_id: &str,
) -> Result<(bool, String), Error> {
    let row = sqlx::query(sqlx::AssertSqlSafe(bind_sql(SQL_FINANCE_MONEY)))
        .bind(&actor.company_id)
        .bind(run_id)
        .fetch_optional(&mut *c)
        .await?
        .ok_or_else(unavailable)?;
    Ok((flag(&row, "present")?, text(&row, "image")?))
}

async fn source_at(
    c: &mut PgConnection,
    actor: &FinalPayCancellationActor,
    run_id: &str,
    exclude_event_id: &str,
) -> Result<Option<SourceRow>, Error> {
    let statement = read_statement(RD_FINAL_PAY_CANCELLATION_SOURCE).ok_or_else(unavailable)?;
    let row = sqlx::query(sqlx::AssertSqlSafe(bind_sql(statement.sql)))
        .bind(exclude_event_id)
        .bind(run_id)
        .bind(&actor.company_id)
        .fetch_optional(&mut *c)
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let (has_money, finance_image) = money_image(c, actor, run_id).await?;
    let children_image = text(&row, "childrenImage")?;
    let children: Value = serde_json::from_str(&children_image).map_err(|_| unavailable())?;
    let count = |key: &str| {
        children
            .get(key)
            .and_then(Value::as_array)
            .map(|rows| rows.len())
            .unwrap_or(0)
    };
    let settled_item = children
        .get("items")
        .and_then(Value::as_array)
        .map(|items| {
            items.iter().any(|item| {
                matches!(
                    item.get("status").and_then(Value::as_str),
                    Some("approved") | Some("posted")
                )
            })
        })
        .unwrap_or(false);
    let no_money_effects = !has_money
        && count("postings") == 0
        && count("payslips") == 0
        && count("batches") == 0
        && count("deductions") == 0
        && count("corrections") == 0
        && !settled_item;
    let original_preparation = flag(&row, "originalPreparation")?;
    let original_parent = flag(&row, "originalParentCancellation")?;
    let image = serde_json::to_string(&json!([
        text(&row, "preparationImage")?,
        text(&row, "runImage")?,
        text(&row, "taskImage")?,
        text(&row, "caseImage")?,
        text(&row, "engagementImage")?,
        children_image.clone(),
        text(&row, "eventsImage")?,
        finance_image,
        original_preparation,
        original_parent,
    ]))
    .map_err(|_| unavailable())?;
    Ok(Some(SourceRow {
        id: text(&row, "id")?,
        company_id: text(&row, "companyId")?,
        run_id: text(&row, "runId")?,
        task_id: text(&row, "taskId")?,
        case_id: text(&row, "caseId")?,
        engagement_id: text(&row, "engagementId")?,
        version: int(&row, "version")?,
        run_version: int(&row, "runVersion")?,
        task_version: int(&row, "taskVersion")?,
        case_version: int(&row, "caseVersion")?,
        status: text(&row, "status")?,
        run_status: text(&row, "runStatus")?,
        mode: text(&row, "mode")?,
        prepared_by: text(&row, "preparedBy")?,
        assignee_id: opt_text(&row, "assigneeId")?,
        task_status: text(&row, "taskStatus")?,
        case_status: text(&row, "caseStatus")?,
        clearance_type: opt_text(&row, "clearanceType")?,
        reviewed: flag(&row, "reviewed")?,
        original_preparation,
        original_parent_cancellation: original_parent,
        preparation_image: text(&row, "preparationImage")?,
        run_image: text(&row, "runImage")?,
        task_image: text(&row, "taskImage")?,
        case_image: text(&row, "caseImage")?,
        engagement_image: text(&row, "engagementImage")?,
        children_image: text(&row, "childrenImage")?,
        events_image: text(&row, "eventsImage")?,
        no_money_effects,
        image,
    }))
}

async fn schema_available(c: &mut PgConnection) -> Result<bool, Error> {
    let statement =
        read_statement(RD_FINAL_PAY_CANCELLATION_SCHEMA_AVAILABLE).ok_or_else(unavailable)?;
    let row = sqlx::query(sqlx::AssertSqlSafe(bind_sql(statement.sql)))
        .fetch_optional(&mut *c)
        .await?;
    Ok(row
        .map(|row| flag(&row, "ready"))
        .transpose()?
        .unwrap_or(false))
}

async fn terminal(c: &mut PgConnection, company_id: &str, preparation_id: &str) -> Result<bool, Error> {
    let statement =
        read_statement(RD_FINAL_PAY_CANCELLATION_TERMINAL).ok_or_else(unavailable)?;
    let row = sqlx::query(sqlx::AssertSqlSafe(bind_sql(statement.sql)))
        .bind(company_id)
        .bind(preparation_id)
        .bind(company_id)
        .fetch_optional(&mut *c)
        .await?;
    Ok(row.is_some())
}

async fn valid(c: &mut PgConnection, preparation_id: &str) -> Result<bool, Error> {
    let statement = read_statement(RD_FINAL_PAY_VALID).ok_or_else(unavailable)?;
    let row = sqlx::query(sqlx::AssertSqlSafe(bind_sql(statement.sql)))
        .bind(preparation_id)
        .fetch_optional(&mut *c)
        .await?;
    Ok(match row {
        Some(row) => row.try_get::<Option<bool>, _>("valid").map_err(|_| unavailable())? == Some(true),
        None => false,
    })
}

fn is_owner(actor: &FinalPayCancellationActor, source: &SourceRow) -> bool {
    source.prepared_by == actor.user_id
        || actor.person_user_ids.iter().any(|id| id == &source.prepared_by)
        || source.assignee_id.as_deref() == Some(actor.user_id.as_str())
}

async fn load_owned_source(
    c: &mut PgConnection,
    actor: &FinalPayCancellationActor,
    run_id: &str,
    exclude_event_id: &str,
) -> Result<SourceRow, Error> {
    let source = source_at(c, actor, run_id, exclude_event_id).await?;
    match source {
        Some(source)
            if source.company_id == actor.company_id
                && source.run_id == run_id
                && is_owner(actor, &source) =>
        {
            Ok(source)
        }
        _ => Err(refusal(preparation_not_found())),
    }
}

fn blocker_of(source: &SourceRow) -> Option<&'static str> {
    cancellation_blocker(
        &source.status,
        &source.case_status,
        &source.task_status,
        &source.run_status,
        source.reviewed,
        source.no_money_effects,
        &source.mode,
        source.clearance_type.as_deref(),
        source.original_preparation,
        source.original_parent_cancellation,
    )
}

/// Retained read: application view, with the cancelled-state terminal
/// downgrade. Purchase `settleExisting` is applied by composition.
pub async fn read_final_pay_cancellation(
    c: &mut PgConnection,
    actor: &FinalPayCancellationActor,
    run_id: &str,
) -> Result<FinalPayCancellationView, Error> {
    serializable(c).await?;
    require_holding_scope(actor)?;
    require_grant(c, actor).await?;
    let source = load_owned_source(c, actor, run_id, "").await?;
    let available = schema_available(c).await?;
    let blocker = blocker_of(&source);
    let mut view = FinalPayCancellationView {
        company_id: source.company_id.clone(),
        preparation_id: source.id.clone(),
        run_id: source.run_id.clone(),
        task_id: source.task_id.clone(),
        case_id: source.case_id.clone(),
        version: source.version,
        run_version: source.run_version,
        task_version: source.task_version,
        case_version: source.case_version,
        status: source.status.clone(),
        run_status: source.run_status.clone(),
        schema_available: available,
        can_cancel: available && blocker.is_none(),
        unavailable_reason: if available { blocker } else { Some("schema-required") },
    };
    if available
        && view.status == "cancelled"
        && !terminal(c, &actor.company_id, &source.id).await?
    {
        view.can_cancel = false;
        view.unavailable_reason = Some("source-unavailable");
    }
    Ok(view)
}

fn fingerprint(
    actor: &FinalPayCancellationActor,
    record: &str,
    input: &FinalPayCancellationInput,
) -> String {
    let canonical = json!({
        "expectedVersion": input.expected_version,
        "expectedRunVersion": input.expected_run_version,
        "expectedTaskVersion": input.expected_task_version,
        "expectedCaseVersion": input.expected_case_version,
        "reason": input.reason,
    })
    .to_string();
    hash(&format!(
        "{{\"actor\":{},\"assignment\":{},\"role\":{},\"company\":{},\"holding\":{},\"operation\":{},\"recordId\":{},\"input\":{}}}",
        string(&actor.user_id),
        string(&actor.assignment_id),
        string(&actor.role),
        string(&actor.company_id),
        string(&actor.holding_id),
        string(CANCELLATION_OPERATION),
        string(record),
        canonical,
    ))
}

fn authority_json(actor: &FinalPayCancellationActor) -> String {
    json!({
        "role": actor.role,
        "assignmentId": actor.assignment_id,
        "companyId": actor.company_id,
        "holdingId": actor.holding_id,
        "scopeKind": actor.scope_kind,
    })
    .to_string()
}

/// Replay probe by command key only (TS purchase-purpose switch):
/// `people_payroll_rd_cancellation_receipt_prior` is `SELECT 1 FROM
/// command_receipts WHERE command_id=?`.
pub async fn cancellation_receipt_prior(c: &mut PgConnection, key: &CommandKey) -> Result<bool, Error> {
    let row = sqlx::query("SELECT 1 FROM command_receipts WHERE command_id=$1")
        .bind(key.as_str())
        .fetch_optional(&mut *c)
        .await?;
    Ok(row.is_some())
}

async fn replay_receipt(
    c: &mut PgConnection,
    actor: &FinalPayCancellationActor,
    key: &CommandKey,
    record_id: &str,
    input: &FinalPayCancellationInput,
) -> Result<Option<Value>, Error> {
    let row = sqlx::query(
        "SELECT request_hash,result_json FROM command_receipts WHERE command_id=$1 AND operation=$2 \
         AND record_id=$3 AND actor_id=$4 AND authority_json::jsonb->>'companyId'=$5",
    )
    .bind(key.as_str())
    .bind(CANCELLATION_OPERATION)
    .bind(record_id)
    .bind(&actor.user_id)
    .bind(&actor.company_id)
    .fetch_optional(&mut *c)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let saved: String = row.try_get("request_hash").map_err(|_| unavailable())?;
    if saved != fingerprint(actor, record_id, input) {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "IDEMPOTENCY_CONFLICT",
            "This command key belongs to a different request.",
        )
        .into());
    }
    let raw: Option<String> = row.try_get("result_json").map_err(|_| unavailable())?;
    let value = raw
        .and_then(|value| serde_json::from_str::<Value>(&value).ok())
        .ok_or_else(unavailable)?;
    Ok(Some(value))
}

fn unchanged_without(before: &str, after: &str, fields: &[&str]) -> bool {
    let parse = |value: &str| serde_json::from_str::<Value>(value).ok();
    let (Some(mut a), Some(mut b)) = (parse(before), parse(after)) else {
        return false;
    };
    let (Some(a), Some(b)) = (a.as_object_mut(), b.as_object_mut()) else {
        return false;
    };
    for field in fields {
        a.remove(*field);
        b.remove(*field);
    }
    a == b
}

async fn retain(
    c: &mut PgConnection,
    actor: &FinalPayCancellationActor,
    key: &CommandKey,
    record_id: &str,
    input: &FinalPayCancellationInput,
    result: &FinalPayCancellationResult,
    now: i64,
) -> Result<(), Error> {
    let authority = authority_json(actor);
    let result_json = serde_json::to_string(result).map_err(|_| unavailable())?;
    sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(key.as_str())
    .bind(CANCELLATION_OPERATION)
    .bind(&actor.user_id)
    .bind(fingerprint(actor, record_id, input))
    .bind(record_id)
    .bind(&result_json)
    .bind(now)
    .bind(&authority)
    .execute(&mut *c)
    .await?;
    let record_type = CANCELLATION_OPERATION
        .split('.')
        .take(2)
        .collect::<Vec<_>>()
        .join("_");
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) \
         VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$5,$6,$7,$4,$8,$9)",
    )
    .bind(key.as_str())
    .bind(&actor.user_id)
    .bind(&actor.assignment_id)
    .bind(CANCELLATION_OPERATION)
    .bind(&record_type)
    .bind(record_id)
    .bind(result.version)
    .bind(now)
    .bind(&authority)
    .execute(&mut *c)
    .await?;
    let payload = json!({
        "authority": serde_json::from_str::<Value>(&authority).unwrap_or(Value::Null),
        "id": record_id,
        "state": "cancelled",
        "companyId": actor.company_id,
        "branchId": Value::Null,
        "departmentId": Value::Null,
        "version": result.version,
    });
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) \
         VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(key.as_str())
    .bind(CANCELLATION_OPERATION)
    .bind(&record_type)
    .bind(record_id)
    .bind(result.version)
    .bind(payload.to_string())
    .bind(now)
    .execute(&mut *c)
    .await?;
    Ok(())
}

async fn assert_own_transition(
    c: &mut PgConnection,
    actor: &FinalPayCancellationActor,
    source: &SourceRow,
    result: &FinalPayCancellationResult,
) -> Result<SourceRow, Error> {
    let changed = || refusal(source_changed());
    let after = source_at(c, actor, &source.run_id, &result.cancellation_id)
        .await?
        .ok_or_else(changed)?;
    if after.status != "cancelled"
        || after.run_status != "cancelled"
        || after.version != result.version
        || after.run_version != result.run_version
        || after.task_image != source.task_image
        || after.case_image != source.case_image
        || after.engagement_image != source.engagement_image
        || after.children_image != source.children_image
        || after.events_image != source.events_image
        || !after.no_money_effects
        || !unchanged_without(
            &source.preparation_image,
            &after.preparation_image,
            &["status", "version", "updated_at"],
        )
        || !unchanged_without(&source.run_image, &after.run_image, &["status", "version", "updated_at"])
        || !valid(c, &source.id).await?
    {
        return Err(changed());
    }
    let full = source_at(c, actor, &source.run_id, "").await?.ok_or_else(changed)?;
    Ok(full)
}

/// Retained cancel command. `key` is the caller idempotency key; the event
/// id and result derive from it exactly like the retained application.
pub async fn cancel_final_pay_preparation(
    c: &mut PgConnection,
    actor: &FinalPayCancellationActor,
    run_id: &str,
    body: &Value,
    key: &CommandKey,
    now: i64,
) -> Result<Value, Error> {
    serializable(c).await?;
    let input: FinalPayCancellationInput = parse_input(body).map_err(refusal)?;
    require_holding_scope(actor)?;
    require_grant(c, actor).await?;
    if !schema_available(c).await? {
        return Err(refusal(schema_required()));
    }
    let source = load_owned_source(c, actor, run_id, "").await?;
    if let Some(prior) = replay_receipt(c, actor, key, &source.id, &input).await? {
        let replay_valid = terminal(c, &actor.company_id, &source.id).await?
            && valid(c, &source.id).await?
            && prior.get("id").and_then(Value::as_str) == Some(source.id.as_str())
            && prior.get("runId").and_then(Value::as_str) == Some(run_id)
            && prior.get("cancellationId").and_then(Value::as_str)
                == Some(format!("final-pay-cancel-event-{}", key.as_str()).as_str());
        if !replay_valid {
            return Err(refusal(source_changed()));
        }
        return Ok(prior);
    }
    if source.version != input.expected_version
        || source.run_version != input.expected_run_version
        || source.task_version != input.expected_task_version
        || source.case_version != input.expected_case_version
    {
        return Err(refusal(versions_changed()));
    }
    if let Some(blocker) = blocker_of(&source) {
        return Err(refusal(cancellation_unavailable(blocker)));
    }
    let result = FinalPayCancellationResult {
        id: source.id.clone(),
        run_id: source.run_id.clone(),
        task_id: source.task_id.clone(),
        case_id: source.case_id.clone(),
        status: "cancelled",
        version: source.version + 1,
        run_version: source.run_version + 1,
        task_version: source.task_version,
        case_version: source.case_version,
        cancellation_id: format!("final-pay-cancel-event-{}", key.as_str()),
    };
    let guard = guard_statement(PP_GUARD_FINAL_PAY_CANCELLATION_SOURCE).ok_or_else(unavailable)?;
    let guard_sql = format!("SELECT {}", bind_sql(guard.condition));
    let guard_row = sqlx::query(sqlx::AssertSqlSafe(guard_sql))
        .bind(&source.id)
        .bind(&actor.company_id)
        .bind(&source.preparation_image)
        .bind(&source.run_image)
        .bind(&source.task_image)
        .bind(&source.case_image)
        .fetch_optional(&mut *c)
        .await?;
    if guard_row.is_none() {
        return Err(refusal(source_changed()));
    }
    let parse_image = |image: &str| serde_json::from_str::<Value>(image).map_err(|_| unavailable());
    let evidence = json!({
        "preparation": parse_image(&source.preparation_image)?,
        "run": parse_image(&source.run_image)?,
        "task": parse_image(&source.task_image)?,
        "case": parse_image(&source.case_image)?,
        "reason": input.reason,
    });
    let inserted = sqlx::query(
        "INSERT INTO hr_payroll_final_pay_events(id,preparation_id,task_id,run_id,company_id,action,actor_id,task_version,evidence_json,created_at) \
         VALUES($1,$2,$3,$4,$5,'cancelled',$6,$7,$8,$9)",
    )
    .bind(&result.cancellation_id)
    .bind(&source.id)
    .bind(&source.task_id)
    .bind(&source.run_id)
    .bind(&actor.company_id)
    .bind(&actor.user_id)
    .bind(source.task_version)
    .bind(evidence.to_string())
    .bind(now)
    .execute(&mut *c)
    .await?
    .rows_affected();
    if inserted != 1 {
        return Err(refusal(source_changed()));
    }
    let run_changed = sqlx::query(
        "UPDATE hr_payroll_runs SET status='cancelled',version=version+1,updated_at=$1 \
         WHERE id=$2 AND company_id=$3 AND version=$4",
    )
    .bind(now)
    .bind(&source.run_id)
    .bind(&actor.company_id)
    .bind(source.run_version)
    .execute(&mut *c)
    .await?
    .rows_affected();
    if run_changed != 1 {
        return Err(refusal(source_changed()));
    }
    let prep_changed = sqlx::query(
        "UPDATE hr_payroll_final_pay_preparations SET status='cancelled',version=version+1,updated_at=$1 \
         WHERE id=$2 AND company_id=$3 AND version=$4",
    )
    .bind(now)
    .bind(&source.id)
    .bind(&actor.company_id)
    .bind(source.version)
    .execute(&mut *c)
    .await?
    .rows_affected();
    if prep_changed != 1 {
        return Err(refusal(source_changed()));
    }
    retain(c, actor, key, &source.id, &input, &result, now).await?;
    let full = assert_own_transition(c, actor, &source, &result).await?;
    let reread = source_at(c, actor, run_id, "").await?.ok_or_else(|| refusal(source_changed()))?;
    if reread.image != full.image {
        return Err(refusal(source_changed()));
    }
    serde_json::to_value(&result).map_err(|_| unavailable())
}
