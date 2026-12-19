//! Owner-local router for the two retained Commercial usage report reads:
//! `GET /api/v1/holdings/{holding_slug}/usage` and
//! `GET /api/v1/platform/billing/usage`.
//!
//! Payloads mirror the retained TypeScript handlers exactly:
//! - Platform: `readPlatformUsageProjection` over the control-DB projection
//!   (snapshot headers, meter rows, current-month headers and the control
//!   seat summaries), with the route's `h003` exclusion, `accounts` list and
//!   `unavailable` holdings. Items are grouped as the TS application groups
//!   them (AI by source key, storage by holding/company/branch/funding/
//!   pricing) and carry only the fields that application emits.
//! - Holding: `readHoldingUsage` over live Holding facts (organization
//!   nodes, AI rows, stored originals, unreconciled count, reconciliation
//!   readiness, monthly seat summary, active seat snapshot), assembled with
//!   the retained application semantics (coverage derivation, storage daily
//!   averages, cost status, sha256 cost-evidence keys, sorting), then the
//!   route's owner/branch visibility transform: branch managers lose
//!   `sandboxStoragePreview`, `seatUsage`, `meterCoverage.seat` and the
//!   storage daily average, and their items are reduced to the route's
//!   field subset. Branch facts are read with the actor's branch only.
//!   `PgHoldingUsageRead` executes the retained owner statements on the
//!   holding and control pools; the lane-37 seat-history (permission
//!   projection) read stays behind the `SeatHistoryRead` port and, as in
//!   the TS application, its derived meter is computed for a closed past
//!   month even though the route discards it — a failed history or cutoff
//!   read fails the whole report.
//!
//! The platform route enforces its `x-erpx-platform-role` gate in-router
//! (`platform_admin`/`platform_auditor`, mirroring the retained TS route);
//! `billing.usage.read` and owner vs branch assignment stay a composition
//! responsibility, as in sibling Commercial readers. This router binds exact registered Host+Holding targets and
//! requires the verified actor headers the gateway forwards:
//! `x-erpx-context-holding` repeating the target Holding id,
//! `x-erpx-context-scope` (`holding`|`branch`) and, for branch scope,
//! `x-erpx-context-branch`. Month resolution mirrors `resolveUsageMonth`:
//! absent means the clock's current Bangkok month, otherwise a valid
//! `YYYY-MM` not after it (`INVALID_MONTH`, 422); the holding window end is
//! clamped to `now+1` exactly as the TS application clamps it. Neither
//! payload carries a destination (`*Href`) field, so the handlers'
//! `canonicalDestinationLinks` pass is a no-op on these shapes. Both
//! responses carry `Cache-Control: private, no-store`.

use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, routing::get,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sha2::{Digest, Sha256};
use sqlx::Row;

use crate::adapters::native_lane_37::application::SeatHistoryRead;
use crate::adapters::native_lane_37::domain::{
    CurrentSnapshotFact, MeterRowFact, SQL_PROJECTION_CURRENT_PG, SQL_PROJECTION_METERS_PG,
    SQL_PROJECTION_SNAPSHOTS_PG, SQL_SEAT_SUMMARY_ROWS_PG, SQL_SEAT_SUMMARY_SNAPSHOT_PG,
    SeatSnapshotFact, SeatSummaryRowFact, SnapshotHeaderFact, derive_holding_seat_intervals,
    valid_id, valid_month, valid_slug,
};
use crate::adapters::native_lane_37::postgres::PgSeatHistoryRead;

const CONTEXT_HOLDING: HeaderName = HeaderName::from_static("x-erpx-context-holding");
const CONTEXT_SCOPE: HeaderName = HeaderName::from_static("x-erpx-context-scope");
const CONTEXT_BRANCH: HeaderName = HeaderName::from_static("x-erpx-context-branch");
const PLATFORM_ROLE: HeaderName = HeaderName::from_static("x-erpx-platform-role");

/// Holding-filtered projection statements: the lane 37 month statements with
/// one additional exact Holding bind, keeping column order byte-identical.
pub const SQL_SNAPSHOTS_BY_HOLDING_PG: &str = concat!(
    "SELECT holding_id,ai_coverage,storage_coverage,seat_coverage,seat_source_count,unreconciled_originals,\n",
    "      active_seat_count,active_seat_observed_at\n",
    "      FROM billing_usage_snapshots WHERE month=$1 AND holding_id=$2"
);
pub const SQL_METERS_BY_HOLDING_PG: &str = concat!(
    "SELECT holding_id,month,source_key,company_id,company_name,branch_id,branch_name,\n",
    "      meter_kind,funding_source,pricing_status,quantity,input_tokens,output_tokens,\n",
    "      average_daily_bytes,active_at_period_end,request_status,gateway_status,provider,model,\n",
    "      units_json::text units_json,cost_status,verified_cost_satang,cost_evidence_key,\n",
    "      cost_reconciled_at,active_from,active_until,byte_milliseconds::text byte_milliseconds\n",
    "      FROM billing_usage_meters WHERE month=$1 AND holding_id=$2"
);
pub const SQL_CURRENT_BY_HOLDING_PG: &str = concat!(
    "SELECT holding_id,active_seat_count,active_seat_observed_at\n",
    "      FROM billing_usage_snapshots WHERE month=$1 AND holding_id=$2"
);

pub type UsageReportFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// One active Holding binding, as `activeHoldingBindings` projects it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UsageBinding {
    pub id: String,
    pub slug: String,
    pub display_name: String,
}

/// One organization node fact (`UsageNode` in the TS domain).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UsageNodeFact {
    pub id: String,
    pub display_name: String,
}

/// One live AI usage row (`AiRow` in the TS holding-usage domain).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AiUsageFact {
    pub id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub model: String,
    pub feature: String,
    pub status: Option<String>,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub funding_source: String,
    pub created_at: i64,
    pub gateway_status: Option<String>,
    pub provider: Option<String>,
    pub gateway_model: Option<String>,
    pub units_json: Option<String>,
    pub provider_statement_id: Option<String>,
    pub verified_cost_satang: Option<i64>,
    pub verified_at: Option<i64>,
    pub reconciled_at: Option<i64>,
}

/// One live stored-original row (`StorageRow` in the TS domain).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StorageRowFact {
    pub id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub bytes: i64,
    pub created_at: i64,
    pub destroyed_at: Option<i64>,
}

/// Live Holding facts plus the seat reads the route payload exposes. The
/// TS application also derives a seat meter, but the holding route discards
/// it, so this reader does not carry it.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HoldingUsageData {
    pub nodes: Vec<UsageNodeFact>,
    pub ai: Vec<AiUsageFact>,
    pub storage: Vec<StorageRowFact>,
    pub unreconciled_count: Option<i64>,
    pub reconciliation_ready: Option<bool>,
    pub monthly_seats: MonthlySeatSummary,
    pub active_seats: ActiveSeatSnapshot,
}

/// Composition injects the live Holding fact reader; `PgHoldingUsageRead`
/// is the owner Postgres implementation over the holding and control
/// pools. The window is the TS-clamped `[start, end)` already resolved by
/// the router.
pub trait HoldingUsageRead: Send + Sync {
    fn usage<'a>(
        &'a self,
        binding: &'a UsageBinding,
        month: &'a str,
        start: i64,
        end: i64,
        branch_id: Option<&'a str>,
    ) -> UsageReportFuture<'a, HoldingUsageData>;
}

/// Control-DB projection facts for one month, plus the per-Holding monthly
/// seat summaries the platform application reads through its repository.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PlatformProjectionData {
    pub snapshots: Vec<SnapshotHeaderFact>,
    pub meters: Vec<MeterRowFact>,
    pub current_snapshots: Vec<CurrentSnapshotFact>,
    pub seat_summaries: BTreeMap<String, MonthlySeatSummary>,
}

/// Composition injects the control projection reader. `holding_id: Some`
/// is the route's `holdingId` selection; `None` reads the whole month.
pub trait PlatformUsageRead: Send + Sync {
    fn projection<'a>(
        &'a self,
        month: &'a str,
        current_month: &'a str,
        holding_id: Option<&'a str>,
    ) -> UsageReportFuture<'a, PlatformProjectionData>;
}

/// Monthly seat summary, mirroring the TS `MonthlySeatSummary` union.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MonthlySeatSummary {
    pub measured: bool,
    pub distinct_users: Option<i64>,
    pub active_seat_milliseconds: Option<i64>,
}

impl MonthlySeatSummary {
    pub fn unavailable() -> Self {
        Self::default()
    }
    fn measured(distinct_users: i64, active_seat_milliseconds: i64) -> Self {
        Self {
            measured: true,
            distinct_users: Some(distinct_users),
            active_seat_milliseconds: Some(active_seat_milliseconds),
        }
    }
    fn to_json(self) -> serde_json::Value {
        if self.measured {
            serde_json::json!({
                "status": "measured",
                "distinctUsers": self.distinct_users,
                "activeSeatMilliseconds": self.active_seat_milliseconds,
            })
        } else {
            serde_json::json!({
                "status": "unavailable",
                "distinctUsers": serde_json::Value::Null,
                "activeSeatMilliseconds": serde_json::Value::Null,
            })
        }
    }
}

/// Active seat snapshot, mirroring the TS `ActiveSeatSnapshot` union.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ActiveSeatSnapshot {
    pub measured: bool,
    pub count: Option<i64>,
    pub as_of: Option<i64>,
}

impl ActiveSeatSnapshot {
    pub fn unavailable() -> Self {
        Self::default()
    }
    pub fn measured(count: i64, as_of: i64) -> Self {
        Self {
            measured: true,
            count: Some(count),
            as_of: Some(as_of),
        }
    }
    fn to_json(self) -> serde_json::Value {
        if self.measured {
            serde_json::json!({"status": "measured", "count": self.count, "asOf": self.as_of})
        } else {
            serde_json::json!({
                "status": "unavailable",
                "count": serde_json::Value::Null,
                "asOf": serde_json::Value::Null,
            })
        }
    }
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "USAGE_REPORT_UNAVAILABLE",
        "The native Commercial usage report is unavailable.",
    )
}

fn invalid_month() -> BusinessError {
    BusinessError::invalid(
        "INVALID_MONTH",
        "Choose this month or an earlier month in YYYY-MM format.",
    )
}

fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

fn request_invalid() -> BusinessError {
    invalid(
        "USAGE_REPORT_REQUEST_INVALID",
        "Use one bounded Commercial usage report read.",
    )
}

fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FORBIDDEN",
        "Platform billing permission required.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "USAGE_REPORT_CONFIG_INVALID",
        "Use exact distinct registered Holding and platform targets.",
    )
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn customer_holding_missing() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Customer Holding not found.",
    )
}

// -- Bangkok month arithmetic (billingMonth / monthBounds in TS) ------------

const DAY_MS: i64 = 86_400_000;
const ZONE_MS: i64 = 7 * 3_600_000;

/// Days from the civil epoch (1970-01-01), Howard Hinnant's algorithm.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(days: i64) -> (i64, i64) {
    let days = days + 719_468;
    let era = if days >= 0 { days } else { days - 146_096 } / 146_097;
    let doe = days - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (if month <= 2 { year + 1 } else { year }, month)
}

/// `billingMonth(now)`: the Bangkok `YYYY-MM` containing `now_ms`.
pub fn billing_month(now_ms: i64) -> String {
    let (year, month) = civil_from_days((now_ms + ZONE_MS).div_euclid(DAY_MS));
    format!("{year:04}-{month:02}")
}

/// `monthBounds(month)`: Bangkok `[start, end)` epoch milliseconds.
pub fn month_bounds(month: &str) -> Result<(i64, i64), BusinessError> {
    if !valid_month(month) {
        return Err(invalid_month());
    }
    let year: i64 = month[..4].parse().map_err(|_| invalid_month())?;
    let mon: i64 = month[5..7].parse().map_err(|_| invalid_month())?;
    let (next_year, next_mon) = if mon == 12 {
        (year + 1, 1)
    } else {
        (year, mon + 1)
    };
    Ok((
        days_from_civil(year, mon, 1) * DAY_MS - ZONE_MS,
        days_from_civil(next_year, next_mon, 1) * DAY_MS - ZONE_MS,
    ))
}

/// Resolve the report month against the clock's current month.
pub fn resolve_month(value: Option<&str>, current_month: &str) -> Result<String, BusinessError> {
    debug_assert!(valid_month(current_month));
    let month = value.unwrap_or(current_month);
    if !valid_month(month) || month > current_month {
        return Err(invalid_month());
    }
    Ok(month.to_owned())
}

/// `resolveUsageMonth` window: month bounds with the end clamped to `now+1`.
pub fn usage_window(month: &str, now_ms: i64) -> Result<(i64, i64), BusinessError> {
    let (start, end) = month_bounds(month)?;
    let end = end.min(now_ms + 1);
    if end <= start {
        return Err(invalid_month());
    }
    Ok((start, end))
}

fn sha256_hex(value: &str) -> String {
    hex::encode(Sha256::digest(value.as_bytes()))
}

// -- Sandbox storage preview (billing-pricing hypothesis 2026-09-v1) --------

const SANDBOX_EFFECTIVE_MONTH: &str = "2026-09";
const SANDBOX_INCLUDED_BYTES: i128 = 20_000_000_000;
const SANDBOX_SATANG_PER_GB: i128 = 500;
const GB_BYTES: i128 = 1_000_000_000;

/// `sandboxPricingForMonth`: the latest hypothesis effective at `month`.
fn sandbox_pricing_applies(month: &str) -> bool {
    month >= SANDBOX_EFFECTIVE_MONTH
}

/// `previewSandboxStorage` for a known average: returns
/// `(status, amountSatang)`; the TS status is always `estimated` here.
fn sandbox_preview(average_daily_bytes: i64) -> (&'static str, Option<i64>) {
    let excess = (average_daily_bytes as i128 - SANDBOX_INCLUDED_BYTES).max(0);
    let amount = (excess * SANDBOX_SATANG_PER_GB + GB_BYTES / 2) / GB_BYTES;
    let amount = amount.min(i64::MAX as i128);
    ("estimated", Some(amount as i64))
}

fn sandbox_json(month: &str, applies: bool, average_daily_bytes: i64) -> serde_json::Value {
    if sandbox_pricing_applies(month) && applies {
        let (status, amount) = sandbox_preview(average_daily_bytes);
        serde_json::json!({"status": status, "amountSatang": amount})
    } else {
        serde_json::json!({"status": "unpriced", "amountSatang": serde_json::Value::Null})
    }
}

// -- Seat summary derivation (summarizeControlSeats / canonicalSeatIntervals) -

fn canonical_intervals(intervals: &[[i64; 2]]) -> Vec<[i64; 2]> {
    let mut sorted: Vec<[i64; 2]> = intervals
        .iter()
        .filter(|[start, end]| start < end)
        .copied()
        .collect();
    sorted.sort_unstable();
    let mut result: Vec<[i64; 2]> = Vec::new();
    for interval in sorted {
        let merged = match result.last_mut() {
            Some(prior) if interval[0] <= prior[1] => {
                prior[1] = prior[1].max(interval[1]);
                true
            }
            _ => false,
        };
        if merged {
            continue;
        }
        result.push(interval);
    }
    result
}

