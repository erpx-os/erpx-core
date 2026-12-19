use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use dioxus::prelude::*;
use erpx_client::wire::escape;
use erpx_client::{Context, Transport};
use serde_json::Value;

use crate::approvals::{
    CSS, MAX_SAFE, ctx_headers, ctx_stamp, data_of, error_line_with, fail_block, field_row, head,
    ident, ident_of, map_status, opt_ident_of, opt_text_of, stale_text, text_of,
};
use crate::port::{ItError, format_millis};

const SIGN_IN_TEXT: &str = "Sign-in required — your session has expired, or this area is not open to your access. Sign in again, then try again. Usage also requires the billing usage read permission in your authorized scope.";
const STALE_TEXT: &str =
    "Your work context changed while loading. Reload, then review usage again.";
const PAGE_SIZE: usize = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsageScope {
    Holding,
    Branch,
    Platform,
}

impl UsageScope {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "holding" => Some(Self::Holding),
            "branch" => Some(Self::Branch),
            "platform" => Some(Self::Platform),
            _ => None,
        }
    }

    pub fn segment(self) -> &'static str {
        match self {
            Self::Holding => "holding",
            Self::Branch => "branch",
            Self::Platform => "platform",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meter {
    pub ai_requests: i64,
    pub ai_input_tokens: i64,
    pub ai_output_tokens: i64,
    pub storage_bytes: i64,
    pub storage_file_count: i64,
    pub storage_average_daily_bytes: Option<i64>,
}

impl Meter {
    pub fn add(&mut self, other: &Meter) {
        self.ai_requests = self.ai_requests.saturating_add(other.ai_requests);
        self.ai_input_tokens = self.ai_input_tokens.saturating_add(other.ai_input_tokens);
        self.ai_output_tokens = self.ai_output_tokens.saturating_add(other.ai_output_tokens);
        self.storage_bytes = self.storage_bytes.saturating_add(other.storage_bytes);
        self.storage_file_count = self
            .storage_file_count
            .saturating_add(other.storage_file_count);
        self.storage_average_daily_bytes = match (
            self.storage_average_daily_bytes,
            other.storage_average_daily_bytes,
        ) {
            (Some(left), Some(right)) => Some(left.saturating_add(right)),
            _ => None,
        };
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchUsage {
    pub branch_id: String,
    pub branch_name: String,
    pub totals: Meter,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompanyUsage {
    pub company_id: String,
    pub company_name: String,
    pub branches: Vec<BranchUsage>,
    pub unassigned: Meter,
    pub totals: Meter,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeatMonthly {
    pub measured: bool,
    pub distinct_users: Option<i64>,
    pub active_seat_milliseconds: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeatActive {
    pub measured: bool,
    pub count: Option<i64>,
    pub as_of: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeatUsage {
    pub monthly: SeatMonthly,
    pub active_now: SeatActive,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SandboxPreview {
    pub estimated: bool,
    pub amount_satang: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeterCoverage {
    pub ai: String,
    pub storage: String,
    pub seat: Option<String>,
    pub unreconciled_originals: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HoldingUsage {
    pub holding_id: String,
    pub holding_slug: String,
    pub holding_name: String,
    pub companies: Vec<CompanyUsage>,
    pub totals: Meter,
    pub sandbox_storage_preview: Option<SandboxPreview>,
    pub meter_coverage: Option<MeterCoverage>,
    pub seat_usage: Option<SeatUsage>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsageItem {
    pub id: String,
    pub holding_id: String,
    pub company_id: String,
    pub company_name: String,
    pub branch_id: Option<String>,
    pub branch_name: Option<String>,
    pub item_type: String,
    pub quantity: i64,
    pub unit: String,
    pub period: String,
    pub source: String,
    pub pricing_status: Option<String>,
    pub estimated_satang: Option<i64>,
    pub estimate_field: bool,
    pub funding_source: Option<String>,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub occurred_at: Option<i64>,
    pub request_status: Option<String>,
    pub gateway_status: Option<String>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub average_daily_bytes: Option<i64>,
    pub active_at_period_end: Option<bool>,
    pub cost_status: Option<String>,
    pub verified_cost_satang: Option<i64>,
    pub cost_evidence_key: Option<String>,
    pub cost_reconciled_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsageAccount {
    pub holding_id: String,
    pub holding_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsageUnavailable {
    pub holding_id: String,
    pub holding_name: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsageReport {
    pub month: String,
    pub scope: UsageScope,
    pub holdings: Vec<HoldingUsage>,
    pub items: Vec<UsageItem>,
    pub measured: bool,
    pub coverage: Option<String>,
    pub accounts: Vec<UsageAccount>,
    pub unavailable: Vec<UsageUnavailable>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKindFilter {
    All,
    Ai,
    Storage,
}

impl ItemKindFilter {
    pub fn parse(value: &str) -> Self {
        match value {
            "ai" => Self::Ai,
            "storage" => Self::Storage,
            _ => Self::All,
        }
    }

    pub fn segment(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Ai => "ai",
            Self::Storage => "storage",
        }
    }

    pub fn matches(self, item: &UsageItem) -> bool {
        match self {
            Self::All => true,
            Self::Ai => item.item_type == "ai",
            Self::Storage => item.item_type == "storage",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GroupSel {
    Holding(String),
    Company(String),
    Branch(String),
    Unassigned(String),
}

pub type UsageFut<'a, T> = Pin<Box<dyn Future<Output = Result<T, ItError>> + Send + 'a>>;

pub trait UsagePort: Send + Sync {
    fn usage<'a>(&'a self, month: &'a str) -> UsageFut<'a, UsageReport>;
    fn platform_usage<'a>(
        &'a self,
        month: &'a str,
        holding_id: Option<&'a str>,
    ) -> UsageFut<'a, UsageReport>;
    fn scope_stamp(&self) -> String {
        String::new()
    }
}

pub struct HttpUsagePort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpUsagePort<T> {
    pub fn new(
        base_url: impl Into<String>,
        holding_slug: impl Into<String>,
        headers: Vec<(String, String)>,
        transport: T,
    ) -> Self {
        Self {
            base: base_url.into().trim_end_matches('/').to_owned(),
            slug: holding_slug.into(),
            headers,
            context: None,
            transport,
        }
    }

    pub fn with_context(mut self, context: Context) -> Self {
        self.context = Some(context);
        self
    }

    pub fn scope_stamp(&self) -> String {
        ctx_stamp(&self.slug, self.context.as_ref())
    }

    fn send_headers(&self) -> Vec<(String, String)> {
        ctx_headers(&self.headers, self.context.as_ref())
    }

    fn usage_url(&self, month: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/usage?month={}",
            self.base,
            escape(&self.slug),
            escape(month)
        )
    }

    fn platform_url(&self, month: &str, holding_id: Option<&str>) -> String {
        let mut url = format!(
            "{}/api/v1/platform/billing/usage?month={}",
            self.base,
            escape(month)
        );
        if let Some(id) = holding_id {
            url.push_str("&holdingId=");
            url.push_str(&escape(id));
        }
        url
    }

    fn check_slug(&self) -> Result<(), ItError> {
        if self.slug.is_empty() {
            return Err(ItError::Invalid("holding slug is required".into()));
        }
        Ok(())
    }

    fn get_report(&self, url: &str, platform: bool, month: &str) -> Result<UsageReport, ItError> {
        let reply = self
            .transport
            .get(url, &self.send_headers())
            .map_err(ItError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return parse_report(&reply.body, platform, month);
        }
        Err(map_status(reply.status, &reply.body))
    }
}

impl<T: Transport + Send + Sync> UsagePort for HttpUsagePort<T> {
    fn scope_stamp(&self) -> String {
        HttpUsagePort::scope_stamp(self)
    }

    fn usage<'a>(&'a self, month: &'a str) -> UsageFut<'a, UsageReport> {
        Box::pin(async move {
            self.check_slug()?;
            if !usage_month_ok(month) {
                return Err(ItError::Invalid("choose a month in YYYY-MM format".into()));
            }
            let url = self.usage_url(month);
            self.get_report(&url, false, month)
        })
    }

    fn platform_usage<'a>(
        &'a self,
        month: &'a str,
        holding_id: Option<&'a str>,
    ) -> UsageFut<'a, UsageReport> {
        Box::pin(async move {
            if !usage_month_ok(month) {
                return Err(ItError::Invalid("choose a month in YYYY-MM format".into()));
            }
            if let Some(id) = holding_id {
                if !ident(id) {
                    return Err(ItError::Invalid("customer holding is invalid".into()));
                }
            }
            let url = self.platform_url(month, holding_id);
            self.get_report(&url, true, month)
        })
    }
}

fn bad() -> ItError {
    ItError::Unavailable("invalid usage report".into())
}

pub fn usage_month_ok(value: &str) -> bool {
    let b = value.as_bytes();
    b.len() == 7
        && b[4] == b'-'
        && b[..4].iter().all(u8::is_ascii_digit)
        && matches!(
            &value[5..7],
            "01" | "02" | "03" | "04" | "05" | "06" | "07" | "08" | "09" | "10" | "11" | "12"
        )
}

fn item_id_ok(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 512
        && value
            .chars()
            .all(|character| !character.is_control() && !character.is_whitespace())
}

fn num_of(row: &Value, key: &str) -> Option<i64> {
    row.get(key)
        .and_then(Value::as_i64)
        .filter(|value| (0..=MAX_SAFE).contains(value))
}

fn opt_num_of(row: &Value, key: &str) -> Option<Option<i64>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(_) => num_of(row, key).map(Some),
    }
}

fn arr_of<'a>(row: &'a Value, key: &str, max: usize) -> Option<&'a Vec<Value>> {
    let values = row.get(key)?.as_array()?;
    if values.len() > max {
        return None;
    }
    Some(values)
}

fn parse_meter(row: &Value) -> Option<Meter> {
    let ai = row.get("ai")?;
    let storage = row.get("storage")?;
    Some(Meter {
        ai_requests: num_of(ai, "requests")?,
        ai_input_tokens: num_of(ai, "inputTokens")?,
        ai_output_tokens: num_of(ai, "outputTokens")?,
        storage_bytes: num_of(storage, "bytes")?,
        storage_file_count: num_of(storage, "fileCount")?,
        storage_average_daily_bytes: opt_num_of(storage, "averageDailyBytes")?,
    })
}

fn parse_coverage(row: &Value) -> Option<Option<MeterCoverage>> {
    match row.get("meterCoverage") {
        None | Some(Value::Null) => Some(None),
        Some(coverage) => {
            let seat = match coverage.get("seat") {
                None | Some(Value::Null) => None,
                Some(value) => Some(value.as_str()?),
            };
            let seat = match seat {
                None => None,
                Some(text) => {
                    if text.len() > 32 || text.chars().any(char::is_control) {
                        return None;
                    }
                    Some(text.to_owned())
                }
            };
            Some(Some(MeterCoverage {
                ai: text_of(coverage, "ai", 32)?,
                storage: text_of(coverage, "storage", 32)?,
                seat,
                unreconciled_originals: num_of(coverage, "unreconciledOriginals")?,
            }))
        }
    }
}

fn parse_sandbox(row: &Value) -> Option<Option<SandboxPreview>> {
    match row.get("sandboxStoragePreview") {
        None | Some(Value::Null) => Some(None),
        Some(preview) => {
            let status = preview.get("status")?.as_str()?;
            let amount = opt_num_of(preview, "amountSatang")?;
            let parsed = match status {
                "estimated" => SandboxPreview {
                    estimated: true,
                    amount_satang: Some(amount?),
                },
                "unpriced" => {
                    if amount.is_some() {
                        return None;
                    }
                    SandboxPreview {
                        estimated: false,
                        amount_satang: None,
                    }
                }
                _ => return None,
            };
            Some(Some(parsed))
        }
    }
}

fn parse_seat_usage(row: &Value) -> Option<Option<SeatUsage>> {
    match row.get("seatUsage") {
        None | Some(Value::Null) => Some(None),
        Some(usage) => {
            let monthly = usage.get("monthly")?;
            let monthly_status = monthly.get("status")?.as_str()?;
            let distinct = opt_num_of(monthly, "distinctUsers")?;
            let seat_ms = opt_num_of(monthly, "activeSeatMilliseconds")?;
            let monthly_parsed = match monthly_status {
                "measured" => SeatMonthly {
                    measured: true,
                    distinct_users: Some(distinct?),
                    active_seat_milliseconds: Some(seat_ms?),
                },
                "unavailable" => {
                    if distinct.is_some() || seat_ms.is_some() {
                        return None;
                    }
                    SeatMonthly {
                        measured: false,
                        distinct_users: None,
                        active_seat_milliseconds: None,
                    }
                }
                _ => return None,
            };
            let active = usage.get("activeNow")?;
            let active_status = active.get("status")?.as_str()?;
            let count = opt_num_of(active, "count")?;
            let as_of = opt_num_of(active, "asOf")?;
            let active_parsed = match active_status {
                "measured" => SeatActive {
                    measured: true,
                    count: Some(count?),
                    as_of: Some(as_of?),
                },
                "unavailable" => {
                    if count.is_some() || as_of.is_some() {
                        return None;
                    }
                    SeatActive {
                        measured: false,
                        count: None,
                        as_of: None,
                    }
                }
                _ => return None,
            };
            Some(Some(SeatUsage {
                monthly: monthly_parsed,
                active_now: active_parsed,
            }))
        }
    }
}

fn parse_holdings(data: &Value, platform: bool) -> Option<Vec<HoldingUsage>> {
    let rows = arr_of(data, "holdings", 500)?;
    if !platform && rows.len() != 1 {
        return None;
    }
    let mut holdings = Vec::new();
    for row in rows {
        let holding_id = ident_of(row, "holdingId")?;
        if holdings
            .iter()
            .any(|seen: &HoldingUsage| seen.holding_id == holding_id)
        {
            return None;
        }
        let mut companies = Vec::new();
        for company in arr_of(row, "companies", 1000)? {
            let company_id = ident_of(company, "companyId")?;
            if companies
                .iter()
                .any(|seen: &CompanyUsage| seen.company_id == company_id)
            {
                return None;
            }
            let mut branches = Vec::new();
            for branch in arr_of(company, "branches", 1000)? {
                let branch_id = ident_of(branch, "branchId")?;
                if branches
                    .iter()
                    .any(|seen: &BranchUsage| seen.branch_id == branch_id)
                {
                    return None;
                }
                branches.push(BranchUsage {
                    branch_id,
                    branch_name: text_of(branch, "branchName", 500)?,
                    totals: parse_meter(branch.get("totals")?)?,
                });
            }
            companies.push(CompanyUsage {
                company_id,
                company_name: text_of(company, "companyName", 500)?,
                branches,
                unassigned: parse_meter(company.get("unassigned")?)?,
                totals: parse_meter(company.get("totals")?)?,
            });
        }
        holdings.push(HoldingUsage {
            holding_id,
            holding_slug: text_of(row, "holdingSlug", 128)?,
            holding_name: text_of(row, "holdingName", 500)?,
            companies,
            totals: parse_meter(row.get("totals")?)?,
            sandbox_storage_preview: parse_sandbox(row)?,
            meter_coverage: parse_coverage(row)?,
            seat_usage: parse_seat_usage(row)?,
        });
    }
    Some(holdings)
}

fn parse_item(row: &Value, month: &str, holding_ids: &[String]) -> Option<UsageItem> {
    let id = text_of(row, "id", 512)?;
    if !item_id_ok(&id) {
        return None;
    }
    let holding_id = ident_of(row, "holdingId")?;
    if !holding_ids.iter().any(|seen| seen == &holding_id) {
        return None;
    }
    let item_type = text_of(row, "type", 16)?;
    if item_type != "ai" && item_type != "storage" {
        return None;
    }
    let unit = text_of(row, "unit", 32)?;
    if (item_type == "ai" && unit != "tokens") || (item_type == "storage" && unit != "bytes") {
        return None;
    }
    let period = text_of(row, "period", 16)?;
    if period != month {
        return None;
    }
    let pricing_status = opt_text_of(row, "pricingStatus", 32)?;
    if let Some(status) = &pricing_status {
        if !matches!(
            status.as_str(),
            "byok" | "local" | "simulation" | "unpriced"
        ) {
            return None;
        }
    }
    let cost_status = opt_text_of(row, "costStatus", 32)?;
    if let Some(status) = &cost_status {
        if !matches!(
            status.as_str(),
            "verified" | "reconciled" | "unavailable" | "not_applicable"
        ) {
            return None;
        }
    }
    let request_status = opt_text_of(row, "requestStatus", 32)?;
    let estimate_field = row.get("estimatedSatang").is_some();
    Some(UsageItem {
        id,
        holding_id,
        company_id: ident_of(row, "companyId")?,
        company_name: text_of(row, "companyName", 500)?,
        branch_id: opt_ident_of(row, "branchId")?,
        branch_name: opt_text_of(row, "branchName", 500)?,
        item_type,
        quantity: num_of(row, "quantity")?,
        unit,
        period,
        source: text_of(row, "source", 1000)?,
        pricing_status,
        estimated_satang: opt_num_of(row, "estimatedSatang")?,
        estimate_field,
        funding_source: opt_ident_of(row, "fundingSource")?,
        input_tokens: opt_num_of(row, "inputTokens")?,
        output_tokens: opt_num_of(row, "outputTokens")?,
        occurred_at: opt_num_of(row, "occurredAt")?,
        request_status,
        gateway_status: opt_text_of(row, "gatewayStatus", 32)?,
        provider: opt_text_of(row, "provider", 500)?,
        model: opt_text_of(row, "model", 500)?,
        average_daily_bytes: opt_num_of(row, "averageDailyBytes")?,
        active_at_period_end: match row.get("activeAtPeriodEnd") {
            None | Some(Value::Null) => None,
            Some(value) => value.as_bool(),
        },
        cost_status,
        verified_cost_satang: opt_num_of(row, "verifiedCostSatang")?,
        cost_evidence_key: opt_text_of(row, "costEvidenceKey", 256)?,
        cost_reconciled_at: opt_num_of(row, "costReconciledAt")?,
    })
}

pub fn parse_report(body: &str, platform: bool, month: &str) -> Result<UsageReport, ItError> {
    let data = data_of(body)?;
    let report_month = text_of(&data, "month", 16).ok_or_else(bad)?;
    if report_month != month || !usage_month_ok(&report_month) {
        return Err(bad());
    }
    let scope_text = text_of(&data, "scope", 16).ok_or_else(bad)?;
    let scope = UsageScope::parse(&scope_text).ok_or_else(bad)?;
    if platform != matches!(scope, UsageScope::Platform) {
        return Err(bad());
    }
    let measured = data
        .get("measured")
        .and_then(Value::as_bool)
        .ok_or_else(bad)?;
    let coverage = match data.get("coverage") {
        None | Some(Value::Null) => None,
        Some(_) => {
            let text = text_of(&data, "coverage", 32).ok_or_else(bad)?;
            if text != "partial" && text != "complete" {
                return Err(bad());
            }
            Some(text)
        }
    };
    let holdings = parse_holdings(&data, platform).ok_or_else(bad)?;
    let holding_ids: Vec<String> = holdings.iter().map(|row| row.holding_id.clone()).collect();
    let mut items = Vec::new();
    for row in arr_of(&data, "items", 10000).ok_or_else(bad)? {
        let item = parse_item(row, month, &holding_ids).ok_or_else(bad)?;
        if items.iter().any(|seen: &UsageItem| seen.id == item.id) {
            return Err(bad());
        }
        items.push(item);
    }
    let mut accounts = Vec::new();
    if let Some(rows) = data.get("accounts") {
        if !rows.is_null() {
            for row in arr_of(&data, "accounts", 500).ok_or_else(bad)? {
                let holding_id = ident_of(row, "holdingId").ok_or_else(bad)?;
                if accounts
                    .iter()
                    .any(|seen: &UsageAccount| seen.holding_id == holding_id)
                {
                    return Err(bad());
                }
                accounts.push(UsageAccount {
                    holding_id,
                    holding_name: text_of(row, "holdingName", 500).ok_or_else(bad)?,
                });
            }
        }
    }
    let mut unavailable = Vec::new();
    if let Some(rows) = data.get("unavailable") {
        if !rows.is_null() {
            for row in arr_of(&data, "unavailable", 500).ok_or_else(bad)? {
                let holding_id = ident_of(row, "holdingId").ok_or_else(bad)?;
                if unavailable
                    .iter()
                    .any(|seen: &UsageUnavailable| seen.holding_id == holding_id)
                {
                    return Err(bad());
                }
                unavailable.push(UsageUnavailable {
                    holding_id,
                    holding_name: text_of(row, "holdingName", 500).ok_or_else(bad)?,
                    reason: text_of(row, "reason", 500).ok_or_else(bad)?,
                });
            }
        }
    }
    Ok(UsageReport {
        month: report_month,
        scope,
        holdings,
        items,
        measured,
        coverage,
        accounts,
        unavailable,
    })
}

pub fn fmt_int(value: i64) -> String {
    let sign = if value < 0 { "-" } else { "" };
    let digits = value.unsigned_abs().to_string();
    let bytes = digits.as_bytes();
    let mut out = String::from(sign);
    for (index, byte) in bytes.iter().enumerate() {
        if index > 0 && (bytes.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(char::from(*byte));
    }
    out
}

pub fn fmt_satang(satang: i64) -> String {
    let sign = if satang < 0 { "-" } else { "" };
    let magnitude = satang.unsigned_abs();
    format!(
        "{sign}THB {}.{:02}",
        fmt_int((magnitude / 100) as i64),
        magnitude % 100
    )
}

pub fn fmt_bytes(bytes: i64) -> String {
    if bytes < 1024 {
        return format!("{} B", fmt_int(bytes));
    }
    let units = ["KiB", "MiB", "GiB", "TiB"];
    let mut unit = 0usize;
    let mut value = bytes as f64 / 1024.0;
    while value >= 1024.0 && unit < units.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    let text = format!("{value:.2}");
    let trimmed = text.trim_end_matches('0').trim_end_matches('.');
    format!("{} {}", trimmed, units[unit])
}

pub fn fmt_files(count: i64) -> String {
    if count == 1 {
        "1 file".to_owned()
    } else {
        format!("{} files", fmt_int(count))
    }
}

pub fn meter_line(meter: &Meter) -> String {
    format!(
        "{} AI requests · {} input tokens · {} output tokens · {} in {}",
        fmt_int(meter.ai_requests),
        fmt_int(meter.ai_input_tokens),
        fmt_int(meter.ai_output_tokens),
        fmt_bytes(meter.storage_bytes),
        fmt_files(meter.storage_file_count)
    )
}

pub fn kind_label(item_type: &str) -> &'static str {
    if item_type == "ai" {
        "AI"
    } else {
        "Original files"
    }
}

pub fn item_price_used(item: &UsageItem) -> String {
    match item.pricing_status.as_deref() {
        Some("byok") => "Customer-paid provider".to_owned(),
        Some("simulation") => "Simulation".to_owned(),
        Some("local") => "Local AI (customer machine)".to_owned(),
        _ => {
            if item.estimated_satang.is_some() {
                "Historical Sandbox preview".to_owned()
            } else {
                "Pending review".to_owned()
            }
        }
    }
}

pub fn item_status_text(item: &UsageItem) -> String {
    match item.pricing_status.as_deref() {
        Some("byok") => "Customer-paid provider · No ERPX AI charge".to_owned(),
        Some("simulation") => "Simulation · No charge".to_owned(),
        _ => match item.estimated_satang {
            Some(amount) => {
                format!(
                    "{} · Historical Sandbox preview, not an invoice",
                    fmt_satang(amount)
                )
            }
            None => "Measured; pricing pending".to_owned(),
        },
    }
}

pub fn report_totals(report: &UsageReport) -> Meter {
    let mut total = Meter {
        ai_requests: 0,
        ai_input_tokens: 0,
        ai_output_tokens: 0,
        storage_bytes: 0,
        storage_file_count: 0,
        storage_average_daily_bytes: Some(0),
    };
    for holding in &report.holdings {
        total.add(&holding.totals);
    }
    total
}

pub fn unpriced_count(report: &UsageReport, holding_id: &str) -> usize {
    report
        .items
        .iter()
        .filter(|item| {
            item.holding_id == holding_id && item.pricing_status.as_deref() == Some("unpriced")
        })
        .count()
}

pub fn group_matches(item: &UsageItem, group: &GroupSel) -> bool {
    match group {
        GroupSel::Holding(id) => item.holding_id == *id,
        GroupSel::Company(id) => item.company_id == *id,
        GroupSel::Branch(id) => item.branch_id.as_deref() == Some(id.as_str()),
        GroupSel::Unassigned(company_id) => {
            item.company_id == *company_id && item.branch_id.is_none()
        }
    }
}

pub fn item_matches(item: &UsageItem, query: &str) -> bool {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return true;
    }
    [
        item.id.as_str(),
        item.source.as_str(),
        item.company_name.as_str(),
        item.branch_name.as_deref().unwrap_or_default(),
        item.provider.as_deref().unwrap_or_default(),
        item.model.as_deref().unwrap_or_default(),
        item.pricing_status.as_deref().unwrap_or_default(),
    ]
    .iter()
    .any(|field| field.to_lowercase().contains(&needle))
}

pub fn visible_items<'a>(
    report: &'a UsageReport,
    kind: ItemKindFilter,
    query: &str,
    group: Option<&GroupSel>,
) -> Vec<&'a UsageItem> {
    report
        .items
        .iter()
        .filter(|item| kind.matches(item))
        .filter(|item| group.is_none_or(|selected| group_matches(item, selected)))
        .filter(|item| item_matches(item, query))
        .collect()
}

pub fn find_item<'a>(report: &'a UsageReport, id: &str) -> Option<&'a UsageItem> {
    report.items.iter().find(|item| item.id == id)
}

pub fn error_line(error: &ItError) -> String {
    error_line_with(error, SIGN_IN_TEXT, "That usage report was not found.")
}

pub fn retryable(error: &ItError) -> bool {
    crate::screens::retryable(error)
}

fn num_text(value: Option<i64>) -> String {
    value.map(fmt_int).unwrap_or_default()
}

fn item_detail(item: &UsageItem, branch_view: bool) -> Element {
    let branch_text = match (&item.branch_id, &item.branch_name) {
        (Some(id), Some(name)) => format!("{name} ({id})"),
        (Some(id), None) => id.clone(),
        (None, _) => "Company-wide / unassigned".to_owned(),
    };
    rsx! {
        dl { class: "it-fields",
            { field_row("Type", kind_label(&item.item_type)) }
            { field_row("Source", &item.source) }
            { field_row("Company", &item.company_name) }
            { field_row("Branch", &branch_text) }
            { field_row("Quantity", &format!("{} {}", fmt_int(item.quantity), item.unit)) }
            { field_row("Period", &item.period) }
            if let Some(tokens) = item.input_tokens {
                { field_row("Input tokens", &fmt_int(tokens)) }
            }
            if let Some(tokens) = item.output_tokens {
                { field_row("Output tokens", &fmt_int(tokens)) }
            }
            if let Some(at) = item.occurred_at {
                { field_row("Occurred", &format_millis(at)) }
            }
            if let Some(status) = &item.request_status {
                { field_row("Request status", status) }
            }
            if let Some(status) = &item.gateway_status {
                { field_row("Gateway status", status) }
            }
            if let Some(provider) = &item.provider {
                { field_row("Provider", provider) }
            }
            if let Some(model) = &item.model {
                { field_row("Model", model) }
            }
            if let Some(bytes) = item.average_daily_bytes {
                { field_row("Average daily bytes", &fmt_bytes(bytes)) }
            }
            if let Some(active) = item.active_at_period_end {
                { field_row("Active at period end", if active { "Yes" } else { "No" }) }
            }
        }
        if branch_view {
            p { class: "it-muted", "Cost and pricing details are not shown in Branch view." }
        } else {
            dl { class: "it-fields",
                if let Some(status) = &item.pricing_status {
                    { field_row("Pricing status", status) }
                }
                if let Some(funding) = &item.funding_source {
                    { field_row("Funding source", funding) }
                }
                { field_row("Price used", &item_price_used(item)) }
                { field_row("Estimate / status", &item_status_text(item)) }
                if let Some(status) = &item.cost_status {
                    { field_row("Cost status", status) }
                }
                if let Some(amount) = item.verified_cost_satang {
                    { field_row("Verified cost", &fmt_satang(amount)) }
                }
                if let Some(key) = &item.cost_evidence_key {
                    { field_row("Cost evidence", key) }
                }
                if let Some(at) = item.cost_reconciled_at {
                    { field_row("Cost reconciled", &format_millis(at)) }
                }
            }
            p { class: "it-muted", "No amount here is an approved invoice. Target-rated charges appear separately in Billing after meter inputs and costs are validated." }
        }
    }
}

fn group_label(group: &GroupSel) -> String {
    match group {
        GroupSel::Holding(id) => format!("Holding {id}"),
        GroupSel::Company(id) => format!("Company {id}"),
        GroupSel::Branch(id) => format!("Branch {id}"),
        GroupSel::Unassigned(id) => format!("Company-wide / unassigned in {id}"),
    }
}

#[allow(non_snake_case)]
pub fn UsageList(port: Arc<dyn UsagePort>, holding_slug: String, initial_month: String) -> Element {
    UsageBrowser(port, Some(holding_slug), false, initial_month, None)
}

#[allow(non_snake_case)]
pub fn UsageRecord(
    port: Arc<dyn UsagePort>,
    holding_slug: String,
    initial_month: String,
    item_id: String,
) -> Element {
    UsageBrowser(
        port,
        Some(holding_slug),
        false,
        initial_month,
        Some(item_id),
    )
}

#[allow(non_snake_case)]
pub fn PlatformUsageList(port: Arc<dyn UsagePort>, initial_month: String) -> Element {
    UsageBrowser(port, None, true, initial_month, None)
}

#[allow(non_snake_case)]
fn UsageBrowser(
    port: Arc<dyn UsagePort>,
    holding_slug: Option<String>,
    platform: bool,
    initial_month: String,
    initial_item: Option<String>,
) -> Element {
    let eyebrow = match &holding_slug {
        Some(slug) => format!("Technology · {slug}"),
        None => "ERPX management".to_owned(),
    };
    let title = if platform {
        "Customer usage"
    } else {
        "Usage & cost details"
    };
    let mut month_draft = use_signal(|| initial_month.clone());
    let mut month = use_signal(|| initial_month.clone());
    let mut holding_sel = use_signal(String::new);
    let mut kind = use_signal(|| ItemKindFilter::All);
    let mut query = use_signal(String::new);
    let mut group = use_signal(|| None::<GroupSel>);
    let mut picked = use_signal(|| initial_item.clone());
    let mut page = use_signal(|| 1usize);
    let first = port.clone();
    let report = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = p.scope_stamp();
            let selected_month = month.read().clone();
            if !usage_month_ok(&selected_month) {
                return Err(ItError::Invalid("choose a month in YYYY-MM format".into()));
            }
            let outcome = if platform {
                let wanted = holding_sel.read().clone();
                let holding_id = if wanted.is_empty() {
                    None
                } else {
                    Some(wanted)
                };
                p.platform_usage(&selected_month, holding_id.as_deref())
                    .await
            } else {
                p.usage(&selected_month).await
            };
            if stamp != p.scope_stamp() {
                Err(stale_text(STALE_TEXT))
            } else {
                outcome
            }
        }
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = report;
        r.restart();
    });
    let got = report.read();
    let data: Option<UsageReport> = (*got).as_ref().and_then(|r| r.as_ref().ok()).cloned();
    let load_error = (*got).as_ref().and_then(|r| r.as_ref().err()).cloned();
    let waiting = (*got).is_none();
    let month_text = month_draft.read().clone();
    let selected_holding = holding_sel.read().clone();
    let kind_now = *kind.read();
    let query_text = query.read().clone();
    let group_now = group.read().clone();
    let want = picked.read().clone();
    let page_now = *page.read();
    let branch_view = data
        .as_ref()
        .is_some_and(|report| report.scope == UsageScope::Branch);
    let totals = data.as_ref().map(report_totals);
    let visible: Vec<UsageItem> = data
        .as_ref()
        .map(|report| {
            visible_items(report, kind_now, &query_text, group_now.as_ref())
                .into_iter()
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let page_count = visible.len().div_ceil(PAGE_SIZE).max(1);
    let shown_page = page_now.min(page_count);
    let start = (shown_page - 1) * PAGE_SIZE;
    let page_items: Vec<UsageItem> = visible
        .iter()
        .skip(start)
        .take(PAGE_SIZE)
        .cloned()
        .collect();
    let picked_item: Option<UsageItem> = match (&data, &want) {
        (Some(report), Some(id)) => find_item(report, id).cloned(),
        _ => None,
    };
    let apply_month = Callback::new(move |value: String| {
        month_draft.set(value.clone());
        if usage_month_ok(&value) {
            month.set(value);
            picked.set(None);
            group.set(None);
            page.set(1);
            let mut r = report;
            r.restart();
        }
    });
    let refresh_report = report;
    let apply_holding = Callback::new(move |value: String| {
        holding_sel.set(value);
        picked.set(None);
        group.set(None);
        page.set(1);
        let mut r = report;
        r.restart();
    });
    rsx! {
        div { class: "it-root",
            style { "{CSS}" }
            { head(title, &eyebrow) }
            p { class: "it-muted",
                "Measured AI and original file storage for the selected month, with cost details where your scope allows. This page is read-only."
            }
            section { class: "it-card", aria_label: "Usage filters",
                h2 { class: "it-h2", "Filters" }
                label { class: "it-form-label", r#for: "it-usage-month", "Month" }
                input {
                    id: "it-usage-month",
                    class: "it-search-input",
                    r#type: "month",
                    value: "{month_text}",
                    aria_label: "Usage month",
                    oninput: move |evt: FormEvent| apply_month.call(evt.value()),
                }
                if !usage_month_ok(&month_text) {
                    p { class: "it-error", role: "alert", "Use a month in YYYY-MM format. The report stays on the last valid month until then." }
                }
                if platform {
                    label { class: "it-form-label", r#for: "it-usage-holding", "Customer holding" }
                    select {
                        id: "it-usage-holding",
                        class: "it-select",
                        aria_label: "Customer holding",
                        onchange: move |evt: FormEvent| apply_holding.call(evt.value()),
                        option { value: "", "All customers" }
                        if let Some(report) = &data {
                            if !report.accounts.is_empty() {
                                for account in report.accounts.clone() {
                                    option { key: "{account.holding_id}", value: "{account.holding_id}", "{account.holding_name}" }
                                }
                            } else {
                                for holding in report.holdings.clone() {
                                    option { key: "{holding.holding_id}", value: "{holding.holding_id}", "{holding.holding_name}" }
                                }
                            }
                        }
                    }
                }
            }
            if waiting {
                p { class: "it-muted", role: "status", "Loading measured usage…" }
            }
            if let Some(error) = &load_error {
                { fail_block(error, retry, SIGN_IN_TEXT, "That usage report was not found.") }
            }
            if let Some(report) = &data {
                if !report.measured {
                    p { class: "it-muted", role: "status", "Measurement data is not available for this period." }
                }
                if report.coverage.as_deref() == Some("partial") {
                    p { class: "it-muted",
                        "Coverage is partial. These counts include sources currently measured by ERPX and may not represent every historical item."
                    }
                }
                if branch_view {
                    p { class: "it-muted",
                        "Branch view: only usage attributed to your Branch is shown, without pricing, seat, or cost-evidence details."
                    }
                }
                if let Some(total) = &totals {
                    div { class: "it-tiles",
                        div { class: "it-tile",
                            span { class: "it-tile-label", "AI requests" }
                            span { class: "it-tile-value", "{fmt_int(total.ai_requests)}" }
                            span { class: "it-tile-caption", "{fmt_int(total.ai_input_tokens)} input tokens" }
                        }
                        div { class: "it-tile",
                            span { class: "it-tile-label", "Output tokens" }
                            span { class: "it-tile-value", "{fmt_int(total.ai_output_tokens)}" }
                            span { class: "it-tile-caption", "for {report.month}" }
                        }
                        div { class: "it-tile",
                            span { class: "it-tile-label", "Original files" }
                            span { class: "it-tile-value", "{fmt_bytes(total.storage_bytes)}" }
                            span { class: "it-tile-caption", "{fmt_files(total.storage_file_count)}" }
                        }
                    }
                }
                if platform && selected_holding.is_empty() {
                    section { class: "it-card", aria_label: "Customer holdings",
                        h2 { class: "it-h2", "Customer holdings" }
                        if report.holdings.is_empty() && report.unavailable.is_empty() {
                            p { class: "it-muted", "No customer holdings are available." }
                        }
                        div { class: "it-rows",
                            for holding in report.holdings.clone() {
                                {
                                    let pick = holding.holding_id.clone();
                                    let unpriced = unpriced_count(report, &holding.holding_id);
                                    let storage_text = match holding
                                        .meter_coverage
                                        .as_ref()
                                        .map(|coverage| coverage.storage.as_str())
                                    {
                                        Some("measured") => "Reconciled source".to_owned(),
                                        _ => "Storage measurement incomplete".to_owned(),
                                    };
                                    let preview_text = match &holding.sandbox_storage_preview {
                                        Some(preview) if preview.estimated => match preview.amount_satang {
                                            Some(amount) => format!("{} · Historical hypothesis", fmt_satang(amount)),
                                            None => "Measured; pricing pending".to_owned(),
                                        },
                                        _ => "Measured; pricing pending".to_owned(),
                                    };
                                    rsx! {
                                        button {
                                            key: "{holding.holding_id}",
                                            class: "it-row",
                                            onclick: move |_| {
                                                holding_sel.set(pick.clone());
                                                picked.set(None);
                                                group.set(None);
                                                page.set(1);
                                                let mut r = refresh_report;
                                                r.restart();
                                            },
                                            span {
                                                span { class: "it-row-title", "{holding.holding_name}" }
                                                span { class: "it-row-sub",
                                                    "{meter_line(&holding.totals)} · {storage_text} · {preview_text} · {unpriced} unpriced meter groups"
                                                }
                                            }
                                            span { class: "it-row-amount", "{holding.holding_slug}" }
                                        }
                                    }
                                }
                            }
                            for row in report.unavailable.clone() {
                                div { class: "it-row", key: "{row.holding_id}",
                                    span {
                                        span { class: "it-row-title", "{row.holding_name}" }
                                        span { class: "it-row-sub", "{row.reason}" }
                                    }
                                    span { class: "it-row-amount", "Meter source unavailable" }
                                }
                            }
                        }
                    }
                }
                {
                    let selected: Option<HoldingUsage> = if platform {
                        if selected_holding.is_empty() {
                            None
                        } else {
                            report
                                .holdings
                                .iter()
                                .find(|holding| holding.holding_id == selected_holding)
                                .cloned()
                        }
                    } else {
                        report.holdings.first().cloned()
                    };
                    rsx! {
                        if let Some(holding) = &selected {
                            section { class: "it-card", aria_label: "Company and branch breakdown",
                                h2 { class: "it-h2",
                                    if branch_view {
                                        "Branch breakdown"
                                    } else {
                                        "{holding.holding_name} · Company and Branch breakdown"
                                    }
                                }
                                if let Some(preview) = &holding.sandbox_storage_preview {
                                    p { class: "it-muted",
                                        if preview.estimated {
                                            { match preview.amount_satang {
                                                Some(amount) => format!("Historical Sandbox storage preview: {}. This older experiment does not change the current storage cap, and no amount here is an approved invoice.", fmt_satang(amount)),
                                                None => format!("Historical Sandbox storage preview: measured; pricing pending. No amount here is an approved invoice."),
                                            } }
                                        } else {
                                            { format!("Historical Sandbox storage preview: measured; pricing pending. No amount here is an approved invoice.") }
                                        }
                                    }
                                }
                                if let Some(coverage) = &holding.meter_coverage {
                                    if coverage.storage != "measured" {
                                        p { class: "it-muted",
                                            if coverage.unreconciled_originals > 0 {
                                                { format!("Storage measurement incomplete. {} original files have not been reconciled with the storage meter, so the visible file count and bytes are not a complete total.", fmt_int(coverage.unreconciled_originals)) }
                                            } else {
                                                { format!("Storage measurement incomplete. The visible file count and bytes may not be a complete total.") }
                                            }
                                        }
                                    }
                                }
                                if let Some(seats) = &holding.seat_usage {
                                    dl { class: "it-fields",
                                        { field_row("Seat monthly distinct users", &num_text(seats.monthly.distinct_users)) }
                                        { field_row("Seat active milliseconds", &num_text(seats.monthly.active_seat_milliseconds)) }
                                        { field_row("Active seats now", &num_text(seats.active_now.count)) }
                                        if let Some(at) = seats.active_now.as_of {
                                            { field_row("Active seats observed", &format_millis(at)) }
                                        }
                                    }
                                }
                                if holding.companies.is_empty() {
                                    p { class: "it-muted", "No company data is available." }
                                }
                                div { class: "it-rows",
                                    for company in holding.companies.clone() {
                                        {
                                            let company_pick = company.company_id.clone();
                                            let company_active = group_now.as_ref() == Some(&GroupSel::Company(company.company_id.clone()));
                                            rsx! {
                                                button {
                                                    key: "company-{company.company_id}",
                                                    class: if company_active { "it-row it-row-active" } else { "it-row" },
                                                    aria_pressed: if company_active { "true" } else { "false" },
                                                    onclick: move |_| { group.set(Some(GroupSel::Company(company_pick.clone()))); page.set(1); },
                                                    span {
                                                        span { class: "it-row-title", "{company.company_name}" }
                                                        span { class: "it-row-sub", "{meter_line(&company.totals)}" }
                                                    }
                                                    span { class: "it-row-amount", "Company" }
                                                }
                                                for branch in company.branches.clone() {
                                                    {
                                                        let branch_pick = branch.branch_id.clone();
                                                        let branch_active = group_now.as_ref() == Some(&GroupSel::Branch(branch.branch_id.clone()));
                                                        rsx! {
                                                            button {
                                                                key: "branch-{branch.branch_id}",
                                                                class: if branch_active { "it-row it-row-active" } else { "it-row" },
                                                                aria_pressed: if branch_active { "true" } else { "false" },
                                                                onclick: move |_| { group.set(Some(GroupSel::Branch(branch_pick.clone()))); page.set(1); },
                                                                span {
                                                                    span { class: "it-row-title", "{branch.branch_name}" }
                                                                    span { class: "it-row-sub", "{meter_line(&branch.totals)}" }
                                                                }
                                                                span { class: "it-row-amount", "Branch" }
                                                            }
                                                        }
                                                    }
                                                }
                                                if !branch_view {
                                                    {
                                                        let unassigned_pick = company.company_id.clone();
                                                        let unassigned_active = group_now.as_ref() == Some(&GroupSel::Unassigned(company.company_id.clone()));
                                                        rsx! {
                                                            button {
                                                                key: "unassigned-{company.company_id}",
                                                                class: if unassigned_active { "it-row it-row-active" } else { "it-row" },
                                                                aria_pressed: if unassigned_active { "true" } else { "false" },
                                                                onclick: move |_| { group.set(Some(GroupSel::Unassigned(unassigned_pick.clone()))); page.set(1); },
                                                                span {
                                                                    span { class: "it-row-title", "Company-wide / unassigned Branch" }
                                                                    span { class: "it-row-sub", "{meter_line(&company.unassigned)}" }
                                                                }
                                                                span { class: "it-row-amount", "Unassigned" }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                section { class: "it-card", aria_label: "Measured items",
                    h2 { class: "it-h2", "Measured items" }
                    label { class: "it-form-label", r#for: "it-usage-kind", "Meter type" }
                    select {
                        id: "it-usage-kind",
                        class: "it-select",
                        aria_label: "Meter type",
                        onchange: move |evt: FormEvent| { kind.set(ItemKindFilter::parse(&evt.value())); page.set(1); },
                        option { value: "all", "All meters" }
                        option { value: "ai", "AI" }
                        option { value: "storage", "Original files" }
                    }
                    div { class: "it-search",
                        label { class: "it-search-label", r#for: "it-usage-filter", "Filter loaded sources" }
                        input {
                            id: "it-usage-filter",
                            class: "it-search-input",
                            r#type: "search",
                            value: "{query_text}",
                            placeholder: "Source, company, branch, provider or status",
                            aria_label: "Filter loaded sources",
                            oninput: move |evt: FormEvent| { query.set(evt.value()); page.set(1); },
                        }
                    }
                    if let Some(active_group) = &group_now {
                        p { class: "it-muted",
                            "Showing sources for {group_label(active_group)}. "
                            button {
                                class: "it-btn it-btn-ghost",
                                onclick: move |_| { group.set(None); page.set(1); },
                                "Clear group filter"
                            }
                        }
                    }
                    if visible.is_empty() {
                        div { class: "it-empty",
                            p { class: "it-empty-title", "No usage was measured by the currently available sources for this month" }
                            p { class: "it-muted", "Try a different month, meter type, or source filter." }
                        }
                    }
                    div { class: "it-rows",
                        for item in page_items.clone() {
                            {
                                let pick = item.id.clone();
                                let active = want.as_ref() == Some(&item.id);
                                let branch_text = item.branch_name.clone().unwrap_or_else(|| "Company-wide / unassigned".to_owned());
                                rsx! {
                                    button {
                                        key: "{item.id}",
                                        class: if active { "it-row it-row-active" } else { "it-row" },
                                        aria_pressed: if active { "true" } else { "false" },
                                        onclick: move |_| picked.set(Some(pick.clone())),
                                        span {
                                            span { class: "it-row-title", "{kind_label(&item.item_type)} · {item.source}" }
                                            span { class: "it-row-sub", "{item.company_name} · {branch_text} · {item.period}" }
                                        }
                                        span { class: "it-row-amount", "{fmt_int(item.quantity)} {item.unit}" }
                                    }
                                }
                            }
                        }
                    }
                    p { class: "it-muted",
                        "Showing {page_items.len()} of {visible.len()} sources · page {shown_page} of {page_count}"
                    }
                    div { class: "it-action-row",
                        button {
                            class: "it-btn it-btn-ghost",
                            disabled: shown_page <= 1,
                            onclick: move |_| page.set(shown_page.saturating_sub(1).max(1)),
                            "Previous"
                        }
                        button {
                            class: "it-btn it-btn-ghost",
                            disabled: shown_page >= page_count,
                            onclick: move |_| page.set((shown_page + 1).min(page_count)),
                            "Next"
                        }
                    }
                }
                if let Some(id) = &want {
                    section { class: "it-card", aria_label: "Usage source record",
                        h2 { class: "it-h2", "Usage source" }
                        match &picked_item {
                            Some(item) => rsx! { { item_detail(item, branch_view) } },
                            None => rsx! {
                                div { class: "it-empty",
                                    p { class: "it-empty-title", "Usage source not found" }
                                    p { class: "it-muted", "It may belong to another month or workspace, or it may no longer be measured." }
                                }
                            },
                        }
                        p { class: "it-muted", "Source {id}" }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_client::{Transport, TransportResponse};
    use std::task::{Context as TaskContext, Poll, Waker};

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        use std::sync::Arc as StdArc;
        use std::task::Wake;
        struct Noop;
        impl Wake for Noop {
            fn wake(self: StdArc<Self>) {}
        }
        let waker = Waker::from(StdArc::new(Noop));
        let mut context = TaskContext::from_waker(&waker);
        let mut future = Box::pin(future);
        loop {
            match future.as_mut().poll(&mut context) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::park(),
            }
        }
    }

    struct Rec {
        body: String,
        status: u16,
        seen: std::sync::Mutex<Vec<String>>,
    }

    impl Transport for Rec {
        fn get(
            &self,
            url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.seen.lock().expect("seen").push(url.to_owned());
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }
    }

    fn meter_json(requests: i64, bytes: i64, files: i64) -> Value {
        serde_json::json!({
            "ai": {"requests": requests, "inputTokens": requests * 10, "outputTokens": requests * 4},
            "storage": {"bytes": bytes, "fileCount": files, "averageDailyBytes": bytes}
        })
    }

    fn holding_json() -> Value {
        serde_json::json!({
            "holdingId": "h001",
            "holdingSlug": "acme",
            "holdingName": "Acme Group",
            "companies": [{
                "companyId": "c1",
                "companyName": "Acme Co",
                "branches": [{
                    "branchId": "b1",
                    "branchName": "Bangkok Branch",
                    "totals": meter_json(3, 2048, 2)
                }],
                "unassigned": meter_json(1, 0, 0),
                "totals": meter_json(4, 2048, 2)
            }],
            "totals": meter_json(4, 2048, 2),
            "sandboxStoragePreview": {"status": "estimated", "amountSatang": 250},
            "meterCoverage": {"ai": "measured", "storage": "measured", "seat": "measured", "unreconciledOriginals": 0},
            "seatUsage": {
                "monthly": {"status": "measured", "distinctUsers": 9, "activeSeatMilliseconds": 12345},
                "activeNow": {"status": "measured", "count": 9, "asOf": 111}
            }
        })
    }

    fn ai_item() -> Value {
        serde_json::json!({
            "id": "ai-1",
            "holdingId": "h001",
            "companyId": "c1",
            "companyName": "Acme Co",
            "branchId": "b1",
            "branchName": "Bangkok Branch",
            "type": "ai",
            "quantity": 14,
            "unit": "tokens",
            "period": "2026-09",
            "source": "assistant · model-x · Succeeded",
            "pricingStatus": "byok",
            "estimatedSatang": null,
            "fundingSource": "byok",
            "inputTokens": 10,
            "outputTokens": 4,
            "occurredAt": 1757000000000i64,
            "requestStatus": "succeeded",
            "costStatus": "not_applicable",
            "verifiedCostSatang": null,
            "costEvidenceKey": null,
            "costReconciledAt": null
        })
    }

    fn storage_item() -> Value {
        serde_json::json!({
            "id": "st-1",
            "holdingId": "h001",
            "companyId": "c1",
            "companyName": "Acme Co",
            "branchId": null,
            "branchName": null,
            "type": "storage",
            "quantity": 2048,
            "unit": "bytes",
            "period": "2026-09",
            "source": "Original file",
            "pricingStatus": "unpriced",
            "estimatedSatang": null,
            "occurredAt": 1757000000000i64,
            "averageDailyBytes": 2048,
            "activeAtPeriodEnd": true,
            "costStatus": "not_applicable"
        })
    }

    fn holding_body() -> String {
        serde_json::json!({"data": {
            "month": "2026-09",
            "scope": "holding",
            "holdings": [holding_json()],
            "items": [ai_item(), storage_item()],
            "measured": true,
            "coverage": "partial"
        }})
        .to_string()
    }

    fn branch_body() -> String {
        let mut holding = holding_json();
        holding["sandboxStoragePreview"] = Value::Null;
        holding
            .as_object_mut()
            .expect("holding")
            .remove("sandboxStoragePreview");
        holding
            .as_object_mut()
            .expect("holding")
            .remove("seatUsage");
        holding["meterCoverage"] = serde_json::json!({
            "ai": "partial", "storage": "partial", "unreconciledOriginals": 3
        });
        holding["totals"]["storage"]
            .as_object_mut()
            .expect("storage")
            .remove("averageDailyBytes");
        let item = serde_json::json!({
            "id": "ai-9",
            "holdingId": "h001",
            "companyId": "c1",
            "companyName": "Acme Co",
            "branchId": "b1",
            "branchName": "Bangkok Branch",
            "type": "ai",
            "quantity": 14,
            "unit": "tokens",
            "period": "2026-09",
            "source": "assistant · model-x · Succeeded",
            "inputTokens": 10,
            "outputTokens": 4,
            "occurredAt": 1757000000000i64,
            "requestStatus": "succeeded"
        });
        serde_json::json!({"data": {
            "month": "2026-09",
            "scope": "branch",
            "holdings": [holding],
            "items": [item],
            "measured": true,
            "coverage": "partial"
        }})
        .to_string()
    }

    fn platform_body() -> String {
        let unavailable = serde_json::json!({
            "holdingId": "h002",
            "holdingName": "Northstar",
            "reason": "Meter projection pending"
        });
        serde_json::json!({"data": {
            "month": "2026-09",
            "scope": "platform",
            "holdings": [holding_json()],
            "items": [ai_item(), storage_item()],
            "measured": true,
            "coverage": "partial",
            "accounts": [{"holdingId": "h001", "holdingName": "Acme Group"}],
            "unavailable": [unavailable]
        }})
        .to_string()
    }

    #[test]
    fn month_validation_mirrors_server() {
        assert!(usage_month_ok("2026-09"));
        assert!(usage_month_ok("2026-12"));
        assert!(!usage_month_ok("2026-13"));
        assert!(!usage_month_ok("2026-9"));
        assert!(!usage_month_ok("26-09"));
        assert!(!usage_month_ok("2026/09"));
        assert!(!usage_month_ok(""));
    }

    #[test]
    fn parses_holding_report() {
        let report = parse_report(&holding_body(), false, "2026-09").expect("holding report");
        assert_eq!(report.scope, UsageScope::Holding);
        assert_eq!(report.holdings.len(), 1);
        assert_eq!(
            report.holdings[0].companies[0].branches[0].branch_name,
            "Bangkok Branch"
        );
        assert_eq!(report.items.len(), 2);
        let ai = find_item(&report, "ai-1").expect("ai item");
        assert_eq!(ai.pricing_status.as_deref(), Some("byok"));
        assert!(ai.estimate_field);
        assert_eq!(
            item_status_text(ai),
            "Customer-paid provider · No ERPX AI charge"
        );
        let totals = report_totals(&report);
        assert_eq!(totals.ai_requests, 4);
        assert_eq!(totals.storage_bytes, 2048);
        assert_eq!(unpriced_count(&report, "h001"), 1);
    }

    #[test]
    fn parses_branch_report_without_cost_fields() {
        let report = parse_report(&branch_body(), false, "2026-09").expect("branch report");
        assert_eq!(report.scope, UsageScope::Branch);
        assert!(report.holdings[0].sandbox_storage_preview.is_none());
        assert!(report.holdings[0].seat_usage.is_none());
        assert_eq!(report.holdings[0].totals.storage_average_daily_bytes, None);
        let item = &report.items[0];
        assert!(item.pricing_status.is_none());
        assert!(!item.estimate_field);
    }

    #[test]
    fn parses_platform_report_with_unavailable() {
        let report = parse_report(&platform_body(), true, "2026-09").expect("platform report");
        assert_eq!(report.scope, UsageScope::Platform);
        assert_eq!(report.accounts.len(), 1);
        assert_eq!(report.unavailable[0].reason, "Meter projection pending");
    }

    #[test]
    fn rejects_scope_and_month_mismatch() {
        assert!(parse_report(&platform_body(), false, "2026-09").is_err());
        assert!(parse_report(&holding_body(), true, "2026-09").is_err());
        assert!(parse_report(&holding_body(), false, "2026-08").is_err());
    }

    #[test]
    fn rejects_duplicate_and_foreign_items() {
        let mut body = serde_json::from_str::<Value>(&holding_body()).expect("body");
        body["data"]["items"] = serde_json::json!([ai_item(), ai_item()]);
        assert!(parse_report(&body.to_string(), false, "2026-09").is_err());
        let mut foreign = ai_item();
        foreign["holdingId"] = Value::String("h999".to_owned());
        body["data"]["items"] = serde_json::json!([foreign]);
        assert!(parse_report(&body.to_string(), false, "2026-09").is_err());
        let mut wrong_period = ai_item();
        wrong_period["period"] = Value::String("2026-08".to_owned());
        body["data"]["items"] = serde_json::json!([wrong_period]);
        assert!(parse_report(&body.to_string(), false, "2026-09").is_err());
    }

    #[test]
    fn formats_numbers_bytes_and_satang() {
        assert_eq!(fmt_int(0), "0");
        assert_eq!(fmt_int(1234567), "1,234,567");
        assert_eq!(fmt_satang(250), "THB 2.50");
        assert_eq!(fmt_satang(123456), "THB 1,234.56");
        assert_eq!(fmt_bytes(512), "512 B");
        assert_eq!(fmt_bytes(2048), "2 KiB");
        assert_eq!(fmt_bytes(1536), "1.5 KiB");
        assert_eq!(fmt_files(1), "1 file");
        assert_eq!(fmt_files(0), "0 files");
    }

    #[test]
    fn filters_by_kind_query_and_group() {
        let report = parse_report(&holding_body(), false, "2026-09").expect("holding report");
        assert_eq!(
            visible_items(&report, ItemKindFilter::Ai, "", None).len(),
            1
        );
        assert_eq!(
            visible_items(&report, ItemKindFilter::Storage, "", None).len(),
            1
        );
        assert_eq!(
            visible_items(&report, ItemKindFilter::All, "bangkok", None).len(),
            1
        );
        assert_eq!(
            visible_items(
                &report,
                ItemKindFilter::All,
                "",
                Some(&GroupSel::Branch("b1".to_owned()))
            )
            .len(),
            1
        );
        assert_eq!(
            visible_items(
                &report,
                ItemKindFilter::All,
                "",
                Some(&GroupSel::Unassigned("c1".to_owned()))
            )
            .len(),
            1
        );
        assert_eq!(
            visible_items(
                &report,
                ItemKindFilter::All,
                "",
                Some(&GroupSel::Holding("h001".to_owned()))
            )
            .len(),
            2
        );
    }

    #[test]
    fn http_port_builds_exact_urls_and_rejects_bad_month() {
        let rec = Rec {
            body: holding_body(),
            status: 200,
            seen: std::sync::Mutex::new(Vec::new()),
        };
        let port = HttpUsagePort::new("https://acme.example", "acme", vec![], rec);
        let report = block_on(port.usage("2026-09")).expect("usage");
        assert_eq!(report.scope, UsageScope::Holding);
        let bad = block_on(port.usage("2026-9"));
        assert_eq!(
            bad,
            Err(ItError::Invalid("choose a month in YYYY-MM format".into()))
        );
        let seen = port.transport.seen.lock().expect("seen");
        assert_eq!(seen.len(), 1);
        assert_eq!(
            seen[0],
            "https://acme.example/api/v1/holdings/acme/usage?month=2026-09"
        );
    }

    #[test]
    fn http_port_builds_platform_url_with_holding_selection() {
        let rec = Rec {
            body: platform_body(),
            status: 200,
            seen: std::sync::Mutex::new(Vec::new()),
        };
        let port = HttpUsagePort::new("https://admin.example", "", vec![], rec);
        let report = block_on(port.platform_usage("2026-09", Some("h001"))).expect("platform");
        assert_eq!(report.scope, UsageScope::Platform);
        let seen = port.transport.seen.lock().expect("seen");
        assert_eq!(seen.len(), 1);
        assert_eq!(
            seen[0],
            "https://admin.example/api/v1/platform/billing/usage?month=2026-09&holdingId=h001"
        );
    }
}
