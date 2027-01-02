//! Pure domain for the native executive metric and evidence reads.
//!
//! Successor of the retained TypeScript `executive-metric-projections.ts` and
//! `executive-main-evidence-sources.ts`. This module owns the closed metric
//! set, the breakdown-to-read-kind selection, the date window and the row
//! shapes. It has no SQL, no HTTP and no I/O; the PostgreSQL adapter binds
//! the owner-read statements from `owner_read_sql`.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};

/// Closed executive metrics this owner serves.
pub const METRIC_DUPLICATE_REVIEWS_PENDING: &str = "duplicate-reviews-pending";
pub const METRIC_IDENTITY_CHANGE_EVENTS: &str = "identity-change-events";
pub const METRICS: [&str; 2] = [
    METRIC_DUPLICATE_REVIEWS_PENDING,
    METRIC_IDENTITY_CHANGE_EVENTS,
];

pub const RD_DUPLICATE_REVIEWS_PENDING: &str = "customer_authority_rd_duplicate_reviews_pending";
pub const RD_EXEC_DUPLICATE_READ: &str = "customer_authority_rd_exec_duplicate_read";
pub const RD_EXEC_DUPLICATE_SEARCH: &str = "customer_authority_rd_exec_duplicate_search";
pub const RD_EXEC_IDENTITY_READ: &str = "customer_authority_rd_exec_identity_read";
pub const RD_EXEC_IDENTITY_SEARCH: &str = "customer_authority_rd_exec_identity_search";
pub const RD_IDENTITY_CHANGE_EVENTS_ACTION: &str =
    "customer_authority_rd_identity_change_events_action";
pub const RD_IDENTITY_CHANGE_EVENTS_MONTH: &str =
    "customer_authority_rd_identity_change_events_month";

/// One day in milliseconds, added to the inclusive `to` date exactly as the
/// retired TypeScript window (`Date.parse(to) + 86400000`).
pub const DAY_MS: i64 = 86_400_000;
/// Search page bound: callers request at most this many rows; the adapter
/// binds `limit + 1` so the caller can detect a following page.
pub const MAX_EVIDENCE_LIMIT: u32 = 1_000;

pub fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "CUSTOMER_AUTHORITY_EXECUTIVE_INVALID",
        "Review the executive evidence request.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CUSTOMER_AUTHORITY_EXECUTIVE_UNAVAILABLE",
        "The executive evidence read is not available.",
    )
}

fn bounded(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 200 && !value.contains('\0')
}

/// Normalize a search string exactly as the retired callers did: an empty
/// query becomes a SQL NULL (`$n::text IS NULL` disables the predicate).
pub fn normalized_query(query: &str) -> Option<String> {
    if query.is_empty() {
        None
    } else {
        Some(query.to_owned())
    }
}

/// Closed date window `[from_ms, to_exclusive_ms)`; `to_exclusive_ms` is the
/// inclusive `to` day plus one day, matching the retired `+86400000`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExecutiveWindow {
    pub from_ms: i64,
    pub to_exclusive_ms: i64,
}

impl ExecutiveWindow {
    pub fn new(from_ms: i64, to_inclusive_ms: i64) -> Result<Self, BusinessError> {
        let to_exclusive_ms = to_inclusive_ms.checked_add(DAY_MS).ok_or_else(invalid)?;
        if from_ms >= to_exclusive_ms {
            return Err(invalid());
        }
        Ok(Self {
            from_ms,
            to_exclusive_ms,
        })
    }
}

/// The owner-read kind for one metric and breakdown. Mirrors the retired
/// selection byte-for-byte: `month` and `default` breakdowns read the month
/// series, every other breakdown reads the action series, and the pending
/// duplicate metric ignores the breakdown.
pub fn metric_kind(metric: &str, breakdown: &str) -> Result<&'static str, BusinessError> {
    if breakdown.chars().count() > 32 || breakdown.contains('\0') {
        return Err(invalid());
    }
    match metric {
        METRIC_DUPLICATE_REVIEWS_PENDING => Ok(RD_DUPLICATE_REVIEWS_PENDING),
        METRIC_IDENTITY_CHANGE_EVENTS => {
            if breakdown == "month" || breakdown == "default" {
                Ok(RD_IDENTITY_CHANGE_EVENTS_MONTH)
            } else {
                Ok(RD_IDENTITY_CHANGE_EVENTS_ACTION)
            }
        }
        _ => Err(invalid()),
    }
}

/// Bounded scope for one raw metric read (`{label,value}` rows).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExecutiveMetricQuery {
    pub company_id: String,
    pub metric: String,
    pub breakdown: String,
    pub window: ExecutiveWindow,
}

