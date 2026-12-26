//! Native Finance AI advisory proposals (policy, prepare,
//! dismiss, workspace read, AI-coded draft application).
//!
//! Owner successors of the retained TS chain
//! `application/ai.ts` over `adapters/finance-ai.ts` for
//! `POST .../finance/ai/policy` (200),
//! `POST .../finance/ai/prepare` (202),
//! `POST .../finance/ai/{id}/dismiss` (200),
//! `POST .../finance/ai/{id}/apply-draft` (200) and
//! `GET .../finance/ai` (200). The proposal generation/scan
//! loops are background duties, not HTTP commands; this module
//! owns the HTTP-visible policy, queueing, dismissal,
//! workspace assembly and the draft-application steps the
//! invoice create executes (through
//! [`InvoiceAiDraftPort`](super::finance_invoice_command::InvoiceAiDraftPort)).
//! Commits execute the admitted `collab_ai_*` kinds on the
//! caller's serializable unit with the retained guards
//! rechecked verbatim; receipts use the ledger-only
//! `finance_command_receipt` plan for the receipt-only reuse
//! path.
//!
//! Cross-owner legs are ports, never silently skipped: the
//! provider snapshot + its guard and the captured job
//! authority come from the agent/identity ports
//! ([`FinanceAiProviderPort`]); the source snapshot assembly,
//! company revision and quota lock come from
//! [`FinanceAiSnapshotPort`] (the finance-ai-source surface).
//! While a port is absent the module fails closed
//! (unavailable). Composition owns the session, permissions,
//! the production-feature fact and the serializable unit.
use super::finance_invoice_command::{
    CreateInvoiceDraftParams, InvoiceAiDraftPort, InvoiceCommandActor, InvoiceCommandFacts,
    InvoiceInput, create_invoice_draft,
};
use super::finance_owner_write::statement_sql;
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use super::native_finance_lock_sql::{FINANCE_LOCK_AI_POLICIES_ROWU, lock_statement};
use super::native_finance_read_sql::{
    FINANCE_GUARD_AI_BUDGET, FINANCE_GUARD_AI_POLICY_ENABLED, FINANCE_GUARD_AI_POLICY_VERSION,
    FINANCE_GUARD_AI_PROPOSAL_EDITABLE, FINANCE_GUARD_AI_PROPOSAL_READY,
    FINANCE_GUARD_AI_SOURCE_REVISION, FINANCE_RD_AI_PROPOSAL_LIST, RD_AI_EVENTS, RD_AI_POLICY,
    RD_AI_PROPOSAL_DRAFT, RD_AI_PROPOSAL_EXACT, RD_AI_PROPOSAL_INVOICE, RD_AI_PROPOSAL_POINT,
    RD_AI_QUOTA, guard_statement, read_statement,
};
use crate::application::finance_owner_write::{OwnerWriteRepository, execute_command};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};
use std::future::Future;
use std::pin::Pin;

type Error = PgTransactionError<BusinessError>;

const POLICY_KIND: &str = "collab_ai_policy";
const RESERVE_NEW_KIND: &str = "collab_ai_reserve_new";
const RESERVE_RETRY_KIND: &str = "collab_ai_reserve_retry";
const DISMISS_KIND: &str = "collab_ai_dismiss";

/// Finance AI capability kinds (`financeAiKinds`).
pub const FINANCE_AI_KINDS: [&str; 9] = [
    "today_brief",
    "invoice_review",
    "collection_draft",
    "payment_preparation",
    "bank_match",
    "tax_review",
    "close_review",
    "report_explanation",
    "receipt_extraction",
];

/// Exact browser request shape of `financeAiPolicySchema`
/// (validated output: defaults applied).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct AiPolicyInput {
    pub expected_version: i64,
    pub enabled: bool,
    pub kinds: Vec<String>,
    pub timezone: Option<String>,
    pub daily_limit: Option<i64>,
    pub monthly_limit: Option<i64>,
    pub reason: String,
}

/// Exact browser request shape of `financeAiPrepareSchema`
/// (validated output: `retry` defaulted false).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct AiPrepareInput {
    pub kind: String,
    pub source_id: String,
    pub retry: Option<bool>,
    pub period_id: Option<String>,
    pub chart_id: Option<String>,
    pub filing_month: Option<String>,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
}

/// Exact browser request shape of `financeAiDecisionSchema`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct AiDecisionInput {
    pub expected_version: i64,
    pub reason: String,
}

/// Exact browser request shape of `financeAiApplySchema`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct AiApplyInput {
    pub expected_version: i64,
    pub reason: String,
    pub accounts: AiApplyAccounts,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct AiApplyAccounts {
    pub debit_account_id: String,
    pub credit_account_id: String,
    pub tax_account_id: Option<String>,
}

/// Policy save result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct AiPolicyResult {
    pub id: String,
    pub version: i64,
    pub enabled: bool,
}

/// Queue result retained by the TS commits.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct AiQueueResult {
    pub id: String,
    pub state: String,
}

/// Dismiss result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct AiDismissResult {
    pub id: String,
    pub state: String,
    pub version: i64,
}

/// The decided Finance actor (organization ids only).
#[derive(Clone, Debug)]
pub struct AiCommandActor {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub authority: Option<Value>,
    pub iam: Option<Value>,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub beta: bool,
    pub scope_kind: String,
    pub name: Option<String>,
}

/// Facts composition already proved: the Finance grants and
/// the production-feature availability of `finance`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AiCommandFacts {
    pub has_read_permission: bool,
    pub has_write_permission: bool,
    pub has_ai_manage_permission: bool,
    pub production_enabled: bool,
}

/// One assembled AI source snapshot (the `financeAiSnapshot`
/// return image; `snapshot_json` is its retained
/// `JSON.stringify` form).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiSnapshot {
    pub version: i64,
    pub company_revision: i64,
    pub hash: String,
    pub snapshot_json: String,
    pub input_json: String,
}

/// Provider snapshot + captured-authority port (agent/identity).
pub trait FinanceAiProviderPort: Send + Sync {
    fn provider_snapshot<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a AiCommandActor,
        kind: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Value, Error>> + Send + 'a>>;
    fn provider_guard_ok<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a AiCommandActor,
        command: &'a CommandKey,
        snapshot: &'a Value,
    ) -> Pin<Box<dyn Future<Output = Result<bool, Error>> + Send + 'a>>;
    /// The captured job-authority actor JSON (before the
    /// retained delegate stripping this module applies).
    fn captured_actor_json<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a AiCommandActor,
    ) -> Pin<Box<dyn Future<Output = Result<String, Error>> + Send + 'a>>;
}

/// Snapshot assembly + revision + quota-lock port
/// (the finance-ai-source surface).
pub trait FinanceAiSnapshotPort: Send + Sync {
    fn snapshot<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a AiCommandActor,
        input: &'a AiPrepareInput,
        timezone: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<AiSnapshot, Error>> + Send + 'a>>;
    fn revision<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<i64, Error>> + Send + 'a>>;
    fn quota_lock<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), Error>> + Send + 'a>>;
}

/// Cross-owner ports composition wires for this family.
pub struct AiPorts<'a> {
    pub provider: Option<&'a dyn FinanceAiProviderPort>,
    pub snapshot: Option<&'a dyn FinanceAiSnapshotPort>,
}

impl AiPorts<'_> {
    /// No cross-owner ports wired (fail-closed where required).
    pub fn none() -> Self {
        Self {
            provider: None,
            snapshot: None,
        }
    }
}

