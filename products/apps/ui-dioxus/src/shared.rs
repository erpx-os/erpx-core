use std::collections::BTreeMap;

use dioxus::prelude::*;

use crate::port::AppsError;

const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub meta: String,
}

pub enum View<'a, T> {
    Wait,
    Fail(&'a AppsError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, AppsError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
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

pub fn retryable(error: &AppsError) -> bool {
    matches!(
        error,
        AppsError::Unauthorized
            | AppsError::Forbidden(_)
            | AppsError::BroadcastScope(_)
            | AppsError::Unavailable(_)
    )
}

pub type CommentKey = (String, String);

static COMMENT_REVISIONS: GlobalSignal<BTreeMap<CommentKey, u64>> =
    GlobalSignal::new(|| BTreeMap::<CommentKey, u64>::new());

pub fn revision_of(map: &BTreeMap<CommentKey, u64>, key: &CommentKey) -> u64 {
    map.get(key).copied().unwrap_or(0)
}

pub fn bump_revision(map: &mut BTreeMap<CommentKey, u64>, key: &CommentKey) {
    let next = map.get(key).copied().unwrap_or(0) + 1;
    map.insert(key.clone(), next);
}

pub(crate) fn shared_revision(key: &CommentKey) -> u64 {
    let store = COMMENT_REVISIONS.read();
    revision_of(&store, key)
}

pub(crate) fn bump_shared_revision(key: &CommentKey) {
    let mut store = COMMENT_REVISIONS.write();
    bump_revision(&mut store, key);
}

pub fn finds(row: &Row, query: &str) -> bool {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return true;
    }
    [
        row.id.as_str(),
        row.title.as_str(),
        row.sub.as_str(),
        row.meta.as_str(),
    ]
    .iter()
    .any(|field| field.to_lowercase().contains(&needle))
}

pub fn showing_line(shown: usize, total: Option<usize>, one: &str, many: &str) -> String {
    match total {
        Some(total) if total != shown => {
            let noun = if total == 1 { one } else { many };
            format!("Showing {shown} of {total} {noun}")
        }
        _ => {
            let noun = if shown == 1 { one } else { many };
            format!("Showing {shown} {noun}")
        }
    }
}

pub(crate) fn fail_block(error: &AppsError, retry: Callback<()>) -> Element {
    if *error == AppsError::Unauthorized {
        rsx! {
            div { class: "app-signin", role: "alert",
                p { class: "app-signin-title", "Sign-in required" }
                p { class: "app-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "app-btn app-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "app-load-error",
                p { class: "app-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "app-btn app-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

pub fn menu_stamp(slug: &str, port_stamp: &str) -> String {
    let mut stamp = slug.to_owned();
    stamp.push('\u{1f}');
    stamp.push_str(port_stamp);
    stamp
}

pub fn browse_cleared(error: Option<&AppsError>) -> bool {
    matches!(
        error,
        Some(AppsError::Unauthorized | AppsError::Forbidden(_) | AppsError::BroadcastScope(_))
    )
}

pub fn list_cleared(error: Option<&AppsError>) -> bool {
    matches!(
        error,
        Some(AppsError::Unauthorized | AppsError::Forbidden(_) | AppsError::BroadcastScope(_))
    )
}

pub fn latch_after(previous: bool, error: Option<&AppsError>, success: bool) -> bool {
    if success {
        return false;
    }
    match error {
        Some(AppsError::Unavailable(_)) => true,
        Some(
            AppsError::Invalid(_)
            | AppsError::Conflict(_)
            | AppsError::Forbidden(_)
            | AppsError::BroadcastScope(_)
            | AppsError::NotFound,
        ) => false,
        _ => previous,
    }
}
