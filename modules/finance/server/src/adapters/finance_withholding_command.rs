//! Native Finance Thai withholding assessments and monthly
//! remittance packages.
//!
//! Owner successors of the retained TS chain
//! `application/withholding.ts` +
//! `application/withholding-month.ts` over
//! `adapters/finance-withholding.ts` and
//! `adapters/finance-withholding-remittance.ts` for
//! `POST .../finance/payments/{id}/withholding-assessments` (201),
//! `POST .../finance/withholding-assessments/{id}/decide` (200),
//! `POST .../finance/withholding-months` (201),
//! `POST .../finance/withholding-months/{id}/decide` (200),
//! `POST .../finance/withholding-months/{id}/remit` (200) and
//! `POST .../finance/withholding-remittances/{id}/reverse` (200).
//! Reads execute the registered `finance_rd_withholding_*` plans
//! verbatim on the caller's serializable unit; capture replays
//! the retained source classification (prior installments,
//! proportional income carrying amounts) exactly. Commits
//! execute the admitted `collab_wh_*` kinds, the collaboration
//! remittance statements, the journal preparation machine, the
//! money snapshots and one workflow receipt on the unit.
//! Retained guard conditions are executed from the registered
//! guard conditions on the locked unit.
//!
//! The Commerce unrejected-return credit guard is a port
//! ([`WithholdingCreditGuardPort`]); composition wires the
//! Commerce guard registry, and the command fails closed
//! (unavailable) while it is absent. Composition owns the
//! session, the tax permissions, the `finance.tax` purchase
//! decisions and the serializable unit; this module rechecks
//! the decided facts and never mints authority.
use super::finance_owner_write::statement_sql;
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use super::finance_thai_document_command::{
    ThaiTaxIdentity, current_invoice_lines, identity_guards_ok, reviewed_identity,
    thai_tax_pack_json, thai_withholding_amount, thai_withholding_categories,
};
use super::money_snapshot::{MoneySnapshotInput, prepare_money_snapshot};
use super::native_finance_lock_sql::{
    FINANCE_LOCK_ADVISORY_XACT_HASHED, FINANCE_LOCK_WITHHOLDING_ASSESSMENTS_ROWU,
    FINANCE_LOCK_WITHHOLDING_PACKAGES_ROWU, FINANCE_LOCK_WITHHOLDING_REMITTANCES_ROWU,
    lock_statement,
};
use super::native_finance_read_sql::{
    FINANCE_GUARD_SUPPLIER_RESERVATION, FINANCE_GUARD_WITHHOLDING_ASSESSMENT_ABSENT,
    FINANCE_GUARD_WITHHOLDING_ASSESSMENT_DRAFT, FINANCE_GUARD_WITHHOLDING_ASSESSMENT_SOURCE,
    FINANCE_GUARD_WITHHOLDING_BANK_ACCOUNT, FINANCE_GUARD_WITHHOLDING_BANK_ACCOUNT_ACTIVE,
    FINANCE_GUARD_WITHHOLDING_BANK_MATCH, FINANCE_GUARD_WITHHOLDING_INVOICE_POSTED,
    FINANCE_GUARD_WITHHOLDING_LIABILITY_ACCOUNT_ACTIVE,
    FINANCE_GUARD_WITHHOLDING_PACKAGE_APPROVED_VERSION,
    FINANCE_GUARD_WITHHOLDING_PACKAGE_DRAFT_VERSION, FINANCE_GUARD_WITHHOLDING_PACKAGE_PENDING,
    FINANCE_GUARD_WITHHOLDING_PAYMENT_DRAFT, FINANCE_GUARD_WITHHOLDING_PAYMENT_DRAFT_CREATOR,
    FINANCE_GUARD_WITHHOLDING_REMITTANCE_CONFIRMED_VERSION, FINANCE_GUARD_WITHHOLDING_REMITTED_BIT,
    FINANCE_GUARD_WITHHOLDING_SOURCE_COUNT, FINANCE_GUARD_WITHHOLDING_SOURCE_DOCUMENT,
    RD_FIN4_PAYMENT_ROW, RD_MONEY_REVERSAL_SOURCE, RD_WITHHOLDING_ASSESSMENT_ROW,
    RD_WITHHOLDING_BANK_ACCOUNT, RD_WITHHOLDING_INVOICE, RD_WITHHOLDING_LIABILITY_ACCOUNT,
    RD_WITHHOLDING_MONTHLY_ROWS, RD_WITHHOLDING_PREVIOUS_INCOME, RD_WITHHOLDING_REMIT_BANK_TXN,
    RD_WITHHOLDING_REMIT_DOCUMENT, RD_WITHHOLDING_REMIT_JOURNAL_VALUE,
    RD_WITHHOLDING_REMIT_PACKAGE, RD_WITHHOLDING_REMIT_PACKAGE_EDITION, RD_WITHHOLDING_REMIT_ROW,
    guard_statement, read_statement,
};
use super::postgres_journal::PgJournalStore;
use super::postgres_journal_facts::{PgJournalPreparation, embedded_currency_rules};
use crate::application::finance_owner_write::{OwnerWriteRepository, execute_command};
use crate::application::journal::{
    FinanceActor, JournalAuthority, JournalDraft, JournalStatus, prepare_journal,
};
use crate::domain::company_money::FinanceCollation;
use crate::domain::journal::{JournalError, JournalLineInput};
use erpx_collaboration_server::public::notification_statement::{
    NotificationStatement, NotificationStatementInput, wh_bank_match_statement,
    wh_bank_match2_statement, wh_package_reverse_statement, wh_package_settle_statement,
    wh_remittance_insert_statement, wh_remittance_item_insert_statement,
    wh_remittance_reverse_statement,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId,
    TimestampMillis, UserId,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};
use std::future::Future;
use std::pin::Pin;

type Error = PgTransactionError<BusinessError>;

const ASSESSMENT_INSERT_KIND: &str = "collab_wh_assessment_insert";
const ASSESSMENT_APPROVE_KIND: &str = "collab_wh_assessment_approve";
const ASSESSMENT_DECISION_KIND: &str = "collab_wh_assessment_decision";
const PACKAGE_INSERT_KIND: &str = "collab_wh_package_insert";
const PACKAGE_DECISION_KIND: &str = "collab_wh_package_decision";

/// One allocation leg of `withholdingAssessmentSchema`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct WithholdingAllocationInput {
    pub invoice_id: String,
    pub amount: String,
}

/// One classification leg of `withholdingAssessmentSchema`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct WithholdingLineInput {
    pub invoice_id: String,
    pub source_line_id: String,
    pub category: String,
    pub contract_ref: String,
    pub contract_total: String,
}

/// Exact browser request shape of `withholdingAssessmentSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WithholdingPrepareInput {
    pub expected_version: i64,
    pub payer_identity_id: String,
    pub payee_identity_id: String,
    pub liability_account_id: String,
    pub filing_mode: Option<String>,
    pub rule_pack_version: String,
    pub classification_evidence: String,
    pub allocations: Vec<WithholdingAllocationInput>,
    pub lines: Vec<WithholdingLineInput>,
}

/// Exact browser request shape of `withholdingDecisionSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WithholdingDecisionInput {
    pub expected_version: i64,
    pub action: String,
    pub reason: String,
}

/// Exact browser request shape of `withholdingPackageSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WithholdingPackageInput {
    pub month: String,
    pub form_kind: String,
    pub reason: String,
}

/// Exact browser request shape of
/// `withholdingPackageDecisionSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WithholdingPackageDecisionInput {
    pub expected_version: i64,
    pub action: String,
    pub reason: String,
}

/// Exact browser request shape of `withholdingRemittanceSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WithholdingRemitInput {
    pub expected_version: i64,
    pub bank_account_id: String,
    pub bank_transaction_id: String,
    pub bank_version: i64,
    pub bank_reference: String,
    pub filing_channel: String,
    pub filing_evidence: String,
}

/// Exact browser request shape of
/// `withholdingRemittanceReversalSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WithholdingReverseInput {
    pub expected_version: i64,
    pub bank_transaction_id: String,
    pub bank_version: i64,
    pub bank_reference: String,
    pub recovery_evidence: String,
}

/// Assessment prepare result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct WithholdingPrepareResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    #[serde(rename = "incomeMinor")]
    pub income_minor: i64,
    #[serde(rename = "taxMinor")]
    pub tax_minor: i64,
    #[serde(rename = "netBankMinor")]
    pub net_bank_minor: i64,
}

/// Assessment decide result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct WithholdingDecisionResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

/// Package prepare result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct WithholdingPackageResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    #[serde(rename = "taxMinor")]
    pub tax_minor: i64,
    #[serde(rename = "monthlyTaxMinor")]
    pub monthly_tax_minor: i64,
    pub edition: i64,
}

/// Package decide result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct WithholdingPackageDecisionResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

/// Remit result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct WithholdingRemitResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    #[serde(rename = "remittanceId")]
    pub remittance_id: String,
    #[serde(rename = "journalId")]
    pub journal_id: String,
    #[serde(rename = "amountMinor")]
    pub amount_minor: i64,
}

/// Reverse result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct WithholdingReverseResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    #[serde(rename = "journalId")]
    pub journal_id: String,
    #[serde(rename = "packageId")]
    pub package_id: String,
}

/// The decided Finance actor (organization ids only).
#[derive(Clone, Debug)]
pub struct WithholdingCommandActor {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub authority: Option<Value>,
    pub iam: Option<Value>,
    pub company_id: String,
    pub holding_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// Facts composition already proved: the tax grants and the
/// `finance.tax` purchase decisions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WithholdingCommandFacts {
    pub has_read_permission: bool,
    pub has_write_permission: bool,
    pub has_approve_permission: bool,
    pub has_pay_permission: bool,
    pub purchased: bool,
    pub enforcement_disabled: bool,
}

/// Commerce credit guard port: asserts no unrejected Commerce
/// return stands against one allocation invoice.
pub trait WithholdingCreditGuardPort: Send + Sync {
    fn credit_guard_ok<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a WithholdingCommandActor,
        command: &'a CommandKey,
        invoice_id: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<bool, Error>> + Send + 'a>>;
}

/// Cross-owner ports composition wires for this family.
pub struct WithholdingPorts<'a> {
    pub commerce_lines: Option<&'a dyn super::finance_thai_document_command::ThaiCommerceLinesPort>,
    pub credit_guard: Option<&'a dyn WithholdingCreditGuardPort>,
}

impl WithholdingPorts<'_> {
    /// No cross-owner ports wired (fail-closed where required).
    pub fn none() -> Self {
        Self {
            commerce_lines: None,
            credit_guard: None,
        }
    }
}

struct FixedClock(TimestampMillis);

impl Clock for FixedClock {
    fn now(&self) -> TimestampMillis {
        self.0
    }
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_WITHHOLDING_COMMAND_UNAVAILABLE",
        "The withholding command is unavailable.",
    )
    .into()
}

