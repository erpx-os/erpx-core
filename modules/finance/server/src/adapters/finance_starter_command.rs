//! Native Finance starter configuration command (Thai services preset).
//!
//! Owner successor of the retained TS chain
//! `application/starter.ts` over `adapters/finance-starter.ts` for
//! `POST .../finance/setup/starter` (201): one Company-scoped chart,
//! preset accounts, the first-month period and optional cost-center /
//! department dimensions, committed as one workflow command.
//! Reads execute the registered starter plans verbatim; writes execute
//! the collaboration starter statement builders verbatim on the
//! caller's serializable unit, guarded by
//! `finance_guard_starter_chart_absent`, then write the single ledger
//! receipt (`finance.starter.create`).
//!
//! Organization facts (company lock row, branch/department nodes) are
//! Organization-owner reads supplied through
//! [`StarterOrganizationPort`]; composition implements it with the
//! Organization lock/statement registry. Composition also owns the
//! session, the `finance.write` grant, the purchase decision and the
//! serializable unit; this module rechecks the decided facts and
//! never mints authority.
use super::company_money_read::company_currency_scale;
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use super::native_finance_read_sql::{
    FINANCE_GUARD_STARTER_CHART_ABSENT, FINANCE_RD_STARTER_CHART_EXISTS,
    FINANCE_RD_STARTER_OVERLAPPING_PERIOD, guard_statement, read_statement,
};
use crate::application::finance_owner_write::{OwnerWriteRepository, execute_command};
use erpx_collaboration_server::public::notification_statement::{
    NotificationStatementInput, finance_starter_account_statement, finance_starter_chart_statement,
    finance_starter_dimension_statement, finance_starter_dimension_value_statement,
    finance_starter_period_statement,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};
use std::future::Future;
use std::pin::Pin;

type Error = PgTransactionError<BusinessError>;

/// Exact browser request shape of `financeStarterSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FinanceStarterInput {
    pub expected_version: i64,
    pub preset: String,
    pub name: String,
    pub first_month: String,
    pub organization_dimensions: Option<bool>,
    pub reason: String,
}

/// Starter result retained by the TS commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct FinanceStarterResult {
    pub id: String,
    #[serde(rename = "periodId")]
    pub period_id: String,
    pub currency: String,
    pub preset: String,
    pub version: i64,
    #[serde(rename = "accountCount")]
    pub account_count: i64,
    #[serde(rename = "policyReviewRequired")]
    pub policy_review_required: bool,
}

/// The decided Finance actor (organization ids only).
#[derive(Clone, Debug)]
pub struct StarterCommandActor {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub authority: Option<Value>,
    pub iam: Option<Value>,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// Facts composition already proved: the `finance.write` grant, the
/// Company scope (TS `scope.kind === 'holding'`), and the
/// `finance.accounting` purchase decision for `new-work`. When package
/// enforcement is disabled the purchase fact is ignored.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StarterCommandFacts {
    pub has_write_permission: bool,
    pub company_scoped: bool,
    pub purchased: bool,
    pub enforcement_disabled: bool,
}

/// One Organization branch/department node (starter dimension source).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StarterOrganizationNode {
    pub id: String,
    pub kind: String,
    pub display_name: String,
}

/// Organization-owner port: Company lock row existence and the
/// branch/department node list for dimension seeding.
pub trait StarterOrganizationPort: Send + Sync {
    fn lock_company<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<bool, Error>> + Send + 'a>>;

    fn organization_nodes<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<StarterOrganizationNode>, Error>> + Send + 'a>>;
}

/// Validated starter facts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedStarter {
    pub preset: String,
    pub name: String,
    pub first_month: String,
    pub organization_dimensions: bool,
    pub reason: String,
}

struct StarterAccount {
    code: &'static str,
    name: &'static str,
    category: &'static str,
    control_kind: &'static str,
}

