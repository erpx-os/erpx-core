use std::collections::BTreeMap;
use std::sync::Arc;

use dioxus::prelude::*;
use erpx_client::wire::{error_code, error_message, escape};
use erpx_client::{Context, Transport};
use serde_json::Value;

use crate::port::{AppsError, AppsPort};

const CSS: &str = ".cal-root{font-family:var(--ui-font-sans,system-ui,sans-serif);color:var(--ui-ink-strong,#182534);max-width:1100px;margin:0 auto;padding:24px 16px 48px}.cal-muted{color:var(--ui-muted,#586577);font-size:14px}.cal-card{background:var(--ui-card,#fff);border:1px solid var(--ui-line,#dce2e9);border-radius:12px;padding:16px;margin:16px 0}.cal-h2{font-size:20px;margin:0 0 4px}.cal-nav{display:flex;gap:8px;align-items:center;flex-wrap:wrap;margin:12px 0}.cal-month{font-size:16px;font-weight:650;min-width:150px;text-align:center}.cal-grid{display:grid;grid-template-columns:repeat(7,1fr);gap:6px}.cal-wd{font-size:12px;letter-spacing:.08em;text-transform:uppercase;color:var(--ui-muted,#586577);text-align:center;padding:4px 0}.cal-cell{min-height:64px;border:1px solid var(--ui-line,#dce2e9);border-radius:8px;background:var(--ui-card,#fff);padding:6px;text-align:left;cursor:pointer}.cal-cell:disabled{cursor:default;color:var(--ui-muted,#586577);background:var(--ui-paper,#f2f5f8)}.cal-cell-on{border-color:var(--ui-brand,#2f69f5);background:var(--ui-brand-soft,#eaf0ff)}.cal-day{display:block;font-weight:650}.cal-count{display:inline-block;font-size:12px;font-weight:600;color:var(--ui-brand,#2f69f5);background:var(--ui-brand-soft,#eaf0ff);border-radius:999px;padding:1px 8px;margin-top:4px}.cal-list{display:flex;flex-direction:column}.cal-row{border-top:1px solid var(--ui-line,#dce2e9);padding:12px 8px}.cal-row-title{display:block;font-weight:600}.cal-row-sub{display:block;font-size:13px;color:var(--ui-muted,#586577)}.cal-btn{min-height:44px;background:var(--ui-brand,#2f69f5);color:var(--ui-on-brand,#fff);border:0;border-radius:8px;padding:10px 16px;cursor:pointer;font-size:14px}.cal-btn-ghost{background:none;color:var(--ui-brand,#2f69f5);border:1px solid var(--ui-line-strong,#b9c4d1)}.cal-btn:disabled{opacity:.65;cursor:wait}.cal-input{min-height:44px;flex:1 1 220px;min-width:0;border:1px solid var(--ui-line-strong,#b9c4d1);border-radius:8px;padding:10px 12px;font-size:14px;color:var(--ui-ink-strong,#182534)}.cal-search{display:flex;gap:8px;flex-wrap:wrap;margin:12px 0}.cal-error{color:var(--ui-red,#a43f39);font-size:14px}.cal-root :focus-visible{outline:3px solid var(--ui-brand,#2f69f5);outline-offset:2px}.cal-view{display:flex;margin:12px 0}.cal-seg{flex:1 1 0;min-height:44px;padding:10px 16px;border:1px solid var(--ui-line-strong,#b9c4d1);background:var(--ui-card,#fff);color:var(--ui-brand,#2f69f5);cursor:pointer;font-size:14px}.cal-seg:first-child{border-radius:8px 0 0 8px}.cal-seg:last-child{border-radius:0 8px 8px 0}.cal-seg-on{background:var(--ui-brand,#2f69f5);color:var(--ui-on-brand,#fff);border-color:var(--ui-brand,#2f69f5)}@media (max-width:560px){.cal-root{padding:16px 12px 40px}.cal-card{padding:12px}.cal-nav{gap:6px}.cal-nav .cal-btn{flex:0 0 auto;padding:10px 12px}.cal-month{min-width:0;flex:1 1 auto;font-size:15px}.cal-grid{gap:4px}.cal-cell{min-height:52px;padding:4px}.cal-wd{padding:4px 0}}@media (prefers-reduced-motion:reduce){.cal-root,.cal-root *{transition:none!important;animation:none!important;scroll-behavior:auto!important}}";

const CTX_HEADERS: [&str; 6] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
];

const STALE_HEADERS: [&str; 9] = [
    "x-erpx-context-branch",
    "x-erpx-context-department",
    "x-erpx-context-module",
    "x-erpx-context-destination",
    "x-erpx-context-proof",
    "x-erpx-context-permissions",
    "x-erpx-context-role",
    "x-erpx-context-roles",
    "x-erpx-requested-company",
];