const MAX_SAFE_INTEGER: i128 = 9_007_199_254_740_991;

/// Mirror `summarizeControlSeats`: only a measured header whose rows match
/// the header count/id and carry canonical in-month intervals summarizes.
pub fn summarize_seats(
    month: &str,
    snapshot: &SeatSnapshotFact,
    rows: &[SeatSummaryRowFact],
) -> MonthlySeatSummary {
    let unavailable = MonthlySeatSummary::unavailable;
    if snapshot.seat_coverage != "measured" {
        return unavailable();
    }
    if snapshot.seat_source_count < 0
        || rows.len() as i64 != snapshot.seat_source_count
        || rows
            .iter()
            .any(|row| row.snapshot_id != snapshot.snapshot_id)
    {
        return unavailable();
    }
    let Ok((start, end)) = month_bounds(month) else {
        return unavailable();
    };
    let mut milliseconds: i128 = 0;
    for row in rows {
        let Ok(intervals) = serde_json::from_str::<Vec<[i64; 2]>>(&row.intervals_json) else {
            return unavailable();
        };
        if intervals.is_empty()
            || intervals
                .iter()
                .any(|[from, until]| *from < start || *until > end || from >= until)
            || canonical_intervals(&intervals) != intervals
        {
            return unavailable();
        }
        for [from, until] in intervals {
            milliseconds += (until - from) as i128;
        }
    }
    if milliseconds > MAX_SAFE_INTEGER {
        return unavailable();
    }
    MonthlySeatSummary::measured(rows.len() as i64, milliseconds as i64)
}

// -- Usage metrics aggregation (addMeter / addUsageItem) ----------------------

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct Metrics {
    ai_requests: i64,
    ai_input_tokens: i64,
    ai_output_tokens: i64,
    storage_bytes: i64,
    storage_file_count: i64,
    storage_average_daily_bytes: i64,
}

impl Metrics {
    fn add_ai(&mut self, input_tokens: i64, output_tokens: i64) {
        self.ai_requests = self.ai_requests.saturating_add(1);
        self.ai_input_tokens = self.ai_input_tokens.saturating_add(input_tokens);
        self.ai_output_tokens = self.ai_output_tokens.saturating_add(output_tokens);
    }

    fn add_storage(&mut self, bytes: i64, active_at_period_end: bool, average_daily_bytes: i64) {
        if active_at_period_end {
            self.storage_bytes = self.storage_bytes.saturating_add(bytes);
            self.storage_file_count = self.storage_file_count.saturating_add(1);
        }
        self.storage_average_daily_bytes = self
            .storage_average_daily_bytes
            .saturating_add(average_daily_bytes);
    }

    fn add_meter(&mut self, row: &MeterRowFact) {
        if row.meter_kind == "ai" {
            self.add_ai(row.input_tokens, row.output_tokens);
        } else {
            self.add_storage(
                row.quantity,
                row.active_at_period_end,
                row.average_daily_bytes,
            );
        }
    }

    fn to_json(self) -> serde_json::Value {
        serde_json::json!({
            "ai": {
                "requests": self.ai_requests,
                "inputTokens": self.ai_input_tokens,
                "outputTokens": self.ai_output_tokens,
            },
            "storage": {
                "bytes": self.storage_bytes,
                "fileCount": self.storage_file_count,
                "averageDailyBytes": self.storage_average_daily_bytes,
            },
        })
    }

    /// The branch-manager route view of a metrics block (`usageOnly`).
    fn usage_only_json(self) -> serde_json::Value {
        serde_json::json!({
            "ai": {
                "requests": self.ai_requests,
                "inputTokens": self.ai_input_tokens,
                "outputTokens": self.ai_output_tokens,
            },
            "storage": {
                "bytes": self.storage_bytes,
                "fileCount": self.storage_file_count,
            },
        })
    }

    fn render(self, owner: bool) -> serde_json::Value {
        if owner {
            self.to_json()
        } else {
            self.usage_only_json()
        }
    }
}

// -- Control-DB projection reader ---------------------------------------------

fn text(row: &sqlx::postgres::PgRow, column: &str) -> Result<String, BusinessError> {
    row.try_get::<String, _>(column).map_err(|_| unavailable())
}
fn optional_text(
    row: &sqlx::postgres::PgRow,
    column: &str,
) -> Result<Option<String>, BusinessError> {
    row.try_get::<Option<String>, _>(column)
        .map_err(|_| unavailable())
}
fn integer(row: &sqlx::postgres::PgRow, column: &str) -> Result<i64, BusinessError> {
    // Control snapshot counters are INT4 while meter quantities are INT8;
    // sqlx refuses an i64 decode of an INT4 column, so widen INT4 on miss.
    match row.try_get::<i64, _>(column) {
        Ok(value) => Ok(value),
        Err(_) => row
            .try_get::<i32, _>(column)
            .map(i64::from)
            .map_err(|_| unavailable()),
    }
}
fn optional_integer(
    row: &sqlx::postgres::PgRow,
    column: &str,
) -> Result<Option<i64>, BusinessError> {
    match row.try_get::<Option<i64>, _>(column) {
        Ok(value) => Ok(value),
        Err(_) => row
            .try_get::<Option<i32>, _>(column)
            .map(|value| value.map(i64::from))
            .map_err(|_| unavailable()),
    }
}

fn snapshot(row: &sqlx::postgres::PgRow) -> Result<SnapshotHeaderFact, BusinessError> {
    Ok(SnapshotHeaderFact {
        holding_id: text(row, "holding_id")?,
        ai_coverage: text(row, "ai_coverage")?,
        storage_coverage: text(row, "storage_coverage")?,
        seat_coverage: text(row, "seat_coverage")?,
        seat_source_count: integer(row, "seat_source_count")?,
        unreconciled_originals: integer(row, "unreconciled_originals")?,
        active_seat_count: optional_integer(row, "active_seat_count")?,
        active_seat_observed_at: optional_integer(row, "active_seat_observed_at")?,
    })
}

fn meter(row: &sqlx::postgres::PgRow) -> Result<MeterRowFact, BusinessError> {
    Ok(MeterRowFact {
        holding_id: text(row, "holding_id")?,
        month: text(row, "month")?,
        source_key: text(row, "source_key")?,
        company_id: text(row, "company_id")?,
        company_name: text(row, "company_name")?,
        branch_id: optional_text(row, "branch_id")?,
        branch_name: optional_text(row, "branch_name")?,
        meter_kind: text(row, "meter_kind")?,
        funding_source: text(row, "funding_source")?,
        pricing_status: text(row, "pricing_status")?,
        quantity: integer(row, "quantity")?,
        input_tokens: integer(row, "input_tokens")?,
        output_tokens: integer(row, "output_tokens")?,
        average_daily_bytes: integer(row, "average_daily_bytes")?,
        active_at_period_end: row
            .try_get::<bool, _>("active_at_period_end")
            .map_err(|_| unavailable())?,
        request_status: optional_text(row, "request_status")?,
        gateway_status: optional_text(row, "gateway_status")?,
        provider: optional_text(row, "provider")?,
        model: optional_text(row, "model")?,
        units_json: optional_text(row, "units_json")?,
        cost_status: text(row, "cost_status")?,
        verified_cost_satang: optional_integer(row, "verified_cost_satang")?,
        cost_evidence_key: optional_text(row, "cost_evidence_key")?,
        cost_reconciled_at: optional_integer(row, "cost_reconciled_at")?,
        active_from: optional_integer(row, "active_from")?,
        active_until: optional_integer(row, "active_until")?,
        byte_milliseconds: optional_text(row, "byte_milliseconds")?,
    })
}

/// Owner Postgres platform reader over the injected control pool: the
/// month snapshots/meters, the current-month headers, and one seat-summary
/// pair per snapshot Holding (the TS `seatSummary(holdingId, month)` read).
pub struct PgPlatformUsageRead {
    pool: DatabasePool,
}

impl PgPlatformUsageRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl PlatformUsageRead for PgPlatformUsageRead {
    fn projection<'a>(
        &'a self,
        month: &'a str,
        current_month: &'a str,
        holding_id: Option<&'a str>,
    ) -> UsageReportFuture<'a, PlatformProjectionData> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let month = month.to_owned();
        let current_month = current_month.to_owned();
        let holding_id = holding_id.map(str::to_owned);
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let month = month.clone();
                let current_month = current_month.clone();
                let holding_id = holding_id.clone();
                Box::pin(async move {
                    let by_holding = holding_id.is_some();
                    let snapshots_sql = if by_holding {
                        SQL_SNAPSHOTS_BY_HOLDING_PG
                    } else {
                        SQL_PROJECTION_SNAPSHOTS_PG
                    };
                    let meters_sql = if by_holding {
                        SQL_METERS_BY_HOLDING_PG
                    } else {
                        SQL_PROJECTION_METERS_PG
                    };
                    let current_sql = if by_holding {
                        SQL_CURRENT_BY_HOLDING_PG
                    } else {
                        SQL_PROJECTION_CURRENT_PG
                    };
                    let mut snapshots_query = sqlx::query(snapshots_sql).bind(&month);
                    let mut meters_query = sqlx::query(meters_sql).bind(&month);
                    let mut current_query = sqlx::query(current_sql).bind(&current_month);
                    if let Some(holding) = holding_id.as_deref() {
                        snapshots_query = snapshots_query.bind(holding);
                        meters_query = meters_query.bind(holding);
                        current_query = current_query.bind(holding);
                    }
                    let snapshots = snapshots_query
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?
                        .iter()
                        .map(snapshot)
                        .collect::<Result<Vec<_>, BusinessError>>()?;
                    let meters = meters_query
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?
                        .iter()
                        .map(meter)
                        .collect::<Result<Vec<_>, BusinessError>>()?;
                    let current_snapshots = current_query
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?
                        .into_iter()
                        .map(|row| {
                            Ok(CurrentSnapshotFact {
                                holding_id: text(&row, "holding_id")?,
                                active_seat_count: optional_integer(&row, "active_seat_count")?,
                                active_seat_observed_at: optional_integer(
                                    &row,
                                    "active_seat_observed_at",
                                )?,
                            })
                        })
                        .collect::<Result<Vec<_>, BusinessError>>()?;
                    let mut seat_summaries = BTreeMap::new();
                    for header in &snapshots {
                        // The TS application only asks for the summary when a
                        // header exists; an unmeasured header never reads rows.
                        if header.seat_coverage != "measured" {
                            seat_summaries.insert(
                                header.holding_id.clone(),
                                MonthlySeatSummary::unavailable(),
                            );
                            continue;
                        }
                        let snapshot_row = sqlx::query(SQL_SEAT_SUMMARY_SNAPSHOT_PG)
                            .bind(&header.holding_id)
                            .bind(&month)
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?;
                        let summary = match snapshot_row {
                            Some(row) => {
                                let seat_snapshot = SeatSnapshotFact {
                                    snapshot_id: text(&row, "snapshot_id")?,
                                    seat_coverage: text(&row, "seat_coverage")?,
                                    seat_source_count: integer(&row, "seat_source_count")?,
                                };
                                let rows = sqlx::query(SQL_SEAT_SUMMARY_ROWS_PG)
                                    .bind(&header.holding_id)
                                    .bind(&month)
                                    .fetch_all(&mut *connection)
                                    .await
                                    .map_err(|_| unavailable())?
                                    .iter()
                                    .map(|row| {
                                        Ok(SeatSummaryRowFact {
                                            intervals_json: text(row, "intervals_json")?,
                                            snapshot_id: text(row, "snapshot_id")?,
                                        })
                                    })
                                    .collect::<Result<Vec<_>, BusinessError>>()?;
                                summarize_seats(&month, &seat_snapshot, &rows)
                            }
                            None => MonthlySeatSummary::unavailable(),
                        };
                        seat_summaries.insert(header.holding_id.clone(), summary);
                    }
                    Ok(PlatformProjectionData {
                        snapshots,
                        meters,
                        current_snapshots,
                        seat_summaries,
                    })
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
        })
    }
}

// -- Holding Postgres reader (the readHoldingUsage repository) --------------
//
// Statement texts are byte-identical to the retained owner statements; only
// `?` becomes `$n` for sqlx, in textual bind order:
// - nodes: organization `org_read_system_commercial_usage_nodes` (unbound);
// - AI: agent `ag_rd_commercial_ai_usage`, binds
//   `[start, end, holdingId, branchId, branchId]`;
// - storage trio: files lane-21 `*_PG_SQL` texts (stored binds
//   `[end, start, branchId, branchId]`, unreconciled `[end, branchId,
//   branchId]`, reconciliation unbound; a missing reconciliation row reads
//   `ready=false`, exactly as the files PG reader projects it);
// - cutoff: people-payroll `people_payroll_rd_commercial_seat_cutoff_dependency`,
//   binds `[end, start, start]` over the unclamped month bounds;
// - active seats: identity `pc_commercial_seat_candidates` binds
//   `[asOf, asOf]` on the holding pool and `pc_commercial_seat_accounts_json`
//   binds one JSON id list (500 per TS chunk) on the control pool.

