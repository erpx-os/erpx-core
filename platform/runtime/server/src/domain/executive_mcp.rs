//! Pure domain for the native Executive MCP endpoint (`/api/mcp/executive`).
//!
//! Mirrors the retained TS contracts: `domain/executive/mcp.ts` (tool
//! schemas, `metricProjection`), `application/executive/mcp.ts`
//! (`boundedExecutiveResult`) and the canvas-domain `filtersSchema` /
//! `metricIds` / `breakdowns` lists. No IO: argument validation, metric
//! projection, result bounding and protocol-version negotiation only.
use erpx_platform_shared_server::public::BusinessError;
use serde::Serialize;
use serde_json::{Value, json};

pub const TOOL_RESULT_BYTES: usize = 128 * 1024;
pub const LATEST_PROTOCOL_VERSION: &str = "2025-11-25";
pub const SUPPORTED_PROTOCOL_VERSIONS: [&str; 5] = [
    LATEST_PROTOCOL_VERSION,
    "2025-06-18",
    "2025-03-26",
    "2024-11-05",
    "2024-10-07",
];
/// Modern-era (2026-07-28) peers negotiate through `server/discover`.
pub const MODERN_PROTOCOL_VERSION: &str = "2026-07-28";

pub const TOOL_NAMES: [&str; 5] = [
    "list_dashboards",
    "get_dashboard",
    "get_dashboard_data",
    "list_metrics",
    "query_metric",
];

pub fn tool_description(name: &str) -> &'static str {
    match name {
        "list_dashboards" => {
            "List owned and currently shared Executive dashboards. Use nextCursor to continue."
        }
        "get_dashboard" => "Read dashboard title, approved filters and analytical widget metadata.",
        "get_dashboard_data" => {
            "Read exact dashboard metrics and comparisons using existing recipient/distribution share rules. Shared dates can only be narrowed. When valueAvailable is false, total is a contract sentinel; never interpret it as a measured zero."
        }
        "list_metrics" => {
            "List Executive KPI definitions, supported breakdowns, availability and pending acceptance for the token's current role and scope."
        }
        "query_metric" => {
            "Read an authorized KPI for a date interval and supported breakdown. Exact integer totals are decimal strings. A report share does not grant additional KPI access."
        }
        _ => "",
    }
}

