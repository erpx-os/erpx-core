//! Native provisioning-evidence HTTP ingress for the Technology
//! catch-all family `POST .../technology/provisioning/{id}/evidence`.
//!
//! Transport facts only: registered Host/Holding targets, exact
//! browser origin, bounded JSON, strict Idempotency-Key and the
//! strict evidence parse from `domain::technology_evidence`. Company
//! scope, fresh MFA, the `iam.directory.apply` command envelope and
//! the owner unit stay behind [`TechnologyEvidenceHttpBackend`]; the
//! router never mints authority. Composition mounts this router and
//! admits the path (gateway pin + private-API arm) when it wires the
//! backend to `provisioning_evidence_postgres`.
use crate::domain::technology_evidence::{SystemEvidenceInput, request_invalid};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, routing::post, to_bytes,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;

pub type TechnologyEvidenceHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// One reviewed owner command: bind sanitized evidence to the
/// provisioning operation named by the path.
#[derive(Clone, Debug)]
pub enum TechnologyEvidenceHttpCommand {
    Bind {
        operation_id: String,
        input: SystemEvidenceInput,
        idempotency_key: String,
    },
}

pub struct TechnologyEvidenceHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: TechnologyEvidenceHttpCommand,
}

#[derive(Clone, Debug)]
pub struct TechnologyEvidenceHttpResponse {
    pub data: Value,
}

/// Composition-owned Work scope, Company authority, fresh MFA, the
/// command envelope and the owner unit.
pub trait TechnologyEvidenceHttpBackend: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: TechnologyEvidenceHttpRequest<'a>,
    ) -> TechnologyEvidenceHttpFuture<'a, TechnologyEvidenceHttpResponse>;
}

pub struct TechnologyEvidenceHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn TechnologyEvidenceHttpBackend>,
}

struct StateInner {
    targets: BTreeMap<(String, String), TechnologyEvidenceHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn malformed() -> BusinessError {
    request_invalid()
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "TECHNOLOGY_EVIDENCE_HTTP_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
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

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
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

fn error_response(error: BusinessError) -> Response {
    (
        status(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn bounded(body: Value) -> Response {
    let mut response = (StatusCode::OK, Json(body)).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

fn target<'a>(
    state: &'a StateInner,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a TechnologyEvidenceHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

async fn strict_body(request: Request) -> Result<Value, BusinessError> {
    let content_type =
        unique_header(request.headers(), header::CONTENT_TYPE)?.ok_or_else(malformed)?;
    if content_type.split(';').next().map(str::trim) != Some("application/json") {
        return Err(malformed());
    }
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| malformed())?;
    if bytes.is_empty() {
        return Err(malformed());
    }
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| malformed())?;
    if !value.is_object() {
        return Err(malformed());
    }
    Ok(value)
}

fn strict_key(headers: &HeaderMap) -> Result<String, BusinessError> {
    let value =
        unique_header(headers, HeaderName::from_static("idempotency-key"))?.ok_or_else(|| {
            BusinessError::invalid(
                "COMMAND_KEY_REQUIRED",
                "Idempotency-Key is required for this Technology evidence command.",
            )
        })?;
    CommandKey::new(value.to_owned())?;
    Ok(value.to_owned())
}

/// The retained route allows a missing Origin but never a foreign one.
fn origin_allowed(request: &Request, target: &TechnologyEvidenceHttpTarget) -> bool {
    match unique_header(request.headers(), header::ORIGIN) {
        Ok(None) => true,
        Ok(Some(origin)) => origin == target.origin,
        Err(_) => false,
    }
}

pub fn technology_evidence_http_router(
    targets: Vec<TechnologyEvidenceHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/technology/provisioning/{operation_id}/evidence",
            post(bind),
        )
        .with_state(Arc::new(StateInner {
            targets: configured,
        })))
}

async fn bind(
    State(state): State<Arc<StateInner>>,
    Path((slug, operation_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async {
        let target = target(&state, request.headers(), &slug)?;
        if !origin_allowed(&request, target) {
            return Err(origin_forbidden());
        }
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let input = SystemEvidenceInput::parse(&body)?;
        if operation_id.is_empty() {
            return Err(malformed());
        }
        target
            .backend
            .execute(TechnologyEvidenceHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: TechnologyEvidenceHttpCommand::Bind {
                    operation_id,
                    input,
                    idempotency_key: key,
                },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(serde_json::json!({"data": reply.data})),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::serve;
    use std::sync::Mutex;

    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl TechnologyEvidenceHttpBackend for Probe {
        fn execute<'a>(
            &'a self,
            request: TechnologyEvidenceHttpRequest<'a>,
        ) -> TechnologyEvidenceHttpFuture<'a, TechnologyEvidenceHttpResponse> {
            Box::pin(async move {
                let TechnologyEvidenceHttpCommand::Bind {
                    operation_id,
                    input,
                    idempotency_key,
                } = request.command
                else {
                    unreachable!()
                };
                self.seen.lock().unwrap().push(format!(
                    "bind|{}|{}|{}|{}|{}",
                    request.host,
                    operation_id,
                    input.expected_version,
                    input.attachment_set_ids.len(),
                    idempotency_key
                ));
                Ok(TechnologyEvidenceHttpResponse {
                    data: serde_json::json!({"id": operation_id, "version": input.expected_version + 1}),
                })
            })
        }
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, Value) {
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
        (status, serde_json::from_str(body).unwrap_or(Value::Null))
    }

    fn post(path: &str, key: Option<&str>, origin: Option<&str>, body: &str) -> String {
        let key = key
            .map(|value| format!("Idempotency-Key: {value}\r\n"))
            .unwrap_or_default();
        let origin = origin
            .map(|value| format!("Origin: {value}\r\n"))
            .unwrap_or_default();
        format!(
            "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\n{origin}Content-Type: application/json\r\n{key}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[tokio::test]
    async fn router_binds_and_rejects_before_backend() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = technology_evidence_http_router(vec![TechnologyEvidenceHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(Probe { seen: seen.clone() }),
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let _server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let path = "/api/v1/holdings/acme/technology/provisioning/op-1/evidence";
        let body =
            r#"{"expectedVersion":2,"attachmentSetIds":["set-1"],"reason":"Sanitized evidence"}"#;

        let (status, reply) = http(
            addr,
            post(
                path,
                Some("evidence-key-1"),
                Some("https://acme.example.test"),
                body,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(reply["data"]["version"], 3);

        let (status, reply) = http(
            addr,
            post(
                path,
                Some("evidence-key-2"),
                Some("https://evil.example.test"),
                body,
            ),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(reply["error"]["code"], "ORIGIN_FORBIDDEN");

        let (status, _) = http(addr, post(path, None, None, body)).await;
        assert_eq!(status, 422);

        let (status, reply) = http(
            addr,
            post(path, Some("evidence-key-3"), None, r#"{"expectedVersion":2,"attachmentSetIds":["set-1"],"reason":"Sanitized evidence","extra":1}"#),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(reply["error"]["code"], "SYSTEM_EVIDENCE_REQUEST_INVALID");

        let (status, _) = http(
            addr,
            post(
                "/api/v1/holdings/other/technology/provisioning/op-1/evidence",
                Some("evidence-key-4"),
                None,
                body,
            ),
        )
        .await;
        assert_eq!(status, 404);

        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["bind|acme.example.test|op-1|2|1|evidence-key-1"]
        );
    }
}