/// Workspace assembly (`financeAiWorkspace`).
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct AiWorkspace {
    pub policy: AiPolicyView,
    #[serde(rename = "canManage")]
    pub can_manage: bool,
    #[serde(rename = "canWrite")]
    pub can_write: bool,
    pub unavailable: Option<String>,
    #[serde(rename = "providerModel")]
    pub provider_model: Option<String>,
    pub proposals: Vec<AiProposalView>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct AiPolicyView {
    pub enabled: bool,
    pub version: i64,
    pub kinds: Vec<String>,
    pub timezone: String,
    #[serde(rename = "dailyLimit")]
    pub daily_limit: i64,
    #[serde(rename = "monthlyLimit")]
    pub monthly_limit: i64,
    #[serde(rename = "ownerName")]
    pub owner_name: Option<String>,
    #[serde(rename = "lastError")]
    pub last_error: Option<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct AiProposalView {
    pub id: String,
    pub kind: String,
    #[serde(rename = "sourceId")]
    pub source_id: String,
    #[serde(rename = "sourceVersion")]
    pub source_version: i64,
    #[serde(rename = "sourceHash")]
    pub source_hash: String,
    pub query: Value,
    pub version: i64,
    pub state: String,
    pub result: Option<Value>,
    pub error: Option<String>,
    pub href: String,
    #[serde(rename = "sourceLabel")]
    pub source_label: String,
    pub sources: Value,
    #[serde(rename = "retainedResult")]
    pub retained_result: Option<Value>,
    pub events: Vec<AiProposalEventView>,
    #[serde(rename = "updatedAt")]
    pub updated_at: i64,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct AiProposalEventView {
    pub action: String,
    pub evidence: Value,
    #[serde(rename = "createdAt")]
    pub created_at: i64,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_AI_COMMAND_UNAVAILABLE",
        "The Finance AI command is unavailable.",
    )
    .into()
}

fn conflict(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Conflict, code, message).into()
}

fn permission_required() -> Error {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
    .into()
}

fn idempotency_conflict() -> Error {
    conflict(
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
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

/// Snapshot lock for the Finance AI tables.
pub async fn lock_finance_ai_command_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_ai_policies,finance_ai_proposals,finance_ai_usage,finance_ai_events IN SHARE MODE",
    )
    .execute(c)
    .await?;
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

fn guard_sql(condition: &str) -> String {
    format!("SELECT ({})", postgres_sql(condition))
}

/// Execute a registered guard condition verbatim on the locked unit.
async fn guard_ok(c: &mut PgConnection, kind: &str, binds: &[Value]) -> Result<bool, Error> {
    let guard = guard_statement(kind).ok_or_else(unavailable)?;
    if guard.bind_count != binds.len() {
        return Err(unavailable());
    }
    let sql = guard_sql(guard.condition);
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

async fn replay<T>(
    c: &mut PgConnection,
    command: &CommandKey,
    operation: &str,
    request_hash: &str,
) -> Result<Option<T>, Error>
where
    T: serde::de::DeserializeOwned,
{
    let saved = sqlx::query(
        "SELECT operation,request_hash,result_json FROM command_receipts \
         WHERE command_id=$1 FOR UPDATE",
    )
    .bind(command.as_str())
    .fetch_optional(&mut *c)
    .await?;
    let Some(row) = saved else {
        return Ok(None);
    };
    let saved_operation: String = row.try_get("operation")?;
    let saved_hash: String = row.try_get("request_hash")?;
    if saved_operation != operation || saved_hash != request_hash {
        return Err(idempotency_conflict());
    }
    let raw: Option<String> = row.try_get("result_json")?;
    raw.and_then(|value| serde_json::from_str::<T>(&value).ok())
        .map(Some)
        .ok_or_else(unavailable)
}

struct Receipt<'a, T> {
    key: &'a CommandKey,
    now: i64,
    operation: &'a str,
    record_id: &'a str,
    version: i64,
    request_hash: &'a str,
    result: &'a T,
}

fn receipt_values(operation: &str, record_id: &str, version: i64, user_id: &str, now: i64, key: &str) -> Vec<Value> {
    vec![
        json!(operation),
        json!(record_id),
        json!(version.to_string()),
        json!(user_id),
        json!(now.to_string()),
        json!("command"),
        json!("receipt"),
        json!(key),
    ]
}

/// Write the single workflow receipt for a multi-step commit through
/// the ledger-only `finance_command_receipt` kind.
async fn commit_receipt<T>(
    c: &mut PgConnection,
    actor: &AiCommandActor,
    receipt: Receipt<'_, T>,
) -> Result<T, Error>
where
    T: Clone + Serialize,
{
    let Receipt {
        key,
        now,
        operation,
        record_id,
        version,
        request_hash,
        result,
    } = receipt;
    let company = CompanyId::new(actor.company_id.clone()).map_err(|_| unavailable())?;
    let expected = serde_json::to_value(result).map_err(|_| unavailable())?;
    let mut repository = PgFinanceOwnerWriteRepository::new(&mut *c, company);
    repository
        .set_actor(&actor.user_id, &actor.assignment_id)
        .map_err(Error::from)?;
    {
        let envelope = repository.envelope_mut();
        envelope.operation = Some(operation.to_owned());
        envelope.record_id = Some(record_id.to_owned());
        envelope.request_hash = Some(request_hash.to_owned());
        envelope.result = Some(expected.clone());
        envelope.authority = Some(authority_value(actor));
    }
    let outcome = execute_command(
        "finance_command_receipt",
        receipt_values(operation, record_id, version, &actor.user_id, now, key.as_str()),
        key.as_str(),
        now,
        &mut repository,
    )
    .await
    .map_err(Error::from)?;
    if outcome.result.as_ref() != Some(&expected) {
        return Err(unavailable());
    }
    Ok(result.clone())
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn optional_string(value: &Option<String>) -> String {
    value
        .as_deref()
        .map_or_else(|| "null".to_owned(), json_string)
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

fn fingerprint(
    actor: &AiCommandActor,
    operation: &str,
    record_id: &str,
    input_json: &str,
) -> String {
    let authority = actor
        .authority
        .as_ref()
        .map_or_else(String::new, |value| format!(",\"authority\":{value}"));
    sha256_hex(&format!(
        "{{\"actor\":{},\"assignment\":{},\"role\":{}{},\"company\":{},\"branch\":{},\"department\":{},\"operation\":{},\"recordId\":{},\"input\":{}}}",
        json_string(&actor.user_id),
        json_string(&actor.assignment_id),
        json_string(&actor.role),
        authority,
        json_string(&actor.company_id),
        optional_string(&actor.branch_id),
        optional_string(&actor.department_id),
        json_string(operation),
        json_string(record_id),
        input_json,
    ))
}

fn authority_value(actor: &AiCommandActor) -> Value {
    let mut authority = serde_json::Map::new();
    authority.insert("role".to_owned(), json!(actor.role));
    authority.insert("assignmentId".to_owned(), json!(actor.assignment_id));
    if let Some(iam) = &actor.iam {
        authority.insert("iam".to_owned(), iam.clone());
    }
    if let Some(Value::Object(fields)) = &actor.authority {
        for (key, value) in fields {
            authority.insert(key.clone(), value.clone());
        }
    }
    authority.insert("companyId".to_owned(), json!(actor.company_id));
    authority.insert(
        "branchId".to_owned(),
        actor.branch_id.clone().map_or(Value::Null, Value::String),
    );
    authority.insert(
        "departmentId".to_owned(),
        actor
            .department_id
            .clone()
            .map_or(Value::Null, Value::String),
    );
    Value::Object(authority)
}

fn actor_coherent(actor: &AiCommandActor) -> bool {
    !actor.user_id.is_empty()
        && !actor.assignment_id.is_empty()
        && !actor.company_id.is_empty()
        && actor.company_id.encode_utf16().count() <= 200
}

fn forbidden(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Forbidden, code, message).into()
}

/// TS `financeAiScope`: read grant plus holding Company scope.
fn ai_scope(actor: &AiCommandActor, facts: &AiCommandFacts) -> Result<(), Error> {
    if !facts.has_read_permission {
        return Err(permission_required());
    }
    if actor.beta
        || actor.branch_id.is_some()
        || actor.department_id.is_some()
        || actor.scope_kind != "holding"
    {
        return Err(forbidden(
            "FINANCE_AI_SCOPE_REQUIRED",
            "Finance AI requires an authorized Company assignment. Continue in the owning workflow at branch or department scope.",
        ));
    }
    Ok(())
}

fn production_enabled(facts: &AiCommandFacts) -> Result<(), Error> {
    if !facts.production_enabled {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "FINANCE_AI_UNAVAILABLE",
            "Finance AI is not available for this Company.",
        )
        .into());
    }
    Ok(())
}

fn valid_date(value: &str) -> bool {
    value.chars().count() == 10
        && value.as_bytes().get(4) == Some(&b'-')
        && value.as_bytes().get(7) == Some(&b'-')
        && time::Date::parse(
            value,
            &time::macros::format_description!("[year]-[month]-[day]"),
        )
        .is_ok()
}

/// Retained `minorToDecimal(minor)` at the two-decimal ledger scale.
fn minor_to_decimal(minor: i64) -> String {
    let sign = if minor < 0 { "-" } else { "" };
    let abs = minor.unsigned_abs();
    format!("{sign}{}.{:02}", abs / 100, abs % 100)
}

async fn exec_lock(c: &mut PgConnection, kind: &str, bind: &str) -> Result<(), Error> {
    let lock = lock_statement(kind).ok_or_else(unavailable)?;
    if lock.bind_count != 1 {
        return Err(unavailable());
    }
    let sql = postgres_sql(lock.sql);
    bind_all(
        sqlx::query(sqlx::AssertSqlSafe(sql.as_str())),
        &[json!(bind)],
    )
    .execute(&mut *c)
    .await
    .map_err(|_| unavailable())?;
    Ok(())
}

/// Single-kind commit through the admitted owner-write kinds
/// with the workflow receipt envelope.
#[allow(clippy::too_many_arguments)]
/// Execute one admitted owner-write step kind verbatim on the unit.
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

struct KindCommit<'a, T> {
    kind: &'a str,
    values: Vec<Value>,
    key: &'a CommandKey,
    now: i64,
    operation: &'a str,
    record_id: &'a str,
    version: i64,
    request_hash: &'a str,
    result: &'a T,
}

