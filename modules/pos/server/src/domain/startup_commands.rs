//! Native POS startup command inputs and results for the retained
//! `POST /api/v1/holdings/{holdingSlug}/pos/startup/{...path}` route
//! (`modules/pos/ui/.../startup/[...path]/route.ts`).
//!
//! The route admits exactly one path segment — `charts`, `accounts`,
//! `periods`, `rates`, `mapping`, `warehouses`, `products` — then applies
//! the matching strict Zod schema before delegating to the Finance
//! (`createPosStartupChart/Account/Period`, `confirmPosStartupRate`),
//! Commerce posting-setup (`initializePosPostingSetup`) or Commerce
//! masters (`createPosStartupProduct/Warehouse`) application. The input
//! structs, defaults (trim, currency uppercase, enum defaults), strict
//! key rejection and result shapes below mirror those schemas and the
//! retained receipts exactly; session resolution, authority, purchase
//! admission, context-key derivation, locks and the owner writes stay
//! with the composition backend behind the HTTP trait.
//!
//! One deliberate boundary: `manualRateSchema` also refines the rate
//! currency against the ISO 4217 catalogue
//! (`currencyDefinition`). The POS domain validates the
//! `/^[A-Z]{3}$/` shape and the `!= USD` rule; catalogue membership is
//! re-checked by the Finance-owned backend, exactly as the retained
//! application re-parses the schema inside its own unit.
use super::commands::valid_stripe_accounting_date;
use super::startup::ExpectedSalesDefaults;
use erpx_platform_shared_server::public::{BusinessError, CommandKey};
use serde_json::{Map, Value};

/// The seven retained startup actions (TS path whitelist, in route order).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StartupAction {
    Charts,
    Accounts,
    Periods,
    Rates,
    Mapping,
    Warehouses,
    Products,
}

impl StartupAction {
    /// TS: `path.length !== 1` or a segment outside the whitelist is a 404.
    pub fn parse_path(segments: &[String]) -> Option<Self> {
        if segments.len() != 1 {
            return None;
        }
        Some(match segments[0].as_str() {
            "charts" => Self::Charts,
            "accounts" => Self::Accounts,
            "periods" => Self::Periods,
            "rates" => Self::Rates,
            "mapping" => Self::Mapping,
            "warehouses" => Self::Warehouses,
            "products" => Self::Products,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Charts => "charts",
            Self::Accounts => "accounts",
            Self::Periods => "periods",
            Self::Rates => "rates",
            Self::Mapping => "mapping",
            Self::Warehouses => "warehouses",
            Self::Products => "products",
        }
    }

    /// Owner operation each action dispatches (TS `operations` / receipts).
    pub fn operation(self) -> &'static str {
        match self {
            Self::Charts => "finance.chart.create",
            Self::Accounts => "finance.account.create",
            Self::Periods => "finance.period.create",
            Self::Rates => "money.rate.confirm",
            Self::Mapping => "commerce.pos-posting-setup.initialize",
            Self::Warehouses => "commerce.warehouses.create",
            Self::Products => "commerce.products.create",
        }
    }
}

/// `createAccountSchema.category`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AccountCategory {
    Asset,
    Liability,
    Equity,
    Revenue,
    Expense,
    OtherIncome,
    OtherExpense,
}

impl AccountCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Asset => "asset",
            Self::Liability => "liability",
            Self::Equity => "equity",
            Self::Revenue => "revenue",
            Self::Expense => "expense",
            Self::OtherIncome => "other_income",
            Self::OtherExpense => "other_expense",
        }
    }
}

/// `createAccountSchema.controlKind` (default `none`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ControlKind {
    None,
    Receivable,
    Payable,
    Bank,
}

impl ControlKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Receivable => "receivable",
            Self::Payable => "payable",
            Self::Bank => "bank",
        }
    }
}

/// `productSchema.itemType` (default `stock`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ItemType {
    Stock,
    Service,
}

impl ItemType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stock => "stock",
            Self::Service => "service",
        }
    }
}

/// `productSchema.trackingMode` (default `none`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TrackingMode {
    None,
    Lot,
    Serial,
}

impl TrackingMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Lot => "lot",
            Self::Serial => "serial",
        }
    }
}

/// `productSchema.status` / `warehouseSchema.status` (default `active`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MasterStatus {
    Active,
    Archived,
}

impl MasterStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Archived => "archived",
        }
    }
}

/// `createChartSchema` after defaults/transforms.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChartInput {
    pub name: String,
    pub base_currency: String,
    pub accounting_basis: String,
}

/// `createAccountSchema` after defaults/transforms. `parent_id` keeps the
/// retained tri-state: absent (outer `None`), explicit null, or a value.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AccountInput {
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: AccountCategory,
    pub parent_id: Option<Option<String>>,
    pub currency: Option<String>,
    pub is_control: bool,
    pub control_kind: ControlKind,
}

/// `createPeriodSchema`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PeriodInput {
    pub name: String,
    pub start_date: String,
    pub end_date: String,
}

/// `manualRateSchema` after defaults.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RateInput {
    pub currency: String,
    pub effective_date: String,
    pub currency_per_usd: String,
    pub note: String,
}

/// The prerequisite wrapper shared by charts/accounts/periods/rates:
/// `{expectedVersion: 0, contextKey, input}` (the literal version is
/// asserted at parse time and not retained).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PrerequisiteRequest<T> {
    pub context_key: String,
    pub input: T,
}

/// `salesGoodsPostingSetupSchema` (Commerce posting mapping plus the
/// required-but-nullable expected sales defaults).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MappingInput {
    pub context_key: String,
    pub chart_id: String,
    pub currency: String,
    pub reason: String,
    pub receivable_account_id: String,
    pub payable_account_id: String,
    pub revenue_account_id: String,
    pub inventory_account_id: String,
    pub clearing_account_id: String,
    pub cogs_account_id: String,
    pub input_tax_account_id: String,
    pub output_tax_account_id: String,
    pub cash_account_id: String,
    pub expected_sales_defaults: Option<ExpectedSalesDefaults>,
}

