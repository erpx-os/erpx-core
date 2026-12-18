use std::sync::Arc;

use dioxus::prelude::*;

use serde_json::Value;

use crate::port::{
    Card, CardAct, CollabPage, CollabReceipt, DispatchAction, DispatchRoster, Exception,
    ExceptionAction, ExceptionDetail, ExceptionPage, Job, JobDetail, JobPage, OpenContext, Person,
    Relation, Reservation, ServiceError, ServicePort, Support, SupportDetail,
};

const CSS: &str = include_str!("service.css");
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

pub fn error_line(error: &ServiceError) -> String {
    match error {
        ServiceError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        ServiceError::Forbidden => "You don't have permission to do this in this workspace. Ask an administrator if you need access.".to_owned(),
        ServiceError::NotFound => "That record was not found.".to_owned(),
        ServiceError::Conflict(message) => message.clone(),
        ServiceError::Unavailable(message) => message.clone(),
        ServiceError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &ServiceError) -> bool {
    matches!(
        error,
        ServiceError::Unauthorized | ServiceError::Forbidden | ServiceError::Unavailable(_)
    )
}

pub fn stamp(at: &Option<i64>) -> String {
    match at {
        Some(value) if *value >= 1 => stamp_at(at),
        _ => "—".to_owned(),
    }
}

pub fn job_title(job: &Job) -> String {
    job.issue.trim().to_owned()
}

pub fn job_row(job: &Job) -> Row {
    Row {
        id: job.id.clone(),
        title: job_title(job),
        sub: join_bits(&[&job.site, &job.technician]),
        tag: job.status.clone(),
    }
}

pub fn exception_title(exc: &Exception) -> String {
    exc.title.trim().to_owned()
}

pub fn exception_row(exc: &Exception) -> Row {
    Row {
        id: exc.id.clone(),
        title: exception_title(exc),
        sub: join_bits(&[&exc.issue, &exc.area, &exc.status]),
        tag: exc.priority.clone(),
    }
}

fn join_bits(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<&str>>()
        .join(" · ")
}

pub fn job_rows(page: &JobPage) -> Vec<Row> {
    page.items.iter().map(job_row).collect()
}

pub fn exception_rows(page: &ExceptionPage) -> Vec<Row> {
    page.items.iter().map(exception_row).collect()
}

pub fn support_title(support: &Support) -> String {
    support.title.trim().to_owned()
}

pub fn support_managed_text(managed: bool) -> &'static str {
    if managed {
        "This case is managed in Field Service. Continue its service order to change its state."
    } else {
        "Support case readback. Continue in the Support workspace to manage this case."
    }
}

pub fn actions_for(job: &Job) -> Vec<DispatchAction> {
    let mut out = Vec::new();
    if DispatchAction::Schedule.allows(&job.status) {
        out.push(DispatchAction::Schedule);
    }
    if DispatchAction::Dispatch.allows(&job.status) {
        out.push(DispatchAction::Dispatch);
    }
    if DispatchAction::Start.allows(&job.status) {
        out.push(DispatchAction::Start);
    }
    out
}

pub fn queue_counts(page: &JobPage) -> (usize, usize, usize) {
    let mut open = 0;
    let mut scheduled = 0;
    let mut dispatched = 0;
    for job in &page.items {
        match job.status.as_str() {
            "open" => open += 1,
            "scheduled" => scheduled += 1,
            "dispatched" => dispatched += 1,
            _ => {}
        }
    }
    (open, scheduled, dispatched)
}

pub fn queue_label(status: &str) -> &'static str {
    match status {
        "open" => "open",
        "scheduled" => "scheduled",
        "dispatched" => "dispatched",
        _ => "other",
    }
}

pub fn filter_jobs(page: &JobPage, queue: &str, query: &str) -> Vec<Job> {
    let needle = query.trim().to_lowercase();
    page.items
        .iter()
        .filter(|job| queue == "all" || queue_label(&job.status) == queue)
        .filter(|job| {
            needle.is_empty()
                || job_title(job).to_lowercase().contains(&needle)
                || job.site.to_lowercase().contains(&needle)
                || job.technician.to_lowercase().contains(&needle)
                || job.status.to_lowercase().contains(&needle)
        })
        .cloned()
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisitDraft {
    pub id: String,
    pub action: DispatchAction,
    pub expected_version: i64,
    pub technician_id: Option<String>,
    pub scheduled_at: Option<i64>,
    pub reason: String,
    pub key: String,
}

pub fn draft_ok(action: DispatchAction, technician: &str, at_text: &str, reason: &str) -> bool {
    let reason_len = reason.trim().chars().count();
    if !(3..=3000).contains(&reason_len) {
        return false;
    }
    if action.needs_schedule() {
        !technician.trim().is_empty() && epoch_at(at_text).is_some_and(|at| at >= 1)
    } else {
        true
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompleteDraft {
    pub id: String,
    pub expected_version: i64,
    pub labor_minutes: i64,
    pub evidence: String,
    pub customer_confirmation: String,
    pub reason: String,
    pub key: String,
}

pub fn labor_minutes_of(text: &str) -> Option<i64> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let value: i64 = trimmed.parse().ok()?;
    if (0..=9_007_199_254_740_991).contains(&value) {
        Some(value)
    } else {
        None
    }
}

pub fn completion_draft_ok(labor: &str, evidence: &str, confirmation: &str, reason: &str) -> bool {
    labor_minutes_of(labor).is_some()
        && (3..=4000).contains(&evidence.trim().chars().count())
        && (3..=4000).contains(&confirmation.trim().chars().count())
        && (3..=3000).contains(&reason.trim().chars().count())
}

pub fn completion_open(job: &Job) -> bool {
    job.status == "in_visit"
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResumeDraft {
    pub id: String,
    pub expected_version: i64,
    pub reason: String,
    pub key: String,
}

pub fn resume_draft_ok(reason: &str) -> bool {
    (3..=3000).contains(&reason.trim().chars().count())
}

pub fn resume_open(job: &Job) -> bool {
    job.status == "exception"
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisitExceptionDraft {
    pub id: String,
    pub expected_version: i64,
    pub reason: String,
    pub key: String,
}

pub fn visit_exception_draft_ok(reason: &str) -> bool {
    (3..=3000).contains(&reason.trim().chars().count())
}

pub fn visit_exception_open(job: &Job) -> bool {
    matches!(job.status.as_str(), "dispatched" | "in_visit")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillingReleaseDraft {
    pub id: String,
    pub expected_version: i64,
    pub reason: String,
    pub key: String,
}

pub fn billing_release_draft_ok(reason: &str) -> bool {
    (3..=3000).contains(&reason.trim().chars().count())
}

pub fn billing_release_open(job: &Job) -> bool {
    job.status == "completed"
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpareChoice {
    pub warehouse_id: String,
    pub product_id: String,
    pub label: String,
    pub unit: String,
    pub available_milli: i64,
}

pub fn spare_choices(stock: &[Value]) -> Vec<SpareChoice> {
    let mut out = Vec::new();
    for row in stock {
        let Some(warehouse_id) = row.get("warehouse_id").and_then(Value::as_str) else {
            continue;
        };
        let Some(product_id) = row.get("product_id").and_then(Value::as_str) else {
            continue;
        };
        let Some(sku) = row.get("sku").and_then(Value::as_str) else {
            continue;
        };
        let Some(product_name) = row.get("product_name").and_then(Value::as_str) else {
            continue;
        };
        let Some(warehouse_name) = row.get("warehouse_name").and_then(Value::as_str) else {
            continue;
        };
        let Some(unit) = row.get("unit").and_then(Value::as_str) else {
            continue;
        };
        let Some(available_milli) = row.get("available_milli").and_then(Value::as_i64) else {
            continue;
        };
        if warehouse_id.trim().is_empty()
            || product_id.trim().is_empty()
            || available_milli < 1
        {
            continue;
        }
        let label = join_bits(&[product_name, sku, warehouse_name]);
        out.push(SpareChoice {
            warehouse_id: warehouse_id.to_owned(),
            product_id: product_id.to_owned(),
            label,
            unit: unit.to_owned(),
            available_milli,
        });
    }
    out
}

pub fn quantity_milli_of(text: &str) -> Option<i64> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (whole, fraction) = match trimmed.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (trimmed, ""),
    };
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || fraction.len() > 3
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let whole_value: i64 = whole.parse().ok()?;
    let mut scale = 100_i64;
    let mut fraction_value = 0_i64;
    for byte in fraction.bytes() {
        fraction_value += i64::from(byte - b'0') * scale;
        scale /= 10;
    }
    let milli = whole_value.checked_mul(1000)?.checked_add(fraction_value)?;
    if milli < 1 || milli > 9_007_199_254_740_991 {
        return None;
    }
    Some(milli)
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReserveDraft {
    pub id: String,
    pub expected_version: i64,
    pub warehouse_id: String,
    pub product_id: String,
    pub quantity_milli: i64,
    pub expires_at: i64,
    pub reason: String,
    pub key: String,
}

pub fn reserve_draft_ok(
    choice: Option<&SpareChoice>,
    quantity: &str,
    expires: &str,
    reason: &str,
) -> bool {
    let Some(choice) = choice else {
        return false;
    };
    let Some(milli) = quantity_milli_of(quantity) else {
        return false;
    };
    milli <= choice.available_milli
        && epoch_at(expires).is_some_and(|at| at >= 1)
        && (3..=3000).contains(&reason.trim().chars().count())
}

pub fn reserve_open(job: &Job, can_use_parts: bool) -> bool {
    can_use_parts && job.can_work && matches!(job.status.as_str(), "open" | "scheduled")
}

fn intent_key() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(nonce)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExceptionDraft {
    pub id: String,
    pub action: ExceptionAction,
    pub expected_version: i64,
    pub owner_id: Option<String>,
    pub resolution: Option<String>,
    pub priority: Option<String>,
    pub reason: String,
    pub key: String,
}

pub fn exception_actions(status: &str, can_review: bool) -> Vec<ExceptionAction> {
    exception_actions_for(status, can_review, None, None, None)
}

pub fn exception_actions_for(
    status: &str,
    can_review: bool,
    actor_id: Option<&str>,
    owner_id: Option<&str>,
    resolved_by: Option<&str>,
) -> Vec<ExceptionAction> {
    let actor = actor_id.filter(|value| !value.is_empty());
    let owner = owner_id.filter(|value| !value.is_empty());
    let resolver = resolved_by.filter(|value| !value.is_empty());
    if owner.is_some() && actor.is_none() {
        return Vec::new();
    }
    ExceptionAction::ALL
        .iter()
        .copied()
        .filter(|action| {
            if !action.allows(status) {
                return false;
            }
            if action.manages() {
                if !can_review {
                    return false;
                }
                if matches!(action, ExceptionAction::Approve | ExceptionAction::Reject)
                    && !(actor.is_some()
                        && owner.is_some_and(|known| actor != Some(known))
                        && resolver.is_some_and(|known| actor != Some(known)))
                {
                    return false;
                }
                true
            } else if actor.is_some() && owner.is_some() {
                actor == owner
            } else {
                true
            }
        })
        .collect()
}

pub fn exception_draft_ok(
    action: ExceptionAction,
    owner: &str,
    resolution: &str,
    priority: &str,
    reason: &str,
) -> bool {
    if !(3..=4000).contains(&reason.trim().chars().count()) {
        return false;
    }
    if action.needs_owner() {
        let trimmed = owner.trim();
        if trimmed.is_empty() || trimmed.encode_utf16().count() > 180 {
            return false;
        }
    }
    if action.needs_resolution() && !(3..=4000).contains(&resolution.trim().chars().count()) {
        return false;
    }
    if action.needs_priority() && !matches!(priority.trim(), "normal" | "high" | "critical") {
        return false;
    }
    true
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenDraft {
    pub job_id: String,
    pub source_version: i64,
    pub policy_id: String,
    pub policy_version: i64,
    pub title: String,
    pub issue: String,
    pub priority: String,
    pub owner_id: String,
    pub key: String,
}

pub fn open_draft_ok(
    policy_id: &str,
    owner: &str,
    title: &str,
    issue: &str,
    priority: &str,
) -> bool {
    if policy_id.trim().is_empty() {
        return false;
    }
    let owner = owner.trim();
    if owner.is_empty() || owner.encode_utf16().count() > 180 {
        return false;
    }
    (3..=160).contains(&title.trim().chars().count())
        && (3..=4000).contains(&issue.trim().chars().count())
        && matches!(priority.trim(), "normal" | "high" | "critical")
}

pub fn open_replay_held(
    held: Option<&OpenDraft>,
    job_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.job_id == job_id) && error.is_some_and(retryable)
}

pub fn open_receipt_matches(draft: &OpenDraft, exc: &Exception) -> bool {
    exc.id == format!("operations-exception-{}", draft.key.trim())
        && exc.source_id == draft.job_id
        && exc.title == draft.title
        && exc.issue == draft.issue
        && exc.priority == draft.priority
        && exc.status == "open"
        && exc.version == 1
}

pub fn relation_row(rel: &Relation) -> Row {
    Row {
        id: rel.id.clone(),
        title: join_bits(&[
            &rel.source_type,
            &rel.source_id,
            &rel.relation,
            &rel.target_type,
            &rel.target_id,
        ]),
        sub: join_bits(&[&rel.status, &rel.version.to_string()]),
        tag: rel.relation.clone(),
    }
}

pub fn card_owner_label(card: &Card) -> String {
    match &card.owner_name {
        Some(name) if !name.trim().is_empty() => name.trim().to_owned(),
        _ => card.owner_id.clone(),
    }
}

pub fn card_row(card: &Card) -> Row {
    Row {
        id: card.id.clone(),
        title: card.title.trim().to_owned(),
        sub: join_bits(&[&card.source_title, &card_owner_label(card), &card.status]),
        tag: card.status.clone(),
    }
}

pub fn card_actions(card: &Card, can_write: bool, can_review: bool) -> Vec<CardAct> {
    if !can_write || card.status != "open" {
        return Vec::new();
    }
    let mut out = Vec::new();
    if card.owner_eligible {
        out.push(CardAct::Complete);
    }
    if can_review {
        out.push(CardAct::Reassign);
        out.push(CardAct::Cancel);
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkDraft {
    pub source_type: String,
    pub source_id: String,
    pub target_type: String,
    pub target_id: String,
    pub relation: String,
    pub reason: String,
    pub key: String,
}

pub fn link_draft_ok(
    source_type: &str,
    source_id: &str,
    target_type: &str,
    target_id: &str,
    relation: &str,
    reason: &str,
) -> bool {
    let source_type = source_type.trim();
    let target_type = target_type.trim();
    if !matches!(source_type, "field_service_order" | "support_ticket")
        || !matches!(target_type, "field_service_order" | "support_ticket")
        || !(source_type == "field_service_order" || target_type == "field_service_order")
    {
        return false;
    }
    let source_id = source_id.trim();
    let target_id = target_id.trim();
    if source_id.is_empty()
        || target_id.is_empty()
        || (source_type == target_type && source_id == target_id)
    {
        return false;
    }
    matches!(relation.trim(), "related" | "blocks" | "depends_on" | "duplicates")
        && (3..=3000).contains(&reason.trim().chars().count())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnlinkDraft {
    pub id: String,
    pub expected_version: i64,
    pub reason: String,
    pub key: String,
}

pub fn unlink_draft_ok(reason: &str) -> bool {
    (3..=3000).contains(&reason.trim().chars().count())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewCardDraft {
    pub source_id: String,
    pub title: String,
    pub owner_id: String,
    pub due_at: i64,
    pub reason: String,
    pub key: String,
}

pub fn new_card_draft_ok(
    source_id: &str,
    title: &str,
    owner: &str,
    due_text: &str,
    reason: &str,
) -> bool {
    !source_id.trim().is_empty()
        && (3..=160).contains(&title.trim().chars().count())
        && !owner.trim().is_empty()
        && epoch_at(due_text).is_some_and(|at| at >= 1)
        && (3..=3000).contains(&reason.trim().chars().count())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardDraft {
    pub id: String,
    pub action: CardAct,
    pub expected_version: i64,
    pub owner_id: Option<String>,
    pub due_at: Option<i64>,
    pub evidence: Option<String>,
    pub reason: String,
    pub key: String,
}

pub fn card_draft_ok(
    action: CardAct,
    owner: &str,
    due_text: &str,
    evidence: &str,
    reason: &str,
) -> bool {
    if !(3..=3000).contains(&reason.trim().chars().count()) {
        return false;
    }
    if action.needs_evidence()
        && !(3..=4000).contains(&evidence.trim().chars().count())
    {
        return false;
    }
    if action.needs_owner()
        && (owner.trim().is_empty() || !epoch_at(due_text).is_some_and(|at| at >= 1))
    {
        return false;
    }
    true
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

fn month_days(year: i64, month: i64) -> i64 {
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

fn days_from_civil(mut year: i64, month: i64, day: i64) -> i64 {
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

fn digits(text: &str) -> Option<i64> {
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

fn tile<T>(value: View<T>, of: impl Fn(&T) -> usize) -> (String, String) {
    match value {
        View::Wait => ("…".to_owned(), "Loading".to_owned()),
        View::Fail(error) => ("!".to_owned(), error_line(error)),
        View::Ready(page) => (of(page).to_string(), "First page".to_owned()),
    }
}

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "svc-head",
            p { class: "svc-eyebrow", "Service · {slug}" }
            h1 { class: "svc-title", "{title}" }
        }
    }
}

fn fail_block(error: &ServiceError, retry: Callback<()>) -> Element {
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

fn section(title: &str, rows: &[Value], empty: &str) -> Element {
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

fn job_detail(detail: &JobDetail) -> Element {
    let job = &detail.job;
    let billing_rows: Vec<Value> = detail.billing.iter().cloned().collect();
    rsx! {
        div {
            dl { class: "svc-fields",
                div { class: "svc-field", dt { "Issue" } dd { "{job_title(job)}" } }
                div { class: "svc-field", dt { "Site" } dd { "{job.site}" } }
                div { class: "svc-field", dt { "Status" } dd { "{job.status}" } }
                div { class: "svc-field", dt { "Technician" } dd { "{job.technician}" } }
                div { class: "svc-field", dt { "Scheduled" } dd { "{stamp(&job.scheduled_at)}" } }
                div { class: "svc-field", dt { "Version" } dd { "{job.version}" } }
                div { class: "svc-field", dt { "Exception" } dd { "{job.exception_reason}" } }
                div { class: "svc-field", dt { "Visit files" } dd { if detail.can_edit_visit_files { "Editable" } else { "Not editable" } } }
            }
            {section("Parts", &detail.parts, "No parts recorded yet.")}
            {section("Consumptions", &detail.consumptions, "No consumptions recorded yet.")}
            {section("History", &detail.history, "No history recorded yet.")}
            {section("Spare stock", &detail.stock, "No spare stock listed.")}
            {section("Lots and serials", &detail.lots, "No lots listed.")}
            {section("Billing", &billing_rows, "No billing record yet.")}
        }
    }
}

pub struct DispatchHandlers {
    pub pick: Callback<DispatchAction>,
    pub tech: Callback<String>,
    pub at: Callback<String>,
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub retry_roster: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn dispatch_view(
    job: &Job,
    roster: View<DispatchRoster>,
    tech: &str,
    at: &str,
    reason: &str,
    action: DispatchAction,
    saving: bool,
    saved: Option<&Job>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: DispatchHandlers,
) -> Element {
    let actions = actions_for(job);
    let ready_ok = draft_ok(action, tech, at, reason);
    let tech_label = if job.technician.is_empty() {
        "—"
    } else {
        job.technician.as_str()
    };
    rsx! {
        section { class: "svc-card", aria_label: "Dispatch",
            h2 { class: "svc-h2", "Dispatch" }
            if let Some(done) = saved {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "{done.status} · version {done.version}. Refresh to reload parts, history and billing." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh job" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            match roster {
                View::Wait => rsx! { p { class: "svc-muted", "Loading technicians…" } },
                View::Fail(roster_error) => fail_block(roster_error, h.retry_roster),
                View::Ready(roster) => {
                    if !roster.can_write {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "You do not have write access in this workspace, so this job cannot be dispatched here. You can still view the job." }
                            }
                        }
                    } else if saved.is_none() && !job.can_work {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "Your selected role cannot work on this job, so this job cannot be dispatched here. You can still view the job." }
                            }
                        }
                    } else if actions.is_empty() {
                        rsx! { p { class: "svc-muted", "No dispatch actions are available while this job is {job.status}." } }
                    } else {
                        rsx! {
                            div { class: "svc-chips", role: "group", aria_label: "Dispatch action",
                                for act in actions.clone() {
                                    button {
                                        key: "{act.wire()}",
                                        class: if act == action { "svc-chip svc-chip-on" } else { "svc-chip" },
                                        aria_pressed: if act == action { "true" } else { "false" },
                                        disabled: saving,
                                        onclick: move |_| h.pick.call(act),
                                        "{act.label()}"
                                    }
                                }
                            }
                            if action.needs_schedule() {
                                div { class: "svc-form",
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-technician", "Technician" }
                                        select {
                                            id: "svc-technician",
                                            class: "svc-input",
                                            value: "{tech}",
                                            disabled: saving,
                                            onchange: move |event| h.tech.call(event.value()),
                                            option { value: "", "Choose technician" }
                                            if !job.technician.is_empty() && !roster.people.iter().any(|p| p.id == job.technician) {
                                                option { value: "{job.technician}", "{job.technician} (current technician)" }
                                            }
                                            for person in roster.people.clone() {
                                                option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                                            }
                                        }
                                    }
                                    div { class: "svc-filter",
                                        label { class: "svc-label", r#for: "svc-at", "Scheduled at (UTC)" }
                                        input {
                                            id: "svc-at",
                                            class: "svc-input",
                                            r#type: "datetime-local",
                                            value: "{at}",
                                            disabled: saving,
                                            oninput: move |event| h.at.call(event.value()),
                                        }
                                    }
                                    if roster.people.is_empty() && job.technician.is_empty() {
                                        p { class: "svc-muted", "No eligible technicians are listed for this workspace." }
                                    }
                                }
                            }
                            if !action.needs_schedule() {
                                p { class: "svc-muted", "Technician: {tech_label}" }
                            }
                            div { class: "svc-form",
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-reason", "Reason" }
                                    input {
                                        id: "svc-reason",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "Why is this change being made?",
                                        value: "{reason}",
                                        disabled: saving,
                                        oninput: move |event| h.reason.call(event.value()),
                                    }
                                }
                            }
                            div { class: "svc-actions",
                                button {
                                    class: "svc-btn",
                                    disabled: saving || !ready_ok,
                                    onclick: move |_| h.submit.call(()),
                                    if saving { "Saving…" } else { "{action.label()}" }
                                }
                                if saving {
                                    span { class: "svc-muted", role: "status", "Saving…" }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(error) = error {
                if matches!(error, ServiceError::Conflict(_)) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh job" }
                    }
                } else {
                    {fail_block(error, h.retry)}
                }
            }
        }
    }
}

pub struct CompletionHandlers {
    pub labor: Callback<String>,
    pub evidence: Callback<String>,
    pub confirmation: Callback<String>,
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub retry_roster: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn completion_view(
    job: &Job,
    roster: View<DispatchRoster>,
    labor: &str,
    evidence: &str,
    confirmation: &str,
    reason: &str,
    saving: bool,
    saved: Option<&Job>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: CompletionHandlers,
) -> Element {
    let ready_ok = completion_draft_ok(labor, evidence, confirmation, reason);
    rsx! {
        section { class: "svc-card", aria_label: "Complete visit",
            h2 { class: "svc-h2", "Complete visit" }
            if let Some(done) = saved {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "{done.status} · version {done.version}. Refresh to reload parts, history and billing." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh job" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            match roster {
                View::Wait => rsx! { p { class: "svc-muted", "Loading technicians…" } },
                View::Fail(roster_error) => fail_block(roster_error, h.retry_roster),
                View::Ready(roster) => {
                    if !roster.can_write {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "You do not have write access in this workspace, so this visit cannot be completed here. You can still view the job." }
                            }
                        }
                    } else if saved.is_none() && !job.can_work {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "Your selected role cannot work on this job, so this visit cannot be completed here. You can still view the job." }
                            }
                        }
                    } else if saved.is_some() {
                        rsx! { p { class: "svc-muted", "This visit has been completed. Refresh to reload parts, history and billing." } }
                    } else if !completion_open(job) {
                        rsx! { p { class: "svc-muted", "Completion is available while this visit is in progress." } }
                    } else {
                        rsx! {
                            div { class: "svc-form",
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-labor", "Labor minutes" }
                                    input {
                                        id: "svc-labor",
                                        class: "svc-input",
                                        r#type: "number",
                                        min: "0",
                                        step: "1",
                                        inputmode: "numeric",
                                        placeholder: "0",
                                        value: "{labor}",
                                        disabled: saving,
                                        oninput: move |event| h.labor.call(event.value()),
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-evidence", "Evidence" }
                                    input {
                                        id: "svc-evidence",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "What evidence was captured?",
                                        value: "{evidence}",
                                        disabled: saving,
                                        oninput: move |event| h.evidence.call(event.value()),
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-confirmation", "Customer confirmation" }
                                    input {
                                        id: "svc-confirmation",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "Who confirmed, and how?",
                                        value: "{confirmation}",
                                        disabled: saving,
                                        oninput: move |event| h.confirmation.call(event.value()),
                                    }
                                }
                            }
                            div { class: "svc-form",
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-complete-reason", "Reason" }
                                    input {
                                        id: "svc-complete-reason",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "Why is this visit being completed?",
                                        value: "{reason}",
                                        disabled: saving,
                                        oninput: move |event| h.reason.call(event.value()),
                                    }
                                }
                            }
                            div { class: "svc-actions",
                                button {
                                    class: "svc-btn",
                                    disabled: saving || !ready_ok,
                                    onclick: move |_| h.submit.call(()),
                                    if saving { "Saving…" } else { "Complete visit" }
                                }
                                if saving {
                                    span { class: "svc-muted", role: "status", "Saving…" }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(error) = error {
                if matches!(error, ServiceError::Conflict(_)) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh job" }
                    }
                } else {
                    {fail_block(error, h.retry)}
                }
            }
        }
    }
}

pub struct ResumeHandlers {
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub retry_roster: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn resume_view(
    job: &Job,
    roster: View<DispatchRoster>,
    reason: &str,
    saving: bool,
    saved: Option<&Job>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: ResumeHandlers,
) -> Element {
    let ready_ok = resume_draft_ok(reason);
    let exception_reason = job.exception_reason.trim().to_owned();
    rsx! {
        section { class: "svc-card", aria_label: "Resume visit",
            h2 { class: "svc-h2", "Resume visit" }
            if let Some(done) = saved {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "{done.status} · version {done.version}. Refresh to reload parts, history and billing." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh job" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            match roster {
                View::Wait => rsx! { p { class: "svc-muted", "Loading technicians…" } },
                View::Fail(roster_error) => fail_block(roster_error, h.retry_roster),
                View::Ready(roster) => {
                    if !roster.can_write {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "You do not have write access in this workspace, so this visit cannot be resumed here. You can still view the job." }
                            }
                        }
                    } else if saved.is_none() && !job.can_work {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "Your selected role cannot work on this job, so this visit cannot be resumed here. You can still view the job." }
                            }
                        }
                    } else if saved.is_some() {
                        rsx! { p { class: "svc-muted", "This visit has been resumed. Refresh to reload parts, history and billing." } }
                    } else if !resume_open(job) {
                        rsx! { p { class: "svc-muted", "Resume is available while this job is in exception." } }
                    } else {
                        rsx! {
                            if !exception_reason.is_empty() {
                                p { class: "svc-muted", "Exception: {exception_reason}" }
                            }
                            div { class: "svc-form",
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-resume-reason", "Reason" }
                                    input {
                                        id: "svc-resume-reason",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "Why is this visit being resumed?",
                                        value: "{reason}",
                                        disabled: saving,
                                        oninput: move |event| h.reason.call(event.value()),
                                    }
                                }
                            }
                            div { class: "svc-actions",
                                button {
                                    class: "svc-btn",
                                    disabled: saving || !ready_ok,
                                    onclick: move |_| h.submit.call(()),
                                    if saving { "Saving…" } else { "Resume visit" }
                                }
                                if saving {
                                    span { class: "svc-muted", role: "status", "Saving…" }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(error) = error {
                if matches!(error, ServiceError::Conflict(_)) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh job" }
                    }
                } else {
                    {fail_block(error, h.retry)}
                }
            }
        }
    }
}

pub struct VisitExceptionHandlers {
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub retry_roster: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn visit_exception_view(
    job: &Job,
    roster: View<DispatchRoster>,
    reason: &str,
    saving: bool,
    saved: Option<&Job>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: VisitExceptionHandlers,
) -> Element {
    let ready_ok = visit_exception_draft_ok(reason);
    rsx! {
        section { class: "svc-card", aria_label: "Report visit exception",
            h2 { class: "svc-h2", "Report visit exception" }
            if let Some(done) = saved {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "{done.status} · version {done.version}. Refresh to reload parts, history and billing." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh job" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            match roster {
                View::Wait => rsx! { p { class: "svc-muted", "Loading technicians…" } },
                View::Fail(roster_error) => fail_block(roster_error, h.retry_roster),
                View::Ready(roster) => {
                    if !roster.can_write {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "You do not have write access in this workspace, so this visit cannot be reported as an exception here. You can still view the job." }
                            }
                        }
                    } else if saved.is_none() && !job.can_work {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "Your selected role cannot work on this job, so this visit cannot be reported as an exception here. You can still view the job." }
                            }
                        }
                    } else if saved.is_some() {
                        rsx! { p { class: "svc-muted", "This visit has been reported as an exception. Refresh to reload parts, history and billing." } }
                    } else if !visit_exception_open(job) {
                        rsx! { p { class: "svc-muted", "Reporting an exception is available while a visit is dispatched or in progress." } }
                    } else {
                        rsx! {
                            div { class: "svc-form",
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-visit-exception-reason", "Reason" }
                                    input {
                                        id: "svc-visit-exception-reason",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "What prevents this visit from being completed?",
                                        value: "{reason}",
                                        disabled: saving,
                                        oninput: move |event| h.reason.call(event.value()),
                                    }
                                }
                            }
                            div { class: "svc-actions",
                                button {
                                    class: "svc-btn",
                                    disabled: saving || !ready_ok,
                                    onclick: move |_| h.submit.call(()),
                                    if saving { "Saving…" } else { "Report exception" }
                                }
                                if saving {
                                    span { class: "svc-muted", role: "status", "Saving…" }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(error) = error {
                if matches!(error, ServiceError::Conflict(_)) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh job" }
                    }
                } else {
                    {fail_block(error, h.retry)}
                }
            }
        }
    }
}

pub struct BillingReleaseHandlers {
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub retry_roster: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn billing_release_view(
    job: &Job,
    roster: View<DispatchRoster>,
    reason: &str,
    saving: bool,
    saved: Option<&Job>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: BillingReleaseHandlers,
) -> Element {
    let ready_ok = billing_release_draft_ok(reason);
    rsx! {
        section { class: "svc-card", aria_label: "Release billing",
            h2 { class: "svc-h2", "Release billing" }
            if let Some(done) = saved {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "{done.status} · version {done.version}. Refresh to reload parts, history and billing." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh job" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            match roster {
                View::Wait => rsx! { p { class: "svc-muted", "Loading technicians…" } },
                View::Fail(roster_error) => fail_block(roster_error, h.retry_roster),
                View::Ready(roster) => {
                    if !roster.can_write {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "You do not have write access in this workspace, so billing cannot be released here. You can still view the job." }
                            }
                        }
                    } else if saved.is_none() && !job.can_release_billing {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "Billing release needs an independent reviewer, so billing cannot be released here. You can still view the job." }
                            }
                        }
                    } else if saved.is_some() {
                        rsx! { p { class: "svc-muted", "Billing has been released. Refresh to reload parts, history and billing." } }
                    } else if !billing_release_open(job) {
                        rsx! { p { class: "svc-muted", "Billing release is available once this visit is completed." } }
                    } else {
                        rsx! {
                            div { class: "svc-form",
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-billing-reason", "Reason" }
                                    input {
                                        id: "svc-billing-reason",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "Why is billing being released?",
                                        value: "{reason}",
                                        disabled: saving,
                                        oninput: move |event| h.reason.call(event.value()),
                                    }
                                }
                            }
                            div { class: "svc-actions",
                                button {
                                    class: "svc-btn",
                                    disabled: saving || !ready_ok,
                                    onclick: move |_| h.submit.call(()),
                                    if saving { "Saving…" } else { "Release billing" }
                                }
                                if saving {
                                    span { class: "svc-muted", role: "status", "Saving…" }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(error) = error {
                if matches!(error, ServiceError::Conflict(_)) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh job" }
                    }
                } else {
                    {fail_block(error, h.retry)}
                }
            }
        }
    }
}

pub struct ReserveHandlers {
    pub spare: Callback<String>,
    pub quantity: Callback<String>,
    pub expires: Callback<String>,
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub retry_roster: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn reserve_view(
    job: &Job,
    can_use_parts: bool,
    choices: &[SpareChoice],
    spare_pick: &str,
    quantity: &str,
    expires: &str,
    reason: &str,
    roster: View<DispatchRoster>,
    saving: bool,
    saved: Option<&Reservation>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: ReserveHandlers,
) -> Element {
    let picked = spare_choice_of(choices, spare_pick).or_else(|| choices.first());
    let ready_ok = reserve_draft_ok(picked, quantity, expires, reason);
    rsx! {
        section { class: "svc-card", aria_label: "Reserve spare parts",
            h2 { class: "svc-h2", "Reserve spare parts" }
            if let Some(done) = saved {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "Reservation {done.id} · {milli_label(done.quantity_milli)} reserved. Refresh to reload parts, history and billing." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh job" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            match roster {
                View::Wait => rsx! { p { class: "svc-muted", "Loading technicians…" } },
                View::Fail(roster_error) => fail_block(roster_error, h.retry_roster),
                View::Ready(roster) => {
                    if !roster.can_write {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "You do not have write access in this workspace, so parts cannot be reserved here. You can still view the job." }
                            }
                        }
                    } else if saved.is_none() && !can_use_parts {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "Your selected role cannot use spare parts, so parts cannot be reserved here. You can still view the job." }
                            }
                        }
                    } else if saved.is_none() && !job.can_work {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "Your selected role cannot work on this job, so parts cannot be reserved here. You can still view the job." }
                            }
                        }
                    } else if saved.is_some() {
                        rsx! { p { class: "svc-muted", "Spare parts have been reserved. Refresh to reload parts, history and billing." } }
                    } else if !matches!(job.status.as_str(), "open" | "scheduled") {
                        rsx! { p { class: "svc-muted", "Parts can be reserved while this job is open or scheduled." } }
                    } else if choices.is_empty() {
                        rsx! { p { class: "svc-muted", "No available spare stock. Receive the required parts before reserving them." } }
                    } else {
                        rsx! {
                            div { class: "svc-form",
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-spare", "Spare and warehouse" }
                                    select {
                                        id: "svc-spare",
                                        class: "svc-input",
                                        value: "{spare_pick}",
                                        disabled: saving,
                                        onchange: move |event| h.spare.call(event.value()),
                                        option { value: "", "Choose spare" }
                                        for choice in choices.iter() {
                                            option {
                                                key: "{choice.warehouse_id}:{choice.product_id}",
                                                value: "{choice.warehouse_id}:{choice.product_id}",
                                                "{choice.label} · {milli_label(choice.available_milli)} {choice.unit}"
                                            }
                                        }
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-quantity", if let Some(choice) = picked { "Quantity {choice.unit}" } else { "Quantity" } }
                                    input {
                                        id: "svc-quantity",
                                        class: "svc-input",
                                        r#type: "text",
                                        inputmode: "decimal",
                                        placeholder: if let Some(choice) = picked { "Up to {milli_label(choice.available_milli)} {choice.unit}" } else { "Quantity" },
                                        value: "{quantity}",
                                        disabled: saving,
                                        oninput: move |event| h.quantity.call(event.value()),
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-expires", "Reservation expires (UTC)" }
                                    input {
                                        id: "svc-expires",
                                        class: "svc-input",
                                        r#type: "datetime-local",
                                        value: "{expires}",
                                        disabled: saving,
                                        oninput: move |event| h.expires.call(event.value()),
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-reserve-reason", "Reason" }
                                    input {
                                        id: "svc-reserve-reason",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "Why is this part being reserved?",
                                        value: "{reason}",
                                        disabled: saving,
                                        oninput: move |event| h.reason.call(event.value()),
                                    }
                                }
                            }
                            div { class: "svc-actions",
                                button {
                                    class: "svc-btn",
                                    disabled: saving || !ready_ok,
                                    onclick: move |_| h.submit.call(()),
                                    if saving { "Saving…" } else { "Reserve parts" }
                                }
                                if saving {
                                    span { class: "svc-muted", role: "status", "Saving…" }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(error) = error {
                if matches!(error, ServiceError::Conflict(_)) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh job" }
                    }
                } else {
                    {fail_block(error, h.retry)}
                }
            }
        }
    }
}

fn spare_pick_of(choices: &[SpareChoice], held: &str) -> String {
    if choices
        .iter()
        .any(|choice| format!("{}:{}", choice.warehouse_id, choice.product_id) == held)
    {
        return held.to_owned();
    }
    choices
        .first()
        .map(|choice| format!("{}:{}", choice.warehouse_id, choice.product_id))
        .unwrap_or_default()
}

fn spare_choice_of<'a>(choices: &'a [SpareChoice], pick: &str) -> Option<&'a SpareChoice> {
    choices
        .iter()
        .find(|choice| format!("{}:{}", choice.warehouse_id, choice.product_id) == pick)
}