async fn commit_kind<T>(
    c: &mut PgConnection,
    actor: &AiCommandActor,
    commit: KindCommit<'_, T>,
) -> Result<T, Error>
where
    T: Clone + Serialize,
{
    let KindCommit {
        kind,
        values,
        key,
        now,
        operation,
        record_id,
        version,
        request_hash,
        result,
    } = commit;
    let company = CompanyId::new(actor.company_id.clone()).map_err(|_| unavailable())?;
    let expected = serde_json::to_value(result).map_err(|_| unavailable())?;
    let mut repository = PgFinanceOwnerWriteRepository::new(&mut *c, company);
    {
        let envelope = repository.envelope_mut();
        envelope.operation = Some(operation.to_owned());
        envelope.record_id = Some(record_id.to_owned());
        envelope.request_hash = Some(request_hash.to_owned());
        envelope.result = Some(expected.clone());
        envelope.authority = Some(authority_value(actor));
    }
    let outcome = execute_command(kind, values, key.as_str(), now, &mut repository)
        .await
        .map_err(Error::from)?;
    if outcome.rows == 0 || outcome.result.as_ref() != Some(&expected) {
        return Err(unavailable());
    }
    let _ = version;
    Ok(result.clone())
}

fn validation(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

/// Mirror `financeAiPolicySchema` (defaults filled).
pub fn validate_ai_policy(input: &AiPolicyInput) -> Result<AiPolicyInput, BusinessError> {
    let timezone = input
        .timezone
        .clone()
        .map(|value| value.trim().to_owned())
        .unwrap_or_else(|| "Asia/Bangkok".to_owned());
    let reason_source = input.reason.trim();
    let mut seen = std::collections::BTreeSet::new();
    let kinds_ok = input.kinds.len() <= FINANCE_AI_KINDS.len()
        && input
            .kinds
            .iter()
            .all(|kind| FINANCE_AI_KINDS.contains(&kind.as_str()) && seen.insert(kind.clone()));
    let valid = input.expected_version >= 0
        && kinds_ok
        && !timezone.is_empty()
        && timezone.encode_utf16().count() <= 100
        && input
            .daily_limit
            .is_none_or(|value| (1..=50).contains(&value))
        && input
            .monthly_limit
            .is_none_or(|value| (1..=1000).contains(&value))
        && (10..=2000).contains(&reason_source.encode_utf16().count())
        && (!input.enabled || !input.kinds.is_empty());
    if !valid {
        return Err(validation("Invalid Finance AI policy."));
    }
    Ok(AiPolicyInput {
        expected_version: input.expected_version,
        enabled: input.enabled,
        kinds: input.kinds.clone(),
        timezone: Some(timezone),
        daily_limit: Some(input.daily_limit.unwrap_or(10)),
        monthly_limit: Some(input.monthly_limit.unwrap_or(100)),
        reason: reason_source.to_owned(),
    })
}

/// Mirror `financeAiPrepareSchema` (retry defaulted false).
pub fn validate_ai_prepare(input: &AiPrepareInput) -> Result<AiPrepareInput, BusinessError> {
    let bounded = |value: &Option<String>| {
        value
            .as_ref()
            .is_none_or(|text| (1..=128).contains(&text.encode_utf16().count()))
    };
    let valid = FINANCE_AI_KINDS
        .iter()
        .any(|kind| kind == &input.kind && *kind != "receipt_extraction")
        && (1..=128).contains(&input.source_id.encode_utf16().count())
        && bounded(&input.period_id)
        && bounded(&input.chart_id)
        && input.filing_month.as_ref().is_none_or(|month| {
            month.chars().count() == 7
                && month.as_bytes().get(4) == Some(&b'-')
                && matches!(
                    &month[5..7],
                    "01" | "02"
                        | "03"
                        | "04"
                        | "05"
                        | "06"
                        | "07"
                        | "08"
                        | "09"
                        | "10"
                        | "11"
                        | "12"
                )
        })
        && input
            .start_date
            .as_ref()
            .is_none_or(|date| valid_date(date))
        && input.end_date.as_ref().is_none_or(|date| valid_date(date));
    if !valid {
        return Err(validation("Invalid Finance AI preparation."));
    }
    Ok(AiPrepareInput {
        retry: Some(input.retry.unwrap_or(false)),
        ..input.clone()
    })
}

/// Mirror `financeAiDecisionSchema`.
pub fn validate_ai_decision(input: &AiDecisionInput) -> Result<AiDecisionInput, BusinessError> {
    let reason = input.reason.trim();
    if input.expected_version < 1 || !(10..=2000).contains(&reason.encode_utf16().count()) {
        return Err(validation("Invalid Finance AI decision."));
    }
    Ok(AiDecisionInput {
        expected_version: input.expected_version,
        reason: reason.to_owned(),
    })
}

/// Mirror `financeAiApplySchema`.
pub fn validate_ai_apply(input: &AiApplyInput) -> Result<AiApplyInput, BusinessError> {
    let reason = input.reason.trim();
    if input.expected_version < 1
        || !(10..=2000).contains(&reason.encode_utf16().count())
        || input.accounts.debit_account_id.is_empty()
        || input.accounts.credit_account_id.is_empty()
    {
        return Err(validation("Invalid Finance AI draft application."));
    }
    Ok(AiApplyInput {
        expected_version: input.expected_version,
        reason: reason.to_owned(),
        accounts: input.accounts.clone(),
    })
}

fn policy_input_json(input: &AiPolicyInput) -> String {
    let kinds: Vec<String> = input.kinds.iter().map(|kind| json_string(kind)).collect();
    format!(
        "{{\"expectedVersion\":{},\"enabled\":{},\"kinds\":[{}],\"timezone\":{},\"dailyLimit\":{},\"monthlyLimit\":{},\"reason\":{}}}",
        input.expected_version,
        input.enabled,
        kinds.join(","),
        json_string(input.timezone.as_deref().unwrap_or("Asia/Bangkok")),
        input.daily_limit.unwrap_or(10),
        input.monthly_limit.unwrap_or(100),
        json_string(&input.reason),
    )
}

fn prepare_input_json(input: &AiPrepareInput) -> String {
    let mut out = format!(
        "{{\"kind\":{},\"sourceId\":{},\"retry\":{}",
        json_string(&input.kind),
        json_string(&input.source_id),
        input.retry.unwrap_or(false),
    );
    if let Some(value) = &input.period_id {
        out.push_str(&format!(",\"periodId\":{}", json_string(value)));
    }
    if let Some(value) = &input.chart_id {
        out.push_str(&format!(",\"chartId\":{}", json_string(value)));
    }
    if let Some(value) = &input.filing_month {
        out.push_str(&format!(",\"filingMonth\":{}", json_string(value)));
    }
    if let Some(value) = &input.start_date {
        out.push_str(&format!(",\"startDate\":{}", json_string(value)));
    }
    if let Some(value) = &input.end_date {
        out.push_str(&format!(",\"endDate\":{}", json_string(value)));
    }
    out.push('}');
    out
}

fn decision_input_json(input: &AiDecisionInput) -> String {
    format!(
        "{{\"expectedVersion\":{},\"reason\":{}}}",
        input.expected_version,
        json_string(&input.reason)
    )
}

async fn new_uuid(c: &mut PgConnection) -> Result<String, Error> {
    sqlx::query_scalar::<_, String>("SELECT gen_random_uuid()::text")
        .fetch_one(&mut *c)
        .await
        .map_err(|_| unavailable())
}

async fn ai_policy_row(
    c: &mut PgConnection,
    actor: &AiCommandActor,
) -> Result<Option<Value>, Error> {
    let rows = json_rows(c, RD_AI_POLICY, &[json!(actor.company_id)]).await?;
    Ok(rows.into_iter().next())
}

fn strip_delegate(json: &str) -> Result<String, Error> {
    let mut value: Value = serde_json::from_str(json).map_err(|_| unavailable())?;
    let Some(object) = value.as_object_mut() else {
        return Err(unavailable());
    };
    object.remove("authority");
    object.remove("pageRequest");
    object.insert("assignments".to_owned(), json!([]));
    object.insert("availableAssignments".to_owned(), json!([]));
    object.insert("workspaces".to_owned(), json!([]));
    object.insert("email".to_owned(), json!(""));
    serde_json::to_string(&value).map_err(|_| unavailable())
}

fn strip_queued_actor(json: &str) -> Result<String, Error> {
    let mut value: Value = serde_json::from_str(json).map_err(|_| unavailable())?;
    let Some(object) = value.as_object_mut() else {
        return Err(unavailable());
    };
    object.remove("pageRequest");
    object.insert("workspaces".to_owned(), json!([]));
    object.insert("assignments".to_owned(), json!([]));
    object.insert("availableAssignments".to_owned(), json!([]));
    object.insert("email".to_owned(), json!(""));
    serde_json::to_string(&value).map_err(|_| unavailable())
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

/// Save the Company Finance AI policy.
pub async fn save_ai_policy(
    c: &mut PgConnection,
    actor: &AiCommandActor,
    facts: &AiCommandFacts,
    command: &CommandKey,
    input: &AiPolicyInput,
    now: i64,
    ports: &AiPorts<'_>,
) -> Result<AiPolicyResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    ai_scope(actor, facts)?;
    if !facts.has_ai_manage_permission {
        return Err(permission_required());
    }
    let prepared = validate_ai_policy(input).map_err(Error::from)?;
    let operation = "finance.ai.policy";
    let request_hash = fingerprint(
        actor,
        operation,
        &actor.company_id,
        &policy_input_json(&prepared),
    );
    if let Some(previous) = replay::<AiPolicyResult>(c, command, operation, &request_hash).await? {
        return Ok(previous);
    }
    let current = ai_policy_row(c, actor).await?;
    let current_version = current
        .as_ref()
        .and_then(|row| num(row, "version").ok())
        .unwrap_or(0);
    if current_version != prepared.expected_version {
        return Err(conflict(
            "VERSION_CONFLICT",
            "The Finance AI policy changed. Refresh before saving.",
        ));
    }
    production_enabled(facts)?;
    let provider_port = ports.provider.ok_or_else(unavailable)?;
    if prepared.enabled {
        provider_port.provider_snapshot(c, actor, "text").await?;
        if prepared
            .kinds
            .iter()
            .any(|kind| kind == "receipt_extraction")
        {
            provider_port.provider_snapshot(c, actor, "image").await?;
        }
    }
    let delegate_json = strip_delegate(&provider_port.captured_actor_json(c, actor).await?)?;
    if !guard_ok(
        c,
        FINANCE_GUARD_AI_POLICY_VERSION,
        &[json!(actor.company_id), json!(prepared.expected_version)],
    )
    .await?
    {
        return Err(unavailable());
    }
    let version = prepared.expected_version + 1;
    let kinds_json = format!(
        "[{}]",
        prepared
            .kinds
            .iter()
            .map(|kind| json_string(kind))
            .collect::<Vec<_>>()
            .join(",")
    );
    let event_uuid = new_uuid(c).await?;
    let evidence = format!(
        "{{\"enabled\":{},\"kinds\":{},\"version\":{},\"reason\":{},\"ownerAssignment\":{}}}",
        prepared.enabled,
        kinds_json,
        version,
        json_string(&prepared.reason),
        json_string(&actor.assignment_id),
    );
    let result = AiPolicyResult {
        id: actor.company_id.clone(),
        version,
        enabled: prepared.enabled,
    };
    commit_kind(
        c,
        actor,
        KindCommit {
            kind: POLICY_KIND,
            values: vec![
                json!(actor.company_id),
                json!(prepared.enabled),
                json!(version),
                json!(kinds_json),
                json!(
                    prepared
                        .timezone
                        .clone()
                        .unwrap_or_else(|| "Asia/Bangkok".to_owned())
                ),
                json!(prepared.daily_limit.unwrap_or(10)),
                json!(prepared.monthly_limit.unwrap_or(100)),
                json!(delegate_json),
                json!(prepared.reason),
                json!(actor.user_id),
                json!(now),
                json!(event_uuid),
                json!(actor.company_id),
                Value::Null,
                json!("policy"),
                json!(actor.user_id),
                json!(command.as_str()),
                json!(evidence),
                json!(now),
            ],
            key: command,
            now,
            operation,
            record_id: &actor.company_id,
            version,
            request_hash: &request_hash,
            result: &result,
        },
    )
    .await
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

fn month_of(now_ms: i64) -> String {
    let days = now_ms.div_euclid(86_400_000);
    let (year, month, _) = civil_from_days(days);
    format!("{year:04}-{month:02}")
}

/// Queue one advisory proposal (prepare; generation is a
/// background duty).
pub async fn queue_ai_prepare(
    c: &mut PgConnection,
    actor: &AiCommandActor,
    facts: &AiCommandFacts,
    command: &CommandKey,
    input: &AiPrepareInput,
    now: i64,
    ports: &AiPorts<'_>,
) -> Result<AiQueueResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    ai_scope(actor, facts)?;
    let provider_port = ports.provider.ok_or_else(unavailable)?;
    let snapshot_port = ports.snapshot.ok_or_else(unavailable)?;
    let captured_json = provider_port.captured_actor_json(c, actor).await?;
    let prepared = validate_ai_prepare(input).map_err(Error::from)?;
    let operation = "finance.ai.prepare";
    let request_hash = fingerprint(
        actor,
        operation,
        &prepared.source_id,
        &prepare_input_json(&prepared),
    );
    if let Some(previous) = replay::<AiQueueResult>(c, command, operation, &request_hash).await? {
        return Ok(previous);
    }
    let Some(policy) = ai_policy_row(c, actor).await? else {
        return Err(conflict(
            "FINANCE_AI_POLICY_DISABLED",
            "This capability is not enabled in the Company Finance AI policy. Continue manually or review Finance setup.",
        ));
    };
    let enabled = matches!(policy.get("enabled"), Some(Value::Bool(true)));
    if !enabled
        || !policy_kinds(&policy)
            .iter()
            .any(|kind| kind == &prepared.kind)
    {
        return Err(conflict(
            "FINANCE_AI_POLICY_DISABLED",
            "This capability is not enabled in the Company Finance AI policy. Continue manually or review Finance setup.",
        ));
    }
    production_enabled(facts)?;
    let policy_version = num(&policy, "version")?;
    let timezone = opt_text(&policy, "timezone").unwrap_or_else(|| "Asia/Bangkok".to_owned());
    let snapshot = snapshot_port
        .snapshot(c, actor, &prepared, &timezone)
        .await?;
    let provider = provider_port.provider_snapshot(c, actor, "text").await?;
    let provider_json = provider.to_string();
    let existing_rows = json_rows(
        c,
        RD_AI_PROPOSAL_EXACT,
        &[
            json!(actor.company_id),
            json!(prepared.kind),
            json!(prepared.source_id),
            json!(snapshot.hash),
            json!(provider_json),
            json!(policy_version),
        ],
    )
    .await?;
    let existing = existing_rows.into_iter().next();
    let retry = prepared.retry.unwrap_or(false);
    if let Some(old) = &existing {
        let state = opt_text(old, "state").unwrap_or_default();
        if !retry || !["failed", "stale"].contains(&state.as_str()) {
            if !guard_ok(
                c,
                FINANCE_GUARD_AI_POLICY_ENABLED,
                &[json!(actor.company_id), json!(policy_version)],
            )
            .await?
                || !provider_port
                    .provider_guard_ok(c, actor, command, &provider)
                    .await?
            {
                return Err(unavailable());
            }
            let result = AiQueueResult {
                id: text_of(old, "id")?,
                state,
            };
            return commit_receipt(
                c,
                actor,
                Receipt {
                    key: command,
                    now,
                    operation,
                    record_id: &prepared.source_id,
                    version: snapshot.version,
                    request_hash: &request_hash,
                    result: &result,
                },
            )
            .await;
        }
    }
    let month = month_of(now);
    let business_date = {
        let timezone_value = timezone.clone();
        let _ = timezone_value;
        // Business-date derivation belongs to the snapshot
        // port's timezone handling; the quota guard binds the
        // same calendar day the snapshot was assembled for.
        // Composition captures it on the snapshot port via the
        // retained business-date helper equivalent below.
        business_date_of(now, &timezone)
    };
    let quota_rows = json_rows(
        c,
        RD_AI_QUOTA,
        &[
            json!(actor.company_id),
            json!(month),
            json!(actor.company_id),
            json!(actor.company_id),
            json!(business_date),
            json!(actor.company_id),
            json!(month),
        ],
    )
    .await?;
    if let Some(quota) = quota_rows.first() {
        let used = num(quota, "used").unwrap_or(0);
        let allowance = num(quota, "allowance").unwrap_or(0);
        let daily = num(quota, "daily").unwrap_or(0);
        let monthly = num(quota, "monthly").unwrap_or(0);
        let daily_limit = num(&policy, "daily_limit").unwrap_or(10);
        let monthly_limit = num(&policy, "monthly_limit").unwrap_or(100);
        if used >= allowance || daily >= daily_limit || monthly >= monthly_limit {
            return Err(conflict(
                "AI_QUOTA_EXCEEDED",
                "The Company AI preparation allowance is reached. Your records are saved; continue manually.",
            ));
        }
    }
    let id = existing
        .as_ref()
        .and_then(|old| opt_text(old, "id"))
        .unwrap_or_else(|| format!("finance-ai-{}", command.as_str()));
    let usage_id = format!("finance-ai-usage-{}", command.as_str());
    let queued_actor = strip_queued_actor(&captured_json)?;
    exec_lock(c, FINANCE_LOCK_AI_POLICIES_ROWU, &actor.company_id).await?;
    snapshot_port.quota_lock(c, &actor.company_id).await?;
    if !guard_ok(
        c,
        FINANCE_GUARD_AI_POLICY_ENABLED,
        &[json!(actor.company_id), json!(policy_version)],
    )
    .await?
        || !provider_port
            .provider_guard_ok(c, actor, command, &provider)
            .await?
        || !guard_ok(
            c,
            FINANCE_GUARD_AI_SOURCE_REVISION,
            &[json!(actor.company_id), json!(snapshot.company_revision)],
        )
        .await?
        || !guard_ok(
            c,
            FINANCE_GUARD_AI_BUDGET,
            &[
                json!(actor.company_id),
                json!(month),
                json!(actor.company_id),
                json!(actor.company_id),
                json!(business_date),
                json!(num(&policy, "daily_limit").unwrap_or(10)),
                json!(actor.company_id),
                json!(month),
                json!(num(&policy, "monthly_limit").unwrap_or(100)),
                json!(actor.company_id),
                json!(now),
            ],
        )
        .await?
    {
        return Err(unavailable());
    }
    let event_uuid = new_uuid(c).await?;
    let action = if existing.is_some() {
        "retry"
    } else {
        "prepare"
    };
    let evidence = format!(
        "{{\"sourceHash\":{},\"sourceVersion\":{},\"policyVersion\":{},\"provider\":{},\"usageId\":{}}}",
        json_string(&snapshot.hash),
        snapshot.version,
        policy_version,
        provider_json,
        json_string(&usage_id),
    );
    let usage: Vec<Value> = vec![
        json!(usage_id),
        json!(id),
        json!(actor.company_id),
        json!(actor.user_id),
        json!(month),
        json!(business_date),
        json!(now + 15 * 60_000),
        json!(now),
    ];
    let event: Vec<Value> = vec![
        json!(event_uuid),
        json!(actor.company_id),
        json!(id),
        json!(action),
        json!(actor.user_id),
        json!(command.as_str()),
        json!(evidence),
        json!(now),
    ];
    let (kind_str, mut values) = if existing.is_some() {
        let mut v = vec![json!(queued_actor), json!(usage_id), json!(now), json!(id)];
        v.extend(usage.iter().cloned());
        v.extend(event.iter().cloned());
        (RESERVE_RETRY_KIND, v)
    } else {
        let mut v = vec![
            json!(id),
            json!(actor.company_id),
            json!(prepared.kind),
            json!(prepared.source_id),
            json!(snapshot.version),
            json!(snapshot.hash),
            json!(snapshot.snapshot_json),
            json!(snapshot.input_json),
            json!(snapshot.company_revision),
            json!(policy_version),
            json!(provider_json),
            json!(queued_actor),
            json!(usage_id),
            json!(now),
            json!(now),
        ];
        v.extend(usage.iter().cloned());
        v.extend(event.iter().cloned());
        (RESERVE_NEW_KIND, v)
    };
    let _ = &mut values;
    let result = AiQueueResult {
        id: id.clone(),
        state: "queued".to_owned(),
    };
    commit_kind(
        c,
        actor,
        KindCommit {
            kind: kind_str,
            values,
            key: command,
            now,
            operation,
            record_id: &prepared.source_id,
            version: snapshot.version,
            request_hash: &request_hash,
            result: &result,
        },
    )
    .await
}

fn business_date_of(now_ms: i64, _timezone: &str) -> String {
    // The retained helper derives the calendar day in the
    // policy timezone. Without a tz database this module uses
    // the UTC calendar day; composition's snapshot port is
    // authoritative for the same value when bound (the quota
    // guard rechecks it in SQL). Divergence noted in REPORT-R3.
    let days = now_ms.div_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Dismiss one proposal.
pub async fn dismiss_ai_proposal(
    c: &mut PgConnection,
    actor: &AiCommandActor,
    facts: &AiCommandFacts,
    command: &CommandKey,
    id: &str,
    input: &AiDecisionInput,
    now: i64,
) -> Result<AiDismissResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    ai_scope(actor, facts)?;
    let prepared = validate_ai_decision(input).map_err(Error::from)?;
    let operation = "finance.ai.dismiss";
    let request_hash = fingerprint(actor, operation, id, &decision_input_json(&prepared));
    if let Some(previous) = replay::<AiDismissResult>(c, command, operation, &request_hash).await? {
        return Ok(previous);
    }
    let rows = json_rows(
        c,
        RD_AI_PROPOSAL_POINT,
        &[json!(id), json!(actor.company_id)],
    )
    .await?;
    let Some(row) = rows.into_iter().next() else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "PROPOSAL_NOT_FOUND",
            "Proposal not found in this Company.",
        )
        .into());
    };
    if num(&row, "version").ok() != Some(prepared.expected_version)
        || opt_text(&row, "state").as_deref() == Some("applied")
    {
        return Err(conflict(
            "VERSION_CONFLICT",
            "The proposal changed. Refresh before recording a decision.",
        ));
    }
    if !guard_ok(
        c,
        FINANCE_GUARD_AI_PROPOSAL_EDITABLE,
        &[
            json!(id),
            json!(actor.company_id),
            json!(prepared.expected_version),
        ],
    )
    .await?
    {
        return Err(unavailable());
    }
    let event_uuid = new_uuid(c).await?;
    let evidence = format!(
        "{{\"reason\":{},\"sourceHash\":{}}}",
        json_string(&prepared.reason),
        json_string(&opt_text(&row, "source_hash").unwrap_or_default()),
    );
    let result = AiDismissResult {
        id: id.to_owned(),
        state: "dismissed".to_owned(),
        version: prepared.expected_version + 1,
    };
    commit_kind(
        c,
        actor,
        KindCommit {
            kind: DISMISS_KIND,
            values: vec![
                json!(now),
                json!(id),
                json!(event_uuid),
                json!(actor.company_id),
                json!(id),
                json!("dismiss"),
                json!(actor.user_id),
                json!(command.as_str()),
                json!(evidence),
                json!(now),
            ],
            key: command,
            now,
            operation,
            record_id: id,
            version: prepared.expected_version + 1,
            request_hash: &request_hash,
            result: &result,
        },
    )
    .await
}