/// `posStartupProductSchema`: `productSchema` with `expectedVersion`
/// forbidden (`z.never().optional()`), creation only.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProductInput {
    pub item_type: ItemType,
    pub sku: String,
    pub name: String,
    pub unit: String,
    pub tracking_mode: TrackingMode,
    pub price: String,
    pub tax_bps: i64,
    pub status: MasterStatus,
}

/// `posStartupWarehouseSchema`: `warehouseSchema` with `expectedVersion`
/// forbidden, creation only.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WarehouseInput {
    pub code: String,
    pub name: String,
    pub branch_id: String,
    pub status: MasterStatus,
}

/// One validated startup command. The idempotency key travels with the
/// command exactly as `PosCommand` carries it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StartupCommand {
    Chart {
        key: CommandKey,
        request: PrerequisiteRequest<ChartInput>,
    },
    Account {
        key: CommandKey,
        request: PrerequisiteRequest<AccountInput>,
    },
    Period {
        key: CommandKey,
        request: PrerequisiteRequest<PeriodInput>,
    },
    Rate {
        key: CommandKey,
        request: PrerequisiteRequest<RateInput>,
    },
    Mapping {
        key: CommandKey,
        input: MappingInput,
    },
    Product {
        key: CommandKey,
        input: ProductInput,
    },
    Warehouse {
        key: CommandKey,
        input: WarehouseInput,
    },
}

impl StartupCommand {
    pub fn action(&self) -> StartupAction {
        match self {
            Self::Chart { .. } => StartupAction::Charts,
            Self::Account { .. } => StartupAction::Accounts,
            Self::Period { .. } => StartupAction::Periods,
            Self::Rate { .. } => StartupAction::Rates,
            Self::Mapping { .. } => StartupAction::Mapping,
            Self::Product { .. } => StartupAction::Products,
            Self::Warehouse { .. } => StartupAction::Warehouses,
        }
    }

    pub fn key(&self) -> &str {
        match self {
            Self::Chart { key, .. }
            | Self::Account { key, .. }
            | Self::Period { key, .. }
            | Self::Rate { key, .. }
            | Self::Mapping { key, .. }
            | Self::Product { key, .. }
            | Self::Warehouse { key, .. } => key.as_str(),
        }
    }

    pub fn operation(&self) -> &'static str {
        self.action().operation()
    }

    /// Strict-schema parse mirroring the retained route dispatch. Every
    /// Zod failure surfaces as the route's `VALIDATION_FAILED` (422).
    pub fn parse(
        action: StartupAction,
        key: CommandKey,
        value: &Value,
    ) -> Result<Self, BusinessError> {
        Ok(match action {
            StartupAction::Charts => Self::Chart {
                key,
                request: prerequisite(value, parse_chart)?,
            },
            StartupAction::Accounts => Self::Account {
                key,
                request: prerequisite(value, parse_account)?,
            },
            StartupAction::Periods => Self::Period {
                key,
                request: prerequisite(value, parse_period)?,
            },
            StartupAction::Rates => Self::Rate {
                key,
                request: prerequisite(value, parse_rate)?,
            },
            StartupAction::Mapping => Self::Mapping {
                key,
                input: parse_mapping(value)?,
            },
            StartupAction::Products => Self::Product {
                key,
                input: parse_product(value)?,
            },
            StartupAction::Warehouses => Self::Warehouse {
                key,
                input: parse_warehouse(value)?,
            },
        })
    }
}

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

/// TS zod string length counts UTF-16 code units, not UTF-8 bytes.
fn js_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn expected_string(value: &Value) -> BusinessError {
    match value {
        Value::Null => invalid("Invalid input: expected string, received null"),
        Value::Bool(_) => invalid("Invalid input: expected string, received boolean"),
        Value::Number(_) => invalid("Invalid input: expected string, received number"),
        Value::Array(_) => invalid("Invalid input: expected string, received array"),
        Value::Object(_) => invalid("Invalid input: expected string, received object"),
        Value::String(_) => unreachable!("string reads through field helpers"),
    }
}

fn as_object<'a>(
    value: &'a Value,
    what: &'static str,
) -> Result<&'a Map<String, Value>, BusinessError> {
    value.as_object().ok_or_else(|| match value {
        Value::Null => invalid(match what {
            "object" => "Invalid input: expected object, received null",
            _ => "Invalid input: expected string, received null",
        }),
        Value::Bool(_) => invalid("Invalid input: expected object, received boolean"),
        Value::Number(_) => invalid("Invalid input: expected object, received number"),
        Value::String(_) => invalid("Invalid input: expected object, received string"),
        Value::Array(_) => invalid("Invalid input: expected object, received array"),
        Value::Object(_) => unreachable!("object handled above"),
    })
}

fn strict(obj: &Map<String, Value>, allowed: &[&str]) -> Result<(), BusinessError> {
    if obj.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(invalid("Invalid input: unrecognized key"));
    }
    Ok(())
}

fn field<'a>(obj: &'a Map<String, Value>, key: &str) -> Result<&'a Value, BusinessError> {
    obj.get(key)
        .ok_or_else(|| invalid("Invalid input: expected string, received undefined"))
}

/// Required raw string with a UTF-16 length window (no trim).
fn raw_string(
    obj: &Map<String, Value>,
    key: &str,
    min: usize,
    max: usize,
    message: &'static str,
) -> Result<String, BusinessError> {
    let value = field(obj, key)?;
    let text = value.as_str().ok_or_else(|| expected_string(value))?;
    if js_len(text) < min || js_len(text) > max {
        return Err(invalid(message));
    }
    Ok(text.to_owned())
}