impl ExecutiveMetricQuery {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if !bounded(&self.company_id) || !METRICS.contains(&self.metric.as_str()) {
            return Err(invalid());
        }
        metric_kind(&self.metric, &self.breakdown)?;
        if self.window.from_ms >= self.window.to_exclusive_ms {
            return Err(invalid());
        }
        Ok(())
    }

    /// Owner-read kind to execute for this query.
    pub fn kind(&self) -> Result<&'static str, BusinessError> {
        metric_kind(&self.metric, &self.breakdown)
    }

    /// Positional binds in owner-read order: pending-duplicate reads bind
    /// `[company]`; identity-event reads bind `[company, from, toExclusive]`.
    pub fn binds(&self) -> Vec<Value> {
        if self.metric == METRIC_IDENTITY_CHANGE_EVENTS {
            json!([
                self.company_id,
                self.window.from_ms,
                self.window.to_exclusive_ms
            ])
            .as_array()
            .cloned()
            .unwrap_or_default()
        } else {
            json!([self.company_id])
                .as_array()
                .cloned()
                .unwrap_or_default()
        }
    }
}

/// One `{label,value}` metric row; `value` is the `count(*)::text` payload.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RawMetricRow {
    pub label: String,
    pub value: String,
}

impl RawMetricRow {
    pub fn to_json(&self) -> Value {
        json!({"label": self.label, "value": self.value})
    }
}

/// Pin the metric payload: every row carries a bounded label and a
/// non-negative integer text count, as the fixed `count(*)::text` SQL emits.
pub fn validate_metric_rows(rows: Vec<RawMetricRow>) -> Result<Vec<RawMetricRow>, BusinessError> {
    if rows
        .iter()
        .any(|row| !bounded(&row.label) || !matches!(row.value.parse::<i64>(), Ok(v) if v >= 0))
    {
        return Err(unavailable());
    }
    Ok(rows)
}

fn validate_limit(limit: u32) -> Result<(), BusinessError> {
    if limit == 0 || limit > MAX_EVIDENCE_LIMIT {
        return Err(invalid());
    }
    Ok(())
}

fn validate_cursor(at: Option<i64>, id: Option<&str>) -> Result<(), BusinessError> {
    if id.is_some_and(|v| !bounded(v)) {
        return Err(invalid());
    }
    if at.is_some_and(|v| v < 0) {
        return Err(invalid());
    }
    Ok(())
}

/// Duplicate-review evidence search scope. Binds mirror the retired caller:
/// `[company, query, query, at, at, at, cursorId, limit+1]`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DuplicateSearchQuery {
    pub company_id: String,
    pub query: Option<String>,
    pub cursor_updated_at: Option<i64>,
    pub cursor_id: Option<String>,
    pub limit: u32,
}

impl DuplicateSearchQuery {
    pub const KIND: &'static str = RD_EXEC_DUPLICATE_SEARCH;

    pub fn validate(&self) -> Result<(), BusinessError> {
        if !bounded(&self.company_id) || self.query.as_deref().is_some_and(|q| !bounded(q)) {
            return Err(invalid());
        }
        validate_cursor(self.cursor_updated_at, self.cursor_id.as_deref())?;
        validate_limit(self.limit)
    }

    /// Rows to bind: the caller-visible page plus one following row.
    pub fn bind_limit(&self) -> i64 {
        i64::from(self.limit) + 1
    }
}

/// Identity-change evidence search scope. Binds mirror the retired caller:
/// `[company, from, toExclusive, query, query, at, at, at, cursorId, limit+1]`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IdentitySearchQuery {
    pub company_id: String,
    pub window: ExecutiveWindow,
    pub query: Option<String>,
    pub cursor_at: Option<i64>,
    pub cursor_id: Option<String>,
    pub limit: u32,
}

impl IdentitySearchQuery {
    pub const KIND: &'static str = RD_EXEC_IDENTITY_SEARCH;

    pub fn validate(&self) -> Result<(), BusinessError> {
        if !bounded(&self.company_id) || self.query.as_deref().is_some_and(|q| !bounded(q)) {
            return Err(invalid());
        }
        if self.window.from_ms >= self.window.to_exclusive_ms {
            return Err(invalid());
        }
        validate_cursor(self.cursor_at, self.cursor_id.as_deref())?;
        validate_limit(self.limit)
    }

    pub fn bind_limit(&self) -> i64 {
        i64::from(self.limit) + 1
    }
}

/// One duplicate-review evidence row (exact retired SELECT aliases).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DuplicateReviewEvidenceRow {
    pub id: String,
    pub left_name: String,
    pub left_code: String,
    pub right_name: String,
    pub right_code: String,
    pub status: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub version: i64,
}

impl DuplicateReviewEvidenceRow {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id, "left_name": self.left_name, "left_code": self.left_code,
            "right_name": self.right_name, "right_code": self.right_code,
            "status": self.status, "created_at": self.created_at,
            "updated_at": self.updated_at, "version": self.version,
        })
    }
}

/// One identity-change evidence row (exact retired SELECT aliases).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IdentityChangeEvidenceRow {
    pub id: String,
    pub change_id: String,
    pub action: String,
    pub customer_version: i64,
    pub created_at: i64,
    pub version: i64,
    pub change_status: String,
    pub change_version: i64,
    pub customer_name: String,
    pub customer_code: String,
}

impl IdentityChangeEvidenceRow {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id, "change_id": self.change_id, "action": self.action,
            "customer_version": self.customer_version, "created_at": self.created_at,
            "version": self.version, "change_status": self.change_status,
            "change_version": self.change_version, "customer_name": self.customer_name,
            "customer_code": self.customer_code,
        })
    }
}

