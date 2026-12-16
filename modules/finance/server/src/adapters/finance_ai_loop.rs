//! Native Finance AI generation/scan background loops
//! (`runFinanceAi`, `drainFinanceAi`, `scanFinanceAi`).
//!
//! Owner application successors of the retained TS loops in
//! `application/ai.ts#runFinanceAi/#drainFinanceAi/#scanFinanceAi`
//! over `adapters/finance-ai.ts` port implementations. The
//! HTTP-visible policy/prepare/dismiss/apply surface landed in
//! `finance_ai_command`; this module owns the loops those
//! queues feed: lease claim (`ai_stmt_3`), generation through
//! the agent transport, result validation
//! (`validateFinanceAiResult`), completion
//! (`ai_stmt_8`/`ai_stmt_9` + usage statement + ready event),
//! lease failure (`ai_stmt_10`/`ai_stmt_11` + failed/stale
//! event), drain exhaustion (`ai_stmt_12`/`ai_stmt_18`), and
//! the periodic scan (policy claim `ai_stmt_14`, candidate
//! reads, queueing through the landed `queue_ai_prepare`,
//! receipt-extraction legs, `ai_stmt_15`/`ai_stmt_16` marks).
//! Background duties have no HTTP route: composition invokes
//! them from the jobs runtime exactly as TS `jobs.ts` runs
//! `scanFinanceAi` then `drainFinanceAi`, and the job
//! projector runs `drainFinanceAi`.
//!
//! Cross-owner legs are ports, never silently skipped: the
//! generation transport, captured-actor reconstruction,
//! current-authority recheck, decided facts, usage statement,
//! lease renewal and the receipt-extraction scan/queue legs
//! come from [`FinanceAiLoopPort`]; provider snapshot/guard
//! and snapshot assembly reuse the landed
//! [`FinanceAiProviderPort`]/[`FinanceAiSnapshotPort`] from
//! `finance_ai_command`. While any required port is unbound
//! the loops fail closed (`FINANCE_AI_LOOP_UNAVAILABLE`)
//! before claiming work.
//!
//! Composition supplies a serializable connection per duty
//! run (the R3 owner-unit pattern); claim/complete/fail steps
//! execute on that unit in retained order. The TS lease
//! renewal interval (30s, `ai_stmt_2` through the IM-owned
//! connection) is a spawned task calling the port's
//! connection-owning `renew_lease`; it is stopped before the
//! run returns. The business date derives from the UTC
//! calendar day, the same no-tz-database divergence R3
//! documented for `queue_ai_prepare` (the snapshot port is
//! authoritative for its own snapshot day).
use super::finance_ai_command::{
    AiCommandActor, AiCommandFacts, AiPorts, AiPrepareInput, FinanceAiProviderPort,
    FinanceAiSnapshotPort, queue_ai_prepare,
};
use super::finance_owner_write::statement_sql;
use super::native_finance_read_sql::{
    FINANCE_GUARD_AI_LEASE, FINANCE_GUARD_AI_POLICY_ENABLED, FINANCE_GUARD_AI_SOURCE_REVISION,
    FINANCE_RD_AI_DAILY_EXISTS, FINANCE_RD_AI_SCAN_INVOICES, RD_AI_BANK_CANDIDATES,
    RD_AI_CLAIMABLE, RD_AI_DUE_PERIODS, RD_AI_DUE_POLICIES, RD_AI_POLICY, RD_AI_PROPOSAL_BY_SOURCE,
    RD_AI_REPORT_CHARTS, guard_statement, read_statement,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

/// Provider generation output (the TS `generate` return).
#[derive(Clone, Debug, PartialEq)]
pub struct AiGeneration {
    pub result: Value,
    pub input_tokens: i64,
    pub output_tokens: i64,
}

/// Receipt-extraction source verdict (console TS port).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AiExpenseSource {
    pub evidence_count: i64,
    pub source_version: i64,
    pub allowed: bool,
}

/// One claimed proposal row (the `ai_stmt_3` RETURNING image).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiClaimedProposal {
    pub id: String,
    pub company_id: String,
    pub kind: String,
    pub source_id: String,
    pub source_version: i64,
    pub source_hash: String,
    pub source_query_json: String,
    pub policy_version: i64,
    pub provider_json: String,
    pub actor_json: String,
    pub attempts: i64,
    pub usage_id: String,
}

/// Terminal outcome of one `runFinanceAi` invocation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AiRunOutcome {
    Completed,
    Skipped,
    Failed { stale: bool },
}

/// Cross-owner loop port composition wires (agent transport,
/// identity authority, People receipt extraction).
pub trait FinanceAiLoopPort: Send + Sync {
    /// Reconstruct the decided actor from the stored
    /// captured `actor_json` (the TS `JSON.parse` + job
    /// authority capture the queueing side stored).
    fn actor_from_json<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor_json: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<AiCommandActor, Error>> + Send + 'a>>;
    /// Decided facts for the reconstructed actor (grants +
    /// production-feature availability, the TS `enabled`).
    fn facts_for<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a AiCommandActor,
    ) -> Pin<Box<dyn Future<Output = Result<AiCommandFacts, Error>> + Send + 'a>>;
    /// TS `currentAuthority` recheck (job authority + scope
    /// + IAM mutation guards); typed stale failures surface
    /// as `IAM_JOB_STALE` / `FINANCE_AI_SCOPE_REQUIRED`.
    fn current_authority<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a AiCommandActor,
    ) -> Pin<Box<dyn Future<Output = Result<(), Error>> + Send + 'a>>;
    /// TS `generate` (agent-server transport; the impl owns
    /// provider endpoint resolution from `provider`).
    fn generate<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a AiCommandActor,
        claimed: &'a AiClaimedProposal,
        provider: &'a Value,
        content: &'a str,
        session_id: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<AiGeneration, Error>> + Send + 'a>>;
    /// TS `aiUsageStatement` (agent usage ledger row).
    #[allow(clippy::too_many_arguments)]
    fn usage_statement<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        usage_key: &'a str,
        provider: &'a Value,
        state: &'a str,
        input_tokens: i64,
        output_tokens: i64,
    ) -> Pin<Box<dyn Future<Output = Result<(), Error>> + Send + 'a>>;
    /// TS lease renewal tick (`ai_stmt_2`); the impl owns
    /// its connection (called from the spawned interval).
    fn renew_lease<'a>(
        &'a self,
        id: &'a str,
        token: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), Error>> + Send + 'a>>;
    /// TS `scanExpenses` (`financeAiReceiptCandidates`).
    fn scan_expenses<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a AiCommandActor,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<String>, Error>> + Send + 'a>>;
    /// TS `expenseSource` (evidence count/version/allowed).
    fn expense_source<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a AiCommandActor,
        id: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<AiExpenseSource, Error>> + Send + 'a>>;
    /// TS `queueExpense` (People `queueExpenseAi`).
    #[allow(clippy::too_many_arguments)]
    fn queue_expense<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a AiCommandActor,
        id: &'a str,
        source_version: i64,
        policy_version: i64,
        command: &'a CommandKey,
    ) -> Pin<Box<dyn Future<Output = Result<(), Error>> + Send + 'a>>;
}

