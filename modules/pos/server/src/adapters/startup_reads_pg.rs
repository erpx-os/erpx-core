//! Production Pg ports for the two cross-owner POS startup reads:
//! Finance `posStartupPrerequisites` and Commerce `posPostingSetup`.
//!
//! Owner-local mirrors of the retained TS assemblers
//! (`finance/.../pos-startup-prerequisites.ts`,
//! `commerce/.../pos-posting-setup.ts`) on one serializable Holding
//! unit each, in TS gate order: read leases, Finance queued
//! authority (`finance.read` + `finance.write|finance.approve` plus
//! production modules `pos`/`inventory`/`finance`), enforced
//! purchases, owner reference/state reads, final authority compare,
//! purchase `history` rechecks. Cross-owner SQL executes here from
//! the registered literals already mirrored in
//! [`super::startup_port_facts`] / [`super::startup_workspace_facts`],
//! except `finance_periods`, which a split-bound port supplies
//! through [`FinancePeriodsPort`] (legacy [`PgStartupPrerequisitesPort::new`]
//! keeps the registered literal);
//! the `contextKey` preimages are byte-identical to the Finance and
//! Commerce Rust assemblers (`pos_startup_context_key`,
//! Commerce `context_key`). The workspace read stays in
//! `PgPosStartupHttpBackend` ([`super::startup_backend`]).
use crate::adapters::startup_backend::{
    StartupMappingPort, StartupPortFuture, StartupPrerequisitesPort,
};
use crate::adapters::startup_port_facts::{
    FIN_ACCOUNTS_SQL, FIN_CHARTS_SQL, acquire_read_leases, assert_production_modules,
    check_purchased_capability, commerce_sources, document_state, finance_commerce_mapping,
    finance_retained, inventory_stock_state, pos_source_state, read_purchased_accesses,
    require_queued_permission,
};
use crate::adapters::startup_workspace_facts::MAPPING_SQL;
use crate::application::startup_workspace::{CAPABILITIES, StartupWorkspaceActor, authority_image};
use crate::domain::startup::{
    ExpectedSalesDefaults, MappingUnavailable, PostingConfiguration, PostingSetupView,
    PrerequisitesUnavailable, PrerequisitesView, StartupAccount, StartupChart, StartupPeriod,
    StartupRate,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row};
use std::sync::Arc;

/// `finance_rd_posting_prereq_periods`, `?` -> `$1`, dates as text.
pub const PREREQ_PERIODS_SQL: &str = "SELECT p.id,p.name,p.start_date::text start_date,p.end_date::text end_date,p.state,p.close_version version,to_jsonb(p)::text source FROM finance_periods p WHERE p.company_id=$1 ORDER BY p.id";
/// `finance_rd_posting_prereq_fx_rates`, `?` -> `$1`, dates/quotes as text.
pub const PREREQ_RATES_SQL: &str = "SELECT r.id,r.currency,r.effective_date::text effective_date,r.currency_per_usd::text currency_per_usd,r.confirmed_at,to_jsonb(r)::text source FROM company_fx_rates r WHERE r.company_id=$1 ORDER BY r.id";
/// `finance_rd_posting_prereq_money_image`, `?` -> `$1`, `$2`.
pub const PREREQ_MONEY_SQL: &str = "SELECT 'settings' kind,to_jsonb(s)::text source FROM company_money_settings s WHERE s.company_id=$1 UNION ALL SELECT 'scale:'||s.currency kind,to_jsonb(s)::text source FROM company_currency_scales s WHERE s.company_id=$2 ORDER BY kind";

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_STARTUP_UNAVAILABLE",
        "The native POS startup service is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn json_str(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn json_opt_str(value: &Option<String>) -> String {
    match value {
        Some(value) => json_str(value),
        None => "null".to_owned(),
    }
}

fn text(row: &sqlx::postgres::PgRow, column: &str) -> Result<String, BusinessError> {
    row.try_get(column).map_err(|_| unavailable())
}

fn opt_text(row: &sqlx::postgres::PgRow, column: &str) -> Result<Option<String>, BusinessError> {
    row.try_get(column).map_err(|_| unavailable())
}

fn integer(row: &sqlx::postgres::PgRow, column: &str) -> Result<i64, BusinessError> {
    row.try_get(column).map_err(|_| unavailable())
}

/// TS `actor.authority` in insertion order `{sessionId,revision,
/// assignmentVersion}`; non-objects render verbatim, absent is null.
pub(crate) fn json_authority(value: &Option<serde_json::Value>) -> String {
    match value {
        Some(serde_json::Value::Object(fields)) => {
            let session = match fields.get("sessionId") {
                Some(serde_json::Value::String(session)) => json_str(session),
                _ => "null".to_owned(),
            };
            let number = |key: &str| match fields.get(key) {
                Some(serde_json::Value::Number(number)) => number.to_string(),
                _ => "null".to_owned(),
            };
            format!(
                "{{\"sessionId\":{},\"revision\":{},\"assignmentVersion\":{}}}",
                session,
                number("revision"),
                number("assignmentVersion")
            )
        }
        Some(other) => other.to_string(),
        None => "null".to_owned(),
    }
}

fn iam_i64(actor: &StartupWorkspaceActor, key: &str) -> Option<i64> {
    actor
        .iam
        .as_ref()
        .and_then(|iam| iam.get(key))
        .and_then(serde_json::Value::as_i64)
}

