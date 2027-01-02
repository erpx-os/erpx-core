use dioxus::prelude::*;
use std::sync::Arc;
use serde_json::Value;
use crate::port::{CollabReceipt, ServiceError, ServicePort, billing_of, consumption_of, history_entry_of, part_row_of};

pub(crate) const CSS: &str = include_str!("service.css");

const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub tag: String,
}

pub enum View<'a, T> {
    Wait,
    Fail(&'a ServiceError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, ServiceError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn selection_current<T: PartialEq>(started: &T, now: &T) -> bool {
    started == now
}

pub fn fresh_or_none<T>(
    current: bool,
    result: Result<Option<T>, ServiceError>,
) -> Result<Option<T>, ServiceError> {
    if current {
        result
    } else {
        Ok(None)
    }
}

pub fn error_line(error: &ServiceError) -> String {
    match error {
        ServiceError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        ServiceError::Forbidden => "You don't have permission to do this in this workspace. Ask an administrator if you need access.".to_owned(),
        ServiceError::NotFound => "That record was not found.".to_owned(),
        ServiceError::Conflict(message, _) => message.clone(),
        ServiceError::Unavailable(message) => message.clone(),
        ServiceError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &ServiceError) -> bool {
    matches!(
        error,
        ServiceError::Unauthorized | ServiceError::Unavailable(_)
    )
}

pub fn job_reload(error: &ServiceError) -> bool {
    matches!(error, ServiceError::Forbidden | ServiceError::Conflict(..))
}

pub fn stamp(at: &Option<i64>) -> String {
    match at {
        Some(value) if *value >= 1 => stamp_at(at),
        _ => "—".to_owned(),
    }
}

pub(crate) fn join_bits(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<&str>>()
        .join(" · ")
}

pub fn minor_label(minor: i64) -> String {
    let sign = if minor < 0 { "-" } else { "" };
    let value = minor.unsigned_abs();
    format!("{sign}{}.{:02}", value / 100, value % 100)
}

pub fn milli_label(milli: i64) -> String {
    if milli < 0 {
        return "0".to_owned();
    }
    let whole = milli / 1000;
    let fraction = milli % 1000;
    if fraction == 0 {
        return whole.to_string();
    }
    let mut text = format!("{whole}.{fraction:03}");
    while text.ends_with('0') {
        text.pop();
    }
    text
}

pub fn part_line_of(row: &Value) -> Option<String> {
    let part = part_row_of(row)?;
    Some(format!(
        "{} · reserved {} · issued {} · released {}",
        part.sku,
        milli_label(part.quantity_milli),
        milli_label(part.consumed_milli),
        milli_label(part.released_milli)
    ))
}

pub fn consumption_line_of(row: &Value) -> Option<String> {
    let cost = consumption_of(row)?;
    Some(format!(
        "{} · {} · {} {} · {}",
        cost.product_name,
        milli_label(cost.quantity_milli),
        cost.currency,
        minor_label(cost.value_minor),
        cost.journal_status
    ))
}

pub fn history_line_of(row: &Value) -> Option<String> {
    let entry = history_entry_of(row)?;
    Some(format!(
        "Version {} · {} · {}",
        entry.version, entry.action, entry.reason
    ))
}

pub fn billing_line_of(row: &Value) -> Option<String> {
    let billing = billing_of(row)?;
    Some(format!(
        "{} {} · {}",
        billing.currency,
        minor_label(billing.amount_minor),
        billing.status
    ))
}

pub fn line_of(row: &Value) -> String {
    let Some(map) = row.as_object() else {
        return "—".to_owned();
    };
    let mut parts: Vec<String> = Vec::new();
    for key in [
        "product_name",
        "name",
        "sku",
        "lot_code",
        "title",
        "operation",
        "invoice_id",
        "available_milli",
        "warehouse_name",
        "status",
        "action",
        "id",
    ] {
        if parts.len() >= 3 {
            break;
        }
        if let Some(text) = scalar_of(map.get(key)) {
            if !text.is_empty() && !parts.contains(&text) {
                parts.push(text);
            }
        }
    }
    if parts.is_empty() {
        for value in map.values() {
            if let Some(text) = scalar_of(Some(value)) {
                if !text.is_empty() {
                    parts.push(text);
                    break;
                }
            }
        }
    }
    if parts.is_empty() {
        "—".to_owned()
    } else {
        parts.join(" · ")
    }
}

fn scalar_of(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(text)) => Some(text.clone()),
        Some(Value::Number(number)) => Some(number.to_string()),
        Some(Value::Bool(flag)) => Some(flag.to_string()),
        _ => None,
    }
}

