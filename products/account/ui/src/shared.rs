use dioxus::prelude::*;

use crate::port::AccountError;

pub(crate) const CSS: &str = include_str!("account.css");
pub(crate) const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";
pub(crate) const SECURE_KEY_TEXT: &str = "Secure request key is unavailable. Reload the page, then try again.";

pub fn error_line(error: &AccountError) -> String {
    match error {
        AccountError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        AccountError::NotFound => "That record was not found.".to_owned(),
        AccountError::Conflict(message) => {
            if message.trim().is_empty() {
                "This record changed. Refresh and review again.".to_owned()
            } else {
                message.clone()
            }
        }
        AccountError::Unavailable(message) => message.clone(),
        AccountError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &AccountError) -> bool {
    matches!(
        error,
        AccountError::Unauthorized | AccountError::Conflict(_) | AccountError::Unavailable(_)
    )
}

pub fn clears_attempt(error: &AccountError) -> bool {
    !retryable(error) || matches!(error, AccountError::Conflict(_))
}

pub fn mint_key(namespace: &str, parts: &[&str]) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let mut parts: Vec<&str> = parts.to_vec();
    parts.push(&nonce);
    let key = erpx_client::wire::command_key(namespace, &parts);
    erpx_client::wire::valid_command_key(&key).then_some(key)
}

pub(crate) fn email_ok(email: &str) -> bool {
    if !email.is_ascii() {
        return false;
    }
    let value = email.trim().to_lowercase();
    let mut pieces = value.split('@');
    let local = pieces.next().unwrap_or_default();
    let domain = pieces.next().unwrap_or_default();
    if value.len() > 320
        || local.is_empty()
        || local.len() > 64
        || domain.is_empty()
        || !domain.contains('.')
        || pieces.next().is_some()
        || value.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return false;
    }
    let local_allowed =
        |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'\'' | b'+' | b'-');
    let local_valid = local
        .split('.')
        .all(|piece| !piece.is_empty() && piece.bytes().all(local_allowed))
        && local
            .as_bytes()
            .last()
            .is_some_and(|byte| local_allowed(*byte) && *byte != b'\'');
    let mut labels = domain.rsplit('.');
    let top = labels.next().unwrap_or_default();
    let tail = labels.collect::<Vec<_>>();
    local_valid
        && top.len() >= 2
        && top.bytes().all(|byte| byte.is_ascii_alphabetic())
        && !tail.is_empty()
        && tail.iter().all(|label| {
            !label.is_empty()
                && label.as_bytes()[0].is_ascii_alphanumeric()
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}

pub fn email_issue(email: &str) -> Option<String> {
    if email_ok(email) {
        None
    } else {
        Some("Enter a valid email address.".to_owned())
    }
}

pub fn sign_in_issue(email: &str, password: &str) -> Option<String> {
    if let Some(message) = email_issue(email) {
        return Some(message);
    }
    if password.encode_utf16().count() > 128 {
        return Some("Use a password of at most 128 characters.".to_owned());
    }
    if password.is_empty() || password.len() > 4096 {
        return Some("Enter your password.".to_owned());
    }
    None
}

pub fn sign_in_error_line(error: &AccountError) -> String {
    match error {
        AccountError::Unauthorized => {
            "Check your email, password or approved Directory sign-in.".to_owned()
        }
        other => error_line(other),
    }
}

pub(crate) fn head(title: &str) -> Element {
    rsx! {
        header { class: "acc-head",
            p { class: "acc-eyebrow", "Account" }
            h1 { class: "acc-title", "{title}" }
        }
    }
}

