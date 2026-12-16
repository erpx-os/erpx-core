//! Pure executive-report read contract, mirrored from the retained
//! TypeScript `platform/runtime/server/src/application/executive/reports.ts`,
//! `domain/executive/reports.ts`,
//! `platform/runtime/ui/src/lib/executive/canvas-domain.ts` (definition /
//! filters schemas, `metricKey`, `previousPeriod`) and the GET catch-all in
//! `products/apps/ui/src/routes/api/v1/holdings/[holdingSlug]/executive/[[...path]]/route.ts`.
//!
//! Only the READ application paths live here and in
//! [`crate::adapters::executive_report_http`]: library, view, data,
//! recipients, preview-contexts, transfer-candidates, generation history
//! and the AI-context gate. Writes (`create/save/restore/share/preview/
//! transfer/revoke/generate/cancel` POSTs), the SSE `events` stream, the
//! evidence search/read branches and the MCP tool execution stay on TS.
//! No SQL is executed here; owner statements live in
//! [`crate::adapters::executive_report_pg`].
use crate::domain::daily_plan::valid_iso_date;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::collections::HashSet;

/// TS `metricIds` (`canvas-domain.ts`), closed list in source order.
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

/// TS `breakdowns`, closed list.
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

pub const WIDGET_KINDS: [&str; 8] = [
    "kpi", "bar", "line", "area", "column", "table", "donut", "html",
];

fn validation(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

/// TS domain `missing()`.
pub fn missing() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "REPORT_NOT_FOUND",
        "This report is unavailable or has not been shared with you.",
    )
}

/// Stored-row corruption counterpart (TS throws while parsing stored JSON).
pub fn store_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "EXECUTIVE_REPORT_STORE_UNAVAILABLE",
        "The executive report could not be read.",
    )
}

// ---------------------------------------------------------------------------
// Filters (`filtersSchema`): defaults 2026-01-01 / 2026-12-31 / THB, strict
// keys, `from <= to`, span at most 366 days.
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
        return Err(validation("Invalid iso date"));
    }
    let ok_currency = currency.len() == 3 && currency.bytes().all(|b| b.is_ascii_uppercase());
    if !ok_currency {
        return Err(validation("Invalid currency"));
    }
    let span = parse_day(to) - parse_day(from);
    if from > to || span > 366 {
        return Err(validation("Choose a date range of up to one year."));
    }
    Ok(Filters {
        from: from.to_owned(),
        to: to.to_owned(),
        currency: currency.to_owned(),
    })
}

/// Filters from explicit parts, applying the zod defaults for absent parts.
pub fn parse_filters_parts(
    from: Option<&str>,
    to: Option<&str>,
    currency: Option<&str>,
) -> Result<Filters, BusinessError> {
    check_filter_parts(
        from.unwrap_or("2026-01-01"),
        to.unwrap_or("2026-12-31"),
        currency.unwrap_or("THB"),
    )
}

/// Stored `filters_json` parse (same schema, defaults for absent fields).
pub fn parse_filters_value(raw: &Value) -> Result<Filters, BusinessError> {
    let map = raw
        .as_object()
        .ok_or_else(|| validation("Expected object"))?;
    if map.keys().any(|k| !FILTER_KEYS.contains(&k.as_str())) {
        return Err(validation("Unexpected key"));
    }
    let text = |key: &str| -> Result<Option<&str>, BusinessError> {
        match map.get(key) {
            None => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.as_str())),
            Some(_) => Err(validation("Expected string")),
        }
    };
    parse_filters_parts(text("from")?, text("to")?, text("currency")?)
}

/// `filtersSchema.parse(Object.fromEntries(searchParams))` for
/// `GET {id}/data`: last duplicate wins, any other key is rejected.
pub fn parse_filters_query<'a, I>(pairs: I) -> Result<Filters, BusinessError>
where
    I: IntoIterator<Item = (&'a str, &'a str)>,
{
    let (mut from, mut to, mut currency) = (None, None, None);
    for (key, value) in pairs {
        match key {
            "from" => from = Some(value),
            "to" => to = Some(value),
            "currency" => currency = Some(value),
            _ => return Err(validation("Unexpected key")),
        }
    }
    parse_filters_parts(from, to, currency)
}

// Civil <-> epoch-day conversion (Howard Hinnant algorithms).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y_adj = if m <= 2 { y - 1 } else { y };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = y_adj - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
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

