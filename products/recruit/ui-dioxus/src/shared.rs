use dioxus::prelude::*;
use std::sync::Arc;
use crate::port::{ApplicationAction, ApplicationDetail, Recommendation, RecruitError, RecruitPort, Workspace};

pub(crate) const CSS: &str = include_str!("recruit.css");

const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";

const FORBIDDEN_TEXT: &str =
    "Access denied — you do not have permission to do this. Ask an administrator if this looks wrong.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub amount: String,
}

pub enum View<'a, T> {
    Wait,
    Fail(&'a RecruitError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, RecruitError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn read_error<T>(value: Option<&Result<T, RecruitError>>) -> Option<RecruitError> {
    match view(value) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    }
}

pub fn entry_error(
    value: Option<&Result<Workspace, RecruitError>>,
) -> Option<RecruitError> {
    read_error(value)
}

pub fn entry_blocked(error: Option<&RecruitError>) -> bool {
    error.is_some()
}

pub fn error_line(error: &RecruitError) -> String {
    match error {
        RecruitError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        RecruitError::Forbidden => FORBIDDEN_TEXT.to_owned(),
        RecruitError::NotFound => "That record was not found.".to_owned(),
        RecruitError::Conflict(message) => message.clone(),
        RecruitError::Unavailable(message) => message.clone(),
        RecruitError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &RecruitError) -> bool {
    matches!(
        error,
        RecruitError::Unauthorized | RecruitError::Unavailable(_)
    )
}

pub fn held_uncertain(held: bool, error: Option<&RecruitError>) -> bool {
    held && error.is_some_and(retryable)
}

pub fn held_locked(held: bool, pending: bool, error: Option<&RecruitError>) -> bool {
    held && (pending || error.is_some_and(retryable))
}

pub fn document_held(
    add_held: bool,
    add_error: Option<&RecruitError>,
    bind_held: bool,
    bind_error: Option<&RecruitError>,
) -> bool {
    held_uncertain(add_held, add_error) || held_uncertain(bind_held, bind_error)
}

pub fn conflict_blocked(error: Option<&RecruitError>) -> bool {
    matches!(error, Some(RecruitError::Conflict(_)))
}

pub fn held_without_error(held: bool, error: Option<&RecruitError>) -> bool {
    held && error.is_none()
}

pub fn hide_pending<T>(pending: bool, value: Option<T>) -> Option<T> {
    if pending { None } else { value }
}

pub(crate) fn join_bits(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<&str>>()
        .join(" · ")
}

pub const STAGES: [&str; 7] = [
    "applied",
    "interview",
    "selected",
    "offered",
    "accepted",
    "rejected",
    "withdrawn",
];

pub fn stage_label(status: &str) -> String {
    match status {
        "applied" => "Applied".to_owned(),
        "interview" => "Interview".to_owned(),
        "selected" => "Selected".to_owned(),
        "offered" => "Offered".to_owned(),
        "accepted" => "Accepted".to_owned(),
        "rejected" => "Rejected".to_owned(),
        "withdrawn" => "Withdrawn".to_owned(),
        other => other.to_owned(),
    }
}

pub fn next_step(status: &str) -> Option<&'static str> {
    match status {
        "applied" => Some("Schedule interview"),
        "interview" => Some("Record proposal"),
        "selected" | "offered" => Some("Complete offer"),
        "accepted" => Some("Hired"),
        _ => None,
    }
}

pub fn action_label(action: ApplicationAction) -> &'static str {
    match action {
        ApplicationAction::Interview => "Schedule interview",
        ApplicationAction::Select => "Select candidate",
        ApplicationAction::Reject => "Reject candidate",
        ApplicationAction::Withdraw => "Withdraw candidate",
        ApplicationAction::Reassign => "Reassign owner",
        ApplicationAction::Reschedule => "Reschedule interview",
    }
}

pub fn legal_actions(
    status: &str,
    owner_eligible: Option<bool>,
    proposal_status: Option<&str>,
) -> Vec<ApplicationAction> {
    let mut actions = match status {
        "applied" => vec![
            ApplicationAction::Interview,
            ApplicationAction::Reject,
            ApplicationAction::Withdraw,
            ApplicationAction::Reassign,
        ],
        "interview" => {
            let mut actions = Vec::new();
            if proposal_status == Some("accepted") {
                actions.push(ApplicationAction::Select);
            }
            actions.push(ApplicationAction::Reschedule);
            actions.push(ApplicationAction::Withdraw);
            actions.push(ApplicationAction::Reassign);
            actions
        }
        "selected" => vec![
            ApplicationAction::Withdraw,
            ApplicationAction::Reassign,
        ],
        "offered" => vec![ApplicationAction::Reassign],
        _ => Vec::new(),
    };
    if owner_eligible == Some(false) && !actions.contains(&ApplicationAction::Reassign) {
        actions.push(ApplicationAction::Reassign);
    }
    actions
}

