//! Pure domain for the Manufacturing posting-setup catch-all family:
//! `GET .../posting-setup/profiles`, `POST .../existing/confirm` and
//! `POST .../charts|accounts|periods|rates`.
//!
//! Mirrors the retained TypeScript owners:
//! - profiles view shaping + unavailable views + contextKey preimage
//!   (`adapters/posting-profiles.ts:21-36`),
//! - strict `{expectedVersion:0, contextKey, input}` prerequisite wrappers
//!   and inner chart/account/period/rate schemas
//!   (`finance-server/domain/manufacturing-posting-prerequisites.ts`,
//!   `finance.ts:23-42`, `company-money.ts:5-10`), including the
//!   manufacturing chart `baseCurrency === 'THB'` refine,
//! - prerequisite creation guards and created-row verification
//!   (`finance-server/adapters/manufacturing-posting-prerequisites.ts:77-92,109-115`),
//! - existing-confirmation input schema and guard order
//!   (`commerce-server/domain/manufacturing-existing-posting-setup.ts:6`,
//!   `adapters/manufacturing-existing-posting-setup.ts:81-84`).
//!
//! Session/scope resolution, Company Finance authority, purchased-package
//! admission, locks, transactions, every SQL statement and the writer
//! receipts/commits stay behind the composition ports in
//! `application::posting_setup_family`. This module never hashes: it
//! emits the exact contextKey preimages and the caller hashes them (the
//! crate precedent hashes through Postgres `encode(sha256(...),'hex')`).
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// Retained route maps a ZodError to 422 `VALIDATION_FAILED`.
fn invalid() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Invalid input.")
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn js_trim(value: &str) -> &str {
    value.trim_matches(|ch: char| ch.is_whitespace())
}

fn char_len(value: &str) -> usize {
    value.chars().count()
}

fn require_trimmed(value: &str, min: usize, max: usize) -> Result<String, BusinessError> {
    let trimmed = js_trim(value);
    if !(min..=max).contains(&char_len(trimmed)) {
        return Err(invalid());
    }
    Ok(trimmed.to_owned())
}

fn require_currency(value: &str) -> Result<String, BusinessError> {
    if char_len(value) != 3 {
        return Err(invalid());
    }
    Ok(value.to_uppercase())
}

fn valid_context_key(value: &str) -> bool {
    char_len(value) == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn is_iso_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if ![0, 1, 2, 3, 5, 6, 8, 9]
        .iter()
        .all(|&at| bytes[at].is_ascii_digit())
    {
        return false;
    }
    let number = |start: usize, len: usize| value[start..start + len].parse::<u32>().ok();
    let (Some(year), Some(month), Some(day)) = (number(0, 4), number(5, 2), number(8, 2)) else {
        return false;
    };
    if !(1..=12).contains(&month) {
        return false;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if leap {
                29
            } else {
                28
            }
        }
    };
    (1..=days).contains(&day)
}

/// The four prerequisite kinds, in TS operation order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PostingKind {
    Chart,
    Account,
    Period,
    Rate,
}

impl PostingKind {
    pub fn operation(self) -> &'static str {
        match self {
            Self::Chart => "finance.chart.create",
            Self::Account => "finance.account.create",
            Self::Period => "finance.period.create",
            Self::Rate => "money.rate.confirm",
        }
    }

    /// Retained permission: rate confirmation requires `finance.approve`,
    /// every other prerequisite requires `finance.write`.
    pub fn permission(self) -> &'static str {
        match self {
            Self::Rate => "finance.approve",
            _ => "finance.write",
        }
    }
}

/// A validated prerequisite request handed to the writer port. `input` is
/// the normalized strict inner object (camelCase), never the raw body.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FamilyRequest {
    pub kind: PostingKind,
    pub context_key: String,
    pub input: Value,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ChartInput {
    name: String,
    base_currency: String,
    #[serde(default = "default_basis")]
    accounting_basis: String,
}

