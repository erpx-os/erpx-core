use std::sync::Arc;

use dioxus::prelude::*;
use erpx_client::Transport;

pub const SIGN_IN_PATH: &str = "/api/auth/sign-in/email";
pub const SIGN_IN_SOCIAL_PATH: &str = "/api/auth/sign-in/social";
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
    UnauthorizedRole,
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
        AccessError::UnauthorizedRole => {
            "Your role does not allow access here. Sign in with an authorized staff account."
        }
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
    fn sign_in_social(
        &self,
        provider: &str,
        callback_url: Option<&str>,
    ) -> Result<String, AccessError>;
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

fn pct_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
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
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query_pairs(query: &str) -> Vec<(String, String)> {
    query
        .split('&')
        .map(|pair| match pair.split_once('=') {
            Some((name, value)) => (decode_key(name), pct_decode(value)),
            None => (decode_key(pair), String::new()),
        })
        .collect()
}

fn pair_value<'a>(pairs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    let mut found = pairs.iter().filter(|(name, _)| name == key);
    match (found.next(), found.next()) {
        (Some((_, value)), None) => Some(value.as_str()),
        _ => None,
    }
}

fn exact_query(query: &str, keys: &[&str]) -> Option<Vec<(String, String)>> {
    let pairs = query_pairs(query);
    if pairs.len() != keys.len()
        || !pairs.iter().all(|(name, _)| keys.contains(&name.as_str()))
    {
        return None;
    }
    Some(pairs)
}

fn is_uuid36(value: &str, allow_upper: bool) -> bool {
    value.len() == 36
        && value.bytes().all(|byte| {
            byte == b'-'
                || byte.is_ascii_digit()
                || matches!(byte, b'a'..=b'f')
                || allow_upper && matches!(byte, b'A'..=b'F')
        })
}

fn is_token43(value: &str) -> bool {
    value.len() == 43
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn id_ok(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.len() <= max
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

pub fn sso_authorize_return(value: &str) -> Option<String> {
    if value.len() > 4096 || value.contains('#') {
        return None;
    }
    let (path, query) = value.split_once('?')?;
    if path != "/sso/authorize" {
        return None;
    }
    let pairs = exact_query(query, &["transaction", "state", "challenge"])?;
    let transaction = pair_value(&pairs, "transaction")?;
    let state = pair_value(&pairs, "state")?;
    let challenge = pair_value(&pairs, "challenge")?;
    if !is_uuid36(transaction, false) || !is_token43(state) || !is_token43(challenge) {
        return None;
    }
    Some(format!(
        "/sso/authorize?transaction={}&state={}&challenge={}",
        transaction, state, challenge
    ))
}

pub fn legal_enrollment_return(value: &str) -> Option<String> {
    if value.len() > 2000
        || value.contains('#')
        || !value.starts_with("/legal-portal/continue?")
    {
        return None;
    }
    let (path, query) = value.split_once('?')?;
    if path != "/legal-portal/continue" {
        return None;
    }
    let pairs = exact_query(query, &["holding", "share"])?;
    let holding = pair_value(&pairs, "holding")?;
    let share = pair_value(&pairs, "share")?;
    if !id_ok(holding, 100) || !id_ok(share, 200) {
        return None;
    }
    Some(format!(
        "/legal-portal/continue?holding={}&share={}",
        holding, share
    ))
}

const CREDENTIAL_PARAMS: [&str; 5] = ["code", "state", "token", "session_token", "_rsc"];

const BLOCKED_RETURN_HEADS: [&str; 4] = ["sso", "api/auth", "login", "product-entry"];

fn blocked_return_path(decoded_path: &str) -> bool {
    BLOCKED_RETURN_HEADS.iter().any(|head| {
        let prefix = format!("/{head}");
        decoded_path == prefix || decoded_path.starts_with(&format!("{prefix}/"))
    })
}

pub fn product_return(value: &str) -> Option<String> {
    if !valid_return_path(value) {
        return None;
    }
    let without_fragment = value.split('#').next().unwrap_or(value);
    let (path, query) = match without_fragment.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (without_fragment, None),
    };
    if blocked_return_path(&pct_decode(path)) {
        return None;
    }
    let kept: Vec<&str> = match query {
        Some(query) => query
            .split('&')
            .filter(|pair| !pair.is_empty())
            .filter(|pair| {
                let name = decode_key(pair.split('=').next().unwrap_or(pair));
                !CREDENTIAL_PARAMS.iter().any(|key| *key == name)
            })
            .collect(),
        None => Vec::new(),
    };
    if kept.is_empty() {
        Some(path.to_owned())
    } else {
        Some(format!("{path}?{}", kept.join("&")))
    }
}

pub fn login_return(value: Option<&str>) -> Option<String> {
    let value = value?;
    let decoded = pct_decode(value);
    let decoded_path = decoded
        .split(|ch| ch == '?' || ch == '#')
        .next()
        .unwrap_or_default();
    if decoded_path == "/sso/authorize" {
        return sso_authorize_return(value);
    }
    if decoded_path == "/legal-portal/continue" {
        return legal_enrollment_return(value);
    }
    product_return(value)
}

pub fn journey_home(value: Option<&str>) -> String {
    login_return(value).unwrap_or_else(|| DEFAULT_FRONT_HOME.to_owned())
}

fn valid_directory_provider(value: &str) -> bool {
    value
        .strip_prefix("directory-")
        .is_some_and(|id| is_uuid36(id, true))
}

fn valid_social_redirect(value: &str) -> bool {
    if value.is_empty()
        || value.len() > 4096
        || value
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control() || ch == '\\')
    {
        return false;
    }
    if valid_return_path(value) {
        return true;
    }
    let Some(rest) = value.strip_prefix("https://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    !authority.is_empty()
        && !authority.contains('@')
        && authority
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b':'))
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