pub fn annotations() -> Value {
    json!({"readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false})
}

/// `metricIds` from `@erpx/platform-runtime-ui/lib/executive/canvas-domain`.
pub const METRIC_IDS: [&str; 94] = [
    "legal-records",
    "legal-contract-value",
    "legal-exposure",
    "active-legal-obligations",
    "active-legal-holds",
    "active-subscriptions",
    "overdue-invoices",
    "receivables",
    "payables",
    "invoiced-sales",
    "cash-receipts",
    "close-blockers",
    "sales-orders",
    "sales-fulfillment-rate",
    "sales-cancellations",
    "sales-cancellation-value",
    "purchase-orders",
    "open-po-receipts",
    "invoice-match-exceptions",
    "headcount",
    "approved-leave-duration",
    "authorized-overtime-duration",
    "payroll-summary",
    "my-tasks",
    "open-operations-exceptions",
    "exception-resolution-time",
    "operations-escalations",
    "inventory",
    "available-stock",
    "inventory-shortages",
    "inventory-movements",
    "pos-sales",
    "net-pos-sales",
    "pos-payment-mix",
    "hotel-rooms",
    "hotel-occupancy",
    "hotel-adr",
    "hotel-revpar",
    "hotel-guest-account-balance",
    "hotel-night-audit-blockers",
    "projects",
    "overdue-project-milestones",
    "project-actual-hours",
    "project-posted-cost",
    "project-dependency-blockers",
    "routines",
    "active-customers",
    "recent-customer-activity",
    "duplicate-reviews-pending",
    "identity-change-events",
    "open-support-tickets",
    "overdue-support-sla",
    "active-support-incidents",
    "active-assets",
    "asset-condition-location",
    "asset-retirements",
    "open-work-orders",
    "asset-downtime",
    "blocked-maintenance",
    "quality-holds",
    "quality-releases",
    "inspection-pass-rate",
    "opportunity-pipeline",
    "overdue-followups",
    "brand-profiles",
    "brand-profile-updates",
    "active-assignments",
    "pending-access-reviews",
    "active-organization-nodes",
    "pending-structure-changes",
    "marketing-lead-candidates",
    "marketing-engagement-events",
    "completed-manufacturing-orders",
    "manufacturing-orders-with-scrap",
    "production-cost",
    "planning-shortage-scenarios",
    "proposed-planning-recommendations",
    "capacity-feasible-recommendations",
    "open-ecommerce-carts",
    "completed-ecommerce-checkouts",
    "ecommerce-return-links",
    "ecommerce-fulfillment-links",
    "active-benefit-elections",
    "published-benefit-plans",
    "learning-completions",
    "overdue-required-learning",
    "open-requisitions",
    "application-stage-counts",
    "open-service-orders",
    "service-billing-releases",
    "field-visit-completion",
    "approved-agent-versions",
    "agent-invocation-outcomes",
    "collaboration-thread-activity",
];

/// `breakdowns` from the same canvas-domain list.
pub const BREAKDOWNS: [&str; 19] = [
    "default",
    "month",
    "status",
    "severity",
    "branch",
    "department",
    "level",
    "technician",
    "product",
    "property",
    "plan",
    "warehouse",
    "asset",
    "project",
    "owner",
    "activity-type",
    "movement-type",
    "age-band",
    "unit",
];

pub fn invalid_arguments() -> BusinessError {
    BusinessError::invalid(
        "INVALID_TOOL_ARGUMENTS",
        "The tool arguments do not match the declared schema.",
    )
}

pub fn result_too_large() -> BusinessError {
    BusinessError::invalid(
        "RESULT_TOO_LARGE",
        "The result metadata exceeds the MCP size limit. Choose a smaller dashboard.",
    )
}

pub fn cursor_invalid() -> BusinessError {
    BusinessError::invalid(
        "CURSOR_INVALID",
        "Use the nextCursor returned by query_metric.",
    )
}

/// Echo a supported legacy protocol version, else the latest supported.
pub fn negotiate_protocol_version(requested: Option<&str>) -> &'static str {
    match requested {
        Some(version) if SUPPORTED_PROTOCOL_VERSIONS.contains(&version) => {
            SUPPORTED_PROTOCOL_VERSIONS
                .iter()
                .find(|candidate| **candidate == version)
                .copied()
                .unwrap_or(LATEST_PROTOCOL_VERSION)
        }
        _ => LATEST_PROTOCOL_VERSION,
    }
}

// ---------------------------------------------------------------------------
// Filters (`filtersSchema`): defaults 2026-01-01 / 2026-12-31 / THB, strict
// keys, real ISO dates, `from <= to`, span at most 366 days.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Filters {
    pub from: String,
    pub to: String,
    pub currency: String,
}

const FILTER_KEYS: [&str; 3] = ["from", "to", "currency"];

fn check_filter_parts(from: &str, to: &str, currency: &str) -> Result<Filters, BusinessError> {
    if !valid_iso_date(from) || !valid_iso_date(to) {
        return Err(invalid_arguments());
    }
    if currency.len() != 3 || !currency.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(invalid_arguments());
    }
    if from > to || parse_day(to) - parse_day(from) > 366 {
        return Err(invalid_arguments());
    }
    Ok(Filters {
        from: from.to_owned(),
        to: to.to_owned(),
        currency: currency.to_owned(),
    })
}