fn default_basis() -> String {
    "IFRS".to_owned()
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AccountInput {
    chart_id: String,
    code: String,
    name: String,
    category: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parent_id: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    currency: Option<String>,
    #[serde(default)]
    is_control: bool,
    #[serde(default = "default_control_kind")]
    control_kind: String,
}

fn default_control_kind() -> String {
    "none".to_owned()
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PeriodInput {
    name: String,
    start_date: String,
    end_date: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RateInput {
    currency: String,
    effective_date: String,
    currency_per_usd: String,
    #[serde(default)]
    note: String,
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

fn normalize_chart(mut input: ChartInput) -> Result<Value, BusinessError> {
    input.name = require_trimmed(&input.name, 1, 160)?;
    input.base_currency = require_currency(&input.base_currency)?;
    // Manufacturing refine, applied after the TS uppercase transform.
    if input.base_currency != "THB" {
        return Err(invalid());
    }
    let basis = js_trim(&input.accounting_basis);
    if char_len(basis) > 40 {
        return Err(invalid());
    }
    input.accounting_basis = basis.to_owned();
    serde_json::to_value(input).map_err(|_| invalid())
}

fn normalize_account(mut input: AccountInput) -> Result<Value, BusinessError> {
    if input.chart_id.is_empty() {
        return Err(invalid());
    }
    input.code = require_trimmed(&input.code, 1, 40)?;
    input.name = require_trimmed(&input.name, 1, 160)?;
    if !ACCOUNT_CATEGORIES.contains(&input.category.as_str()) {
        return Err(invalid());
    }
    if let Some(Some(parent_id)) = &input.parent_id
        && char_len(parent_id) > 128
    {
        return Err(invalid());
    }
    if let Some(currency) = &mut input.currency {
        *currency = require_currency(currency)?;
    }
    if !CONTROL_KINDS.contains(&input.control_kind.as_str()) {
        return Err(invalid());
    }
    serde_json::to_value(input).map_err(|_| invalid())
}

fn normalize_period(mut input: PeriodInput) -> Result<Value, BusinessError> {
    input.name = require_trimmed(&input.name, 1, 100)?;
    if !is_iso_date(&input.start_date) || !is_iso_date(&input.end_date) {
        return Err(invalid());
    }
    serde_json::to_value(input).map_err(|_| invalid())
}

fn valid_rate_quote(value: &str) -> bool {
    // /^\d{1,20}(\.\d{1,18})?$/
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (value, None),
    };
    (1..=20).contains(&char_len(whole))
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && match fraction {
            None => true,
            Some(fraction) => {
                (1..=18).contains(&char_len(fraction))
                    && fraction.bytes().all(|byte| byte.is_ascii_digit())
            }
        }
}

fn normalize_rate(mut input: RateInput) -> Result<Value, BusinessError> {
    // `code` schema: /^[A-Z]{3}$/ plus a known ISO currency; the ISO-known
    // check belongs to the currency-rules owner port used at persistence.
    if char_len(&input.currency) != 3
        || !input.currency.bytes().all(|byte| byte.is_ascii_uppercase())
        || input.currency == "USD"
    {
        return Err(invalid());
    }
    if !is_iso_date(&input.effective_date) || !valid_rate_quote(&input.currency_per_usd) {
        return Err(invalid());
    }
    input.note = require_trimmed(&input.note, 0, 500)?;
    serde_json::to_value(input).map_err(|_| invalid())
}

fn strict_wrapper<'a>(
    raw: &'a Value,
    keys: &[&str],
) -> Result<&'a serde_json::Map<String, Value>, BusinessError> {
    let object = raw.as_object().ok_or_else(invalid)?;
    let found: BTreeSet<&str> = object.keys().map(String::as_str).collect();
    if found.len() != keys.len() || !keys.iter().all(|key| found.contains(key)) {
        return Err(invalid());
    }
    if object["expectedVersion"].as_i64() != Some(0) {
        return Err(invalid());
    }
    Ok(object)
}

fn wrapper_context_key(object: &serde_json::Map<String, Value>) -> Result<String, BusinessError> {
    object
        .get("contextKey")
        .and_then(Value::as_str)
        .filter(|value| valid_context_key(value))
        .map(str::to_owned)
        .ok_or_else(invalid)
}

/// Validate a raw prerequisite body for `kind` and return the normalized
/// request. The wrapper is strict: exactly `expectedVersion`, `contextKey`,
/// `input`.
pub fn validate_family_request(
    kind: PostingKind,
    raw: &Value,
) -> Result<FamilyRequest, BusinessError> {
    let object = strict_wrapper(raw, &["expectedVersion", "contextKey", "input"])?;
    let context_key = wrapper_context_key(object)?;
    let input_value = object.get("input").ok_or_else(invalid)?;
    let input = match kind {
        PostingKind::Chart => {
            normalize_chart(serde_json::from_value(input_value.clone()).map_err(|_| invalid())?)
        }
        PostingKind::Account => {
            normalize_account(serde_json::from_value(input_value.clone()).map_err(|_| invalid())?)
        }
        PostingKind::Period => {
            normalize_period(serde_json::from_value(input_value.clone()).map_err(|_| invalid())?)
        }
        PostingKind::Rate => {
            normalize_rate(serde_json::from_value(input_value.clone()).map_err(|_| invalid())?)
        }
    }?;
    Ok(FamilyRequest {
        kind,
        context_key,
        input,
    })
}

/// One closed reference snapshot, mirroring the TS `references()` rows:
/// chart/account rows are the finance reference projection, period/rate
/// rows carry `currency_per_usd` text, and every created-kind row also
/// carries the full `source` JSON text the retained reads return.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct FamilyReferences {
    pub chart: Vec<Value>,
    pub account: Vec<Value>,
    pub period: Vec<Value>,
    pub rate: Vec<Value>,
    pub money: Vec<Value>,
}

impl FamilyReferences {
    pub fn rows(&self, kind: PostingKind) -> &Vec<Value> {
        match kind {
            PostingKind::Chart => &self.chart,
            PostingKind::Account => &self.account,
            PostingKind::Period => &self.period,
            PostingKind::Rate => &self.rate,
        }
    }
}

/// The posting-state facts every creation guard reads. `context_key` is
/// computed by the composition snapshot port from the same TS preimage;
/// this module only compares it.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct FamilyState {
    pub configured: bool,
    pub history: bool,
    pub chart_id: Option<String>,
    pub context_key: String,
}

pub fn history_requires_review() -> BusinessError {
    conflict(
        "MANUFACTURING_POSTING_HISTORY_REQUIRES_REVIEW",
        "Initial chart and account setup cannot replace an existing mapping or historical source.",
    )
}

pub fn currency_adapter() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "MANUFACTURING_CURRENCY_ADAPTER",
        "Use the actual retained THB production chart.",
    )
}

pub fn context_changed_prerequisite() -> BusinessError {
    conflict(
        "MANUFACTURING_POSTING_CONTEXT_CHANGED",
        "The selected work context or posting references changed. Keep the draft and review the current prerequisites.",
    )
}

pub fn source_changed_prerequisite() -> BusinessError {
    conflict(
        "MANUFACTURING_POSTING_SOURCE_CHANGED",
        "The original posting references changed while creating a prerequisite.",
    )
}

pub fn idempotency_conflict() -> BusinessError {
    conflict(
        "IDEMPOTENCY_CONFLICT",
        "The original prerequisite receipt is unavailable.",
    )
}

/// The two pre-creation guards in retained order: chart history first,
/// then the account THB-chart guard.
pub fn guard_before_create(
    kind: PostingKind,
    references: &FamilyReferences,
    state: &FamilyState,
    input: &Value,
) -> Result<(), BusinessError> {
    if kind == PostingKind::Chart && (state.configured || state.history) {
        return Err(history_requires_review());
    }
    if kind == PostingKind::Account {
        let chart_id = input.get("chartId").and_then(Value::as_str);
        let chart = chart_id.and_then(|id| {
            references
                .chart
                .iter()
                .find(|row| row.get("id").and_then(Value::as_str) == Some(id))
        });
        let rejected = chart.is_none_or(|row| {
            row.get("status").and_then(Value::as_str) != Some("active")
                || row.get("base_currency").and_then(Value::as_str) != Some("THB")
                || state.configured
                    && state.chart_id.as_deref() != row.get("id").and_then(Value::as_str)
        });
        if rejected {
            return Err(currency_adapter());
        }
    }
    Ok(())
}