pub fn can_reject(detail: &ApplicationDetail) -> bool {
    matches!(
        (detail.actor_id.as_deref(), detail.created_by.as_deref()),
        (Some(actor), Some(created))
            if !actor.is_empty() && !created.is_empty() && actor != created
    )
}

pub fn purchase_ok(detail: &ApplicationDetail, capability: &str, settlement: bool) -> bool {
    match &detail.purchases {
        None => true,
        Some(controls) => controls.get(capability).is_some_and(|row| {
            if settlement {
                row.settle_existing
            } else {
                row.new_work
            }
        }),
    }
}

pub fn candidate_current(detail: &ApplicationDetail) -> bool {
    match detail.candidate_status.as_deref() {
        None => true,
        Some("active") => match detail.retention_until.as_deref() {
            None => true,
            Some(retention) => {
                let Some(retention_days) =
                    erpx_client::wire::booking::date_days(retention)
                else {
                    return false;
                };
                let Some(now) = erpx_client::now_ms() else {
                    return true;
                };
                retention_days >= now.div_euclid(86_400_000)
            }
        },
        Some(_) => false,
    }
}

pub(crate) fn retention_current(retention: &str) -> bool {
    let Some(days) = erpx_client::wire::booking::date_days(retention) else {
        return false;
    };
    let Some(now) = erpx_client::now_ms() else {
        return true;
    };
    days >= now.div_euclid(86_400_000)
}

pub(crate) fn retention_future(retention: &str) -> bool {
    let Some(days) = erpx_client::wire::booking::date_days(retention) else {
        return false;
    };
    let Some(now) = erpx_client::now_ms() else {
        return true;
    };
    days > now.div_euclid(86_400_000)
}

pub fn legal_actions_for(detail: &ApplicationDetail) -> Vec<ApplicationAction> {
    let allowed = can_reject(detail);
    legal_actions(
        &detail.application.state,
        detail.owner_eligible,
        detail.proposal_status.as_deref(),
    )
    .into_iter()
    .filter(|act| {
        (allowed || *act != ApplicationAction::Reject)
            && (candidate_current(detail)
                || !matches!(
                    act,
                    ApplicationAction::Interview
                        | ApplicationAction::Select
                        | ApplicationAction::Reassign
                        | ApplicationAction::Reschedule
                ))
            && (*act != ApplicationAction::Reassign || !detail.owners.is_empty())
            && purchase_ok(
                detail,
                "recruit.applications",
                matches!(
                    act,
                    ApplicationAction::Withdraw
                        | ApplicationAction::Reject
                        | ApplicationAction::Reassign
                ),
            )
    })
    .collect()
}

pub fn score_of(text: &str) -> Option<i64> {
    let score = text.trim().parse::<i64>().ok()?;
    (0..=10_000).contains(&score).then_some(score)
}

pub fn schedule_of(starts: &str, ends: &str) -> Option<(i64, i64)> {
    let starts = starts.trim().parse::<i64>().ok()?;
    let ends = ends.trim().parse::<i64>().ok()?;
    (starts > 0 && ends > starts).then_some((starts, ends))
}

pub fn score_label(score_bps: i64) -> String {
    format!("{}.{:02}%", score_bps / 100, score_bps % 100)
}

pub fn recommendation_of(value: &str) -> Option<Recommendation> {
    match value {
        "hire" => Some(Recommendation::Hire),
        "hold" => Some(Recommendation::Hold),
        "reject" => Some(Recommendation::Reject),
        _ => None,
    }
}

pub fn recommendation_label(value: &str) -> String {
    match value {
        "hire" => "Hire".to_owned(),
        "hold" => "Hold".to_owned(),
        "reject" => "Reject".to_owned(),
        other => other.to_owned(),
    }
}

pub(crate) fn mint_proposal_key(prefix: &str) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let key = format!("{prefix}{nonce}");
    (8..=180).contains(&key.len()).then_some(key)
}