fn invalid(code: &'static str, message: &'static str) -> Error {
    BusinessError::invalid(code, message).into()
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

fn package_required() -> Error {
    BusinessError::new(
        FailureKind::Forbidden,
        "PACKAGE_REQUIRED",
        "An accounting product or included foundation is required.",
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

/// Snapshot lock for the withholding tables.
pub async fn lock_finance_withholding_command_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_withholding_assessments,finance_withholding_packages,finance_withholding_remittances,finance_invoices,finance_payments,finance_accounts IN SHARE MODE",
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

fn text_of(row: &Value, column: &str) -> Result<String, Error> {
    opt_text(row, column).ok_or_else(unavailable)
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

fn fx_rate_unity(row: &Value) -> bool {
    match row.get("fx_rate_micros") {
        None => true,
        Some(Value::Number(number)) => !number.is_f64() && number.as_i64() == Some(1_000_000),
        Some(Value::String(text)) => text == "1000000",
        Some(_) => false,
    }
}

fn value_json(row: &Value, column: &str) -> String {
    row.get(column)
        .map_or_else(|| "null".to_owned(), |value| value.to_string())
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

struct ReceiptCommit<'a, T> {
    actor: &'a WithholdingCommandActor,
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
    req: ReceiptCommit<'_, T>,
) -> Result<T, Error>
where
    T: Clone + Serialize,
{
    let ReceiptCommit {
        actor, key, now, operation, record_id, version, request_hash, result,
    } = req;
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
    actor: &WithholdingCommandActor,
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

fn authority_value(actor: &WithholdingCommandActor) -> Value {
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

fn actor_coherent(actor: &WithholdingCommandActor) -> bool {
    !actor.user_id.is_empty()
        && !actor.assignment_id.is_empty()
        && !actor.company_id.is_empty()
        && actor.company_id.encode_utf16().count() <= 200
}

fn forbidden(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Forbidden, code, message).into()
}

fn same_person(actor: &WithholdingCommandActor, user_id: Option<&str>) -> bool {
    let Some(user_id) = user_id else {
        return false;
    };
    if actor.user_id == user_id {
        return true;
    }
    actor
        .iam
        .as_ref()
        .and_then(|iam| iam.get("personUserIds"))
        .and_then(Value::as_array)
        .is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(user_id)))
}

/// TS `requireCompanyTaxAuthority`: the tax grant plus Company
/// scope, behind the `finance.tax` purchase decision.
fn authorize_tax(
    actor: &WithholdingCommandActor,
    facts: &WithholdingCommandFacts,
    permission: &str,
) -> Result<(), Error> {
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(package_required());
    }
    let permitted = match permission {
        "finance.read" => facts.has_read_permission,
        "finance.write" => facts.has_write_permission,
        "finance.pay" => facts.has_pay_permission,
        _ => facts.has_approve_permission,
    };
    if !permitted {
        return Err(permission_required());
    }
    if actor.branch_id.is_some() || actor.department_id.is_some() {
        return Err(forbidden(
            "COMPANY_TAX_AUTHORITY_REQUIRED",
            "Use a Company Finance assignment for statutory identities and documents.",
        ));
    }
    Ok(())
}

fn safe_amount(row: &Value, column: &str) -> Result<i64, Error> {
    match row.get(column) {
        Some(Value::Number(number)) => {
            number.as_i64().filter(|value| *value >= 0).ok_or_else(|| {
                invalid(
                    "WITHHOLDING_AMOUNT_INVALID",
                    "The source amount must use exact nonnegative Thai-baht minor units.",
                )
            })
        }
        Some(Value::String(value)) => {
            value
                .parse::<i64>()
                .ok()
                .filter(|v| *v >= 0)
                .ok_or_else(|| {
                    invalid(
                        "WITHHOLDING_AMOUNT_INVALID",
                        "The source amount must use exact nonnegative Thai-baht minor units.",
                    )
                })
        }
        _ => Err(invalid(
            "WITHHOLDING_AMOUNT_INVALID",
            "The source amount must use exact nonnegative Thai-baht minor units.",
        )),
    }
}

fn stmt_input(values: Vec<Value>) -> Result<NotificationStatementInput, Error> {
    Ok(NotificationStatementInput {
        values_json: Some(serde_json::to_string(&values).map_err(|_| unavailable())?),
        ..Default::default()
    })
}

async fn exec_built(c: &mut PgConnection, built: NotificationStatement) -> Result<u64, Error> {
    if built.sql.matches('?').count() != built.values.len() {
        return Err(unavailable());
    }
    let sql = postgres_sql(&built.sql);
    let result = bind_all(
        sqlx::query(sqlx::AssertSqlSafe(sql.as_str())),
        &built.values,
    )
    .execute(&mut *c)
    .await
    .map_err(|_| unavailable())?;
    Ok(result.rows_affected())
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

fn month_lock_key(company_id: &str, month: &str, form_kind: &str) -> String {
    format!("finance-withholding-month:{company_id}:{month}:{form_kind}")
}

/// Single-kind commit through the admitted owner-write kinds
/// with the workflow receipt envelope.
#[allow(clippy::too_many_arguments)]
async fn commit_kind<T>(
    c: &mut PgConnection,
    actor: &WithholdingCommandActor,
    kind: &str,
    values: Vec<Value>,
    key: &CommandKey,
    now: i64,
    operation: &str,
    record_id: &str,
    version: i64,
    request_hash: &str,
    result: &T,
) -> Result<T, Error>
where
    T: Clone + Serialize,
{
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
    let outcome = execute_command(kind, values, key.as_str(), now, &mut repository)
        .await
        .map_err(Error::from)?;
    if outcome.rows == 0 || outcome.result.as_ref() != Some(&expected) {
        return Err(unavailable());
    }
    let _ = version;
    Ok(result.clone())
}

struct WithholdingJournalAuthority {
    company_id: String,
}

impl JournalAuthority for WithholdingJournalAuthority {
    type Error = PgTransactionError<JournalError>;

    fn authorize(
        &mut self,
        actor: &FinanceActor,
        _draft: &JournalDraft,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send {
        let expected = self.company_id.clone();
        let actual = actor.company_id.as_str().to_owned();
        Box::pin(async move {
            if actual != expected {
                let mut error = JournalError::new(
                    "COMPANY_SCOPE_MISMATCH",
                    "The journal belongs to another company.",
                );
                error.kind = FailureKind::Forbidden;
                return Err(error.into());
            }
            Ok(())
        })
    }
}

fn journal_error(error: PgTransactionError<JournalError>) -> Error {
    match error {
        PgTransactionError::Business(inner) => BusinessError::new(
            inner.kind,
            inner.code,
            "The Finance journal request was rejected.",
        )
        .into(),
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// Journal preparation + persist on the caller's unit (the
/// landed refund-command pattern).
async fn persist_journal(
    c: &mut PgConnection,
    actor: &WithholdingCommandActor,
    draft: JournalDraft,
    key: &str,
    now: i64,
) -> Result<String, Error> {
    let holding = HoldingId::new(actor.holding_id.clone()).map_err(|_| unavailable())?;
    let company = CompanyId::new(actor.company_id.clone()).map_err(|_| unavailable())?;
    let finance_actor = FinanceActor {
        user_id: UserId::new(actor.user_id.clone()).map_err(|_| unavailable())?,
        holding_id: holding.clone(),
        company_id: company.clone(),
        assignment_id: AssignmentId::new(actor.assignment_id.clone()).map_err(|_| unavailable())?,
    };
    let command_key = CommandKey::new(key).map_err(|_| unavailable())?;
    let rules = embedded_currency_rules().map_err(|_| unavailable())?;
    let collation = FinanceCollation::english().map_err(|_| unavailable())?;
    let clock = FixedClock(TimestampMillis::new(now));
    let mut authority = WithholdingJournalAuthority {
        company_id: actor.company_id.clone(),
    };
    let mut ports = PgJournalPreparation::new(
        &mut *c,
        &finance_actor,
        &mut authority,
        &clock,
        &rules,
        &collation,
    )
    .map_err(journal_error)?;
    let plan = prepare_journal(
        &mut ports,
        &finance_actor,
        &draft,
        &command_key,
        JournalStatus::Posted,
    )
    .await
    .map_err(journal_error)?;
    let result = plan.result().clone();
    PgJournalStore::new(holding, company, c)
        .persist(&plan)
        .await
        .map_err(journal_error)?;
    Ok(result.id)
}

async fn persist_money(
    c: &mut PgConnection,
    actor: &WithholdingCommandActor,
    input: MoneySnapshotInput,
    now: i64,
) -> Result<(), Error> {
    let company = CompanyId::new(actor.company_id.clone()).map_err(|_| unavailable())?;
    let clock = FixedClock(TimestampMillis::new(now));
    let prepared = prepare_money_snapshot(c, &company, input, &clock)
        .await
        .map_err(|_| unavailable())?;
    prepared.persist(c).await.map_err(|_| unavailable())?;
    Ok(())
}

fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

/// Finance-policy `decimalToMinor(value, scale)` error mapping.
fn decimal_to_minor(value: &str, scale: usize) -> Result<i64, Error> {
    let trimmed = value.trim();
    let (negative, digits) = match trimmed.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, trimmed),
    };
    let (whole, fraction) = match digits.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (digits, ""),
    };
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(invalid("INVALID_MONEY", "Money must be a decimal string."));
    }
    if fraction.chars().count() > scale && fraction[scale..].bytes().any(|byte| byte != b'0') {
        return Err(invalid(
            "MONEY_SCALE",
            if scale == 6 {
                "Money supports at most 6 decimal places."
            } else if scale == 3 {
                "Money supports at most 3 decimal places."
            } else {
                "Money supports at most 2 decimal places."
            },
        ));
    }
    let mut padded = fraction.to_owned();
    while padded.len() < scale {
        padded.push('0');
    }
    let whole_value: i128 = whole
        .parse()
        .map_err(|_| invalid("MONEY_OVERFLOW", "Money amount is too large."))?;
    let factor: i128 = 10i128.pow(scale as u32);
    let fraction_value: i128 = if scale == 0 || padded[..scale.min(padded.len())].is_empty() {
        0
    } else {
        padded[..scale]
            .parse()
            .map_err(|_| invalid("MONEY_OVERFLOW", "Money amount is too large."))?
    };
    let minor = whole_value * factor + fraction_value;
    let signed = if negative { -minor } else { minor };
    i64::try_from(signed).map_err(|_| invalid("MONEY_OVERFLOW", "Money amount is too large."))
}

/// Retained `minorToDecimal(minor)` at the two-decimal ledger scale.
fn minor_to_decimal(minor: i64) -> String {
    let sign = if minor < 0 { "-" } else { "" };
    let abs = minor.unsigned_abs();
    format!("{sign}{}.{:02}", abs / 100, abs % 100)
}

fn validation(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

fn evidence_reason(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (10..=2000)
        .contains(&utf16_len(trimmed))
        .then(|| trimmed.to_owned())
}

fn amount_text(value: &str) -> bool {
    // Retained `amount` schema: digits with 1-2 fraction digits.
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (value, None),
    };
    !whole.is_empty()
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && fraction.is_none_or(|fraction| {
            (1..=2).contains(&fraction.chars().count()) && fraction.bytes().all(|byte| byte.is_ascii_digit())
        })
}

/// Mirror `withholdingAssessmentSchema` (defaults: filingMode
/// `ordinary`; rule pack version is the only accepted literal).
pub fn validate_withholding_prepare(
    input: &WithholdingPrepareInput,
) -> Result<WithholdingPrepareInput, BusinessError> {
    let evidence = evidence_reason(&input.classification_evidence);
    let valid = input.expected_version >= 1
        && !input.payer_identity_id.is_empty()
        && !input.payee_identity_id.is_empty()
        && !input.liability_account_id.is_empty()
        && input
            .filing_mode
            .as_ref()
            .is_none_or(|mode| mode == "ordinary")
        && input.rule_pack_version == super::finance_tax_identity_command::THAI_TAX_PACK_VERSION
        && evidence.is_some()
        && (1..=100).contains(&input.allocations.len())
        && input
            .allocations
            .iter()
            .all(|row| !row.invoice_id.is_empty() && amount_text(&row.amount))
        && (1..=1000).contains(&input.lines.len())
        && input.lines.iter().all(|line| {
            !line.invoice_id.is_empty()
                && !line.source_line_id.is_empty()
                && thai_withholding_categories().contains(&line.category.as_str())
                && (2..=200).contains(&utf16_len(line.contract_ref.trim()))
                && amount_text(&line.contract_total)
        });
    if !valid {
        return Err(validation("Invalid withholding assessment."));
    }
    Ok(WithholdingPrepareInput {
        expected_version: input.expected_version,
        payer_identity_id: input.payer_identity_id.clone(),
        payee_identity_id: input.payee_identity_id.clone(),
        liability_account_id: input.liability_account_id.clone(),
        filing_mode: Some("ordinary".to_owned()),
        rule_pack_version: input.rule_pack_version.clone(),
        classification_evidence: evidence.unwrap(),
        allocations: input.allocations.clone(),
        lines: input
            .lines
            .iter()
            .map(|line| WithholdingLineInput {
                invoice_id: line.invoice_id.clone(),
                source_line_id: line.source_line_id.clone(),
                category: line.category.clone(),
                contract_ref: line.contract_ref.trim().to_owned(),
                contract_total: line.contract_total.clone(),
            })
            .collect(),
    })
}

/// Mirror `withholdingDecisionSchema`.
pub fn validate_withholding_decision(
    input: &WithholdingDecisionInput,
) -> Result<WithholdingDecisionInput, BusinessError> {
    let reason = evidence_reason(&input.reason);
    if input.expected_version < 1
        || !matches!(input.action.as_str(), "approve" | "reject" | "cancel")
        || reason.is_none()
    {
        return Err(validation("Invalid withholding decision."));
    }
    Ok(WithholdingDecisionInput {
        expected_version: input.expected_version,
        action: input.action.clone(),
        reason: reason.unwrap(),
    })
}

fn valid_month(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 7
        && bytes.get(4) == Some(&b'-')
        && bytes[..4].iter().all(|b| b.is_ascii_digit())
        && matches!(
            &value[5..7],
            "01" | "02" | "03" | "04" | "05" | "06" | "07" | "08" | "09" | "10" | "11" | "12"
        )
}

/// Mirror `withholdingPackageSchema` (strict).
pub fn validate_withholding_package(
    input: &WithholdingPackageInput,
) -> Result<WithholdingPackageInput, BusinessError> {
    let reason = evidence_reason(&input.reason);
    if !valid_month(&input.month)
        || !matches!(input.form_kind.as_str(), "PND3" | "PND53")
        || reason.is_none()
    {
        return Err(validation("Invalid withholding package."));
    }
    Ok(WithholdingPackageInput {
        month: input.month.clone(),
        form_kind: input.form_kind.clone(),
        reason: reason.unwrap(),
    })
}

/// Mirror `withholdingPackageDecisionSchema` (strict).
pub fn validate_withholding_package_decision(
    input: &WithholdingPackageDecisionInput,
) -> Result<WithholdingPackageDecisionInput, BusinessError> {
    let reason = evidence_reason(&input.reason);
    if input.expected_version < 1
        || !matches!(input.action.as_str(), "approve" | "reject" | "cancel")
        || reason.is_none()
    {
        return Err(validation("Invalid withholding package decision."));
    }
    Ok(WithholdingPackageDecisionInput {
        expected_version: input.expected_version,
        action: input.action.clone(),
        reason: reason.unwrap(),
    })
}

/// Mirror `withholdingRemittanceSchema` (strict).
pub fn validate_withholding_remit(
    input: &WithholdingRemitInput,
) -> Result<WithholdingRemitInput, BusinessError> {
    let evidence = evidence_reason(&input.filing_evidence);
    let reference = input.bank_reference.trim();
    if input.expected_version < 1
        || input.bank_account_id.is_empty()
        || input.bank_transaction_id.is_empty()
        || input.bank_version < 1
        || !(1..=160).contains(&utf16_len(reference))
        || input.filing_channel != "manual"
        || evidence.is_none()
    {
        return Err(validation("Invalid withholding remittance."));
    }
    Ok(WithholdingRemitInput {
        expected_version: input.expected_version,
        bank_account_id: input.bank_account_id.clone(),
        bank_transaction_id: input.bank_transaction_id.clone(),
        bank_version: input.bank_version,
        bank_reference: reference.to_owned(),
        filing_channel: input.filing_channel.clone(),
        filing_evidence: evidence.unwrap(),
    })
}

/// Mirror `withholdingRemittanceReversalSchema` (strict).
pub fn validate_withholding_reverse(
    input: &WithholdingReverseInput,
) -> Result<WithholdingReverseInput, BusinessError> {
    let evidence = evidence_reason(&input.recovery_evidence);
    let reference = input.bank_reference.trim();
    if input.expected_version < 1
        || input.bank_transaction_id.is_empty()
        || input.bank_version < 1
        || !(1..=160).contains(&utf16_len(reference))
        || evidence.is_none()
    {
        return Err(validation("Invalid withholding remittance reversal."));
    }
    Ok(WithholdingReverseInput {
        expected_version: input.expected_version,
        bank_transaction_id: input.bank_transaction_id.clone(),
        bank_version: input.bank_version,
        bank_reference: reference.to_owned(),
        recovery_evidence: evidence.unwrap(),
    })
}

fn prepare_input_json(input: &WithholdingPrepareInput) -> String {
    let allocations: Vec<String> = input
        .allocations
        .iter()
        .map(|row| {
            format!(
                "{{\"invoiceId\":{},\"amount\":{}}}",
                json_string(&row.invoice_id),
                json_string(&row.amount)
            )
        })
        .collect();
    let lines: Vec<String> = input
        .lines
        .iter()
        .map(|line| {
            format!(
                "{{\"invoiceId\":{},\"sourceLineId\":{},\"category\":{},\"contractRef\":{},\"contractTotal\":{}}}",
                json_string(&line.invoice_id),
                json_string(&line.source_line_id),
                json_string(&line.category),
                json_string(&line.contract_ref),
                json_string(&line.contract_total),
            )
        })
        .collect();
    format!(
        "{{\"expectedVersion\":{},\"payerIdentityId\":{},\"payeeIdentityId\":{},\"liabilityAccountId\":{},\"filingMode\":\"ordinary\",\"rulePackVersion\":{},\"classificationEvidence\":{},\"allocations\":[{}],\"lines\":[{}]}}",
        input.expected_version,
        json_string(&input.payer_identity_id),
        json_string(&input.payee_identity_id),
        json_string(&input.liability_account_id),
        json_string(&input.rule_pack_version),
        json_string(&input.classification_evidence),
        allocations.join(","),
        lines.join(","),
    )
}

fn decision_input_json(input: &WithholdingDecisionInput) -> String {
    format!(
        "{{\"expectedVersion\":{},\"action\":{},\"reason\":{}}}",
        input.expected_version,
        json_string(&input.action),
        json_string(&input.reason),
    )
}

fn package_input_json(input: &WithholdingPackageInput) -> String {
    format!(
        "{{\"month\":{},\"formKind\":{},\"reason\":{}}}",
        json_string(&input.month),
        json_string(&input.form_kind),
        json_string(&input.reason),
    )
}

fn package_decision_input_json(input: &WithholdingPackageDecisionInput) -> String {
    decision_input_json(&WithholdingDecisionInput {
        expected_version: input.expected_version,
        action: input.action.clone(),
        reason: input.reason.clone(),
    })
}

fn remit_input_json(input: &WithholdingRemitInput) -> String {
    format!(
        "{{\"expectedVersion\":{},\"bankAccountId\":{},\"bankTransactionId\":{},\"bankVersion\":{},\"bankReference\":{},\"filingChannel\":\"manual\",\"filingEvidence\":{}}}",
        input.expected_version,
        json_string(&input.bank_account_id),
        json_string(&input.bank_transaction_id),
        input.bank_version,
        json_string(&input.bank_reference),
        json_string(&input.filing_evidence),
    )
}

fn reverse_input_json(input: &WithholdingReverseInput) -> String {
    format!(
        "{{\"expectedVersion\":{},\"bankTransactionId\":{},\"bankVersion\":{},\"bankReference\":{},\"recoveryEvidence\":{}}}",
        input.expected_version,
        json_string(&input.bank_transaction_id),
        input.bank_version,
        json_string(&input.bank_reference),
        json_string(&input.recovery_evidence),
    )
}

/// Retained `portion` (proportional carrying amount, half-up).
fn portion(amount_minor: i64, paid_gross: i64, gross: i64) -> i64 {
    ((i128::from(amount_minor) * i128::from(paid_gross) + i128::from(gross / 2))
        / i128::from(gross)) as i64
}

/// One captured source line (`CapturedLine`).
#[derive(Clone, Debug)]
pub struct WithholdingCapturedLine {
    pub invoice_id: String,
    pub invoice_version: i64,
    pub line_revision: i64,
    pub source_line_id: String,
    pub description: String,
    pub category: String,
    pub contract_ref: String,
    pub contract_total_minor: i64,
    pub allocated_gross_minor: i64,
    pub prior_paid_gross_minor: i64,
    pub original_income_minor: i64,
    pub income_minor: i64,
    pub prior_withheld_minor: i64,
    pub rate_bps: i64,
    pub tax_minor: i64,
    pub source_json: String,
}

fn captured_line_json(line: &WithholdingCapturedLine) -> String {
    format!(
        "{{\"invoiceId\":{},\"invoiceVersion\":{},\"lineRevision\":{},\"sourceLineId\":{},\"description\":{},\"category\":{},\"contractRef\":{},\"contractTotalMinor\":{},\"allocatedGrossMinor\":{},\"priorPaidGrossMinor\":{},\"originalIncomeMinor\":{},\"incomeMinor\":{},\"priorWithheldMinor\":{},\"rateBps\":{},\"taxMinor\":{},\"source\":{}}}",
        json_string(&line.invoice_id),
        line.invoice_version,
        line.line_revision,
        json_string(&line.source_line_id),
        json_string(&line.description),
        json_string(&line.category),
        json_string(&line.contract_ref),
        line.contract_total_minor,
        line.allocated_gross_minor,
        line.prior_paid_gross_minor,
        line.original_income_minor,
        line.income_minor,
        line.prior_withheld_minor,
        line.rate_bps,
        line.tax_minor,
        line.source_json,
    )
}

/// The captured assessment source (`Source`).
#[derive(Clone, Debug)]
pub struct WithholdingSource {
    pub payment_id: String,
    pub payment_date: String,
    pub gross_minor: i64,
    pub party_id: String,
    pub bank_account_id: String,
    pub bank_account_version: i64,
    pub chart_id: String,
    pub payer_identity_id: String,
    pub payer_identity_version: i64,
    pub payee_identity_id: String,
    pub payee_identity_version: i64,
    pub liability_account_id: String,
    pub liability_account_version: i64,
    pub allocations: Vec<WithholdingAllocationInput>,
    pub lines: Vec<WithholdingCapturedLine>,
}

fn withholding_source_json(source: &WithholdingSource) -> String {
    let allocations: Vec<String> = source
        .allocations
        .iter()
        .map(|row| {
            format!(
                "{{\"invoiceId\":{},\"amount\":{}}}",
                json_string(&row.invoice_id),
                json_string(&row.amount)
            )
        })
        .collect();
    let lines: Vec<String> = source.lines.iter().map(captured_line_json).collect();
    format!(
        "{{\"paymentId\":{},\"paymentDate\":{},\"grossMinor\":{},\"currency\":\"THB\",\"partyId\":{},\"bankAccountId\":{},\"bankAccountVersion\":{},\"chartId\":{},\"payerIdentityId\":{},\"payerIdentityVersion\":{},\"payeeIdentityId\":{},\"payeeIdentityVersion\":{},\"liabilityAccountId\":{},\"liabilityAccountVersion\":{},\"allocations\":[{}],\"lines\":[{}],\"rulePackVersion\":{},\"rulePackDigest\":{}}}",
        json_string(&source.payment_id),
        json_string(&source.payment_date),
        source.gross_minor,
        json_string(&source.party_id),
        json_string(&source.bank_account_id),
        source.bank_account_version,
        json_string(&source.chart_id),
        json_string(&source.payer_identity_id),
        source.payer_identity_version,
        json_string(&source.payee_identity_id),
        source.payee_identity_version,
        json_string(&source.liability_account_id),
        source.liability_account_version,
        allocations.join(","),
        lines.join(","),
        json_string(super::finance_tax_identity_command::THAI_TAX_PACK_VERSION),
        json_string(&sha256_hex(&thai_tax_pack_json())),
    )
}

/// Captured withholding facts (retained `CapturedWithholding`
/// minus the lossy ports).
pub struct CapturedWithholding {
    pub source: WithholdingSource,
    pub payer: ThaiTaxIdentity,
    pub payee: ThaiTaxIdentity,
    pub income_minor: i64,
    pub tax_minor: i64,
    pub bank_version: i64,
    pub invoice_guards: Vec<(String, Value, Value)>,
}

struct SourceLine {
    id: String,
    description: String,
    subtotal_minor: i64,
    source_snapshot_json: String,
}

/// Retained `captureSource` (adapter reads via registered plans).
async fn capture_withholding(
    c: &mut PgConnection,
    actor: &WithholdingCommandActor,
    payment: &Value,
    input: &WithholdingPrepareInput,
) -> Result<CapturedWithholding, Error> {
    let date = text_of(payment, "payment_date")?;
    if date.as_str() < "2026-01-01" || date.as_str() > "2026-12-31" {
        return Err(invalid(
            "WITHHOLDING_RULES_NOT_READY",
            "The ordinary Thai withholding rule pack must cover the actual payment date.",
        ));
    }
    let party_id = text_of(payment, "party_id").unwrap_or_default();
    if opt_text(payment, "kind").as_deref() != Some("payment")
        || opt_text(payment, "currency").as_deref() != Some("THB")
        || party_id.is_empty()
        || opt_text(payment, "bank_account").is_none()
    {
        return Err(invalid(
            "WITHHOLDING_ADAPTER_UNSUPPORTED",
            "Use the ordinary domestic THB supplier payment adapter; other income, foreign payees and provider filing require their owner adapter.",
        ));
    }
    let thai_actor = thai_actor_of(actor);
    let payer = reviewed_identity(c, &thai_actor, &input.payer_identity_id, None, &date).await?;
    let payee = reviewed_identity(
        c,
        &thai_actor,
        &input.payee_identity_id,
        Some(&party_id),
        &date,
    )
    .await?;
    let bank_account_id = text_of(payment, "bank_account")?;
    let bank_rows = json_rows(
        c,
        RD_WITHHOLDING_BANK_ACCOUNT,
        &[json!(bank_account_id), json!(actor.company_id)],
    )
    .await?;
    let liability_rows = json_rows(
        c,
        RD_WITHHOLDING_LIABILITY_ACCOUNT,
        &[json!(input.liability_account_id), json!(actor.company_id)],
    )
    .await?;
    let bank = bank_rows.into_iter().next();
    let liability = liability_rows.into_iter().next();
    let ledger_ok = (|| {
        let (bank, liability) = (bank.as_ref()?, liability.as_ref()?);
        (opt_text(bank, "base_currency").as_deref() == Some("THB")
            && opt_text(liability, "chart_id") == opt_text(bank, "chart_id")
            && opt_text(liability, "id") != opt_text(bank, "id")
            && opt_text(liability, "chart_id").is_some())
        .then_some((bank.clone(), liability.clone()))
    })();
    let Some((bank, liability)) = ledger_ok else {
        return Err(invalid(
            "WITHHOLDING_LEDGER_INVALID",
            "Select a current THB withholding liability on the payment's functional THB ledger.",
        ));
    };
    let gross = safe_amount(payment, "amount_minor")?;
    let mut seen_invoices = std::collections::BTreeSet::new();
    let mut allocations: Vec<WithholdingAllocationInput> = Vec::new();
    let mut allocation_sum: i64 = 0;
    for row in &input.allocations {
        let amount = decimal_to_minor(&row.amount, 2)?;
        if !seen_invoices.insert(row.invoice_id.clone()) || amount <= 0 {
            return Err(invalid(
                "WITHHOLDING_ALLOCATION_MISMATCH",
                "Allocate the complete gross supplier payment once across recognized invoices.",
            ));
        }
        allocation_sum += amount;
        allocations.push(WithholdingAllocationInput {
            invoice_id: row.invoice_id.clone(),
            amount: minor_to_decimal(amount),
        });
    }
    if allocation_sum != gross {
        return Err(invalid(
            "WITHHOLDING_ALLOCATION_MISMATCH",
            "Allocate the complete gross supplier payment once across recognized invoices.",
        ));
    }
    let mut seen_lines = std::collections::BTreeSet::new();
    for line in &input.lines {
        if !seen_lines.insert(format!("{}:{}", line.invoice_id, line.source_line_id)) {
            return Err(invalid(
                "WITHHOLDING_LINE_DUPLICATE",
                "Classify each immutable source line exactly once.",
            ));
        }
    }
    let chart_id = text_of(&bank, "chart_id")?;
    let mut captured_lines: Vec<WithholdingCapturedLine> = Vec::new();
    let mut invoice_guards: Vec<(String, Value, Value)> = Vec::new();
    for allocation in &allocations {
        let paid = decimal_to_minor(&allocation.amount, 2)?;
        let invoice_rows = json_rows(
            c,
            RD_WITHHOLDING_INVOICE,
            &[json!(allocation.invoice_id), json!(actor.company_id)],
        )
        .await?;
        let Some(invoice) = invoice_rows.into_iter().next() else {
            return Err(invalid(
                "WITHHOLDING_INVOICE_INVALID",
                "The gross payment must settle an open, recognized domestic supplier invoice without a pending owner credit adjustment.",
            ));
        };
        let credit_total = match invoice.get("credit_total_minor") {
            Some(_) => safe_amount(&invoice, "credit_total_minor")?,
            None => 0,
        };
        let fx_ok = fx_rate_unity(&invoice);
        let invoice_ok = opt_text(&invoice, "kind").as_deref() == Some("payable")
            && opt_text(&invoice, "party_id").as_deref() == Some(party_id.as_str())
            && opt_text(&invoice, "currency").as_deref() == Some("THB")
            && opt_text(&invoice, "chart_id").as_deref() == Some(chart_id.as_str())
            && matches!(
                opt_text(&invoice, "status").as_deref(),
                Some("posted" | "partially_paid")
            )
            && opt_text(&invoice, "journal_status").as_deref() == Some("posted")
            && opt_text(&invoice, "source_type").as_deref() != Some("expense_claim")
            && safe_amount(&invoice, "outstanding_minor")? >= paid
            && credit_total == 0
            && fx_ok;
        if !invoice_ok {
            return Err(invalid(
                "WITHHOLDING_INVOICE_INVALID",
                "The gross payment must settle an open, recognized domestic supplier invoice without a pending owner credit adjustment.",
            ));
        }
        let total = safe_amount(&invoice, "total_minor")?;
        let outstanding = safe_amount(&invoice, "outstanding_minor")?;
        let prior_paid = total - outstanding;
        let previous = json_rows(
            c,
            RD_WITHHOLDING_PREVIOUS_INCOME,
            &[json!(allocation.invoice_id), json!(actor.company_id)],
        )
        .await?;
        let mut prior_gross: std::collections::BTreeMap<String, i64> =
            std::collections::BTreeMap::new();
        for row in &previous {
            prior_gross.insert(
                opt_text(row, "assessment_id").unwrap_or_default(),
                safe_amount(row, "allocated_gross_minor")?,
            );
        }
        if prior_gross.values().sum::<i64>() != prior_paid {
            return Err(conflict(
                "WITHHOLDING_HISTORY_NOT_RECONCILED",
                "Reconcile prior supplier payments and their reviewed tax receipts before calculating a later installment.",
            ));
        }
        let revision = num(&invoice, "line_revision")?;
        let native_rows =
            current_invoice_lines(c, &actor.company_id, &allocation.invoice_id, revision).await?;
        let mut source_lines: Vec<SourceLine> = native_rows
            .iter()
            .map(|row| {
                Ok(SourceLine {
                    id: text_of(row, "id")?,
                    description: text_of(row, "description")?,
                    subtotal_minor: safe_amount(row, "subtotal_minor")?,
                    source_snapshot_json: opt_text(row, "source_snapshot_json")
                        .unwrap_or_else(|| "null".to_owned()),
                })
            })
            .collect::<Result<Vec<_>, Error>>()?;
        if source_lines.is_empty() {
            let synthetic = format!(
                "{{\"invoiceId\":{},\"invoiceVersion\":{},\"journalId\":{}}}",
                value_json(&invoice, "id"),
                value_json(&invoice, "version"),
                value_json(&invoice, "journal_id"),
            );
            source_lines.push(SourceLine {
                id: format!("{}:header:{revision}", allocation.invoice_id),
                description: text_of(&invoice, "invoice_number")?,
                subtotal_minor: safe_amount(&invoice, "subtotal_minor")?,
                source_snapshot_json: synthetic,
            });
        }
        if source_lines.is_empty() || source_lines.iter().any(|line| line.subtotal_minor <= 0) {
            return Err(invalid(
                "WITHHOLDING_SOURCE_LINES_INVALID",
                "Classify positive immutable income lines from the recognized source.",
            ));
        }
        let classifications: Vec<&WithholdingLineInput> = input
            .lines
            .iter()
            .filter(|line| line.invoice_id == allocation.invoice_id)
            .collect();
        let classified = classifications.len() == source_lines.len()
            && source_lines
                .iter()
                .all(|line| classifications.iter().any(|c| c.source_line_id == line.id));
        if !classified {
            return Err(invalid(
                "WITHHOLDING_CLASSIFICATION_INCOMPLETE",
                "Every immutable source line needs its actual income category and contract evidence.",
            ));
        }
        for (ordinal, line) in source_lines.iter().enumerate() {
            let Some(classification) = classifications
                .iter()
                .find(|item| item.source_line_id == line.id)
            else {
                return Err(invalid(
                    "WITHHOLDING_CLASSIFICATION_INCOMPLETE",
                    "Every immutable source line needs its actual income category and contract evidence.",
                ));
            };
            let original_income = line.subtotal_minor;
            let contract = decimal_to_minor(&classification.contract_total, 2)?;
            if contract < original_income
                || (classification.category == "non_life_insurance"
                    && payee.entity_kind != "domestic_company")
            {
                return Err(invalid(
                    "WITHHOLDING_CONTRACT_INVALID",
                    "The reviewed contract must cover the original income; insurance premiums require the supported domestic corporate payee.",
                ));
            }
            let past: Vec<&Value> = previous
                .iter()
                .filter(|row| opt_text(row, "source_line_id").as_deref() == Some(line.id.as_str()))
                .collect();
            let changed = past.iter().any(|row| {
                opt_text(row, "category").as_deref() != Some(classification.category.as_str())
                    || opt_text(row, "contract_ref").as_deref()
                        != Some(classification.contract_ref.as_str())
                    || safe_amount(row, "contract_total_minor").ok() != Some(contract)
            });
            if changed {
                return Err(conflict(
                    "WITHHOLDING_CLASSIFICATION_CHANGED",
                    "Later installments must retain the independently reviewed original income classification and contract.",
                ));
            }
            let prior_income: i64 = past
                .iter()
                .map(|row| safe_amount(row, "income_minor"))
                .collect::<Result<Vec<_>, Error>>()?
                .iter()
                .sum();
            let prior_tax: i64 = past
                .iter()
                .map(|row| safe_amount(row, "tax_minor"))
                .collect::<Result<Vec<_>, Error>>()?
                .iter()
                .sum();
            let cumulative = portion(original_income, prior_paid + paid, total);
            let expected_prior = portion(original_income, prior_paid, total);
            if prior_income != expected_prior {
                return Err(conflict(
                    "WITHHOLDING_HISTORY_NOT_RECONCILED",
                    "Prior tax receipts must reconcile to the original invoice income carrying amount.",
                ));
            }
            let (rate_bps, cumulative_tax) =
                thai_withholding_amount(cumulative, &classification.category, contract)
                    .map_err(|_| unavailable())?;
            let tax = cumulative_tax - prior_tax;
            let rate_changed = past
                .iter()
                .any(|row| num(row, "rate_bps").ok() != Some(rate_bps));
            if tax < 0 || rate_changed {
                return Err(conflict(
                    "WITHHOLDING_HISTORY_NOT_RECONCILED",
                    "Retain the original ordinary rate and reconcile prior withheld tax before another installment.",
                ));
            }
            let original_line: Value =
                serde_json::from_str(&line.source_snapshot_json).unwrap_or(Value::Null);
            let source_json = format!(
                "{{\"invoiceNumber\":{},\"journalId\":{},\"journalVersion\":{},\"ordinal\":{},\"originalLine\":{}}}",
                value_json(&invoice, "invoice_number"),
                value_json(&invoice, "journal_id"),
                value_json(&invoice, "journal_version"),
                ordinal,
                original_line,
            );
            captured_lines.push(WithholdingCapturedLine {
                invoice_id: allocation.invoice_id.clone(),
                invoice_version: num(&invoice, "version")?,
                line_revision: revision,
                source_line_id: line.id.clone(),
                description: line.description.clone(),
                category: classification.category.clone(),
                contract_ref: classification.contract_ref.clone(),
                contract_total_minor: contract,
                allocated_gross_minor: paid,
                prior_paid_gross_minor: prior_paid,
                original_income_minor: original_income,
                income_minor: cumulative - prior_income,
                prior_withheld_minor: prior_tax,
                rate_bps,
                tax_minor: tax,
                source_json,
            });
        }
        invoice_guards.push((
            allocation.invoice_id.clone(),
            invoice.get("version").cloned().unwrap_or(Value::Null),
            invoice
                .get("outstanding_minor")
                .cloned()
                .unwrap_or(Value::Null),
        ));
    }
    if input
        .lines
        .iter()
        .any(|line| !seen_invoices.contains(&line.invoice_id))
    {
        return Err(invalid(
            "WITHHOLDING_CLASSIFICATION_INCOMPLETE",
            "Classification lines must belong to these exact invoice allocations.",
        ));
    }
    let income_minor: i64 = captured_lines.iter().map(|line| line.income_minor).sum();
    let tax_minor: i64 = captured_lines.iter().map(|line| line.tax_minor).sum();
    if income_minor <= 0 || tax_minor >= gross {
        return Err(invalid(
            "WITHHOLDING_AMOUNT_INVALID",
            "The recognized income and tax must fit the gross supplier payment.",
        ));
    }
    let source = WithholdingSource {
        payment_id: text_of(payment, "id")?,
        payment_date: date,
        gross_minor: gross,
        party_id,
        bank_account_id: text_of(&bank, "id")?,
        bank_account_version: num(&bank, "version")?,
        chart_id,
        payer_identity_id: payer.id.clone(),
        payer_identity_version: payer.version,
        payee_identity_id: payee.id.clone(),
        payee_identity_version: payee.version,
        liability_account_id: text_of(&liability, "id")?,
        liability_account_version: num(&liability, "version")?,
        allocations,
        lines: captured_lines,
    };
    Ok(CapturedWithholding {
        source,
        payer,
        payee,
        income_minor,
        tax_minor,
        bank_version: num(&bank, "version")?,
        invoice_guards,
    })
}

fn thai_actor_of(
    actor: &WithholdingCommandActor,
) -> super::finance_thai_document_command::ThaiDocumentCommandActor {
    super::finance_thai_document_command::ThaiDocumentCommandActor {
        user_id: actor.user_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        role: actor.role.clone(),
        authority: actor.authority.clone(),
        iam: actor.iam.clone(),
        company_id: actor.company_id.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
    }
}

async fn captured_guards_ok(
    c: &mut PgConnection,
    actor: &WithholdingCommandActor,
    ports: &WithholdingPorts<'_>,
    command: &CommandKey,
    captured: &CapturedWithholding,
) -> Result<(), Error> {
    if !guard_ok(
        c,
        FINANCE_GUARD_WITHHOLDING_BANK_ACCOUNT,
        &[
            json!(captured.source.bank_account_id),
            json!(actor.company_id),
            json!(captured.bank_version),
        ],
    )
    .await?
        || !guard_ok(
            c,
            FINANCE_GUARD_WITHHOLDING_LIABILITY_ACCOUNT_ACTIVE,
            &[
                json!(captured.source.liability_account_id),
                json!(actor.company_id),
                json!(captured.source.liability_account_version),
            ],
        )
        .await?
    {
        return Err(unavailable());
    }
    for (invoice_id, version, outstanding) in &captured.invoice_guards {
        if !guard_ok(
            c,
            FINANCE_GUARD_WITHHOLDING_INVOICE_POSTED,
            &[
                json!(invoice_id),
                json!(actor.company_id),
                version.clone(),
                outstanding.clone(),
            ],
        )
        .await?
            || !guard_ok(c, FINANCE_GUARD_SUPPLIER_RESERVATION, &[json!(invoice_id)]).await?
        {
            return Err(unavailable());
        }
        let Some(port) = ports.credit_guard else {
            return Err(unavailable());
        };
        if !port.credit_guard_ok(c, actor, command, invoice_id).await? {
            return Err(unavailable());
        }
    }
    Ok(())
}

async fn payment_row(
    c: &mut PgConnection,
    actor: &WithholdingCommandActor,
    payment_id: &str,
) -> Result<Option<Value>, Error> {
    let rows = json_rows(
        c,
        RD_FIN4_PAYMENT_ROW,
        &[json!(payment_id), json!(actor.company_id)],
    )
    .await?;
    Ok(rows.into_iter().next())
}

pub struct PrepareWithholding<'a, 'p> {
    pub actor: &'a WithholdingCommandActor,
    pub facts: &'a WithholdingCommandFacts,
    pub command: &'a CommandKey,
    pub payment_id: &'a str,
    pub input: &'a WithholdingPrepareInput,
    pub now: i64,
    pub ports: &'a WithholdingPorts<'p>,
}

/// Prepare one withholding assessment draft for a supplier payment.
pub async fn prepare_withholding_assessment(
    c: &mut PgConnection,
    req: PrepareWithholding<'_, '_>,
) -> Result<WithholdingPrepareResult, Error> {
    let PrepareWithholding {
        actor, facts, command, payment_id, input, now, ports,
    } = req;
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_tax(actor, facts, "finance.write")?;
    let prepared = validate_withholding_prepare(input).map_err(Error::from)?;
    let id = format!("withholding-{}", command.as_str());
    let operation = "finance.withholding.prepare";
    let request_hash = fingerprint(actor, operation, &id, &prepare_input_json(&prepared));
    if let Some(previous) =
        replay::<WithholdingPrepareResult>(c, command, operation, &request_hash).await?
    {
        return Ok(previous);
    }
    let Some(payment) = payment_row(c, actor, payment_id).await? else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "PAYMENT_NOT_FOUND",
            "Select a Company supplier payment.",
        )
        .into());
    };
    if opt_text(&payment, "status").as_deref() != Some("draft")
        || num(&payment, "version").ok() != Some(prepared.expected_version)
        || !same_person(actor, opt_text(&payment, "created_by").as_deref())
    {
        return Err(conflict(
            "WITHHOLDING_PAYMENT_CHANGED",
            "The payment preparer must classify its current draft before independent approval.",
        ));
    }
    let captured = capture_withholding(c, actor, &payment, &prepared).await?;
    let thai_actor = thai_actor_of(actor);
    identity_guards_ok(c, &thai_actor, &captured.payer, &captured.payee)
        .await
        .map_err(|_| unavailable())?;
    if !guard_ok(
        c,
        FINANCE_GUARD_WITHHOLDING_PAYMENT_DRAFT_CREATOR,
        &[
            json!(payment_id),
            json!(actor.company_id),
            json!(prepared.expected_version),
            json!(actor.user_id),
        ],
    )
    .await?
        || !guard_ok(
            c,
            FINANCE_GUARD_WITHHOLDING_ASSESSMENT_ABSENT,
            &[json!(payment_id)],
        )
        .await?
    {
        return Err(unavailable());
    }
    captured_guards_ok(c, actor, ports, command, &captured).await?;
    let form_kind = if captured.payee.entity_kind == "resident_individual" {
        "PND3"
    } else {
        "PND53"
    };
    let source_json = withholding_source_json(&captured.source);
    let fingerprint = sha256_hex(&source_json);
    let mut values: Vec<Value> = vec![
        json!(id),
        json!(actor.company_id),
        json!(payment_id),
        json!(prepared.expected_version),
        json!(captured.payer.id),
        json!(captured.payer.version),
        json!(captured.payee.id),
        json!(captured.payee.version),
        json!(captured.source.liability_account_id),
        json!(captured.source.liability_account_version),
        json!(text_of(&payment, "payment_date")?),
        json!(form_kind),
        json!(num(&payment, "amount_minor")?),
        json!(captured.income_minor),
        json!(captured.tax_minor),
        json!(fingerprint),
        json!(source_json),
        json!(super::finance_tax_identity_command::THAI_TAX_PACK_VERSION),
        json!(sha256_hex(&thai_tax_pack_json())),
        json!(prepared.classification_evidence),
        json!(actor.user_id),
        json!(now),
        json!(now),
        json!(captured.source.lines.len() as i64),
    ];
    for (ordinal, line) in captured.source.lines.iter().enumerate() {
        values.push(json!(format!("{id}:line:{ordinal}")));
        values.push(json!(id));
        values.push(json!(actor.company_id));
        values.push(json!(line.invoice_id));
        values.push(json!(line.invoice_version));
        values.push(json!(line.line_revision));
        values.push(json!(line.source_line_id));
        values.push(json!(line.description));
        values.push(json!(line.category));
        values.push(json!(line.contract_ref));
        values.push(json!(line.contract_total_minor));
        values.push(json!(line.allocated_gross_minor));
        values.push(json!(line.prior_paid_gross_minor));
        values.push(json!(line.original_income_minor));
        values.push(json!(line.income_minor));
        values.push(json!(line.prior_withheld_minor));
        values.push(json!(line.rate_bps));
        values.push(json!(line.tax_minor));
        values.push(json!(line.source_json));
        values.push(json!(ordinal as i64));
        values.push(json!(now));
    }
    let result = WithholdingPrepareResult {
        id: id.clone(),
        status: "draft".to_owned(),
        version: 1,
        income_minor: captured.income_minor,
        tax_minor: captured.tax_minor,
        net_bank_minor: num(&payment, "amount_minor")? - captured.tax_minor,
    };
    commit_kind(
        c,
        actor,
        ASSESSMENT_INSERT_KIND,
        values,
        command,
        now,
        operation,
        &id,
        1,
        &request_hash,
        &result,
    )
    .await
}

