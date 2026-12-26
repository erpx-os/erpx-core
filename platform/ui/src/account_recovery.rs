use std::sync::Arc;

use dioxus::prelude::*;
use erpx_client::Transport;

pub const PASSWORD_RESET_REQUEST_PATH: &str = "/api/auth/request-password-reset";
pub const PASSWORD_RESET_PATH: &str = "/api/auth/reset-password";
pub const DEFAULT_RESET_RETURN: &str = "/reset-password";
pub const DEFAULT_SIGN_IN_HREF: &str = "/login";
pub const DEFAULT_FORGOT_HREF: &str = "/forgot-password";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryError {
    InvalidEmail,
    PasswordTooShort,
    PasswordTooLong,
    PasswordInvalid,
    PasswordMismatch,
    ProofUnavailable,
    Throttled,
    WrongHost,
    Unavailable,
    Offline,
}

pub fn error_copy(error: RecoveryError) -> &'static str {
    match error {
        RecoveryError::InvalidEmail => "Enter a valid email address.",
        RecoveryError::PasswordTooShort => "Use at least 12 characters.",
        RecoveryError::PasswordTooLong => "Use a password of at most 128 characters.",
        RecoveryError::PasswordInvalid => "Enter a password of at most 4096 bytes.",
        RecoveryError::PasswordMismatch => "Passwords do not match.",
        RecoveryError::ProofUnavailable => {
            "This link expired, was replaced or was already used. Request a new link."
        }
        RecoveryError::Throttled => "Too many attempts. Wait a few minutes, then try again.",
        RecoveryError::WrongHost => {
            "Password recovery isn't available from this page. Open the Account page, then choose Forgot password."
        }
        RecoveryError::Unavailable => {
            "The request could not be completed. Check your details and try again."
        }
        RecoveryError::Offline => "Unable to reach Account. Check your connection, then try again.",
    }
}

pub trait AccountRecoveryPort: Send + Sync {
    fn request_password_reset(&self, email: &str, redirect_to: &str) -> Result<(), RecoveryError>;
    fn reset_password(&self, token: &str, new_password: &str) -> Result<(), RecoveryError>;
}

#[derive(Clone)]
pub struct RecoveryPort(pub Arc<dyn AccountRecoveryPort>);

impl PartialEq for RecoveryPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn parse_port(digits: &str) -> Option<u16> {
    if digits.is_empty() || digits.len() > 5 || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u16>().ok().filter(|port| *port != 0)
}

fn loopback_host(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

fn authority_parts(authority: &str) -> Option<(String, String, Option<u16>)> {
    if let Some(rest) = authority.strip_prefix('[') {
        let end = rest.find(']')?;
        let host = &rest[..end];
        if host.is_empty()
            || !host
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() || matches!(byte, b':' | b'.' | b'%'))
        {
            return None;
        }
        let tail = &rest[end + 1..];
        let port = if tail.is_empty() {
            None
        } else {
            Some(parse_port(tail.strip_prefix(':')?)?)
        };
        let lowered = host.to_ascii_lowercase();
        return Some((format!("[{lowered}]"), lowered, port));
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, digits)) => (host, Some(parse_port(digits)?)),
        None => (authority, None),
    };
    if host.is_empty() || host.len() > 253 {
        return None;
    }
    let lowered = host.to_ascii_lowercase();
    if lowered.split('.').any(|label| {
        label.is_empty()
            || label.starts_with('-')
            || label.ends_with('-')
            || !label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    }) {
        return None;
    }
    Some((lowered.clone(), lowered, port))
}

fn account_origin(value: &str) -> Option<(String, String)> {
    if value.is_empty()
        || value
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace() || ch == '\\')
    {
        return None;
    }
    let (scheme_raw, rest) = value.split_once("://")?;
    let scheme = scheme_raw.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    if rest.contains('?') || rest.contains('#') {
        return None;
    }
    let authority = rest.split('/').next()?;
    let tail = &rest[authority.len()..];
    if !tail.is_empty() && tail != "/" {
        return None;
    }
    let (display, host, port) = authority_parts(authority)?;
    let browser_account = host == "account.erpxbrowser.test" && port == Some(3102);
    if scheme == "http" && !loopback_host(&host) && !browser_account {
        return None;
    }
    let default_port = if scheme == "https" { 443 } else { 80 };
    let normalized = match port {
        Some(port) if port != default_port => format!("{display}:{port}"),
        _ => display,
    };
    Some((format!("{scheme}://{normalized}"), normalized))
}

pub fn valid_account_origin(origin: &str) -> Option<String> {
    account_origin(origin).map(|(origin, _)| origin)
}