/// Canonical units at `scale` for `decimalUnits(input, scale)` equality:
/// `None` exactly where TS throws (bad shape, or a nonzero digit beyond
/// the scale). Callers treat `None` as no-match.
fn decimal_units(input: &str, scale: usize) -> Option<String> {
    let text = js_trim(input);
    let (negative, rest) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (whole, fraction) = match rest.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (rest, ""),
    };
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || (rest.contains('.') && fraction.is_empty())
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    if char_len(fraction) > scale && fraction[scale..].bytes().any(|byte| byte != b'0') {
        return None;
    }
    let mut padded = fraction.to_owned();
    while char_len(&padded) < scale {
        padded.push('0');
    }
    let units = format!(
        "{}{}",
        whole.trim_start_matches('0'),
        &padded[..scale.min(padded.len())]
    );
    let units = if units.is_empty() {
        "0".to_owned()
    } else {
        units
    };
    if negative && units.bytes().any(|byte| byte != b'0') {
        Some(format!("-{units}"))
    } else {
        Some(units)
    }
}

fn source_of(row: &Value) -> Option<Value> {
    let text = row.get("source")?.as_str()?;
    serde_json::from_str(text).ok()
}

fn text_is(source: &Value, key: &str, expected: Option<&str>) -> bool {
    match expected {
        Some(expected) => source.get(key).and_then(Value::as_str) == Some(expected),
        None => source.get(key).is_none_or(Value::is_null),
    }
}

fn version_is(source: &Value, key: &str, expected: i64) -> bool {
    source.get(key).and_then(Value::as_i64) == Some(expected)
}

/// Mirror of the retained `createdReferenceMatches`: the row the writer
/// just created must match the normalized input field for field.
pub fn created_reference_matches(
    kind: PostingKind,
    references: &FamilyReferences,
    id: &str,
    company_id: &str,
    user_id: &str,
    input: &Value,
) -> bool {
    let Some(row) = references
        .rows(kind)
        .iter()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(id))
    else {
        return false;
    };
    let Some(source) = source_of(row) else {
        return false;
    };
    if !text_is(&source, "company_id", Some(company_id)) {
        return false;
    }
    let input_text = |key: &str| input.get(key).and_then(Value::as_str);
    match kind {
        PostingKind::Chart => {
            text_is(&source, "created_by", Some(user_id))
                && text_is(&source, "name", input_text("name"))
                && text_is(&source, "base_currency", input_text("baseCurrency"))
                && text_is(&source, "accounting_basis", input_text("accountingBasis"))
                && text_is(&source, "status", Some("active"))
                && version_is(&source, "version", 1)
        }
        PostingKind::Account => {
            let Some(chart_id) = input_text("chartId") else {
                return false;
            };
            let Some(chart) = references
                .chart
                .iter()
                .find(|row| row.get("id").and_then(Value::as_str) == Some(chart_id))
            else {
                return false;
            };
            let expected_currency = input_text("currency")
                .or_else(|| chart.get("base_currency").and_then(Value::as_str));
            let is_control = input
                .get("isControl")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let control_kind = input_text("controlKind").unwrap_or("none");
            text_is(&source, "chart_id", Some(chart_id))
                && text_is(&source, "code", input_text("code"))
                && text_is(&source, "name", input_text("name"))
                && text_is(&source, "category", input_text("category"))
                && text_is(&source, "parent_id", input_text("parentId"))
                && text_is(&source, "currency", expected_currency)
                && text_is(&source, "control_kind", Some(control_kind))
                && source.get("is_control").and_then(Value::as_i64)
                    == Some((is_control || control_kind != "none") as i64)
                && text_is(&source, "status", Some("active"))
                && version_is(&source, "version", 1)
        }
        PostingKind::Period => {
            text_is(&source, "name", input_text("name"))
                && text_is(&source, "start_date", input_text("startDate"))
                && text_is(&source, "end_date", input_text("endDate"))
                && text_is(&source, "state", Some("open"))
                && version_is(&source, "close_version", 0)
        }
        PostingKind::Rate => {
            let stored = row.get("currency_per_usd").and_then(Value::as_str);
            let wanted = input_text("currencyPerUsd");
            text_is(&source, "confirmed_by", Some(user_id))
                && text_is(&source, "currency", input_text("currency"))
                && text_is(&source, "effective_date", input_text("effectiveDate"))
                && text_is(&source, "note", input_text("note"))
                && match (stored, wanted) {
                    (Some(stored), Some(wanted)) => {
                        decimal_units(stored, 18).is_some()
                            && decimal_units(stored, 18) == decimal_units(wanted, 18)
                    }
                    _ => false,
                }
        }
    }
}

/// Mirror of the retained `unchangedBeforeCreation`: removing the created
/// row from the after-snapshot must reproduce the before-snapshot exactly,
/// money image included.
pub fn unchanged_before_creation(
    before: &FamilyReferences,
    after: &FamilyReferences,
    kind: PostingKind,
    id: &str,
) -> bool {
    let same = |left: &Vec<Value>, right: &Vec<Value>| {
        serde_json::to_string(left).ok() == serde_json::to_string(right).ok()
            && serde_json::to_string(left).is_ok()
    };
    [
        PostingKind::Chart,
        PostingKind::Account,
        PostingKind::Period,
        PostingKind::Rate,
    ]
    .iter()
    .all(|key| {
        let kept: Vec<Value> = after
            .rows(*key)
            .iter()
            .filter(|row| *key != kind || row.get("id").and_then(Value::as_str) != Some(id))
            .cloned()
            .collect();
        same(&kept, before.rows(*key))
    }) && same(&after.money, &before.money)
}

/// One profiles-view computation, mirroring `posting-profiles.ts:32-36`.
/// Authority (beta/scope/branch/department/`finance.read`), re-read
/// authority, purchased history/new-work/settle flags, locks and the
/// reference snapshot all stay composition facts; this struct only
/// carries their outcomes into the pure shaping below.
#[derive(Clone, Debug)]
pub struct ProfilesFacts {
    pub company_id: String,
    pub user_id: String,
    /// Retained first gate: beta, non-holding scope, branch/department
    /// scope, or missing `finance.read` on the caller.
    pub authority_ok: bool,
    /// Every one of the four purchase capabilities has history access.
    pub purchase_history_ok: bool,
    /// Re-read current authority holds `finance.approve`.
    pub can_review: bool,
    /// Re-read current authority holds `finance.write`.
    pub can_write: bool,
    /// Every capability allows new work.
    pub active: bool,
    /// Every capability allows settling existing work.
    pub settle: bool,
    /// TS `authorityImage(current)` text (composition-owned serialization).
    pub authority_image: String,
    /// TS `refs.image` text (composition-owned serialization).
    pub refs_image: String,
    pub configured: bool,
    pub unsupported_existing_mapping: bool,
    pub chart_id: Option<String>,
    pub inventory_account_id: Option<String>,
    /// Finance reference rows: `{id,name,base_currency,status}`.
    pub charts: Vec<Value>,
    /// Finance reference rows:
    /// `{id,chart_id,code,name,category,currency,control_kind,status}`.
    pub accounts: Vec<Value>,
    /// Native profile rows (`NativeProfile` in TS), including `source`.
    pub profiles: Vec<Value>,
}

