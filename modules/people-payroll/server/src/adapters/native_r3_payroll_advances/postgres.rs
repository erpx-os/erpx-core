//! sqlx execution for the payroll advance writes: owner reads
//! (`people_payroll_rd_payroll_advance_request_engagement`,
//! `..._advance_row` with explicit `::text` date projection) and
//! one-transaction staged commits (engagement/no-pending guards +
//! stmt 22/23; advance-version guard + stmt 24/25/26 + notice
//! statements), each closing with the workflow ledger.

use super::application::{
    AdvanceFuture, AdvanceReads, AdvanceUnit, DecisionCommit, RequestCommit, decision_evidence,
    key_invalid, request_evidence,
};
use super::domain::{
    AdvanceActor, AdvanceRow, Bind, DecisionResult, EngagementRow, OP_REQUEST, RequestResult,
    Stmt, decide_operation, decision_input_json, request_hash, request_input_json, unavailable,
    valid_id,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::Row;

/// `people_payroll_rd_payroll_advance_request_engagement`.
pub const SQL_ENGAGEMENT: &str = "SELECT e.id,e.company_id,e.currency,e.status,e.pay_group_id,p.id person_id,p.user_id,p.legal_name FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id AND p.company_id=e.company_id WHERE e.id=$1 AND e.company_id=$2 AND p.status='active'";
/// `people_payroll_rd_payroll_advance_row` (explicit columns;
/// `first_deduction_period` cast to text for the sqlx driver).
pub const SQL_ADVANCE_ROW: &str = "SELECT a.id,a.company_id,a.engagement_id,a.person_id,a.amount_minor,a.installment_count,a.first_deduction_period::text AS first_deduction_period,a.currency,a.reason,a.status,a.version,a.requested_by,a.approved_by,a.review_reason,a.reviewed_at,a.created_at,a.updated_at,p.user_id FROM hr_payroll_advances a JOIN hr_people p ON p.id=a.person_id WHERE a.id=$1 AND a.company_id=$2";
/// Workflow replay read.
pub const SQL_REPLAY: &str = "SELECT request_hash,result_json,operation,actor_id,authority_json::text AS authority_json FROM command_receipts WHERE command_id=$1";
/// Guard `pp_guard_advance_engagement`.
pub const GUARD_ENGAGEMENT: &str = "EXISTS(SELECT 1 FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id WHERE e.id=$1 AND e.company_id=$2 AND e.currency=$3 AND e.status IN ('active','suspended') AND p.status='active')";
/// Guard `pp_guard_advance_no_pending`.
pub const GUARD_NO_PENDING: &str =
    "NOT EXISTS(SELECT 1 FROM hr_payroll_advances WHERE engagement_id=$1 AND status='pending')";
/// Guard `pp_guard_advance_version`.
pub const GUARD_VERSION: &str = "EXISTS(SELECT 1 FROM hr_payroll_advances WHERE id=$1 AND company_id=$2 AND status='pending' AND version=$3)";
/// `people_payroll_stmt_22` advance insert.
pub const SQL_INSERT: &str = "INSERT INTO hr_payroll_advances(id,company_id,engagement_id,person_id,amount_minor,installment_count,first_deduction_period,currency,reason,requested_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)";
/// `people_payroll_stmt_23` request event.
pub const SQL_EVENT_REQUEST: &str = "INSERT INTO hr_payroll_advance_events(id,advance_id,company_id,action,actor_id,advance_version,evidence_json,created_at) VALUES($1,$2,$3,'requested',$4,$5,$6,$7)";
/// `people_payroll_stmt_24` advance decision update.
pub const SQL_DECIDE: &str = "UPDATE hr_payroll_advances SET status=$1,version=version+1,approved_by=CASE WHEN $2='approved' THEN $3 ELSE approved_by END,review_reason=$4,reviewed_at=$5,updated_at=$6 WHERE id=$7";
/// `people_payroll_stmt_25` decision event.
pub const SQL_EVENT_DECIDE: &str = "INSERT INTO hr_payroll_advance_events(id,advance_id,company_id,action,actor_id,advance_version,evidence_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)";
/// `people_payroll_stmt_26` repayment insert.
pub const SQL_REPAYMENT: &str = "INSERT INTO hr_payroll_advance_repayments(id,advance_id,company_id,sequence,due_period_start,due_period_end,amount_minor,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)";

pub const ALL_STATEMENTS: [&str; 10] = [
    SQL_ENGAGEMENT,
    SQL_ADVANCE_ROW,
    SQL_REPLAY,
    GUARD_ENGAGEMENT,
    GUARD_NO_PENDING,
    GUARD_VERSION,
    SQL_INSERT,
    SQL_EVENT_REQUEST,
    SQL_DECIDE,
    SQL_EVENT_DECIDE,
];

fn text(row: &sqlx::postgres::PgRow, column: &str) -> Result<String, BusinessError> {
    row.try_get::<String, _>(column).map_err(|_| unavailable())
}

fn optional_text(
    row: &sqlx::postgres::PgRow,
    column: &str,
) -> Result<Option<String>, BusinessError> {
    row.try_get::<Option<String>, _>(column)
        .map_err(|_| unavailable())
}

fn integer(row: &sqlx::postgres::PgRow, column: &str) -> Result<i64, BusinessError> {
    row.try_get::<i64, _>(column).map_err(|_| unavailable())
}

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

fn conflict() -> BusinessError {
    err(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

fn people_changed(message: &'static str) -> BusinessError {
    err(FailureKind::Conflict, "PEOPLE_CHANGED", message)
}

fn context_bound(
    operation: &str,
    actor_id: &str,
    authority_json: &str,
    expected_operation: &str,
    expected_actor: &str,
    expected_company: &str,
) -> bool {
    if operation != expected_operation || actor_id != expected_actor {
        return false;
    }
    serde_json::from_str::<serde_json::Value>(authority_json)
        .ok()
        .and_then(|value| {
            value
                .get("companyId")
                .and_then(serde_json::Value::as_str)
                .map(|company| company == expected_company)
        })
        .unwrap_or(false)
}

fn prior_result<T: serde::de::DeserializeOwned>(
    stored_hash: &str,
    raw: Option<String>,
    expected: &str,
) -> Result<T, BusinessError> {
    if stored_hash != expected {
        return Err(conflict());
    }
    let text = raw.ok_or_else(unavailable)?;
    serde_json::from_str(&text).map_err(|_| unavailable())
}

/// One Pg store implementing the advance reads and write units.
pub struct PgAdvances {
    pool: DatabasePool,
}

impl PgAdvances {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    fn unit(&self) -> PgUnitOfWork {
        PgUnitOfWork::new(self.pool.clone())
    }
}

impl AdvanceReads for PgAdvances {
    fn engagement<'a>(
        &'a self,
        company_id: &'a str,
        engagement_id: &'a str,
    ) -> AdvanceFuture<'a, Option<EngagementRow>> {
        let company_id = company_id.to_owned();
        let engagement_id = engagement_id.to_owned();
        Box::pin(async move {
            if !valid_id(&engagement_id) {
                return Ok(None);
            }
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_ENGAGEMENT))
                .bind(&engagement_id)
                .bind(&company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(EngagementRow {
                    id: text(row, "id")?,
                    currency: text(row, "currency")?,
                    status: text(row, "status")?,
                    pay_group_id: optional_text(row, "pay_group_id")?,
                    person_id: text(row, "person_id")?,
                    user_id: optional_text(row, "user_id")?,
                })),
                None => Ok(None),
            }
        })
    }

    fn advance_row<'a>(
        &'a self,
        company_id: &'a str,
        advance_id: &'a str,
    ) -> AdvanceFuture<'a, Option<AdvanceRow>> {
        let company_id = company_id.to_owned();
        let advance_id = advance_id.to_owned();
        Box::pin(async move {
            if !valid_id(&advance_id) {
                return Ok(None);
            }
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_ADVANCE_ROW))
                .bind(&advance_id)
                .bind(&company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(AdvanceRow {
                    status: text(row, "status")?,
                    version: integer(row, "version")?,
                    requested_by: text(row, "requested_by")?,
                    amount_minor: integer(row, "amount_minor")?,
                    installment_count: integer(row, "installment_count")?,
                    first_deduction_period: text(row, "first_deduction_period")?,
                })),
                None => Ok(None),
            }
        })
    }
}