/// Parse one `filtersSchema` value (absent parts take the zod defaults).
pub fn parse_filters_value(raw: &Value) -> Result<Filters, BusinessError> {
    let map = raw.as_object().ok_or_else(invalid_arguments)?;
    if map.keys().any(|k| !FILTER_KEYS.contains(&k.as_str())) {
        return Err(invalid_arguments());
    }
    let text = |key: &str| -> Result<Option<&str>, BusinessError> {
        match map.get(key) {
            None => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.as_str())),
            Some(_) => Err(invalid_arguments()),
        }
    };
    check_filter_parts(
        text("from")?.unwrap_or("2026-01-01"),
        text("to")?.unwrap_or("2026-12-31"),
        text("currency")?.unwrap_or("THB"),
    )
}

/// `defaultFilters(now)`: the whole UTC year containing `now` (ms), THB.
pub fn default_filters(now_ms: i64) -> Filters {
    let (year, _, _) = civil_from_days(now_ms.div_euclid(86_400_000));
    Filters {
        from: format!("{year:04}-01-01"),
        to: format!("{year:04}-12-31"),
        currency: "THB".to_owned(),
    }
}

fn valid_iso_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digits = |range: std::ops::Range<usize>| bytes[range].iter().all(|b| b.is_ascii_digit());
    if !digits(0..4) || !digits(5..7) || !digits(8..10) {
        return false;
    }
    let (year, month, day) = (
        value[..4].parse::<i64>().unwrap_or(0),
        value[5..7].parse::<i64>().unwrap_or(0),
        value[8..10].parse::<i64>().unwrap_or(0),
    );
    (1..=12).contains(&month) && day >= 1 && day <= days_in_month(year, month)
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                29
            } else {
                28
            }
        }
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

// Civil <-> epoch-day conversion (Howard Hinnant algorithms).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y_adj = if m <= 2 { y - 1 } else { y };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = y_adj - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn parse_day(value: &str) -> i64 {
    days_from_civil(
        value[..4].parse().unwrap_or(0),
        value[5..7].parse().unwrap_or(0),
        value[8..10].parse().unwrap_or(0),
    )
}

// ---------------------------------------------------------------------------
// Tool arguments (`executiveToolSchemas`, every object `.strict()`).
// `page` supplies limit (1..200, default 100) and cursor (string, max 180).
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolArguments {
    ListDashboards {
        limit: i64,
        cursor: Option<String>,
    },
    GetDashboard {
        dashboard_id: String,
    },
    GetDashboardData {
        dashboard_id: String,
        filters: Option<Filters>,
        row_limit: i64,
    },
    ListMetrics,
    QueryMetric {
        metric: String,
        filters: Filters,
        breakdown: String,
        limit: i64,
        cursor: Option<String>,
    },
}

fn object_arg(raw: &Value) -> Result<&serde_json::Map<String, Value>, BusinessError> {
    raw.as_object().ok_or_else(invalid_arguments)
}

fn strict_keys(
    map: &serde_json::Map<String, Value>,
    allowed: &[&str],
) -> Result<(), BusinessError> {
    if map.keys().any(|k| !allowed.contains(&k.as_str())) {
        return Err(invalid_arguments());
    }
    Ok(())
}

fn page_limit(map: &serde_json::Map<String, Value>) -> Result<i64, BusinessError> {
    match map.get("limit") {
        None => Ok(100),
        Some(value) => int_range(value, 1, 200),
    }
}

fn page_cursor(map: &serde_json::Map<String, Value>) -> Result<Option<String>, BusinessError> {
    match map.get("cursor") {
        None => Ok(None),
        Some(Value::String(s)) if s.chars().count() <= 180 => Ok(Some(s.clone())),
        Some(_) => Err(invalid_arguments()),
    }
}

fn int_range(value: &Value, min: i64, max: i64) -> Result<i64, BusinessError> {
    match value.as_i64() {
        Some(n) if value.is_i64() && (min..=max).contains(&n) => Ok(n),
        _ => Err(invalid_arguments()),
    }
}

fn dashboard_id(map: &serde_json::Map<String, Value>) -> Result<String, BusinessError> {
    match map.get("dashboardId") {
        Some(Value::String(s)) if !s.is_empty() && s.chars().count() <= 180 => Ok(s.clone()),
        _ => Err(invalid_arguments()),
    }
}

