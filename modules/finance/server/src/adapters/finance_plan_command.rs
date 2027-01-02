//! Native Finance planning (plans) commands.
//!
//! Owner successors of the retained TS chain
//! `application/planning.ts` (`prepareBudgetEdition` /
//! `importBudgetCsv` / `prepareForecastEdition` /
//! `prepareFinancialReport` / `decideFinancePlan` /
//! `snapshotFinancialReport`) over
//! `adapters/finance-planning.ts` for
//! `POST .../finance/budget-revisions` (201),
//! `POST .../finance/budget-revisions/import` (201),
//! `POST .../finance/forecasts` (201),
//! `POST .../finance/report-definitions` (201),
//! `POST .../finance/{budget-revisions|forecasts|report-definitions}/{id}/approve|reject`
//! (200) and
//! `POST .../finance/report-definitions/{id}/snapshot` (201).
//! The reads execute the registered plans
//! `finance_rd_active_chart_base_currency`,
//! `finance_rd_plan_accounts`, `finance_rd_plan_dimension`,
//! `finance_rd_plan_bank_account`,
//! `finance_rd_plan_edition_parent`,
//! `finance_rd_plan_edition_point`,
//! `finance_rd_plan_edition_approved_point`,
//! `finance_rd_company_tool_enabled` and
//! `finance_rd_plan_ledger` verbatim on the caller's
//! serializable unit. Report math (`reportValues`,
//! `calculateCashFlow`, `reportCsv`) and the RFC-style CSV reader
//! (`financeCsvRows`) are ported from
//! `domain/planning-calculations.ts` and
//! `modules/finance/ui/src/lib/finance-csv.ts` below.
//!
//! Write shape: every write executes with typed binds on the
//! caller's unit using the exact admitted statement SQL
//! (`finance_plan_edition_create`,
//! `finance_plan_edition_review`,
//! `finance_report_snapshot`;
//! `modules/collaboration/server/src/adapters/notification_statement.rs`)
//! plus the retained guard predicates appended to the review
//! update, and each workflow receipt envelope is committed
//! through the admitted `finance_command_receipt` kind with the
//! retained TS `nativeFinanceCommit` values
//! `[operation, recordId, version, userId, now, command, receipt, key]`
//! (landed C2/C3 shape). Prepare record ids are fresh UUIDs
//! (TS `ports.id()`), exactly like the TS `save` step.
//! Composition owns the session, the `finance.write` /
//! `finance.approve` permissions, the `finance.accounting`
//! purchase decisions (the TS wrappers pass no capability, so
//! the purchase-boundary default applies: new-work for the
//! four prepares including the CSV import, settle-existing for
//! decide and snapshot) and the serializable unit; this module
//! rechecks the decided facts, the Company (no
//! branch/department) scope, the `planning` tool gate and the
//! retained guard conditions through its row reads.
use super::company_money_read::company_currency_scales;
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use super::money_snapshot::money_snapshot_scale;
use crate::application::finance_owner_write::{OwnerWriteRepository, execute_command};
use crate::domain::money::{decimal_to_units, js_trim, units_to_decimal};
use erpx_platform_runtime_server::public::postgres::{
    PersistenceError, PgTransactionError,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use num_bigint::BigInt;
use num_traits::{One, Signed, ToPrimitive, Zero};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) type Error = PgTransactionError<BusinessError>;

const RECEIPT_KIND: &str = "finance_command_receipt";
const MAX_SAFE: i64 = 9_007_199_254_740_991;
const BUDGET_PREPARE_OPERATION: &str = "finance.budget.prepare";
const FORECAST_PREPARE_OPERATION: &str = "finance.forecast.prepare";
const REPORT_PREPARE_OPERATION: &str = "finance.report.prepare";
const SNAPSHOT_OPERATION: &str = "finance.report.snapshot";

/// Organization-id actor for the owner fingerprint and the
/// independent-approver rule. Carries no session proof.
#[derive(Clone, Debug)]
pub struct FinancePlanCommandActor {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub authority: Option<Value>,
    pub iam: Option<Value>,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub person_user_ids: Vec<String>,
}

/// Facts composition already proved: the `finance.write` /
/// `finance.approve` grants and the purchase decision
/// (`withFinancePurchasedCommand`). When package enforcement
/// is disabled the purchase fact is ignored, exactly like the
/// TS boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FinancePlanCommandFacts {
    pub has_write_permission: bool,
    pub has_approve_permission: bool,
    pub purchased: bool,
    pub enforcement_disabled: bool,
}

/// Budget edition wire input (`budgetEditionSchema`:
/// `planBase` + `year` + 1..10000 lines).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BudgetEditionInput {
    pub chart_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_optional_safe_u64"
    )]
    pub expected_version: Option<u64>,
    #[serde(deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_safe_u64")]
    pub year: u64,
    pub lines: Vec<BudgetLineInput>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BudgetLineInput {
    pub account_id: String,
    pub month: String,
    pub amount: String,
    #[serde(default)]
    pub dimensions: BTreeMap<String, String>,
}

/// Budget CSV import wire input (route inline schema;
/// `prepareBudgetEdition` re-parses the mapped lines as a
/// `BudgetEditionInput`).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BudgetCsvImportInput {
    pub chart_id: String,
    pub name: String,
    #[serde(deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_safe_u64")]
    pub year: u64,
    pub csv: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_optional_safe_u64"
    )]
    pub expected_version: Option<u64>,
}

/// Forecast edition wire input (`forecastEditionSchema`:
/// `planBase` + `startMonth` + `assumptions` + 1..500 lines).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ForecastEditionInput {
    pub chart_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_optional_safe_u64"
    )]
    pub expected_version: Option<u64>,
    pub start_month: String,
    pub assumptions: String,
    pub lines: Vec<ForecastLineInput>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ForecastLineInput {
    pub account_id: String,
    pub monthly_amount: String,
    #[serde(
        default,
        deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_safe_i64"
    )]
    pub monthly_growth_bps: i64,
    #[serde(
        default = "default_good_bps",
        deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_safe_i64"
    )]
    pub good_bps: i64,
    #[serde(
        default = "default_bad_bps",
        deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_safe_i64"
    )]
    pub bad_bps: i64,
    #[serde(default)]
    pub dimensions: BTreeMap<String, String>,
}

fn default_good_bps() -> i64 {
    1000
}

fn default_bad_bps() -> i64 {
    -1000
}