fn iam_json_i64(actor: &StartupWorkspaceActor, key: &str) -> String {
    match iam_i64(actor, key) {
        Some(value) => value.to_string(),
        None => match actor
            .iam
            .as_ref()
            .and_then(|iam| iam.get(key))
            .and_then(serde_json::Value::as_number)
        {
            Some(number) => number.to_string(),
            None => "null".to_owned(),
        },
    }
}

/// Finance TS `authorityImage` (11 elements; versions from `iam`).
pub(crate) fn finance_authority_image(actor: &StartupWorkspaceActor) -> String {
    format!(
        "[{},{},{},{},{},{},{},{},{},{},{}]",
        json_str(&actor.user_id),
        json_str(&actor.assignment_id),
        json_str(&actor.role),
        json_str(&actor.company_id),
        json_opt_str(&actor.branch_id),
        json_opt_str(&actor.department_id),
        json_authority(&actor.authority),
        iam_json_i64(actor, "queuedAssignmentVersion"),
        iam_json_i64(actor, "identityVersion"),
        iam_json_i64(actor, "roleRevision"),
        iam_json_i64(actor, "hrAppointmentVersion"),
    )
}

/// Commerce TS `authorityImage` (9 elements, holding first): the POS
/// workspace 8-element image with `holdingId` prepended.
pub(crate) fn commerce_authority_image(holding_id: &str, actor: &StartupWorkspaceActor) -> String {
    let workspace = authority_image(actor);
    let inner = workspace
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or_default();
    format!("[{},{}]", json_str(holding_id), inner)
}

fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

fn company_finance_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_FINANCE_REQUIRED",
        "Use a current Company Finance assignment for POS posting setup.",
    )
}

/// TS `requirePosStartupFinanceAuthority` on the caller unit:
/// actor `finance.read` + `permission`, holding Company scope,
/// queued authority re-read, current `finance.read`, scope/company
/// recheck, production modules `pos`/`inventory`/`finance`.
pub async fn require_finance_authority(
    c: &mut PgConnection,
    actor: &StartupWorkspaceActor,
    permission: &str,
) -> Result<StartupWorkspaceActor, BusinessError> {
    if !actor.has("finance.read") || !actor.has(permission) {
        return Err(permission_required());
    }
    if actor.branch_id.is_some() || actor.department_id.is_some() {
        return Err(company_finance_required());
    }
    let current = require_queued_permission(c, actor, permission).await?;
    if !current.has("finance.read") {
        return Err(permission_required());
    }
    if current.branch_id.is_some()
        || current.department_id.is_some()
        || current.company_id != actor.company_id
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "COMPANY_FINANCE_REQUIRED",
            "Use a current Company Finance assignment.",
        ));
    }
    assert_production_modules(c, &actor.company_id).await?;
    Ok(current)
}

