//! Owner-local HTTP ingress for the native Legal release-acceptance writes.
//!
//! Transport facts only: exact registered Holding target, retained Origin
//! and Idempotency-Key rules, one bounded JSON-object body, `{data}` reply
//! and owner error mapping. Composition resolves the Account session to a
//! `LegalAuxiliaryActor`, forces nothing itself, and runs the Legal
//! application pre-check plus the platform owner write on one Holding
//! transaction; this router mints no actor and contains no SQL.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, post,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::Serialize;
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

/// The retained catch-all bounded release bodies at 500,000 bytes.
pub const RELEASE_BODY_LIMIT: usize = 500_000;

/// The retained operations behind the three Legal release routes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LegalReleaseCommandKind {
    Submit,
    Review,
    Revoke,
}

/// Transport facts handed to composition. `id` is the path release id and is
/// present only for review/revoke; `raw` is the parsed JSON object body.
pub struct LegalReleaseHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: LegalReleaseCommandKind,
    pub id: Option<&'a str>,
    pub raw: &'a Value,
    pub key: &'a CommandKey,
}

pub type LegalReleaseHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Value, BusinessError>> + Send + 'a>>;

/// Composition resolves the session and runs one owner transaction per call.
pub trait LegalReleaseHttpBackend: Send + Sync {
    fn execute<'a>(&'a self, request: LegalReleaseHttpRequest<'a>) -> LegalReleaseHttpFuture<'a>;
}

pub struct LegalReleaseHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn LegalReleaseHttpBackend>,
}

#[derive(Debug, Serialize)]
pub struct LegalReleaseCommandReply {
    pub data: Value,
}

pub struct LegalReleaseHttpService {
    targets: BTreeMap<(String, String), LegalReleaseHttpTarget>,
}

