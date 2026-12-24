//! Native AI provider settings HTTP ingress.
//!
//! Transport facts only: one registered Host/Holding target, the retained path
//! table (`/`, `/{id}`, `/selection`, `/discover`, `/{id}/test`,
//! `/{id}/activate`, `/{id}/disable`, `/{id}/delete`, `/{id}/models`), the
//! origin and idempotency contract. Current authority, credential sealing,
//! provider transport, receipts, audit and outbox remain behind the backend
//! trait. Credential/provider adapters fail closed until A1.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;
const KEY_LIMIT: usize = 180;

pub type AiProviderHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct AiProviderHttpReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub path: Vec<String>,
}

pub struct AiProviderHttpCommandRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub path: Vec<String>,
    pub key: Option<&'a str>,
    pub body: serde_json::Value,
}

pub trait AiProviderHttpBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: AiProviderHttpReadRequest<'a>,
    ) -> AiProviderHttpFuture<'a, serde_json::Value>;
    fn command<'a>(
        &'a self,
        request: AiProviderHttpCommandRequest<'a>,
    ) -> AiProviderHttpFuture<'a, serde_json::Value>;
}

pub struct AiProviderHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn AiProviderHttpBackend>,
}

struct AiProviderHttpState {
    targets: BTreeMap<(String, String), AiProviderHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    BusinessError::invalid("AI_REQUEST_INVALID", "Use one bounded AI provider request.")
}
fn key_required() -> BusinessError {
    BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
}
fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}
fn company_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "AI_COMPANY_MISMATCH",
        "The AI provider configuration belongs to another Company scope.",
    )
}
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "AI_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}
fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
}
fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (rest, None),
        };
        !host.is_empty()
            && !host
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|port| {
                (1..=5).contains(&port.chars().count())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
    })
}
fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(malformed());
    }
    first
        .map(|value| value.to_str().map_err(|_| malformed()))
        .transpose()
}
fn status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}
fn normalized_key(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect()
}
fn credential_key(name: &str) -> bool {
    let normalized = normalized_key(name);
    normalized == "auth"
        || normalized == "dsn"
        || [
        "key",
        "token",
        "secret",
        "password",
        "passwd",
        "passphrase",
        "pwd",
        "credential",
        "bearer",
        "authorization",
        "cookie",
    ]
    .iter()
    .any(|key| normalized.contains(key))
}
fn bearer_run(lower: &str) -> bool {
    let mut from = 0;
    while let Some(at) = lower[from..].find("bearer") {
        let start = from + at;
        let rest = &lower[start + 6..];
        if rest.starts_with([' ', '\t', '\n', '\r']) {
            let token = rest.trim_start_matches(|c: char| matches!(c, ' ' | '\t' | '\n' | '\r'));
            let count = token
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
                .filter(|c| c.is_ascii_alphanumeric())
                .count();
            if count >= 12 {
                return true;
            }
        }
        from = start + 6;
    }
    false
}
fn secret_token(message: &str) -> bool {
    message.split_whitespace().any(|word| {
        let token = word.trim_end_matches(|c: char| matches!(c, ',' | ';' | '.'));
        if token.len() >= 20 && token.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
            return token.bytes().any(|byte| byte.is_ascii_digit())
                && token.bytes().any(|byte| byte.is_ascii_alphabetic());
        }
        if token.len() < 12 || !token.contains(|c: char| matches!(c, '-' | '_')) {
            return false;
        }
        let lower = token.to_lowercase();
        token.bytes().any(|byte| byte.is_ascii_digit())
            || lower.split(|c: char| matches!(c, '-' | '_')).any(|part| {
                [
                    "apikey",
                    "bearer",
                    "credential",
                    "credentials",
                    "passwd",
                    "passphrase",
                    "password",
                    "secret",
                    "token",
                ]
                .contains(&part)
            })
    })
}
fn shaped(value: &str, bare_bearer: bool) -> bool {
    let lower = value.to_lowercase();
    let bearer = if bare_bearer {
        lower.contains("bearer ")
            || lower.contains("bearer\t")
            || lower.contains("bearer\n")
            || lower.contains("bearer\r")
    } else {
        bearer_run(&lower)
    };
    if bearer || lower.contains("-----begin")
        || [
            "ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_", "xoxb-", "xoxp-", "xoxa-",
            "xoxr-",
        ]
        .iter()
        .any(|prefix| lower.contains(prefix))
    {
        return true;
    }
    let mut from = 0;
    while from < lower.len() {
        let start = match (
            lower[from..].find("sk-").map(|at| from + at),
            lower[from..].find("sk_").map(|at| from + at),
        ) {
            (Some(dash), Some(under)) => dash.min(under),
            (Some(start), None) | (None, Some(start)) => start,
            (None, None) => break,
        };
        let tail = lower[start + 3..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .filter(|c| c.is_ascii_alphanumeric())
            .count();
        if tail >= 16 {
            return true;
        }
        from = start + 3;
    }
    let mut from = 0;
    while let Some(at) = lower[from..].find("akia") {
        let start = from + at;
        let tail = lower[start + 4..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .count();
        if tail >= 12 {
            return true;
        }
        from = start + 4;
    }
    const KEYS: &[&str] = &[
        "password",
        "passwd",
        "api_key",
        "api-key",
        "apikey",
        "access_token",
        "access-token",
        "accesskey",
        "auth_token",
        "secret_key",
        "secret-key",
        "secretkey",
        "client_secret",
        "private_key",
        "privatekey",
        "token",
        "secret",
        "authorization",
        "credential",
        "credentials",
    ];
    KEYS.iter().any(|key| {
        let mut from = 0;
        while let Some(at) = lower[from..].find(key) {
            let mut rest = lower[from + at + key.len()..].trim_start();
            if rest.starts_with(['"', '\'', '`']) {
                rest = rest[1..].trim_start();
            }
            if rest.starts_with('=') || rest.starts_with(':') {
                return true;
            }
            from += at + key.len();
        }
        false
    })
}
fn credential_shaped(value: &str) -> bool {
    shaped(value, true)
}
fn message_shaped(value: &str) -> bool {
    shaped(value, false) || secret_token(value)
}
fn strip_userinfo(text: &str) -> String {
    let mut out = text.to_owned();
    let mut from = 0;
    while let Some(at) = out[from..].find("://") {
        let start = from + at + 3;
        let end = out[start..]
            .find(|c: char| matches!(c, '/' | '?' | '#'))
            .map(|i| start + i)
            .unwrap_or(out.len());
        match out[start..end].find('@') {
            Some(user) => {
                out.replace_range(start..start + user + 1, "");
                from = start;
            }
            None => from = end,
        }
    }
    out
}
fn scrub_text(text: &str, secrets: &[String]) -> String {
    scrub_mode(text, secrets, true)
}
fn scrub_mode(text: &str, secrets: &[String], bare_bearer: bool) -> String {
    let mut out = text.to_owned();
    let mut ordered: Vec<&String> = secrets
        .iter()
        .filter(|secret| secret.chars().count() >= 8)
        .collect();
    ordered.sort_by_key(|secret| std::cmp::Reverse(secret.len()));
    for secret in ordered {
        if out.contains(secret.as_str()) {
            out = out.replace(secret.as_str(), "[REDACTED]");
        }
    }
    let out = strip_userinfo(&out);
    let flagged = if bare_bearer {
        credential_shaped(&out)
    } else {
        shaped(&out, false)
    };
    if flagged {
        "[REDACTED]".to_owned()
    } else {
        out
    }
}
fn generic_error(kind: FailureKind) -> (&'static str, &'static str) {
    match kind {
        FailureKind::InvalidInput => (
            "AI_REQUEST_INVALID",
            "Use one bounded AI provider request.",
        ),
        FailureKind::Unauthenticated => ("UNAUTHENTICATED", "Sign in required."),
        FailureKind::Forbidden => ("ORIGIN_FORBIDDEN", "Use the application origin."),
        FailureKind::NotFound => ("NOT_FOUND", "Not found."),
        FailureKind::Conflict => ("CONFLICT", "The record changed."),
        FailureKind::Unavailable => (
            "AI_PROVIDERS_UNAVAILABLE",
            "The AI provider service is unavailable.",
        ),
    }
}
fn valid_code(code: &str) -> bool {
    (2..=64).contains(&code.chars().count())
        && code
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_uppercase())
        && code
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}
fn valid_message(message: &str, secrets: &[String]) -> bool {
    (1..=200).contains(&message.chars().count())
        && message
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_uppercase())
        && message.ends_with('.')
        && message
            .chars()
            .all(|c| (' '..='~').contains(&c))
        && !message_shaped(message)
        && !secrets
            .iter()
            .filter(|secret| secret.chars().count() >= 8)
            .any(|secret| message.contains(secret.as_str()))
}
fn error_response(error: BusinessError, secrets: &[String]) -> Response {
    let (fallback_code, fallback_message) = generic_error(error.kind);
    let code = if valid_code(error.code)
        && !secrets.iter().any(|secret| {
            secret.eq_ignore_ascii_case(error.code)
                || (secret.chars().count() >= 8
                    && error
                        .code
                        .to_lowercase()
                        .contains(&secret.to_lowercase()))
        })
    {
        error.code
    } else {
        fallback_code
    };
    let message = if valid_message(error.message, secrets) {
        scrub_mode(error.message, secrets, false)
    } else {
        fallback_message.to_owned()
    };
    let mut response = (
        status(error.kind),
        Json(serde_json::json!({
            "error": {
                "code": code,
                "message": message,
            }
        })),
    )
        .into_response();
    no_store(&mut response);
    response
}
fn debug_key(name: &str) -> bool {
    let normalized = normalized_key(name);
    normalized.contains("debug")
        || normalized == "stack"
        || normalized == "stacktrace"
        || normalized == "traceback"
}
fn no_store(response: &mut Response) {
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
}
fn redact(value: &mut serde_json::Value, secrets: &[String]) {
    match value {
        serde_json::Value::Object(map) => {
            let drop: Vec<String> = map
                .iter()
                .filter(|(name, entry)| {
                    debug_key(name)
                        || (credential_key(name)
                            && !matches!(
                                entry,
                                serde_json::Value::Bool(_) | serde_json::Value::Number(_)
                            ))
                })
                .map(|(name, _)| name.clone())
                .collect();
            for name in drop {
                map.remove(&name);
            }
            for entry in map.values_mut() {
                redact(entry, secrets);
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                redact(item, secrets);
            }
        }
        serde_json::Value::String(text) => {
            *text = scrub_text(text, secrets);
        }
        _ => {}
    }
}
fn push_secret(secrets: &mut Vec<String>, value: &str) {
    let value = value.trim();
    if value.chars().count() >= 8 {
        secrets.push(value.to_owned());
    }
}
fn collect_secrets(value: &serde_json::Value, secrets: &mut Vec<String>) {
    match value {
        serde_json::Value::Object(map) => {
            for (name, entry) in map {
                if credential_key(name) {
                    if let serde_json::Value::String(text) = entry {
                        push_secret(secrets, text);
                    }
                }
                collect_secrets(entry, secrets);
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                collect_secrets(item, secrets);
            }
        }
        _ => {}
    }
}
fn header_secrets(headers: &HeaderMap) -> Vec<String> {
    let mut secrets = Vec::new();
    for name in [
        header::AUTHORIZATION,
        header::COOKIE,
        HeaderName::from_static("idempotency-key"),
    ] {
        if let Some(value) = headers.get(name).and_then(|value| value.to_str().ok()) {
            push_secret(&mut secrets, value);
            let mut words = value.split_whitespace();
            if words
                .next()
                .is_some_and(|word| word.eq_ignore_ascii_case("bearer"))
            {
                if let Some(token) = words.next() {
                    push_secret(&mut secrets, token);
                }
            }
        }
    }
    secrets
}
fn bounded(body: serde_json::Value, created: bool) -> Response {
    let mut response = (
        if created {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        },
        Json(body),
    )
        .into_response();
    no_store(&mut response);
    response
}
fn respond(
    result: Result<serde_json::Value, BusinessError>,
    created: bool,
    secrets: &[String],
) -> Response {
    match result {
        Ok(mut data) => {
            let mut all = secrets.to_vec();
            collect_secrets(&data, &mut all);
            redact(&mut data, &all);
            bounded(serde_json::json!({"data": data}), created)
        }
        Err(error) => error_response(error, secrets),
    }
}
fn scope_conflicts(body: &serde_json::Value, slug: &str) -> bool {
    match body {
        serde_json::Value::Object(map) => map.iter().any(|(name, value)| {
            if value.is_null() {
                return false;
            }
            let key = normalized_key(name);
            let named = if key.contains("holdingslug") {
                value.as_str() != Some(slug)
            } else {
                [
                    "companyid",
                    "holdingid",
                    "tenantid",
                    "companyslug",
                    "tenantslug",
                ]
                .iter()
                .any(|stem| key.contains(stem))
                    || matches!(key.as_str(), "company" | "holding" | "tenant")
            };
            named || scope_conflicts(value, slug)
        }),
        serde_json::Value::Array(items) => {
            items.iter().any(|item| scope_conflicts(item, slug))
        }
        _ => false,
    }
}
fn target<'a>(
    state: &'a AiProviderHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a AiProviderHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}
