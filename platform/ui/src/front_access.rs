use std::sync::Arc;

use dioxus::prelude::*;
use erpx_client::Transport;

pub const SIGN_IN_PATH: &str = "/api/auth/sign-in/email";
pub const SEND_VERIFICATION_PATH: &str = "/api/auth/send-verification-email";
pub const VERIFY_EMAIL_PATH: &str = "/api/auth/verify-email";
pub const DEFAULT_FRONT_HOME: &str = "/";
pub const DEFAULT_LOGIN_HREF: &str = "/login";
pub const DEFAULT_FORGOT_HREF: &str = "/forgot-password";
pub const DEFAULT_VERIFY_HREF: &str = "/verify-email";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccessError {
    InvalidEmail,
    PasswordTooLong,
    PasswordInvalid,
    InvalidCredentials,
    ProofUnavailable,
    DeviceChanged,
    InvalidReturn,
    WrongHost,
    Throttled,
    Unavailable,
    Offline,
}

pub fn access_error_copy(error: AccessError) -> &'static str {
    match error {
        AccessError::InvalidEmail => "Enter a valid email address.",
        AccessError::PasswordTooLong => "Use a password of at most 128 characters.",
        AccessError::PasswordInvalid => "Enter a password of at most 4096 bytes.",
        AccessError::InvalidCredentials => {
            "Check your email, password or approved Directory sign-in."
        }
        AccessError::ProofUnavailable => {
            "This link expired, was replaced or was already used. Request a new link."
        }
        AccessError::DeviceChanged => {
            "Your saved accounts changed. Review the current accounts and try again."
        }
        AccessError::InvalidReturn => "Choose a valid page to return to, then try again.",
        AccessError::WrongHost => {
            "This page isn't available from this host. Open the Account page, then try again."
        }
        AccessError::Throttled => "Too many attempts. Wait a few minutes, then try again.",
        AccessError::Unavailable => {
            "The request could not be completed. Check your details and try again."
        }
        AccessError::Offline => "Unable to reach Account. Check your connection, then try again.",
    }
}

pub trait FrontAccessPort: Send + Sync {
    fn sign_in(
        &self,
        email: &str,
        password: &str,
        callback_url: Option<&str>,
    ) -> Result<(), AccessError>;
    fn send_verification(
        &self,
        email: &str,
        callback_url: Option<&str>,
    ) -> Result<(), AccessError>;
    fn verify_email(&self, token: &str, callback_url: Option<&str>) -> Result<(), AccessError>;
}

#[derive(Clone)]
pub struct FrontPort(pub Arc<dyn FrontAccessPort>);

impl PartialEq for FrontPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn valid_email(value: &str) -> bool {
    if !value.is_ascii()
        || value.is_empty()
        || value.len() > 320
        || value
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return false;
    }
    let Some((local, domain)) = value.split_once('@') else {
        return false;
    };
    if domain.contains('@') || domain.is_empty() || !domain.contains('.') {
        return false;
    }
    let local_allowed =
        |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'\'' | b'+' | b'-');
    if local.is_empty()
        || local.len() > 64
        || !local
            .split('.')
            .all(|piece| !piece.is_empty() && piece.bytes().all(local_allowed))
        || !local
            .bytes()
            .last()
            .is_some_and(|byte| local_allowed(byte) && byte != b'\'')
    {
        return false;
    }
    let mut labels = domain.rsplit('.');
    let top = labels.next().unwrap_or_default();
    if top.len() < 2 || !top.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return false;
    }
    labels.all(|label| {
        !label.is_empty()
            && label.as_bytes()[0].is_ascii_alphanumeric()
            && label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    })
}

pub fn valid_return_path(value: &str) -> bool {
    if value.encode_utf16().count() > 4096 || !value.starts_with('/') || value.starts_with("//") {
        return false;
    }
    if value.chars().any(|ch| {
        matches!(
            ch,
            '\\' | '\u{0000}'..='\u{001f}'
                | '\u{007f}'
                | '\u{0020}'
                | '\u{00a0}'
                | '\u{1680}'
                | '\u{2000}'..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
        )
    }) {
        return false;
    }
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() {
                return false;
            }
            let Some(byte) = std::str::from_utf8(&bytes[index + 1..index + 3])
                .ok()
                .and_then(|part| u8::from_str_radix(part, 16).ok())
            else {
                return false;
            };
            decoded.push(byte);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    let Ok(text) = String::from_utf8(decoded) else {
        return false;
    };
    !(text.starts_with("//")
        || text
            .chars()
            .any(|ch| matches!(ch, '\\' | '\u{0000}'..='\u{001f}' | '\u{007f}')))
}