/// Financial report wire input (`financialReportSchema`:
/// `planBase` + 1..200 rows + optional `cashFlow`). Rows are a
/// flat shape validated per `kind` in `validate_report_input`
/// (the TS discriminated union plus its `superRefine`).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FinancialReportInput {
    pub chart_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_optional_safe_u64"
    )]
    pub expected_version: Option<u64>,
    pub rows: Vec<ReportRowInput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cash_flow: Option<CashFlowInput>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReportRowInput {
    pub key: String,
    pub label: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_ids: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sign: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basis: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub references: Option<Vec<String>>,
    #[serde(default)]
    pub dimensions: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CashFlowInput {
    pub bank_account_ids: Vec<String>,
    pub classifications: Vec<CashFlowClassInput>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CashFlowClassInput {
    pub account_id: String,
    pub kind: String,
}

/// Plan decision wire input (`financeReviewSchema`, strict;
/// reason trimmed 3..2000).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlanDecisionInput {
    #[serde(deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_safe_u64")]
    pub expected_version: u64,
    pub reason: String,
}

/// Snapshot range wire input (dates, `endDate >= startDate`;
/// the TS `.date()` + `.refine` pair at parse time).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReportSnapshotInput {
    pub start_date: String,
    pub end_date: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparedPlanResult {
    pub id: String,
    pub version: i64,
    pub status: String,
    pub edition: i64,
    pub content_hash: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DecidedPlanResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotResult {
    pub id: String,
    pub definition_id: String,
    pub edition: i64,
    pub chart_id: String,
    pub start_date: String,
    pub end_date: String,
    pub source_hash: String,
    pub rows: Vec<ReportValueRow>,
    pub cash_flow: Option<CashFlowResult>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportValueRow {
    pub key: String,
    pub label: String,
    pub value: Option<String>,
    pub minor: Option<i64>,
    pub unit: String,
    pub journal_ids: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CashFlowResult {
    pub opening: String,
    pub operating: String,
    pub investing: String,
    pub financing: String,
    pub change: String,
    pub closing: String,
    pub trace: Vec<CashFlowTraceRow>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CashFlowTraceRow {
    pub journal_id: String,
    pub kind: String,
    pub minor: i64,
}

struct PlanRow {
    _id: String,
    chart_id: String,
    _kind: String,
    name: String,
    _parent_id: Option<String>,
    edition: i64,
    status: String,
    version: i64,
    content_json: String,
    _content_hash: String,
    prepared_by: String,
}

struct PlanAccountRow {
    id: String,
    code: String,
    _name: String,
    _category: String,
}

struct LedgerLineRow {
    id: String,
    journal_id: String,
    account_id: String,
    entry_date: String,
    debit: i64,
    credit: i64,
    dimensions: String,
    source_type: String,
    is_fiscal_close: i32,
    source_id: Option<String>,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_PLAN_COMMAND_UNAVAILABLE",
        "The finance plan command is unavailable.",
    )
    .into()
}

fn invalid(code: &'static str, message: &'static str) -> Error {
    BusinessError::invalid(code, message).into()
}

fn conflict(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Conflict, code, message).into()
}

fn rule(status: u16, code: &'static str, message: &'static str) -> Error {
    let kind = if status == 403 {
        FailureKind::Forbidden
    } else if status == 404 {
        FailureKind::NotFound
    } else if status == 409 {
        FailureKind::Conflict
    } else {
        FailureKind::InvalidInput
    };
    BusinessError::new(kind, code, message).into()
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

fn tool_disabled() -> Error {
    conflict(
        "FINANCE_TOOL_DISABLED",
        "Enable this Company tool in Finance setup before preparing new work.",
    )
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

/// Snapshot lock for every table these commands read or write
/// (editions and snapshots, charts/accounts/dimensions for the
/// `accounts()` checks, company tools for the prepare gate,
/// journals/lines for the snapshot ledger).
pub async fn lock_finance_plan_command_sources(
    c: &mut PgConnection,
) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_plan_editions,finance_report_snapshots,finance_charts,finance_accounts,finance_dimension_definitions,finance_dimension_values,finance_company_tools,finance_journals,finance_journal_lines IN SHARE MODE",
    )
    .execute(c)
    .await?;
    Ok(())
}

fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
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

fn valid_month(value: &str) -> bool {
    value.chars().count() == 7
        && value.as_bytes().get(4) == Some(&b'-')
        && value.get(0..4).is_some_and(|year| {
            year.bytes().all(|byte| byte.is_ascii_digit())
        })
        && matches!(value.get(5..7), Some("01"|"02"|"03"|"04"|"05"|"06"|"07"|"08"|"09"|"10"|"11"|"12"))
}

fn trimmed_in_range(value: &str, min: usize, max: usize) -> Option<String> {
    let trimmed = value.trim();
    (min..=max).contains(&utf16_len(trimmed)).then(|| trimmed.to_owned())
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn optional_string(value: &Option<String>) -> String {
    value.as_ref().map_or_else(|| "null".to_owned(), |text| json_string(text))
}

fn dimensions_json(dimensions: &BTreeMap<String, String>) -> String {
    let mut out = String::from("{");
    for (index, (key, value)) in dimensions.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&format!("{}:{}", json_string(key), json_string(value)));
    }
    out.push('}');
    out
}

pub(crate) fn sha256_hex(value: &str) -> String {
    let digest = Sha256::digest(value.as_bytes());
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn fingerprint(
    actor: &FinancePlanCommandActor,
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

fn authority_value(actor: &FinancePlanCommandActor) -> Value {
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

fn authorize_purchase(facts: &FinancePlanCommandFacts) -> Result<(), Error> {
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(package_required());
    }
    Ok(())
}

fn authorize_write(facts: &FinancePlanCommandFacts) -> Result<(), Error> {
    authorize_purchase(facts)?;
    if !facts.has_write_permission {
        return Err(permission_required());
    }
    Ok(())
}

fn authorize_decide(facts: &FinancePlanCommandFacts) -> Result<(), Error> {
    authorize_purchase(facts)?;
    if !facts.has_approve_permission {
        return Err(permission_required());
    }
    Ok(())
}

/// Company Finance authority only (no branch/department), the
/// landed command shape; TS `requirePermission` scope handling
/// is probed (REPORT P7).
fn require_company_scope(actor: &FinancePlanCommandActor) -> Result<(), Error> {
    if actor.branch_id.is_some() || actor.department_id.is_some() {
        return Err(rule(
            403,
            "COMPANY_FINANCE_REQUIRED",
            "A finance plan command requires Company Finance authority.",
        ));
    }
    Ok(())
}

fn same_person(actor: &FinancePlanCommandActor, prepared_by: &str) -> bool {
    actor.user_id == prepared_by
        || actor
            .person_user_ids
            .iter()
            .any(|linked| linked == prepared_by)
}

fn actor_coherent(actor: &FinancePlanCommandActor) -> bool {
    !actor.user_id.is_empty()
        && !actor.assignment_id.is_empty()
        && !actor.company_id.is_empty()
        && actor.company_id.encode_utf16().count() <= 200
}

struct ReceiptRow {
    operation: String,
    request_hash: String,
    record_id: String,
    result_json: String,
}

async fn read_receipt(
    c: &mut PgConnection,
    command: &CommandKey,
) -> Result<Option<ReceiptRow>, Error> {
    let saved = sqlx::query(
        "SELECT operation,request_hash,record_id,result_json FROM command_receipts \
         WHERE command_id=$1 FOR UPDATE",
    )
    .bind(command.as_str())
    .fetch_optional(&mut *c)
    .await?;
    saved
        .map(|row| {
            Ok(ReceiptRow {
                operation: row.try_get("operation")?,
                request_hash: row.try_get("request_hash")?,
                record_id: row.try_get("record_id")?,
                result_json: row
                    .try_get::<Option<String>, _>("result_json")?
                    .ok_or_else(unavailable)?,
            })
        })
        .transpose()
}

/// Prepare replay (TS `commandReplay` port).
async fn replay_stored(
    c: &mut PgConnection,
    actor: &FinancePlanCommandActor,
    command: &CommandKey,
    operation: &str,
    input_json: &str,
) -> Result<Option<String>, Error> {
    let Some(receipt) = read_receipt(c, command).await? else {
        return Ok(None);
    };
    let expected = fingerprint(actor, operation, &receipt.record_id, input_json);
    if receipt.operation != operation || receipt.request_hash != expected {
        return Err(idempotency_conflict());
    }
    Ok(Some(receipt.result_json))
}

/// Decide/snapshot replay (TS `replay` port): binds the target id.
async fn replay_decide(
    c: &mut PgConnection,
    actor: &FinancePlanCommandActor,
    command: &CommandKey,
    operation: &str,
    record_id: &str,
    input_json: &str,
) -> Result<Option<String>, Error> {
    let Some(receipt) = read_receipt(c, command).await? else {
        return Ok(None);
    };
    let expected = fingerprint(actor, operation, record_id, input_json);
    if receipt.operation != operation || receipt.request_hash != expected {
        return Err(idempotency_conflict());
    }
    Ok(Some(receipt.result_json))
}

struct ReceiptCommit<'a, T> {
    actor: &'a FinancePlanCommandActor,
    operation: &'a str,
    record_id: &'a str,
    version: i64,
    request_hash: &'a str,
    command: &'a CommandKey,
    now: i64,
    result: &'a T,
}

async fn commit_receipt<T>(
    c: &mut PgConnection,
    req: ReceiptCommit<'_, T>,
) -> Result<T, Error>
where
    T: Clone + Serialize,
{
    let ReceiptCommit {
        actor, operation, record_id, version, request_hash, command, now, result,
    } = req;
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
    let values = vec![
        json!(operation),
        json!(record_id),
        json!(version.to_string()),
        json!(actor.user_id),
        json!(now.to_string()),
        json!("command"),
        json!("receipt"),
        json!(command.as_str()),
    ];
    let outcome = execute_command(RECEIPT_KIND, values, command.as_str(), now, &mut repository)
        .await
        .map_err(Error::from)?;
    if outcome.result.as_ref() != Some(&expected) {
        return Err(unavailable());
    }
    Ok(result.clone())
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

async fn plan_sql(kind: &str, binds: usize) -> Result<String, Error> {
    let plan = super::native_finance_read_sql::read_statement(kind).ok_or_else(unavailable)?;
    if plan.bind_count != binds {
        return Err(unavailable());
    }
    Ok(postgres_sql(plan.sql))
}

async fn read_exists(c: &mut PgConnection, sql: String, binds: Vec<&str>) -> Result<bool, Error> {
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
    for bind in binds {
        query = query.bind(bind);
    }
    let row = query.fetch_optional(&mut *c).await?;
    Ok(row.is_some())
}

pub(crate) async fn scale_gate(
    c: &mut PgConnection,
    company: &str,
    currency: &str,
) -> Result<(), Error> {
    let scales = company_currency_scales(c, company).await?;
    let configured = scales.get(currency).copied();
    let scale = money_snapshot_scale(currency, configured)
        .map_err(|_| invalid("CURRENCY_SCALE_REQUIRED", "Use a configured ISO currency scale."))?;
    if scale != 2 {
        return Err(invalid(
            "FINANCE_CURRENCY_SCALE_UNSUPPORTED",
            "This Finance ledger currently accepts currencies with two minor-unit decimals. Historical amounts retain their recorded scale; use a supported currency for a new document.",
        ));
    }
    Ok(())
}

async fn require_planning_tool(
    c: &mut PgConnection,
    company: &str,
) -> Result<(), Error> {
    let sql = plan_sql("finance_rd_company_tool_enabled", 2).await?;
    let enabled = read_exists(c, sql, vec![company, "planning"]).await?;
    if !enabled {
        return Err(tool_disabled());
    }
    Ok(())
}

pub(crate) async fn fresh_id(c: &mut PgConnection) -> Result<String, Error> {
    let id: String = sqlx::query_scalar("SELECT gen_random_uuid()::text")
        .fetch_one(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    Ok(id)
}

/// TS `money()` port: exact two-decimal minor units, any
/// failure (shape, fraction digits, safe range) is
/// `INVALID_MONEY` 422.
fn money(value: &str) -> Result<i64, Error> {
    let fail = || invalid("INVALID_MONEY", "Enter an exact two-decimal money amount.");
    let units = decimal_to_units(value, 2).map_err(|_| fail())?;
    let minor = units.to_i64().ok_or_else(fail)?;
    if minor.unsigned_abs() > MAX_SAFE as u64 {
        return Err(fail());
    }
    Ok(minor)
}

/// TS `safe()` port: MAX_SAFE range gate, else `MONEY_OVERFLOW`.
fn safe(value: BigInt) -> Result<i64, Error> {
    let bound = BigInt::from(MAX_SAFE);
    if value > bound || value < -bound {
        return Err(invalid(
            "MONEY_OVERFLOW",
            "Amount exceeds supported precision.",
        ));
    }
    value.to_i64().ok_or_else(unavailable)
}

/// TS `multiplyBps` port (half-away-from-zero on the absolute
/// product; platform-contracts money.ts).
fn multiply_bps(value: BigInt, basis_points: i64) -> BigInt {
    let product = value * BigInt::from(basis_points);
    let sign = if product.is_negative() {
        BigInt::from(-1)
    } else {
        BigInt::one()
    };
    let absolute = product.abs();
    sign * ((absolute + BigInt::from(5_000)) / BigInt::from(10_000))
}

/// TS `minorToDecimal` at the gated scale 2 (`units_to_decimal`
/// returns `Result`; scale 2 always succeeds, mapped closed).
fn minor_text(minor: i64) -> Result<String, Error> {
    units_to_decimal(&BigInt::from(minor), 2).map_err(|_| unavailable())
}

fn next_month(start: &str, offset: u32) -> String {
    let year: i64 = start.get(0..4).and_then(|text| text.parse().ok()).unwrap_or(0);
    let month: i64 = start.get(5..7).and_then(|text| text.parse().ok()).unwrap_or(1);
    let total = year * 12 + (month - 1) + i64::from(offset);
    format!("{:04}-{:02}", total.div_euclid(12), total.rem_euclid(12) + 1)
}

fn base_fail() -> Error {
    invalid("VALIDATION_FAILED", "Review the finance plan details.")
}

fn check_base(
    chart_id: &str,
    name: &str,
    parent_id: &Option<String>,
    expected_version: &Option<u64>,
) -> Result<String, Error> {
    if utf16_len(chart_id) < 1 {
        return Err(base_fail());
    }
    let name = trimmed_in_range(name, 1, 160).ok_or_else(base_fail)?;
    if let Some(parent) = parent_id
        && utf16_len(parent) < 1 {
            return Err(base_fail());
        }
    if let Some(version) = expected_version
        && *version < 1 {
            return Err(base_fail());
        }
    Ok(name)
}

fn check_dimensions(dimensions: &BTreeMap<String, String>) -> Result<(), Error> {
    for (key, value) in dimensions {
        if !(1..=80).contains(&utf16_len(key)) || !(1..=160).contains(&utf16_len(value)) {
            return Err(base_fail());
        }
    }
    Ok(())
}

fn positive_i64(value: u64) -> Result<i64, Error> {
    i64::try_from(value)
        .ok()
        .filter(|version| *version >= 1)
        .ok_or_else(base_fail)
}

/// Mirror `budgetEditionSchema` structural bounds. Returns the
/// trimmed plan name (Zod `.trim()` output).
pub fn validate_budget_input(input: &BudgetEditionInput) -> Result<String, Error> {
    let name = check_base(&input.chart_id, &input.name, &input.parent_id, &input.expected_version)?;
    if !(2000..=2199).contains(&input.year) || !(1..=10_000).contains(&input.lines.len()) {
        return Err(base_fail());
    }
    for line in &input.lines {
        if utf16_len(&line.account_id) < 1 || !valid_month(&line.month) {
            return Err(base_fail());
        }
        check_dimensions(&line.dimensions)?;
    }
    Ok(name)
}

/// Mirror the CSV-import route schema (before the mapped
/// lines are re-parsed as a budget edition).
pub fn validate_csv_import_input(input: &BudgetCsvImportInput) -> Result<(), Error> {
    if utf16_len(&input.chart_id) < 1
        || utf16_len(&input.name) < 1
        || utf16_len(&input.csv) > 5_000_000
    {
        return Err(base_fail());
    }
    if let Some(parent) = &input.parent_id
        && utf16_len(parent) < 1 {
            return Err(base_fail());
        }
    if let Some(version) = input.expected_version
        && version < 1 {
            return Err(base_fail());
        }
    Ok(())
}

/// Mirror `forecastEditionSchema` structural bounds.
pub fn validate_forecast_input(input: &ForecastEditionInput) -> Result<String, Error> {
    let name = check_base(&input.chart_id, &input.name, &input.parent_id, &input.expected_version)?;
    if !valid_month(&input.start_month)
        || trimmed_in_range(&input.assumptions, 3, 4000).is_none()
        || !(1..=500).contains(&input.lines.len())
    {
        return Err(base_fail());
    }
    for line in &input.lines {
        if utf16_len(&line.account_id) < 1
            || !(-10_000..=10_000).contains(&line.monthly_growth_bps)
            || !(-10_000..=100_000).contains(&line.good_bps)
            || !(-10_000..=100_000).contains(&line.bad_bps)
        {
            return Err(base_fail());
        }
        check_dimensions(&line.dimensions)?;
    }
    Ok(name)
}

fn valid_report_key(key: &str) -> bool {
    let mut chars = key.chars();
    match chars.next() {
        Some(first) if first.is_ascii_lowercase() => {}
        _ => return false,
    }
    key.chars().count() <= 40
        && chars.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_')
        && !key.is_empty()
}

/// Mirror `financialReportSchema` (union bounds plus the
/// `superRefine` row/cash-flow rules at parse time).
pub fn validate_report_input(input: &FinancialReportInput) -> Result<String, Error> {
    let name = check_base(&input.chart_id, &input.name, &input.parent_id, &input.expected_version)?;
    if !(1..=200).contains(&input.rows.len()) {
        return Err(base_fail());
    }
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut units: BTreeMap<&str, &str> = BTreeMap::new();
    for row in &input.rows {
        if !valid_report_key(&row.key)
            || trimmed_in_range(&row.label, 1, 160).is_none()
        {
            return Err(base_fail());
        }
        if seen.contains(row.key.as_str()) {
            return Err(base_fail());
        }
        match row.kind.as_str() {
            "accounts" => {
                let ids = row.account_ids.as_ref().ok_or_else(base_fail)?;
                if !(1..=2000).contains(&ids.len())
                    || ids.iter().any(|id| utf16_len(id) < 1)
                {
                    return Err(base_fail());
                }
                if let Some(sign) = &row.sign
                    && sign.as_str() != "debit" && sign.as_str() != "credit" {
                        return Err(base_fail());
                    }
                if let Some(basis) = &row.basis
                    && basis.as_str() != "cumulative" && basis.as_str() != "period" {
                        return Err(base_fail());
                    }
                if row.references.is_some() {
                    // The accounts union arm carries no
                    // `references` (unknown keys are stripped by
                    // Zod, so presence alone is not an error;
                    // the flat shape simply never reads it).
                }
                check_dimensions(&row.dimensions)?;
            }
            "sum" | "difference" | "ratio" => {
                let references = row.references.as_ref().ok_or_else(base_fail)?;
                if !(1..=100).contains(&references.len())
                    || references.iter().any(|item| utf16_len(item) < 1)
                    || references.iter().any(|item| !seen.contains(item.as_str()))
                {
                    return Err(base_fail());
                }
                if (row.kind.as_str() == "ratio" || row.kind.as_str() == "difference")
                    && references.len() != 2
                {
                    return Err(base_fail());
                }
                if references
                    .iter()
                    .any(|item| units.get(item.as_str()) != Some(&"money"))
                {
                    return Err(base_fail());
                }
            }
            _ => return Err(base_fail()),
        }
        units.insert(row.key.as_str(), if row.kind.as_str() == "ratio" { "percent" } else { "money" });
        seen.insert(row.key.as_str());
    }
    if let Some(cash_flow) = &input.cash_flow {
        if cash_flow.bank_account_ids.is_empty()
            || cash_flow.bank_account_ids.iter().any(|id| utf16_len(id) < 1)
            || cash_flow.classifications.is_empty()
        {
            return Err(base_fail());
        }
        let mut classified: BTreeSet<&str> = BTreeSet::new();
        for class in &cash_flow.classifications {
            if utf16_len(&class.account_id) < 1
                || !matches!(class.kind.as_str(), "operating" | "investing" | "financing")
                || !classified.insert(class.account_id.as_str())
                || cash_flow.bank_account_ids.iter().any(|bank| bank == &class.account_id)
            {
                return Err(base_fail());
            }
        }
    }
    Ok(name)
}

/// Mirror `financeReviewSchema` (positive version, trimmed
/// reason 3..2000). Returns the trimmed reason.
pub fn validate_decision_input(input: &PlanDecisionInput) -> Result<String, Error> {
    positive_i64(input.expected_version)?;
    trimmed_in_range(&input.reason, 3, 2000).ok_or_else(base_fail)
}

/// Mirror the snapshot input parse (`z.string().date()` pair
/// plus the `endDate >= startDate` refine).
pub fn validate_snapshot_input(input: &ReportSnapshotInput) -> Result<(), Error> {
    if !valid_date(&input.start_date)
        || !valid_date(&input.end_date)
        || input.end_date.as_str() < input.start_date.as_str()
    {
        return Err(invalid(
            "VALIDATION_FAILED",
            "Review the report snapshot dates.",
        ));
    }
    Ok(())
}

struct BudgetContentLine {
    account_id: String,
    month: String,
    minor: i64,
    dimensions: BTreeMap<String, String>,
}

struct ForecastMonthLine {
    account_id: String,
    month: String,
    dimensions: BTreeMap<String, String>,
    base_minor: i64,
    good_minor: i64,
    bad_minor: i64,
}

fn base_prefix(
    chart_id: &str,
    name: &str,
    parent_id: &Option<String>,
    expected_version: &Option<u64>,
) -> String {
    let parent = parent_id.as_ref().map_or_else(String::new, |parent| {
        format!(",\"parentId\":{}", json_string(parent))
    });
    let expected = expected_version.map_or_else(String::new, |version| {
        format!(",\"expectedVersion\":{version}")
    });
    format!(
        "\"chartId\":{},\"name\":{}{}{}",
        json_string(chart_id),
        json_string(name),
        parent,
        expected
    )
}

fn budget_base_json(input: &BudgetEditionInput, name: &str) -> String {
    let mut lines = String::from("[");
    for (index, line) in input.lines.iter().enumerate() {
        if index > 0 {
            lines.push(',');
        }
        lines.push_str(&format!(
            "{{\"accountId\":{},\"month\":{},\"amount\":{},\"dimensions\":{}}}",
            json_string(&line.account_id),
            json_string(&line.month),
            json_string(&line.amount),
            dimensions_json(&line.dimensions),
        ));
    }
    lines.push(']');
    format!(
        "{{{},\"year\":{},\"lines\":{}}}",
        base_prefix(&input.chart_id, name, &input.parent_id, &input.expected_version),
        input.year,
        lines,
    )
}

fn budget_content_json(year: u64, lines: &[BudgetContentLine]) -> String {
    let mut out = String::from("[");
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "{{\"accountId\":{},\"month\":{},\"minor\":{},\"dimensions\":{}}}",
            json_string(&line.account_id),
            json_string(&line.month),
            line.minor,
            dimensions_json(&line.dimensions),
        ));
    }
    out.push(']');
    format!("{{\"year\":{year},\"lines\":{out}}}")
}

fn forecast_line_json(line: &ForecastLineInput) -> String {
    format!(
        "{{\"accountId\":{},\"monthlyAmount\":{},\"monthlyGrowthBps\":{},\"goodBps\":{},\"badBps\":{},\"dimensions\":{}}}",
        json_string(&line.account_id),
        json_string(&line.monthly_amount),
        line.monthly_growth_bps,
        line.good_bps,
        line.bad_bps,
        dimensions_json(&line.dimensions),
    )
}

fn forecast_base_json(input: &ForecastEditionInput, name: &str) -> String {
    let mut lines = String::from("[");
    for (index, line) in input.lines.iter().enumerate() {
        if index > 0 {
            lines.push(',');
        }
        lines.push_str(&forecast_line_json(line));
    }
    lines.push(']');
    format!(
        "{{{},\"startMonth\":{},\"assumptions\":{},\"lines\":{}}}",
        base_prefix(&input.chart_id, name, &input.parent_id, &input.expected_version),
        json_string(&input.start_month),
        json_string(js_trim(&input.assumptions)),
        lines,
    )
}

fn forecast_content_json(
    input: &ForecastEditionInput,
    months: &[ForecastMonthLine],
) -> String {
    let mut inputs = String::from("[");
    for (index, line) in input.lines.iter().enumerate() {
        if index > 0 {
            inputs.push(',');
        }
        inputs.push_str(&forecast_line_json(line));
    }
    inputs.push(']');
    let mut month_rows = String::from("[");
    for (index, month) in months.iter().enumerate() {
        if index > 0 {
            month_rows.push(',');
        }
        month_rows.push_str(&format!(
            "{{\"accountId\":{},\"month\":{},\"dimensions\":{},\"baseMinor\":{},\"goodMinor\":{},\"badMinor\":{}}}",
            json_string(&month.account_id),
            json_string(&month.month),
            dimensions_json(&month.dimensions),
            month.base_minor,
            month.good_minor,
            month.bad_minor,
        ));
    }
    month_rows.push(']');
    format!(
        "{{\"assumptions\":{},\"inputs\":{},\"startMonth\":{},\"months\":{}}}",
        json_string(js_trim(&input.assumptions)),
        inputs,
        json_string(&input.start_month),
        month_rows,
    )
}

fn report_row_json(row: &ReportRowInput) -> String {
    if row.kind.as_str() == "accounts" {
        let mut ids = String::from("[");
        for (index, id) in row.account_ids.as_ref().map_or(&[][..], Vec::as_slice).iter().enumerate() {
            if index > 0 {
                ids.push(',');
            }
            ids.push_str(&json_string(id));
        }
        ids.push(']');
        format!(
            "{{\"key\":{},\"label\":{},\"kind\":\"accounts\",\"accountIds\":{},\"sign\":{},\"basis\":{},\"dimensions\":{}}}",
            json_string(&row.key),
            json_string(js_trim(&row.label)),
            ids,
            json_string(row.sign.as_deref().unwrap_or("debit")),
            json_string(row.basis.as_deref().unwrap_or("period")),
            dimensions_json(&row.dimensions),
        )
    } else {
        let mut references = String::from("[");
        for (index, item) in row.references.as_ref().map_or(&[][..], Vec::as_slice).iter().enumerate() {
            if index > 0 {
                references.push(',');
            }
            references.push_str(&json_string(item));
        }
        references.push(']');
        format!(
            "{{\"key\":{},\"label\":{},\"kind\":{},\"references\":{}}}",
            json_string(&row.key),
            json_string(js_trim(&row.label)),
            json_string(&row.kind),
            references,
        )
    }
}

fn cash_flow_json(cash_flow: &CashFlowInput) -> String {
    let mut banks = String::from("[");
    for (index, id) in cash_flow.bank_account_ids.iter().enumerate() {
        if index > 0 {
            banks.push(',');
        }
        banks.push_str(&json_string(id));
    }
    banks.push(']');
    let mut classes = String::from("[");
    for (index, class) in cash_flow.classifications.iter().enumerate() {
        if index > 0 {
            classes.push(',');
        }
        classes.push_str(&format!(
            "{{\"accountId\":{},\"kind\":{}}}",
            json_string(&class.account_id),
            json_string(&class.kind),
        ));
    }
    classes.push(']');
    format!("{{\"bankAccountIds\":{banks},\"classifications\":{classes}}}")
}

fn report_rows_json(rows: &[ReportRowInput]) -> String {
    let mut out = String::from("[");
    for (index, row) in rows.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&report_row_json(row));
    }
    out.push(']');
    out
}