fn sha256_hex(preimage: &str) -> String {
    let digest = Sha256::digest(preimage.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(crate) struct ChartRow {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) base_currency: String,
    pub(crate) status: String,
    pub(crate) version: i64,
    pub(crate) source: String,
}

pub(crate) struct AccountRow {
    pub(crate) id: String,
    pub(crate) chart_id: String,
    pub(crate) code: String,
    pub(crate) name: String,
    pub(crate) category: String,
    pub(crate) currency: Option<String>,
    pub(crate) control_kind: String,
    pub(crate) status: String,
    pub(crate) version: i64,
    pub(crate) source: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct PeriodRow {
    pub id: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
    pub state: String,
    pub version: i64,
    pub source: String,
}

pub trait FinancePeriodsPort: Send + Sync {
    fn periods<'a>(&'a self, company_id: &'a str) -> StartupPortFuture<'a, Vec<PeriodRow>>;
}

pub(crate) struct RateRow {
    pub(crate) id: String,
    pub(crate) currency: String,
    pub(crate) effective_date: String,
    pub(crate) currency_per_usd: String,
    pub(crate) confirmed_at: i64,
    pub(crate) source: String,
}

pub(crate) struct References {
    pub(crate) charts: Vec<ChartRow>,
    pub(crate) accounts: Vec<AccountRow>,
    pub(crate) periods: Vec<PeriodRow>,
    pub(crate) rates: Vec<RateRow>,
    pub(crate) money: Vec<(String, String)>,
    pub(crate) image: String,
}

fn field_json(name: &str, rendered: String) -> String {
    format!("\"{name}\":{rendered}")
}

fn array_json(rows: &[String]) -> String {
    format!("[{}]", rows.join(","))
}

/// TS `references()` rows in native-read key order, then `image(rows)`.
pub(crate) async fn load_references(
    c: &mut PgConnection,
    company: &str,
) -> Result<References, BusinessError> {
    load_references_with_periods(c, company, None).await
}

pub(crate) async fn load_references_with_periods(
    c: &mut PgConnection,
    company: &str,
    supplied_periods: Option<Vec<PeriodRow>>,
) -> Result<References, BusinessError> {
    let mut refs = References {
        charts: Vec::new(),
        accounts: Vec::new(),
        periods: Vec::new(),
        rates: Vec::new(),
        money: Vec::new(),
        image: String::new(),
    };
    for row in sqlx::query(FIN_CHARTS_SQL)
        .bind(company)
        .fetch_all(&mut *c)
        .await
        .map_err(|_| unavailable())?
    {
        refs.charts.push(ChartRow {
            id: text(&row, "id")?,
            name: text(&row, "name")?,
            base_currency: text(&row, "base_currency")?,
            status: text(&row, "status")?,
            version: integer(&row, "version")?,
            source: text(&row, "source")?,
        });
    }
    for row in sqlx::query(FIN_ACCOUNTS_SQL)
        .bind(company)
        .fetch_all(&mut *c)
        .await
        .map_err(|_| unavailable())?
    {
        refs.accounts.push(AccountRow {
            id: text(&row, "id")?,
            chart_id: text(&row, "chart_id")?,
            code: text(&row, "code")?,
            name: text(&row, "name")?,
            category: text(&row, "category")?,
            currency: opt_text(&row, "currency")?,
            control_kind: text(&row, "control_kind")?,
            status: text(&row, "status")?,
            version: integer(&row, "version")?,
            source: text(&row, "source")?,
        });
    }
    match supplied_periods {
        Some(periods) => refs.periods = periods,
        None => {
            for row in sqlx::query(PREREQ_PERIODS_SQL)
                .bind(company)
                .fetch_all(&mut *c)
                .await
                .map_err(|_| unavailable())?
            {
                refs.periods.push(PeriodRow {
                    id: text(&row, "id")?,
                    name: text(&row, "name")?,
                    start_date: text(&row, "start_date")?,
                    end_date: text(&row, "end_date")?,
                    state: text(&row, "state")?,
                    version: integer(&row, "version")?,
                    source: text(&row, "source")?,
                });
            }
        }
    }
    for row in sqlx::query(PREREQ_RATES_SQL)
        .bind(company)
        .fetch_all(&mut *c)
        .await
        .map_err(|_| unavailable())?
    {
        refs.rates.push(RateRow {
            id: text(&row, "id")?,
            currency: text(&row, "currency")?,
            effective_date: text(&row, "effective_date")?,
            currency_per_usd: text(&row, "currency_per_usd")?,
            confirmed_at: integer(&row, "confirmed_at")?,
            source: text(&row, "source")?,
        });
    }
    for row in sqlx::query(PREREQ_MONEY_SQL)
        .bind(company)
        .bind(company)
        .fetch_all(&mut *c)
        .await
        .map_err(|_| unavailable())?
    {
        refs.money
            .push((text(&row, "kind")?, text(&row, "source")?));
    }
    let chart_json: Vec<String> = refs
        .charts
        .iter()
        .map(|row| {
            format!(
                "{{{},{},{},{},{},{}}}",
                field_json("id", json_str(&row.id)),
                field_json("name", json_str(&row.name)),
                field_json("base_currency", json_str(&row.base_currency)),
                field_json("status", json_str(&row.status)),
                field_json("version", row.version.to_string()),
                field_json("source", json_str(&row.source)),
            )
        })
        .collect();
    let account_json: Vec<String> = refs
        .accounts
        .iter()
        .map(|row| {
            format!(
                "{{{},{},{},{},{},{},{},{},{},{}}}",
                field_json("id", json_str(&row.id)),
                field_json("chart_id", json_str(&row.chart_id)),
                field_json("code", json_str(&row.code)),
                field_json("name", json_str(&row.name)),
                field_json("category", json_str(&row.category)),
                field_json("currency", json_opt_str(&row.currency)),
                field_json("control_kind", json_str(&row.control_kind)),
                field_json("status", json_str(&row.status)),
                field_json("version", row.version.to_string()),
                field_json("source", json_str(&row.source)),
            )
        })
        .collect();
    let period_json: Vec<String> = refs
        .periods
        .iter()
        .map(|row| {
            format!(
                "{{{},{},{},{},{},{},{}}}",
                field_json("id", json_str(&row.id)),
                field_json("name", json_str(&row.name)),
                field_json("start_date", json_str(&row.start_date)),
                field_json("end_date", json_str(&row.end_date)),
                field_json("state", json_str(&row.state)),
                field_json("version", row.version.to_string()),
                field_json("source", json_str(&row.source)),
            )
        })
        .collect();
    let rate_json: Vec<String> = refs
        .rates
        .iter()
        .map(|row| {
            format!(
                "{{{},{},{},{},{},{}}}",
                field_json("id", json_str(&row.id)),
                field_json("currency", json_str(&row.currency)),
                field_json("effective_date", json_str(&row.effective_date)),
                field_json("currency_per_usd", json_str(&row.currency_per_usd)),
                field_json("confirmed_at", row.confirmed_at.to_string()),
                field_json("source", json_str(&row.source)),
            )
        })
        .collect();
    let money_json: Vec<String> = refs
        .money
        .iter()
        .map(|(kind, source)| {
            format!(
                "{{{},{}}}",
                field_json("kind", json_str(kind)),
                field_json("source", json_str(source)),
            )
        })
        .collect();
    refs.image = array_json(&[
        array_json(&chart_json),
        array_json(&account_json),
        array_json(&period_json),
        array_json(&rate_json),
        array_json(&money_json),
    ]);
    Ok(refs)
}

fn date10(value: &str) -> Result<String, BusinessError> {
    if value.chars().count() < 10 {
        return Err(unavailable());
    }
    Ok(value.chars().take(10).collect())
}

fn rate_quote_view(raw: &str) -> String {
    if raw.contains('.') {
        let trimmed = raw.trim_end_matches('0');
        trimmed.strip_suffix('.').unwrap_or(trimmed).to_owned()
    } else {
        raw.to_owned()
    }
}

/// TS `postingState` + `contextKey` for the prerequisites read.
pub(crate) struct PrereqContext<'a> {
    pub(crate) refs_image: &'a str,
    pub(crate) configured: bool,
    pub(crate) history: bool,
    pub(crate) chart_id: Option<&'a str>,
    pub(crate) inventory_account_id: Option<&'a str>,
    pub(crate) mapping_image: &'a str,
    pub(crate) financial_image: &'a str,
    pub(crate) document_image: &'a str,
    pub(crate) stock_image: &'a str,
    pub(crate) production_image: &'a str,
    pub(crate) combined_image: &'a str,
    pub(crate) unsupported: bool,
}

pub(crate) fn prereq_context_key(
    holding_id: &str,
    current: &StartupWorkspaceActor,
    ctx: &PrereqContext<'_>,
) -> String {
    let PrereqContext {
        refs_image,
        configured,
        history,
        chart_id,
        inventory_account_id,
        mapping_image,
        financial_image,
        document_image,
        stock_image,
        production_image,
        combined_image,
        unsupported,
    } = *ctx;
    let state_json = format!(
        "{{\"configured\":{},\"history\":{},\"chartId\":{},\"inventoryAccountId\":{},\"mappingImage\":{},\"financialImage\":{},\"documentImage\":{},\"stockImage\":{},\"productionImage\":{},\"unsupportedExistingMapping\":{},\"image\":{}}}",
        configured,
        history,
        chart_id.map_or_else(|| "null".to_owned(), json_str),
        inventory_account_id.map_or_else(|| "null".to_owned(), json_str),
        json_str(mapping_image),
        json_str(financial_image),
        json_str(document_image),
        json_str(stock_image),
        json_str(production_image),
        unsupported,
        json_str(combined_image),
    );
    let preimage = format!(
        "[{},{},{},{},{},{},{},{},{},{},{},{}]",
        json_str(holding_id),
        json_str(&current.company_id),
        json_str(&current.user_id),
        json_str(&current.assignment_id),
        json_str(&current.role),
        json_authority(&current.authority),
        iam_json_i64(current, "queuedAssignmentVersion"),
        iam_json_i64(current, "identityVersion"),
        iam_json_i64(current, "roleRevision"),
        iam_json_i64(current, "hrAppointmentVersion"),
        json_str(refs_image),
        state_json,
    );
    sha256_hex(&preimage)
}

async fn bound_periods(
    finance_periods: Option<&dyn FinancePeriodsPort>,
    company: &str,
) -> Result<Option<Vec<PeriodRow>>, BusinessError> {
    match finance_periods {
        Some(port) => Ok(Some(port.periods(company).await?)),
        None => Ok(None),
    }
}

fn assert_periods_unchanged(
    original: &[PeriodRow],
    again: &[PeriodRow],
) -> Result<(), BusinessError> {
    if original == again {
        Ok(())
    } else {
        Err(BusinessError::new(
            FailureKind::Conflict,
            "POS_POSTING_CONTEXT_CHANGED",
            "The Finance periods changed during prerequisite discovery.",
        ))
    }
}

async fn prerequisites_unit(
    c: &mut PgConnection,
    holding_id: &str,
    actor: &StartupWorkspaceActor,
    permission: &str,
    finance_periods: Option<&dyn FinancePeriodsPort>,
) -> Result<PrerequisitesView, BusinessError> {
    acquire_read_leases(c).await?;
    let current = require_finance_authority(c, actor, permission).await?;
    let company = current.company_id.clone();
    let accesses = read_purchased_accesses(c, &company, &CAPABILITIES).await?;
    if accesses.len() != CAPABILITIES.len() || !accesses.iter().all(|row| row.history) {
        return Ok(PrerequisitesView::unavailable(
            company,
            PrerequisitesUnavailable::PurchaseRequired,
        ));
    }
    let supplied_periods = bound_periods(finance_periods, &company).await?;
    let refs = load_references_with_periods(c, &company, supplied_periods).await?;
    let mapping = finance_commerce_mapping(c, &company).await?;
    let documents = document_state(c, &company).await?;
    let production = pos_source_state(c, &company).await?;
    let stock = inventory_stock_state(c, &company).await?;
    let finance = finance_retained(c, &company).await?;
    let configured = mapping.is_some();
    let history =
        documents.goods || production.economics || stock.economics || finance.history_invalid;
    let unsupported = mapping.as_ref().is_some_and(|row| {
        refs.charts
            .iter()
            .find(|chart| chart.id == row.chart_id)
            .map(|chart| chart.base_currency.clone())
            != Some(row.currency.clone())
    });
    let mapping_image = mapping
        .as_ref()
        .map(|row| row.image.clone())
        .unwrap_or_else(|| "null".to_owned());
    let combined_image = format!(
        "[{},{},{},{},{},{},{},{}]",
        mapping_image,
        json_str(&documents.image),
        json_str(&production.image),
        json_str(&stock.image),
        finance.expected_sales_defaults_json,
        finance.service_json,
        finance.history_invalid,
        json_str(&finance.retained_financial_image),
    );
    let context_key = prereq_context_key(
        holding_id,
        &current,
        &PrereqContext {
            refs_image: &refs.image,
            configured,
            history,
            chart_id: mapping.as_ref().map(|row| row.chart_id.as_str()),
            inventory_account_id: mapping
                .as_ref()
                .map(|row| row.inventory_account_id.as_str()),
            mapping_image: &mapping_image,
            financial_image: &finance.retained_financial_image,
            document_image: &documents.image,
            stock_image: &stock.image,
            production_image: &production.image,
            combined_image: &combined_image,
            unsupported,
        },
    );
    let active = accesses.iter().all(|row| row.new_work);
    let final_actor = require_finance_authority(c, actor, permission).await?;
    if finance_authority_image(&current) != finance_authority_image(&final_actor) {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "POS_POSTING_CONTEXT_CHANGED",
            "The selected Finance authority changed during prerequisite discovery.",
        ));
    }
    for capability in CAPABILITIES {
        check_purchased_capability(c, &company, capability, "history").await?;
    }
    if let Some(again) = bound_periods(finance_periods, &company).await? {
        assert_periods_unchanged(&refs.periods, &again)?;
    }
    let can_write = current.has("finance.write");
    let initial = !configured && !history;
    let mut periods = Vec::with_capacity(refs.periods.len());
    for row in &refs.periods {
        periods.push(StartupPeriod {
            id: row.id.clone(),
            name: row.name.clone(),
            start_date: date10(&row.start_date)?,
            end_date: date10(&row.end_date)?,
            state: row.state.clone(),
            version: row.version,
        });
    }
    let mut rates = Vec::with_capacity(refs.rates.len());
    for row in &refs.rates {
        rates.push(StartupRate {
            id: row.id.clone(),
            currency: row.currency.clone(),
            effective_date: date10(&row.effective_date)?,
            currency_per_usd: rate_quote_view(&row.currency_per_usd),
            confirmed_at: row.confirmed_at,
        });
    }
    Ok(PrerequisitesView {
        company_id: company,
        available: true,
        configured: Some(configured),
        context_key: Some(context_key),
        can_create_chart: active && can_write && initial,
        can_create_account: active && can_write && !unsupported,
        can_create_period: active && can_write,
        can_confirm_rate: active && current.has("finance.approve"),
        unsupported_existing_mapping: unsupported,
        charts: refs
            .charts
            .iter()
            .filter(|row| row.status == "active")
            .map(|row| StartupChart {
                id: row.id.clone(),
                name: row.name.clone(),
                base_currency: row.base_currency.clone(),
            })
            .collect(),
        accounts: refs
            .accounts
            .iter()
            .filter(|row| row.status == "active" && row.currency.is_some())
            .map(|row| StartupAccount {
                id: row.id.clone(),
                chart_id: row.chart_id.clone(),
                code: row.code.clone(),
                name: row.name.clone(),
                category: row.category.clone(),
                currency: row.currency.clone().unwrap_or_default(),
                control_kind: row.control_kind.clone(),
            })
            .collect(),
        periods,
        rates,
        unavailable_reason: if !configured && history {
            Some(PrerequisitesUnavailable::HistoryRequiresReview)
        } else {
            None
        },
    })
}

