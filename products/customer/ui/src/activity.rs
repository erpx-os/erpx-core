use std::sync::Arc;

use dioxus::prelude::*;
use erpx_client::wire::escape;
use serde_json::Value;

use crate::href::safe_href;
use crate::intent_keys::org_changed;
use crate::port::{CustomerError, CustomerPort, stale_org_error};
use crate::tickets::format_day;
use crate::view_state::{error_line, fail_block, retryable};

pub const ACTIVITY_LIMIT: i64 = 30;
pub const ACTIVITY_MONTH: &str = "month";
pub const ACTIVITY_SOURCE_TYPE: &str = "source_type";
pub const ACTIVITY_SOURCE_TYPES: [&str; 11] = [
    "order",
    "fulfillment",
    "return",
    "contact",
    "followup",
    "support",
    "field_service",
    "legal",
    "invoice",
    "crm",
    "crm_activity",
];

const DAY_MS: i64 = 86_400_000;
const RANGE_MS: i64 = 366 * DAY_MS;
const SAFE: i64 = 9_007_199_254_740_991;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityQuery {
    pub from: i64,
    pub to: i64,
    pub query: String,
    pub limit: i64,
    pub cursor_at: Option<i64>,
    pub cursor_id: String,
}

impl ActivityQuery {
    pub fn new(from: i64, to: i64) -> Self {
        Self {
            from,
            to,
            query: String::new(),
            limit: ACTIVITY_LIMIT,
            cursor_at: None,
            cursor_id: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityMetricQuery {
    pub from: i64,
    pub to: i64,
    pub breakdown: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityRow {
    pub id: String,
    pub source_id: String,
    pub source_type: String,
    pub title: String,
    pub status: String,
    pub version: i64,
    pub at: i64,
    pub href: String,
    pub customer_id: String,
    pub customer_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityPage {
    pub rows: Vec<ActivityRow>,
    pub next_cursor: Option<(i64, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityLoad {
    pub page: ActivityPage,
    pub more_error: Option<CustomerError>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetricGroup {
    pub label: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityMetric {
    pub groups: Vec<MetricGroup>,
}

fn range_error(from: i64, to: i64) -> Option<String> {
    if from < 0 {
        return Some("Choose a start date.".to_owned());
    }
    if to <= from {
        return Some("Choose an end date after the start date.".to_owned());
    }
    if to - from > RANGE_MS {
        return Some("Choose a range within one year.".to_owned());
    }
    None
}

pub fn activity_error(query: &ActivityQuery) -> Option<String> {
    if let Some(message) = range_error(query.from, query.to) {
        return Some(message);
    }
    if query.query.chars().count() > 200 || query.query.chars().any(char::is_control) {
        return Some("Use a search of at most 200 characters.".to_owned());
    }
    if !(1..=100).contains(&query.limit) {
        return Some("Choose a page size between 1 and 100.".to_owned());
    }
    match query.cursor_at {
        None if query.cursor_id.is_empty() => None,
        Some(at) if at >= 0 && !query.cursor_id.is_empty() && query.cursor_id.chars().count() <= 300 => None,
        _ => Some("Refresh the activity search, then try again.".to_owned()),
    }
}

pub fn metric_error(query: &ActivityMetricQuery) -> Option<String> {
    if let Some(message) = range_error(query.from, query.to) {
        return Some(message);
    }
    if query.breakdown != ACTIVITY_MONTH && query.breakdown != ACTIVITY_SOURCE_TYPE {
        return Some("Choose a breakdown.".to_owned());
    }
    None
}

pub fn activity_suffix(query: &ActivityQuery) -> String {
    let mut suffix = format!(
        "/customers/activity?from={}&to={}&limit={}",
        query.from, query.to, query.limit
    );
    if !query.query.is_empty() {
        suffix.push_str(&format!("&query={}", escape(&query.query)));
    }
    if let Some(at) = query.cursor_at {
        suffix.push_str(&format!("&cursorAt={at}&cursorId={}", escape(&query.cursor_id)));
    }
    suffix
}

pub fn metric_suffix(query: &ActivityMetricQuery) -> String {
    format!(
        "/customers/activity-metric?from={}&to={}&breakdown={}",
        query.from,
        query.to,
        escape(&query.breakdown)
    )
}

pub use erpx_client::now_ms;

pub fn default_from(now: i64) -> i64 {
    (now - 30 * DAY_MS).max(0)
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let shifted = if month <= 2 { year - 1 } else { year };
    let era = if shifted >= 0 { shifted } else { shifted - 399 } / 400;
    let year_of_era = shifted - era * 400;
    let month_prime = (month + 9) % 12;
    let day_of_year = (153 * month_prime + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

pub fn day_ms_from_date(value: &str) -> Option<i64> {
    let mut parts = value.trim().split('-');
    let year_text = parts.next()?;
    let month_text = parts.next()?;
    let day_text = parts.next()?;
    if parts.next().is_some()
        || year_text.len() != 4
        || month_text.len() != 2
        || day_text.len() != 2
        || [year_text, month_text, day_text]
            .iter()
            .any(|part| !part.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return None;
    }
    let year: i64 = year_text.parse().ok()?;
    let month: i64 = month_text.parse().ok()?;
    let day: i64 = day_text.parse().ok()?;
    if !(1970..=9999).contains(&year) || !(1..=12).contains(&month) {
        return None;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let month_days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if leap => 29,
        _ => 28,
    };
    if day < 1 || day > month_days {
        return None;
    }
    days_from_civil(year, month, day).checked_mul(DAY_MS)
}

pub fn default_query() -> Option<ActivityQuery> {
    now_ms().and_then(default_query_from)
}

fn default_query_from(now: i64) -> Option<ActivityQuery> {
    let to = day_ms_from_date(&format_day(now))?.checked_add(DAY_MS)?;
    Some(ActivityQuery::new(default_from(now), to))
}

pub fn activity_range(from_text: &str, to_text: &str) -> Result<(i64, i64), CustomerError> {
    let from = day_ms_from_date(from_text)
        .ok_or_else(|| CustomerError::Invalid("Choose a start date.".into()))?;
    let end = day_ms_from_date(to_text)
        .ok_or_else(|| CustomerError::Invalid("Choose an end date.".into()))?;
    let to = end
        .checked_add(DAY_MS)
        .ok_or_else(|| CustomerError::Invalid("Choose a range within one year.".into()))?;
    Ok((from, to))
}

fn bad_activity() -> CustomerError {
    CustomerError::Unavailable("invalid customer activity".into())
}

fn bad_metric() -> CustomerError {
    CustomerError::Unavailable("invalid customer activity metric".into())
}

fn bounded(value: &str, min: usize, max: usize) -> bool {
    let count = value.chars().count();
    count >= min && count <= max
}

fn text_req(row: &Value, key: &str) -> Option<String> {
    row.get(key).and_then(Value::as_str).map(ToOwned::to_owned)
}

fn int_req(row: &Value, key: &str) -> Option<i64> {
    row.get(key).and_then(Value::as_i64)
}

fn row_of(row: &Value) -> Option<ActivityRow> {
    let parsed = ActivityRow {
        id: text_req(row, "id")?,
        source_id: text_req(row, "source_id")?,
        source_type: text_req(row, "source_type")?,
        title: text_req(row, "title")?,
        status: text_req(row, "status")?,
        version: int_req(row, "version")?,
        at: int_req(row, "at")?,
        href: text_req(row, "href")?,
        customer_id: text_req(row, "customer_id")?,
        customer_name: text_req(row, "customer_name")?,
    };
    let linked = parsed.id.split_once(':');
    (linked.is_some_and(|(prefix, suffix)| {
        !prefix.is_empty() && !suffix.is_empty()
    }) && bounded(&parsed.id, 1, 300)
        && bounded(&parsed.source_id, 1, 200)
        && bounded(&parsed.source_type, 1, 64)
        && bounded(&parsed.title, 1, 500)
        && bounded(&parsed.status, 1, 64)
        && (1..=SAFE).contains(&parsed.version)
        && (0..=SAFE).contains(&parsed.at)
        && bounded(&parsed.href, 0, 1024)
        && !parsed.href.chars().any(char::is_whitespace)
        && bounded(&parsed.customer_id, 1, 300)
        && bounded(&parsed.customer_name, 1, 300))
        .then_some(parsed)
}

pub(crate) fn activity_page_of(data: &Value, limit: i64) -> Result<ActivityPage, CustomerError> {
    if limit < 1 {
        return Err(bad_activity());
    }
    let rows = data
        .get("rows")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 100 && (rows.len() as i64) <= limit)
        .ok_or_else(bad_activity)?;
    let mut parsed = Vec::new();
    for row in rows {
        let row = row_of(row).ok_or_else(bad_activity)?;
        if parsed.iter().any(|seen: &ActivityRow| seen.id == row.id) {
            return Err(bad_activity());
        }
        parsed.push(row);
    }
    let next_cursor = if parsed.len() == limit as usize {
        parsed.last().map(|last| (last.at, last.id.clone()))
    } else {
        None
    };
    Ok(ActivityPage {
        rows: parsed,
        next_cursor,
    })
}

fn month_ok(label: &str) -> bool {
    let chars: Vec<char> = label.chars().collect();
    chars.len() == 7
        && chars[..4].iter().all(|value| value.is_ascii_digit())
        && chars[4] == '-'
        && chars[5..].iter().all(|value| value.is_ascii_digit())
        && matches!(label[5..].parse::<u8>(), Ok(1..=12))
}

fn value_ok(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 20
        && value.bytes().all(|byte| byte.is_ascii_digit())
        && value.parse::<u64>().is_ok()
        && (value == "0" || !value.starts_with('0'))
}

pub(crate) fn activity_metric_of(
    data: &Value,
    breakdown: &str,
) -> Result<ActivityMetric, CustomerError> {
    if breakdown != ACTIVITY_MONTH && breakdown != ACTIVITY_SOURCE_TYPE {
        return Err(bad_metric());
    }
    let groups = data
        .get("groups")
        .and_then(Value::as_array)
        .filter(|groups| groups.len() <= 32)
        .ok_or_else(bad_metric)?;
    let mut parsed = Vec::new();
    for group in groups {
        let label = text_req(group, "label").ok_or_else(bad_metric)?;
        let value = text_req(group, "value").ok_or_else(bad_metric)?;
        let label_ok = bounded(&label, 1, 64)
            && if breakdown == ACTIVITY_MONTH {
                month_ok(&label)
            } else {
                ACTIVITY_SOURCE_TYPES.contains(&label.as_str())
            };
        if !label_ok
            || !value_ok(&value)
            || parsed.iter().any(|seen: &MetricGroup| seen.label == label)
        {
            return Err(bad_metric());
        }
        parsed.push(MetricGroup { label, value });
    }
    Ok(ActivityMetric { groups: parsed })
}

pub fn append_activity(into: &mut Vec<ActivityRow>, page: &ActivityPage) {
    for row in &page.rows {
        if !into.iter().any(|seen| seen.id == row.id) {
            into.push(row.clone());
        }
    }
}

pub fn activity_next(query: &ActivityQuery, page: &ActivityPage) -> Option<ActivityQuery> {
    page.next_cursor.as_ref().map(|(at, id)| ActivityQuery {
        cursor_at: Some(*at),
        cursor_id: id.clone(),
        ..query.clone()
    })
}

pub fn metric_total(metric: &ActivityMetric) -> u64 {
    metric
        .groups
        .iter()
        .filter_map(|group| group.value.parse::<u64>().ok())
        .fold(0u64, u64::saturating_add)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActivityFeedView {
    Idle,
    Loading,
    Ready(ActivityLoad),
    Empty,
    Failed(CustomerError),
}

pub fn activity_view_for(
    intent: Option<&ActivityQuery>,
    result: Option<&Result<Option<ActivityLoad>, CustomerError>>,
) -> ActivityFeedView {
    if intent.is_none() {
        return ActivityFeedView::Idle;
    }
    match result {
        None | Some(Ok(None)) => ActivityFeedView::Loading,
        Some(Ok(Some(load))) => {
            if load.page.rows.is_empty() && load.more_error.is_none() {
                ActivityFeedView::Empty
            } else {
                ActivityFeedView::Ready(load.clone())
            }
        }
        Some(Err(error)) => ActivityFeedView::Failed(error.clone()),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MetricFeedView {
    Idle,
    Loading,
    Ready(ActivityMetric),
    Empty,
    Failed(CustomerError),
}

pub fn metric_view_for(
    intent: Option<&ActivityMetricQuery>,
    result: Option<&Result<Option<ActivityMetric>, CustomerError>>,
) -> MetricFeedView {
    if intent.is_none() {
        return MetricFeedView::Idle;
    }
    match result {
        None | Some(Ok(None)) => MetricFeedView::Loading,
        Some(Ok(Some(metric))) => {
            if metric.groups.is_empty() {
                MetricFeedView::Empty
            } else {
                MetricFeedView::Ready(metric.clone())
            }
        }
        Some(Err(error)) => MetricFeedView::Failed(error.clone()),
    }
}

fn metric_block(
    state: &MetricFeedView,
    on_retry: Callback<()>,
) -> Element {
    match state {
        MetricFeedView::Idle => rsx! {
            p { class: "cus-muted", "Choose a range, then search to load activity totals." }
        },
        MetricFeedView::Loading => rsx! {
            p { class: "cus-muted", role: "status", "Loading activity totals…" }
        },
        MetricFeedView::Empty => rsx! {
            p { class: "cus-muted", "No activity totals in this range." }
        },
        MetricFeedView::Ready(metric) => rsx! {
            p { class: "cus-muted", "Total {metric_total(metric)} events" }
            dl { class: "cus-fields",
                for group in metric.groups.iter() {
                    div { class: "cus-field", key: "{group.label}",
                        dt { "{group.label}" }
                        dd { "{group.value}" }
                    }
                }
            }
        },
        MetricFeedView::Failed(error) => rsx! {
            { fail_block(error, on_retry) }
        },
    }
}

fn feed_block(
    state: &ActivityFeedView,
    on_retry: Callback<()>,
    on_more: Callback<()>,
) -> Element {
    match state {
        ActivityFeedView::Idle => rsx! {
            p { class: "cus-muted", "Choose a range, then search to load recent customer activity." }
        },
        ActivityFeedView::Loading => rsx! {
            p { class: "cus-muted", role: "status", "Loading customer activity…" }
        },
        ActivityFeedView::Empty => rsx! {
            div { class: "cus-empty",
                p { class: "cus-empty-title", "No customer activity" }
                p { class: "cus-muted", "No entries match this range and search. Try a wider range." }
            }
        },
        ActivityFeedView::Ready(load) => rsx! {
            if let Some(error) = &load.more_error {
                div { class: "cus-load-error",
                    p { class: "cus-error", role: "alert", "{error_line(error)}" }
                    if retryable(error) {
                        div { class: "cus-ack-actions",
                            button {
                                class: "cus-btn cus-btn-ghost",
                                type: "button",
                                onclick: move |_| on_retry.call(()),
                                "Try again"
                            }
                        }
                    }
                }
            }
            div { class: "cus-rows",
                for row in load.page.rows.iter() {
                    div { key: "{row.id}", class: "cus-row cus-row-static",
                        span {
                            if let Some(href) = safe_href(&row.href) {
                                a { class: "cus-row-title cus-link", href: "{href}", "{row.title}" }
                            } else {
                                span { class: "cus-row-title", "{row.title}" }
                            }
                            span { class: "cus-row-sub", "{row.customer_name} · {row.source_type} · {row.status} · {format_day(row.at)}" }
                        }
                    }
                }
            }
            if load.page.next_cursor.is_some() {
                div { class: "cus-more",
                    button {
                        class: "cus-btn cus-btn-ghost",
                        type: "button",
                        onclick: move |_| on_more.call(()),
                        "Load more activity"
                    }
                }
            }
        },
        ActivityFeedView::Failed(error) => rsx! {
            { fail_block(error, on_retry) }
        },
    }
}

#[allow(non_snake_case)]
pub fn CustomerActivity(port: Arc<dyn CustomerPort>, holding_slug: String) -> Element {
    let mut from_text = use_signal(|| format_day(default_from(now_ms().unwrap_or(0))));
    let mut to_text = use_signal(|| format_day(now_ms().unwrap_or(0)));
    let mut search = use_signal(String::new);
    let mut breakdown = use_signal(|| ACTIVITY_MONTH.to_owned());
    let mut feed = use_signal(default_query);
    let mut metric = use_signal(|| {
        default_query().map(|query| ActivityMetricQuery {
            from: query.from,
            to: query.to,
            breakdown: ACTIVITY_MONTH.to_owned(),
        })
    });
    let mut pages = use_signal(|| 1u32);
    let mut local = use_signal(|| None::<CustomerError>);
    let feed_port = port.clone();
    let load = use_resource(move || {
        let p = feed_port.clone();
        async move {
            let Some(start) = feed.read().clone() else {
                return Ok(None);
            };
            let want = pages.read().clone().max(1);
            let org = p.active_organization();
            let mut rows: Vec<ActivityRow> = Vec::new();
            let mut next_cursor: Option<(i64, String)> = None;
            let mut more_error: Option<CustomerError> = None;
            let mut failed: Option<CustomerError> = None;
            let mut query = start;
            for _ in 0..want {
                match p.list_activity(&query).await {
                    Ok(page) => {
                        if org_changed(&org, &p.active_organization()) {
                            failed = Some(stale_org_error());
                            break;
                        }
                        let next = activity_next(&query, &page);
                        append_activity(&mut rows, &page);
                        next_cursor = page.next_cursor;
                        match next {
                            Some(following) => query = following,
                            None => break,
                        }
                    }
                    Err(error) => {
                        if rows.is_empty() && next_cursor.is_none() {
                            failed = Some(error);
                        } else {
                            more_error = Some(error);
                            next_cursor = None;
                        }
                        break;
                    }
                }
            }
            match failed {
                Some(error) => Err(error),
                None => Ok(Some(ActivityLoad {
                    page: ActivityPage { rows, next_cursor },
                    more_error,
                })),
            }
        }
    });
    let metric_port = port.clone();
    let totals = use_resource(move || {
        let p = metric_port.clone();
        async move {
            let Some(query) = metric.read().clone() else {
                return Ok(None);
            };
            let org = p.active_organization();
            let outcome = p.activity_metric(&query).await.map(Some);
            if org_changed(&org, &p.active_organization()) {
                Err(stale_org_error())
            } else {
                outcome
            }
        }
    });
    let on_retry_feed = Callback::new(move |_: ()| {
        let mut r = load;
        r.restart();
    });
    let on_retry_metric = Callback::new(move |_: ()| {
        let mut r = totals;
        r.restart();
    });
    let on_more = Callback::new(move |_: ()| {
        let mut count = pages;
        let next = count.read().saturating_add(1).min(20);
        count.set(next);
        let mut r = load;
        r.restart();
    });
    let on_submit = Callback::new(move |_: ()| {
        let range = activity_range(&from_text.read(), &to_text.read());
        let (from, to) = match range {
            Ok(range) => range,
            Err(error) => {
                local.set(Some(error));
                return;
            }
        };
        let query = ActivityQuery {
            query: search.read().trim().to_owned(),
            ..ActivityQuery::new(from, to)
        };
        if let Some(message) = activity_error(&query) {
            local.set(Some(CustomerError::Invalid(message)));
            return;
        }
        let totals_query = ActivityMetricQuery {
            from,
            to,
            breakdown: breakdown.read().clone(),
        };
        if let Some(message) = metric_error(&totals_query) {
            local.set(Some(CustomerError::Invalid(message)));
            return;
        }
        local.set(None);
        pages.set(1);
        feed.set(Some(query));
        metric.set(Some(totals_query));
        let mut r = load;
        r.restart();
        let mut t = totals;
        t.restart();
    });
    let on_breakdown = Callback::new(move |value: String| {
        breakdown.set(value.clone());
        if let Some(current) = feed.read().clone() {
            let totals_query = ActivityMetricQuery {
                from: current.from,
                to: current.to,
                breakdown: value,
            };
            if metric_error(&totals_query).is_none() {
                metric.set(Some(totals_query));
                let mut t = totals;
                t.restart();
            }
        }
    });
    let holding = holding_slug.clone();
    let from_now = from_text.read().clone();
    let to_now = to_text.read().clone();
    let search_now = search.read().clone();
    let breakdown_now = breakdown.read().clone();
    let local_now = local.read().clone();
    let feed_state = activity_view_for(feed.read().as_ref(), load.read().as_ref());
    let metric_state = metric_view_for(metric.read().as_ref(), totals.read().as_ref());
    rsx! {
        div { class: "cus-ack", id: "customer-activity-{holding}",
            p { class: "cus-empty-title", "Recent customer activity" }
            p { class: "cus-muted", "Search orders, fulfillments, contacts and other customer events for this workspace, newest first." }
            label { class: "cus-support-label", r#for: "cus-activity-from", "From" }
            input {
                id: "cus-activity-from",
                class: "cus-input",
                type: "date",
                value: "{from_now}",
                onchange: move |event| from_text.set(event.value()),
            }
            label { class: "cus-support-label", r#for: "cus-activity-to", "Through" }
            input {
                id: "cus-activity-to",
                class: "cus-input",
                type: "date",
                value: "{to_now}",
                onchange: move |event| to_text.set(event.value()),
            }
            label { class: "cus-support-label", r#for: "cus-activity-search", "Search" }
            input {
                id: "cus-activity-search",
                class: "cus-input",
                type: "search",
                value: "{search_now}",
                placeholder: "Customer name, order number, or keyword",
                oninput: move |event| search.set(event.value()),
            }
            label { class: "cus-support-label", r#for: "cus-activity-breakdown", "Totals by" }
            select {
                id: "cus-activity-breakdown",
                class: "cus-input",
                onchange: move |event| on_breakdown.call(event.value()),
                option { value: "month", selected: breakdown_now == ACTIVITY_MONTH, "Month" }
                option { value: "source_type", selected: breakdown_now == ACTIVITY_SOURCE_TYPE, "Service" }
            }
            if let Some(error) = &local_now {
                p { class: "cus-error", role: "alert", "{error_line(error)}" }
            }
            div { class: "cus-ack-actions",
                button {
                    class: "cus-btn",
                    type: "button",
                    onclick: move |_| on_submit.call(()),
                    "Search activity"
                }
            }
            { metric_block(&metric_state, on_retry_metric) }
            { feed_block(&feed_state, on_retry_feed, on_more) }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::future::Future;
    use std::task::{Context as TaskContext, Poll, Waker};

    use erpx_client::{Transport, TransportResponse};

    use super::*;
    use crate::port::{
        CustomerPage, DocPage, Fut, HttpCustomerPort, TimelineDetail, TimelinePage,
    };

    fn run<T>(future: impl Future<Output = T>) -> T {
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

    #[derive(Clone, Default)]
    struct Rec {
        replies: Arc<std::sync::Mutex<VecDeque<(u16, String)>>>,
        calls: Arc<std::sync::Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
    }

    impl Rec {
        fn push(&self, status: u16, body: &str) {
            self.replies.lock().unwrap().push_back((status, body.to_owned()));
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl Transport for Rec {
        fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
            self.calls
                .lock()
                .unwrap()
                .push(("GET".into(), url.into(), headers.to_vec(), String::new()));
            let (status, body) = self
                .replies
                .lock()
                .unwrap()
                .pop_front()
                .ok_or_else(|| "no reply queued".to_owned())?;
            Ok(TransportResponse { status, body })
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.calls
                .lock()
                .unwrap()
                .push(("POST".into(), url.into(), headers.to_vec(), body.into()));
            Err("post unsupported".into())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch unsupported".into())
        }
    }

    fn port(rec: Rec) -> HttpCustomerPort<Rec> {
        HttpCustomerPort::new(
            "https://api.example.test",
            "acme",
            vec![("host".into(), "acme.example.test".into())],
            rec,
        )
    }

    fn query() -> ActivityQuery {
        ActivityQuery {
            limit: 2,
            ..ActivityQuery::new(1_709_251_200_000, 1_711_929_600_000)
        }
    }

    fn row_json(id: &str, at: i64) -> Value {
        serde_json::json!({
            "id": id,
            "source_id": "order-1",
            "source_type": "order",
            "title": "sales · SO-100",
            "status": "confirmed",
            "version": 1,
            "at": at,
            "href": "/commerce/orders/order-1",
            "customer_id": "customer-1",
            "customer_name": "Acme Customer"
        })
    }

    fn page_json(rows: Vec<Value>) -> String {
        serde_json::json!({"data": {"rows": rows}}).to_string()
    }

    fn err_body(message: &str) -> String {
        serde_json::json!({"error": {"code": "X", "message": message}}).to_string()
    }

    fn header_value<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(seen, _)| seen.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    struct Stub;

    impl CustomerPort for Stub {
        fn list_customers<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, CustomerPage> {
            Box::pin(async move { Err(CustomerError::Unauthorized) })
        }

        fn get_customer<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<TimelinePage>> {
            Box::pin(async move { Ok(None) })
        }

        fn get_customer_page<'a>(
            &'a self,
            _id: &'a str,
            _cursor: Option<&'a str>,
        ) -> Fut<'a, Option<TimelineDetail>> {
            Box::pin(async move { Ok(None) })
        }

        fn list_docs<'a>(&'a self) -> Fut<'a, DocPage> {
            Box::pin(async move { Err(CustomerError::Unauthorized) })
        }

        fn get_doc<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<crate::port::Doc>> {
            Box::pin(async move { Ok(None) })
        }
    }

    #[test]
    fn validation_mirrors_server_bounds() {
        assert_eq!(activity_error(&query()), None);
        let mut bad = query();
        bad.from = -1;
        assert_eq!(activity_error(&bad).as_deref(), Some("Choose a start date."));
        bad = query();
        bad.to = bad.from;
        assert_eq!(
            activity_error(&bad).as_deref(),
            Some("Choose an end date after the start date.")
        );
        bad = query();
        bad.to = bad.from + RANGE_MS + 1;
        assert_eq!(
            activity_error(&bad).as_deref(),
            Some("Choose a range within one year.")
        );
        bad = query();
        bad.query = "x".repeat(201);
        assert_eq!(
            activity_error(&bad).as_deref(),
            Some("Use a search of at most 200 characters.")
        );
        bad = query();
        bad.query = "a\u{1}b".into();
        assert!(activity_error(&bad).is_some());
        bad = query();
        bad.limit = 0;
        assert_eq!(
            activity_error(&bad).as_deref(),
            Some("Choose a page size between 1 and 100.")
        );
        bad = query();
        bad.limit = 101;
        assert!(activity_error(&bad).is_some());
        bad = query();
        bad.cursor_at = Some(5);
        assert_eq!(
            activity_error(&bad).as_deref(),
            Some("Refresh the activity search, then try again.")
        );
        bad = query();
        bad.cursor_id = "order:order-1".into();
        assert!(activity_error(&bad).is_some());
        bad = query();
        bad.cursor_at = Some(-1);
        bad.cursor_id = "order:order-1".into();
        assert!(activity_error(&bad).is_some());
        bad = query();
        bad.cursor_at = Some(5);
        bad.cursor_id = "order:order-1".into();
        assert_eq!(activity_error(&bad), None);
        let metric = ActivityMetricQuery {
            from: 0,
            to: 1,
            breakdown: "week".into(),
        };
        assert_eq!(metric_error(&metric).as_deref(), Some("Choose a breakdown."));
        let metric = ActivityMetricQuery {
            breakdown: ACTIVITY_SOURCE_TYPE.into(),
            ..metric
        };
        assert_eq!(metric_error(&metric), None);
    }

    #[test]
    fn range_from_dates_is_inclusive_and_rejects_bad_dates() {
        let (from, to) = activity_range("2024-03-01", "2024-03-31").expect("range");
        assert_eq!(from, 1_709_251_200_000);
        assert_eq!(to, 1_711_929_600_000);
        assert_eq!(
            activity_range("2024-02-30", "2024-03-31"),
            Err(CustomerError::Invalid("Choose a start date.".into()))
        );
        assert_eq!(
            activity_range("2024-03-01", ""),
            Err(CustomerError::Invalid("Choose an end date.".into()))
        );
        assert_eq!(default_from(1_000), 0);
        assert_eq!(default_from(31 * DAY_MS), DAY_MS);
    }

    #[test]
    fn default_query_from_seeds_the_trailing_thirty_days() {
        let day = day_ms_from_date("2024-03-05").unwrap();
        let now = day + DAY_MS / 2;
        let query = default_query_from(now).unwrap();
        assert_eq!(query.from, now - 30 * DAY_MS);
        assert_eq!(query.to, day + DAY_MS);
    }

    #[test]
    fn suffixes_are_exact_and_escaped() {
        assert_eq!(
            activity_suffix(&query()),
            "/customers/activity?from=1709251200000&to=1711929600000&limit=2"
        );
        let mut searched = query();
        searched.query = "Acme".into();
        searched.cursor_at = Some(1_709_340_000_000);
        searched.cursor_id = "order:order-1".into();
        assert_eq!(
            activity_suffix(&searched),
            "/customers/activity?from=1709251200000&to=1711929600000&limit=2&query=Acme&cursorAt=1709340000000&cursorId=order%3Aorder-1"
        );
        let metric = ActivityMetricQuery {
            from: 10,
            to: 20,
            breakdown: ACTIVITY_SOURCE_TYPE.into(),
        };
        assert_eq!(
            metric_suffix(&metric),
            "/customers/activity-metric?from=10&to=20&breakdown=source_type"
        );
    }

    #[test]
    fn http_list_activity_posts_no_body_and_parses_page() {
        let rec = Rec::default();
        rec.push(
            200,
            &page_json(vec![
                row_json("order:order-1", 1_709_340_000_000),
                row_json("order:order-2", 1_709_330_000_000),
            ]),
        );
        let page = run(port(rec.clone()).list_activity(&query())).expect("page");
        assert_eq!(page.rows.len(), 2);
        assert_eq!(page.rows[0].customer_name, "Acme Customer");
        assert_eq!(
            page.next_cursor,
            Some((1_709_330_000_000, "order:order-2".to_owned()))
        );
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "https://api.example.test/api/v1/holdings/acme/customers/activity?from=1709251200000&to=1711929600000&limit=2"
        );
        assert_eq!(header_value(&calls[0].2, "host"), Some("acme.example.test"));
        let follow = activity_next(&query(), &page).expect("follow");
        assert_eq!(follow.cursor_at, Some(1_709_330_000_000));
        assert_eq!(follow.cursor_id, "order:order-2");
        assert_eq!(follow.limit, 2);
    }

    #[test]
    fn http_list_activity_short_page_has_no_cursor_and_empty_is_empty() {
        let rec = Rec::default();
        rec.push(200, &page_json(vec![row_json("order:order-1", 5)]));
        let page = run(port(rec.clone()).list_activity(&query())).expect("page");
        assert_eq!(page.next_cursor, None);
        rec.push(200, &page_json(vec![]));
        let empty = run(port(rec).list_activity(&query())).expect("empty");
        assert!(empty.rows.is_empty());
        assert_eq!(empty.next_cursor, None);
    }

    #[test]
    fn http_list_activity_rejects_malformed_rows() {
        let cases: Vec<Value> = vec![
            {
                let mut row = row_json("order:order-1", 5);
                row.as_object_mut().expect("object").remove("customer_name");
                row
            },
            row_json("order:order-1", -1),
            {
                let mut row = row_json("order:order-1", 5);
                row["version"] = serde_json::json!(0);
                row
            },
            row_json("orderonly", 5),
            row_json("order:order-1", 5),
        ];
        for (index, row) in cases.iter().enumerate() {
            let rows = if index == cases.len() - 1 {
                vec![row.clone(), row.clone()]
            } else {
                vec![row.clone()]
            };
            let rec = Rec::default();
            rec.push(200, &page_json(rows));
            assert_eq!(
                run(port(rec).list_activity(&query())),
                Err(bad_activity()),
                "case {index}"
            );
        }
        let rec = Rec::default();
        rec.push(
            200,
            &page_json(vec![
                row_json("order:order-1", 5),
                row_json("order:order-2", 4),
                row_json("order:order-3", 3),
            ]),
        );
        assert_eq!(
            run(port(rec).list_activity(&query())),
            Err(bad_activity())
        );
        let rec = Rec::default();
        rec.push(200, "{\"data\": {}}");
        assert_eq!(
            run(port(rec).list_activity(&query())),
            Err(bad_activity())
        );
    }

    #[test]
    fn http_list_activity_validation_and_errors_make_no_wrong_call() {
        let rec = Rec::default();
        let mut bad = query();
        bad.to = bad.from;
        assert_eq!(
            run(port(rec.clone()).list_activity(&bad)),
            Err(CustomerError::Invalid(
                "Choose an end date after the start date.".into()
            ))
        );
        assert!(rec.calls().is_empty());
        for (status, expected) in [
            (
                401,
                CustomerError::Unauthorized,
            ),
            (
                403,
                CustomerError::Unauthorized,
            ),
            (404, CustomerError::NotFound),
            (
                500,
                CustomerError::Unavailable("boom".into()),
            ),
        ] {
            let rec = Rec::default();
            rec.push(status, &err_body("boom"));
            assert_eq!(
                run(port(rec).list_activity(&query())),
                Err(expected),
                "status {status}"
            );
        }
        let down = Rec::default();
        assert_eq!(
            run(port(down).list_activity(&query())),
            Err(CustomerError::Unavailable("no reply queued".into()))
        );
    }

    fn metric_query() -> ActivityMetricQuery {
        ActivityMetricQuery {
            from: 1_709_251_200_000,
            to: 1_711_929_600_000,
            breakdown: ACTIVITY_MONTH.into(),
        }
    }

    #[test]
    fn http_activity_metric_parses_groups_by_month_and_service() {
        let rec = Rec::default();
        rec.push(
            200,
            "{\"data\": {\"groups\": [{\"label\": \"2024-03\", \"value\": \"12\"}, {\"label\": \"2024-02\", \"value\": \"0\"}]}}",
        );
        let metric = run(port(rec.clone()).activity_metric(&metric_query())).expect("metric");
        assert_eq!(metric.groups.len(), 2);
        assert_eq!(metric.groups[0].label, "2024-03");
        assert_eq!(metric_total(&metric), 12);
        assert_eq!(
            rec.calls()[0].1,
            "https://api.example.test/api/v1/holdings/acme/customers/activity-metric?from=1709251200000&to=1711929600000&breakdown=month"
        );
        let mut by_service = metric_query();
        by_service.breakdown = ACTIVITY_SOURCE_TYPE.into();
        rec.push(
            200,
            "{\"data\": {\"groups\": [{\"label\": \"order\", \"value\": \"7\"}]}}",
        );
        let metric = run(port(rec).activity_metric(&by_service)).expect("metric");
        assert_eq!(metric.groups[0].label, "order");
    }

    #[test]
    fn http_activity_metric_rejects_bad_groups_and_makes_no_wrong_call() {
        let bad_bodies = [
            "{\"data\": {\"groups\": [{\"label\": \"2024-13\", \"value\": \"1\"}]}}",
            "{\"data\": {\"groups\": [{\"label\": \"order\", \"value\": \"1\"}]}}",
            "{\"data\": {\"groups\": [{\"label\": \"2024-03\", \"value\": \"01\"}]}}",
            "{\"data\": {\"groups\": [{\"label\": \"2024-03\", \"value\": \"\"}]}}",
            "{\"data\": {\"groups\": [{\"label\": \"2024-03\", \"value\": \"1\"}, {\"label\": \"2024-03\", \"value\": \"2\"}]}}",
            "{\"data\": {}}",
        ];
        for body in bad_bodies {
            let rec = Rec::default();
            rec.push(200, body);
            assert_eq!(
                run(port(rec).activity_metric(&metric_query())),
                Err(bad_metric()),
                "body {body}"
            );
        }
        let rec = Rec::default();
        let mut bad = metric_query();
        bad.breakdown = "week".into();
        assert_eq!(
            run(port(rec.clone()).activity_metric(&bad)),
            Err(CustomerError::Invalid("Choose a breakdown.".into()))
        );
        assert!(rec.calls().is_empty());
        rec.push(403, &err_body("denied"));
        assert_eq!(
            run(port(rec).activity_metric(&metric_query())),
            Err(CustomerError::Unauthorized)
        );
    }

    #[test]
    fn views_follow_intent_and_results() {
        let query = query();
        let metric_query = metric_query();
        assert_eq!(activity_view_for(None, None), ActivityFeedView::Idle);
        assert_eq!(metric_view_for(None, None), MetricFeedView::Idle);
        assert_eq!(
            activity_view_for(Some(&query), None),
            ActivityFeedView::Loading
        );
        assert_eq!(
            activity_view_for(Some(&query), Some(&Ok(None))),
            ActivityFeedView::Loading
        );
        let empty = ActivityLoad {
            page: ActivityPage {
                rows: vec![],
                next_cursor: None,
            },
            more_error: None,
        };
        assert_eq!(
            activity_view_for(Some(&query), Some(&Ok(Some(empty.clone())))),
            ActivityFeedView::Empty
        );
        let page = ActivityPage {
            rows: vec![ActivityRow {
                id: "order:order-1".into(),
                source_id: "order-1".into(),
                source_type: "order".into(),
                title: "sales · SO-100".into(),
                status: "confirmed".into(),
                version: 1,
                at: 5,
                href: "/commerce/orders/order-1".into(),
                customer_id: "customer-1".into(),
                customer_name: "Acme Customer".into(),
            }],
            next_cursor: None,
        };
        let mut merged = Vec::new();
        append_activity(&mut merged, &page);
        append_activity(&mut merged, &page);
        assert_eq!(merged.len(), 1);
        let load = ActivityLoad {
            page,
            more_error: Some(CustomerError::Unavailable("later page".into())),
        };
        assert_eq!(
            activity_view_for(Some(&query), Some(&Ok(Some(load.clone())))),
            ActivityFeedView::Ready(load)
        );
        assert_eq!(
            activity_view_for(
                Some(&query),
                Some(&Err(CustomerError::Unauthorized)),
            ),
            ActivityFeedView::Failed(CustomerError::Unauthorized)
        );
        assert_eq!(
            metric_view_for(Some(&metric_query), None),
            MetricFeedView::Loading
        );
        assert_eq!(
            metric_view_for(
                Some(&metric_query),
                Some(&Ok(Some(ActivityMetric { groups: vec![] }))),
            ),
            MetricFeedView::Empty
        );
        let metric = ActivityMetric {
            groups: vec![MetricGroup {
                label: "2024-03".into(),
                value: "3".into(),
            }],
        };
        assert_eq!(
            metric_view_for(Some(&metric_query), Some(&Ok(Some(metric.clone())))),
            MetricFeedView::Ready(metric)
        );
        assert_eq!(
            metric_view_for(
                Some(&metric_query),
                Some(&Err(CustomerError::NotFound)),
            ),
            MetricFeedView::Failed(CustomerError::NotFound)
        );
    }

    #[test]
    fn mock_port_defaults_fail_closed() {
        let stub = Stub;
        assert_eq!(
            run(stub.list_activity(&query())),
            Err(CustomerError::Invalid(
                "Customer activity is not available for this account.".into()
            ))
        );
        assert_eq!(
            run(stub.activity_metric(&metric_query())),
            Err(CustomerError::Invalid(
                "Customer activity is not available for this account.".into()
            ))
        );
    }
}



