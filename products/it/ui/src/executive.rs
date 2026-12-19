use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use dioxus::prelude::*;
use erpx_client::wire::{command_key, escape, valid_command_key};
use erpx_client::{Context, Transport};
use serde_json::{Value, json};

use crate::approvals::{
    CSS, bool_of, ctx_headers, ctx_stamp, data_of, error_line_with, fail_block, field_row, head,
    ident, ident_of, map_status, num_of, opt_text_of, stale_text,
};
use crate::port::{ItError, format_millis};

const SIGN_IN_TEXT: &str = "Sign-in required — your session has expired, or this area is not open to your access. Sign in again, then try again. Executive reports also require an eligible executive role in the selected Company context.";
const STALE_TEXT: &str =
    "Your work context changed while loading. Reload, then review the current reports again.";
pub const SHARE_MODES: [&str; 2] = ["recipient", "distribution"];
pub const REPORT_THEMES: [&str; 3] = ["midnight", "ivory", "ocean"];
pub const REPORT_ACCENTS: [&str; 5] = ["violet", "blue", "emerald", "amber", "rose"];
pub const REPORT_DENSITIES: [&str; 2] = ["comfortable", "compact"];
pub const REPORT_COLOR_MODES: [&str; 3] = ["auto", "light", "dark"];
pub const REPORT_NAVIGATIONS: [&str; 2] = ["sections", "tabs"];
pub const REPORT_FONTS: [&str; 3] = ["modern", "editorial", "mono"];
pub const REPORT_CORNERS: [&str; 3] = ["soft", "rounded", "square"];
pub const REPORT_SURFACES: [&str; 3] = ["flat", "elevated", "glass"];
pub const WIDGET_KINDS: [&str; 8] = [
    "kpi", "bar", "line", "area", "column", "table", "donut", "html",
];
pub const WIDGET_WIDTHS: [&str; 3] = ["third", "half", "full"];
pub const WIDGET_BREAKDOWNS: [&str; 19] = [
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportSummary {
    pub id: String,
    pub title: String,
    pub description: String,
    pub theme: String,
    pub version: i64,
    pub updated_at: i64,
    pub owner: bool,
    pub shared: bool,
    pub widgets: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutiveLibrary {
    pub can_create: bool,
    pub eligible: bool,
    pub reports: Vec<ReportSummary>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportFilters {
    pub from: String,
    pub to: String,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WidgetRow {
    pub id: String,
    pub title: String,
    pub metric: String,
    pub kind: String,
    pub html: Option<String>,
    pub css: Option<String>,
    pub breakdown: Option<String>,
    pub compare_period: Option<String>,
    pub columns: Option<i64>,
    pub height: Option<i64>,
    pub section: String,
    pub description: String,
    pub width: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppearanceRow {
    pub font: String,
    pub corners: String,
    pub surface: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportDefinition {
    pub title: String,
    pub description: String,
    pub theme: String,
    pub color_mode: Option<String>,
    pub accent: String,
    pub density: String,
    pub navigation: String,
    pub appearance: Option<AppearanceRow>,
    pub widgets: Vec<WidgetRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShareRow {
    pub id: String,
    pub recipient_id: String,
    pub name: String,
    pub role: String,
    pub mode: String,
    pub widget_ids: Vec<String>,
    pub expires_at: Option<i64>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RevisionRow {
    pub version: i64,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportView {
    pub id: String,
    pub owner: bool,
    pub can_edit: bool,
    pub can_share: bool,
    pub version: i64,
    pub definition: ReportDefinition,
    pub filters: ReportFilters,
    pub locked_filters: bool,
    pub updated_at: i64,
    pub shares: Vec<ShareRow>,
    pub revisions: Vec<RevisionRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetricLine {
    pub key: String,
    pub metric: String,
    pub total: String,
    pub unit: String,
    pub status: String,
    pub error: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportData {
    pub metrics: Vec<MetricLine>,
    pub comparisons: usize,
    pub updated_at: i64,
    pub version: i64,
    pub share_version: i64,
    pub mode: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recipient {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewContextChoice {
    pub id: String,
    pub label: String,
    pub scope: String,
    pub role: String,
    pub current: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShareRequest {
    pub report_id: String,
    pub recipient_id: String,
    pub mode: String,
    pub widget_ids: Vec<String>,
    pub assignment_id: Option<String>,
    pub filters: ReportFilters,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewContext {
    pub assignment_id: String,
    pub role: String,
    pub scope: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewWidget {
    pub id: String,
    pub title: String,
    pub metric: String,
    pub total: String,
    pub unit: String,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharePreview {
    pub mode: String,
    pub recipient_context: Option<PreviewContext>,
    pub widgets: Vec<PreviewWidget>,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveRequest {
    pub report_id: String,
    pub expected_version: i64,
    pub definition: ReportDefinition,
    pub filters: ReportFilters,
}

pub type ExecutiveFut<'a, T> = Pin<Box<dyn Future<Output = Result<T, ItError>> + Send + 'a>>;

pub trait ExecutivePort: Send + Sync {
    fn library<'a>(&'a self) -> ExecutiveFut<'a, ExecutiveLibrary>;
    fn view<'a>(&'a self, report_id: &'a str) -> ExecutiveFut<'a, ReportView>;
    fn data<'a>(&'a self, report_id: &'a str) -> ExecutiveFut<'a, ReportData>;
    fn recipients<'a>(
        &'a self,
        report_id: &'a str,
        query: &'a str,
    ) -> ExecutiveFut<'a, Vec<Recipient>>;
    fn preview_contexts<'a>(
        &'a self,
        report_id: &'a str,
        recipient_id: &'a str,
    ) -> ExecutiveFut<'a, Vec<PreviewContextChoice>>;
    fn create<'a>(&'a self, title: &'a str, key: &'a str) -> ExecutiveFut<'a, String>;
    fn preview<'a>(&'a self, request: &'a ShareRequest) -> ExecutiveFut<'a, SharePreview>;
    fn share<'a>(&'a self, request: &'a ShareRequest, key: &'a str) -> ExecutiveFut<'a, String>;
    fn revoke_share<'a>(
        &'a self,
        report_id: &'a str,
        share_id: &'a str,
        key: &'a str,
    ) -> ExecutiveFut<'a, String> {
        let _ = (report_id, share_id, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "executive reports are not available on this access path".to_owned(),
            ))
        })
    }
    fn save<'a>(&'a self, request: &'a SaveRequest, key: &'a str) -> ExecutiveFut<'a, i64> {
        let _ = (request, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "executive reports are not available on this access path".to_owned(),
            ))
        })
    }
    fn restore<'a>(
        &'a self,
        report_id: &'a str,
        version: i64,
        expected_version: i64,
        key: &'a str,
    ) -> ExecutiveFut<'a, i64> {
        let _ = (report_id, version, expected_version, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "executive reports are not available on this access path".to_owned(),
            ))
        })
    }
    fn scope_stamp(&self) -> String {
        String::new()
    }
}

pub struct HttpExecutivePort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpExecutivePort<T> {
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

    fn post_headers(&self, key: &str) -> Vec<(String, String)> {
        let mut out = self.send_headers();
        out.push(("content-type".to_owned(), "application/json".to_owned()));
        out.push(("idempotency-key".to_owned(), key.to_owned()));
        out
    }

    fn url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/executive{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn check_slug(&self) -> Result<(), ItError> {
        if self.slug.is_empty() {
            return Err(ItError::Invalid("holding slug is required".into()));
        }
        Ok(())
    }

    fn get(&self, suffix: &str) -> Result<erpx_client::TransportResponse, ItError> {
        self.check_slug()?;
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(ItError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn post(
        &self,
        suffix: &str,
        body: &str,
        key: &str,
    ) -> Result<erpx_client::TransportResponse, ItError> {
        self.check_slug()?;
        if !key_ok(key) {
            return Err(ItError::Invalid("idempotency key is invalid".into()));
        }
        let reply = self
            .transport
            .post(&self.url(suffix), &self.post_headers(key), body)
            .map_err(ItError::Uncertain)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }
}

impl<T: Transport + Send + Sync> ExecutivePort for HttpExecutivePort<T> {
    fn scope_stamp(&self) -> String {
        HttpExecutivePort::scope_stamp(self)
    }

    fn library<'a>(&'a self) -> ExecutiveFut<'a, ExecutiveLibrary> {
        Box::pin(async move {
            let reply = self.get("")?;
            parse_library(&reply.body)
        })
    }

    fn view<'a>(&'a self, report_id: &'a str) -> ExecutiveFut<'a, ReportView> {
        Box::pin(async move {
            if !report_id_ok(report_id) {
                return Err(ItError::Invalid("report is invalid".into()));
            }
            let reply = self.get(&format!("/{}", escape(report_id)))?;
            parse_view(&reply.body, report_id)
        })
    }

    fn data<'a>(&'a self, report_id: &'a str) -> ExecutiveFut<'a, ReportData> {
        Box::pin(async move {
            if !report_id_ok(report_id) {
                return Err(ItError::Invalid("report is invalid".into()));
            }
            let reply = self.get(&format!("/{}/data", escape(report_id)))?;
            parse_data(&reply.body)
        })
    }

    fn recipients<'a>(
        &'a self,
        report_id: &'a str,
        query: &'a str,
    ) -> ExecutiveFut<'a, Vec<Recipient>> {
        Box::pin(async move {
            if !report_id_ok(report_id) || !recipient_query_ok(query) {
                return Err(ItError::Invalid("recipient search is invalid".into()));
            }
            let suffix = if query.trim().is_empty() {
                format!("/{}/recipients", escape(report_id))
            } else {
                format!(
                    "/{}/recipients?q={}",
                    escape(report_id),
                    escape(query.trim())
                )
            };
            let reply = self.get(&suffix)?;
            parse_recipients(&reply.body)
        })
    }

    fn preview_contexts<'a>(
        &'a self,
        report_id: &'a str,
        recipient_id: &'a str,
    ) -> ExecutiveFut<'a, Vec<PreviewContextChoice>> {
        Box::pin(async move {
            if !report_id_ok(report_id) || !ident(recipient_id) {
                return Err(ItError::Invalid("recipient is invalid".into()));
            }
            let suffix = format!(
                "/{}/preview-contexts?recipientId={}",
                escape(report_id),
                escape(recipient_id)
            );
            let reply = self.get(&suffix)?;
            parse_preview_contexts(&reply.body)
        })
    }

    fn create<'a>(&'a self, title: &'a str, key: &'a str) -> ExecutiveFut<'a, String> {
        Box::pin(async move {
            let title = title.trim();
            if !title_ok(title) {
                return Err(ItError::Invalid("report title is invalid".into()));
            }
            let body = json!({ "title": title }).to_string();
            let reply = self.post("", &body, key)?;
            parse_created(&reply.body, key)
        })
    }

    fn preview<'a>(&'a self, request: &'a ShareRequest) -> ExecutiveFut<'a, SharePreview> {
        Box::pin(async move {
            share_request_ok(request)?;
            let key = preview_key(request);
            let body = share_body(request, false).to_string();
            let suffix = format!("/{}/preview", escape(&request.report_id));
            let reply = self.post(&suffix, &body, &key)?;
            parse_preview(&reply.body, request)
        })
    }

    fn share<'a>(&'a self, request: &'a ShareRequest, key: &'a str) -> ExecutiveFut<'a, String> {
        Box::pin(async move {
            share_request_ok(request)?;
            let body = share_body(request, true).to_string();
            let suffix = format!("/{}/share", escape(&request.report_id));
            let reply = self.post(&suffix, &body, key)?;
            parse_shared(&reply.body, request)
        })
    }

    fn revoke_share<'a>(
        &'a self,
        report_id: &'a str,
        share_id: &'a str,
        key: &'a str,
    ) -> ExecutiveFut<'a, String> {
        Box::pin(async move {
            if !report_id_ok(report_id) || !ident(share_id) {
                return Err(ItError::Invalid("share revoke is invalid".into()));
            }
            let body = json!({ "shareId": share_id }).to_string();
            let suffix = format!("/{}/revoke", escape(report_id));
            let reply = self.post(&suffix, &body, key)?;
            parse_revoked(&reply.body, share_id)
        })
    }

    fn save<'a>(&'a self, request: &'a SaveRequest, key: &'a str) -> ExecutiveFut<'a, i64> {
        Box::pin(async move {
            save_request_ok(request)?;
            let body = save_body(request).to_string();
            let suffix = format!("/{}/save", escape(&request.report_id));
            let reply = self.post(&suffix, &body, key)?;
            parse_saved(&reply.body, &request.report_id, request.expected_version)
        })
    }

    fn restore<'a>(
        &'a self,
        report_id: &'a str,
        version: i64,
        expected_version: i64,
        key: &'a str,
    ) -> ExecutiveFut<'a, i64> {
        Box::pin(async move {
            if !report_id_ok(report_id) || version < 1 || expected_version < 1 {
                return Err(ItError::Invalid("restore request is invalid".into()));
            }
            let body = json!({
                "version": version,
                "expectedVersion": expected_version,
            })
            .to_string();
            let suffix = format!("/{}/restore", escape(report_id));
            let reply = self.post(&suffix, &body, key)?;
            parse_saved(&reply.body, report_id, expected_version)
        })
    }
}

fn bad() -> ItError {
    ItError::Unavailable("invalid executive report response".into())
}

pub fn report_id_ok(value: &str) -> bool {
    ident(value)
}

pub fn title_ok(value: &str) -> bool {
    let value = value.trim();
    !value.is_empty() && value.chars().count() <= 120 && !value.chars().any(char::is_control)
}

pub fn recipient_query_ok(value: &str) -> bool {
    value.trim().chars().count() <= 100 && !value.chars().any(char::is_control)
}

fn key_ok(key: &str) -> bool {
    (8..=100).contains(&key.len())
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        && valid_command_key(key)
}

pub fn create_key(title: &str) -> String {
    command_key("executive.report.create", &[title.trim()])
}

pub fn preview_key(request: &ShareRequest) -> String {
    let parts = key_parts(request);
    let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
    command_key("executive.report.preview", &refs)
}

pub fn share_key(request: &ShareRequest) -> String {
    let parts = key_parts(request);
    let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
    command_key("executive.report.share", &refs)
}

pub fn share_revoke_key(report_id: &str, share_id: &str) -> String {
    command_key("executive.report.revoke", &[report_id, share_id])
}

pub fn restore_key(report_id: &str, version: i64, expected_version: i64) -> String {
    command_key(
        "executive.report.restore",
        &[report_id, &version.to_string(), &expected_version.to_string()],
    )
}

pub fn can_save(view: &ReportView) -> bool {
    view.can_edit
}

pub fn can_change_widgets(view: &ReportView) -> bool {
    view.owner && view.can_edit
}

pub fn can_restore(view: &ReportView, version: i64) -> bool {
    view.owner
        && view.can_edit
        && version >= 1
        && version != view.version
        && view.revisions.iter().any(|row| row.version == version)
}

