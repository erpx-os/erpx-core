//! Pure domain for the native R3 Finance posting prerequisites (supply and
//! sales families).
//!
//! Mirrors the retained TS owners:
//! - supply: `adapters/supply-posting-prerequisites.ts` +
//!   `domain/supply-posting-prerequisites.ts` (view type + envelope schemas)
//! - sales: `adapters/sales-posting-setup.ts` +
//!   `domain/sales-posting-setup.ts`
//!
//! Only reference projection, the `available`/`can*` verdicts, the command
//! guards (purchase denial, supply history guard, `contextKey` image) and the
//! strict `{expectedVersion:0,contextKey,input}` envelope live here. Session,
//! Company scope, queued authority, purchased-access reads, locks, the
//! `contextKey` SHA-256 image and the `finance_setup` writes stay with
//! composition behind the HTTP backend trait; this module never opens a pool.
use crate::adapters::finance_setup::{CreateAccountInput, CreateChartInput, CreatePeriodInput};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Purpose capabilities for the supply family (TS `capabilities`). The sales
/// family is strict on its single capability; generic `finance.accounting`
/// is never consulted for these purpose-bound routes.
pub const SUPPLY_CAPABILITIES: [&str; 2] = ["supply.receiving", "finance.inventory-valuation"];
pub const SALES_CAPABILITY: &str = "finance.sales-posting";

pub const POSTING_PREREQ_UNAVAILABLE_CODE: &str = "FINANCE_POSTING_PREREQUISITES_UNAVAILABLE";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PostingKind {
    Chart,
    Account,
    Period,
    Rate,
    Defaults,
    Decision,
}

impl PostingKind {
    /// Retained command operation names (TS `operations`).
    pub fn operation(self) -> &'static str {
        match self {
            PostingKind::Chart => "finance.chart.create",
            PostingKind::Account => "finance.account.create",
            PostingKind::Period => "finance.period.create",
            PostingKind::Rate => "money.rate.confirm",
            PostingKind::Defaults => "finance.sales-defaults.prepare",
            PostingKind::Decision => "finance.sales-defaults.decide",
        }
    }

    /// Retained writer lock names (TS `writerLocks`).
    pub fn writer_lock(self) -> &'static str {
        match self {
            PostingKind::Chart => "finance_lock_writer_chart_rowx",
            PostingKind::Account => "finance_lock_writer_account_rowx",
            PostingKind::Period => "finance_lock_writer_period_rowx",
            PostingKind::Rate => "finance_lock_writer_rate_rowx",
            PostingKind::Defaults | PostingKind::Decision => "finance_lock_sales_defaults_rowx",
        }
    }
}

pub fn data_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        POSTING_PREREQ_UNAVAILABLE_CODE,
        "The Finance posting prerequisites are unavailable.",
    )
}

pub fn validation_failed(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

pub fn invalid_json() -> BusinessError {
    BusinessError::invalid("INVALID_JSON", "Use valid JSON.")
}

/// TS `checkPurchasedCapability` denial: 403 with the decision code and the
/// retained message. Denial codes are the `purchasedCapability` set.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PurchaseVerdict {
    pub allowed: bool,
    pub code: &'static str,
}

const PURCHASE_DENIAL_CODES: [&str; 4] = [
    "PACKAGE_REQUIRED",
    "PACKAGE_DRAINING",
    "PACKAGE_INACTIVE",
    "DEPENDENCY_REQUIRED",
];

impl PurchaseVerdict {
    pub fn granted() -> Self {
        Self {
            allowed: true,
            code: "GRANTED",
        }
    }

    pub fn denied(code: &'static str) -> Self {
        let code = if PURCHASE_DENIAL_CODES.contains(&code) {
            code
        } else {
            "PACKAGE_REQUIRED"
        };
        Self {
            allowed: false,
            code,
        }
    }

    pub fn from_access(allowed: bool, denial_code: &'static str) -> Self {
        if allowed {
            Self::granted()
        } else {
            Self::denied(denial_code)
        }
    }

    pub fn require(self) -> Result<(), BusinessError> {
        if self.allowed {
            Ok(())
        } else {
            Err(BusinessError::new(
                FailureKind::Forbidden,
                self.code,
                "This package does not permit the requested work.",
            ))
        }
    }
}

pub fn supply_context_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "COMMERCE_POSTING_CONTEXT_CHANGED",
        "The selected work context or posting references changed. Keep the draft and review the current prerequisites.",
    )
}

pub fn sales_context_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "SALES_POSTING_CONTEXT_CHANGED",
        "The selected Finance context or posting references changed. Keep the draft and review the current setup.",
    )
}

pub fn supply_history_requires_review() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "COMMERCE_POSTING_HISTORY_REQUIRES_REVIEW",
        "Initial chart and account setup cannot replace an existing mapping or historical source.",
    )
}

/// Supply command guard, non-replay path, in TS order: purchased capability
/// (new-work), then the initial-setup history guard for chart/account, then
/// the `contextKey` image. Replay handling stays with composition.
pub fn supply_require_command(
    kind: PostingKind,
    verdict: PurchaseVerdict,
    configured: bool,
    history: bool,
    expected_context_key: &str,
    supplied_context_key: &str,
) -> Result<(), BusinessError> {
    verdict.require()?;
    if matches!(kind, PostingKind::Chart | PostingKind::Account) && (configured || history) {
        return Err(supply_history_requires_review());
    }
    if supplied_context_key != expected_context_key {
        return Err(supply_context_changed());
    }
    Ok(())
}