fn report_base_json(input: &FinancialReportInput, name: &str) -> String {
    let cash = input.cash_flow.as_ref().map_or_else(String::new, |cash_flow| {
        format!(",\"cashFlow\":{}", cash_flow_json(cash_flow))
    });
    format!(
        "{{{},\"rows\":{}{}}}",
        base_prefix(&input.chart_id, name, &input.parent_id, &input.expected_version),
        report_rows_json(&input.rows),
        cash,
    )
}

fn report_content_json(input: &FinancialReportInput) -> String {
    let cash = input.cash_flow.as_ref().map_or_else(String::new, |cash_flow| {
        format!(",\"cashFlow\":{}", cash_flow_json(cash_flow))
    });
    format!("{{\"rows\":{}{}}}", report_rows_json(&input.rows), cash)
}

fn with_content(base_json: &str, content_json: &str) -> String {
    format!(
        "{},\"content\":{}}}",
        base_json.strip_suffix("}").unwrap_or(base_json),
        content_json
    )
}

fn decision_json(input: &PlanDecisionInput, reason: &str) -> String {
    format!(
        "{{\"expectedVersion\":{},\"reason\":{}}}",
        input.expected_version,
        json_string(reason)
    )
}

fn snapshot_input_json(input: &ReportSnapshotInput) -> String {
    format!(
        "{{\"startDate\":{},\"endDate\":{}}}",
        json_string(&input.start_date),
        json_string(&input.end_date)
    )
}

