//! Owner-local HTTP ingress for the native Legal operations POST actions
//! (`view.save`, `import.preview`, `import.commit`, `template.apply`,
//! `request.convert`, `revision.create`) on the retained public catch-all path.
//!
//! Transport facts only: exact registered Holding target, Origin,
//! idempotency key, the retained 500,000-byte body bound and owner error
//! mapping. Composition resolves the Account session to
//! `LegalAuxiliaryActor` and supplies the pool; it calls
//! `execute_operations`. This router never opens a transaction. Unknown
//! actions fail closed with `NOT_FOUND` before the backend, matching the
//! retained route's unknown-action branch.
use crate::{
    application::operations::LegalOperationsAction,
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

pub const OPERATIONS_BODY_LIMIT: usize = 500_000;

/// The retained POST action families this router does not serve. Kept next to
/// the router so a mount cannot accidentally select an unported action.
pub const UNPORTED_OPERATIONS: [&str; 4] =
    ["signing.*", "law.*", "feature.*", "knowledge.document.*"];

pub struct LegalOperationsHttpSessionRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

pub struct LegalOperationsHttpCommandRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub actor: &'a LegalAuxiliaryActor,
    pub pool: &'a DatabasePool,
    pub now: i64,
    pub key: &'a CommandKey,
    pub request_hash: &'a str,
    pub action: LegalOperationsAction,
    pub raw: &'a Value,
}

pub type LegalOperationsHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Value, BusinessError>> + Send + 'a>>;
pub type LegalOperationsActorFuture<'a> =
    Pin<Box<dyn Future<Output = Result<LegalAuxiliaryActor, BusinessError>> + Send + 'a>>;

/// Composition implements both methods. `resolve_actor` derives the current
/// actor from the Account proof; `command` calls `execute_operations` (or
/// `execute_saved_view` for `view.save`) on its own unit.
pub trait LegalOperationsHttpBackend: Send + Sync {
    fn resolve_actor<'a>(
        &'a self,
        request: LegalOperationsHttpSessionRequest<'a>,
    ) -> LegalOperationsActorFuture<'a>;
    fn command<'a>(
        &'a self,
        request: LegalOperationsHttpCommandRequest<'a>,
    ) -> LegalOperationsHttpFuture<'a>;
}

pub struct LegalOperationsHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub pool: DatabasePool,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub backend: Arc<dyn LegalOperationsHttpBackend>,
}

#[derive(Debug, Serialize)]
pub struct LegalOperationsCommandReply {
    pub data: Value,
}

pub struct LegalOperationsHttpService {
    targets: BTreeMap<(String, String), LegalOperationsHttpTarget>,
}

#[derive(Debug)]
struct ParsedOperationsRequest {
    key: CommandKey,
    request_hash: String,
    raw: Value,
    action: LegalOperationsAction,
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

/// Validate Origin, Idempotency-Key, body bound, JSON object shape and the
/// ported action set before any session or transaction work.
fn parse_request(
    expected_origin: &str,
    headers: &HeaderMap,
    body: &[u8],
) -> Result<ParsedOperationsRequest, BusinessError> {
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
    if body.len() > OPERATIONS_BODY_LIMIT {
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
    let action = LegalOperationsAction::parse(&raw)?;
    Ok(ParsedOperationsRequest {
        key,
        request_hash,
        raw,
        action,
    })
}

impl LegalOperationsHttpService {
    pub fn new(targets: Vec<LegalOperationsHttpTarget>) -> Result<Self, BusinessError> {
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
            .resolve_actor(LegalOperationsHttpSessionRequest {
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
            .command(LegalOperationsHttpCommandRequest {
                host,
                holding_slug,
                headers,
                actor: &actor,
                pool: &target.pool,
                now,
                key: &parsed.key,
                request_hash: &parsed.request_hash,
                action: parsed.action,
                raw: &parsed.raw,
            })
            .await
        {
            Ok(data) => private_json(&LegalOperationsCommandReply { data }),
            Err(error) => error_response(error),
        }
    }
}

struct LegalOperationsHttpState {
    service: Arc<LegalOperationsHttpService>,
}

async fn command(
    State(state): State<Arc<LegalOperationsHttpState>>,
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
    let body = match to_bytes(request.into_body(), OPERATIONS_BODY_LIMIT).await {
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

/// Mount point for composition. Serves only the six ported actions
/// (`view.save`, `import.preview` and the write-composing four) on the
/// exact retained catch-all POST path.
pub fn legal_operations_router(
    targets: Vec<LegalOperationsHttpTarget>,
) -> Result<Router, BusinessError> {
    let service = Arc::new(LegalOperationsHttpService::new(targets)?);
    Ok(Router::new()
        .route("/api/v1/holdings/{holding_slug}/legal", post(command))
        .with_state(Arc::new(LegalOperationsHttpState { service })))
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

    fn body(action: &str) -> Vec<u8> {
        json!({"action": action}).to_string().into_bytes()
    }

    #[test]
    fn request_requires_origin_key_object_and_bound() {
        let origin = "https://acme.example";
        assert_eq!(
            parse_request(
                origin,
                &headers(Some("https://other.example"), Some("command-key-one")),
                &body("view.save")
            )
            .unwrap_err()
            .code,
            "ORIGIN_FORBIDDEN"
        );
        assert_eq!(
            parse_request(origin, &headers(Some(origin), None), &body("view.save"))
                .unwrap_err()
                .code,
            "COMMAND_KEY_REQUIRED"
        );
        assert_eq!(
            parse_request(
                origin,
                &headers(Some(origin), Some("command-key-one")),
                b"[]"
            )
            .unwrap_err()
            .code,
            "INVALID_JSON"
        );
        assert_eq!(
            parse_request(
                origin,
                &headers(Some(origin), Some("command-key-one")),
                &vec![b'x'; OPERATIONS_BODY_LIMIT + 1],
            )
            .unwrap_err()
            .code,
            "BODY_TOO_LARGE"
        );
    }

    #[test]
    fn request_accepts_only_the_six_ported_actions() {
        let origin = "https://acme.example";
        let good = headers(Some(origin), Some("command-key-one"));
        assert_eq!(
            parse_request(origin, &good, &body("view.save"))
                .unwrap()
                .action,
            LegalOperationsAction::ViewSave
        );
        assert_eq!(
            parse_request(origin, &good, &body("import.preview"))
                .unwrap()
                .action,
            LegalOperationsAction::ImportPreview
        );
        assert_eq!(
            parse_request(origin, &good, &body("import.commit"))
                .unwrap()
                .action,
            LegalOperationsAction::ImportCommit
        );
        assert_eq!(
            parse_request(origin, &good, &body("revision.create"))
                .unwrap()
                .action,
            LegalOperationsAction::RevisionCreate
        );
        let unknown = parse_request(origin, &good, &body("ai.apply")).unwrap_err();
        assert_eq!(unknown.code, "NOT_FOUND");
        assert_eq!(unknown.kind, FailureKind::NotFound);
        assert!(!UNPORTED_OPERATIONS.contains(&"ai.apply"));
        assert!(!UNPORTED_OPERATIONS.contains(&"ai.generate"));
        assert!(!UNPORTED_OPERATIONS.contains(&"view.save"));
        assert!(!UNPORTED_OPERATIONS.contains(&"import.preview"));
        assert!(!UNPORTED_OPERATIONS.contains(&"import.commit"));
        assert!(!UNPORTED_OPERATIONS.contains(&"reference.add"));
        assert!(!UNPORTED_OPERATIONS.contains(&"source.attach"));
        assert_eq!(UNPORTED_OPERATIONS.len(), 4);
    }
}