/// Production [`StartupPrerequisitesPort`]: one serializable Holding
/// unit per call, bound per registered Holding (`holding_id` feeds
/// the TS `contextKey` tuple; the session port guarantees the
/// selected actor is holding-scoped).
pub struct PgStartupPrerequisitesPort {
    pool: DatabasePool,
    holding_id: String,
    finance_periods: Option<Arc<dyn FinancePeriodsPort>>,
}

impl PgStartupPrerequisitesPort {
    pub fn new(pool: DatabasePool, holding_id: impl Into<String>) -> Self {
        Self {
            pool,
            holding_id: holding_id.into(),
            finance_periods: None,
        }
    }

    pub fn with_finance_periods(
        pool: DatabasePool,
        holding_id: impl Into<String>,
        finance_periods: Arc<dyn FinancePeriodsPort>,
    ) -> Self {
        Self {
            pool,
            holding_id: holding_id.into(),
            finance_periods: Some(finance_periods),
        }
    }
}

impl StartupPrerequisitesPort for PgStartupPrerequisitesPort {
    fn prerequisites<'a>(
        &'a self,
        actor: &'a StartupWorkspaceActor,
    ) -> StartupPortFuture<'a, PrerequisitesView> {
        Box::pin(async move {
            let permission = if actor.has("finance.write") {
                "finance.write"
            } else {
                "finance.approve"
            };
            if actor.branch_id.is_some()
                || actor.department_id.is_some()
                || !actor.has("finance.read")
                || !actor.has(permission)
            {
                return Ok(PrerequisitesView::unavailable(
                    actor.company_id.clone(),
                    PrerequisitesUnavailable::AuthorityRequired,
                ));
            }
            let holding_id = self.holding_id.clone();
            let finance_periods = self.finance_periods.clone();
            let actor = Arc::new(actor.clone());
            PgUnitOfWork::new(self.pool.clone())
                .run(TransactionOptions::default(), move |connection| {
                    let actor = actor.clone();
                    let holding_id = holding_id.clone();
                    let finance_periods = finance_periods.clone();
                    Box::pin(async move {
                        prerequisites_unit(
                            &mut *connection,
                            &holding_id,
                            &actor,
                            permission,
                            finance_periods.as_deref(),
                        )
                        .await
                        .map_err(PgTransactionError::Business)
                    })
                })
                .await
                .map_err(business)
        })
    }
}