fn json_string_at(body: &str, range: (usize, usize)) -> Option<String> {
    let raw = body.get(range.0..range.1)?;
    let inner = raw.strip_prefix('"')?.strip_suffix('"')?;
    let bytes = inner.as_bytes();
    let mut out = String::with_capacity(inner.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'\\' {
            let ch_len = utf8_len(bytes[index]);
            out.push_str(inner.get(index..index + ch_len)?);
            index += ch_len;
            continue;
        }
        index += 1;
        let escape = *bytes.get(index)?;
        index += 1;
        match escape {
            b'"' => out.push('"'),
            b'\\' => out.push('\\'),
            b'/' => out.push('/'),
            b'b' => out.push('\u{0008}'),
            b'f' => out.push('\u{000c}'),
            b'n' => out.push('\n'),
            b'r' => out.push('\r'),
            b't' => out.push('\t'),
            b'u' => {
                let high = hex4(bytes.get(index..index + 4)?)?;
                index += 4;
                if (0xd800..0xdc00).contains(&high)
                    && bytes.get(index) == Some(&b'\\')
                    && bytes.get(index + 1) == Some(&b'u')
                {
                    let low = hex4(bytes.get(index + 2..index + 6)?)?;
                    if (0xdc00..0xe000).contains(&low) {
                        let combined = 0x10000 + ((high - 0xd800) << 10) + (low - 0xdc00);
                        out.push(char::from_u32(combined).unwrap_or('\u{fffd}'));
                        index += 6;
                        continue;
                    }
                }
                out.push(char::from_u32(high).unwrap_or('\u{fffd}'));
            }
            _ => return None,
        }
    }
    Some(out)
}

fn utf8_len(first: u8) -> usize {
    if first < 0x80 {
        1
    } else if first >= 0xf0 {
        4
    } else if first >= 0xe0 {
        3
    } else {
        2
    }
}

fn hex4(bytes: &[u8]) -> Option<u32> {
    let text = std::str::from_utf8(bytes).ok()?;
    if text.len() != 4 {
        return None;
    }
    u32::from_str_radix(text, 16).ok()
}