/// Sales command guard, non-replay path, in TS order: strict purchased
/// capability (new-work), then the `contextKey` image.
pub fn sales_require_command(
    _kind: PostingKind,
    verdict: PurchaseVerdict,
    expected_context_key: &str,
    supplied_context_key: &str,
) -> Result<(), BusinessError> {
    verdict.require()?;
    if supplied_context_key != expected_context_key {
        return Err(sales_context_changed());
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Reference rows (owner SQL projections) and retained views
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct ChartRef {
    pub id: String,
    pub name: String,
    pub base_currency: String,
    pub status: String,
}

#[derive(Clone, Debug)]
pub struct AccountRef {
    pub id: String,
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub currency: String,
    pub control_kind: String,
    pub status: String,
}

#[derive(Clone, Debug)]
pub struct PeriodRef {
    pub id: String,
    pub name: String,
    /// SQL date text; the retained projection keeps the first 10 chars.
    pub start_date: String,
    pub end_date: String,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug)]
pub struct RateRef {
    pub id: String,
    pub currency: String,
    pub effective_date: String,
    /// Decimal text as cast by SQL (`currency_per_usd::text`).
    pub currency_per_usd: String,
    pub confirmed_at: i64,
}

#[derive(Clone, Debug)]
pub struct SalesDefaultRef {
    pub id: String,
    pub chart_id: String,
    pub currency: String,
    pub receivable_account_id: String,
    pub revenue_account_id: String,
    pub tax_account_id: Option<String>,
    pub status: String,
    pub version: i64,
    pub reason: String,
    pub review_reason: Option<String>,
    pub created_by: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PostingChartView {
    pub id: String,
    pub name: String,
    pub base_currency: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PostingAccountView {
    pub id: String,
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub currency: String,
    pub control_kind: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PostingPeriodView {
    pub id: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PostingRateView {
    pub id: String,
    pub currency: String,
    pub effective_date: String,
    pub currency_per_usd: String,
    pub confirmed_at: i64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SupplyPostingPrerequisitesView {
    pub company_id: String,
    pub available: bool,
    pub configured: Option<bool>,
    pub context_key: Option<String>,
    pub can_create_chart: bool,
    pub can_create_account: bool,
    pub can_create_period: bool,
    pub can_confirm_rate: bool,
    pub charts: Vec<PostingChartView>,
    pub accounts: Vec<PostingAccountView>,
    pub periods: Vec<PostingPeriodView>,
    pub rates: Vec<PostingRateView>,
    pub unavailable_reason: Option<&'static str>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SalesDefaultView {
    pub id: String,
    pub chart_id: String,
    pub currency: String,
    pub receivable_account_id: String,
    pub revenue_account_id: String,
    pub tax_account_id: Option<String>,
    pub status: String,
    pub version: i64,
    pub reason: String,
    pub review_reason: Option<String>,
    pub can_review: bool,
    pub can_approve: bool,
    pub can_reject: bool,
    pub usable: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SalesPostingSetupView {
    pub company_id: String,
    pub available: bool,
    pub context_key: Option<String>,
    pub unavailable_reason: Option<&'static str>,
    pub can_create_chart: bool,
    pub can_create_account: bool,
    pub can_create_period: bool,
    pub can_confirm_rate: bool,
    pub can_prepare_defaults: bool,
    pub charts: Vec<PostingChartView>,
    pub accounts: Vec<PostingAccountView>,
    pub periods: Vec<PostingPeriodView>,
    pub rates: Vec<PostingRateView>,
    pub defaults: Vec<SalesDefaultView>,
}

/// Composition facts for the supply view after authority, purchased reads,
/// locks and the `contextKey` image. `purchase_history`/`purchase_new_work`
/// are the conjunction over `SUPPLY_CAPABILITIES`.
#[derive(Clone, Debug)]
pub struct SupplyViewFacts {
    pub company_id: String,
    pub authority_ready: bool,
    pub purchase_history: bool,
    pub purchase_new_work: bool,
    pub can_write: bool,
    pub can_approve: bool,
    pub configured: bool,
    pub history: bool,
    pub context_key: String,
}

/// Composition facts for the sales view. Purchase facts are for the strict
/// `SALES_CAPABILITY` only.
#[derive(Clone, Debug)]
pub struct SalesViewFacts {
    pub company_id: String,
    pub authority_ready: bool,
    pub purchase_history: bool,
    pub purchase_new_work: bool,
    pub purchase_settle_existing: bool,
    pub can_write: bool,
    pub can_approve: bool,
    pub current_user_id: String,
    pub person_user_ids: Vec<String>,
    pub context_key: String,
}

fn date10(value: &str) -> Result<String, BusinessError> {
    if value.chars().count() < 10 {
        return Err(data_unavailable());
    }
    Ok(value[..10].to_owned())
}

/// TS trim: only a decimal containing `.` loses trailing zeros and a bare dot.
fn currency_per_usd(raw: &str) -> String {
    if raw.contains('.') {
        let trimmed = raw.trim_end_matches('0');
        trimmed.strip_suffix('.').unwrap_or(trimmed).to_owned()
    } else {
        raw.to_owned()
    }
}

fn chart_views(rows: &[ChartRef]) -> Vec<PostingChartView> {
    rows.iter()
        .filter(|row| row.status == "active")
        .map(|row| PostingChartView {
            id: row.id.clone(),
            name: row.name.clone(),
            base_currency: row.base_currency.clone(),
        })
        .collect()
}

fn account_views(rows: &[AccountRef]) -> Vec<PostingAccountView> {
    rows.iter()
        .filter(|row| row.status == "active")
        .map(|row| PostingAccountView {
            id: row.id.clone(),
            chart_id: row.chart_id.clone(),
            code: row.code.clone(),
            name: row.name.clone(),
            category: row.category.clone(),
            currency: row.currency.clone(),
            control_kind: row.control_kind.clone(),
        })
        .collect()
}

fn period_views(rows: &[PeriodRef]) -> Result<Vec<PostingPeriodView>, BusinessError> {
    rows.iter()
        .map(|row| {
            Ok(PostingPeriodView {
                id: row.id.clone(),
                name: row.name.clone(),
                start_date: date10(&row.start_date)?,
                end_date: date10(&row.end_date)?,
                state: row.state.clone(),
                version: row.version,
            })
        })
        .collect()
}

fn rate_views(rows: &[RateRef]) -> Result<Vec<PostingRateView>, BusinessError> {
    rows.iter()
        .map(|row| {
            Ok(PostingRateView {
                id: row.id.clone(),
                currency: row.currency.clone(),
                effective_date: date10(&row.effective_date)?,
                currency_per_usd: currency_per_usd(&row.currency_per_usd),
                confirmed_at: row.confirmed_at,
            })
        })
        .collect()
}

fn to_value<T: Serialize>(view: T) -> Result<Value, BusinessError> {
    serde_json::to_value(view).map_err(|_| data_unavailable())
}

/// Exact retained supply view. Unavailable authority/purchase keeps
/// `configured`/`contextKey` null and every list empty (TS `unavailable`).
pub fn supply_view(
    facts: &SupplyViewFacts,
    charts: &[ChartRef],
    accounts: &[AccountRef],
    periods: &[PeriodRef],
    rates: &[RateRef],
) -> Result<Value, BusinessError> {
    let unavailable = |reason: &'static str| {
        to_value(SupplyPostingPrerequisitesView {
            company_id: facts.company_id.clone(),
            available: false,
            configured: None,
            context_key: None,
            can_create_chart: false,
            can_create_account: false,
            can_create_period: false,
            can_confirm_rate: false,
            charts: Vec::new(),
            accounts: Vec::new(),
            periods: Vec::new(),
            rates: Vec::new(),
            unavailable_reason: Some(reason),
        })
    };
    if !facts.authority_ready {
        return unavailable("authority-required");
    }
    if !facts.purchase_history {
        return unavailable("purchase-required");
    }
    let initial = !facts.configured && !facts.history;
    let active = facts.purchase_new_work;
    to_value(SupplyPostingPrerequisitesView {
        company_id: facts.company_id.clone(),
        available: true,
        configured: Some(facts.configured),
        context_key: Some(facts.context_key.clone()),
        can_create_chart: active && facts.can_write && initial,
        can_create_account: active && facts.can_write && initial,
        can_create_period: active && facts.can_write,
        can_confirm_rate: active && facts.can_approve,
        charts: chart_views(charts),
        accounts: account_views(accounts),
        periods: period_views(periods)?,
        rates: rate_views(rates)?,
        unavailable_reason: if !facts.configured && facts.history {
            Some("history-requires-review")
        } else {
            None
        },
    })
}

fn same_person(facts: &SalesViewFacts, created_by: &str) -> bool {
    created_by == facts.current_user_id || facts.person_user_ids.iter().any(|id| id == created_by)
}

/// TS `usable`: approved defaults resolve to active same-chart, same-currency
/// receivable/revenue (and optional liability tax) accounts.
fn sales_default_usable(
    charts: &[ChartRef],
    accounts: &[AccountRef],
    row: &SalesDefaultRef,
) -> bool {
    let chart_ok = charts
        .iter()
        .any(|chart| chart.id == row.chart_id && chart.status == "active");
    let account_ok = |id: &str| {
        accounts
            .iter()
            .find(|account| account.id == id)
            .is_some_and(|account| {
                account.status == "active"
                    && account.chart_id == row.chart_id
                    && account.currency == row.currency
            })
    };
    let receivable = accounts.iter().find(|a| a.id == row.receivable_account_id);
    let revenue = accounts.iter().find(|a| a.id == row.revenue_account_id);
    let tax_ok = match &row.tax_account_id {
        None => true,
        Some(id) => accounts
            .iter()
            .find(|a| &a.id == id)
            .is_some_and(|tax| tax.category == "liability" && tax.control_kind == "none"),
    };
    chart_ok
        && account_ok(&row.receivable_account_id)
        && account_ok(&row.revenue_account_id)
        && tax_ok
        && receivable.is_some_and(|a| a.control_kind == "receivable")
        && revenue.is_some_and(|a| a.category == "revenue")
}

/// Exact retained sales view (TS `salesPostingSetup`, strict capability).
pub fn sales_view(
    facts: &SalesViewFacts,
    charts: &[ChartRef],
    accounts: &[AccountRef],
    periods: &[PeriodRef],
    rates: &[RateRef],
    defaults: &[SalesDefaultRef],
) -> Result<Value, BusinessError> {
    let unavailable = |reason: &'static str| {
        to_value(SalesPostingSetupView {
            company_id: facts.company_id.clone(),
            available: false,
            context_key: None,
            unavailable_reason: Some(reason),
            can_create_chart: false,
            can_create_account: false,
            can_create_period: false,
            can_confirm_rate: false,
            can_prepare_defaults: false,
            charts: Vec::new(),
            accounts: Vec::new(),
            periods: Vec::new(),
            rates: Vec::new(),
            defaults: Vec::new(),
        })
    };
    if !facts.authority_ready {
        return unavailable("authority-required");
    }
    if !facts.purchase_history {
        return unavailable("purchase-required");
    }
    let new_work = facts.purchase_new_work;
    let default_views = defaults
        .iter()
        .map(|row| {
            let draft = row.status == "draft";
            let not_self = !same_person(facts, &row.created_by);
            SalesDefaultView {
                id: row.id.clone(),
                chart_id: row.chart_id.clone(),
                currency: row.currency.clone(),
                receivable_account_id: row.receivable_account_id.clone(),
                revenue_account_id: row.revenue_account_id.clone(),
                tax_account_id: row.tax_account_id.clone(),
                status: row.status.clone(),
                version: row.version,
                reason: row.reason.clone(),
                review_reason: row.review_reason.clone(),
                can_review: draft
                    && (new_work || facts.purchase_settle_existing)
                    && facts.can_approve
                    && not_self,
                can_approve: draft && new_work && facts.can_approve && not_self,
                can_reject: draft
                    && facts.purchase_settle_existing
                    && facts.can_approve
                    && not_self,
                usable: row.status == "approved" && sales_default_usable(charts, accounts, row),
            }
        })
        .collect();
    to_value(SalesPostingSetupView {
        company_id: facts.company_id.clone(),
        available: true,
        context_key: Some(facts.context_key.clone()),
        unavailable_reason: None,
        can_create_chart: new_work && facts.can_write,
        can_create_account: new_work && facts.can_write,
        can_create_period: new_work && facts.can_write,
        can_confirm_rate: new_work && facts.can_approve,
        can_prepare_defaults: new_work && facts.can_write,
        charts: chart_views(charts),
        accounts: account_views(accounts),
        periods: period_views(periods)?,
        rates: rate_views(rates)?,
        defaults: default_views,
    })
}

// ---------------------------------------------------------------------------
// Strict `{expectedVersion:0,contextKey,input}` envelope (TS zod schemas)
// ---------------------------------------------------------------------------

pub fn valid_context_key(value: &str) -> bool {
    value.chars().count() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn trimmed(value: &str, min: usize, max: usize) -> Option<String> {
    let value = value.trim();
    (utf16_len(value) >= min && utf16_len(value) <= max).then(|| value.to_owned())
}

fn currency3(value: &str) -> Option<String> {
    // Zod checks `length(3)` before the uppercase transform.
    (utf16_len(value) == 3).then(|| value.to_uppercase())
}

fn is_valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !bytes
        .iter()
        .enumerate()
        .all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit())
    {
        return false;
    }
    let Ok(year) = value[0..4].parse::<i32>() else {
        return false;
    };
    let Ok(month) = value[5..7].parse::<u32>() else {
        return false;
    };
    let Ok(day) = value[8..10].parse::<u32>() else {
        return false;
    };
    if !(1..=12).contains(&month) || day == 0 {
        return false;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    day <= days[(month - 1) as usize]
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PostingEnvelope<T> {
    pub expected_version: i64,
    pub context_key: String,
    pub input: T,
}

/// Parse and shape-validate an envelope: malformed JSON is `INVALID_JSON`,
/// every strict-schema failure is `VALIDATION_FAILED` (the TS route mapping).
/// Input-specific zod bounds run in each `Posting*Input::into_setup`.
pub fn parse_posting_envelope<T: serde::de::DeserializeOwned>(
    body: &[u8],
) -> Result<PostingEnvelope<T>, BusinessError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| invalid_json())?;
    let envelope: PostingEnvelope<T> = serde_json::from_value(value)
        .map_err(|_| validation_failed("Invalid posting prerequisites request."))?;
    if envelope.expected_version != 0 {
        return Err(validation_failed("expectedVersion must be 0."));
    }
    if !valid_context_key(&envelope.context_key) {
        return Err(validation_failed("contextKey must be a SHA-256 hex image."));
    }
    Ok(envelope)
}

fn default_basis() -> String {
    "IFRS".into()
}

fn default_control_kind() -> String {
    "none".into()
}

const ACCOUNT_CATEGORIES: [&str; 7] = [
    "asset",
    "liability",
    "equity",
    "revenue",
    "expense",
    "other_income",
    "other_expense",
];
const CONTROL_KINDS: [&str; 4] = ["none", "receivable", "payable", "bank"];

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PostingChartInput {
    pub name: String,
    pub base_currency: String,
    #[serde(default = "default_basis")]
    pub accounting_basis: String,
}

impl PostingChartInput {
    pub fn into_setup(self) -> Result<CreateChartInput, BusinessError> {
        let name = trimmed(&self.name, 1, 160)
            .ok_or_else(|| validation_failed("Use a chart name of 1 to 160 characters."))?;
        let base_currency = currency3(&self.base_currency)
            .ok_or_else(|| validation_failed("Use a three-letter base currency."))?;
        let basis = self.accounting_basis.trim();
        if utf16_len(basis) > 40 {
            return Err(validation_failed(
                "Use an accounting basis of at most 40 characters.",
            ));
        }
        Ok(CreateChartInput {
            name,
            base_currency,
            accounting_basis: basis.to_owned(),
        })
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PostingAccountInput {
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    #[serde(default)]
    pub parent_id: Option<String>,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default)]
    pub is_control: bool,
    #[serde(default = "default_control_kind")]
    pub control_kind: String,
}

impl PostingAccountInput {
    pub fn into_setup(self) -> Result<CreateAccountInput, BusinessError> {
        if self.chart_id.is_empty() {
            return Err(validation_failed("Use a chart for the account."));
        }
        let code = trimmed(&self.code, 1, 40)
            .ok_or_else(|| validation_failed("Use an account code of 1 to 40 characters."))?;
        let name = trimmed(&self.name, 1, 160)
            .ok_or_else(|| validation_failed("Use an account name of 1 to 160 characters."))?;
        if !ACCOUNT_CATEGORIES.contains(&self.category.as_str()) {
            return Err(validation_failed("Use a known account category."));
        }
        if self
            .parent_id
            .as_deref()
            .is_some_and(|value| utf16_len(value) > 128)
        {
            return Err(validation_failed(
                "Use a shorter parent account identifier.",
            ));
        }
        let currency = match &self.currency {
            None => None,
            Some(value) => Some(
                currency3(value)
                    .ok_or_else(|| validation_failed("Use a three-letter account currency."))?,
            ),
        };
        if !CONTROL_KINDS.contains(&self.control_kind.as_str()) {
            return Err(validation_failed("Use a known account control kind."));
        }
        Ok(CreateAccountInput {
            chart_id: self.chart_id,
            code,
            name,
            category: self.category,
            parent_id: self.parent_id,
            currency,
            is_control: self.is_control,
            control_kind: self.control_kind,
        })
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PostingPeriodInput {
    pub name: String,
    pub start_date: String,
    pub end_date: String,
}

impl PostingPeriodInput {
    pub fn into_setup(self) -> Result<CreatePeriodInput, BusinessError> {
        let name = trimmed(&self.name, 1, 100)
            .ok_or_else(|| validation_failed("Use a period name of 1 to 100 characters."))?;
        if !is_valid_date(&self.start_date) || !is_valid_date(&self.end_date) {
            return Err(validation_failed("Use valid period start and end dates."));
        }
        Ok(CreatePeriodInput {
            name,
            start_date: self.start_date,
            end_date: self.end_date,
        })
    }
}

fn valid_rate_quote(value: &str) -> bool {
    // TS `manualRateSchema`: /^\d{1,20}(?:\.\d{1,18})?$/
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (value, None),
    };
    (1..=20).contains(&whole.chars().count())
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && match fraction {
            None => true,
            Some(fraction) => {
                (1..=18).contains(&fraction.chars().count())
                    && fraction.bytes().all(|byte| byte.is_ascii_digit())
            }
        }
}

/// TS `manualRateSchema` input (supply/sales rate confirm). The currency
/// must already be an uppercase ISO code (no transform) and not USD.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PostingRateInput {
    pub currency: String,
    pub effective_date: String,
    pub currency_per_usd: String,
    #[serde(default)]
    pub note: String,
}

/// Normalized manual-rate writer input handed to the owner writer.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConfirmRateInput {
    pub currency: String,
    pub effective_date: String,
    pub currency_per_usd: String,
    pub note: String,
}

impl PostingRateInput {
    pub fn into_setup(self) -> Result<ConfirmRateInput, BusinessError> {
        if self.currency.chars().count() != 3 || !self.currency.bytes().all(|byte| byte.is_ascii_uppercase())
        {
            return Err(validation_failed("Use a current ISO 4217 code."));
        }
        if self.currency == "USD" {
            return Err(validation_failed("USD has a fixed rate of 1."));
        }
        let known = crate::adapters::postgres_journal_facts::embedded_currency_rules()
            .map_err(|_| data_unavailable())?
            .contains(&self.currency);
        if !known {
            return Err(validation_failed("Use a current ISO 4217 code."));
        }
        if !is_valid_date(&self.effective_date) || !valid_rate_quote(&self.currency_per_usd) {
            return Err(validation_failed(
                "Enter a positive decimal rate with a valid effective date.",
            ));
        }
        let note = trimmed(&self.note, 0, 500)
            .ok_or_else(|| validation_failed("Use a rate note of at most 500 characters."))?;
        Ok(ConfirmRateInput {
            currency: self.currency,
            effective_date: self.effective_date,
            currency_per_usd: self.currency_per_usd,
            note,
        })
    }
}

/// Retained rate-confirm result (TS `confirmPostingRateInTransaction`).
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RateResult {
    pub id: String,
    pub currency: String,
    pub effective_date: String,
    pub currency_per_usd: String,
    pub confirmed_at: i64,
}

/// TS `salesDefaultsSchema` input (sales defaults prepare).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PostingSalesDefaultsInput {
    pub chart_id: String,
    pub currency: String,
    pub receivable_account_id: String,
    pub revenue_account_id: String,
    #[serde(default)]
    pub tax_account_id: Option<String>,
    pub reason: String,
}

/// Normalized sales-defaults prepare writer input.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SalesDefaultsPrepareInput {
    pub chart_id: String,
    pub currency: String,
    pub receivable_account_id: String,
    pub revenue_account_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tax_account_id: Option<String>,
    pub reason: String,
}

impl PostingSalesDefaultsInput {
    pub fn into_setup(self) -> Result<SalesDefaultsPrepareInput, BusinessError> {
        if self.chart_id.is_empty()
            || self.receivable_account_id.is_empty()
            || self.revenue_account_id.is_empty()
        {
            return Err(validation_failed(
                "Choose a chart and receivable and revenue accounts.",
            ));
        }
        let currency = currency3(&self.currency)
            .ok_or_else(|| validation_failed("Use a three-letter currency."))?;
        if self
            .tax_account_id
            .as_deref()
            .is_some_and(|value| value.is_empty())
        {
            return Err(validation_failed("Use a VAT account or omit it."));
        }
        let reason = trimmed(&self.reason, 10, 2000)
            .ok_or_else(|| validation_failed("Use a reason of 10 to 2000 characters."))?;
        Ok(SalesDefaultsPrepareInput {
            chart_id: self.chart_id,
            currency,
            receivable_account_id: self.receivable_account_id,
            revenue_account_id: self.revenue_account_id,
            tax_account_id: self.tax_account_id,
            reason,
        })
    }
}

/// TS `salesDefaultsDecisionSchema` input (sales defaults decide).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PostingSalesDecisionInput {
    pub expected_version: i64,
    pub action: String,
    pub reason: String,
}