const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Milestone {
    pub id: String,
    pub kind: String,
    pub author_name: String,
    pub body: String,
    pub audience_label: String,
    pub comment_count: i64,
    pub created_at: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CalendarPage {
    pub milestones: Vec<Milestone>,
    pub source_only: bool,
}

fn captured_user(headers: &[(String, String)], context: Option<&Context>) -> Option<String> {
    let context = context?;
    let expected: [(&str, Option<String>); 6] = [
        (CTX_HEADERS[0], Some(context.company().to_owned())),
        (CTX_HEADERS[1], Some(context.assignment().to_owned())),
        (CTX_HEADERS[2], Some(context.revision().to_string())),
        (
            CTX_HEADERS[3],
            Some(context.assignment_version().to_string()),
        ),
        (CTX_HEADERS[4], context.branch().map(|value| value.to_owned())),
        (
            CTX_HEADERS[5],
            context.department().map(|value| value.to_owned()),
        ),
    ];
    for (name, want) in expected {
        let got: Vec<&str> = headers
            .iter()
            .filter(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
            .collect();
        match want.as_deref() {
            Some(want) if got == vec![want] => {}
            None if got.is_empty() => {}
            _ => return None,
        }
    }
    let users: Vec<&str> = headers
        .iter()
        .filter(|(key, _)| key.eq_ignore_ascii_case("x-erpx-context-user"))
        .map(|(_, value)| value.as_str())
        .collect();
    match users.as_slice() {
        [user] if !user.is_empty() && user.len() <= 256 && user.chars().all(|ch| (' '..='~').contains(&ch)) => {
            Some((*user).to_owned())
        }
        _ => None,
    }
}

fn send_headers(headers: &[(String, String)], context: Option<&Context>) -> Vec<(String, String)> {
    let user = captured_user(headers, context);
    let mut out = erpx_client::legal_wire::scoped_headers(headers, context, user.as_deref());
    out.retain(|(name, _)| {
        !STALE_HEADERS
            .iter()
            .any(|seen| seen.eq_ignore_ascii_case(name))
    });
    out
}

pub fn fetch_milestones<T: Transport>(
    transport: &T,
    base_url: &str,
    holding_slug: &str,
    headers: &[(String, String)],
    context: Option<&Context>,
    tag: Option<&str>,
) -> Result<CalendarPage, AppsError> {
    if holding_slug.is_empty() {
        return Err(AppsError::Invalid("holding slug is required".into()));
    }
    let trimmed = tag.map(str::trim).filter(|value| !value.is_empty());
    if let Some(value) = trimmed {
        if value.chars().count() > 180 || value.chars().any(char::is_control) {
            return Err(AppsError::Invalid("tag is invalid".into()));
        }
    }
    let mut suffix = "/page?skipDay=1".to_owned();
    if let Some(value) = trimmed {
        suffix.push_str("&tag=");
        suffix.push_str(&escape(value));
    }
    let url = format!(
        "{}/api/v1/holdings/{}{}",
        base_url.trim_end_matches('/'),
        escape(holding_slug),
        suffix
    );
    let reply = transport
        .get(&url, &send_headers(headers, context))
        .map_err(AppsError::Unavailable)?;
    if (200..300).contains(&reply.status) {
        return parse_page(&reply.body);
    }
    let status = reply.status;
    let message = error_message(&reply.body).unwrap_or_else(|| format!("http {status}"));
    let code = error_code(&reply.body);
    Err(match status {
        401 => AppsError::Unauthorized,
        403 if code.as_deref() == Some("BROADCAST_SCOPE") => AppsError::BroadcastScope(message),
        403 if code.as_deref() == Some("AUDIENCE_FORBIDDEN") => AppsError::Forbidden(message),
        403 => AppsError::Forbidden(message),
        404 => AppsError::NotFound,
        409 => AppsError::Conflict(message),
        400 | 422 => AppsError::Invalid(message),
        _ => AppsError::Unavailable(message),
    })
}

fn str_of(row: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| row.get(*key))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn int_value(value: &Value) -> Option<i64> {
    if let Some(number) = value.as_i64() {
        return Some(number);
    }
    if let Some(number) = value.as_f64() {
        if number.is_finite()
            && number.fract() == 0.0
            && (-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&number)
        {
            return Some(number as i64);
        }
        return None;
    }
    value
        .as_str()
        .and_then(|text| text.trim().parse::<i64>().ok())
}

fn int_of(row: &Value, keys: &[&str]) -> Option<Option<i64>> {
    let mut seen = false;
    for key in keys {
        if let Some(value) = row.get(*key) {
            if value.is_null() {
                continue;
            }
            seen = true;
            if let Some(number) = int_value(value) {
                return Some(Some(number));
            }
        }
    }
    if seen { Some(None) } else { None }
}

fn digits(text: &str, at: usize, len: usize) -> Option<i64> {
    let part = text.get(at..at + len)?;
    if !part.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    part.parse().ok()
}

fn iso_ms(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.len() > 40 || text.len() < 10 {
        return None;
    }
    let bytes = text.as_bytes();
    if bytes.get(4) != Some(&b'-') || bytes.get(7) != Some(&b'-') {
        return None;
    }
    let year = digits(text, 0, 4)?;
    let month = digits(text, 5, 2)? as u32;
    let day = digits(text, 8, 2)? as u32;
    if !(1..=12).contains(&month) || day < 1 || day > days_in_month(year, month) {
        return None;
    }
    let days = days_from_civil(year, month, day);
    let rest = &text[10..];
    if rest.is_empty() {
        return Some(days * 86_400_000);
    }
    let head = rest.bytes().next()?;
    if !matches!(head, b'T' | b't' | b' ') {
        return None;
    }
    let rest = &rest[1..];
    if rest.as_bytes().get(2) != Some(&b':') {
        return None;
    }
    let hour = digits(rest, 0, 2)?;
    let minute = digits(rest, 3, 2)?;
    if hour > 23 || minute > 59 {
        return None;
    }
    let mut secs = hour * 3600 + minute * 60;
    let mut millis: i64 = 0;
    let mut at = 5;
    if rest.as_bytes().get(at) == Some(&b':') {
        let second = digits(rest, at + 1, 2)?;
        if second > 59 {
            return None;
        }
        secs += second;
        at += 3;
        if rest.as_bytes().get(at) == Some(&b'.') {
            let start = at + 1;
            let mut end = start;
            while rest
                .as_bytes()
                .get(end)
                .is_some_and(|byte| byte.is_ascii_digit())
            {
                end += 1;
            }
            if end == start {
                return None;
            }
            let frac = &rest[start..end];
            let mut head_ms = frac[..frac.len().min(3)].to_owned();
            while head_ms.len() < 3 {
                head_ms.push('0');
            }
            millis = head_ms.parse().ok()?;
            at = end;
        }
    }
    let zone = &rest[at..];
    let offset_secs: i64 = if zone.is_empty() || zone == "Z" || zone == "z" {
        0
    } else {
        let sign: i64 = match zone.as_bytes().first() {
            Some(b'+') => 1,
            Some(b'-') => -1,
            _ => return None,
        };
        let body = &zone[1..];
        let (zone_hour, zone_minute) = if body.len() == 2 {
            (digits(body, 0, 2)?, 0)
        } else if body.len() == 4 {
            (digits(body, 0, 2)?, digits(body, 2, 2)?)
        } else if body.len() == 5 && body.as_bytes().get(2) == Some(&b':') {
            (digits(body, 0, 2)?, digits(body, 3, 2)?)
        } else {
            return None;
        };
        if zone_hour > 23 || zone_minute > 59 {
            return None;
        }
        sign * (zone_hour * 3600 + zone_minute * 60)
    };
    Some((days * 86_400 + secs - offset_secs) * 1000 + millis)
}

fn epoch_ms(value: &Value) -> Option<i64> {
    int_value(value).or_else(|| value.as_str().and_then(iso_ms))
}

fn created_ms(row: &Value) -> Option<Option<i64>> {
    let mut seen = false;
    for key in ["created_at", "createdAt"] {
        if let Some(value) = row.get(key) {
            if value.is_null() {
                continue;
            }
            seen = true;
            if let Some(number) = epoch_ms(value) {
                return Some(Some(number));
            }
        }
    }
    if seen { Some(None) } else { None }
}

pub fn milestone_of(row: &Value) -> Option<Milestone> {
    let id = str_of(row, &["id"])?;
    if id.is_empty() || id.chars().count() > 180 || id.chars().any(char::is_control) {
        return None;
    }
    let body = str_of(row, &["body"])?;
    if body.is_empty() || body.chars().count() > 24_000 {
        return None;
    }
    let created_at = created_ms(row)?.filter(|value| *value >= 0)?;
    let comment_count = int_of(row, &["commentCount", "comment_count"]).unwrap_or(Some(0))?;
    Some(Milestone {
        id,
        kind: str_of(row, &["kind"]).unwrap_or_default(),
        author_name: str_of(row, &["author_name", "authorName"]).unwrap_or_default(),
        body,
        audience_label: str_of(row, &["audienceLabel", "audience_label"]).unwrap_or_default(),
        comment_count: comment_count.max(0),
        created_at,
    })
}

pub fn parse_page(body: &str) -> Result<CalendarPage, AppsError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| AppsError::Unavailable(error.to_string()))?;
    let data = root
        .get("data")
        .ok_or_else(|| AppsError::Unavailable("missing data envelope".into()))?;
    let rows = data
        .get("milestones")
        .and_then(Value::as_array)
        .ok_or_else(|| AppsError::Unavailable("missing milestones".into()))?;
    let source_only = match data.get("sourceOnly") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(_) => return Err(AppsError::Unavailable("malformed page flags".into())),
    };
    let mut seen = std::collections::BTreeSet::new();
    let mut milestones = Vec::new();
    for row in rows {
        let milestone = milestone_of(row)
            .ok_or_else(|| AppsError::Unavailable("malformed milestone row".into()))?;
        if seen.insert(milestone.id.clone()) {
            milestones.push(milestone);
        }
    }
    Ok(CalendarPage {
        milestones,
        source_only,
    })
}