fn top_string(body: &str, key: &str) -> Option<String> {
    json_string_at(body, top_range(body, key)?)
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

    fn send(
        &self,
        path: &str,
        body: &str,
    ) -> Result<erpx_client::TransportResponse, AccessError> {
        let mut headers: Vec<(String, String)> = vec![
            ("content-type".to_owned(), "application/json".to_owned()),
            ("accept".to_owned(), "application/json".to_owned()),
        ];
        #[cfg(not(target_arch = "wasm32"))]
        headers.push(("origin".to_owned(), self.origin.clone()));
        #[cfg(not(target_arch = "wasm32"))]
        headers.push(("host".to_owned(), self.authority.clone()));
        let url = format!("{}{path}", self.origin);
        self.transport
            .post(&url, &headers, body)
            .map_err(|_| AccessError::Offline)
    }

    fn post(&self, path: &str, body: &str, ok: fn(&str) -> bool) -> Result<(), AccessError> {
        let reply = self.send(path, body)?;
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

fn checked_callback(callback_url: Option<&str>) -> Result<Option<String>, AccessError> {
    match callback_url {
        Some(value) => login_return(Some(value))
            .map(Some)
            .ok_or(AccessError::InvalidReturn),
        None => Ok(None),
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
        if let Some(callback_url) = callback_url.as_deref() {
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
        if let Some(callback_url) = callback_url.as_deref() {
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
        if let Some(callback_url) = callback_url.as_deref() {
            body.push_str(&format!(",\"callbackURL\":{}", quoted(callback_url)));
        }
        body.push('}');
        self.post(VERIFY_EMAIL_PATH, &body, user_ok)
    }

    fn sign_in_social(
        &self,
        provider: &str,
        callback_url: Option<&str>,
    ) -> Result<String, AccessError> {
        if !valid_directory_provider(provider) {
            return Err(AccessError::Unavailable);
        }
        let callback_url =
            checked_callback(callback_url)?.unwrap_or_else(|| DEFAULT_FRONT_HOME.to_owned());
        let body = format!(
            "{{\"provider\":{},\"callbackURL\":{}}}",
            quoted(provider),
            quoted(&callback_url)
        );
        let reply = self.send(SIGN_IN_SOCIAL_PATH, &body)?;
        if !(200..300).contains(&reply.status) {
            return Err(map_error(reply.status, &reply.body));
        }
        let url = top_string(&reply.body, "url").ok_or(AccessError::Unavailable)?;
        if valid_social_redirect(&url) {
            Ok(url)
        } else {
            Err(AccessError::Unavailable)
        }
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

const FRONT_CSS: &str = include_str!("foundation.css");
const FRONT_EXTRA_CSS: &str = ".fx-front-skip{position:absolute;width:1px;height:1px;overflow:hidden;clip:rect(0 0 0 0);white-space:nowrap}.fx-front-skip:focus{position:static;width:auto;height:auto;clip:auto}.fx-front-head{max-width:1120px;margin:20px auto 0}.fx-front-foot{max-width:1120px;margin:0 auto;padding:16px 0 28px}.fx-front-main{outline:none}";
const MANIFEST_FILE: &str = "manifest.webmanifest";
const ICON_192_FILE: &str = "icon/192";
const ICON_512_FILE: &str = "icon/512";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrontScope {
    Pms,
    Pos,
}

impl FrontScope {
    pub fn suffix(self) -> &'static str {
        match self {
            Self::Pms => "PMS",
            Self::Pos => "POS",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Pms => "PMS Front",
            Self::Pos => "POS Front",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Pms => "Property management front desk",
            Self::Pos => "Point of sale front desk",
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::Pms => "pms",
            Self::Pos => "pos",
        }
    }

    pub fn nav_label(self) -> &'static str {
        match self {
            Self::Pms => "PMS front sections",
            Self::Pos => "POS front sections",
        }
    }

    pub fn home_label(self) -> &'static str {
        match self {
            Self::Pms => "PMS home",
            Self::Pos => "POS home",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrontMode {
    Standalone,
    Shell,
}

pub fn front_role_authorized(scope: FrontScope, roles: &[String]) -> bool {
    let wanted: &[&str] = match scope {
        FrontScope::Pms => &["pms_frontdesk", "pms.frontdesk"],
        FrontScope::Pos => &["pos_cashier", "pos_manager"],
    };
    roles.iter().any(|role| wanted.contains(&role.as_str()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrontGate {
    Allow,
    Recover,
    Denied,
}

pub fn front_gate(scope: Option<FrontScope>, roles: Option<&[String]>, expired: bool) -> FrontGate {
    match scope {
        None => FrontGate::Allow,
        Some(scope) => match roles {
            None if expired => FrontGate::Recover,
            None => FrontGate::Denied,
            Some(roles) if front_role_authorized(scope, roles) => FrontGate::Allow,
            Some(_) => FrontGate::Denied,
        },
    }
}

#[allow(dead_code)]
pub fn front_role_denied(scope: Option<FrontScope>, roles: Option<&[String]>) -> bool {
    front_gate(scope, roles, false) == FrontGate::Denied
}

fn brand_ok(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 80
        && !value.chars().any(|ch| ch.is_control())
}

pub fn front_title(scope: FrontScope, brand: Option<&str>) -> String {
    match brand.map(str::trim) {
        Some(value) if brand_ok(value) => format!("{value} {}", scope.suffix()),
        _ => scope.title().to_owned(),
    }
}

pub fn front_description(scope: FrontScope, company: Option<&str>) -> String {
    match company.map(str::trim) {
        Some(value) if brand_ok(value) => match scope {
            FrontScope::Pms => format!("{value} property management"),
            FrontScope::Pos => format!("{value} point of sale"),
        },
        _ => scope.description().to_owned(),
    }
}

fn front_href(mode: FrontMode, base: Option<&str>, file: &str) -> String {
    let root = format!("/{file}");
    if mode == FrontMode::Standalone {
        return root;
    }
    let Some(base) = base else {
        return root;
    };
    let base = base.trim();
    if !base.ends_with('/') {
        return root;
    }
    let joined = format!("{base}{file}");
    if valid_return_path(&joined) && !secret_param_present(&joined) {
        joined
    } else {
        root
    }
}

pub fn front_manifest_href(mode: FrontMode, base: Option<&str>) -> String {
    front_href(mode, base, MANIFEST_FILE)
}

pub fn front_icon_href(mode: FrontMode, base: Option<&str>, large: bool) -> String {
    front_href(
        mode,
        base,
        if large {
            ICON_512_FILE
        } else {
            ICON_192_FILE
        },
    )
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
    blocked: bool,
) {
    if blocked || matches!(*state.read(), LoginState::Busy | LoginState::Done) {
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
    scope: Option<FrontScope>,
    roles: Option<Vec<String>>,
) -> Element {
    let mut email = use_signal(String::new);
    let mut password = use_signal(String::new);
    let mut state = use_signal(|| LoginState::Idle);
    let mut seen_scope = use_signal(|| scope);
    let journey = login_return(next.as_deref());
    let home = journey
        .clone()
        .unwrap_or_else(|| DEFAULT_FRONT_HOME.to_owned());
    let forgot = safe_href(forgot_href.as_deref(), DEFAULT_FORGOT_HREF);
    let verify = safe_href(verify_href.as_deref(), DEFAULT_VERIFY_HREF);
    let expired = session_expired.unwrap_or(false);
    let gate = front_gate(scope, roles.as_deref(), expired);
    let role_denied = gate == FrontGate::Denied;
    let scope_changed = *seen_scope.read() != scope;
    if scope_changed {
        seen_scope.set(scope);
        email.set(String::new());
        password.set(String::new());
        state.set(LoginState::Idle);
    }
    let stale_done = expired && matches!(*state.read(), LoginState::Done);
    if stale_done {
        state.set(LoginState::Idle);
    }
    let callback_url = journey.filter(|value| value != DEFAULT_FRONT_HOME);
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
                if role_denied {
                    p { class: "fx-error", role: "alert", "{access_error_copy(AccessError::UnauthorizedRole)}" }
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
                                submit_login(email_port.clone(), email, password, state, email_next.clone(), role_denied);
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
                                submit_login(password_port.clone(), email, password, state, password_next.clone(), role_denied);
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
                        disabled: busy || role_denied,
                        onclick: move |_| {
                            submit_login(submit_port.clone(), email, password, state, submit_next.clone(), role_denied);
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

#[component]
pub fn FrontLayout(
    scope: FrontScope,
    mode: FrontMode,
    base: Option<String>,
    brand: Option<String>,
    company: Option<String>,
    home_href: Option<String>,
    children: Element,
) -> Element {
    let standalone = mode == FrontMode::Standalone;
    let title = front_title(scope, brand.as_deref());
    let description = front_description(scope, company.as_deref());
    let manifest = front_manifest_href(mode, base.as_deref());
    let icon_192 = front_icon_href(mode, base.as_deref(), false);
    let icon_512 = front_icon_href(mode, base.as_deref(), true);
    let home = safe_href(home_href.as_deref(), DEFAULT_FRONT_HOME);
    let root_class = format!("fx-root fx-front-{}", scope.slug());
    rsx! {
        div { class: "{root_class}",
            style { "{FRONT_CSS}" }
            style { "{FRONT_EXTRA_CSS}" }
            document::Title { "{title}" }
            document::Meta { name: "application-name", content: "{title}" }
            document::Meta { name: "description", content: "{description}" }
            document::Link { rel: "manifest", href: "{manifest}" }
            document::Link { rel: "icon", href: "{icon_192}" }
            document::Link { rel: "icon", href: "{icon_512}" }
            if standalone {
                a { class: "fx-front-skip", href: "#fa-front-main", "Skip to main content" }
                header { class: "fx-front-head",
                    p { class: "fx-eyebrow", "{scope.suffix()} · Front" }
                    h1 { class: "fx-title", "{title}" }
                    nav { class: "fx-front-nav", aria_label: "{scope.nav_label()}",
                        a {
                            class: "fx-btn fx-btn-ghost",
                            href: "{home}",
                            aria_label: "{scope.home_label()}",
                            "{scope.home_label()}"
                        }
                    }
                }
            }
            main { id: "fa-front-main", class: "fx-front-main", tabindex: "-1",
                {children}
            }
            if standalone {
                footer { class: "fx-front-foot",
                    p { class: "fx-muted", "{scope.description()}" }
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

    #[test]
    fn front_titles_distinct_and_safe() {
        assert_eq!(front_title(FrontScope::Pms, None), "PMS Front");
        assert_eq!(front_title(FrontScope::Pos, None), "POS Front");
        assert_eq!(front_title(FrontScope::Pms, Some(" Acme ")), "Acme PMS");
        assert_eq!(front_title(FrontScope::Pos, Some("Acme")), "Acme POS");
        assert_eq!(front_title(FrontScope::Pms, Some("")), "PMS Front");
        assert_eq!(front_title(FrontScope::Pos, Some("a\nb")), "POS Front");
        assert_eq!(
            front_title(FrontScope::Pms, Some(&"a".repeat(81))),
            "PMS Front"
        );
        assert_eq!(
            front_description(FrontScope::Pms, Some("Acme")),
            "Acme property management"
        );
        assert_eq!(
            front_description(FrontScope::Pos, Some("Acme")),
            "Acme point of sale"
        );
        assert_ne!(
            front_description(FrontScope::Pms, None),
            front_description(FrontScope::Pos, None)
        );
    }

    #[test]
    fn front_assets_cover_standalone_and_shell() {
        assert_eq!(
            front_manifest_href(FrontMode::Standalone, None),
            "/manifest.webmanifest"
        );
        assert_eq!(
            front_icon_href(FrontMode::Standalone, None, false),
            "/icon/192"
        );
        assert_eq!(
            front_icon_href(FrontMode::Standalone, None, true),
            "/icon/512"
        );
        assert_eq!(
            front_manifest_href(FrontMode::Shell, Some("/front/h/c/pms/")),
            "/front/h/c/pms/manifest.webmanifest"
        );
        assert_eq!(
            front_manifest_href(FrontMode::Shell, Some("/front/h/c/pos/")),
            "/front/h/c/pos/manifest.webmanifest"
        );
        assert_eq!(
            front_icon_href(FrontMode::Shell, Some("/front/h/c/pos/"), false),
            "/front/h/c/pos/icon/192"
        );
        assert_eq!(
            front_manifest_href(FrontMode::Shell, Some("/front/h/c/pms")),
            "/manifest.webmanifest"
        );
        assert_eq!(
            front_manifest_href(FrontMode::Shell, Some("https://evil.example/x/")),
            "/manifest.webmanifest"
        );
        assert_eq!(
            front_manifest_href(FrontMode::Shell, Some("/front/h/c/pms/?token=x")),
            "/manifest.webmanifest"
        );
        assert!(FRONT_CSS.contains(".fx-root"));
        assert!(FRONT_CSS.contains(".fx-card"));
    }

    const TX: &str = "12345678-1234-4234-8234-1234567890ab";
    const STATE43: &str = concat!("ssssssssss", "ssssssssss", "ssssssssss", "ssssssssss", "sss");
    const CHALLENGE43: &str =
        concat!("cccccccccc", "cccccccccc", "cccccccccc", "cccccccccc", "ccc");
    const PROVIDER: &str = "directory-12345678-1234-4234-8234-1234567890ab";

    fn sso_return() -> String {
        format!("/sso/authorize?transaction={TX}&state={STATE43}&challenge={CHALLENGE43}")
    }

    #[test]
    fn journey_accepts_exact_sso_and_legal_returns() {
        assert_eq!(STATE43.len(), 43);
        assert_eq!(CHALLENGE43.len(), 43);
        assert_eq!(sso_authorize_return(&sso_return()), Some(sso_return()));
        let reordered =
            format!("/sso/authorize?state={STATE43}&challenge={CHALLENGE43}&transaction={TX}");
        assert_eq!(sso_authorize_return(&reordered), Some(sso_return()));
        assert_eq!(
            legal_enrollment_return("/legal-portal/continue?share=share_1&holding=acme"),
            Some("/legal-portal/continue?holding=acme&share=share_1".to_owned())
        );
        assert_eq!(login_return(Some(&sso_return())), Some(sso_return()));
        assert_eq!(
            journey_home(Some("/legal-portal/continue?holding=acme&share=s1")),
            "/legal-portal/continue?holding=acme&share=s1"
        );
        assert_eq!(journey_home(Some("https://evil.example/x")), "/");
        assert_eq!(journey_home(Some("//evil.example/x")), "/");
        assert_eq!(journey_home(None), "/");
    }

    #[test]
    fn journey_rejects_tampered_sso_and_legal_returns() {
        assert_eq!(sso_authorize_return("/sso/authorize?transaction=x"), None);
        let extra = format!("{}&next=/", sso_return());
        assert_eq!(sso_authorize_return(&extra), None);
        let dup = format!("{}&state={STATE43}", sso_return());
        assert_eq!(sso_authorize_return(&dup), None);
        let short_state = format!(
            "/sso/authorize?transaction={TX}&state={}&challenge={CHALLENGE43}",
            "s".repeat(42)
        );
        assert_eq!(sso_authorize_return(&short_state), None);
        let upper_tx = format!(
            "/sso/authorize?transaction={}&state={STATE43}&challenge={CHALLENGE43}",
            TX.to_uppercase()
        );
        assert_eq!(sso_authorize_return(&upper_tx), None);
        assert_eq!(login_return(Some(&upper_tx)), None);
        assert_eq!(
            legal_enrollment_return("/legal-portal/continue?holding=acme&share=s1&token=x"),
            None
        );
        assert_eq!(
            legal_enrollment_return("/legal-portal/continue?holding=acme&share=s1#token=x"),
            None
        );
        assert_eq!(
            legal_enrollment_return("/legal-portal/continue?holding=acme.example&share=s1"),
            None
        );
        assert_eq!(
            legal_enrollment_return("https://evil.example/legal-portal/continue?holding=acme&share=s1"),
            None
        );
        assert_eq!(
            legal_enrollment_return("/legal-portal/continue?holding=acme"),
            None
        );
        assert_eq!(login_return(Some("/legal-portal/continue?holding=acme")), None);
        assert_eq!(login_return(Some("/legal-portal/continue?share=s1")), None);
        assert_eq!(login_return(Some("/legal-portal/continue")), None);
        assert_eq!(
            login_return(Some("/legal-portal/continue?holding=acme&share=s1&token=x")),
            None
        );
        assert_eq!(
            login_return(Some("/legal-portal/continue?holding=acme&share=s1&next=/")),
            None
        );
        assert_eq!(
            login_return(Some("/legal-portal/continue?holding=acme&share=s1&share=s2")),
            None
        );
        assert_eq!(
            login_return(Some("/legal-portal/continue?holding=acme.example&share=s1")),
            None
        );
        assert_eq!(
            login_return(Some("/legal-portal/continue?holding=acme&share=s1#token=x")),
            None
        );
        assert_eq!(
            login_return(Some("/legal%2dportal/continue?holding=acme&share=s1")),
            None
        );
        assert_eq!(
            login_return(Some("/legal-portal/continue%3Fholding=acme&share=s1")),
            None
        );
        assert_eq!(
            login_return(Some("/legal-portal/continue?share=s1&holding=acme")),
            Some("/legal-portal/continue?holding=acme&share=s1".to_owned())
        );
        assert_eq!(
            login_return(Some("/legal-portal/continue?holding=ac%6de&share=s1")),
            Some("/legal-portal/continue?holding=acme&share=s1".to_owned())
        );
    }

    #[test]
    fn product_return_strips_credentials_and_rejects_auth_heads() {
        assert_eq!(
            product_return("/pms/front-desk?code=a&status=open&state=b&token=c&session_token=d&_rsc=1#frag"),
            Some("/pms/front-desk?status=open".to_owned())
        );
        assert_eq!(product_return("/login"), None);
        assert_eq!(product_return("/login?next=%2F"), None);
        assert_eq!(product_return("/sso/start?next=%2F"), None);
        assert_eq!(product_return("/api/auth/sign-in/email"), None);
        assert_eq!(product_return("/product-entry"), None);
        assert_eq!(product_return("//evil.example/x"), None);
        assert_eq!(product_return("https://evil.example/x"), None);
        assert_eq!(product_return("/%2f%2fevil.example"), None);
        assert_eq!(
            product_return("/front-access/login?next=%2Fhome"),
            Some("/front-access/login?next=%2Fhome".to_owned())
        );
        assert_eq!(product_return("/"), Some("/".to_owned()));
    }

    #[test]
    fn sign_in_passes_sso_and_legal_callbacks_and_rejects_off_origin() {
        let (port, seen) = fake_port(200, USER_OK);
        let sso = sso_return();
        assert_eq!(port.sign_in("a@b.co", "correct horse", Some(&sso)), Ok(()));
        assert_eq!(
            port.sign_in("a@b.co", "correct horse", Some("/legal-portal/continue?holding=acme&share=s1")),
            Ok(())
        );
        let captured = seen.lock().unwrap();
        assert!(captured[0].2.contains(&format!("\"callbackURL\":\"{sso}\"")));
        assert!(captured[1]
            .2
            .contains("\"callbackURL\":\"/legal-portal/continue?holding=acme&share=s1\""));
        drop(captured);
        let (evil, seen_evil) = fake_port(200, USER_OK);
        assert_eq!(
            evil.sign_in("a@b.co", "correct horse", Some("https://evil.example/x")),
            Err(AccessError::InvalidReturn)
        );
        assert!(seen_evil.lock().unwrap().is_empty());
    }

    #[test]
    fn sign_in_social_posts_directory_provider_and_returns_redirect() {
        let (port, seen) =
            fake_port(200, "{\"url\":\"https://idp.example/authorize?state=abc\"}");
        assert_eq!(
            port.sign_in_social(PROVIDER, Some("/onboarding")),
            Ok("https://idp.example/authorize?state=abc".to_owned())
        );
        let captured = seen.lock().unwrap();
        assert_eq!(captured.len(), 1);
        assert_eq!(
            captured[0].0,
            "https://account.example/api/auth/sign-in/social"
        );
        assert!(captured[0]
            .2
            .contains(&format!("\"provider\":\"{PROVIDER}\"")));
        assert!(captured[0].2.contains("\"callbackURL\":\"/onboarding\""));
        drop(captured);
        let (escaped, _) =
            fake_port(200, "{\"url\":\"https://idp.example/a?x=1\\u0026y=2\"}");
        assert_eq!(
            escaped.sign_in_social(PROVIDER, None),
            Ok("https://idp.example/a?x=1&y=2".to_owned())
        );
    }

    #[test]
    fn sign_in_social_rejects_bad_provider_next_and_redirect() {
        let (bad_provider, seen_bad) = fake_port(200, "{\"url\":\"https://idp.example/x\"}");
        assert_eq!(
            bad_provider.sign_in_social("directory-x", None),
            Err(AccessError::Unavailable)
        );
        assert_eq!(
            bad_provider.sign_in_social("google", None),
            Err(AccessError::Unavailable)
        );
        assert!(seen_bad.lock().unwrap().is_empty());
        let (evil_next, seen_evil) = fake_port(200, "{\"url\":\"https://idp.example/x\"}");
        assert_eq!(
            evil_next.sign_in_social(PROVIDER, Some("https://evil.example/x")),
            Err(AccessError::InvalidReturn)
        );
        assert_eq!(
            evil_next.sign_in_social(PROVIDER, Some("//evil.example/x")),
            Err(AccessError::InvalidReturn)
        );
        assert!(seen_evil.lock().unwrap().is_empty());
        for body in [
            "{\"url\":\"javascript:alert(1)\"}",
            "{\"url\":\"http://idp.example/x\"}",
            "{\"url\":\"https://user@idp.example/x\"}",
            "{\"url\":\"//evil.example/x\"}",
            "{\"status\":true}",
            "garbage",
        ] {
            let (port, _) = fake_port(200, body);
            assert_eq!(
                port.sign_in_social(PROVIDER, None),
                Err(AccessError::Unavailable),
                "body: {body}"
            );
        }
        let (denied, _) = fake_port(429, &error_body("RATE_LIMITED"));
        assert_eq!(
            denied.sign_in_social(PROVIDER, None),
            Err(AccessError::Throttled)
        );
    }

    #[test]
    fn front_roles_are_exact_and_scoped() {
        let owned = |roles: &[&str]| roles.iter().map(|role| role.to_string()).collect::<Vec<_>>();
        assert!(front_role_authorized(
            FrontScope::Pms,
            &owned(&["pms_frontdesk"])
        ));
        assert!(front_role_authorized(
            FrontScope::Pms,
            &owned(&["pms.frontdesk"])
        ));
        assert!(!front_role_authorized(
            FrontScope::Pms,
            &owned(&["PMS_FRONTDESK"])
        ));
        assert!(!front_role_authorized(
            FrontScope::Pms,
            &owned(&["pos_cashier"])
        ));
        assert!(!front_role_authorized(FrontScope::Pms, &owned(&[])));
        assert!(front_role_authorized(
            FrontScope::Pos,
            &owned(&["pos_cashier"])
        ));
        assert!(!front_role_authorized(
            FrontScope::Pos,
            &owned(&["pms_frontdesk"])
        ));
        assert!(!access_error_copy(AccessError::UnauthorizedRole).is_empty());
    }

    #[test]
    fn front_role_gate_fails_closed_without_roles() {
        let owned = |roles: &[&str]| roles.iter().map(|role| role.to_string()).collect::<Vec<_>>();
        assert!(front_role_denied(Some(FrontScope::Pms), None));
        assert!(front_role_denied(Some(FrontScope::Pos), None));
        assert!(!front_role_denied(
            Some(FrontScope::Pms),
            Some(&owned(&["pms_frontdesk"]))
        ));
        assert!(!front_role_denied(
            Some(FrontScope::Pos),
            Some(&owned(&["pos_manager"]))
        ));
        assert!(front_role_denied(
            Some(FrontScope::Pms),
            Some(&owned(&["pos_cashier"]))
        ));
        assert!(front_role_denied(Some(FrontScope::Pms), Some(&owned(&[]))));
        assert!(!front_role_denied(None, None));
        assert!(!front_role_denied(None, Some(&owned(&["pms_frontdesk"]))));
        assert!(!front_role_denied(None, Some(&owned(&[]))));
    }

    #[test]
    fn expired_front_gate_recovers_unknown_roles_and_preserves_explicit_denial() {
        let owned = |roles: &[&str]| roles.iter().map(|role| role.to_string()).collect::<Vec<_>>();
        assert_eq!(front_gate(Some(FrontScope::Pms), None, true), FrontGate::Recover);
        assert_eq!(front_gate(Some(FrontScope::Pos), None, true), FrontGate::Recover);
        assert_eq!(front_gate(Some(FrontScope::Pms), None, false), FrontGate::Denied);
        assert_eq!(
            front_gate(Some(FrontScope::Pms), Some(&owned(&[])), true),
            FrontGate::Denied
        );
        assert_eq!(
            front_gate(Some(FrontScope::Pms), Some(&owned(&["pos_cashier"])), true),
            FrontGate::Denied
        );
        assert_eq!(
            front_gate(Some(FrontScope::Pos), Some(&owned(&["pms_frontdesk"])), true),
            FrontGate::Denied
        );
        assert_eq!(
            front_gate(Some(FrontScope::Pms), Some(&owned(&["pms_frontdesk"])), true),
            FrontGate::Allow
        );
        assert_eq!(
            front_gate(Some(FrontScope::Pos), Some(&owned(&["pos_manager"])), false),
            FrontGate::Allow
        );
        assert_eq!(front_gate(None, None, true), FrontGate::Allow);
        assert_eq!(front_gate(None, Some(&owned(&[])), true), FrontGate::Allow);
        assert!(front_role_denied(Some(FrontScope::Pms), None));
        assert!(!front_role_denied(None, None));
    }
}