pub const SQL_USAGE_NODES_PG: &str = "SELECT id,kind,display_name,company_id FROM organization_nodes WHERE kind IN ('company','branch')";
pub const SQL_AI_USAGE_PG: &str = "SELECT COALESCE(g.id,a.id) id,COALESCE(g.company_id,a.company_id) company_id,\n        CASE WHEN g.id IS NOT NULL THEN g.branch_id ELSE a.branch_id END branch_id,COALESCE(g.model,a.model) model,\n        COALESCE(g.feature,a.feature) feature,a.status,\n        COALESCE(g.input_tokens,a.input_tokens,0) input_tokens,\n        COALESCE(g.output_tokens,a.output_tokens,0) output_tokens,\n        CASE WHEN g.id IS NULL THEN COALESCE(a.funding_source,'unknown')\n             WHEN a.id IS NULL THEN g.funding_source\n             WHEN a.branch_id IS DISTINCT FROM g.branch_id\n               OR a.model IS DISTINCT FROM g.model\n               OR a.feature IS DISTINCT FROM g.feature THEN 'unknown'\n             WHEN a.funding_source=g.funding_source THEN g.funding_source\n             ELSE 'unknown' END funding_source,\n        COALESCE(g.created_at,a.created_at) created_at,\n        g.status gateway_status,g.provider,g.model gateway_model,g.units_json::text units_json,\n        e.provider_statement_id,e.thb_satang verified_cost_satang,e.verified_at,e.reconciled_at\n      FROM ai_gateway_requests g\n      FULL OUTER JOIN ai_provider_usage a ON a.id=g.usage_id AND a.company_id=g.company_id\n      LEFT JOIN ai_provider_cost_evidence e ON e.request_id=g.id\n      WHERE COALESCE(g.created_at,a.created_at)>=$1 AND COALESCE(g.created_at,a.created_at)<$2\n        AND (g.holding_id IS NULL OR g.holding_id=$3)\n        AND ($4::text IS NULL OR (CASE WHEN g.id IS NOT NULL THEN g.branch_id ELSE a.branch_id END)=$5)\n      ORDER BY COALESCE(g.created_at,a.created_at) DESC,COALESCE(g.id,a.id) DESC";
pub const SQL_STORED_ORIGINALS_PG: &str = "SELECT l.id,l.company_id,s.branch_id,l.bytes,l.created_at,l.destroyed_at\n      FROM attachment_storage_ledger l\n      JOIN attachments a ON a.id=l.attachment_id\n      LEFT JOIN upload_intents u ON u.id=a.upload_id\n      LEFT JOIN attachment_sets s ON s.id=u.attachment_set_id AND s.company_id=l.company_id\n      WHERE l.variant='original' AND l.state IN ('stored','destroyed')\n        AND l.created_at<$1 AND (l.destroyed_at IS NULL OR l.destroyed_at>$2)\n        AND ($3::text IS NULL OR s.branch_id=$4)\n      ORDER BY l.created_at DESC,l.id DESC";
pub const SQL_UNRECONCILED_ORIGINALS_PG: &str = "SELECT COUNT(*)::int AS count FROM attachments a\n      LEFT JOIN upload_intents u ON u.id=a.upload_id\n      LEFT JOIN attachment_sets s ON s.id=u.attachment_set_id AND s.company_id=a.company_id\n      WHERE a.source_state<>'destroyed' AND a.created_at<$1\n        AND NOT EXISTS(SELECT 1 FROM attachment_storage_ledger l WHERE l.attachment_id=a.id AND l.variant='original')\n        AND ($2::text IS NULL OR s.branch_id=$3)";
pub const SQL_RECONCILIATION_PG: &str =
    "SELECT ready FROM attachment_reconciliation_runs ORDER BY created_at DESC LIMIT 1";
pub const SQL_SEAT_CUTOFF_DEPENDENCY_PG: &str = "SELECT EXISTS(SELECT 1 FROM people_access_cutoffs\n      WHERE effective_at<$1 AND (restored_at IS NULL OR restored_at>$2)\n        AND (cancelled_at IS NULL OR cancelled_at>$3)) dependency";
pub const SQL_SEAT_CANDIDATES_PG: &str = "SELECT DISTINCT a.user_id FROM assignments a JOIN iam_roles r ON r.id=a.role AND r.company_id IN ('*',a.company_id) AND r.status='active' JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE a.scope_kind IN ('holding','branch','department') AND a.user_id !~* '^(system:|service:|platform:|bot:)' AND jsonb_array_length(v.permissions_json)>0 AND iam_assignment_active(a.id,$1) AND iam_principal_active(a.user_id,a.company_id,$2)";
pub const SQL_SEAT_ACCOUNTS_JSON_PG: &str = "SELECT u.id user_id,p.status,\n      EXISTS(SELECT 1 FROM platform_assignments x WHERE x.user_id=u.id) platform_identity\n      FROM \"user\" u LEFT JOIN principals p ON p.user_id=u.id\n      WHERE u.id IN (SELECT jsonb_array_elements_text($1::jsonb))";

fn pg_unit_error(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// One control-DB seat account fact (`SeatControlAccount` in TS).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SeatAccountFact {
    pub status: Option<String>,
    pub platform_identity: bool,
}

/// Mirror `createSeatMeterApplication.readActiveHoldingSeatCount`: no
/// candidates measure zero without an account read; any returned row with
/// a null status blocks the snapshot; otherwise count active
/// non-platform identities across the 500-id account pages. Candidate ids
/// with no account row contribute nothing, exactly as the TS loop does.
pub fn summarize_active_seats(
    as_of: i64,
    candidate_count: usize,
    pages: &[Vec<SeatAccountFact>],
) -> ActiveSeatSnapshot {
    if candidate_count == 0 {
        return ActiveSeatSnapshot::measured(0, as_of);
    }
    let mut count: i64 = 0;
    for page in pages {
        for row in page {
            if row.status.is_none() {
                return ActiveSeatSnapshot::unavailable();
            }
            if row.status.as_deref() == Some("active") && !row.platform_identity {
                count += 1;
            }
        }
    }
    ActiveSeatSnapshot::measured(count, as_of)
}

/// Owner Postgres holding reader: the retained `readHoldingUsage`
/// repository over the injected holding and control pools. Facts run on
/// the holding pool in the TS `Promise.all` set (nodes, AI, stored
/// originals, unreconciled count, reconciliation); the monthly seat
/// summary and account pages run on the control pool; active candidates
/// run on the holding pool. The seat-history permission projection rides
/// the injected `SeatHistoryRead` port (the pool-backed lane-37 reader by
/// default), behind the people-payroll cutoff read. Reads are sequential
/// where TS is concurrent; a failure anywhere fails the whole report,
/// exactly as the TS `Promise.all` rejects.
pub struct PgHoldingUsageRead {
    holding_pool: DatabasePool,
    control_pool: DatabasePool,
    seat_history: Arc<dyn SeatHistoryRead>,
}

impl PgHoldingUsageRead {
    pub fn new(holding_pool: DatabasePool, control_pool: DatabasePool) -> Self {
        let seat_history: Arc<dyn SeatHistoryRead> =
            Arc::new(PgSeatHistoryRead::new(holding_pool.clone()));
        Self {
            holding_pool,
            control_pool,
            seat_history,
        }
    }

    pub fn with_seat_history(
        holding_pool: DatabasePool,
        control_pool: DatabasePool,
        seat_history: Arc<dyn SeatHistoryRead>,
    ) -> Self {
        Self {
            holding_pool,
            control_pool,
            seat_history,
        }
    }
}

impl HoldingUsageRead for PgHoldingUsageRead {
    fn usage<'a>(
        &'a self,
        binding: &'a UsageBinding,
        month: &'a str,
        start: i64,
        end: i64,
        branch_id: Option<&'a str>,
    ) -> UsageReportFuture<'a, HoldingUsageData> {
        let holding_pool = self.holding_pool.clone();
        let control_pool = self.control_pool.clone();
        let seat_history = self.seat_history.clone();
        let binding = binding.clone();
        let month = month.to_owned();
        let branch_id = branch_id.map(str::to_owned);
        Box::pin(async move {
            let now_ms = system_now_ms();
            // Live facts on the holding pool (repository `facts`).
            let facts = {
                let unit = PgUnitOfWork::new(holding_pool.clone());
                let holding_id = binding.id.clone();
                let branch = branch_id.clone();
                unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let holding_id = holding_id.clone();
                    let branch = branch.clone();
                    Box::pin(async move {
                        let nodes = sqlx::query(SQL_USAGE_NODES_PG)
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?
                            .iter()
                            .map(|row| {
                                Ok(UsageNodeFact {
                                    id: text(row, "id")?,
                                    display_name: text(row, "display_name")?,
                                })
                            })
                            .collect::<Result<Vec<_>, BusinessError>>()?;
                        let ai = sqlx::query(SQL_AI_USAGE_PG)
                            .bind(start)
                            .bind(end)
                            .bind(&holding_id)
                            .bind(branch.as_deref())
                            .bind(branch.as_deref())
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?
                            .iter()
                            .map(|row| {
                                Ok(AiUsageFact {
                                    id: text(row, "id")?,
                                    company_id: text(row, "company_id")?,
                                    branch_id: optional_text(row, "branch_id")?,
                                    model: text(row, "model")?,
                                    feature: text(row, "feature")?,
                                    status: optional_text(row, "status")?,
                                    input_tokens: integer(row, "input_tokens")?,
                                    output_tokens: integer(row, "output_tokens")?,
                                    funding_source: text(row, "funding_source")?,
                                    created_at: integer(row, "created_at")?,
                                    gateway_status: optional_text(row, "gateway_status")?,
                                    provider: optional_text(row, "provider")?,
                                    gateway_model: optional_text(row, "gateway_model")?,
                                    units_json: optional_text(row, "units_json")?,
                                    provider_statement_id: optional_text(
                                        row,
                                        "provider_statement_id",
                                    )?,
                                    verified_cost_satang: optional_integer(
                                        row,
                                        "verified_cost_satang",
                                    )?,
                                    verified_at: optional_integer(row, "verified_at")?,
                                    reconciled_at: optional_integer(row, "reconciled_at")?,
                                })
                            })
                            .collect::<Result<Vec<_>, BusinessError>>()?;
                        let storage = sqlx::query(SQL_STORED_ORIGINALS_PG)
                            .bind(end)
                            .bind(start)
                            .bind(branch.as_deref())
                            .bind(branch.as_deref())
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?
                            .iter()
                            .map(|row| {
                                Ok(StorageRowFact {
                                    id: text(row, "id")?,
                                    company_id: text(row, "company_id")?,
                                    branch_id: optional_text(row, "branch_id")?,
                                    bytes: integer(row, "bytes")?,
                                    created_at: integer(row, "created_at")?,
                                    destroyed_at: optional_integer(row, "destroyed_at")?,
                                })
                            })
                            .collect::<Result<Vec<_>, BusinessError>>()?;
                        let unreconciled_count = sqlx::query(SQL_UNRECONCILED_ORIGINALS_PG)
                            .bind(end)
                            .bind(branch.as_deref())
                            .bind(branch.as_deref())
                            .fetch_one(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?
                            .try_get::<i32, _>("count")
                            .map_err(|_| unavailable())?
                            as i64;
                        let reconciliation_ready = sqlx::query(SQL_RECONCILIATION_PG)
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?
                            .map(|row| row.try_get::<bool, _>("ready"))
                            .transpose()
                            .map_err(|_| unavailable())?
                            .unwrap_or(false);
                        Ok((nodes, ai, storage, unreconciled_count, reconciliation_ready))
                    })
                })
                .await
                .map_err(pg_unit_error)?
            };
            let (nodes, ai, storage, unreconciled_count, reconciliation_ready) = facts;
            if branch_id.is_some() {
                // The TS repository skips every seat read for a branch scope.
                return Ok(HoldingUsageData {
                    nodes,
                    ai,
                    storage,
                    unreconciled_count: Some(unreconciled_count),
                    reconciliation_ready: Some(reconciliation_ready),
                    monthly_seats: MonthlySeatSummary::unavailable(),
                    active_seats: ActiveSeatSnapshot::unavailable(),
                });
            }
            // Monthly seat summary on the control pool.
            let monthly_seats = {
                let unit = PgUnitOfWork::new(control_pool.clone());
                let holding_id = binding.id.clone();
                let month = month.clone();
                unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let holding_id = holding_id.clone();
                    let month = month.clone();
                    Box::pin(async move {
                        let snapshot_row = sqlx::query(SQL_SEAT_SUMMARY_SNAPSHOT_PG)
                            .bind(&holding_id)
                            .bind(&month)
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?;
                        let Some(row) = snapshot_row else {
                            return Ok(MonthlySeatSummary::unavailable());
                        };
                        let snapshot = SeatSnapshotFact {
                            snapshot_id: text(&row, "snapshot_id")?,
                            seat_coverage: text(&row, "seat_coverage")?,
                            seat_source_count: integer(&row, "seat_source_count")?,
                        };
                        if snapshot.seat_coverage != "measured" {
                            return Ok(MonthlySeatSummary::unavailable());
                        }
                        let rows = sqlx::query(SQL_SEAT_SUMMARY_ROWS_PG)
                            .bind(&holding_id)
                            .bind(&month)
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?
                            .iter()
                            .map(|row| {
                                Ok(SeatSummaryRowFact {
                                    intervals_json: text(row, "intervals_json")?,
                                    snapshot_id: text(row, "snapshot_id")?,
                                })
                            })
                            .collect::<Result<Vec<_>, BusinessError>>()?;
                        Ok(summarize_seats(&month, &snapshot, &rows))
                    })
                })
                .await
                .map_err(pg_unit_error)?
            };
            // Active seat snapshot: candidates on the holding pool,
            // account pages (500 ids each) on the control pool.
            let active_seats = {
                let candidates = {
                    let unit = PgUnitOfWork::new(holding_pool.clone());
                    unit.run::<_, BusinessError, _>(
                        TransactionOptions::default(),
                        move |connection| {
                            Box::pin(async move {
                                let candidates = sqlx::query(SQL_SEAT_CANDIDATES_PG)
                                    .bind(now_ms)
                                    .bind(now_ms)
                                    .fetch_all(&mut *connection)
                                    .await
                                    .map_err(|_| unavailable())?
                                    .iter()
                                    .map(|row| text(row, "user_id"))
                                    .collect::<Result<Vec<_>, BusinessError>>()?;
                                Ok(candidates)
                            })
                        },
                    )
                    .await
                    .map_err(pg_unit_error)?
                };
                if candidates.is_empty() {
                    ActiveSeatSnapshot::measured(0, now_ms)
                } else {
                    let candidate_count = candidates.len();
                    let chunks: Vec<Vec<String>> =
                        candidates.chunks(500).map(|chunk| chunk.to_vec()).collect();
                    let pages = {
                        let unit = PgUnitOfWork::new(control_pool.clone());
                        unit.run::<_, BusinessError, _>(
                            TransactionOptions::default(),
                            move |connection| {
                                let chunks = chunks.clone();
                                Box::pin(async move {
                                    let mut pages = Vec::with_capacity(chunks.len());
                                    for chunk in &chunks {
                                        let ids_json = serde_json::to_string(chunk)
                                            .map_err(|_| unavailable())?;
                                        let rows = sqlx::query(SQL_SEAT_ACCOUNTS_JSON_PG)
                                            .bind(&ids_json)
                                            .fetch_all(&mut *connection)
                                            .await
                                            .map_err(|_| unavailable())?
                                            .iter()
                                            .map(|row| {
                                                Ok(SeatAccountFact {
                                                    status: optional_text(row, "status")?,
                                                    platform_identity: row
                                                        .try_get::<bool, _>("platform_identity")
                                                        .map_err(|_| unavailable())?,
                                                })
                                            })
                                            .collect::<Result<Vec<_>, BusinessError>>()?;
                                        pages.push(rows);
                                    }
                                    Ok(pages)
                                })
                            },
                        )
                        .await
                        .map_err(pg_unit_error)?
                    };
                    summarize_active_seats(now_ms, candidate_count, &pages)
                }
            };
            // Permission projection parity read (the derived meter is
            // discarded by the route): TS reads cutoff + history only for
            // a closed month, and a failure rejects the whole call.
            let (month_start, month_end) = month_bounds(&month)?;
            if month_end <= now_ms {
                let dependency = {
                    let unit = PgUnitOfWork::new(holding_pool.clone());
                    unit.run::<_, BusinessError, _>(
                        TransactionOptions::default(),
                        move |connection| {
                            Box::pin(async move {
                                let dependency = sqlx::query(SQL_SEAT_CUTOFF_DEPENDENCY_PG)
                                    .bind(month_end)
                                    .bind(month_start)
                                    .bind(month_start)
                                    .fetch_one(&mut *connection)
                                    .await
                                    .map_err(|_| unavailable())?
                                    .try_get::<bool, _>("dependency")
                                    .map_err(|_| unavailable())?;
                                Ok(dependency)
                            })
                        },
                    )
                    .await
                    .map_err(pg_unit_error)?
                };
                let rows = seat_history.rows(month_end).await?;
                let _meter =
                    derive_holding_seat_intervals(&rows, dependency, month_start, month_end);
            }
            Ok(HoldingUsageData {
                nodes,
                ai,
                storage,
                unreconciled_count: Some(unreconciled_count),
                reconciliation_ready: Some(reconciliation_ready),
                monthly_seats,
                active_seats,
            })
        })
    }
}

