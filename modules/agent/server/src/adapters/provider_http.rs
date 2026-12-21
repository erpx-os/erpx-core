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
fn credential_key(name: &str) -> bool {
    let normalized: String = name
        .to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    normalized == "token"
        || normalized == "key"
        || [
            "apikey",
            "apitoken",
            "accesstoken",
            "accesskey",
            "authtoken",
            "refreshtoken",
            "bearertoken",
            "idtoken",
            "secret",
            "password",
            "passwd",
            "credential",
            "privatekey",
            "authorization",
            "cookie",
        ]
        .iter()
        .any(|key| normalized.contains(key))
}
fn credential_shaped(value: &str) -> bool {
    let lower = value.to_lowercase();
    if lower.contains("bearer ")
        || lower.contains("bearer\t")
        || lower.contains("bearer\n")
        || lower.contains("bearer\r")
        || lower.contains("-----begin")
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
    if credential_shaped(&out) {
        "[REDACTED]".to_owned()
    } else {
        out
    }
}
fn error_response(error: BusinessError, secrets: &[String]) -> Response {
    let mut response = (
        status(error.kind),
        Json(serde_json::json!({
            "error": {
                "code": scrub_text(error.code, secrets),
                "message": scrub_text(error.message, secrets),
            }
        })),
    )
        .into_response();
    no_store(&mut response);
    response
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
                    credential_key(name)
                        && !matches!(
                            entry,
                            serde_json::Value::Bool(_) | serde_json::Value::Number(_)
                        )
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
            redact(&mut data, secrets);
            bounded(serde_json::json!({"data": data}), created)
        }
        Err(error) => error_response(error, secrets),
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
            .any(|value| value == "Bearer token-value-123"));
    }
}