fn english_ok(value: &str, max: usize, required: bool) -> bool {
    let text = value.trim();
    if required && text.is_empty() {
        return false;
    }
    text.chars().count() <= max
        && !text
            .chars()
            .any(|c| c.is_control() || ('\u{0e00}'..='\u{0e7f}').contains(&c))
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y_adj = if month <= 2 { year - 1 } else { year };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = y_adj - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + 2 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn iso_day(value: &str) -> Option<i64> {
    if !date_ok(value) {
        return None;
    }
    let year: i64 = value[..4].parse().ok()?;
    let month: i64 = value[5..7].parse().ok()?;
    let day: i64 = value[8..10].parse().ok()?;
    if !(1..=12).contains(&month) {
        return None;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let month_days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if leap => 29,
        _ => 28,
    };
    if day < 1 || day > month_days {
        return None;
    }
    Some(days_from_civil(year, month, day))
}

pub fn save_filters_ok(filters: &ReportFilters) -> bool {
    if !filters_ok(filters) {
        return false;
    }
    match (iso_day(&filters.from), iso_day(&filters.to)) {
        (Some(from), Some(to)) => to - from <= 366,
        _ => false,
    }
}

fn widget_problem(widget: &WidgetRow) -> Option<&'static str> {
    if !ident(&widget.id) || widget.id.chars().count() > 80 {
        return Some("A widget id is invalid.");
    }
    if !english_ok(&widget.title, 500, true) {
        return Some("Widget titles must be 1 to 500 characters in English.");
    }
    if !METRIC_IDS.contains(&widget.metric.as_str()) {
        return Some("A widget uses an unavailable metric.");
    }
    if !WIDGET_KINDS.contains(&widget.kind.as_str()) {
        return Some("A widget uses an unavailable chart type.");
    }
    if let Some(breakdown) = &widget.breakdown
        && !WIDGET_BREAKDOWNS.contains(&breakdown.as_str())
    {
        return Some("A widget uses an unavailable breakdown.");
    }
    if let Some(compare) = &widget.compare_period
        && compare != "previous-period"
    {
        return Some("A widget uses an unavailable comparison.");
    }
    if let Some(html) = &widget.html
        && html.chars().count() > 12000
    {
        return Some("A widget html block is too large.");
    }
    if let Some(css) = &widget.css
        && css.chars().count() > 12000
    {
        return Some("A widget css block is too large.");
    }
    if let Some(columns) = widget.columns
        && !(2..=12).contains(&columns)
    {
        return Some("A widget column count must be between 2 and 12.");
    }
    if let Some(height) = widget.height
        && !(240..=900).contains(&height)
    {
        return Some("A widget height must be between 240 and 900.");
    }
    if !english_ok(&widget.section, 80, false) {
        return Some("Widget sections must be at most 80 characters in English.");
    }
    if !english_ok(&widget.description, 500, false) {
        return Some("Widget descriptions must be at most 500 characters in English.");
    }
    if !widget.width.is_empty() && !WIDGET_WIDTHS.contains(&widget.width.as_str()) {
        return Some("A widget width is invalid.");
    }
    None
}

fn definition_problem(definition: &ReportDefinition) -> Option<&'static str> {
    if !english_ok(&definition.title, 120, true) {
        return Some("Report title must be 1 to 120 characters in English.");
    }
    if !english_ok(&definition.description, 500, false) {
        return Some("Description must be at most 500 characters in English.");
    }
    if !REPORT_THEMES.contains(&definition.theme.as_str()) {
        return Some("Choose a valid report theme.");
    }
    if let Some(mode) = &definition.color_mode
        && !REPORT_COLOR_MODES.contains(&mode.as_str())
    {
        return Some("Choose a valid color mode.");
    }
    if !definition.accent.is_empty() && !REPORT_ACCENTS.contains(&definition.accent.as_str()) {
        return Some("Choose a valid report accent.");
    }
    if !definition.density.is_empty()
        && !REPORT_DENSITIES.contains(&definition.density.as_str())
    {
        return Some("Choose a valid report density.");
    }
    if !definition.navigation.is_empty()
        && !REPORT_NAVIGATIONS.contains(&definition.navigation.as_str())
    {
        return Some("Choose a valid report navigation.");
    }
    if let Some(appearance) = &definition.appearance
        && (!REPORT_FONTS.contains(&appearance.font.as_str())
            || !REPORT_CORNERS.contains(&appearance.corners.as_str())
            || !REPORT_SURFACES.contains(&appearance.surface.as_str()))
    {
        return Some("Choose a valid report appearance.");
    }
    if definition.widgets.len() > 30 {
        return Some("A report can have at most 30 widgets.");
    }
    let mut seen: Vec<&str> = Vec::new();
    for widget in &definition.widgets {
        if let Some(problem) = widget_problem(widget) {
            return Some(problem);
        }
        if seen.contains(&widget.id.as_str()) {
            return Some("Widget ids must be unique.");
        }
        seen.push(&widget.id);
    }
    None
}

pub fn save_request_ok(request: &SaveRequest) -> Result<(), ItError> {
    let invalid = |message: &str| ItError::Invalid(message.to_owned());
    if !report_id_ok(&request.report_id) {
        return Err(invalid("This report cannot be saved from here."));
    }
    if request.expected_version < 1 {
        return Err(invalid("Reload the report, then save again."));
    }
    if let Some(problem) = definition_problem(&request.definition) {
        return Err(invalid(problem));
    }
    if !save_filters_ok(&request.filters) {
        return Err(invalid(
            "Choose a valid date range of up to one year and a 3-letter currency.",
        ));
    }
    Ok(())
}

pub fn build_save_request(
    view: &ReportView,
    definition: ReportDefinition,
    filters: ReportFilters,
) -> Option<SaveRequest> {
    if !view.can_edit {
        return None;
    }
    if !view.owner {
        if filters != view.filters {
            return None;
        }
        let mut want: Vec<&str> = view
            .definition
            .widgets
            .iter()
            .map(|widget| widget.id.as_str())
            .collect();
        let mut got: Vec<&str> = definition
            .widgets
            .iter()
            .map(|widget| widget.id.as_str())
            .collect();
        want.sort();
        got.sort();
        if want != got {
            return None;
        }
        for widget in &definition.widgets {
            let published = view
                .definition
                .widgets
                .iter()
                .find(|seen| seen.id == widget.id)?;
            if published.metric != widget.metric || published.breakdown != widget.breakdown {
                return None;
            }
        }
    }
    let request = SaveRequest {
        report_id: view.id.clone(),
        expected_version: view.version,
        definition,
        filters,
    };
    if save_request_ok(&request).is_ok() {
        Some(request)
    } else {
        None
    }
}

fn widget_signature(widget: &WidgetRow) -> String {
    [
        widget.id.clone(),
        widget.title.trim().to_owned(),
        widget.metric.clone(),
        widget.kind.clone(),
        widget.html.clone().unwrap_or_default(),
        widget.css.clone().unwrap_or_default(),
        widget.breakdown.clone().unwrap_or_default(),
        widget.compare_period.clone().unwrap_or_default(),
        widget
            .columns
            .map(|value| value.to_string())
            .unwrap_or_default(),
        widget
            .height
            .map(|value| value.to_string())
            .unwrap_or_default(),
        widget.section.trim().to_owned(),
        widget.description.trim().to_owned(),
        if widget.width.is_empty() {
            "half".to_owned()
        } else {
            widget.width.clone()
        },
    ]
    .join("\u{1f}")
}

pub fn save_signature(request: &SaveRequest) -> String {
    let definition = &request.definition;
    let mut parts = vec![
        definition.title.trim().to_owned(),
        definition.description.trim().to_owned(),
        definition.theme.clone(),
        definition.color_mode.clone().unwrap_or_default(),
        if definition.accent.is_empty() {
            "violet".to_owned()
        } else {
            definition.accent.clone()
        },
        if definition.density.is_empty() {
            "comfortable".to_owned()
        } else {
            definition.density.clone()
        },
        if definition.navigation.is_empty() {
            "sections".to_owned()
        } else {
            definition.navigation.clone()
        },
        match &definition.appearance {
            Some(row) => format!("{}\u{1f}{}\u{1f}{}", row.font, row.corners, row.surface),
            None => String::new(),
        },
        format!(
            "{}:{}:{}",
            request.filters.from, request.filters.to, request.filters.currency
        ),
    ];
    parts.extend(definition.widgets.iter().map(widget_signature));
    parts.join("\u{1e}")
}

pub fn save_key(request: &SaveRequest) -> String {
    command_key(
        "executive.report.save",
        &[
            request.report_id.as_str(),
            &request.expected_version.to_string(),
            &save_signature(request),
        ],
    )
}

fn widget_body(widget: &WidgetRow) -> Value {
    let mut body = json!({
        "id": widget.id,
        "title": widget.title.trim(),
        "metric": widget.metric,
        "kind": widget.kind,
        "section": widget.section.trim(),
        "description": widget.description.trim(),
        "width": if widget.width.is_empty() {
            "half"
        } else {
            widget.width.as_str()
        },
    });
    if let Some(html) = &widget.html {
        body["html"] = Value::String(html.clone());
    }
    if let Some(css) = &widget.css {
        body["css"] = Value::String(css.clone());
    }
    if let Some(breakdown) = &widget.breakdown {
        body["breakdown"] = Value::String(breakdown.clone());
    }
    if let Some(compare) = &widget.compare_period {
        body["comparePeriod"] = Value::String(compare.clone());
    }
    if let Some(columns) = widget.columns {
        body["columns"] = json!(columns);
    }
    if let Some(height) = widget.height {
        body["height"] = json!(height);
    }
    body
}

fn save_body(request: &SaveRequest) -> Value {
    let definition = &request.definition;
    let mut body_definition = json!({
        "title": definition.title.trim(),
        "description": definition.description.trim(),
        "theme": definition.theme,
        "accent": if definition.accent.is_empty() {
            "violet"
        } else {
            definition.accent.as_str()
        },
        "density": if definition.density.is_empty() {
            "comfortable"
        } else {
            definition.density.as_str()
        },
        "navigation": if definition.navigation.is_empty() {
            "sections"
        } else {
            definition.navigation.as_str()
        },
        "widgets": definition.widgets.iter().map(widget_body).collect::<Vec<Value>>(),
    });
    if let Some(mode) = &definition.color_mode {
        body_definition["colorMode"] = Value::String(mode.clone());
    }
    if let Some(appearance) = &definition.appearance {
        body_definition["appearance"] = json!({
            "font": appearance.font,
            "corners": appearance.corners,
            "surface": appearance.surface,
        });
    }
    json!({
        "expectedVersion": request.expected_version,
        "definition": body_definition,
        "filters": {
            "from": request.filters.from,
            "to": request.filters.to,
            "currency": request.filters.currency,
        },
    })
}

pub fn parse_saved(body: &str, report_id: &str, expected_version: i64) -> Result<i64, ItError> {
    let data = data_of(body)?;
    if ident_of(&data, "id").ok_or_else(bad)? != report_id {
        return Err(bad());
    }
    let version = num_of(&data, "version", 1).ok_or_else(bad)?;
    if expected_version.checked_add(1) != Some(version) {
        return Err(bad());
    }
    Ok(version)
}

pub fn revoke_shares(view: &ReportView) -> Vec<ShareRow> {
    if view.owner {
        view.shares.clone()
    } else {
        Vec::new()
    }
}

fn key_parts(request: &ShareRequest) -> [String; 6] {
    [
        request.report_id.clone(),
        request.recipient_id.clone(),
        request.mode.clone(),
        request.widget_ids.join(","),
        request.assignment_id.clone().unwrap_or_default(),
        format!(
            "{}:{}:{}",
            request.filters.from, request.filters.to, request.filters.currency
        ),
    ]
}

fn date_ok(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit())
}

pub fn filters_ok(filters: &ReportFilters) -> bool {
    date_ok(&filters.from)
        && date_ok(&filters.to)
        && filters.from <= filters.to
        && filters.currency.len() == 3
        && filters
            .currency
            .bytes()
            .all(|byte| byte.is_ascii_uppercase())
}

pub fn share_request_ok(request: &ShareRequest) -> Result<(), ItError> {
    let invalid = || ItError::Invalid("share request is invalid".into());
    if !report_id_ok(&request.report_id)
        || !ident(&request.recipient_id)
        || !SHARE_MODES.contains(&request.mode.as_str())
        || request.widget_ids.is_empty()
        || request.widget_ids.len() > 30
        || !filters_ok(&request.filters)
    {
        return Err(invalid());
    }
    let mut seen: Vec<&String> = Vec::new();
    for widget in &request.widget_ids {
        if !ident(widget) || seen.contains(&widget) {
            return Err(invalid());
        }
        seen.push(widget);
    }
    match (request.mode.as_str(), &request.assignment_id) {
        ("recipient", Some(assignment)) if ident(assignment) => Ok(()),
        ("distribution", None) => Ok(()),
        _ => Err(invalid()),
    }
}

fn share_body(request: &ShareRequest, granted: bool) -> Value {
    let mut body = json!({
        "recipientId": request.recipient_id,
        "mode": request.mode,
        "widgetIds": request.widget_ids,
        "filters": {
            "from": request.filters.from,
            "to": request.filters.to,
            "currency": request.filters.currency,
        },
    });
    if granted {
        body["role"] = Value::String("viewer".to_owned());
        body["expiresAt"] = Value::Null;
    } else {
        body["assignmentId"] = match &request.assignment_id {
            Some(assignment) => Value::String(assignment.clone()),
            None => Value::Null,
        };
    }
    body
}

pub fn share_signature(request: &ShareRequest) -> String {
    [
        request.report_id.clone(),
        request.recipient_id.clone(),
        request.mode.clone(),
        request.assignment_id.clone().unwrap_or_default(),
        request.widget_ids.join(","),
        format!(
            "{}:{}:{}",
            request.filters.from, request.filters.to, request.filters.currency
        ),
    ]
    .join("\u{1f}")
}

fn text_of(row: &Value, key: &str, max: usize) -> Option<String> {
    let value = row.get(key)?.as_str()?;
    if value.len() > max || value.chars().any(char::is_control) {
        return None;
    }
    Some(value.to_owned())
}

fn text_req(row: &Value, key: &str, max: usize) -> Option<String> {
    let value = text_of(row, key, max)?;
    if value.is_empty() {
        return None;
    }
    Some(value)
}

fn arr_of<'a>(row: &'a Value, key: &str, max: usize) -> Result<&'a Vec<Value>, ItError> {
    let rows = row.get(key).and_then(Value::as_array).ok_or_else(bad)?;
    if rows.len() > max {
        return Err(bad());
    }
    Ok(rows)
}

fn filters_of(row: &Value) -> Option<ReportFilters> {
    let filters = ReportFilters {
        from: text_req(row, "from", 10)?,
        to: text_req(row, "to", 10)?,
        currency: text_req(row, "currency", 3)?,
    };
    if filters_ok(&filters) {
        Some(filters)
    } else {
        None
    }
}

pub fn parse_library(body: &str) -> Result<ExecutiveLibrary, ItError> {
    let data = data_of(body)?;
    let can_create = bool_of(&data, "canCreate").ok_or_else(bad)?;
    let eligible = bool_of(&data, "eligible").ok_or_else(bad)?;
    let mut reports = Vec::new();
    for row in arr_of(&data, "reports", 500)? {
        let report = ReportSummary {
            id: ident_of(row, "id").ok_or_else(bad)?,
            title: text_req(row, "title", 500).ok_or_else(bad)?,
            description: text_of(row, "description", 500).ok_or_else(bad)?,
            theme: text_req(row, "theme", 100).ok_or_else(bad)?,
            version: num_of(row, "version", 1).ok_or_else(bad)?,
            updated_at: num_of(row, "updatedAt", 0).ok_or_else(bad)?,
            owner: bool_of(row, "owner").ok_or_else(bad)?,
            shared: bool_of(row, "shared").ok_or_else(bad)?,
            widgets: num_of(row, "widgets", 0).ok_or_else(bad)?,
        };
        if report.widgets > 30
            || (report.owner && report.shared && report.id.is_empty())
            || reports
                .iter()
                .any(|seen: &ReportSummary| seen.id == report.id)
        {
            return Err(bad());
        }
        reports.push(report);
    }
    Ok(ExecutiveLibrary {
        can_create,
        eligible,
        reports,
    })
}