/// Parse one tool call's arguments under its strict schema. A missing
/// `arguments` object arrives here as `{}` (the TS handler defaults it).
pub fn parse_tool_arguments(name: &str, raw: &Value) -> Result<ToolArguments, BusinessError> {
    let map = object_arg(raw)?;
    match name {
        "list_dashboards" => {
            strict_keys(map, &["limit", "cursor"])?;
            Ok(ToolArguments::ListDashboards {
                limit: page_limit(map)?,
                cursor: page_cursor(map)?,
            })
        }
        "get_dashboard" => {
            strict_keys(map, &["dashboardId"])?;
            Ok(ToolArguments::GetDashboard {
                dashboard_id: dashboard_id(map)?,
            })
        }
        "get_dashboard_data" => {
            strict_keys(map, &["dashboardId", "filters", "rowLimit"])?;
            let filters = match map.get("filters") {
                None => None,
                Some(value) => Some(parse_filters_value(value)?),
            };
            let row_limit = match map.get("rowLimit") {
                None => 100,
                Some(value) => int_range(value, 1, 200)?,
            };
            Ok(ToolArguments::GetDashboardData {
                dashboard_id: dashboard_id(map)?,
                filters,
                row_limit,
            })
        }
        "list_metrics" => {
            strict_keys(map, &[])?;
            Ok(ToolArguments::ListMetrics)
        }
        "query_metric" => {
            strict_keys(map, &["metric", "filters", "breakdown", "limit", "cursor"])?;
            let metric = match map.get("metric") {
                Some(Value::String(s)) if METRIC_IDS.contains(&s.as_str()) => s.clone(),
                _ => return Err(invalid_arguments()),
            };
            let filters = match map.get("filters") {
                Some(value) => parse_filters_value(value)?,
                None => return Err(invalid_arguments()),
            };
            let breakdown = match map.get("breakdown") {
                None => "default".to_owned(),
                Some(Value::String(s)) if BREAKDOWNS.contains(&s.as_str()) => s.clone(),
                Some(_) => return Err(invalid_arguments()),
            };
            Ok(ToolArguments::QueryMetric {
                metric,
                filters,
                breakdown,
                limit: page_limit(map)?,
                cursor: page_cursor(map)?,
            })
        }
        _ => Err(invalid_arguments()),
    }
}

/// The `query_metric` offset cursor: `0` or 1-8 digits without a leading
/// zero (`/^(0|[1-9]\d{0,7})$/`); absent means the first page.
pub fn parse_cursor_offset(cursor: Option<&str>) -> Result<usize, BusinessError> {
    let Some(cursor) = cursor else {
        return Ok(0);
    };
    let valid = match cursor {
        "0" => true,
        value => {
            !value.is_empty()
                && value.len() <= 8
                && !value.starts_with('0')
                && value.bytes().all(|b| b.is_ascii_digit())
        }
    };
    if !valid {
        return Err(cursor_invalid());
    }
    cursor.parse::<usize>().map_err(|_| cursor_invalid())
}

// ---------------------------------------------------------------------------
// Metric projection and the bounded tool result (128 KiB).
// ---------------------------------------------------------------------------

fn is_metric_group(value: &Value) -> bool {
    let Some(map) = value.as_object() else {
        return false;
    };
    map.get("schemaVersion").and_then(Value::as_i64) == Some(2)
        && map.get("rows").is_some_and(Value::is_array)
        && map.get("pagination").is_some_and(Value::is_object)
}

fn group_rows_len(value: &Value) -> usize {
    value
        .get("rows")
        .and_then(Value::as_array)
        .map_or(0, Vec::len)
}