pub fn profiles_unavailable(company_id: &str, reason: &str) -> Value {
    json!({
        "companyId": company_id,
        "available": false,
        "contextKey": null,
        "canPrepare": false,
        "unsupportedExistingMapping": false,
        "currency": null,
        "chartId": null,
        "charts": [],
        "accounts": [],
        "profiles": [],
        "unavailableReason": reason,
    })
}

/// The exact TS contextKey preimage:
/// `JSON.stringify([authorityImage, refs.image, rows.map(row => row.source)])`.
/// A missing `source` serializes as `null`, exactly as JS `undefined` does.
pub fn profiles_context_preimage(facts: &ProfilesFacts) -> String {
    let sources: Vec<Value> = facts
        .profiles
        .iter()
        .map(|row| row.get("source").cloned().unwrap_or(Value::Null))
        .collect();
    serde_json::to_string(&json!([facts.authority_image, facts.refs_image, sources]))
        .unwrap_or_default()
}

fn row_text<'a>(row: &'a Value, key: &str) -> Option<&'a str> {
    row.get(key).and_then(Value::as_str)
}

fn row_version(row: &Value) -> Value {
    match row.get("version") {
        Some(value @ Value::Number(_)) => value.clone(),
        Some(Value::String(text)) => text
            .parse::<i64>()
            .map_or(Value::Null, |parsed| json!(parsed)),
        _ => Value::Null,
    }
}

/// Shape the retained profiles view. `context_key` is the caller's hash
/// of `profiles_context_preimage` (see module header).
pub fn build_profiles_view(facts: &ProfilesFacts, context_key: &str) -> Value {
    if !facts.authority_ok {
        return profiles_unavailable(&facts.company_id, "authority-required");
    }
    if !facts.purchase_history_ok {
        return profiles_unavailable(&facts.company_id, "purchase-required");
    }
    let chart_id = facts.chart_id.as_deref();
    let supported = facts.configured
        && !facts.unsupported_existing_mapping
        && facts.charts.iter().any(|row| {
            row_text(row, "id") == chart_id && row_text(row, "status") == Some("active")
        });
    let profile_charts: BTreeSet<Option<String>> = facts
        .profiles
        .iter()
        .map(|row| row_text(row, "chart_id").map(str::to_owned))
        .collect();
    let profile_accounts: BTreeSet<Option<String>> = facts
        .profiles
        .iter()
        .flat_map(|row| {
            [
                "inventory_account_id",
                "wip_account_id",
                "labor_account_id",
                "overhead_account_id",
                "scrap_account_id",
            ]
            .into_iter()
            .map(move |key| row_text(row, key).map(str::to_owned))
        })
        .collect();
    let charts: Vec<Value> = facts
        .charts
        .iter()
        .filter(|row| {
            row_text(row, "id") == chart_id
                || profile_charts.contains(&row_text(row, "id").map(str::to_owned))
        })
        .map(|row| {
            json!({
                "id": row.get("id").cloned().unwrap_or(Value::Null),
                "name": row.get("name").cloned().unwrap_or(Value::Null),
                "baseCurrency": row.get("base_currency").cloned().unwrap_or(Value::Null),
            })
        })
        .collect();
    let accounts: Vec<Value> = facts
        .accounts
        .iter()
        .filter(|row| {
            profile_accounts.contains(&row_text(row, "id").map(str::to_owned))
                || (row_text(row, "chart_id") == chart_id
                    && row_text(row, "status") == Some("active")
                    && row_text(row, "control_kind") == Some("none")
                    && matches!(
                        row_text(row, "category"),
                        Some("asset" | "liability" | "expense" | "other_expense")
                    ))
        })
        .map(|row| {
            json!({
                "id": row.get("id").cloned().unwrap_or(Value::Null),
                "chartId": row.get("chart_id").cloned().unwrap_or(Value::Null),
                "code": row.get("code").cloned().unwrap_or(Value::Null),
                "name": row.get("name").cloned().unwrap_or(Value::Null),
                "category": row.get("category").cloned().unwrap_or(Value::Null),
                "currency": row.get("currency").cloned().unwrap_or(Value::Null),
                "controlKind": row.get("control_kind").cloned().unwrap_or(Value::Null),
                "status": row.get("status").cloned().unwrap_or(Value::Null),
            })
        })
        .collect();
    let reviewer = facts.can_review;
    let profiles: Vec<Value> = facts
        .profiles
        .iter()
        .map(|row| {
            let status = row_text(row, "status");
            let own = row_text(row, "created_by") == Some(facts.user_id.as_str());
            let draft = status == Some("draft");
            json!({
                "id": row.get("id").cloned().unwrap_or(Value::Null),
                "status": row.get("status").cloned().unwrap_or(Value::Null),
                "version": row_version(row),
                "chartId": row.get("chart_id").cloned().unwrap_or(Value::Null),
                "currency": row.get("currency").cloned().unwrap_or(Value::Null),
                "inventoryAccountId": row.get("inventory_account_id").cloned().unwrap_or(Value::Null),
                "wipAccountId": row.get("wip_account_id").cloned().unwrap_or(Value::Null),
                "laborAccountId": row.get("labor_account_id").cloned().unwrap_or(Value::Null),
                "overheadAccountId": row.get("overhead_account_id").cloned().unwrap_or(Value::Null),
                "scrapAccountId": row.get("scrap_account_id").cloned().unwrap_or(Value::Null),
                "canApprove": reviewer && !own && draft && facts.active && supported
                    && row_text(row, "chart_id") == chart_id
                    && row_text(row, "inventory_account_id") == facts.inventory_account_id.as_deref(),
                "canReject": reviewer && !own && draft && facts.settle,
                "canRetire": reviewer && !own && status == Some("approved") && facts.settle,
            })
        })
        .collect();
    let currency: Value = if supported { json!("THB") } else { Value::Null };
    let reason: Value = if facts.unsupported_existing_mapping {
        json!("unsupported-existing-mapping")
    } else if !facts.configured {
        json!("posting-mapping-required")
    } else {
        Value::Null
    };
    json!({
        "companyId": facts.company_id,
        "available": true,
        "contextKey": context_key,
        "canPrepare": supported && facts.active && facts.can_write,
        "unsupportedExistingMapping": facts.unsupported_existing_mapping,
        "currency": currency,
        "chartId": facts.chart_id,
        "charts": charts,
        "accounts": accounts,
        "profiles": profiles,
        "unavailableReason": reason,
    })
}