pub fn visible_reports(library: &ExecutiveLibrary, query: &str) -> Vec<ReportSummary> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return library.reports.clone();
    }
    library
        .reports
        .iter()
        .filter(|row| {
            row.title.to_lowercase().contains(&needle)
                || row.description.to_lowercase().contains(&needle)
                || row.theme.to_lowercase().contains(&needle)
                || row.id.to_lowercase().contains(&needle)
        })
        .cloned()
        .collect()
}

fn opt_num_range(row: &Value, key: &str, min: i64, max: i64) -> Option<Option<i64>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(_) => num_of(row, key, min).filter(|value| *value <= max).map(Some),
    }
}

fn widget_of(row: &Value) -> Option<WidgetRow> {
    Some(WidgetRow {
        id: ident_of(row, "id")?,
        title: text_req(row, "title", 500)?,
        metric: text_req(row, "metric", 100)?,
        kind: text_req(row, "kind", 100)?,
        html: opt_text_of(row, "html", 12000)?,
        css: opt_text_of(row, "css", 12000)?,
        breakdown: opt_text_of(row, "breakdown", 100)?,
        compare_period: opt_text_of(row, "comparePeriod", 100)?,
        columns: opt_num_range(row, "columns", 2, 12)?,
        height: opt_num_range(row, "height", 240, 900)?,
        section: text_of(row, "section", 500).unwrap_or_default(),
        description: text_of(row, "description", 500).unwrap_or_default(),
        width: text_of(row, "width", 100).unwrap_or_default(),
    })
}

fn appearance_of(row: &Value) -> Option<Option<AppearanceRow>> {
    match row.get("appearance") {
        None | Some(Value::Null) => Some(None),
        Some(raw) => {
            let font = text_req(raw, "font", 100)?;
            let corners = text_req(raw, "corners", 100)?;
            let surface = text_req(raw, "surface", 100)?;
            if !REPORT_FONTS.contains(&font.as_str())
                || !REPORT_CORNERS.contains(&corners.as_str())
                || !REPORT_SURFACES.contains(&surface.as_str())
            {
                return None;
            }
            Some(Some(AppearanceRow {
                font,
                corners,
                surface,
            }))
        }
    }
}

pub fn parse_view(body: &str, report_id: &str) -> Result<ReportView, ItError> {
    if !report_id_ok(report_id) {
        return Err(bad());
    }
    let data = data_of(body)?;
    if ident_of(&data, "id").ok_or_else(bad)? != report_id {
        return Err(bad());
    }
    let raw_definition = data.get("definition").ok_or_else(bad)?;
    let mut widgets = Vec::new();
    for row in arr_of(raw_definition, "widgets", 30)? {
        let widget = widget_of(row).ok_or_else(bad)?;
        if widgets.iter().any(|seen: &WidgetRow| seen.id == widget.id) {
            return Err(bad());
        }
        widgets.push(widget);
    }
    let color_mode = match raw_definition.get("colorMode") {
        None | Some(Value::Null) => None,
        Some(_) => {
            let mode = text_req(raw_definition, "colorMode", 100).ok_or_else(bad)?;
            if !REPORT_COLOR_MODES.contains(&mode.as_str()) {
                return Err(bad());
            }
            Some(mode)
        }
    };
    let navigation = text_of(raw_definition, "navigation", 100).unwrap_or_default();
    if !navigation.is_empty() && !REPORT_NAVIGATIONS.contains(&navigation.as_str()) {
        return Err(bad());
    }
    let definition = ReportDefinition {
        title: text_req(raw_definition, "title", 500).ok_or_else(bad)?,
        description: text_of(raw_definition, "description", 500).ok_or_else(bad)?,
        theme: text_req(raw_definition, "theme", 100).ok_or_else(bad)?,
        color_mode,
        accent: text_of(raw_definition, "accent", 100).unwrap_or_default(),
        density: text_of(raw_definition, "density", 100).unwrap_or_default(),
        navigation,
        appearance: appearance_of(raw_definition).ok_or_else(bad)?,
        widgets,
    };
    let raw_filters = data.get("filters").ok_or_else(bad)?;
    let filters = filters_of(raw_filters).ok_or_else(bad)?;
    let mut shares = Vec::new();
    for row in arr_of(&data, "shares", 500)? {
        let mut widget_ids = Vec::new();
        for entry in arr_of(row, "widgetIds", 30)? {
            let value = entry.as_str().ok_or_else(bad)?;
            if !ident(value) || widget_ids.iter().any(|seen: &String| seen == value) {
                return Err(bad());
            }
            widget_ids.push(value.to_owned());
        }
        let share = ShareRow {
            id: ident_of(row, "id").ok_or_else(bad)?,
            recipient_id: ident_of(row, "recipientId").ok_or_else(bad)?,
            name: text_req(row, "name", 250).ok_or_else(bad)?,
            role: text_req(row, "role", 100).ok_or_else(bad)?,
            mode: text_req(row, "mode", 100).ok_or_else(bad)?,
            widget_ids,
            expires_at: match row.get("expiresAt") {
                None | Some(Value::Null) => None,
                Some(_) => Some(num_of(row, "expiresAt", 0).ok_or_else(bad)?),
            },
            version: num_of(row, "version", 1).ok_or_else(bad)?,
        };
        if !matches!(share.role.as_str(), "viewer" | "editor")
            || !SHARE_MODES.contains(&share.mode.as_str())
            || shares.iter().any(|seen: &ShareRow| seen.id == share.id)
        {
            return Err(bad());
        }
        shares.push(share);
    }
    let mut revisions = Vec::new();
    for row in arr_of(&data, "revisions", 1000)? {
        revisions.push(RevisionRow {
            version: num_of(row, "version", 1).ok_or_else(bad)?,
            created_at: num_of(row, "createdAt", 0).ok_or_else(bad)?,
        });
    }
    Ok(ReportView {
        id: report_id.to_owned(),
        owner: bool_of(&data, "owner").ok_or_else(bad)?,
        can_edit: bool_of(&data, "canEdit").ok_or_else(bad)?,
        can_share: bool_of(&data, "canShare").ok_or_else(bad)?,
        version: num_of(&data, "version", 1).ok_or_else(bad)?,
        definition,
        filters,
        locked_filters: bool_of(&data, "lockedFilters").ok_or_else(bad)?,
        updated_at: num_of(&data, "updatedAt", 0).ok_or_else(bad)?,
        shares,
        revisions,
    })
}

fn total_of(row: &Value) -> Option<String> {
    match row.get("total") {
        Some(Value::String(text)) if text.len() <= 100 && !text.chars().any(char::is_control) => {
            Some(text.clone())
        }
        Some(Value::Number(number)) => Some(number.to_string()),
        _ => None,
    }
}

fn metric_line(key: &str, row: &Value) -> Option<MetricLine> {
    Some(MetricLine {
        key: key.to_owned(),
        metric: text_req(row, "metric", 100)?,
        total: total_of(row)?,
        unit: text_of(row, "unit", 100).unwrap_or_default(),
        status: text_of(row, "status", 100).unwrap_or_default(),
        error: text_of(row, "error", 500).unwrap_or_default(),
    })
}

pub fn parse_data(body: &str) -> Result<ReportData, ItError> {
    let data = data_of(body)?;
    let raw_metrics = data
        .get("metrics")
        .and_then(Value::as_object)
        .ok_or_else(bad)?;
    if raw_metrics.len() > 30 {
        return Err(bad());
    }
    let mut metrics = Vec::new();
    for (key, row) in raw_metrics {
        if key.is_empty() || key.len() > 300 || key.chars().any(char::is_control) {
            return Err(bad());
        }
        metrics.push(metric_line(key, row).ok_or_else(bad)?);
    }
    metrics.sort_by(|a, b| a.key.cmp(&b.key));
    let comparisons = data
        .get("comparisons")
        .and_then(Value::as_object)
        .ok_or_else(bad)?;
    if comparisons.len() > 30 {
        return Err(bad());
    }
    Ok(ReportData {
        metrics,
        comparisons: comparisons.len(),
        updated_at: num_of(&data, "updatedAt", 0).ok_or_else(bad)?,
        version: num_of(&data, "version", 1).ok_or_else(bad)?,
        share_version: num_of(&data, "shareVersion", 0).ok_or_else(bad)?,
        mode: text_req(&data, "mode", 100).ok_or_else(bad)?,
    })
}

pub fn parse_recipients(body: &str) -> Result<Vec<Recipient>, ItError> {
    let data = data_of(body)?;
    let rows = data.as_array().ok_or_else(bad)?;
    if rows.len() > 100 {
        return Err(bad());
    }
    let mut recipients = Vec::new();
    for row in rows {
        let recipient = Recipient {
            id: ident_of(row, "id").ok_or_else(bad)?,
            name: text_req(row, "name", 250).ok_or_else(bad)?,
        };
        if recipients
            .iter()
            .any(|seen: &Recipient| seen.id == recipient.id)
        {
            return Err(bad());
        }
        recipients.push(recipient);
    }
    Ok(recipients)
}

pub fn parse_preview_contexts(body: &str) -> Result<Vec<PreviewContextChoice>, ItError> {
    let data = data_of(body)?;
    let rows = data.as_array().ok_or_else(bad)?;
    if rows.len() > 64 {
        return Err(bad());
    }
    let mut choices = Vec::new();
    for row in rows {
        let choice = PreviewContextChoice {
            id: ident_of(row, "id").ok_or_else(bad)?,
            label: text_req(row, "label", 500).ok_or_else(bad)?,
            scope: text_of(row, "scope", 500).unwrap_or_default(),
            role: text_of(row, "role", 250).unwrap_or_default(),
            current: bool_of(row, "current").ok_or_else(bad)?,
        };
        if choices
            .iter()
            .any(|seen: &PreviewContextChoice| seen.id == choice.id)
        {
            return Err(bad());
        }
        choices.push(choice);
    }
    Ok(choices)
}

pub fn parse_created(body: &str, key: &str) -> Result<String, ItError> {
    let data = data_of(body)?;
    let id = ident_of(&data, "id").ok_or_else(bad)?;
    if id != format!("report-{key}") {
        return Err(bad());
    }
    Ok(id)
}

pub fn parse_shared(body: &str, request: &ShareRequest) -> Result<String, ItError> {
    let data = data_of(body)?;
    let id = ident_of(&data, "id").ok_or_else(bad)?;
    if id != format!("share-{}-{}", request.report_id, request.recipient_id) {
        return Err(bad());
    }
    Ok(id)
}

pub fn parse_revoked(body: &str, share_id: &str) -> Result<String, ItError> {
    let data = data_of(body)?;
    let id = ident_of(&data, "id").ok_or_else(bad)?;
    if id != share_id {
        return Err(bad());
    }
    Ok(id)
}

pub fn parse_preview(body: &str, request: &ShareRequest) -> Result<SharePreview, ItError> {
    share_request_ok(request)?;
    let data = data_of(body)?;
    let mode = text_req(&data, "mode", 100).ok_or_else(bad)?;
    if mode != request.mode {
        return Err(bad());
    }
    let recipient_context = match data.get("recipientContext") {
        None | Some(Value::Null) => None,
        Some(raw) => Some(PreviewContext {
            assignment_id: ident_of(raw, "assignmentId").ok_or_else(bad)?,
            role: text_of(raw, "role", 250).unwrap_or_default(),
            scope: text_of(raw, "scope", 500).unwrap_or_default(),
        }),
    };
    if request.mode == "recipient" && recipient_context.is_none() {
        return Err(bad());
    }
    if request.mode == "distribution" && recipient_context.is_some() {
        return Err(bad());
    }
    if let Some(context) = &recipient_context
        && request.assignment_id.as_deref() != Some(context.assignment_id.as_str())
    {
        return Err(bad());
    }
    let mut widgets = Vec::new();
    for row in arr_of(&data, "widgets", 30)? {
        let raw = row.get("data").ok_or_else(bad)?;
        let line = metric_line("", raw).ok_or_else(bad)?;
        let widget = PreviewWidget {
            id: ident_of(row, "id").ok_or_else(bad)?,
            title: text_req(row, "title", 500).ok_or_else(bad)?,
            metric: text_req(row, "metric", 100).ok_or_else(bad)?,
            total: line.total,
            unit: line.unit,
            status: line.status,
        };
        if !request.widget_ids.contains(&widget.id)
            || widgets
                .iter()
                .any(|seen: &PreviewWidget| seen.id == widget.id)
        {
            return Err(bad());
        }
        widgets.push(widget);
    }
    if widgets.len() != request.widget_ids.len() {
        return Err(bad());
    }
    Ok(SharePreview {
        mode,
        recipient_context,
        widgets,
        updated_at: num_of(&data, "updatedAt", 0).ok_or_else(bad)?,
    })
}

pub fn build_request(
    view: &ReportView,
    recipient: &Recipient,
    mode: &str,
    assignment_id: Option<String>,
    widget_ids: Vec<String>,
) -> Option<ShareRequest> {
    if !view.owner || !view.can_share {
        return None;
    }
    let request = ShareRequest {
        report_id: view.id.clone(),
        recipient_id: recipient.id.clone(),
        mode: mode.to_owned(),
        widget_ids,
        assignment_id,
        filters: view.filters.clone(),
    };
    if share_request_ok(&request).is_ok() {
        Some(request)
    } else {
        None
    }
}

pub fn error_line(error: &ItError) -> String {
    error_line_with(
        error,
        SIGN_IN_TEXT,
        "That report was not found. It may have moved, or you may no longer have access to it.",
    )
}

pub fn retryable(error: &ItError) -> bool {
    crate::screens::retryable(error)
}

fn write_fail_block(error: &ItError, check: Callback<()>) -> Element {
    match error {
        ItError::Unauthorized => rsx! {
            div { class: "it-signin", role: "alert",
                p { class: "it-signin-title", "Sign-in required" }
                p { class: "it-muted", "{SIGN_IN_TEXT}" }
                p { class: "it-muted", "Nothing was submitted again. Reload to check the current state." }
                button {
                    class: "it-btn it-btn-ghost",
                    onclick: move |_| check.call(()),
                    "Reload and check"
                }
            }
        },
        ItError::Denied(_) => rsx! {
            div { class: "it-load-error",
                p { class: "it-error", role: "alert", "{error_line(error)}" }
                p { class: "it-muted", "This attempt was rejected and not saved. Your access does not permit this change." }
            }
        },
        ItError::Conflict(message) => rsx! {
            div { class: "it-load-error",
                p { class: "it-error", role: "alert", "This changed since it was loaded. Reload the current state, then review again." }
                if !message.is_empty() {
                    p { class: "it-muted", "{message}" }
                }
                button {
                    class: "it-btn it-btn-ghost",
                    onclick: move |_| check.call(()),
                    "Reload current state"
                }
            }
        },
        ItError::Uncertain(message) | ItError::Unavailable(message) => rsx! {
            div { class: "it-load-error",
                p { class: "it-error", role: "alert", "Result unknown. Do not submit again yet." }
                p { class: "it-muted", "The change may have been saved before the connection failed. Reload and check the current state first. Submit again only if the change is still missing." }
                if !message.is_empty() {
                    p { class: "it-muted", "{message}" }
                }
                button {
                    class: "it-btn it-btn-ghost",
                    onclick: move |_| check.call(()),
                    "Check current state"
                }
            }
        },
        ItError::Invalid(message) => rsx! {
            div { class: "it-load-error",
                p { class: "it-error", role: "alert", "{message}" }
                p { class: "it-muted", "This attempt was rejected and not saved. Correct the details, then submit again." }
            }
        },
        ItError::NotFound => rsx! {
            div { class: "it-load-error",
                p { class: "it-error", role: "alert", "That report was not found. It may have changed or been removed." }
                button {
                    class: "it-btn it-btn-ghost",
                    onclick: move |_| check.call(()),
                    "Reload current state"
                }
            }
        },
    }
}