fn days_of(at: i64) -> i64 {
    at.div_euclid(86_400_000)
}

fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    if month <= 2 {
        year += 1;
    }
    (year, month, day)
}

fn leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

pub fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if leap(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

fn parts_at(at: i64, offset_min: i32) -> (i64, u32, u32) {
    let shifted = at + i64::from(offset_min.clamp(-840, 840)) * 60_000;
    civil(days_of(shifted))
}

pub fn day_parts(at: i64) -> (i64, u32, u32) {
    parts_at(at, 0)
}

pub fn day_key_at(at: i64, offset_min: i32) -> String {
    let (year, month, day) = parts_at(at, offset_min);
    format!("{year:04}-{month:02}-{day:02}")
}

pub fn day_key(at: i64) -> String {
    day_key_at(at, 0)
}

pub fn month_key_at(at: i64, offset_min: i32) -> String {
    let (year, month, _) = parts_at(at, offset_min);
    format!("{year:04}-{month:02}")
}

pub fn month_key(at: i64) -> String {
    month_key_at(at, 0)
}

pub fn weekday_mon0(at: i64) -> u32 {
    (days_of(at) + 3).rem_euclid(7) as u32
}

pub fn offset_label(offset_min: i32) -> String {
    let value = offset_min.clamp(-840, 840);
    let sign = if value < 0 { "-" } else { "+" };
    let total = value.abs();
    format!("UTC{sign}{:02}:{:02}", total / 60, total % 60)
}

pub fn month_label(month: &str) -> String {
    let mut parts = month.split("-");
    let year = parts.next().unwrap_or_default();
    let num: usize = parts
        .next()
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    let name = MONTHS.get(num.wrapping_sub(1)).copied().unwrap_or("Month");
    format!("{name} {year}")
}

pub fn sort_desc(items: &mut [Milestone]) {
    items.sort_by(|a, b| {
        b.created_at
            .cmp(&a.created_at)
            .then_with(|| b.id.cmp(&a.id))
    });
}

pub fn filter_milestones<'a>(items: &'a [Milestone], query: &str) -> Vec<&'a Milestone> {
    let needle = query.trim().to_lowercase();
    items
        .iter()
        .filter(|item| {
            needle.is_empty()
                || item.body.to_lowercase().contains(&needle)
                || item.author_name.to_lowercase().contains(&needle)
                || item.audience_label.to_lowercase().contains(&needle)
        })
        .collect()
}

pub fn months_of(items: &[Milestone]) -> Vec<String> {
    months_of_at(items, 0)
}

pub fn months_of_at(items: &[Milestone], offset_min: i32) -> Vec<String> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out: Vec<String> = Vec::new();
    for item in items {
        let key = month_key_at(item.created_at, offset_min);
        if seen.insert(key.clone()) {
            out.push(key);
        }
    }
    out.sort_by(|a, b| b.cmp(a));
    out
}

pub fn by_day(items: &[Milestone]) -> BTreeMap<String, Vec<Milestone>> {
    by_day_at(items, 0)
}

pub fn by_day_at(items: &[Milestone], offset_min: i32) -> BTreeMap<String, Vec<Milestone>> {
    let mut out: BTreeMap<String, Vec<Milestone>> = BTreeMap::new();
    for item in items {
        out.entry(day_key_at(item.created_at, offset_min))
            .or_default()
            .push(item.clone());
    }
    for group in out.values_mut() {
        sort_desc(group);
    }
    out
}

pub fn in_month<'a>(items: &'a [Milestone], month: &str) -> Vec<&'a Milestone> {
    in_month_at(items, month, 0)
}

pub fn in_month_at<'a>(items: &'a [Milestone], month: &str, offset_min: i32) -> Vec<&'a Milestone> {
    let mut out: Vec<&Milestone> = items
        .iter()
        .filter(|item| month_key_at(item.created_at, offset_min) == month)
        .collect();
    out.sort_by(|a, b| {
        b.created_at
            .cmp(&a.created_at)
            .then_with(|| b.id.cmp(&a.id))
    });
    out
}