fn plan_row(row: &sqlx::postgres::PgRow) -> Result<PlanRow, Error> {
    Ok(PlanRow {
        _id: row.try_get("id")?,
        chart_id: row.try_get("chart_id")?,
        _kind: row.try_get("kind")?,
        name: row.try_get("name")?,
        _parent_id: row.try_get("parent_id")?,
        edition: row.try_get("edition")?,
        status: row.try_get("status")?,
        version: row.try_get("version")?,
        content_json: row.try_get("content_json")?,
        _content_hash: row.try_get("content_hash")?,
        prepared_by: row.try_get("prepared_by")?,
    })
}

async fn get_plan_parent(
    c: &mut PgConnection,
    company: &str,
    parent_id: &str,
    chart_id: &str,
    kind: &str,
) -> Result<Option<PlanRow>, Error> {
    let sql = plan_sql("finance_rd_plan_edition_parent", 4).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(parent_id)
        .bind(company)
        .bind(chart_id)
        .bind(kind)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| plan_row(&row)).transpose()
}

async fn get_plan_point(
    c: &mut PgConnection,
    company: &str,
    id: &str,
) -> Result<Option<PlanRow>, Error> {
    let sql = plan_sql("finance_rd_plan_edition_point", 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| plan_row(&row)).transpose()
}

async fn get_plan_approved(
    c: &mut PgConnection,
    company: &str,
    id: &str,
    kind: &str,
) -> Result<Option<PlanRow>, Error> {
    let sql = plan_sql("finance_rd_plan_edition_approved_point", 3).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(company)
        .bind(kind)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| plan_row(&row)).transpose()
}

/// TS `accounts()` port: active book or 404, two-decimal scale
/// gate, every id in the active chart accounts, every
/// dimension value active. Returns the chart account rows.
async fn require_accounts(
    c: &mut PgConnection,
    company: &str,
    chart_id: &str,
    ids: &[String],
    dimensions: &[&BTreeMap<String, String>],
) -> Result<Vec<PlanAccountRow>, Error> {
    let book_sql = plan_sql("finance_rd_active_chart_base_currency", 2).await?;
    let book = sqlx::query(sqlx::AssertSqlSafe(book_sql))
        .bind(chart_id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    let Some(book) = book else {
        return Err(rule(404, "CHART_NOT_FOUND", "Select an active Company book."));
    };
    let base_currency: String = book.try_get("base_currency")?;
    scale_gate(c, company, &base_currency).await?;
    let accounts_sql = plan_sql("finance_rd_plan_accounts", 2).await?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(accounts_sql))
        .bind(chart_id)
        .bind(company)
        .fetch_all(&mut *c)
        .await?;
    let mut accounts = Vec::with_capacity(rows.len());
    for row in &rows {
        accounts.push(PlanAccountRow {
            id: row.try_get("id")?,
            code: row.try_get("code")?,
            _name: row.try_get("name")?,
            _category: row.try_get("category")?,
        });
    }
    if ids.iter().any(|id| !accounts.iter().any(|account| &account.id == id)) {
        return Err(invalid(
            "ACCOUNT_INVALID",
            "Every account must belong to the selected Company book.",
        ));
    }
    let dimension_sql = plan_sql("finance_rd_plan_dimension", 3).await?;
    for dims in dimensions {
        for (code, value) in dims.iter() {
            let exists = sqlx::query(sqlx::AssertSqlSafe(dimension_sql.clone()))
                .bind(company)
                .bind(code.as_str())
                .bind(value.as_str())
                .fetch_optional(&mut *c)
                .await?;
            if exists.is_none() {
                return Err(invalid(
                    "DIMENSION_INVALID",
                    "Select an active Company dimension value.",
                ));
            }
        }
    }
    Ok(accounts)
}

async fn require_bank_account(
    c: &mut PgConnection,
    company: &str,
    id: &str,
) -> Result<(), Error> {
    let sql = plan_sql("finance_rd_plan_bank_account", 2).await?;
    if !read_exists(c, sql, vec![id, company]).await? {
        return Err(invalid(
            "BANK_ACCOUNT_REQUIRED",
            "Cash flow requires bank control accounts.",
        ));
    }
    Ok(())
}

fn parse_prepared(raw: &str) -> Result<PreparedPlanResult, Error> {
    let value: Value = serde_json::from_str(raw).map_err(|_| unavailable())?;
    Ok(PreparedPlanResult {
        id: value.get("id").and_then(Value::as_str).ok_or_else(unavailable)?.to_owned(),
        version: value.get("version").and_then(Value::as_i64).ok_or_else(unavailable)?,
        status: value.get("status").and_then(Value::as_str).ok_or_else(unavailable)?.to_owned(),
        edition: value.get("edition").and_then(Value::as_i64).ok_or_else(unavailable)?,
        content_hash: value
            .get("contentHash")
            .and_then(Value::as_str)
            .ok_or_else(unavailable)?
            .to_owned(),
    })
}

struct SavePrepare<'a> {
    actor: &'a FinancePlanCommandActor,
    command: &'a CommandKey,
    operation: &'a str,
    kind: &'a str,
    chart_id: &'a str,
    name: &'a str,
    parent_id: &'a Option<String>,
    expected_version: &'a Option<u64>,
    content_json: &'a str,
    input_json: &'a str,
    now: i64,
}

/// Shared TS `save()` tail: replay, `planning` tool gate,
/// approved-parent version/name guard, edition insert with
/// the exact admitted SQL, receipt commit.
async fn save_prepare(
    c: &mut PgConnection,
    req: SavePrepare<'_>,
) -> Result<PreparedPlanResult, Error> {
    let SavePrepare {
        actor, command, operation, kind, chart_id, name, parent_id, expected_version, content_json, input_json, now,
    } = req;
    if let Some(raw) = replay_stored(c, actor, command, operation, input_json).await? {
        return parse_prepared(&raw);
    }
    require_planning_tool(c, &actor.company_id).await?;
    let mut edition: i64 = 1;
    if let Some(parent_id) = parent_id {
        let parent = get_plan_parent(c, &actor.company_id, parent_id, chart_id, kind).await?;
        let expected = expected_version.and_then(|version| i64::try_from(version).ok());
        match parent {
            Some(parent) if Some(parent.version) == expected && parent.name == name => {
                edition = parent.edition + 1;
            }
            _ => {
                return Err(conflict(
                    "STALE_VERSION",
                    "Select the current approved edition and its version to amend.",
                ));
            }
        }
    }
    let id = fresh_id(c).await?;
    let hash = sha256_hex(content_json);
    let inserted = sqlx::query(
        "INSERT INTO finance_plan_editions(id,company_id,chart_id,kind,name,parent_id,edition,content_json,content_hash,prepared_by,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
    )
    .bind(&id)
    .bind(&actor.company_id)
    .bind(chart_id)
    .bind(kind)
    .bind(name)
    .bind(parent_id)
    .bind(edition)
    .bind(content_json)
    .bind(&hash)
    .bind(&actor.user_id)
    .bind(now)
    .execute(&mut *c)
    .await?;
    if inserted.rows_affected() != 1 {
        return Err(unavailable());
    }
    let result = PreparedPlanResult {
        id: id.clone(),
        version: 1,
        status: "draft".to_owned(),
        edition,
        content_hash: hash,
    };
    let request_hash = fingerprint(actor, operation, &id, input_json);
    commit_receipt(
        c,
        ReceiptCommit {
            actor,
            operation,
            record_id: &id,
            version: 1,
            request_hash: &request_hash,
            command,
            now,
            result: &result,
        },
    ).await?;
    Ok(result)
}

/// Budget prepare core (TS `prepareBudgetEdition` after the
/// permission + schema parse): accounts checks, per-line
/// year/dup/money transform in TS order, then `save`.
async fn prepare_budget_inner(
    c: &mut PgConnection,
    actor: &FinancePlanCommandActor,
    command: &CommandKey,
    input: &BudgetEditionInput,
    name: &str,
    now: i64,
) -> Result<PreparedPlanResult, Error> {
    let ids: Vec<String> = input.lines.iter().map(|line| line.account_id.clone()).collect();
    let dims: Vec<&BTreeMap<String, String>> =
        input.lines.iter().map(|line| &line.dimensions).collect();
    require_accounts(c, &actor.company_id, &input.chart_id, &ids, &dims).await?;
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut lines = Vec::with_capacity(input.lines.len());
    for line in &input.lines {
        if !line.month.starts_with(&format!("{}-", input.year)) {
            return Err(invalid(
                "BUDGET_YEAR_MISMATCH",
                "All months must be in the budget year.",
            ));
        }
        let dedup = format!(
            "{}:{}:{}",
            line.account_id,
            line.month,
            dimensions_json(&line.dimensions)
        );
        if !seen.insert(dedup) {
            return Err(invalid(
                "DUPLICATE_BUDGET_LINE",
                "Each account/month/dimension combination must be unique.",
            ));
        }
        lines.push(BudgetContentLine {
            account_id: line.account_id.clone(),
            month: line.month.clone(),
            minor: money(&line.amount)?,
            dimensions: line.dimensions.clone(),
        });
    }
    let content = budget_content_json(input.year, &lines);
    let input_json = with_content(&budget_base_json(input, name), &content);
    save_prepare(
        c,
        SavePrepare {
            actor,
            command,
            operation: BUDGET_PREPARE_OPERATION,
            kind: "budget",
            chart_id: &input.chart_id,
            name,
            parent_id: &input.parent_id,
            expected_version: &input.expected_version,
            content_json: &content,
            input_json: &input_json,
            now,
        },
    )
    .await
}