// -- Platform assembly (readPlatformUsageProjection) --------------------------

#[derive(Default)]
struct CompanyAgg {
    company_id: String,
    company_name: String,
    branches: Vec<BranchAgg>,
    unassigned: Metrics,
    totals: Metrics,
}

#[derive(Default)]
struct BranchAgg {
    branch_id: String,
    branch_name: String,
    totals: Metrics,
}

struct PlatformItem {
    id: String,
    holding_id: String,
    company_id: String,
    company_name: String,
    branch_id: Option<String>,
    branch_name: Option<String>,
    meter_kind: String,
    quantity: i64,
    unit: &'static str,
    source: String,
    pricing_status: String,
    funding_source: String,
    input_tokens: i64,
    output_tokens: i64,
    average_daily_bytes: i64,
    request_status: Option<String>,
    gateway_status: Option<String>,
    provider: Option<String>,
    units_json: Option<String>,
    cost_status: String,
    verified_cost_satang: Option<i64>,
    cost_evidence_key: Option<String>,
    cost_reconciled_at: Option<i64>,
}

impl PlatformItem {
    fn to_json(&self, month: &str) -> serde_json::Value {
        let mut object = serde_json::json!({
            "id": self.id,
            "holdingId": self.holding_id,
            "companyId": self.company_id,
            "companyName": self.company_name,
            "branchId": self.branch_id,
            "branchName": self.branch_name,
            "type": self.meter_kind,
            "quantity": self.quantity,
            "unit": self.unit,
            "period": month,
            "source": self.source,
            "pricingStatus": self.pricing_status,
            "estimatedSatang": serde_json::Value::Null,
            "fundingSource": self.funding_source,
            "inputTokens": self.input_tokens,
            "outputTokens": self.output_tokens,
            "averageDailyBytes": self.average_daily_bytes,
            "gatewayStatus": self.gateway_status,
            "provider": self.provider,
            "unitsJson": self.units_json,
            "costStatus": self.cost_status,
            "verifiedCostSatang": self.verified_cost_satang,
            "costEvidenceKey": self.cost_evidence_key,
            "costReconciledAt": self.cost_reconciled_at,
        });
        if let Some(request_status) = &self.request_status {
            object["requestStatus"] = serde_json::json!(request_status);
        }
        object
    }
}

/// Company/branch/item ordering mirrors the TS `localeCompare` sorts through
/// the crate's pinned en-US ICU collator. The sort is stable, so collation
/// `Equal` keeps first-seen order exactly as `Array.sort` does.
fn sort_by_name<T>(items: &mut [T], name: impl Fn(&T) -> &str) -> Result<(), BusinessError> {
    let collator = crate::domain::collation::package_id_collator()?;
    items.sort_by(|a, b| collator.compare(name(a), name(b)));
    Ok(())
}

/// Assemble the platform route envelope exactly as the retained handler and
/// `readPlatformUsageProjection` compose it. `bindings` are the route's
/// active bindings before its `h003` exclusion; the exclusion is applied
/// here so `accounts` and the selection both use the filtered list.
pub fn platform_report_value(
    bindings: &[UsageBinding],
    month: &str,
    selected_id: Option<&str>,
    data: &PlatformProjectionData,
) -> Result<serde_json::Value, BusinessError> {
    let all: Vec<&UsageBinding> = bindings
        .iter()
        .filter(|binding| binding.id != "h003")
        .collect();
    let selected: Vec<&UsageBinding> = match selected_id {
        Some(id) => all
            .iter()
            .filter(|binding| binding.id == id)
            .copied()
            .collect(),
        None => all.clone(),
    };
    let mut headers: BTreeMap<&str, &SnapshotHeaderFact> = BTreeMap::new();
    for row in &data.snapshots {
        headers.insert(row.holding_id.as_str(), row);
    }
    let mut active_headers: BTreeMap<&str, &CurrentSnapshotFact> = BTreeMap::new();
    for row in &data.current_snapshots {
        active_headers.insert(row.holding_id.as_str(), row);
    }
    let selected_ids: std::collections::BTreeSet<&str> =
        selected.iter().map(|binding| binding.id.as_str()).collect();
    let rows: Vec<&MeterRowFact> = data
        .meters
        .iter()
        .filter(|row| selected_ids.contains(row.holding_id.as_str()))
        .collect();

    let mut holdings: Vec<serde_json::Value> = Vec::new();
    let mut unavailable_rows: Vec<serde_json::Value> = Vec::new();
    let mut grouped: Vec<PlatformItem> = Vec::new();
    let mut grouped_index: BTreeMap<String, usize> = BTreeMap::new();

    for binding in &selected {
        let Some(header) = headers.get(binding.id.as_str()) else {
            unavailable_rows.push(serde_json::json!({
                "holdingId": binding.id,
                "holdingName": binding.display_name,
                "reason": "Meter projection pending",
            }));
            continue;
        };
        let mut companies: Vec<CompanyAgg> = Vec::new();
        let mut totals = Metrics::default();
        for row in rows.iter().filter(|row| row.holding_id == binding.id) {
            let company_index = match companies
                .iter()
                .position(|company| company.company_id == row.company_id)
            {
                Some(index) => index,
                None => {
                    companies.push(CompanyAgg {
                        company_id: row.company_id.clone(),
                        company_name: row.company_name.clone(),
                        ..CompanyAgg::default()
                    });
                    companies.len() - 1
                }
            };
            totals.add_meter(row);
            companies[company_index].totals.add_meter(row);
            if let Some(branch_id) = &row.branch_id {
                let branches = &mut companies[company_index].branches;
                let branch_index = match branches
                    .iter()
                    .position(|branch| branch.branch_id == *branch_id)
                {
                    Some(index) => index,
                    None => {
                        branches.push(BranchAgg {
                            branch_id: branch_id.clone(),
                            branch_name: row
                                .branch_name
                                .clone()
                                .unwrap_or_else(|| "Unknown branch".to_owned()),
                            totals: Metrics::default(),
                        });
                        branches.len() - 1
                    }
                };
                branches[branch_index].totals.add_meter(row);
            } else {
                companies[company_index].unassigned.add_meter(row);
            }
            // AI attempts stay separate by source key (one usage row can hold
            // several provider calls); storage groups by its meter identity.
            let group_key = if row.meter_kind == "ai" {
                row.source_key.clone()
            } else {
                [
                    binding.id.as_str(),
                    row.company_id.as_str(),
                    row.branch_id.as_deref().unwrap_or(""),
                    row.meter_kind.as_str(),
                    row.funding_source.as_str(),
                    row.pricing_status.as_str(),
                ]
                .join(":")
            };
            let measured_quantity = if row.meter_kind == "storage" {
                row.average_daily_bytes
            } else {
                row.quantity
            };
            if let Some(index) = grouped_index.get(&group_key).copied() {
                let prior = &mut grouped[index];
                prior.quantity = prior.quantity.saturating_add(measured_quantity);
                prior.input_tokens = prior.input_tokens.saturating_add(row.input_tokens);
                prior.output_tokens = prior.output_tokens.saturating_add(row.output_tokens);
                prior.average_daily_bytes = prior
                    .average_daily_bytes
                    .saturating_add(row.average_daily_bytes);
            } else {
                grouped_index.insert(group_key.clone(), grouped.len());
                grouped.push(PlatformItem {
                    id: group_key,
                    holding_id: binding.id.clone(),
                    company_id: row.company_id.clone(),
                    company_name: row.company_name.clone(),
                    branch_id: row.branch_id.clone(),
                    branch_name: row.branch_name.clone(),
                    meter_kind: row.meter_kind.clone(),
                    quantity: measured_quantity,
                    unit: if row.meter_kind == "ai" {
                        "tokens"
                    } else {
                        "bytes"
                    },
                    source: if row.meter_kind == "ai" {
                        format!(
                            "AI provider \u{00B7} {} \u{00B7} {}",
                            row.provider.as_deref().unwrap_or("Unknown provider"),
                            row.request_status.as_deref().unwrap_or("Pending"),
                        )
                    } else {
                        "Original files \u{00B7} monthly daily average".to_owned()
                    },
                    pricing_status: row.pricing_status.clone(),
                    funding_source: row.funding_source.clone(),
                    input_tokens: row.input_tokens,
                    output_tokens: row.output_tokens,
                    average_daily_bytes: row.average_daily_bytes,
                    request_status: row.request_status.clone(),
                    gateway_status: row.gateway_status.clone(),
                    provider: row.provider.clone(),
                    units_json: row.units_json.clone(),
                    cost_status: row.cost_status.clone(),
                    verified_cost_satang: row.verified_cost_satang,
                    cost_evidence_key: row.cost_evidence_key.clone(),
                    cost_reconciled_at: row.cost_reconciled_at,
                });
            }
        }
        sort_by_name(&mut companies, |company| company.company_name.as_str())?;
        for company in &mut companies {
            sort_by_name(&mut company.branches, |branch| branch.branch_name.as_str())?;
        }
        let active_now = match active_headers.get(binding.id.as_str()) {
            Some(active)
                if active.active_seat_count.is_some()
                    && active.active_seat_observed_at.is_some() =>
            {
                ActiveSeatSnapshot::measured(
                    active.active_seat_count.unwrap_or_default(),
                    active.active_seat_observed_at.unwrap_or_default(),
                )
            }
            _ => ActiveSeatSnapshot::unavailable(),
        };
        let monthly = data
            .seat_summaries
            .get(binding.id.as_str())
            .copied()
            .unwrap_or_default();
        holdings.push(serde_json::json!({
            "holdingId": binding.id,
            "holdingSlug": binding.slug,
            "holdingName": binding.display_name,
            "companies": companies.iter().map(|company| serde_json::json!({
                "companyId": company.company_id,
                "companyName": company.company_name,
                "branches": company.branches.iter().map(|branch| serde_json::json!({
                    "branchId": branch.branch_id,
                    "branchName": branch.branch_name,
                    "totals": branch.totals.to_json(),
                })).collect::<Vec<_>>(),
                "unassigned": company.unassigned.to_json(),
                "totals": company.totals.to_json(),
            })).collect::<Vec<_>>(),
            "totals": totals.to_json(),
            "sandboxStoragePreview": sandbox_json(
                month,
                header.storage_coverage == "measured" && header.unreconciled_originals == 0,
                totals.storage_average_daily_bytes,
            ),
            "meterCoverage": {
                "ai": header.ai_coverage,
                "storage": header.storage_coverage,
                "seat": header.seat_coverage,
                "unreconciledOriginals": header.unreconciled_originals,
            },
            "seatUsage": {
                "monthly": monthly.to_json(),
                "activeNow": active_now.to_json(),
            },
        }));
    }

    Ok(serde_json::json!({"data": {
        "month": month,
        "scope": "platform",
        "holdings": holdings,
        "accounts": all.iter().map(|binding| serde_json::json!({
            "holdingId": binding.id,
            "holdingName": binding.display_name,
        })).collect::<Vec<_>>(),
        "items": grouped.iter().map(|item| item.to_json(month)).collect::<Vec<_>>(),
        "unavailable": unavailable_rows,
        "measured": true,
        "coverage": "partial",
    }}))
}

// -- Holding assembly (readHoldingUsage + route visibility) -------------------

/// Branch-manager item fields kept by the retained holding route, in route
/// order. Fields the source item does not carry stay absent.
const BRANCH_ITEM_KEYS: &[&str] = &[
    "id",
    "holdingId",
    "companyId",
    "companyName",
    "branchId",
    "branchName",
    "type",
    "quantity",
    "unit",
    "period",
    "source",
    "inputTokens",
    "outputTokens",
    "occurredAt",
    "requestStatus",
];

fn branch_item(full: &serde_json::Value) -> serde_json::Value {
    let mut object = serde_json::Map::new();
    if let serde_json::Value::Object(fields) = full {
        for key in BRANCH_ITEM_KEYS {
            if let Some(value) = fields.get(*key) {
                object.insert((*key).to_owned(), value.clone());
            }
        }
    }
    serde_json::Value::Object(object)
}