pub(crate) fn configuration_json(row: &PostingConfiguration) -> String {
    format!(
        "{{\"chartId\":{},\"currency\":{},\"receivableAccountId\":{},\"payableAccountId\":{},\"revenueAccountId\":{},\"inventoryAccountId\":{},\"clearingAccountId\":{},\"cogsAccountId\":{},\"inputTaxAccountId\":{},\"outputTaxAccountId\":{},\"cashAccountId\":{}}}",
        json_str(&row.chart_id),
        json_str(&row.currency),
        json_str(&row.receivable_account_id),
        json_str(&row.payable_account_id),
        json_str(&row.revenue_account_id),
        json_str(&row.inventory_account_id),
        json_str(&row.clearing_account_id),
        json_str(&row.cogs_account_id),
        json_str(&row.input_tax_account_id),
        json_str(&row.output_tax_account_id),
        json_str(&row.cash_account_id),
    )
}

pub(crate) async fn current_configuration(
    c: &mut PgConnection,
    company: &str,
) -> Result<Option<PostingConfiguration>, BusinessError> {
    let row = sqlx::query(MAPPING_SQL)
        .bind(company)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    row.map(|row| {
        Ok(PostingConfiguration {
            chart_id: text(&row, "chartId")?,
            currency: text(&row, "currency")?,
            receivable_account_id: text(&row, "receivableAccountId")?,
            payable_account_id: text(&row, "payableAccountId")?,
            revenue_account_id: text(&row, "revenueAccountId")?,
            inventory_account_id: text(&row, "inventoryAccountId")?,
            clearing_account_id: text(&row, "clearingAccountId")?,
            cogs_account_id: text(&row, "cogsAccountId")?,
            input_tax_account_id: text(&row, "inputTaxAccountId")?,
            output_tax_account_id: text(&row, "outputTaxAccountId")?,
            cash_account_id: text(&row, "cashAccountId")?,
        })
    })
    .transpose()
}