pub async fn prepare_budget_edition(
    c: &mut PgConnection,
    actor: &FinancePlanCommandActor,
    facts: &FinancePlanCommandFacts,
    command: &CommandKey,
    input: &BudgetEditionInput,
    now: i64,
) -> Result<PreparedPlanResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_write(facts)?;
    require_company_scope(actor)?;
    let name = validate_budget_input(input)?;
    prepare_budget_inner(c, actor, command, input, &name, now).await
}

/// TS `financeCsvRows` port (RFC-style: quoted commas/newlines,
/// doubled quotes; header trim + uniqueness; 1..10000 data
/// rows). Error messages are static in Rust (see REPORT D-csv);
/// every failure surfaces as 422 `INVALID_CSV`.
fn finance_csv_rows(csv: &str) -> Result<Vec<BTreeMap<String, String>>, Error> {
    let fail = || invalid("INVALID_CSV", "Invalid CSV.");
    if utf16_len(csv) > 5_000_000 {
        return Err(fail());
    }
    let chars: Vec<char> = csv.chars().collect();
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut ended_quote = false;
    let mut index = 0usize;
    while index < chars.len() {
        let ch = chars[index];
        if quoted {
            if ch == '"' {
                if chars.get(index + 1) == Some(&'"') {
                    cell.push('"');
                    index += 1;
                } else {
                    quoted = false;
                    ended_quote = true;
                }
            } else {
                cell.push(ch);
            }
            index += 1;
            continue;
        }
        if ch == '"' {
            if !cell.is_empty() || ended_quote {
                return Err(fail());
            }
            quoted = true;
        } else if ch == ',' {
            row.push(std::mem::take(&mut cell));
            ended_quote = false;
        } else if ch == '\n' || ch == '\r' {
            if ch == '\r' && chars.get(index + 1) == Some(&'\n') {
                index += 1;
            }
            row.push(std::mem::take(&mut cell));
            ended_quote = false;
            if row.iter().any(|value| !value.is_empty()) {
                rows.push(std::mem::take(&mut row));
            } else {
                row.clear();
            }
        } else {
            if ended_quote {
                return Err(fail());
            }
            cell.push(ch);
        }
        index += 1;
    }
    if quoted {
        return Err(fail());
    }
    if !cell.is_empty() || !row.is_empty() || ended_quote {
        row.push(std::mem::take(&mut cell));
        if row.iter().any(|value| !value.is_empty()) {
            rows.push(row);
        }
    }
    if rows.len() < 2 || rows.len() > 10_001 {
        return Err(fail());
    }
    let header: Vec<String> = rows[0]
        .iter()
        .map(|value| js_trim(value.strip_prefix('\u{feff}').unwrap_or(value)).to_owned())
        .collect();
    if header.iter().any(|value| value.is_empty())
        || BTreeSet::from_iter(header.iter()).len() != header.len()
    {
        return Err(fail());
    }
    let mut out = Vec::with_capacity(rows.len() - 1);
    for values in &rows[1..] {
        if values.len() != header.len() {
            return Err(fail());
        }
        let mut record = BTreeMap::new();
        for (key, value) in header.iter().zip(values.iter()) {
            record.insert(key.clone(), js_trim(value).to_owned());
        }
        out.push(record);
    }
    Ok(out)
}

/// TS `importBudgetCsv` port: book/scale check, CSV parse,
/// account-code mapping (`dimension:*` columns become
/// dimensions), then the budget prepare core under the shared
/// `finance.budget.prepare` operation.
pub async fn import_budget_csv(
    c: &mut PgConnection,
    actor: &FinancePlanCommandActor,
    facts: &FinancePlanCommandFacts,
    command: &CommandKey,
    input: &BudgetCsvImportInput,
    now: i64,
) -> Result<PreparedPlanResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_write(facts)?;
    require_company_scope(actor)?;
    validate_csv_import_input(input)?;
    let accounts = require_accounts(c, &actor.company_id, &input.chart_id, &[], &[]).await?;
    let rows = finance_csv_rows(&input.csv)?;
    let mut lines = Vec::with_capacity(rows.len());
    for record in &rows {
        let code = record.get("account").map_or("", String::as_str);
        let account_id = accounts
            .iter()
            .find(|account| account.code == code)
            .map_or_else(String::new, |account| account.id.clone());
        let mut dimensions = BTreeMap::new();
        for (key, value) in record {
            if let Some(dim) = key.strip_prefix("dimension:")
                && !value.is_empty() {
                    dimensions.insert(dim.to_owned(), value.clone());
                }
        }
        lines.push(BudgetLineInput {
            account_id,
            month: record.get("month").cloned().unwrap_or_default(),
            amount: record.get("amount").cloned().unwrap_or_default(),
            dimensions,
        });
    }
    let edition = BudgetEditionInput {
        chart_id: input.chart_id.clone(),
        name: input.name.clone(),
        parent_id: input.parent_id.clone(),
        expected_version: input.expected_version,
        year: input.year,
        lines,
    };
    let name = validate_budget_input(&edition)?;
    prepare_budget_inner(c, actor, command, &edition, &name, now).await
}

pub async fn prepare_forecast_edition(
    c: &mut PgConnection,
    actor: &FinancePlanCommandActor,
    facts: &FinancePlanCommandFacts,
    command: &CommandKey,
    input: &ForecastEditionInput,
    now: i64,
) -> Result<PreparedPlanResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_write(facts)?;
    require_company_scope(actor)?;
    let name = validate_forecast_input(input)?;
    let ids: Vec<String> = input.lines.iter().map(|line| line.account_id.clone()).collect();
    let dims: Vec<&BTreeMap<String, String>> =
        input.lines.iter().map(|line| &line.dimensions).collect();
    require_accounts(c, &actor.company_id, &input.chart_id, &ids, &dims).await?;
    let mut months = Vec::with_capacity(input.lines.len() * 12);
    for line in &input.lines {
        let mut base = money(&line.monthly_amount)?;
        for offset in 0..12u32 {
            if offset > 0 {
                base = safe(multiply_bps(BigInt::from(base), 10_000 + line.monthly_growth_bps))?;
            }
            let base_big = BigInt::from(base);
            months.push(ForecastMonthLine {
                account_id: line.account_id.clone(),
                month: next_month(&input.start_month, offset),
                dimensions: line.dimensions.clone(),
                base_minor: base,
                good_minor: safe(multiply_bps(base_big.clone(), 10_000 + line.good_bps))?,
                bad_minor: safe(multiply_bps(base_big, 10_000 + line.bad_bps))?,
            });
        }
    }
    let content = forecast_content_json(input, &months);
    let input_json = with_content(&forecast_base_json(input, &name), &content);
    save_prepare(
        c,
        SavePrepare {
            actor,
            command,
            operation: FORECAST_PREPARE_OPERATION,
            kind: "forecast",
            chart_id: &input.chart_id,
            name: &name,
            parent_id: &input.parent_id,
            expected_version: &input.expected_version,
            content_json: &content,
            input_json: &input_json,
            now,
        },
    )
    .await
}

pub async fn prepare_financial_report(
    c: &mut PgConnection,
    actor: &FinancePlanCommandActor,
    facts: &FinancePlanCommandFacts,
    command: &CommandKey,
    input: &FinancialReportInput,
    now: i64,
) -> Result<PreparedPlanResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_write(facts)?;
    require_company_scope(actor)?;
    let name = validate_report_input(input)?;
    let mut ids: Vec<String> = Vec::new();
    let mut dims: Vec<&BTreeMap<String, String>> = Vec::new();
    for row in &input.rows {
        if row.kind.as_str() == "accounts" {
            ids.extend(row.account_ids.as_ref().map_or(&[][..], Vec::as_slice).iter().cloned());
            dims.push(&row.dimensions);
        }
    }
    if let Some(cash_flow) = &input.cash_flow {
        ids.extend(cash_flow.bank_account_ids.iter().cloned());
        ids.extend(cash_flow.classifications.iter().map(|class| class.account_id.clone()));
    }
    require_accounts(c, &actor.company_id, &input.chart_id, &ids, &dims).await?;
    if let Some(cash_flow) = &input.cash_flow {
        for bank_id in &cash_flow.bank_account_ids {
            require_bank_account(c, &actor.company_id, bank_id).await?;
        }
    }
    let content = report_content_json(input);
    let input_json = with_content(&report_base_json(input, &name), &content);
    save_prepare(
        c,
        SavePrepare {
            actor,
            command,
            operation: REPORT_PREPARE_OPERATION,
            kind: "report",
            chart_id: &input.chart_id,
            name: &name,
            parent_id: &input.parent_id,
            expected_version: &input.expected_version,
            content_json: &content,
            input_json: &input_json,
            now,
        },
    )
    .await
}

type RevalidationIds = (Vec<String>, Vec<BTreeMap<String, String>>);

/// Retained-content account/dimension ids for the decide
/// approve revalidation (TS parses `lines`/`months`/`rows`/
/// `cashFlow` from `content_json`; malformed retained content
/// fails closed 503, REPORT D13).
fn decide_revalidation_ids(
    content_json: &str,
) -> Result<RevalidationIds, Error> {
    let value: Value = serde_json::from_str(content_json).map_err(|_| unavailable())?;
    let object = value.as_object().ok_or_else(unavailable)?;
    let mut ids: Vec<String> = Vec::new();
    let mut dims: Vec<BTreeMap<String, String>> = Vec::new();
    let mut read_lines = |key: &str| -> Result<(), Error> {
        if let Some(lines) = object.get(key).and_then(Value::as_array) {
            for line in lines {
                let account = line
                    .get("accountId")
                    .and_then(Value::as_str)
                    .ok_or_else(unavailable)?;
                ids.push(account.to_owned());
                let mut map = BTreeMap::new();
                if let Some(dimensions) = line.get("dimensions").and_then(Value::as_object) {
                    for (dim_key, dim_value) in dimensions {
                        map.insert(
                            dim_key.clone(),
                            dim_value
                                .as_str()
                                .ok_or_else(unavailable)?
                                .to_owned(),
                        );
                    }
                }
                dims.push(map);
            }
        }
        Ok(())
    };
    read_lines("lines")?;
    read_lines("months")?;
    if let Some(rows) = object.get("rows").and_then(Value::as_array) {
        for row in rows {
            if row.get("kind").and_then(Value::as_str) == Some("accounts") {
                let accounts = row
                    .get("accountIds")
                    .and_then(Value::as_array)
                    .ok_or_else(unavailable)?;
                for account in accounts {
                    ids.push(
                        account
                            .as_str()
                            .ok_or_else(unavailable)?
                            .to_owned(),
                    );
                }
                let mut map = BTreeMap::new();
                if let Some(dimensions) = row.get("dimensions").and_then(Value::as_object) {
                    for (dim_key, dim_value) in dimensions {
                        map.insert(
                            dim_key.clone(),
                            dim_value.as_str().ok_or_else(unavailable)?.to_owned(),
                        );
                    }
                }
                dims.push(map);
            }
        }
    }
    if let Some(cash_flow) = object.get("cashFlow") {
        if let Some(banks) = cash_flow.get("bankAccountIds").and_then(Value::as_array) {
            for bank in banks {
                ids.push(bank.as_str().ok_or_else(unavailable)?.to_owned());
            }
        }
        if let Some(classes) = cash_flow.get("classifications").and_then(Value::as_array) {
            for class in classes {
                ids.push(
                    class
                        .get("accountId")
                        .and_then(Value::as_str)
                        .ok_or_else(unavailable)?
                        .to_owned(),
                );
            }
        }
    }
    Ok((ids, dims))
}