fn valid_return_path(value: &str) -> bool {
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

fn password_error(value: &str) -> Option<RecoveryError> {
    let units = value.encode_utf16().count();
    if units < 12 {
        return Some(RecoveryError::PasswordTooShort);
    }
    if units > 128 {
        return Some(RecoveryError::PasswordTooLong);
    }
    if value.len() > 4096 {
        return Some(RecoveryError::PasswordInvalid);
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

fn operation_ok(body: &str) -> bool {
    let bytes = body.as_bytes();
    let mut index = 0;
    let skip_ws = |index: &mut usize| {
        while *index < bytes.len() && matches!(bytes[*index], b' ' | b'\t' | b'\n' | b'\r') {
            *index += 1;
        }
    };
    skip_ws(&mut index);
    if bytes.get(index) != Some(&b'{') {
        return false;
    }
    index += 1;
    loop {
        skip_ws(&mut index);
        if bytes.get(index) != Some(&b'"') {
            return false;
        }
        index += 1;
        let key_start = index;
        let mut escaped = false;
        while index < bytes.len() {
            match bytes[index] {
                b'\\' if !escaped => escaped = true,
                b'"' if !escaped => break,
                _ => escaped = false,
            }
            index += 1;
        }
        if index >= bytes.len() {
            return false;
        }
        let key = &bytes[key_start..index];
        index += 1;
        skip_ws(&mut index);
        if bytes.get(index) != Some(&b':') {
            return false;
        }
        index += 1;
        skip_ws(&mut index);
        if key == b"status" {
            if !bytes[index..].starts_with(b"true") {
                return false;
            }
            index += 4;
            skip_ws(&mut index);
            return matches!(bytes.get(index), Some(b',') | Some(b'}'));
        }
        let mut depth = 0usize;
        let mut in_string = false;
        let mut escaped = false;
        while index < bytes.len() {
            let byte = bytes[index];
            if in_string {
                if escaped {
                    escaped = false;
                } else if byte == b'\\' {
                    escaped = true;
                } else if byte == b'"' {
                    in_string = false;
                }
            } else {
                match byte {
                    b'"' => in_string = true,
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => {
                        if depth == 0 {
                            break;
                        }
                        depth -= 1;
                    }
                    b',' if depth == 0 => break,
                    _ => {}
                }
            }
            index += 1;
        }
        if bytes.get(index) != Some(&b',') {
            return false;
        }
        index += 1;
    }
}

fn map_error(status: u16, body: &str) -> RecoveryError {
    let (code, _) = erpx_client::wire::error_fields(body);
    match code.as_deref() {
        Some("ACCOUNT_PROOF_UNAVAILABLE") => return RecoveryError::ProofUnavailable,
        Some("INVALID_EMAIL") if status == 400 => return RecoveryError::InvalidEmail,
        Some("PASSWORD_TOO_SHORT") if status == 400 => return RecoveryError::PasswordTooShort,
        Some("PASSWORD_TOO_LONG") if status == 400 => return RecoveryError::PasswordTooLong,
        Some("INVALID_PASSWORD") if status == 400 => return RecoveryError::PasswordInvalid,
        Some("INVALID_ORIGIN") if status == 403 => return RecoveryError::WrongHost,
        Some("INVALID_RETURN_PATH") if status == 400 => return RecoveryError::WrongHost,
        _ => {}
    }
    match status {
        404 => RecoveryError::WrongHost,
        429 => RecoveryError::Throttled,
        _ => RecoveryError::Unavailable,
    }
}

#[allow(dead_code)]
pub struct HttpAccountRecovery<T: Transport> {
    origin: String,
    authority: String,
    transport: T,
}

impl<T: Transport> HttpAccountRecovery<T> {
    pub fn new(origin: &str, transport: T) -> Option<Self> {
        let (origin, authority) = account_origin(origin)?;
        Some(Self {
            origin,
            authority,
            transport,
        })
    }

    pub fn origin(&self) -> &str {
        &self.origin
    }

    fn post(&self, path: &str, body: &str) -> Result<(), RecoveryError> {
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
            .map_err(|_| RecoveryError::Offline)?;
        if (200..300).contains(&reply.status) {
            return if operation_ok(&reply.body) {
                Ok(())
            } else {
                Err(RecoveryError::Unavailable)
            };
        }
        Err(map_error(reply.status, &reply.body))
    }
}

impl<T: Transport + Send + Sync> AccountRecoveryPort for HttpAccountRecovery<T> {
    fn request_password_reset(&self, email: &str, redirect_to: &str) -> Result<(), RecoveryError> {
        let email = email.trim();
        if !valid_email(email) {
            return Err(RecoveryError::InvalidEmail);
        }
        if !valid_return_path(redirect_to) || secret_param_present(redirect_to) {
            return Err(RecoveryError::WrongHost);
        }
        let body = format!(
            "{{\"email\":{},\"redirectTo\":{}}}",
            quoted(email),
            quoted(redirect_to)
        );
        self.post(PASSWORD_RESET_REQUEST_PATH, &body)
    }

    fn reset_password(&self, token: &str, new_password: &str) -> Result<(), RecoveryError> {
        let token = token.trim();
        if !valid_token(token) {
            return Err(RecoveryError::ProofUnavailable);
        }
        if let Some(error) = password_error(new_password) {
            return Err(error);
        }
        let body = format!(
            "{{\"newPassword\":{},\"token\":{}}}",
            quoted(new_password),
            quoted(token)
        );
        self.post(PASSWORD_RESET_PATH, &body)
    }
}

pub fn recovery_port<T: Transport + Send + Sync + 'static>(
    origin: &str,
    transport: T,
) -> Option<RecoveryPort> {
    HttpAccountRecovery::new(origin, transport).map(|port| RecoveryPort(Arc::new(port)))
}

pub fn live_recovery(origin: &str) -> Option<RecoveryPort> {
    recovery_port(origin, crate::foundation::account_transport(origin))
}

fn decode_part(value: &str) -> String {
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

fn scan_params(params: &str, token: &mut Option<String>, invalid: &mut bool) {
    for pair in params.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, raw) = match pair.split_once('=') {
            Some((key, value)) => (key, value),
            None => (pair, ""),
        };
        let name = decode_part(key);
        if name == "token" && token.is_none() {
            let value = decode_part(raw);
            if !value.is_empty() {
                *token = Some(value);
            }
        } else if name == "error" && !*invalid && !decode_part(raw).is_empty() {
            *invalid = true;
        }
    }
}

fn fragment_params(fragment: &str) -> &str {
    match fragment.split_once('?') {
        Some((_, query)) => query,
        None => fragment.strip_prefix('/').unwrap_or(fragment),
    }
}

pub fn token_from_search(search: &str) -> (Option<String>, bool) {
    let mut token = None;
    let mut invalid = false;
    let main = search.trim_start_matches('?');
    let (query, fragment) = match main.split_once('#') {
        Some((query, fragment)) => (query, Some(fragment)),
        None => (main, None),
    };
    scan_params(query, &mut token, &mut invalid);
    if let Some(fragment) = fragment {
        scan_params(fragment_params(fragment), &mut token, &mut invalid);
    }
    (token, invalid)
}

fn scrub_params(params: &str) -> Vec<&str> {
    let mut kept = Vec::new();
    for pair in params.split('&') {
        if pair.is_empty() {
            continue;
        }
        let key = pair.split('=').next().unwrap_or(pair);
        let name = decode_part(key);
        if !name.eq_ignore_ascii_case("token") && !name.eq_ignore_ascii_case("error") {
            kept.push(pair);
        }
    }
    kept
}

pub fn scrubbed_search(search: &str) -> String {
    let main = search.trim_start_matches('?');
    let (query, fragment) = match main.split_once('#') {
        Some((query, fragment)) => (query, Some(fragment)),
        None => (main, None),
    };
    let kept = scrub_params(query);
    let mut out = if kept.is_empty() {
        String::new()
    } else {
        format!("?{}", kept.join("&"))
    };
    if let Some(fragment) = fragment {
        let had_query = fragment.contains('?');
        let (prefix, params) = match fragment.split_once('?') {
            Some((prefix, params)) => (prefix, params),
            None => (
                if fragment.starts_with('/') { "/" } else { "" },
                fragment.strip_prefix('/').unwrap_or(fragment),
            ),
        };
        let kept_fragment = scrub_params(params);
        if !kept_fragment.is_empty() {
            out.push('#');
            out.push_str(prefix);
            if had_query {
                out.push('?');
            }
            out.push_str(&kept_fragment.join("&"));
        } else if !prefix.is_empty() {
            out.push('#');
            out.push_str(prefix);
        }
    }
    out
}

fn secret_param_present(value: &str) -> bool {
    let has_secret = |params: &str| -> bool {
        let total = params.split('&').filter(|pair| !pair.is_empty()).count();
        scrub_params(params).len() != total
    };
    let (path, fragment) = match value.split_once('#') {
        Some((path, fragment)) => (path, Some(fragment)),
        None => (value, None),
    };
    if let Some((_, query)) = path.split_once('?') {
        if has_secret(query) {
            return true;
        }
    }
    if let Some(fragment) = fragment {
        if has_secret(fragment_params(fragment)) {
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum ForgotState {
    Idle,
    Busy,
    Sent,
    Failed(RecoveryError),
}

fn submit_forgot(
    port: RecoveryPort,
    mut email: Signal<String>,
    mut state: Signal<ForgotState>,
    redirect_to: String,
) {
    if matches!(*state.read(), ForgotState::Busy | ForgotState::Sent) {
        return;
    }
    let value = email.read().trim().to_owned();
    state.set(ForgotState::Busy);
    match port.0.request_password_reset(&value, &redirect_to) {
        Ok(()) => {
            email.set(String::new());
            state.set(ForgotState::Sent);
        }
        Err(error) => state.set(ForgotState::Failed(error)),
    }
}

#[component]
pub fn ForgotPasswordForm(
    port: RecoveryPort,
    redirect_to: Option<String>,
    sign_in_href: Option<String>,
) -> Element {
    let mut email = use_signal(String::new);
    let mut state = use_signal(|| ForgotState::Idle);
    let redirect_to = redirect_to
        .filter(|value| valid_return_path(value) && !secret_param_present(value))
        .unwrap_or_else(|| DEFAULT_RESET_RETURN.to_owned());
    let sign_in = safe_href(sign_in_href.as_deref(), DEFAULT_SIGN_IN_HREF);
    let state_now = *state.read();
    let busy = state_now == ForgotState::Busy;
    let sent = state_now == ForgotState::Sent;
    let failed = match state_now {
        ForgotState::Failed(error) => Some(error),
        _ => None,
    };
    let email_now = email.read().clone();
    let button_label = if busy {
        "Sending…"
    } else {
        "Send reset link"
    };
    let submit_port = port.clone();
    let submit_redirect = redirect_to.clone();
    let input_port = port.clone();
    let input_redirect = redirect_to.clone();
    rsx! {
        section { class: "fx-card", aria_label: "Password recovery",
            p { class: "fx-eyebrow", "Staff account" }
            h2 { class: "fx-h2", "Reset your password" }
            if sent {
                div { class: "fx-empty", role: "status", aria_live: "polite",
                    p { class: "fx-empty-title", "Check your email" }
                    p { class: "fx-muted", "If an account exists for that email address, a password reset link is on its way. The link expires in 1 hour and can be used once." }
                    div { class: "fx-actions",
                        button {
                            class: "fx-btn fx-btn-ghost",
                            r#type: "button",
                            onclick: move |_| {
                                state.set(ForgotState::Idle);
                            },
                            "Use a different email"
                        }
                        a { class: "fx-btn fx-btn-primary", href: "{sign_in}", "Sign in" }
                    }
                }
            } else {
                div { class: "fx-field",
                    label { class: "fx-label", r#for: "ar-email", "Email" }
                    input {
                        id: "ar-email",
                        class: "fx-input",
                        r#type: "email",
                        autocomplete: "email",
                        inputmode: "email",
                        placeholder: "you@company.com",
                        disabled: busy,
                        value: "{email_now}",
                        oninput: move |evt| {
                            email.set(evt.value());
                            if matches!(*state.read(), ForgotState::Failed(_)) {
                                state.set(ForgotState::Idle);
                            }
                        },
                        onkeydown: move |evt| {
                            if evt.key() == Key::Named(NamedKey::Enter) {
                                evt.prevent_default();
                                submit_forgot(input_port.clone(), email, state, input_redirect.clone());
                            }
                        },
                    }
                    p { class: "fx-muted", "We'll email a reset link if that account exists." }
                }
                if let Some(error) = failed {
                    p { class: "fx-error", role: "alert", "{error_copy(error)}" }
                }
                div { class: "fx-actions",
                    button {
                        class: "fx-btn fx-btn-primary",
                        r#type: "button",
                        disabled: busy,
                        onclick: move |_| {
                            submit_forgot(submit_port.clone(), email, state, submit_redirect.clone());
                        },
                        "{button_label}"
                    }
                    a { class: "fx-btn fx-btn-ghost", href: "{sign_in}", "Sign in" }
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ResetState {
    Idle,
    Busy,
    Done,
    Failed(RecoveryError),
    Dead,
}

fn submit_reset(
    port: RecoveryPort,
    mut token: Signal<String>,
    mut password: Signal<String>,
    mut confirm: Signal<String>,
    mut state: Signal<ResetState>,
) {
    if matches!(
        *state.read(),
        ResetState::Busy | ResetState::Done | ResetState::Dead
    ) {
        return;
    }
    let token_now = token.read().trim().to_owned();
    let password_now = password.read().clone();
    let confirm_now = confirm.read().clone();
    password.set(String::new());
    confirm.set(String::new());
    if password_now != confirm_now {
        state.set(ResetState::Failed(RecoveryError::PasswordMismatch));
        return;
    }
    state.set(ResetState::Busy);
    match port.0.reset_password(&token_now, &password_now) {
        Ok(()) => {
            token.set(String::new());
            state.set(ResetState::Done);
        }
        Err(RecoveryError::ProofUnavailable) => {
            token.set(String::new());
            state.set(ResetState::Dead);
        }
        Err(error) => state.set(ResetState::Failed(error)),
    }
}

#[component]
pub fn ResetPasswordForm(
    port: RecoveryPort,
    token: Option<String>,
    invalid_link: Option<bool>,
    forgot_href: Option<String>,
    sign_in_href: Option<String>,
) -> Element {
    let starts_dead = invalid_link.unwrap_or(false)
        || token.as_deref().is_none_or(|value| value.trim().is_empty());
    let token_sig = use_signal(|| token.clone().unwrap_or_default());
    let mut password = use_signal(String::new);
    let mut confirm = use_signal(String::new);
    let mut state = use_signal(|| {
        if starts_dead {
            ResetState::Dead
        } else {
            ResetState::Idle
        }
    });
    let forgot = safe_href(forgot_href.as_deref(), DEFAULT_FORGOT_HREF);
    let sign_in = safe_href(sign_in_href.as_deref(), DEFAULT_SIGN_IN_HREF);
    let state_now = *state.read();
    let busy = state_now == ResetState::Busy;
    let done = state_now == ResetState::Done;
    let dead = state_now == ResetState::Dead;
    let failed = match state_now {
        ResetState::Failed(error) => Some(error),
        _ => None,
    };
    let password_now = password.read().clone();
    let confirm_now = confirm.read().clone();
    let button_label = if busy {
        "Changing…"
    } else {
        "Change password"
    };
    let submit_port = port.clone();
    let enter_port = port.clone();
    let confirm_port = port.clone();
    rsx! {
        section { class: "fx-card", aria_label: "Password recovery",
            p { class: "fx-eyebrow", "Staff account" }
            h2 { class: "fx-h2", "Set a new password" }
            if dead {
                div { class: "fx-empty",
                    p { class: "fx-empty-title", "Reset link unavailable" }
                    p { class: "fx-muted", "This link is invalid, expired, or has been replaced by a newer request." }
                    div { class: "fx-actions",
                        a { class: "fx-btn fx-btn-primary", href: "{forgot}", "Request a new reset link" }
                        a { class: "fx-btn fx-btn-ghost", href: "{sign_in}", "Sign in" }
                    }
                }
            } else if done {
                div { class: "fx-empty", role: "status", aria_live: "polite",
                    p { class: "fx-empty-title", "Password changed" }
                    p { class: "fx-muted", "You can sign in with your new password." }
                    div { class: "fx-actions",
                        a { class: "fx-btn fx-btn-primary", href: "{sign_in}", "Sign in" }
                    }
                }
            } else {
                div { class: "fx-field",
                    label { class: "fx-label", r#for: "ar-password", "New password" }
                    input {
                        id: "ar-password",
                        class: "fx-input",
                        r#type: "password",
                        autocomplete: "new-password",
                        disabled: busy,
                        value: "{password_now}",
                        oninput: move |evt| {
                            password.set(evt.value());
                            if matches!(*state.read(), ResetState::Failed(_)) {
                                state.set(ResetState::Idle);
                            }
                        },
                        onkeydown: move |evt| {
                            if evt.key() == Key::Named(NamedKey::Enter) {
                                evt.prevent_default();
                                submit_reset(enter_port.clone(), token_sig, password, confirm, state);
                            }
                        },
                    }
                    p { class: "fx-muted", "Use at least 12 characters and at most 128." }
                }
                div { class: "fx-field",
                    label { class: "fx-label", r#for: "ar-confirm", "Confirm new password" }
                    input {
                        id: "ar-confirm",
                        class: "fx-input",
                        r#type: "password",
                        autocomplete: "new-password",
                        disabled: busy,
                        value: "{confirm_now}",
                        oninput: move |evt| {
                            confirm.set(evt.value());
                            if matches!(*state.read(), ResetState::Failed(_)) {
                                state.set(ResetState::Idle);
                            }
                        },
                        onkeydown: move |evt| {
                            if evt.key() == Key::Named(NamedKey::Enter) {
                                evt.prevent_default();
                                submit_reset(confirm_port.clone(), token_sig, password, confirm, state);
                            }
                        },
                    }
                }
                if let Some(error) = failed {
                    p { class: "fx-error", role: "alert", "{error_copy(error)}" }
                }
                div { class: "fx-actions",
                    button {
                        class: "fx-btn fx-btn-primary",
                        r#type: "button",
                        disabled: busy,
                        onclick: move |_| {
                            submit_reset(submit_port.clone(), token_sig, password, confirm, state);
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

    fn port(status: u16, body: &str) -> (HttpAccountRecovery<Fake>, Seen) {
        let (fake, seen) = Fake::new(status, body);
        let port = HttpAccountRecovery::new("https://account.example", fake).unwrap();
        (port, seen)
    }

    fn error_body(code: &str) -> String {
        format!("{{\"error\":{{\"code\":\"{code}\",\"message\":\"x\"}}}}")
    }

    #[test]
    fn origin_normalizes_and_rejects_unsafe() {
        assert_eq!(
            valid_account_origin("https://EXAMPLE.com:443/").as_deref(),
            Some("https://example.com")
        );
        assert_eq!(
            valid_account_origin("https://account.example:8443").as_deref(),
            Some("https://account.example:8443")
        );
        assert_eq!(
            valid_account_origin("http://127.0.0.1:3101").as_deref(),
            Some("http://127.0.0.1:3101")
        );
        assert_eq!(
            valid_account_origin("http://account.erpxbrowser.test:3102").as_deref(),
            Some("http://account.erpxbrowser.test:3102")
        );
        assert_eq!(valid_account_origin("http://account.example"), None);
        assert_eq!(valid_account_origin("http://account.erpxbrowser.test"), None);
        assert_eq!(
            valid_account_origin("http://account.erpxbrowser.test:3103"),
            None
        );
        assert_eq!(
            valid_account_origin("http://acme.erpxbrowser.test:3102"),
            None
        );
        assert_eq!(
            valid_account_origin("http://evil.erpxbrowser.test:3102"),
            None
        );
        assert_eq!(valid_account_origin("https://user@account.example"), None);
        assert_eq!(valid_account_origin("https://account.example/path"), None);
        assert_eq!(valid_account_origin("https://account.example?x=1"), None);
        assert_eq!(valid_account_origin("ftp://account.example"), None);
        assert_eq!(valid_account_origin(""), None);
        assert_eq!(valid_account_origin("https://account.example:99999"), None);
        assert_eq!(valid_account_origin("https://account.example:0"), None);
    }

    #[test]
    fn return_path_mirrors_server_rejections() {
        assert!(valid_return_path("/reset-password"));
        assert!(valid_return_path("/"));
        assert!(valid_return_path("/a%20b"));
        assert!(!valid_return_path("//evil.example"));
        assert!(!valid_return_path("/%2f%2fevil.example"));
        assert!(!valid_return_path("/%5cevil"));
        assert!(!valid_return_path("https://evil.example/x"));
        assert!(!valid_return_path("/a b"));
        assert!(!valid_return_path("/\\evil"));
        assert!(!valid_return_path("/%"));
        assert!(!valid_return_path("/%zz"));
        assert!(!valid_return_path(&format!("/{}", "a".repeat(4096))));
    }

    #[test]
    fn email_precheck_rejects_malformed() {
        assert!(valid_email("a@b.co"));
        assert!(valid_email("first.last+tag@mail.example.com"));
        assert!(!valid_email("a@b"));
        assert!(!valid_email("a@@b.co"));
        assert!(!valid_email("a b@c.co"));
        assert!(!valid_email("a@.co"));
        assert!(!valid_email("a@b.c1"));
        assert!(!valid_email("@b.co"));
        assert!(!valid_email(&format!("{}@b.co", "a".repeat(65))));
        assert!(valid_email("a@mail-.example.co"));
        assert!(valid_email("a@b-.co"));
        assert!(!valid_email("a@-b.co"));
        assert!(!valid_email("a'@b.co"));
        assert!(valid_email("first'last@c.co"));
        assert!(valid_email("o'hara+tag@sub.example.co"));
        assert!(!valid_email("a!b@c.co"));
        assert!(!valid_email("\u{e9}@c.co"));
        assert!(!valid_email("a..b@c.co"));
        assert!(!valid_email("a@b..co"));
    }

    #[test]
    fn password_bounds_match_server_utf16_policy() {
        assert_eq!(
            password_error(&"a".repeat(11)),
            Some(RecoveryError::PasswordTooShort)
        );
        assert_eq!(password_error(&"a".repeat(12)), None);
        assert_eq!(password_error(&"a".repeat(128)), None);
        assert_eq!(
            password_error(&"a".repeat(129)),
            Some(RecoveryError::PasswordTooLong)
        );
        let key = "\u{1f511}";
        assert_eq!(password_error(&key.repeat(64)), None);
        assert_eq!(
            password_error(&key.repeat(65)),
            Some(RecoveryError::PasswordTooLong)
        );
    }

    #[test]
    fn operation_ok_requires_status_true() {
        assert!(operation_ok("{\"status\":true}"));
        assert!(operation_ok("{ \"status\" : true }"));
        assert!(!operation_ok("{\"status\":false}"));
        assert!(!operation_ok("{\"status\":truex}"));
        assert!(!operation_ok("{}"));
        assert!(!operation_ok("<html>ok</html>"));
        assert!(operation_ok("{\"status\":true,\"x\":1}"));
        assert!(!operation_ok("{\"status\":true\"}"));
        assert!(!operation_ok(r#"{"message":"\"status\":true"}"#));
        assert!(!operation_ok(r#"{"message":"\"status\":true,"}"#));
        assert!(!operation_ok(r#"garbage{"status":true}"#));
        assert!(!operation_ok(r#"{"a":{"status":true}}"#));
        assert!(!operation_ok(r#"{"status":false,"status":true}"#));
        assert!(operation_ok(r#"{"x":1,"status":true}"#));
        assert!(operation_ok(r#"{"message":"ok","status":true}"#));
    }

    #[test]
    fn search_token_and_scrub() {
        assert_eq!(
            token_from_search("?token=abc&x=1"),
            (Some("abc".to_owned()), false)
        );
        assert_eq!(
            token_from_search("?error=INVALID_TOKEN&token=t"),
            (Some("t".to_owned()), true)
        );
        assert_eq!(token_from_search("?token="), (None, false));
        assert_eq!(
            token_from_search("?token=a%20b"),
            (Some("a b".to_owned()), false)
        );
        assert_eq!(
            token_from_search("?token=first&token=second"),
            (Some("first".to_owned()), false)
        );
        assert_eq!(
            scrubbed_search("?token=x&filter=open&error=E"),
            "?filter=open"
        );
        assert_eq!(scrubbed_search("?token=x"), "");
        assert_eq!(scrubbed_search(""), "");
        assert_eq!(scrubbed_search("?TOKEN=x&a=1"), "?a=1");
        assert_eq!(scrubbed_search("?%74oken=x&a=1"), "?a=1");
        assert_eq!(scrubbed_search("?a=1#token=x"), "?a=1");
        assert_eq!(
            scrubbed_search("?a=1#/reset?token=x&y=2"),
            "?a=1#/reset?y=2"
        );
        assert_eq!(scrubbed_search("?a=1#section"), "?a=1#section");
        assert_eq!(
            token_from_search("?a=1#token=frag"),
            (Some("frag".to_owned()), false)
        );
        assert_eq!(
            token_from_search("?token=q#token=f"),
            (Some("q".to_owned()), false)
        );
        assert_eq!(
            token_from_search("?token=q#error=E"),
            (Some("q".to_owned()), true)
        );
        assert_eq!(safe_href(Some("/login"), "/fallback"), "/login");
        assert_eq!(safe_href(Some("/login?token=x"), "/fallback"), "/fallback");
        assert_eq!(
            safe_href(Some("/%2f%2fevil.example"), "/fallback"),
            "/fallback"
        );
        assert_eq!(
            safe_href(Some("https://evil.example/login"), "/fallback"),
            "/fallback"
        );
    }

    #[test]
    fn request_posts_to_account_origin_without_enumeration_branch() {
        let (port, seen) = port(200, "{\"status\":true}");
        assert_eq!(
            port.request_password_reset("a@b.co", "/reset-password"),
            Ok(())
        );
        let captured = seen.lock().unwrap();
        assert_eq!(captured.len(), 1);
        let (url, headers, body) = &captured[0];
        assert_eq!(
            url,
            "https://account.example/api/auth/request-password-reset"
        );
        assert!(body.contains("\"email\":\"a@b.co\""));
        assert!(body.contains("\"redirectTo\":\"/reset-password\""));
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
        #[cfg(target_arch = "wasm32")]
        assert!(!headers.iter().any(|(name, _)| name == "origin"));
    }

    #[test]
    fn request_rejects_before_network_and_never_fakes_success() {
        let (port1, seen) = port(200, "{\"status\":true}");
        assert_eq!(
            port1.request_password_reset("not-an-email", "/reset-password"),
            Err(RecoveryError::InvalidEmail)
        );
        assert_eq!(
            port1.request_password_reset("a@b.co", "https://evil.example"),
            Err(RecoveryError::WrongHost)
        );
        assert!(seen.lock().unwrap().is_empty());
        let (port2, _) = port(200, "<html>fallback</html>");
        assert_eq!(
            port2.request_password_reset("a@b.co", "/reset-password"),
            Err(RecoveryError::Unavailable)
        );
        let (port2, _) = port(400, &error_body("INVALID_EMAIL"));
        assert_eq!(
            port2.request_password_reset("a@b.co", "/reset-password"),
            Err(RecoveryError::InvalidEmail)
        );
        let (port3, seen3) = port(200, "{\"status\":true}");
        assert_eq!(
            port3.request_password_reset("a@b.co", "/reset-password?token=x"),
            Err(RecoveryError::WrongHost)
        );
        assert_eq!(
            port3.request_password_reset("a@b.co", "/reset-password?error=E"),
            Err(RecoveryError::WrongHost)
        );
        assert!(seen3.lock().unwrap().is_empty());
        assert_eq!(
            port3.request_password_reset("a@b.co", "/reset-password?foo=bar"),
            Ok(())
        );
    }

    #[test]
    fn reset_keeps_token_out_of_url() {
        let (port, seen) = port(200, "{\"status\":true}");
        assert_eq!(port.reset_password(TOKEN, "correct horse 12"), Ok(()));
        let captured = seen.lock().unwrap();
        let (url, _, body) = &captured[0];
        assert_eq!(url, "https://account.example/api/auth/reset-password");
        assert!(!url.contains(TOKEN));
        assert!(body.contains(&format!("\"token\":\"{TOKEN}\"")));
        assert!(body.contains("\"newPassword\":\"correct horse 12\""));
    }

    #[test]
    fn reset_maps_server_errors() {
        let (port2, _) = port(401, &error_body("ACCOUNT_PROOF_UNAVAILABLE"));
        assert_eq!(
            port2.reset_password(TOKEN, "correct horse 12"),
            Err(RecoveryError::ProofUnavailable)
        );
        let (port2, _) = port(400, &error_body("PASSWORD_TOO_SHORT"));
        assert_eq!(
            port2.reset_password(TOKEN, "correct horse 12"),
            Err(RecoveryError::PasswordTooShort)
        );
        let (port2, seen) = port(200, "{\"status\":true}");
        assert_eq!(
            port2.reset_password(TOKEN, "short"),
            Err(RecoveryError::PasswordTooShort)
        );
        assert!(seen.lock().unwrap().is_empty());
        assert_eq!(
            port2.reset_password("  ", "correct horse 12"),
            Err(RecoveryError::ProofUnavailable)
        );
        let (port2, _) = port(403, &error_body("INVALID_ORIGIN"));
        assert_eq!(
            port2.reset_password(TOKEN, "correct horse 12"),
            Err(RecoveryError::WrongHost)
        );
        let (port2, _) = port(404, &error_body("NOT_FOUND"));
        assert_eq!(
            port2.reset_password(TOKEN, "correct horse 12"),
            Err(RecoveryError::WrongHost)
        );
        let (port2, _) = port(429, &error_body("RATE_LIMITED"));
        assert_eq!(
            port2.reset_password(TOKEN, "correct horse 12"),
            Err(RecoveryError::Throttled)
        );
        let (port2, _) = port(503, &error_body("SERVER_ERROR"));
        assert_eq!(
            port2.reset_password(TOKEN, "correct horse 12"),
            Err(RecoveryError::Unavailable)
        );
        let (port3, seen3) = port(200, "{\"status\":true}");
        assert_eq!(
            port3.reset_password("abc", "short"),
            Err(RecoveryError::ProofUnavailable)
        );
        assert_eq!(
            port3.reset_password(&"A".repeat(64), "correct horse 12"),
            Err(RecoveryError::ProofUnavailable)
        );
        assert!(seen3.lock().unwrap().is_empty());
    }

    #[test]
    fn transport_failure_is_offline_without_body_leak() {
        let seen: Seen = Arc::new(Mutex::new(Vec::new()));
        let port = HttpAccountRecovery::new("https://account.example", Fake::offline(seen.clone()))
            .unwrap();
        assert_eq!(
            port.reset_password(TOKEN, "correct horse 12"),
            Err(RecoveryError::Offline)
        );
        let captured = seen.lock().unwrap();
        assert!(!captured[0].0.contains(TOKEN));
        assert!(!error_copy(RecoveryError::Offline).contains(TOKEN));
    }

    #[test]
    fn password_with_quotes_is_json_escaped() {
        let (port, seen) = port(200, "{\"status\":true}");
        assert_eq!(port.reset_password(TOKEN, "say \"hi\" now12"), Ok(()));
        let captured = seen.lock().unwrap();
        assert!(captured[0].2.contains("say \\\"hi\\\" now12"));
    }
}