type TxError = PgTransactionError<BusinessError>;

fn biz(error: BusinessError) -> TxError {
    PgTransactionError::Business(error)
}

fn map_tx(error: TxError) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn key_gate(key: &str) -> Result<(), BusinessError> {
    if !super::domain::valid_commit_key(key) {
        return Err(key_invalid());
    }
    Ok(())
}

async fn replay_in_tx<T: serde::de::DeserializeOwned>(
    connection: &mut sqlx::PgConnection,
    key: &str,
    hash: &str,
    operation: &str,
    actor_id: &str,
    company_id: &str,
) -> Result<Option<T>, TxError> {
    let prior = sqlx::query(sqlx::AssertSqlSafe(SQL_REPLAY))
        .bind(key)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    match &prior {
        Some(row) => {
            let stored_operation: String = row
                .try_get("operation")
                .map_err(|_| biz(unavailable()))?;
            let stored_actor: String = row
                .try_get("actor_id")
                .map_err(|_| biz(unavailable()))?;
            let authority: String = row
                .try_get("authority_json")
                .map_err(|_| biz(unavailable()))?;
            if !context_bound(
                &stored_operation,
                &stored_actor,
                &authority,
                operation,
                actor_id,
                company_id,
            ) {
                return Err(biz(conflict()));
            }
            let stored: String = row
                .try_get("request_hash")
                .map_err(|_| biz(unavailable()))?;
            let raw: Option<String> = row.try_get("result_json").map_err(|_| biz(unavailable()))?;
            Ok(Some(prior_result(&stored, raw, hash).map_err(biz)?))
        }
        None => Ok(None),
    }
}