/// Assemble the holding route envelope exactly as the retained handler and
/// `readHoldingUsage` compose it. `start`/`end` are the already-clamped TS
/// window; `owner` selects the full holding view, otherwise the branch
/// view scoped to `branch_id` facts.
pub fn holding_report_value(
    binding: &UsageBinding,
    month: &str,
    start: i64,
    end: i64,
    branch_id: Option<&str>,
    owner: bool,
    data: &HoldingUsageData,
) -> Result<serde_json::Value, BusinessError> {
    let duration = end - start;
    let names: BTreeMap<&str, &str> = data
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), node.display_name.as_str()))
        .collect();
    let company_name = |company_id: &str| {
        names
            .get(company_id)
            .copied()
            .unwrap_or("Unknown company")
            .to_owned()
    };
    let branch_name = |branch_id: &str| {
        names
            .get(branch_id)
            .copied()
            .unwrap_or("Unknown branch")
            .to_owned()
    };

    // Meter coverage derivation mirrors the TS application; a branch read
    // forces the seat reads unavailable before derivation (route strips
    // them from the visible view regardless).
    let ai_coverage = if data.ai.iter().all(|row| {
        row.gateway_status.as_deref() == Some("failed")
            || (row.gateway_status.as_deref() == Some("succeeded")
                && matches!(row.status.as_deref(), Some("succeeded" | "failed")))
    }) {
        "measured"
    } else {
        "partial"
    };
    let storage_coverage =
        if data.unreconciled_count == Some(0) && data.reconciliation_ready == Some(true) {
            "measured"
        } else {
            "partial"
        };
    let monthly_seats = if branch_id.is_some() {
        MonthlySeatSummary::unavailable()
    } else {
        data.monthly_seats
    };
    let active_seats = if branch_id.is_some() {
        ActiveSeatSnapshot::unavailable()
    } else {
        data.active_seats
    };

    let mut companies: Vec<CompanyAgg> = Vec::new();
    let mut totals = Metrics::default();
    // (occurredAt, id, full item) tuples; TS sorts occurredAt desc, id asc.
    let mut items: Vec<(i64, String, serde_json::Value)> = Vec::new();

    let mut push_item = |item: serde_json::Value,
                         company_id: &str,
                         branch: Option<&str>,
                         occurred_at: i64,
                         id: &str| {
        let company_index = match companies
            .iter()
            .position(|company| company.company_id == company_id)
        {
            Some(index) => index,
            None => {
                companies.push(CompanyAgg {
                    company_id: company_id.to_owned(),
                    company_name: company_name(company_id),
                    ..CompanyAgg::default()
                });
                companies.len() - 1
            }
        };
        let add = |metrics: &mut Metrics, item: &serde_json::Value| {
            if item["type"] == "ai" {
                metrics.add_ai(
                    item["inputTokens"].as_i64().unwrap_or_default(),
                    item["outputTokens"].as_i64().unwrap_or_default(),
                );
            } else {
                metrics.add_storage(
                    item["quantity"].as_i64().unwrap_or_default(),
                    item["activeAtPeriodEnd"].as_bool().unwrap_or(false),
                    item["averageDailyBytes"].as_i64().unwrap_or_default(),
                );
            }
        };
        add(&mut companies[company_index].totals, &item);
        add(&mut totals, &item);
        if let Some(branch_id) = branch {
            let branches = &mut companies[company_index].branches;
            let branch_index = match branches
                .iter()
                .position(|branch| branch.branch_id == branch_id)
            {
                Some(index) => index,
                None => {
                    branches.push(BranchAgg {
                        branch_id: branch_id.to_owned(),
                        branch_name: branch_name(branch_id),
                        totals: Metrics::default(),
                    });
                    branches.len() - 1
                }
            };
            add(&mut branches[branch_index].totals, &item);
        } else {
            add(&mut companies[company_index].unassigned, &item);
        }
        items.push((occurred_at, id.to_owned(), item));
    };

    for row in &data.ai {
        let funding = row.funding_source.as_str();
        let request_status = if row.gateway_status.as_deref() == Some("failed")
            || row.status.as_deref() == Some("failed")
        {
            Some("failed")
        } else if row.gateway_status.as_deref() == Some("succeeded")
            && row.status.as_deref() == Some("succeeded")
        {
            Some("succeeded")
        } else {
            None
        };
        let cost_status = if funding == "byok"
            || funding == "local"
            || funding == "simulation"
            || row.gateway_status.as_deref() == Some("failed")
        {
            "not_applicable"
        } else if row.verified_at.is_none() {
            "unavailable"
        } else if row.reconciled_at.is_none() {
            "verified"
        } else {
            "reconciled"
        };
        let cost_evidence_key = row.provider_statement_id.as_ref().map(|statement| {
            sha256_hex(&format!(
                "{}\u{0000}{}\u{0000}{}",
                binding.id, row.id, statement
            ))
        });
        let mut item = serde_json::json!({
            "id": row.id,
            "holdingId": binding.id,
            "companyId": row.company_id,
            "companyName": company_name(&row.company_id),
            "branchId": row.branch_id,
            "branchName": row.branch_id.as_deref().map(branch_name),
            "type": "ai",
            "quantity": row.input_tokens.saturating_add(row.output_tokens),
            "unit": "tokens",
            "period": month,
            "source": format!(
                "{} \u{00B7} {} \u{00B7} {}",
                row.feature,
                row.model,
                match request_status {
                    Some("failed") => "Failed",
                    Some("succeeded") => "Succeeded",
                    _ => "Pending",
                }
            ),
            "pricingStatus": match funding {
                "byok" => "byok",
                "local" => "local",
                "simulation" => "simulation",
                _ => "unpriced",
            },
            "estimatedSatang": serde_json::Value::Null,
            "fundingSource": funding,
            "inputTokens": row.input_tokens,
            "outputTokens": row.output_tokens,
            "occurredAt": row.created_at,
            "gatewayStatus": row.gateway_status,
            "provider": row.provider,
            "model": row.gateway_model,
            "unitsJson": row.units_json,
            "costStatus": cost_status,
            "verifiedCostSatang": row.verified_cost_satang,
            "costEvidenceKey": cost_evidence_key,
            "costReconciledAt": row.reconciled_at,
        });
        if let Some(request_status) = request_status {
            item["requestStatus"] = serde_json::json!(request_status);
        }
        push_item(
            item,
            &row.company_id,
            row.branch_id.as_deref(),
            row.created_at,
            &row.id,
        );
    }

    for row in &data.storage {
        let active_from = start.max(row.created_at);
        let active_until = end.min(row.destroyed_at.unwrap_or(end));
        let byte_milliseconds = row.bytes as i128 * (active_until - active_from).max(0) as i128;
        let average_daily_bytes = if duration > 0 {
            (byte_milliseconds + (duration / 2) as i128) / duration as i128
        } else {
            0
        };
        let item = serde_json::json!({
            "id": row.id,
            "holdingId": binding.id,
            "companyId": row.company_id,
            "companyName": company_name(&row.company_id),
            "branchId": row.branch_id,
            "branchName": row.branch_id.as_deref().map(branch_name),
            "type": "storage",
            "quantity": row.bytes,
            "unit": "bytes",
            "period": month,
            "source": "Original file",
            "pricingStatus": "unpriced",
            "estimatedSatang": serde_json::Value::Null,
            "occurredAt": row.created_at,
            "averageDailyBytes": average_daily_bytes as i64,
            "activeAtPeriodEnd": row.destroyed_at.is_none() || row.destroyed_at.unwrap_or(i64::MIN) >= end,
            "costStatus": "not_applicable",
            "activeFrom": active_from,
            "activeUntil": active_until,
            "byteMilliseconds": byte_milliseconds.to_string(),
        });
        push_item(
            item,
            &row.company_id,
            row.branch_id.as_deref(),
            row.created_at,
            &row.id,
        );
    }

    sort_by_name(&mut companies, |company| company.company_name.as_str())?;
    for company in &mut companies {
        sort_by_name(&mut company.branches, |branch| branch.branch_name.as_str())?;
    }
    let collator = crate::domain::collation::package_id_collator()?;
    items.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| collator.compare(&a.1, &b.1)));

    let mut holding = serde_json::json!({
        "holdingId": binding.id,
        "holdingSlug": binding.slug,
        "holdingName": binding.display_name,
        "companies": companies.iter().map(|company| serde_json::json!({
            "companyId": company.company_id,
            "companyName": company.company_name,
            "branches": company.branches.iter().map(|branch| serde_json::json!({
                "branchId": branch.branch_id,
                "branchName": branch.branch_name,
                "totals": branch.totals.render(owner),
            })).collect::<Vec<_>>(),
            "unassigned": company.unassigned.render(owner),
            "totals": company.totals.render(owner),
        })).collect::<Vec<_>>(),
        "totals": totals.render(owner),
        "meterCoverage": if owner {
            serde_json::json!({
                "ai": ai_coverage,
                "storage": storage_coverage,
                "seat": if monthly_seats.measured { "measured" } else { "unavailable" },
                "unreconciledOriginals": data.unreconciled_count.unwrap_or(0),
            })
        } else {
            serde_json::json!({
                "ai": ai_coverage,
                "storage": storage_coverage,
                "unreconciledOriginals": data.unreconciled_count.unwrap_or(0),
            })
        },
    });
    if owner {
        holding["sandboxStoragePreview"] = sandbox_json(
            month,
            branch_id.is_none() && storage_coverage == "measured",
            totals.storage_average_daily_bytes,
        );
        holding["seatUsage"] = serde_json::json!({
            "monthly": monthly_seats.to_json(),
            "activeNow": active_seats.to_json(),
        });
    }

    let visible_items: Vec<serde_json::Value> = items
        .iter()
        .map(|(_, _, item)| {
            if owner {
                item.clone()
            } else {
                branch_item(item)
            }
        })
        .collect();

    Ok(serde_json::json!({"data": {
        "month": month,
        "scope": if owner { "holding" } else { "branch" },
        "holdings": [holding],
        "items": visible_items,
        "measured": true,
        "coverage": "partial",
    }}))
}

// -- HTTP layer ----------------------------------------------------------------

/// One exact registered Holding target (host + slug + Holding identity).
/// The display name is the binding name composition registers for the slug.
pub struct UsageHoldingTarget {
    pub host: String,
    pub holding_slug: String,
    pub holding_id: String,
    pub holding_name: String,
    pub reader: Arc<dyn HoldingUsageRead>,
}

/// One exact registered platform host with its active Holding bindings
/// (composition registers them without `h003`; the route exclusion is
/// re-applied in assembly exactly as the TS handler filters it).
pub struct UsagePlatformTarget {
    pub host: String,
    pub bindings: Vec<UsageBinding>,
    pub reader: Arc<dyn PlatformUsageRead>,
}

struct UsageReportState {
    now_ms: Arc<dyn Fn() -> i64 + Send + Sync>,
    holdings: BTreeMap<(String, String), UsageHoldingTarget>,
    platforms: BTreeMap<String, UsagePlatformTarget>,
}

fn status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn error_response(error: BusinessError) -> Response {
    (
        status(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn bounded(body: serde_json::Value) -> Response {
    let mut response = (StatusCode::OK, Json(body)).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(request_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| request_invalid()))
        .transpose()
}

/// Parse at most one `month` and, when allowed, one `holdingId`; reject any
/// duplicated or unknown key. `holdingId` is an opaque selection token: a
/// value naming no registered binding is the route's 404, not a 422. Empty
/// values mirror the retained `URLSearchParams.get` reads: an empty `month`
/// reaches month resolution and fails as `INVALID_MONTH`, while an empty
/// `holdingId` is falsy in the handler and selects nothing. A bare key (no
/// `=`) reads as the empty value, exactly as `searchParams.get` does.
fn report_query(
    query: Option<&str>,
    allow_holding: bool,
) -> Result<(Option<String>, Option<String>), BusinessError> {
    let (mut month, mut month_seen) = (None, false);
    let (mut holding, mut holding_seen) = (None, false);
    let Some(query) = query.filter(|value| !value.is_empty()) else {
        return Ok((None, None));
    };
    if query.chars().count() > 256 {
        return Err(request_invalid());
    }
    for pair in query.split('&') {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        if value.contains('%') || value.chars().count() > 200 {
            return Err(request_invalid());
        }
        match name {
            "month" if !month_seen => {
                month_seen = true;
                month = Some(value.to_owned());
            }
            "holdingId" if allow_holding && !holding_seen => {
                holding_seen = true;
                holding = (!value.is_empty()).then(|| value.to_owned());
            }
            _ => return Err(request_invalid()),
        }
    }
    Ok((month, holding))
}

fn system_now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_millis() as i64)
        .unwrap_or(0)
}

/// Build the usage report router on the system clock.
pub fn router_with_readers(
    holdings: Vec<UsageHoldingTarget>,
    platforms: Vec<UsagePlatformTarget>,
) -> Result<Router, BusinessError> {
    router_with_clock(holdings, platforms, Arc::new(system_now_ms))
}