/// Point-read kinds, kept beside their search siblings for the adapter.
pub const DUPLICATE_READ_KIND: &str = RD_EXEC_DUPLICATE_READ;
pub const IDENTITY_READ_KIND: &str = RD_EXEC_IDENTITY_READ;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metric_kind_mirrors_retired_breakdown_selection() {
        assert_eq!(
            metric_kind(METRIC_DUPLICATE_REVIEWS_PENDING, "action").unwrap(),
            RD_DUPLICATE_REVIEWS_PENDING
        );
        assert_eq!(
            metric_kind(METRIC_IDENTITY_CHANGE_EVENTS, "month").unwrap(),
            RD_IDENTITY_CHANGE_EVENTS_MONTH
        );
        assert_eq!(
            metric_kind(METRIC_IDENTITY_CHANGE_EVENTS, "default").unwrap(),
            RD_IDENTITY_CHANGE_EVENTS_MONTH
        );
        assert_eq!(
            metric_kind(METRIC_IDENTITY_CHANGE_EVENTS, "action").unwrap(),
            RD_IDENTITY_CHANGE_EVENTS_ACTION
        );
        assert_eq!(
            metric_kind(METRIC_IDENTITY_CHANGE_EVENTS, "total").unwrap(),
            RD_IDENTITY_CHANGE_EVENTS_ACTION
        );
        assert_eq!(
            metric_kind("unknown", "month").unwrap_err().code,
            invalid().code
        );
    }

    #[test]
    fn window_adds_one_day_and_rejects_empty_ranges() {
        let window = ExecutiveWindow::new(1_000, 2_000).unwrap();
        assert_eq!(window.to_exclusive_ms, 2_000 + DAY_MS);
        assert!(ExecutiveWindow::new(2_000 + DAY_MS, 2_000).is_err());
        assert!(ExecutiveWindow::new(0, i64::MAX).is_err());
    }

    #[test]
    fn empty_query_normalizes_to_sql_null() {
        assert_eq!(normalized_query(""), None);
        assert_eq!(normalized_query("acme").as_deref(), Some("acme"));
    }

    #[test]
    fn metric_rows_require_non_negative_integer_text() {
        let ok = vec![RawMetricRow {
            label: "Pending reviews".into(),
            value: "3".into(),
        }];
        assert!(validate_metric_rows(ok).is_ok());
        for bad in [
            RawMetricRow {
                label: String::new(),
                value: "1".into(),
            },
            RawMetricRow {
                label: "x".into(),
                value: "-1".into(),
            },
            RawMetricRow {
                label: "x".into(),
                value: "many".into(),
            },
        ] {
            assert_eq!(
                validate_metric_rows(vec![bad]).unwrap_err().code,
                unavailable().code
            );
        }
    }

    #[test]
    fn search_scopes_validate_and_bind_limit_plus_one() {
        let dup = DuplicateSearchQuery {
            company_id: "company-1".into(),
            query: normalized_query(""),
            cursor_updated_at: None,
            cursor_id: None,
            limit: 25,
        };
        assert!(dup.validate().is_ok());
        assert_eq!(dup.bind_limit(), 26);
        let mut bad = dup.clone();
        bad.limit = 0;
        assert!(bad.validate().is_err());
        let mut bad = dup;
        bad.cursor_id = Some(String::new());
        assert!(bad.validate().is_err());
        let identity = IdentitySearchQuery {
            company_id: "company-1".into(),
            window: ExecutiveWindow::new(0, DAY_MS).unwrap(),
            query: Some("acme".into()),
            cursor_at: Some(5),
            cursor_id: Some("row-1".into()),
            limit: MAX_EVIDENCE_LIMIT,
        };
        assert!(identity.validate().is_ok());
        assert_eq!(identity.bind_limit(), i64::from(MAX_EVIDENCE_LIMIT) + 1);
    }

    #[test]
    fn metric_query_binds_match_retired_payloads() {
        let window = ExecutiveWindow::new(10, 20).unwrap();
        let pending = ExecutiveMetricQuery {
            company_id: "company-1".into(),
            metric: METRIC_DUPLICATE_REVIEWS_PENDING.into(),
            breakdown: "default".into(),
            window,
        };
        assert_eq!(pending.binds(), vec![json!("company-1")]);
        let events = ExecutiveMetricQuery {
            metric: METRIC_IDENTITY_CHANGE_EVENTS.into(),
            ..pending.clone()
        };
        assert_eq!(
            events.binds(),
            vec![json!("company-1"), json!(10), json!(20 + DAY_MS)]
        );
        assert!(pending.validate().is_ok());
    }

    #[test]
    fn bounds_count_unicode_scalars() {
        assert!(bounded(&"😀".repeat(200)));
        assert!(!bounded(&"ก".repeat(201)));
        assert!(metric_kind(METRIC_DUPLICATE_REVIEWS_PENDING, &"ก".repeat(32)).is_ok());
        assert!(metric_kind(METRIC_DUPLICATE_REVIEWS_PENDING, &"ก".repeat(33)).is_err());
    }
}