/// Retained `thaiFinanceStarterAccounts` preset chart (23 accounts).
const STARTER_ACCOUNTS: &[StarterAccount] = &[
    StarterAccount {
        code: "1100",
        name: "Operating bank",
        category: "asset",
        control_kind: "bank",
    },
    StarterAccount {
        code: "1200",
        name: "Trade receivables",
        category: "asset",
        control_kind: "receivable",
    },
    StarterAccount {
        code: "1400",
        name: "Input VAT pending eligibility review",
        category: "asset",
        control_kind: "none",
    },
    StarterAccount {
        code: "1500",
        name: "Equipment cost",
        category: "asset",
        control_kind: "none",
    },
    StarterAccount {
        code: "1590",
        name: "Accumulated depreciation",
        category: "asset",
        control_kind: "none",
    },
    StarterAccount {
        code: "1600",
        name: "Right-of-use assets",
        category: "asset",
        control_kind: "none",
    },
    StarterAccount {
        code: "1690",
        name: "Accumulated right-of-use depreciation",
        category: "asset",
        control_kind: "none",
    },
    StarterAccount {
        code: "2100",
        name: "Trade payables",
        category: "liability",
        control_kind: "payable",
    },
    StarterAccount {
        code: "2200",
        name: "Output VAT",
        category: "liability",
        control_kind: "none",
    },
    StarterAccount {
        code: "2300",
        name: "Deferred service revenue",
        category: "liability",
        control_kind: "none",
    },
    StarterAccount {
        code: "2400",
        name: "Lease liabilities",
        category: "liability",
        control_kind: "none",
    },
    StarterAccount {
        code: "2500",
        name: "Loan principal",
        category: "liability",
        control_kind: "none",
    },
    StarterAccount {
        code: "3100",
        name: "Share capital",
        category: "equity",
        control_kind: "none",
    },
    StarterAccount {
        code: "3200",
        name: "Retained earnings",
        category: "equity",
        control_kind: "none",
    },
    StarterAccount {
        code: "3990",
        name: "Fiscal profit transfer",
        category: "equity",
        control_kind: "none",
    },
    StarterAccount {
        code: "4100",
        name: "Service revenue",
        category: "revenue",
        control_kind: "none",
    },
    StarterAccount {
        code: "5100",
        name: "Operating expenses",
        category: "expense",
        control_kind: "none",
    },
    StarterAccount {
        code: "5200",
        name: "Depreciation expense",
        category: "expense",
        control_kind: "none",
    },
    StarterAccount {
        code: "5300",
        name: "Interest expense",
        category: "expense",
        control_kind: "none",
    },
    StarterAccount {
        code: "7100",
        name: "Foreign exchange gains",
        category: "other_income",
        control_kind: "none",
    },
    StarterAccount {
        code: "7200",
        name: "Foreign exchange losses",
        category: "other_expense",
        control_kind: "none",
    },
    StarterAccount {
        code: "7300",
        name: "Asset disposal gains",
        category: "other_income",
        control_kind: "none",
    },
    StarterAccount {
        code: "7400",
        name: "Asset disposal losses",
        category: "other_expense",
        control_kind: "none",
    },
];

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_STARTER_COMMAND_UNAVAILABLE",
        "The starter command is unavailable.",
    )
    .into()
}

fn invalid(code: &'static str, message: &'static str) -> Error {
    BusinessError::invalid(code, message).into()
}

fn conflict(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Conflict, code, message).into()
}

fn forbidden(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Forbidden, code, message).into()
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

/// Snapshot lock for the starter tables.
pub async fn lock_finance_starter_command_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_charts,finance_accounts,finance_periods,\
         finance_dimension_definitions,finance_dimension_values IN SHARE MODE",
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

fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn trimmed_range(value: &str, min: usize, max: usize) -> Option<String> {
    let trimmed = value.trim();
    (min..=max)
        .contains(&utf16_len(trimmed))
        .then(|| trimmed.to_owned())
}