fn source_input_from_stored(
    stored: &Value,
    expected_version: i64,
    classification_evidence: &str,
) -> WithholdingPrepareInput {
    let allocations = stored
        .get("allocations")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .map(|row| WithholdingAllocationInput {
                    invoice_id: opt_text(row, "invoiceId").unwrap_or_default(),
                    amount: opt_text(row, "amount").unwrap_or_default(),
                })
                .collect()
        })
        .unwrap_or_default();
    let lines = stored
        .get("lines")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .map(|row| WithholdingLineInput {
                    invoice_id: opt_text(row, "invoiceId").unwrap_or_default(),
                    source_line_id: opt_text(row, "sourceLineId").unwrap_or_default(),
                    category: opt_text(row, "category").unwrap_or_default(),
                    contract_ref: opt_text(row, "contractRef").unwrap_or_default(),
                    contract_total: minor_to_decimal(
                        row.get("contractTotalMinor")
                            .and_then(Value::as_i64)
                            .unwrap_or(0),
                    ),
                })
                .collect()
        })
        .unwrap_or_default();
    WithholdingPrepareInput {
        expected_version,
        payer_identity_id: opt_text(stored, "payerIdentityId").unwrap_or_default(),
        payee_identity_id: opt_text(stored, "payeeIdentityId").unwrap_or_default(),
        liability_account_id: opt_text(stored, "liabilityAccountId").unwrap_or_default(),
        filing_mode: Some("ordinary".to_owned()),
        rule_pack_version: super::finance_tax_identity_command::THAI_TAX_PACK_VERSION.to_owned(),
        classification_evidence: classification_evidence.to_owned(),
        allocations,
        lines,
    }
}