#[derive(Debug)]
struct ParsedReleaseRequest {
    key: CommandKey,
    raw: Value,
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
        Json(serde_json::json!({"error": {"code": error.code, "message": error.message}})),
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

/// Validate Origin, Idempotency-Key, body bound and JSON-object shape
/// before any session or transaction work, in the retained catch-all
/// order (origin first, then the command key).
fn parse_request(
    expected_origin: &str,
    headers: &HeaderMap,
    body: &[u8],
) -> Result<ParsedReleaseRequest, BusinessError> {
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
    if body.len() > RELEASE_BODY_LIMIT {
        return Err(BusinessError::new(
            FailureKind::InvalidInput,
            "BODY_TOO_LARGE",
            "Use a smaller Legal request.",
        ));
    }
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
    Ok(ParsedReleaseRequest { key, raw })
}

impl LegalReleaseHttpService {
    pub fn new(targets: Vec<LegalReleaseHttpTarget>) -> Result<Self, BusinessError> {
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

    fn target(
        &self,
        host: &str,
        holding_slug: &str,
        headers: &HeaderMap,
    ) -> Option<&LegalReleaseHttpTarget> {
        self.targets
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
    }

    pub async fn execute(
        &self,
        host: &str,
        holding_slug: &str,
        headers: &HeaderMap,
        body: &[u8],
        kind: LegalReleaseCommandKind,
        id: Option<&str>,
    ) -> Response {
        let Some(target) = self.target(host, holding_slug, headers) else {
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
        match target
            .backend
            .execute(LegalReleaseHttpRequest {
                host,
                holding_slug,
                headers,
                kind,
                id,
                raw: &parsed.raw,
                key: &parsed.key,
            })
            .await
        {
            Ok(data) => private_json(&LegalReleaseCommandReply { data }),
            Err(error) => error_response(error),
        }
    }
}

struct LegalReleaseHttpState {
    service: Arc<LegalReleaseHttpService>,
}

async fn command(
    State(state): State<Arc<LegalReleaseHttpState>>,
    holding_slug: String,
    id: Option<String>,
    headers: HeaderMap,
    request: Request,
    kind: LegalReleaseCommandKind,
) -> Response {
    let host = unique_header(&headers, header::HOST)
        .ok()
        .flatten()
        .unwrap_or_default();
    let body = match to_bytes(request.into_body(), RELEASE_BODY_LIMIT).await {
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
        .execute(&host, &holding_slug, &headers, &body, kind, id.as_deref())
        .await
}

async fn submit(
    state: State<Arc<LegalReleaseHttpState>>,
    Path(holding_slug): Path<String>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    command(
        state,
        holding_slug,
        None,
        headers,
        request,
        LegalReleaseCommandKind::Submit,
    )
    .await
}

async fn review(
    state: State<Arc<LegalReleaseHttpState>>,
    Path((holding_slug, id)): Path<(String, String)>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    command(
        state,
        holding_slug,
        Some(id),
        headers,
        request,
        LegalReleaseCommandKind::Review,
    )
    .await
}

async fn revoke(
    state: State<Arc<LegalReleaseHttpState>>,
    Path((holding_slug, id)): Path<(String, String)>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    command(
        state,
        holding_slug,
        Some(id),
        headers,
        request,
        LegalReleaseCommandKind::Revoke,
    )
    .await
}

/// Mount point for composition. The GET release read stays on
/// `legal_auxiliary_router`; this router serves only the three writes.
pub fn legal_release_router(targets: Vec<LegalReleaseHttpTarget>) -> Result<Router, BusinessError> {
    let service = Arc::new(LegalReleaseHttpService::new(targets)?);
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/legal/release-acceptance",
            post(submit),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/legal/release-acceptance/{id}/review",
            post(review),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/legal/release-acceptance/{id}/revoke",
            post(revoke),
        )
        .with_state(Arc::new(LegalReleaseHttpState { service })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::body;
    use std::sync::Mutex;

    struct Backend {
        seen: Mutex<Vec<String>>,
    }

    impl LegalReleaseHttpBackend for Backend {
        fn execute<'a>(
            &'a self,
            request: LegalReleaseHttpRequest<'a>,
        ) -> LegalReleaseHttpFuture<'a> {
            self.seen.lock().unwrap().push(format!(
                "{:?}:{}",
                request.kind,
                request.id.unwrap_or("-")
            ));
            Box::pin(async move { Ok(serde_json::json!({"id": "release-1"})) })
        }
    }

    fn service() -> (LegalReleaseHttpService, Arc<Backend>) {
        let backend = Arc::new(Backend {
            seen: Mutex::new(Vec::new()),
        });
        let service = LegalReleaseHttpService::new(vec![LegalReleaseHttpTarget {
            host: "acme.example".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.example".to_owned(),
            backend: backend.clone(),
        }])
        .unwrap();
        (service, backend)
    }

    fn headers(key: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static("acme.example"));
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://acme.example"),
        );
        if let Some(key) = key {
            headers.insert(
                HeaderName::from_static("idempotency-key"),
                HeaderValue::from_str(key).unwrap(),
            );
        }
        headers
    }

    #[tokio::test]
    async fn submit_requires_the_command_key_then_reaches_the_backend() {
        let (service, backend) = service();
        let missing = service
            .execute(
                "acme.example",
                "acme",
                &headers(None),
                br#"{"reason":"Ready for review."}"#,
                LegalReleaseCommandKind::Submit,
                None,
            )
            .await;
        assert_eq!(missing.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert!(backend.seen.lock().unwrap().is_empty());

        let ok = service
            .execute(
                "acme.example",
                "acme",
                &headers(Some("release-submit-1")),
                br#"{"reason":"Ready for review."}"#,
                LegalReleaseCommandKind::Review,
                Some("release-1"),
            )
            .await;
        assert_eq!(ok.status(), StatusCode::OK);
        let bytes = body::to_bytes(ok.into_body(), 4096).await.unwrap();
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["data"]["id"], "release-1");
        assert_eq!(*backend.seen.lock().unwrap(), ["Review:release-1"]);
    }

    #[test]
    fn configuration_rejects_duplicate_targets() {
        let backend: Arc<dyn LegalReleaseHttpBackend> = Arc::new(Backend {
            seen: Mutex::new(Vec::new()),
        });
        let target = || LegalReleaseHttpTarget {
            host: "acme.example".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.example".to_owned(),
            backend: backend.clone(),
        };
        assert!(LegalReleaseHttpService::new(vec![target(), target()]).is_err());
    }
}