fn require_origin(
    target: &AiProviderHttpTarget,
    headers: &HeaderMap,
    mutation: bool,
) -> Result<(), BusinessError> {
    let origin = unique_header(headers, header::ORIGIN)?;
    if mutation && origin != Some(target.origin.as_str())
        || origin.is_some_and(|value| value != target.origin)
    {
        return Err(origin_forbidden());
    }
    Ok(())
}
fn path_segments(path: Option<String>) -> Result<Vec<String>, BusinessError> {
    let Some(path) = path else {
        return Ok(Vec::new());
    };
    let segments = path
        .split('/')
        .filter(|segment| !segment.is_empty())
        .map(str::to_owned)
        .collect::<Vec<_>>();
    if segments.len() > 2
        || segments
            .iter()
            .any(|segment| segment.chars().count() > 180 || segment.chars().any(char::is_control))
    {
        return Err(missing());
    }
    Ok(segments)
}

async fn read(
    State(state): State<Arc<AiProviderHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    read_at(state, slug, Vec::new(), request).await
}

async fn read_path(
    State(state): State<Arc<AiProviderHttpState>>,
    Path((slug, path)): Path<(String, String)>,
    request: Request,
) -> Response {
    let segments = match path_segments(Some(path)) {
        Ok(segments) => segments,
        Err(error) => return error_response(error, &[]),
    };
    read_at(state, slug, segments, request).await
}