pub struct OpenHandlers {
    pub policy: Callback<String>,
    pub owner: Callback<String>,
    pub priority: Callback<String>,
    pub title: Callback<String>,
    pub issue: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub retry_context: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn open_view(
    context: View<OpenContext>,
    policy_pick: &str,
    owner_pick: &str,
    priority_pick: &str,
    title: &str,
    issue: &str,
    saving: bool,
    locked: bool,
    saved: Option<&Exception>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: OpenHandlers,
) -> Element {
    let ready_ok = open_draft_ok(policy_pick, owner_pick, title, issue, priority_pick);
    rsx! {
        section { class: "svc-card", aria_label: "Open exception",
            h2 { class: "svc-h2", "Open exception" }
            if let Some(done) = saved {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "{exception_title(done)} · {done.status} · version {done.version}. Refresh to reload the job, or open the exception from the exceptions list." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh job" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            match context {
                View::Wait => rsx! { p { class: "svc-muted", "Loading queue policies…" } },
                View::Fail(context_error) => fail_block(context_error, h.retry_context),
                View::Ready(ctx) => {
                    if !ctx.can_write {
                        rsx! {
                            div { class: "svc-notice",
                                p { class: "svc-notice-title", "View only" }
                                p { class: "svc-muted", "You do not have write access in this workspace, so an exception cannot be opened here. You can still view the job." }
                            }
                        }
                    } else if saved.is_some() {
                        rsx! { p { class: "svc-muted", "This exception has been opened. Refresh to reload the job, or open it from the exceptions list." } }
                    } else if ctx.policies.is_empty() {
                        rsx! { p { class: "svc-muted", "No published queue policy is available for field service orders in this workspace, so an exception cannot be opened here." } }
                    } else {
                        rsx! {
                            div { class: "svc-form",
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-open-policy", "Queue policy" }
                                    select {
                                        id: "svc-open-policy",
                                        class: "svc-input",
                                        value: "{policy_pick}",
                                        disabled: saving || locked,
                                        onchange: move |event| h.policy.call(event.value()),
                                        for policy in ctx.policies.clone() {
                                            option { key: "{policy.id}", value: "{policy.id}", "{join_bits(&[&policy.name, &policy.area])}" }
                                        }
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-open-owner", "Owner" }
                                    select {
                                        id: "svc-open-owner",
                                        class: "svc-input",
                                        value: "{owner_pick}",
                                        disabled: saving || locked,
                                        onchange: move |event| h.owner.call(event.value()),
                                        option { value: "", "Choose person" }
                                        for person in ctx.people.clone() {
                                            option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                                        }
                                    }
                                }
                                if ctx.people.is_empty() {
                                    p { class: "svc-muted", "No eligible people are listed for this workspace." }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-open-priority", "Priority" }
                                    select {
                                        id: "svc-open-priority",
                                        class: "svc-input",
                                        value: "{priority_pick}",
                                        disabled: saving || locked,
                                        onchange: move |event| h.priority.call(event.value()),
                                        for (value, label) in [("normal", "Normal"), ("high", "High"), ("critical", "Critical")] {
                                            option { key: "{value}", value: "{value}", "{label}" }
                                        }
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-open-title", "Title" }
                                    input {
                                        id: "svc-open-title",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "What needs attention?",
                                        value: "{title}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.title.call(event.value()),
                                    }
                                }
                                div { class: "svc-filter",
                                    label { class: "svc-label", r#for: "svc-open-issue", "Issue" }
                                    input {
                                        id: "svc-open-issue",
                                        class: "svc-input",
                                        r#type: "text",
                                        placeholder: "Describe the issue for the owner",
                                        value: "{issue}",
                                        disabled: saving || locked,
                                        oninput: move |event| h.issue.call(event.value()),
                                    }
                                }
                            }
                            div { class: "svc-actions",
                                button {
                                    class: "svc-btn",
                                    disabled: saving || !ready_ok,
                                    onclick: move |_| h.submit.call(()),
                                    if saving { "Saving…" } else if locked { "Try again" } else { "Open exception" }
                                }
                                if saving {
                                    span { class: "svc-muted", role: "status", "Saving…" }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(error) = error {
                if matches!(error, ServiceError::Conflict(_)) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh job" }
                    }
                } else {
                    {fail_block(error, h.retry)}
                }
            }
        }
    }
}

fn source_line(source: &Value, key: &str) -> String {
    match scalar_of(source.get(key)) {
        Some(text) if !text.is_empty() => text,
        _ => "\u{2014}".to_owned(),
    }
}

fn support_detail(detail: &SupportDetail) -> Element {
    let case = &detail.support;
    rsx! {
        div {
            dl { class: "svc-fields",
                div { class: "svc-field", dt { "Title" } dd { "{support_title(case)}" } }
                div { class: "svc-field", dt { "Status" } dd { "{case.status}" } }
                div { class: "svc-field", dt { "Version" } dd { "{case.version}" } }
                div { class: "svc-field", dt { "Source" } dd { "{case.source_kind}" } }
            }
            p {
                class: "svc-muted",
                style: "white-space:pre-wrap;overflow-wrap:anywhere",
                "{case.issue}"
            }
            p { class: "svc-notice", "{support_managed_text(detail.managed_in_field_service)}" }
            {section("History", &detail.history, "No history recorded yet.")}
        }
    }
}

fn exception_detail(detail: &ExceptionDetail) -> Element {
    let exc = &detail.exception;
    let src_kind = source_line(&detail.source, "kind");
    let src_title = source_line(&detail.source, "title");
    let src_status = source_line(&detail.source, "status");
    let src_version = source_line(&detail.source, "version");
    let src_id = source_line(&detail.source, "id");
    let owner = detail
        .owner_id
        .as_deref()
        .filter(|value| !value.is_empty())
        .unwrap_or("\u{2014}");
    rsx! {
        div {
            dl { class: "svc-fields",
                div { class: "svc-field", dt { "Title" } dd { "{exception_title(exc)}" } }
                div { class: "svc-field", dt { "Issue" } dd { "{exc.issue}" } }
                div { class: "svc-field", dt { "Area" } dd { "{exc.area}" } }
                div { class: "svc-field", dt { "Status" } dd { "{exc.status}" } }
                div { class: "svc-field", dt { "Priority" } dd { "{exc.priority}" } }
                div { class: "svc-field", dt { "Source" } dd { "{exc.source_id}" } }
                div { class: "svc-field", dt { "Owner" } dd { "{owner}" } }
                div { class: "svc-field", dt { "Version" } dd { "{exc.version}" } }
                div { class: "svc-field", dt { "Write access" } dd { if detail.can_write { "Allowed" } else { "View only" } } }
                div { class: "svc-field", dt { "Review access" } dd { if detail.can_review { "Allowed" } else { "Not allowed" } } }
            }
            div { class: "svc-section",
                h3 { class: "svc-h3", "Source record" }
                dl { class: "svc-fields",
                    div { class: "svc-field", dt { "Type" } dd { "{src_kind}" } }
                    div { class: "svc-field", dt { "Title" } dd { "{src_title}" } }
                    div { class: "svc-field", dt { "Status" } dd { "{src_status}" } }
                    div { class: "svc-field", dt { "Version" } dd { "{src_version}" } }
                    div { class: "svc-field", dt { "Id" } dd { "{src_id}" } }
                }
            }
            {section("History", &detail.history, "No history recorded yet.")}
        }
    }
}

pub struct ExceptionHandlers {
    pub pick: Callback<ExceptionAction>,
    pub owner: Callback<String>,
    pub resolution: Callback<String>,
    pub priority: Callback<String>,
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub retry_roster: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn exception_action_view(
    shown: &Exception,
    can_write: bool,
    can_review: bool,
    actor_id: Option<&str>,
    owner_id: Option<&str>,
    roster: View<DispatchRoster>,
    owner: &str,
    resolution: &str,
    priority: &str,
    reason: &str,
    action: ExceptionAction,
    saving: bool,
    saved: Option<&Exception>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: ExceptionHandlers,
) -> Element {
    let actions = exception_actions_for(
        &shown.status,
        can_review,
        actor_id,
        owner_id,
        shown.resolved_by.as_deref(),
    );
    let state_count = ExceptionAction::ALL
        .iter()
        .filter(|act| act.allows(&shown.status))
        .count();
    let ready_ok = exception_draft_ok(action, owner, resolution, priority, reason);
    let people: Vec<Person> = match &roster {
        View::Ready(ready) => ready.people.clone(),
        _ => Vec::new(),
    };
    let roster_wait = matches!(&roster, View::Wait);
    let roster_error = match &roster {
        View::Fail(roster_err) => Some((*roster_err).clone()),
        _ => None,
    };
    let current_owner = owner_id.filter(|value| !value.is_empty());
    let owner_missing =
        current_owner.is_some_and(|cur| !people.iter().any(|person| person.id == cur));
    let owner_label = if action == ExceptionAction::Assign {
        "Owner"
    } else {
        "Escalation owner"
    };
    rsx! {
        section { class: "svc-card", aria_label: "Exception actions",
            h2 { class: "svc-h2", "Exception actions" }
            if let Some(done) = saved {
                div { class: "svc-notice", role: "status",
                    p { class: "svc-notice-title", "Saved" }
                    p { class: "svc-muted", "{done.status} · version {done.version}. Refresh to reload history and the source record." }
                    div { class: "svc-actions",
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh exception" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            if !can_write {
                div { class: "svc-notice",
                    p { class: "svc-notice-title", "View only" }
                    p { class: "svc-muted", "You do not have write access in this workspace, so this exception cannot be updated here. You can still view it." }
                }
            } else if actions.is_empty() {
                if state_count > 0 {
                    p { class: "svc-muted", "Your selected role cannot perform the actions available for this exception. The assigned owner or an independent reviewer can." }
                } else {
                    p { class: "svc-muted", "No actions are available while this exception is {shown.status}." }
                }
            } else {
                div { class: "svc-chips", role: "group", aria_label: "Exception action",
                    for act in actions.clone() {
                        button {
                            key: "{act.wire()}",
                            class: if act == action { "svc-chip svc-chip-on" } else { "svc-chip" },
                            aria_pressed: if act == action { "true" } else { "false" },
                            disabled: saving,
                            onclick: move |_| h.pick.call(act),
                            "{act.label()}"
                        }
                    }
                }
                if action.needs_owner() {
                    div { class: "svc-form",
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-exc-owner", "{owner_label}" }
                            select {
                                id: "svc-exc-owner",
                                class: "svc-input",
                                value: "{owner}",
                                disabled: saving,
                                onchange: move |event| h.owner.call(event.value()),
                                option { value: "", "Choose person" }
                                if owner_missing {
                                    option { value: "{current_owner.unwrap_or_default()}", "{current_owner.unwrap_or_default()} (current owner)" }
                                }
                                for person in people.clone() {
                                    option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                                }
                            }
                        }
                    }
                    if roster_wait {
                        p { class: "svc-muted", "Loading people…" }
                    }
                    if let Some(roster_err) = &roster_error {
                        {fail_block(roster_err, h.retry_roster)}
                    }
                    if !roster_wait && roster_error.is_none() && people.is_empty() && !owner_missing {
                        p { class: "svc-muted", "No eligible people are listed for this workspace." }
                    }
                }
                if action.needs_resolution() {
                    div { class: "svc-form",
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-exc-resolution", "Resolution" }
                            input {
                                id: "svc-exc-resolution",
                                class: "svc-input",
                                r#type: "text",
                                placeholder: "How was this resolved?",
                                value: "{resolution}",
                                disabled: saving,
                                oninput: move |event| h.resolution.call(event.value()),
                            }
                        }
                    }
                }
                if action.needs_priority() {
                    div { class: "svc-form",
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-exc-priority", "Priority" }
                            select {
                                id: "svc-exc-priority",
                                class: "svc-input",
                                value: "{priority}",
                                disabled: saving,
                                onchange: move |event| h.priority.call(event.value()),
                                for (value, label) in [("normal", "Normal"), ("high", "High"), ("critical", "Critical")] {
                                    option { key: "{value}", value: "{value}", "{label}" }
                                }
                            }
                        }
                    }
                }
                div { class: "svc-form",
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-exc-reason", "Reason" }
                        input {
                            id: "svc-exc-reason",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Why is this change being made?",
                            value: "{reason}",
                            disabled: saving,
                            oninput: move |event| h.reason.call(event.value()),
                        }
                    }
                }
                div { class: "svc-actions",
                    button {
                        class: "svc-btn",
                        disabled: saving || !ready_ok,
                        onclick: move |_| h.submit.call(()),
                        if saving { "Saving…" } else { "{action.label()}" }
                    }
                    if saving {
                        span { class: "svc-muted", role: "status", "Saving…" }
                    }
                }
            }
            if let Some(error) = error {
                if matches!(error, ServiceError::Conflict(_)) {
                    div { class: "svc-load-error",
                        p { class: "svc-error", role: "alert", "{error_line(error)}" }
                        button { class: "svc-btn svc-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh exception" }
                    }
                } else {
                    {fail_block(error, h.retry)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
fn relation_detail(rel: &Relation) -> Element {
    rsx! {
        dl { class: "svc-fields",
            div { class: "svc-field", dt { "Source" } dd { "{rel.source_type} {rel.source_id}" } }
            div { class: "svc-field", dt { "Relation" } dd { "{rel.relation}" } }
            div { class: "svc-field", dt { "Target" } dd { "{rel.target_type} {rel.target_id}" } }
            div { class: "svc-field", dt { "Status" } dd { "{rel.status}" } }
            div { class: "svc-field", dt { "Version" } dd { "{rel.version}" } }
        }
    }
}

fn card_detail(card: &Card) -> Element {
    rsx! {
        dl { class: "svc-fields",
            div { class: "svc-field", dt { "Title" } dd { "{card.title}" } }
            div { class: "svc-field", dt { "Source" } dd { "{card.source_title} · {card.source_id}" } }
            div { class: "svc-field", dt { "Status" } dd { "{card.status}" } }
            div { class: "svc-field", dt { "Owner" } dd { "{card_owner_label(card)}" } }
            div { class: "svc-field", dt { "Due" } dd { "{stamp(&Some(card.due_at))}" } }
            div { class: "svc-field", dt { "Version" } dd { "{card.version}" } }
            if let Some(evidence) = &card.completion_evidence {
                div { class: "svc-field", dt { "Completion evidence" } dd { "{evidence}" } }
            }
        }
    }
}

fn collab_saved(receipt: &CollabReceipt, refresh: Callback<()>, dismiss: Callback<()>) -> Element {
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

fn collab_error(error: Option<&ServiceError>, retry: Callback<()>, refresh: Callback<()>) -> Element {
    match error {
        None => rsx! {},
        Some(error) if matches!(error, ServiceError::Conflict(_)) => rsx! {
            div { class: "svc-load-error",
                p { class: "svc-error", role: "alert", "{error_line(error)}" }
                button { class: "svc-btn svc-btn-ghost", onclick: move |_| refresh.call(()), "Refresh list" }
            }
        },
        Some(error) => fail_block(error, retry),
    }
}

fn collab_view_only(text: &str) -> Element {
    rsx! {
        div { class: "svc-notice",
            p { class: "svc-notice-title", "View only" }
            p { class: "svc-muted", "{text}" }
        }
    }
}

pub struct LinkHandlers {
    pub source_type: Callback<String>,
    pub source_id: Callback<String>,
    pub target_type: Callback<String>,
    pub target_id: Callback<String>,
    pub relation: Callback<String>,
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn link_view(
    can_write: bool,
    source_type: &str,
    source_id: &str,
    target_type: &str,
    target_id: &str,
    relation: &str,
    reason: &str,
    saving: bool,
    saved: Option<&CollabReceipt>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: LinkHandlers,
) -> Element {
    let ready_ok = link_draft_ok(source_type, source_id, target_type, target_id, relation, reason);
    rsx! {
        section { class: "svc-card", aria_label: "Link records",
            h2 { class: "svc-h2", "Link records" }
            if let Some(done) = saved {
                {collab_saved(done, h.refresh.clone(), h.dismiss.clone())}
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            if !can_write {
                {collab_view_only("You do not have write access in this workspace, so records cannot be linked here. You can still view the collaboration list.")}
            } else if saved.is_some() {
                p { class: "svc-muted", "These records have been linked. Refresh to reload the collaboration list." }
            } else {
                div { class: "svc-form",
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-link-source-type", "Source type" }
                        select {
                            id: "svc-link-source-type",
                            class: "svc-input",
                            value: "{source_type}",
                            disabled: saving,
                            onchange: move |event| h.source_type.call(event.value()),
                            option { value: "field_service_order", "Field Service order" }
                            option { value: "support_ticket", "Support ticket" }
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-link-source-id", "Source id" }
                        input {
                            id: "svc-link-source-id",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Service order or ticket id",
                            value: "{source_id}",
                            disabled: saving,
                            oninput: move |event| h.source_id.call(event.value()),
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-link-target-type", "Target type" }
                        select {
                            id: "svc-link-target-type",
                            class: "svc-input",
                            value: "{target_type}",
                            disabled: saving,
                            onchange: move |event| h.target_type.call(event.value()),
                            option { value: "field_service_order", "Field Service order" }
                            option { value: "support_ticket", "Support ticket" }
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-link-target-id", "Target id" }
                        input {
                            id: "svc-link-target-id",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Service order or ticket id",
                            value: "{target_id}",
                            disabled: saving,
                            oninput: move |event| h.target_id.call(event.value()),
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-link-relation", "Relation" }
                        select {
                            id: "svc-link-relation",
                            class: "svc-input",
                            value: "{relation}",
                            disabled: saving,
                            onchange: move |event| h.relation.call(event.value()),
                            option { value: "related", "Related" }
                            option { value: "blocks", "Blocks" }
                            option { value: "depends_on", "Depends on" }
                            option { value: "duplicates", "Duplicates" }
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-link-reason", "Reason" }
                        input {
                            id: "svc-link-reason",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Why are these records linked?",
                            value: "{reason}",
                            disabled: saving,
                            oninput: move |event| h.reason.call(event.value()),
                        }
                    }
                }
                div { class: "svc-actions",
                    button {
                        class: "svc-btn",
                        disabled: saving || !ready_ok,
                        onclick: move |_| h.submit.call(()),
                        if saving { "Saving…" } else { "Create link" }
                    }
                    if saving {
                        span { class: "svc-muted", role: "status", "Saving…" }
                    }
                }
            }
            {collab_error(error, h.retry, h.refresh)}
        }
    }
}

pub struct UnlinkHandlers {
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub dismiss: Callback<()>,
}

fn unlink_view(
    can_write: bool,
    reason: &str,
    saving: bool,
    saved: Option<&CollabReceipt>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: UnlinkHandlers,
) -> Element {
    let ready_ok = unlink_draft_ok(reason);
    rsx! {
        section { class: "svc-card", aria_label: "Remove link",
            h2 { class: "svc-h2", "Remove link" }
            if let Some(done) = saved {
                {collab_saved(done, h.refresh.clone(), h.dismiss.clone())}
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            if !can_write {
                {collab_view_only("You do not have write access in this workspace, so this link cannot be removed here. You can still view the collaboration list.")}
            } else if saved.is_some() {
                p { class: "svc-muted", "This link has been removed. Refresh to reload the collaboration list." }
            } else {
                div { class: "svc-form",
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-unlink-reason", "Removal reason" }
                        input {
                            id: "svc-unlink-reason",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Why is this link being removed?",
                            value: "{reason}",
                            disabled: saving,
                            oninput: move |event| h.reason.call(event.value()),
                        }
                    }
                }
                div { class: "svc-actions",
                    button {
                        class: "svc-btn",
                        disabled: saving || !ready_ok,
                        onclick: move |_| h.submit.call(()),
                        if saving { "Saving…" } else { "Remove link" }
                    }
                    if saving {
                        span { class: "svc-muted", role: "status", "Saving…" }
                    }
                }
            }
            {collab_error(error, h.retry, h.refresh)}
        }
    }
}

pub struct NewCardHandlers {
    pub source_id: Callback<String>,
    pub title: Callback<String>,
    pub owner: Callback<String>,
    pub due: Callback<String>,
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn new_card_view(
    can_write: bool,
    people: &[Person],
    source_id: &str,
    title: &str,
    owner: &str,
    due: &str,
    reason: &str,
    saving: bool,
    saved: Option<&CollabReceipt>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: NewCardHandlers,
) -> Element {
    let ready_ok = new_card_draft_ok(source_id, title, owner, due, reason);
    rsx! {
        section { class: "svc-card", aria_label: "Create action card",
            h2 { class: "svc-h2", "Create action card" }
            if let Some(done) = saved {
                {collab_saved(done, h.refresh.clone(), h.dismiss.clone())}
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            if !can_write {
                {collab_view_only("You do not have write access in this workspace, so action cards cannot be created here. You can still view the collaboration list.")}
            } else if saved.is_some() {
                p { class: "svc-muted", "This action card has been created. Refresh to reload the collaboration list." }
            } else if people.is_empty() {
                p { class: "svc-muted", "No eligible owners are listed for this workspace, so an action card cannot be created here." }
            } else {
                div { class: "svc-form",
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-card-source", "Service order id" }
                        input {
                            id: "svc-card-source",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Service order id",
                            value: "{source_id}",
                            disabled: saving,
                            oninput: move |event| h.source_id.call(event.value()),
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-card-title", "Title" }
                        input {
                            id: "svc-card-title",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "What must be done?",
                            value: "{title}",
                            disabled: saving,
                            oninput: move |event| h.title.call(event.value()),
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-card-owner", "Owner" }
                        select {
                            id: "svc-card-owner",
                            class: "svc-input",
                            value: "{owner}",
                            disabled: saving,
                            onchange: move |event| h.owner.call(event.value()),
                            option { value: "", "Choose owner" }
                            for person in people.iter().cloned() {
                                option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                            }
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-card-due", "Due (UTC)" }
                        input {
                            id: "svc-card-due",
                            class: "svc-input",
                            r#type: "datetime-local",
                            value: "{due}",
                            disabled: saving,
                            oninput: move |event| h.due.call(event.value()),
                        }
                    }
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-card-reason", "Reason" }
                        input {
                            id: "svc-card-reason",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Why is this action needed?",
                            value: "{reason}",
                            disabled: saving,
                            oninput: move |event| h.reason.call(event.value()),
                        }
                    }
                }
                div { class: "svc-actions",
                    button {
                        class: "svc-btn",
                        disabled: saving || !ready_ok,
                        onclick: move |_| h.submit.call(()),
                        if saving { "Saving…" } else { "Create action card" }
                    }
                    if saving {
                        span { class: "svc-muted", role: "status", "Saving…" }
                    }
                }
            }
            {collab_error(error, h.retry, h.refresh)}
        }
    }
}

pub struct CardHandlers {
    pub pick: Callback<CardAct>,
    pub owner: Callback<String>,
    pub due: Callback<String>,
    pub evidence: Callback<String>,
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub dismiss: Callback<()>,
}

#[allow(clippy::too_many_arguments)]
fn card_action_view(
    card: &Card,
    people: &[Person],
    can_write: bool,
    can_review: bool,
    action: CardAct,
    owner: &str,
    due: &str,
    evidence: &str,
    reason: &str,
    saving: bool,
    saved: Option<&CollabReceipt>,
    error: Option<&ServiceError>,
    key_error: Option<&str>,
    h: CardHandlers,
) -> Element {
    let actions = card_actions(card, can_write, can_review);
    let ready_ok = card_draft_ok(action, owner, due, evidence, reason);
    rsx! {
        section { class: "svc-card", aria_label: "Action card",
            h2 { class: "svc-h2", "Action card" }
            if let Some(done) = saved {
                {collab_saved(done, h.refresh.clone(), h.dismiss.clone())}
            }
            if let Some(key_error) = key_error {
                p { class: "svc-error", role: "alert", "{key_error}" }
            }
            if !can_write {
                {collab_view_only("You do not have write access in this workspace, so this action card cannot be changed here. You can still view the collaboration list.")}
            } else if saved.is_some() {
                p { class: "svc-muted", "This action card has been updated. Refresh to reload the collaboration list." }
            } else if actions.is_empty() {
                p { class: "svc-muted", "No actions are available for this card. Completion needs an eligible owner, and reassignment or cancellation needs a reviewer." }
            } else {
                div { class: "svc-chips", role: "group", aria_label: "Card action",
                    for act in actions.clone() {
                        button {
                            key: "{act.wire()}",
                            class: if act == action { "svc-chip svc-chip-on" } else { "svc-chip" },
                            aria_pressed: if act == action { "true" } else { "false" },
                            disabled: saving,
                            onclick: move |_| h.pick.call(act),
                            "{act.label()}"
                        }
                    }
                }
                if action.needs_owner() {
                    div { class: "svc-form",
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-act-owner", "New owner" }
                            select {
                                id: "svc-act-owner",
                                class: "svc-input",
                                value: "{owner}",
                                disabled: saving,
                                onchange: move |event| h.owner.call(event.value()),
                                option { value: "", "Choose owner" }
                                for person in people.iter().cloned() {
                                    option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                                }
                            }
                        }
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-act-due", "New due (UTC)" }
                            input {
                                id: "svc-act-due",
                                class: "svc-input",
                                r#type: "datetime-local",
                                value: "{due}",
                                disabled: saving,
                                oninput: move |event| h.due.call(event.value()),
                            }
                        }
                    }
                }
                if action.needs_evidence() {
                    div { class: "svc-form",
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-act-evidence", "Completion evidence" }
                            input {
                                id: "svc-act-evidence",
                                class: "svc-input",
                                r#type: "text",
                                placeholder: "What evidence shows this is done?",
                                value: "{evidence}",
                                disabled: saving,
                                oninput: move |event| h.evidence.call(event.value()),
                            }
                        }
                    }
                }
                div { class: "svc-form",
                    div { class: "svc-filter",
                        label { class: "svc-label", r#for: "svc-act-reason", "Reason" }
                        input {
                            id: "svc-act-reason",
                            class: "svc-input",
                            r#type: "text",
                            placeholder: "Why is this change being made?",
                            value: "{reason}",
                            disabled: saving,
                            oninput: move |event| h.reason.call(event.value()),
                        }
                    }
                }
                div { class: "svc-actions",
                    button {
                        class: "svc-btn",
                        disabled: saving || !ready_ok,
                        onclick: move |_| h.submit.call(()),
                        if saving { "Saving…" } else { "{action.label()} card" }
                    }
                    if saving {
                        span { class: "svc-muted", role: "status", "Saving…" }
                    }
                }
            }
            {collab_error(error, h.retry, h.refresh)}
        }
    }
}

pub fn ServiceHome(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let jobs = use_resource(move || {
        let p = first.clone();
        async move { p.list_jobs().await }
    });
    let second = port.clone();
    let exceptions = use_resource(move || {
        let p = second.clone();
        async move { p.list_exceptions().await }
    });
    let got_jobs = jobs.read();
    let (job_value, job_caption) = tile(view((*got_jobs).as_ref()), |page: &JobPage| {
        page.items.len()
    });
    let got_exceptions = exceptions.read();
    let (exc_value, exc_caption) =
        tile(view((*got_exceptions).as_ref()), |page: &ExceptionPage| {
            page.items.len()
        });
    let (open_n, scheduled_n, dispatched_n) = match view((*got_jobs).as_ref()) {
        View::Ready(page) => queue_counts(page),
        View::Fail(_) => (0, 0, 0),
        View::Wait => (0, 0, 0),
    };
    rsx! {
        div { class: "svc-root",
            style { "{CSS}" }
            {head("Service home", &holding_slug)}
            section { class: "svc-tiles", aria_label: "Service summary",
                div { class: "svc-tile",
                    span { class: "svc-tile-label", "Jobs" }
                    span { class: "svc-tile-value", "{job_value}" }
                    span { class: "svc-tile-caption", "{job_caption}" }
                }
                div { class: "svc-tile",
                    span { class: "svc-tile-label", "Exceptions" }
                    span { class: "svc-tile-value", "{exc_value}" }
                    span { class: "svc-tile-caption", "{exc_caption}" }
                }
                div { class: "svc-tile",
                    span { class: "svc-tile-label", "Awaiting scheduling" }
                    span { class: "svc-tile-value", "{open_n}" }
                    span { class: "svc-tile-caption", "Open jobs" }
                }
                div { class: "svc-tile",
                    span { class: "svc-tile-label", "Ready to dispatch" }
                    span { class: "svc-tile-value", "{scheduled_n}" }
                    span { class: "svc-tile-caption", "Scheduled jobs" }
                }
                div { class: "svc-tile",
                    span { class: "svc-tile-label", "Dispatched" }
                    span { class: "svc-tile-value", "{dispatched_n}" }
                    span { class: "svc-tile-caption", "On the way" }
                }
            }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "svc-empty",
            p { class: "svc-empty-title", "{title}" }
            p { class: "svc-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

#[allow(non_snake_case)]
pub fn JobList(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_jobs().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_job_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    let third = port.clone();
    let roster = use_resource(move || {
        let p = third.clone();
        async move { p.dispatch_roster().await }
    });
    let mut queue_pick = use_signal(|| "all".to_owned());
    let mut query = use_signal(String::new);
    let mut tech = use_signal(String::new);
    let mut at_text = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut action_pick = use_signal(|| DispatchAction::Schedule);
    let mut draft = use_signal(|| None::<VisitDraft>);
    let mut visit_key_error = use_signal(|| None::<String>);
    let mut labor_text = use_signal(String::new);
    let mut evidence_text = use_signal(String::new);
    let mut confirmation_text = use_signal(String::new);
    let mut complete_reason = use_signal(String::new);
    let mut complete_draft = use_signal(|| None::<CompleteDraft>);
    let mut complete_key_error = use_signal(|| None::<String>);
    let mut resume_reason = use_signal(String::new);
    let mut resume_draft = use_signal(|| None::<ResumeDraft>);
    let mut resume_key_error = use_signal(|| None::<String>);
    let mut visit_exception_reason = use_signal(String::new);
    let mut visit_exception_draft = use_signal(|| None::<VisitExceptionDraft>);
    let mut visit_exception_key_error = use_signal(|| None::<String>);
    let mut billing_reason = use_signal(String::new);
    let mut billing_draft = use_signal(|| None::<BillingReleaseDraft>);
    let mut billing_key_error = use_signal(|| None::<String>);
    let mut spare_pick = use_signal(String::new);
    let mut quantity_text = use_signal(String::new);
    let mut expires_text = use_signal(String::new);
    let mut reserve_reason = use_signal(String::new);
    let mut reserve_draft = use_signal(|| None::<ReserveDraft>);
    let mut reserve_key_error = use_signal(|| None::<String>);
    let fifth = port.clone();
    let complete = use_resource(move || {
        let p = fifth.clone();
        async move {
            let current = complete_draft.read().clone();
            match current {
                Some(want) => p
                    .complete_visit(
                        &want.id,
                        want.expected_version,
                        want.labor_minutes,
                        &want.evidence,
                        &want.customer_confirmation,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let sixth = port.clone();
    let resume = use_resource(move || {
        let p = sixth.clone();
        async move {
            let current = resume_draft.read().clone();
            match current {
                Some(want) => p
                    .resume_visit(&want.id, want.expected_version, &want.reason, &want.key)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let seventh = port.clone();
    let visit_exception = use_resource(move || {
        let p = seventh.clone();
        async move {
            let current = visit_exception_draft.read().clone();
            match current {
                Some(want) => p
                    .report_visit_exception(
                        &want.id,
                        want.expected_version,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let eighth = port.clone();
    let billing = use_resource(move || {
        let p = eighth.clone();
        async move {
            let current = billing_draft.read().clone();
            match current {
                Some(want) => p
                    .release_billing(&want.id, want.expected_version, &want.reason, &want.key)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let eleventh = port.clone();
    let reserve = use_resource(move || {
        let p = eleventh.clone();
        async move {
            let current = reserve_draft.read().clone();
            match current {
                Some(want) => p
                    .reserve_part(
                        &want.id,
                        want.expected_version,
                        &want.warehouse_id,
                        &want.product_id,
                        want.quantity_milli,
                        want.expires_at,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let fourth = port.clone();
    let visit = use_resource(move || {
        let p = fourth.clone();
        async move {
            let current = draft.read().clone();
            match current {
                Some(want) => p
                    .visit_action(
                        &want.id,
                        want.action,
                        want.expected_version,
                        want.technician_id.as_deref(),
                        want.scheduled_at,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error, total) = match view((*got).as_ref()) {
        View::Ready(page) => (
            filter_jobs(page, &queue_pick.read().clone(), &query.read().clone()),
            None,
            page.items.len(),
        ),
        View::Fail(error) => (Vec::new(), Some(error.clone()), 0),
        View::Wait => (Vec::new(), None, 0),
    };
    let waiting = (*got).is_none();
    let got_billing = billing.read();
    let saved_billing = match view((*got_billing).as_ref()) {
        View::Ready(Some(job)) => Some(job.clone()),
        _ => None,
    };
    let billing_error = match view((*got_billing).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let want = picked.read().clone();
    let got_record = record.read();
    let got_roster = roster.read();
    let got_visit = visit.read();
    let got_complete = complete.read();
    let detail_job = match view((*got_record).as_ref()) {
        View::Ready(Some(detail)) => Some(detail.job.clone()),
        _ => None,
    };
    let saved_job = match view((*got_visit).as_ref()) {
        View::Ready(Some(job)) => Some(job.clone()),
        _ => None,
    };
    let visit_error = match view((*got_visit).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saved_complete = match view((*got_complete).as_ref()) {
        View::Ready(Some(job)) => Some(job.clone()),
        _ => None,
    };
    let complete_error = match view((*got_complete).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let got_resume = resume.read();
    let saved_resume = match view((*got_resume).as_ref()) {
        View::Ready(Some(job)) => Some(job.clone()),
        _ => None,
    };
    let resume_error = match view((*got_resume).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let got_visit_exception = visit_exception.read();
    let saved_visit_exception = match view((*got_visit_exception).as_ref()) {
        View::Ready(Some(job)) => Some(job.clone()),
        _ => None,
    };
    let visit_exception_error = match view((*got_visit_exception).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let got_reserve = reserve.read();
    let saved_reserve = match view((*got_reserve).as_ref()) {
        View::Ready(Some(reservation)) => Some(reservation.clone()),
        _ => None,
    };
    let reserve_error = match view((*got_reserve).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let (can_use_parts_now, spare_choices_now) = match view((*got_record).as_ref()) {
        View::Ready(Some(detail)) => (detail.can_use_parts, spare_choices(&detail.stock)),
        _ => (false, Vec::new()),
    };
    let shown_job = saved_billing
        .clone()
        .or_else(|| saved_resume.clone())
        .or_else(|| saved_visit_exception.clone())
        .or_else(|| saved_complete.clone())
        .or_else(|| saved_job.clone())
        .or_else(|| detail_job.clone());
    let saving = draft.read().is_some() && (*got_visit).is_none();
    let saving_complete = complete_draft.read().is_some() && (*got_complete).is_none();
    let saving_resume = resume_draft.read().is_some() && (*got_resume).is_none();
    let saving_visit_exception =
        visit_exception_draft.read().is_some() && (*got_visit_exception).is_none();
    let saving_billing = billing_draft.read().is_some() && (*got_billing).is_none();
    let saving_reserve = reserve_draft.read().is_some() && (*got_reserve).is_none();
    let show_completion =
        shown_job.as_ref().is_some_and(completion_open) || saved_complete.is_some();
    let show_resume = shown_job.as_ref().is_some_and(resume_open) || saved_resume.is_some();
    let show_visit_exception =
        shown_job.as_ref().is_some_and(visit_exception_open) || saved_visit_exception.is_some();
    let show_billing_release =
        shown_job.as_ref().is_some_and(billing_release_open) || saved_billing.is_some();
    let show_reserve = shown_job
        .as_ref()
        .is_some_and(|job| reserve_open(job, can_use_parts_now))
        || saved_reserve.is_some();
    let visit_key_error_now = visit_key_error.read().clone();
    let complete_key_error_now = complete_key_error.read().clone();
    let resume_key_error_now = resume_key_error.read().clone();
    let visit_exception_key_error_now = visit_exception_key_error.read().clone();
    let billing_key_error_now = billing_key_error.read().clone();
    let reserve_key_error_now = reserve_key_error.read().clone();
    let spare_now = spare_pick_of(&spare_choices_now, &spare_pick.read().clone());
    let quantity_now = quantity_text.read().clone();
    let expires_now = expires_text.read().clone();
    let reserve_reason_now = reserve_reason.read().clone();
    let labor_now = labor_text.read().clone();
    let evidence_now = evidence_text.read().clone();
    let confirmation_now = confirmation_text.read().clone();
    let complete_reason_now = complete_reason.read().clone();
    let resume_reason_now = resume_reason.read().clone();
    let visit_exception_reason_now = visit_exception_reason.read().clone();
    let billing_reason_now = billing_reason.read().clone();
    let (open_n, scheduled_n, dispatched_n, other_n) = {
        let mut counts = (0_usize, 0_usize, 0_usize, 0_usize);
        if let View::Ready(page) = view((*got).as_ref()) {
            let (o, s, d) = queue_counts(page);
            counts = (o, s, d, page.items.len() - o - s - d);
        }
        counts
    };
    let queue_now = queue_pick.read().clone();
    let query_now = query.read().clone();
    let filtered = total > 0 && rows.len() != total;
    let row_list: Vec<Row> = rows.iter().map(job_row).collect();
    let tech_now = {
        let held = tech.read().clone();
        if held.trim().is_empty() {
            shown_job
                .as_ref()
                .map(|job| job.technician.clone())
                .unwrap_or_default()
        } else {
            held
        }
    };
    let at_now = {
        let held = at_text.read().clone();
        if held.trim().is_empty() {
            shown_job
                .as_ref()
                .map(|job| stamp_at(&job.scheduled_at))
                .unwrap_or_default()
        } else {
            held
        }
    };
    let action_now = {
        let held = action_pick.read().clone();
        let allowed = shown_job.as_ref().map(actions_for);
        match allowed {
            Some(list) if list.contains(&held) => held,
            Some(mut list) if !list.is_empty() => list.remove(0),
            _ => held,
        }
    };
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let retry_roster = Callback::new(move |_: ()| {
        let mut r = roster;
        r.restart();
    });
    let retry_visit = Callback::new(move |_: ()| {
        let mut r = visit;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut l = list;
        l.restart();
        draft.set(None);
        visit_key_error.set(None);
        tech.set(String::new());
        at_text.set(String::new());
        reason.set(String::new());
        labor_text.set(String::new());
        evidence_text.set(String::new());
        confirmation_text.set(String::new());
        complete_reason.set(String::new());
        complete_draft.set(None);
        complete_key_error.set(None);
        resume_reason.set(String::new());
        resume_draft.set(None);
        resume_key_error.set(None);
        visit_exception_reason.set(String::new());
        visit_exception_draft.set(None);
        visit_exception_key_error.set(None);
        billing_reason.set(String::new());
        billing_draft.set(None);
        billing_key_error.set(None);
        spare_pick.set(String::new());
        quantity_text.set(String::new());
        expires_text.set(String::new());
        reserve_reason.set(String::new());
        reserve_draft.set(None);
        reserve_key_error.set(None);
    });
    let handlers = DispatchHandlers {
        pick: Callback::new(move |act: DispatchAction| action_pick.set(act)),
        tech: Callback::new(move |value: String| tech.set(value)),
        at: Callback::new(move |value: String| at_text.set(value)),
        reason: Callback::new(move |value: String| reason.set(value)),
        submit: {
            let job_for_submit = shown_job.clone();
            let tech_for_submit = tech_now.clone();
            let at_for_submit = at_now.clone();
            Callback::new(move |_: ()| {
                let Some(job) = job_for_submit.clone() else {
                    return;
                };
                let text = reason.read().clone();
                if !draft_ok(action_now, &tech_for_submit, &at_for_submit, &text) {
                    return;
                }
                let Some(key) = intent_key() else {
                    visit_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                visit_key_error.set(None);
                draft.set(Some(VisitDraft {
                    id: job.id.clone(),
                    action: action_now,
                    expected_version: job.version,
                    technician_id: if action_now.needs_schedule() {
                        Some(tech_for_submit.trim().to_owned())
                    } else {
                        None
                    },
                    scheduled_at: if action_now.needs_schedule() {
                        epoch_at(&at_for_submit)
                    } else {
                        None
                    },
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_visit,
        retry_roster,
        dismiss: Callback::new(move |_: ()| {
            draft.set(None);
            visit_key_error.set(None);
        }),
    };
    let retry_complete = Callback::new(move |_: ()| {
        let mut r = complete;
        r.restart();
    });
    let completion_handlers = CompletionHandlers {
        labor: Callback::new(move |value: String| labor_text.set(value)),
        evidence: Callback::new(move |value: String| evidence_text.set(value)),
        confirmation: Callback::new(move |value: String| confirmation_text.set(value)),
        reason: Callback::new(move |value: String| complete_reason.set(value)),
        submit: {
            let job_for_submit = shown_job.clone();
            Callback::new(move |_: ()| {
                let Some(job) = job_for_submit.clone() else {
                    return;
                };
                let labor = labor_text.read().clone();
                let evidence = evidence_text.read().clone();
                let confirmation = confirmation_text.read().clone();
                let text = complete_reason.read().clone();
                if !completion_draft_ok(&labor, &evidence, &confirmation, &text) {
                    return;
                }
                let Some(minutes) = labor_minutes_of(&labor) else {
                    return;
                };
                let Some(key) = intent_key() else {
                    complete_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                complete_key_error.set(None);
                complete_draft.set(Some(CompleteDraft {
                    id: job.id.clone(),
                    expected_version: job.version,
                    labor_minutes: minutes,
                    evidence: evidence.trim().to_owned(),
                    customer_confirmation: confirmation.trim().to_owned(),
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_complete,
        retry_roster,
        dismiss: Callback::new(move |_: ()| {
            complete_draft.set(None);
            complete_key_error.set(None);
        }),
    };
    let retry_resume = Callback::new(move |_: ()| {
        let mut r = resume;
        r.restart();
    });
    let resume_handlers = ResumeHandlers {
        reason: Callback::new(move |value: String| resume_reason.set(value)),
        submit: {
            let job_for_submit = shown_job.clone();
            Callback::new(move |_: ()| {
                let Some(job) = job_for_submit.clone() else {
                    return;
                };
                if !resume_open(&job) {
                    return;
                }
                let text = resume_reason.read().clone();
                if !resume_draft_ok(&text) {
                    return;
                }
                let Some(key) = intent_key() else {
                    resume_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                resume_key_error.set(None);
                resume_draft.set(Some(ResumeDraft {
                    id: job.id.clone(),
                    expected_version: job.version,
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_resume,
        retry_roster,
        dismiss: Callback::new(move |_: ()| {
            resume_draft.set(None);
            resume_key_error.set(None);
        }),
    };
    let retry_visit_exception = Callback::new(move |_: ()| {
        let mut r = visit_exception;
        r.restart();
    });
    let visit_exception_handlers = VisitExceptionHandlers {
        reason: Callback::new(move |value: String| visit_exception_reason.set(value)),
        submit: {
            let job_for_submit = shown_job.clone();
            Callback::new(move |_: ()| {
                let Some(job) = job_for_submit.clone() else {
                    return;
                };
                if !visit_exception_open(&job) {
                    return;
                }
                let text = visit_exception_reason.read().clone();
                if !visit_exception_draft_ok(&text) {
                    return;
                }
                let Some(key) = intent_key() else {
                    visit_exception_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                visit_exception_key_error.set(None);
                visit_exception_draft.set(Some(VisitExceptionDraft {
                    id: job.id.clone(),
                    expected_version: job.version,
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_visit_exception,
        retry_roster,
        dismiss: Callback::new(move |_: ()| {
            visit_exception_draft.set(None);
            visit_exception_key_error.set(None);
        }),
    };
    let retry_billing = Callback::new(move |_: ()| {
        let mut r = billing;
        r.restart();
    });
    let billing_handlers = BillingReleaseHandlers {
        reason: Callback::new(move |value: String| billing_reason.set(value)),
        submit: {
            let job_for_submit = shown_job.clone();
            Callback::new(move |_: ()| {
                let Some(job) = job_for_submit.clone() else {
                    return;
                };
                if !billing_release_open(&job) || !job.can_release_billing {
                    return;
                }
                let text = billing_reason.read().clone();
                if !billing_release_draft_ok(&text) {
                    return;
                }
                let Some(key) = intent_key() else {
                    billing_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                billing_key_error.set(None);
                billing_draft.set(Some(BillingReleaseDraft {
                    id: job.id.clone(),
                    expected_version: job.version,
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_billing,
        retry_roster,
        dismiss: Callback::new(move |_: ()| {
            billing_draft.set(None);
            billing_key_error.set(None);
        }),
    };
    let retry_reserve = Callback::new(move |_: ()| {
        let mut r = reserve;
        r.restart();
    });
    let reserve_handlers = ReserveHandlers {
        spare: Callback::new(move |value: String| spare_pick.set(value)),
        quantity: Callback::new(move |value: String| quantity_text.set(value)),
        expires: Callback::new(move |value: String| expires_text.set(value)),
        reason: Callback::new(move |value: String| reserve_reason.set(value)),
        submit: {
            let job_for_submit = shown_job.clone();
            let choices_for_submit = spare_choices_now.clone();
            let spare_for_submit = spare_now.clone();
            Callback::new(move |_: ()| {
                let Some(job) = job_for_submit.clone() else {
                    return;
                };
                if !reserve_open(&job, can_use_parts_now) {
                    return;
                }
                let quantity = quantity_text.read().clone();
                let expires = expires_text.read().clone();
                let text = reserve_reason.read().clone();
                let choice = spare_choice_of(&choices_for_submit, &spare_for_submit)
                    .cloned()
                    .or_else(|| choices_for_submit.first().cloned());
                if !reserve_draft_ok(choice.as_ref(), &quantity, &expires, &text) {
                    return;
                }
                let Some(choice) = choice else {
                    return;
                };
                let Some(milli) = quantity_milli_of(&quantity) else {
                    return;
                };
                let Some(at) = epoch_at(&expires) else {
                    return;
                };
                let Some(key) = intent_key() else {
                    reserve_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                reserve_key_error.set(None);
                reserve_draft.set(Some(ReserveDraft {
                    id: job.id.clone(),
                    expected_version: job.version,
                    warehouse_id: choice.warehouse_id.clone(),
                    product_id: choice.product_id.clone(),
                    quantity_milli: milli,
                    expires_at: at,
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_reserve,
        retry_roster,
        dismiss: Callback::new(move |_: ()| {
            reserve_draft.set(None);
            reserve_key_error.set(None);
        }),
    };
    let clear_filters = Callback::new(move |_: ()| {
        queue_pick.set("all".to_owned());
        query.set(String::new());
    });
    rsx! {
        div { class: "svc-root",
            style { "{CSS}" }
            {head("Jobs", &holding_slug)}
            section { class: "svc-card", aria_label: "Jobs",
                h2 { class: "svc-h2", "Jobs" }
                if waiting {
                    p { class: "svc-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && total > 0 {
                    div { class: "svc-filters", role: "search",
                        div { class: "svc-filter",
                            label { class: "svc-label", r#for: "svc-search", "Search jobs" }
                            input {
                                id: "svc-search",
                                class: "svc-input",
                                r#type: "search",
                                placeholder: "Issue, site, technician or status",
                                value: "{query_now}",
                                oninput: move |event| query.set(event.value()),
                                onkeydown: move |event| {
                                    if event.key() == Key::Named(NamedKey::Escape) {
                                        query.set(String::new());
                                    }
                                },
                            }
                        }
                        div { class: "svc-filter",
                            span { class: "svc-label", "Queue" }
                            div { class: "svc-chips", role: "group", aria_label: "Job queue",
                                for (value, label, count) in [("all", "All", total), ("open", "Open", open_n), ("scheduled", "Scheduled", scheduled_n), ("dispatched", "Dispatched", dispatched_n), ("other", "Other", other_n)] {
                                    button {
                                        key: "{value}",
                                        class: if queue_now == value { "svc-chip svc-chip-on" } else { "svc-chip" },
                                        aria_pressed: if queue_now == value { "true" } else { "false" },
                                        onclick: move |_| queue_pick.set(value.to_owned()),
                                        "{label} ({count})"
                                    }
                                }
                            }
                        }
                    }
                    p { class: "svc-muted svc-count", aria_live: "polite", "{rows.len()} of {total} jobs" }
                }
                if !waiting && list_error.is_none() && total == 0 {
                    div { class: "svc-empty",
                        p { class: "svc-empty-title", "No jobs yet" }
                        p { class: "svc-muted", "New jobs will appear here as soon as they arrive." }
                    }
                }
                if !waiting && list_error.is_none() && total > 0 && rows.is_empty() {
                    div { class: "svc-empty",
                        p { class: "svc-empty-title", "No jobs match your search" }
                        p { class: "svc-muted", "Try a different queue or search term." }
                        if filtered {
                            button { class: "svc-btn svc-btn-ghost", onclick: move |_| clear_filters.call(()), "Clear search" }
                        }
                    }
                }
                div { class: "svc-rows",
                    for row in row_list.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "svc-row svc-row-active" } else { "svc-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| {
                                picked.set(Some(row.id.clone()));
                                draft.set(None);
                                visit_key_error.set(None);
                                tech.set(String::new());
                                at_text.set(String::new());
                                reason.set(String::new());
                                labor_text.set(String::new());
                                evidence_text.set(String::new());
                                confirmation_text.set(String::new());
                                complete_reason.set(String::new());
                                complete_draft.set(None);
                                complete_key_error.set(None);
                                resume_reason.set(String::new());
                                resume_draft.set(None);
                                resume_key_error.set(None);
                                visit_exception_reason.set(String::new());
                                visit_exception_draft.set(None);
                                visit_exception_key_error.set(None);
                                billing_reason.set(String::new());
                                billing_draft.set(None);
                                billing_key_error.set(None);
                                spare_pick.set(String::new());
                                quantity_text.set(String::new());
                                expires_text.set(String::new());
                                reserve_reason.set(String::new());
                                reserve_draft.set(None);
                                reserve_key_error.set(None);
                            },
                            span {
                                span { class: "svc-row-title", "{row.title}" }
                                span { class: "svc-row-sub", "{row.sub}" }
                            }
                            span { class: "svc-row-tag", "{row.tag}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "svc-card", aria_label: "Job record",
                    h2 { class: "svc-h2", "Job {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! {
                            div {
                                {job_detail(detail)}
                                if let Some(shown) = &shown_job {
                                    {dispatch_view(shown, view((*got_roster).as_ref()), &tech_now, &at_now, &reason.read().clone(), action_now, saving, saved_job.as_ref(), visit_error.as_ref(), visit_key_error_now.as_deref(), handlers)}
                                }
                                if show_completion {
                                    if let Some(shown) = &shown_job {
                                        {completion_view(shown, view((*got_roster).as_ref()), &labor_now, &evidence_now, &confirmation_now, &complete_reason_now, saving_complete, saved_complete.as_ref(), complete_error.as_ref(), complete_key_error_now.as_deref(), completion_handlers)}
                                    }
                                }
                                if show_visit_exception {
                                    if let Some(shown) = &shown_job {
                                        {visit_exception_view(shown, view((*got_roster).as_ref()), &visit_exception_reason_now, saving_visit_exception, saved_visit_exception.as_ref(), visit_exception_error.as_ref(), visit_exception_key_error_now.as_deref(), visit_exception_handlers)}
                                    }
                                }
                                if show_resume {
                                    if let Some(shown) = &shown_job {
                                        {resume_view(shown, view((*got_roster).as_ref()), &resume_reason_now, saving_resume, saved_resume.as_ref(), resume_error.as_ref(), resume_key_error_now.as_deref(), resume_handlers)}
                                    }
                                }
                                if show_billing_release {
                                    if let Some(shown) = &shown_job {
                                        {billing_release_view(shown, view((*got_roster).as_ref()), &billing_reason_now, saving_billing, saved_billing.as_ref(), billing_error.as_ref(), billing_key_error_now.as_deref(), billing_handlers)}
                                    }
                                }
                                if show_reserve {
                                    if let Some(shown) = &shown_job {
                                        {reserve_view(shown, can_use_parts_now, &spare_choices_now, &spare_now, &quantity_now, &expires_now, &reserve_reason_now, view((*got_roster).as_ref()), saving_reserve, saved_reserve.as_ref(), reserve_error.as_ref(), reserve_key_error_now.as_deref(), reserve_handlers)}
                                    }
                                }
                            }
                        },
                        View::Ready(None) => not_found("Job not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn JobRecord(port: Arc<dyn ServicePort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_job_detail(&want).await }
    });
    let second = port.clone();
    let roster = use_resource(move || {
        let p = second.clone();
        async move { p.dispatch_roster().await }
    });
    let mut tech = use_signal(String::new);
    let mut at_text = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut action_pick = use_signal(|| DispatchAction::Schedule);
    let mut draft = use_signal(|| None::<VisitDraft>);
    let mut visit_key_error = use_signal(|| None::<String>);
    let mut labor_text = use_signal(String::new);
    let mut evidence_text = use_signal(String::new);
    let mut confirmation_text = use_signal(String::new);
    let mut complete_reason = use_signal(String::new);
    let mut complete_draft = use_signal(|| None::<CompleteDraft>);
    let mut complete_key_error = use_signal(|| None::<String>);
    let mut resume_reason = use_signal(String::new);
    let mut resume_draft = use_signal(|| None::<ResumeDraft>);
    let mut resume_key_error = use_signal(|| None::<String>);
    let mut visit_exception_reason = use_signal(String::new);
    let mut visit_exception_draft = use_signal(|| None::<VisitExceptionDraft>);
    let mut visit_exception_key_error = use_signal(|| None::<String>);
    let mut billing_reason = use_signal(String::new);
    let mut billing_draft = use_signal(|| None::<BillingReleaseDraft>);
    let mut billing_key_error = use_signal(|| None::<String>);
    let mut spare_pick = use_signal(String::new);
    let mut quantity_text = use_signal(String::new);
    let mut expires_text = use_signal(String::new);
    let mut reserve_reason = use_signal(String::new);
    let mut reserve_draft = use_signal(|| None::<ReserveDraft>);
    let mut reserve_key_error = use_signal(|| None::<String>);
    let mut open_policy_pick = use_signal(String::new);
    let mut open_owner_pick = use_signal(String::new);
    let mut open_priority_pick = use_signal(|| "normal".to_owned());
    let mut open_title = use_signal(String::new);
    let mut open_issue = use_signal(String::new);
    let mut open_draft = use_signal(|| None::<OpenDraft>);
    let mut open_key_error = use_signal(|| None::<String>);
    let fifth = port.clone();
    let complete = use_resource(move || {
        let p = fifth.clone();
        async move {
            let current = complete_draft.read().clone();
            match current {
                Some(want) => p
                    .complete_visit(
                        &want.id,
                        want.expected_version,
                        want.labor_minutes,
                        &want.evidence,
                        &want.customer_confirmation,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let sixth = port.clone();
    let resume = use_resource(move || {
        let p = sixth.clone();
        async move {
            let current = resume_draft.read().clone();
            match current {
                Some(want) => p
                    .resume_visit(&want.id, want.expected_version, &want.reason, &want.key)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let seventh = port.clone();
    let visit_exception = use_resource(move || {
        let p = seventh.clone();
        async move {
            let current = visit_exception_draft.read().clone();
            match current {
                Some(want) => p
                    .report_visit_exception(
                        &want.id,
                        want.expected_version,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let third = port.clone();
    let visit = use_resource(move || {
        let p = third.clone();
        async move {
            let current = draft.read().clone();
            match current {
                Some(want) => p
                    .visit_action(
                        &want.id,
                        want.action,
                        want.expected_version,
                        want.technician_id.as_deref(),
                        want.scheduled_at,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let tenth = port.clone();
    let billing = use_resource(move || {
        let p = tenth.clone();
        async move {
            let current = billing_draft.read().clone();
            match current {
                Some(want) => p
                    .release_billing(&want.id, want.expected_version, &want.reason, &want.key)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let eleventh = port.clone();
    let reserve = use_resource(move || {
        let p = eleventh.clone();
        async move {
            let current = reserve_draft.read().clone();
            match current {
                Some(want) => p
                    .reserve_part(
                        &want.id,
                        want.expected_version,
                        &want.warehouse_id,
                        &want.product_id,
                        want.quantity_milli,
                        want.expires_at,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let eighth = port.clone();
    let open_ctx = use_resource(move || {
        let p = eighth.clone();
        async move { p.open_context().await }
    });
    let ninth = port.clone();
    let opened = use_resource(move || {
        let p = ninth.clone();
        async move {
            let current = open_draft.read().clone();
            match current {
                Some(want) => p
                    .open_exception(
                        &want.job_id,
                        want.source_version,
                        &want.policy_id,
                        want.policy_version,
                        &want.title,
                        &want.issue,
                        &want.priority,
                        &want.owner_id,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let got = record.read();
    let got_roster = roster.read();
    let got_visit = visit.read();
    let got_complete = complete.read();
    let got_billing = billing.read();
    let saved_billing = match view((*got_billing).as_ref()) {
        View::Ready(Some(job)) => Some(job.clone()),
        _ => None,
    };
    let billing_error = match view((*got_billing).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let detail_job = match view((*got).as_ref()) {
        View::Ready(Some(detail)) => Some(detail.job.clone()),
        _ => None,
    };
    let saved_job = match view((*got_visit).as_ref()) {
        View::Ready(Some(job)) => Some(job.clone()),
        _ => None,
    };
    let visit_error = match view((*got_visit).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saved_complete = match view((*got_complete).as_ref()) {
        View::Ready(Some(job)) => Some(job.clone()),
        _ => None,
    };
    let complete_error = match view((*got_complete).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let got_resume = resume.read();
    let saved_resume = match view((*got_resume).as_ref()) {
        View::Ready(Some(job)) => Some(job.clone()),
        _ => None,
    };
    let resume_error = match view((*got_resume).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let got_visit_exception = visit_exception.read();
    let saved_visit_exception = match view((*got_visit_exception).as_ref()) {
        View::Ready(Some(job)) => Some(job.clone()),
        _ => None,
    };
    let visit_exception_error = match view((*got_visit_exception).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let shown_job = saved_billing
        .clone()
        .or_else(|| saved_resume.clone())
        .or_else(|| saved_visit_exception.clone())
        .or_else(|| saved_complete.clone())
        .or_else(|| saved_job.clone())
        .or_else(|| detail_job.clone());
    let saving = draft.read().is_some() && (*got_visit).is_none();
    let saving_complete = complete_draft.read().is_some() && (*got_complete).is_none();
    let saving_resume = resume_draft.read().is_some() && (*got_resume).is_none();
    let saving_visit_exception =
        visit_exception_draft.read().is_some() && (*got_visit_exception).is_none();
    let saving_billing = billing_draft.read().is_some() && (*got_billing).is_none();
    let got_reserve = reserve.read();
    let saved_reserve = match view((*got_reserve).as_ref()) {
        View::Ready(Some(reservation)) => Some(reservation.clone()),
        _ => None,
    };
    let reserve_error = match view((*got_reserve).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let (can_use_parts_now, spare_choices_now) = match view((*got).as_ref()) {
        View::Ready(Some(detail)) => (detail.can_use_parts, spare_choices(&detail.stock)),
        _ => (false, Vec::new()),
    };
    let saving_reserve = reserve_draft.read().is_some() && (*got_reserve).is_none();
    let got_open_ctx = open_ctx.read();
    let got_opened = opened.read();
    let open_error = match view((*got_opened).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let open_draft_now = open_draft.read().clone();
    let open_replay_held_now =
        open_replay_held(open_draft_now.as_ref(), &id, open_error.as_ref());
    let saved_open = match view((*got_opened).as_ref()) {
        View::Ready(Some(exc))
            if open_draft_now.as_ref().is_some_and(|draft| {
                draft.job_id.as_str() == id.as_str() && open_receipt_matches(draft, exc)
            }) =>
        {
            Some(exc.clone())
        }
        _ => None,
    };
    let saving_open = open_draft.read().is_some() && (*got_opened).is_none();
    let open_context_now = match view((*got_open_ctx).as_ref()) {
        View::Ready(ctx) => Some(ctx.clone()),
        _ => None,
    };
    let open_policy_now = {
        let held = open_policy_pick.read().clone();
        match &open_context_now {
            Some(ctx) if ctx.policies.iter().any(|p| p.id == held) => held,
            Some(ctx) => ctx
                .policies
                .first()
                .map(|policy| policy.id.clone())
                .unwrap_or_default(),
            None => held,
        }
    };
    let show_completion =
        shown_job.as_ref().is_some_and(completion_open) || saved_complete.is_some();
    let show_resume = shown_job.as_ref().is_some_and(resume_open) || saved_resume.is_some();
    let show_visit_exception =
        shown_job.as_ref().is_some_and(visit_exception_open) || saved_visit_exception.is_some();
    let show_billing_release =
        shown_job.as_ref().is_some_and(billing_release_open) || saved_billing.is_some();
    let show_reserve = shown_job
        .as_ref()
        .is_some_and(|job| reserve_open(job, can_use_parts_now))
        || saved_reserve.is_some();
    let visit_key_error_now = visit_key_error.read().clone();
    let complete_key_error_now = complete_key_error.read().clone();
    let resume_key_error_now = resume_key_error.read().clone();
    let visit_exception_key_error_now = visit_exception_key_error.read().clone();
    let billing_key_error_now = billing_key_error.read().clone();
    let reserve_key_error_now = reserve_key_error.read().clone();
    let spare_now = spare_pick_of(&spare_choices_now, &spare_pick.read().clone());
    let quantity_now = quantity_text.read().clone();
    let expires_now = expires_text.read().clone();
    let reserve_reason_now = reserve_reason.read().clone();
    let labor_now = labor_text.read().clone();
    let evidence_now = evidence_text.read().clone();
    let confirmation_now = confirmation_text.read().clone();
    let complete_reason_now = complete_reason.read().clone();
    let resume_reason_now = resume_reason.read().clone();
    let visit_exception_reason_now = visit_exception_reason.read().clone();
    let billing_reason_now = billing_reason.read().clone();
    let open_owner_now = open_owner_pick.read().clone();
    let open_priority_now = open_priority_pick.read().clone();
    let open_title_now = open_title.read().clone();
    let open_issue_now = open_issue.read().clone();
    let open_key_error_now = open_key_error.read().clone();
    let tech_now = {
        let held = tech.read().clone();
        if held.trim().is_empty() {
            shown_job
                .as_ref()
                .map(|job| job.technician.clone())
                .unwrap_or_default()
        } else {
            held
        }
    };
    let at_now = {
        let held = at_text.read().clone();
        if held.trim().is_empty() {
            shown_job
                .as_ref()
                .map(|job| stamp_at(&job.scheduled_at))
                .unwrap_or_default()
        } else {
            held
        }
    };
    let action_now = {
        let held = action_pick.read().clone();
        let allowed = shown_job.as_ref().map(actions_for);
        match allowed {
            Some(list) if list.contains(&held) => held,
            Some(mut list) if !list.is_empty() => list.remove(0),
            _ => held,
        }
    };
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let retry_roster = Callback::new(move |_: ()| {
        let mut r = roster;
        r.restart();
    });
    let retry_visit = Callback::new(move |_: ()| {
        let mut r = visit;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        draft.set(None);
        visit_key_error.set(None);
        tech.set(String::new());
        at_text.set(String::new());
        reason.set(String::new());
        labor_text.set(String::new());
        evidence_text.set(String::new());
        confirmation_text.set(String::new());
        complete_reason.set(String::new());
        complete_draft.set(None);
        complete_key_error.set(None);
        resume_reason.set(String::new());
        resume_draft.set(None);
        resume_key_error.set(None);
        visit_exception_reason.set(String::new());
        visit_exception_draft.set(None);
        visit_exception_key_error.set(None);
        open_policy_pick.set(String::new());
        open_owner_pick.set(String::new());
        open_priority_pick.set("normal".to_owned());
        open_title.set(String::new());
        open_issue.set(String::new());
        open_draft.set(None);
        open_key_error.set(None);
        billing_reason.set(String::new());
        billing_draft.set(None);
        billing_key_error.set(None);
        spare_pick.set(String::new());
        quantity_text.set(String::new());
        expires_text.set(String::new());
        reserve_reason.set(String::new());
        reserve_draft.set(None);
        reserve_key_error.set(None);
        let mut oc = open_ctx;
        oc.restart();
    });
    let handlers = DispatchHandlers {
        pick: Callback::new(move |act: DispatchAction| action_pick.set(act)),
        tech: Callback::new(move |value: String| tech.set(value)),
        at: Callback::new(move |value: String| at_text.set(value)),
        reason: Callback::new(move |value: String| reason.set(value)),
        submit: {
            let job_for_submit = shown_job.clone();
            let tech_for_submit = tech_now.clone();
            let at_for_submit = at_now.clone();
            Callback::new(move |_: ()| {
                let Some(job) = job_for_submit.clone() else {
                    return;
                };
                let text = reason.read().clone();
                if !draft_ok(action_now, &tech_for_submit, &at_for_submit, &text) {
                    return;
                }
                let Some(key) = intent_key() else {
                    visit_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                visit_key_error.set(None);
                draft.set(Some(VisitDraft {
                    id: job.id.clone(),
                    action: action_now,
                    expected_version: job.version,
                    technician_id: if action_now.needs_schedule() {
                        Some(tech_for_submit.trim().to_owned())
                    } else {
                        None
                    },
                    scheduled_at: if action_now.needs_schedule() {
                        epoch_at(&at_for_submit)
                    } else {
                        None
                    },
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_visit,
        retry_roster,
        dismiss: Callback::new(move |_: ()| {
            draft.set(None);
            visit_key_error.set(None);
        }),
    };
    let retry_complete = Callback::new(move |_: ()| {
        let mut r = complete;
        r.restart();
    });
    let completion_handlers = CompletionHandlers {
        labor: Callback::new(move |value: String| labor_text.set(value)),
        evidence: Callback::new(move |value: String| evidence_text.set(value)),
        confirmation: Callback::new(move |value: String| confirmation_text.set(value)),
        reason: Callback::new(move |value: String| complete_reason.set(value)),
        submit: {
            let job_for_submit = shown_job.clone();
            Callback::new(move |_: ()| {
                let Some(job) = job_for_submit.clone() else {
                    return;
                };
                let labor = labor_text.read().clone();
                let evidence = evidence_text.read().clone();
                let confirmation = confirmation_text.read().clone();
                let text = complete_reason.read().clone();
                if !completion_draft_ok(&labor, &evidence, &confirmation, &text) {
                    return;
                }
                let Some(minutes) = labor_minutes_of(&labor) else {
                    return;
                };
                let Some(key) = intent_key() else {
                    complete_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                complete_key_error.set(None);
                complete_draft.set(Some(CompleteDraft {
                    id: job.id.clone(),
                    expected_version: job.version,
                    labor_minutes: minutes,
                    evidence: evidence.trim().to_owned(),
                    customer_confirmation: confirmation.trim().to_owned(),
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_complete,
        retry_roster,
        dismiss: Callback::new(move |_: ()| {
            complete_draft.set(None);
            complete_key_error.set(None);
        }),
    };
    let retry_resume = Callback::new(move |_: ()| {
        let mut r = resume;
        r.restart();
    });
    let resume_handlers = ResumeHandlers {
        reason: Callback::new(move |value: String| resume_reason.set(value)),
        submit: {
            let job_for_submit = shown_job.clone();
            Callback::new(move |_: ()| {
                let Some(job) = job_for_submit.clone() else {
                    return;
                };
                if !resume_open(&job) {
                    return;
                }
                let text = resume_reason.read().clone();
                if !resume_draft_ok(&text) {
                    return;
                }
                let Some(key) = intent_key() else {
                    resume_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                resume_key_error.set(None);
                resume_draft.set(Some(ResumeDraft {
                    id: job.id.clone(),
                    expected_version: job.version,
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_resume,
        retry_roster,
        dismiss: Callback::new(move |_: ()| {
            resume_draft.set(None);
            resume_key_error.set(None);
        }),
    };
    let retry_visit_exception = Callback::new(move |_: ()| {
        let mut r = visit_exception;
        r.restart();
    });
    let visit_exception_handlers = VisitExceptionHandlers {
        reason: Callback::new(move |value: String| visit_exception_reason.set(value)),
        submit: {
            let job_for_submit = shown_job.clone();
            Callback::new(move |_: ()| {
                let Some(job) = job_for_submit.clone() else {
                    return;
                };
                if !visit_exception_open(&job) {
                    return;
                }
                let text = visit_exception_reason.read().clone();
                if !visit_exception_draft_ok(&text) {
                    return;
                }
                let Some(key) = intent_key() else {
                    visit_exception_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                visit_exception_key_error.set(None);
                visit_exception_draft.set(Some(VisitExceptionDraft {
                    id: job.id.clone(),
                    expected_version: job.version,
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_visit_exception,
        retry_roster,
        dismiss: Callback::new(move |_: ()| {
            visit_exception_draft.set(None);
            visit_exception_key_error.set(None);
        }),
    };
    let retry_billing = Callback::new(move |_: ()| {
        let mut r = billing;
        r.restart();
    });
    let billing_handlers = BillingReleaseHandlers {
        reason: Callback::new(move |value: String| billing_reason.set(value)),
        submit: {
            let job_for_submit = shown_job.clone();
            Callback::new(move |_: ()| {
                let Some(job) = job_for_submit.clone() else {
                    return;
                };
                if !billing_release_open(&job) || !job.can_release_billing {
                    return;
                }
                let text = billing_reason.read().clone();
                if !billing_release_draft_ok(&text) {
                    return;
                }
                let Some(key) = intent_key() else {
                    billing_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                billing_key_error.set(None);
                billing_draft.set(Some(BillingReleaseDraft {
                    id: job.id.clone(),
                    expected_version: job.version,
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_billing,
        retry_roster,
        dismiss: Callback::new(move |_: ()| {
            billing_draft.set(None);
            billing_key_error.set(None);
        }),
    };
    let retry_reserve = Callback::new(move |_: ()| {
        let mut r = reserve;
        r.restart();
    });
    let reserve_handlers = ReserveHandlers {
        spare: Callback::new(move |value: String| spare_pick.set(value)),
        quantity: Callback::new(move |value: String| quantity_text.set(value)),
        expires: Callback::new(move |value: String| expires_text.set(value)),
        reason: Callback::new(move |value: String| reserve_reason.set(value)),
        submit: {
            let job_for_submit = shown_job.clone();
            let choices_for_submit = spare_choices_now.clone();
            let spare_for_submit = spare_now.clone();
            Callback::new(move |_: ()| {
                let Some(job) = job_for_submit.clone() else {
                    return;
                };
                if !reserve_open(&job, can_use_parts_now) {
                    return;
                }
                let quantity = quantity_text.read().clone();
                let expires = expires_text.read().clone();
                let text = reserve_reason.read().clone();
                let choice = spare_choice_of(&choices_for_submit, &spare_for_submit)
                    .cloned()
                    .or_else(|| choices_for_submit.first().cloned());
                if !reserve_draft_ok(choice.as_ref(), &quantity, &expires, &text) {
                    return;
                }
                let Some(choice) = choice else {
                    return;
                };
                let Some(milli) = quantity_milli_of(&quantity) else {
                    return;
                };
                let Some(at) = epoch_at(&expires) else {
                    return;
                };
                let Some(key) = intent_key() else {
                    reserve_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                reserve_key_error.set(None);
                reserve_draft.set(Some(ReserveDraft {
                    id: job.id.clone(),
                    expected_version: job.version,
                    warehouse_id: choice.warehouse_id.clone(),
                    product_id: choice.product_id.clone(),
                    quantity_milli: milli,
                    expires_at: at,
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_reserve,
        retry_roster,
        dismiss: Callback::new(move |_: ()| {
            reserve_draft.set(None);
            reserve_key_error.set(None);
        }),
    };
    let retry_open_ctx = Callback::new(move |_: ()| {
        let mut r = open_ctx;
        r.restart();
    });
    let retry_opened = Callback::new(move |_: ()| {
        let mut r = opened;
        r.restart();
    });
    let open_handlers = OpenHandlers {
        policy: Callback::new(move |value: String| open_policy_pick.set(value)),
        owner: Callback::new(move |value: String| open_owner_pick.set(value)),
        priority: Callback::new(move |value: String| open_priority_pick.set(value)),
        title: Callback::new(move |value: String| open_title.set(value)),
        issue: Callback::new(move |value: String| open_issue.set(value)),
        submit: {
            let job_for_submit = shown_job.clone();
            let policy_for_submit = open_policy_now.clone();
            let ctx_for_submit = open_context_now.clone();
            let replay_for_submit = open_replay_held_now;
            let opened_for_submit = opened;
            Callback::new(move |_: ()| {
                if replay_for_submit {
                    open_key_error.set(None);
                    let mut r = opened_for_submit;
                    r.restart();
                    return;
                }
                let Some(job) = job_for_submit.clone() else {
                    return;
                };
                let Some(ctx) = ctx_for_submit.clone() else {
                    return;
                };
                let Some(policy) = ctx.policies.iter().find(|p| p.id == policy_for_submit) else {
                    return;
                };
                let owner = open_owner_pick.read().clone();
                let priority = open_priority_pick.read().clone();
                let title = open_title.read().clone();
                let issue = open_issue.read().clone();
                if !open_draft_ok(&policy.id, &owner, &title, &issue, &priority) {
                    return;
                }
                let Some(key) = intent_key() else {
                    open_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                open_key_error.set(None);
                open_draft.set(Some(OpenDraft {
                    job_id: job.id.clone(),
                    source_version: job.version,
                    policy_id: policy.id.clone(),
                    policy_version: policy.version,
                    title: title.trim().to_owned(),
                    issue: issue.trim().to_owned(),
                    priority: priority.trim().to_owned(),
                    owner_id: owner.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_opened,
        retry_context: retry_open_ctx,
        dismiss: Callback::new(move |_: ()| {
            open_draft.set(None);
            open_key_error.set(None);
        }),
    };
    rsx! {
        div { class: "svc-root",
            style { "{CSS}" }
            {head("Job", &holding_slug)}
            section { class: "svc-card", aria_label: "Job record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        div {
                            {job_detail(detail)}
                            if let Some(shown) = &shown_job {
                                {dispatch_view(shown, view((*got_roster).as_ref()), &tech_now, &at_now, &reason.read().clone(), action_now, saving, saved_job.as_ref(), visit_error.as_ref(), visit_key_error_now.as_deref(), handlers)}
                            }
                            if show_completion {
                                if let Some(shown) = &shown_job {
                                    {completion_view(shown, view((*got_roster).as_ref()), &labor_now, &evidence_now, &confirmation_now, &complete_reason_now, saving_complete, saved_complete.as_ref(), complete_error.as_ref(), complete_key_error_now.as_deref(), completion_handlers)}
                                }
                            }
                            if show_visit_exception {
                                if let Some(shown) = &shown_job {
                                    {visit_exception_view(shown, view((*got_roster).as_ref()), &visit_exception_reason_now, saving_visit_exception, saved_visit_exception.as_ref(), visit_exception_error.as_ref(), visit_exception_key_error_now.as_deref(), visit_exception_handlers)}
                                }
                            }
                            if show_resume {
                                if let Some(shown) = &shown_job {
                                    {resume_view(shown, view((*got_roster).as_ref()), &resume_reason_now, saving_resume, saved_resume.as_ref(), resume_error.as_ref(), resume_key_error_now.as_deref(), resume_handlers)}
                                }
                            }
                            if show_billing_release {
                                if let Some(shown) = &shown_job {
                                    {billing_release_view(shown, view((*got_roster).as_ref()), &billing_reason_now, saving_billing, saved_billing.as_ref(), billing_error.as_ref(), billing_key_error_now.as_deref(), billing_handlers)}
                                }
                            }
                            if show_reserve {
                                if let Some(shown) = &shown_job {
                                    {reserve_view(shown, can_use_parts_now, &spare_choices_now, &spare_now, &quantity_now, &expires_now, &reserve_reason_now, view((*got_roster).as_ref()), saving_reserve, saved_reserve.as_ref(), reserve_error.as_ref(), reserve_key_error_now.as_deref(), reserve_handlers)}
                                }
                            }
                            {open_view(view((*got_open_ctx).as_ref()), &open_policy_now, &open_owner_now, &open_priority_now, &open_title_now, &open_issue_now, saving_open, open_replay_held_now, saved_open.as_ref(), open_error.as_ref(), open_key_error_now.as_deref(), open_handlers)}
                        }
                    },
                    View::Ready(None) => not_found("Job not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ExceptionList(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_exceptions().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_exception_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    let third = port.clone();
    let roster = use_resource(move || {
        let p = third.clone();
        async move { p.dispatch_roster().await }
    });
    let mut owner_pick = use_signal(String::new);
    let mut resolution = use_signal(String::new);
    let mut priority_pick = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut action_pick = use_signal(|| ExceptionAction::Acknowledge);
    let mut draft = use_signal(|| None::<ExceptionDraft>);
    let mut exc_key_error = use_signal(|| None::<String>);
    let fourth = port.clone();
    let excact = use_resource(move || {
        let p = fourth.clone();
        async move {
            let current = draft.read().clone();
            match current {
                Some(want) => p
                    .exception_action(
                        &want.id,
                        want.action,
                        want.expected_version,
                        want.owner_id.as_deref(),
                        want.resolution.as_deref(),
                        want.priority.as_deref(),
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (exception_rows(page), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let got_record = record.read();
    let got_roster = roster.read();
    let got_act = excact.read();
    let detail_exc = match view((*got_record).as_ref()) {
        View::Ready(Some(detail)) => Some(detail.exception.clone()),
        _ => None,
    };
    let detail_review = match view((*got_record).as_ref()) {
        View::Ready(Some(detail)) => detail.can_review,
        _ => false,
    };
    let detail_actor = match view((*got_record).as_ref()) {
        View::Ready(Some(detail)) => detail.actor_id.clone(),
        _ => None,
    };
    let detail_owner = match view((*got_record).as_ref()) {
        View::Ready(Some(detail)) => detail.owner_id.clone(),
        _ => None,
    };
    let saved_exc = match view((*got_act).as_ref()) {
        View::Ready(Some(exc)) => Some(exc.clone()),
        _ => None,
    };
    let action_error = match view((*got_act).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let shown_exc = saved_exc.clone().or_else(|| detail_exc.clone());
    let saving = draft.read().is_some() && (*got_act).is_none();
    let owner_now = owner_pick.read().clone();
    let priority_now = {
        let held = priority_pick.read().clone();
        if held.trim().is_empty() {
            shown_exc
                .as_ref()
                .map(|exc| {
                    if matches!(exc.priority.as_str(), "normal" | "high" | "critical") {
                        exc.priority.clone()
                    } else {
                        "normal".to_owned()
                    }
                })
                .unwrap_or_else(|| "normal".to_owned())
        } else {
            held
        }
    };
    let action_now = {
        let held = action_pick.read().clone();
        let allowed = shown_exc
            .as_ref()
            .map(|exc| {
                exception_actions_for(
                    &exc.status,
                    detail_review,
                    detail_actor.as_deref(),
                    detail_owner.as_deref(),
                    exc.resolved_by.as_deref(),
                )
            });
        match allowed {
            Some(list) if list.contains(&held) => held,
            Some(mut list) if !list.is_empty() => list.remove(0),
            _ => held,
        }
    };
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let retry_roster = Callback::new(move |_: ()| {
        let mut r = roster;
        r.restart();
    });
    let retry_act = Callback::new(move |_: ()| {
        let mut r = excact;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut l = list;
        l.restart();
        draft.set(None);
        exc_key_error.set(None);
        owner_pick.set(String::new());
        resolution.set(String::new());
        priority_pick.set(String::new());
        reason.set(String::new());
    });
    let exc_key_error_now = exc_key_error.read().clone();
    let handlers = ExceptionHandlers {
        pick: Callback::new(move |act: ExceptionAction| action_pick.set(act)),
        owner: Callback::new(move |value: String| owner_pick.set(value)),
        resolution: Callback::new(move |value: String| resolution.set(value)),
        priority: Callback::new(move |value: String| priority_pick.set(value)),
        reason: Callback::new(move |value: String| reason.set(value)),
        submit: {
            let exc_for_submit = shown_exc.clone();
            let owner_for_submit = owner_now.clone();
            let priority_for_submit = priority_now.clone();
            Callback::new(move |_: ()| {
                let Some(exc) = exc_for_submit.clone() else {
                    return;
                };
                let text = reason.read().clone();
                let res_text = resolution.read().clone();
                if !exception_draft_ok(
                    action_now,
                    &owner_for_submit,
                    &res_text,
                    &priority_for_submit,
                    &text,
                ) {
                    return;
                }
                let Some(key) = intent_key() else {
                    exc_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                exc_key_error.set(None);
                draft.set(Some(ExceptionDraft {
                    id: exc.id.clone(),
                    action: action_now,
                    expected_version: exc.version,
                    owner_id: if action_now.needs_owner() {
                        Some(owner_for_submit.trim().to_owned())
                    } else {
                        None
                    },
                    resolution: if action_now.needs_resolution() {
                        Some(res_text.trim().to_owned())
                    } else {
                        None
                    },
                    priority: if action_now.needs_priority() {
                        Some(priority_for_submit.clone())
                    } else {
                        None
                    },
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_act,
        retry_roster,
        dismiss: Callback::new(move |_: ()| {
            draft.set(None);
            exc_key_error.set(None);
        }),
    };
    rsx! {
        div { class: "svc-root",
            style { "{CSS}" }
            {head("Exceptions", &holding_slug)}
            section { class: "svc-card", aria_label: "Exceptions",
                h2 { class: "svc-h2", "Exceptions" }
                if waiting {
                    p { class: "svc-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "svc-empty",
                        p { class: "svc-empty-title", "No exceptions yet" }
                        p { class: "svc-muted", "New exceptions will appear here as soon as they arrive." }
                    }
                }
                div { class: "svc-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "svc-row svc-row-active" } else { "svc-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| {
                                picked.set(Some(row.id.clone()));
                                draft.set(None);
                                exc_key_error.set(None);
                                owner_pick.set(String::new());
                                resolution.set(String::new());
                                priority_pick.set(String::new());
                                reason.set(String::new());
                            },
                            span {
                                span { class: "svc-row-title", "{row.title}" }
                                span { class: "svc-row-sub", "{row.sub}" }
                            }
                            span { class: "svc-row-tag", "{row.tag}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "svc-card", aria_label: "Exception record",
                    h2 { class: "svc-h2", "Exception {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! {
                            div {
                                {exception_detail(detail)}
                                if let Some(shown) = &shown_exc {
                                    {exception_action_view(shown, detail.can_write, detail.can_review, detail.actor_id.as_deref(), detail.owner_id.as_deref(), view((*got_roster).as_ref()), &owner_now, &resolution.read().clone(), &priority_now, &reason.read().clone(), action_now, saving, saved_exc.as_ref(), action_error.as_ref(), exc_key_error_now.as_deref(), handlers)}
                                }
                            }
                        },
                        View::Ready(None) => not_found("Exception not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ExceptionRecord(port: Arc<dyn ServicePort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_exception_detail(&want).await }
    });
    let second = port.clone();
    let roster = use_resource(move || {
        let p = second.clone();
        async move { p.dispatch_roster().await }
    });
    let mut owner_pick = use_signal(String::new);
    let mut resolution = use_signal(String::new);
    let mut priority_pick = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut action_pick = use_signal(|| ExceptionAction::Acknowledge);
    let mut draft = use_signal(|| None::<ExceptionDraft>);
    let mut exc_key_error = use_signal(|| None::<String>);
    let third = port.clone();
    let excact = use_resource(move || {
        let p = third.clone();
        async move {
            let current = draft.read().clone();
            match current {
                Some(want) => p
                    .exception_action(
                        &want.id,
                        want.action,
                        want.expected_version,
                        want.owner_id.as_deref(),
                        want.resolution.as_deref(),
                        want.priority.as_deref(),
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let got = record.read();
    let got_roster = roster.read();
    let got_act = excact.read();
    let detail_exc = match view((*got).as_ref()) {
        View::Ready(Some(detail)) => Some(detail.exception.clone()),
        _ => None,
    };
    let detail_review = match view((*got).as_ref()) {
        View::Ready(Some(detail)) => detail.can_review,
        _ => false,
    };
    let detail_actor = match view((*got).as_ref()) {
        View::Ready(Some(detail)) => detail.actor_id.clone(),
        _ => None,
    };
    let detail_owner = match view((*got).as_ref()) {
        View::Ready(Some(detail)) => detail.owner_id.clone(),
        _ => None,
    };
    let saved_exc = match view((*got_act).as_ref()) {
        View::Ready(Some(exc)) => Some(exc.clone()),
        _ => None,
    };
    let action_error = match view((*got_act).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let shown_exc = saved_exc.clone().or_else(|| detail_exc.clone());
    let saving = draft.read().is_some() && (*got_act).is_none();
    let owner_now = owner_pick.read().clone();
    let priority_now = {
        let held = priority_pick.read().clone();
        if held.trim().is_empty() {
            shown_exc
                .as_ref()
                .map(|exc| {
                    if matches!(exc.priority.as_str(), "normal" | "high" | "critical") {
                        exc.priority.clone()
                    } else {
                        "normal".to_owned()
                    }
                })
                .unwrap_or_else(|| "normal".to_owned())
        } else {
            held
        }
    };
    let action_now = {
        let held = action_pick.read().clone();
        let allowed = shown_exc
            .as_ref()
            .map(|exc| {
                exception_actions_for(
                    &exc.status,
                    detail_review,
                    detail_actor.as_deref(),
                    detail_owner.as_deref(),
                    exc.resolved_by.as_deref(),
                )
            });
        match allowed {
            Some(list) if list.contains(&held) => held,
            Some(mut list) if !list.is_empty() => list.remove(0),
            _ => held,
        }
    };
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let retry_roster = Callback::new(move |_: ()| {
        let mut r = roster;
        r.restart();
    });
    let retry_act = Callback::new(move |_: ()| {
        let mut r = excact;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        draft.set(None);
        exc_key_error.set(None);
        owner_pick.set(String::new());
        resolution.set(String::new());
        priority_pick.set(String::new());
        reason.set(String::new());
    });
    let exc_key_error_now = exc_key_error.read().clone();
    let handlers = ExceptionHandlers {
        pick: Callback::new(move |act: ExceptionAction| action_pick.set(act)),
        owner: Callback::new(move |value: String| owner_pick.set(value)),
        resolution: Callback::new(move |value: String| resolution.set(value)),
        priority: Callback::new(move |value: String| priority_pick.set(value)),
        reason: Callback::new(move |value: String| reason.set(value)),
        submit: {
            let exc_for_submit = shown_exc.clone();
            let owner_for_submit = owner_now.clone();
            let priority_for_submit = priority_now.clone();
            Callback::new(move |_: ()| {
                let Some(exc) = exc_for_submit.clone() else {
                    return;
                };
                let text = reason.read().clone();
                let res_text = resolution.read().clone();
                if !exception_draft_ok(
                    action_now,
                    &owner_for_submit,
                    &res_text,
                    &priority_for_submit,
                    &text,
                ) {
                    return;
                }
                let Some(key) = intent_key() else {
                    exc_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                exc_key_error.set(None);
                draft.set(Some(ExceptionDraft {
                    id: exc.id.clone(),
                    action: action_now,
                    expected_version: exc.version,
                    owner_id: if action_now.needs_owner() {
                        Some(owner_for_submit.trim().to_owned())
                    } else {
                        None
                    },
                    resolution: if action_now.needs_resolution() {
                        Some(res_text.trim().to_owned())
                    } else {
                        None
                    },
                    priority: if action_now.needs_priority() {
                        Some(priority_for_submit.clone())
                    } else {
                        None
                    },
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_act,
        retry_roster,
        dismiss: Callback::new(move |_: ()| {
            draft.set(None);
            exc_key_error.set(None);
        }),
    };
    rsx! {
        div { class: "svc-root",
            style { "{CSS}" }
            {head("Exception", &holding_slug)}
            section { class: "svc-card", aria_label: "Exception record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        div {
                            {exception_detail(detail)}
                            if let Some(shown) = &shown_exc {
                                {exception_action_view(shown, detail.can_write, detail.can_review, detail.actor_id.as_deref(), detail.owner_id.as_deref(), view((*got_roster).as_ref()), &owner_now, &resolution.read().clone(), &priority_now, &reason.read().clone(), action_now, saving, saved_exc.as_ref(), action_error.as_ref(), exc_key_error_now.as_deref(), handlers)}
                            }
                        }
                    },
                    View::Ready(None) => not_found("Exception not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn SupportRecord(port: Arc<dyn ServicePort>, holding_slug: String, ticket_id: String) -> Element {
    let first = port.clone();
    let want = ticket_id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_support(&want).await }
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let got = record.read();
    rsx! {
        div { class: "svc-root",
            style { "{CSS}" }
            {head("Support case", &holding_slug)}
            section { class: "svc-card", aria_label: "Support case record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "svc-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        div {
                            {support_detail(detail)}
                        }
                    },
                    View::Ready(None) => not_found("Support case not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CollaborationList(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_collaboration().await }
    });
    let mut picked_rel = use_signal(|| None::<String>);
    let mut picked_card = use_signal(|| None::<String>);
    let mut link_source_type = use_signal(|| "field_service_order".to_owned());
    let mut link_source_id = use_signal(String::new);
    let mut link_target_type = use_signal(|| "support_ticket".to_owned());
    let mut link_target_id = use_signal(String::new);
    let mut link_relation = use_signal(|| "related".to_owned());
    let mut link_reason = use_signal(String::new);
    let mut link_draft = use_signal(|| None::<LinkDraft>);
    let mut link_key_error = use_signal(|| None::<String>);
    let mut unlink_reason = use_signal(String::new);
    let mut unlink_draft = use_signal(|| None::<UnlinkDraft>);
    let mut unlink_key_error = use_signal(|| None::<String>);
    let mut new_source_id = use_signal(String::new);
    let mut new_title = use_signal(String::new);
    let mut new_owner = use_signal(String::new);
    let mut new_due = use_signal(String::new);
    let mut new_reason = use_signal(String::new);
    let mut new_card_draft = use_signal(|| None::<NewCardDraft>);
    let mut new_card_key_error = use_signal(|| None::<String>);
    let mut act_pick = use_signal(|| CardAct::Complete);
    let mut act_owner = use_signal(String::new);
    let mut act_due = use_signal(String::new);
    let mut act_evidence = use_signal(String::new);
    let mut act_reason = use_signal(String::new);
    let mut card_draft = use_signal(|| None::<CardDraft>);
    let mut card_key_error = use_signal(|| None::<String>);
    let second = port.clone();
    let linked = use_resource(move || {
        let p = second.clone();
        async move {
            let current = link_draft.read().clone();
            match current {
                Some(want) => p
                    .create_relation(
                        &want.source_type,
                        &want.source_id,
                        &want.target_type,
                        &want.target_id,
                        &want.relation,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let third = port.clone();
    let unlinked = use_resource(move || {
        let p = third.clone();
        async move {
            let current = unlink_draft.read().clone();
            match current {
                Some(want) => p
                    .remove_relation(&want.id, want.expected_version, &want.reason, &want.key)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let fourth = port.clone();
    let created = use_resource(move || {
        let p = fourth.clone();
        async move {
            let current = new_card_draft.read().clone();
            match current {
                Some(want) => p
                    .create_card(
                        &want.source_id,
                        &want.title,
                        &want.owner_id,
                        want.due_at,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let fifth = port.clone();
    let changed = use_resource(move || {
        let p = fifth.clone();
        async move {
            let current = card_draft.read().clone();
            match current {
                Some(want) => p
                    .change_card(
                        &want.id,
                        want.action,
                        want.expected_version,
                        want.owner_id.as_deref(),
                        want.due_at,
                        want.evidence.as_deref(),
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let page = match view((*got).as_ref()) {
        View::Ready(page) => Some(page.clone()),
        _ => None,
    };
    let list_error = match view((*got).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let waiting = (*got).is_none();
    let can_write = page.as_ref().is_some_and(|page| page.can_write);
    let can_review = page.as_ref().is_some_and(|page| page.can_review);
    let people_now: Vec<Person> = page
        .as_ref()
        .map(|page| page.people.clone())
        .unwrap_or_default();
    let rel_rows: Vec<Row> = page
        .as_ref()
        .map(|page| page.relations.iter().map(relation_row).collect())
        .unwrap_or_default();
    let card_rows: Vec<Row> = page
        .as_ref()
        .map(|page| page.cards.iter().map(card_row).collect())
        .unwrap_or_default();
    let shown_rel = page.as_ref().and_then(|page| {
        picked_rel
            .read()
            .as_ref()
            .and_then(|id| page.relations.iter().find(|rel| &rel.id == id).cloned())
    });
    let shown_card = page.as_ref().and_then(|page| {
        picked_card
            .read()
            .as_ref()
            .and_then(|id| page.cards.iter().find(|card| &card.id == id).cloned())
    });
    let got_linked = linked.read();
    let saved_link = match view((*got_linked).as_ref()) {
        View::Ready(Some(receipt)) => Some(receipt.clone()),
        _ => None,
    };
    let link_error = match view((*got_linked).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving_link = link_draft.read().is_some() && (*got_linked).is_none();
    let got_unlinked = unlinked.read();
    let saved_unlink = match view((*got_unlinked).as_ref()) {
        View::Ready(Some(receipt)) => Some(receipt.clone()),
        _ => None,
    };
    let unlink_error = match view((*got_unlinked).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving_unlink = unlink_draft.read().is_some() && (*got_unlinked).is_none();
    let got_created = created.read();
    let saved_card = match view((*got_created).as_ref()) {
        View::Ready(Some(receipt)) => Some(receipt.clone()),
        _ => None,
    };
    let new_card_error = match view((*got_created).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving_new_card = new_card_draft.read().is_some() && (*got_created).is_none();
    let got_changed = changed.read();
    let saved_change = match view((*got_changed).as_ref()) {
        View::Ready(Some(receipt)) => Some(receipt.clone()),
        _ => None,
    };
    let change_error = match view((*got_changed).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving_change = card_draft.read().is_some() && (*got_changed).is_none();
    let action_now = {
        let held = act_pick.read().clone();
        let allowed = shown_card
            .as_ref()
            .map(|card| card_actions(card, can_write, can_review));
        match allowed {
            Some(list) if list.contains(&held) => held,
            Some(mut list) if !list.is_empty() => list.remove(0),
            _ => held,
        }
    };
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_link = Callback::new(move |_: ()| {
        let mut r = linked;
        r.restart();
    });
    let retry_unlink = Callback::new(move |_: ()| {
        let mut r = unlinked;
        r.restart();
    });
    let retry_created = Callback::new(move |_: ()| {
        let mut r = created;
        r.restart();
    });
    let retry_changed = Callback::new(move |_: ()| {
        let mut r = changed;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
        link_draft.set(None);
        link_key_error.set(None);
        link_source_id.set(String::new());
        link_target_id.set(String::new());
        link_reason.set(String::new());
        unlink_draft.set(None);
        unlink_key_error.set(None);
        unlink_reason.set(String::new());
        new_card_draft.set(None);
        new_card_key_error.set(None);
        new_source_id.set(String::new());
        new_title.set(String::new());
        new_owner.set(String::new());
        new_due.set(String::new());
        new_reason.set(String::new());
        card_draft.set(None);
        card_key_error.set(None);
        act_owner.set(String::new());
        act_due.set(String::new());
        act_evidence.set(String::new());
        act_reason.set(String::new());
    });
    let link_key_error_now = link_key_error.read().clone();
    let unlink_key_error_now = unlink_key_error.read().clone();
    let new_card_key_error_now = new_card_key_error.read().clone();
    let card_key_error_now = card_key_error.read().clone();
    let want_rel = picked_rel.read().clone();
    let want_card = picked_card.read().clone();
    let link_handlers = LinkHandlers {
        source_type: Callback::new(move |value: String| link_source_type.set(value)),
        source_id: Callback::new(move |value: String| link_source_id.set(value)),
        target_type: Callback::new(move |value: String| link_target_type.set(value)),
        target_id: Callback::new(move |value: String| link_target_id.set(value)),
        relation: Callback::new(move |value: String| link_relation.set(value)),
        reason: Callback::new(move |value: String| link_reason.set(value)),
        submit: Callback::new(move |_: ()| {
            let source_type = link_source_type.read().clone();
            let source_id = link_source_id.read().clone();
            let target_type = link_target_type.read().clone();
            let target_id = link_target_id.read().clone();
            let relation = link_relation.read().clone();
            let text = link_reason.read().clone();
            if !link_draft_ok(
                &source_type,
                &source_id,
                &target_type,
                &target_id,
                &relation,
                &text,
            ) {
                return;
            }
            let Some(key) = intent_key() else {
                link_key_error.set(Some(
                    "A secure submission key could not be created. Try again.".to_owned(),
                ));
                return;
            };
            link_key_error.set(None);
            link_draft.set(Some(LinkDraft {
                source_type: source_type.trim().to_owned(),
                source_id: source_id.trim().to_owned(),
                target_type: target_type.trim().to_owned(),
                target_id: target_id.trim().to_owned(),
                relation: relation.trim().to_owned(),
                reason: text.trim().to_owned(),
                key,
            }));
        }),
        refresh,
        retry: retry_link,
        dismiss: Callback::new(move |_: ()| {
            link_draft.set(None);
            link_key_error.set(None);
        }),
    };
    let unlink_handlers = UnlinkHandlers {
        reason: Callback::new(move |value: String| unlink_reason.set(value)),
        submit: {
            let rel_for_submit = shown_rel.clone();
            Callback::new(move |_: ()| {
                let Some(rel) = rel_for_submit.clone() else {
                    return;
                };
                let text = unlink_reason.read().clone();
                if !unlink_draft_ok(&text) {
                    return;
                }
                let Some(key) = intent_key() else {
                    unlink_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                unlink_key_error.set(None);
                unlink_draft.set(Some(UnlinkDraft {
                    id: rel.id.clone(),
                    expected_version: rel.version,
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_unlink,
        dismiss: Callback::new(move |_: ()| {
            unlink_draft.set(None);
            unlink_key_error.set(None);
        }),
    };
    let new_card_handlers = NewCardHandlers {
        source_id: Callback::new(move |value: String| new_source_id.set(value)),
        title: Callback::new(move |value: String| new_title.set(value)),
        owner: Callback::new(move |value: String| new_owner.set(value)),
        due: Callback::new(move |value: String| new_due.set(value)),
        reason: Callback::new(move |value: String| new_reason.set(value)),
        submit: Callback::new(move |_: ()| {
            let source_id = new_source_id.read().clone();
            let title = new_title.read().clone();
            let owner = new_owner.read().clone();
            let due = new_due.read().clone();
            let text = new_reason.read().clone();
            if !new_card_draft_ok(&source_id, &title, &owner, &due, &text) {
                return;
            }
            let Some(at) = epoch_at(&due) else {
                return;
            };
            let Some(key) = intent_key() else {
                new_card_key_error.set(Some(
                    "A secure submission key could not be created. Try again.".to_owned(),
                ));
                return;
            };
            new_card_key_error.set(None);
            new_card_draft.set(Some(NewCardDraft {
                source_id: source_id.trim().to_owned(),
                title: title.trim().to_owned(),
                owner_id: owner.trim().to_owned(),
                due_at: at,
                reason: text.trim().to_owned(),
                key,
            }));
        }),
        refresh,
        retry: retry_created,
        dismiss: Callback::new(move |_: ()| {
            new_card_draft.set(None);
            new_card_key_error.set(None);
        }),
    };
    let card_handlers = CardHandlers {
        pick: Callback::new(move |act: CardAct| act_pick.set(act)),
        owner: Callback::new(move |value: String| act_owner.set(value)),
        due: Callback::new(move |value: String| act_due.set(value)),
        evidence: Callback::new(move |value: String| act_evidence.set(value)),
        reason: Callback::new(move |value: String| act_reason.set(value)),
        submit: {
            let card_for_submit = shown_card.clone();
            Callback::new(move |_: ()| {
                let Some(card) = card_for_submit.clone() else {
                    return;
                };
                if !card_actions(&card, can_write, can_review).contains(&action_now) {
                    return;
                }
                let owner = act_owner.read().clone();
                let due = act_due.read().clone();
                let evidence = act_evidence.read().clone();
                let text = act_reason.read().clone();
                if !card_draft_ok(action_now, &owner, &due, &evidence, &text) {
                    return;
                }
                let Some(key) = intent_key() else {
                    card_key_error.set(Some(
                        "A secure submission key could not be created. Try again.".to_owned(),
                    ));
                    return;
                };
                card_key_error.set(None);
                card_draft.set(Some(CardDraft {
                    id: card.id.clone(),
                    action: action_now,
                    expected_version: card.version,
                    owner_id: if action_now.needs_owner() {
                        Some(owner.trim().to_owned())
                    } else {
                        None
                    },
                    due_at: if action_now.needs_owner() {
                        epoch_at(&due)
                    } else {
                        None
                    },
                    evidence: if action_now.needs_evidence() {
                        Some(evidence.trim().to_owned())
                    } else {
                        None
                    },
                    reason: text.trim().to_owned(),
                    key,
                }));
            })
        },
        refresh,
        retry: retry_changed,
        dismiss: Callback::new(move |_: ()| {
            card_draft.set(None);
            card_key_error.set(None);
        }),
    };
    rsx! {
        div { class: "svc-root",
            style { "{CSS}" }
            {head("Collaboration", &holding_slug)}
            section { class: "svc-card", aria_label: "Collaboration",
                h2 { class: "svc-h2", "Collaboration" }
                p { class: "svc-muted", "Link Service orders and route accountable actions with their authorized source records." }
                if waiting {
                    p { class: "svc-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if page.is_some() && rel_rows.is_empty() {
                    div { class: "svc-empty",
                        p { class: "svc-empty-title", "No links yet" }
                        p { class: "svc-muted", "Linked Service orders and support tickets will appear here." }
                    }
                }
                div { class: "svc-rows",
                    for row in rel_rows.clone() {
                        button {
                            key: "rel-{row.id}",
                            class: if want_rel.as_ref() == Some(&row.id) { "svc-row svc-row-active" } else { "svc-row" },
                            aria_pressed: if want_rel.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| {
                                picked_rel.set(Some(row.id.clone()));
                                unlink_draft.set(None);
                                unlink_key_error.set(None);
                                unlink_reason.set(String::new());
                            },
                            span {
                                span { class: "svc-row-title", "{row.title}" }
                                span { class: "svc-row-sub", "{row.sub}" }
                            }
                            span { class: "svc-row-tag", "{row.tag}" }
                        }
                    }
                }
                if page.is_some() && card_rows.is_empty() {
                    div { class: "svc-empty",
                        p { class: "svc-empty-title", "No action cards yet" }
                        p { class: "svc-muted", "Accountable actions for Service orders will appear here." }
                    }
                }
                div { class: "svc-rows",
                    for row in card_rows.clone() {
                        button {
                            key: "card-{row.id}",
                            class: if want_card.as_ref() == Some(&row.id) { "svc-row svc-row-active" } else { "svc-row" },
                            aria_pressed: if want_card.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| {
                                picked_card.set(Some(row.id.clone()));
                                card_draft.set(None);
                                card_key_error.set(None);
                                act_owner.set(String::new());
                                act_due.set(String::new());
                                act_evidence.set(String::new());
                                act_reason.set(String::new());
                            },
                            span {
                                span { class: "svc-row-title", "{row.title}" }
                                span { class: "svc-row-sub", "{row.sub}" }
                            }
                            span { class: "svc-row-tag", "{row.tag}" }
                        }
                    }
                }
            }
            if page.is_some() {
                {link_view(can_write, &link_source_type.read().clone(), &link_source_id.read().clone(), &link_target_type.read().clone(), &link_target_id.read().clone(), &link_relation.read().clone(), &link_reason.read().clone(), saving_link, saved_link.as_ref(), link_error.as_ref(), link_key_error_now.as_deref(), link_handlers)}
                {new_card_view(can_write, &people_now, &new_source_id.read().clone(), &new_title.read().clone(), &new_owner.read().clone(), &new_due.read().clone(), &new_reason.read().clone(), saving_new_card, saved_card.as_ref(), new_card_error.as_ref(), new_card_key_error_now.as_deref(), new_card_handlers)}
            }
            if let Some(rel) = &shown_rel {
                section { class: "svc-card", aria_label: "Linked records",
                    h2 { class: "svc-h2", "Linked records" }
                    {relation_detail(rel)}
                }
                {unlink_view(can_write, &unlink_reason.read().clone(), saving_unlink, saved_unlink.as_ref(), unlink_error.as_ref(), unlink_key_error_now.as_deref(), unlink_handlers)}
            }
            if let Some(card) = &shown_card {
                section { class: "svc-card", aria_label: "Action card record",
                    h2 { class: "svc-h2", "Action card" }
                    {card_detail(card)}
                }
                {card_action_view(card, &people_now, can_write, can_review, action_now, &act_owner.read().clone(), &act_due.read().clone(), &act_evidence.read().clone(), &act_reason.read().clone(), saving_change, saved_change.as_ref(), change_error.as_ref(), card_key_error_now.as_deref(), card_handlers)}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn job(id: &str, status: &str) -> Job {
        Job {
            id: id.to_owned(),
            issue: "Compressor fault".to_owned(),
            site: "Plant 2".to_owned(),
            status: status.to_owned(),
            technician: "tech1".to_owned(),
            scheduled_at: Some(1_700_003_600_000),
            version: 3,
            exception_reason: String::new(),
            can_work: true,
            can_release_billing: false,
        }
    }

    #[test]
    fn actions_follow_status() {
        assert_eq!(
            actions_for(&job("j1", "open")),
            vec![DispatchAction::Schedule]
        );
        assert_eq!(
            actions_for(&job("j1", "scheduled")),
            vec![DispatchAction::Schedule, DispatchAction::Dispatch]
        );
        assert_eq!(
            actions_for(&job("j1", "dispatched")),
            vec![DispatchAction::Start]
        );
        assert!(actions_for(&job("j1", "in_visit")).is_empty());
        assert!(actions_for(&job("j1", "completed")).is_empty());
    }

    #[test]
    fn queue_counts_split_statuses() {
        let page = JobPage {
            items: vec![
                job("a", "open"),
                job("b", "scheduled"),
                job("c", "scheduled"),
                job("d", "dispatched"),
                job("e", "completed"),
            ],
        };
        assert_eq!(queue_counts(&page), (1, 2, 1));
    }

    #[test]
    fn filter_jobs_matches_queue_and_text() {
        let mut other = job("c", "completed");
        other.issue = "Pump leak".to_owned();
        let page = JobPage {
            items: vec![job("a", "open"), job("b", "scheduled"), other],
        };
        assert_eq!(filter_jobs(&page, "scheduled", "").len(), 1);
        assert_eq!(filter_jobs(&page, "other", "").len(), 1);
        assert_eq!(filter_jobs(&page, "all", "pump").len(), 1);
        assert_eq!(filter_jobs(&page, "all", "TECH1").len(), 3);
        assert!(filter_jobs(&page, "open", "pump").is_empty());
    }

    #[test]
    fn epoch_and_stamp_round_trip_utc() {
        assert_eq!(epoch_at("2023-11-14T22:00:00"), Some(1_699_999_200_000));
        assert_eq!(stamp_at(&Some(1_699_999_200_000)), "2023-11-14T22:00:00");
        assert_eq!(
            epoch_at(&stamp_at(&Some(1_700_003_600_000))),
            Some(1_700_003_600_000)
        );
        assert_eq!(stamp_at(&None), "");
        assert_eq!(stamp_at(&Some(0)), "");
    }

    #[test]
    fn epoch_rejects_invalid_dates() {
        assert_eq!(epoch_at("2023-02-29T10:00:00"), None);
        assert_eq!(epoch_at("2024-02-29T10:00:00"), Some(1_709_200_800_000));
        assert_eq!(epoch_at("2024-13-01T10:00:00"), None);
        assert_eq!(epoch_at("2024-01-01T24:00:00"), None);
        assert_eq!(epoch_at("not-a-date"), None);
        assert_eq!(epoch_at(""), None);
    }

    #[test]
    fn draft_ok_mirrors_wire_rules() {
        assert!(draft_ok(
            DispatchAction::Schedule,
            "tech1",
            "2024-03-01T09:00:00",
            "Book it"
        ));
        assert!(!draft_ok(
            DispatchAction::Schedule,
            "",
            "2024-03-01T09:00:00",
            "Book it"
        ));
        assert!(!draft_ok(DispatchAction::Schedule, "tech1", "", "Book it"));
        assert!(!draft_ok(DispatchAction::Dispatch, "", "", "no"));
        assert!(draft_ok(DispatchAction::Dispatch, "", "", "Ready now"));
        assert!(draft_ok(DispatchAction::Start, "", "", "Begin work"));
    }

    #[test]
    fn line_of_prefers_named_scalars() {
        let row = json!({"sku": "S1", "product_name": "Valve", "available_milli": 42, "warehouse_name": "Main"});
        assert_eq!(line_of(&row), "Valve · S1 · 42");
        assert_eq!(line_of(&json!({"id": "x1"})), "x1");
        assert_eq!(line_of(&json!([1, 2])), "—");
        assert_eq!(line_of(&json!({})), "—");
    }

    fn exc(status: &str) -> Exception {
        Exception {
            id: "e1".to_owned(),
            title: "Missed visit".to_owned(),
            issue: "No answer".to_owned(),
            status: status.to_owned(),
            priority: "high".to_owned(),
            area: "field".to_owned(),
            source_id: "job1".to_owned(),
            version: 3,
            resolved_by: None,
        }
    }

    #[test]
    fn exception_actions_follow_status_and_review() {
        assert_eq!(
            exception_actions("open", false),
            vec![ExceptionAction::Acknowledge, ExceptionAction::Escalate]
        );
        assert_eq!(
            exception_actions("open", true),
            vec![
                ExceptionAction::Acknowledge,
                ExceptionAction::Assign,
                ExceptionAction::Prioritize,
                ExceptionAction::Escalate,
                ExceptionAction::Cancel,
            ]
        );
        assert_eq!(
            exception_actions("acknowledged", false),
            vec![ExceptionAction::Start, ExceptionAction::Escalate]
        );
        assert_eq!(
            exception_actions("in_progress", false),
            vec![ExceptionAction::Resolve, ExceptionAction::Escalate]
        );
        assert_eq!(
            exception_actions("awaiting_review", true),
            vec![ExceptionAction::Assign, ExceptionAction::Cancel]
        );
        assert!(exception_actions("awaiting_review", false).is_empty());
        assert_eq!(
            exception_actions("resolved", true),
            vec![ExceptionAction::Close]
        );
        assert_eq!(
            exception_actions("closed", true),
            vec![ExceptionAction::Reopen]
        );
        assert!(exception_actions("cancelled", true).is_empty());
        assert_eq!(exc("open").status, "open");
    }

    #[test]
    fn exception_actions_for_owner_and_independent_review() {
        assert_eq!(
            exception_actions_for("open", false, Some("user1"), Some("user1"), None),
            vec![ExceptionAction::Acknowledge, ExceptionAction::Escalate]
        );
        assert!(
            exception_actions_for("open", false, Some("user2"), Some("user1"), None).is_empty()
        );
        assert_eq!(
            exception_actions_for(
                "awaiting_review",
                true,
                Some("user2"),
                Some("user1"),
                Some("user3")
            ),
            vec![
                ExceptionAction::Approve,
                ExceptionAction::Reject,
                ExceptionAction::Assign,
                ExceptionAction::Cancel
            ]
        );
        assert_eq!(
            exception_actions_for("awaiting_review", true, Some("user1"), Some("user1"), None),
            vec![ExceptionAction::Assign, ExceptionAction::Cancel]
        );
        assert_eq!(
            exception_actions_for(
                "awaiting_review",
                true,
                Some("user2"),
                Some("user1"),
                Some("user2")
            ),
            vec![ExceptionAction::Assign, ExceptionAction::Cancel]
        );
        assert_eq!(
            exception_actions_for("resolved", true, Some("user1"), Some("user1"), None),
            vec![ExceptionAction::Close]
        );
        assert!(
            exception_actions_for("resolved", true, Some("user2"), Some("user1"), None).is_empty()
        );
        assert_eq!(
            exception_actions_for("open", true, Some("user2"), Some("user1"), None),
            vec![
                ExceptionAction::Assign,
                ExceptionAction::Prioritize,
                ExceptionAction::Cancel
            ]
        );
    }

    #[test]
    fn exception_actions_fail_closed_when_actor_unknown() {
        assert!(exception_actions_for("open", false, None, Some("user1"), None).is_empty());
        assert!(exception_actions_for("open", false, Some(""), Some("user1"), None).is_empty());
        assert!(exception_actions_for("acknowledged", false, None, Some("user1"), None).is_empty());
        assert!(
            exception_actions_for("awaiting_review", true, None, Some("user1"), Some("user3"))
                .is_empty()
        );
        assert!(exception_actions_for("resolved", true, None, Some("user1"), None).is_empty());
        assert!(exception_actions_for("closed", true, None, Some("user1"), None).is_empty());
    }

    #[test]
    fn exception_review_requires_proven_independence() {
        let unknown_owner =
            exception_actions_for("awaiting_review", true, Some("user2"), None, Some("user3"));
        assert!(!unknown_owner.contains(&ExceptionAction::Approve));
        assert!(!unknown_owner.contains(&ExceptionAction::Reject));
        assert!(unknown_owner.contains(&ExceptionAction::Assign));
        let unknown_resolver =
            exception_actions_for("awaiting_review", true, Some("user2"), Some("user1"), None);
        assert!(!unknown_resolver.contains(&ExceptionAction::Approve));
        assert!(!unknown_resolver.contains(&ExceptionAction::Reject));
        assert!(unknown_resolver.contains(&ExceptionAction::Cancel));
        let proven = exception_actions_for(
            "awaiting_review",
            true,
            Some("user2"),
            Some("user1"),
            Some("user3"),
        );
        assert!(proven.contains(&ExceptionAction::Approve));
        assert!(proven.contains(&ExceptionAction::Reject));
    }

    #[test]
    fn intent_key_mints_fresh_hex_nonce() {
        let first = intent_key().expect("intent key");
        let second = intent_key().expect("intent key");
        assert_eq!(first.len(), 32);
        assert!(first.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_ne!(first, second);
    }

    #[test]
    fn stamp_formats_utc_datetime() {
        assert_eq!(stamp(&Some(1_700_003_600_000)), "2023-11-14T23:13:20");
        assert_eq!(stamp(&None), "—");
        assert_eq!(stamp(&Some(0)), "—");
    }

    #[test]
    fn exception_draft_ok_mirrors_decode() {
        assert!(exception_draft_ok(
            ExceptionAction::Assign,
            "user2",
            "",
            "",
            "Taking this one"
        ));
        assert!(!exception_draft_ok(
            ExceptionAction::Assign,
            "",
            "",
            "",
            "Taking this one"
        ));
        assert!(exception_draft_ok(
            ExceptionAction::Escalate,
            "user9",
            "",
            "",
            "Needs backup"
        ));
        assert!(!exception_draft_ok(
            ExceptionAction::Resolve,
            "",
            "no",
            "",
            "Work finished"
        ));
        assert!(exception_draft_ok(
            ExceptionAction::Resolve,
            "",
            "Site fixed",
            "",
            "Work finished"
        ));
        assert!(exception_draft_ok(
            ExceptionAction::Prioritize,
            "",
            "",
            "critical",
            "Raise it now"
        ));
        assert!(!exception_draft_ok(
            ExceptionAction::Prioritize,
            "",
            "",
            "urgent",
            "Raise it now"
        ));
        assert!(!exception_draft_ok(
            ExceptionAction::Acknowledge,
            "",
            "",
            "",
            "no"
        ));
        assert!(exception_draft_ok(
            ExceptionAction::Acknowledge,
            "",
            "",
            "",
            "Seen now"
        ));
    }

    #[test]
    fn completion_open_only_in_visit() {
        assert!(completion_open(&job("j1", "in_visit")));
        assert!(!completion_open(&job("j1", "dispatched")));
        assert!(!completion_open(&job("j1", "completed")));
        assert!(!completion_open(&job("j1", "open")));
    }

    #[test]
    fn completion_draft_ok_mirrors_wire_rules() {
        assert!(completion_draft_ok(
            "90",
            "Photo of repaired compressor",
            "Site manager confirmed by phone",
            "Work finished and tested"
        ));
        assert!(completion_draft_ok(
            "0",
            "Evidence noted",
            "Confirmed on site",
            "No labor booked"
        ));
        assert!(!completion_draft_ok(
            "",
            "Photo of repaired compressor",
            "Site manager confirmed by phone",
            "Work finished and tested"
        ));
        assert!(!completion_draft_ok(
            "-1",
            "Photo of repaired compressor",
            "Site manager confirmed by phone",
            "Work finished and tested"
        ));
        assert!(!completion_draft_ok(
            "1.5",
            "Photo of repaired compressor",
            "Site manager confirmed by phone",
            "Work finished and tested"
        ));
        assert!(!completion_draft_ok(
            "90",
            "no",
            "Site manager confirmed by phone",
            "Work finished and tested"
        ));
        assert!(!completion_draft_ok(
            "90",
            "Photo of repaired compressor",
            "no",
            "Work finished and tested"
        ));
        assert!(!completion_draft_ok(
            "90",
            "Photo of repaired compressor",
            "Site manager confirmed by phone",
            "no"
        ));
        assert_eq!(labor_minutes_of(" 45 "), Some(45));
        assert_eq!(
            labor_minutes_of("9007199254740991"),
            Some(9_007_199_254_740_991)
        );
        assert_eq!(labor_minutes_of("9007199254740992"), None);
        assert_eq!(labor_minutes_of("abc"), None);
    }

    #[test]
    fn resume_open_only_in_exception() {
        assert!(resume_open(&job("j1", "exception")));
        assert!(!resume_open(&job("j1", "in_visit")));
        assert!(!resume_open(&job("j1", "dispatched")));
        assert!(!resume_open(&job("j1", "completed")));
        assert!(!resume_open(&job("j1", "open")));
    }

    #[test]
    fn resume_draft_ok_mirrors_wire_rules() {
        assert!(resume_draft_ok("Access restored"));
        assert!(resume_draft_ok("  Access restored  "));
        assert!(!resume_draft_ok(""));
        assert!(!resume_draft_ok("no"));
        assert!(!resume_draft_ok("  no  "));
        assert!(resume_draft_ok(&"x".repeat(3000)));
        assert!(!resume_draft_ok(&"x".repeat(3001)));
    }

    #[test]
    fn visit_exception_open_only_dispatched_or_in_visit() {
        assert!(visit_exception_open(&job("j1", "dispatched")));
        assert!(visit_exception_open(&job("j1", "in_visit")));
        assert!(!visit_exception_open(&job("j1", "exception")));
        assert!(!visit_exception_open(&job("j1", "scheduled")));
        assert!(!visit_exception_open(&job("j1", "completed")));
        assert!(!visit_exception_open(&job("j1", "open")));
        assert!(!visit_exception_open(&job("j1", "cancelled")));
    }

    #[test]
    fn visit_exception_draft_ok_mirrors_wire_rules() {
        assert!(visit_exception_draft_ok("No access to plant room"));
        assert!(visit_exception_draft_ok("  No access to plant room  "));
        assert!(!visit_exception_draft_ok(""));
        assert!(!visit_exception_draft_ok("no"));
        assert!(!visit_exception_draft_ok("  no  "));
        assert!(visit_exception_draft_ok(&"x".repeat(3000)));
        assert!(!visit_exception_draft_ok(&"x".repeat(3001)));
    }

    #[test]
    fn billing_release_open_only_completed() {
        assert!(billing_release_open(&job("j1", "completed")));
        assert!(!billing_release_open(&job("j1", "billed")));
        assert!(!billing_release_open(&job("j1", "in_visit")));
        assert!(!billing_release_open(&job("j1", "dispatched")));
        assert!(!billing_release_open(&job("j1", "exception")));
        assert!(!billing_release_open(&job("j1", "open")));
        assert!(!billing_release_open(&job("j1", "cancelled")));
    }

    #[test]
    fn billing_release_draft_ok_mirrors_wire_rules() {
        assert!(billing_release_draft_ok("Evidence reviewed and priced"));
        assert!(billing_release_draft_ok("  Evidence reviewed and priced  "));
        assert!(!billing_release_draft_ok(""));
        assert!(!billing_release_draft_ok("no"));
        assert!(!billing_release_draft_ok("  no  "));
        assert!(billing_release_draft_ok(&"x".repeat(3000)));
        assert!(!billing_release_draft_ok(&"x".repeat(3001)));
    }

    #[test]
    fn reserve_open_needs_parts_role_and_open_states() {
        assert!(reserve_open(&job("j1", "open"), true));
        assert!(reserve_open(&job("j1", "scheduled"), true));
        assert!(!reserve_open(&job("j1", "open"), false));
        assert!(!reserve_open(&job("j1", "dispatched"), true));
        assert!(!reserve_open(&job("j1", "in_visit"), true));
        assert!(!reserve_open(&job("j1", "completed"), true));
        assert!(!reserve_open(&job("j1", "cancelled"), true));
        let mut quiet = job("j1", "open");
        quiet.can_work = false;
        assert!(!reserve_open(&quiet, true));
    }

    #[test]
    fn spare_choices_skip_unavailable_and_malformed_rows() {
        let rows = vec![
            json!({"warehouse_id":"wh1","warehouse_name":"Main","product_id":"p1","sku":"VLV-1","product_name":"Valve","unit":"pcs","tracking_mode":"none","available_milli":2500}),
            json!({"warehouse_id":"wh1","warehouse_name":"Main","product_id":"p2","sku":"OLD-1","product_name":"Gasket","unit":"pcs","tracking_mode":"none","available_milli":0}),
            json!({"warehouse_id":"wh2","product_id":"p3","sku":"X","available_milli":5}),
            json!({"warehouse_id":"","warehouse_name":"Main","product_id":"p4","sku":"Y","product_name":"Bolt","unit":"pcs","tracking_mode":"none","available_milli":5}),
            json!({"warehouse_id":"wh3","warehouse_name":"Port","product_id":"p5","sku":"FLT-9","product_name":"Filter","unit":"pcs","tracking_mode":"lot","available_milli":"many"}),
        ];
        let choices = spare_choices(&rows);
        assert_eq!(choices.len(), 1);
        assert_eq!(choices[0].warehouse_id, "wh1");
        assert_eq!(choices[0].product_id, "p1");
        assert_eq!(choices[0].label, "Valve · VLV-1 · Main");
        assert_eq!(choices[0].available_milli, 2500);
        assert!(spare_choices(&[]).is_empty());
    }

    #[test]
    fn quantity_milli_parses_decimal_to_milli() {
        assert_eq!(quantity_milli_of("1"), Some(1000));
        assert_eq!(quantity_milli_of("0.001"), Some(1));
        assert_eq!(quantity_milli_of("1.5"), Some(1500));
        assert_eq!(quantity_milli_of("2.250"), Some(2250));
        assert_eq!(quantity_milli_of(" 3 "), Some(3000));
        assert_eq!(quantity_milli_of("0"), None);
        assert_eq!(quantity_milli_of("0.000"), None);
        assert_eq!(quantity_milli_of("1.2345"), None);
        assert_eq!(quantity_milli_of("-1"), None);
        assert_eq!(quantity_milli_of("1e3"), None);
        assert_eq!(quantity_milli_of("abc"), None);
        assert_eq!(quantity_milli_of(""), None);
        assert_eq!(quantity_milli_of(".5"), None);
        assert_eq!(quantity_milli_of("9007199254740992"), None);
        assert_eq!(milli_label(0), "0");
        assert_eq!(milli_label(1), "0.001");
        assert_eq!(milli_label(1500), "1.5");
        assert_eq!(milli_label(2000), "2");
        assert_eq!(milli_label(-5), "0");
    }

    #[test]
    fn reserve_draft_ok_mirrors_wire_rules() {
        let choice = SpareChoice {
            warehouse_id: "wh1".to_owned(),
            product_id: "p1".to_owned(),
            label: "Valve".to_owned(),
            unit: "pcs".to_owned(),
            available_milli: 2500,
        };
        assert!(reserve_draft_ok(
            Some(&choice),
            "2.5",
            "2030-01-01T09:00:00",
            "Needed for repair"
        ));
        assert!(!reserve_draft_ok(
            Some(&choice),
            "2.501",
            "2030-01-01T09:00:00",
            "Needed for repair"
        ));
        assert!(!reserve_draft_ok(
            Some(&choice),
            "0",
            "2030-01-01T09:00:00",
            "Needed for repair"
        ));
        assert!(!reserve_draft_ok(Some(&choice), "1", "", "Needed for repair"));
        assert!(!reserve_draft_ok(
            Some(&choice),
            "1",
            "2030-01-01T09:00:00",
            "no"
        ));
        assert!(!reserve_draft_ok(
            None,
            "1",
            "2030-01-01T09:00:00",
            "Needed for repair"
        ));
    }

    #[test]
    fn conflict_error_line_and_retry() {
        let err = ServiceError::Conflict("Refresh the service order before continuing.".to_owned());
        assert_eq!(
            error_line(&err),
            "Refresh the service order before continuing."
        );
        assert!(!retryable(&err));
    }

    #[test]
    fn open_draft_ok_mirrors_wire_rules() {
        assert!(open_draft_ok(
            "pol1",
            "user1",
            "Site locked",
            "Gate locked",
            "normal"
        ));
        assert!(open_draft_ok(
            "pol1",
            "user1",
            "  Site locked  ",
            "Gate locked",
            "critical"
        ));
        assert!(!open_draft_ok(
            "",
            "user1",
            "Site locked",
            "Gate locked",
            "normal"
        ));
        assert!(!open_draft_ok(
            "pol1",
            "",
            "Site locked",
            "Gate locked",
            "normal"
        ));
        assert!(!open_draft_ok(
            "pol1",
            "user1",
            "no",
            "Gate locked",
            "normal"
        ));
        assert!(open_draft_ok(
            "pol1",
            "user1",
            &"x".repeat(160),
            "Gate locked",
            "high"
        ));
        assert!(!open_draft_ok(
            "pol1",
            "user1",
            &"x".repeat(161),
            "Gate locked",
            "high"
        ));
        assert!(!open_draft_ok(
            "pol1",
            "user1",
            "Site locked",
            "no",
            "normal"
        ));
        assert!(!open_draft_ok(
            "pol1",
            "user1",
            "Site locked",
            "Gate locked",
            "urgent"
        ));
        assert!(!open_draft_ok(
            "pol1",
            &"x".repeat(181),
            "Site locked",
            "Gate locked",
            "normal"
        ));
    }

    #[test]
    fn open_replay_held_and_receipt_matching() {
        let draft = OpenDraft {
            job_id: "job1".to_owned(),
            source_version: 3,
            policy_id: "pol1".to_owned(),
            policy_version: 2,
            title: "Site locked".to_owned(),
            issue: "Gate locked on arrival".to_owned(),
            priority: "high".to_owned(),
            owner_id: "user1".to_owned(),
            key: "k1".to_owned(),
        };
        let err = ServiceError::Unavailable("lost response".to_owned());
        assert!(open_replay_held(Some(&draft), "job1", Some(&err)));
        assert!(open_replay_held(
            Some(&draft),
            "job1",
            Some(&ServiceError::Unauthorized)
        ));
        assert!(!open_replay_held(Some(&draft), "job2", Some(&err)));
        assert!(!open_replay_held(None, "job1", Some(&err)));
        assert!(!open_replay_held(
            Some(&draft),
            "job1",
            Some(&ServiceError::Conflict("changed".to_owned()))
        ));
        assert!(!open_replay_held(Some(&draft), "job1", None));
        let mut good = exc("open");
        good.id = "operations-exception-k1".to_owned();
        good.title = "Site locked".to_owned();
        good.issue = "Gate locked on arrival".to_owned();
        good.version = 1;
        assert!(open_receipt_matches(&draft, &good));
        let mut wrong_id = good.clone();
        wrong_id.id = "operations-exception-k2".to_owned();
        assert!(!open_receipt_matches(&draft, &wrong_id));
        let mut wrong_title = good.clone();
        wrong_title.title = "Other".to_owned();
        assert!(!open_receipt_matches(&draft, &wrong_title));
        let mut wrong_source = good.clone();
        wrong_source.source_id = "job9".to_owned();
        assert!(!open_receipt_matches(&draft, &wrong_source));
    }

    #[test]
    fn support_helpers_trim_title_and_route_text() {
        let case = Support {
            id: "t1".to_owned(),
            title: "  Gate locked  ".to_owned(),
            issue: "Gate locked on arrival".to_owned(),
            status: "open".to_owned(),
            source_kind: "field_service".to_owned(),
            version: 2,
        };
        assert_eq!(support_title(&case), "Gate locked");
        assert_eq!(
            support_managed_text(true),
            "This case is managed in Field Service. Continue its service order to change its state."
        );
        assert_eq!(
            support_managed_text(false),
            "Support case readback. Continue in the Support workspace to manage this case."
        );
    }

    fn card(status: &str, eligible: bool) -> Card {
        Card {
            id: "card1".to_owned(),
            title: "Confirm site access".to_owned(),
            status: status.to_owned(),
            source_id: "job1".to_owned(),
            source_title: "Compressor fault".to_owned(),
            source_href: "/field-service/job1".to_owned(),
            owner_id: "user1".to_owned(),
            owner_name: Some("User One".to_owned()),
            owner_eligible: eligible,
            due_at: 1_800_000_000_000,
            version: 2,
            completion_evidence: None,
        }
    }

    #[test]
    fn card_actions_follow_status_and_rights() {
        assert_eq!(
            card_actions(&card("open", true), true, false),
            vec![CardAct::Complete]
        );
        assert_eq!(
            card_actions(&card("open", true), true, true),
            vec![CardAct::Complete, CardAct::Reassign, CardAct::Cancel]
        );
        assert_eq!(
            card_actions(&card("open", false), true, true),
            vec![CardAct::Reassign, CardAct::Cancel]
        );
        assert!(card_actions(&card("open", true), false, true).is_empty());
        assert!(card_actions(&card("completed", true), true, true).is_empty());
        assert!(card_actions(&card("cancelled", true), true, true).is_empty());
    }

    #[test]
    fn collab_drafts_mirror_wire_rules() {
        assert!(link_draft_ok(
            "field_service_order",
            "job1",
            "support_ticket",
            "t1",
            "related",
            "Linked for follow-up"
        ));
        assert!(!link_draft_ok(
            "support_ticket",
            "t1",
            "support_ticket",
            "t2",
            "related",
            "Linked for follow-up"
        ));
        assert!(!link_draft_ok(
            "field_service_order",
            "job1",
            "field_service_order",
            "job1",
            "related",
            "Linked for follow-up"
        ));
        assert!(!link_draft_ok(
            "field_service_order",
            "job1",
            "support_ticket",
            "t1",
            "related",
            "no"
        ));
        assert!(unlink_draft_ok("Duplicate link"));
        assert!(!unlink_draft_ok("no"));
        assert!(new_card_draft_ok(
            "job1",
            "Confirm access",
            "user1",
            "2030-01-01T09:00:00",
            "Site contact needed"
        ));
        assert!(!new_card_draft_ok(
            "job1",
            "Confirm access",
            "user1",
            "",
            "Site contact needed"
        ));
        assert!(!new_card_draft_ok(
            "",
            "Confirm access",
            "user1",
            "2030-01-01T09:00:00",
            "Site contact needed"
        ));
        assert!(card_draft_ok(
            CardAct::Complete,
            "",
            "",
            "Gate code shared",
            "Access confirmed"
        ));
        assert!(!card_draft_ok(
            CardAct::Complete,
            "",
            "",
            "no",
            "Access confirmed"
        ));
        assert!(card_draft_ok(
            CardAct::Reassign,
            "user2",
            "2030-01-01T09:00:00",
            "",
            "Owner away"
        ));
        assert!(!card_draft_ok(
            CardAct::Reassign,
            "",
            "2030-01-01T09:00:00",
            "",
            "Owner away"
        ));
        assert!(card_draft_ok(CardAct::Cancel, "", "", "", "No longer needed"));
    }

    #[test]
    fn collab_rows_join_source_and_owner() {
        let rel = Relation {
            id: "rel1".to_owned(),
            source_type: "field_service_order".to_owned(),
            source_id: "job1".to_owned(),
            target_type: "support_ticket".to_owned(),
            target_id: "t1".to_owned(),
            relation: "related".to_owned(),
            status: "active".to_owned(),
            version: 1,
        };
        let row = relation_row(&rel);
        assert_eq!(
            row.title,
            "field_service_order · job1 · related · support_ticket · t1"
        );
        assert_eq!(row.sub, "active · 1");
        assert_eq!(row.tag, "related");
        let row = card_row(&card("open", true));
        assert_eq!(row.title, "Confirm site access");
        assert_eq!(row.sub, "Compressor fault · User One · open");
        assert_eq!(row.tag, "open");
        assert_eq!(card_owner_label(&card("open", true)), "User One");
        let mut unnamed = card("open", true);
        unnamed.owner_name = None;
        assert_eq!(card_owner_label(&unnamed), "user1");
        assert_eq!(card_row(&unnamed).sub, "Compressor fault · user1 · open");
    }
}