/// `metricProjection(data, limit, offset)`: keep every field, slice the
/// grouped rows, and stamp `valueAvailable` plus the pagination window.
pub fn metric_projection(data: &Value, limit: usize, offset: usize) -> Value {
    let mut out = data.clone();
    let Some(map) = out.as_object_mut() else {
        return out;
    };
    let status = map.get("status").and_then(Value::as_str).unwrap_or("");
    let available = !matches!(status, "unavailable" | "failed");
    let rows: Vec<Value> = map
        .get("rows")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let total = rows.len();
    let page: Vec<Value> = rows.iter().skip(offset).take(limit).cloned().collect();
    let returned = page.len();
    map.insert("valueAvailable".to_owned(), json!(available));
    map.insert("rows".to_owned(), Value::Array(page));
    map.insert(
        "pagination".to_owned(),
        json!({
            "offset": offset,
            "returned": returned,
            "totalRows": total,
            "truncated": offset + limit < total,
            // TS renders nextCursor as a decimal string.
            "nextCursor": if offset + limit < total {
                json!((offset + limit).to_string())
            } else {
                Value::Null
            },
        }),
    );
    out
}

fn byte_len(value: &Value) -> usize {
    serde_json::to_string(value).map_or(usize::MAX, |s| s.len())
}

fn largest_group_mut<'a>(value: &'a mut Value, best: &mut Option<&'a mut Value>) {
    if is_metric_group(value) && group_rows_len(value) > 0 {
        let take = match best.as_ref() {
            None => true,
            Some(current) => group_rows_len(value) > group_rows_len(current),
        };
        if take {
            *best = Some(value);
        }
        return;
    }
    match value {
        Value::Object(map) => {
            for child in map.values_mut() {
                largest_group_mut(child, best);
            }
        }
        Value::Array(items) => {
            for child in items.iter_mut() {
                largest_group_mut(child, best);
            }
        }
        _ => {}
    }
}

/// `boundedExecutiveResult`: trim grouped rows only, halving the largest
/// group per round, until the payload fits 128 KiB. Totals stay complete.
pub fn bounded_executive_result(data: Value) -> Result<Value, BusinessError> {
    if byte_len(&data) <= TOOL_RESULT_BYTES {
        return Ok(data);
    }
    let mut copy = data;
    if let Some(map) = copy.as_object_mut() {
        map.insert("truncated".to_owned(), json!(true));
        map.insert(
            "truncationReason".to_owned(),
            json!("Grouped rows were limited to keep the result within 128 KiB. Totals remain complete. Use query_metric for paginated groups within your own KPI permissions."),
        );
    }
    while byte_len(&copy) > TOOL_RESULT_BYTES {
        let mut largest: Option<&mut Value> = None;
        largest_group_mut(&mut copy, &mut largest);
        let Some(group) = largest else {
            return Err(result_too_large());
        };
        let Some(map) = group.as_object_mut() else {
            return Err(result_too_large());
        };
        let keep = map
            .get("rows")
            .and_then(Value::as_array)
            .map_or(0, Vec::len)
            / 2;
        if let Some(rows) = map.get_mut("rows").and_then(Value::as_array_mut) {
            rows.truncate(keep);
        }
        let offset = map
            .get("pagination")
            .and_then(|p| p.get("offset"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        if let Some(pagination) = map.get_mut("pagination").and_then(Value::as_object_mut) {
            pagination.insert("returned".to_owned(), json!(keep));
            pagination.insert("truncated".to_owned(), json!(true));
            pagination.insert(
                "nextCursor".to_owned(),
                if keep > 0 {
                    json!((offset + keep as u64).to_string())
                } else {
                    Value::Null
                },
            );
        }
    }
    Ok(copy)
}

fn filters_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "from": {"type": "string", "format": "date", "default": "2026-01-01"},
            "to": {"type": "string", "format": "date", "default": "2026-12-31"},
            "currency": {"type": "string", "pattern": "^[A-Z]{3}$", "default": "THB"}
        },
        "additionalProperties": false
    })
}

fn page_properties() -> Value {
    json!({
        "limit": {"type": "integer", "minimum": 1, "maximum": 200, "default": 100},
        "cursor": {"type": "string", "maxLength": 180}
    })
}