pub struct DecidePlan<'a> {
    pub actor: &'a FinancePlanCommandActor,
    pub facts: &'a FinancePlanCommandFacts,
    pub command: &'a CommandKey,
    pub edition_id: &'a str,
    pub action: &'a str,
    pub input: &'a PlanDecisionInput,
    pub now: i64,
}

pub async fn decide_finance_plan(
    c: &mut PgConnection,
    req: DecidePlan<'_>,
) -> Result<DecidedPlanResult, Error> {
    let DecidePlan {
        actor, facts, command, edition_id, action, input, now,
    } = req;
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_decide(facts)?;
    require_company_scope(actor)?;
    let reason = validate_decision_input(input)?;
    let operation = format!("finance.plan.{action}");
    let input_json = decision_json(input, &reason);
    if let Some(raw) = replay_decide(c, actor, command, &operation, edition_id, &input_json).await? {
        let value: Value = serde_json::from_str(&raw).map_err(|_| unavailable())?;
        return Ok(DecidedPlanResult {
            id: value.get("id").and_then(Value::as_str).ok_or_else(unavailable)?.to_owned(),
            status: value.get("status").and_then(Value::as_str).ok_or_else(unavailable)?.to_owned(),
            version: value.get("version").and_then(Value::as_i64).ok_or_else(unavailable)?,
        });
    }
    let row = get_plan_point(c, &actor.company_id, edition_id).await?.ok_or_else(|| {
        rule(404, "PLAN_NOT_FOUND", "Finance edition not found.")
    })?;
    let expected = positive_i64(input.expected_version)?;
    if row.status.as_str() != "draft" || row.version != expected {
        return Err(conflict("STALE_VERSION", "Reload this edition before review."));
    }
    if same_person(actor, &row.prepared_by) {
        return Err(rule(
            403,
            "SELF_REVIEW_FORBIDDEN",
            "Another person must approve this edition.",
        ));
    }
    if action == "approve" {
        let (ids, dims) = decide_revalidation_ids(&row.content_json)?;
        let borrowed: Vec<&BTreeMap<String, String>> = dims.iter().collect();
        require_accounts(c, &actor.company_id, &row.chart_id, &ids, &borrowed).await?;
    }
    let status = if action == "approve" { "approved" } else { "rejected" };
    let version = expected + 1;
    let updated = sqlx::query(
        "UPDATE finance_plan_editions SET status=$1,reviewed_by=$2,review_reason=$3,reviewed_at=$4,version=version+1 WHERE id=$5 AND company_id=$6 AND status='draft' AND version=$7",
    )
    .bind(status)
    .bind(&actor.user_id)
    .bind(&reason)
    .bind(now)
    .bind(edition_id)
    .bind(&actor.company_id)
    .bind(expected)
    .execute(&mut *c)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(unavailable());
    }
    let result = DecidedPlanResult {
        id: edition_id.to_owned(),
        status: status.to_owned(),
        version,
    };
    let hash = fingerprint(actor, &operation, edition_id, &input_json);
    commit_receipt(
        c,
        ReceiptCommit {
            actor,
            operation: &operation,
            record_id: edition_id,
            version,
            request_hash: &hash,
            command,
            now,
            result: &result,
        },
    ).await?;
    Ok(result)
}

async fn get_plan_ledger(
    c: &mut PgConnection,
    company: &str,
    chart_id: &str,
    end_date: &str,
) -> Result<Vec<LedgerLineRow>, Error> {
    let sql = plan_sql("finance_rd_plan_ledger", 3).await?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(company)
        .bind(chart_id)
        .bind(end_date)
        .fetch_all(&mut *c)
        .await?;
    let mut lines = Vec::with_capacity(rows.len());
    for row in &rows {
        lines.push(LedgerLineRow {
            id: row.try_get("id")?,
            journal_id: row.try_get("journalId")?,
            account_id: row.try_get("accountId")?,
            entry_date: row.try_get("entryDate")?,
            debit: row.try_get("debit")?,
            credit: row.try_get("credit")?,
            dimensions: row.try_get("dimensions")?,
            source_type: row.try_get("sourceType")?,
            is_fiscal_close: row.try_get("isFiscalClose")?,
            source_id: row.try_get("sourceId")?,
        });
    }
    Ok(lines)
}

/// TS `ledger()` normalization: `isFiscalClose` survives only
/// as `1` on `book_projection` rows (the destructure strips it
/// everywhere else; the conditional re-appends it last).
fn kept_fiscal_close(line: &LedgerLineRow) -> bool {
    line.is_fiscal_close == 1 && line.source_type.as_str() == "book_projection"
}

/// TS `JSON.stringify(source)` port over the normalized ledger
/// rows (plan column/alias order; kept `isFiscalClose` last).
fn ledger_json(lines: &[LedgerLineRow]) -> String {
    let mut out = String::from("[");
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "{{\"id\":{},\"journalId\":{},\"accountId\":{},\"entryDate\":{},\"debit\":{},\"credit\":{},\"dimensions\":{},\"sourceType\":{},\"sourceId\":{}",
            json_string(&line.id),
            json_string(&line.journal_id),
            json_string(&line.account_id),
            json_string(&line.entry_date),
            line.debit,
            line.credit,
            json_string(&line.dimensions),
            json_string(&line.source_type),
            optional_string(&line.source_id),
        ));
        if kept_fiscal_close(line) {
            out.push_str(",\"isFiscalClose\":1");
        }
        out.push('}');
    }
    out.push(']');
    out
}

fn line_dimensions(line: &LedgerLineRow) -> Result<BTreeMap<String, String>, Error> {
    let value: Value = serde_json::from_str(&line.dimensions).map_err(|_| unavailable())?;
    let object = value.as_object().ok_or_else(unavailable)?;
    let mut dims = BTreeMap::new();
    for (key, item) in object {
        dims.insert(key.clone(), item.as_str().ok_or_else(unavailable)?.to_owned());
    }
    Ok(dims)
}

struct DefinitionRow {
    key: String,
    label: String,
    kind: String,
    account_ids: Vec<String>,
    sign_debit: bool,
    cumulative: bool,
    dimensions: BTreeMap<String, String>,
    references: Vec<String>,
}

fn definition_rows(content_json: &str) -> Result<(Vec<DefinitionRow>, Option<CashFlowInput>), Error> {
    let value: Value = serde_json::from_str(content_json).map_err(|_| unavailable())?;
    let rows = value
        .get("rows")
        .and_then(Value::as_array)
        .ok_or_else(unavailable)?;
    let mut definitions = Vec::with_capacity(rows.len());
    for row in rows {
        let kind = row
            .get("kind")
            .and_then(Value::as_str)
            .ok_or_else(unavailable)?
            .to_owned();
        let mut account_ids = Vec::new();
        let mut references = Vec::new();
        if kind.as_str() == "accounts" {
            for account in row
                .get("accountIds")
                .and_then(Value::as_array)
                .ok_or_else(unavailable)?
            {
                account_ids.push(
                    account.as_str().ok_or_else(unavailable)?.to_owned(),
                );
            }
        } else {
            for reference in row
                .get("references")
                .and_then(Value::as_array)
                .ok_or_else(unavailable)?
            {
                references.push(
                    reference.as_str().ok_or_else(unavailable)?.to_owned(),
                );
            }
        }
        let mut dimensions = BTreeMap::new();
        if let Some(object) = row.get("dimensions").and_then(Value::as_object) {
            for (dim_key, dim_value) in object {
                dimensions.insert(
                    dim_key.clone(),
                    dim_value.as_str().ok_or_else(unavailable)?.to_owned(),
                );
            }
        }
        definitions.push(DefinitionRow {
            key: row.get("key").and_then(Value::as_str).ok_or_else(unavailable)?.to_owned(),
            label: row.get("label").and_then(Value::as_str).ok_or_else(unavailable)?.to_owned(),
            kind,
            account_ids,
            sign_debit: row.get("sign").and_then(Value::as_str) != Some("credit"),
            cumulative: row.get("basis").and_then(Value::as_str) == Some("cumulative"),
            dimensions,
            references,
        });
    }
    let cash_flow = match value.get("cashFlow") {
        Some(Value::Null) | None => None,
        Some(cash) => {
            let mut banks = Vec::new();
            for bank in cash
                .get("bankAccountIds")
                .and_then(Value::as_array)
                .ok_or_else(unavailable)?
            {
                banks.push(bank.as_str().ok_or_else(unavailable)?.to_owned());
            }
            let mut classes = Vec::new();
            for class in cash
                .get("classifications")
                .and_then(Value::as_array)
                .ok_or_else(unavailable)?
            {
                classes.push(CashFlowClassInput {
                    account_id: class
                        .get("accountId")
                        .and_then(Value::as_str)
                        .ok_or_else(unavailable)?
                        .to_owned(),
                    kind: class
                        .get("kind")
                        .and_then(Value::as_str)
                        .ok_or_else(unavailable)?
                        .to_owned(),
                });
            }
            Some(CashFlowInput {
                bank_account_ids: banks,
                classifications: classes,
            })
        }
    };
    Ok((definitions, cash_flow))
}

fn dedup_journal_ids(ids: Vec<String>) -> Vec<String> {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut out = Vec::new();
    for id in ids {
        if seen.insert(id.clone()) {
            out.push(id);
        }
    }
    out
}