/// Required trimmed string with a UTF-16 length window on the trimmed text.
fn trimmed_string(
    obj: &Map<String, Value>,
    key: &str,
    min: usize,
    max: usize,
    message: &'static str,
) -> Result<String, BusinessError> {
    let value = field(obj, key)?;
    let text = value.as_str().ok_or_else(|| expected_string(value))?;
    let trimmed = text.trim();
    if js_len(trimmed) < min || js_len(trimmed) > max {
        return Err(invalid(message));
    }
    Ok(trimmed.to_owned())
}

/// Optional trimmed string: absent yields `None`; present values are
/// trimmed and window-checked.
fn optional_trimmed(
    obj: &Map<String, Value>,
    key: &str,
    min: usize,
    max: usize,
    message: &'static str,
) -> Result<Option<String>, BusinessError> {
    match obj.get(key) {
        None => Ok(None),
        Some(value) => {
            let text = value.as_str().ok_or_else(|| expected_string(value))?;
            let trimmed = text.trim();
            if js_len(trimmed) < min || js_len(trimmed) > max {
                return Err(invalid(message));
            }
            Ok(Some(trimmed.to_owned()))
        }
    }
}

/// `z.string().length(3).transform(toUpperCase)` — length on the raw
/// value, then uppercase (no trim).
fn currency3(text: &str, message: &'static str) -> Result<String, BusinessError> {
    if js_len(text) != 3 {
        return Err(invalid(message));
    }
    Ok(text.to_uppercase())
}

fn valid_context_key(text: &str) -> bool {
    text.chars().count() == 64
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn prerequisite<T>(
    value: &Value,
    parse_input: fn(&Value) -> Result<T, BusinessError>,
) -> Result<PrerequisiteRequest<T>, BusinessError> {
    let obj = as_object(value, "object")?;
    strict(obj, &["expectedVersion", "contextKey", "input"])?;
    if obj.get("expectedVersion").and_then(Value::as_i64) != Some(0) {
        return Err(invalid("Invalid input: expected literal 0"));
    }
    let context_key = {
        let raw = obj
            .get("contextKey")
            .ok_or_else(|| invalid("Invalid input: expected string, received undefined"))?;
        let text = raw.as_str().ok_or_else(|| expected_string(raw))?;
        if !valid_context_key(text) {
            return Err(invalid(
                "Invalid input: must match pattern /^[a-f0-9]{64}$/",
            ));
        }
        text.to_owned()
    };
    let input = obj
        .get("input")
        .ok_or_else(|| invalid("Invalid input: expected object, received undefined"))?;
    Ok(PrerequisiteRequest {
        context_key,
        input: parse_input(input)?,
    })
}

fn parse_chart(value: &Value) -> Result<ChartInput, BusinessError> {
    let obj = as_object(value, "object")?;
    strict(obj, &["name", "baseCurrency", "accountingBasis"])?;
    let name = trimmed_string(
        obj,
        "name",
        1,
        160,
        "Invalid input: string must contain at least 1 character(s)",
    )?;
    let base_raw = field(obj, "baseCurrency")?;
    let base_text = base_raw.as_str().ok_or_else(|| expected_string(base_raw))?;
    let base_currency = currency3(
        base_text,
        "Invalid input: string must contain exactly 3 character(s)",
    )?;
    let accounting_basis = optional_trimmed(
        obj,
        "accountingBasis",
        0,
        40,
        "Invalid input: string must contain at most 40 character(s)",
    )?
    .unwrap_or_else(|| "IFRS".to_owned());
    Ok(ChartInput {
        name,
        base_currency,
        accounting_basis,
    })
}

fn parse_account(value: &Value) -> Result<AccountInput, BusinessError> {
    let obj = as_object(value, "object")?;
    strict(
        obj,
        &[
            "chartId",
            "code",
            "name",
            "category",
            "parentId",
            "currency",
            "isControl",
            "controlKind",
        ],
    )?;
    // TS `chartId: z.string().min(1)` carries no maximum.
    let chart_id = raw_string(
        obj,
        "chartId",
        1,
        usize::MAX,
        "Invalid input: string must contain at least 1 character(s)",
    )?;
    let code = trimmed_string(
        obj,
        "code",
        1,
        40,
        "Invalid input: string must contain at least 1 character(s)",
    )?;
    let name = trimmed_string(
        obj,
        "name",
        1,
        160,
        "Invalid input: string must contain at least 1 character(s)",
    )?;
    let category_raw = field(obj, "category")?;
    let category_text = category_raw
        .as_str()
        .ok_or_else(|| expected_string(category_raw))?;
    let category = match category_text {
        "asset" => AccountCategory::Asset,
        "liability" => AccountCategory::Liability,
        "equity" => AccountCategory::Equity,
        "revenue" => AccountCategory::Revenue,
        "expense" => AccountCategory::Expense,
        "other_income" => AccountCategory::OtherIncome,
        "other_expense" => AccountCategory::OtherExpense,
        _ => {
            return Err(invalid(
                "Invalid input: expected one of the account categories",
            ));
        }
    };
    let parent_id = match obj.get("parentId") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(parent) => {
            let text = parent.as_str().ok_or_else(|| expected_string(parent))?;
            if js_len(text) > 128 {
                return Err(invalid(
                    "Invalid input: string must contain at most 128 character(s)",
                ));
            }
            Some(Some(text.to_owned()))
        }
    };
    let currency = match obj.get("currency") {
        None => None,
        Some(raw) => {
            let text = raw.as_str().ok_or_else(|| expected_string(raw))?;
            Some(currency3(
                text,
                "Invalid input: string must contain exactly 3 character(s)",
            )?)
        }
    };
    let is_control = match obj.get("isControl") {
        None => false,
        Some(Value::Bool(flag)) => *flag,
        Some(_) => return Err(invalid("Invalid input: expected boolean, received string")),
    };
    let control_kind = match obj.get("controlKind") {
        None => ControlKind::None,
        Some(raw) => {
            let text = raw.as_str().ok_or_else(|| expected_string(raw))?;
            match text {
                "none" => ControlKind::None,
                "receivable" => ControlKind::Receivable,
                "payable" => ControlKind::Payable,
                "bank" => ControlKind::Bank,
                _ => return Err(invalid("Invalid input: expected one of the control kinds")),
            }
        }
    };
    Ok(AccountInput {
        chart_id,
        code,
        name,
        category,
        parent_id,
        currency,
        is_control,
        control_kind,
    })
}