fn is_leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

pub(crate) fn month_days(year: i64, month: i64) -> i64 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

pub(crate) fn days_from_civil(mut year: i64, month: i64, day: i64) -> i64 {
    if month <= 2 {
        year -= 1;
    }
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let shifted = days + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let doe = shifted - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    if month <= 2 {
        year += 1;
    }
    (year, month, day)
}

pub(crate) fn digits(text: &str) -> Option<i64> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

pub fn epoch_at(text: &str) -> Option<i64> {
    let (date, time) = text.split_once('T')?;
    let mut date_parts = date.split('-');
    let year = digits(date_parts.next()?)?;
    let month = digits(date_parts.next()?)?;
    let day = digits(date_parts.next()?)?;
    if date_parts.next().is_some() || !(1..=12).contains(&month) {
        return None;
    }
    if day < 1 || day > month_days(year, month) {
        return None;
    }
    let mut time_parts = time.split(':');
    let hour = digits(time_parts.next()?)?;
    let minute = digits(time_parts.next()?)?;
    let second = match time_parts.next() {
        Some(part) => digits(part.split('.').next()?)?,
        None => 0,
    };
    if time_parts.next().is_some() || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let days = days_from_civil(year, month, day);
    let millis = ((days * 86_400 + hour * 3_600 + minute * 60 + second) * 1_000) as i64;
    if millis < 1 {
        None
    } else {
        Some(millis)
    }
}

pub fn stamp_at(at: &Option<i64>) -> String {
    let Some(value) = at.filter(|v| *v >= 1) else {
        return String::new();
    };
    let days = value.div_euclid(86_400_000);
    let rest = value.rem_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    let hour = rest / 3_600_000;
    let minute = (rest % 3_600_000) / 60_000;
    let second = (rest % 60_000) / 1_000;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}")
}

pub(crate) fn tile<T>(value: View<T>, of: impl Fn(&T) -> usize) -> (String, String) {
    match value {
        View::Wait => ("…".to_owned(), "Loading".to_owned()),
        View::Fail(error) => ("!".to_owned(), error_line(error)),
        View::Ready(page) => (of(page).to_string(), "First page".to_owned()),
    }
}

pub(crate) fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "svc-head",
            p { class: "svc-eyebrow", "Service · {slug}" }
            h1 { class: "svc-title", "{title}" }
        }
    }
}