fn decode_key(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = |byte: u8| -> Option<u8> {
                    match byte {
                        b'0'..=b'9' => Some(byte - b'0'),
                        b'a'..=b'f' => Some(byte - b'a' + 10),
                        b'A'..=b'F' => Some(byte - b'A' + 10),
                        _ => None,
                    }
                };
                match (hex(bytes[index + 1]), hex(bytes[index + 2])) {
                    (Some(high), Some(low)) => {
                        out.push(high * 16 + low);
                        index += 3;
                    }
                    _ => {
                        out.push(bytes[index]);
                        index += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn params_have_secret(params: &str) -> bool {
    params.split('&').filter(|pair| !pair.is_empty()).any(|pair| {
        let name = decode_key(pair.split('=').next().unwrap_or(pair));
        name.eq_ignore_ascii_case("token") || name.eq_ignore_ascii_case("error")
    })
}

fn secret_param_present(value: &str) -> bool {
    let (path, fragment) = match value.split_once('#') {
        Some((path, fragment)) => (path, Some(fragment)),
        None => (value, None),
    };
    if let Some((_, query)) = path.split_once('?') {
        if params_have_secret(query) {
            return true;
        }
    }
    if let Some(fragment) = fragment {
        let params = match fragment.split_once('?') {
            Some((_, query)) => query,
            None => fragment.strip_prefix('/').unwrap_or(fragment),
        };
        if params_have_secret(params) {
            return true;
        }
    }
    false
}

fn safe_href(value: Option<&str>, fallback: &str) -> String {
    let Some(value) = value else {
        return fallback.to_owned();
    };
    let value = value.trim();
    if valid_return_path(value) && !secret_param_present(value) {
        value.to_owned()
    } else {
        fallback.to_owned()
    }
}

fn password_error(value: &str) -> Option<AccessError> {
    if value.encode_utf16().count() > 128 {
        return Some(AccessError::PasswordTooLong);
    }
    if value.is_empty() || value.len() > 4096 {
        return Some(AccessError::PasswordInvalid);
    }
    None
}

fn valid_token(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn quoted(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if ch.is_control() => out.push_str(&format!("\\u{:04x}", ch as u32)),
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn skip_ws(bytes: &[u8], index: &mut usize) {
    while *index < bytes.len() && matches!(bytes[*index], b' ' | b'\t' | b'\n' | b'\r') {
        *index += 1;
    }
}

fn read_str(bytes: &[u8], index: &mut usize) -> Option<(usize, usize)> {
    if bytes.get(*index) != Some(&b'"') {
        return None;
    }
    *index += 1;
    let start = *index;
    let mut escaped = false;
    while *index < bytes.len() {
        match bytes[*index] {
            b'\\' if !escaped => escaped = true,
            b'"' if !escaped => {
                let range = (start, *index);
                *index += 1;
                return Some(range);
            }
            _ => escaped = false,
        }
        *index += 1;
    }
    None
}

fn skip_val(bytes: &[u8], index: &mut usize) -> bool {
    skip_ws(bytes, index);
    match bytes.get(*index) {
        Some(b'"') => read_str(bytes, index).is_some(),
        Some(b'{') | Some(b'[') => {
            let mut depth = 0usize;
            let mut in_str = false;
            let mut escaped = false;
            while *index < bytes.len() {
                let byte = bytes[*index];
                if in_str {
                    if escaped {
                        escaped = false;
                    } else if byte == b'\\' {
                        escaped = true;
                    } else if byte == b'"' {
                        in_str = false;
                    }
                } else {
                    match byte {
                        b'"' => in_str = true,
                        b'{' | b'[' => depth += 1,
                        b'}' | b']' => {
                            depth = depth.saturating_sub(1);
                            *index += 1;
                            if depth == 0 {
                                return true;
                            }
                            continue;
                        }
                        _ => {}
                    }
                }
                *index += 1;
            }
            false
        }
        Some(_) => {
            while *index < bytes.len() && !matches!(bytes[*index], b',' | b'}' | b']') {
                *index += 1;
            }
            true
        }
        None => false,
    }
}

fn top_range(body: &str, key: &str) -> Option<(usize, usize)> {
    let bytes = body.as_bytes();
    let mut index = 0;
    skip_ws(bytes, &mut index);
    if bytes.get(index) != Some(&b'{') {
        return None;
    }
    index += 1;
    loop {
        skip_ws(bytes, &mut index);
        if bytes.get(index) == Some(&b'}') {
            return None;
        }
        let (start, end) = read_str(bytes, &mut index)?;
        let is_key = &bytes[start..end] == key.as_bytes();
        skip_ws(bytes, &mut index);
        if bytes.get(index) != Some(&b':') {
            return None;
        }
        index += 1;
        skip_ws(bytes, &mut index);
        let value_start = index;
        if !skip_val(bytes, &mut index) {
            return None;
        }
        let value_end = index;
        if is_key {
            return Some((value_start, value_end));
        }
        skip_ws(bytes, &mut index);
        match bytes.get(index) {
            Some(b',') => index += 1,
            _ => return None,
        }
    }
}

fn operation_ok(body: &str) -> bool {
    let Some((start, end)) = top_range(body, "status") else {
        return false;
    };
    body[start..end].trim() == "true"
}

fn user_ok(body: &str) -> bool {
    let Some((start, end)) = top_range(body, "user") else {
        return false;
    };
    let inner = &body[start..end];
    let trimmed = inner.trim();
    if !trimmed.starts_with('{') || !trimmed.ends_with('}') {
        return false;
    }
    let email_ok = top_range(inner, "email").is_some_and(|(from, to)| {
        let value = inner[from..to].trim();
        value.len() > 2 && value.starts_with('"') && value.ends_with('"')
    });
    let verified_ok = top_range(inner, "emailVerified")
        .is_some_and(|(from, to)| matches!(inner[from..to].trim(), "true" | "false"));
    email_ok && verified_ok
}

fn map_error(status: u16, body: &str) -> AccessError {
    let (code, _) = erpx_client::wire::error_fields(body);
    match code.as_deref() {
        Some("INVALID_EMAIL_OR_PASSWORD") if status == 401 => return AccessError::InvalidCredentials,
        Some("ACCOUNT_PROOF_UNAVAILABLE") if status == 401 => return AccessError::ProofUnavailable,
        Some("DEVICE_ACCOUNTS_CHANGED") if status == 409 => return AccessError::DeviceChanged,
        Some("INVALID_EMAIL") if status == 400 => return AccessError::InvalidEmail,
        Some("PASSWORD_TOO_LONG") if status == 400 => return AccessError::PasswordTooLong,
        Some("INVALID_PASSWORD") if status == 400 => return AccessError::PasswordInvalid,
        Some("INVALID_DEVICE_REVISION") if status == 400 => return AccessError::DeviceChanged,
        Some("INVALID_VERIFICATION_LINK") if status == 400 => {
            return AccessError::ProofUnavailable;
        }
        Some("INVALID_RETURN_PATH") if status == 400 => return AccessError::InvalidReturn,
        Some("INVALID_ORIGIN") if status == 403 => return AccessError::WrongHost,
        _ => {}
    }
    match status {
        404 => AccessError::WrongHost,
        429 => AccessError::Throttled,
        _ => AccessError::Unavailable,
    }
}

#[allow(dead_code)]
pub struct HttpFrontAccess<T: Transport> {
    origin: String,
    authority: String,
    transport: T,
}

impl<T: Transport> HttpFrontAccess<T> {
    pub fn new(origin: &str, transport: T) -> Option<Self> {
        let origin = crate::account_recovery::valid_account_origin(origin)?;
        let authority = origin.split_once("://").map(|(_, rest)| rest.to_owned())?;
        Some(Self {
            origin,
            authority,
            transport,
        })
    }

    pub fn origin(&self) -> &str {
        &self.origin
    }

    fn post(&self, path: &str, body: &str, ok: fn(&str) -> bool) -> Result<(), AccessError> {
        let mut headers: Vec<(String, String)> = vec![
            ("content-type".to_owned(), "application/json".to_owned()),
            ("accept".to_owned(), "application/json".to_owned()),
        ];
        #[cfg(not(target_arch = "wasm32"))]
        headers.push(("origin".to_owned(), self.origin.clone()));
        #[cfg(not(target_arch = "wasm32"))]
        headers.push(("host".to_owned(), self.authority.clone()));
        let url = format!("{}{path}", self.origin);
        let reply = self
            .transport
            .post(&url, &headers, body)
            .map_err(|_| AccessError::Offline)?;
        if (200..300).contains(&reply.status) {
            return if ok(&reply.body) {
                Ok(())
            } else {
                Err(AccessError::Unavailable)
            };
        }
        Err(map_error(reply.status, &reply.body))
    }
}

fn checked_callback(callback_url: Option<&str>) -> Result<Option<&str>, AccessError> {
    match callback_url {
        Some(value) if !valid_return_path(value) || secret_param_present(value) => {
            Err(AccessError::InvalidReturn)
        }
        other => Ok(other),
    }
}

impl<T: Transport + Send + Sync> FrontAccessPort for HttpFrontAccess<T> {
    fn sign_in(
        &self,
        email: &str,
        password: &str,
        callback_url: Option<&str>,
    ) -> Result<(), AccessError> {
        let email = email.trim();
        if !valid_email(email) {
            return Err(AccessError::InvalidEmail);
        }
        if let Some(error) = password_error(password) {
            return Err(error);
        }
        let callback_url = checked_callback(callback_url)?;
        let mut body = format!(
            "{{\"email\":{},\"password\":{}",
            quoted(email),
            quoted(password)
        );
        if let Some(callback_url) = callback_url {
            body.push_str(&format!(",\"callbackURL\":{}", quoted(callback_url)));
        }
        body.push('}');
        self.post(SIGN_IN_PATH, &body, user_ok)
    }

    fn send_verification(
        &self,
        email: &str,
        callback_url: Option<&str>,
    ) -> Result<(), AccessError> {
        let email = email.trim();
        if !valid_email(email) {
            return Err(AccessError::InvalidEmail);
        }
        let callback_url = checked_callback(callback_url)?;
        let mut body = format!("{{\"email\":{}", quoted(email));
        if let Some(callback_url) = callback_url {
            body.push_str(&format!(",\"callbackURL\":{}", quoted(callback_url)));
        }
        body.push('}');
        self.post(SEND_VERIFICATION_PATH, &body, operation_ok)
    }

    fn verify_email(&self, token: &str, callback_url: Option<&str>) -> Result<(), AccessError> {
        let token = token.trim();
        if !valid_token(token) {
            return Err(AccessError::ProofUnavailable);
        }
        let callback_url = checked_callback(callback_url)?;
        let mut body = format!("{{\"token\":{}", quoted(token));
        if let Some(callback_url) = callback_url {
            body.push_str(&format!(",\"callbackURL\":{}", quoted(callback_url)));
        }
        body.push('}');
        self.post(VERIFY_EMAIL_PATH, &body, user_ok)
    }
}

pub fn front_port<T: Transport + Send + Sync + 'static>(
    origin: &str,
    transport: T,
) -> Option<FrontPort> {
    HttpFrontAccess::new(origin, transport).map(|port| FrontPort(Arc::new(port)))
}

pub fn live_front_access(origin: &str) -> Option<FrontPort> {
    front_port(origin, crate::foundation::account_transport(origin))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LoginState {
    Idle,
    Busy,
    Done,
    Failed(AccessError),
}

fn submit_login(
    port: FrontPort,
    mut email: Signal<String>,
    mut password: Signal<String>,
    mut state: Signal<LoginState>,
    callback_url: Option<String>,
) {
    if matches!(*state.read(), LoginState::Busy | LoginState::Done) {
        return;
    }
    let value = email.read().trim().to_owned();
    let secret = password.read().clone();
    password.set(String::new());
    state.set(LoginState::Busy);
    match port.0.sign_in(&value, &secret, callback_url.as_deref()) {
        Ok(()) => {
            email.set(String::new());
            state.set(LoginState::Done);
        }
        Err(error) => state.set(LoginState::Failed(error)),
    }
}

#[component]
pub fn Login(
    port: FrontPort,
    next: Option<String>,
    forgot_href: Option<String>,
    verify_href: Option<String>,
    session_expired: Option<bool>,
) -> Element {
    let mut email = use_signal(String::new);
    let mut password = use_signal(String::new);
    let mut state = use_signal(|| LoginState::Idle);
    let home = safe_href(next.as_deref(), DEFAULT_FRONT_HOME);
    let forgot = safe_href(forgot_href.as_deref(), DEFAULT_FORGOT_HREF);
    let verify = safe_href(verify_href.as_deref(), DEFAULT_VERIFY_HREF);
    let expired = session_expired.unwrap_or(false);
    let callback_url = (home != DEFAULT_FRONT_HOME).then(|| home.clone());
    let state_now = *state.read();
    let busy = state_now == LoginState::Busy;
    let done = state_now == LoginState::Done;
    let failed = match state_now {
        LoginState::Failed(error) => Some(error),
        _ => None,
    };
    let email_now = email.read().clone();
    let password_now = password.read().clone();
    let button_label = if busy { "Signing in…" } else { "Sign in" };
    let submit_port = port.clone();
    let submit_next = callback_url.clone();
    let email_port = port.clone();
    let email_next = callback_url.clone();
    let password_port = port.clone();
    let password_next = callback_url.clone();
    rsx! {
        section { class: "fx-card", aria_label: "Staff sign in",
            p { class: "fx-eyebrow", "Staff account" }
            h2 { class: "fx-h2", "Staff sign in" }
            if done {
                div { class: "fx-empty", role: "status", aria_live: "polite",
                    p { class: "fx-empty-title", "Signed in" }
                    p { class: "fx-muted", "Your session is ready on this device." }
                    div { class: "fx-actions",
                        a { class: "fx-btn fx-btn-primary", href: "{home}", "Continue" }
                    }
                }
            } else {
                if expired {
                    p { class: "fx-muted", role: "status", aria_live: "polite",
                        "Your session has expired. Sign in again, then try again."
                    }
                }
                div { class: "fx-field",
                    label { class: "fx-label", r#for: "fa-email", "Work email" }
                    input {
                        id: "fa-email",
                        class: "fx-input",
                        r#type: "email",
                        autocomplete: "username",
                        inputmode: "email",
                        placeholder: "you@company.com",
                        disabled: busy,
                        value: "{email_now}",
                        oninput: move |evt| {
                            email.set(evt.value());
                            if matches!(*state.read(), LoginState::Failed(_)) {
                                state.set(LoginState::Idle);
                            }
                        },
                        onkeydown: move |evt| {
                            if evt.key() == Key::Named(NamedKey::Enter) {
                                evt.prevent_default();
                                submit_login(email_port.clone(), email, password, state, email_next.clone());
                            }
                        },
                    }
                }
                div { class: "fx-field",
                    label { class: "fx-label", r#for: "fa-password", "Password" }
                    input {
                        id: "fa-password",
                        class: "fx-input",
                        r#type: "password",
                        autocomplete: "current-password",
                        disabled: busy,
                        value: "{password_now}",
                        oninput: move |evt| {
                            password.set(evt.value());
                            if matches!(*state.read(), LoginState::Failed(_)) {
                                state.set(LoginState::Idle);
                            }
                        },
                        onkeydown: move |evt| {
                            if evt.key() == Key::Named(NamedKey::Enter) {
                                evt.prevent_default();
                                submit_login(password_port.clone(), email, password, state, password_next.clone());
                            }
                        },
                    }
                    p { class: "fx-muted", "Access is based on your assigned workspace and role." }
                }
                if let Some(error) = failed {
                    p { class: "fx-error", role: "alert", "{access_error_copy(error)}" }
                }
                div { class: "fx-actions",
                    button {
                        class: "fx-btn fx-btn-primary",
                        r#type: "button",
                        disabled: busy,
                        onclick: move |_| {
                            submit_login(submit_port.clone(), email, password, state, submit_next.clone());
                        },
                        "{button_label}"
                    }
                    a { class: "fx-btn fx-btn-ghost", href: "{forgot}", "Forgot password?" }
                    a { class: "fx-btn fx-btn-ghost", href: "{verify}", "Verify email" }
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum VerifyState {
    Idle,
    Busy,
    Sent,
    Done,
    Dead,
    Failed(AccessError),
}

fn submit_send(
    port: FrontPort,
    mut email: Signal<String>,
    mut state: Signal<VerifyState>,
    callback_url: String,
) {
    if matches!(
        *state.read(),
        VerifyState::Busy | VerifyState::Sent | VerifyState::Done
    ) {
        return;
    }
    let value = email.read().trim().to_owned();
    state.set(VerifyState::Busy);
    match port.0.send_verification(&value, Some(&callback_url)) {
        Ok(()) => {
            email.set(String::new());
            state.set(VerifyState::Sent);
        }
        Err(error) => state.set(VerifyState::Failed(error)),
    }
}

fn submit_verify(
    port: FrontPort,
    mut token: Signal<String>,
    mut state: Signal<VerifyState>,
    callback_url: String,
) {
    if matches!(
        *state.read(),
        VerifyState::Busy | VerifyState::Done | VerifyState::Dead
    ) {
        return;
    }
    let value = token.read().trim().to_owned();
    state.set(VerifyState::Busy);
    match port.0.verify_email(&value, Some(&callback_url)) {
        Ok(()) => {
            token.set(String::new());
            state.set(VerifyState::Done);
        }
        Err(AccessError::ProofUnavailable) => {
            token.set(String::new());
            state.set(VerifyState::Dead);
        }
        Err(error) => state.set(VerifyState::Failed(error)),
    }
}

#[component]
pub fn VerifyEmail(
    port: FrontPort,
    token: Option<String>,
    invalid_link: Option<bool>,
    callback_url: Option<String>,
    sign_in_href: Option<String>,
    verify_href: Option<String>,
) -> Element {
    let has_token = token
        .as_deref()
        .is_some_and(|value| !value.trim().is_empty());
    let starts_dead = invalid_link.unwrap_or(false)
        || (has_token && !valid_token(token.as_deref().unwrap_or_default().trim()));
    let token_sig = use_signal(|| token.clone().unwrap_or_default());
    let mut email = use_signal(String::new);
    let mut state = use_signal(|| {
        if starts_dead {
            VerifyState::Dead
        } else {
            VerifyState::Idle
        }
    });
    let home = safe_href(callback_url.as_deref(), DEFAULT_FRONT_HOME);
    let sign_in = safe_href(sign_in_href.as_deref(), DEFAULT_LOGIN_HREF);
    let verify = safe_href(verify_href.as_deref(), DEFAULT_VERIFY_HREF);
    let state_now = *state.read();
    let busy = state_now == VerifyState::Busy;
    let sent = state_now == VerifyState::Sent;
    let done = state_now == VerifyState::Done;
    let dead = state_now == VerifyState::Dead;
    let failed = match state_now {
        VerifyState::Failed(error) => Some(error),
        _ => None,
    };
    let email_now = email.read().clone();
    let button_label = if busy {
        "Sending…"
    } else {
        "Resend verification link"
    };
    let send_port = port.clone();
    let send_home = home.clone();
    let input_port = port.clone();
    let input_home = home.clone();
    let verify_port = port.clone();
    let verify_home = home.clone();
    rsx! {
        section { class: "fx-card", aria_label: "Email verification",
            p { class: "fx-eyebrow", "Staff account" }
            h2 { class: "fx-h2", "Verify your email" }
            if dead {
                div { class: "fx-empty",
                    p { class: "fx-empty-title", "Verification link unavailable" }
                    p { class: "fx-muted", "This link is invalid, expired, or has been replaced by a newer request." }
                    div { class: "fx-actions",
                        a { class: "fx-btn fx-btn-primary", href: "{verify}", "Request a new verification link" }
                        a { class: "fx-btn fx-btn-ghost", href: "{sign_in}", "Sign in" }
                    }
                }
            } else if done {
                div { class: "fx-empty", role: "status", aria_live: "polite",
                    p { class: "fx-empty-title", "Email verified" }
                    p { class: "fx-muted", "Your email is confirmed and this device is signed in." }
                    div { class: "fx-actions",
                        a { class: "fx-btn fx-btn-primary", href: "{home}", "Continue" }
                        a { class: "fx-btn fx-btn-ghost", href: "{sign_in}", "Sign in" }
                    }
                }
            } else if has_token {
                p { class: "fx-muted", "Confirm this link to verify your email on this device." }
                if let Some(error) = failed {
                    p { class: "fx-error", role: "alert", "{access_error_copy(error)}" }
                }
                div { class: "fx-actions",
                    button {
                        class: "fx-btn fx-btn-primary",
                        r#type: "button",
                        disabled: busy,
                        onclick: move |_| {
                            submit_verify(verify_port.clone(), token_sig, state, verify_home.clone());
                        },
                        "Verify email"
                    }
                    a { class: "fx-btn fx-btn-ghost", href: "{sign_in}", "Sign in" }
                }
            } else if sent {
                div { class: "fx-empty", role: "status", aria_live: "polite",
                    p { class: "fx-empty-title", "Check your email" }
                    p { class: "fx-muted", "If an account exists for that email address, a new verification link is on its way." }
                    div { class: "fx-actions",
                        button {
                            class: "fx-btn fx-btn-ghost",
                            r#type: "button",
                            onclick: move |_| {
                                state.set(VerifyState::Idle);
                            },
                            "Use a different email"
                        }
                        a { class: "fx-btn fx-btn-primary", href: "{sign_in}", "Sign in" }
                    }
                }
            } else {
                div { class: "fx-field",
                    label { class: "fx-label", r#for: "fa-verify-email", "Email" }
                    input {
                        id: "fa-verify-email",
                        class: "fx-input",
                        r#type: "email",
                        autocomplete: "email",
                        inputmode: "email",
                        placeholder: "you@company.com",
                        disabled: busy,
                        value: "{email_now}",
                        oninput: move |evt| {
                            email.set(evt.value());
                            if matches!(*state.read(), VerifyState::Failed(_)) {
                                state.set(VerifyState::Idle);
                            }
                        },
                        onkeydown: move |evt| {
                            if evt.key() == Key::Named(NamedKey::Enter) {
                                evt.prevent_default();
                                submit_send(input_port.clone(), email, state, input_home.clone());
                            }
                        },
                    }
                    p { class: "fx-muted", "Request a fresh verification link for your account." }
                }
                if let Some(error) = failed {
                    p { class: "fx-error", role: "alert", "{access_error_copy(error)}" }
                }
                div { class: "fx-actions",
                    button {
                        class: "fx-btn fx-btn-primary",
                        r#type: "button",
                        disabled: busy,
                        onclick: move |_| {
                            submit_send(send_port.clone(), email, state, send_home.clone());
                        },
                        "{button_label}"
                    }
                    a { class: "fx-btn fx-btn-ghost", href: "{sign_in}", "Sign in" }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_client::TransportResponse;
    use std::sync::{Arc, Mutex};

    type Seen = Arc<Mutex<Vec<(String, Vec<(String, String)>, String)>>>;

    const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const USER_OK: &str = "{\"user\":{\"id\":\"u1\",\"name\":\"Staff\",\"email\":\"a@b.co\",\"emailVerified\":true,\"image\":null}}";

    struct Fake {
        status: u16,
        body: String,
        fail: bool,
        seen: Seen,
    }

    impl Fake {
        fn new(status: u16, body: &str) -> (Self, Seen) {
            let seen: Seen = Arc::new(Mutex::new(Vec::new()));
            (
                Self {
                    status,
                    body: body.to_owned(),
                    fail: false,
                    seen: seen.clone(),
                },
                seen,
            )
        }

        fn offline(seen: Seen) -> Self {
            Self {
                status: 0,
                body: String::new(),
                fail: true,
                seen,
            }
        }
    }

    impl erpx_client::Transport for Fake {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 200,
                body: "{}".to_owned(),
            })
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.seen
                .lock()
                .unwrap()
                .push((url.to_owned(), headers.to_vec(), body.to_owned()));
            if self.fail {
                return Err("offline".to_owned());
            }
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }

        fn patch(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.seen
                .lock()
                .unwrap()
                .push((url.to_owned(), headers.to_vec(), body.to_owned()));
            if self.fail {
                return Err("offline".to_owned());
            }
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }
    }

    fn fake_port(status: u16, body: &str) -> (HttpFrontAccess<Fake>, Seen) {
        let (fake, seen) = Fake::new(status, body);
        let port = HttpFrontAccess::new("https://account.example", fake).unwrap();
        (port, seen)
    }

    fn error_body(code: &str) -> String {
        format!("{{\"error\":{{\"code\":\"{code}\",\"message\":\"x\"}}}}")
    }

    #[test]
    fn sign_in_posts_credentials_without_password_in_url() {
        let (port, seen) = fake_port(200, USER_OK);
        assert_eq!(
            port.sign_in("a@b.co", "correct horse", Some("/front-access")),
            Ok(())
        );
        let captured = seen.lock().unwrap();
        assert_eq!(captured.len(), 1);
        let (url, headers, body) = &captured[0];
        assert_eq!(url, "https://account.example/api/auth/sign-in/email");
        assert!(!url.contains("correct horse"));
        assert!(body.contains("\"email\":\"a@b.co\""));
        assert!(body.contains("\"password\":\"correct horse\""));
        assert!(body.contains("\"callbackURL\":\"/front-access\""));
        #[cfg(not(target_arch = "wasm32"))]
        assert!(
            headers
                .iter()
                .any(|(name, value)| name == "origin" && value == "https://account.example")
        );
        #[cfg(not(target_arch = "wasm32"))]
        assert!(
            headers
                .iter()
                .any(|(name, value)| name == "host" && value == "account.example")
        );
    }

    #[test]
    fn sign_in_validates_before_network() {
        let (port, seen) = fake_port(200, USER_OK);
        assert_eq!(
            port.sign_in("not-an-email", "correct horse", None),
            Err(AccessError::InvalidEmail)
        );
        assert_eq!(
            port.sign_in("a@b.co", "", None),
            Err(AccessError::PasswordInvalid)
        );
        assert_eq!(
            port.sign_in("a@b.co", &"a".repeat(129), None),
            Err(AccessError::PasswordTooLong)
        );
        assert_eq!(
            port.sign_in("a@b.co", "correct horse", Some("//evil.example")),
            Err(AccessError::InvalidReturn)
        );
        assert_eq!(
            port.sign_in("a@b.co", "correct horse", Some("/login?token=x")),
            Err(AccessError::InvalidReturn)
        );
        assert!(seen.lock().unwrap().is_empty());
    }

    #[test]
    fn sign_in_requires_user_shape_and_maps_errors() {
        let (bad, _) = fake_port(200, "{\"status\":true}");
        assert_eq!(
            bad.sign_in("a@b.co", "correct horse", None),
            Err(AccessError::Unavailable)
        );
        let (html, _) = fake_port(200, "<html>ok</html>");
        assert_eq!(
            html.sign_in("a@b.co", "correct horse", None),
            Err(AccessError::Unavailable)
        );
        let (denied_port, _) = fake_port(401, &error_body("INVALID_EMAIL_OR_PASSWORD"));
        assert_eq!(
            denied_port.sign_in("a@b.co", "correct horse", None),
            Err(AccessError::InvalidCredentials)
        );
        let (origin_port, _) = fake_port(403, &error_body("INVALID_ORIGIN"));
        assert_eq!(
            origin_port.sign_in("a@b.co", "correct horse", None),
            Err(AccessError::WrongHost)
        );
        let (stale_port, _) = fake_port(409, &error_body("DEVICE_ACCOUNTS_CHANGED"));
        assert_eq!(
            stale_port.sign_in("a@b.co", "correct horse", None),
            Err(AccessError::DeviceChanged)
        );
        let (limited_port, _) = fake_port(429, &error_body("RATE_LIMITED"));
        assert_eq!(
            limited_port.sign_in("a@b.co", "correct horse", None),
            Err(AccessError::Throttled)
        );
    }

    #[test]
    fn send_verification_posts_email_and_requires_status() {
        let (port, seen) = fake_port(200, "{\"status\":true}");
        assert_eq!(
            port.send_verification("a@b.co", Some("/onboarding")),
            Ok(())
        );
        let captured = seen.lock().unwrap();
        let (url, _, body) = &captured[0];
        assert_eq!(
            url,
            "https://account.example/api/auth/send-verification-email"
        );
        assert!(body.contains("\"email\":\"a@b.co\""));
        assert!(body.contains("\"callbackURL\":\"/onboarding\""));
        let (wrong, _) = fake_port(200, USER_OK);
        assert_eq!(
            wrong.send_verification("a@b.co", None),
            Err(AccessError::Unavailable)
        );
        let (invalid, seen_invalid) = fake_port(200, "{\"status\":true}");
        assert_eq!(
            invalid.send_verification("nope", None),
            Err(AccessError::InvalidEmail)
        );
        assert!(seen_invalid.lock().unwrap().is_empty());
    }

    #[test]
    fn verify_email_gates_token_shape_before_network() {
        let (port, seen) = fake_port(200, USER_OK);
        assert_eq!(port.verify_email(TOKEN, Some("/")), Ok(()));
        let captured = seen.lock().unwrap();
        let (url, _, body) = &captured[0];
        assert_eq!(url, "https://account.example/api/auth/verify-email");
        assert!(!url.contains(TOKEN));
        assert!(body.contains(&format!("\"token\":\"{TOKEN}\"")));
        let (bad, seen_bad) = fake_port(200, USER_OK);
        assert_eq!(
            bad.verify_email("abc", None),
            Err(AccessError::ProofUnavailable)
        );
        assert_eq!(
            bad.verify_email(&"A".repeat(64), None),
            Err(AccessError::ProofUnavailable)
        );
        assert!(seen_bad.lock().unwrap().is_empty());
        let (dead, _) = fake_port(401, &error_body("ACCOUNT_PROOF_UNAVAILABLE"));
        assert_eq!(
            dead.verify_email(TOKEN, None),
            Err(AccessError::ProofUnavailable)
        );
    }

    #[test]
    fn response_shape_checks_are_fail_closed() {
        assert!(user_ok(USER_OK));
        assert!(user_ok("{\"user\":{\"email\":\"a@b.co\",\"emailVerified\":false}}"));
        assert!(!user_ok("{\"user\":{\"email\":\"a@b.co\"}}"));
        assert!(!user_ok("{\"user\":\"a@b.co\"}"));
        assert!(!user_ok("{\"message\":\"\\\"user\\\":{}\"}"));
        assert!(!user_ok("garbage{\"user\":{}}"));
        assert!(operation_ok("{\"status\":true}"));
        assert!(!operation_ok("{\"status\":false}"));
        assert!(!operation_ok(USER_OK));
    }

    #[test]
    fn transport_failure_is_offline_without_secret_leak() {
        let seen: Seen = Arc::new(Mutex::new(Vec::new()));
        let port = HttpFrontAccess::new("https://account.example", Fake::offline(seen.clone()))
            .unwrap();
        assert_eq!(
            port.sign_in("a@b.co", "correct horse", None),
            Err(AccessError::Offline)
        );
        let captured = seen.lock().unwrap();
        assert!(!captured[0].0.contains("correct horse"));
        assert!(!access_error_copy(AccessError::Offline).contains("correct horse"));
    }

    #[test]
    fn password_and_callback_bounds_match_server() {
        assert_eq!(password_error("a"), None);
        assert_eq!(password_error(&"a".repeat(128)), None);
        assert_eq!(
            password_error(&"a".repeat(129)),
            Some(AccessError::PasswordTooLong)
        );
        assert!(valid_return_path("/front-access/login?next=%2Fhome"));
        assert!(!valid_return_path("https://evil.example/login"));
        assert!(!valid_return_path("/%2f%2fevil.example"));
        assert!(secret_param_present("/login?token=x"));
        assert!(secret_param_present("/login?%74oken=x"));
        assert!(!secret_param_present("/login?next=%2Fhome"));
        assert_eq!(safe_href(Some("/login?token=x"), "/fallback"), "/fallback");
        assert_eq!(safe_href(Some("/login"), "/fallback"), "/login");
    }
}