pub struct DecideWithholding<'a, 'p> {
    pub actor: &'a WithholdingCommandActor,
    pub facts: &'a WithholdingCommandFacts,
    pub command: &'a CommandKey,
    pub id: &'a str,
    pub input: &'a WithholdingDecisionInput,
    pub now: i64,
    pub ports: &'a WithholdingPorts<'p>,
}

/// Decide (approve/reject/cancel) one withholding assessment.
pub async fn decide_withholding_assessment(
    c: &mut PgConnection,
    req: DecideWithholding<'_, '_>,
) -> Result<WithholdingDecisionResult, Error> {
    let DecideWithholding {
        actor, facts, command, id, input, now, ports,
    } = req;
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    let prepared = validate_withholding_decision(input).map_err(Error::from)?;
    authorize_tax(
        actor,
        facts,
        if prepared.action == "cancel" {
            "finance.write"
        } else {
            "finance.approve"
        },
    )?;
    let operation = format!("finance.withholding.{}", prepared.action);
    let request_hash = fingerprint(actor, &operation, id, &decision_input_json(&prepared));
    if let Some(previous) =
        replay::<WithholdingDecisionResult>(c, command, &operation, &request_hash).await?
    {
        return Ok(previous);
    }
    let rows = json_rows(
        c,
        RD_WITHHOLDING_ASSESSMENT_ROW,
        &[json!(id), json!(actor.company_id)],
    )
    .await?;
    let Some(assessment) = rows.into_iter().next() else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "WITHHOLDING_NOT_FOUND",
            "The Company withholding assessment was not found.",
        )
        .into());
    };
    if opt_text(&assessment, "status").as_deref() != Some("draft")
        || num(&assessment, "version").ok() != Some(prepared.expected_version)
    {
        return Err(conflict(
            "WITHHOLDING_CHANGED",
            "Refresh the current pending assessment.",
        ));
    }
    let preparer = opt_text(&assessment, "prepared_by");
    let same = same_person(actor, preparer.as_deref());
    if (prepared.action == "cancel" && !same) || (prepared.action != "cancel" && same) {
        return Err(forbidden(
            "INDEPENDENT_TAX_REVIEW_REQUIRED",
            "Only the preparer may cancel; a different Finance approver must review the tax classification.",
        ));
    }
    if !guard_ok(
        c,
        FINANCE_GUARD_WITHHOLDING_ASSESSMENT_DRAFT,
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
    let status = match prepared.action.as_str() {
        "approve" => "approved",
        "reject" => "rejected",
        _ => "cancelled",
    };
    let mut captured: Option<CapturedWithholding> = None;
    let mut approval_payment: Option<(String, i64)> = None;
    if prepared.action == "approve" {
        let payment_id = text_of(&assessment, "payment_id")?;
        let Some(payment) = payment_row(c, actor, &payment_id).await? else {
            return Err(conflict(
                "WITHHOLDING_PAYMENT_CHANGED",
                "Prepare a new assessment against the current payment draft.",
            ));
        };
        let payment_version = num(&payment, "version")?;
        if opt_text(&payment, "status").as_deref() != Some("draft")
            || payment_version != num(&assessment, "payment_version")?
        {
            return Err(conflict(
                "WITHHOLDING_PAYMENT_CHANGED",
                "Prepare a new assessment against the current payment draft.",
            ));
        }
        let stored_raw = text_of(&assessment, "source_snapshot_json")?;
        let stored: Value = serde_json::from_str(&stored_raw).map_err(|_| unavailable())?;
        let evidence = opt_text(&assessment, "classification_evidence").unwrap_or_default();
        let recapture_input = source_input_from_stored(&stored, payment_version, &evidence);
        let current = capture_withholding(c, actor, &payment, &recapture_input).await?;
        let expected_fp = text_of(&assessment, "source_fingerprint")?;
        if sha256_hex(&withholding_source_json(&current.source)) != expected_fp
            || sha256_hex(&stored_raw) != expected_fp
        {
            return Err(conflict(
                "WITHHOLDING_SOURCE_CHANGED",
                "An invoice, reviewed legal identity or ledger changed; cancel and prepare a current assessment.",
            ));
        }
        approval_payment = Some((payment_id, payment_version));
        captured = Some(current);
    }
    let (kind, mut values) =
        if let (Some(current), Some((pay_id, _))) = (&captured, &approval_payment) {
            captured_guards_ok(c, actor, ports, command, current).await?;
            let thai_actor = thai_actor_of(actor);
            identity_guards_ok(c, &thai_actor, &current.payer, &current.payee)
                .await
                .map_err(|_| unavailable())?;
            if !guard_ok(
                c,
                FINANCE_GUARD_WITHHOLDING_PAYMENT_DRAFT,
                &[
                    json!(pay_id),
                    json!(actor.company_id),
                    json!(approval_payment.as_ref().map(|(_, v)| *v).unwrap_or(0)),
                ],
            )
            .await?
            {
                return Err(unavailable());
            }
            (
                ASSESSMENT_APPROVE_KIND,
                vec![
                    json!(id),
                    json!(num(&assessment, "tax_minor")?),
                    json!(now),
                    json!(pay_id.clone()),
                ],
            )
        } else {
            (ASSESSMENT_DECISION_KIND, Vec::new())
        };
    values.extend([
        json!(status),
        json!(actor.user_id),
        json!(prepared.reason),
        json!(now),
        json!(now),
        json!(id),
    ]);
    let result = WithholdingDecisionResult {
        id: id.to_owned(),
        status: status.to_owned(),
        version: prepared.expected_version + 1,
    };
    commit_kind(
        c,
        actor,
        kind,
        values,
        command,
        now,
        &operation,
        id,
        prepared.expected_version + 1,
        &request_hash,
        &result,
    )
    .await
}