async fn read_at(
    state: Arc<AiProviderHttpState>,
    slug: String,
    path: Vec<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let secrets = header_secrets(&headers);
    if request.uri().query().is_some() {
        return error_response(malformed(), &secrets);
    }
    let result: Result<serde_json::Value, BusinessError> = async move {
        let target = target(&state, &headers, &slug)?;
        require_origin(target, &headers, false)?;
        target
            .backend
            .read(AiProviderHttpReadRequest {
                host: unique_header(&headers, header::HOST)?.ok_or_else(missing)?,
                holding_slug: &slug,
                headers: &headers,
                path,
            })
            .await
    }
    .await;
    respond(result, false, &secrets)
}

async fn command(
    State(state): State<Arc<AiProviderHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    command_at(state, slug, Vec::new(), request).await
}

async fn command_path(
    State(state): State<Arc<AiProviderHttpState>>,
    Path((slug, path)): Path<(String, String)>,
    request: Request,
) -> Response {
    let segments = match path_segments(Some(path)) {
        Ok(segments) => segments,
        Err(error) => return error_response(error, &[]),
    };
    command_at(state, slug, segments, request).await
}

async fn command_at(
    state: Arc<AiProviderHttpState>,
    slug: String,
    path: Vec<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let mut secrets = header_secrets(&headers);
    if request.uri().query().is_some() {
        return error_response(malformed(), &secrets);
    }
    let body = match to_bytes(request.into_body(), BODY_LIMIT).await {
        Ok(body) => body,
        Err(_) => return error_response(malformed(), &secrets),
    };
    if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&body) {
        collect_secrets(&value, &mut secrets);
    }
    let created = path.is_empty();
    let result: Result<serde_json::Value, BusinessError> = async move {
        let target = target(&state, &headers, &slug)?;
        require_origin(target, &headers, true)?;
        let discover = path.len() == 1 && path[0] == "discover";
        let key = unique_header(&headers, HeaderName::from_static("idempotency-key"))?;
        if !discover {
            let key = key.ok_or_else(key_required)?;
            if key.chars().count() < 8 || key.chars().count() > KEY_LIMIT || key.chars().any(char::is_control) {
                return Err(key_required());
            }
        }
        if unique_header(&headers, header::CONTENT_TYPE)?
            .is_none_or(|value| !value.starts_with("application/json"))
        {
            return Err(malformed());
        }
        let value: serde_json::Value = serde_json::from_slice(&body).map_err(|_| malformed())?;
        if !value.is_object() {
            return Err(malformed());
        }
        if scope_conflicts(&value, &slug) {
            return Err(company_mismatch());
        }
        target
            .backend
            .command(AiProviderHttpCommandRequest {
                host: unique_header(&headers, header::HOST)?.ok_or_else(missing)?,
                holding_slug: &slug,
                headers: &headers,
                path,
                key,
                body: value,
            })
            .await
    }
    .await;
    respond(result, created, &secrets)
}