/// Normalized sales-defaults decision writer input.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SalesDefaultsDecisionInput {
    pub expected_version: i64,
    pub action: String,
    pub reason: String,
}

impl PostingSalesDecisionInput {
    pub fn into_setup(self) -> Result<SalesDefaultsDecisionInput, BusinessError> {
        if self.expected_version < 1 {
            return Err(validation_failed("Use a positive expected version."));
        }
        if !matches!(self.action.as_str(), "approve" | "reject") {
            return Err(validation_failed("Use a known review action."));
        }
        let reason = trimmed(&self.reason, 10, 2000)
            .ok_or_else(|| validation_failed("Use a reason of 10 to 2000 characters."))?;
        Ok(SalesDefaultsDecisionInput {
            expected_version: self.expected_version,
            action: self.action,
            reason,
        })
    }
}

/// Retained prepare/decide result (TS `{id,status,version}`).
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SalesDefaultsResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

/// TS `salesPostingDecisionSchema` envelope: strict `{contextKey,input}`
/// with no envelope-level `expectedVersion` (the version rides in input).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PostingDecisionEnvelope<T> {
    pub context_key: String,
    pub input: T,
}

/// Parse and shape-validate a decision envelope: malformed JSON is
/// `INVALID_JSON`, every strict-schema failure is `VALIDATION_FAILED`.
pub fn parse_posting_decision_envelope<T: serde::de::DeserializeOwned>(
    body: &[u8],
) -> Result<PostingDecisionEnvelope<T>, BusinessError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| invalid_json())?;
    let envelope: PostingDecisionEnvelope<T> = serde_json::from_value(value)
        .map_err(|_| validation_failed("Invalid sales defaults decision request."))?;
    if !valid_context_key(&envelope.context_key) {
        return Err(validation_failed("contextKey must be a SHA-256 hex image."));
    }
    Ok(envelope)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const KEY: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    fn supply_facts() -> SupplyViewFacts {
        SupplyViewFacts {
            company_id: "company-1".into(),
            authority_ready: true,
            purchase_history: true,
            purchase_new_work: true,
            can_write: true,
            can_approve: true,
            configured: false,
            history: false,
            context_key: KEY.into(),
        }
    }

    fn sales_facts() -> SalesViewFacts {
        SalesViewFacts {
            company_id: "company-1".into(),
            authority_ready: true,
            purchase_history: true,
            purchase_new_work: true,
            purchase_settle_existing: true,
            can_write: true,
            can_approve: true,
            current_user_id: "reviewer".into(),
            person_user_ids: vec!["reviewer-alias".into()],
            context_key: KEY.into(),
        }
    }

    fn charts() -> Vec<ChartRef> {
        vec![
            ChartRef {
                id: "c1".into(),
                name: "Main".into(),
                base_currency: "THB".into(),
                status: "active".into(),
            },
            ChartRef {
                id: "c2".into(),
                name: "Old".into(),
                base_currency: "THB".into(),
                status: "archived".into(),
            },
        ]
    }

    fn accounts() -> Vec<AccountRef> {
        vec![
            AccountRef {
                id: "a1".into(),
                chart_id: "c1".into(),
                code: "1100".into(),
                name: "Receivable".into(),
                category: "asset".into(),
                currency: "THB".into(),
                control_kind: "receivable".into(),
                status: "active".into(),
            },
            AccountRef {
                id: "a2".into(),
                chart_id: "c1".into(),
                code: "4000".into(),
                name: "Revenue".into(),
                category: "revenue".into(),
                currency: "THB".into(),
                control_kind: "none".into(),
                status: "active".into(),
            },
            AccountRef {
                id: "a3".into(),
                chart_id: "c1".into(),
                code: "9999".into(),
                name: "Off".into(),
                category: "asset".into(),
                currency: "THB".into(),
                control_kind: "none".into(),
                status: "inactive".into(),
            },
        ]
    }

    fn periods() -> Vec<PeriodRef> {
        vec![PeriodRef {
            id: "p1".into(),
            name: "2026".into(),
            start_date: "2026-01-01T00:00:00Z".into(),
            end_date: "2026-12-31".into(),
            state: "open".into(),
            version: 3,
        }]
    }

    fn rates() -> Vec<RateRef> {
        vec![RateRef {
            id: "r1".into(),
            currency: "USD".into(),
            effective_date: "2026-01-02".into(),
            currency_per_usd: "36.5000".into(),
            confirmed_at: 100,
        }]
    }

    #[test]
    fn supply_view_available_shape_and_verdicts() {
        let view = supply_view(
            &supply_facts(),
            &charts(),
            &accounts(),
            &periods(),
            &rates(),
        )
        .unwrap();
        assert_eq!(view["companyId"], "company-1");
        assert_eq!(view["available"], true);
        assert_eq!(view["configured"], false);
        assert_eq!(view["contextKey"], KEY);
        assert_eq!(view["canCreateChart"], true);
        assert_eq!(view["canCreateAccount"], true);
        assert_eq!(view["canCreatePeriod"], true);
        assert_eq!(view["canConfirmRate"], true);
        assert_eq!(view["unavailableReason"], Value::Null);
        assert_eq!(
            view["charts"],
            json!([{"id":"c1","name":"Main","baseCurrency":"THB"}])
        );
        assert_eq!(view["accounts"].as_array().unwrap().len(), 2);
        assert_eq!(view["accounts"][0]["controlKind"], "receivable");
        assert_eq!(view["periods"][0]["startDate"], "2026-01-01");
        assert_eq!(view["periods"][0]["version"], 3);
        assert_eq!(view["rates"][0]["currencyPerUsd"], "36.5");
        assert_eq!(
            view.as_object().unwrap().keys().collect::<Vec<_>>(),
            vec![
                "accounts",
                "available",
                "canConfirmRate",
                "canCreateAccount",
                "canCreateChart",
                "canCreatePeriod",
                "charts",
                "companyId",
                "configured",
                "contextKey",
                "periods",
                "rates",
                "unavailableReason"
            ]
        );
    }

    #[test]
    fn supply_view_history_blocks_initial_but_not_period() {
        let mut facts = supply_facts();
        facts.history = true;
        let view = supply_view(&facts, &charts(), &accounts(), &periods(), &rates()).unwrap();
        assert_eq!(view["unavailableReason"], "history-requires-review");
        assert_eq!(view["canCreateChart"], false);
        assert_eq!(view["canCreateAccount"], false);
        assert_eq!(view["canCreatePeriod"], true);
    }

    #[test]
    fn supply_view_unavailable_variants_hide_context_and_rows() {
        let mut facts = supply_facts();
        facts.authority_ready = false;
        let view = supply_view(&facts, &charts(), &accounts(), &periods(), &rates()).unwrap();
        assert_eq!(view["available"], false);
        assert_eq!(view["unavailableReason"], "authority-required");
        assert_eq!(view["configured"], Value::Null);
        assert_eq!(view["contextKey"], Value::Null);
        assert_eq!(view["charts"], json!([]));

        let mut facts = supply_facts();
        facts.purchase_history = false;
        let view = supply_view(&facts, &charts(), &accounts(), &periods(), &rates()).unwrap();
        assert_eq!(view["unavailableReason"], "purchase-required");

        let mut facts = supply_facts();
        facts.purchase_new_work = false;
        let view = supply_view(&facts, &charts(), &accounts(), &periods(), &rates()).unwrap();
        assert_eq!(view["available"], true);
        assert_eq!(view["canCreateChart"], false);
        assert_eq!(view["canConfirmRate"], false);
    }

    fn sales_default(status: &str, created_by: &str) -> SalesDefaultRef {
        SalesDefaultRef {
            id: "d1".into(),
            chart_id: "c1".into(),
            currency: "THB".into(),
            receivable_account_id: "a1".into(),
            revenue_account_id: "a2".into(),
            tax_account_id: None,
            status: status.into(),
            version: 1,
            reason: "Opening".into(),
            review_reason: None,
            created_by: created_by.into(),
        }
    }

    #[test]
    fn sales_view_shape_defaults_and_usable() {
        let drafts = vec![
            sales_default("draft", "maker"),
            sales_default("draft", "reviewer-alias"),
        ];
        let approved = {
            let mut row = sales_default("approved", "maker");
            row.id = "d2".into();
            row
        };
        let mut all = drafts;
        all.push(approved);
        let view = sales_view(
            &sales_facts(),
            &charts(),
            &accounts(),
            &periods(),
            &rates(),
            &all,
        )
        .unwrap();
        assert_eq!(view["available"], true);
        assert_eq!(view["contextKey"], KEY);
        assert_eq!(view["canCreateChart"], true);
        assert_eq!(view["canConfirmRate"], true);
        assert_eq!(view["canPrepareDefaults"], true);
        assert_eq!(view["defaults"][0]["canReview"], true);
        assert_eq!(view["defaults"][0]["canApprove"], true);
        assert_eq!(view["defaults"][0]["canReject"], true);
        assert_eq!(view["defaults"][0]["usable"], false);
        // Same person via personUserIds alias cannot review.
        assert_eq!(view["defaults"][1]["canReview"], false);
        assert_eq!(view["defaults"][1]["canApprove"], false);
        assert_eq!(view["defaults"][1]["canReject"], false);
        assert_eq!(view["defaults"][2]["usable"], true);
        assert_eq!(view["defaults"][2]["canApprove"], false);
    }

    #[test]
    fn sales_view_unavailable_and_capability_constants() {
        assert_eq!(
            SUPPLY_CAPABILITIES,
            ["supply.receiving", "finance.inventory-valuation"]
        );
        assert_eq!(SALES_CAPABILITY, "finance.sales-posting");
        assert_ne!(SALES_CAPABILITY, "finance.accounting");

        let mut facts = sales_facts();
        facts.purchase_history = false;
        let view = sales_view(&facts, &charts(), &accounts(), &periods(), &rates(), &[]).unwrap();
        assert_eq!(view["available"], false);
        assert_eq!(view["unavailableReason"], "purchase-required");
        assert_eq!(view["contextKey"], Value::Null);
        assert_eq!(view["canPrepareDefaults"], false);
        assert_eq!(view["defaults"], json!([]));

        let mut facts = sales_facts();
        facts.purchase_new_work = false;
        facts.purchase_settle_existing = true;
        let view = sales_view(
            &facts,
            &charts(),
            &accounts(),
            &periods(),
            &rates(),
            &[sales_default("draft", "maker")],
        )
        .unwrap();
        assert_eq!(view["canCreateChart"], false);
        assert_eq!(view["canConfirmRate"], false);
        assert_eq!(view["defaults"][0]["canReview"], true);
        assert_eq!(view["defaults"][0]["canApprove"], false);
        assert_eq!(view["defaults"][0]["canReject"], true);
    }

    #[test]
    fn guards_pin_order_and_codes() {
        let other = "b".repeat(64);
        // Purchase denial precedes history and context checks.
        let error = supply_require_command(
            PostingKind::Chart,
            PurchaseVerdict::denied("PACKAGE_DRAINING"),
            true,
            true,
            KEY,
            &other,
        )
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "PACKAGE_DRAINING");

        // Unknown denial codes normalize to PACKAGE_REQUIRED.
        assert_eq!(
            PurchaseVerdict::denied("SOMETHING_ELSE").code,
            "PACKAGE_REQUIRED"
        );

        let error = supply_require_command(
            PostingKind::Account,
            PurchaseVerdict::granted(),
            false,
            true,
            KEY,
            KEY,
        )
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "COMMERCE_POSTING_HISTORY_REQUIRES_REVIEW");

        // Period creation is not history-guarded.
        assert!(
            supply_require_command(
                PostingKind::Period,
                PurchaseVerdict::granted(),
                true,
                true,
                KEY,
                KEY
            )
            .is_ok()
        );

        let error = supply_require_command(
            PostingKind::Period,
            PurchaseVerdict::granted(),
            false,
            false,
            KEY,
            &other,
        )
        .unwrap_err();
        assert_eq!(error.code, "COMMERCE_POSTING_CONTEXT_CHANGED");

        let error =
            sales_require_command(PostingKind::Chart, PurchaseVerdict::granted(), KEY, &other)
                .unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "SALES_POSTING_CONTEXT_CHANGED");
        assert!(
            sales_require_command(PostingKind::Chart, PurchaseVerdict::granted(), KEY, KEY).is_ok()
        );
    }

    #[test]
    fn envelope_defaults_transforms_and_rejections() {
        let chart_body = format!(
            r#"{{"expectedVersion":0,"contextKey":"{KEY}","input":{{"name":" Main ","baseCurrency":"thb"}}}}"#
        );
        let envelope: PostingEnvelope<PostingChartInput> =
            parse_posting_envelope(chart_body.as_bytes()).unwrap();
        let setup = envelope.input.into_setup().unwrap();
        assert_eq!(setup.name, "Main");
        assert_eq!(setup.base_currency, "THB");
        assert_eq!(setup.accounting_basis, "IFRS");

        let account_body = format!(
            r#"{{"expectedVersion":0,"contextKey":"{KEY}","input":{{"chartId":"c1","code":" 1000 ","name":"Cash","category":"asset","currency":"thb"}}}}"#
        );
        let envelope: PostingEnvelope<PostingAccountInput> =
            parse_posting_envelope(account_body.as_bytes()).unwrap();
        let setup = envelope.input.into_setup().unwrap();
        assert_eq!(setup.code, "1000");
        assert_eq!(setup.currency.as_deref(), Some("THB"));
        assert!(!setup.is_control);
        assert_eq!(setup.control_kind, "none");
        assert_eq!(setup.parent_id, None);

        let period_body = format!(
            r#"{{"expectedVersion":0,"contextKey":"{KEY}","input":{{"name":"2026","startDate":"2028-02-29","endDate":"2026-12-31"}}}}"#
        );
        let envelope: PostingEnvelope<PostingPeriodInput> =
            parse_posting_envelope(period_body.as_bytes()).unwrap();
        assert!(envelope.input.into_setup().is_ok());

        for body in [
            "{".to_owned(),
            format!(
                r#"{{"expectedVersion":1,"contextKey":"{KEY}","input":{{"name":"x","baseCurrency":"THB"}}}}"#
            ),
            format!(
                r#"{{"expectedVersion":0,"contextKey":"ZZZ","input":{{"name":"x","baseCurrency":"THB"}}}}"#
            ),
            format!(
                r#"{{"expectedVersion":0,"contextKey":"{KEY}","extra":1,"input":{{"name":"x","baseCurrency":"THB"}}}}"#
            ),
            format!(
                r#"{{"expectedVersion":0,"contextKey":"{KEY}","input":{{"name":"x","baseCurrency":"THBX"}}}}"#
            ),
            format!(
                r#"{{"expectedVersion":0,"contextKey":"{KEY}","input":{{"name":"x","baseCurrency":"THB","bogus":1}}}}"#
            ),
        ] {
            let error = match parse_posting_envelope::<PostingChartInput>(body.as_bytes()) {
                Ok(envelope) => envelope.input.into_setup().unwrap_err(),
                Err(error) => error,
            };
            assert_eq!(error.kind, FailureKind::InvalidInput, "{body}");
            let expected = if body == "{" {
                "INVALID_JSON"
            } else {
                "VALIDATION_FAILED"
            };
            assert_eq!(error.code, expected, "{body}");
        }

        let bad_period = format!(
            r#"{{"expectedVersion":0,"contextKey":"{KEY}","input":{{"name":"2026","startDate":"2023-02-29","endDate":"2026-12-31"}}}}"#
        );
        let envelope: PostingEnvelope<PostingPeriodInput> =
            parse_posting_envelope(bad_period.as_bytes()).unwrap();
        assert_eq!(
            envelope.input.into_setup().unwrap_err().code,
            "VALIDATION_FAILED"
        );
    }

    #[test]
    fn kind_operations_and_locks_match_ts() {
        assert_eq!(PostingKind::Chart.operation(), "finance.chart.create");
        assert_eq!(
            PostingKind::Account.writer_lock(),
            "finance_lock_writer_account_rowx"
        );
        assert_eq!(PostingKind::Period.operation(), "finance.period.create");
        assert_eq!(
            PostingKind::Rate.writer_lock(),
            "finance_lock_writer_rate_rowx"
        );
        assert_eq!(
            PostingKind::Defaults.operation(),
            "finance.sales-defaults.prepare"
        );
        assert_eq!(
            PostingKind::Decision.operation(),
            "finance.sales-defaults.decide"
        );
        assert_eq!(
            PostingKind::Defaults.writer_lock(),
            "finance_lock_sales_defaults_rowx"
        );
        assert_eq!(
            PostingKind::Decision.writer_lock(),
            "finance_lock_sales_defaults_rowx"
        );
        assert_eq!(PostingKind::Rate.operation(), "money.rate.confirm");
    }

    #[test]
    fn rate_input_transforms_and_rejections_pin_ts_schema() {
        let body = format!(
            r#"{{"expectedVersion":0,"contextKey":"{KEY}","input":{{"currency":"THB","effectiveDate":"2026-01-02","currencyPerUsd":"36.5000","note":"  Opening rate  "}}}}"#
        );
        let envelope: PostingEnvelope<PostingRateInput> =
            parse_posting_envelope(body.as_bytes()).unwrap();
        let setup = envelope.input.into_setup().unwrap();
        assert_eq!(setup.currency, "THB");
        assert_eq!(setup.effective_date, "2026-01-02");
        // The quote rides verbatim (positivity is the writer guard).
        assert_eq!(setup.currency_per_usd, "36.5000");
        assert_eq!(setup.note, "Opening rate");

        // Absent note defaults to "".
        let body = format!(
            r#"{{"expectedVersion":0,"contextKey":"{KEY}","input":{{"currency":"THB","effectiveDate":"2026-01-02","currencyPerUsd":"36.5"}}}}"#
        );
        let envelope: PostingEnvelope<PostingRateInput> =
            parse_posting_envelope(body.as_bytes()).unwrap();
        assert_eq!(envelope.input.into_setup().unwrap().note, "");

        for (label, input) in [
            // No uppercase transform for manual rates.
            (
                "lowercase",
                r#"{"currency":"thb","effectiveDate":"2026-01-02","currencyPerUsd":"36.5"}"#,
            ),
            (
                "usd",
                r#"{"currency":"USD","effectiveDate":"2026-01-02","currencyPerUsd":"1"}"#,
            ),
            (
                "unknown-iso",
                r#"{"currency":"ZZZ","effectiveDate":"2026-01-02","currencyPerUsd":"36.5"}"#,
            ),
            (
                "bad-date",
                r#"{"currency":"THB","effectiveDate":"2023-02-29","currencyPerUsd":"36.5"}"#,
            ),
            (
                "bad-quote",
                r#"{"currency":"THB","effectiveDate":"2026-01-02","currencyPerUsd":"36.5.1"}"#,
            ),
            (
                "quote-too-many-whole",
                r#"{"currency":"THB","effectiveDate":"2026-01-02","currencyPerUsd":"123456789012345678901"}"#,
            ),
            (
                "quote-too-many-decimals",
                r#"{"currency":"THB","effectiveDate":"2026-01-02","currencyPerUsd":"1.1234567890123456789"}"#,
            ),
            (
                "negative",
                r#"{"currency":"THB","effectiveDate":"2026-01-02","currencyPerUsd":"-1"}"#,
            ),
        ] {
            let body = format!(r#"{{"expectedVersion":0,"contextKey":"{KEY}","input":{input}}}"#);
            let error = match parse_posting_envelope::<PostingRateInput>(body.as_bytes()) {
                Ok(envelope) => envelope.input.into_setup().unwrap_err(),
                Err(error) => error,
            };
            assert_eq!(error.kind, FailureKind::InvalidInput, "{label}");
            assert_eq!(error.code, "VALIDATION_FAILED", "{label}");
        }
    }

    #[test]
    fn sales_defaults_and_decision_inputs_pin_ts_schema() {
        let body = format!(
            r#"{{"expectedVersion":0,"contextKey":"{KEY}","input":{{"chartId":"c1","currency":"thb","receivableAccountId":"a1","revenueAccountId":"a2","reason":"  Primary sales ledger  "}}}}"#
        );
        let envelope: PostingEnvelope<PostingSalesDefaultsInput> =
            parse_posting_envelope(body.as_bytes()).unwrap();
        let setup = envelope.input.into_setup().unwrap();
        assert_eq!(setup.currency, "THB");
        assert_eq!(setup.reason, "Primary sales ledger");
        assert_eq!(setup.tax_account_id, None);
        let serialized = serde_json::to_string(&setup).unwrap();
        assert!(!serialized.contains("taxAccountId"), "{serialized}");

        for input in [
            r#"{"chartId":"","currency":"THB","receivableAccountId":"a1","revenueAccountId":"a2","reason":"Primary sales ledger"}"#,
            r#"{"chartId":"c1","currency":"THBX","receivableAccountId":"a1","revenueAccountId":"a2","reason":"Primary sales ledger"}"#,
            r#"{"chartId":"c1","currency":"THB","receivableAccountId":"a1","revenueAccountId":"a2","taxAccountId":"","reason":"Primary sales ledger"}"#,
            r#"{"chartId":"c1","currency":"THB","receivableAccountId":"a1","revenueAccountId":"a2","reason":"short"}"#,
        ] {
            let body = format!(r#"{{"expectedVersion":0,"contextKey":"{KEY}","input":{input}}}"#);
            let envelope: PostingEnvelope<PostingSalesDefaultsInput> =
                parse_posting_envelope(body.as_bytes()).unwrap();
            assert_eq!(
                envelope.input.into_setup().unwrap_err().code,
                "VALIDATION_FAILED",
                "{input}"
            );
        }

        // Decision envelope has no top-level expectedVersion.
        let body = format!(
            r#"{{"contextKey":"{KEY}","input":{{"expectedVersion":2,"action":"approve","reason":"  Reviewed and approved  "}}}}"#
        );
        let envelope: PostingDecisionEnvelope<PostingSalesDecisionInput> =
            parse_posting_decision_envelope(body.as_bytes()).unwrap();
        let setup = envelope.input.into_setup().unwrap();
        assert_eq!(setup.expected_version, 2);
        assert_eq!(setup.action, "approve");
        assert_eq!(setup.reason, "Reviewed and approved");

        for body in [
            "{".to_owned(),
            format!(
                r#"{{"expectedVersion":0,"contextKey":"{KEY}","input":{{"expectedVersion":1,"action":"approve","reason":"Reviewed and approved"}}}}"#
            ),
            format!(
                r#"{{"contextKey":"not-hex","input":{{"expectedVersion":1,"action":"approve","reason":"Reviewed and approved"}}}}"#
            ),
            format!(
                r#"{{"contextKey":"{KEY}","input":{{"expectedVersion":0,"action":"approve","reason":"Reviewed and approved"}}}}"#
            ),
            format!(
                r#"{{"contextKey":"{KEY}","input":{{"expectedVersion":1,"action":"hold","reason":"Reviewed and approved"}}}}"#
            ),
            format!(
                r#"{{"contextKey":"{KEY}","input":{{"expectedVersion":1,"action":"reject","reason":"short"}}}}"#
            ),
            format!(
                r#"{{"contextKey":"{KEY}","input":{{"expectedVersion":1,"action":"reject","reason":"Reviewed and rejected","bogus":1}}}}"#
            ),
        ] {
            let error =
                match parse_posting_decision_envelope::<PostingSalesDecisionInput>(body.as_bytes())
                {
                    Ok(envelope) => envelope.input.into_setup().unwrap_err(),
                    Err(error) => error,
                };
            assert_eq!(error.kind, FailureKind::InvalidInput, "{body}");
            let expected = if body == "{" {
                "INVALID_JSON"
            } else {
                "VALIDATION_FAILED"
            };
            assert_eq!(error.code, expected, "{body}");
        }
    }

    #[test]
    fn rate_and_decision_guards_skip_the_supply_history_guard() {
        // Rate/decide are not initial-setup kinds: configured+history only
        // fails on the context image, never the history code.
        let other = "b".repeat(64);
        assert!(
            supply_require_command(
                PostingKind::Rate,
                PurchaseVerdict::granted(),
                true,
                true,
                KEY,
                KEY,
            )
            .is_ok()
        );
        let error = supply_require_command(
            PostingKind::Rate,
            PurchaseVerdict::granted(),
            true,
            true,
            KEY,
            &other,
        )
        .unwrap_err();
        assert_eq!(error.code, "COMMERCE_POSTING_CONTEXT_CHANGED");
        assert!(
            sales_require_command(PostingKind::Decision, PurchaseVerdict::granted(), KEY, KEY,)
                .is_ok()
        );
        assert!(
            sales_require_command(PostingKind::Defaults, PurchaseVerdict::granted(), KEY, KEY,)
                .is_ok()
        );
        let error = sales_require_command(
            PostingKind::Defaults,
            PurchaseVerdict::denied("PACKAGE_INACTIVE"),
            KEY,
            &other,
        )
        .unwrap_err();
        assert_eq!(error.code, "PACKAGE_INACTIVE");
    }
}