fn date_string(obj: &Map<String, Value>, key: &str) -> Result<String, BusinessError> {
    let value = field(obj, key)?;
    let text = value.as_str().ok_or_else(|| expected_string(value))?;
    if !valid_stripe_accounting_date(text) {
        return Err(invalid("Invalid input: must be a valid ISO date"));
    }
    Ok(text.to_owned())
}

fn parse_period(value: &Value) -> Result<PeriodInput, BusinessError> {
    let obj = as_object(value, "object")?;
    strict(obj, &["name", "startDate", "endDate"])?;
    Ok(PeriodInput {
        name: trimmed_string(
            obj,
            "name",
            1,
            100,
            "Invalid input: string must contain at least 1 character(s)",
        )?,
        start_date: date_string(obj, "startDate")?,
        end_date: date_string(obj, "endDate")?,
    })
}

/// `^\d{1,20}(\.\d{1,18})?$` (`manualRateSchema.currencyPerUsd`).
fn valid_rate_quote(text: &str) -> bool {
    let (whole, frac) = match text.split_once('.') {
        Some((whole, frac)) => (whole, Some(frac)),
        None => (text, None),
    };
    (1..=20).contains(&whole.chars().count())
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && frac.is_none_or(|frac| {
            (1..=18).contains(&frac.chars().count()) && frac.bytes().all(|byte| byte.is_ascii_digit())
        })
}

/// `^\d+(\.\d{1,2})?$` (Commerce `amount`).
fn valid_amount(text: &str) -> bool {
    let (whole, frac) = match text.split_once('.') {
        Some((whole, frac)) => (whole, Some(frac)),
        None => (text, None),
    };
    !whole.is_empty()
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && frac.is_none_or(|frac| {
            (1..=2).contains(&frac.chars().count()) && frac.bytes().all(|byte| byte.is_ascii_digit())
        })
}

fn parse_rate(value: &Value) -> Result<RateInput, BusinessError> {
    let obj = as_object(value, "object")?;
    strict(
        obj,
        &["currency", "effectiveDate", "currencyPerUsd", "note"],
    )?;
    let currency_raw = field(obj, "currency")?;
    let currency_text = currency_raw
        .as_str()
        .ok_or_else(|| expected_string(currency_raw))?;
    if !valid_currency_code(currency_text) {
        return Err(invalid("Invalid string: must match pattern /^[A-Z]{3}$/"));
    }
    if currency_text == "USD" {
        return Err(invalid("USD has a fixed rate of 1."));
    }
    let quote_raw = field(obj, "currencyPerUsd")?;
    let quote_text = quote_raw
        .as_str()
        .ok_or_else(|| expected_string(quote_raw))?;
    if !valid_rate_quote(quote_text) {
        return Err(invalid(
            "Enter a positive decimal rate with at most 20 whole digits and 18 decimal places.",
        ));
    }
    let note = optional_trimmed(
        obj,
        "note",
        0,
        500,
        "Invalid input: string must contain at most 500 character(s)",
    )?
    .unwrap_or_default();
    Ok(RateInput {
        currency: currency_text.to_owned(),
        effective_date: date_string(obj, "effectiveDate")?,
        currency_per_usd: quote_text.to_owned(),
        note,
    })
}

fn valid_currency_code(text: &str) -> bool {
    text.chars().count() == 3 && text.bytes().all(|byte| byte.is_ascii_uppercase())
}

/// The 11 mapping fields in TS `columns` order.
pub const MAPPING_FIELDS: [&str; 11] = [
    "chartId",
    "currency",
    "receivableAccountId",
    "payableAccountId",
    "revenueAccountId",
    "inventoryAccountId",
    "clearingAccountId",
    "cogsAccountId",
    "inputTaxAccountId",
    "outputTaxAccountId",
    "cashAccountId",
];

