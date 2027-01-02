//! Native Finance revenue-recognition run commands.
//!
//! Owner successors of the retained TS chain in
//! `application/business-contracts.ts` (`prepareRecognitionRun` /
//! `decideRecognitionRun` / `reverseRecognitionRun` over
//! `adapters/finance-business-contracts.ts`) for
//! `POST .../finance/recognition-plans` (201),
//! `POST .../finance/recognition-plans/{id}/post|reject` (200)
//! and `POST .../finance/recognition-plans/{id}/reverse` (200).
//! The reads execute the registered plans
//! `finance_rd_contract_bill_source`,
//! `finance_rd_contract_posted_correction`,
//! `finance_rd_contract_recognition_invoice`,
//! `finance_rd_contract_open_period`,
//! `finance_rd_contract_recognition_item_exists`,
//! `finance_rd_contract_recognition_row`,
//! `finance_rd_contract_posted_recognition_row` and the C5b
//! configuration plans verbatim on the caller's serializable
//! unit. Writes execute with typed binds using the exact
//! admitted statement SQL (`prepare_recognition`,
//! `decide_recognition`, `reverse_recognition`) plus posted
//! journals through the local journal helpers in this module
//! (landed instrument shape);
//! receipts ride the admitted `finance_command_receipt` kind
//! (landed C2/C3 shape). Record ids are the TS key-derived ids
//! (`recognition-{key}`, `owned-reversal-{key}`). Composition
//! owns the session, the `finance.write`/`finance.approve`
//! permissions, the `finance.accounting` purchase decisions
//! (settle-existing for all three operations; the TS wrappers
//! pass no capability, so the purchase-boundary default applies)
//! and the serializable unit; this module rechecks the decided
//! facts and, on prepare only, the `business_contracts` tool
//! gate (TS decide/reverse carry no tool gate).
use super::company_money_read::company_currency_scales;
use super::finance_business_contract_command::{
    BusinessContractDecisionInput, BusinessContractInput, PreparedBusinessContract,
    validate_contract_input,
};
use super::money_snapshot::money_snapshot_scale;
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use crate::application::finance_owner_write::{OwnerWriteRepository, execute_command};
use crate::domain::money::{decimal_to_units, js_trim};
use erpx_platform_runtime_server::public::postgres::{
    PersistenceError, PgTransactionError,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use num_traits::ToPrimitive;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection, Row};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

type Error = PgTransactionError<BusinessError>;

const RECEIPT_KIND: &str = "finance_command_receipt";
const PREPARE_OPERATION: &str = "finance.recognition.prepare";
const MAX_SAFE: i64 = 9_007_199_254_740_991;

/// Organization-id actor for the owner fingerprint and the
/// independent-approver rule. Carries no session proof.
#[derive(Clone, Debug)]
pub struct FinanceRecognitionCommandActor {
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
/// `finance.approve` grants and the settle-existing purchase
/// decision. When enforcement is disabled the purchase fact is
/// ignored, exactly like the TS boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FinanceRecognitionCommandFacts {
    pub has_write_permission: bool,
    pub has_approve_permission: bool,
    pub purchased: bool,
    pub enforcement_disabled: bool,
}

/// Recognition prepare wire input (`recognitionRunSchema`).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecognitionPrepareInput {
    pub billing_run_id: String,
    pub item_key: String,
    pub period_id: String,
    pub entry_date: String,
    pub reason: String,
}

/// Recognition reversal wire input
/// (`recognitionReversalSchema` = decision + period/date).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecognitionReversalInput {
    #[serde(deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_safe_u64")]
    pub expected_version: u64,
    pub reason: String,
    pub period_id: String,
    pub entry_date: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparedRecognitionResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub amount: String,
    pub source_hash: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DecidedRecognitionResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub journal_id: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReversedRecognitionResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub reversal_journal_id: String,
}

struct JournalLineDraft {
    pub account_id: String,
    pub description: String,
    pub debit_minor: i64,
    pub credit_minor: i64,
    pub dimensions_json: String,
}

struct ConfigurationAccount {
    pub id: String,
    pub category: String,
    pub control_kind: String,
    pub currency: String,
    pub version: i64,
}

struct ConfigurationTaxCode {
    pub id: String,
    pub code: String,
    pub rate_micros: i64,
    pub effective_from: Option<String>,
    pub effective_to: Option<String>,
}

