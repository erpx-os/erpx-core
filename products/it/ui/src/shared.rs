use crate::port::ItError;

pub(crate) const SIGN_IN_TEXT: &str = "Sign-in required — your session has expired, or this area is not open to your access. Sign in again, then try again.";

pub enum View<'a, T> {
    Wait,
    Fail(&'a ItError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, ItError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub(crate) fn offline_text(error: &ItError) -> Option<String> {
    let message = match error {
        ItError::Unavailable(message) | ItError::Uncertain(message) => message,
        _ => return None,
    };
    if !raw_transport(message) {
        return None;
    }
    Some(match error {
        ItError::Uncertain(_) => {
            "This change may not have completed because the connection was lost. Reconnect, then review before trying again."
                .to_owned()
        }
        _ => "You appear to be offline. Reconnect, then try again.".to_owned(),
    })
}

fn raw_transport(message: &str) -> bool {
    let text = message.trim();
    text.is_empty()
        || text.contains("browser request failed")
        || text.contains("JsValue(")
        || text.contains("NetworkError")
        || text.contains("XMLHttpRequest")
}

pub fn error_line(error: &ItError) -> String {
    if let Some(text) = offline_text(error) {
        return text;
    }
    match error {
        ItError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        ItError::Denied(message) if !message.trim().is_empty() => message.clone(),
        ItError::Denied(_) => "Permission denied.".to_owned(),
        ItError::NotFound => "That record was not found.".to_owned(),
        ItError::Unavailable(message) => message.clone(),
        ItError::Invalid(message) => message.clone(),
        ItError::Conflict(message) => message.clone(),
        ItError::Uncertain(message) => message.clone(),
    }
}

pub fn retryable(error: &ItError) -> bool {
    matches!(
        error,
        ItError::Unauthorized | ItError::Unavailable(_) | ItError::Uncertain(_)
    )
}

pub fn write_uncertain(error: &ItError) -> bool {
    matches!(error, ItError::Uncertain(_) | ItError::Unavailable(_))
}

pub fn write_locked(error: &ItError) -> bool {
    write_uncertain(error) || matches!(error, ItError::Conflict(_))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grant {
    Pending,
    Granted,
    Denied,
    Unknown,
}

pub fn tile_open(grant: Grant) -> bool {
    grant != Grant::Denied
}

pub fn section_open(grant: Grant) -> bool {
    grant == Grant::Granted
}

pub fn section_retry(grant: Grant) -> bool {
    grant == Grant::Unknown
}