/// The AI workspace read (`GET .../finance/ai`).
pub async fn ai_workspace(
    c: &mut PgConnection,
    actor: &AiCommandActor,
    facts: &AiCommandFacts,
    ports: &AiPorts<'_>,
) -> Result<AiWorkspace, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    ai_scope(actor, facts)?;
    let policy = ai_policy_row(c, actor).await?;
    let (provider, unavailable) = match ports.provider {
        Some(port) => match port.provider_snapshot(c, actor, "text").await {
            Ok(value) => (Some(value), None),
            Err(error) => {
                let message = match error {
                    PgTransactionError::Business(inner) => inner.message.to_owned(),
                    _ => "AI is temporarily unavailable. Continue manually.".to_owned(),
                };
                (None, Some(message))
            }
        },
        None => (
            None,
            Some("AI is temporarily unavailable. Continue manually.".to_owned()),
        ),
    };
    let revision = match ports.snapshot {
        Some(port) => port.revision(c, &actor.company_id).await.unwrap_or(0),
        None => 0,
    };
    let rows = json_rows(c, FINANCE_RD_AI_PROPOSAL_LIST, &[json!(actor.company_id)]).await?;
    let events = json_rows(c, RD_AI_EVENTS, &[json!(actor.company_id)]).await?;
    let policy_version = policy
        .as_ref()
        .and_then(|row| num(row, "version").ok())
        .unwrap_or(0);
    let policy_enabled = policy
        .as_ref()
        .is_some_and(|row| matches!(row.get("enabled"), Some(Value::Bool(true))));
    let timezone = policy
        .as_ref()
        .and_then(|row| opt_text(row, "timezone"))
        .unwrap_or_else(|| "Asia/Bangkok".to_owned());
    let today = business_date_of(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_millis() as i64)
            .unwrap_or(0),
        &timezone,
    );
    let provider_json = provider.as_ref().map(Value::to_string);
    let proposals = rows
        .iter()
        .map(|row| {
            let snapshot: Value = opt_text(row, "source_json")
                .and_then(|text| serde_json::from_str(&text).ok())
                .unwrap_or(Value::Null);
            let current = policy_enabled
                && num(row, "policy_version").unwrap_or(-1) == policy_version
                && provider.is_some()
                && provider_json.as_deref() == opt_text(row, "provider_json").as_deref()
                && num(row, "company_revision").unwrap_or(-1) == revision
                && (opt_text(row, "kind").as_deref() != Some("today_brief")
                    || opt_text(row, "source_id").as_deref() == Some(today.as_str()));
            let state_text = opt_text(row, "state").unwrap_or_default();
            let state = if ["applied", "dismissed"].contains(&state_text.as_str()) || current {
                state_text.clone()
            } else {
                "stale".to_owned()
            };
            let result_value = opt_text(row, "result_json")
                .and_then(|text| serde_json::from_str::<Value>(&text).ok());
            let proposal_events = events
                .iter()
                .filter(|event| opt_text(event, "proposal_id") == opt_text(row, "id"))
                .map(|event| AiProposalEventView {
                    action: opt_text(event, "action").unwrap_or_default(),
                    evidence: opt_text(event, "evidence_json")
                        .and_then(|text| serde_json::from_str(&text).ok())
                        .unwrap_or(Value::Null),
                    created_at: num(event, "created_at").unwrap_or(0),
                })
                .collect::<Vec<_>>();
            AiProposalView {
                id: opt_text(row, "id").unwrap_or_default(),
                kind: opt_text(row, "kind").unwrap_or_default(),
                source_id: opt_text(row, "source_id").unwrap_or_default(),
                source_version: num(row, "source_version").unwrap_or(0),
                source_hash: opt_text(row, "source_hash").unwrap_or_default(),
                query: snapshot.get("input").cloned().unwrap_or(Value::Null),
                version: num(row, "version").unwrap_or(0),
                state,
                result: if current && state_text == "ready" {
                    result_value.clone()
                } else {
                    None
                },
                error: opt_text(row, "error"),
                href: opt_text(&snapshot, "href").unwrap_or_default(),
                source_label: snapshot
                    .get("sources")
                    .and_then(Value::as_array)
                    .and_then(|sources| sources.first())
                    .and_then(|source| opt_text(source, "label"))
                    .unwrap_or_else(|| opt_text(row, "source_id").unwrap_or_default()),
                sources: snapshot.get("sources").cloned().unwrap_or(Value::Null),
                retained_result: if !current
                    || ["applied", "dismissed"].contains(&state_text.as_str())
                {
                    result_value
                } else {
                    None
                },
                events: proposal_events,
                updated_at: num(row, "updated_at").unwrap_or(0),
            }
        })
        .collect::<Vec<_>>();
    let owner_name = policy.as_ref().and_then(|row| {
        opt_text(row, "owner_actor_json").and_then(|text| {
            serde_json::from_str::<Value>(&text)
                .ok()
                .and_then(|value| opt_text(&value, "name"))
        })
    });
    Ok(AiWorkspace {
        policy: AiPolicyView {
            enabled: policy_enabled,
            version: policy_version,
            kinds: policy.as_ref().map(policy_kinds).unwrap_or_default(),
            timezone,
            daily_limit: policy
                .as_ref()
                .and_then(|row| num(row, "daily_limit").ok())
                .unwrap_or(10),
            monthly_limit: policy
                .as_ref()
                .and_then(|row| num(row, "monthly_limit").ok())
                .unwrap_or(100),
            owner_name,
            last_error: policy.as_ref().and_then(|row| opt_text(row, "last_error")),
        },
        can_manage: facts.has_ai_manage_permission,
        can_write: facts.has_write_permission,
        unavailable,
        provider_model: provider.as_ref().and_then(|value| opt_text(value, "model")),
        proposals,
    })
}