async fn replay_pool<T: serde::de::DeserializeOwned>(
    pool: &DatabasePool,
    key: &str,
    hash: &str,
    operation: Option<&str>,
) -> Result<Option<T>, BusinessError> {
    let row = sqlx::query(sqlx::AssertSqlSafe(SQL_REPLAY))
        .bind(key)
        .fetch_optional(pool.raw())
        .await
        .map_err(|_| unavailable())?;
    match &row {
        Some(row) => {
            let stored_operation: String =
                row.try_get("operation").map_err(|_| unavailable())?;
            let bound = match operation {
                Some(expected) => stored_operation == expected,
                None => stored_operation != OP_REQUEST,
            };
            if !bound {
                return Err(conflict());
            }
            let stored: String = row.try_get("request_hash").map_err(|_| unavailable())?;
            let raw: Option<String> = row.try_get("result_json").map_err(|_| unavailable())?;
            Ok(Some(prior_result(&stored, raw, hash)?))
        }
        None => Ok(None),
    }
}

async fn exec_stmt(connection: &mut sqlx::PgConnection, stmt: &Stmt) -> Result<(), TxError> {
    let mut query = sqlx::query(sqlx::AssertSqlSafe(stmt.sql.as_str()));
    for bind in &stmt.binds {
        query = match bind {
            Bind::Text(value) => query.bind(value),
            Bind::OptText(value) => query.bind(value),
            Bind::I64(value) => query.bind(value),
            Bind::F64(value) => query.bind(value),
            Bind::Bool(value) => query.bind(value),
            Bind::Null => query.bind(Option::<String>::None),
        };
    }
    query
        .execute(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    Ok(())
}

impl AdvanceUnit for PgAdvances {
    fn replay_request<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> AdvanceFuture<'a, Option<RequestResult>> {
        let key = key.to_owned();
        let hash = hash.to_owned();
        Box::pin(async move { replay_pool(&self.pool, &key, &hash, Some(OP_REQUEST)).await })
    }

    fn replay_decide<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> AdvanceFuture<'a, Option<DecisionResult>> {
        let key = key.to_owned();
        let hash = hash.to_owned();
        Box::pin(async move { replay_pool(&self.pool, &key, &hash, None).await })
    }

    fn commit_request<'a>(
        &'a self,
        commit: &'a RequestCommit<'a>,
    ) -> AdvanceFuture<'a, RequestResult> {
        let actor = commit.actor.clone();
        let engagement = commit.engagement.clone();
        let input = commit.input.clone();
        let amount_minor = commit.amount_minor;
        let notice = commit.notice.to_vec();
        let key = commit.key.to_owned();
        let now_ms = commit.now_ms;
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            let id = format!("payroll-advance-{key}");
            let hash = request_hash(&actor, OP_REQUEST, &id, &request_input_json(&input));
            let result = RequestResult {
                id: id.clone(),
                engagement_id: engagement.id.clone(),
                person_id: engagement.person_id.clone(),
                status: "pending".to_owned(),
                version: 1,
                amount_minor,
            };
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let engagement = engagement.clone();
                let input = input.clone();
                let notice = notice.clone();
                let key = key.clone();
                let hash = hash.clone();
                let result = result.clone();
                Box::pin(async move {
                    if let Some(prior) = replay_in_tx::<RequestResult>(
                        &mut *connection,
                        &key,
                        &hash,
                        OP_REQUEST,
                        &actor.user_id,
                        &actor.company_id,
                    )
                    .await?
                    {
                        return Ok(prior);
                    }
                    let ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT ({GUARD_ENGAGEMENT})"
                    )))
                    .bind(&input.engagement_id)
                    .bind(&actor.company_id)
                    .bind(&input.currency)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if !ok {
                        return Err(biz(people_changed(
                            "Active employee engagement changed; reload and resubmit.",
                        )));
                    }
                    let ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT ({GUARD_NO_PENDING})"
                    )))
                    .bind(&input.engagement_id)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if !ok {
                        return Err(biz(people_changed(
                            "A pending advance now exists for this engagement.",
                        )));
                    }
                    sqlx::query(sqlx::AssertSqlSafe(SQL_INSERT))
                        .bind(&result.id)
                        .bind(&actor.company_id)
                        .bind(&engagement.id)
                        .bind(&engagement.person_id)
                        .bind(amount_minor)
                        .bind(input.installment_count)
                        .bind(&input.first_deduction_period)
                        .bind(&input.currency)
                        .bind(&input.reason)
                        .bind(&actor.user_id)
                        .bind(now_ms)
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_EVENT_REQUEST))
                        .bind(format!("payroll-advance-event-{key}"))
                        .bind(&result.id)
                        .bind(&actor.company_id)
                        .bind(&actor.user_id)
                        .bind(1_i64)
                        .bind(request_evidence(&input, amount_minor))
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    for stmt in &notice {
                        exec_stmt(&mut *connection, stmt).await?;
                    }
                    insert_ledger(
                        &mut *connection,
                        Ledger {
                            actor: &actor,
                            key: &key,
                            operation: OP_REQUEST,
                            record_type: "hr_payroll_advances",
                            audit_stem: "people-payroll-advance",
                            record_id: &result.id,
                            version: result.version,
                            result: &result,
                            state: "pending",
                            hash: &hash,
                            now_ms,
                        },
                    )
                    .await?;
                    Ok(result)
                })
            })
            .await
            .map_err(map_tx)
        })
    }

    fn commit_decide<'a>(
        &'a self,
        commit: &'a DecisionCommit<'a>,
    ) -> AdvanceFuture<'a, DecisionResult> {
        let actor = commit.actor.clone();
        let advance_id = commit.advance_id.to_owned();
        let input = commit.input.clone();
        let repayments = commit.repayments.to_vec();
        let notice = commit.notice.to_vec();
        let key = commit.key.to_owned();
        let now_ms = commit.now_ms;
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            let operation = decide_operation(&input.action);
            let hash = request_hash(
                &actor,
                &operation,
                &advance_id,
                &decision_input_json(&input),
            );
            let status = match input.action.as_str() {
                "approve" => "approved",
                "reject" => "rejected",
                _ => "cancelled",
            };
            let result = DecisionResult {
                id: advance_id.clone(),
                status: status.to_owned(),
                version: input.expected_version + 1,
            };
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let advance_id = advance_id.clone();
                let input = input.clone();
                let repayments = repayments.clone();
                let notice = notice.clone();
                let key = key.clone();
                let hash = hash.clone();
                let result = result.clone();
                let operation = operation.clone();
                Box::pin(async move {
                    if let Some(prior) = replay_in_tx::<DecisionResult>(
                        &mut *connection,
                        &key,
                        &hash,
                        &operation,
                        &actor.user_id,
                        &actor.company_id,
                    )
                    .await?
                    {
                        return Ok(prior);
                    }
                    let ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT ({GUARD_VERSION})"
                    )))
                    .bind(&advance_id)
                    .bind(&actor.company_id)
                    .bind(input.expected_version)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if !ok {
                        return Err(biz(err(
                            FailureKind::Conflict,
                            "PAYROLL_ADVANCE_CHANGED",
                            "This advance changed. Reload before deciding.",
                        )));
                    }
                    sqlx::query(sqlx::AssertSqlSafe(SQL_DECIDE))
                        .bind(&result.status)
                        .bind(&result.status)
                        .bind(&actor.user_id)
                        .bind(&input.reason)
                        .bind(now_ms)
                        .bind(now_ms)
                        .bind(&advance_id)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    let event_action = if input.action == "approve" {
                        "approved"
                    } else {
                        result.status.as_str()
                    };
                    sqlx::query(sqlx::AssertSqlSafe(SQL_EVENT_DECIDE))
                        .bind(format!("payroll-advance-event-{key}"))
                        .bind(&advance_id)
                        .bind(&actor.company_id)
                        .bind(event_action)
                        .bind(&actor.user_id)
                        .bind(result.version)
                        .bind(decision_evidence(&input.reason, &result.status))
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    for stmt in &notice {
                        exec_stmt(&mut *connection, stmt).await?;
                    }
                    for repayment in &repayments {
                        sqlx::query(sqlx::AssertSqlSafe(SQL_REPAYMENT))
                            .bind(format!(
                                "payroll-advance-repayment-{key}-{}",
                                repayment.sequence
                            ))
                            .bind(&advance_id)
                            .bind(&actor.company_id)
                            .bind(repayment.sequence)
                            .bind(&repayment.period_start)
                            .bind(&repayment.period_end)
                            .bind(repayment.amount_minor)
                            .bind(now_ms)
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| biz(unavailable()))?;
                    }
                    insert_ledger(
                        &mut *connection,
                        Ledger {
                            actor: &actor,
                            key: &key,
                            operation: &operation,
                            record_type: "hr_payroll_advances",
                            audit_stem: "people-payroll-advance",
                            record_id: &result.id,
                            version: result.version,
                            result: &result,
                            state: &result.status.clone(),
                            hash: &hash,
                            now_ms,
                        },
                    )
                    .await?;
                    Ok(result)
                })
            })
            .await
            .map_err(map_tx)
        })
    }
}