/// One monthly source row (`SourceRow`).
#[derive(Clone, Debug)]
pub struct WithholdingMonthSourceRow {
    pub assessment_id: String,
    pub assessment_version: i64,
    pub payment_id: String,
    pub payment_version: i64,
    pub payment_date: String,
    pub payment_journal_id: String,
    pub liability_account_id: String,
    pub chart_id: String,
    pub tax_minor: i64,
    pub income_minor: i64,
    pub source_fingerprint: String,
    pub document_id: String,
    pub document_number: String,
    pub document_sha256: String,
    pub payer_json: String,
    pub payee_json: String,
    pub items_json: String,
    pub already_remitted: bool,
}

/// The monthly workpaper source (`Source`).
#[derive(Clone, Debug)]
pub struct WithholdingMonthSource {
    pub month: String,
    pub form_kind: String,
    pub sources: Vec<WithholdingMonthSourceRow>,
    pub tax_minor: i64,
    pub monthly_tax_minor: i64,
    pub chart_id: String,
}

fn month_source_row_json(row: &WithholdingMonthSourceRow) -> String {
    format!(
        "{{\"assessmentId\":{},\"assessmentVersion\":{},\"paymentId\":{},\"paymentVersion\":{},\"paymentDate\":{},\"paymentJournalId\":{},\"liabilityAccountId\":{},\"chartId\":{},\"taxMinor\":{},\"incomeMinor\":{},\"sourceFingerprint\":{},\"documentId\":{},\"documentNumber\":{},\"documentSha256\":{},\"payer\":{},\"payee\":{},\"items\":{},\"alreadyRemitted\":{}}}",
        json_string(&row.assessment_id),
        row.assessment_version,
        json_string(&row.payment_id),
        row.payment_version,
        json_string(&row.payment_date),
        json_string(&row.payment_journal_id),
        json_string(&row.liability_account_id),
        json_string(&row.chart_id),
        row.tax_minor,
        row.income_minor,
        json_string(&row.source_fingerprint),
        json_string(&row.document_id),
        json_string(&row.document_number),
        json_string(&row.document_sha256),
        row.payer_json,
        row.payee_json,
        row.items_json,
        row.already_remitted,
    )
}

fn month_source_json(actor: &WithholdingCommandActor, source: &WithholdingMonthSource) -> String {
    let rows: Vec<String> = source.sources.iter().map(month_source_row_json).collect();
    format!(
        "{{\"schema\":\"finance.withholding.month.v1\",\"companyId\":{},\"month\":{},\"formKind\":{},\"sources\":[{}],\"taxMinor\":{},\"monthlyTaxMinor\":{},\"chartId\":{},\"certified\":false,\"filingAdapter\":\"manual_review_workpaper\"}}",
        json_string(&actor.company_id),
        json_string(&source.month),
        json_string(&source.form_kind),
        rows.join(","),
        source.tax_minor,
        source.monthly_tax_minor,
        json_string(&source.chart_id),
    )
}