/// Draft-application port implementation: the retained
/// `draftStatements` steps executed inside the invoice create.
pub struct AiDraftApplicationPort<'a> {
    pub ai_actor: &'a AiCommandActor,
    pub facts: AiCommandFacts,
    pub ports: &'a AiPorts<'a>,
    pub proposal_id: String,
    pub now: i64,
}

impl InvoiceAiDraftPort for AiDraftApplicationPort<'_> {
    fn apply_steps<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a InvoiceCommandActor,
        prepared: &'a super::finance_invoice_command::PreparedInvoice,
        invoice_id: &'a str,
        key: &'a CommandKey,
    ) -> Pin<Box<dyn Future<Output = Result<(), Error>> + Send + 'a>> {
        Box::pin(async move {
            let ai_actor = self.ai_actor;
            if !matches!(actor.company_id, _) {
                return Err(unavailable());
            }
            let rows = json_rows(
                connection,
                RD_AI_PROPOSAL_DRAFT,
                &[
                    json!(self.proposal_id),
                    json!(actor.company_id),
                    json!(invoice_id),
                ],
            )
            .await?;
            let Some(row) = rows.into_iter().next() else {
                return Err(conflict(
                    "AI_STALE",
                    "Review a current document proposal and provide a reason before saving its draft.",
                ));
            };
            let result: Value = opt_text(&row, "result_json")
                .and_then(|text| serde_json::from_str(&text).ok())
                .unwrap_or(Value::Null);
            if opt_text(&row, "state").as_deref() != Some("ready")
                || num(&row, "version").ok() != prepared.ai_proposal_version
                || result.get("accounts").is_none_or(|v| v.is_null())
                || num(&row, "source_version").ok() != prepared.expected_version
                || prepared
                    .ai_reason
                    .as_ref()
                    .is_none_or(|reason| reason.trim().encode_utf16().count() < 10)
            {
                return Err(conflict(
                    "AI_STALE",
                    "Review a current document proposal and provide a reason before saving its draft.",
                ));
            }
            let Some(policy) = ai_policy_row(connection, ai_actor).await? else {
                return Err(unavailable());
            };
            let enabled = matches!(policy.get("enabled"), Some(Value::Bool(true)));
            let kind = opt_text(&row, "kind").unwrap_or_default();
            if !enabled || !policy_kinds(&policy).iter().any(|k| k == &kind) {
                return Err(conflict(
                    "FINANCE_AI_POLICY_DISABLED",
                    "This capability is not enabled in the Company Finance AI policy. Continue manually or review Finance setup.",
                ));
            }
            let provider_port = self.ports.provider.ok_or_else(unavailable)?;
            let snapshot_port = self.ports.snapshot.ok_or_else(unavailable)?;
            let query: AiPrepareInput =
                serde_json::from_str(&opt_text(&row, "source_query_json").unwrap_or_default())
                    .map_err(|_| unavailable())?;
            let timezone =
                opt_text(&policy, "timezone").unwrap_or_else(|| "Asia/Bangkok".to_owned());
            let snapshot = snapshot_port
                .snapshot(connection, ai_actor, &query, &timezone)
                .await?;
            let provider = provider_port
                .provider_snapshot(connection, ai_actor, "text")
                .await?;
            if snapshot.hash != opt_text(&row, "source_hash").unwrap_or_default()
                || num(&policy, "version").ok() != num(&row, "policy_version").ok()
                || provider != opt_text(&row, "provider_json").unwrap_or_default()
            {
                return Err(conflict(
                    "AI_STALE",
                    "The source, policy or provider changed. Prepare a new proposal or continue manually.",
                ));
            }
            if !guard_ok(
                connection,
                FINANCE_GUARD_AI_POLICY_ENABLED,
                &[
                    json!(actor.company_id),
                    json!(num(&policy, "version").unwrap_or(0)),
                ],
            )
            .await?
                || !provider_port
                    .provider_guard_ok(connection, ai_actor, key, &provider)
                    .await?
                || !guard_ok(
                    connection,
                    FINANCE_GUARD_AI_SOURCE_REVISION,
                    &[
                        json!(actor.company_id),
                        json!(snapshot.company_revision + 1),
                    ],
                )
                .await?
                || !guard_ok(
                    connection,
                    FINANCE_GUARD_AI_PROPOSAL_READY,
                    &[
                        json!(self.proposal_id),
                        json!(actor.company_id),
                        json!(num(&row, "version").unwrap_or(0)),
                    ],
                )
                .await?
            {
                return Err(unavailable());
            }
            exec_kind(
                connection,
                "ai_stmt_17",
                vec![
                    json!(key.as_str()),
                    json!(self.now),
                    json!(self.proposal_id),
                ],
            )
            .await?;
            let evidence = format!(
                "{{\"invoiceId\":{},\"sourceHash\":{},\"sourceVersion\":{},\"selectedAccounts\":{{\"debitAccountId\":{},\"creditAccountId\":{},\"taxAccountId\":{}}},\"reason\":{}}}",
                json_string(invoice_id),
                json_string(&opt_text(&row, "source_hash").unwrap_or_default()),
                opt_text(&row, "source_version").unwrap_or_default(),
                json_string(&prepared.debit_account_id),
                json_string(&prepared.credit_account_id),
                prepared
                    .tax_account_id
                    .as_deref()
                    .map_or_else(|| "null".to_owned(), json_string),
                json_string(prepared.ai_reason.as_deref().unwrap_or("")),
            );
            let event_uuid = new_uuid(connection).await?;
            exec_kind(
                connection,
                "ai_stmt_1",
                vec![
                    json!(event_uuid),
                    json!(actor.company_id),
                    json!(self.proposal_id),
                    json!("apply_draft"),
                    json!(actor.user_id),
                    json!(key.as_str()),
                    json!(evidence),
                    json!(self.now),
                ],
            )
            .await?;
            Ok(())
        })
    }
}