/// A validated existing-confirmation request. `reason` is stored trimmed,
/// exactly as the retained zod schema trims it before the length check.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExistingConfirmRequest {
    pub context_key: String,
    pub reason: String,
}

/// Strict `{expectedVersion:0, contextKey, reason}` with trimmed reason
/// length 3..=1000.
pub fn validate_existing_confirm(raw: &Value) -> Result<ExistingConfirmRequest, BusinessError> {
    let object = strict_wrapper(raw, &["expectedVersion", "contextKey", "reason"])?;
    let context_key = wrapper_context_key(object)?;
    let reason = object
        .get("reason")
        .and_then(Value::as_str)
        .ok_or_else(invalid)?;
    let reason = require_trimmed(reason, 3, 1000)?;
    Ok(ExistingConfirmRequest {
        context_key,
        reason,
    })
}

/// Facts the existing-confirmation port reads once per command. The
/// snapshot, finance-state validation, receipt images and the commit
/// itself stay composition/commerce facts behind the port.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ExistingConfirmFacts {
    pub schema_available: bool,
    pub configuration_present: bool,
    pub mapping_present: bool,
    pub confirmation_present: bool,
    pub initialized: bool,
    /// A receipt already exists for this command key (replay path).
    pub prior_receipt: bool,
    pub context_key: String,
}

pub fn schema_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MANUFACTURING_EXISTING_POSTING_SCHEMA_REQUIRED",
        "Install the reviewed existing-mapping confirmation schema before confirming.",
    )
}

pub fn existing_source_changed() -> BusinessError {
    conflict(
        "MANUFACTURING_POSTING_SOURCE_CHANGED",
        "The original mapping, reviewed defaults or production/Stock/Finance source changed. Review the unchanged mapping again.",
    )
}