/// TS `reportValues` port.
fn report_values(
    definitions: &[DefinitionRow],
    lines: &[LedgerLineRow],
    parsed_dims: &[BTreeMap<String, String>],
    start: &str,
) -> Result<Vec<ReportValueRow>, Error> {
    let mut values: BTreeMap<String, Option<BigInt>> = BTreeMap::new();
    let mut result: Vec<ReportValueRow> = Vec::with_capacity(definitions.len());
    for definition in definitions {
        let (total, journal_ids): (Option<BigInt>, Vec<String>) =
            if definition.kind.as_str() == "accounts" {
                let mut sum = BigInt::zero();
                let mut ids = Vec::new();
                for (index, line) in lines.iter().enumerate() {
                    if !definition.account_ids.iter().any(|id| id == &line.account_id) {
                        continue;
                    }
                    if !definition.cumulative
                        && !(line.entry_date.as_str() >= start
                            && line.source_type.as_str() != "fiscal_close"
                            && line.is_fiscal_close != 1)
                    {
                        continue;
                    }
                    if !definition
                        .dimensions
                        .iter()
                        .all(|(key, want)| parsed_dims[index].get(key) == Some(want))
                    {
                        continue;
                    }
                    sum += BigInt::from(line.debit) - BigInt::from(line.credit);
                    ids.push(line.journal_id.clone());
                }
                let signed = if definition.sign_debit { sum } else { -sum };
                (Some(signed), dedup_journal_ids(ids))
            } else {
                let operands: Vec<Option<BigInt>> = definition
                    .references
                    .iter()
                    .map(|key| values.get(key).cloned().unwrap_or(None))
                    .collect();
                let total = if operands.iter().any(Option::is_none) {
                    None
                } else if definition.kind.as_str() == "sum" {
                    Some(
                        operands
                            .iter()
                            .map(|item| item.clone().unwrap_or_default())
                            .sum(),
                    )
                } else if definition.kind.as_str() == "difference" {
                    Some(
                        operands.first().cloned().flatten().unwrap_or_default()
                            - operands.get(1).cloned().flatten().unwrap_or_default(),
                    )
                } else if operands.get(1).cloned().flatten().unwrap_or_default().is_zero() {
                    None
                } else {
                    let numerator = operands.first().cloned().flatten().unwrap_or_default() * BigInt::from(10_000);
                    let denominator = operands.get(1).cloned().flatten().unwrap_or_default();
                    let negative = numerator.is_negative() != denominator.is_negative();
                    let absolute_num = numerator.abs();
                    let absolute_den = denominator.abs();
                    let rounded = (absolute_num + absolute_den.clone() / BigInt::from(2))
                        / absolute_den;
                    Some(if negative { -rounded } else { rounded })
                };
                let mut ids = Vec::new();
                for row in &result {
                    if definition.references.iter().any(|key| key == &row.key) {
                        ids.extend(row.journal_ids.iter().cloned());
                    }
                }
                (total, dedup_journal_ids(ids))
            };
        values.insert(definition.key.clone(), total.clone());
        let (value, minor) = match &total {
            None => (None, None),
            Some(total) => {
                let minor = safe(total.clone())?;
                (Some(minor_text(minor)?), Some(minor))
            }
        };
        result.push(ReportValueRow {
            key: definition.key.clone(),
            label: definition.label.clone(),
            value,
            minor,
            unit: if definition.kind.as_str() == "ratio" {
                "percent".to_owned()
            } else {
                "money".to_owned()
            },
            journal_ids,
        });
    }
    Ok(result)
}

/// TS `calculateCashFlow` port. The unmapped-account message
/// is dynamic in TS; Rust `BusinessError` messages are
/// `&'static str`, so the account id is dropped (REPORT D14).
fn calculate_cash_flow(
    lines: &[LedgerLineRow],
    start: &str,
    policy: &CashFlowInput,
) -> Result<CashFlowResult, Error> {
    let bank: BTreeSet<&str> = policy.bank_account_ids.iter().map(String::as_str).collect();
    let groups: BTreeMap<&str, &str> = policy
        .classifications
        .iter()
        .map(|class| (class.account_id.as_str(), class.kind.as_str()))
        .collect();
    let mut totals: BTreeMap<&str, BigInt> = BTreeMap::new();
    for kind in ["operating", "investing", "financing"] {
        totals.insert(kind, BigInt::zero());
    }
    let mut trace: Vec<CashFlowTraceRow> = Vec::new();
    let opening: BigInt = lines
        .iter()
        .filter(|line| {
            bank.contains(line.account_id.as_str())
                && (line.entry_date.as_str() < start
                    || line.source_type.as_str() == "book_opening")
        })
        .map(|line| BigInt::from(line.debit) - BigInt::from(line.credit))
        .sum();
    let closing: BigInt = lines
        .iter()
        .filter(|line| bank.contains(line.account_id.as_str()))
        .map(|line| BigInt::from(line.debit) - BigInt::from(line.credit))
        .sum();
    let mut journal_ids: Vec<String> = Vec::new();
    for line in lines {
        if bank.contains(line.account_id.as_str())
            && line.entry_date.as_str() >= start
            && line.source_type.as_str() != "book_opening"
            && !journal_ids.iter().any(|id| id == &line.journal_id)
        {
            journal_ids.push(line.journal_id.clone());
        }
    }
    for journal_id in &journal_ids {
        let net: BigInt = lines
            .iter()
            .filter(|line| &line.journal_id == journal_id && bank.contains(line.account_id.as_str()))
            .map(|line| BigInt::from(line.debit) - BigInt::from(line.credit))
            .sum();
        if net.is_zero() {
            continue;
        }
        for line in lines.iter().filter(|line| {
            &line.journal_id == journal_id && !bank.contains(line.account_id.as_str())
        }) {
            let Some(kind) = groups.get(line.account_id.as_str()) else {
                return Err(invalid(
                    "CASH_FLOW_MAPPING_REQUIRED",
                    "Classify the noncash account before creating the cash-flow snapshot.",
                ));
            };
            let value = BigInt::from(line.credit) - BigInt::from(line.debit);
            *totals.get_mut(kind).ok_or_else(unavailable)? += value.clone();
            trace.push(CashFlowTraceRow {
                journal_id: journal_id.clone(),
                kind: (*kind).to_owned(),
                minor: safe(value)?,
            });
        }
    }
    let change: BigInt = totals.values().cloned().sum();
    if opening.clone() + change.clone() != closing {
        return Err(conflict(
            "CASH_FLOW_RECONCILIATION",
            "Cash-flow movements do not reconcile to bank balances.",
        ));
    }
    let text = |value: &BigInt| -> Result<String, Error> {
        let minor = safe(value.clone())?;
        minor_text(minor)
    };
    Ok(CashFlowResult {
        opening: text(&opening)?,
        operating: text(&totals["operating"])?,
        investing: text(&totals["investing"])?,
        financing: text(&totals["financing"])?,
        change: text(&change)?,
        closing: text(&closing)?,
        trace,
    })
}

/// TS `financeCsv` port (quoted cells, formula escaping).
fn finance_csv(headers: &[&str], rows: &[Vec<String>]) -> String {
    fn cell(raw: &str) -> String {
        let mut text = raw.to_owned();
        let trimmed = text.trim_start();
        if text.starts_with(['=', '+', '@', '\t', '\r'])
            || trimmed.starts_with(['=', '+', '@'])
            || (trimmed.starts_with('-')
                && !{
                    let body = trimmed.strip_prefix('-').unwrap_or(trimmed);

                    {
                        let mut parts = body.splitn(2, '.');
                        let whole = parts.next().unwrap_or("");
                        let fraction = parts.next();
                        !whole.is_empty()
                            && whole.bytes().all(|byte| byte.is_ascii_digit())
                            && parts.next().is_none()
                            && fraction.is_none_or(|frac| {
                                !frac.is_empty() && frac.bytes().all(|byte| byte.is_ascii_digit())
                            })
                    }
                })
        {
            text = format!("'{text}");
        }
        format!("\"{}\"", text.replace('"', "\"\""))
    }
    let mut all: Vec<Vec<String>> = vec![headers.iter().map(|head| (*head).to_owned()).collect()];
    all.extend(rows.iter().cloned());
    let lines: Vec<String> = all
        .iter()
        .map(|row| row.iter().map(|value| cell(value)).collect::<Vec<_>>().join(","))
        .collect();
    let mut out = lines.join("\r\n");
    out.push_str("\r\n");
    out
}

/// TS `reportCsv` port over the snapshot result.
fn report_csv(result: &SnapshotResult) -> String {
    let mut rows: Vec<Vec<String>> = result
        .rows
        .iter()
        .map(|row| {
            vec![
                row.label.clone(),
                row.value.clone().unwrap_or_default(),
                row.unit.clone(),
            ]
        })
        .collect();
    if let Some(cash_flow) = &result.cash_flow {
        for key in ["opening", "operating", "investing", "financing", "change", "closing"] {
            let value = match key {
                "opening" => &cash_flow.opening,
                "operating" => &cash_flow.operating,
                "investing" => &cash_flow.investing,
                "financing" => &cash_flow.financing,
                "change" => &cash_flow.change,
                _ => &cash_flow.closing,
            };
            rows.push(vec![format!("Cash flow: {key}"), value.clone(), "money".to_owned()]);
        }
    }
    finance_csv(&["Row", "Amount", "Unit"], &rows)
}

/// Stored `result_json` string (TS `JSON.stringify(result)` key
/// order: id, definitionId, edition, chartId, startDate,
/// endDate, sourceHash, rows, cashFlow).
fn snapshot_result_json(result: &SnapshotResult) -> String {
    let mut rows = String::from("[");
    for (index, row) in result.rows.iter().enumerate() {
        if index > 0 {
            rows.push(',');
        }
        let mut ids = String::from("[");
        for (id_index, id) in row.journal_ids.iter().enumerate() {
            if id_index > 0 {
                ids.push(',');
            }
            ids.push_str(&json_string(id));
        }
        ids.push(']');
        rows.push_str(&format!(
            "{{\"key\":{},\"label\":{},\"value\":{},\"minor\":{},\"unit\":{},\"journalIds\":{}}}",
            json_string(&row.key),
            json_string(&row.label),
            row.value.as_ref().map_or_else(|| "null".to_owned(), |value| json_string(value)),
            row.minor.map_or_else(|| "null".to_owned(), |minor| minor.to_string()),
            json_string(&row.unit),
            ids,
        ));
    }
    rows.push(']');
    let cash = match &result.cash_flow {
        None => "null".to_owned(),
        Some(cash_flow) => {
            let mut trace = String::from("[");
            for (index, item) in cash_flow.trace.iter().enumerate() {
                if index > 0 {
                    trace.push(',');
                }
                trace.push_str(&format!(
                    "{{\"journalId\":{},\"kind\":{},\"minor\":{}}}",
                    json_string(&item.journal_id),
                    json_string(&item.kind),
                    item.minor,
                ));
            }
            trace.push(']');
            format!(
                "{{\"opening\":{},\"operating\":{},\"investing\":{},\"financing\":{},\"change\":{},\"closing\":{},\"trace\":{}}}",
                json_string(&cash_flow.opening),
                json_string(&cash_flow.operating),
                json_string(&cash_flow.investing),
                json_string(&cash_flow.financing),
                json_string(&cash_flow.change),
                json_string(&cash_flow.closing),
                trace,
            )
        }
    };
    format!(
        "{{\"id\":{},\"definitionId\":{},\"edition\":{},\"chartId\":{},\"startDate\":{},\"endDate\":{},\"sourceHash\":{},\"rows\":{},\"cashFlow\":{}}}",
        json_string(&result.id),
        json_string(&result.definition_id),
        result.edition,
        json_string(&result.chart_id),
        json_string(&result.start_date),
        json_string(&result.end_date),
        json_string(&result.source_hash),
        rows,
        cash,
    )
}