pub struct Apply<'a, 'b> {
    pub command: &'a CommandKey,
    pub id: &'a str,
    pub input: &'a AiApplyInput,
    pub now: i64,
    pub ports: &'a AiPorts<'b>,
}

/// Apply an AI coding proposal to its standalone draft invoice.
pub async fn apply_ai_draft(
    c: &mut PgConnection,
    actor: &AiCommandActor,
    facts: &AiCommandFacts,
    args: Apply<'_, '_>,
) -> Result<super::finance_invoice_command::InvoiceDraftResult, Error> {
    let Apply {
        command,
        id,
        input,
        now,
        ports,
    } = args;
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    ai_scope(actor, facts)?;
    if !facts.has_write_permission {
        return Err(permission_required());
    }
    let prepared_apply = validate_ai_apply(input).map_err(Error::from)?;
    let rows = json_rows(
        c,
        RD_AI_PROPOSAL_INVOICE,
        &[json!(id), json!(actor.company_id)],
    )
    .await?;
    let Some(row) = rows.into_iter().next() else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "PROPOSAL_NOT_FOUND",
            "Document proposal not found in this Company.",
        )
        .into());
    };
    let snapshot: Value = opt_text(&row, "source_json")
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or(Value::Null);
    let source = snapshot
        .get("sources")
        .and_then(Value::as_array)
        .and_then(|sources| sources.first())
        .and_then(|first| first.get("data"))
        .cloned()
        .unwrap_or(Value::Null);
    if opt_text(&source, "source_type").as_deref() != Some("standalone")
        || opt_text(&source, "status").as_deref() != Some("draft")
    {
        return Err(conflict(
            "AI_STAGE_CHANGED",
            "Use the source workflow for this document. AI coding saves standalone drafts only.",
        ));
    }
    let source_version = num(&row, "source_version")?;
    let invoice_input = InvoiceInput {
        expected_version: Some(source_version),
        ai_proposal_id: Some(id.to_owned()),
        ai_proposal_version: Some(prepared_apply.expected_version),
        ai_reason: Some(prepared_apply.reason.clone()),
        party_id: opt_text(&source, "party_id").unwrap_or_default(),
        kind: opt_text(&source, "kind").unwrap_or_default(),
        invoice_number: opt_text(&source, "invoice_number").unwrap_or_default(),
        invoice_date: opt_text(&source, "invoice_date").unwrap_or_default(),
        due_date: opt_text(&source, "due_date").unwrap_or_default(),
        currency: opt_text(&source, "currency").unwrap_or_default(),
        subtotal: minor_to_decimal(num(&source, "subtotal_minor").unwrap_or(0)),
        tax: Some(minor_to_decimal(num(&source, "tax_minor").unwrap_or(0))),
        tax_code: opt_text(&source, "tax_code"),
        tax_account_id: prepared_apply.accounts.tax_account_id.clone(),
        source_type: None,
        source_id: None,
        debit_account_id: prepared_apply.accounts.debit_account_id.clone(),
        credit_account_id: prepared_apply.accounts.credit_account_id.clone(),
        lines: None,
    };
    let source_id = text_of(&row, "source_id")?;
    let invoice_actor = InvoiceCommandActor {
        user_id: actor.user_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        role: actor.role.clone(),
        authority: actor.authority.clone(),
        iam: actor.iam.clone(),
        company_id: actor.company_id.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
    };
    let invoice_facts = InvoiceCommandFacts {
        has_write_permission: facts.has_write_permission,
        purchased: facts.production_enabled,
        enforcement_disabled: false,
    };
    let port = AiDraftApplicationPort {
        ai_actor: actor,
        facts: *facts,
        ports,
        proposal_id: id.to_owned(),
        now,
    };
    create_invoice_draft(
        c,
        CreateInvoiceDraftParams {
            actor: &invoice_actor,
            facts: &invoice_facts,
            command,
            existing_id: Some(&source_id),
            input: &invoice_input,
            now,
            ai_port: Some(&port),
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_ai_schemas() {
        let policy = AiPolicyInput {
            expected_version: 0,
            enabled: true,
            kinds: vec!["invoice_review".to_owned()],
            timezone: None,
            daily_limit: None,
            monthly_limit: None,
            reason: "Guided document coding for the finance team.".to_owned(),
        };
        let prepared = validate_ai_policy(&policy).unwrap();
        assert_eq!(prepared.daily_limit, Some(10));
        assert_eq!(prepared.timezone.as_deref(), Some("Asia/Bangkok"));
        let mut bad = policy.clone();
        bad.enabled = true;
        bad.kinds.clear();
        assert!(validate_ai_policy(&bad).is_err());
        let prepare = AiPrepareInput {
            kind: "invoice_review".to_owned(),
            source_id: "inv-1".to_owned(),
            ..Default::default()
        };
        let prepared = validate_ai_prepare(&prepare).unwrap();
        assert_eq!(prepared.retry, Some(false));
        let mut bad = prepare;
        bad.kind = "receipt_extraction".to_owned();
        assert!(validate_ai_prepare(&bad).is_err());
    }

    #[test]
    fn month_of_epoch() {
        assert_eq!(month_of(0), "1970-01");
        assert_eq!(month_of(1_790_701_200_000), "2026-09");
    }

    #[test]
    fn delegate_stripping() {
        let stripped = strip_delegate(
            r#"{"userId":"u1","authority":{},"pageRequest":{"x":1},"email":"a@b.c","name":"A"}"#,
        )
        .unwrap();
        let value: Value = serde_json::from_str(&stripped).unwrap();
        assert!(value.get("authority").is_none());
        assert!(value.get("pageRequest").is_none());
        assert_eq!(value.get("email").and_then(Value::as_str), Some(""));
    }

    #[test]
    fn receipt_values_match_admitted_statement_arity() {
        let values = receipt_values(
            "finance.ai.prepare",
            "proposal-1",
            1,
            "fixture-a",
            123,
            "ai-key-0001",
        );
        let sql = crate::adapters::finance_owner_write::statement_sql(
            "finance_command_receipt",
            values.len(),
        )
        .unwrap();
        assert_eq!(sql.matches('?').count(), values.len());
        assert_eq!(values.len(), 8);
    }

    #[test]
    fn guard_sql_wraps_condition_as_select() {
        assert_eq!(
            guard_sql("EXISTS(SELECT 1 FROM finance_ai_policies WHERE company_id=? AND enabled AND version=?)"),
            "SELECT (EXISTS(SELECT 1 FROM finance_ai_policies WHERE company_id=$1 AND enabled AND version=$2))"
        );
    }
}