fn parse_mapping(value: &Value) -> Result<MappingInput, BusinessError> {
    let obj = as_object(value, "object")?;
    strict(
        obj,
        &[
            "expectedVersion",
            "contextKey",
            "chartId",
            "currency",
            "reason",
            "receivableAccountId",
            "payableAccountId",
            "revenueAccountId",
            "inventoryAccountId",
            "clearingAccountId",
            "cogsAccountId",
            "inputTaxAccountId",
            "outputTaxAccountId",
            "cashAccountId",
            "expectedSalesDefaults",
        ],
    )?;
    if obj.get("expectedVersion").and_then(Value::as_i64) != Some(0) {
        return Err(invalid("Invalid input: expected literal 0"));
    }
    let context_key = {
        let raw = obj
            .get("contextKey")
            .ok_or_else(|| invalid("Invalid input: expected string, received undefined"))?;
        let text = raw.as_str().ok_or_else(|| expected_string(raw))?;
        if !valid_context_key(text) {
            return Err(invalid(
                "Invalid input: must match pattern /^[a-f0-9]{64}$/",
            ));
        }
        text.to_owned()
    };
    // `accountId` fields: trim, 1..=180 UTF-16 units (chartId included).
    let account = |key: &str| {
        trimmed_string(
            obj,
            key,
            1,
            180,
            "Invalid input: string must contain at least 1 character(s)",
        )
    };
    let chart_id = account("chartId")?;
    let currency_raw = field(obj, "currency")?;
    let currency_text = currency_raw
        .as_str()
        .ok_or_else(|| expected_string(currency_raw))?;
    if !valid_currency_code(currency_text) {
        return Err(invalid("Invalid string: must match pattern /^[A-Z]{3}$/"));
    }
    let currency = currency_text.to_owned();
    let reason = trimmed_string(
        obj,
        "reason",
        3,
        1000,
        "Invalid input: string must contain at least 3 character(s)",
    )?;
    // Required-but-nullable expected sales defaults (strict inner object).
    let expected_sales_defaults = match obj.get("expectedSalesDefaults") {
        None => {
            return Err(invalid(
                "Invalid input: expected object, received undefined",
            ));
        }
        Some(Value::Null) => None,
        Some(raw) => {
            let defaults = as_object(raw, "object")?;
            strict(defaults, &["id", "version"])?;
            let id = raw_string(
                defaults,
                "id",
                1,
                180,
                "Invalid input: string must contain at least 1 character(s)",
            )?;
            let version_raw = field(defaults, "version")?;
            let version = version_raw
                .as_i64()
                .filter(|version| *version > 0)
                .ok_or_else(|| invalid("Invalid input: expected positive integer"))?;
            Some(ExpectedSalesDefaults { id, version })
        }
    };
    Ok(MappingInput {
        context_key,
        chart_id,
        currency,
        reason,
        receivable_account_id: account("receivableAccountId")?,
        payable_account_id: account("payableAccountId")?,
        revenue_account_id: account("revenueAccountId")?,
        inventory_account_id: account("inventoryAccountId")?,
        clearing_account_id: account("clearingAccountId")?,
        cogs_account_id: account("cogsAccountId")?,
        input_tax_account_id: account("inputTaxAccountId")?,
        output_tax_account_id: account("outputTaxAccountId")?,
        cash_account_id: account("cashAccountId")?,
        expected_sales_defaults,
    })
}

/// `z.never().optional()` on `expectedVersion`: the key may be absent
/// (or undefined, impossible in JSON) but any present value fails.
fn reject_expected_version(obj: &Map<String, Value>) -> Result<(), BusinessError> {
    if obj.contains_key("expectedVersion") {
        return Err(invalid("Invalid input: expected never, received value"));
    }
    Ok(())
}

fn parse_product(value: &Value) -> Result<ProductInput, BusinessError> {
    let obj = as_object(value, "object")?;
    strict(
        obj,
        &[
            "expectedVersion",
            "itemType",
            "sku",
            "name",
            "unit",
            "trackingMode",
            "price",
            "taxBps",
            "status",
        ],
    )?;
    reject_expected_version(obj)?;
    let item_type = match obj.get("itemType") {
        None => ItemType::Stock,
        Some(raw) => match raw.as_str().ok_or_else(|| expected_string(raw))? {
            "stock" => ItemType::Stock,
            "service" => ItemType::Service,
            _ => return Err(invalid("Invalid input: expected one of the item types")),
        },
    };
    let sku = trimmed_string(
        obj,
        "sku",
        2,
        40,
        "Invalid input: string must contain at least 2 character(s)",
    )?;
    let name = trimmed_string(
        obj,
        "name",
        2,
        160,
        "Invalid input: string must contain at least 2 character(s)",
    )?;
    let unit = optional_trimmed(
        obj,
        "unit",
        1,
        30,
        "Invalid input: string must contain at least 1 character(s)",
    )?
    .unwrap_or_else(|| "each".to_owned());
    let tracking_mode = match obj.get("trackingMode") {
        None => TrackingMode::None,
        Some(raw) => match raw.as_str().ok_or_else(|| expected_string(raw))? {
            "none" => TrackingMode::None,
            "lot" => TrackingMode::Lot,
            "serial" => TrackingMode::Serial,
            _ => return Err(invalid("Invalid input: expected one of the tracking modes")),
        },
    };
    // TS refine (after defaults): services cannot use lot/serial tracking.
    if item_type == ItemType::Service && tracking_mode != TrackingMode::None {
        return Err(invalid("Services cannot use lot or serial tracking."));
    }
    let price_raw = field(obj, "price")?;
    let price_text = price_raw
        .as_str()
        .ok_or_else(|| expected_string(price_raw))?;
    if !valid_amount(price_text) {
        return Err(invalid(
            "Use a positive amount with at most two decimal places.",
        ));
    }
    let tax_bps = match obj.get("taxBps") {
        None => 0,
        Some(raw) => raw
            .as_i64()
            .filter(|bps| (0..=10000).contains(bps))
            .ok_or_else(|| invalid("Invalid input: expected integer between 0 and 10000"))?,
    };
    let status = master_status(obj.get("status"))?;
    Ok(ProductInput {
        item_type,
        sku,
        name,
        unit,
        tracking_mode,
        price: price_text.to_owned(),
        tax_bps,
        status,
    })
}

fn master_status(raw: Option<&Value>) -> Result<MasterStatus, BusinessError> {
    match raw {
        None => Ok(MasterStatus::Active),
        Some(value) => match value.as_str().ok_or_else(|| expected_string(value))? {
            "active" => Ok(MasterStatus::Active),
            "archived" => Ok(MasterStatus::Archived),
            _ => Err(invalid("Invalid input: expected one of the statuses")),
        },
    }
}