/// The JSON Schema advertised for one tool in `tools/list`.
pub fn tool_input_schema(name: &str) -> Value {
    match name {
        "list_dashboards" => json!({
            "type": "object",
            "properties": page_properties(),
            "additionalProperties": false
        }),
        "get_dashboard" => json!({
            "type": "object",
            "properties": {"dashboardId": {"type": "string", "minLength": 1, "maxLength": 180}},
            "required": ["dashboardId"],
            "additionalProperties": false
        }),
        "get_dashboard_data" => json!({
            "type": "object",
            "properties": {
                "dashboardId": {"type": "string", "minLength": 1, "maxLength": 180},
                "filters": filters_input_schema(),
                "rowLimit": {"type": "integer", "minimum": 1, "maximum": 200, "default": 100}
            },
            "required": ["dashboardId"],
            "additionalProperties": false
        }),
        "list_metrics" => json!({
            "type": "object",
            "properties": {},
            "additionalProperties": false
        }),
        "query_metric" => json!({
            "type": "object",
            "properties": {
                "metric": {"type": "string", "enum": &METRIC_IDS[..]},
                "filters": filters_input_schema(),
                "breakdown": {"type": "string", "enum": &BREAKDOWNS[..], "default": "default"},
                "limit": {"type": "integer", "minimum": 1, "maximum": 200, "default": 100},
                "cursor": {"type": "string", "maxLength": 180}
            },
            "required": ["metric", "filters"],
            "additionalProperties": false
        }),
        _ => json!({"type": "object", "additionalProperties": false}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn argument_schemas_are_strict_with_ts_defaults() {
        assert_eq!(
            parse_tool_arguments("list_dashboards", &json!({})).unwrap(),
            ToolArguments::ListDashboards {
                limit: 100,
                cursor: None
            }
        );
        assert!(parse_tool_arguments("list_dashboards", &json!({"limit": 201})).is_err());
        assert!(parse_tool_arguments("list_dashboards", &json!({"limit": 1.5})).is_err());
        assert!(parse_tool_arguments("list_metrics", &json!({"companyId": "x"})).is_err());
        assert_eq!(
            parse_tool_arguments("list_metrics", &json!({})).unwrap(),
            ToolArguments::ListMetrics
        );
        // Arbitrary SQL / company arguments never parse (strict objects).
        assert!(
            parse_tool_arguments(
                "query_metric",
                &json!({"metric": "headcount", "filters": {}, "sql": "SELECT 1"})
            )
            .is_err()
        );
        assert!(
            parse_tool_arguments("query_metric", &json!({"metric": "nope", "filters": {}}))
                .is_err()
        );
        assert_eq!(
            parse_tool_arguments(
                "query_metric",
                &json!({"metric": "headcount", "filters": {"from": "2026-02-01"}})
            )
            .unwrap(),
            ToolArguments::QueryMetric {
                metric: "headcount".to_owned(),
                filters: Filters {
                    from: "2026-02-01".to_owned(),
                    to: "2026-12-31".to_owned(),
                    currency: "THB".to_owned(),
                },
                breakdown: "default".to_owned(),
                limit: 100,
                cursor: None,
            }
        );
    }

    #[test]
    fn filters_reject_unreal_dates_unknown_keys_and_long_ranges() {
        assert!(parse_filters_value(&json!({"from": "2026-02-30"})).is_err());
        assert!(parse_filters_value(&json!({"from": "2024-02-29", "to": "2024-03-31"})).is_ok());
        assert!(parse_filters_value(&json!({"currency": "thb"})).is_err());
        assert!(parse_filters_value(&json!({"branchId": "b-1"})).is_err());
        assert!(parse_filters_value(&json!({"from": "2026-01-01", "to": "2027-06-01"})).is_err());
        assert!(parse_filters_value(&json!({"from": "2026-12-31", "to": "2026-01-01"})).is_err());
        assert_eq!(
            parse_filters_value(&json!({})).unwrap(),
            Filters {
                from: "2026-01-01".to_owned(),
                to: "2026-12-31".to_owned(),
                currency: "THB".to_owned(),
            }
        );
    }

    #[test]
    fn cursor_offset_matches_the_ts_pattern() {
        assert_eq!(parse_cursor_offset(None).unwrap(), 0);
        assert_eq!(parse_cursor_offset(Some("0")).unwrap(), 0);
        assert_eq!(parse_cursor_offset(Some("42")).unwrap(), 42);
        assert_eq!(parse_cursor_offset(Some("12345678")).unwrap(), 12_345_678);
        for bad in ["", "00", "01", "123456789", "-1", "1.5", "abc"] {
            assert_eq!(
                parse_cursor_offset(Some(bad)).unwrap_err().code,
                "CURSOR_INVALID"
            );
        }
    }

    #[test]
    fn metric_projection_slices_rows_and_stamps_pagination() {
        let data = json!({
            "schemaVersion": 2, "metric": "headcount", "total": "3", "status": "ready",
            "rows": [{"label": "a", "value": "1"}, {"label": "b", "value": "1"}, {"label": "c", "value": "1"}]
        });
        let page = metric_projection(&data, 1, 1);
        assert_eq!(page["valueAvailable"], json!(true));
        assert_eq!(page["rows"].as_array().unwrap().len(), 1);
        assert_eq!(page["rows"][0]["label"], json!("b"));
        assert_eq!(page["pagination"]["offset"], json!(1));
        assert_eq!(page["pagination"]["returned"], json!(1));
        assert_eq!(page["pagination"]["totalRows"], json!(3));
        assert_eq!(page["pagination"]["truncated"], json!(true));
        assert_eq!(page["pagination"]["nextCursor"], json!("2"));
        assert_eq!(page["total"], json!("3"));
        let unavailable = metric_projection(&json!({"status": "unavailable", "rows": []}), 100, 0);
        assert_eq!(unavailable["valueAvailable"], json!(false));
        assert_eq!(unavailable["pagination"]["nextCursor"], Value::Null);
    }

    #[test]
    fn bounded_result_trims_largest_group_preserving_totals() {
        let row = json!({"label": "x".repeat(700), "value": "9007199254740993"});
        let rows: Vec<Value> = (0..400).map(|_| row.clone()).collect();
        let data = json!({
            "data": {"schemaVersion": 2, "total": "9007199254740993", "status": "ready",
                     "rows": rows,
                     "pagination": {"offset": 0, "returned": 400, "totalRows": 400, "truncated": false, "nextCursor": null}}
        });
        let bounded = bounded_executive_result(data).unwrap();
        assert!(byte_len(&bounded) <= TOOL_RESULT_BYTES);
        assert_eq!(bounded["truncated"], json!(true));
        let group = &bounded["data"];
        assert_eq!(group["total"], json!("9007199254740993"));
        assert!(group["rows"].as_array().unwrap().len() < 400);
        assert_eq!(group["pagination"]["totalRows"], json!(400));
        assert_eq!(group["pagination"]["truncated"], json!(true));
    }

    #[test]
    fn bounded_result_rejects_metadata_beyond_the_budget() {
        let data = json!({"blob": "x".repeat(TOOL_RESULT_BYTES + 1024)});
        assert_eq!(
            bounded_executive_result(data).unwrap_err().code,
            "RESULT_TOO_LARGE"
        );
    }

    #[test]
    fn protocol_negotiation_echoes_supported_versions_only() {
        assert_eq!(negotiate_protocol_version(Some("2025-06-18")), "2025-06-18");
        assert_eq!(negotiate_protocol_version(Some("2025-11-25")), "2025-11-25");
        assert_eq!(
            negotiate_protocol_version(Some("1999-01-01")),
            LATEST_PROTOCOL_VERSION
        );
        assert_eq!(negotiate_protocol_version(None), LATEST_PROTOCOL_VERSION);
    }

    #[test]
    fn default_filters_cover_the_utc_year() {
        // 2026-06-15T12:00:00Z in ms.
        let filters = default_filters(1_781_510_400_000);
        assert_eq!(filters.from, "2026-01-01");
        assert_eq!(filters.to, "2026-12-31");
        assert_eq!(filters.currency, "THB");
    }
}