fn format_day(days: i64) -> String {
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

/// TS `previousPeriod`: same-length window immediately before `from`.
pub fn previous_period(filters: &Filters) -> Result<Filters, BusinessError> {
    let from = parse_day(&filters.from);
    let to = parse_day(&filters.to);
    let days = to - from + 1;
    let previous_to = from - 1;
    let previous_from = previous_to - (days - 1);
    check_filter_parts(
        &format_day(previous_from),
        &format_day(previous_to),
        &filters.currency,
    )
}

// ---------------------------------------------------------------------------
// Canvas definition (`definitionSchema` / `widgetSchema`): strict keys,
// zod defaults, English-label rule (trimmed, no Thai block).
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Widget {
    pub id: String,
    pub title: String,
    pub metric: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub html: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub css: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub breakdown: Option<String>,
    #[serde(rename = "comparePeriod", skip_serializing_if = "Option::is_none")]
    pub compare_period: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub columns: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<i64>,
    pub width: String,
    pub section: String,
    pub description: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Appearance {
    pub font: String,
    pub corners: String,
    pub surface: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Definition {
    pub title: String,
    pub description: String,
    pub theme: String,
    #[serde(rename = "colorMode", skip_serializing_if = "Option::is_none")]
    pub color_mode: Option<String>,
    pub accent: String,
    pub density: String,
    pub navigation: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub appearance: Option<Appearance>,
    pub widgets: Vec<Widget>,
}

/// TS `english`: `z.string().trim().max(500)` refined to reject Thai script.
fn english(raw: &str, max: usize) -> Result<String, BusinessError> {
    let text = raw.trim();
    if text.chars().count() > max {
        return Err(validation("String must contain at most 500 character(s)"));
    }
    if text.chars().any(|c| ('\u{0e00}'..='\u{0e7f}').contains(&c)) {
        return Err(validation("Use English for report labels."));
    }
    Ok(text.to_owned())
}

fn strict<'a>(
    map: Option<&'a Map<String, Value>>,
    allowed: &[&str],
) -> Result<&'a Map<String, Value>, BusinessError> {
    let map = map.ok_or_else(|| validation("Expected object"))?;
    if map.keys().any(|k| !allowed.contains(&k.as_str())) {
        return Err(validation("Unexpected key"));
    }
    Ok(map)
}

fn req_string(map: &Map<String, Value>, key: &str) -> Result<String, BusinessError> {
    map.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| validation("Expected string"))
}

fn opt_string(
    map: &Map<String, Value>,
    key: &str,
    max: usize,
) -> Result<Option<String>, BusinessError> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => {
            if s.chars().count() > max {
                return Err(validation("String must contain at most 12000 character(s)"));
            }
            Ok(Some(s.clone()))
        }
        Some(_) => Err(validation("Expected string")),
    }
}

fn enum_string(
    map: &Map<String, Value>,
    key: &str,
    allowed: &[&str],
    default: Option<&str>,
) -> Result<Option<String>, BusinessError> {
    match map.get(key) {
        None => Ok(default.map(str::to_owned)),
        Some(Value::String(s)) if allowed.contains(&s.as_str()) => Ok(Some(s.clone())),
        Some(_) => Err(validation("Invalid enum value")),
    }
}

fn opt_int(
    map: &Map<String, Value>,
    key: &str,
    min: i64,
    max: i64,
) -> Result<Option<i64>, BusinessError> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => {
            let n = value
                .as_i64()
                .ok_or_else(|| validation("Expected integer"))?;
            if !(min..=max).contains(&n) {
                return Err(validation("Number out of range"));
            }
            Ok(Some(n))
        }
    }
}

const WIDGET_KEYS: [&str; 13] = [
    "id",
    "title",
    "metric",
    "kind",
    "html",
    "css",
    "breakdown",
    "comparePeriod",
    "columns",
    "height",
    "width",
    "section",
    "description",
];