async fn mapping_unit(
    c: &mut PgConnection,
    holding_id: &str,
    actor: &StartupWorkspaceActor,
) -> Result<PostingSetupView, BusinessError> {
    acquire_read_leases(c).await?;
    let authority = require_finance_authority(c, actor, "finance.write").await?;
    let company = actor.company_id.clone();
    let accesses = read_purchased_accesses(c, &company, &CAPABILITIES).await?;
    if accesses.len() != CAPABILITIES.len() || !accesses.iter().all(|row| row.history) {
        return Ok(PostingSetupView::unavailable(
            company,
            MappingUnavailable::PurchaseRequired,
        ));
    }
    let configuration = current_configuration(c, &company).await?;
    let state = commerce_sources(c, &company).await?;
    let unsupported = configuration.as_ref().is_some_and(|row| {
        state
            .finance
            .charts
            .iter()
            .find(|chart| chart.id == row.chart_id)
            .map(|chart| chart.base_currency.clone())
            != Some(row.currency.clone())
    });
    let reason = if configuration.is_some() {
        None
    } else if state.documents.goods
        || state.production.economics
        || state.stock.economics
        || state.finance.history_invalid
    {
        Some(MappingUnavailable::HistoryRequiresReview)
    } else if state.finance.defaults_blocked
        || (state.documents.history && !state.finance.has_defaults)
    {
        Some(MappingUnavailable::SalesDefaultsRequired)
    } else {
        None
    };
    let again = require_finance_authority(c, actor, "finance.write").await?;
    if commerce_authority_image(holding_id, &authority)
        != commerce_authority_image(holding_id, &again)
    {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "POS_POSTING_CONTEXT_CHANGED",
            "Current Company Finance authority changed while reading POS posting setup.",
        ));
    }
    for capability in CAPABILITIES {
        check_purchased_capability(c, &company, capability, "history").await?;
    }
    let expected_json = match &state.finance.expected_sales_defaults {
        Some((id, version)) => format!("{{\"id\":{},\"version\":{version}}}", json_str(id)),
        None => "null".to_owned(),
    };
    let preimage = format!(
        "[{},{},{},{}]",
        json_str(&commerce_authority_image(holding_id, &authority)),
        json_str(&state.image()),
        expected_json,
        configuration
            .as_ref()
            .map_or_else(|| "null".to_owned(), configuration_json),
    );
    Ok(PostingSetupView {
        company_id: company,
        available: true,
        configured: Some(configuration.is_some()),
        version: Some(if configuration.is_some() { 1 } else { 0 }),
        can_configure: configuration.is_none()
            && reason.is_none()
            && accesses.iter().all(|row| row.new_work),
        context_key: Some(sha256_hex(&preimage)),
        configuration,
        charts: state
            .finance
            .charts
            .iter()
            .filter(|row| row.status == "active")
            .map(|row| StartupChart {
                id: row.id.clone(),
                name: row.name.clone(),
                base_currency: row.base_currency.clone(),
            })
            .collect(),
        accounts: state
            .finance
            .accounts
            .iter()
            .filter(|row| row.status == "active" && row.currency.is_some())
            .map(|row| StartupAccount {
                id: row.id.clone(),
                chart_id: row.chart_id.clone(),
                code: row.code.clone(),
                name: row.name.clone(),
                category: row.category.clone(),
                currency: row.currency.clone().unwrap_or_default(),
                control_kind: row.control_kind.clone(),
            })
            .collect(),
        expected_sales_defaults: state.finance.expected_sales_defaults.as_ref().map(
            |(id, version)| ExpectedSalesDefaults {
                id: id.clone(),
                version: *version,
            },
        ),
        requires_approved_defaults: state.documents.history,
        unsupported_existing_mapping: unsupported,
        unavailable_reason: reason,
    })
}