/// The non-replay guards in retained order: already confirmed, mapping
/// required, already initialized, then the contextKey comparison.
pub fn guard_existing_confirm(
    facts: &ExistingConfirmFacts,
    request_context_key: &str,
) -> Result<(), BusinessError> {
    if facts.confirmation_present {
        return Err(conflict(
            "MANUFACTURING_EXISTING_POSTING_ALREADY_CONFIRMED",
            "Retain the original existing-mapping confirmation.",
        ));
    }
    if !facts.configuration_present || !facts.mapping_present {
        return Err(conflict(
            "MANUFACTURING_EXISTING_POSTING_MAPPING_REQUIRED",
            "Configure the original nine real posting accounts first.",
        ));
    }
    if facts.initialized {
        return Err(conflict(
            "MANUFACTURING_EXISTING_POSTING_ALREADY_CONFIRMED",
            "The original Manufacturing initialization already supplies its source.",
        ));
    }
    if request_context_key != facts.context_key {
        return Err(conflict(
            "MANUFACTURING_POSTING_CONTEXT_CHANGED",
            "Keep the draft and preview the actual existing mapping again.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrap(input: Value) -> Value {
        json!({"expectedVersion": 0, "contextKey": "a".repeat(64), "input": input})
    }

    #[test]
    fn chart_requires_thb_after_uppercase_and_defaults_basis() {
        let chart = validate_family_request(
            PostingKind::Chart,
            &wrap(json!({"name": " Main ", "baseCurrency": "thb"})),
        )
        .unwrap();
        assert_eq!(chart.input["name"], "Main");
        assert_eq!(chart.input["baseCurrency"], "THB");
        assert_eq!(chart.input["accountingBasis"], "IFRS");
        assert_eq!(chart.kind.operation(), "finance.chart.create");
        assert_eq!(chart.kind.permission(), "finance.write");
        for bad in [
            json!({"name": "Main", "baseCurrency": "USD"}),
            json!({"name": "Main", "baseCurrency": "THB", "extra": 1}),
            json!({"name": "", "baseCurrency": "THB"}),
            json!({"name": "Main", "baseCurrency": "THBX"}),
            json!({"name": "Main", "baseCurrency": "THB", "accountingBasis": "x".repeat(41)}),
        ] {
            assert_eq!(
                validate_family_request(PostingKind::Chart, &wrap(bad))
                    .unwrap_err()
                    .code,
                "VALIDATION_FAILED"
            );
        }
    }

    #[test]
    fn wrapper_is_strict_and_version_zero() {
        let good =
            wrap(json!({"name": "2026", "startDate": "2026-01-01", "endDate": "2026-12-31"}));
        assert!(validate_family_request(PostingKind::Period, &good).is_ok());
        let mut versioned = good.clone();
        versioned["expectedVersion"] = json!(1);
        assert!(validate_family_request(PostingKind::Period, &versioned).is_err());
        let mut extra = good.clone();
        extra["extra"] = json!(true);
        assert!(validate_family_request(PostingKind::Period, &extra).is_err());
        let mut bad_key = good.clone();
        bad_key["contextKey"] = json!("A".repeat(64));
        assert!(validate_family_request(PostingKind::Period, &bad_key).is_err());
        let mut missing = good;
        missing.as_object_mut().unwrap().remove("input");
        assert!(validate_family_request(PostingKind::Period, &missing).is_err());
    }

    #[test]
    fn account_period_rate_normalize() {
        let account = validate_family_request(
            PostingKind::Account,
            &wrap(json!({"chartId": "c1", "code": " 1000 ", "name": "Cash", "category": "asset", "currency": "thb"})),
        )
        .unwrap();
        assert_eq!(account.input["code"], "1000");
        assert_eq!(account.input["currency"], "THB");
        assert_eq!(account.input["isControl"], false);
        assert_eq!(account.input["controlKind"], "none");
        assert!(account.input.get("parentId").is_none());
        let with_parent = validate_family_request(
            PostingKind::Account,
            &wrap(json!({"chartId": "c1", "code": "1001", "name": "Sub", "category": "asset", "parentId": null, "controlKind": "bank", "isControl": true})),
        )
        .unwrap();
        assert_eq!(with_parent.input["parentId"], Value::Null);
        assert!(
            validate_family_request(
                PostingKind::Account,
                &wrap(json!({"chartId": "c1", "code": "1001", "name": "Sub", "category": "weird"})),
            )
            .is_err()
        );
        let period = validate_family_request(
            PostingKind::Period,
            &wrap(json!({"name": "2026", "startDate": "2026-01-01", "endDate": "2026-12-31"})),
        )
        .unwrap();
        assert_eq!(period.input["name"], "2026");
        assert!(
            validate_family_request(
                PostingKind::Period,
                &wrap(json!({"name": "2026", "startDate": "2026-02-30", "endDate": "2026-12-31"})),
            )
            .is_err()
        );
        let rate = validate_family_request(
            PostingKind::Rate,
            &wrap(json!({"currency": "EUR", "effectiveDate": "2026-01-02", "currencyPerUsd": "0.92", "note": " fix "})),
        )
        .unwrap();
        assert_eq!(rate.input["note"], "fix");
        assert_eq!(rate.kind.operation(), "money.rate.confirm");
        assert_eq!(rate.kind.permission(), "finance.approve");
        for bad in [
            json!({"currency": "USD", "effectiveDate": "2026-01-02", "currencyPerUsd": "1"}),
            json!({"currency": "eur", "effectiveDate": "2026-01-02", "currencyPerUsd": "0.92"}),
            json!({"currency": "EUR", "effectiveDate": "2026-13-02", "currencyPerUsd": "0.92"}),
            json!({"currency": "EUR", "effectiveDate": "2026-01-02", "currencyPerUsd": "0.1234567890123456789"}),
            json!({"currency": "EUR", "effectiveDate": "2026-01-02", "currencyPerUsd": "-0.92"}),
        ] {
            assert!(validate_family_request(PostingKind::Rate, &wrap(bad)).is_err());
        }
    }

    fn refs() -> FamilyReferences {
        FamilyReferences {
            chart: vec![
                json!({"id": "c1", "name": "THB Chart", "base_currency": "THB", "status": "active"}),
            ],
            account: vec![],
            period: vec![],
            rate: vec![],
            money: vec![json!({"source": "m"})],
        }
    }

    fn state() -> FamilyState {
        FamilyState {
            configured: false,
            history: false,
            chart_id: None,
            context_key: "a".repeat(64),
        }
    }

    #[test]
    fn chart_guard_blocks_configured_or_history() {
        let input = json!({"name": "Main", "baseCurrency": "THB", "accountingBasis": "IFRS"});
        assert!(guard_before_create(PostingKind::Chart, &refs(), &state(), &input).is_ok());
        for changed in [
            FamilyState {
                configured: true,
                ..state()
            },
            FamilyState {
                history: true,
                ..state()
            },
        ] {
            let error =
                guard_before_create(PostingKind::Chart, &refs(), &changed, &input).unwrap_err();
            assert_eq!(error.code, "MANUFACTURING_POSTING_HISTORY_REQUIRES_REVIEW");
            assert_eq!(error.kind, FailureKind::Conflict);
        }
        // Account creation is not blocked by history.
        let account = json!({"chartId": "c1"});
        let mut history = state();
        history.history = true;
        assert!(guard_before_create(PostingKind::Account, &refs(), &history, &account).is_ok());
    }

    #[test]
    fn account_guard_requires_active_thb_chart() {
        let account = json!({"chartId": "c1"});
        assert!(guard_before_create(PostingKind::Account, &refs(), &state(), &account).is_ok());
        for (rows, configured) in [
            (FamilyReferences::default(), false),
            (
                FamilyReferences {
                    chart: vec![json!({"id": "c1", "base_currency": "USD", "status": "active"})],
                    ..Default::default()
                },
                false,
            ),
            (
                FamilyReferences {
                    chart: vec![json!({"id": "c1", "base_currency": "THB", "status": "draft"})],
                    ..Default::default()
                },
                false,
            ),
        ] {
            let mut s = state();
            s.configured = configured;
            let error = guard_before_create(PostingKind::Account, &rows, &s, &account).unwrap_err();
            assert_eq!(error.code, "MANUFACTURING_CURRENCY_ADAPTER");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
        // Configured company: a chart other than the retained one is rejected.
        let two = FamilyReferences {
            chart: vec![
                json!({"id": "c1", "base_currency": "THB", "status": "active"}),
                json!({"id": "c2", "base_currency": "THB", "status": "active"}),
            ],
            ..Default::default()
        };
        let mut s = state();
        s.configured = true;
        s.chart_id = Some("c1".into());
        assert!(
            guard_before_create(PostingKind::Account, &two, &s, &json!({"chartId": "c1"})).is_ok()
        );
        assert_eq!(
            guard_before_create(PostingKind::Account, &two, &s, &json!({"chartId": "c2"}))
                .unwrap_err()
                .code,
            "MANUFACTURING_CURRENCY_ADAPTER"
        );
    }

    fn with_source(mut row: Value, source: Value) -> Value {
        row["source"] = json!(source.to_string());
        row
    }

    #[test]
    fn created_chart_and_account_match_source() {
        let chart_input = json!({"name": "Main", "baseCurrency": "THB", "accountingBasis": "IFRS"});
        let mut after = refs();
        after.chart.push(with_source(
            json!({"id": "c9"}),
            json!({"company_id": "co1", "created_by": "u1", "name": "Main", "base_currency": "THB", "accounting_basis": "IFRS", "status": "active", "version": 1}),
        ));
        assert!(created_reference_matches(
            PostingKind::Chart,
            &after,
            "c9",
            "co1",
            "u1",
            &chart_input
        ));
        assert!(!created_reference_matches(
            PostingKind::Chart,
            &after,
            "c9",
            "co2",
            "u1",
            &chart_input
        ));
        assert!(!created_reference_matches(
            PostingKind::Chart,
            &after,
            "c9",
            "co1",
            "u2",
            &chart_input
        ));
        assert!(!created_reference_matches(
            PostingKind::Chart,
            &after,
            "missing",
            "co1",
            "u1",
            &chart_input
        ));

        let account_input = json!({"chartId": "c1", "code": "1000", "name": "Cash", "category": "asset", "currency": "THB", "isControl": false, "controlKind": "none"});
        let mut with_account = refs();
        with_account.account.push(with_source(
            json!({"id": "a9"}),
            json!({"company_id": "co1", "chart_id": "c1", "code": "1000", "name": "Cash", "category": "asset", "parent_id": null, "currency": "THB", "control_kind": "none", "is_control": 0, "status": "active", "version": 1}),
        ));
        assert!(created_reference_matches(
            PostingKind::Account,
            &with_account,
            "a9",
            "co1",
            "u1",
            &account_input
        ));
        // Control-kind mismatch flips the expected is_control bit.
        let hashed_input = json!({"chartId": "c1", "code": "1000", "name": "Cash", "category": "asset", "parentId": "a0", "isControl": false, "controlKind": "bank"});
        assert!(!created_reference_matches(
            PostingKind::Account,
            &with_account,
            "a9",
            "co1",
            "u1",
            &hashed_input
        ));
    }

    #[test]
    fn created_period_and_rate_match_source() {
        let period_input =
            json!({"name": "2026", "startDate": "2026-01-01", "endDate": "2026-12-31"});
        let mut after = refs();
        after.period.push(with_source(
            json!({"id": "p9"}),
            json!({"company_id": "co1", "name": "2026", "start_date": "2026-01-01", "end_date": "2026-12-31", "state": "open", "close_version": 0}),
        ));
        assert!(created_reference_matches(
            PostingKind::Period,
            &after,
            "p9",
            "co1",
            "u1",
            &period_input
        ));

        let rate_input = json!({"currency": "EUR", "effectiveDate": "2026-01-02", "currencyPerUsd": "0.9200", "note": "fix"});
        after.rate.push(with_source(
            json!({"id": "r9", "currency_per_usd": "0.92"}),
            json!({"company_id": "co1", "confirmed_by": "u1", "currency": "EUR", "effective_date": "2026-01-02", "note": "fix"}),
        ));
        assert!(created_reference_matches(
            PostingKind::Rate,
            &after,
            "r9",
            "co1",
            "u1",
            &rate_input
        ));
        let drifted = json!({"currency": "EUR", "effectiveDate": "2026-01-02", "currencyPerUsd": "0.93", "note": "fix"});
        assert!(!created_reference_matches(
            PostingKind::Rate,
            &after,
            "r9",
            "co1",
            "u1",
            &drifted
        ));
    }

    #[test]
    fn decimal_units_match_ts_semantics() {
        assert_eq!(decimal_units("0.92", 18), decimal_units("0.9200", 18));
        assert_eq!(
            decimal_units("32", 18),
            decimal_units("32.000000000000000000", 18)
        );
        assert_eq!(decimal_units("-1.5", 18), decimal_units("-1.500", 18));
        assert_ne!(decimal_units("-0", 18), None);
        assert_eq!(decimal_units("-0", 18), decimal_units("0", 18));
        let at_scale = format!("1.{}1", "0".repeat(17));
        let beyond_scale = format!("1.{}1", "0".repeat(18));
        assert_eq!(
            decimal_units(&at_scale, 18),
            decimal_units(&format!("{at_scale}0"), 18)
        );
        assert_eq!(decimal_units(&beyond_scale, 18), None);
        assert_eq!(decimal_units("abc", 18), None);
        assert_eq!(decimal_units("1.", 18), None);
    }

    #[test]
    fn unchanged_requires_exact_before_image() {
        let before = refs();
        let mut after = refs();
        after.chart.push(json!({"id": "c9"}));
        assert!(unchanged_before_creation(
            &before,
            &after,
            PostingKind::Chart,
            "c9"
        ));
        assert!(!unchanged_before_creation(
            &before,
            &after,
            PostingKind::Chart,
            "other"
        ));
        let mut drifted = after.clone();
        drifted.account.push(json!({"id": "a1"}));
        assert!(!unchanged_before_creation(
            &before,
            &drifted,
            PostingKind::Chart,
            "c9"
        ));
        let mut money_drift = after.clone();
        money_drift.money.push(json!({"source": "x"}));
        assert!(!unchanged_before_creation(
            &before,
            &money_drift,
            PostingKind::Chart,
            "c9"
        ));
    }

    fn profiles_facts() -> ProfilesFacts {
        ProfilesFacts {
            company_id: "co1".into(),
            user_id: "reviewer".into(),
            authority_ok: true,
            purchase_history_ok: true,
            can_review: true,
            can_write: true,
            active: true,
            settle: true,
            authority_image: "\"authority\"".into(),
            refs_image: "\"refs\"".into(),
            configured: true,
            unsupported_existing_mapping: false,
            chart_id: Some("c1".into()),
            inventory_account_id: Some("inv1".into()),
            charts: vec![
                json!({"id": "c1", "name": "THB", "base_currency": "THB", "status": "active"}),
                json!({"id": "c2", "name": "Old", "base_currency": "THB", "status": "active"}),
            ],
            accounts: vec![
                json!({"id": "inv1", "chart_id": "c9", "code": "1001", "name": "Inventory", "category": "asset", "currency": "THB", "control_kind": "none", "status": "active"}),
                json!({"id": "cash1", "chart_id": "c1", "code": "1000", "name": "Cash", "category": "asset", "currency": "THB", "control_kind": "none", "status": "active"}),
                json!({"id": "bank1", "chart_id": "c1", "code": "1010", "name": "Bank", "category": "asset", "currency": "THB", "control_kind": "bank", "status": "active"}),
                json!({"id": "eq1", "chart_id": "c1", "code": "3000", "name": "Equity", "category": "equity", "currency": "THB", "control_kind": "none", "status": "active"}),
            ],
            profiles: vec![
                json!({"id": "p1", "status": "draft", "version": 2, "chart_id": "c1", "currency": "THB", "inventory_account_id": "inv1", "wip_account_id": "w", "labor_account_id": "l", "overhead_account_id": "o", "scrap_account_id": "s", "created_by": "maker", "source": "src-1"}),
                json!({"id": "p2", "status": "draft", "version": 1, "chart_id": "c1", "currency": "THB", "inventory_account_id": "inv1", "wip_account_id": "w", "labor_account_id": "l", "overhead_account_id": "o", "scrap_account_id": "s", "created_by": "reviewer", "source": "src-2"}),
                json!({"id": "p3", "status": "approved", "version": 3, "chart_id": "c2", "currency": "THB", "inventory_account_id": "inv9", "wip_account_id": "w", "labor_account_id": "l", "overhead_account_id": "o", "scrap_account_id": "s9", "created_by": "maker", "source": "src-3"}),
            ],
        }
    }

    #[test]
    fn profiles_unavailable_gates() {
        let key = "k".repeat(64);
        let mut facts = profiles_facts();
        facts.authority_ok = false;
        let view = build_profiles_view(&facts, &key);
        assert_eq!(view["available"], false);
        assert_eq!(view["unavailableReason"], "authority-required");
        assert_eq!(view["contextKey"], Value::Null);
        assert_eq!(view["profiles"], json!([]));

        let mut facts = profiles_facts();
        facts.purchase_history_ok = false;
        let view = build_profiles_view(&facts, &key);
        assert_eq!(view["unavailableReason"], "purchase-required");
        // Authority wins over purchase, in retained order.
        facts.authority_ok = false;
        assert_eq!(
            build_profiles_view(&facts, &key)["unavailableReason"],
            "authority-required"
        );
    }

    #[test]
    fn profiles_view_shapes_flags_and_filters() {
        let key = "k".repeat(64);
        let facts = profiles_facts();
        let view = build_profiles_view(&facts, &key);
        assert_eq!(view["available"], true);
        assert_eq!(view["contextKey"], key);
        assert_eq!(view["canPrepare"], true);
        assert_eq!(view["currency"], "THB");
        assert_eq!(view["chartId"], "c1");
        assert_eq!(view["unavailableReason"], Value::Null);
        let chart_ids: Vec<&str> = view["charts"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|row| row["id"].as_str())
            .collect();
        assert_eq!(chart_ids, ["c1", "c2"]);
        assert_eq!(view["charts"][0]["baseCurrency"], "THB");
        let account_ids: Vec<&str> = view["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|row| row["id"].as_str())
            .collect();
        assert_eq!(account_ids, ["inv1", "cash1"]);
        let p1 = &view["profiles"][0];
        assert_eq!(p1["canApprove"], true);
        assert_eq!(p1["canReject"], true);
        assert_eq!(p1["canRetire"], false);
        assert_eq!(p1["scrapAccountId"], "s");
        assert_eq!(p1["version"], 2);
        // Own draft cannot be approved or rejected by its maker.
        let p2 = &view["profiles"][1];
        assert_eq!(p2["canApprove"], false);
        assert_eq!(p2["canReject"], false);
        // Approved profile on another chart: retire only.
        let p3 = &view["profiles"][2];
        assert_eq!(p3["canApprove"], false);
        assert_eq!(p3["canRetire"], true);
        assert_eq!(
            profiles_context_preimage(&facts),
            "[\"\\\"authority\\\"\",\"\\\"refs\\\"\",[\"src-1\",\"src-2\",\"src-3\"]]"
        );
    }

    #[test]
    fn profiles_view_reasons_and_supported() {
        let key = "k".repeat(64);
        let mut facts = profiles_facts();
        facts.configured = false;
        let view = build_profiles_view(&facts, &key);
        assert_eq!(view["unavailableReason"], "posting-mapping-required");
        assert_eq!(view["canPrepare"], false);
        assert_eq!(view["currency"], Value::Null);
        assert_eq!(view["profiles"][0]["canApprove"], false);
        assert_eq!(view["profiles"][0]["canReject"], true);

        let mut facts = profiles_facts();
        facts.unsupported_existing_mapping = true;
        facts.configured = false;
        let view = build_profiles_view(&facts, &key);
        assert_eq!(view["unavailableReason"], "unsupported-existing-mapping");
        assert_eq!(view["unsupportedExistingMapping"], true);

        // Configured but the retained chart is no longer active: unsupported.
        let mut facts = profiles_facts();
        facts.charts[0]["status"] = json!("draft");
        let view = build_profiles_view(&facts, &key);
        assert_eq!(view["canPrepare"], false);
        assert_eq!(view["unavailableReason"], Value::Null);
        assert_eq!(view["currency"], Value::Null);
    }

    #[test]
    fn existing_confirm_schema_is_strict() {
        let good = json!({"expectedVersion": 0, "contextKey": "b".repeat(64), "reason": "  Reviewed mapping  "});
        let parsed = validate_existing_confirm(&good).unwrap();
        assert_eq!(parsed.reason, "Reviewed mapping");
        for bad in [
            json!({"expectedVersion": 1, "contextKey": "b".repeat(64), "reason": "Reviewed mapping"}),
            json!({"expectedVersion": 0, "contextKey": "b".repeat(64), "reason": "no"}),
            json!({"expectedVersion": 0, "contextKey": "b".repeat(64), "reason": "Reviewed", "extra": 1}),
            json!({"expectedVersion": 0, "reason": "Reviewed mapping"}),
        ] {
            assert_eq!(
                validate_existing_confirm(&bad).unwrap_err().code,
                "VALIDATION_FAILED"
            );
        }
    }

    #[test]
    fn existing_confirm_guards_in_retained_order() {
        let base = ExistingConfirmFacts {
            schema_available: true,
            configuration_present: true,
            mapping_present: true,
            confirmation_present: false,
            initialized: false,
            prior_receipt: false,
            context_key: "b".repeat(64),
        };
        assert!(guard_existing_confirm(&base, &"b".repeat(64)).is_ok());
        let confirmed = ExistingConfirmFacts {
            confirmation_present: true,
            ..base.clone()
        };
        assert_eq!(
            guard_existing_confirm(&confirmed, "wrong")
                .unwrap_err()
                .code,
            "MANUFACTURING_EXISTING_POSTING_ALREADY_CONFIRMED"
        );
        let unmapped = ExistingConfirmFacts {
            mapping_present: false,
            ..base.clone()
        };
        assert_eq!(
            guard_existing_confirm(&unmapped, &"b".repeat(64))
                .unwrap_err()
                .code,
            "MANUFACTURING_EXISTING_POSTING_MAPPING_REQUIRED"
        );
        let initialized = ExistingConfirmFacts {
            initialized: true,
            ..base.clone()
        };
        let error = guard_existing_confirm(&initialized, &"b".repeat(64)).unwrap_err();
        assert_eq!(
            error.code,
            "MANUFACTURING_EXISTING_POSTING_ALREADY_CONFIRMED"
        );
        assert!(error.message.contains("initialization"));
        let drifted = guard_existing_confirm(&base, &"c".repeat(64)).unwrap_err();
        assert_eq!(drifted.code, "MANUFACTURING_POSTING_CONTEXT_CHANGED");
        assert_eq!(drifted.kind, FailureKind::Conflict);
        assert_eq!(
            schema_required().code,
            "MANUFACTURING_EXISTING_POSTING_SCHEMA_REQUIRED"
        );
        assert_eq!(schema_required().kind, FailureKind::Unavailable);
    }
}