pub fn parse_widget(raw: &Value) -> Result<Widget, BusinessError> {
    let map = strict(raw.as_object(), &WIDGET_KEYS)?;
    let id = req_string(map, "id")?;
    if id.is_empty() || id.chars().count() > 80 {
        return Err(validation("String must contain at least 1 character(s)"));
    }
    let title = english(&req_string(map, "title")?, 500)?;
    if title.is_empty() {
        return Err(validation("String must contain at least 1 character(s)"));
    }
    let metric = req_string(map, "metric")?;
    if !METRIC_IDS.contains(&metric.as_str()) {
        return Err(validation("Invalid enum value"));
    }
    let kind = enum_string(map, "kind", &WIDGET_KINDS, Some("kpi"))?
        .ok_or_else(|| validation("Expected string"))?;
    let breakdown = enum_string(map, "breakdown", &BREAKDOWNS, None)?;
    let compare_period = enum_string(map, "comparePeriod", &["previous-period"], None)?;
    let section = match map.get("section") {
        None => "Overview".to_owned(),
        Some(Value::String(s)) => english(s, 80)?,
        Some(_) => return Err(validation("Expected string")),
    };
    let description = match map.get("description") {
        None => String::new(),
        Some(Value::String(s)) => english(s, 500)?,
        Some(_) => return Err(validation("Expected string")),
    };
    Ok(Widget {
        id,
        title,
        metric,
        kind,
        html: opt_string(map, "html", 12000)?,
        css: opt_string(map, "css", 12000)?,
        breakdown,
        compare_period,
        columns: opt_int(map, "columns", 2, 12)?,
        height: opt_int(map, "height", 240, 900)?,
        width: enum_string(map, "width", &["third", "half", "full"], Some("half"))?
            .ok_or_else(|| validation("Expected string"))?,
        section,
        description,
    })
}

const DEFINITION_KEYS: [&str; 9] = [
    "title",
    "description",
    "theme",
    "colorMode",
    "accent",
    "density",
    "navigation",
    "appearance",
    "widgets",
];

pub fn parse_definition(raw: &Value) -> Result<Definition, BusinessError> {
    let map = strict(raw.as_object(), &DEFINITION_KEYS)?;
    let title = english(&req_string(map, "title")?, 120)?;
    if title.is_empty() {
        return Err(validation("String must contain at least 1 character(s)"));
    }
    let description = match map.get("description") {
        None => String::new(),
        Some(Value::String(s)) => english(s, 500)?,
        Some(_) => return Err(validation("Expected string")),
    };
    let appearance = match map.get("appearance") {
        None | Some(Value::Null) => None,
        Some(Value::Object(a)) => {
            let a = strict(Some(a), &["font", "corners", "surface"])?;
            Some(Appearance {
                font: enum_string(a, "font", &["modern", "editorial", "mono"], None)?
                    .ok_or_else(|| validation("Expected string"))?,
                corners: enum_string(a, "corners", &["soft", "rounded", "square"], None)?
                    .ok_or_else(|| validation("Expected string"))?,
                surface: enum_string(a, "surface", &["flat", "elevated", "glass"], None)?
                    .ok_or_else(|| validation("Expected string"))?,
            })
        }
        Some(_) => return Err(validation("Expected object")),
    };
    let raw_widgets = map
        .get("widgets")
        .and_then(Value::as_array)
        .ok_or_else(|| validation("Expected array"))?;
    if raw_widgets.len() > 30 {
        return Err(validation("Array must contain at most 30 element(s)"));
    }
    let mut seen = HashSet::new();
    let mut widgets = Vec::with_capacity(raw_widgets.len());
    for raw_widget in raw_widgets {
        let widget = parse_widget(raw_widget)?;
        if !seen.insert(widget.id.clone()) {
            return Err(validation("Widget IDs must be unique."));
        }
        widgets.push(widget);
    }
    Ok(Definition {
        title,
        description,
        theme: enum_string(
            map,
            "theme",
            &["midnight", "ivory", "ocean"],
            Some("midnight"),
        )?
        .ok_or_else(|| validation("Expected string"))?,
        color_mode: enum_string(map, "colorMode", &["auto", "light", "dark"], None)?,
        accent: enum_string(
            map,
            "accent",
            &["violet", "blue", "emerald", "amber", "rose"],
            Some("violet"),
        )?
        .ok_or_else(|| validation("Expected string"))?,
        density: enum_string(
            map,
            "density",
            &["comfortable", "compact"],
            Some("comfortable"),
        )?
        .ok_or_else(|| validation("Expected string"))?,
        navigation: enum_string(map, "navigation", &["sections", "tabs"], Some("sections"))?
            .ok_or_else(|| validation("Expected string"))?,
        appearance,
        widgets,
    })
}

/// TS `metricKey`: the `default` breakdown collapses to the bare metric id.
pub fn metric_key(metric: &str, breakdown: Option<&str>) -> String {
    match breakdown {
        None | Some("default") => metric.to_owned(),
        Some(other) => format!("{metric}:{other}"),
    }
}