pub fn error_line(error: &AppsError) -> String {
    match error {
        AppsError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        AppsError::NotFound => "That record was not found.".to_owned(),
        AppsError::Unavailable(message) => message.clone(),
        AppsError::Invalid(message) => message.clone(),
        AppsError::Conflict(message) => message.clone(),
        AppsError::Forbidden(message) => message.clone(),
        AppsError::BroadcastScope(message) => message.clone(),
    }
}

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let mut y = year;
    if month <= 2 {
        y -= 1;
    }
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = if month > 2 {
        (month - 3) as i64
    } else {
        (month + 9) as i64
    };
    let doy = (153 * mp + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn first_weekday(year: i64, month: u32) -> u32 {
    (days_from_civil(year, month, 1) + 3).rem_euclid(7) as u32
}

fn key_parts(key: &str) -> (i64, u32, u32) {
    let mut parts = key.split('-');
    let year = parts.next().and_then(|v| v.parse().ok()).unwrap_or(1970);
    let month = parts.next().and_then(|v| v.parse().ok()).unwrap_or(1);
    let day = parts.next().and_then(|v| v.parse().ok()).unwrap_or(1);
    (year, month, day)
}

fn key_days(key: &str) -> i64 {
    let (year, month, day) = key_parts(key);
    days_from_civil(year, month, day)
}

fn days_key(days: i64) -> String {
    let (year, month, day) = civil(days);
    format!("{year:04}-{month:02}-{day:02}")
}

fn week_start(key: &str) -> String {
    let days = key_days(key);
    days_key(days - (days + 3).rem_euclid(7))
}

fn add_days_key(key: &str, count: i64) -> String {
    days_key(key_days(key) + count)
}

fn row_sub_at(item: &Milestone, offset_min: i32) -> String {
    let mut parts: Vec<String> = vec![day_key_at(item.created_at, offset_min)];
    if !item.author_name.is_empty() {
        parts.push(item.author_name.clone());
    }
    if !item.audience_label.is_empty() {
        parts.push(item.audience_label.clone());
    }
    if item.comment_count > 0 {
        parts.push(format!("{} comments", item.comment_count));
    }
    parts.join(" · ")
}

fn row_title(item: &Milestone) -> String {
    item.body
        .lines()
        .next()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .unwrap_or("Milestone")
        .to_owned()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CalMode {
    #[default]
    Month,
    Week,
}

#[allow(non_snake_case)]
pub fn CalendarView(milestones: Vec<Milestone>) -> Element {
    CalendarViewAt(milestones, 0)
}

#[allow(non_snake_case)]
pub fn CalendarViewAt(milestones: Vec<Milestone>, offset_min: i32) -> Element {
    let mut mode = use_signal(|| CalMode::Month);
    let mut month_idx = use_signal(|| 0usize);
    let mut picked = use_signal(|| None::<String>);
    let mut query = use_signal(|| String::new());
    let mut week_shift = use_signal(|| 0i64);
    let query_text = query.read().clone();
    let filtered: Vec<Milestone> = filter_milestones(&milestones, &query_text)
        .into_iter()
        .cloned()
        .collect();
    let months = months_of_at(&filtered, offset_min);
    let idx = month_idx.read().min(months.len().saturating_sub(1));
    let month = months.get(idx).cloned().unwrap_or_default();
    let grouped = by_day_at(&filtered, offset_min);
    let picked_now = picked.read().clone();
    let mode_now = *mode.read();
    let anchor = match &picked_now {
        Some(day) => day.clone(),
        None => {
            let in_month = grouped
                .keys()
                .filter(|key| month.is_empty() || key.starts_with(month.as_str()))
                .last()
                .cloned();
            match in_month {
                Some(day) => day,
                None if month.is_empty() => "1970-01-01".to_owned(),
                None => format!("{month}-01"),
            }
        }
    };
    let monday = add_days_key(&week_start(&anchor), *week_shift.read() * 7);
    let week_keys: Vec<String> = (0..7).map(|n| add_days_key(&monday, n)).collect();
    let visible: Vec<Milestone> = match &picked_now {
        Some(day) => grouped.get(day).cloned().unwrap_or_default(),
        None => match mode_now {
            CalMode::Week => {
                let mut out: Vec<Milestone> = week_keys
                    .iter()
                    .flat_map(|key| grouped.get(key).cloned().unwrap_or_default())
                    .collect();
                sort_desc(&mut out);
                out
            }
            CalMode::Month => in_month_at(&filtered, &month, offset_min)
                .into_iter()
                .cloned()
                .collect(),
        },
    };
    let (year, mon) = month
        .split_once("-")
        .map(|(y, m)| {
            (
                y.parse::<i64>().unwrap_or(1970),
                m.parse::<u32>().unwrap_or(1),
            )
        })
        .unwrap_or((1970, 1));
    let total = days_in_month(year, mon);
    let lead = if mode_now == CalMode::Week {
        0
    } else {
        first_weekday(year, mon)
    };
    let label = month_label(&month);
    let nav_label = match mode_now {
        CalMode::Week => format!(
            "{} – {}",
            monday,
            week_keys.last().cloned().unwrap_or_else(|| monday.clone())
        ),
        CalMode::Month => label.clone(),
    };
    let cells: Vec<(String, u32, usize, bool)> = match mode_now {
        CalMode::Week => week_keys
            .iter()
            .map(|key| {
                let count = grouped.get(key).map(|g| g.len()).unwrap_or(0);
                let on = picked_now.as_deref() == Some(key.as_str());
                (key.clone(), key_parts(key).2, count, on)
            })
            .collect(),
        CalMode::Month => (1..=total)
            .map(|day| {
                let key = format!("{month}-{day:02}");
                let count = grouped.get(&key).map(|g| g.len()).unwrap_or(0);
                let on = picked_now.as_deref() == Some(key.as_str());
                (key, day, count, on)
            })
            .collect(),
    };
    let zone = offset_label(offset_min);
    let status = if months.is_empty() {
        if query_text.trim().is_empty() {
            "No milestones yet".to_owned()
        } else {
            "No matches".to_owned()
        }
    } else if let Some(day) = &picked_now {
        format!("{} — {} milestones", day, visible.len())
    } else {
        format!("{} — {} milestones", nav_label, visible.len())
    };
    rsx! {
        div {
            class: "cal-root",
            onkeydown: move |evt| {
                if evt.key() == Key::Named(NamedKey::Escape) {
                    if query.read().is_empty() {
                        picked.set(None);
                    } else {
                        query.set(String::new());
                    }
                }
            },
            style { "{CSS}" }
            section { class: "cal-card", aria_label: "Calendar",
                h2 { class: "cal-h2", "Calendar" }
                p { class: "cal-muted", role: "status", "{status}" }
                p { class: "cal-muted", "Times shown in {zone}. Day boundaries follow this offset." }
                div { class: "cal-search",
                    label { r#for: "cal-query", "Search milestones" }
                    input {
                        id: "cal-query",
                        class: "cal-input",
                        r#type: "search",
                        placeholder: "Text, author or audience",
                        value: "{query_text}",
                        oninput: move |evt| {
                            query.set(evt.value());
                            month_idx.set(0);
                            week_shift.set(0);
                            picked.set(None);
                        },
                    }
                    if !query_text.trim().is_empty() {
                        button {
                            class: "cal-btn cal-btn-ghost",
                            onclick: move |_| {
                                query.set(String::new());
                                month_idx.set(0);
                                week_shift.set(0);
                                picked.set(None);
                            },
                            "Clear search"
                        }
                    }
                }
                if months.is_empty() {
                    p { class: "cal-muted", "Milestones will appear here as soon as they arrive." }
                }
                if !months.is_empty() {
                    div { class: "cal-view", role: "group", aria_label: "Calendar view",
                        button {
                            class: if mode_now == CalMode::Month { "cal-seg cal-seg-on" } else { "cal-seg" },
                            aria_pressed: if mode_now == CalMode::Month { "true" } else { "false" },
                            onclick: move |_| {
                                mode.set(CalMode::Month);
                                week_shift.set(0);
                            },
                            "Month"
                        }
                        button {
                            class: if mode_now == CalMode::Week { "cal-seg cal-seg-on" } else { "cal-seg" },
                            aria_pressed: if mode_now == CalMode::Week { "true" } else { "false" },
                            onclick: move |_| {
                                mode.set(CalMode::Week);
                                week_shift.set(0);
                            },
                            "Week"
                        }
                    }
                    div { class: "cal-nav", role: "group", aria_label: "Calendar period",
                        if mode_now == CalMode::Month {
                            button {
                                class: "cal-btn cal-btn-ghost",
                                disabled: idx + 1 >= months.len(),
                                aria_label: "Older month",
                                onclick: move |_| {
                                    month_idx.set(idx + 1);
                                    picked.set(None);
                                },
                                "‹ Older"
                            }
                            span { class: "cal-month", "{nav_label}" }
                            button {
                                class: "cal-btn cal-btn-ghost",
                                disabled: idx == 0,
                                aria_label: "Newer month",
                                onclick: move |_| {
                                    month_idx.set(idx.saturating_sub(1));
                                    picked.set(None);
                                },
                                "Newer ›"
                            }
                        }
                        if mode_now == CalMode::Week {
                            button {
                                class: "cal-btn cal-btn-ghost",
                                aria_label: "Previous week",
                                onclick: move |_| {
                                    let shift = *week_shift.read();
                                    week_shift.set(shift - 1);
                                    picked.set(None);
                                },
                                "‹ Prev week"
                            }
                            span { class: "cal-month", "{nav_label}" }
                            button {
                                class: "cal-btn cal-btn-ghost",
                                aria_label: "Next week",
                                onclick: move |_| {
                                    let shift = *week_shift.read();
                                    week_shift.set(shift + 1);
                                    picked.set(None);
                                },
                                "Next week ›"
                            }
                        }
                    }
                    div { class: "cal-grid", role: "group", aria_label: "Milestone days",
                        for name in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"] {
                            span { key: "wd-{name}", class: "cal-wd", "{name}" }
                        }
                        for n in 0..lead {
                            span { key: "blank-{n}", class: "cal-cell" }
                        }
                        for (key, day, count, on) in cells.clone() {
                            button {
                                key: "{key}",
                                class: if on { "cal-cell cal-cell-on" } else { "cal-cell" },
                                disabled: count == 0,
                                aria_pressed: if on { "true" } else { "false" },
                                aria_label: "{key}: {count} milestones",
                                onclick: move |_| {
                                    if picked.read().as_deref() == Some(key.as_str()) {
                                        picked.set(None);
                                    } else {
                                        picked.set(Some(key.clone()));
                                    }
                                },
                                span { class: "cal-day", "{day}" }
                                if count > 0 {
                                    span { class: "cal-count", "{count}" }
                                }
                            }
                        }
                    }
                    div { class: "cal-list",
                        for item in visible.clone() {
                            div { key: "{item.id}", class: "cal-row",
                                span { class: "cal-row-title", "{row_title(&item)}" }
                                span { class: "cal-row-sub", "{row_sub_at(&item, offset_min)}" }
                                p { class: "cal-muted", "{item.body}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn CalendarAt(milestones: Vec<Milestone>, offset_min: i32) -> Element {
    CalendarViewAt(milestones, offset_min)
}

#[allow(non_snake_case)]
pub fn Calendar(port: Arc<dyn AppsPort>, holding_slug: String, offset_min: i32) -> Element {
    let stamp_now = format!("{}\u{1f}{}", holding_slug, port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    let mut shown = use_signal(|| None::<(String, CalendarPage)>);
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = format!("{}\u{1f}{}", holding_slug, port.scope_stamp());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    let page = use_resource(move || async move {
        let p = live_port.read().clone();
        let stamp = key_stamp.read().clone();
        let got = p.list_milestones(None).await;
        (stamp, got)
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        if shown.read().is_some() {
            shown.set(None);
        }
        let mut next = page;
        next.restart();
    });
    use_effect(move || {
        let got = page.read().clone();
        match got {
            Some((stamp, Ok(loaded))) => {
                shown.set(Some((stamp, loaded)));
            }
            Some((
                _,
                Err(
                    AppsError::Unauthorized
                    | AppsError::Forbidden(_)
                    | AppsError::BroadcastScope(_),
                ),
            )) => {
                if shown.read().is_some() {
                    shown.set(None);
                }
            }
            _ => {}
        }
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = page;
        r.restart();
    });
    let current = key_stamp.read().clone();
    let shown_now = shown.read().clone();
    let got_page = page.read().clone();
    let fresh = match &shown_now {
        Some((stamp, loaded)) if *stamp == current => Some(loaded.clone()),
        _ => match &got_page {
            Some((stamp, Ok(loaded))) if *stamp == current => Some(loaded.clone()),
            _ => None,
        },
    };
    let fail = match &got_page {
        Some((stamp, Err(error))) if *stamp == current => Some(error.clone()),
        _ => None,
    };
    if let Some(loaded) = fresh {
        return rsx! {
            CalendarAt { milestones: loaded.milestones, offset_min }
        };
    }
    match fail {
        Some(error) => {
            let line = error_line(&error);
            rsx! {
                div { class: "cal-root",
                    style { "{CSS}" }
                    section { class: "cal-card", aria_label: "Calendar",
                        h2 { class: "cal-h2", "Calendar" }
                        p { class: "cal-error", "{line}" }
                        button {
                            class: "cal-btn cal-btn-ghost",
                            onclick: move |_| retry.call(()),
                            "Retry"
                        }
                    }
                }
            }
        }
        None => rsx! {
            div { class: "cal-root",
                style { "{CSS}" }
                section { class: "cal-card", aria_label: "Calendar",
                    p { class: "cal-muted", role: "status", "Loading…" }
                }
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    use erpx_client::TransportResponse;

    #[derive(Clone)]
    struct Stub {
        calls: Arc<Mutex<Vec<(String, Vec<(String, String)>)>>>,
        replies: Arc<Mutex<VecDeque<TransportResponse>>>,
    }

    impl Stub {
        fn new(replies: Vec<TransportResponse>) -> Self {
            Self {
                calls: Arc::new(Mutex::new(Vec::new())),
                replies: Arc::new(Mutex::new(replies.into_iter().collect())),
            }
        }
    }

    impl Transport for Stub {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.calls
                .lock()
                .expect("calls lock")
                .push((url.to_owned(), headers.to_vec()));
            self.replies
                .lock()
                .expect("replies lock")
                .pop_front()
                .ok_or_else(|| "no stub reply".to_owned())
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("unexpected post".to_owned())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("unexpected patch".to_owned())
        }
    }

    fn reply(status: u16, body: &str) -> TransportResponse {
        TransportResponse {
            status,
            body: body.to_owned(),
        }
    }

    fn stone(id: &str, at: i64, body: &str) -> Milestone {
        Milestone {
            id: id.to_owned(),
            kind: "system".to_owned(),
            author_name: "Ada".to_owned(),
            body: body.to_owned(),
            audience_label: "Everyone in the company".to_owned(),
            comment_count: 0,
            created_at: at,
        }
    }

    fn page_body() -> String {
        r#"{"data":{"milestones":[{"id":"m2","kind":"system","author_name":"Ada","body":"Ship it","audienceLabel":"Everyone in the company","commentCount":2,"created_at":1704153600000},{"id":"m1","kind":"system","author_name":"Bo","body":"Plan","created_at":1704067200000},{"id":"m2","kind":"system","author_name":"Ada","body":"Duplicate","created_at":1704153600000}],"sourceOnly":false}}"#
            .to_owned()
    }

    #[test]
    fn stylesheet_uses_ui_tokens_reduced_motion_and_44px_targets() {
        assert!(CSS.matches("var(--ui-").count() >= 10);
        assert!(CSS.contains("prefers-reduced-motion:reduce"));
        assert!(CSS.contains("min-height:44px"));
        assert!(CSS.contains(":focus-visible"));
        for hex in [
            "#17202b", "#62748a", "#1d5fb8", "#d8e0ea", "#e6ecf2", "#b9cbdf", "#b3261e",
            "#eef4fc", "#f7f9fb",
        ] {
            assert_eq!(
                CSS.matches(hex).count(),
                CSS.matches(&format!(",{hex})")).count(),
                "raw hex {hex} outside a token fallback"
            );
        }
        assert_eq!(CSS.matches("#fff").count(), CSS.matches(",#fff)").count());
        for fallback in [
            "var(--ui-ink-strong,#182534)",
            "var(--ui-muted,#586577)",
            "var(--ui-line,#dce2e9)",
            "var(--ui-line-strong,#b9c4d1)",
            "var(--ui-brand,#2f69f5)",
            "var(--ui-brand-soft,#eaf0ff)",
            "var(--ui-red,#a43f39)",
            "var(--ui-paper,#f2f5f8)",
        ] {
            assert!(CSS.contains(fallback), "{fallback}");
        }
        for stale in [
            "#17202b", "#62748a", "#d8e0ea", "#e6ecf2", "#b9cbdf", "#1d5fb8", "#eef4fc",
            "#b3261e", "#f7f9fb",
        ] {
            assert!(!CSS.contains(stale), "{stale}");
        }
    }

    #[test]
    fn text_bounds_count_unicode_scalars() {
        let row = serde_json::json!({
            "id": "\u{390}".repeat(180),
            "body": "\u{390}".repeat(24_000),
            "created_at": 1
        });
        assert!(milestone_of(&row).is_some());
        let row = serde_json::json!({
            "id": "\u{390}".repeat(181),
            "body": "ok",
            "created_at": 1
        });
        assert!(milestone_of(&row).is_none());
        let row = serde_json::json!({
            "id": "x",
            "body": "\u{1f600}".repeat(24_001),
            "created_at": 1
        });
        assert!(milestone_of(&row).is_none());
        let stub = Stub::new(vec![reply(200, &page_body())]);
        let calls = stub.calls.clone();
        let tag = "\u{390}".repeat(180);
        assert!(
            fetch_milestones(&stub, "http://127.0.0.1:4100", "acme", &[], None, Some(&tag))
                .is_ok()
        );
        let tag = "\u{390}".repeat(181);
        assert_eq!(
            fetch_milestones(&stub, "http://127.0.0.1:4100", "acme", &[], None, Some(&tag)),
            Err(AppsError::Invalid("tag is invalid".into()))
        );
        assert_eq!(calls.lock().expect("calls lock").len(), 1);
    }

    #[test]
    fn day_and_month_keys_use_utc_civil_dates() {
        assert_eq!(day_key(0), "1970-01-01");
        assert_eq!(weekday_mon0(0), 3);
        assert_eq!(day_key(1_704_067_200_000), "2024-01-01");
        assert_eq!(month_key(1_704_067_200_000), "2024-01");
        assert_eq!(day_key(1_709_164_800_000), "2024-02-29");
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2023, 2), 28);
        assert_eq!(month_label("2024-02"), "February 2024");
        assert_eq!(day_key(1_704_067_199_999), "2023-12-31");
    }

    #[test]
    fn parse_page_dedupes_and_rejects_malformed_rows() {
        let page = parse_page(&page_body()).expect("page");
        assert_eq!(page.milestones.len(), 2);
        assert_eq!(page.milestones[0].comment_count, 2);
        assert!(!page.source_only);
        assert_eq!(
            parse_page(r#"{"data":{"posts":[]}}"#),
            Err(AppsError::Unavailable("missing milestones".into()))
        );
        assert_eq!(
            parse_page(r#"{}"#),
            Err(AppsError::Unavailable("missing data envelope".into()))
        );
        assert_eq!(
            parse_page(r#"{"data":{"milestones":[{"id":"x","body":"","created_at":1}]}}"#),
            Err(AppsError::Unavailable("malformed milestone row".into()))
        );
    }

    #[test]
    fn grouping_orders_months_days_and_filters() {
        let items = vec![
            stone("a", 1_704_067_200_000, "Alpha launch"),
            stone("b", 1_703_779_200_000, "Beta plan"),
            stone("c", 1_706_745_600_000, "Alpha review"),
        ];
        assert_eq!(months_of(&items), vec!["2024-02", "2024-01", "2023-12"]);
        let groups = by_day(&items);
        assert_eq!(groups["2024-01-01"].len(), 1);
        assert_eq!(in_month(&items, "2024-01").len(), 1);
        let hits = filter_milestones(&items, "alpha");
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].id, "a");
    }

    #[test]
    fn fetch_uses_page_route_context_headers_and_maps_errors() {
        let stub = Stub::new(vec![reply(200, &page_body())]);
        let calls = stub.calls.clone();
        let ctx = Context::new("company", "assign", 3, 1, None, None).expect("context");
        let stale = vec![("x-erpx-context-company".to_owned(), "stale".to_owned())];
        let page = fetch_milestones(
            &stub,
            "http://127.0.0.1:4100/",
            "acme",
            &stale,
            Some(&ctx),
            Some(" ops "),
        )
        .expect("page");
        assert_eq!(page.milestones.len(), 2);
        let logged = calls.lock().expect("calls lock");
        assert_eq!(
            logged[0].0,
            "http://127.0.0.1:4100/api/v1/holdings/acme/page?skipDay=1&tag=ops"
        );
        assert_eq!(
            logged[0]
                .1
                .iter()
                .filter(|(name, value)| name == "x-erpx-context-company" && value == "company")
                .count(),
            1
        );

        let denied = Stub::new(vec![reply(
            401,
            r#"{"error":{"code":"UNAUTHENTICATED","message":"expired"}}"#,
        )]);
        assert_eq!(
            fetch_milestones(&denied, "http://127.0.0.1:4100", "acme", &[], None, None),
            Err(AppsError::Unauthorized)
        );
        assert_eq!(
            fetch_milestones(&denied, "http://127.0.0.1:4100", "", &[], None, None),
            Err(AppsError::Invalid("holding slug is required".into()))
        );
        let forbidden = Stub::new(vec![reply(
            403,
            r#"{"error":{"code":"AUDIENCE_FORBIDDEN","message":"Your current role cannot view this calendar."}}"#,
        )]);
        assert_eq!(
            fetch_milestones(&forbidden, "http://127.0.0.1:4100", "acme", &[], None, None),
            Err(AppsError::Forbidden(
                "Your current role cannot view this calendar.".into()
            ))
        );
        let plain_forbidden = Stub::new(vec![reply(
            403,
            r#"{"error":{"code":"WORK_CONTEXT_CHANGED","message":"changed"}}"#,
        )]);
        assert_eq!(
            fetch_milestones(
                &plain_forbidden,
                "http://127.0.0.1:4100",
                "acme",
                &[],
                None,
                None
            ),
            Err(AppsError::Forbidden("changed".into()))
        );
        let scoped = Stub::new(vec![reply(
            403,
            r#"{"error":{"code":"BROADCAST_SCOPE","message":"Choose an audience inside your current scope."}}"#,
        )]);
        assert_eq!(
            fetch_milestones(&scoped, "http://127.0.0.1:4100", "acme", &[], None, None),
            Err(AppsError::BroadcastScope(
                "Choose an audience inside your current scope.".into()
            ))
        );
        assert_eq!(
            error_line(&AppsError::Forbidden("no".into())),
            "no".to_owned()
        );
    }

    #[test]
    fn fetch_strips_stale_identity_and_preserves_valid_caller_context() {
        fn stamped<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
            headers
                .iter()
                .filter(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
                .collect()
        }
        let ctx = Context::new(
            "co-current",
            "asg-current",
            7,
            3,
            Some("bkk".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let auth = |headers: &[(String, String)]| {
            assert_eq!(stamped(headers, "cookie"), vec!["session=abc"]);
            assert_eq!(stamped(headers, "authorization"), vec!["Bearer token"]);
        };
        let valid = vec![
            ("cookie".to_owned(), "session=abc".to_owned()),
            ("authorization".to_owned(), "Bearer token".to_owned()),
            ("x-erpx-context-company".to_owned(), "co-current".to_owned()),
            (
                "x-erpx-context-assignment".to_owned(),
                "asg-current".to_owned(),
            ),
            ("x-erpx-context-revision".to_owned(), "7".to_owned()),
            (
                "x-erpx-context-assignment-version".to_owned(),
                "3".to_owned(),
            ),
            ("x-erpx-workspace-branch".to_owned(), "bkk".to_owned()),
            ("x-erpx-workspace-department".to_owned(), "ops".to_owned()),
            ("x-erpx-context-user".to_owned(), "u-current".to_owned()),
            ("x-erpx-context-role".to_owned(), "owner".to_owned()),
            ("x-custom".to_owned(), "kept".to_owned()),
        ];
        let stub = Stub::new(vec![reply(200, &page_body())]);
        let calls = stub.calls.clone();
        assert!(
            fetch_milestones(
                &stub,
                "http://127.0.0.1:4100",
                "acme",
                &valid,
                Some(&ctx),
                None
            )
            .is_ok()
        );
        {
            let logged = calls.lock().expect("calls lock");
            let headers = &logged[0].1;
            assert_eq!(stamped(headers, "x-erpx-context-company"), vec!["co-current"]);
            assert_eq!(
                stamped(headers, "x-erpx-context-assignment"),
                vec!["asg-current"]
            );
            assert_eq!(stamped(headers, "x-erpx-context-revision"), vec!["7"]);
            assert_eq!(
                stamped(headers, "x-erpx-context-assignment-version"),
                vec!["3"]
            );
            assert_eq!(stamped(headers, "x-erpx-workspace-branch"), vec!["bkk"]);
            assert_eq!(stamped(headers, "x-erpx-workspace-department"), vec!["ops"]);
            assert_eq!(stamped(headers, "x-erpx-context-user"), vec!["u-current"]);
            assert_eq!(stamped(headers, "x-custom"), vec!["kept"]);
            for name in STALE_HEADERS {
                assert!(stamped(headers, name).is_empty(), "{name}");
            }
            auth(headers);
        }
        let forged = vec![
            ("cookie".to_owned(), "session=abc".to_owned()),
            ("authorization".to_owned(), "Bearer token".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale-co".to_owned()),
            ("X-ERPX-CONTEXT-ASSIGNMENT".to_owned(), "stale-asg".to_owned()),
            ("x-erpx-context-revision".to_owned(), "999".to_owned()),
            (
                "x-erpx-context-assignment-version".to_owned(),
                "999".to_owned(),
            ),
            ("x-erpx-workspace-branch".to_owned(), "stale-branch".to_owned()),
            (
                "x-erpx-workspace-department".to_owned(),
                "stale-dept".to_owned(),
            ),
            ("x-erpx-context-branch".to_owned(), "stale-branch".to_owned()),
            ("x-erpx-context-department".to_owned(), "stale-dept".to_owned()),
            ("x-erpx-context-module".to_owned(), "crm".to_owned()),
            ("x-erpx-context-destination".to_owned(), "evil".to_owned()),
            ("x-erpx-context-proof".to_owned(), "forged".to_owned()),
            (
                "x-erpx-context-permissions".to_owned(),
                "admin".to_owned(),
            ),
            ("x-erpx-context-role".to_owned(), "owner".to_owned()),
            ("x-erpx-context-roles".to_owned(), "owner".to_owned()),
            ("x-erpx-requested-company".to_owned(), "stale-co".to_owned()),
            ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
            ("X-ERPX-CONTEXT-USER".to_owned(), "stale-user-2".to_owned()),
        ];
        let stub = Stub::new(vec![reply(200, &page_body())]);
        let calls = stub.calls.clone();
        assert!(
            fetch_milestones(
                &stub,
                "http://127.0.0.1:4100",
                "acme",
                &forged,
                Some(&ctx),
                None
            )
            .is_ok()
        );
        {
            let logged = calls.lock().expect("calls lock");
            let headers = &logged[0].1;
            assert_eq!(stamped(headers, "x-erpx-context-company"), vec!["co-current"]);
            assert_eq!(stamped(headers, "x-erpx-workspace-branch"), vec!["bkk"]);
            assert!(stamped(headers, "x-erpx-context-user").is_empty());
            for name in STALE_HEADERS {
                assert!(stamped(headers, name).is_empty(), "{name}");
            }
            auth(headers);
        }
        let denied = Stub::new(vec![reply(
            401,
            r#"{"error":{"code":"UNAUTHENTICATED","message":"expired"}}"#,
        )]);
        let denied_calls = denied.calls.clone();
        assert_eq!(
            fetch_milestones(&denied, "http://127.0.0.1:4100", "acme", &forged, None, None),
            Err(AppsError::Unauthorized)
        );
        {
            let logged = denied_calls.lock().expect("calls lock");
            let headers = &logged[0].1;
            for name in CTX_HEADERS {
                assert!(stamped(headers, name).is_empty(), "{name}");
            }
            assert!(stamped(headers, "x-erpx-context-user").is_empty());
            for name in STALE_HEADERS {
                assert!(stamped(headers, name).is_empty(), "{name}");
            }
            auth(headers);
        }
        let forbidden = Stub::new(vec![reply(
            403,
            r#"{"error":{"code":"AUDIENCE_FORBIDDEN","message":"Your current role cannot view this calendar."}}"#,
        )]);
        assert_eq!(
            fetch_milestones(
                &forbidden,
                "http://127.0.0.1:4100",
                "acme",
                &forged,
                Some(&ctx),
                None
            ),
            Err(AppsError::Forbidden(
                "Your current role cannot view this calendar.".into()
            ))
        );
    }

    #[test]
    fn timestamps_parse_numbers_strings_and_iso() {
        let page = parse_page(
            r#"{"data":{"milestones":[{"id":"a","body":"Iso","created_at":"2024-01-01T07:00:00+07:00"},{"id":"b","body":"Str","createdAt":"1704153600000"},{"id":"c","body":"Float","created_at":1704240000000.0},{"id":"d","body":"Date","created_at":"2024-01-03"}],"sourceOnly":false}}"#,
        )
        .expect("page");
        assert_eq!(page.milestones.len(), 4);
        assert_eq!(page.milestones[0].created_at, 1_704_067_200_000);
        assert_eq!(page.milestones[1].created_at, 1_704_153_600_000);
        assert_eq!(page.milestones[2].created_at, 1_704_240_000_000);
        assert_eq!(page.milestones[3].created_at, 1_704_240_000_000);
        assert_eq!(
            parse_page(
                r#"{"data":{"milestones":[{"id":"x","body":"Bad","created_at":"2023-02-29T00:00:00Z"}],"sourceOnly":false}}"#
            ),
            Err(AppsError::Unavailable("malformed milestone row".into()))
        );
        assert_eq!(
            parse_page(
                r#"{"data":{"milestones":[{"id":"x","body":"Bad","created_at":"2024-01-01T24:00:00Z"}],"sourceOnly":false}}"#
            ),
            Err(AppsError::Unavailable("malformed milestone row".into()))
        );
    }

    #[test]
    fn offset_keys_shift_days_and_label() {
        assert_eq!(day_key_at(0, 420), "1970-01-01");
        assert_eq!(day_key_at(0, -300), "1969-12-31");
        assert_eq!(day_key_at(1_704_067_200_000, -480), "2023-12-31");
        assert_eq!(month_key_at(1_704_067_200_000, -480), "2023-12");
        assert_eq!(offset_label(0), "UTC+00:00");
        assert_eq!(offset_label(420), "UTC+07:00");
        assert_eq!(offset_label(-330), "UTC-05:30");
        assert_eq!(offset_label(900), "UTC+14:00");
        assert_eq!(weekday_mon0(1_704_067_200_000), 0);
        assert_eq!(first_weekday(2024, 1), 0);
        assert_eq!(first_weekday(2024, 2), 3);
        let items = vec![stone("a", 1_704_067_200_000, "Alpha")];
        assert_eq!(months_of_at(&items, -480), vec!["2023-12"]);
        assert_eq!(by_day_at(&items, -480)["2023-12-31"].len(), 1);
        assert_eq!(in_month_at(&items, "2023-12", -480).len(), 1);
        assert_eq!(in_month_at(&items, "2024-01", -480).len(), 0);
    }

    #[test]
    fn week_keys_start_on_monday() {
        assert_eq!(week_start("2024-01-01"), "2024-01-01");
        assert_eq!(week_start("2024-01-07"), "2024-01-01");
        assert_eq!(week_start("2024-02-29"), "2024-02-26");
        assert_eq!(add_days_key("2024-02-28", 1), "2024-02-29");
        assert_eq!(add_days_key("2024-01-01", -1), "2023-12-31");
        assert_eq!(add_days_key("2024-01-01", 7), "2024-01-08");
    }

    #[test]
    fn dyn_port_stamp_carries_company() {
        let ctx = Context::new("company", "assign", 3, 1, None, None).expect("context");
        let build = |ctx: Context| -> Arc<dyn AppsPort> {
            Arc::new(
                crate::port::HttpAppsPort::new(
                    "http://127.0.0.1:4100",
                    "acme",
                    Vec::new(),
                    Stub::new(vec![]),
                )
                .with_context(ctx),
            )
        };
        let dyn_port = build(ctx.clone());
        let base = format!(
            "acme\u{1f}{}",
            erpx_client::ContextIdentity::stamp_with_user(&Some(ctx), None)
        );
        let expected = erpx_client::ContextIdentity::stamp_with_selector(&base, &[]);
        assert_eq!(dyn_port.scope_stamp(), expected);
        assert!(expected.contains("7:company;"));
        let other =
            Context::new("other-company", "assign", 3, 1, None, None).expect("context");
        assert_ne!(dyn_port.scope_stamp(), build(other).scope_stamp());
    }
}
