//! Owner-local HTTP ingress for the native Legal evidence preservation
//! command (`source.attach`).
//!
//! Transport facts only: exact registered Holding target, Origin,
//! idempotency key, bounded JSON-object body and owner error mapping.
//! Composition resolves the normal Account session to
//! `LegalAuxiliaryActor`, binds the cross-owner/Files/collaboration
//! ports on its serializable Holding unit
//! ([`crate::application::legal_sources::LegalSourcePorts`]), and calls
//! `execute_source_attach_command`. Until that binding exists,
//! [`FailClosedLegalSourcesHttpBackend`] fails every request closed
//! with `LEGAL_UNAVAILABLE`. The public catch-all dispatcher selects
//! this service by action; this private route keeps the family
//! mountable alone.
use crate::{
    application::legal_sources::{LegalSourceAttachCommand, parse_source_attach_command},
    domain::{auxiliary::LegalAuxiliaryActor, legal_records::sha256_hex},
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, post,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, Clock, CommandKey, FailureKind};
use serde::Serialize;
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

pub const SOURCES_BODY_LIMIT: usize = 512 * 1024;

pub struct LegalSourcesHttpSessionRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

pub struct LegalSourcesHttpCommandRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub actor: &'a LegalAuxiliaryActor,
    pub pool: &'a DatabasePool,
    pub now: i64,
    pub key: &'a CommandKey,
    pub request_hash: &'a str,
    pub command: &'a LegalSourceAttachCommand,
    pub raw: &'a Value,
    /// Files attachment rollback flag for this target.
    pub attachments_read_only: bool,
    /// Files attachment clean-link readability for this target.
    pub attachments_readable: bool,
}

pub type LegalSourcesHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Value, BusinessError>> + Send + 'a>>;
pub type LegalSourcesActorFuture<'a> =
    Pin<Box<dyn Future<Output = Result<LegalAuxiliaryActor, BusinessError>> + Send + 'a>>;

/// Composition implements both methods. `resolve_actor` derives the
/// current actor from the Account proof; `command` runs
/// `execute_source_attach_command` over its bound ports unit.
pub trait LegalSourcesHttpBackend: Send + Sync {
    fn resolve_actor<'a>(
        &'a self,
        request: LegalSourcesHttpSessionRequest<'a>,
    ) -> LegalSourcesActorFuture<'a>;
    fn command<'a>(
        &'a self,
        request: LegalSourcesHttpCommandRequest<'a>,
    ) -> LegalSourcesHttpFuture<'a>;
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGAL_UNAVAILABLE",
        "The Legal source service is unavailable.",
    )
}

/// Fail-closed backend default until composition binds the cross-owner
/// ports. Session resolution and command both refuse, so no request
/// can reach a preservation write through this backend.
pub struct FailClosedLegalSourcesHttpBackend;

impl LegalSourcesHttpBackend for FailClosedLegalSourcesHttpBackend {
    fn resolve_actor<'a>(
        &'a self,
        _: LegalSourcesHttpSessionRequest<'a>,
    ) -> LegalSourcesActorFuture<'a> {
        Box::pin(async move { Err(unavailable()) })
    }
    fn command<'a>(&'a self, _: LegalSourcesHttpCommandRequest<'a>) -> LegalSourcesHttpFuture<'a> {
        Box::pin(async move { Err(unavailable()) })
    }
}

pub struct LegalSourcesHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub pool: DatabasePool,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub backend: Arc<dyn LegalSourcesHttpBackend>,
    pub attachments_read_only: bool,
    pub attachments_readable: bool,
}

#[derive(Debug, Serialize)]
pub struct LegalSourcesCommandReply {
    pub data: Value,
}

pub struct LegalSourcesHttpService {
    targets: BTreeMap<(String, String), LegalSourcesHttpTarget>,
}

#[derive(Debug)]
struct ParsedSourcesRequest {
    key: CommandKey,
    request_hash: String,
    raw: Value,
    command: LegalSourceAttachCommand,
}

fn malformed(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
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

fn private_json(value: &impl Serialize) -> Response {
    let mut response = (StatusCode::OK, Json(value)).into_response();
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

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(malformed(
            "LEGAL_REQUEST_INVALID",
            "Use one unambiguous request header value.",
        ));
    }
    first
        .map(|value| {
            value
                .to_str()
                .map_err(|_| malformed("LEGAL_REQUEST_INVALID", "Use a valid request header."))
        })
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
                (1..=5).contains(&port.len())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
    })
}

/// Validate Origin, Idempotency-Key, body bound and the source-attach
/// wire before any session or transaction work.
fn parse_request(
    expected_origin: &str,
    headers: &HeaderMap,
    body: &[u8],
) -> Result<ParsedSourcesRequest, BusinessError> {
    let origin = unique_header(headers, header::ORIGIN)?;
    if origin != Some(expected_origin) {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        ));
    }
    let key = match unique_header(headers, HeaderName::from_static("idempotency-key"))? {
        Some(key) => CommandKey::new(key)?,
        None => {
            return Err(BusinessError::new(
                FailureKind::InvalidInput,
                "COMMAND_KEY_REQUIRED",
                "Idempotency-Key is required.",
            ));
        }
    };
    if body.len() > SOURCES_BODY_LIMIT {
        return Err(BusinessError::new(
            FailureKind::InvalidInput,
            "BODY_TOO_LARGE",
            "Use a smaller Legal request.",
        ));
    }
    let request_hash = sha256_hex(body);
    let raw: Value = match serde_json::from_slice(body) {
        Ok(value @ Value::Object(_)) => value,
        _ => {
            return Err(BusinessError::new(
                FailureKind::InvalidInput,
                "INVALID_JSON",
                "Use a JSON object body.",
            ));
        }
    };
    let command = parse_source_attach_command(&raw)?;
    Ok(ParsedSourcesRequest {
        key,
        request_hash,
        raw,
        command,
    })
}