/// Typed projection of the TS `businessContractConfiguration`
/// return, in plan column order (draft-defined hash input; see
/// the lane REPORT decision D8).
struct ConfigurationEvidence {
    pub chart_id: String,
    pub chart_base_currency: String,
    pub chart_status: String,
    pub accounts: Vec<ConfigurationAccount>,
    pub party_version: i64,
    pub tax_code: Option<ConfigurationTaxCode>,
    pub dimensions: BTreeMap<String, String>,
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

fn sha256_hex(value: &str) -> String {
    let digest = Sha256::digest(value.as_bytes());
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

async fn scale_gate(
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

fn tool_disabled() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "FINANCE_TOOL_DISABLED",
        "Enable this Company tool in Finance setup before preparing new work.",
    )
    .into()
}

async fn require_business_contracts_tool(
    c: &mut PgConnection,
    company: &str,
) -> Result<(), Error> {
    let sql = plan_sql("finance_rd_company_tool_enabled", 2).await?;
    let enabled = read_exists(c, sql, vec![company, "business_contracts"]).await?;
    if !enabled {
        return Err(tool_disabled());
    }
    Ok(())
}

async fn fresh_id(c: &mut PgConnection) -> Result<String, Error> {
    let id: String = sqlx::query_scalar("SELECT gen_random_uuid()::text")
        .fetch_one(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    Ok(id)
}

/// Parse retained contract content and apply the TS merge
/// (`{...parsed, ...(pricing ? {pricing} : {}), ...(obligations ?
/// {obligations} : {})}` then `businessContractSchema.parse`).
/// Malformed stored content fails closed 503 (the TS Zod throw
/// surface is probed; see the lane REPORT).
/// Parse retained contract content (`businessContractSchema.parse`
/// over the stored body). Malformed stored content fails closed
/// 503 (the TS Zod throw surface is probed; see the lane REPORT).
fn stored_content(content_json: &str) -> Result<PreparedBusinessContract, Error> {
    let input: BusinessContractInput =
        serde_json::from_str(content_json).map_err(|_| unavailable())?;
    validate_contract_input(&input).map_err(|_| unavailable())
}

async fn configuration_evidence(
    c: &mut PgConnection,
    company: &str,
    contract: &PreparedBusinessContract,
) -> Result<ConfigurationEvidence, Error> {
    scale_gate(c, company, &contract.currency).await?;
    let chart_sql = plan_sql("finance_rd_contract_chart_point", 2).await?;
    let chart = sqlx::query(sqlx::AssertSqlSafe(chart_sql))
        .bind(&contract.chart_id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    let chart_status: Option<String> = chart.as_ref().and_then(|row| row.try_get("status").ok());
    let chart_base: Option<String> =
        chart.as_ref().and_then(|row| row.try_get("base_currency").ok());
    if chart.is_none()
        || chart_status.as_deref() != Some("active")
        || chart_base.as_deref() != Some(contract.currency.as_str())
    {
        return Err(rule(
            422,
            "CONTRACT_BOOK_INVALID",
            "Use an active primary book and its functional currency for business billing.",
        ));
    }
    let secondary_sql = plan_sql("finance_rd_contract_secondary_rule", 2).await?;
    if read_exists(c, secondary_sql, vec![company, &contract.chart_id]).await? {
        return Err(rule(
            422,
            "CONTRACT_PRIMARY_BOOK_REQUIRED",
            "Business invoices belong to the primary book.",
        ));
    }
    let mut ids: Vec<String> = Vec::new();
    let push_id = |id: &str, ids: &mut Vec<String>| {
        if !ids.iter().any(|existing| existing == id) {
            ids.push(id.to_owned());
        }
    };
    push_id(&contract.receivable_account_id, &mut ids);
    push_id(&contract.deferred_account_id, &mut ids);
    for obligation in &contract.obligations {
        push_id(&obligation.revenue_account_id, &mut ids);
    }
    if contract.tax_bps != 0
        && let Some(tax_account) = &contract.tax_account_id {
            push_id(tax_account, &mut ids);
        }
    let accounts_sql = plan_sql("finance_rd_contract_configuration_accounts", 3).await?;
    let account_rows = sqlx::query(sqlx::AssertSqlSafe(accounts_sql))
        .bind(company)
        .bind(&contract.chart_id)
        .bind(ids.join(","))
        .fetch_all(&mut *c)
        .await?;
    let mut accounts = Vec::with_capacity(account_rows.len());
    for row in &account_rows {
        accounts.push(ConfigurationAccount {
            id: row.try_get("id")?,
            category: row.try_get("category")?,
            control_kind: row.try_get("control_kind")?,
            currency: row.try_get("currency")?,
            version: row.try_get("version")?,
        });
    }
    let by_id = |id: &str| accounts.iter().find(|account| account.id == id);
    let mapping_ok = accounts.len() == ids.len()
        && accounts
            .iter()
            .all(|account| account.currency.as_str() == contract.currency.as_str())
        && by_id(&contract.receivable_account_id).is_some_and(|account| {
            account.control_kind == "receivable" && account.category == "asset"
        })
        && by_id(&contract.deferred_account_id)
            .is_some_and(|account| account.category == "liability")
        && contract.obligations.iter().all(|obligation| {
            by_id(&obligation.revenue_account_id)
                .is_some_and(|account| account.category == "revenue")
        })
        && contract.receivable_account_id != contract.deferred_account_id
        && contract.obligations.iter().all(|obligation| {
            obligation.revenue_account_id != contract.receivable_account_id
                && obligation.revenue_account_id != contract.deferred_account_id
        })
        && (contract.tax_bps == 0
            || contract.tax_account_id.as_ref().is_none_or(|tax_account| {
                tax_account != &contract.receivable_account_id
                    && tax_account != &contract.deferred_account_id
                    && contract
                        .obligations
                        .iter()
                        .all(|obligation| &obligation.revenue_account_id != tax_account)
            }));
    if !mapping_ok {
        return Err(rule(
            422,
            "CONTRACT_ACCOUNT_MAPPING_REQUIRED",
            "Map distinct receivable, deferred revenue, income and VAT accounts in this book.",
        ));
    }
    let customer_sql = plan_sql("finance_rd_contract_customer", 3).await?;
    let party = sqlx::query(sqlx::AssertSqlSafe(customer_sql))
        .bind(&contract.party_id)
        .bind(company)
        .bind(&contract.currency)
        .fetch_optional(&mut *c)
        .await?;
    let Some(party) = party else {
        return Err(rule(
            422,
            "CONTRACT_CUSTOMER_REQUIRED",
            "Choose an active customer with this invoice currency.",
        ));
    };
    let party_version: i64 = party.try_get("version")?;
    let dimensions_sql = plan_sql("finance_rd_contract_dimensions", 1).await?;
    let dimension_rows = sqlx::query(sqlx::AssertSqlSafe(dimensions_sql))
        .bind(company)
        .fetch_all(&mut *c)
        .await?;
    let mut definitions = Vec::with_capacity(dimension_rows.len());
    for row in &dimension_rows {
        definitions.push((
            row.try_get::<String, _>("id")?,
            row.try_get::<String, _>("code")?,
            row.try_get::<i64, _>("required")
                .map(|value| value != 0)
                .unwrap_or_else(|_| row.try_get::<bool, _>("required").unwrap_or(false)),
        ));
    }
    if contract
        .dimensions
        .keys()
        .any(|key| !definitions.iter().any(|(_, code, _)| code == key))
    {
        return Err(rule(
            422,
            "DIMENSION_VALUE_REQUIRED",
            "Use registered active reporting dimensions for the contract.",
        ));
    }
    let value_sql = plan_sql("finance_rd_contract_dimension_value", 3).await?;
    for (dimension_id, code, required) in &definitions {
        let value = contract.dimensions.get(code);
        if (*required && value.is_none()) || value.is_some() {
            match value {
                Some(value) => {
                    if !read_exists(
                        c,
                        value_sql.clone(),
                        vec![company, dimension_id, value],
                    )
                    .await?
                    {
                        return Err(rule(
                            422,
                            "DIMENSION_VALUE_REQUIRED",
                            "Complete the Company's active reporting dimensions.",
                        ));
                    }
                }
                None => {
                    return Err(rule(
                        422,
                        "DIMENSION_VALUE_REQUIRED",
                        "Complete the Company's active reporting dimensions.",
                    ));
                }
            }
        }
    }
    let mut tax_code = None;
    if contract.tax_bps != 0 {
        let tax_sql = plan_sql("finance_rd_contract_tax_code", 5).await?;
        let code = contract.tax_code.as_deref().unwrap_or_default();
        let row = sqlx::query(sqlx::AssertSqlSafe(tax_sql))
            .bind(company)
            .bind(code)
            .bind(code)
            .bind(&contract.start_date)
            .bind(&contract.start_date)
            .fetch_optional(&mut *c)
            .await?;
        let Some(row) = row else {
            return Err(rule(
                422,
                "CONTRACT_TAX_CODE_REQUIRED",
                "Choose the active ordinary 7% Thai VAT code effective at contract commencement.",
            ));
        };
        tax_code = Some(ConfigurationTaxCode {
            id: row.try_get("id")?,
            code: row.try_get("code")?,
            rate_micros: row.try_get("rate_micros")?,
            effective_from: row.try_get("effective_from").ok(),
            effective_to: row.try_get("effective_to").ok(),
        });
    }
    Ok(ConfigurationEvidence {
        chart_id: contract.chart_id.clone(),
        chart_base_currency: chart_base.unwrap_or_default(),
        chart_status: chart_status.unwrap_or_default(),
        accounts,
        party_version,
        tax_code,
        dimensions: contract.dimensions.clone(),
    })
}

fn configuration_projection(evidence: &ConfigurationEvidence) -> String {
    let mut accounts = String::from("[");
    for (index, account) in evidence.accounts.iter().enumerate() {
        if index > 0 {
            accounts.push(',');
        }
        accounts.push_str(&format!(
            "{{\"id\":{},\"category\":{},\"control_kind\":{},\"currency\":{},\"version\":{}}}",
            json_string(&account.id),
            json_string(&account.category),
            json_string(&account.control_kind),
            json_string(&account.currency),
            account.version,
        ));
    }
    accounts.push(']');
    let tax_code = evidence.tax_code.as_ref().map_or_else(
        || "null".to_owned(),
        |code| {
            format!(
                "{{\"id\":{},\"code\":{},\"rate_micros\":{},\"effective_from\":{},\"effective_to\":{}}}",
                json_string(&code.id),
                json_string(&code.code),
                code.rate_micros,
                optional_string(&code.effective_from),
                optional_string(&code.effective_to),
            )
        },
    );
    format!(
        "{{\"chartId\":{},\"chartBaseCurrency\":{},\"chartStatus\":{},\"accounts\":{},\"partyVersion\":{},\"taxCode\":{},\"dimensions\":{}}}",
        json_string(&evidence.chart_id),
        json_string(&evidence.chart_base_currency),
        json_string(&evidence.chart_status),
        accounts,
        evidence.party_version,
        tax_code,
        dimensions_json(&evidence.dimensions),
    )
}

struct PeriodRow {
    pub start_date: String,
    pub end_date: String,
    pub state: String,
}

async fn read_period(
    c: &mut PgConnection,
    period_id: &str,
    company: &str,
) -> Result<Option<PeriodRow>, Error> {
    let sql = plan_sql("finance_rd_engine_period", 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(period_id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(PeriodRow {
            start_date: row.try_get("start_date")?,
            end_date: row.try_get("end_date")?,
            state: row.try_get("state")?,
        })
    })
    .transpose()
}

/// Validate one posted journal (landed instrument shape: active
/// chart in the transaction currency, open period covering the
/// date with no closed-period cover, two-decimal scales, balanced
/// one-sided lines, active chart accounts) and return its
/// TS-derived ids (`journal-{key}` / `J-{key}`).
#[allow(clippy::too_many_arguments)]
async fn validate_journal(
    c: &mut PgConnection,
    company: &str,
    chart_id: &str,
    period_id: &str,
    entry_date: &str,
    currency: &str,
    lines: &[JournalLineDraft],
    key: &str,
) -> Result<(String, String), Error> {
    let chart_sql = plan_sql("finance_rd_active_chart_base_currency", 2).await?;
    let chart = sqlx::query(sqlx::AssertSqlSafe(chart_sql))
        .bind(chart_id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    let Some(chart) = chart else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "CHART_NOT_FOUND",
            "Active chart not found.",
        )
        .into());
    };
    let base_currency: String = chart.try_get("base_currency")?;
    let period = read_period(c, period_id, company).await?;
    let Some(period) = period else {
        return Err(invalid("PERIOD_NOT_FOUND", "Accounting period not found."));
    };
    if entry_date < period.start_date.as_str() || entry_date > period.end_date.as_str() {
        return Err(invalid(
            "DATE_OUTSIDE_PERIOD",
            "Entry date is outside the accounting period.",
        ));
    }
    if period.state == "closed" || period.state == "closing" {
        return Err(conflict(
            "PERIOD_CLOSED",
            "The accounting period does not accept postings.",
        ));
    }
    let cover_sql = plan_sql("finance_rd_journal_closed_period_cover", 2).await?;
    if read_exists(c, cover_sql, vec![company, entry_date]).await? {
        return Err(conflict(
            "PERIOD_CLOSED",
            "This date is covered by a closed or closing Company period. Use the next open date or independently reopen the period.",
        ));
    }
    scale_gate(c, company, currency).await?;
    scale_gate(c, company, &base_currency).await?;
    if currency != base_currency {
        return Err(unavailable());
    }
    let mut debit_total: i128 = 0;
    let mut credit_total: i128 = 0;
    let mut has_debit = false;
    let mut has_credit = false;
    for line in lines {
        if (line.debit_minor > 0) == (line.credit_minor > 0)
            || line.debit_minor < 0
            || line.credit_minor < 0
        {
            return Err(invalid(
                "INVALID_JOURNAL_LINE",
                "Each line requires one positive debit or credit.",
            ));
        }
        has_debit |= line.debit_minor > 0;
        has_credit |= line.credit_minor > 0;
        debit_total += i128::from(line.debit_minor);
        credit_total += i128::from(line.credit_minor);
    }
    if debit_total != credit_total {
        return Err(invalid(
            "UNBALANCED_JOURNAL",
            "Debits and credits must balance in transaction currency.",
        ));
    }
    if debit_total > i128::from(MAX_SAFE) {
        return Err(invalid(
            "MONEY_OVERFLOW",
            "The journal total exceeds supported precision.",
        ));
    }
    if !has_debit || !has_credit {
        return Err(invalid(
            "UNBALANCED_JOURNAL",
            "A journal requires both debit and credit lines.",
        ));
    }
    let mut account_ids: Vec<String> = Vec::new();
    for line in lines {
        if !account_ids.contains(&line.account_id) {
            account_ids.push(line.account_id.clone());
        }
    }
    let accounts_sql = plan_sql("finance_rd_journal_active_account_ids", 3).await?;
    let valid = sqlx::query(sqlx::AssertSqlSafe(accounts_sql))
        .bind(company)
        .bind(chart_id)
        .bind(account_ids.join(","))
        .fetch_all(&mut *c)
        .await?;
    if valid.len() != account_ids.len() {
        return Err(invalid(
            "ACCOUNT_INVALID",
            "Every posting account must be active and belong to this chart.",
        ));
    }
    Ok((format!("journal-{key}"), format!("J-{key}")))
}

/// Validate, then insert one posted journal with its lines
/// (typed binds, landed instrument SQL shape).
#[allow(clippy::too_many_arguments)]
async fn insert_posted_journal(
    c: &mut PgConnection,
    company: &str,
    user_id: &str,
    chart_id: &str,
    period_id: &str,
    entry_date: &str,
    currency: &str,
    source_type: &str,
    source_id: &str,
    memo: &str,
    lines: &[JournalLineDraft],
    key: &str,
    now: i64,
) -> Result<String, Error> {
    let (journal_id, number) =
        validate_journal(c, company, chart_id, period_id, entry_date, currency, lines, key)
            .await?;
    let result = sqlx::query(
        "INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,memo,is_opening,status,created_by,posted_by,posted_at,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18)",
    )
    .bind(&journal_id)
    .bind(company)
    .bind(chart_id)
    .bind(period_id)
    .bind(&number)
    .bind(entry_date)
    .bind(currency)
    .bind(1_000_000_i64)
    .bind(source_type)
    .bind(source_id)
    .bind(memo)
    .bind(0_i64)
    .bind("posted")
    .bind(user_id)
    .bind(user_id)
    .bind(now)
    .bind(now)
    .bind(now)
    .execute(&mut *c)
    .await?;
    if result.rows_affected() != 1 {
        return Err(unavailable());
    }
    for (index, line) in lines.iter().enumerate() {
        let result = sqlx::query(
            "INSERT INTO finance_journal_lines(id,journal_id,account_id,description,debit_minor,credit_minor,base_debit_minor,base_credit_minor,dimension_json,ordinal) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
        )
        .bind(format!("{journal_id}-{index}"))
        .bind(&journal_id)
        .bind(&line.account_id)
        .bind(&line.description)
        .bind(line.debit_minor)
        .bind(line.credit_minor)
        .bind(line.debit_minor)
        .bind(line.credit_minor)
        .bind(&line.dimensions_json)
        .bind(i64::try_from(index).map_err(|_| unavailable())?)
        .execute(&mut *c)
        .await?;
        if result.rows_affected() != 1 {
            return Err(unavailable());
        }
    }
    Ok(journal_id)
}

/// TS `prepareOwnedJournalReversal` typed equivalent: posted
/// source journal for (source_type, source_id), reversal date on
/// or after the source, open period; inserts the reversal
/// journal (`REV-{key}`, source_type `reversal` except the
/// book-adjustment passthrough), swapped lines, and flips the
/// source to `reversed`. Returns `owned-reversal-{key}`.
#[allow(clippy::too_many_arguments)]
async fn insert_owned_reversal(
    c: &mut PgConnection,
    company: &str,
    user_id: &str,
    source_journal_id: &str,
    source_type: &str,
    source_id: &str,
    period_id: &str,
    entry_date: &str,
    reason: &str,
    key: &str,
    now: i64,
) -> Result<String, Error> {
    let source_sql = plan_sql("finance_rd_owned_reversal_source_journal", 4).await?;
    let source = sqlx::query(sqlx::AssertSqlSafe(source_sql))
        .bind(source_journal_id)
        .bind(company)
        .bind(source_type)
        .bind(source_id)
        .fetch_optional(&mut *c)
        .await?;
    let Some(source) = source else {
        return Err(conflict(
            "SOURCE_JOURNAL_CHANGED",
            "The originating journal is unavailable for reversal.",
        ));
    };
    let source_entry_date: String = source.try_get("entry_date")?;
    if entry_date < source_entry_date.as_str() {
        return Err(invalid(
            "REVERSAL_BEFORE_SOURCE",
            "Reverse on or after the original accounting date.",
        ));
    }
    let period = read_period(c, period_id, company).await?;
    let period_open = period.as_ref().is_some_and(|period| {
        period.state == "open"
            && entry_date >= period.start_date.as_str()
            && entry_date <= period.end_date.as_str()
    });
    if !period_open {
        return Err(conflict(
            "PERIOD_CLOSED",
            "The accounting period does not accept postings.",
        ));
    }
    let reversal_id = format!("owned-reversal-{key}");
    let journal_source_type = if source_type == "book_adjustment" {
        "book_adjustment"
    } else {
        "reversal"
    };
    let inserted = sqlx::query(
        "INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,memo,status,created_by,posted_by,posted_at,created_at,updated_at) SELECT $1,company_id,chart_id,$2,$3,$4,currency,fx_rate_micros,$5,id,$6,'posted',$7,$8,$9,$10,$11 FROM finance_journals WHERE id=$12 AND company_id=$13",
    )
    .bind(&reversal_id)
    .bind(period_id)
    .bind(format!("REV-{key}"))
    .bind(entry_date)
    .bind(journal_source_type)
    .bind(reason)
    .bind(user_id)
    .bind(user_id)
    .bind(now)
    .bind(now)
    .bind(now)
    .bind(source_journal_id)
    .bind(company)
    .execute(&mut *c)
    .await?;
    if inserted.rows_affected() != 1 {
        return Err(unavailable());
    }
    let lines = sqlx::query(
        "INSERT INTO finance_journal_lines(id,journal_id,account_id,description,debit_minor,credit_minor,base_debit_minor,base_credit_minor,dimension_json,ordinal) SELECT $1||'-'||ordinal,$2,account_id,description,credit_minor,debit_minor,base_credit_minor,base_debit_minor,dimension_json,ordinal FROM finance_journal_lines WHERE journal_id=$3",
    )
    .bind(&reversal_id)
    .bind(&reversal_id)
    .bind(source_journal_id)
    .execute(&mut *c)
    .await?;
    if lines.rows_affected() == 0 {
        return Err(unavailable());
    }
    let reversed = sqlx::query(
        "UPDATE finance_journals SET status='reversed',version=version+1,reversed_by=$1,reversed_at=$2,updated_at=$3 WHERE id=$4",
    )
    .bind(user_id)
    .bind(now)
    .bind(now)
    .bind(source_journal_id)
    .execute(&mut *c)
    .await?;
    if reversed.rows_affected() != 1 {
        return Err(unavailable());
    }
    Ok(reversal_id)
}

/// Retained-layout decision evidence row (9-bind
/// `decision_evidence` insert, workflow owner shape).
#[allow(clippy::too_many_arguments)]
async fn decision_evidence_insert(
    c: &mut PgConnection,
    id: &str,
    command_id: &str,
    record_id: &str,
    action: &str,
    actor_id: &str,
    assignment_id: &str,
    reviewed_version: i64,
    input_digest: &str,
    now: i64,
) -> Result<(), Error> {
    let result = sqlx::query(
        "INSERT INTO decision_evidence(id,command_id,record_id,action,actor_id,assignment_id,reviewed_version,input_digest,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    )
    .bind(id)
    .bind(command_id)
    .bind(record_id)
    .bind(action)
    .bind(actor_id)
    .bind(assignment_id)
    .bind(reviewed_version)
    .bind(input_digest)
    .bind(now)
    .execute(&mut *c)
    .await?;
    if result.rows_affected() != 1 {
        return Err(unavailable());
    }
    Ok(())
}

struct RecognitionItem {
    key: String,
    name: String,
    date: String,
    account_id: String,
    amount: String,
}

struct RecognitionSource {
    content: PreparedBusinessContract,
    item: RecognitionItem,
    invoice_posted_date: String,
    source_hash: String,
}

struct RecognitionRow {
    billing_run_id: String,
    item_key: String,
    entry_date: String,
    period_id: String,
    journal_id: Option<String>,
    prepared_by: String,
    status: String,
    version: i64,
    source_hash: String,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_RECOGNITION_COMMAND_UNAVAILABLE",
        "The recognition command is unavailable.",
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
    let kind = if status == 404 {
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

/// Snapshot lock for every table these commands read or write.
pub async fn lock_finance_recognition_command_sources(
    c: &mut PgConnection,
) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_recognition_runs,finance_business_billing_runs,finance_business_contracts,finance_billing_corrections,finance_invoices,finance_journals,finance_journal_lines,finance_accounts,finance_parties,finance_charts,finance_periods,finance_book_rules,finance_dimension_definitions,finance_dimension_values,finance_tax_codes,finance_company_tools,decision_evidence IN SHARE MODE",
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

fn trimmed_in_range(value: &str, min: usize, max: usize) -> Option<String> {
    let trimmed = value.trim();
    (min..=max).contains(&utf16_len(trimmed)).then(|| trimmed.to_owned())
}

/// Mirror `recognitionRunSchema`.
pub fn validate_recognition_prepare_input(
    input: &RecognitionPrepareInput,
) -> Result<(), Error> {
    let fail = || invalid("VALIDATION_FAILED", "Review the recognition details.");
    if utf16_len(&input.billing_run_id) < 1
        || utf16_len(&input.item_key) < 1
        || utf16_len(&input.period_id) < 1
        || !valid_date(&input.entry_date)
        || trimmed_in_range(&input.reason, 3, 2000).is_none()
    {
        return Err(fail());
    }
    Ok(())
}

/// Mirror `recognitionReversalSchema`.
pub fn validate_recognition_reversal_input(
    input: &RecognitionReversalInput,
) -> Result<(), Error> {
    let fail = || invalid("VALIDATION_FAILED", "Review the recognition reversal details.");
    check_positive(input.expected_version)?;
    if utf16_len(&input.period_id) < 1
        || !valid_date(&input.entry_date)
        || trimmed_in_range(&input.reason, 3, 2000).is_none()
    {
        return Err(fail());
    }
    Ok(())
}

fn check_positive(value: u64) -> Result<i64, Error> {
    i64::try_from(value)
        .ok()
        .filter(|version| *version >= 1)
        .ok_or_else(|| invalid("VALIDATION_FAILED", "Review the recognition details."))
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn optional_string(value: &Option<String>) -> String {
    value.as_ref().map_or_else(|| "null".to_owned(), |text| json_string(text))
}

fn prepare_input_json(input: &RecognitionPrepareInput) -> String {
    format!(
        "{{\"billingRunId\":{},\"itemKey\":{},\"periodId\":{},\"entryDate\":{},\"reason\":{}}}",
        json_string(&input.billing_run_id),
        json_string(&input.item_key),
        json_string(&input.period_id),
        json_string(&input.entry_date),
        json_string(&input.reason),
    )
}

fn reversal_input_json(input: &RecognitionReversalInput) -> String {
    format!(
        "{{\"expectedVersion\":{},\"reason\":{},\"periodId\":{},\"entryDate\":{}}}",
        input.expected_version,
        json_string(&input.reason),
        json_string(&input.period_id),
        json_string(&input.entry_date),
    )
}

fn fingerprint(
    actor: &FinanceRecognitionCommandActor,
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

fn authority_value(actor: &FinanceRecognitionCommandActor) -> Value {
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

fn authorize_purchase(facts: &FinanceRecognitionCommandFacts) -> Result<(), Error> {
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(package_required());
    }
    Ok(())
}

fn authorize_write(facts: &FinanceRecognitionCommandFacts) -> Result<(), Error> {
    authorize_purchase(facts)?;
    if !facts.has_write_permission {
        return Err(permission_required());
    }
    Ok(())
}

fn authorize_decide(facts: &FinanceRecognitionCommandFacts) -> Result<(), Error> {
    authorize_purchase(facts)?;
    if !facts.has_approve_permission {
        return Err(permission_required());
    }
    Ok(())
}

fn same_person(actor: &FinanceRecognitionCommandActor, prepared_by: &str) -> bool {
    actor.user_id == prepared_by
        || actor
            .person_user_ids
            .iter()
            .any(|linked| linked == prepared_by)
}

fn actor_coherent(actor: &FinanceRecognitionCommandActor) -> bool {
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

async fn replay_stored(
    c: &mut PgConnection,
    actor: &FinanceRecognitionCommandActor,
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

async fn replay_decide(
    c: &mut PgConnection,
    actor: &FinanceRecognitionCommandActor,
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
    actor: &'a FinanceRecognitionCommandActor,
    operation: &'a str,
    record_id: &'a str,
    version: i64,
    request_hash: &'a str,
    command: &'a CommandKey,
    now: i64,
    result: &'a T,
}

async fn commit_receipt<T>(c: &mut PgConnection, commit: ReceiptCommit<'_, T>) -> Result<T, Error>
where
    T: Clone + Serialize,
{
    let ReceiptCommit {
        actor,
        operation,
        record_id,
        version,
        request_hash,
        command,
        now,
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

fn decision_input_json(input: &BusinessContractDecisionInput) -> String {
    format!(
        "{{\"expectedVersion\":{},\"reason\":{}}}",
        input.expected_version,
        json_string(&input.reason),
    )
}

/// Mirror `businessDecisionSchema` (reason 3..2000).
pub fn validate_recognition_decision_input(
    input: &BusinessContractDecisionInput,
) -> Result<(), Error> {
    check_positive(input.expected_version)?;
    if trimmed_in_range(&input.reason, 3, 2000).is_none() {
        return Err(invalid("VALIDATION_FAILED", "Review the recognition decision."));
    }
    Ok(())
}

fn recognition_row(row: &sqlx::postgres::PgRow) -> Result<RecognitionRow, Error> {
    Ok(RecognitionRow {
        billing_run_id: row.try_get("billing_run_id")?,
        item_key: row.try_get("item_key")?,
        entry_date: row.try_get("entry_date")?,
        period_id: row.try_get("period_id")?,
        journal_id: row.try_get("journal_id")?,
        prepared_by: row.try_get("prepared_by")?,
        status: row.try_get("status")?,
        version: row.try_get("version")?,
        source_hash: row.try_get("source_hash")?,
    })
}

async fn get_recognition(
    c: &mut PgConnection,
    company: &str,
    id: &str,
    posted_only: bool,
) -> Result<Option<RecognitionRow>, Error> {
    let kind = if posted_only {
        "finance_rd_contract_posted_recognition_row"
    } else {
        "finance_rd_contract_recognition_row"
    };
    let sql = plan_sql(kind, 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| recognition_row(&row)).transpose()
}

/// TS `recognitionSource`: bill (404), positive retained item,
/// no posted correction, posted invoice reconciled to the bill
/// result, configuration; source hash is a draft-defined typed
/// projection (TS hashes `{billingHash, item, invoice{...,
/// status:"posted"}, config}` over driver rows; REPORT D8).
async fn recognition_source(
    c: &mut PgConnection,
    actor: &FinanceRecognitionCommandActor,
    billing_id: &str,
    item_key: &str,
) -> Result<RecognitionSource, Error> {
    let sql = plan_sql("finance_rd_contract_bill_source", 2).await?;
    let bill = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(billing_id)
        .bind(&actor.company_id)
        .fetch_optional(&mut *c)
        .await?
        .ok_or_else(|| {
            rule(
                404,
                "BILLING_RUN_NOT_FOUND",
                "Billing run not found.",
            )
        })?;
    let bill_id: String = bill.try_get("id")?;
    let content_json: String = bill.try_get("content_json")?;
    let result_json: String = bill.try_get("result_json")?;
    let bill_source_hash: String = bill.try_get("source_hash")?;
    let bill_invoice_id: Option<String> = bill.try_get("invoice_id")?;
    let content = stored_content(&content_json)?;
    let result: Value = serde_json::from_str(&result_json).map_err(|_| unavailable())?;
    let items = result
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(unavailable)?;
    let raw_item = items
        .iter()
        .find(|item| item.get("key").and_then(Value::as_str) == Some(item_key))
        .ok_or_else(|| {
            rule(
                422,
                "RECOGNITION_ITEM_REQUIRED",
                "Choose a positive retained recognition item.",
            )
        })?;
    let text = |field: &str| {
        raw_item
            .get(field)
            .and_then(Value::as_str)
            .ok_or_else(unavailable)
            .map(str::to_owned)
    };
    let item = RecognitionItem {
        key: text("key")?,
        name: text("name")?,
        date: text("date")?,
        account_id: text("accountId")?,
        amount: text("amount")?,
    };
    let amount_minor = decimal_to_units(&item.amount, 2)
        .map_err(|_| unavailable())?
        .to_i64()
        .ok_or_else(unavailable)?;
    if amount_minor <= 0 {
        return Err(rule(
            422,
            "RECOGNITION_ITEM_REQUIRED",
            "Choose a positive retained recognition item.",
        ));
    }
    let correction_sql = plan_sql("finance_rd_contract_posted_correction", 1).await?;
    if read_exists(c, correction_sql, vec![&bill_id]).await? {
        return Err(conflict(
            "RECOGNITION_BILL_CREDITED",
            "Use the corrected billing edition for recognition.",
        ));
    }
    let invoice_sql = plan_sql("finance_rd_contract_recognition_invoice", 2).await?;
    let invoice = sqlx::query(sqlx::AssertSqlSafe(invoice_sql))
        .bind(bill_invoice_id.as_deref().unwrap_or_default())
        .bind(&actor.company_id)
        .fetch_optional(&mut *c)
        .await?;
    let Some(invoice) = invoice else {
        return Err(conflict(
            "RECOGNITION_INVOICE_REQUIRED",
            "Independently post the original billed invoice before recognizing revenue.",
        ));
    };
    let inv_status: String = invoice.try_get("status")?;
    let inv_journal_status: String = invoice.try_get("journal_status")?;
    let inv_line_revision: i64 = invoice.try_get("line_revision")?;
    let inv_subtotal: i64 = invoice.try_get("subtotal_minor")?;
    let inv_debit: String = invoice.try_get("debit_account_id")?;
    let inv_credit: String = invoice.try_get("credit_account_id")?;
    let inv_posted_date: String = invoice.try_get("posted_date")?;
    let inv_id: String = invoice.try_get("id")?;
    let inv_journal_id: Option<String> = invoice.try_get("journal_id")?;
    let result_subtotal = result
        .get("subtotal")
        .and_then(Value::as_str)
        .ok_or_else(unavailable)?;
    let result_subtotal_minor = decimal_to_units(result_subtotal, 2)
        .map_err(|_| unavailable())?
        .to_i64()
        .ok_or_else(unavailable)?;
    let invoice_ok = matches!(inv_status.as_str(), "posted" | "partially_paid" | "paid")
        && inv_journal_status == "posted"
        && inv_line_revision == 1
        && inv_subtotal == result_subtotal_minor
        && inv_debit == content.receivable_account_id
        && inv_credit == content.deferred_account_id;
    if !invoice_ok {
        return Err(conflict(
            "RECOGNITION_INVOICE_REQUIRED",
            "Independently post the original billed invoice before recognizing revenue.",
        ));
    }
    let config = configuration_evidence(c, &actor.company_id, &content).await?;
    let item_json = format!(
        "{{\"key\":{},\"obligationKey\":{},\"name\":{},\"date\":{},\"accountId\":{},\"amount\":{}}}",
        json_string(&item.key),
        json_string(
            raw_item
                .get("obligationKey")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        ),
        json_string(&item.name),
        json_string(&item.date),
        json_string(&item.account_id),
        json_string(&item.amount),
    );
    let evidence_json = format!(
        "{{\"billingHash\":{},\"item\":{},\"invoice\":{{\"id\":{},\"status\":\"posted\",\"journalId\":{},\"postedDate\":{},\"subtotalMinor\":{},\"lineRevision\":{}}},\"config\":{}}}",
        json_string(&bill_source_hash),
        item_json,
        json_string(&inv_id),
        optional_string(&inv_journal_id),
        json_string(&inv_posted_date),
        inv_subtotal,
        inv_line_revision,
        configuration_projection(&config),
    );
    Ok(RecognitionSource {
        content,
        item,
        invoice_posted_date: inv_posted_date,
        source_hash: sha256_hex(&evidence_json),
    })
}

/// TS `prepareRecognitionRun`: tool gate, retained source,
/// chronology, open period, one current item; draft row +
/// receipt.
pub async fn prepare_recognition_run(
    c: &mut PgConnection,
    actor: &FinanceRecognitionCommandActor,
    facts: &FinanceRecognitionCommandFacts,
    command: &CommandKey,
    input: &RecognitionPrepareInput,
    now: i64,
) -> Result<PreparedRecognitionResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_write(facts)?;
    validate_recognition_prepare_input(input)?;
    let id = format!("recognition-{}", command.as_str());
    let input_json = prepare_input_json(input);
    if let Some(raw) = replay_stored(c, actor, command, PREPARE_OPERATION, &input_json).await? {
        let value: Value = serde_json::from_str(&raw).map_err(|_| unavailable())?;
        return Ok(PreparedRecognitionResult {
            id: value
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
            status: value
                .get("status")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
            version: value
                .get("version")
                .and_then(Value::as_i64)
                .ok_or_else(unavailable)?,
            amount: value
                .get("amount")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
            source_hash: value
                .get("sourceHash")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
        });
    }
    require_business_contracts_tool(c, &actor.company_id).await?;
    let source = recognition_source(c, actor, &input.billing_run_id, &input.item_key).await?;
    let reason = js_trim(&input.reason).to_owned();
    if input.entry_date.as_str() < source.item.date.as_str()
        || input.entry_date.as_str() < source.invoice_posted_date.as_str()
    {
        return Err(rule(
            422,
            "RECOGNITION_DATE_INVALID",
            "Recognition cannot precede its due date or the posted deferral.",
        ));
    }
    let open_sql = plan_sql("finance_rd_contract_open_period", 4).await?;
    let period_open = read_exists(
        c,
        open_sql,
        vec![
            &input.period_id,
            &actor.company_id,
            &input.entry_date,
            &input.entry_date,
        ],
    )
    .await?;
    if !period_open {
        return Err(conflict(
            "PERIOD_NOT_OPEN",
            "Choose an open accounting period covering this recognition date.",
        ));
    }
    let exists_sql = plan_sql("finance_rd_contract_recognition_item_exists", 2).await?;
    if read_exists(
        c,
        exists_sql,
        vec![&input.billing_run_id, &input.item_key],
    )
    .await?
    {
        return Err(conflict(
            "RECOGNITION_ALREADY_PREPARED",
            "This recognition item already has current evidence.",
        ));
    }
    let amount_minor = decimal_to_units(&source.item.amount, 2)
        .map_err(|_| unavailable())?
        .to_i64()
        .ok_or_else(unavailable)?;
    let inserted = sqlx::query(
        "INSERT INTO finance_recognition_runs(id,company_id,billing_run_id,item_key,due_date,entry_date,period_id,amount_minor,account_id,source_hash,prepared_by,reason,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14)",
    )
    .bind(&id)
    .bind(&actor.company_id)
    .bind(&input.billing_run_id)
    .bind(&input.item_key)
    .bind(&source.item.date)
    .bind(&input.entry_date)
    .bind(&input.period_id)
    .bind(amount_minor)
    .bind(&source.item.account_id)
    .bind(&source.source_hash)
    .bind(&actor.user_id)
    .bind(&reason)
    .bind(now)
    .bind(now)
    .execute(&mut *c)
    .await?;
    if inserted.rows_affected() != 1 {
        return Err(unavailable());
    }
    let result = PreparedRecognitionResult {
        id: id.clone(),
        status: "draft".to_owned(),
        version: 1,
        amount: source.item.amount,
        source_hash: source.source_hash,
    };
    let hash = fingerprint(actor, PREPARE_OPERATION, &id, &input_json);
    commit_receipt(
        c,
        ReceiptCommit {
            actor,
            operation: PREPARE_OPERATION,
            record_id: &id,
            version: 1,
            request_hash: &hash,
            command,
            now,
            result: &result,
        },
    )
    .await?;
    Ok(result)
}

fn parse_decided(raw: &str) -> Result<DecidedRecognitionResult, Error> {
    let value: Value = serde_json::from_str(raw).map_err(|_| unavailable())?;
    Ok(DecidedRecognitionResult {
        id: value
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(unavailable)?
            .to_owned(),
        status: value
            .get("status")
            .and_then(Value::as_str)
            .ok_or_else(unavailable)?
            .to_owned(),
        version: value
            .get("version")
            .and_then(Value::as_i64)
            .ok_or_else(unavailable)?,
        journal_id: value
            .get("journalId")
            .and_then(Value::as_str)
            .map(str::to_owned),
    })
}

pub struct DecideRecognitionRun<'a> {
    pub actor: &'a FinanceRecognitionCommandActor,
    pub facts: &'a FinanceRecognitionCommandFacts,
    pub command: &'a CommandKey,
    pub recognition_id: &'a str,
    pub input: &'a BusinessContractDecisionInput,
    pub action: &'a str,
    pub now: i64,
}

/// TS `decideRecognitionRun`: independent review; post re-reads
/// the source (hash), posts the deferral/revenue journal, writes
/// decision evidence; reject writes none of those. No tool gate.
pub async fn decide_recognition_run(
    c: &mut PgConnection,
    args: DecideRecognitionRun<'_>,
) -> Result<DecidedRecognitionResult, Error> {
    let DecideRecognitionRun {
        actor,
        facts,
        command,
        recognition_id,
        input,
        action,
        now,
    } = args;
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_decide(facts)?;
    validate_recognition_decision_input(input)?;
    let action = match action {
        "post" => "post",
        "reject" => "reject",
        _ => return Err(unavailable()),
    };
    let operation = format!("finance.recognition.{action}");
    let input_json = decision_input_json(input);
    if let Some(raw) = replay_decide(c, actor, command, &operation, recognition_id, &input_json).await? {
        return parse_decided(&raw);
    }
    let row = get_recognition(c, &actor.company_id, recognition_id, false)
        .await?
        .ok_or_else(|| rule(404, "RECOGNITION_NOT_FOUND", "Recognition run not found."))?;
    let expected = check_positive(input.expected_version)?;
    if row.status != "draft" || row.version != expected {
        return Err(conflict(
            "RECOGNITION_CHANGED",
            "Refresh the draft recognition before deciding.",
        ));
    }
    if same_person(actor, &row.prepared_by) {
        return Err(conflict(
            "SELF_REVIEW_FORBIDDEN",
            "Another Finance approver must decide recognition.",
        ));
    }
    let source = if action == "post" {
        Some(recognition_source(c, actor, &row.billing_run_id, &row.item_key).await?)
    } else {
        None
    };
    if let Some(source) = &source
        && source.source_hash != row.source_hash {
            return Err(conflict(
                "RECOGNITION_SOURCE_CHANGED",
                "Invoice or account evidence changed. Reject and prepare a fresh recognition run.",
            ));
        }
    let reason = js_trim(&input.reason).to_owned();
    let journal_id = match &source {
        Some(source) => {
            let amount_minor = decimal_to_units(&source.item.amount, 2)
                .map_err(|_| unavailable())?
                .to_i64()
                .ok_or_else(unavailable)?;
            let dimensions = dimensions_json(&source.content.dimensions);
            let lines = vec![
                JournalLineDraft {
                    account_id: source.content.deferred_account_id.clone(),
                    description: String::new(),
                    debit_minor: amount_minor,
                    credit_minor: 0,
                    dimensions_json: dimensions.clone(),
                },
                JournalLineDraft {
                    account_id: source.item.account_id.clone(),
                    description: String::new(),
                    debit_minor: 0,
                    credit_minor: amount_minor,
                    dimensions_json: dimensions,
                },
            ];
            Some(
                insert_posted_journal(
                    c,
                    &actor.company_id,
                    &actor.user_id,
                    &source.content.chart_id,
                    &row.period_id,
                    &row.entry_date,
                    &source.content.currency,
                    "business_recognition",
                    recognition_id,
                    &format!(
                        "Revenue recognition {}: {}",
                        source.content.number, source.item.name
                    ),
                    &lines,
                    command.as_str(),
                    now,
                )
                .await?,
            )
        }
        None => None,
    };
    let status = if action == "post" { "posted" } else { "rejected" };
    let version = expected + 1;
    let updated = sqlx::query(
        "UPDATE finance_recognition_runs SET status=$1,version=$2,reviewed_by=$3,journal_id=$4,reason=$5,updated_at=$6 WHERE id=$7 AND status='draft' AND version=$8",
    )
    .bind(status)
    .bind(version)
    .bind(&actor.user_id)
    .bind(journal_id.as_deref())
    .bind(&reason)
    .bind(now)
    .bind(recognition_id)
    .bind(expected)
    .execute(&mut *c)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(unavailable());
    }
    let evidence_id = fresh_id(c).await?;
    let digest = sha256_hex(&input_json);
    decision_evidence_insert(
        c,
        &evidence_id,
        command.as_str(),
        recognition_id,
        &operation,
        &actor.user_id,
        &actor.assignment_id,
        expected,
        &digest,
        now,
    )
    .await?;
    let result = DecidedRecognitionResult {
        id: recognition_id.to_owned(),
        status: status.to_owned(),
        version,
        journal_id,
    };
    let hash = fingerprint(actor, &operation, recognition_id, &input_json);
    commit_receipt(
        c,
        ReceiptCommit {
            actor,
            operation: &operation,
            record_id: recognition_id,
            version,
            request_hash: &hash,
            command,
            now,
            result: &result,
        },
    )
    .await?;
    Ok(result)
}

/// TS `reverseRecognitionRun`: posted row + version (409 on any
/// mismatch), independent review, chronology, owned reversal,
/// predicated reverse update + receipt. No tool gate, no
/// decision evidence (TS writes none on reverse).
pub async fn reverse_recognition_run(
    c: &mut PgConnection,
    actor: &FinanceRecognitionCommandActor,
    facts: &FinanceRecognitionCommandFacts,
    command: &CommandKey,
    recognition_id: &str,
    input: &RecognitionReversalInput,
    now: i64,
) -> Result<ReversedRecognitionResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_decide(facts)?;
    validate_recognition_reversal_input(input)?;
    let operation = "finance.recognition.reverse";
    let input_json = reversal_input_json(input);
    if let Some(raw) = replay_decide(c, actor, command, operation, recognition_id, &input_json).await? {
        let value: Value = serde_json::from_str(&raw).map_err(|_| unavailable())?;
        return Ok(ReversedRecognitionResult {
            id: value
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
            status: value
                .get("status")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
            version: value
                .get("version")
                .and_then(Value::as_i64)
                .ok_or_else(unavailable)?,
            reversal_journal_id: value
                .get("reversalJournalId")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
        });
    }
    let row = get_recognition(c, &actor.company_id, recognition_id, true)
        .await?
        .ok_or_else(|| {
            conflict(
                "RECOGNITION_CHANGED",
                "Refresh the posted recognition before reversing it.",
            )
        })?;
    let expected = check_positive(input.expected_version)?;
    if row.version != expected {
        return Err(conflict(
            "RECOGNITION_CHANGED",
            "Refresh the posted recognition before reversing it.",
        ));
    }
    if same_person(actor, &row.prepared_by) {
        return Err(conflict(
            "SELF_REVIEW_FORBIDDEN",
            "Another Finance approver must reverse recognition.",
        ));
    }
    let reason = js_trim(&input.reason).to_owned();
    if input.entry_date.as_str() < row.entry_date.as_str() {
        return Err(rule(
            422,
            "RECOGNITION_REVERSAL_DATE",
            "Reverse on or after the original recognition date.",
        ));
    }
    let source_journal_id = row.journal_id.clone().ok_or_else(unavailable)?;
    let reversal_id = insert_owned_reversal(
        c,
        &actor.company_id,
        &actor.user_id,
        &source_journal_id,
        "business_recognition",
        recognition_id,
        &input.period_id,
        &input.entry_date,
        &reason,
        command.as_str(),
        now,
    )
    .await?;
    let version = expected + 1;
    let updated = sqlx::query(
        "UPDATE finance_recognition_runs SET status='reversed',version=version+1,reversal_journal_id=$1,reason=$2,updated_at=$3 WHERE id=$4 AND version=$5 AND status='posted'",
    )
    .bind(&reversal_id)
    .bind(&reason)
    .bind(now)
    .bind(recognition_id)
    .bind(expected)
    .execute(&mut *c)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(unavailable());
    }
    let result = ReversedRecognitionResult {
        id: recognition_id.to_owned(),
        status: "reversed".to_owned(),
        version,
        reversal_journal_id: reversal_id,
    };
    let hash = fingerprint(actor, operation, recognition_id, &input_json);
    commit_receipt(
        c,
        ReceiptCommit {
            actor,
            operation,
            record_id: recognition_id,
            version,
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

    fn actor() -> FinanceRecognitionCommandActor {
        FinanceRecognitionCommandActor {
            user_id: "reviewer".to_owned(),
            assignment_id: "assignment".to_owned(),
            role: "finance_approver".to_owned(),
            authority: None,
            iam: None,
            company_id: "company".to_owned(),
            branch_id: None,
            department_id: None,
            person_user_ids: vec![],
        }
    }

    fn facts() -> FinanceRecognitionCommandFacts {
        FinanceRecognitionCommandFacts {
            has_write_permission: true,
            has_approve_permission: true,
            purchased: true,
            enforcement_disabled: false,
        }
    }

    #[test]
    fn authorize_checks_purchase_before_permission() {
        let denied = FinanceRecognitionCommandFacts {
            has_write_permission: true,
            has_approve_permission: false,
            purchased: false,
            enforcement_disabled: false,
        };
        let err = authorize_decide(&denied).unwrap_err();
        let code = match &err {
            PgTransactionError::Business(error) => error.code,
            PgTransactionError::Persistence(_) => "PERSISTENCE",
        };
        assert_eq!(code, "PACKAGE_REQUIRED");
        assert!(authorize_write(&facts()).is_ok());
        assert!(authorize_decide(&facts()).is_ok());
    }

    #[test]
    fn same_person_covers_preparer_identity() {
        assert!(same_person(&actor(), "reviewer"));
        assert!(!same_person(&actor(), "preparer"));
    }

    #[test]
    fn prepare_input_validation_pins_schema_bounds() {
        let ok = RecognitionPrepareInput {
            billing_run_id: "bill-1".to_owned(),
            item_key: "service".to_owned(),
            period_id: "period-1".to_owned(),
            entry_date: "2026-09-15".to_owned(),
            reason: "Recognize September service".to_owned(),
        };
        assert!(validate_recognition_prepare_input(&ok).is_ok());
        let bad_date = RecognitionPrepareInput {
            entry_date: "2026-02-29".to_owned(),
            ..ok.clone()
        };
        assert!(validate_recognition_prepare_input(&bad_date).is_err());
        let reversal = RecognitionReversalInput {
            expected_version: 2,
            reason: "Reverse the posted recognition".to_owned(),
            period_id: "period-1".to_owned(),
            entry_date: "2026-09-20".to_owned(),
        };
        assert!(validate_recognition_reversal_input(&reversal).is_ok());
    }
}