/// Retained `exportCsv` workpaper rendering.
fn month_export_csv(source: &WithholdingMonthSource) -> String {
    fn cell(value: &str) -> String {
        format!("\"{}\"", value.replace('"', "\"\""))
    }
    let mut lines = vec![
        "adapter,form,month,certificate,payment_date,payer_tax_id,payer_branch,payee_name,payee_tax_id,payee_branch,income_category,income_thb,tax_thb,certificate_sha256,prior_remittance".to_owned(),
    ];
    for row in &source.sources {
        let payer: Value = serde_json::from_str(&row.payer_json).unwrap_or(Value::Null);
        let payee: Value = serde_json::from_str(&row.payee_json).unwrap_or(Value::Null);
        let items: Vec<Value> = serde_json::from_str(&row.items_json)
            .ok()
            .and_then(|value: Value| value.as_array().cloned())
            .unwrap_or_default();
        for item in &items {
            let text = |value: Option<&Value>| {
                value
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned)
                    .unwrap_or_default()
            };
            lines.push(
                [
                    "manual_review_workpaper".to_owned(),
                    source.form_kind.clone(),
                    source.month.clone(),
                    row.document_number.clone(),
                    row.payment_date.clone(),
                    text(payer.get("tax_id")),
                    text(payer.get("branch_code")),
                    text(payee.get("legal_name")),
                    text(payee.get("tax_id")),
                    text(payee.get("branch_code")),
                    text(item.get("category")),
                    minor_to_decimal(item.get("incomeMinor").and_then(Value::as_i64).unwrap_or(0)),
                    minor_to_decimal(item.get("taxMinor").and_then(Value::as_i64).unwrap_or(0)),
                    row.document_sha256.clone(),
                    if row.already_remitted {
                        "confirmed".to_owned()
                    } else {
                        "new".to_owned()
                    },
                ]
                .iter()
                .map(|value| cell(value))
                .collect::<Vec<_>>()
                .join(","),
            );
        }
    }
    lines.join("\n")
}

/// Retained monthly source capture.
async fn capture_month(
    c: &mut PgConnection,
    actor: &WithholdingCommandActor,
    month: &str,
    form_kind: &str,
) -> Result<WithholdingMonthSource, Error> {
    let rows = json_rows(
        c,
        RD_WITHHOLDING_MONTHLY_ROWS,
        &[json!(actor.company_id), json!(month), json!(form_kind)],
    )
    .await?;
    let mut sources: Vec<WithholdingMonthSourceRow> = Vec::new();
    for row in &rows {
        let original_raw = text_of(row, "source_snapshot_json")?;
        let original: Value = serde_json::from_str(&original_raw).map_err(|_| unavailable())?;
        let document_id = text_of(row, "document_id").unwrap_or_default();
        let documents = json_rows(
            c,
            RD_WITHHOLDING_REMIT_DOCUMENT,
            &[json!(document_id), json!(actor.company_id)],
        )
        .await?;
        let Some(document) = documents.into_iter().next() else {
            return Err(conflict(
                "WITHHOLDING_CERTIFICATE_MISSING",
                "Every actual withheld payment needs its current retained certificate before monthly review.",
            ));
        };
        let snapshot_raw = text_of(&document, "snapshot_json")?;
        let snapshot: Value = serde_json::from_str(&snapshot_raw).map_err(|_| unavailable())?;
        let tax_minor = num(row, "tax_minor")?;
        let journal_rows = json_rows(
            c,
            RD_WITHHOLDING_REMIT_JOURNAL_VALUE,
            &[
                row.get("journal_id").cloned().unwrap_or(Value::Null),
                json!(opt_text(&original, "liabilityAccountId")),
            ],
        )
        .await?;
        let posted = journal_rows
            .first()
            .and_then(|value| value.get("value").cloned())
            .and_then(|value| match value {
                Value::Number(number) => number.as_i64(),
                Value::String(text) => text.parse().ok(),
                _ => None,
            })
            .unwrap_or(i64::MIN);
        if posted != tax_minor
            || snapshot.get("taxMinor").and_then(Value::as_i64) != Some(tax_minor)
            || snapshot
                .get("source")
                .and_then(|source| opt_text(source, "assessmentId"))
                != opt_text(row, "id")
        {
            return Err(conflict(
                "WITHHOLDING_LIABILITY_CHANGED",
                "The actual payment liability and retained tax certificate must reconcile exactly.",
            ));
        }
        let mut payer = snapshot.get("payer").cloned().unwrap_or(Value::Null);
        if let Some(object) = payer.as_object_mut() {
            object.insert("signature_data_uri".to_owned(), Value::Null);
        }
        sources.push(WithholdingMonthSourceRow {
            assessment_id: text_of(row, "id")?,
            assessment_version: num(row, "version")?,
            payment_id: text_of(row, "payment_id")?,
            payment_version: num(row, "payment_version")?,
            payment_date: text_of(row, "confirmed_date")?,
            payment_journal_id: text_of(row, "journal_id")?,
            liability_account_id: opt_text(&original, "liabilityAccountId").unwrap_or_default(),
            chart_id: opt_text(&original, "chartId").unwrap_or_default(),
            tax_minor,
            income_minor: num(row, "income_minor")?,
            source_fingerprint: text_of(row, "source_fingerprint")?,
            document_id,
            document_number: text_of(&document, "document_number")?,
            document_sha256: text_of(&document, "export_sha256")?,
            payer_json: payer.to_string(),
            payee_json: snapshot
                .get("payee")
                .map(Value::to_string)
                .unwrap_or_else(|| "null".to_owned()),
            items_json: snapshot
                .get("items")
                .map(Value::to_string)
                .unwrap_or_else(|| "null".to_owned()),
            already_remitted: matches!(row.get("already_remitted"), Some(Value::Bool(true))),
        });
    }
    let charts: std::collections::BTreeSet<String> =
        sources.iter().map(|row| row.chart_id.clone()).collect();
    if sources.is_empty() || charts.len() != 1 {
        return Err(conflict(
            "WITHHOLDING_MONTH_NOT_READY",
            "Review a nonempty ordinary monthly source set on one statutory THB chart.",
        ));
    }
    let tax_minor: i64 = sources
        .iter()
        .filter(|row| !row.already_remitted)
        .map(|row| row.tax_minor)
        .sum();
    let monthly_tax_minor: i64 = sources.iter().map(|row| row.tax_minor).sum();
    if tax_minor <= 0 {
        return Err(conflict(
            "WITHHOLDING_MONTH_ALREADY_REMITTED",
            "Every current monthly tax source has already been remitted; no duplicate payment is due.",
        ));
    }
    Ok(WithholdingMonthSource {
        month: month.to_owned(),
        form_kind: form_kind.to_owned(),
        chart_id: sources[0].chart_id.clone(),
        sources,
        tax_minor,
        monthly_tax_minor,
    })
}

async fn source_guards_ok(
    c: &mut PgConnection,
    actor: &WithholdingCommandActor,
    source: &WithholdingMonthSource,
) -> Result<(), Error> {
    if !guard_ok(
        c,
        FINANCE_GUARD_WITHHOLDING_SOURCE_COUNT,
        &[
            json!(actor.company_id),
            json!(source.month),
            json!(source.form_kind),
            json!(source.sources.len() as i64),
        ],
    )
    .await?
    {
        return Err(unavailable());
    }
    for row in &source.sources {
        if !guard_ok(
            c,
            FINANCE_GUARD_WITHHOLDING_ASSESSMENT_SOURCE,
            &[
                json!(row.assessment_id),
                json!(actor.company_id),
                json!(row.assessment_version),
                json!(row.source_fingerprint),
                json!(row.tax_minor),
                json!(row.payment_id),
                json!(row.payment_version),
                json!(row.payment_journal_id),
            ],
        )
        .await?
            || !guard_ok(
                c,
                FINANCE_GUARD_WITHHOLDING_SOURCE_DOCUMENT,
                &[json!(row.document_id), json!(row.document_sha256)],
            )
            .await?
            || !guard_ok(
                c,
                FINANCE_GUARD_WITHHOLDING_REMITTED_BIT,
                &[json!(row.assessment_id), json!(row.already_remitted as i64)],
            )
            .await?
        {
            return Err(unavailable());
        }
    }
    Ok(())
}

async fn package_row(
    c: &mut PgConnection,
    actor: &WithholdingCommandActor,
    id: &str,
) -> Result<Option<Value>, Error> {
    let rows = json_rows(
        c,
        RD_WITHHOLDING_REMIT_PACKAGE,
        &[json!(id), json!(actor.company_id)],
    )
    .await?;
    Ok(rows.into_iter().next())
}

async fn fresh_month_source(
    c: &mut PgConnection,
    actor: &WithholdingCommandActor,
    pack: &Value,
) -> Result<WithholdingMonthSource, Error> {
    let source = capture_month(
        c,
        actor,
        &text_of(pack, "month")?,
        &text_of(pack, "form_kind")?,
    )
    .await?;
    if sha256_hex(&month_source_json(actor, &source)) != text_of(pack, "source_fingerprint")? {
        return Err(conflict(
            "WITHHOLDING_PACKAGE_STALE",
            "Payment, retained certificate or remittance evidence changed after preparation. Cancel the pending workpaper and prepare a fresh edition.",
        ));
    }
    Ok(source)
}

/// Prepare one monthly withholding workpaper draft.
pub async fn prepare_withholding_package(
    c: &mut PgConnection,
    actor: &WithholdingCommandActor,
    facts: &WithholdingCommandFacts,
    command: &CommandKey,
    input: &WithholdingPackageInput,
    now: i64,
) -> Result<WithholdingPackageResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_tax(actor, facts, "finance.write")?;
    let prepared = validate_withholding_package(input).map_err(Error::from)?;
    let id = format!("withholding-month-{}", command.as_str());
    let operation = "finance.withholding.month.prepare";
    let request_hash = fingerprint(actor, operation, &id, &package_input_json(&prepared));
    if let Some(previous) =
        replay::<WithholdingPackageResult>(c, command, operation, &request_hash).await?
    {
        return Ok(previous);
    }
    let source = capture_month(c, actor, &prepared.month, &prepared.form_kind).await?;
    let csv = month_export_csv(&source);
    let checksum = sha256_hex(&csv);
    let prior_rows = json_rows(
        c,
        RD_WITHHOLDING_REMIT_PACKAGE_EDITION,
        &[
            json!(actor.company_id),
            json!(prepared.month),
            json!(prepared.form_kind),
        ],
    )
    .await?;
    let prior = prior_rows.into_iter().next();
    let edition = prior
        .as_ref()
        .and_then(|row| num(row, "edition").ok())
        .unwrap_or(0)
        + 1;
    exec_lock(
        c,
        FINANCE_LOCK_ADVISORY_XACT_HASHED,
        &month_lock_key(&actor.company_id, &prepared.month, &prepared.form_kind),
    )
    .await?;
    if !guard_ok(
        c,
        FINANCE_GUARD_WITHHOLDING_PACKAGE_PENDING,
        &[
            json!(actor.company_id),
            json!(prepared.month),
            json!(prepared.form_kind),
        ],
    )
    .await?
    {
        return Err(unavailable());
    }
    source_guards_ok(c, actor, &source).await?;
    let source_json = month_source_json(actor, &source);
    let result = WithholdingPackageResult {
        id: id.clone(),
        status: "draft".to_owned(),
        version: 1,
        tax_minor: source.tax_minor,
        monthly_tax_minor: source.monthly_tax_minor,
        edition,
    };
    commit_kind(
        c,
        actor,
        PACKAGE_INSERT_KIND,
        vec![
            json!(id),
            json!(actor.company_id),
            json!(prepared.month),
            json!(prepared.form_kind),
            json!(prior.and_then(|row| opt_text(&row, "id"))),
            json!(edition),
            json!(source.tax_minor),
            json!(source.monthly_tax_minor),
            json!(source.chart_id),
            json!(sha256_hex(&source_json)),
            json!(source_json),
            json!(csv),
            json!(checksum),
            json!(actor.user_id),
            json!(prepared.reason),
            json!(command.as_str()),
            json!(now),
            json!(now),
        ],
        command,
        now,
        operation,
        &id,
        1,
        &request_hash,
        &result,
    )
    .await
}

/// Decide (approve/reject/cancel) one monthly workpaper.
pub async fn decide_withholding_package(
    c: &mut PgConnection,
    actor: &WithholdingCommandActor,
    facts: &WithholdingCommandFacts,
    command: &CommandKey,
    id: &str,
    input: &WithholdingPackageDecisionInput,
    now: i64,
) -> Result<WithholdingPackageDecisionResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    let prepared = validate_withholding_package_decision(input).map_err(Error::from)?;
    authorize_tax(
        actor,
        facts,
        if prepared.action == "cancel" {
            "finance.write"
        } else {
            "finance.approve"
        },
    )?;
    let operation = format!("finance.withholding.month.{}", prepared.action);
    let request_hash = fingerprint(
        actor,
        &operation,
        id,
        &package_decision_input_json(&prepared),
    );
    if let Some(previous) =
        replay::<WithholdingPackageDecisionResult>(c, command, &operation, &request_hash).await?
    {
        return Ok(previous);
    }
    let Some(pack) = package_row(c, actor, id).await? else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "WITHHOLDING_PACKAGE_NOT_FOUND",
            "The Company monthly withholding workpaper was not found.",
        )
        .into());
    };
    if opt_text(&pack, "status").as_deref() != Some("draft")
        || num(&pack, "version").ok() != Some(prepared.expected_version)
    {
        return Err(conflict(
            "WITHHOLDING_PACKAGE_CHANGED",
            "Reload the current pending monthly workpaper.",
        ));
    }
    let preparer = opt_text(&pack, "prepared_by");
    let same = same_person(actor, preparer.as_deref());
    if (prepared.action == "cancel" && !same) || (prepared.action != "cancel" && same) {
        return Err(forbidden(
            "INDEPENDENT_TAX_REVIEW_REQUIRED",
            "Only the preparer cancels its draft; a different Finance reviewer approves the monthly sources.",
        ));
    }
    exec_lock(
        c,
        FINANCE_LOCK_ADVISORY_XACT_HASHED,
        &month_lock_key(
            &actor.company_id,
            &text_of(&pack, "month")?,
            &text_of(&pack, "form_kind")?,
        ),
    )
    .await?;
    if !guard_ok(
        c,
        FINANCE_GUARD_WITHHOLDING_PACKAGE_DRAFT_VERSION,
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
    if prepared.action == "approve" {
        let source = fresh_month_source(c, actor, &pack).await?;
        source_guards_ok(c, actor, &source).await?;
    }
    let status = match prepared.action.as_str() {
        "approve" => "approved",
        "cancel" => "cancelled",
        _ => "rejected",
    };
    let result = WithholdingPackageDecisionResult {
        id: id.to_owned(),
        status: status.to_owned(),
        version: prepared.expected_version + 1,
    };
    commit_kind(
        c,
        actor,
        PACKAGE_DECISION_KIND,
        vec![
            json!(status),
            json!(if prepared.action == "cancel" {
                None
            } else {
                Some(actor.user_id.clone())
            }),
            json!(prepared.reason),
            json!(now),
            json!(now),
            json!(id),
        ],
        command,
        now,
        &operation,
        id,
        prepared.expected_version + 1,
        &request_hash,
        &result,
    )
    .await
}