#[allow(non_snake_case)]
pub fn ExecutiveList(port: Arc<dyn ExecutivePort>, holding_slug: String) -> Element {
    ExecutiveSuite(port, holding_slug, None)
}

#[allow(non_snake_case)]
pub fn ExecutiveRecord(
    port: Arc<dyn ExecutivePort>,
    holding_slug: String,
    report_id: String,
) -> Element {
    ExecutiveSuite(port, holding_slug, Some(report_id))
}

fn toggle_in(list: &mut Vec<String>, id: &str) {
    if let Some(at) = list.iter().position(|seen| seen == id) {
        list.remove(at);
    } else {
        list.push(id.to_owned());
    }
}

#[allow(non_snake_case)]
fn ExecutiveSuite(
    port: Arc<dyn ExecutivePort>,
    holding_slug: String,
    initial: Option<String>,
) -> Element {
    let lib_port = port.clone();
    let library_r = use_resource(move || {
        let p = lib_port.clone();
        async move {
            let stamp = p.scope_stamp();
            let outcome = p.library().await;
            if stamp != p.scope_stamp() {
                Err(stale_text(STALE_TEXT))
            } else {
                outcome
            }
        }
    });
    let mut picked = use_signal(|| initial);
    let view_port = port.clone();
    let view_r = use_resource(move || {
        let p = view_port.clone();
        async move {
            let stamp = p.scope_stamp();
            match picked.read().clone() {
                Some(id) => {
                    let outcome = p.view(&id).await;
                    if stamp != p.scope_stamp() {
                        Err(stale_text(STALE_TEXT))
                    } else {
                        outcome
                    }
                }
                None => Err(stale_text(STALE_TEXT)),
            }
        }
    });
    let data_port = port.clone();
    let data_r = use_resource(move || {
        let p = data_port.clone();
        async move {
            let stamp = p.scope_stamp();
            match picked.read().clone() {
                Some(id) => {
                    let outcome = p.data(&id).await;
                    if stamp != p.scope_stamp() {
                        Err(stale_text(STALE_TEXT))
                    } else {
                        outcome
                    }
                }
                None => Err(stale_text(STALE_TEXT)),
            }
        }
    });
    let mut query = use_signal(String::new);
    let mut title = use_signal(String::new);
    let create_intent = use_signal(|| None::<(String, String)>);
    let create_failed = use_signal(|| None::<ItError>);
    let create_port = port.clone();
    let create_r = use_resource(move || {
        let p = create_port.clone();
        async move {
            let stamp = p.scope_stamp();
            match create_intent.read().clone() {
                Some((want_title, key)) => {
                    let outcome = p.create(&want_title, &key).await;
                    if stamp != p.scope_stamp() {
                        Some((key, Err(stale_text(STALE_TEXT))))
                    } else {
                        Some((key, outcome))
                    }
                }
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some((_, key)) = create_intent.read().clone() else {
            return;
        };
        let outcome = (*create_r.read()).clone();
        let Some(Some((came, result))) = outcome else {
            return;
        };
        if came != key {
            return;
        }
        let mut intent = create_intent;
        intent.set(None);
        match result {
            Ok(id) => {
                let mut failed = create_failed;
                failed.set(None);
                let mut t = title;
                t.set(String::new());
                let mut pick = picked;
                pick.set(Some(id));
                let mut lib = library_r;
                lib.restart();
                let mut view = view_r;
                view.restart();
                let mut data = data_r;
                data.restart();
            }
            Err(error) => {
                let mut failed = create_failed;
                failed.set(Some(error));
            }
        }
    });
    let mut recipient_query = use_signal(String::new);
    let recipient_intent = use_signal(|| None::<(String, String)>);
    let recip_port = port.clone();
    let recipients_r = use_resource(move || {
        let p = recip_port.clone();
        async move {
            let stamp = p.scope_stamp();
            match recipient_intent.read().clone() {
                Some((report_id, q)) => {
                    let outcome = p.recipients(&report_id, &q).await;
                    let tag = format!("{report_id}\u{1f}{q}");
                    if stamp != p.scope_stamp() {
                        Some((tag, Err(stale_text(STALE_TEXT))))
                    } else {
                        Some((tag, outcome))
                    }
                }
                None => None,
            }
        }
    });
    let mut recipient = use_signal(|| None::<Recipient>);
    let mut share_mode = use_signal(|| "recipient".to_owned());
    let mut assignment = use_signal(|| None::<String>);
    let ctx_port = port.clone();
    let contexts_r = use_resource(move || {
        let p = ctx_port.clone();
        async move {
            let stamp = p.scope_stamp();
            let want = match (
                picked.read().clone(),
                recipient.read().clone(),
                share_mode.read().clone(),
            ) {
                (Some(report_id), Some(person), mode) if mode == "recipient" => {
                    Some((report_id, person.id.clone()))
                }
                _ => None,
            };
            match want {
                Some((report_id, person_id)) => {
                    let outcome = p.preview_contexts(&report_id, &person_id).await;
                    let tag = format!("{report_id}\u{1f}{person_id}");
                    if stamp != p.scope_stamp() {
                        Some((tag, Err(stale_text(STALE_TEXT))))
                    } else {
                        Some((tag, outcome))
                    }
                }
                None => None,
            }
        }
    });
    let picked_widgets = use_signal(Vec::<String>::new);
    let preview_intent = use_signal(|| None::<ShareRequest>);
    let preview_failed = use_signal(|| None::<ItError>);
    let staged = use_signal(|| None::<(String, SharePreview)>);
    let preview_port = port.clone();
    let preview_r = use_resource(move || {
        let p = preview_port.clone();
        async move {
            let stamp = p.scope_stamp();
            match preview_intent.read().clone() {
                Some(request) => {
                    let tag = share_signature(&request);
                    let outcome = p.preview(&request).await;
                    if stamp != p.scope_stamp() {
                        Some((tag, Err(stale_text(STALE_TEXT))))
                    } else {
                        Some((tag, outcome))
                    }
                }
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(request) = preview_intent.read().clone() else {
            return;
        };
        let tag = share_signature(&request);
        let outcome = (*preview_r.read()).clone();
        let Some(Some((came, result))) = outcome else {
            return;
        };
        if came != tag {
            return;
        }
        let mut intent = preview_intent;
        intent.set(None);
        match result {
            Ok(page) => {
                let mut failed = preview_failed;
                failed.set(None);
                let mut stage = staged;
                stage.set(Some((tag, page)));
            }
            Err(error) => {
                let mut failed = preview_failed;
                failed.set(Some(error));
                let mut stage = staged;
                stage.set(None);
            }
        }
    });
    let share_intent = use_signal(|| None::<(ShareRequest, String)>);
    let share_failed = use_signal(|| None::<ItError>);
    let notice = use_signal(|| None::<String>);
    let form_error = use_signal(|| None::<String>);
    let share_port = port.clone();
    let share_r = use_resource(move || {
        let p = share_port.clone();
        async move {
            let stamp = p.scope_stamp();
            match share_intent.read().clone() {
                Some((request, key)) => {
                    let outcome = p.share(&request, &key).await;
                    if stamp != p.scope_stamp() {
                        Some((key, Err(stale_text(STALE_TEXT))))
                    } else {
                        Some((key, outcome))
                    }
                }
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some((_, key)) = share_intent.read().clone() else {
            return;
        };
        let outcome = (*share_r.read()).clone();
        let Some(Some((came, result))) = outcome else {
            return;
        };
        if came != key {
            return;
        }
        let mut intent = share_intent;
        intent.set(None);
        match result {
            Ok(id) => {
                let mut failed = share_failed;
                failed.set(None);
                let mut note = notice;
                note.set(Some(format!("Viewer access granted ({id}).")));
                let mut stage = staged;
                stage.set(None);
                let mut view = view_r;
                view.restart();
                let mut data = data_r;
                data.restart();
                let mut lib = library_r;
                lib.restart();
            }
            Err(error) => {
                let mut failed = share_failed;
                failed.set(Some(error));
            }
        }
    });
    let revoke_intent = use_signal(|| None::<(String, String, String)>);
    let revoke_failed = use_signal(|| None::<ItError>);
    let revoke_notice = use_signal(|| None::<String>);
    let revoke_port = port.clone();
    let revoke_r = use_resource(move || {
        let p = revoke_port.clone();
        async move {
            let stamp = p.scope_stamp();
            match revoke_intent.read().clone() {
                Some((report_id, share_id, key)) => {
                    let outcome = p.revoke_share(&report_id, &share_id, &key).await;
                    if stamp != p.scope_stamp() {
                        Some((key, Err(stale_text(STALE_TEXT))))
                    } else {
                        Some((key, outcome))
                    }
                }
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some((_, _, key)) = revoke_intent.read().clone() else {
            return;
        };
        let outcome = (*revoke_r.read()).clone();
        let Some(Some((came, result))) = outcome else {
            return;
        };
        if came != key {
            return;
        }
        let mut intent = revoke_intent;
        intent.set(None);
        match result {
            Ok(id) => {
                let mut failed = revoke_failed;
                failed.set(None);
                let mut note = revoke_notice;
                note.set(Some(format!("Access revoked ({id}).")));
                let mut view = view_r;
                view.restart();
                let mut data = data_r;
                data.restart();
                let mut lib = library_r;
                lib.restart();
            }
            Err(error) => {
                let mut failed = revoke_failed;
                failed.set(Some(error));
            }
        }
    });
    let mut edit_title = use_signal(String::new);
    let mut edit_description = use_signal(String::new);
    let mut edit_theme = use_signal(|| "midnight".to_owned());
    let mut edit_accent = use_signal(String::new);
    let mut edit_density = use_signal(String::new);
    let mut edit_color_mode = use_signal(String::new);
    let mut edit_navigation = use_signal(String::new);
    let mut edit_appearance = use_signal(|| None::<AppearanceRow>);
    let mut edit_from = use_signal(String::new);
    let mut edit_to = use_signal(String::new);
    let mut edit_currency = use_signal(String::new);
    let mut edit_widgets = use_signal(Vec::<WidgetRow>::new);
    let mut edit_seeded = use_signal(|| None::<(String, i64)>);
    use_effect(move || {
        let Some(want_id) = picked.read().clone() else {
            return;
        };
        let got = view_r.read();
        let Some(Ok(found)) = &*got else {
            return;
        };
        if found.id != want_id {
            return;
        }
        let stamp = (found.id.clone(), found.version);
        if edit_seeded.read().clone() == Some(stamp.clone()) {
            return;
        }
        let seed_title = found.definition.title.clone();
        let seed_description = found.definition.description.clone();
        let seed_theme = found.definition.theme.clone();
        let seed_accent = found.definition.accent.clone();
        let seed_density = found.definition.density.clone();
        let seed_color = found.definition.color_mode.clone().unwrap_or_default();
        let seed_navigation = found.definition.navigation.clone();
        let seed_appearance = found.definition.appearance.clone();
        let seed_from = found.filters.from.clone();
        let seed_to = found.filters.to.clone();
        let seed_currency = found.filters.currency.clone();
        let seed_widgets = found.definition.widgets.clone();
        edit_seeded.set(Some(stamp));
        edit_title.set(seed_title);
        edit_description.set(seed_description);
        edit_theme.set(seed_theme);
        edit_accent.set(seed_accent);
        edit_density.set(seed_density);
        edit_color_mode.set(seed_color);
        edit_navigation.set(seed_navigation);
        edit_appearance.set(seed_appearance);
        edit_from.set(seed_from);
        edit_to.set(seed_to);
        edit_currency.set(seed_currency);
        edit_widgets.set(seed_widgets);
    });
    let save_intent = use_signal(|| None::<(SaveRequest, String)>);
    let save_failed = use_signal(|| None::<ItError>);
    let save_notice = use_signal(|| None::<String>);
    let save_port = port.clone();
    let save_r = use_resource(move || {
        let p = save_port.clone();
        async move {
            let stamp = p.scope_stamp();
            match save_intent.read().clone() {
                Some((request, key)) => {
                    let outcome = p.save(&request, &key).await;
                    if stamp != p.scope_stamp() {
                        Some((key, Err(stale_text(STALE_TEXT))))
                    } else {
                        Some((key, outcome))
                    }
                }
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some((_, key)) = save_intent.read().clone() else {
            return;
        };
        let outcome = (*save_r.read()).clone();
        let Some(Some((came, result))) = outcome else {
            return;
        };
        if came != key {
            return;
        }
        let mut intent = save_intent;
        intent.set(None);
        match result {
            Ok(version) => {
                let mut failed = save_failed;
                failed.set(None);
                let mut note = save_notice;
                note.set(Some(format!("Report saved as version {version}.")));
                let mut view = view_r;
                view.restart();
                let mut data = data_r;
                data.restart();
                let mut lib = library_r;
                lib.restart();
            }
            Err(error) => {
                let mut failed = save_failed;
                failed.set(Some(error));
            }
        }
    });
    let restore_intent = use_signal(|| None::<(String, i64, i64, String)>);
    let restore_failed = use_signal(|| None::<ItError>);
    let restore_notice = use_signal(|| None::<String>);
    let restore_port = port.clone();
    let restore_r = use_resource(move || {
        let p = restore_port.clone();
        async move {
            let stamp = p.scope_stamp();
            match restore_intent.read().clone() {
                Some((report_id, version, expected, key)) => {
                    let outcome = p.restore(&report_id, version, expected, &key).await;
                    if stamp != p.scope_stamp() {
                        Some((key, Err(stale_text(STALE_TEXT))))
                    } else {
                        Some((key, outcome))
                    }
                }
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some((_, _, _, key)) = restore_intent.read().clone() else {
            return;
        };
        let outcome = (*restore_r.read()).clone();
        let Some(Some((came, result))) = outcome else {
            return;
        };
        if came != key {
            return;
        }
        let mut intent = restore_intent;
        intent.set(None);
        match result {
            Ok(version) => {
                let mut failed = restore_failed;
                failed.set(None);
                let mut note = restore_notice;
                note.set(Some(format!(
                    "Report restored as version {version}."
                )));
                let mut view = view_r;
                view.restart();
                let mut data = data_r;
                data.restart();
                let mut lib = library_r;
                lib.restart();
            }
            Err(error) => {
                let mut failed = restore_failed;
                failed.set(Some(error));
            }
        }
    });
    let mut new_widget_id = use_signal(String::new);
    let mut new_widget_title = use_signal(String::new);
    let mut new_widget_metric = use_signal(String::new);
    let got_library = library_r.read();
    let library: Option<ExecutiveLibrary> = (*got_library)
        .as_ref()
        .and_then(|result| result.as_ref().ok())
        .cloned();
    let library_error = (*got_library)
        .as_ref()
        .and_then(|result| result.as_ref().err())
        .cloned();
    let library_waiting = (*got_library).is_none();
    let want = picked.read().clone();
    let got_view = view_r.read();
    let view: Option<ReportView> = if want.is_some() {
        (*got_view)
            .as_ref()
            .and_then(|result| result.as_ref().ok())
            .filter(|found| Some(found.id.clone()) == want)
            .cloned()
    } else {
        None
    };
    let view_error = if want.is_some() && view.is_none() {
        (*got_view)
            .as_ref()
            .and_then(|result| result.as_ref().err())
            .cloned()
    } else {
        None
    };
    let view_waiting = want.is_some() && view.is_none() && view_error.is_none();
    let got_data = data_r.read();
    let report_data: Option<ReportData> = if want.is_some() {
        (*got_data)
            .as_ref()
            .and_then(|result| result.as_ref().ok())
            .filter(|_| view.is_some())
            .cloned()
    } else {
        None
    };
    let data_error = if want.is_some() && view.is_some() && report_data.is_none() {
        (*got_data)
            .as_ref()
            .and_then(|result| result.as_ref().err())
            .cloned()
    } else {
        None
    };
    let data_waiting =
        want.is_some() && view.is_some() && report_data.is_none() && data_error.is_none();
    let query_text = query.read().clone();
    let rows: Vec<ReportSummary> = library
        .as_ref()
        .map(|page| visible_reports(page, &query_text))
        .unwrap_or_default();
    let owned = library
        .as_ref()
        .map(|page| page.reports.iter().filter(|row| row.owner).count())
        .unwrap_or(0);
    let shared_count = library
        .as_ref()
        .map(|page| page.reports.iter().filter(|row| !row.owner).count())
        .unwrap_or(0);
    let create_busy = create_intent.read().is_some();
    let create_error = create_failed.read().clone();
    let title_text = title.read().clone();
    let recipient_query_text = recipient_query.read().clone();
    let mode_now = share_mode.read().clone();
    let recipient_now = recipient.read().clone();
    let assignment_now = assignment.read().clone();
    let widgets_now = picked_widgets.read().clone();
    let request_now: Option<ShareRequest> = match (&view, &recipient_now) {
        (Some(found), Some(person)) => {
            let chosen: Vec<String> = found
                .definition
                .widgets
                .iter()
                .filter(|widget| widgets_now.contains(&widget.id))
                .map(|widget| widget.id.clone())
                .collect();
            build_request(found, person, &mode_now, assignment_now.clone(), chosen)
        }
        _ => None,
    };
    let staged_now = staged.read().clone();
    let staged_ok = match (&request_now, &staged_now) {
        (Some(request), Some((tag, _))) => *tag == share_signature(request),
        _ => false,
    };
    let preview_busy = preview_intent.read().is_some();
    let share_busy = share_intent.read().is_some();
    let preview_error = preview_failed.read().clone();
    let share_error = share_failed.read().clone();
    let revoke_busy = revoke_intent.read().is_some();
    let revoking = revoke_intent
        .read()
        .clone()
        .map(|(_, share_id, _)| share_id);
    let revoke_error = revoke_failed.read().clone();
    let revoke_notice_text = revoke_notice.read().clone();
    let shares_now: Vec<ShareRow> = view.as_ref().map(revoke_shares).unwrap_or_default();
    let notice_text = notice.read().clone();
    let form_error_text = form_error.read().clone();
    let got_recipients = recipients_r.read();
    let recipient_tag = match (&want, &recipient_intent.read().clone()) {
        (Some(report_id), Some((owner, q))) if *owner == *report_id => {
            Some(format!("{report_id}\u{1f}{q}"))
        }
        _ => None,
    };
    let recipient_list: Option<Vec<Recipient>> = match (&recipient_tag, &*got_recipients) {
        (Some(tag), Some(Some((came, Ok(found))))) if came == tag => Some(found.clone()),
        _ => None,
    };
    let recipient_error: Option<ItError> = match (&recipient_tag, &*got_recipients) {
        (Some(tag), Some(Some((came, Err(error))))) if came == tag => Some(error.clone()),
        _ => None,
    };
    let recipient_waiting =
        recipient_tag.is_some() && recipient_list.is_none() && recipient_error.is_none();
    let got_contexts = contexts_r.read();
    let context_tag: Option<String> = match (&want, &recipient_now, mode_now.as_str()) {
        (Some(report_id), Some(person), "recipient") => {
            Some(format!("{report_id}\u{1f}{}", person.id))
        }
        _ => None,
    };
    let context_list: Option<Vec<PreviewContextChoice>> = match (&context_tag, &*got_contexts) {
        (Some(tag), Some(Some((came, Ok(found))))) if came == tag => Some(found.clone()),
        _ => None,
    };
    let context_error: Option<ItError> = match (&context_tag, &*got_contexts) {
        (Some(tag), Some(Some((came, Err(error))))) if came == tag => Some(error.clone()),
        _ => None,
    };
    let context_waiting =
        context_tag.is_some() && context_list.is_none() && context_error.is_none();
    let retry_library = Callback::new(move |_: ()| {
        let mut r = library_r;
        r.restart();
    });
    let retry_view = Callback::new(move |_: ()| {
        let mut r = view_r;
        r.restart();
        let mut d = data_r;
        d.restart();
    });
    let check_create = Callback::new(move |_: ()| {
        let mut failed = create_failed;
        failed.set(None);
        let mut r = library_r;
        r.restart();
    });
    let check_share = Callback::new(move |_: ()| {
        let mut failed = share_failed;
        failed.set(None);
        let mut r = view_r;
        r.restart();
    });
    let check_revoke = Callback::new(move |_: ()| {
        let mut failed = revoke_failed;
        failed.set(None);
        let mut r = view_r;
        r.restart();
    });
    let submit_create = Callback::new(move |_: ()| {
        let raw = title.read().clone();
        let final_title = raw.trim().to_owned();
        if !title_ok(&final_title) {
            let mut err = form_error;
            err.set(Some(
                "Report title must be 1 to 120 characters without control characters.".to_owned(),
            ));
            return;
        }
        let mut err = form_error;
        err.set(None);
        let mut failed = create_failed;
        failed.set(None);
        let key = create_key(&final_title);
        let mut intent = create_intent;
        intent.set(Some((final_title, key)));
        let mut r = create_r;
        r.restart();
    });
    let submit_recipients = Callback::new(move |_: ()| {
        let Some(report_id) = picked.read().clone() else {
            return;
        };
        let q = recipient_query.read().clone();
        if !recipient_query_ok(&q) {
            let mut err = form_error;
            err.set(Some(
                "Recipient search must be at most 100 characters.".to_owned(),
            ));
            return;
        }
        let mut err = form_error;
        err.set(None);
        let mut person = recipient;
        person.set(None);
        let mut set_assignment = assignment;
        set_assignment.set(None);
        let mut stage = staged;
        stage.set(None);
        let mut intent = recipient_intent;
        intent.set(Some((report_id, q.trim().to_owned())));
        let mut r = recipients_r;
        r.restart();
    });
    let preview_request = request_now.clone();
    let submit_preview = Callback::new(move |_: ()| {
        let Some(request) = preview_request.clone() else {
            return;
        };
        let mut failed = preview_failed;
        failed.set(None);
        let mut intent = preview_intent;
        intent.set(Some(request));
        let mut r = preview_r;
        r.restart();
    });
    let check_save = Callback::new(move |_: ()| {
        let mut failed = save_failed;
        failed.set(None);
        let mut r = view_r;
        r.restart();
    });
    let check_restore = Callback::new(move |_: ()| {
        let mut failed = restore_failed;
        failed.set(None);
        let mut r = view_r;
        r.restart();
    });
    let draft_definition: Option<ReportDefinition> = view.as_ref().map(|found| {
        let _ = found;
        ReportDefinition {
            title: edit_title.read().clone(),
            description: edit_description.read().clone(),
            theme: edit_theme.read().clone(),
            color_mode: {
                let mode = edit_color_mode.read().clone();
                if mode.is_empty() {
                    None
                } else {
                    Some(mode)
                }
            },
            accent: edit_accent.read().clone(),
            density: edit_density.read().clone(),
            navigation: edit_navigation.read().clone(),
            appearance: edit_appearance.read().clone(),
            widgets: edit_widgets.read().clone(),
        }
    });
    let draft_filters: Option<ReportFilters> = view.as_ref().map(|found| {
        if found.owner && !found.locked_filters {
            ReportFilters {
                from: edit_from.read().clone(),
                to: edit_to.read().clone(),
                currency: edit_currency.read().clone(),
            }
        } else {
            found.filters.clone()
        }
    });
    let save_dirty = match (&view, &draft_definition, &draft_filters) {
        (Some(found), Some(definition), Some(filters)) => {
            let current = SaveRequest {
                report_id: found.id.clone(),
                expected_version: found.version,
                definition: found.definition.clone(),
                filters: found.filters.clone(),
            };
            let draft = SaveRequest {
                report_id: found.id.clone(),
                expected_version: found.version,
                definition: definition.clone(),
                filters: filters.clone(),
            };
            save_signature(&current) != save_signature(&draft)
        }
        _ => false,
    };
    let edit_seeded_now = match (&view, &edit_seeded.read().clone()) {
        (Some(found), Some(stamp)) => stamp == &(found.id.clone(), found.version),
        _ => false,
    };
    let save_busy = save_intent.read().is_some();
    let save_error = save_failed.read().clone();
    let save_notice_text = save_notice.read().clone();
    let restore_busy = restore_intent.read().is_some();
    let restoring = restore_intent
        .read()
        .clone()
        .map(|(_, version, _, _)| version);
    let restore_error = restore_failed.read().clone();
    let restore_notice_text = restore_notice.read().clone();
    let edit_title_text = edit_title.read().clone();
    let edit_description_text = edit_description.read().clone();
    let edit_theme_text = edit_theme.read().clone();
    let edit_accent_text = edit_accent.read().clone();
    let edit_density_text = edit_density.read().clone();
    let edit_color_mode_text = edit_color_mode.read().clone();
    let edit_navigation_text = edit_navigation.read().clone();
    let edit_appearance_now = edit_appearance.read().clone();
    let edit_from_text = edit_from.read().clone();
    let edit_to_text = edit_to.read().clone();
    let edit_currency_text = edit_currency.read().clone();
    let edit_widgets_now = edit_widgets.read().clone();
    let new_widget_id_text = new_widget_id.read().clone();
    let new_widget_title_text = new_widget_title.read().clone();
    let new_widget_metric_text = new_widget_metric.read().clone();
    let view_for_save = view.clone();
    let submit_save = Callback::new(move |_: ()| {
        let Some(found) = view_for_save.clone() else {
            return;
        };
        let definition = ReportDefinition {
            title: edit_title.read().clone(),
            description: edit_description.read().clone(),
            theme: edit_theme.read().clone(),
            color_mode: {
                let mode = edit_color_mode.read().clone();
                if mode.is_empty() {
                    None
                } else {
                    Some(mode)
                }
            },
            accent: edit_accent.read().clone(),
            density: edit_density.read().clone(),
            navigation: edit_navigation.read().clone(),
            appearance: edit_appearance.read().clone(),
            widgets: edit_widgets.read().clone(),
        };
        let filters = if found.owner && !found.locked_filters {
            ReportFilters {
                from: edit_from.read().clone(),
                to: edit_to.read().clone(),
                currency: edit_currency.read().clone(),
            }
        } else {
            found.filters.clone()
        };
        let Some(request) = build_save_request(&found, definition, filters) else {
            let raw = SaveRequest {
                report_id: found.id.clone(),
                expected_version: found.version,
                definition: ReportDefinition {
                    title: edit_title.read().clone(),
                    description: edit_description.read().clone(),
                    theme: edit_theme.read().clone(),
                    color_mode: {
                        let mode = edit_color_mode.read().clone();
                        if mode.is_empty() {
                            None
                        } else {
                            Some(mode)
                        }
                    },
                    accent: edit_accent.read().clone(),
                    density: edit_density.read().clone(),
                    navigation: edit_navigation.read().clone(),
                    appearance: edit_appearance.read().clone(),
                    widgets: edit_widgets.read().clone(),
                },
                filters: if found.owner && !found.locked_filters {
                    ReportFilters {
                        from: edit_from.read().clone(),
                        to: edit_to.read().clone(),
                        currency: edit_currency.read().clone(),
                    }
                } else {
                    found.filters.clone()
                },
            };
            let mut err = form_error;
            err.set(Some(match save_request_ok(&raw) {
                Err(ItError::Invalid(message)) => message,
                _ => "Shared reports can only edit the shared widgets with the approved filters."
                    .to_owned(),
            }));
            return;
        };
        let mut err = form_error;
        err.set(None);
        let mut failed = save_failed;
        failed.set(None);
        let mut note = save_notice;
        note.set(None);
        let key = save_key(&request);
        let mut intent = save_intent;
        intent.set(Some((request, key)));
        let mut r = save_r;
        r.restart();
    });
    let submit_add_widget = Callback::new(move |_: ()| {
        let candidate = WidgetRow {
            id: new_widget_id.read().trim().to_owned(),
            title: new_widget_title.read().clone(),
            metric: new_widget_metric.read().clone(),
            kind: "kpi".to_owned(),
            html: None,
            css: None,
            breakdown: None,
            compare_period: None,
            columns: None,
            height: None,
            section: "Overview".to_owned(),
            description: String::new(),
            width: "half".to_owned(),
        };
        let mut err = form_error;
        if let Some(problem) = widget_problem(&candidate) {
            err.set(Some(problem.to_owned()));
            return;
        }
        let mut current = edit_widgets.read().clone();
        if current.iter().any(|seen| seen.id == candidate.id) {
            err.set(Some("Widget ids must be unique.".to_owned()));
            return;
        }
        if current.len() >= 30 {
            err.set(Some("A report can have at most 30 widgets.".to_owned()));
            return;
        }
        err.set(None);
        current.push(candidate);
        let mut list = edit_widgets;
        list.set(current);
        let mut wid = new_widget_id;
        wid.set(String::new());
        let mut wtitle = new_widget_title;
        wtitle.set(String::new());
    });
    let share_request = request_now.clone();
    let submit_share = Callback::new(move |_: ()| {
        let Some(request) = share_request.clone() else {
            return;
        };
        if !staged_ok {
            return;
        }
        let key = share_key(&request);
        let mut failed = share_failed;
        failed.set(None);
        let mut intent = share_intent;
        intent.set(Some((request, key)));
        let mut r = share_r;
        r.restart();
    });
    rsx! {
        div { class: "it-root",
            style { "{CSS}" }
            {head("Executive reports", &format!("IT · {holding_slug}"))}
            p { class: "it-muted", "Only reports you own or that were shared with you are listed. Shared reports show the owner's approved widgets and locked filters; nothing here broadens that access." }
            if let Some(page) = &library {
                div { class: "it-tiles",
                    div { class: "it-tile",
                        span { class: "it-tile-label", "Reports available" }
                        span { class: "it-tile-value", "{page.reports.len()}" }
                        span { class: "it-tile-caption", "Owned and shared with you" }
                    }
                    div { class: "it-tile",
                        span { class: "it-tile-label", "Owned by you" }
                        span { class: "it-tile-value", "{owned}" }
                        span { class: "it-tile-caption", "{shared_count} shared with you" }
                    }
                    div { class: "it-tile",
                        span { class: "it-tile-label", "Creation" }
                        span { class: "it-tile-value", if page.can_create { "Available" } else { "Not available" } }
                        span { class: "it-tile-caption",
                            if page.can_create { "Eligible executive author in this scope" } else { "Requires an eligible executive author role" }
                        }
                    }
                }
            }
            if let Some(page) = &library {
                if page.can_create {
                    section { class: "it-card", aria_label: "Create report",
                        h2 { class: "it-h2", "Create report" }
                        label { class: "it-form-label", r#for: "it-executive-title", "Report title" }
                        input {
                            id: "it-executive-title",
                            class: "it-search-input",
                            value: "{title_text}",
                            disabled: create_busy,
                            oninput: move |event: FormEvent| title.set(event.value()),
                        }
                        div { class: "it-action-row",
                            button {
                                class: "it-btn",
                                disabled: create_busy || !title_ok(&title_text),
                                onclick: move |_| submit_create.call(()),
                                if create_busy { "Creating…" } else { "Create report" }
                            }
                        }
                        if let Some(error) = &create_error {
                            {write_fail_block(error, check_create)}
                        }
                        if let Some(note) = &notice_text {
                            p { class: "it-done", role: "status", "{note}" }
                        }
                    }
                } else {
                    p { class: "it-muted", "Creating reports requires an eligible executive author role. Your library access is read-only for creation." }
                }
            }
            if let Some(message) = &form_error_text {
                p { class: "it-error", role: "alert", "{message}" }
            }
            section { class: "it-card", aria_label: "Executive report library",
                h2 { class: "it-h2", "Executive report library" }
                if library_waiting {
                    p { class: "it-muted", "Loading…" }
                }
                if let Some(error) = &library_error {
                    {fail_block(error, retry_library, SIGN_IN_TEXT, "That report was not found. It may have moved, or you may no longer have access to it.")}
                }
                if library.is_some() {
                    div { class: "it-search",
                        label { class: "it-search-label", r#for: "it-executive-filter", "Filter loaded reports" }
                        input {
                            id: "it-executive-filter",
                            class: "it-search-input",
                            value: "{query_text}",
                            oninput: move |event: FormEvent| query.set(event.value()),
                        }
                    }
                    if rows.is_empty() {
                        div { class: "it-empty",
                            p { class: "it-empty-title", "No reports available" }
                            p { class: "it-muted", "No owned or shared executive reports are available in your scope." }
                        }
                    }
                    div { class: "it-rows",
                        for row in rows.clone() {
                            {
                                let pick_id = row.id.clone();
                                let active = want.as_ref() == Some(&pick_id);
                                let sub = format!("{} · {} widget(s) · version {}", row.theme, row.widgets, row.version);
                                let tag = if row.owner { "Owned" } else { "Shared with you" }.to_owned();
                                rsx! {
                                    button {
                                        key: "{row.id}",
                                        class: if active { "it-row it-row-active" } else { "it-row" },
                                        aria_pressed: if active { "true" } else { "false" },
                                        onclick: move |_| {
                                            picked.set(Some(pick_id.clone()));
                                            let mut person = recipient;
                                            person.set(None);
                                            let mut set_assignment = assignment;
                                            set_assignment.set(None);
                                            let mut chosen = picked_widgets;
                                            chosen.set(Vec::new());
                                            let mut stage = staged;
                                            stage.set(None);
                                            let mut failed = preview_failed;
                                            failed.set(None);
                                            let mut share_fail = share_failed;
                                            share_fail.set(None);
                                            let mut intent = recipient_intent;
                                            intent.set(None);
                                            let mut pin = preview_intent;
                                            pin.set(None);
                                            let mut sin = share_intent;
                                            sin.set(None);
                                            let mut rin = revoke_intent;
                                            rin.set(None);
                                            let mut rfail = revoke_failed;
                                            rfail.set(None);
                                            let mut rnote = revoke_notice;
                                            rnote.set(None);
                                            let mut seeded = edit_seeded;
                                            seeded.set(None);
                                            let mut sin2 = save_intent;
                                            sin2.set(None);
                                            let mut sfail = save_failed;
                                            sfail.set(None);
                                            let mut snote = save_notice;
                                            snote.set(None);
                                            let mut rin2 = restore_intent;
                                            rin2.set(None);
                                            let mut rfail2 = restore_failed;
                                            rfail2.set(None);
                                            let mut rnote2 = restore_notice;
                                            rnote2.set(None);
                                            let mut v = view_r;
                                            v.restart();
                                            let mut d = data_r;
                                            d.restart();
                                        },
                                        span {
                                            span { class: "it-row-title", "{row.title}" }
                                            span { class: "it-row-sub", "{sub}" }
                                        }
                                        span { class: "it-row-amount", "{tag}" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if want.is_some() {
                section { class: "it-card", aria_label: "Report detail",
                    h2 { class: "it-h2", "Report detail" }
                    if view_waiting {
                        p { class: "it-muted", "Loading…" }
                    }
                    if let Some(error) = &view_error {
                        {fail_block(error, retry_view, SIGN_IN_TEXT, "That report was not found. It may have moved, or you may no longer have access to it.")}
                    }
                    if let Some(found) = &view {
                        {view_detail(found)}
                    }
                }
            }
            if let Some(found) = &view {
                if can_save(found) {
                    section { class: "it-card", aria_label: "Edit report",
                        h2 { class: "it-h2", "Edit report" }
                        p { class: "it-muted", "Saving stores a new version of this report. If someone else saved first, your save is refused and you reload to review the current version before editing again." }
                        if !found.owner {
                            p { class: "it-muted", "You are editing a shared report. Only the shared widgets and the approved filters can change; each widget's metric and breakdown stay as published." }
                        }
                        label { class: "it-form-label", r#for: "it-executive-edit-title", "Report title" }
                        input {
                            id: "it-executive-edit-title",
                            class: "it-search-input",
                            value: "{edit_title_text}",
                            disabled: save_busy,
                            oninput: move |event: FormEvent| edit_title.set(event.value()),
                        }
                        label { class: "it-form-label", r#for: "it-executive-edit-description", "Description" }
                        input {
                            id: "it-executive-edit-description",
                            class: "it-search-input",
                            value: "{edit_description_text}",
                            disabled: save_busy,
                            oninput: move |event: FormEvent| edit_description.set(event.value()),
                        }
                        label { class: "it-form-label", r#for: "it-executive-edit-theme", "Theme" }
                        select {
                            id: "it-executive-edit-theme",
                            class: "it-select",
                            value: "{edit_theme_text}",
                            disabled: save_busy,
                            onchange: move |event: FormEvent| edit_theme.set(event.value()),
                            for theme in REPORT_THEMES {
                                option { value: "{theme}", "{theme}" }
                            }
                        }
                        label { class: "it-form-label", r#for: "it-executive-edit-accent", "Accent" }
                        select {
                            id: "it-executive-edit-accent",
                            class: "it-select",
                            value: "{edit_accent_text}",
                            disabled: save_busy,
                            onchange: move |event: FormEvent| edit_accent.set(event.value()),
                            option { value: "", "Default accent" }
                            for accent in REPORT_ACCENTS {
                                option { value: "{accent}", "{accent}" }
                            }
                        }
                        label { class: "it-form-label", r#for: "it-executive-edit-density", "Density" }
                        select {
                            id: "it-executive-edit-density",
                            class: "it-select",
                            value: "{edit_density_text}",
                            disabled: save_busy,
                            onchange: move |event: FormEvent| edit_density.set(event.value()),
                            option { value: "", "Default density" }
                            for density in REPORT_DENSITIES {
                                option { value: "{density}", "{density}" }
                            }
                        }
                        label { class: "it-form-label", r#for: "it-executive-edit-color-mode", "Color mode" }
                        select {
                            id: "it-executive-edit-color-mode",
                            class: "it-select",
                            value: "{edit_color_mode_text}",
                            disabled: save_busy,
                            onchange: move |event: FormEvent| edit_color_mode.set(event.value()),
                            option { value: "", "No color mode set" }
                            for mode in REPORT_COLOR_MODES {
                                option { value: "{mode}", "{mode}" }
                            }
                        }
                        label { class: "it-form-label", r#for: "it-executive-edit-navigation", "Navigation" }
                        select {
                            id: "it-executive-edit-navigation",
                            class: "it-select",
                            value: "{edit_navigation_text}",
                            disabled: save_busy,
                            onchange: move |event: FormEvent| edit_navigation.set(event.value()),
                            option { value: "", "Default navigation" }
                            for navigation in REPORT_NAVIGATIONS {
                                option { value: "{navigation}", "{navigation}" }
                            }
                        }
                        if let Some(appearance) = &edit_appearance_now {
                            label { class: "it-form-label", r#for: "it-executive-edit-font", "Font" }
                            select {
                                id: "it-executive-edit-font",
                                class: "it-select",
                                value: "{appearance.font}",
                                disabled: save_busy,
                                onchange: move |event: FormEvent| {
                                    let mut cur = edit_appearance.read().clone();
                                    if let Some(row) = cur.as_mut() {
                                        row.font = event.value();
                                    }
                                    edit_appearance.set(cur);
                                },
                                for font in REPORT_FONTS {
                                    option { value: "{font}", "{font}" }
                                }
                            }
                            label { class: "it-form-label", r#for: "it-executive-edit-corners", "Corners" }
                            select {
                                id: "it-executive-edit-corners",
                                class: "it-select",
                                value: "{appearance.corners}",
                                disabled: save_busy,
                                onchange: move |event: FormEvent| {
                                    let mut cur = edit_appearance.read().clone();
                                    if let Some(row) = cur.as_mut() {
                                        row.corners = event.value();
                                    }
                                    edit_appearance.set(cur);
                                },
                                for corners in REPORT_CORNERS {
                                    option { value: "{corners}", "{corners}" }
                                }
                            }
                            label { class: "it-form-label", r#for: "it-executive-edit-surface", "Surface" }
                            select {
                                id: "it-executive-edit-surface",
                                class: "it-select",
                                value: "{appearance.surface}",
                                disabled: save_busy,
                                onchange: move |event: FormEvent| {
                                    let mut cur = edit_appearance.read().clone();
                                    if let Some(row) = cur.as_mut() {
                                        row.surface = event.value();
                                    }
                                    edit_appearance.set(cur);
                                },
                                for surface in REPORT_SURFACES {
                                    option { value: "{surface}", "{surface}" }
                                }
                            }
                        }
                        if found.owner && !found.locked_filters {
                            label { class: "it-form-label", r#for: "it-executive-edit-from", "Period from (YYYY-MM-DD)" }
                            input {
                                id: "it-executive-edit-from",
                                class: "it-search-input",
                                value: "{edit_from_text}",
                                disabled: save_busy,
                                oninput: move |event: FormEvent| edit_from.set(event.value()),
                            }
                            label { class: "it-form-label", r#for: "it-executive-edit-to", "Period to (YYYY-MM-DD)" }
                            input {
                                id: "it-executive-edit-to",
                                class: "it-search-input",
                                value: "{edit_to_text}",
                                disabled: save_busy,
                                oninput: move |event: FormEvent| edit_to.set(event.value()),
                            }
                            label { class: "it-form-label", r#for: "it-executive-edit-currency", "Currency" }
                            input {
                                id: "it-executive-edit-currency",
                                class: "it-search-input",
                                value: "{edit_currency_text}",
                                disabled: save_busy,
                                oninput: move |event: FormEvent| edit_currency.set(event.value()),
                            }
                        } else {
                            p { class: "it-muted", "Filters are locked to {found.filters.from} to {found.filters.to} · {found.filters.currency}." }
                        }
                        p { class: "it-form-label", "Widgets" }
                        if edit_widgets_now.is_empty() {
                            p { class: "it-muted", "This report has no widgets. Saving keeps it empty." }
                        }
                        div {
                            for (index, widget) in edit_widgets_now.clone().iter().enumerate() {
                                {
                                    let title_id = format!("it-executive-widget-{index}-title");
                                    let section_id = format!("it-executive-widget-{index}-section");
                                    let description_id = format!("it-executive-widget-{index}-description");
                                    let width_id = format!("it-executive-widget-{index}-width");
                                    let metric_line = format!(
                                        "{} · {} · {}",
                                        widget.metric,
                                        widget.kind,
                                        widget.breakdown.clone().unwrap_or_else(|| "default".to_owned())
                                    );
                                    rsx! {
                                        div { class: "it-card", key: "{widget.id}",
                                            p { class: "it-muted", "{metric_line}" }
                                            label { class: "it-form-label", r#for: "{title_id}", "Widget title" }
                                            input {
                                                id: "{title_id}",
                                                class: "it-search-input",
                                                value: "{widget.title}",
                                                disabled: save_busy,
                                                oninput: move |event: FormEvent| {
                                                    let mut cur = edit_widgets.read().clone();
                                                    if let Some(row) = cur.get_mut(index) {
                                                        row.title = event.value();
                                                    }
                                                    edit_widgets.set(cur);
                                                },
                                            }
                                            label { class: "it-form-label", r#for: "{section_id}", "Widget section" }
                                            input {
                                                id: "{section_id}",
                                                class: "it-search-input",
                                                value: "{widget.section}",
                                                disabled: save_busy,
                                                oninput: move |event: FormEvent| {
                                                    let mut cur = edit_widgets.read().clone();
                                                    if let Some(row) = cur.get_mut(index) {
                                                        row.section = event.value();
                                                    }
                                                    edit_widgets.set(cur);
                                                },
                                            }
                                            label { class: "it-form-label", r#for: "{description_id}", "Widget description" }
                                            input {
                                                id: "{description_id}",
                                                class: "it-search-input",
                                                value: "{widget.description}",
                                                disabled: save_busy,
                                                oninput: move |event: FormEvent| {
                                                    let mut cur = edit_widgets.read().clone();
                                                    if let Some(row) = cur.get_mut(index) {
                                                        row.description = event.value();
                                                    }
                                                    edit_widgets.set(cur);
                                                },
                                            }
                                            label { class: "it-form-label", r#for: "{width_id}", "Widget width" }
                                            select {
                                                id: "{width_id}",
                                                class: "it-select",
                                                value: "{widget.width}",
                                                disabled: save_busy,
                                                onchange: move |event: FormEvent| {
                                                    let mut cur = edit_widgets.read().clone();
                                                    if let Some(row) = cur.get_mut(index) {
                                                        row.width = event.value();
                                                    }
                                                    edit_widgets.set(cur);
                                                },
                                                option { value: "", "Default width" }
                                                for width in WIDGET_WIDTHS {
                                                    option { value: "{width}", "{width}" }
                                                }
                                            }
                                            if can_change_widgets(found) {
                                                div { class: "it-action-row",
                                                    button {
                                                        class: "it-btn it-btn-ghost",
                                                        disabled: save_busy,
                                                        onclick: move |_| {
                                                            let mut cur = edit_widgets.read().clone();
                                                            if index < cur.len() {
                                                                cur.remove(index);
                                                            }
                                                            edit_widgets.set(cur);
                                                        },
                                                        "Remove widget"
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        if can_change_widgets(found) {
                            p { class: "it-form-label", "Add widget" }
                            label { class: "it-form-label", r#for: "it-executive-new-widget-id", "Widget id" }
                            input {
                                id: "it-executive-new-widget-id",
                                class: "it-search-input",
                                value: "{new_widget_id_text}",
                                disabled: save_busy,
                                oninput: move |event: FormEvent| new_widget_id.set(event.value()),
                            }
                            label { class: "it-form-label", r#for: "it-executive-new-widget-title", "Widget title" }
                            input {
                                id: "it-executive-new-widget-title",
                                class: "it-search-input",
                                value: "{new_widget_title_text}",
                                disabled: save_busy,
                                oninput: move |event: FormEvent| new_widget_title.set(event.value()),
                            }
                            label { class: "it-form-label", r#for: "it-executive-new-widget-metric", "Metric" }
                            select {
                                id: "it-executive-new-widget-metric",
                                class: "it-select",
                                value: "{new_widget_metric_text}",
                                disabled: save_busy,
                                onchange: move |event: FormEvent| new_widget_metric.set(event.value()),
                                option { value: "", "Choose a metric" }
                                for metric in METRIC_IDS {
                                    option { value: "{metric}", "{metric}" }
                                }
                            }
                            div { class: "it-action-row",
                                button {
                                    class: "it-btn it-btn-ghost",
                                    disabled: save_busy,
                                    onclick: move |_| submit_add_widget.call(()),
                                    "Add widget"
                                }
                            }
                        }
                        div { class: "it-action-row",
                            button {
                                class: "it-btn",
                                disabled: save_busy || !edit_seeded_now || !save_dirty,
                                onclick: move |_| submit_save.call(()),
                                if save_busy { "Saving…" } else { "Save report" }
                            }
                        }
                        if let Some(error) = &save_error {
                            {write_fail_block(error, check_save)}
                        }
                        if let Some(note) = &save_notice_text {
                            p { class: "it-done", role: "status", "{note}" }
                        }
                    }
                }
            }
            if let Some(found) = &view {
                if found.owner && found.can_edit {
                    section { class: "it-card", aria_label: "Saved revisions",
                        h2 { class: "it-h2", "Saved revisions" }
                        p { class: "it-muted", "Restoring saves the chosen revision as a new version. The current version and its shares stay in place until the restore succeeds." }
                        if found.revisions.is_empty() {
                            p { class: "it-muted", "No saved revisions yet." }
                        }
                        div { class: "it-rows",
                            for revision in found.revisions.clone() {
                                {
                                    let report_id = found.id.clone();
                                    let expected = found.version;
                                    let version = revision.version;
                                    let allowed = can_restore(found, version);
                                    let busy_this = restoring == Some(version);
                                    let tag = if version == found.version {
                                        "Current".to_owned()
                                    } else {
                                        format_millis(revision.created_at)
                                    };
                                    rsx! {
                                        div { class: "it-row", key: "{revision.version}",
                                            span {
                                                span { class: "it-row-title", "Version {version}" }
                                                span { class: "it-row-sub", "{tag}" }
                                            }
                                            button {
                                                class: "it-btn it-btn-ghost",
                                                disabled: restore_busy || !allowed,
                                                onclick: move |_| {
                                                    let key = restore_key(&report_id, version, expected);
                                                    let mut failed = restore_failed;
                                                    failed.set(None);
                                                    let mut note = restore_notice;
                                                    note.set(None);
                                                    let mut intent = restore_intent;
                                                    intent.set(Some((report_id.clone(), version, expected, key)));
                                                    let mut r = restore_r;
                                                    r.restart();
                                                },
                                                if busy_this { "Restoring…" } else { "Restore this version" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        if let Some(error) = &restore_error {
                            {write_fail_block(error, check_restore)}
                        }
                        if let Some(note) = &restore_notice_text {
                            p { class: "it-done", role: "status", "{note}" }
                        }
                    }
                }
            }
            if let Some(found) = &view {
                if found.owner {
                    section { class: "it-card", aria_label: "Active shares",
                        h2 { class: "it-h2", "Active shares" }
                        p { class: "it-muted", "Revoking removes this share's access. The report and its other shares stay in place." }
                        if shares_now.is_empty() {
                            p { class: "it-muted", "No active shares." }
                        }
                        div { class: "it-rows",
                            for share in shares_now.clone() {
                                {
                                    let report_id = found.id.clone();
                                    let share_id = share.id.clone();
                                    let expires = match share.expires_at {
                                        Some(at) => format_millis(at),
                                        None => "No expiry".to_owned(),
                                    };
                                    let busy_this = revoking.as_ref() == Some(&share_id);
                                    rsx! {
                                        div { class: "it-row", key: "{share.id}",
                                            span {
                                                span { class: "it-row-title", "{share.name}" }
                                                span { class: "it-row-sub", "{share.role} · {share.mode} · {share.widget_ids.len()} widget(s) · {expires}" }
                                            }
                                            button {
                                                class: "it-btn it-btn-ghost",
                                                disabled: revoke_busy,
                                                onclick: move |_| {
                                                    let key = share_revoke_key(&report_id, &share_id);
                                                    let mut failed = revoke_failed;
                                                    failed.set(None);
                                                    let mut note = revoke_notice;
                                                    note.set(None);
                                                    let mut intent = revoke_intent;
                                                    intent.set(Some((report_id.clone(), share_id.clone(), key)));
                                                    let mut r = revoke_r;
                                                    r.restart();
                                                },
                                                if busy_this { "Revoking…" } else { "Revoke access" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        if let Some(error) = &revoke_error {
                            {write_fail_block(error, check_revoke)}
                        }
                        if let Some(note) = &revoke_notice_text {
                            p { class: "it-done", role: "status", "{note}" }
                        }
                    }
                }
            }
            if want.is_some() && view.is_some() {
                section { class: "it-card", aria_label: "Report data",
                    h2 { class: "it-h2", "Report data" }
                    if data_waiting {
                        p { class: "it-muted", "Loading…" }
                    }
                    if let Some(error) = &data_error {
                        {fail_block(error, retry_view, SIGN_IN_TEXT, "That report was not found. It may have moved, or you may no longer have access to it.")}
                    }
                    if let Some(page) = &report_data {
                        {data_detail(page)}
                    }
                }
            }
            if let Some(found) = &view {
                if found.can_share {
                    section { class: "it-card", aria_label: "Share report request",
                        h2 { class: "it-h2", "Share report request" }
                        p { class: "it-muted", "Preview shows exactly what the recipient will see, read with the selected access. Sharing grants viewer access to the chosen widgets only, with this report's filters locked." }
                        label { class: "it-form-label", r#for: "it-executive-recipient-search", "Search recipients" }
                        div { class: "it-action-row",
                            input {
                                id: "it-executive-recipient-search",
                                class: "it-search-input",
                                value: "{recipient_query_text}",
                                oninput: move |event: FormEvent| recipient_query.set(event.value()),
                            }
                            button {
                                class: "it-btn",
                                onclick: move |_| submit_recipients.call(()),
                                "Search"
                            }
                        }
                        if recipient_waiting {
                            p { class: "it-muted", "Loading…" }
                        }
                        if let Some(error) = &recipient_error {
                            p { class: "it-error", role: "alert", "{error_line(error)}" }
                        }
                        if let Some(people) = &recipient_list {
                            if people.is_empty() {
                                p { class: "it-muted", "No matching recipients." }
                            }
                            div { class: "it-rows",
                                for person in people.clone() {
                                    {
                                        let pick_person = person.clone();
                                        let active = recipient_now.as_ref() == Some(&person);
                                        rsx! {
                                            button {
                                                key: "{person.id}",
                                                class: if active { "it-row it-row-active" } else { "it-row" },
                                                aria_pressed: if active { "true" } else { "false" },
                                                onclick: move |_| {
                                                    recipient.set(Some(pick_person.clone()));
                                                    let mut set_assignment = assignment;
                                                    set_assignment.set(None);
                                                    let mut stage = staged;
                                                    stage.set(None);
                                                    let mut r = contexts_r;
                                                    r.restart();
                                                },
                                                span {
                                                    span { class: "it-row-title", "{person.name}" }
                                                    span { class: "it-row-sub", "{person.id}" }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        if let Some(person) = &recipient_now {
                            p { class: "it-muted", "Recipient: {person.name}" }
                        }
                        label { class: "it-form-label", r#for: "it-executive-share-mode", "Access mode" }
                        select {
                            id: "it-executive-share-mode",
                            class: "it-select",
                            value: "{mode_now}",
                            onchange: move |event: FormEvent| {
                                share_mode.set(event.value());
                                let mut set_assignment = assignment;
                                set_assignment.set(None);
                                let mut stage = staged;
                                stage.set(None);
                                let mut r = contexts_r;
                                r.restart();
                            },
                            option { value: "recipient", "Recipient access" }
                            option { value: "distribution", "Distribution access" }
                        }
                        if mode_now == "recipient" && recipient_now.is_some() {
                            if context_waiting {
                                p { class: "it-muted", "Loading recipient access…" }
                            }
                            if let Some(error) = &context_error {
                                p { class: "it-error", role: "alert", "{error_line(error)}" }
                            }
                            if let Some(choices) = &context_list {
                                if choices.is_empty() {
                                    p { class: "it-muted", "This recipient has no active work access to preview." }
                                } else {
                                    label { class: "it-form-label", r#for: "it-executive-context", "Recipient work access" }
                                    select {
                                        id: "it-executive-context",
                                        class: "it-select",
                                        value: "{assignment_now.clone().unwrap_or_default()}",
                                        onchange: move |event: FormEvent| {
                                            let chosen = event.value();
                                            assignment.set(if chosen.is_empty() { None } else { Some(chosen) });
                                            let mut stage = staged;
                                            stage.set(None);
                                        },
                                        option { value: "", "Choose recipient access" }
                                        for choice in choices.clone() {
                                            option { value: "{choice.id}", "{choice.label}" }
                                        }
                                    }
                                }
                            }
                        }
                        p { class: "it-form-label", "Widgets to share" }
                        if found.definition.widgets.is_empty() {
                            p { class: "it-muted", "This report has no widgets to share." }
                        }
                        div {
                            for widget in found.definition.widgets.clone() {
                                {
                                    let widget_id = widget.id.clone();
                                    let label = format!("{} · {}", widget.title, widget.metric);
                                    rsx! {
                                        label { class: "it-check", key: "{widget.id}",
                                            input {
                                                r#type: "checkbox",
                                                checked: widgets_now.contains(&widget.id),
                                                disabled: preview_busy || share_busy,
                                                onclick: move |_| {
                                                    let mut cur = picked_widgets.read().clone();
                                                    toggle_in(&mut cur, &widget_id);
                                                    let mut set_widgets = picked_widgets;
                                                    set_widgets.set(cur);
                                                    let mut stage = staged;
                                                    stage.set(None);
                                                },
                                            }
                                            span { "{label}" }
                                        }
                                    }
                                }
                            }
                        }
                        p { class: "it-muted", "Filters are locked to {found.filters.from} to {found.filters.to} · {found.filters.currency}." }
                        div { class: "it-action-row",
                            button {
                                class: "it-btn",
                                disabled: request_now.is_none() || preview_busy || share_busy,
                                onclick: move |_| submit_preview.call(()),
                                if preview_busy { "Previewing…" } else { "Preview share" }
                            }
                        }
                        if let Some(error) = &preview_error {
                            {write_fail_block(error, check_share)}
                        }
                        if let Some((_, page)) = &staged_now {
                            if staged_ok {
                                {preview_detail(page)}
                                div { class: "it-action-row",
                                    button {
                                        class: "it-btn",
                                        disabled: share_busy,
                                        onclick: move |_| submit_share.call(()),
                                        if share_busy { "Sharing…" } else { "Share viewer access" }
                                    }
                                }
                                p { class: "it-muted", "Sharing grants viewer access only. Editors are granted through the report workspace, not here." }
                            } else {
                                p { class: "it-muted", "The share details changed. Preview again before sharing." }
                            }
                        }
                        if let Some(error) = &share_error {
                            {write_fail_block(error, check_share)}
                        }
                        if let Some(note) = &notice_text {
                            p { class: "it-done", role: "status", "{note}" }
                        }
                    }
                }
            }
        }
    }
}

fn view_detail(found: &ReportView) -> Element {
    let access = if found.owner {
        "Owned by you"
    } else {
        "Shared with you"
    };
    let editable = if found.can_edit {
        "Can edit"
    } else {
        "Read-only"
    };
    rsx! {
        div {
            dl { class: "it-fields",
                {field_row("Title", &found.definition.title)}
                if !found.definition.description.is_empty() {
                    {field_row("Description", &found.definition.description)}
                }
                {field_row("Access", access)}
                {field_row("Editing", editable)}
                if found.locked_filters {
                    {field_row("Filters", "Locked by the sharing owner")}
                }
                {field_row("Period", &format!("{} to {}", found.filters.from, found.filters.to))}
                {field_row("Currency", &found.filters.currency)}
                {field_row("Theme", &found.definition.theme)}
                {field_row("Version", &found.version.to_string())}
                {field_row("Updated", &format_millis(found.updated_at))}
            }
            if !found.revisions.is_empty() {
                p { class: "it-muted", "{found.revisions.len()} saved revision(s). Latest version {found.version}." }
            }
            p { class: "it-related-title", "Widgets" }
            if found.definition.widgets.is_empty() {
                p { class: "it-muted", "No widgets in this report." }
            }
            div { class: "it-rows",
                for widget in found.definition.widgets.clone() {
                    div { class: "it-row", key: "{widget.id}",
                        span {
                            span { class: "it-row-title", "{widget.title}" }
                            span { class: "it-row-sub", "{widget.metric} · {widget.kind} · {widget.section}" }
                        }
                        span { class: "it-row-amount", "{widget.width}" }
                    }
                }
            }
        }
    }
}

fn data_detail(page: &ReportData) -> Element {
    rsx! {
        div {
            p { class: "it-muted", "Read as {page.mode} · version {page.version} · share version {page.share_version} · {page.comparisons} comparison(s) · updated {format_millis(page.updated_at)}" }
            if page.metrics.is_empty() {
                p { class: "it-muted", "No metric data returned." }
            }
            div { class: "it-rows",
                for line in page.metrics.clone() {
                    div { class: "it-row", key: "{line.key}",
                        span {
                            span { class: "it-row-title", "{line.metric}" }
                            if !line.error.is_empty() {
                                span { class: "it-row-sub", "{line.error}" }
                            }
                        }
                        span { class: "it-row-amount", "{line.total} {line.unit}" }
                    }
                }
            }
        }
    }
}

fn preview_detail(page: &SharePreview) -> Element {
    rsx! {
        div {
            p { class: "it-muted", "Preview only — nothing is shared yet. Mode: {page.mode} · updated {format_millis(page.updated_at)}" }
            if let Some(context) = &page.recipient_context {
                p { class: "it-muted", "Recipient access: {context.role} · {context.scope}" }
            }
            if page.mode == "distribution" {
                p { class: "it-muted", "Distribution reads use your publisher access; the recipient still needs an active membership when the share is granted." }
            }
            div { class: "it-rows",
                for widget in page.widgets.clone() {
                    div { class: "it-row", key: "{widget.id}",
                        span {
                            span { class: "it-row-title", "{widget.title}" }
                            span { class: "it-row-sub", "{widget.metric} · {widget.status}" }
                        }
                        span { class: "it-row-amount", "{widget.total} {widget.unit}" }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_client::TransportResponse;
    use std::sync::{Arc, Mutex};

    fn run<T>(future: ExecutiveFut<'_, T>) -> Result<T, ItError> {
        use std::task::{Context as TaskContext, Poll, Waker};
        let mut future = Box::pin(future);
        let waker = Waker::noop();
        let mut cx = TaskContext::from_waker(&waker);
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    #[derive(Clone)]
    struct Rec {
        log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
        post_body: String,
        status: u16,
        fail_post: bool,
    }

    impl Rec {
        fn new(status: u16, post_body: &str) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                post_body: post_body.to_owned(),
                status,
                fail_post: false,
            }
        }

        fn down() -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                post_body: String::new(),
                status: 200,
                fail_post: true,
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl Transport for Rec {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "GET".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                String::new(),
            ));
            Err("get is not used by revoke".to_owned())
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "POST".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            if self.fail_post {
                return Err("connection lost".to_owned());
            }
            Ok(TransportResponse {
                status: self.status,
                body: self.post_body.clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used by revoke".to_owned())
        }
    }

    fn http(rec: Rec) -> HttpExecutivePort<Rec> {
        let context =
            Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context");
        HttpExecutivePort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
                ("x-erpx-context-company".to_owned(), "stale".to_owned()),
            ],
            rec,
        )
        .with_context(context)
    }

    fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    fn sample_view(owner: bool) -> ReportView {
        ReportView {
            id: "report-1".to_owned(),
            owner,
            can_edit: owner,
            can_share: owner,
            version: 4,
            definition: ReportDefinition {
                title: "Sales".to_owned(),
                description: String::new(),
                theme: "midnight".to_owned(),
                color_mode: None,
                accent: String::new(),
                density: String::new(),
                navigation: String::new(),
                appearance: None,
                widgets: Vec::new(),
            },
            filters: ReportFilters {
                from: "2026-01-01".to_owned(),
                to: "2026-12-31".to_owned(),
                currency: "THB".to_owned(),
            },
            locked_filters: false,
            updated_at: 99,
            shares: vec![ShareRow {
                id: "share-1".to_owned(),
                recipient_id: "user-2".to_owned(),
                name: "Bee".to_owned(),
                role: "viewer".to_owned(),
                mode: "recipient".to_owned(),
                widget_ids: vec!["w1".to_owned()],
                expires_at: None,
                version: 1,
            }],
            revisions: Vec::new(),
        }
    }

    #[test]
    fn revoke_request_shape_and_receipt() {
        let rec = Rec::new(200, r#"{"data":{"id":"share-1"},"context":{}}"#);
        let port = http(rec.clone());
        let key = share_revoke_key("report-1", "share-1");
        let got = run(port.revoke_share("report-1", "share-1", &key)).expect("revoke");
        assert_eq!(got, "share-1");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/executive/report-1/revoke"
        );
        let body: Value = serde_json::from_str(&calls[0].3).expect("body");
        assert_eq!(body, json!({ "shareId": "share-1" }));
        assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
        assert_eq!(
            header(&calls[0].2, "content-type"),
            Some("application/json")
        );
        assert_eq!(header(&calls[0].2, "host"), Some("acme.jesadakorn.com"));
        assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
        assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("bkk"));
    }

    #[test]
    fn revoke_receipt_mismatch_is_unavailable() {
        let rec = Rec::new(200, r#"{"data":{"id":"share-2"},"context":{}}"#);
        let port = http(rec);
        let err = run(port.revoke_share(
            "report-1",
            "share-1",
            &share_revoke_key("report-1", "share-1"),
        ))
        .expect_err("mismatch must fail");
        assert_eq!(err, bad());
        let bare = Rec::new(200, r#"{"context":{}}"#);
        let err = run(http(bare).revoke_share(
            "report-1",
            "share-1",
            &share_revoke_key("report-1", "share-1"),
        ))
        .expect_err("missing data must fail");
        assert_eq!(
            err,
            ItError::Unavailable("missing data envelope".to_owned())
        );
    }

    #[test]
    fn revoke_denied_and_missing_map() {
        let denied = Rec::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
        );
        let err = run(http(denied).revoke_share(
            "report-1",
            "share-1",
            &share_revoke_key("report-1", "share-1"),
        ))
        .expect_err("denied must fail");
        assert_eq!(err, ItError::Denied("No access".to_owned()));
        let missing = Rec::new(404, r#"{"error":{"code":"NOT_FOUND","message":"Gone"}}"#);
        let err = run(http(missing).revoke_share(
            "report-1",
            "share-1",
            &share_revoke_key("report-1", "share-1"),
        ))
        .expect_err("missing must fail");
        assert_eq!(err, ItError::NotFound);
    }

    #[test]
    fn revoke_transport_failure_is_uncertain() {
        let err = run(http(Rec::down()).revoke_share(
            "report-1",
            "share-1",
            &share_revoke_key("report-1", "share-1"),
        ))
        .expect_err("transport must fail");
        assert_eq!(err, ItError::Uncertain("connection lost".to_owned()));
    }

    #[test]
    fn revoke_validation_stays_local() {
        let rec = Rec::new(200, r#"{"data":{"id":"share-1"}}"#);
        let port = http(rec.clone());
        let key = share_revoke_key("report-1", "share-1");
        assert!(matches!(
            run(port.revoke_share("", "share-1", &key)),
            Err(ItError::Invalid(_))
        ));
        assert!(matches!(
            run(port.revoke_share("report-1", "bad id", &key)),
            Err(ItError::Invalid(_))
        ));
        assert!(matches!(
            run(port.revoke_share("report-1", "share-1", "short")),
            Err(ItError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn share_revoke_key_is_stable_scoped_and_valid() {
        let key = share_revoke_key("report-1", "share-1");
        assert_eq!(key, share_revoke_key("report-1", "share-1"));
        assert_ne!(key, share_revoke_key("report-1", "share-2"));
        assert_ne!(key, share_revoke_key("report-2", "share-1"));
        assert!(key_ok(&key));
    }

    #[test]
    fn revoke_shares_follow_owner_gate() {
        let owned = revoke_shares(&sample_view(true));
        assert_eq!(owned.len(), 1);
        assert_eq!(owned[0].id, "share-1");
        assert!(revoke_shares(&sample_view(false)).is_empty());
    }

    fn sample_widget() -> WidgetRow {
        WidgetRow {
            id: "w-sales".to_owned(),
            title: "Sales".to_owned(),
            metric: "sales-orders".to_owned(),
            kind: "kpi".to_owned(),
            html: None,
            css: Some(".x{color:red}".to_owned()),
            breakdown: Some("month".to_owned()),
            compare_period: Some("previous-period".to_owned()),
            columns: Some(6),
            height: Some(480),
            section: "Overview".to_owned(),
            description: String::new(),
            width: "half".to_owned(),
        }
    }

    fn sample_save() -> SaveRequest {
        SaveRequest {
            report_id: "report-1".to_owned(),
            expected_version: 4,
            definition: ReportDefinition {
                title: "Sales 2026".to_owned(),
                description: "Monthly sales".to_owned(),
                theme: "ocean".to_owned(),
                color_mode: Some("dark".to_owned()),
                accent: String::new(),
                density: String::new(),
                navigation: String::new(),
                appearance: Some(AppearanceRow {
                    font: "modern".to_owned(),
                    corners: "soft".to_owned(),
                    surface: "flat".to_owned(),
                }),
                widgets: vec![sample_widget()],
            },
            filters: ReportFilters {
                from: "2026-01-01".to_owned(),
                to: "2026-06-30".to_owned(),
                currency: "THB".to_owned(),
            },
        }
    }

    #[test]
    fn save_request_shape_and_receipt() {
        let rec = Rec::new(200, r#"{"data":{"id":"report-1","version":5},"context":{}}"#);
        let port = http(rec.clone());
        let request = sample_save();
        let key = save_key(&request);
        let got = run(port.save(&request, &key)).expect("save");
        assert_eq!(got, 5);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/executive/report-1/save"
        );
        let body: Value = serde_json::from_str(&calls[0].3).expect("body");
        assert_eq!(body["expectedVersion"], json!(4));
        let definition = &body["definition"];
        assert_eq!(definition["title"], json!("Sales 2026"));
        assert_eq!(definition["theme"], json!("ocean"));
        assert_eq!(definition["colorMode"], json!("dark"));
        assert_eq!(definition["accent"], json!("violet"));
        assert_eq!(definition["density"], json!("comfortable"));
        assert_eq!(definition["navigation"], json!("sections"));
        assert_eq!(definition["appearance"]["font"], json!("modern"));
        assert_eq!(definition["appearance"]["corners"], json!("soft"));
        assert_eq!(definition["appearance"]["surface"], json!("flat"));
        let widget = &definition["widgets"][0];
        assert_eq!(widget["id"], json!("w-sales"));
        assert_eq!(widget["metric"], json!("sales-orders"));
        assert_eq!(widget["css"], json!(".x{color:red}"));
        assert_eq!(widget["breakdown"], json!("month"));
        assert_eq!(widget["comparePeriod"], json!("previous-period"));
        assert_eq!(widget["columns"], json!(6));
        assert_eq!(widget["height"], json!(480));
        assert!(widget.get("html").is_none());
        assert_eq!(body["filters"]["from"], json!("2026-01-01"));
        assert_eq!(body["filters"]["currency"], json!("THB"));
        assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    }

    #[test]
    fn save_receipt_mismatch_is_unavailable() {
        let request = sample_save();
        let key = save_key(&request);
        let wrong_id = Rec::new(200, r#"{"data":{"id":"report-2","version":5}}"#);
        assert_eq!(
            run(http(wrong_id).save(&request, &key)).expect_err("id mismatch"),
            bad()
        );
        let wrong_version = Rec::new(200, r#"{"data":{"id":"report-1","version":9}}"#);
        assert_eq!(
            run(http(wrong_version).save(&request, &key)).expect_err("version mismatch"),
            bad()
        );
    }

    #[test]
    fn save_validation_stays_local() {
        let rec = Rec::new(200, r#"{"data":{"id":"report-1","version":5}}"#);
        let port = http(rec.clone());
        let key = save_key(&sample_save());
        let mut thai = sample_save();
        thai.definition.title = "รายงาน".to_owned();
        assert!(matches!(
            run(port.save(&thai, &key)),
            Err(ItError::Invalid(_))
        ));
        let mut theme = sample_save();
        theme.definition.theme = "neon".to_owned();
        assert!(matches!(
            run(port.save(&theme, &key)),
            Err(ItError::Invalid(_))
        ));
        let mut metric = sample_save();
        metric.definition.widgets[0].metric = "made-up-metric".to_owned();
        assert!(matches!(
            run(port.save(&metric, &key)),
            Err(ItError::Invalid(_))
        ));
        let mut dupe = sample_save();
        dupe.definition.widgets.push(sample_widget());
        assert!(matches!(
            run(port.save(&dupe, &key)),
            Err(ItError::Invalid(_))
        ));
        let mut span = sample_save();
        span.filters.to = "2027-06-01".to_owned();
        assert!(matches!(
            run(port.save(&span, &key)),
            Err(ItError::Invalid(_))
        ));
        let mut currency = sample_save();
        currency.filters.currency = "thb".to_owned();
        assert!(matches!(
            run(port.save(&currency, &key)),
            Err(ItError::Invalid(_))
        ));
        assert!(matches!(
            run(port.save(&sample_save(), "short")),
            Err(ItError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn save_and_restore_keys_are_stable_and_scoped() {
        let request = sample_save();
        let key = save_key(&request);
        assert_eq!(key, save_key(&sample_save()));
        let mut changed = sample_save();
        changed.definition.title = "Sales 2027".to_owned();
        assert_ne!(key, save_key(&changed));
        assert!(key_ok(&key));
        let restore = restore_key("report-1", 2, 4);
        assert_eq!(restore, restore_key("report-1", 2, 4));
        assert_ne!(restore, restore_key("report-1", 3, 4));
        assert_ne!(restore, restore_key("report-1", 2, 5));
        assert!(key_ok(&restore));
    }

    #[test]
    fn restore_request_shape_and_receipt() {
        let rec = Rec::new(200, r#"{"data":{"id":"report-1","version":5},"context":{}}"#);
        let port = http(rec.clone());
        let key = restore_key("report-1", 2, 4);
        let got = run(port.restore("report-1", 2, 4, &key)).expect("restore");
        assert_eq!(got, 5);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/executive/report-1/restore"
        );
        let body: Value = serde_json::from_str(&calls[0].3).expect("body");
        assert_eq!(body, json!({ "version": 2, "expectedVersion": 4 }));
        assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    }

    #[test]
    fn restore_validation_and_receipt_mismatch_stay_local() {
        let rec = Rec::new(200, r#"{"data":{"id":"report-1","version":5}}"#);
        let port = http(rec.clone());
        let key = restore_key("report-1", 2, 4);
        assert!(matches!(
            run(port.restore("report-1", 0, 4, &key)),
            Err(ItError::Invalid(_))
        ));
        assert!(matches!(
            run(port.restore("report-1", 2, 0, &key)),
            Err(ItError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
        let wrong = Rec::new(200, r#"{"data":{"id":"report-1","version":7}}"#);
        assert_eq!(
            run(http(wrong).restore("report-1", 2, 4, &key)).expect_err("mismatch"),
            bad()
        );
    }

    #[test]
    fn save_gates_match_server_authorization() {
        let mut owned = sample_view(true);
        owned.definition.widgets = vec![sample_widget()];
        owned.revisions = vec![
            RevisionRow {
                version: 2,
                created_at: 10,
            },
            RevisionRow {
                version: 4,
                created_at: 20,
            },
        ];
        assert!(can_save(&owned));
        assert!(can_change_widgets(&owned));
        assert!(can_restore(&owned, 2));
        assert!(!can_restore(&owned, 4));
        assert!(!can_restore(&owned, 9));
        let mut shared = owned.clone();
        shared.owner = false;
        assert!(can_save(&shared));
        assert!(!can_change_widgets(&shared));
        assert!(!can_restore(&shared, 2));
        let mut viewer = owned.clone();
        viewer.can_edit = false;
        assert!(!can_save(&viewer));
        assert!(!can_change_widgets(&viewer));
        assert!(!can_restore(&viewer, 2));
        assert!(build_save_request(&owned, owned.definition.clone(), owned.filters.clone()).is_some());
        let mut removed = owned.definition.clone();
        removed.widgets.clear();
        assert!(build_save_request(&shared, removed.clone(), shared.filters.clone()).is_none());
        assert!(build_save_request(&owned, removed, owned.filters.clone()).is_some());
        let mut metric = shared.definition.clone();
        metric.widgets[0].metric = "receivables".to_owned();
        assert!(build_save_request(&shared, metric, shared.filters.clone()).is_none());
        let mut filters = shared.filters.clone();
        filters.currency = "USD".to_owned();
        assert!(
            build_save_request(&shared, shared.definition.clone(), filters).is_none()
        );
        assert!(
            build_save_request(&viewer, viewer.definition.clone(), viewer.filters.clone())
                .is_none()
        );
    }

    #[test]
    fn view_parse_preserves_full_definition() {
        let body = r#"{"data":{"id":"report-1","owner":true,"canEdit":true,"canShare":true,"version":3,"definition":{"title":"Sales","description":"Monthly","theme":"ocean","colorMode":"dark","accent":"blue","density":"compact","navigation":"tabs","appearance":{"font":"mono","corners":"square","surface":"glass"},"widgets":[{"id":"w1","title":"Sales","metric":"sales-orders","kind":"bar","html":"<p>x</p>","css":".a{}","breakdown":"month","comparePeriod":"previous-period","columns":4,"height":300,"section":"Overview","description":"d","width":"third"}]},"filters":{"from":"2026-01-01","to":"2026-03-31","currency":"THB"},"lockedFilters":false,"updatedAt":99,"shares":[],"revisions":[{"version":2,"createdAt":5}]},"context":{}}"#;
        let view = parse_view(body, "report-1").expect("view");
        assert_eq!(view.definition.color_mode.as_deref(), Some("dark"));
        assert_eq!(view.definition.navigation, "tabs");
        assert_eq!(view.definition.appearance.as_ref().map(|row| row.font.as_str()), Some("mono"));
        assert_eq!(view.definition.widgets[0].html.as_deref(), Some("<p>x</p>"));
        assert_eq!(view.definition.widgets[0].columns, Some(4));
        assert_eq!(view.definition.widgets[0].height, Some(300));
        assert_eq!(view.definition.widgets[0].width, "third");
        let rebuilt = build_save_request(&view, view.definition.clone(), view.filters.clone())
            .expect("rebuild");
        let body_out = save_body(&rebuilt);
        assert_eq!(body_out["definition"]["appearance"]["surface"], json!("glass"));
        assert_eq!(body_out["definition"]["widgets"][0]["html"], json!("<p>x</p>"));
        assert_eq!(body_out["definition"]["widgets"][0]["columns"], json!(4));
    }
}