pub(crate) fn fail_block(error: &ServiceError, retry: Callback<()>) -> Element {
    if *error == ServiceError::Forbidden {
        rsx! {
            div { class: "svc-signin", role: "alert",
                p { class: "svc-signin-title", "No permission" }
                p { class: "svc-muted", "{error_line(error)}" }
                button {
                    class: "svc-btn svc-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else if *error == ServiceError::Unauthorized {
        rsx! {
            div { class: "svc-signin", role: "alert",
                p { class: "svc-signin-title", "Sign-in required" }
                p { class: "svc-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "svc-btn svc-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "svc-load-error",
                p { class: "svc-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "svc-btn svc-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

pub(crate) fn section(title: &str, rows: &[Value], empty: &str) -> Element {
    rsx! {
        div { class: "svc-section",
            h3 { class: "svc-h3", "{title} ({rows.len()})" }
            if rows.is_empty() {
                p { class: "svc-muted", "{empty}" }
            }
            if !rows.is_empty() {
                ul { class: "svc-lines",
                    for row in rows {
                        li { key: "{line_of(row)}-{rows.iter().position(|r| r == row).unwrap_or(0)}", "{line_of(row)}" }
                    }
                }
            }
        }
    }
}

pub(crate) fn parts_section(rows: &[Value]) -> Element {
    rsx! {
        div { class: "svc-section",
            h3 { class: "svc-h3", "Parts ({rows.len()})" }
            if rows.is_empty() {
                p { class: "svc-muted", "No parts recorded yet." }
            }
            if !rows.is_empty() {
                ul { class: "svc-lines",
                    for (index, row) in rows.iter().enumerate() {
                        li { key: "{index}", "{part_line_of(row).unwrap_or_else(|| line_of(row))}" }
                    }
                }
            }
        }
    }
}

pub(crate) fn consumptions_section(rows: &[Value]) -> Element {
    rsx! {
        div { class: "svc-section",
            h3 { class: "svc-h3", "Consumptions ({rows.len()})" }
            if rows.is_empty() {
                p { class: "svc-muted", "No consumptions recorded yet." }
            }
            if !rows.is_empty() {
                ul { class: "svc-lines",
                    for (index, row) in rows.iter().enumerate() {
                        li { key: "{index}",
                            "{consumption_line_of(row).unwrap_or_else(|| line_of(row))}"
                            if let Some(cost) = consumption_of(row) {
                                if let Some(href) = cost.journal_href {
                                    " · "
                                    a { href: "{href}", "Review accounting" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

pub(crate) fn history_section(rows: &[Value]) -> Element {
    rsx! {
        div { class: "svc-section",
            h3 { class: "svc-h3", "History ({rows.len()})" }
            if rows.is_empty() {
                p { class: "svc-muted", "No history recorded yet." }
            }
            if !rows.is_empty() {
                ul { class: "svc-lines",
                    for (index, row) in rows.iter().enumerate() {
                        li { key: "{index}", "{history_line_of(row).unwrap_or_else(|| line_of(row))}" }
                    }
                }
            }
        }
    }
}

pub(crate) fn billing_section(billing: &Option<Value>) -> Element {
    let typed = billing.as_ref().and_then(billing_of);
    let rows: Vec<Value> = billing.iter().cloned().collect();
    rsx! {
        div { class: "svc-section",
            h3 { class: "svc-h3", "Billing ({rows.len()})" }
            if rows.is_empty() {
                p { class: "svc-muted", "No billing record yet." }
            }
            if !rows.is_empty() {
                ul { class: "svc-lines",
                    for row in &rows {
                        li {
                            "{billing_line_of(row).unwrap_or_else(|| line_of(row))}"
                            if let Some(done) = &typed {
                                if let Some(href) = &done.invoice_href {
                                    " · "
                                    a { href: "{href}", "Review the source invoice" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

pub(crate) fn source_line(source: &Value, key: &str) -> String {
    match scalar_of(source.get(key)) {
        Some(text) if !text.is_empty() => text,
        _ => "\u{2014}".to_owned(),
    }
}

pub(crate) fn collab_saved(receipt: &CollabReceipt, refresh: Callback<()>, dismiss: Callback<()>) -> Element {
    rsx! {
        div { class: "svc-notice", role: "status",
            p { class: "svc-notice-title", "Saved" }
            p { class: "svc-muted", "{receipt.id} · {receipt.status} · version {receipt.version}. Refresh to reload the collaboration list." }
            div { class: "svc-actions",
                button { class: "svc-btn svc-btn-ghost", onclick: move |_| refresh.call(()), "Refresh list" }
                button { class: "svc-btn svc-btn-ghost", onclick: move |_| dismiss.call(()), "Dismiss" }
            }
        }
    }
}

pub(crate) fn collab_error(error: Option<&ServiceError>, retry: Callback<()>, refresh: Callback<()>) -> Element {
    match error {
        None => rsx! {},
        Some(error) if job_reload(error) => rsx! {
            div { class: "svc-load-error",
                p { class: "svc-error", role: "alert", "{error_line(error)}" }
                button { class: "svc-btn svc-btn-ghost", onclick: move |_| refresh.call(()), "Refresh list" }
            }
        },
        Some(error) => fail_block(error, retry),
    }
}

pub(crate) fn collab_view_only(text: &str) -> Element {
    rsx! {
        div { class: "svc-notice",
            p { class: "svc-notice-title", "View only" }
            p { class: "svc-muted", "{text}" }
        }
    }
}

#[derive(Clone)]
pub(crate) struct SvcPort(pub(crate) Arc<dyn ServicePort>);

impl PartialEq for SvcPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub fn scope_key(holding_slug: &str, port: &Arc<dyn ServicePort>) -> String {
    let ptr = Arc::as_ptr(port) as *const () as usize;
    format!("{holding_slug}\u{1f}{ptr:x}")
}

pub(crate) fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "svc-empty",
            p { class: "svc-empty-title", "{title}" }
            p { class: "svc-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}