struct BankEvidence {
    row: Value,
    period_id: String,
}

/// Retained monthly `bankEvidence` checks.
#[allow(clippy::too_many_arguments)]
async fn bank_evidence(
    c: &mut PgConnection,
    actor: &WithholdingCommandActor,
    bank_transaction_id: &str,
    bank_version: i64,
    bank_reference: &str,
    amount: i64,
    chart_id: &str,
    earliest: &str,
    bank_account_id: Option<&str>,
) -> Result<BankEvidence, Error> {
    let rows = json_rows(
        c,
        RD_WITHHOLDING_REMIT_BANK_TXN,
        &[json!(bank_transaction_id), json!(actor.company_id)],
    )
    .await?;
    let Some(row) = rows.into_iter().next() else {
        return Err(invalid(
            "BANK_EVIDENCE_MISMATCH",
            "Use the exact current THB tax bank movement, account, amount, reference and date.",
        ));
    };
    let ok = num(&row, "version").ok() == Some(bank_version)
        && matches!(
            opt_text(&row, "match_status").as_deref(),
            Some("unmatched" | "proposed")
        )
        && num(&row, "amount_minor").ok() == Some(amount)
        && opt_text(&row, "external_id").as_deref() == Some(bank_reference)
        && opt_text(&row, "currency").as_deref() == Some("THB")
        && opt_text(&row, "base_currency").as_deref() == Some("THB")
        && opt_text(&row, "control_kind").as_deref() == Some("bank")
        && opt_text(&row, "account_status").as_deref() == Some("active")
        && opt_text(&row, "chart_id").as_deref() == Some(chart_id)
        && text_of(&row, "transaction_date")?.as_str() >= earliest
        && bank_account_id
            .is_none_or(|account| opt_text(&row, "bank_account").as_deref() == Some(account));
    if !ok {
        return Err(invalid(
            "BANK_EVIDENCE_MISMATCH",
            "Use the exact current THB tax bank movement, account, amount, reference and date.",
        ));
    }
    let date = text_of(&row, "transaction_date")?;
    let periods = json_rows(
        c,
        super::native_finance_read_sql::RD_OPEN_PERIOD_IDS,
        &[json!(actor.company_id), json!(date), json!(date)],
    )
    .await?;
    if periods.len() != 1 {
        return Err(conflict(
            "WITHHOLDING_REMITTANCE_PERIOD_REQUIRED",
            "One open accounting period must contain the actual tax bank date.",
        ));
    }
    Ok(BankEvidence {
        period_id: text_of(&periods[0], "id")?,
        row,
    })
}

async fn bank_guards_ok(
    c: &mut PgConnection,
    actor: &WithholdingCommandActor,
    evidence: &BankEvidence,
    bank_transaction_id: &str,
    bank_version: i64,
    bank_reference: &str,
    amount: i64,
) -> Result<(), Error> {
    if !guard_ok(
        c,
        FINANCE_GUARD_WITHHOLDING_BANK_MATCH,
        &[
            json!(bank_transaction_id),
            json!(actor.company_id),
            json!(bank_version),
            json!(amount),
            json!(bank_reference),
            json!(text_of(&evidence.row, "bank_account")?),
        ],
    )
    .await?
        || !guard_ok(
            c,
            FINANCE_GUARD_WITHHOLDING_BANK_ACCOUNT_ACTIVE,
            &[
                json!(text_of(&evidence.row, "bank_account")?),
                json!(actor.company_id),
                json!(num(&evidence.row, "account_version")?),
            ],
        )
        .await?
    {
        return Err(unavailable());
    }
    Ok(())
}