/// Build the usage report router on an injected clock (epoch milliseconds).
/// The clock drives month resolution, the clamped holding window and the
/// current-month projection read, mirroring the TS `Date.now()` calls.
pub fn router_with_clock(
    holdings: Vec<UsageHoldingTarget>,
    platforms: Vec<UsagePlatformTarget>,
    now_ms: Arc<dyn Fn() -> i64 + Send + Sync>,
) -> Result<Router, BusinessError> {
    let mut holding_map = BTreeMap::new();
    for target in holdings {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_id(&target.holding_id)
            || target.holding_name.is_empty()
            || holding_map
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    let mut platform_map = BTreeMap::new();
    for target in platforms {
        let mut ids = std::collections::BTreeSet::new();
        let bindings_ok = target.bindings.iter().all(|binding| {
            valid_id(&binding.id)
                && valid_slug(&binding.slug)
                && !binding.display_name.is_empty()
                && ids.insert(binding.id.clone())
        });
        if target.host.is_empty()
            || !bindings_ok
            || platform_map.insert(target.host.clone(), target).is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if holding_map.is_empty() && platform_map.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Router::new()
        .route("/api/v1/holdings/{holding_slug}/usage", get(holding_usage))
        .route("/api/v1/platform/billing/usage", get(platform_usage))
        .with_state(Arc::new(UsageReportState {
            now_ms,
            holdings: holding_map,
            platforms: platform_map,
        })))
}

async fn holding_usage(
    State(state): State<Arc<UsageReportState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let host = unique_header(request.headers(), header::HOST)?
            .filter(|host| !host.is_empty())
            .ok_or_else(missing)?;
        let target = state
            .holdings
            .get(&(host.to_owned(), slug.clone()))
            .ok_or_else(missing)?;
        let context = unique_header(request.headers(), CONTEXT_HOLDING)?
            .filter(|value| valid_id(value))
            .ok_or_else(request_invalid)?;
        if context != target.holding_id {
            return Err(request_invalid());
        }
        // Verified actor scope forwarded by composition: holding scope is
        // the owner view; branch scope carries the actor's branch id and
        // reads only that branch's facts.
        let scope = unique_header(request.headers(), CONTEXT_SCOPE)?
            .filter(|value| *value == "holding" || *value == "branch")
            .ok_or_else(request_invalid)?
            .to_owned();
        let branch_header = unique_header(request.headers(), CONTEXT_BRANCH)?.map(str::to_owned);
        let (owner, branch_id) = if scope == "holding" {
            (true, None)
        } else {
            let branch = branch_header
                .filter(|value| valid_id(value))
                .ok_or_else(request_invalid)?;
            (false, Some(branch))
        };
        let (month_value, _) = report_query(request.uri().query(), false)?;
        let now = (state.now_ms)();
        let month = resolve_month(month_value.as_deref(), &billing_month(now))?;
        let (start, end) = usage_window(&month, now)?;
        let binding = UsageBinding {
            id: target.holding_id.clone(),
            slug: target.holding_slug.clone(),
            display_name: target.holding_name.clone(),
        };
        let data = target
            .reader
            .usage(&binding, &month, start, end, branch_id.as_deref())
            .await?;
        holding_report_value(
            &binding,
            &month,
            start,
            end,
            branch_id.as_deref(),
            owner,
            &data,
        )
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

async fn platform_usage(State(state): State<Arc<UsageReportState>>, request: Request) -> Response {
    let result = async move {
        let host = unique_header(request.headers(), header::HOST)?
            .filter(|host| !host.is_empty())
            .ok_or_else(missing)?;
        let target = state.platforms.get(host).ok_or_else(missing)?;
        let role = unique_header(request.headers(), PLATFORM_ROLE)?
            .ok_or_else(request_invalid)?;
        if role != "platform_admin" && role != "platform_auditor" {
            return Err(forbidden());
        }
        let (month_value, holding_id) = report_query(request.uri().query(), true)?;
        let now = (state.now_ms)();
        let month = resolve_month(month_value.as_deref(), &billing_month(now))?;
        // The retained route resolves the month, then 404s a selection that
        // names no active (non-`h003`) binding.
        if let Some(selected) = holding_id.as_deref() {
            let known = target
                .bindings
                .iter()
                .any(|binding| binding.id == selected && binding.id != "h003");
            if !known {
                return Err(customer_holding_missing());
            }
        }
        let data = target
            .reader
            .projection(&month, &billing_month(now), holding_id.as_deref())
            .await?;
        platform_report_value(&target.bindings, &month, holding_id.as_deref(), &data)
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn binding(id: &str, slug: &str, name: &str) -> UsageBinding {
        UsageBinding {
            id: id.to_owned(),
            slug: slug.to_owned(),
            display_name: name.to_owned(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn meter_row(
        holding: &str,
        source_key: &str,
        company: &str,
        company_name: &str,
        branch: Option<&str>,
        branch_name: Option<&str>,
        kind: &str,
        quantity: i64,
        input: i64,
        output: i64,
        avg: i64,
        active_end: bool,
        request: Option<&str>,
        provider: Option<&str>,
    ) -> MeterRowFact {
        MeterRowFact {
            holding_id: holding.to_owned(),
            month: "2026-09".to_owned(),
            source_key: source_key.to_owned(),
            company_id: company.to_owned(),
            company_name: company_name.to_owned(),
            branch_id: branch.map(str::to_owned),
            branch_name: branch_name.map(str::to_owned),
            meter_kind: kind.to_owned(),
            funding_source: if kind == "ai" { "erpx" } else { "unknown" }.to_owned(),
            pricing_status: "unpriced".to_owned(),
            quantity,
            input_tokens: input,
            output_tokens: output,
            average_daily_bytes: avg,
            active_at_period_end: active_end,
            request_status: request.map(str::to_owned),
            gateway_status: request.map(str::to_owned),
            provider: provider.map(str::to_owned),
            model: None,
            units_json: None,
            cost_status: "unavailable".to_owned(),
            verified_cost_satang: None,
            cost_evidence_key: None,
            cost_reconciled_at: None,
            active_from: None,
            active_until: None,
            byte_milliseconds: None,
        }
    }

    fn platform_fixture() -> (Vec<UsageBinding>, PlatformProjectionData) {
        let bindings = vec![
            binding("h001", "acme", "Acme Group"),
            binding("h002", "northstar", "Northstar"),
            binding("h003", "demo", "Demo"),
        ];
        let mut ai1 = meter_row(
            "h001",
            "key-ai-1",
            "c1",
            "Acme Co",
            Some("b1"),
            Some("Bangkok"),
            "ai",
            8,
            5,
            3,
            0,
            true,
            Some("succeeded"),
            Some("prov"),
        );
        ai1.cost_status = "verified".to_owned();
        ai1.verified_cost_satang = Some(120);
        ai1.cost_evidence_key = Some("ev1".to_owned());
        ai1.units_json = Some("{}".to_owned());
        let snapshot = SnapshotHeaderFact {
            holding_id: "h001".to_owned(),
            ai_coverage: "measured".to_owned(),
            storage_coverage: "measured".to_owned(),
            seat_coverage: "measured".to_owned(),
            seat_source_count: 2,
            unreconciled_originals: 0,
            active_seat_count: Some(9),
            active_seat_observed_at: Some(111),
        };
        let data = PlatformProjectionData {
            snapshots: vec![snapshot],
            meters: vec![
                ai1,
                meter_row(
                    "h001",
                    "key-ai-2",
                    "c1",
                    "Acme Co",
                    None,
                    None,
                    "ai",
                    4,
                    2,
                    2,
                    0,
                    true,
                    Some("failed"),
                    None,
                ),
                meter_row(
                    "h001",
                    "key-st-1",
                    "c1",
                    "Acme Co",
                    Some("b1"),
                    Some("Bangkok"),
                    "storage",
                    1000,
                    0,
                    0,
                    800,
                    true,
                    None,
                    None,
                ),
                meter_row(
                    "h001",
                    "key-st-2",
                    "c1",
                    "Acme Co",
                    Some("b1"),
                    Some("Bangkok"),
                    "storage",
                    500,
                    0,
                    0,
                    250,
                    false,
                    None,
                    None,
                ),
                meter_row(
                    "h002",
                    "key-x",
                    "c9",
                    "Other",
                    None,
                    None,
                    "ai",
                    1,
                    1,
                    0,
                    0,
                    true,
                    Some("succeeded"),
                    Some("p"),
                ),
            ],
            current_snapshots: vec![
                CurrentSnapshotFact {
                    holding_id: "h001".to_owned(),
                    active_seat_count: Some(7),
                    active_seat_observed_at: Some(1000),
                },
                CurrentSnapshotFact {
                    holding_id: "h002".to_owned(),
                    active_seat_count: None,
                    active_seat_observed_at: None,
                },
            ],
            seat_summaries: BTreeMap::from([(
                "h001".to_owned(),
                MonthlySeatSummary::measured(2, 999),
            )]),
        };
        (bindings, data)
    }

    #[allow(clippy::too_many_arguments)]
    fn ai_fact(
        id: &str,
        company: &str,
        branch: Option<&str>,
        feature: &str,
        model: &str,
        status: Option<&str>,
        input: i64,
        output: i64,
        funding: &str,
        created: i64,
        gateway: Option<&str>,
    ) -> AiUsageFact {
        AiUsageFact {
            id: id.to_owned(),
            company_id: company.to_owned(),
            branch_id: branch.map(str::to_owned),
            model: model.to_owned(),
            feature: feature.to_owned(),
            status: status.map(str::to_owned),
            input_tokens: input,
            output_tokens: output,
            funding_source: funding.to_owned(),
            created_at: created,
            gateway_status: gateway.map(str::to_owned),
            provider: None,
            gateway_model: None,
            units_json: None,
            provider_statement_id: None,
            verified_cost_satang: None,
            verified_at: None,
            reconciled_at: None,
        }
    }

    fn holding_fixture() -> HoldingUsageData {
        let mut ai1 = ai_fact(
            "ai-1",
            "c1",
            Some("b1"),
            "extract",
            "gpt-x",
            Some("succeeded"),
            5,
            3,
            "erpx",
            2000,
            Some("succeeded"),
        );
        ai1.provider = Some("prov".to_owned());
        ai1.gateway_model = Some("gw-model".to_owned());
        ai1.units_json = Some("{}".to_owned());
        ai1.provider_statement_id = Some("stmt-1".to_owned());
        ai1.verified_cost_satang = Some(120);
        ai1.verified_at = Some(3000);
        let ai2 = ai_fact(
            "ai-2",
            "c2",
            None,
            "chat",
            "m2",
            Some("failed"),
            10,
            0,
            "byok",
            1000,
            Some("failed"),
        );
        HoldingUsageData {
            nodes: vec![
                UsageNodeFact {
                    id: "c1".to_owned(),
                    display_name: "Acme Co".to_owned(),
                },
                UsageNodeFact {
                    id: "b1".to_owned(),
                    display_name: "Bangkok".to_owned(),
                },
                UsageNodeFact {
                    id: "c2".to_owned(),
                    display_name: "Beta Co".to_owned(),
                },
            ],
            ai: vec![ai1, ai2],
            storage: vec![
                StorageRowFact {
                    id: "st-1".to_owned(),
                    company_id: "c1".to_owned(),
                    branch_id: Some("b1".to_owned()),
                    bytes: 1000,
                    created_at: 12_000,
                    destroyed_at: None,
                },
                StorageRowFact {
                    id: "st-2".to_owned(),
                    company_id: "c1".to_owned(),
                    branch_id: None,
                    bytes: 500,
                    created_at: 5_000,
                    destroyed_at: Some(15_000),
                },
            ],
            unreconciled_count: Some(1),
            reconciliation_ready: Some(true),
            monthly_seats: MonthlySeatSummary::measured(2, 12_345),
            active_seats: ActiveSeatSnapshot::measured(7, 9999),
        }
    }

    #[test]
    fn bangkok_month_math_matches_the_ts_zone_rules() {
        let (start, end) = month_bounds("2026-09").expect("bounds");
        assert_eq!(billing_month(start), "2026-09");
        assert_eq!(billing_month(start - 1), "2026-08");
        assert_eq!(billing_month(end - 1), "2026-09");
        assert_eq!(billing_month(end), "2026-10");
        assert_eq!(end - start, 30 * DAY_MS);
        let (feb_start, feb_end) = month_bounds("2024-02").expect("feb");
        assert_eq!(feb_end - feb_start, 29 * DAY_MS);
        let (_, dec_end) = month_bounds("2026-12").expect("dec");
        let (jan_start, _) = month_bounds("2027-01").expect("jan");
        assert_eq!(dec_end, jan_start);
        assert!(month_bounds("2026-13").is_err());
    }

    #[test]
    fn month_resolution_and_window_clamp_mirror_resolve_usage_month() {
        assert_eq!(resolve_month(None, "2026-11").expect("current"), "2026-11");
        assert_eq!(
            resolve_month(Some("2026-01"), "2026-11").expect("past"),
            "2026-01"
        );
        for bad in ["2026-12", "2026-13", "2026-1", "nov-2026", ""] {
            assert_eq!(
                resolve_month(Some(bad), "2026-11").unwrap_err().code,
                "INVALID_MONTH",
                "{bad}"
            );
        }
        let (start, end) = month_bounds("2026-09").expect("bounds");
        assert_eq!(
            usage_window("2026-09", start + 1000).expect("clamp"),
            (start, start + 1001)
        );
        assert_eq!(
            usage_window("2026-09", end + 5000).expect("full"),
            (start, end)
        );
    }

    #[test]
    fn sandbox_preview_uses_the_registered_hypothesis() {
        assert!(!sandbox_pricing_applies("2026-08"));
        assert!(sandbox_pricing_applies("2026-09"));
        assert_eq!(sandbox_preview(0), ("estimated", Some(0)));
        assert_eq!(sandbox_preview(20_000_000_000), ("estimated", Some(0)));
        assert_eq!(sandbox_preview(30_000_000_000), ("estimated", Some(5000)));
        assert_eq!(
            sandbox_json("2026-08", true, 30_000_000_000),
            serde_json::json!({"status": "unpriced", "amountSatang": null})
        );
    }

    #[test]
    fn seat_summary_requires_canonical_measured_rows() {
        let (start, _end) = month_bounds("2026-09").expect("bounds");
        let snapshot = SeatSnapshotFact {
            snapshot_id: "snap1".to_owned(),
            seat_coverage: "measured".to_owned(),
            seat_source_count: 2,
        };
        let rows = vec![
            SeatSummaryRowFact {
                intervals_json: format!("[[{start},{}]]", start + 100),
                snapshot_id: "snap1".to_owned(),
            },
            SeatSummaryRowFact {
                intervals_json: format!(
                    "[[{},{}],[{},{}]]",
                    start + 400,
                    start + 500,
                    start + 100,
                    start + 300
                ),
                snapshot_id: "snap1".to_owned(),
            },
        ];
        // Second row is unsorted, hence non-canonical: unavailable.
        assert!(!summarize_seats("2026-09", &snapshot, &rows).measured);
        let canonical = vec![
            rows[0].clone(),
            SeatSummaryRowFact {
                intervals_json: format!(
                    "[[{},{}],[{},{}]]",
                    start + 100,
                    start + 300,
                    start + 400,
                    start + 500
                ),
                snapshot_id: "snap1".to_owned(),
            },
        ];
        assert_eq!(
            summarize_seats("2026-09", &snapshot, &canonical),
            MonthlySeatSummary::measured(2, 400)
        );
        let mut partial = snapshot.clone();
        partial.seat_coverage = "partial".to_owned();
        assert!(!summarize_seats("2026-09", &partial, &canonical).measured);
        let mut short = snapshot.clone();
        short.seat_source_count = 1;
        assert!(!summarize_seats("2026-09", &short, &canonical).measured);
        let mut wrong_id = canonical.clone();
        wrong_id[0].snapshot_id = "other".to_owned();
        assert!(!summarize_seats("2026-09", &snapshot, &wrong_id).measured);
        let mut empty_span = canonical.clone();
        empty_span[0].intervals_json = format!("[[{start},{start}]]");
        assert!(!summarize_seats("2026-09", &snapshot, &empty_span).measured);
    }

    #[test]
    fn platform_value_groups_meters_and_reports_unavailable_holdings() {
        let (bindings, data) = platform_fixture();
        let value = platform_report_value(&bindings, "2026-09", None, &data).expect("report");
        let report = &value["data"];
        assert_eq!(report["month"], "2026-09");
        assert_eq!(report["scope"], "platform");
        assert_eq!(report["measured"], true);
        assert_eq!(report["coverage"], "partial");
        // `h003` is excluded from accounts and from holdings entirely.
        assert_eq!(
            report["accounts"],
            serde_json::json!([
                {"holdingId": "h001", "holdingName": "Acme Group"},
                {"holdingId": "h002", "holdingName": "Northstar"},
            ])
        );
        assert_eq!(
            report["unavailable"],
            serde_json::json!([
                {"holdingId": "h002", "holdingName": "Northstar", "reason": "Meter projection pending"},
            ])
        );
        let holding = &report["holdings"][0];
        assert_eq!(report["holdings"].as_array().expect("holdings").len(), 1);
        assert_eq!(holding["holdingSlug"], "acme");
        assert_eq!(
            holding["totals"]["ai"],
            serde_json::json!({"requests": 2, "inputTokens": 7, "outputTokens": 5})
        );
        assert_eq!(
            holding["totals"]["storage"],
            serde_json::json!({"bytes": 1000, "fileCount": 1, "averageDailyBytes": 1050})
        );
        assert_eq!(
            holding["meterCoverage"],
            serde_json::json!({"ai": "measured", "storage": "measured", "seat": "measured", "unreconciledOriginals": 0})
        );
        assert_eq!(
            holding["seatUsage"],
            serde_json::json!({
                "monthly": {"status": "measured", "distinctUsers": 2, "activeSeatMilliseconds": 999},
                "activeNow": {"status": "measured", "count": 7, "asOf": 1000},
            })
        );
        assert_eq!(
            holding["sandboxStoragePreview"],
            serde_json::json!({"status": "estimated", "amountSatang": 0})
        );
        let company = &holding["companies"][0];
        assert_eq!(company["companyName"], "Acme Co");
        assert_eq!(
            company["branches"][0]["totals"]["storage"],
            serde_json::json!({"bytes": 1000, "fileCount": 1, "averageDailyBytes": 1050})
        );
        assert_eq!(company["unassigned"]["ai"]["requests"], 1);

        let items = report["items"].as_array().expect("items");
        assert_eq!(items.len(), 3);
        assert_eq!(items[0]["id"], "key-ai-1");
        assert_eq!(
            items[0]["source"],
            "AI provider \u{00B7} prov \u{00B7} succeeded"
        );
        assert_eq!(items[0]["requestStatus"], "succeeded");
        assert_eq!(items[0]["verifiedCostSatang"], 120);
        assert!(
            items[0].get("model").is_none(),
            "platform items carry no model"
        );
        assert!(items[0].get("occurredAt").is_none());
        assert_eq!(
            items[1]["source"],
            "AI provider \u{00B7} Unknown provider \u{00B7} failed"
        );
        // The two storage meters merge into one grouped item whose quantity
        // is the summed daily average, as the TS application emits it.
        assert_eq!(items[2]["id"], "h001:c1:b1:storage:unknown:unpriced");
        assert_eq!(items[2]["quantity"], 1050);
        assert_eq!(items[2]["averageDailyBytes"], 1050);
        assert_eq!(items[2]["unit"], "bytes");
        assert_eq!(
            items[2]["source"],
            "Original files \u{00B7} monthly daily average"
        );

        // Selecting the pending Holding yields only its unavailable row.
        let selected =
            platform_report_value(&bindings, "2026-09", Some("h002"), &data).expect("report");
        assert_eq!(selected["data"]["holdings"].as_array().expect("h").len(), 0);
        assert_eq!(selected["data"]["items"].as_array().expect("i").len(), 0);
        assert_eq!(selected["data"]["accounts"], report["accounts"]);
        assert_eq!(selected["data"]["unavailable"][0]["holdingId"], "h002");
    }

    #[test]
    fn holding_value_owner_view_matches_read_holding_usage() {
        let binding = binding("h001", "acme", "Acme Group");
        let data = holding_fixture();
        let value = holding_report_value(&binding, "2026-09", 10_000, 20_000, None, true, &data)
            .expect("report");
        let report = &value["data"];
        assert_eq!(report["scope"], "holding");
        let holding = &report["holdings"][0];
        assert_eq!(
            holding["totals"]["ai"],
            serde_json::json!({"requests": 2, "inputTokens": 15, "outputTokens": 3})
        );
        assert_eq!(
            holding["totals"]["storage"],
            serde_json::json!({"bytes": 1000, "fileCount": 1, "averageDailyBytes": 1050})
        );
        assert_eq!(
            holding["meterCoverage"],
            serde_json::json!({"ai": "measured", "storage": "partial", "seat": "measured", "unreconciledOriginals": 1})
        );
        assert_eq!(
            holding["seatUsage"],
            serde_json::json!({
                "monthly": {"status": "measured", "distinctUsers": 2, "activeSeatMilliseconds": 12345},
                "activeNow": {"status": "measured", "count": 7, "asOf": 9999},
            })
        );
        // Storage coverage stays partial (one unreconciled original).
        assert_eq!(
            holding["sandboxStoragePreview"],
            serde_json::json!({"status": "unpriced", "amountSatang": null})
        );
        let companies = holding["companies"].as_array().expect("companies");
        assert_eq!(companies[0]["companyName"], "Acme Co");
        assert_eq!(companies[1]["companyName"], "Beta Co");
        assert_eq!(companies[0]["branches"][0]["branchName"], "Bangkok");
        assert_eq!(
            companies[0]["unassigned"]["storage"]["averageDailyBytes"],
            250
        );

        let items = report["items"].as_array().expect("items");
        let ids: Vec<&str> = items
            .iter()
            .map(|item| item["id"].as_str().expect("id"))
            .collect();
        assert_eq!(
            ids,
            ["st-1", "st-2", "ai-1", "ai-2"],
            "occurredAt desc, id asc"
        );
        let ai1 = &items[2];
        assert_eq!(ai1["source"], "extract \u{00B7} gpt-x \u{00B7} Succeeded");
        assert_eq!(ai1["model"], "gw-model");
        assert_eq!(ai1["quantity"], 8);
        assert_eq!(ai1["requestStatus"], "succeeded");
        assert_eq!(ai1["costStatus"], "verified");
        assert_eq!(ai1["pricingStatus"], "unpriced");
        let expected_key = hex::encode(Sha256::digest("h001\u{0000}ai-1\u{0000}stmt-1".as_bytes()));
        assert_eq!(ai1["costEvidenceKey"], expected_key);
        let st1 = &items[0];
        assert_eq!(st1["averageDailyBytes"], 800);
        assert_eq!(st1["byteMilliseconds"], "8000000");
        assert_eq!(st1["activeFrom"], 12_000);
        assert_eq!(st1["activeUntil"], 20_000);
        assert_eq!(st1["activeAtPeriodEnd"], true);
        assert_eq!(st1["costStatus"], "not_applicable");
        assert!(st1.get("fundingSource").is_none());
        assert!(st1.get("inputTokens").is_none());
        let ai2 = &items[3];
        assert_eq!(ai2["pricingStatus"], "byok");
        assert_eq!(ai2["costStatus"], "not_applicable");
        assert_eq!(ai2["requestStatus"], "failed");
        assert_eq!(ai2["provider"], serde_json::Value::Null);
        assert_eq!(ai2["costEvidenceKey"], serde_json::Value::Null);
    }

    #[test]
    fn holding_value_branch_view_strips_billing_fields() {
        let binding = binding("h001", "acme", "Acme Group");
        // The reader already scoped facts to the branch, as the route does.
        let mut data = holding_fixture();
        data.ai.retain(|row| row.branch_id.as_deref() == Some("b1"));
        data.storage
            .retain(|row| row.branch_id.as_deref() == Some("b1"));
        let value = holding_report_value(
            &binding,
            "2026-09",
            10_000,
            20_000,
            Some("b1"),
            false,
            &data,
        )
        .expect("report");
        let report = &value["data"];
        assert_eq!(report["scope"], "branch");
        let holding = &report["holdings"][0];
        assert!(holding.get("sandboxStoragePreview").is_none());
        assert!(holding.get("seatUsage").is_none());
        assert!(holding["meterCoverage"].get("seat").is_none());
        assert_eq!(holding["meterCoverage"]["ai"], "measured");
        assert!(
            holding["totals"]["storage"]
                .get("averageDailyBytes")
                .is_none()
        );
        assert_eq!(holding["totals"]["storage"]["bytes"], 1000);
        assert_eq!(
            holding["companies"][0]["branches"][0]["totals"]["storage"],
            serde_json::json!({"bytes": 1000, "fileCount": 1})
        );
        let items = report["items"].as_array().expect("items");
        assert_eq!(items.len(), 2);
        for item in items {
            assert!(item.get("pricingStatus").is_none(), "{item}");
            assert!(item.get("fundingSource").is_none(), "{item}");
            assert!(item.get("costStatus").is_none(), "{item}");
            assert!(item.get("averageDailyBytes").is_none(), "{item}");
            assert!(item.get("model").is_none(), "{item}");
        }
        let ai = items.iter().find(|item| item["id"] == "ai-1").expect("ai");
        assert_eq!(ai["requestStatus"], "succeeded");
        assert_eq!(ai["inputTokens"], 5);
    }

    #[test]
    fn report_query_is_bounded_and_closed() {
        let (month, holding) =
            report_query(Some("month=2026-10&holdingId=h-1"), true).expect("query");
        assert_eq!(
            (month.as_deref(), holding.as_deref()),
            (Some("2026-10"), Some("h-1"))
        );
        // An unknown selection token passes the query layer; the route 404s it.
        let (_, holding) = report_query(Some("holdingId=nope"), true).expect("query");
        assert_eq!(holding.as_deref(), Some("nope"));
        assert_eq!(
            report_query(Some("holdingId=h-1"), false).unwrap_err().code,
            "USAGE_REPORT_REQUEST_INVALID"
        );
        // Empty/bare values mirror `searchParams.get`: an empty month stays
        // Some("") so month resolution reports INVALID_MONTH, and an empty
        // holdingId is the handler's falsy no-selection.
        let (month, holding) = report_query(Some("month="), true).expect("empty month");
        assert_eq!((month.as_deref(), holding.as_deref()), (Some(""), None));
        let (month, holding) = report_query(Some("month"), true).expect("bare month");
        assert_eq!((month.as_deref(), holding.as_deref()), (Some(""), None));
        let (month, holding) = report_query(Some("holdingId="), true).expect("empty holding");
        assert_eq!((month.as_deref(), holding.as_deref()), (None, None));
        let (_, holding) = report_query(Some("holdingId"), true).expect("bare holding");
        assert_eq!(holding.as_deref(), None);
        let wide = format!("holdingId={}", "ก".repeat(200));
        assert!(wide.chars().count() <= 256 && wide.len() > 256);
        let (_, holding) = report_query(Some(&wide), true).expect("scalar query bound");
        assert_eq!(holding.as_deref(), Some("ก".repeat(200).as_str()));
        let over = format!("holdingId={}&month={}", "ก".repeat(200), "ก".repeat(60));
        assert!(over.chars().count() > 256);
        assert_eq!(
            report_query(Some(&over), true).unwrap_err().code,
            "USAGE_REPORT_REQUEST_INVALID"
        );
        for bad in [
            "month=2026-10&month=2026-10",
            "month=2026-10&scope=x",
            "month=%32%30%32%36",
            "holdingId=h-1&holdingId=h-1",
            "holdingId=&holdingId=h-1",
        ] {
            assert_eq!(
                report_query(Some(bad), true).unwrap_err().code,
                "USAGE_REPORT_REQUEST_INVALID",
                "{bad}"
            );
        }
    }

    #[test]
    fn holding_statements_keep_lane37_columns_with_one_extra_bind() {
        for sql in [
            SQL_SNAPSHOTS_BY_HOLDING_PG,
            SQL_METERS_BY_HOLDING_PG,
            SQL_CURRENT_BY_HOLDING_PG,
        ] {
            assert!(sql.starts_with("SELECT "), "{sql}");
            assert_eq!(sql.matches("$1").count(), 1, "{sql}");
            assert_eq!(sql.matches("$2").count(), 1, "{sql}");
            assert!(sql.contains("holding_id=$2"), "{sql}");
            assert!(!sql.contains('?'), "{sql}");
            assert!(!sql.contains("INSERT"), "{sql}");
        }
        assert!(SQL_METERS_BY_HOLDING_PG.contains("units_json::text units_json"));
        assert!(SQL_METERS_BY_HOLDING_PG.contains("byte_milliseconds::text byte_milliseconds"));
    }

    #[test]
    fn platform_holding_statements_extend_the_lane37_columns_by_one_bind() {
        // `PgPlatformUsageRead` switches statement family on the route's
        // `holdingId` selection; the lane-37 base statements are pinned in
        // `native_lane_37::postgres`, so pin here that each holding-filtered
        // variant is its base statement plus exactly the one extra bind —
        // same columns, same order, nothing else moving.
        for (base, filtered) in [
            (SQL_PROJECTION_SNAPSHOTS_PG, SQL_SNAPSHOTS_BY_HOLDING_PG),
            (SQL_PROJECTION_METERS_PG, SQL_METERS_BY_HOLDING_PG),
            (SQL_PROJECTION_CURRENT_PG, SQL_CURRENT_BY_HOLDING_PG),
        ] {
            assert_eq!(
                filtered,
                base.replace("WHERE month=$1", "WHERE month=$1 AND holding_id=$2"),
                "{filtered}"
            );
        }
    }

    #[test]
    fn error_status_mapping_is_closed() {
        assert_eq!(
            status(FailureKind::InvalidInput),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            status(FailureKind::Unavailable),
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert_eq!(status(FailureKind::NotFound), StatusCode::NOT_FOUND);
        assert_eq!(customer_holding_missing().code, "NOT_FOUND");
        assert_eq!(customer_holding_missing().kind, FailureKind::NotFound);
    }

    // -- HTTP layer -----------------------------------------------------------

    type HoldingSeen = Arc<Mutex<Option<(String, i64, i64, Option<String>)>>>;
    type PlatformSeen = Arc<Mutex<Option<(String, String, Option<String>)>>>;

    struct StubHolding {
        data: HoldingUsageData,
        seen: HoldingSeen,
    }

    impl HoldingUsageRead for StubHolding {
        fn usage<'a>(
            &'a self,
            binding: &'a UsageBinding,
            _month: &'a str,
            start: i64,
            end: i64,
            branch_id: Option<&'a str>,
        ) -> UsageReportFuture<'a, HoldingUsageData> {
            *self.seen.lock().expect("seen") =
                Some((binding.id.clone(), start, end, branch_id.map(str::to_owned)));
            Box::pin(async move { Ok(self.data.clone()) })
        }
    }

    struct StubPlatform {
        data: PlatformProjectionData,
        seen: PlatformSeen,
    }

    impl PlatformUsageRead for StubPlatform {
        fn projection<'a>(
            &'a self,
            month: &'a str,
            current_month: &'a str,
            holding_id: Option<&'a str>,
        ) -> UsageReportFuture<'a, PlatformProjectionData> {
            *self.seen.lock().expect("seen") = Some((
                month.to_owned(),
                current_month.to_owned(),
                holding_id.map(str::to_owned),
            ));
            Box::pin(async move { Ok(self.data.clone()) })
        }
    }

    fn fixed_now() -> i64 {
        month_bounds("2026-11").expect("nov").0 + 10 * DAY_MS
    }

    fn test_router(holding_seen: HoldingSeen, platform_seen: PlatformSeen) -> Router {
        let (bindings, platform_data) = platform_fixture();
        router_with_clock(
            vec![UsageHoldingTarget {
                host: "acme.jesadakorn.com".to_owned(),
                holding_slug: "acme".to_owned(),
                holding_id: "h001".to_owned(),
                holding_name: "Acme Group".to_owned(),
                reader: Arc::new(StubHolding {
                    data: holding_fixture(),
                    seen: holding_seen,
                }),
            }],
            vec![UsagePlatformTarget {
                host: "admin.jesadakorn.com".to_owned(),
                bindings,
                reader: Arc::new(StubPlatform {
                    data: platform_data,
                    seen: platform_seen,
                }),
            }],
            Arc::new(fixed_now),
        )
        .expect("router")
    }

    fn holding_target(seen: HoldingSeen) -> UsageHoldingTarget {
        UsageHoldingTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            holding_id: "h001".to_owned(),
            holding_name: "Acme Group".to_owned(),
            reader: Arc::new(StubHolding {
                data: HoldingUsageData::default(),
                seen,
            }),
        }
    }

    fn platform_target(seen: PlatformSeen) -> UsagePlatformTarget {
        UsagePlatformTarget {
            host: "admin.jesadakorn.com".to_owned(),
            bindings: vec![binding("h001", "acme", "Acme Group")],
            reader: Arc::new(StubPlatform {
                data: PlatformProjectionData::default(),
                seen,
            }),
        }
    }

    #[test]
    fn configuration_requires_exact_distinct_targets() {
        let seen_h: HoldingSeen = Arc::new(Mutex::new(None));
        let seen_p: PlatformSeen = Arc::new(Mutex::new(None));
        let clock: Arc<dyn Fn() -> i64 + Send + Sync> = Arc::new(fixed_now);
        assert!(
            router_with_clock(
                vec![holding_target(seen_h.clone())],
                vec![platform_target(seen_p.clone())],
                clock.clone(),
            )
            .is_ok()
        );
        assert_eq!(
            router_with_clock(vec![], vec![], clock.clone())
                .unwrap_err()
                .code,
            "USAGE_REPORT_CONFIG_INVALID"
        );
        assert_eq!(
            router_with_clock(
                vec![
                    holding_target(seen_h.clone()),
                    holding_target(seen_h.clone())
                ],
                vec![],
                clock.clone(),
            )
            .unwrap_err()
            .code,
            "USAGE_REPORT_CONFIG_INVALID"
        );
        assert_eq!(
            router_with_clock(
                vec![],
                vec![
                    platform_target(seen_p.clone()),
                    platform_target(seen_p.clone())
                ],
                clock.clone(),
            )
            .unwrap_err()
            .code,
            "USAGE_REPORT_CONFIG_INVALID"
        );
        let mut bad = holding_target(seen_h.clone());
        bad.holding_slug = "Acme".to_owned();
        assert_eq!(
            router_with_clock(vec![bad], vec![], clock.clone())
                .unwrap_err()
                .code,
            "USAGE_REPORT_CONFIG_INVALID"
        );
        let mut dup = platform_target(seen_p.clone());
        dup.bindings.push(binding("h001", "acme-again", "Again"));
        assert_eq!(
            router_with_clock(vec![], vec![dup], clock)
                .unwrap_err()
                .code,
            "USAGE_REPORT_CONFIG_INVALID"
        );
        assert!(router_with_readers(vec![holding_target(seen_h)], vec![]).is_ok());
    }

    async fn http(addr: std::net::SocketAddr, raw: &str) -> (u16, String, serde_json::Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        let json = serde_json::from_str(&body).unwrap_or(serde_json::Value::Null);
        (status, text, json)
    }

    async fn serve(router: Router) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        (addr, handle)
    }

    fn holding_request(
        slug: &str,
        query: &str,
        scope: Option<&str>,
        branch: Option<&str>,
    ) -> String {
        let scope_line = scope
            .map(|v| format!("x-erpx-context-scope: {v}\r\n"))
            .unwrap_or_default();
        let branch_line = branch
            .map(|v| format!("x-erpx-context-branch: {v}\r\n"))
            .unwrap_or_default();
        format!(
            "GET /api/v1/holdings/{slug}/usage{query} HTTP/1.1\r\nHost: acme.jesadakorn.com\r\nx-erpx-context-holding: h001\r\n{scope_line}{branch_line}Connection: close\r\n\r\n"
        )
    }

    fn platform_request(query: &str) -> String {
        format!(
            "GET /api/v1/platform/billing/usage{query} HTTP/1.1\r\nHost: admin.jesadakorn.com\r\nx-erpx-platform-role: platform_admin\r\nConnection: close\r\n\r\n"
        )
    }

    #[tokio::test]
    async fn holding_route_owner_and_branch_views_over_http() {
        let seen_h: HoldingSeen = Arc::new(Mutex::new(None));
        let seen_p: PlatformSeen = Arc::new(Mutex::new(None));
        let (addr, server) = serve(test_router(seen_h.clone(), seen_p)).await;

        let owner = http(
            addr,
            &holding_request("acme", "?month=2026-09", Some("holding"), None),
        )
        .await;
        assert_eq!(owner.0, 200);
        assert!(
            owner
                .1
                .to_ascii_lowercase()
                .contains("cache-control: private, no-store")
        );
        let report = &owner.2["data"];
        assert_eq!(report["scope"], "holding");
        assert_eq!(report["month"], "2026-09");
        assert_eq!(report["holdings"][0]["seatUsage"]["activeNow"]["count"], 7);
        let (seen_id, seen_start, seen_end, seen_branch) =
            seen_h.lock().expect("seen").clone().expect("captured");
        assert_eq!(seen_id, "h001");
        assert_eq!(
            (seen_start, seen_end),
            month_bounds("2026-09").expect("bounds")
        );
        assert_eq!(seen_branch, None);

        let branch = http(
            addr,
            &holding_request("acme", "?month=2026-09", Some("branch"), Some("b1")),
        )
        .await;
        assert_eq!(branch.0, 200);
        assert_eq!(branch.2["data"]["scope"], "branch");
        assert!(branch.2["data"]["holdings"][0].get("seatUsage").is_none());
        assert!(
            branch.2["data"]["holdings"][0]
                .get("sandboxStoragePreview")
                .is_none()
        );
        let seen_branch = seen_h.lock().expect("seen").clone().expect("captured").3;
        assert_eq!(seen_branch.as_deref(), Some("b1"));

        // Missing scope, branch scope without a branch, and a future month
        // all fail closed without reaching the reader.
        let no_scope = http(addr, &holding_request("acme", "", None, None)).await;
        assert_eq!(no_scope.0, 422);
        assert_eq!(no_scope.2["error"]["code"], "USAGE_REPORT_REQUEST_INVALID");
        let no_branch = http(addr, &holding_request("acme", "", Some("branch"), None)).await;
        assert_eq!(no_branch.0, 422);
        let future = http(
            addr,
            &holding_request("acme", "?month=2026-12", Some("holding"), None),
        )
        .await;
        assert_eq!(future.0, 422);
        assert_eq!(future.2["error"]["code"], "INVALID_MONTH");
        let crossed = http(
            addr,
            &holding_request("northstar", "", Some("holding"), None),
        )
        .await;
        assert_eq!(crossed.0, 404);
        assert_eq!(crossed.2["error"]["code"], "NOT_FOUND");
        server.abort();
    }

    #[tokio::test]
    async fn platform_route_selection_and_default_month_over_http() {
        let seen_h: HoldingSeen = Arc::new(Mutex::new(None));
        let seen_p: PlatformSeen = Arc::new(Mutex::new(None));
        let (addr, server) = serve(test_router(seen_h, seen_p.clone())).await;

        let all = http(addr, &platform_request("")).await;
        assert_eq!(all.0, 200);
        assert_eq!(all.2["data"]["month"], "2026-11", "clock's current month");
        assert_eq!(all.2["data"]["scope"], "platform");
        assert_eq!(all.2["data"]["holdings"].as_array().expect("h").len(), 1);
        assert_eq!(all.2["data"]["accounts"].as_array().expect("a").len(), 2);
        let seen = seen_p.lock().expect("seen").clone().expect("captured");
        assert_eq!(seen, ("2026-11".to_owned(), "2026-11".to_owned(), None));

        let selected = http(addr, &platform_request("?month=2026-09&holdingId=h002")).await;
        assert_eq!(selected.0, 200);
        assert_eq!(
            selected.2["data"]["holdings"].as_array().expect("h").len(),
            0
        );
        assert_eq!(selected.2["data"]["unavailable"][0]["holdingId"], "h002");
        assert_eq!(selected.2["data"]["accounts"], all.2["data"]["accounts"]);

        for query in ["?holdingId=nope", "?holdingId=h003"] {
            let missing = http(addr, &platform_request(query)).await;
            assert_eq!(missing.0, 404, "{query}");
            assert_eq!(missing.2["error"]["code"], "NOT_FOUND");
            assert_eq!(missing.2["error"]["message"], "Customer Holding not found.");
        }
        let dup = http(addr, &platform_request("?month=2026-09&month=2026-09")).await;
        assert_eq!(dup.0, 422);
        assert_eq!(dup.2["error"]["code"], "USAGE_REPORT_REQUEST_INVALID");

        // Empty/bare values mirror the TS handler: an empty month is
        // INVALID_MONTH, an empty holdingId selects the full report.
        for query in ["?month=", "?month"] {
            let empty = http(addr, &platform_request(query)).await;
            assert_eq!(empty.0, 422, "{query}");
            assert_eq!(empty.2["error"]["code"], "INVALID_MONTH", "{query}");
            assert_eq!(
                empty.2["error"]["message"],
                "Choose this month or an earlier month in YYYY-MM format.",
                "{query}"
            );
        }
        let unselected = http(addr, &platform_request("?holdingId=")).await;
        assert_eq!(unselected.0, 200);
        assert_eq!(unselected.2["data"]["accounts"], all.2["data"]["accounts"]);
        assert_eq!(
            unselected.2["data"]["holdings"]
                .as_array()
                .expect("h")
                .len(),
            1
        );
        server.abort();
    }

    #[tokio::test]
    async fn platform_role_gate_over_http() {
        let seen_h: HoldingSeen = Arc::new(Mutex::new(None));
        let seen_p: PlatformSeen = Arc::new(Mutex::new(None));
        let (addr, server) = serve(test_router(seen_h, seen_p)).await;
        let raw = |headers: &str| {
            format!(
                "GET /api/v1/platform/billing/usage HTTP/1.1\r\nHost: admin.jesadakorn.com\r\n{headers}Connection: close\r\n\r\n"
            )
        };
        let auditor = http(addr, &raw("x-erpx-platform-role: platform_auditor\r\n")).await;
        assert_eq!(auditor.0, 200);
        let support = http(addr, &raw("x-erpx-platform-role: platform_support\r\n")).await;
        assert_eq!(support.0, 403);
        assert_eq!(support.2["error"]["code"], "FORBIDDEN");
        assert_eq!(
            support.2["error"]["message"],
            "Platform billing permission required."
        );
        let missing = http(addr, &raw("")).await;
        assert_eq!(missing.0, 422);
        assert_eq!(missing.2["error"]["code"], "USAGE_REPORT_REQUEST_INVALID");
        let dup = http(
            addr,
            &raw("x-erpx-platform-role: platform_admin\r\nx-erpx-platform-role: platform_admin\r\n"),
        )
        .await;
        assert_eq!(dup.0, 422);
        assert_eq!(dup.2["error"]["code"], "USAGE_REPORT_REQUEST_INVALID");
        server.abort();
    }

    #[test]
    fn platform_company_order_uses_locale_compare_not_bytes() {
        // `localeCompare` orders "apple Co" before "Zebra Co"; byte order
        // reverses them, so this pins the collator-backed sort.
        let bindings = vec![binding("h001", "acme", "Acme Group")];
        let data = PlatformProjectionData {
            snapshots: vec![SnapshotHeaderFact {
                holding_id: "h001".to_owned(),
                ai_coverage: "measured".to_owned(),
                storage_coverage: "measured".to_owned(),
                seat_coverage: "unavailable".to_owned(),
                seat_source_count: 0,
                unreconciled_originals: 0,
                active_seat_count: None,
                active_seat_observed_at: None,
            }],
            meters: vec![
                meter_row(
                    "h001", "key-z", "c-z", "Zebra Co", None, None, "storage", 10, 0, 0, 10, true,
                    None, None,
                ),
                meter_row(
                    "h001", "key-a", "c-a", "apple Co", None, None, "storage", 20, 0, 0, 20, true,
                    None, None,
                ),
            ],
            current_snapshots: Vec::new(),
            seat_summaries: BTreeMap::new(),
        };
        let value = platform_report_value(&bindings, "2026-09", None, &data).expect("report");
        let companies = value["data"]["holdings"][0]["companies"]
            .as_array()
            .expect("companies");
        assert_eq!(companies.len(), 2);
        assert_eq!(companies[0]["companyName"], "apple Co");
        assert_eq!(companies[1]["companyName"], "Zebra Co");
    }

    #[test]
    fn holding_pg_statements_are_select_only_and_placeholder_bound() {
        for sql in [
            SQL_USAGE_NODES_PG,
            SQL_AI_USAGE_PG,
            SQL_STORED_ORIGINALS_PG,
            SQL_UNRECONCILED_ORIGINALS_PG,
            SQL_RECONCILIATION_PG,
            SQL_SEAT_CUTOFF_DEPENDENCY_PG,
            SQL_SEAT_CANDIDATES_PG,
            SQL_SEAT_ACCOUNTS_JSON_PG,
        ] {
            assert!(
                sql.trim_start().to_ascii_uppercase().starts_with("SELECT"),
                "{sql}"
            );
            assert!(!sql.contains('?'), "unbound placeholder in {sql}");
        }
        // Oracle texts pinned against the retained owner statements.
        assert_eq!(
            SQL_USAGE_NODES_PG,
            "SELECT id,kind,display_name,company_id FROM organization_nodes WHERE kind IN ('company','branch')"
        );
        assert_eq!(
            SQL_RECONCILIATION_PG,
            "SELECT ready FROM attachment_reconciliation_runs ORDER BY created_at DESC LIMIT 1"
        );
        // Textual bind order: AI [start, end, holding, branch, branch].
        for marker in [">=$1", "<$2", "holding_id=$3", "$4::text", "=$5"] {
            assert!(SQL_AI_USAGE_PG.contains(marker), "{marker}");
        }
        // Stored originals [end, start, branch, branch].
        for marker in [
            "created_at<$1",
            "destroyed_at>$2",
            "$3::text",
            "s.branch_id=$4",
        ] {
            assert!(SQL_STORED_ORIGINALS_PG.contains(marker), "{marker}");
        }
        // Unreconciled [end, branch, branch].
        for marker in ["created_at<$1", "$2::text", "s.branch_id=$3"] {
            assert!(SQL_UNRECONCILED_ORIGINALS_PG.contains(marker), "{marker}");
        }
        // Cutoff [end, start, start] over the unclamped month bounds.
        for marker in ["effective_at<$1", "restored_at>$2", "cancelled_at>$3"] {
            assert!(SQL_SEAT_CUTOFF_DEPENDENCY_PG.contains(marker), "{marker}");
        }
        // Candidates [asOf, asOf]; accounts one JSON id list.
        assert!(SQL_SEAT_CANDIDATES_PG.contains("iam_assignment_active(a.id,$1)"));
        assert!(SQL_SEAT_CANDIDATES_PG.contains("iam_principal_active(a.user_id,a.company_id,$2)"));
        assert!(SQL_SEAT_ACCOUNTS_JSON_PG.contains("jsonb_array_elements_text($1::jsonb)"));
    }

    #[test]
    fn active_seat_summary_mirrors_the_application_count() {
        let account = |status: Option<&str>, platform: bool| SeatAccountFact {
            status: status.map(str::to_owned),
            platform_identity: platform,
        };
        // No candidates measure zero without consulting account pages.
        assert_eq!(
            summarize_active_seats(42, 0, &[vec![account(None, false)]]),
            ActiveSeatSnapshot::measured(0, 42)
        );
        // A null status anywhere blocks the snapshot.
        assert_eq!(
            summarize_active_seats(
                42,
                2,
                &[vec![account(Some("active"), false), account(None, false)]],
            ),
            ActiveSeatSnapshot::unavailable()
        );
        // Active non-platform identities count across pages; disabled and
        // platform identities do not, and ids without rows add nothing.
        assert_eq!(
            summarize_active_seats(
                42,
                5,
                &[
                    vec![
                        account(Some("active"), false),
                        account(Some("disabled"), false),
                    ],
                    vec![
                        account(Some("active"), true),
                        account(Some("active"), false),
                    ],
                ],
            ),
            ActiveSeatSnapshot::measured(2, 42)
        );
    }
}