fn parse_warehouse(value: &Value) -> Result<WarehouseInput, BusinessError> {
    let obj = as_object(value, "object")?;
    strict(
        obj,
        &["expectedVersion", "code", "name", "branchId", "status"],
    )?;
    reject_expected_version(obj)?;
    Ok(WarehouseInput {
        code: trimmed_string(
            obj,
            "code",
            2,
            40,
            "Invalid input: string must contain at least 2 character(s)",
        )?,
        name: trimmed_string(
            obj,
            "name",
            2,
            160,
            "Invalid input: string must contain at least 2 character(s)",
        )?,
        branch_id: raw_string(
            obj,
            "branchId",
            1,
            usize::MAX,
            "Invalid input: string must contain at least 1 character(s)",
        )?,
        status: master_status(obj.get("status"))?,
    })
}

/// Retained chart receipt (`CommitCreateChartResult`): parsed input
/// spread, then `companyId`, `version: 1`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChartResult {
    pub id: String,
    pub name: String,
    pub base_currency: String,
    pub accounting_basis: String,
    pub company_id: String,
    pub version: i64,
}

impl ChartResult {
    pub fn value(&self) -> Value {
        serde_json::json!({
            "id": self.id,
            "name": self.name,
            "baseCurrency": self.base_currency,
            "accountingBasis": self.accounting_basis,
            "companyId": self.company_id,
            "version": self.version,
        })
    }
}

/// Retained account receipt (`CommitCreateAccountResult`): parsed input
/// spread (an absent `parentId` stays absent), resolved `currency`,
/// `companyId`, `version: 1`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AccountResult {
    pub id: String,
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: AccountCategory,
    pub parent_id: Option<Option<String>>,
    pub currency: String,
    pub is_control: bool,
    pub control_kind: ControlKind,
    pub company_id: String,
    pub version: i64,
}

impl AccountResult {
    pub fn value(&self) -> Value {
        let mut object = Map::new();
        object.insert("id".into(), Value::String(self.id.clone()));
        object.insert("chartId".into(), Value::String(self.chart_id.clone()));
        object.insert("code".into(), Value::String(self.code.clone()));
        object.insert("name".into(), Value::String(self.name.clone()));
        object.insert(
            "category".into(),
            Value::String(self.category.as_str().into()),
        );
        if let Some(parent) = &self.parent_id {
            object.insert(
                "parentId".into(),
                parent.clone().map_or(Value::Null, Value::String),
            );
        }
        object.insert("currency".into(), Value::String(self.currency.clone()));
        object.insert("isControl".into(), Value::Bool(self.is_control));
        object.insert(
            "controlKind".into(),
            Value::String(self.control_kind.as_str().into()),
        );
        object.insert("companyId".into(), Value::String(self.company_id.clone()));
        object.insert("version".into(), serde_json::json!(self.version));
        Value::Object(object)
    }
}

/// Retained period receipt (`CommitCreatePeriodResult`): parsed input
/// spread, `state: "open"`, `companyId`, `version: 0`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PeriodResult {
    pub id: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
    pub state: String,
    pub company_id: String,
    pub version: i64,
}

impl PeriodResult {
    pub fn value(&self) -> Value {
        serde_json::json!({
            "id": self.id,
            "name": self.name,
            "startDate": self.start_date,
            "endDate": self.end_date,
            "state": self.state,
            "companyId": self.company_id,
            "version": self.version,
        })
    }
}

/// Retained rate receipt (`confirmPosStartupRate`): the confirmed
/// Company rate readback `{id,currency,effectiveDate,currencyPerUsd,confirmedAt}`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RateResult {
    pub id: String,
    pub currency: String,
    pub effective_date: String,
    pub currency_per_usd: String,
    pub confirmed_at: i64,
}

impl RateResult {
    pub fn value(&self) -> Value {
        serde_json::json!({
            "id": self.id,
            "currency": self.currency,
            "effectiveDate": self.effective_date,
            "currencyPerUsd": self.currency_per_usd,
            "confirmedAt": self.confirmed_at,
        })
    }
}

/// Retained mapping receipt (`CommercePostingSetupResult`):
/// `{id: companyId, status: "configured", version: 1}`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MappingResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

impl MappingResult {
    pub fn value(&self) -> Value {
        serde_json::json!({
            "id": self.id,
            "status": self.status,
            "version": self.version,
        })
    }
}

/// Retained master receipt (`PosStartupMasterResult`): `{id, version: 1}`
/// with `id` derived as `{products|warehouses}-{idempotencyKey}`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MasterResult {
    pub id: String,
    pub version: i64,
}

impl MasterResult {
    pub fn value(&self) -> Value {
        serde_json::json!({"id": self.id, "version": self.version})
    }
}

/// One executed startup command receipt, variant-matched to its action.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StartupCommandResult {
    Chart(ChartResult),
    Account(AccountResult),
    Period(PeriodResult),
    Rate(RateResult),
    Mapping(MappingResult),
    Product(MasterResult),
    Warehouse(MasterResult),
}

impl StartupCommandResult {
    pub fn value(&self) -> Value {
        match self {
            Self::Chart(result) => result.value(),
            Self::Account(result) => result.value(),
            Self::Period(result) => result.value(),
            Self::Rate(result) => result.value(),
            Self::Mapping(result) => result.value(),
            Self::Product(result) | Self::Warehouse(result) => result.value(),
        }
    }