/// Remit one approved monthly package through the confirmed
/// manual bank movement.
pub async fn remit_withholding_package(
    c: &mut PgConnection,
    actor: &WithholdingCommandActor,
    facts: &WithholdingCommandFacts,
    command: &CommandKey,
    id: &str,
    input: &WithholdingRemitInput,
    now: i64,
) -> Result<WithholdingRemitResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_tax(actor, facts, "finance.pay")?;
    let prepared = validate_withholding_remit(input).map_err(Error::from)?;
    let operation = "finance.withholding.month.remit";
    let request_hash = fingerprint(actor, operation, id, &remit_input_json(&prepared));
    if let Some(previous) =
        replay::<WithholdingRemitResult>(c, command, operation, &request_hash).await?
    {
        return Ok(previous);
    }
    let Some(pack) = package_row(c, actor, id).await? else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "WITHHOLDING_PACKAGE_NOT_FOUND",
            "The Company monthly withholding workpaper was not found.",
        )
        .into());
    };
    if opt_text(&pack, "status").as_deref() != Some("approved")
        || num(&pack, "version").ok() != Some(prepared.expected_version)
    {
        return Err(conflict(
            "WITHHOLDING_PACKAGE_CHANGED",
            "Reload the independently approved monthly workpaper.",
        ));
    }
    if same_person(actor, opt_text(&pack, "prepared_by").as_deref())
        || same_person(actor, opt_text(&pack, "reviewed_by").as_deref())
    {
        return Err(forbidden(
            "INDEPENDENT_PAYER_REQUIRED",
            "A third Treasury person must match the tax remittance bank result.",
        ));
    }
    let source = fresh_month_source(c, actor, &pack).await?;
    let due: Vec<&WithholdingMonthSourceRow> = source
        .sources
        .iter()
        .filter(|row| !row.already_remitted)
        .collect();
    let mut liabilities: Vec<(String, i64)> = Vec::new();
    for row in &due {
        if let Some(entry) = liabilities
            .iter_mut()
            .find(|(account, _)| *account == row.liability_account_id)
        {
            entry.1 += row.tax_minor;
        } else {
            liabilities.push((row.liability_account_id.clone(), row.tax_minor));
        }
    }
    let earliest = due
        .iter()
        .map(|row| row.payment_date.clone())
        .max()
        .unwrap_or_else(|| format!("{}-01", text_of(&pack, "month").unwrap_or_default()));
    let evidence = bank_evidence(
        c,
        actor,
        &prepared.bank_transaction_id,
        prepared.bank_version,
        &prepared.bank_reference,
        -source.tax_minor,
        &source.chart_id,
        &earliest,
        Some(&prepared.bank_account_id),
    )
    .await?;
    let remittance_id = format!("withholding-remit-{}", command.as_str());
    let entry_date = text_of(&evidence.row, "transaction_date")?;
    let mut journal_lines: Vec<JournalLineInput> = liabilities
        .iter()
        .map(|(account, total)| JournalLineInput {
            account_id: account.clone(),
            description: Some("Ordinary supplier withholding liability remitted".to_owned()),
            debit: minor_to_decimal(*total),
            credit: "0".to_owned(),
            dimensions: None,
        })
        .collect();
    journal_lines.push(JournalLineInput {
        account_id: prepared.bank_account_id.clone(),
        description: Some("Confirmed manual tax bank debit".to_owned()),
        debit: "0".to_owned(),
        credit: minor_to_decimal(source.tax_minor),
        dimensions: None,
    });
    let journal_id = persist_journal(
        c,
        actor,
        JournalDraft {
            chart_id: source.chart_id.clone(),
            period_id: evidence.period_id.clone(),
            entry_date: entry_date.clone(),
            currency: "THB".to_owned(),
            fx_rate: None,
            is_opening: false,
            memo: format!(
                "Manual {} monthly withholding remittance · {}",
                text_of(&pack, "form_kind")?,
                text_of(&pack, "month")?
            ),
            source_type: "withholding_remittance".to_owned(),
            source_id: Some(remittance_id.clone()),
            lines: journal_lines,
        },
        &format!("{}-journal", command.as_str()),
        now,
    )
    .await?;
    persist_money(
        c,
        actor,
        MoneySnapshotInput {
            source_type: "finance_withholding_remittance".to_owned(),
            source_id: remittance_id.clone(),
            amount_kind: "paid".to_owned(),
            transaction_date: entry_date.clone(),
            currency: "THB".to_owned(),
            currency_scale: Some(2),
            amount_units: source.tax_minor,
        },
        now,
    )
    .await?;
    exec_lock(
        c,
        FINANCE_LOCK_ADVISORY_XACT_HASHED,
        &month_lock_key(
            &actor.company_id,
            &text_of(&pack, "month")?,
            &text_of(&pack, "form_kind")?,
        ),
    )
    .await?;
    exec_lock(c, FINANCE_LOCK_WITHHOLDING_PACKAGES_ROWU, id).await?;
    for row in &due {
        exec_lock(
            c,
            FINANCE_LOCK_WITHHOLDING_ASSESSMENTS_ROWU,
            &row.assessment_id,
        )
        .await?;
    }
    if !guard_ok(
        c,
        FINANCE_GUARD_WITHHOLDING_PACKAGE_APPROVED_VERSION,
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
    source_guards_ok(c, actor, &source).await?;
    bank_guards_ok(
        c,
        actor,
        &evidence,
        &prepared.bank_transaction_id,
        prepared.bank_version,
        &prepared.bank_reference,
        -source.tax_minor,
    )
    .await?;
    let company = CompanyId::new(actor.company_id.clone()).map_err(|_| unavailable())?;
    let liabilities_json = liabilities
        .iter()
        .map(|(account, total)| format!("{}:{}", json_string(account), total))
        .collect::<Vec<_>>()
        .join(",");
    let remittance = wh_remittance_insert_statement(
        c,
        &company,
        &stmt_input(vec![
            json!(remittance_id),
            json!(actor.company_id),
            json!(id),
            json!(source.tax_minor),
            json!(format!("{{{liabilities_json}}}")),
            json!(prepared.bank_account_id),
            json!(prepared.bank_transaction_id),
            json!(journal_id),
            json!(prepared.filing_channel),
            json!(prepared.filing_evidence),
            json!(prepared.bank_reference),
            json!(actor.user_id),
            json!(now),
        ])?,
    )
    .await
    .map_err(|_| unavailable())?;
    exec_built(c, remittance).await?;
    for row in &due {
        let item = wh_remittance_item_insert_statement(
            c,
            &company,
            &stmt_input(vec![
                json!(remittance_id),
                json!(row.assessment_id),
                json!(actor.company_id),
                json!(row.tax_minor),
            ])?,
        )
        .await
        .map_err(|_| unavailable())?;
        exec_built(c, item).await?;
    }
    let bank_match = wh_bank_match_statement(
        c,
        &company,
        &stmt_input(vec![
            json!(remittance_id),
            json!(prepared.bank_transaction_id),
        ])?,
    )
    .await
    .map_err(|_| unavailable())?;
    exec_built(c, bank_match).await?;
    let settle =
        wh_package_settle_statement(c, &company, &stmt_input(vec![json!(now), json!(id)])?)
            .await
            .map_err(|_| unavailable())?;
    exec_built(c, settle).await?;
    let result = WithholdingRemitResult {
        id: id.to_owned(),
        status: "settled".to_owned(),
        version: prepared.expected_version + 1,
        remittance_id: remittance_id.clone(),
        journal_id: journal_id.clone(),
        amount_minor: source.tax_minor,
    };
    commit_receipt(
        c,
        ReceiptCommit {
            actor,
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

/// Reverse one confirmed remittance on actual bank recovery.
pub async fn reverse_withholding_remittance(
    c: &mut PgConnection,
    actor: &WithholdingCommandActor,
    facts: &WithholdingCommandFacts,
    command: &CommandKey,
    id: &str,
    input: &WithholdingReverseInput,
    now: i64,
) -> Result<WithholdingReverseResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_tax(actor, facts, "finance.approve")?;
    let prepared = validate_withholding_reverse(input).map_err(Error::from)?;
    let operation = "finance.withholding.month.reverse";
    let request_hash = fingerprint(actor, operation, id, &reverse_input_json(&prepared));
    if let Some(previous) =
        replay::<WithholdingReverseResult>(c, command, operation, &request_hash).await?
    {
        return Ok(previous);
    }
    let rows = json_rows(
        c,
        RD_WITHHOLDING_REMIT_ROW,
        &[json!(id), json!(actor.company_id)],
    )
    .await?;
    let Some(remittance) = rows.into_iter().next() else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "WITHHOLDING_REMITTANCE_NOT_FOUND",
            "The Company tax remittance was not found.",
        )
        .into());
    };
    if opt_text(&remittance, "status").as_deref() != Some("confirmed")
        || num(&remittance, "version").ok() != Some(prepared.expected_version)
    {
        return Err(conflict(
            "WITHHOLDING_REMITTANCE_CHANGED",
            "Reload the confirmed remittance before recording actual recovery.",
        ));
    }
    if same_person(actor, opt_text(&remittance, "recorded_by").as_deref()) {
        return Err(forbidden(
            "INDEPENDENT_TAX_REVIEW_REQUIRED",
            "A different Finance reviewer records actual tax remittance recovery.",
        ));
    }
    let amount = num(&remittance, "amount_minor")?;
    let evidence = bank_evidence(
        c,
        actor,
        &prepared.bank_transaction_id,
        prepared.bank_version,
        &prepared.bank_reference,
        amount,
        &text_of(&remittance, "chart_id")?,
        &text_of(&remittance, "entry_date")?,
        Some(&text_of(&remittance, "bank_account_id")?),
    )
    .await?;
    let liabilities_raw = text_of(&remittance, "liability_accounts_json")?;
    let liabilities_value: Value =
        serde_json::from_str(&liabilities_raw).map_err(|_| unavailable())?;
    let liabilities: Vec<(String, i64)> = liabilities_value
        .as_object()
        .map(|object| {
            object
                .iter()
                .filter_map(|(account, total)| total.as_i64().map(|minor| (account.clone(), minor)))
                .collect()
        })
        .unwrap_or_default();
    let entry_date = text_of(&evidence.row, "transaction_date")?;
    let mut journal_lines = vec![JournalLineInput {
        account_id: text_of(&remittance, "bank_account_id")?,
        description: Some("Confirmed tax recovery bank credit".to_owned()),
        debit: minor_to_decimal(amount),
        credit: "0".to_owned(),
        dimensions: None,
    }];
    for (account, total) in &liabilities {
        journal_lines.push(JournalLineInput {
            account_id: account.clone(),
            description: Some("Restored original withholding liability".to_owned()),
            debit: "0".to_owned(),
            credit: minor_to_decimal(*total),
            dimensions: None,
        });
    }
    let journal_id = persist_journal(
        c,
        actor,
        JournalDraft {
            chart_id: text_of(&remittance, "chart_id")?,
            period_id: evidence.period_id.clone(),
            entry_date: entry_date.clone(),
            currency: "THB".to_owned(),
            fx_rate: None,
            is_opening: false,
            memo: format!(
                "Confirmed manual tax remittance recovery · {}",
                prepared.bank_reference
            ),
            source_type: "withholding_remittance_reversal".to_owned(),
            source_id: Some(id.to_owned()),
            lines: journal_lines,
        },
        &format!("{}-journal", command.as_str()),
        now,
    )
    .await?;
    // Retained `snapshotMoneyReversal` insert (money_snapshot_insert3).
    let original_rows = json_rows(
        c,
        RD_MONEY_REVERSAL_SOURCE,
        &[
            json!("finance_withholding_remittance"),
            json!(id),
            json!("paid"),
            json!(actor.company_id),
        ],
    )
    .await?;
    let Some(original) = original_rows.into_iter().next() else {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "MONEY_SOURCE_SNAPSHOT_NOT_FOUND",
            "The original money evidence is unavailable in this Company.",
        )
        .into());
    };
    exec_kind(
        c,
        "money_snapshot_insert3",
        vec![
            json!(actor.company_id),
            json!("finance_withholding_remittance_reversal"),
            json!(id),
            json!("returned"),
            json!(entry_date),
            json!(text_of(&original, "currency")?),
            json!(num(&original, "currency_scale")?),
            json!((-amount).to_string()),
            json!("0"),
            json!(opt_text(&original, "fx_rate_id")),
            json!(matches!(
                original.get("used_latest_fallback"),
                Some(Value::Bool(true))
            )),
            json!(now),
            json!("finance_withholding_remittance"),
            json!(id),
            json!("paid"),
        ],
    )
    .await?;
    exec_lock(
        c,
        FINANCE_LOCK_ADVISORY_XACT_HASHED,
        &month_lock_key(
            &actor.company_id,
            &text_of(&remittance, "month")?,
            &text_of(&remittance, "form_kind")?,
        ),
    )
    .await?;
    exec_lock(c, FINANCE_LOCK_WITHHOLDING_REMITTANCES_ROWU, id).await?;
    if !guard_ok(
        c,
        FINANCE_GUARD_WITHHOLDING_REMITTANCE_CONFIRMED_VERSION,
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
    bank_guards_ok(
        c,
        actor,
        &evidence,
        &prepared.bank_transaction_id,
        prepared.bank_version,
        &prepared.bank_reference,
        amount,
    )
    .await?;
    let company = CompanyId::new(actor.company_id.clone()).map_err(|_| unavailable())?;
    let reverse = wh_remittance_reverse_statement(
        c,
        &company,
        &stmt_input(vec![
            json!(prepared.bank_transaction_id),
            json!(journal_id),
            json!(prepared.recovery_evidence),
            json!(actor.user_id),
            json!(now),
            json!(id),
        ])?,
    )
    .await
    .map_err(|_| unavailable())?;
    exec_built(c, reverse).await?;
    let package_id = text_of(&remittance, "package_id")?;
    let package_reverse = wh_package_reverse_statement(
        c,
        &company,
        &stmt_input(vec![json!(now), json!(package_id)])?,
    )
    .await
    .map_err(|_| unavailable())?;
    exec_built(c, package_reverse).await?;
    let bank_match2 = wh_bank_match2_statement(
        c,
        &company,
        &stmt_input(vec![json!(id), json!(prepared.bank_transaction_id)])?,
    )
    .await
    .map_err(|_| unavailable())?;
    exec_built(c, bank_match2).await?;
    let result = WithholdingReverseResult {
        id: id.to_owned(),
        status: "reversed".to_owned(),
        version: prepared.expected_version + 1,
        journal_id,
        package_id,
    };
    commit_receipt(
        c,
        ReceiptCommit {
            actor,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn pack_version() -> String {
        super::super::finance_tax_identity_command::THAI_TAX_PACK_VERSION.to_owned()
    }

    #[test]
    fn portion_rounds_half_up() {
        assert_eq!(portion(1000, 1, 3), 333);
        assert_eq!(portion(1000, 2, 3), 667);
        assert_eq!(portion(999, 1, 2), 500);
    }

    #[test]
    fn validates_prepare_schema() {
        let input = WithholdingPrepareInput {
            expected_version: 1,
            payer_identity_id: "payer-1".to_owned(),
            payee_identity_id: "payee-1".to_owned(),
            liability_account_id: "liability-1".to_owned(),
            filing_mode: None,
            rule_pack_version: pack_version(),
            classification_evidence: "Reviewed contract CT-1 for services.".to_owned(),
            allocations: vec![WithholdingAllocationInput {
                invoice_id: "inv-1".to_owned(),
                amount: "1070.00".to_owned(),
            }],
            lines: vec![WithholdingLineInput {
                invoice_id: "inv-1".to_owned(),
                source_line_id: "line-1".to_owned(),
                category: "service".to_owned(),
                contract_ref: "CT-1".to_owned(),
                contract_total: "1000.00".to_owned(),
            }],
        };
        let prepared = validate_withholding_prepare(&input).unwrap();
        assert_eq!(prepared.filing_mode.as_deref(), Some("ordinary"));
        let mut bad = input.clone();
        bad.lines[0].category = "other".to_owned();
        assert!(validate_withholding_prepare(&bad).is_err());
        let mut bad = input;
        bad.rule_pack_version = "TH-WHT-2099".to_owned();
        assert!(validate_withholding_prepare(&bad).is_err());
    }

    #[test]
    fn validates_month_schemas() {
        let package = WithholdingPackageInput {
            month: "2026-09".to_owned(),
            form_kind: "PND53".to_owned(),
            reason: "Monthly supplier withholding workpaper.".to_owned(),
        };
        assert!(validate_withholding_package(&package).is_ok());
        let bad = WithholdingPackageInput {
            month: "2026-13".to_owned(),
            ..package.clone()
        };
        assert!(validate_withholding_package(&bad).is_err());
        let remit = WithholdingRemitInput {
            expected_version: 2,
            bank_account_id: "bank-1".to_owned(),
            bank_transaction_id: "txn-1".to_owned(),
            bank_version: 1,
            bank_reference: "REF-1".to_owned(),
            filing_channel: "manual".to_owned(),
            filing_evidence: "Revenue department receipt RD-1.".to_owned(),
        };
        assert!(validate_withholding_remit(&remit).is_ok());
        let mut bad = remit;
        bad.filing_channel = "api".to_owned();
        assert!(validate_withholding_remit(&bad).is_err());
    }

    #[test]
    fn csv_header_and_quoting() {
        let source = WithholdingMonthSource {
            month: "2026-09".to_owned(),
            form_kind: "PND53".to_owned(),
            sources: vec![WithholdingMonthSourceRow {
                assessment_id: "a1".to_owned(),
                assessment_version: 2,
                payment_id: "p1".to_owned(),
                payment_version: 1,
                payment_date: "2026-09-15".to_owned(),
                payment_journal_id: "j1".to_owned(),
                liability_account_id: "l1".to_owned(),
                chart_id: "c1".to_owned(),
                tax_minor: 3000,
                income_minor: 100000,
                source_fingerprint: "fp".to_owned(),
                document_id: "d1".to_owned(),
                document_number: "WHT-2026-000001".to_owned(),
                document_sha256: "sha".to_owned(),
                payer_json: "{\"tax_id\":\"0101\",\"branch_code\":\"00000\"}".to_owned(),
                payee_json:
                    "{\"legal_name\":\"Acme Co\",\"tax_id\":\"0202\",\"branch_code\":\"00000\"}"
                        .to_owned(),
                items_json: "[{\"category\":\"service\",\"incomeMinor\":100000,\"taxMinor\":3000}]"
                    .to_owned(),
                already_remitted: false,
            }],
            tax_minor: 3000,
            monthly_tax_minor: 3000,
            chart_id: "c1".to_owned(),
        };
        let csv = month_export_csv(&source);
        assert!(csv.starts_with("adapter,form,month,certificate,"));
        assert!(csv.contains("\"WHT-2026-000001\""));
        assert!(csv.contains("\"1000.00\",\"30.00\""));
    }

    #[test]
    fn receipt_values_match_admitted_statement_arity() {
        let values = receipt_values(
            "finance.withholding.prepare",
            "assessment-1",
            1,
            "fixture-a",
            123,
            "withholding-key-0001",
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
    fn fx_rate_unity_matches_db_bigint_projection() {
        let projected: Value = serde_json::from_str(r#"{"fx_rate_micros":1000000}"#).unwrap();
        assert!(fx_rate_unity(&projected));
        assert!(fx_rate_unity(&json!({"fx_rate_micros": 1000000})));
        assert!(fx_rate_unity(&json!({"fx_rate_micros": "1000000"})));
        assert!(fx_rate_unity(&json!({})));
    }

    #[test]
    fn fx_rate_unity_rejects_near_misses() {
        for value in [
            json!({"fx_rate_micros": 999999}),
            json!({"fx_rate_micros": 1000001}),
            json!({"fx_rate_micros": -1000000}),
            json!({"fx_rate_micros": 1000000.0}),
            json!({"fx_rate_micros": "1000000.0"}),
            json!({"fx_rate_micros": "01000000"}),
            json!({"fx_rate_micros": "+1000000"}),
            json!({"fx_rate_micros": " 1000000"}),
            json!({"fx_rate_micros": true}),
            json!({"fx_rate_micros": null}),
        ] {
            assert!(!fx_rate_unity(&value), "accepted {value}");
        }
        let huge: Value = serde_json::from_str(r#"{"fx_rate_micros":18446744073709551615}"#).unwrap();
        assert!(!fx_rate_unity(&huge));
        let scientific: Value = serde_json::from_str(r#"{"fx_rate_micros":1e6}"#).unwrap();
        assert!(!fx_rate_unity(&scientific));
    }

    #[test]
    fn withholding_requests_construct_from_public_fields() {
        let actor = WithholdingCommandActor {
            user_id: "fixture-a".to_owned(),
            assignment_id: "finance-fixture-a".to_owned(),
            role: "custom_finance_review".to_owned(),
            authority: None,
            iam: None,
            company_id: "company".to_owned(),
            holding_id: "h001".to_owned(),
            branch_id: None,
            department_id: None,
        };
        let facts = WithholdingCommandFacts::default();
        let command = CommandKey::new("wht-prepare-unit-0001").unwrap();
        let input = WithholdingPrepareInput::default();
        let ports = WithholdingPorts::none();
        let prepare = PrepareWithholding {
            actor: &actor,
            facts: &facts,
            command: &command,
            payment_id: "payment-1",
            input: &input,
            now: 7,
            ports: &ports,
        };
        assert_eq!(prepare.payment_id, "payment-1");
        assert_eq!(prepare.now, 7);
        let decision = WithholdingDecisionInput::default();
        let decide = DecideWithholding {
            actor: &actor,
            facts: &facts,
            command: &command,
            id: "assessment-1",
            input: &decision,
            now: 8,
            ports: &ports,
        };
        assert_eq!(decide.id, "assessment-1");
    }

    #[test]
    fn guard_sql_wraps_condition_as_select() {
        assert_eq!(
            guard_sql("EXISTS(SELECT 1 FROM finance_withholding_assessments WHERE id=? AND company_id=? AND status='draft' AND version=?)"),
            "SELECT (EXISTS(SELECT 1 FROM finance_withholding_assessments WHERE id=$1 AND company_id=$2 AND status='draft' AND version=$3))"
        );
    }
}