fn parse_snapshot_result(
    raw: &str,
    definition_id: &str,
    edition: i64,
    chart_id: &str,
    input: &ReportSnapshotInput,
) -> Result<SnapshotResult, Error> {
    let value: Value = serde_json::from_str(raw).map_err(|_| unavailable())?;
    let rows = value
        .get("rows")
        .and_then(Value::as_array)
        .ok_or_else(unavailable)?;
    let mut parsed_rows = Vec::with_capacity(rows.len());
    for row in rows {
        parsed_rows.push(ReportValueRow {
            key: row.get("key").and_then(Value::as_str).ok_or_else(unavailable)?.to_owned(),
            label: row.get("label").and_then(Value::as_str).ok_or_else(unavailable)?.to_owned(),
            value: row.get("value").and_then(Value::as_str).map(ToOwned::to_owned),
            minor: row.get("minor").and_then(Value::as_i64),
            unit: row.get("unit").and_then(Value::as_str).ok_or_else(unavailable)?.to_owned(),
            journal_ids: row
                .get("journalIds")
                .and_then(Value::as_array)
                .ok_or_else(unavailable)?
                .iter()
                .map(|id| id.as_str().ok_or_else(unavailable).map(ToOwned::to_owned))
                .collect::<Result<Vec<String>, Error>>()?,
        });
    }
    let cash_flow = match value.get("cashFlow") {
        Some(Value::Null) | None => None,
        Some(cash) => {
            let mut trace = Vec::new();
            for item in cash
                .get("trace")
                .and_then(Value::as_array)
                .ok_or_else(unavailable)?
            {
                trace.push(CashFlowTraceRow {
                    journal_id: item.get("journalId").and_then(Value::as_str).ok_or_else(unavailable)?.to_owned(),
                    kind: item.get("kind").and_then(Value::as_str).ok_or_else(unavailable)?.to_owned(),
                    minor: item.get("minor").and_then(Value::as_i64).ok_or_else(unavailable)?,
                });
            }
            Some(CashFlowResult {
                opening: cash.get("opening").and_then(Value::as_str).ok_or_else(unavailable)?.to_owned(),
                operating: cash.get("operating").and_then(Value::as_str).ok_or_else(unavailable)?.to_owned(),
                investing: cash.get("investing").and_then(Value::as_str).ok_or_else(unavailable)?.to_owned(),
                financing: cash.get("financing").and_then(Value::as_str).ok_or_else(unavailable)?.to_owned(),
                change: cash.get("change").and_then(Value::as_str).ok_or_else(unavailable)?.to_owned(),
                closing: cash.get("closing").and_then(Value::as_str).ok_or_else(unavailable)?.to_owned(),
                trace,
            })
        }
    };
    Ok(SnapshotResult {
        id: value.get("id").and_then(Value::as_str).ok_or_else(unavailable)?.to_owned(),
        definition_id: definition_id.to_owned(),
        edition,
        chart_id: chart_id.to_owned(),
        start_date: input.start_date.clone(),
        end_date: input.end_date.clone(),
        source_hash: value
            .get("sourceHash")
            .and_then(Value::as_str)
            .ok_or_else(unavailable)?
            .to_owned(),
        rows: parsed_rows,
        cash_flow,
    })
}

pub async fn snapshot_financial_report(
    c: &mut PgConnection,
    actor: &FinancePlanCommandActor,
    facts: &FinancePlanCommandFacts,
    command: &CommandKey,
    definition_id: &str,
    input: &ReportSnapshotInput,
    now: i64,
) -> Result<SnapshotResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_write(facts)?;
    require_company_scope(actor)?;
    validate_snapshot_input(input)?;
    let input_json = snapshot_input_json(input);
    if let Some(raw) = replay_decide(
        c,
        actor,
        command,
        SNAPSHOT_OPERATION,
        definition_id,
        &input_json,
    )
    .await?
    {
        // Replay returns the stored result; edition/chart are
        // re-read from it inside parse (definition row may have
        // moved on, exactly like the TS stored replay).
        let value: Value = serde_json::from_str(&raw).map_err(|_| unavailable())?;
        let edition = value.get("edition").and_then(Value::as_i64).ok_or_else(unavailable)?;
        let chart_id = value
            .get("chartId")
            .and_then(Value::as_str)
            .ok_or_else(unavailable)?
            .to_owned();
        return parse_snapshot_result(&raw, definition_id, edition, &chart_id, input);
    }
    let row = get_plan_approved(c, &actor.company_id, definition_id, "report")
        .await?
        .ok_or_else(|| {
            rule(404, "APPROVED_PLAN_NOT_FOUND", "Select an approved Company edition.")
        })?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("finance-book-{}", row.chart_id))
        .execute(&mut *c)
        .await?;
    let lines = get_plan_ledger(c, &actor.company_id, &row.chart_id, &input.end_date).await?;
    let parsed_dims: Vec<BTreeMap<String, String>> = lines.iter().map(line_dimensions).collect::<Result<_, _>>()?;
    let (definitions, cash_policy) = definition_rows(&row.content_json)?;
    let source_hash = sha256_hex(&ledger_json(&lines));
    let rows = report_values(&definitions, &lines, &parsed_dims, &input.start_date)?;
    let cash_flow = match &cash_policy {
        None => None,
        Some(policy) => Some(calculate_cash_flow(&lines, &input.start_date, policy)?),
    };
    let snapshot_id = fresh_id(c).await?;
    let result = SnapshotResult {
        id: snapshot_id.clone(),
        definition_id: definition_id.to_owned(),
        edition: row.edition,
        chart_id: row.chart_id.clone(),
        start_date: input.start_date.clone(),
        end_date: input.end_date.clone(),
        source_hash: source_hash.clone(),
        rows,
        cash_flow,
    };
    let csv = report_csv(&result);
    let export_hash = sha256_hex(&csv);
    let inserted = sqlx::query(
        "INSERT INTO finance_report_snapshots(id,company_id,definition_id,start_date,end_date,result_json,source_hash,created_by,created_at,export_content,export_sha256) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
    )
    .bind(&snapshot_id)
    .bind(&actor.company_id)
    .bind(definition_id)
    .bind(&input.start_date)
    .bind(&input.end_date)
    .bind(snapshot_result_json(&result))
    .bind(&source_hash)
    .bind(&actor.user_id)
    .bind(now)
    .bind(csv)
    .bind(export_hash)
    .execute(&mut *c)
    .await?;
    if inserted.rows_affected() != 1 {
        return Err(unavailable());
    }
    let hash = fingerprint(actor, SNAPSHOT_OPERATION, definition_id, &input_json);
    commit_receipt(
        c,
        ReceiptCommit {
            actor,
            operation: SNAPSHOT_OPERATION,
            record_id: definition_id,
            version: row.version,
            request_hash: &hash,
            command,
            now,
            result: &result,
        },
    )
    .await?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> FinancePlanCommandActor {
        FinancePlanCommandActor {
            user_id: "reviewer".to_owned(),
            assignment_id: "assignment".to_owned(),
            role: "finance_approver".to_owned(),
            authority: None,
            iam: None,
            company_id: "company".to_owned(),
            branch_id: None,
            department_id: None,
            person_user_ids: vec!["reviewer-alias".to_owned()],
        }
    }

    fn facts() -> FinancePlanCommandFacts {
        FinancePlanCommandFacts {
            has_write_permission: true,
            has_approve_permission: true,
            purchased: true,
            enforcement_disabled: false,
        }
    }

    fn business_code(error: &Error) -> &str {
        match error {
            Error::Business(error) => &error.code,
            Error::Persistence(_) => "PERSISTENCE",
        }
    }

    #[test]
    fn authorize_checks_purchase_before_permission() {
        let denied = FinancePlanCommandFacts {
            has_write_permission: true,
            has_approve_permission: true,
            purchased: false,
            enforcement_disabled: false,
        };
        let error = authorize_write(&denied).unwrap_err();
        assert_eq!(business_code(&error), "PACKAGE_REQUIRED");
        let no_write = FinancePlanCommandFacts {
            has_write_permission: false,
            ..facts()
        };
        assert_eq!(
            business_code(&authorize_write(&no_write).unwrap_err()),
            "PERMISSION_REQUIRED"
        );
        assert!(authorize_write(&facts()).is_ok());
        assert!(authorize_decide(&facts()).is_ok());
    }

    #[test]
    fn company_scope_rejects_branch_and_department_actors() {
        let mut scoped = actor();
        scoped.department_id = Some("department".to_owned());
        let error = require_company_scope(&scoped).unwrap_err();
        assert_eq!(business_code(&error), "COMPANY_FINANCE_REQUIRED");
        assert!(require_company_scope(&actor()).is_ok());
    }

    #[test]
    fn same_person_covers_linked_aliases() {
        assert!(same_person(&actor(), "reviewer"));
        assert!(same_person(&actor(), "reviewer-alias"));
        assert!(!same_person(&actor(), "preparer"));
    }

    #[test]
    fn budget_base_json_omits_absent_optionals() {
        let input = BudgetEditionInput {
            chart_id: "chart-1".to_owned(),
            name: "Budget 2026".to_owned(),
            parent_id: None,
            expected_version: None,
            year: 2026,
            lines: vec![BudgetLineInput {
                account_id: "acc-1".to_owned(),
                month: "2026-01".to_owned(),
                amount: "10.00".to_owned(),
                dimensions: BTreeMap::new(),
            }],
        };
        assert_eq!(
            budget_base_json(&input, "Budget 2026"),
            "{\"chartId\":\"chart-1\",\"name\":\"Budget 2026\",\"year\":2026,\"lines\":[{\"accountId\":\"acc-1\",\"month\":\"2026-01\",\"amount\":\"10.00\",\"dimensions\":{}}]}"
        );
    }

    #[test]
    fn decision_reason_floor_is_three_trimmed() {
        let short = PlanDecisionInput {
            expected_version: 1,
            reason: " ok ".to_owned(),
        };
        assert!(validate_decision_input(&short).is_err());
        let ok = PlanDecisionInput {
            expected_version: 1,
            reason: " Approved plan ".to_owned(),
        };
        assert_eq!(validate_decision_input(&ok).unwrap(), "Approved plan");
    }

    #[test]
    fn csv_rows_parse_quoted_and_dimension_columns() {
        let rows = finance_csv_rows(
            "account,month,amount,dimension:branch\n\"ACC-1\",\"2026-01\",\"10.00\",\"HQ\"\n",
        )
        .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].get("account").map(String::as_str), Some("ACC-1"));
        assert_eq!(rows[0].get("dimension:branch").map(String::as_str), Some("HQ"));
        assert!(finance_csv_rows("account,month\n").is_err());
    }

    #[test]
    fn multiply_bps_rounds_half_away() {
        assert_eq!(multiply_bps(BigInt::from(100), 10_050), BigInt::from(101));
        assert_eq!(multiply_bps(BigInt::from(-100), 10_050), BigInt::from(-101));
        assert_eq!(multiply_bps(BigInt::from(100), 9_949), BigInt::from(99));
    }

    #[test]
    fn next_month_rolls_year() {
        assert_eq!(next_month("2026-11", 0), "2026-11");
        assert_eq!(next_month("2026-11", 3), "2027-02");
    }
}