    /// Readback guard mirroring the retained receipt checks: the variant
    /// matches the dispatched action, the Company matches dispatch, and
    /// the receipt carries the exact retained version/state/identity
    /// (masters derive their id from the idempotency key; the mapping
    /// receipt id is the Company).
    pub fn valid_for(&self, action: StartupAction, company_id: &str, key: &str) -> bool {
        fn id_ok(id: &str) -> bool {
            !id.is_empty() && id.chars().count() <= 200
        }
        match (action, self) {
            (StartupAction::Charts, Self::Chart(result)) => {
                id_ok(&result.id) && result.company_id == company_id && result.version == 1
            }
            (StartupAction::Accounts, Self::Account(result)) => {
                id_ok(&result.id) && result.company_id == company_id && result.version == 1
            }
            (StartupAction::Periods, Self::Period(result)) => {
                id_ok(&result.id)
                    && result.company_id == company_id
                    && result.version == 0
                    && result.state == "open"
            }
            (StartupAction::Rates, Self::Rate(result)) => {
                id_ok(&result.id)
                    && valid_currency_code(&result.currency)
                    && result.currency != "USD"
                    && valid_stripe_accounting_date(&result.effective_date)
                    && valid_rate_quote(&result.currency_per_usd)
            }
            (StartupAction::Mapping, Self::Mapping(result)) => {
                result.id == company_id && result.status == "configured" && result.version == 1
            }
            (StartupAction::Products, Self::Product(result)) => {
                result.id == format!("products-{key}") && result.version == 1
            }
            (StartupAction::Warehouses, Self::Warehouse(result)) => {
                result.id == format!("warehouses-{key}") && result.version == 1
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const CTX: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    fn key() -> CommandKey {
        CommandKey::new("startup-key-1").unwrap()
    }

    fn chart_raw() -> Value {
        json!({
            "expectedVersion": 0,
            "contextKey": CTX,
            "input": {"name": "  Main chart ", "baseCurrency": "thb"}
        })
    }

    #[test]
    fn action_whitelist_and_operations_are_exact() {
        for (name, action, operation) in [
            ("charts", StartupAction::Charts, "finance.chart.create"),
            (
                "accounts",
                StartupAction::Accounts,
                "finance.account.create",
            ),
            ("periods", StartupAction::Periods, "finance.period.create"),
            ("rates", StartupAction::Rates, "money.rate.confirm"),
            (
                "mapping",
                StartupAction::Mapping,
                "commerce.pos-posting-setup.initialize",
            ),
            (
                "warehouses",
                StartupAction::Warehouses,
                "commerce.warehouses.create",
            ),
            (
                "products",
                StartupAction::Products,
                "commerce.products.create",
            ),
        ] {
            assert_eq!(StartupAction::parse_path(&[name.to_owned()]), Some(action));
            assert_eq!(action.name(), name);
            assert_eq!(action.operation(), operation);
        }
        assert_eq!(StartupAction::parse_path(&[]), None);
        assert_eq!(
            StartupAction::parse_path(&["charts".into(), "extra".into()]),
            None
        );
        assert_eq!(StartupAction::parse_path(&["facts".into()]), None);
    }

    #[test]
    fn chart_defaults_trim_and_uppercase() {
        let command = StartupCommand::parse(StartupAction::Charts, key(), &chart_raw()).unwrap();
        match command {
            StartupCommand::Chart { request, .. } => {
                assert_eq!(request.context_key, CTX);
                assert_eq!(request.input.name, "Main chart");
                assert_eq!(request.input.base_currency, "THB");
                assert_eq!(request.input.accounting_basis, "IFRS");
            }
            other => panic!("expected chart, got {other:?}"),
        }
    }

    #[test]
    fn prerequisite_wrapper_is_literal_and_strict() {
        for patch in [
            json!({"expectedVersion": 1}),
            json!({"contextKey": "XYZ"}),
            json!({"extra": 1}),
        ] {
            let mut raw = chart_raw();
            raw.as_object_mut()
                .unwrap()
                .extend(patch.as_object().unwrap().clone());
            let error = StartupCommand::parse(StartupAction::Charts, key(), &raw).unwrap_err();
            assert_eq!(error.code, "VALIDATION_FAILED", "{patch}");
        }
        let mut raw = chart_raw();
        raw["input"]["extra"] = json!(1);
        assert!(StartupCommand::parse(StartupAction::Charts, key(), &raw).is_err());
        let mut raw = chart_raw();
        raw["input"]["baseCurrency"] = json!("THBX");
        assert!(StartupCommand::parse(StartupAction::Charts, key(), &raw).is_err());
    }

    #[test]
    fn account_tri_state_parent_and_defaults() {
        let raw = json!({
            "expectedVersion": 0,
            "contextKey": CTX,
            "input": {"chartId": "chart-1", "code": " 1000 ", "name": "Cash", "category": "asset"}
        });
        let command = StartupCommand::parse(StartupAction::Accounts, key(), &raw).unwrap();
        match command {
            StartupCommand::Account { request, .. } => {
                assert_eq!(request.input.code, "1000");
                assert_eq!(request.input.parent_id, None);
                assert_eq!(request.input.currency, None);
                assert!(!request.input.is_control);
                assert_eq!(request.input.control_kind, ControlKind::None);
            }
            other => panic!("expected account, got {other:?}"),
        }
        let mut raw = raw;
        raw["input"]["parentId"] = Value::Null;
        let command = StartupCommand::parse(StartupAction::Accounts, key(), &raw).unwrap();
        match command {
            StartupCommand::Account { request, .. } => {
                assert_eq!(request.input.parent_id, Some(None));
            }
            other => panic!("expected account, got {other:?}"),
        }
        // TS chartId is min(1) with no maximum.
        let mut raw = json!({
            "expectedVersion": 0,
            "contextKey": CTX,
            "input": {"chartId": "c".repeat(200), "code": "1000", "name": "Cash", "category": "asset"}
        });
        let command = StartupCommand::parse(StartupAction::Accounts, key(), &raw).unwrap();
        match command {
            StartupCommand::Account { request, .. } => {
                assert_eq!(request.input.chart_id.len(), 200);
            }
            other => panic!("expected account, got {other:?}"),
        }
        raw["input"]["chartId"] = json!(" ");
        assert!(StartupCommand::parse(StartupAction::Accounts, key(), &raw).is_ok());
    }

    #[test]
    fn account_result_omits_absent_parent_only() {
        let result = AccountResult {
            id: "acct-1".into(),
            chart_id: "chart-1".into(),
            code: "1000".into(),
            name: "Cash".into(),
            category: AccountCategory::Asset,
            parent_id: None,
            currency: "THB".into(),
            is_control: false,
            control_kind: ControlKind::Bank,
            company_id: "company".into(),
            version: 1,
        };
        let value = result.value();
        assert!(value.get("parentId").is_none());
        let mut with_null = result.clone();
        with_null.parent_id = Some(None);
        assert_eq!(with_null.value()["parentId"], Value::Null);
    }

    #[test]
    fn rate_usd_and_quote_bounds() {
        let raw = |currency: &str, quote: &str| {
            json!({
                "expectedVersion": 0,
                "contextKey": CTX,
                "input": {"currency": currency, "effectiveDate": "2027-01-01", "currencyPerUsd": quote}
            })
        };
        let ok = StartupCommand::parse(StartupAction::Rates, key(), &raw("THB", "36.5")).unwrap();
        match ok {
            StartupCommand::Rate { request, .. } => assert_eq!(request.input.note, ""),
            other => panic!("expected rate, got {other:?}"),
        }
        assert!(StartupCommand::parse(StartupAction::Rates, key(), &raw("USD", "1")).is_err());
        assert!(StartupCommand::parse(StartupAction::Rates, key(), &raw("thb", "36.5")).is_err());
        assert!(
            StartupCommand::parse(
                StartupAction::Rates,
                key(),
                &raw("THB", "1.1234567890123456789")
            )
            .is_err()
        );
        assert!(StartupCommand::parse(StartupAction::Rates, key(), &raw("THB", ".5")).is_err());
    }

    #[test]
    fn mapping_defaults_are_required_but_nullable() {
        let raw = json!({
            "expectedVersion": 0,
            "contextKey": CTX,
            "chartId": "chart-1",
            "currency": "THB",
            "reason": "Initial company setup",
            "receivableAccountId": "a1",
            "payableAccountId": "a2",
            "revenueAccountId": "a3",
            "inventoryAccountId": "a4",
            "clearingAccountId": "a5",
            "cogsAccountId": "a6",
            "inputTaxAccountId": "a7",
            "outputTaxAccountId": "a8",
            "cashAccountId": "a9"
        });
        assert!(StartupCommand::parse(StartupAction::Mapping, key(), &raw).is_err());
        let mut raw = raw;
        raw["expectedSalesDefaults"] = Value::Null;
        let command = StartupCommand::parse(StartupAction::Mapping, key(), &raw).unwrap();
        match command {
            StartupCommand::Mapping { input, .. } => {
                assert_eq!(input.expected_sales_defaults, None);
                assert_eq!(input.cash_account_id, "a9");
            }
            other => panic!("expected mapping, got {other:?}"),
        }
        let mut raw = raw;
        raw["expectedSalesDefaults"] = json!({"id": "d1", "version": 0});
        assert!(StartupCommand::parse(StartupAction::Mapping, key(), &raw).is_err());
    }

    #[test]
    fn masters_forbid_expected_version_and_refine_service() {
        let product = json!({"sku": "SKU-1", "name": "Rice", "price": "12.50"});
        let command = StartupCommand::parse(StartupAction::Products, key(), &product).unwrap();
        match command {
            StartupCommand::Product { input, .. } => {
                assert_eq!(input.item_type, ItemType::Stock);
                assert_eq!(input.unit, "each");
                assert_eq!(input.tracking_mode, TrackingMode::None);
                assert_eq!(input.tax_bps, 0);
                assert_eq!(input.status, MasterStatus::Active);
            }
            other => panic!("expected product, got {other:?}"),
        }
        let mut with_version = product.clone();
        with_version["expectedVersion"] = json!(1);
        assert!(StartupCommand::parse(StartupAction::Products, key(), &with_version).is_err());
        let mut service_lot = product;
        service_lot["itemType"] = json!("service");
        service_lot["trackingMode"] = json!("lot");
        assert!(StartupCommand::parse(StartupAction::Products, key(), &service_lot).is_err());
        let warehouse =
            json!({"expectedVersion": 2, "code": "WH1", "name": "Store", "branchId": "b1"});
        assert!(StartupCommand::parse(StartupAction::Warehouses, key(), &warehouse).is_err());
    }

    #[test]
    fn receipt_guards_match_retained_shapes() {
        let chart = StartupCommandResult::Chart(ChartResult {
            id: "chart-1".into(),
            name: "Main".into(),
            base_currency: "THB".into(),
            accounting_basis: "IFRS".into(),
            company_id: "company".into(),
            version: 1,
        });
        assert!(chart.valid_for(StartupAction::Charts, "company", "k"));
        assert!(!chart.valid_for(StartupAction::Accounts, "company", "k"));
        let period = StartupCommandResult::Period(PeriodResult {
            id: "period-1".into(),
            name: "2027".into(),
            start_date: "2027-01-01".into(),
            end_date: "2027-12-31".into(),
            state: "open".into(),
            company_id: "company".into(),
            version: 0,
        });
        assert!(period.valid_for(StartupAction::Periods, "company", "k"));
        let master = StartupCommandResult::Product(MasterResult {
            id: "products-key-1".into(),
            version: 1,
        });
        assert!(master.valid_for(StartupAction::Products, "company", "key-1"));
        assert!(!master.valid_for(StartupAction::Products, "company", "other"));
        let mapping = StartupCommandResult::Mapping(MappingResult {
            id: "company".into(),
            status: "configured".into(),
            version: 1,
        });
        assert!(mapping.valid_for(StartupAction::Mapping, "company", "k"));
        assert_eq!(mapping.value()["status"], "configured");
    }
}
