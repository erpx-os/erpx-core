use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{CustomerError, CustomerPort};

pub(crate) const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";

#[derive(Clone)]
pub(crate) struct DocPort(pub(crate) Arc<dyn CustomerPort>);

impl PartialEq for DocPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub enum View<'a, T> {
    Wait,
    Fail(&'a CustomerError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, CustomerError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn error_line(error: &CustomerError) -> String {
    match error {
        CustomerError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        CustomerError::NotFound => "That record was not found.".to_owned(),
        CustomerError::Conflict(message) => message.clone(),
        CustomerError::Unavailable(message) => message.clone(),
        CustomerError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &CustomerError) -> bool {
    matches!(
        error,
        CustomerError::Unauthorized | CustomerError::Unavailable(_)
    )
}

pub fn definitive_rejection(error: &CustomerError) -> bool {
    matches!(
        error,
        CustomerError::Conflict(_) | CustomerError::Invalid(_) | CustomerError::NotFound
    )
}

pub fn refreshable(error: &CustomerError) -> bool {
    definitive_rejection(error) || *error == CustomerError::Unauthorized
}

pub(crate) fn fail_block(error: &CustomerError, retry: Callback<()>) -> Element {
    if *error == CustomerError::Unauthorized {
        rsx! {
            div { class: "cus-signin", role: "alert",
                p { class: "cus-signin-title", "Sign-in required" }
                p { class: "cus-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "cus-btn cus-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "cus-load-error",
                p { class: "cus-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "cus-btn cus-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}