/// Production [`StartupMappingPort`]: one serializable Holding unit
/// per call, bound per registered Holding.
pub struct PgStartupMappingPort {
    pool: DatabasePool,
    holding_id: String,
}

impl PgStartupMappingPort {
    pub fn new(pool: DatabasePool, holding_id: impl Into<String>) -> Self {
        Self {
            pool,
            holding_id: holding_id.into(),
        }
    }
}

impl StartupMappingPort for PgStartupMappingPort {
    fn mapping<'a>(
        &'a self,
        actor: &'a StartupWorkspaceActor,
    ) -> StartupPortFuture<'a, PostingSetupView> {
        Box::pin(async move {
            if actor.branch_id.is_some()
                || actor.department_id.is_some()
                || !actor.has("finance.read")
                || !actor.has("finance.write")
            {
                return Ok(PostingSetupView::unavailable(
                    actor.company_id.clone(),
                    MappingUnavailable::AuthorityRequired,
                ));
            }
            let holding_id = self.holding_id.clone();
            let actor = Arc::new(actor.clone());
            PgUnitOfWork::new(self.pool.clone())
                .run(TransactionOptions::default(), move |connection| {
                    let actor = actor.clone();
                    let holding_id = holding_id.clone();
                    Box::pin(async move {
                        mapping_unit(&mut *connection, &holding_id, &actor)
                            .await
                            .map_err(PgTransactionError::Business)
                    })
                })
                .await
                .map_err(business)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> StartupWorkspaceActor {
        StartupWorkspaceActor {
            company_id: "co".to_owned(),
            branch_id: None,
            department_id: None,
            user_id: "u1".to_owned(),
            assignment_id: "a1".to_owned(),
            role: "finance_manager".to_owned(),
            authority: Some(serde_json::json!({
                "sessionId": "s1", "revision": 2, "assignmentVersion": 3,
            })),
            iam: Some(serde_json::json!({
                "personUserIds": ["u1"],
                "emergencyUntil": null,
                "roleRevision": 6,
                "identityVersion": 5,
                "permissions": ["finance.read"],
                "grantablePermissions": [],
                "principalId": "p1",
                "personId": "p1",
                "freshUntil": 9,
                "queuedAssignmentVersion": 4,
            })),
            permissions: vec!["finance.read".to_owned(), "finance.write".to_owned()],
        }
    }

    #[test]
    fn finance_authority_image_matches_ts_shape() {
        assert_eq!(
            finance_authority_image(&actor()),
            "[\"u1\",\"a1\",\"finance_manager\",\"co\",null,null,\
             {\"sessionId\":\"s1\",\"revision\":2,\"assignmentVersion\":3},4,5,6,null]"
        );
    }

    #[test]
    fn commerce_authority_image_prepends_holding() {
        let image = commerce_authority_image("holding-1", &actor());
        assert!(
            image.starts_with(
                "[\"holding-1\",\"co\",null,null,\"u1\",\"a1\",\"finance_manager\",\
                 {\"sessionId\":\"s1\",\"revision\":2,\"assignmentVersion\":3},"
            ),
            "{image}"
        );
        assert!(
            image.ends_with("\"queuedAssignmentVersion\":4}]"),
            "{image}"
        );
    }

    #[test]
    fn rate_quote_trim_matches_ts() {
        assert_eq!(rate_quote_view("1.0800"), "1.08");
        assert_eq!(rate_quote_view("150.0"), "150");
        assert_eq!(rate_quote_view("150"), "150");
        assert_eq!(rate_quote_view("0.500"), "0.5");
    }

    #[test]
    fn sql_literals_are_registered_shapes() {
        assert!(PREREQ_PERIODS_SQL.starts_with("SELECT p.id,p.name,p.start_date::text"));
        assert!(PREREQ_RATES_SQL.starts_with("SELECT r.id,r.currency,r.effective_date::text"));
        assert!(PREREQ_MONEY_SQL.contains("company_currency_scales"));
        assert!(PREREQ_MONEY_SQL.contains("ORDER BY kind"));
    }

    #[test]
    fn configuration_json_uses_columns_order() {
        let row = PostingConfiguration {
            chart_id: "c1".to_owned(),
            currency: "THB".to_owned(),
            receivable_account_id: "r".to_owned(),
            payable_account_id: "p".to_owned(),
            revenue_account_id: "rev".to_owned(),
            inventory_account_id: "inv".to_owned(),
            clearing_account_id: "clr".to_owned(),
            cogs_account_id: "cogs".to_owned(),
            input_tax_account_id: "it".to_owned(),
            output_tax_account_id: "ot".to_owned(),
            cash_account_id: "cash".to_owned(),
        };
        assert_eq!(
            configuration_json(&row),
            "{\"chartId\":\"c1\",\"currency\":\"THB\",\"receivableAccountId\":\"r\",\
             \"payableAccountId\":\"p\",\"revenueAccountId\":\"rev\",\
             \"inventoryAccountId\":\"inv\",\"clearingAccountId\":\"clr\",\
             \"cogsAccountId\":\"cogs\",\"inputTaxAccountId\":\"it\",\
             \"outputTaxAccountId\":\"ot\",\"cashAccountId\":\"cash\"}"
        );
    }

    #[derive(Clone, Default)]
    struct PeriodsFake {
        seen: Arc<std::sync::Mutex<Vec<String>>>,
        error: Option<BusinessError>,
    }

    impl PeriodsFake {
        fn row() -> PeriodRow {
            PeriodRow {
                id: "p1".to_owned(),
                name: "January".to_owned(),
                start_date: "2026-01-01".to_owned(),
                end_date: "2026-01-31".to_owned(),
                state: "open".to_owned(),
                version: 0,
                source: "{}".to_owned(),
            }
        }
    }

    impl FinancePeriodsPort for PeriodsFake {
        fn periods<'a>(
            &'a self,
            company_id: &'a str,
        ) -> StartupPortFuture<'a, Vec<PeriodRow>> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(company_id.to_owned());
                match &self.error {
                    Some(error) => Err(error.clone()),
                    None => Ok(vec![Self::row()]),
                }
            })
        }
    }

    fn lazy_pool() -> DatabasePool {
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool_lazy,
        };
        let config = DatabaseConfig::from_url("postgres://127.0.0.1:1/erpx_unused").unwrap();
        connect_pool_lazy(&config, PoolLimits::default()).unwrap()
    }

    #[tokio::test]
    async fn legacy_prerequisites_port_leaves_periods_unbound() {
        let port = PgStartupPrerequisitesPort::new(lazy_pool(), "holding-1");
        assert!(port.finance_periods.is_none());
    }

    #[tokio::test]
    async fn bound_periods_calls_port_once_with_current_company() {
        let fake = PeriodsFake::default();
        let seen = Arc::clone(&fake.seen);
        let supplied = bound_periods(Some(&fake), "co").await.unwrap();
        let rows = supplied.expect("split binding supplies periods");
        assert_eq!(*seen.lock().unwrap(), vec!["co".to_owned()]);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "p1");
        assert_eq!(rows[0].start_date, "2026-01-01");
        assert_eq!(rows[0].version, 0);
        assert_eq!(rows[0].source, "{}");
    }

    #[tokio::test]
    async fn bound_periods_propagates_port_error_without_sql_fallback() {
        let error = BusinessError::new(
            FailureKind::Unavailable,
            "FINANCE_PERIODS_UNAVAILABLE",
            "The Finance periods service is unavailable.",
        );
        let fake = PeriodsFake {
            seen: Arc::default(),
            error: Some(error.clone()),
        };
        let seen = Arc::clone(&fake.seen);
        let propagated = match bound_periods(Some(&fake), "co").await {
            Ok(_) => panic!("split port error must propagate"),
            Err(error) => error,
        };
        assert_eq!(propagated, error);
        assert_eq!(*seen.lock().unwrap(), vec!["co".to_owned()]);
    }

    #[tokio::test]
    async fn unbound_periods_selects_sql_branch() {
        let supplied = bound_periods(None, "co").await.unwrap();
        assert!(supplied.is_none());
    }

    #[tokio::test]
    async fn prerequisites_guard_never_calls_periods_port() {
        let fake = PeriodsFake::default();
        let seen = Arc::clone(&fake.seen);
        let port = PgStartupPrerequisitesPort::with_finance_periods(
            lazy_pool(),
            "holding-1",
            Arc::new(fake),
        );
        let mut guarded = actor();
        guarded.branch_id = Some("b1".to_owned());
        let view = port.prerequisites(&guarded).await.unwrap();
        assert!(!view.available);
        assert_eq!(
            view.unavailable_reason,
            Some(PrerequisitesUnavailable::AuthorityRequired)
        );
        assert_eq!(view.company_id, "co");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[test]
    fn periods_unchanged_passes_when_identical() {
        let row = PeriodsFake::row();
        assert_periods_unchanged(
            std::slice::from_ref(&row),
            std::slice::from_ref(&row),
        )
        .unwrap();
        assert_periods_unchanged(&[], &[]).unwrap();
    }

    #[test]
    fn periods_drift_conflicts_on_version_change_and_removal() {
        let row = PeriodsFake::row();
        let mut changed = row.clone();
        changed.version = 1;
        let expected = BusinessError::new(
            FailureKind::Conflict,
            "POS_POSTING_CONTEXT_CHANGED",
            "The Finance periods changed during prerequisite discovery.",
        );
        assert_eq!(
            assert_periods_unchanged(
                std::slice::from_ref(&row),
                std::slice::from_ref(&changed),
            )
            .unwrap_err(),
            expected
        );
        assert_eq!(
            assert_periods_unchanged(std::slice::from_ref(&row), &[]).unwrap_err(),
            expected
        );
    }

    #[tokio::test]
    async fn mapping_empty_scope_is_unavailable_without_db() {
        let port = PgStartupMappingPort::new(lazy_pool(), "holding-1");
        let mut guarded = actor();
        guarded.branch_id = Some(String::new());
        let view = port.mapping(&guarded).await.unwrap();
        assert!(!view.available);
        assert_eq!(
            view.unavailable_reason,
            Some(MappingUnavailable::AuthorityRequired)
        );
        assert_eq!(view.company_id, "co");
        let mut guarded = actor();
        guarded.department_id = Some(String::new());
        let view = port.mapping(&guarded).await.unwrap();
        assert!(!view.available);
        assert_eq!(
            view.unavailable_reason,
            Some(MappingUnavailable::AuthorityRequired)
        );
        assert_eq!(view.company_id, "co");
    }
}