pub fn ai_provider_http_router(
    targets: Vec<AiProviderHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut map = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || map
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/ai-providers",
            get(read).post(command),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/ai-providers/{*path}",
            get(read_path).post(command_path),
        )
        .with_state(Arc::new(AiProviderHttpState { targets: map })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secrets() -> Vec<String> {
        vec!["byok-secret-123".to_owned()]
    }

    #[test]
    fn redacts_byok_keys_and_preserves_safe_config() {
        let mut value = serde_json::json!({
            "apiKey": "byok-secret-123",
            "hasKey": true,
            "keyStorageReady": false,
            "baseUrl": "https://api.provider.com/v1",
            "local": "http://127.0.0.1:11434/v1",
            "nested": {"Authorization": "Bearer abcdefgh12345678", "tokenCount": 3},
            "models": ["model-1"],
            "test_error": "failed for byok-secret-123"
        });
        redact(&mut value, &secrets());
        assert!(value.get("apiKey").is_none());
        assert_eq!(value["hasKey"], true);
        assert_eq!(value["keyStorageReady"], false);
        assert_eq!(value["baseUrl"], "https://api.provider.com/v1");
        assert_eq!(value["local"], "http://127.0.0.1:11434/v1");
        assert!(value["nested"].get("Authorization").is_none());
        assert_eq!(value["nested"]["tokenCount"], 3);
        assert_eq!(value["models"][0], "model-1");
        assert_eq!(value["test_error"], "failed for [REDACTED]");
    }

    #[test]
    fn strips_endpoint_userinfo_and_credential_query() {
        assert_eq!(
            scrub_text("http://user:pass@127.0.0.1:11434/v1", &[]),
            "http://127.0.0.1:11434/v1"
        );
        assert_eq!(
            scrub_text("see https://user:pass@api.example.com/v1?q=1", &[]),
            "see https://api.example.com/v1?q=1"
        );
        assert_eq!(
            scrub_text("https://api.example.com/v1?api_key=abc123456", &[]),
            "[REDACTED]"
        );
        assert_eq!(
            scrub_text("https://api.example.com/v1", &[]),
            "https://api.example.com/v1"
        );
    }

    #[test]
    fn redacts_credential_shaped_free_text() {
        assert_eq!(scrub_text("sk-live-1234567890abcdef", &[]), "[REDACTED]");
        assert_eq!(
            scrub_text("used Bearer abcdefgh12345678", &[]),
            "[REDACTED]"
        );
        assert_eq!(
            scrub_text("connect failed for byok-secret-123", &secrets()),
            "connect failed for [REDACTED]"
        );
        assert_eq!(scrub_text("model-1", &[]), "model-1");
    }

    #[test]
    fn drops_broader_credential_field_names() {
        let mut value = serde_json::json!({
            "passwd": "passwd-value-1",
            "passphrase": "passphrase-value-1",
            "byokKey": "byok-value-12345",
            "sessionKey": "session-value-1",
            "csrfToken": "csrf-value-12345",
            "bearer": "bearer-value-123",
            "keys": ["array-key-value-1"],
            "name": "model-1",
            "hasKey": true,
            "tokenCount": 3
        });
        redact(&mut value, &[]);
        for dropped in [
            "passwd",
            "passphrase",
            "byokKey",
            "sessionKey",
            "csrfToken",
            "bearer",
            "keys",
        ] {
            assert!(value.get(dropped).is_none(), "{dropped}");
        }
        assert_eq!(value["name"], "model-1");
        assert_eq!(value["hasKey"], true);
        assert_eq!(value["tokenCount"], 3);
    }

    #[test]
    fn collects_broader_credential_names() {
        let body = serde_json::json!({
            "passwd": "passwd-value-1",
            "byokKey": "byok-value-12345",
            "name": "model-1"
        });
        let mut found = Vec::new();
        collect_secrets(&body, &mut found);
        assert!(found.contains(&"passwd-value-1".to_owned()));
        assert!(found.contains(&"byok-value-12345".to_owned()));
        assert!(!found.contains(&"model-1".to_owned()));
    }

    #[tokio::test]
    async fn respond_scrubs_echo_of_dropped_response_credential() {
        let data = serde_json::json!({
            "apiKey": "stored-secret-999",
            "test_error": "failed for stored-secret-999",
            "name": "model-1"
        });
        let response = respond(Ok(data), false, &[]);
        let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert!(body["data"].get("apiKey").is_none());
        assert_eq!(body["data"]["test_error"], "failed for [REDACTED]");
        assert_eq!(body["data"]["name"], "model-1");
    }

    #[tokio::test]
    async fn error_response_rejects_non_schema_leakage() {
        let secret = "byok-stored-secret-999";
        let code: &'static str =
            Box::leak(format!("provider failed for {secret}").into_boxed_str());
        let message: &'static str =
            Box::leak(format!("Upstream said {secret} for holding erpx\nsecond line.").into_boxed_str());
        let response = error_response(
            BusinessError::new(FailureKind::Unavailable, code, message),
            &[],
        );
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
        let text = String::from_utf8_lossy(&bytes);
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["error"]["code"], "AI_PROVIDERS_UNAVAILABLE");
        assert_eq!(
            body["error"]["message"],
            "The AI provider service is unavailable."
        );
        assert!(!text.contains(secret));
        assert!(!text.contains("erpx"));
        assert!(!text.contains("second line"));
    }

    #[test]
    fn error_response_keeps_schema_valid_static_error() {
        assert!(valid_code("AI_PROVIDER_TRANSPORT_UNAVAILABLE"));
        assert!(valid_code("NOT_FOUND"));
        assert!(!valid_code("provider failed"));
        assert!(!valid_code("x"));
        assert!(valid_message(
            "Native AI provider transport is unavailable until the A1 provider runtime is enabled.",
            &[]
        ));
        assert!(valid_message("Not found.", &[]));
        assert!(!valid_message("failed for byok-stored-secret-999.", &[]));
        assert!(!valid_message("Failed for byok-stored-secret-999", &[]));
        assert!(!valid_message(
            "Failed for byok-stored-secret-999.",
            &["byok-stored-secret-999".to_owned()]
        ));
        assert!(!valid_message("Line one.\nLine two.", &[]));
        assert!(valid_message(
            "Enter an API key before testing this Bearer connection.",
            &[]
        ));
        assert!(valid_message("Idempotency-Key is required.", &[]));
        assert!(valid_message(
            "Enter the base URL, such as http://127.0.0.1:11434/v1, without /chat/completions or /models.",
            &[]
        ));
        assert!(!valid_message(
            "Failed with Bearer token-value-123456.",
            &[]
        ));
        assert!(!valid_message(
            "Failed for stored-secret-value.",
            &[]
        ));
        assert!(!valid_message(
            "Failed for abcdefghijklmnopqrst1234.",
            &[]
        ));
    }

    #[tokio::test]
    async fn error_response_keeps_static_bearer_guidance() {
        let response = error_response(
            BusinessError::invalid(
                "AI_KEY_REQUIRED",
                "Enter an API key before testing this Bearer connection.",
            ),
            &[],
        );
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["error"]["code"], "AI_KEY_REQUIRED");
        assert_eq!(
            body["error"]["message"],
            "Enter an API key before testing this Bearer connection."
        );
    }

    #[test]
    fn drops_debug_output_fields() {
        let mut value = serde_json::json!({
            "debug": {"upstream": "raw provider body"},
            "stacktrace": "at provider_http.rs for byok-stored-secret-999",
            "test_error": "The image model did not pass the synthetic image test.",
            "name": "model-1"
        });
        redact(&mut value, &[]);
        assert!(value.get("debug").is_none());
        assert!(value.get("stacktrace").is_none());
        assert_eq!(
            value["test_error"],
            "The image model did not pass the synthetic image test."
        );
        assert_eq!(value["name"], "model-1");
    }

    #[test]
    fn scope_assertions_must_match_path_holding() {
        assert!(!scope_conflicts(
            &serde_json::json!({"name": "Provider"}),
            "erpx"
        ));
        assert!(!scope_conflicts(
            &serde_json::json!({"holdingSlug": "erpx"}),
            "erpx"
        ));
        assert!(!scope_conflicts(
            &serde_json::json!({"holdingSlug": null, "companyId": null}),
            "erpx"
        ));
        assert!(scope_conflicts(
            &serde_json::json!({"holdingSlug": "other"}),
            "erpx"
        ));
        assert!(scope_conflicts(
            &serde_json::json!({"holding_slug": "other"}),
            "erpx"
        ));
        assert!(scope_conflicts(
            &serde_json::json!({"companyId": "other-co"}),
            "erpx"
        ));
        assert!(scope_conflicts(
            &serde_json::json!({"company_id": "other-co"}),
            "erpx"
        ));
        assert!(scope_conflicts(
            &serde_json::json!({"holdingId": "other"}),
            "erpx"
        ));
        assert!(scope_conflicts(
            &serde_json::json!({"tenantId": "other"}),
            "erpx"
        ));
        assert!(scope_conflicts(
            &serde_json::json!({"holdingSlug": 7}),
            "erpx"
        ));
        assert!(scope_conflicts(
            &serde_json::json!({"nested": {"companyId": "other"}}),
            "erpx"
        ));
        assert!(scope_conflicts(
            &serde_json::json!({"targetCompanyId": "other"}),
            "erpx"
        ));
        assert!(scope_conflicts(
            &serde_json::json!({"companySlug": "other"}),
            "erpx"
        ));
        assert!(scope_conflicts(
            &serde_json::json!({"tenantSlug": "other"}),
            "erpx"
        ));
        assert!(scope_conflicts(
            &serde_json::json!({"company": "other"}),
            "erpx"
        ));
        assert!(scope_conflicts(
            &serde_json::json!({"tenant": "other"}),
            "erpx"
        ));
        assert!(scope_conflicts(
            &serde_json::json!({"holding": "other"}),
            "erpx"
        ));
        assert!(scope_conflicts(
            &serde_json::json!({"mode": "custom", "textConnectionId": "c-1", "selection": {"companyId": "other"}}),
            "erpx"
        ));
        assert!(scope_conflicts(
            &serde_json::json!({"items": [{"holdingSlug": "other"}]}),
            "erpx"
        ));
        assert!(!scope_conflicts(
            &serde_json::json!({"nested": {"holdingSlug": "erpx"}}),
            "erpx"
        ));
        assert!(!scope_conflicts(
            &serde_json::json!({"nested": {"companyId": null}}),
            "erpx"
        ));
    }

    struct Stub;

    impl AiProviderHttpBackend for Stub {
        fn read<'a>(
            &'a self,
            _: AiProviderHttpReadRequest<'a>,
        ) -> AiProviderHttpFuture<'a, serde_json::Value> {
            Box::pin(async move { Err(missing()) })
        }

        fn command<'a>(
            &'a self,
            _: AiProviderHttpCommandRequest<'a>,
        ) -> AiProviderHttpFuture<'a, serde_json::Value> {
            Box::pin(async move { Err(missing()) })
        }
    }

    #[test]
    fn target_requires_registered_host_and_slug_pair() {
        let mut targets = BTreeMap::new();
        targets.insert(
            (
                "erpx-internal.example.test".to_owned(),
                "erpx".to_owned(),
            ),
            AiProviderHttpTarget {
                host: "erpx-internal.example.test".into(),
                holding_slug: "erpx".into(),
                origin: "https://erpx-internal.example.test".into(),
                backend: Arc::new(Stub),
            },
        );
        let state = AiProviderHttpState { targets };
        let mut headers = HeaderMap::new();
        headers.insert(
            header::HOST,
            HeaderValue::from_static("erpx-internal.example.test"),
        );
        assert!(target(&state, &headers, "erpx").is_ok());
        assert!(target(&state, &headers, "other")
            .err()
            .is_some_and(|error| error.code == "NOT_FOUND"));
        headers.insert(
            header::HOST,
            HeaderValue::from_static("other.example.test"),
        );
        assert!(target(&state, &headers, "erpx")
            .err()
            .is_some_and(|error| error.code == "NOT_FOUND"));
    }

    #[test]
    fn collects_request_byok_and_header_secrets() {
        let body = serde_json::json!({
            "apiKey": "byok-secret-123",
            "name": "model-1",
            "nested": {"secret": "nested-secret-456"}
        });
        let mut found = Vec::new();
        collect_secrets(&body, &mut found);
        assert!(found.iter().any(|value| value == "byok-secret-123"));
        assert!(found.iter().any(|value| value == "nested-secret-456"));
        assert!(!found.iter().any(|value| value == "model-1"));
        let mut headers = HeaderMap::new();
        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_static("Bearer token-value-123"),
        );
        let found = header_secrets(&headers);
        assert!(found.iter().any(|value| value == "token-value-123"));
        assert!(found
            .iter()
            .any(|value| value == "Bearer [REDACTED]"));
    }

    #[test]
    fn drops_auth_and_dsn_credential_fields() {
        let mut value = serde_json::json!({
            "auth": "bearer-token-value-1",
            "dsn": "provider://user:pass-value-1@api.example.com/v1",
            "authMode": "bearer",
            "name": "model-1"
        });
        redact(&mut value, &[]);
        assert!(value.get("auth").is_none());
        assert!(value.get("dsn").is_none());
        assert_eq!(value["authMode"], "bearer");
        assert_eq!(value["name"], "model-1");
        let mut found = Vec::new();
        collect_secrets(
            &serde_json::json!({"auth": "bearer-token-value-1", "authMode": "bearer"}),
            &mut found,
        );
        assert!(found.contains(&"bearer-token-value-1".to_owned()));
        assert!(!found.contains(&"bearer".to_owned()));
    }

    #[tokio::test]
    async fn error_response_rejects_code_containing_secret() {
        let secret = "byoksecret999999";
        let code: &'static str =
            Box::leak("XBYOKSECRET999999X".to_owned().into_boxed_str());
        let response = error_response(
            BusinessError::invalid(code, "Use exact distinct registered Holding targets."),
            &[secret.to_owned()],
        );
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).to_lowercase();
        let body: serde_json::Value =
            serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
        assert_eq!(body["error"]["code"], "AI_REQUEST_INVALID");
        assert_eq!(
            body["error"]["message"],
            "Use exact distinct registered Holding targets."
        );
        assert!(!text.contains(secret));
    }

    #[tokio::test]
    async fn query_scope_assertions_rejected_before_backend() {
        async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value) {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
            stream.write_all(raw.as_bytes()).await.unwrap();
            let mut bytes = Vec::new();
            stream.read_to_end(&mut bytes).await.unwrap();
            let text = String::from_utf8_lossy(&bytes).to_string();
            let status = text
                .lines()
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .and_then(|value| value.parse().ok())
                .unwrap();
            let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
            (
                status,
                serde_json::from_str(body).unwrap_or(serde_json::Value::Null),
            )
        }
        let router = ai_provider_http_router(vec![AiProviderHttpTarget {
            host: "erpx-internal.example.test".into(),
            holding_slug: "erpx".into(),
            origin: "https://erpx-internal.example.test".into(),
            backend: Arc::new(Stub),
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let _server = tokio::spawn(async move {
            let _ = erpx_platform_runtime_server::public::http_support::serve(listener, router)
                .await;
        });
        let host = "erpx-internal.example.test";
        let (status, _) = http(
            addr,
            format!("GET /api/v1/holdings/erpx/ai-providers HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"),
        )
        .await;
        assert_eq!(status, 404);
        let (status, body) = http(
            addr,
            format!("GET /api/v1/holdings/erpx/ai-providers?companyId=other-company HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "AI_REQUEST_INVALID");
        let payload = r#"{"name":"Provider"}"#;
        let post = |path: &str| {
            format!(
                "POST {path} HTTP/1.1\r\nHost: {host}\r\nOrigin: https://{host}\r\nContent-Type: application/json\r\nIdempotency-Key: provider-key-1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                payload.len()
            )
        };
        let (status, _) = http(addr, post("/api/v1/holdings/erpx/ai-providers")).await;
        assert_eq!(status, 404);
        let (status, body) = http(
            addr,
            post("/api/v1/holdings/erpx/ai-providers?holdingSlug=other"),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "AI_REQUEST_INVALID");
        let nested_payload = r#"{"mode":"custom","nested":{"targetCompanyId":"other"}}"#;
        let nested = format!(
            "POST /api/v1/holdings/erpx/ai-providers/selection HTTP/1.1\r\nHost: {host}\r\nOrigin: https://{host}\r\nContent-Type: application/json\r\nIdempotency-Key: provider-key-1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{nested_payload}",
            nested_payload.len()
        );
        let (status, body) = http(addr, nested).await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "AI_COMPANY_MISMATCH");
    }
}