/// TS `proposalSchema` normalized: strict keys, definition parsed through
/// `definitionSchema`, `followUps` capped at 3 with an empty default.
pub fn parse_proposal(raw: &Value) -> Result<Value, BusinessError> {
    let map = strict(raw.as_object(), &["message", "definition", "followUps"])?;
    let message = english(&req_string(map, "message")?, 500)?;
    if message.is_empty() {
        return Err(validation("String must contain at least 1 character(s)"));
    }
    let definition = parse_definition(
        map.get("definition")
            .ok_or_else(|| validation("Expected object"))?,
    )?;
    let follow_ups: Vec<String> = match map.get("followUps") {
        None => Vec::new(),
        Some(Value::Array(items)) => {
            if items.len() > 3 {
                return Err(validation("Array must contain at most 3 element(s)"));
            }
            items
                .iter()
                .map(|item| {
                    item.as_str()
                        .ok_or_else(|| validation("Expected string"))
                        .and_then(|s| english(s, 250))
                })
                .collect::<Result<_, _>>()?
        }
        Some(_) => return Err(validation("Expected array")),
    };
    Ok(json!({
        "message": message,
        "definition": serde_json::to_value(&definition).map_err(|_| store_invalid())?,
        "followUps": follow_ups,
    }))
}

// ---------------------------------------------------------------------------
// Stored rows (TS `ReportRow` / `ShareRow` / `PreviewAssignmentRow`).
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct ReportRow {
    pub id: String,
    pub company_id: String,
    pub owner_id: String,
    pub definition_json: String,
    pub filters_json: String,
    pub version: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShareRow {
    pub id: String,
    pub report_id: String,
    pub company_id: String,
    pub recipient_id: String,
    pub recipient_name: String,
    pub role: String,
    pub mode: String,
    pub widget_ids_json: String,
    pub definition_json: String,
    pub filters_json: String,
    pub publisher_json: String,
    pub expires_at: Option<i64>,
    #[allow(dead_code)]
    pub revoked_at: Option<i64>,
    pub version: i64,
}

/// TS `shareView`.
pub fn share_view(share: &ShareRow) -> Result<Value, BusinessError> {
    let widget_ids: Value =
        serde_json::from_str(&share.widget_ids_json).map_err(|_| store_invalid())?;
    if !widget_ids.is_array() {
        return Err(store_invalid());
    }
    Ok(json!({
        "id": share.id,
        "recipientId": share.recipient_id,
        "name": share.recipient_name,
        "role": share.role,
        "mode": share.mode,
        "widgetIds": widget_ids,
        "expiresAt": share.expires_at,
        "version": share.version,
    }))
}

#[derive(Clone, Debug, PartialEq)]
pub struct RevisionRow {
    pub version: i64,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LibraryRow {
    pub report: ReportRow,
    pub shared_definition: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AccessSetupRow {
    pub id: String,
    pub name: String,
    pub level: i64,
    pub ready: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RecipientRow {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PreviewAssignmentRow {
    pub id: String,
    pub role: String,
    #[allow(dead_code)]
    pub modules_json: String,
    pub company_id: String,
    #[allow(dead_code)]
    pub branch_id: Option<String>,
    #[allow(dead_code)]
    pub version: i64,
    #[allow(dead_code)]
    pub valid_until: i64,
    pub scope_kind: String,
    #[allow(dead_code)]
    pub scope_node_id: Option<String>,
    pub scope_name: Option<String>,
    #[allow(dead_code)]
    pub scope_slug: Option<String>,
    #[allow(dead_code)]
    pub scope_branch_id: Option<String>,
    pub scope_branch_name: Option<String>,
    #[allow(dead_code)]
    pub scope_branch_slug: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OwnershipCandidateRow {
    pub preview: PreviewAssignmentRow,
    pub user_id: String,
    pub legal_name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShareRefRow {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GenerationJobRow {
    pub id: String,
    pub question: String,
    pub state: String,
    pub proposal_json: Option<String>,
    pub error: Option<String>,
    pub created_at: i64,
}

/// TS scope label shared by recipient previews and ownership candidates.
pub fn scope_label(
    scope_kind: &str,
    scope_name: Option<&str>,
    scope_branch_name: Option<&str>,
) -> String {
    match scope_kind {
        "holding" => "Company-wide".to_owned(),
        "branch" => scope_name.unwrap_or("Branch scope").to_owned(),
        _ => {
            let joined = [scope_branch_name, scope_name]
                .into_iter()
                .flatten()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            if joined.is_empty() {
                "Department scope".to_owned()
            } else {
                joined
            }
        }
    }
}

/// TS `executiveScope`: JSON of
/// `[companyId, assignmentId, branchId, departmentId, roleRevision, identityVersion]`.
pub fn executive_scope(
    company_id: &str,
    assignment_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
    role_revision: Option<i64>,
    identity_version: Option<i64>,
) -> String {
    serde_json::to_string(&json!([
        company_id,
        assignment_id,
        branch_id,
        department_id,
        role_revision,
        identity_version,
    ]))
    .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Runtime-owned read statements. Shapes mirror `read-tail-sources.json`
// (`executive_reports`, `executive_report_shares`,
// `executive_report_revisions`, `executive_generation_jobs`) with the closed
// projections and verbatim tails the TS adapter binds; `?` became `$n`.
// ---------------------------------------------------------------------------

pub const REPORT_ACCESS_SQL: &str = "SELECT id,company_id,owner_id,definition_json,filters_json,version,updated_at FROM executive_reports WHERE id=$1 AND company_id=$2";

pub const SHARE_ACCESS_SQL: &str = "SELECT id,report_id,company_id,recipient_id,recipient_name,role,mode,widget_ids_json,definition_json,filters_json,publisher_json,expires_at,revoked_at,version FROM executive_report_shares WHERE report_id=$1 AND company_id=$2 AND recipient_id=$3 AND revoked_at IS NULL AND (expires_at IS NULL OR expires_at>$4)";

pub const REPORT_VIEW_SHARES_SQL: &str = "SELECT id,report_id,company_id,recipient_id,recipient_name,role,mode,widget_ids_json,definition_json,filters_json,publisher_json,expires_at,revoked_at,version FROM executive_report_shares WHERE report_id=$1 AND revoked_at IS NULL ORDER BY created_at";

pub const REPORT_VIEW_REVISIONS_SQL: &str = "SELECT version,created_at FROM executive_report_revisions WHERE report_id=$1 ORDER BY version DESC LIMIT 30";

pub const REPORT_LIBRARY_SQL: &str = "SELECT r.id,r.company_id,r.owner_id,r.definition_json,r.filters_json,r.version,r.updated_at,s.definition_json shared_definition FROM executive_reports r LEFT JOIN executive_report_shares s ON s.report_id=r.id AND s.recipient_id=$1 AND s.revoked_at IS NULL AND (s.expires_at IS NULL OR s.expires_at>$2) WHERE r.company_id=$3 AND ((r.owner_id=$4 AND $5=1) OR s.id IS NOT NULL) ORDER BY r.updated_at DESC LIMIT 200";

pub const REPORT_OWNERSHIP_SHARES_SQL: &str = "SELECT id,version FROM executive_report_shares WHERE report_id=$1 AND revoked_at IS NULL ORDER BY id";

pub const GENERATION_HISTORY_SQL: &str = "SELECT id,question,state,proposal_json,error,created_at FROM executive_generation_jobs WHERE report_id=$1 AND user_id=$2 AND assignment_id=$3 AND scope_key=$4 ORDER BY created_at DESC LIMIT 30";

#[cfg(test)]
mod tests {
    use super::*;

    fn definition_json() -> Value {
        json!({
            "title": " Growth ",
            "widgets": [
                {"id": "w1", "title": "Sales", "metric": "invoiced-sales"},
                {"id": "w2", "title": "Stock", "metric": "available-stock", "breakdown": "warehouse", "comparePeriod": "previous-period"}
            ]
        })
    }

    #[test]
    fn filters_apply_zod_defaults_and_refine() {
        let f = parse_filters_parts(None, None, None).unwrap();
        assert_eq!(
            f,
            Filters {
                from: "2026-01-01".into(),
                to: "2026-12-31".into(),
                currency: "THB".into()
            }
        );
        assert!(parse_filters_parts(Some("2026-02-01"), Some("2026-01-01"), None).is_err());
        assert!(parse_filters_parts(Some("2025-01-01"), Some("2026-06-01"), None).is_err());
        assert!(parse_filters_parts(None, None, Some("thb")).is_err());
        assert!(parse_filters_parts(Some("2026-13-01"), None, None).is_err());
        let last_wins = parse_filters_query([
            ("from", "2026-01-01"),
            ("from", "2026-03-01"),
            ("to", "2026-04-01"),
        ])
        .unwrap();
        assert_eq!(last_wins.from, "2026-03-01");
        assert!(parse_filters_query([("from", "2026-01-01"), ("extra", "x")]).is_err());
        let stored = parse_filters_value(&json!({"from": "2026-05-01"})).unwrap();
        assert_eq!(stored.to, "2026-12-31");
    }

    #[test]
    fn previous_period_uses_same_length_window() {
        let f = Filters {
            from: "2026-03-01".into(),
            to: "2026-03-31".into(),
            currency: "USD".into(),
        };
        let p = previous_period(&f).unwrap();
        assert_eq!(
            (p.from.as_str(), p.to.as_str(), p.currency.as_str()),
            ("2026-01-29", "2026-02-28", "USD")
        );
        let leap = previous_period(&Filters {
            from: "2024-03-01".into(),
            to: "2024-03-01".into(),
            currency: "THB".into(),
        })
        .unwrap();
        assert_eq!(
            (leap.from.as_str(), leap.to.as_str()),
            ("2024-02-29", "2024-02-29")
        );
    }

    #[test]
    fn definition_defaults_and_strictness_match_zod() {
        let d = parse_definition(&definition_json()).unwrap();
        assert_eq!(d.title, "Growth");
        assert_eq!(d.theme, "midnight");
        assert_eq!(d.accent, "violet");
        assert_eq!(d.widgets[0].kind, "kpi");
        assert_eq!(d.widgets[0].width, "half");
        assert_eq!(d.widgets[0].section, "Overview");
        assert_eq!(d.widgets[1].breakdown.as_deref(), Some("warehouse"));
        assert!(parse_definition(&json!({"title": "รายงาน", "widgets": []})).is_err());
        assert!(parse_definition(&json!({"title": "Ok", "widgets": [], "surprise": 1})).is_err());
        assert!(
            parse_definition(
                &json!({"title": "Ok", "widgets": [{"id": "a", "title": "T", "metric": "nope"}]})
            )
            .is_err()
        );
        assert!(
            parse_definition(&json!({"title": "Ok", "widgets": [
                {"id": "a", "title": "T", "metric": "headcount"},
                {"id": "a", "title": "U", "metric": "headcount"}
            ]}))
            .is_err()
        );
    }

    #[test]
    fn metric_key_scope_and_share_view() {
        assert_eq!(metric_key("headcount", None), "headcount");
        assert_eq!(metric_key("headcount", Some("default")), "headcount");
        assert_eq!(metric_key("headcount", Some("level")), "headcount:level");
        assert_eq!(scope_label("holding", None, None), "Company-wide");
        assert_eq!(scope_label("branch", None, None), "Branch scope");
        assert_eq!(
            scope_label("department", Some("Ops"), Some("HQ")),
            "HQ · Ops"
        );
        assert_eq!(scope_label("department", None, None), "Department scope");
        assert_eq!(
            executive_scope("c1", "a1", None, Some("d1"), Some(3), None),
            "[\"c1\",\"a1\",null,\"d1\",3,null]"
        );
        let share = ShareRow {
            id: "s1".into(),
            report_id: "r1".into(),
            company_id: "c1".into(),
            recipient_id: "u2".into(),
            recipient_name: "Bee".into(),
            role: "viewer".into(),
            mode: "recipient".into(),
            widget_ids_json: "[\"w1\"]".into(),
            definition_json: "{}".into(),
            filters_json: "{}".into(),
            publisher_json: "{}".into(),
            expires_at: None,
            revoked_at: None,
            version: 2,
        };
        let view = share_view(&share).unwrap();
        assert_eq!(view["widgetIds"], json!(["w1"]));
        assert_eq!(view["recipientId"], "u2");
        assert_eq!(missing().code, "REPORT_NOT_FOUND");
    }

    #[test]
    fn proposal_parses_definition_and_caps_followups() {
        let p = parse_proposal(&json!({
            "message": "Here",
            "definition": {"title": "T", "widgets": []},
            "followUps": ["next?"]
        }))
        .unwrap();
        assert_eq!(p["definition"]["theme"], "midnight");
        assert_eq!(p["followUps"], json!(["next?"]));
        assert!(parse_proposal(&json!({"message": "m", "definition": {"title": "T", "widgets": []}, "followUps": ["a", "b", "c", "d"]})).is_err());
    }
}
