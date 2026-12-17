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
    pub breakdown: Option<String>,
    pub compare_period: Option<String>,
    pub section: String,
    pub description: String,
    pub width: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportDefinition {
    pub title: String,
    pub description: String,
    pub theme: String,
    pub accent: String,
    pub density: String,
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

fn widget_of(row: &Value) -> Option<WidgetRow> {
    Some(WidgetRow {
        id: ident_of(row, "id")?,
        title: text_req(row, "title", 500)?,
        metric: text_req(row, "metric", 100)?,
        kind: text_req(row, "kind", 100)?,
        breakdown: opt_text_of(row, "breakdown", 100)?,
        compare_period: opt_text_of(row, "comparePeriod", 100)?,
        section: text_of(row, "section", 500).unwrap_or_default(),
        description: text_of(row, "description", 500).unwrap_or_default(),
        width: text_of(row, "width", 100).unwrap_or_default(),
    })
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
    let definition = ReportDefinition {
        title: text_req(raw_definition, "title", 500).ok_or_else(bad)?,
        description: text_of(raw_definition, "description", 500).ok_or_else(bad)?,
        theme: text_req(raw_definition, "theme", 100).ok_or_else(bad)?,
        accent: text_of(raw_definition, "accent", 100).unwrap_or_default(),
        density: text_of(raw_definition, "density", 100).unwrap_or_default(),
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
                accent: String::new(),
                density: String::new(),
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
        assert_eq!(err, ItError::Unauthorized);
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
}
