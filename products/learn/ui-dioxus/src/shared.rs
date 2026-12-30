use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, Weak, atomic::{AtomicUsize, Ordering}};
use dioxus::prelude::*;
use crate::port::{LearnError, LearnPort};

pub(crate) const CSS: &str = include_str!("learn.css");

pub(crate) const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";

pub(crate) const PACKAGE_TEXT: &str = "Your current Company package does not include this Learning command.";

const DENIED_TEXT: &str =
    "You do not have permission to do that. Ask your administrator for access to Learning.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub amount: String,
}

pub enum View<'a, T> {
    Wait,
    Fail(&'a LearnError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, LearnError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

static PORT_SCOPES: OnceLock<Mutex<HashMap<usize, (usize, Weak<dyn LearnPort>)>>> =
    OnceLock::new();

static NEXT_PORT_SCOPE: AtomicUsize = AtomicUsize::new(1);

pub fn port_scope(port: &Arc<dyn LearnPort>) -> usize {
    let key = Arc::as_ptr(port).cast::<()>() as usize;
    let mut scopes = PORT_SCOPES
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    scopes.retain(|_, (_, weak)| weak.upgrade().is_some());
    if let Some((id, weak)) = scopes.get(&key) {
        if let Some(live) = weak.upgrade() {
            if Arc::ptr_eq(&live, port) {
                return *id;
            }
        }
    }
    let id = NEXT_PORT_SCOPE.fetch_add(1, Ordering::Relaxed);
    scopes.insert(key, (id, Arc::downgrade(port)));
    id
}

pub fn learn_scope(port: &Arc<dyn LearnPort>, holding_slug: &str, extra: &str) -> String {
    format!(
        "{}\u{1f}{}\u{1f}{}",
        port_scope(port),
        holding_slug.trim(),
        extra.trim()
    )
}

pub fn scoped_view<'a, T>(
    value: Option<&'a (String, Result<T, LearnError>)>,
    scope: &str,
) -> View<'a, T> {
    match value {
        Some((tag, result)) if tag == scope => view(Some(result)),
        _ => View::Wait,
    }
}

pub async fn settle_scope<T, E>(
    current: impl FnOnce() -> String,
    fetched: String,
    out: Result<T, E>,
) -> (String, Result<T, E>) {
    if current() != fetched {
        std::future::pending::<()>().await;
    }
    (fetched, out)
}

pub fn dur_text(minutes: i64) -> String {
    format!("{minutes} min")
}

pub fn score_text(score_bps: Option<i64>) -> String {
    match score_bps {
        None => String::new(),
        Some(bps) => {
            let sign = if bps < 0 { "-" } else { "" };
            let abs = bps.unsigned_abs();
            let whole = abs / 100;
            let rest = abs % 100;
            if rest == 0 {
                format!("{sign}{whole}%")
            } else if rest % 10 == 0 {
                format!("{sign}{whole}.{}%", rest / 10)
            } else {
                format!("{sign}{whole}.{rest:02}%")
            }
        }
    }
}

pub fn error_line(error: &LearnError) -> String {
    match error {
        LearnError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        LearnError::Forbidden => DENIED_TEXT.to_owned(),
        LearnError::PackageRequired => PACKAGE_TEXT.to_owned(),
        LearnError::NotFound => "That record was not found.".to_owned(),
        LearnError::Conflict(message) => message.clone(),
        LearnError::Unavailable(message) => message.clone(),
        LearnError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &LearnError) -> bool {
    matches!(
        error,
        LearnError::Unauthorized | LearnError::Unavailable(_)
    )
}

pub fn replay_held<T>(held: &Option<T>, error: Option<&LearnError>) -> bool {
    held.is_some() && error.is_some_and(retryable)
}

pub fn pick_blocked(held: &[bool]) -> bool {
    held.iter().any(|flag| *flag)
}

pub fn submit_busy(pending: bool) -> bool {
    pending
}

#[derive(Clone)]
pub struct LearnGuard {
    pub dirty: Signal<bool>,
    pub pending: Signal<bool>,
    pub release: Signal<u64>,
}

pub(crate) fn learn_sync_guard(guard: &Option<LearnGuard>, dirty: bool) {
    if let Some(mut dirty_sig) = guard.as_ref().map(|guard| guard.dirty) {
        if *dirty_sig.peek() != dirty {
            dirty_sig.set(dirty);
        }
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

pub(crate) fn text_ok(value: &str, min: usize, max: usize) -> bool {
    let trimmed = value.trim();
    (min..=max).contains(&trimmed.chars().count()) && !trimmed.contains('\0')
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
        div { class: "lrn-head",
            p { class: "lrn-eyebrow", "Learn · {slug}" }
            h1 { class: "lrn-title", "{title}" }
        }
    }
}

pub(crate) fn fail_block(error: &LearnError, retry: Callback<()>) -> Element {
    if *error == LearnError::Unauthorized {
        rsx! {
            div { class: "lrn-signin", role: "alert",
                p { class: "lrn-signin-title", "Sign-in required" }
                p { class: "lrn-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "lrn-btn lrn-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "lrn-load-error",
                p { class: "lrn-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "lrn-btn lrn-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

pub(crate) fn fail_plain(error: &LearnError) -> Element {
    if *error == LearnError::Unauthorized {
        rsx! {
            div { class: "lrn-signin", role: "alert",
                p { class: "lrn-signin-title", "Sign-in required" }
                p { class: "lrn-muted", "{SIGN_IN_TEXT}" }
            }
        }
    } else {
        rsx! {
            div { class: "lrn-load-error",
                p { class: "lrn-error", role: "alert", "{error_line(error)}" }
            }
        }
    }
}

pub(crate) fn held_stale_block(dismiss: Callback<()>) -> Element {
    rsx! {
        div { class: "lrn-notice", role: "alert",
            p { class: "lrn-notice-title", "Result unconfirmed" }
            p { class: "lrn-muted", "The last attempt may have been saved, but it can no longer be replayed safely now that the record has changed. Dismiss it to continue with a fresh attempt." }
            div { class: "lrn-actions",
                button {
                    class: "lrn-btn lrn-btn-ghost",
                    onclick: move |_| dismiss.call(()),
                    "Dismiss"
                }
            }
        }
    }
}

pub(crate) fn dash(value: &str) -> String {
    if value.trim().is_empty() {
        "—".to_owned()
    } else {
        value.to_owned()
    }
}

pub(crate) fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "lrn-empty",
            p { class: "lrn-empty-title", "{title}" }
            p { class: "lrn-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}