pub fn currency_of(text: &str) -> Option<String> {
    let text = text.trim();
    (text.len() == 3 && text.bytes().all(|byte| byte.is_ascii_alphabetic()))
        .then(|| text.to_ascii_uppercase())
}

pub fn amount_minor_of(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.is_empty() || text.len() > 32 {
        return None;
    }
    let (whole, fraction) = match text.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (text, None),
    };
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || whole.len() > 18
        || fraction.is_some_and(|seen| {
            seen.is_empty() || seen.len() > 2 || !seen.bytes().all(|byte| byte.is_ascii_digit())
        })
    {
        return None;
    }
    let whole: i64 = whole.parse().ok()?;
    let fraction: i64 = match fraction {
        None => 0,
        Some(value) if value.len() == 1 => value.parse::<i64>().ok()? * 10,
        Some(value) => value.parse().ok()?,
    };
    let amount = whole.checked_mul(100)?.checked_add(fraction)?;
    (amount <= 9_000_000_000_000_000).then_some(amount)
}

pub fn date_ok(text: &str) -> bool {
    let value = text.trim();
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !bytes[..4].iter().all(u8::is_ascii_digit)
        || !bytes[5..7].iter().all(u8::is_ascii_digit)
        || !bytes[8..].iter().all(u8::is_ascii_digit)
    {
        return false;
    }
    let Ok(year) = value[..4].parse::<u32>() else {
        return false;
    };
    let Ok(month) = value[5..7].parse::<u32>() else {
        return false;
    };
    let Ok(day) = value[8..].parse::<u32>() else {
        return false;
    };
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&day)
}

pub fn amount_label(minor: i64, currency: &str) -> String {
    format!("{currency} {}.{:02}", minor / 100, minor % 100)
}

pub fn privacy_status_label(status: &str) -> String {
    match status {
        "active" => "Active".to_owned(),
        "withdrawn" => "Withdrawn".to_owned(),
        "erased" => "Erased".to_owned(),
        other => other.to_owned(),
    }
}

pub fn size_text(bytes: Option<i64>) -> String {
    match bytes {
        Some(value) if value < 0 => "—".to_owned(),
        Some(value) if value < 1024 => format!("{value} B"),
        Some(value) if value < 1024 * 1024 => format!("{} KB", value.saturating_add(1023) / 1024),
        Some(value) => format!("{} MB", value.saturating_add(524_288) / 1_048_576),
        None => "—".to_owned(),
    }
}

pub(crate) fn tile<T>(value: View<T>, count: impl Fn(&T) -> usize) -> (String, String) {
    match value {
        View::Wait => ("…".to_owned(), "Loading".to_owned()),
        View::Fail(error) => ("!".to_owned(), error_line(error)),
        View::Ready(page) => (count(page).to_string(), "First page".to_owned()),
    }
}

pub(crate) fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "rec-head",
            p { class: "rec-eyebrow", "Recruit · {slug}" }
            h1 { class: "rec-title", "{title}" }
        }
    }
}

pub(crate) fn fail_block(error: &RecruitError, retry: Callback<()>) -> Element {
    if *error == RecruitError::Unauthorized {
        rsx! {
            div { class: "rec-signin", role: "alert",
                p { class: "rec-signin-title", "Sign-in required" }
                p { class: "rec-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "rec-btn rec-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "rec-load-error",
                p { class: "rec-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "rec-btn rec-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

pub(crate) fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "rec-empty",
            p { class: "rec-empty-title", "{title}" }
            p { class: "rec-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

#[derive(Clone)]
pub(crate) struct RecPort(pub(crate) Arc<dyn RecruitPort>);

impl PartialEq for RecPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) && self.0.scope_stamp() == other.0.scope_stamp()
    }
}

pub fn flight_stamp(port: &Arc<dyn RecruitPort>) -> String {
    let ptr = Arc::as_ptr(port) as *const () as usize;
    format!("{ptr:x}\u{1f}{}", port.scope_stamp())
}

pub fn stamp_guard<T>(
    started: &str,
    now: &str,
    outcome: Result<T, RecruitError>,
) -> Result<T, RecruitError> {
    if started != now {
        Err(RecruitError::Unavailable(
            "This result belongs to a previous selection. Reload to continue.".into(),
        ))
    } else {
        outcome
    }
}

pub fn scope_key(holding_slug: &str, port: &Arc<dyn RecruitPort>) -> String {
    format!("{holding_slug}\u{1f}{}", flight_stamp(port))
}