/// Mirror `financeStarterSchema` (expectedVersion pinned to 0).
pub fn validate_starter_input(
    input: &FinanceStarterInput,
) -> Result<PreparedStarter, BusinessError> {
    let name = trimmed_range(&input.name, 2, 120);
    let reason = trimmed_range(&input.reason, 10, 2000);
    let first_month_ok = input.first_month.chars().count() == 7
        && input.first_month.as_bytes().get(4) == Some(&b'-')
        && input.first_month[..4].bytes().all(|b| b.is_ascii_digit())
        && input.first_month[5..].bytes().all(|b| b.is_ascii_digit())
        && (1..=12).contains(&input.first_month[5..].parse::<i64>().unwrap_or(0));
    if input.expected_version != 0
        || input.preset != "thai_services_v1"
        || name.is_none()
        || reason.is_none()
        || !first_month_ok
    {
        return Err(BusinessError::invalid(
            "VALIDATION_FAILED",
            "Review the starter configuration details.",
        ));
    }
    Ok(PreparedStarter {
        preset: input.preset.clone(),
        name: name.unwrap(),
        first_month: input.first_month.clone(),
        organization_dimensions: input.organization_dimensions.unwrap_or(true),
        reason: reason.unwrap(),
    })
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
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

fn optional_string(value: &Option<String>) -> String {
    value
        .as_deref()
        .map_or_else(|| "null".to_owned(), json_string)
}

fn fingerprint(
    actor: &StarterCommandActor,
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

fn authority_value(actor: &StarterCommandActor) -> Value {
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

fn actor_coherent(actor: &StarterCommandActor) -> bool {
    !actor.user_id.is_empty()
        && !actor.assignment_id.is_empty()
        && !actor.company_id.is_empty()
        && actor.company_id.encode_utf16().count() <= 200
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

fn control_value(kind: &str) -> i64 {
    i64::from(kind != "none")
}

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

async fn json_exists(c: &mut PgConnection, kind: &str, binds: &[&str]) -> Result<bool, Error> {
    let plan = read_statement(kind).ok_or_else(unavailable)?;
    if plan.bind_count != binds.len() {
        return Err(unavailable());
    }
    let sql = format!(
        "SELECT to_jsonb(t)::text FROM ({}) t",
        postgres_sql(plan.sql)
    );
    let mut statement = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(sql));
    for bind in binds {
        statement = statement.bind(*bind);
    }
    let rows = statement
        .fetch_all(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    Ok(!rows.is_empty())
}

fn statement_input(company_id: &str, values: &[Value]) -> NotificationStatementInput {
    NotificationStatementInput {
        company_id: company_id.to_owned(),
        values_json: Some(serde_json::to_string(&values).unwrap_or_default()),
        ..Default::default()
    }
}

async fn exec_built(
    c: &mut PgConnection,
    built: erpx_collaboration_server::public::notification_statement::NotificationStatement,
) -> Result<u64, Error> {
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

struct ReceiptCommit<'a> {
    key: &'a CommandKey,
    now: i64,
    operation: &'a str,
    record_id: &'a str,
    request_hash: &'a str,
    result: &'a FinanceStarterResult,
}

fn receipt_values(operation: &str, record_id: &str, user_id: &str, now: i64, key: &str) -> Vec<Value> {
    vec![
        json!(operation),
        json!(record_id),
        json!("1"),
        json!(user_id),
        json!(now.to_string()),
        json!("command"),
        json!("receipt"),
        json!(key),
    ]
}

async fn commit_receipt(
    c: &mut PgConnection,
    actor: &StarterCommandActor,
    input: ReceiptCommit<'_>,
) -> Result<FinanceStarterResult, Error> {
    let ReceiptCommit {
        key,
        now,
        operation,
        record_id,
        request_hash,
        result,
    } = input;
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
        receipt_values(operation, record_id, &actor.user_id, now, key.as_str()),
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

fn starter_input_json(prepared: &PreparedStarter) -> String {
    format!(
        "{{\"expectedVersion\":0,\"preset\":{},\"name\":{},\"firstMonth\":{},\"organizationDimensions\":{},\"reason\":{}}}",
        json_string(&prepared.preset),
        json_string(&prepared.name),
        json_string(&prepared.first_month),
        prepared.organization_dimensions,
        json_string(&prepared.reason),
    )
}

fn month_period(first_month: &str) -> Result<(String, String, String), BusinessError> {
    let year: i64 = first_month[..4].parse().map_err(|_| {
        BusinessError::invalid(
            "VALIDATION_FAILED",
            "Review the starter configuration details.",
        )
    })?;
    let month: i64 = first_month[5..].parse().map_err(|_| {
        BusinessError::invalid(
            "VALIDATION_FAILED",
            "Review the starter configuration details.",
        )
    })?;
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    let start = format!("{first_month}-01");
    let end = format!("{first_month}-{days:02}");
    Ok((start, end, first_month.to_owned()))
}

/// Create the starter configuration. Retained order: purchase + write +
/// Company scope, schema validation, replay (record = starter chart
/// id), money-scale (THB two-decimal) proof, Company lock row, existing
/// chart refusal, first-month computation, overlapping-period refusal,
/// organization dimensions, chart-absent guard, steps, receipt. A
/// unique race on the deterministic chart id maps to
/// `STARTER_CONFIGURATION_CONFLICT` (23505), like the TS adapter.
pub async fn create_finance_starter(
    c: &mut PgConnection,
    actor: &StarterCommandActor,
    facts: &StarterCommandFacts,
    organization: &dyn StarterOrganizationPort,
    command: &CommandKey,
    input: &FinanceStarterInput,
    now: i64,
) -> Result<FinanceStarterResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(forbidden(
            "PACKAGE_REQUIRED",
            "An accounting product or included foundation is required.",
        ));
    }
    if !facts.has_write_permission {
        return Err(forbidden(
            "PERMISSION_REQUIRED",
            "Your selected role does not grant this permission.",
        ));
    }
    if !facts.company_scoped {
        return Err(forbidden(
            "COMPANY_FINANCE_REQUIRED",
            "Starter configuration requires a Company Finance assignment.",
        ));
    }
    let prepared = validate_starter_input(input).map_err(Error::from)?;
    let chart_id = format!("starter-chart-{}", actor.company_id);
    let request_hash = fingerprint(
        actor,
        "finance.starter.create",
        &chart_id,
        &starter_input_json(&prepared),
    );
    if let Some(previous) =
        replay::<FinanceStarterResult>(c, command, "finance.starter.create", &request_hash).await?
    {
        return Ok(previous);
    }
    let scale = company_currency_scale(c, &actor.company_id, "THB")
        .await
        .map_err(|_| unavailable())?;
    let effective_scale = scale.unwrap_or(2);
    if effective_scale != 2 {
        return Err(invalid(
            "FINANCE_CURRENCY_SCALE_UNSUPPORTED",
            "This Finance ledger currently accepts currencies with two minor-unit decimals. Historical amounts retain their recorded scale; use a supported currency for a new document.",
        ));
    }
    if !organization.lock_company(c, &actor.company_id).await? {
        return Err(unavailable());
    }
    if json_exists(c, FINANCE_RD_STARTER_CHART_EXISTS, &[&actor.company_id]).await? {
        return Err(conflict(
            "STARTER_CONFIGURATION_EXISTS",
            "This Company already has a Finance chart. Starter configuration is only for a Company without one.",
        ));
    }
    let (start, end, _label) = month_period(&prepared.first_month).map_err(Error::from)?;
    if json_exists(
        c,
        FINANCE_RD_STARTER_OVERLAPPING_PERIOD,
        &[&actor.company_id, &end, &start],
    )
    .await?
    {
        return Err(conflict(
            "STARTER_PERIOD_OVERLAP",
            "The selected first month overlaps an existing accounting period.",
        ));
    }
    let nodes = if prepared.organization_dimensions {
        organization
            .organization_nodes(c, &actor.company_id)
            .await?
    } else {
        Vec::new()
    };
    if !guard_ok(
        c,
        FINANCE_GUARD_STARTER_CHART_ABSENT,
        &[json!(actor.company_id)],
    )
    .await?
    {
        return Err(unavailable());
    }
    let company = CompanyId::new(actor.company_id.clone()).map_err(|_| unavailable())?;
    let chart = finance_starter_chart_statement(
        c,
        &company,
        &statement_input(
            &actor.company_id,
            &[
                json!(chart_id),
                json!(actor.company_id),
                json!(prepared.name),
                json!(actor.user_id),
                json!(now),
                json!(now),
            ],
        ),
    )
    .await
    .map_err(|_| unavailable())?;
    if exec_built(c, chart).await.is_err() {
        return Err(conflict(
            "STARTER_CONFIGURATION_CONFLICT",
            "This Company starter configuration was just created. Refresh the Finance workspace.",
        ));
    }
    for account in STARTER_ACCOUNTS {
        let is_control = control_value(account.control_kind);
        let built = finance_starter_account_statement(
            c,
            &company,
            &statement_input(
                &actor.company_id,
                &[
                    json!(format!("{chart_id}-{}", account.code)),
                    json!(chart_id),
                    json!(actor.company_id),
                    json!(account.code),
                    json!(account.name),
                    json!(account.category),
                    json!(is_control),
                    json!(account.control_kind),
                    json!(now),
                    json!(now),
                ],
            ),
        )
        .await
        .map_err(|_| unavailable())?;
        exec_built(c, built).await?;
    }
    let period_id = format!(
        "starter-period-{}-{}",
        actor.company_id, prepared.first_month
    );
    let built = finance_starter_period_statement(
        c,
        &company,
        &statement_input(
            &actor.company_id,
            &[
                json!(period_id),
                json!(actor.company_id),
                json!(prepared.first_month),
                json!(start),
                json!(end),
                json!(now),
            ],
        ),
    )
    .await
    .map_err(|_| unavailable())?;
    exec_built(c, built).await?;
    if prepared.organization_dimensions {
        for kind in ["branch", "department"] {
            let kind_nodes: Vec<&StarterOrganizationNode> =
                nodes.iter().filter(|node| node.kind == kind).collect();
            if kind_nodes.is_empty() {
                continue;
            }
            let dimension_id = format!("starter-{}-{kind}", actor.company_id);
            let dimension_name = if kind == "branch" {
                "Branch"
            } else {
                "Department"
            };
            let built = finance_starter_dimension_statement(
                c,
                &company,
                &statement_input(
                    &actor.company_id,
                    &[
                        json!(dimension_id),
                        json!(actor.company_id),
                        json!(kind),
                        json!(dimension_name),
                        json!(actor.user_id),
                        json!(now),
                    ],
                ),
            )
            .await
            .map_err(|_| unavailable())?;
            exec_built(c, built).await?;
            for node in kind_nodes {
                let built = finance_starter_dimension_value_statement(
                    c,
                    &company,
                    &statement_input(
                        &actor.company_id,
                        &[
                            json!(format!("{dimension_id}-{}", node.id)),
                            json!(actor.company_id),
                            json!(dimension_id),
                            json!(node.id),
                            json!(node.display_name.chars().take(160).collect::<String>()),
                            json!(now),
                        ],
                    ),
                )
                .await
                .map_err(|_| unavailable())?;
                exec_built(c, built).await?;
            }
        }
    }
    let result = FinanceStarterResult {
        id: chart_id.clone(),
        period_id,
        currency: "THB".to_owned(),
        preset: prepared.preset.clone(),
        version: 1,
        account_count: STARTER_ACCOUNTS.len() as i64,
        policy_review_required: true,
    };
    commit_receipt(
        c,
        actor,
        ReceiptCommit {
            key: command,
            now,
            operation: "finance.starter.create",
            record_id: &chart_id,
            request_hash: &request_hash,
            result: &result,
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starter_schema_mirror_pins_preset_and_month() {
        let prepared = validate_starter_input(&FinanceStarterInput {
            expected_version: 0,
            preset: "thai_services_v1".to_owned(),
            name: " Acme Books ".to_owned(),
            first_month: "2025-01".to_owned(),
            organization_dimensions: None,
            reason: "Opening the Company books".to_owned(),
        })
        .unwrap();
        assert_eq!(prepared.name, "Acme Books");
        assert!(prepared.organization_dimensions);
        assert!(
            validate_starter_input(&FinanceStarterInput {
                expected_version: 1,
                preset: "thai_services_v1".to_owned(),
                name: "Acme Books".to_owned(),
                first_month: "2025-01".to_owned(),
                organization_dimensions: None,
                reason: "Opening the Company books".to_owned(),
            })
            .is_err()
        );
        assert!(
            validate_starter_input(&FinanceStarterInput {
                expected_version: 0,
                preset: "other".to_owned(),
                name: "Acme Books".to_owned(),
                first_month: "2025-01".to_owned(),
                organization_dimensions: None,
                reason: "Opening the Company books".to_owned(),
            })
            .is_err()
        );
    }

    #[test]
    fn first_month_period_bounds_match_js_dates() {
        assert_eq!(
            month_period("2025-01").unwrap(),
            (
                "2025-01-01".to_owned(),
                "2025-01-31".to_owned(),
                "2025-01".to_owned()
            )
        );
        assert_eq!(month_period("2024-02").unwrap().1, "2024-02-29");
        assert_eq!(month_period("2025-02").unwrap().1, "2025-02-28");
        assert_eq!(month_period("2025-12").unwrap().1, "2025-12-31");
        assert_eq!(STARTER_ACCOUNTS.len(), 23);
    }

    #[test]
    fn guard_sql_wraps_raw_condition_as_select() {
        let guard = guard_statement(FINANCE_GUARD_STARTER_CHART_ABSENT).unwrap();
        assert_eq!(
            guard_sql(guard.condition),
            "SELECT (NOT EXISTS(SELECT 1 FROM finance_charts WHERE company_id=$1))"
        );
        assert_eq!(
            guard_sql("EXISTS(SELECT 1 FROM t WHERE id=?) AND x=?"),
            "SELECT (EXISTS(SELECT 1 FROM t WHERE id=$1) AND x=$2)"
        );
    }

    #[test]
    fn control_value_binds_bigint_one_or_zero() {
        for kind in ["bank", "receivable", "payable"] {
            let value = json!(control_value(kind));
            assert_eq!(value.as_i64(), Some(1));
            assert_eq!(value.as_bool(), None);
        }
        let value = json!(control_value("none"));
        assert_eq!(value.as_i64(), Some(0));
        assert_eq!(value.as_bool(), None);
        assert_eq!(
            STARTER_ACCOUNTS
                .iter()
                .filter(|a| control_value(a.control_kind) == 1)
                .count(),
            3
        );
    }

    #[test]
    fn receipt_values_match_admitted_statement_arity() {
        let values = receipt_values(
            "finance.starter.create",
            "starter-chart-company",
            "fixture-a",
            123,
            "starter-org-dims-0001",
        );
        let sql = crate::adapters::finance_owner_write::statement_sql(
            "finance_command_receipt",
            values.len(),
        )
        .unwrap();
        assert_eq!(sql.matches('?').count(), values.len());
        assert_eq!(values.len(), 8);
    }
}