struct Ledger<'a, T: serde::Serialize> {
    actor: &'a AdvanceActor,
    key: &'a str,
    operation: &'a str,
    record_type: &'a str,
    audit_stem: &'a str,
    record_id: &'a str,
    version: i64,
    result: &'a T,
    state: &'a str,
    hash: &'a str,
    now_ms: i64,
}

async fn insert_ledger<T: serde::Serialize>(
    connection: &mut sqlx::PgConnection,
    ledger: Ledger<'_, T>,
) -> Result<(), TxError> {
    let Ledger {
        actor,
        key,
        operation,
        record_type,
        audit_stem,
        record_id,
        version,
        result,
        state,
        hash,
        now_ms,
    } = ledger;
    let authority = serde_json::json!({
        "role": actor.role,
        "assignmentId": actor.assignment_id,
        "companyId": actor.company_id,
        "branchId": serde_json::Value::Null,
        "departmentId": serde_json::Value::Null,
        "userId": actor.user_id,
    })
    .to_string();
    let changed = sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING",
    )
    .bind(key)
    .bind(operation)
    .bind(&actor.user_id)
    .bind(hash)
    .bind(record_id)
    .bind(serde_json::to_string(result).map_err(|_| biz(unavailable()))?)
    .bind(now_ms)
    .bind(&authority)
    .execute(&mut *connection)
    .await
    .map_err(|_| biz(unavailable()))?
    .rows_affected();
    if changed != 1 {
        return Err(biz(conflict()));
    }
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$7,$9,$10) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("{audit_stem}-audit-{key}"))
    .bind(key)
    .bind(&actor.user_id)
    .bind(&actor.assignment_id)
    .bind(operation)
    .bind(record_type)
    .bind(record_id)
    .bind(version)
    .bind(now_ms)
    .bind(&authority)
    .execute(&mut *connection)
    .await
    .map_err(|_| biz(unavailable()))?;
    let payload = serde_json::json!({
        "authority": serde_json::from_str::<serde_json::Value>(&authority).unwrap_or(serde_json::Value::Null),
        "id": record_id,
        "state": state,
        "companyId": actor.company_id,
        "version": version,
    })
    .to_string();
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("{audit_stem}-outbox-{key}"))
    .bind(key)
    .bind(operation)
    .bind(record_type)
    .bind(record_id)
    .bind(version)
    .bind(payload)
    .bind(now_ms)
    .execute(&mut *connection)
    .await
    .map_err(|_| biz(unavailable()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statements_keep_retained_shape() {
        assert!(SQL_INSERT.contains("hr_payroll_advances"));
        assert!(SQL_DECIDE.contains("approved_by=CASE"));
        assert!(GUARD_NO_PENDING.contains("status='pending'"));
        assert_eq!(ALL_STATEMENTS.len(), 10);
    }

    #[test]
    fn replay_context_binds_persisted_owner_before_decode() {
        let authority = r#"{"role":"payroll","assignmentId":"asg-1","companyId":"co-1","branchId":null,"departmentId":null,"userId":"user-1"}"#;
        assert!(context_bound(
            OP_REQUEST,
            "user-1",
            authority,
            OP_REQUEST,
            "user-1",
            "co-1"
        ));
        assert!(!context_bound(
            OP_REQUEST,
            "user-2",
            authority,
            OP_REQUEST,
            "user-1",
            "co-1"
        ));
        assert!(!context_bound(
            OP_REQUEST,
            "user-1",
            authority,
            OP_REQUEST,
            "user-1",
            "co-2"
        ));
        assert!(!context_bound(
            OP_REQUEST,
            "user-1",
            authority,
            "people.payroll.advance.approve",
            "user-1",
            "co-1"
        ));
        assert!(!context_bound(
            OP_REQUEST, "user-1", "not-json", OP_REQUEST, "user-1", "co-1"
        ));
        assert!(SQL_REPLAY.contains("operation,actor_id,authority_json"));
    }
}