impl LegalSourcesHttpService {
    pub fn new(targets: Vec<LegalSourcesHttpTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            let key = (target.host.clone(), target.holding_slug.clone());
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || !valid_origin(&target.origin)
                || configured.contains_key(&key)
            {
                return Err(BusinessError::invalid(
                    "LEGAL_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
            configured.insert(key, target);
        }
        Ok(Self {
            targets: configured,
        })
    }

    pub async fn command(
        &self,
        host: &str,
        holding_slug: &str,
        headers: &HeaderMap,
        body: &[u8],
    ) -> Response {
        let Some(target) = self
            .targets
            .get(&(host.to_owned(), holding_slug.to_owned()))
            .or_else(|| {
                unique_header(headers, header::HOST)
                    .ok()
                    .flatten()
                    .and_then(|registered| {
                        self.targets
                            .get(&(registered.to_owned(), holding_slug.to_owned()))
                    })
            })
        else {
            return error_response(BusinessError::new(
                FailureKind::NotFound,
                "NOT_FOUND",
                "Not found.",
            ));
        };
        let parsed = match parse_request(&target.origin, headers, body) {
            Ok(parsed) => parsed,
            Err(error) => return error_response(error),
        };
        let actor = match target
            .backend
            .resolve_actor(LegalSourcesHttpSessionRequest {
                host,
                holding_slug,
                headers,
            })
            .await
        {
            Ok(actor) => actor,
            Err(error) => return error_response(error),
        };
        let now = target.clock.now().get();
        match target
            .backend
            .command(LegalSourcesHttpCommandRequest {
                host,
                holding_slug,
                headers,
                actor: &actor,
                pool: &target.pool,
                now,
                key: &parsed.key,
                request_hash: &parsed.request_hash,
                command: &parsed.command,
                raw: &parsed.raw,
                attachments_read_only: target.attachments_read_only,
                attachments_readable: target.attachments_readable,
            })
            .await
        {
            Ok(data) => private_json(&LegalSourcesCommandReply { data }),
            Err(error) => error_response(error),
        }
    }
}

struct LegalSourcesHttpState {
    service: Arc<LegalSourcesHttpService>,
}

async fn command(
    State(state): State<Arc<LegalSourcesHttpState>>,
    Path(holding_slug): Path<String>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    let host = unique_header(&headers, header::HOST)
        .ok()
        .flatten()
        .unwrap_or_default();
    let target_ok = state
        .service
        .targets
        .get(&(host.to_owned(), holding_slug.clone()))
        .is_some();
    if !target_ok {
        return error_response(BusinessError::new(
            FailureKind::NotFound,
            "NOT_FOUND",
            "Not found.",
        ));
    }
    let body = match to_bytes(request.into_body(), SOURCES_BODY_LIMIT).await {
        Ok(body) => body,
        Err(_) => {
            return error_response(BusinessError::new(
                FailureKind::InvalidInput,
                "BODY_TOO_LARGE",
                "Use a smaller Legal request.",
            ));
        }
    };
    state
        .service
        .command(&host, &holding_slug, &headers, &body)
        .await
}

/// Mount point for composition. Serves only `source.attach` on its
/// private route; the public catch-all dispatcher selects this service
/// by action on `POST /legal`.
pub fn legal_sources_router(targets: Vec<LegalSourcesHttpTarget>) -> Result<Router, BusinessError> {
    let service = Arc::new(LegalSourcesHttpService::new(targets)?);
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/legal/sources/commands",
            post(command),
        )
        .with_state(Arc::new(LegalSourcesHttpState { service })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn headers(origin: Option<&str>, key: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static("acme.example"));
        if let Some(origin) = origin {
            headers.insert(header::ORIGIN, HeaderValue::from_str(origin).unwrap());
        }
        if let Some(key) = key {
            headers.insert(
                HeaderName::from_static("idempotency-key"),
                HeaderValue::from_str(key).unwrap(),
            );
        }
        headers
    }

    #[test]
    fn request_requires_origin_key_object_and_source_attach() {
        let origin = "https://acme.example";
        let good = headers(Some(origin), Some("command-key-one"));
        let attach = json!({
            "action": "source.attach", "id": "item-1",
            "expectedVersion": 1, "attachmentId": "attachment-1"
        })
        .to_string()
        .into_bytes();
        let parsed = parse_request(origin, &good, &attach).unwrap();
        assert_eq!(parsed.command.attachment_id, "attachment-1");
        assert_eq!(
            parse_request(origin, &headers(Some(origin), None), &attach)
                .unwrap_err()
                .code,
            "COMMAND_KEY_REQUIRED"
        );
        let unknown = parse_request(
            origin,
            &good,
            &json!({"action": "feature.create"}).to_string().into_bytes(),
        )
        .unwrap_err();
        assert_eq!(unknown.code, "NOT_FOUND");
    }

    #[tokio::test]
    async fn fail_closed_backend_refuses_session_and_command() {
        let backend = FailClosedLegalSourcesHttpBackend;
        let headers = HeaderMap::new();
        let error = backend
            .resolve_actor(LegalSourcesHttpSessionRequest {
                host: "acme.example",
                holding_slug: "acme",
                headers: &headers,
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, "LEGAL_UNAVAILABLE");
    }
}