/// Loop ports composition wires for the background duties.
pub struct AiLoopPorts<'a> {
    pub provider: Option<&'a dyn FinanceAiProviderPort>,
    pub snapshot: Option<&'a dyn FinanceAiSnapshotPort>,
    pub generation: Option<Arc<dyn FinanceAiLoopPort>>,
}

impl AiLoopPorts<'_> {
    /// No cross-owner ports wired (fail-closed).
    pub fn none() -> Self {
        Self {
            provider: None,
            snapshot: None,
            generation: None,
        }
    }

    fn require(
        &self,
    ) -> Result<
        (
            &dyn FinanceAiProviderPort,
            &dyn FinanceAiSnapshotPort,
            &Arc<dyn FinanceAiLoopPort>,
        ),
        Error,
    > {
        let provider = self.provider.ok_or_else(unavailable)?;
        let snapshot = self.snapshot.ok_or_else(unavailable)?;
        let generation = self.generation.as_ref().ok_or_else(unavailable)?;
        Ok((provider, snapshot, generation))
    }
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_AI_LOOP_UNAVAILABLE",
        "The Finance AI background duty is unavailable.",
    )
    .into()
}

fn conflict(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Conflict, code, message).into()
}

fn unprocessable(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::InvalidInput, code, message).into()
}

/// Marker for TS-zod schema failures on generated output:
/// `errorFacts` sees no typed code, so the failure lands on
/// the generic failed path with the default message.
fn schema_invalid() -> Error {
    BusinessError::invalid(
        "AI_RESULT_SCHEMA_INVALID",
        "AI could not prepare a valid proposal. Continue manually or retry.",
    )
    .into()
}

fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn sha256_hex(value: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(value.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

async fn serializable(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("FINANCE_OWNER_TRANSACTION_REQUIRED").into());
    }
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?;
    if isolation != "serializable" {
        return Err(PersistenceError::new("FINANCE_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

fn postgres_sql(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut position = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            position += 1;
            out.push('$');
            out.push_str(&position.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

fn bind_all<'q>(
    mut query: sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>,
    values: &'q [Value],
) -> sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments> {
    query = query.persistent(false);
    for value in values {
        query = match value {
            Value::String(text) => query.bind(text.as_str()),
            Value::Number(number) => query.bind(number.as_i64().unwrap_or(0)),
            Value::Bool(flag) => query.bind(*flag),
            Value::Null => query.bind(Option::<i64>::None),
            _ => query.bind(value.to_string()),
        };
    }
    query
}

async fn guard_ok(c: &mut PgConnection, kind: &str, binds: &[Value]) -> Result<bool, Error> {
    let guard = guard_statement(kind).ok_or_else(unavailable)?;
    if guard.bind_count != binds.len() {
        return Err(unavailable());
    }
    let sql = postgres_sql(guard.condition);
    let row = bind_all(sqlx::query(sqlx::AssertSqlSafe(sql.as_str())), binds)
        .fetch_one(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    Ok(row.try_get::<bool, usize>(0).unwrap_or(false))
}

async fn json_rows(c: &mut PgConnection, kind: &str, binds: &[Value]) -> Result<Vec<Value>, Error> {
    let plan = read_statement(kind).ok_or_else(unavailable)?;
    if plan.bind_count != binds.len() {
        return Err(unavailable());
    }
    let sql = format!(
        "SELECT to_jsonb(t)::text FROM ({}) t",
        postgres_sql(plan.sql)
    );
    let rows = bind_all(sqlx::query(sqlx::AssertSqlSafe(sql.as_str())), binds)
        .fetch_all(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    rows.into_iter()
        .map(|row| {
            let text: String = row.try_get::<String, usize>(0).map_err(|_| unavailable())?;
            serde_json::from_str(&text).map_err(|_| unavailable())
        })
        .collect()
}

fn opt_text(row: &Value, column: &str) -> Option<String> {
    match row.get(column) {
        Some(Value::String(value)) => Some(value.clone()),
        _ => None,
    }
}

fn num(row: &Value, column: &str) -> Result<i64, Error> {
    match row.get(column) {
        Some(Value::Number(number)) => number
            .as_i64()
            .or_else(|| number.as_u64().map(|v| v as i64))
            .ok_or_else(unavailable),
        Some(Value::String(value)) => value.parse().map_err(|_| unavailable()),
        _ => Err(unavailable()),
    }
}

fn text_of(row: &Value, column: &str) -> Result<String, Error> {
    opt_text(row, column).ok_or_else(unavailable)
}

/// Execute one admitted `ai_stmt_*` kind on the unit.
async fn exec_kind(c: &mut PgConnection, kind: &str, values: Vec<Value>) -> Result<u64, Error> {
    let sql = statement_sql(kind, values.len()).ok_or_else(unavailable)?;
    if sql.matches('?').count() != values.len() {
        return Err(unavailable());
    }
    let sql = postgres_sql(&sql);
    let result = bind_all(sqlx::query(sqlx::AssertSqlSafe(sql.as_str())), &values)
        .execute(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    Ok(result.rows_affected())
}

/// Execute one `ai_stmt_*` kind returning its row image
/// (claim / fail-lease / policy-claim RETURNING clauses).
async fn exec_kind_returning(
    c: &mut PgConnection,
    kind: &str,
    values: Vec<Value>,
) -> Result<Option<Value>, Error> {
    let sql = statement_sql(kind, values.len()).ok_or_else(unavailable)?;
    if sql.matches('?').count() != values.len() {
        return Err(unavailable());
    }
    let sql = format!("SELECT to_jsonb(t)::text FROM ({} ) t", postgres_sql(&sql));
    let row = bind_all(sqlx::query(sqlx::AssertSqlSafe(sql.as_str())), &values)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    let Some(row) = row else {
        return Ok(None);
    };
    let text: String = row.try_get::<String, usize>(0).map_err(|_| unavailable())?;
    Ok(Some(
        serde_json::from_str(&text).map_err(|_| unavailable())?,
    ))
}

async fn new_uuid(c: &mut PgConnection) -> Result<String, Error> {
    sqlx::query_scalar::<_, String>("SELECT gen_random_uuid()::text")
        .fetch_one(&mut *c)
        .await
        .map_err(|_| unavailable())
}

/// `ai_stmt_1` event insert with typed binds (the command id
/// is null on loop events, as in TS).
#[allow(clippy::too_many_arguments)]
async fn insert_ai_event(
    c: &mut PgConnection,
    id: &str,
    company_id: &str,
    proposal_id: &str,
    action: &str,
    actor_id: &str,
    evidence_json: &str,
    now: i64,
) -> Result<(), Error> {
    let sql = statement_sql("ai_stmt_1", 8).ok_or_else(unavailable)?;
    let sql = postgres_sql(&sql);
    sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .persistent(false)
        .bind(id)
        .bind(company_id)
        .bind(proposal_id)
        .bind(action)
        .bind(actor_id)
        .bind(Option::<String>::None)
        .bind(evidence_json)
        .bind(now)
        .execute(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    Ok(())
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { y + 1 } else { y }, month, day)
}

/// UTC calendar day (see module divergence note; mirrors
/// `finance_ai_command::business_date_of`).
fn business_date_of(now_ms: i64) -> String {
    let days = now_ms.div_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

/// TS stale set in `runFinanceAi`'s catch.
fn is_stale_code(code: &str) -> bool {
    matches!(
        code,
        "AI_STALE"
            | "AI_STAGE_CHANGED"
            | "IAM_JOB_STALE"
            | "FINANCE_AI_POLICY_DISABLED"
            | "FEATURE_COMING_SOON"
            | "PERMISSION_REQUIRED"
            | "FINANCE_AI_SCOPE_REQUIRED"
    )
}

/// Candidate skip set in `scanFinanceAi`'s per-input catch.
fn is_scan_skip_code(code: &str) -> bool {
    matches!(
        code,
        "STATUTORY_PROFILE_REQUIRED" | "AI_STAGE_CHANGED" | "CHART_NOT_FOUND"
    )
}

fn error_code(error: &Error) -> Option<&str> {
    match error {
        PgTransactionError::Business(error) => Some(&error.code),
        _ => None,
    }
}

fn error_message(error: &Error) -> Option<&str> {
    match error {
        PgTransactionError::Business(error) => Some(&error.message),
        _ => None,
    }
}

/// TS `JSON.stringify({kind, sources})` generation content.
/// Key order inside `sources` follows the snapshot port's
/// JSON text (serde map order may differ from TS; the content
/// is prompt text, never hashed or stored).
fn generation_content(kind: &str, sources: &Value) -> String {
    format!(
        "{{\"kind\":{},\"sources\":{}}}",
        json_string(kind),
        sources.to_string()
    )
}

/// Mirror `validateFinanceAiResult` over the parsed snapshot
/// JSON (`sources`/`accounts`/`bankPaymentIds`/`input.kind`).
/// Returns the result rebuilt in TS zod key order. Schema
/// violations fail with the `AI_RESULT_SCHEMA_INVALID`
/// marker; evidence violations keep their TS typed codes.
pub fn validate_ai_generation_result(result: &Value, snapshot: &Value) -> Result<Value, Error> {
    let object = result.as_object().ok_or_else(schema_invalid)?;
    let text = |value: &Value| value.as_str().map(ToOwned::to_owned);
    let summary = object
        .get("summary")
        .and_then(text)
        .map(|value| value.trim().to_owned())
        .filter(|value| (1..=2500).contains(&utf16_len(value)))
        .ok_or_else(schema_invalid)?;
    let raw_checks = object
        .get("checks")
        .and_then(Value::as_array)
        .filter(|items| items.len() <= 8)
        .ok_or_else(schema_invalid)?;
    let mut checks: Vec<String> = Vec::new();
    for item in raw_checks {
        let trimmed = item
            .as_str()
            .map(|value| value.trim().to_owned())
            .filter(|value| (1..=500).contains(&utf16_len(value)))
            .ok_or_else(schema_invalid)?;
        checks.push(trimmed);
    }
    let draft_text = match object.get("draftText") {
        Some(Value::Null) => None,
        Some(Value::String(value)) if utf16_len(value) <= 8000 => Some(value.clone()),
        _ => return Err(schema_invalid()),
    };
    let accounts = match object.get("accounts") {
        Some(Value::Null) => None,
        Some(Value::Object(fields)) => {
            let bounded = |field: &str, required: bool| -> Result<Option<String>, Error> {
                match fields.get(field) {
                    Some(Value::String(value)) if (1..=128).contains(&utf16_len(value)) => {
                        Ok(Some(value.clone()))
                    }
                    Some(Value::Null) if !required && utf16_len(field) > 0 => Ok(None),
                    _ => Err(schema_invalid()),
                }
            };
            Some((
                bounded("debitAccountId", true)?.unwrap_or_default(),
                bounded("creditAccountId", true)?.unwrap_or_default(),
                // taxAccountId: string max 128 or null.
                match fields.get("taxAccountId") {
                    Some(Value::Null) => None,
                    Some(Value::String(value)) if utf16_len(value) <= 128 => Some(value.clone()),
                    _ => return Err(schema_invalid()),
                },
            ))
        }
        _ => return Err(schema_invalid()),
    };
    let bank_payment_id = match object.get("bankPaymentId") {
        Some(Value::Null) => None,
        Some(Value::String(value)) if utf16_len(value) <= 128 => Some(value.clone()),
        _ => return Err(schema_invalid()),
    };
    let raw_citations = object
        .get("citations")
        .and_then(Value::as_array)
        .filter(|items| (1..=12).contains(&items.len()))
        .ok_or_else(schema_invalid)?;
    let mut citations: Vec<(String, String)> = Vec::new();
    for item in raw_citations {
        let fields = item.as_object().ok_or_else(schema_invalid)?;
        let source_id = fields
            .get("sourceId")
            .and_then(text)
            .filter(|value| (1..=180).contains(&utf16_len(value)))
            .ok_or_else(schema_invalid)?;
        let field = fields
            .get("field")
            .and_then(text)
            .filter(|value| (1..=100).contains(&utf16_len(value)))
            .ok_or_else(schema_invalid)?;
        citations.push((source_id, field));
    }

    let sources = snapshot
        .get("sources")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for (source_id, field) in &citations {
        let known = sources.iter().any(|source| {
            source.get("id").and_then(Value::as_str) == Some(source_id.as_str())
                && source
                    .get("data")
                    .and_then(Value::as_object)
                    .is_some_and(|data| data.contains_key(field.as_str()))
        });
        if !known {
            return Err(unprocessable(
                "AI_OUTPUT_INVALID",
                "AI referenced evidence outside the supplied source facts.",
            ));
        }
    }
    let kind = snapshot
        .get("input")
        .and_then(|input| input.get("kind"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    if bank_payment_id.is_some() {
        let allowed = kind == "bank_match"
            && snapshot
                .get("bankPaymentIds")
                .and_then(Value::as_array)
                .is_some_and(|ids| {
                    ids.iter()
                        .any(|id| id.as_str() == bank_payment_id.as_deref())
                });
        if !allowed {
            return Err(unprocessable(
                "AI_OUTPUT_INVALID",
                "AI selected an incompatible bank payment.",
            ));
        }
    }
    if let Some((debit, credit, tax)) = &accounts {
        let tax_minor = sources
            .first()
            .and_then(|source| source.get("data"))
            .and_then(|data| data.get("tax_minor"))
            .and_then(|value| {
                value
                    .as_i64()
                    .or_else(|| value.as_str().and_then(|s| s.parse().ok()))
            })
            .unwrap_or(0);
        if tax_minor > 0 && tax.is_none() {
            return Err(unprocessable(
                "AI_OUTPUT_INVALID",
                "A taxed invoice requires a distinct tax posting account.",
            ));
        }
        let mut ids = vec![debit.as_str(), credit.as_str()];
        if let Some(tax_id) = tax {
            ids.push(tax_id.as_str());
        }
        let available = snapshot
            .get("accounts")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let distinct = {
            let mut sorted = ids.clone();
            sorted.sort_unstable();
            sorted.dedup();
            sorted.len() == ids.len()
        };
        let known = ids.iter().all(|id| {
            available
                .iter()
                .any(|account| account.get("id").and_then(Value::as_str) == Some(id))
        });
        if kind != "invoice_review" || !distinct || !known {
            return Err(unprocessable(
                "AI_OUTPUT_INVALID",
                "AI suggested unavailable or conflicting posting accounts.",
            ));
        }
    }

    let mut out = serde_json::Map::new();
    out.insert("summary".to_owned(), json!(summary));
    out.insert(
        "checks".to_owned(),
        Value::Array(checks.into_iter().map(Value::String).collect()),
    );
    out.insert(
        "draftText".to_owned(),
        draft_text.map_or(Value::Null, Value::String),
    );
    out.insert(
        "accounts".to_owned(),
        match &accounts {
            Some((debit, credit, tax)) => json!({
                "debitAccountId": debit,
                "creditAccountId": credit,
                "taxAccountId": tax,
            }),
            None => Value::Null,
        },
    );
    out.insert(
        "bankPaymentId".to_owned(),
        bank_payment_id.map_or(Value::Null, Value::String),
    );
    out.insert(
        "citations".to_owned(),
        Value::Array(
            citations
                .into_iter()
                .map(|(source_id, field)| json!({"sourceId": source_id, "field": field}))
                .collect(),
        ),
    );
    Ok(Value::Object(out))
}

/// TS scan invoice mapping: draft → review, receivable →
/// collection, else payment preparation (due-gated).
fn invoice_candidate_kind(
    status: &str,
    kind: &str,
    due_date: &str,
    day: &str,
    kinds: &[String],
) -> Option<String> {
    let candidate = if status == "draft" {
        "invoice_review"
    } else if kind == "receivable" {
        "collection_draft"
    } else {
        "payment_preparation"
    };
    if !kinds.iter().any(|known| known == candidate) {
        return None;
    }
    if candidate == "payment_preparation" && due_date > day {
        return None;
    }
    Some(candidate.to_owned())
}

fn policy_kinds(row: &Value) -> Vec<String> {
    match row.get("kinds_json") {
        Some(Value::String(text)) => serde_json::from_str::<Vec<String>>(text).unwrap_or_default(),
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| item.as_str().map(ToOwned::to_owned))
            .collect(),
        _ => Vec::new(),
    }
}

async fn ai_policy_row(c: &mut PgConnection, company_id: &str) -> Result<Option<Value>, Error> {
    let rows = json_rows(c, RD_AI_POLICY, &[json!(company_id)]).await?;
    Ok(rows.into_iter().next())
}

/// TS `enabledPolicy`: enabled + kind listed, else the typed
/// 409. Returns the policy row.
async fn enabled_policy(
    c: &mut PgConnection,
    company_id: &str,
    kind: &str,
) -> Result<Value, Error> {
    let Some(policy) = ai_policy_row(c, company_id).await? else {
        return Err(conflict(
            "FINANCE_AI_POLICY_DISABLED",
            "This capability is not enabled in the Company Finance AI policy. Continue manually or review Finance setup.",
        ));
    };
    let enabled = matches!(policy.get("enabled"), Some(Value::Bool(true)));
    if !enabled || !policy_kinds(&policy).iter().any(|known| known == kind) {
        return Err(conflict(
            "FINANCE_AI_POLICY_DISABLED",
            "This capability is not enabled in the Company Finance AI policy. Continue manually or review Finance setup.",
        ));
    }
    Ok(policy)
}

fn production_check(facts: &AiCommandFacts) -> Result<(), Error> {
    if !facts.production_enabled {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "FEATURE_COMING_SOON",
            "Finance AI is not available for this Company.",
        )
        .into());
    }
    Ok(())
}

fn parse_claimed(row: &Value) -> Result<AiClaimedProposal, Error> {
    Ok(AiClaimedProposal {
        id: text_of(row, "id")?,
        company_id: text_of(row, "company_id")?,
        kind: text_of(row, "kind")?,
        source_id: text_of(row, "source_id")?,
        source_version: num(row, "source_version")?,
        source_hash: text_of(row, "source_hash")?,
        source_query_json: text_of(row, "source_query_json")?,
        policy_version: num(row, "policy_version")?,
        provider_json: text_of(row, "provider_json")?,
        actor_json: text_of(row, "actor_json")?,
        attempts: num(row, "attempts")?,
        usage_id: text_of(row, "usage_id")?,
    })
}

/// Generate one queued proposal (`runFinanceAi`). Returns
/// the terminal outcome; handled failures record the lease
/// failure exactly as TS and do not propagate. Composition
/// supplies the serializable unit and must commit/roll back
/// per run (a recorded failure commits with the unit).
pub async fn run_finance_ai(
    connection: &mut PgConnection,
    id: &str,
    now: i64,
    ports: &AiLoopPorts<'_>,
) -> Result<AiRunOutcome, Error> {
    let (provider_port, snapshot_port, generation_port) = ports.require()?;
    serializable(connection).await?;
    let token = new_uuid(connection).await?;
    let claimed_row = exec_kind_returning(
        connection,
        "ai_stmt_3",
        vec![
            json!(token),
            json!(now + 120_000),
            json!(now),
            json!(id),
            json!(now),
        ],
    )
    .await?;
    let Some(claimed_row) = claimed_row else {
        return Ok(AiRunOutcome::Skipped);
    };
    let claimed = parse_claimed(&claimed_row)?;

    // TS 30s renewal interval behind the port's own
    // connection; stopped before returning (finally block).
    let renewal_port = Arc::clone(generation_port);
    let renewal_id = claimed.id.clone();
    let renewal_token = token.clone();
    let renewal = tokio::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_millis(30_000)).await;
            let _ = renewal_port.renew_lease(&renewal_id, &renewal_token).await;
        }
    });

    let mut seen_provider: Option<Value> = None;
    let mut input_tokens: i64 = 0;
    let mut output_tokens: i64 = 0;
    let outcome: Result<(), Error> = async {
        let actor = generation_port
            .actor_from_json(connection, &claimed.actor_json)
            .await?;
        generation_port.current_authority(connection, &actor).await?;
        let facts = generation_port.facts_for(connection, &actor).await?;
        production_check(&facts)?;
        let policy = enabled_policy(connection, &actor.company_id, &claimed.kind).await?;
        if num(&policy, "version")? != claimed.policy_version {
            return Err(conflict(
                "AI_STALE",
                "The Company AI policy changed. Prepare a fresh proposal.",
            ));
        }
        let timezone = opt_text(&policy, "timezone").unwrap_or_else(|| "Asia/Bangkok".to_owned());
        let input: AiPrepareInput =
            serde_json::from_str(&claimed.source_query_json).map_err(|_| schema_invalid())?;
        let before = snapshot_port
            .snapshot(connection, &actor, &input, &timezone)
            .await?;
        let provider = provider_port
            .provider_snapshot(connection, &actor, "text")
            .await?;
        seen_provider = Some(provider.clone());
        if before.hash != claimed.source_hash || provider.to_string() != claimed.provider_json {
            return Err(conflict(
                "AI_STALE",
                "The source or provider changed. Prepare a fresh proposal.",
            ));
        }
        let snapshot_value: Value =
            serde_json::from_str(&before.snapshot_json).map_err(|_| unavailable())?;
        let sources = snapshot_value
            .get("sources")
            .cloned()
            .unwrap_or(Value::Null);
        let content = generation_content(&claimed.kind, &sources);
        if utf16_len(&content) > 60_000 {
            return Err(unprocessable(
                "AI_SOURCE_TOO_LARGE",
                "This evidence set is too large for a reliable proposal. Narrow the date range or review manually.",
            ));
        }
        let session_id = sha256_hex(&format!(
            "finance:{}:{}:{}",
            actor.company_id, claimed.kind, claimed.source_id
        ));
        let generated = generation_port
            .generate(
                connection,
                &actor,
                &claimed,
                &provider,
                &content,
                &session_id,
            )
            .await?;
        input_tokens = generated.input_tokens;
        output_tokens = generated.output_tokens;
        let result = validate_ai_generation_result(&generated.result, &snapshot_value)?;
        let result_json = result.to_string();
        generation_port.current_authority(connection, &actor).await?;
        let latest_policy =
            enabled_policy(connection, &actor.company_id, &claimed.kind).await?;
        let latest_version = num(&latest_policy, "version")?;
        let latest_timezone =
            opt_text(&latest_policy, "timezone").unwrap_or_else(|| "Asia/Bangkok".to_owned());
        let latest = provider_port
            .provider_snapshot(connection, &actor, "text")
            .await?;
        let current = snapshot_port
            .snapshot(connection, &actor, &input, &latest_timezone)
            .await?;
        if current.hash != claimed.source_hash
            || latest_version != claimed.policy_version
            || latest.to_string() != claimed.provider_json
        {
            return Err(conflict(
                "AI_STALE",
                "The source, policy or provider changed during preparation. Current records are preserved.",
            ));
        }
        seen_provider = Some(latest.clone());
        let command = CommandKey::new(format!("finance-ai-result-{token}"))
            .map_err(|_| unavailable())?;
        if !guard_ok(
            connection,
            FINANCE_GUARD_AI_POLICY_ENABLED,
            &[json!(actor.company_id), json!(latest_version)],
        )
        .await?
            || !provider_port
                .provider_guard_ok(connection, &actor, &command, &latest)
                .await?
            || !guard_ok(
                connection,
                FINANCE_GUARD_AI_SOURCE_REVISION,
                &[json!(actor.company_id), json!(current.company_revision)],
            )
            .await?
            || !guard_ok(
                connection,
                FINANCE_GUARD_AI_LEASE,
                &[json!(claimed.id), json!(token)],
            )
            .await?
        {
            return Err(unavailable());
        }
        exec_kind(
            connection,
            "ai_stmt_8",
            vec![json!(result_json), json!(now), json!(claimed.id), json!(token)],
        )
        .await?;
        exec_kind(
            connection,
            "ai_stmt_9",
            vec![
                json!(input_tokens),
                json!(output_tokens),
                json!(claimed.usage_id),
            ],
        )
        .await?;
        let usage_key = format!("{}:{}", claimed.usage_id, claimed.attempts);
        generation_port
            .usage_statement(
                connection,
                &usage_key,
                &latest,
                "succeeded",
                input_tokens,
                output_tokens,
            )
            .await?;
        let event_id = new_uuid(connection).await?;
        let evidence = format!(
            "{{\"sourceHash\":{},\"sourceVersion\":{},\"provider\":{},\"resultHash\":{}}}",
            json_string(&claimed.source_hash),
            claimed.source_version,
            latest.to_string(),
            json_string(&sha256_hex(&result_json)),
        );
        insert_ai_event(
            connection,
            &event_id,
            &actor.company_id,
            &claimed.id,
            "ready",
            &actor.user_id,
            &evidence,
            now,
        )
        .await?;
        Ok(())
    }
    .await;
    renewal.abort();

    match outcome {
        Ok(()) => Ok(AiRunOutcome::Completed),
        Err(error) => {
            let code = error_code(&error).unwrap_or_default();
            let stale = is_stale_code(code);
            let message = if code == "AI_RESULT_SCHEMA_INVALID" {
                "AI could not prepare a valid proposal. Continue manually or retry.".to_owned()
            } else {
                error_message(&error)
                    .unwrap_or("AI could not prepare a valid proposal. Continue manually or retry.")
                    .to_owned()
            };
            let actor = generation_port
                .actor_from_json(connection, &claimed.actor_json)
                .await?;
            let changed = exec_kind_returning(
                connection,
                "ai_stmt_10",
                vec![
                    json!(if stale { "stale" } else { "failed" }),
                    json!(message),
                    json!(now),
                    json!(claimed.id),
                    json!(token),
                ],
            )
            .await?;
            if changed.is_some() {
                exec_kind(
                    connection,
                    "ai_stmt_11",
                    vec![
                        json!(input_tokens),
                        json!(output_tokens),
                        json!(claimed.usage_id),
                    ],
                )
                .await?;
                if let Some(provider) = &seen_provider {
                    let usage_key = format!("{}:{}", claimed.usage_id, claimed.attempts);
                    generation_port
                        .usage_statement(
                            connection,
                            &usage_key,
                            provider,
                            "failed",
                            input_tokens,
                            output_tokens,
                        )
                        .await?;
                }
                let event_id = new_uuid(connection).await?;
                let evidence = format!(
                    "{{\"message\":{},\"attempts\":{}}}",
                    json_string(&message),
                    claimed.attempts
                );
                insert_ai_event(
                    connection,
                    &event_id,
                    &actor.company_id,
                    &claimed.id,
                    if stale { "stale" } else { "failed" },
                    &actor.user_id,
                    &evidence,
                    now,
                )
                .await?;
            }
            Ok(AiRunOutcome::Failed { stale })
        }
    }
}

/// Run claimable proposals then exhaust stale leases
/// (`drainFinanceAi`).
pub async fn drain_finance_ai(
    connection: &mut PgConnection,
    now: i64,
    ports: &AiLoopPorts<'_>,
) -> Result<(), Error> {
    ports.require()?;
    serializable(connection).await?;
    let pending = json_rows(connection, RD_AI_CLAIMABLE, &[json!(now)]).await?;
    for row in &pending {
        let id = text_of(row, "id")?;
        run_finance_ai(connection, &id, now, ports).await?;
    }
    exec_kind(connection, "ai_stmt_12", vec![json!(now), json!(now)]).await?;
    exec_kind(connection, "ai_stmt_18", Vec::new()).await?;
    Ok(())
}

fn prepare_input(kind: &str, source_id: &str) -> AiPrepareInput {
    AiPrepareInput {
        kind: kind.to_owned(),
        source_id: source_id.to_owned(),
        retry: Some(false),
        period_id: None,
        chart_id: None,
        filing_month: None,
        start_date: None,
        end_date: None,
    }
}

/// Periodic automatic preparation (`scanFinanceAi`): claim
/// each due policy, assemble candidates, queue at most two
/// per policy through the landed prepare path, then the
/// receipt-extraction leg; mark success/failure per policy.
pub async fn scan_finance_ai(
    connection: &mut PgConnection,
    now: i64,
    ports: &AiLoopPorts<'_>,
) -> Result<(), Error> {
    let (provider_port, snapshot_port, generation_port) = ports.require()?;
    serializable(connection).await?;
    let policies = json_rows(connection, RD_AI_DUE_POLICIES, &[json!(now)]).await?;
    for policy in &policies {
        let company_id = text_of(policy, "company_id")?;
        let policy_version = num(policy, "version")?;
        let claimed = exec_kind_returning(
            connection,
            "ai_stmt_14",
            vec![
                json!(now + 60_000),
                json!(company_id),
                json!(policy_version),
                json!(now),
            ],
        )
        .await?;
        if claimed.is_none() {
            continue;
        }
        let outcome: Result<(), Error> = async {
            let owner_json = text_of(policy, "owner_actor_json")?;
            let actor = generation_port
                .actor_from_json(connection, &owner_json)
                .await?;
            generation_port
                .current_authority(connection, &actor)
                .await?;
            let facts = generation_port.facts_for(connection, &actor).await?;
            production_check(&facts)?;
            let kinds = policy_kinds(policy);
            let timezone =
                opt_text(policy, "timezone").unwrap_or_else(|| "Asia/Bangkok".to_owned());
            let day = business_date_of(now);
            let mut candidates: Vec<AiPrepareInput> = Vec::new();
            if kinds.iter().any(|kind| kind == "today_brief") {
                candidates.push(prepare_input("today_brief", &day));
            }
            let invoice_rows = json_rows(
                connection,
                FINANCE_RD_AI_SCAN_INVOICES,
                &[
                    json!(actor.company_id),
                    json!(kinds.iter().any(|kind| kind == "invoice_review")),
                    json!(kinds.iter().any(|kind| kind == "collection_draft")),
                    json!(day),
                    json!(kinds.iter().any(|kind| kind == "payment_preparation")),
                    json!(policy_version),
                ],
            )
            .await?;
            for row in &invoice_rows {
                let status = opt_text(row, "status").unwrap_or_default();
                let kind = opt_text(row, "kind").unwrap_or_default();
                let due_date = opt_text(row, "due_date").unwrap_or_default();
                if let Some(candidate) =
                    invoice_candidate_kind(&status, &kind, &due_date, &day, &kinds)
                {
                    candidates.push(prepare_input(&candidate, &text_of(row, "id")?));
                }
            }
            if kinds.iter().any(|kind| kind == "bank_match") {
                let bank_rows = json_rows(
                    connection,
                    RD_AI_BANK_CANDIDATES,
                    &[json!(actor.company_id), json!(policy_version)],
                )
                .await?;
                for row in &bank_rows {
                    candidates.push(prepare_input("bank_match", &text_of(row, "id")?));
                }
            }
            for kind in ["close_review", "tax_review"] {
                if !kinds.iter().any(|known| known == kind) {
                    continue;
                }
                let period_rows = json_rows(
                    connection,
                    RD_AI_DUE_PERIODS,
                    &[
                        json!(actor.company_id),
                        json!(day),
                        json!(kind),
                        json!(policy_version),
                    ],
                )
                .await?;
                for row in &period_rows {
                    candidates.push(prepare_input(kind, &text_of(row, "id")?));
                }
            }
            if kinds.iter().any(|kind| kind == "report_explanation") {
                let chart_rows = json_rows(
                    connection,
                    RD_AI_REPORT_CHARTS,
                    &[json!(actor.company_id), json!(policy_version), json!(day)],
                )
                .await?;
                for row in &chart_rows {
                    let mut input = prepare_input("report_explanation", &text_of(row, "id")?);
                    input.start_date = Some(format!("{}-01", &day[..7.min(day.len())]));
                    input.end_date = Some(day.clone());
                    candidates.push(input);
                }
            }
            let mut queued = 0usize;
            for input in &candidates {
                if queued >= 2 {
                    break;
                }
                let attempt: Result<bool, Error> = async {
                    let snapshot = snapshot_port
                        .snapshot(connection, &actor, input, &timezone)
                        .await?;
                    let report = input.kind == "report_explanation";
                    let existing = json_rows(
                        connection,
                        RD_AI_PROPOSAL_BY_SOURCE,
                        &[
                            json!(actor.company_id),
                            json!(input.kind),
                            json!(input.source_id),
                            json!(policy_version),
                            json!(report),
                            json!(snapshot.version),
                            if report { json!(day) } else { Value::Null },
                            if report { json!(day) } else { Value::Null },
                        ],
                    )
                    .await?;
                    if !existing.is_empty() {
                        return Ok(false);
                    }
                    if input.kind == "today_brief" {
                        let daily = json_rows(
                            connection,
                            FINANCE_RD_AI_DAILY_EXISTS,
                            &[json!(actor.company_id), json!(day), json!(policy_version)],
                        )
                        .await?;
                        if !daily.is_empty() {
                            return Ok(false);
                        }
                    }
                    let key_text = new_uuid(connection).await?;
                    let key = CommandKey::new(key_text).map_err(|_| unavailable())?;
                    let command_ports = AiPorts {
                        provider: Some(provider_port),
                        snapshot: Some(snapshot_port),
                    };
                    queue_ai_prepare(connection, &actor, &facts, &key, input, now, &command_ports)
                        .await?;
                    Ok(true)
                }
                .await;
                match attempt {
                    Ok(true) => queued += 1,
                    Ok(false) => {}
                    Err(error) => {
                        if error_code(&error).is_some_and(is_scan_skip_code) {
                            continue;
                        }
                        return Err(error);
                    }
                }
            }
            if queued < 2 && kinds.iter().any(|kind| kind == "receipt_extraction") {
                let expenses = generation_port.scan_expenses(connection, &actor).await?;
                for expense_id in &expenses {
                    if queued >= 2 {
                        break;
                    }
                    let source = generation_port
                        .expense_source(connection, &actor, expense_id)
                        .await?;
                    if source.evidence_count == 0 || !source.allowed {
                        continue;
                    }
                    let key_text = new_uuid(connection).await?;
                    let key = CommandKey::new(key_text).map_err(|_| unavailable())?;
                    generation_port
                        .queue_expense(
                            connection,
                            &actor,
                            expense_id,
                            source.source_version,
                            policy_version,
                            &key,
                        )
                        .await?;
                    queued += 1;
                }
            }
            exec_kind(
                connection,
                "ai_stmt_15",
                vec![json!(company_id), json!(policy_version)],
            )
            .await?;
            Ok(())
        }
        .await;
        if let Err(error) = outcome {
            let message = error_message(&error)
                .unwrap_or(
                    "Automatic preparation is unavailable. Continue manually and review the Company AI policy.",
                )
                .to_owned();
            exec_kind(
                connection,
                "ai_stmt_16",
                vec![
                    json!(message),
                    json!(now + 15 * 60_000),
                    json!(company_id),
                    json!(policy_version),
                ],
            )
            .await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(kind: &str, tax_minor: i64) -> Value {
        json!({
            "sources": [{"id": "src-1", "label": "Invoice", "data": {"tax_minor": tax_minor, "total": 100}}],
            "accounts": [{"id": "acc-debit"}, {"id": "acc-credit"}, {"id": "acc-tax"}],
            "bankPaymentIds": ["bank-1"],
            "input": {"kind": kind},
        })
    }

    fn result() -> Value {
        json!({
            "summary": "Review the invoice.",
            "checks": ["Total agrees."],
            "draftText": null,
            "accounts": null,
            "bankPaymentId": null,
            "citations": [{"sourceId": "src-1", "field": "total"}],
        })
    }

    #[test]
    fn validate_generation_result_accepts_evidence_backed_output() {
        let validated =
            validate_ai_generation_result(&result(), &snapshot("invoice_review", 0)).unwrap();
        assert_eq!(validated["summary"], "Review the invoice.");
        assert_eq!(validated["citations"][0]["sourceId"], "src-1");
        // Schema violations carry the generic marker code.
        let bad =
            validate_ai_generation_result(&json!({"summary": ""}), &snapshot("invoice_review", 0))
                .unwrap_err();
        assert_eq!(error_code(&bad), Some("AI_RESULT_SCHEMA_INVALID"));
    }

    #[test]
    fn validate_generation_result_rejects_invented_evidence() {
        let mut invented = result();
        invented["citations"][0]["field"] = json!("invented_field");
        let error =
            validate_ai_generation_result(&invented, &snapshot("invoice_review", 0)).unwrap_err();
        assert_eq!(error_code(&error), Some("AI_OUTPUT_INVALID"));
        let mut wrong_bank = result();
        wrong_bank["bankPaymentId"] = json!("bank-1");
        let error =
            validate_ai_generation_result(&wrong_bank, &snapshot("invoice_review", 0)).unwrap_err();
        assert_eq!(error_code(&error), Some("AI_OUTPUT_INVALID"));
        let mut taxed = result();
        taxed["accounts"] = json!({
            "debitAccountId": "acc-debit",
            "creditAccountId": "acc-credit",
            "taxAccountId": null,
        });
        let error =
            validate_ai_generation_result(&taxed, &snapshot("invoice_review", 700)).unwrap_err();
        assert_eq!(error_code(&error), Some("AI_OUTPUT_INVALID"));
        taxed["accounts"]["taxAccountId"] = json!("acc-tax");
        assert!(validate_ai_generation_result(&taxed, &snapshot("invoice_review", 700)).is_ok());
        taxed["accounts"]["taxAccountId"] = json!("acc-unknown");
        assert_eq!(
            error_code(
                &validate_ai_generation_result(&taxed, &snapshot("invoice_review", 700))
                    .unwrap_err()
            ),
            Some("AI_OUTPUT_INVALID")
        );
    }

    #[test]
    fn scan_candidate_and_classification_helpers_match_ts() {
        let kinds = vec![
            "invoice_review".to_owned(),
            "collection_draft".to_owned(),
            "payment_preparation".to_owned(),
        ];
        assert_eq!(
            invoice_candidate_kind("draft", "payable", "2999-01-01", "2026-01-01", &kinds)
                .as_deref(),
            Some("invoice_review")
        );
        assert_eq!(
            invoice_candidate_kind("posted", "receivable", "2999-01-01", "2026-01-01", &kinds)
                .as_deref(),
            Some("collection_draft")
        );
        assert_eq!(
            invoice_candidate_kind("posted", "payable", "2026-01-02", "2026-01-01", &kinds),
            None
        );
        assert_eq!(
            invoice_candidate_kind("posted", "payable", "2026-01-01", "2026-01-01", &kinds)
                .as_deref(),
            Some("payment_preparation")
        );
        assert!(is_stale_code("AI_STALE"));
        assert!(is_stale_code("FINANCE_AI_POLICY_DISABLED"));
        assert!(!is_stale_code("AI_OUTPUT_INVALID"));
        assert!(!is_stale_code("AI_RESULT_SCHEMA_INVALID"));
        assert!(is_scan_skip_code("CHART_NOT_FOUND"));
        assert!(!is_scan_skip_code("AI_STALE"));
        assert_eq!(business_date_of(0), "1970-01-01");
        assert_eq!(business_date_of(1_700_000_000_000), "2023-11-14");
    }
}
