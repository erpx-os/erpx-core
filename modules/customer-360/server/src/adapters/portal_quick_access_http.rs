//! Native customer-portal quick-access HTTP ingress.
//!
//! Transport facts only: exact registered Host/Holding targets and the one
//! retired portal-product path. The verified customer session, the Holding
//! binding id, the portal items and the preference store remain composition
//! responsibilities behind the application ports; this router never resolves
//! a cookie, mints a session or falls back to TypeScript.
use crate::application::portal_quick_access::{
    PortalQuickAccessAuthority, PortalQuickAccessFuture, PortalQuickAccessPreferences,
    PortalQuickAccessReadRequest, PortalQuickAccessSaveRequest, PortalQuickAccessSource,
    PortalQuickAccessVerified, PortalQuickAccessVerifyRequest, portal_quick_access_get,
    portal_quick_access_post,
};
use crate::domain::portal_quick_access::{
    BODY_LIMIT, QuickAccessHeaders, QuickAccessPreferenceWire, valid_slug,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::PgConnection;
use std::collections::BTreeMap;
use std::sync::Arc;

const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

/// One registered portal target. `origin` is the exact public origin checked
/// on POST; `context_key` is the Holding binding id the preference owner is
/// scoped to, enforced against the authority's verified `context_key` on
/// every request (see [`ScopedAuthority`]).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalQuickAccessTarget {
    pub host: String,
    pub origin: String,
    pub holding_slug: String,
    pub context_key: String,
}

struct Entry {
    origin: String,
    context_key: String,
}

/// The authority composition supplies must verify the same Holding binding
/// the target registered: the retired TS derived `contextKey` from
/// `holdingBindingBySlug(slug).id` in the same request, so a divergent
/// composition binding is a configuration error, never a silent re-scope.
struct ScopedAuthority {
    inner: Arc<dyn PortalQuickAccessAuthority>,
    expected: Arc<BTreeMap<(String, String), String>>,
}

impl PortalQuickAccessAuthority for ScopedAuthority {
    fn verify<'a>(
        &'a self,
        request: PortalQuickAccessVerifyRequest<'a>,
    ) -> PortalQuickAccessFuture<'a, PortalQuickAccessVerified> {
        Box::pin(async move {
            let key = (request.host.to_owned(), request.holding_slug.to_owned());
            let verified = self.inner.verify(request).await?;
            match self.expected.get(&key) {
                Some(expected) if *expected == verified.context_key => Ok(verified),
                _ => Err(configuration_invalid()),
            }
        })
    }
}

struct PortalQuickAccessHttpState {
    targets: BTreeMap<(String, String), Entry>,
    authority: Arc<dyn PortalQuickAccessAuthority>,
    source: Arc<dyn PortalQuickAccessSource>,
    preferences: Arc<dyn PortalQuickAccessPreferences>,
}

pub(crate) fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "CUSTOMER_PORTAL_QUICK_ACCESS_CONFIGURATION_INVALID",
        "Use exact distinct registered portal targets.",
    )
}

pub fn portal_quick_access_headers(headers: &HeaderMap) -> QuickAccessHeaders {
    QuickAccessHeaders(
        headers
            .iter()
            .map(|(name, value)| (name.as_str().to_owned(), value.as_bytes().to_vec()))
            .collect(),
    )
}

pub fn portal_quick_access_header_map(headers: &QuickAccessHeaders) -> HeaderMap {
    let mut map = HeaderMap::new();
    for (name, value) in &headers.0 {
        if let (Ok(name), Ok(value)) = (
            HeaderName::from_bytes(name.as_bytes()),
            HeaderValue::from_bytes(value),
        ) {
            map.append(name, value);
        }
    }
    map
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    BusinessError::invalid(
        "CUSTOMER_PORTAL_QUICK_ACCESS_REQUEST_INVALID",
        "Review the portal quick-access request.",
    )
}
fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}
fn key_required() -> BusinessError {
    BusinessError::invalid("COMMAND_KEY_REQUIRED", "A command key is required.")
}
/// The retired route read the body with `boundedBody(request, 4096)`, whose
/// excess error is this exact 413 (`readBoundedLegalBody`); `FailureKind`
/// has no payload-too-large kind, so the response is built directly, as in
/// `portal_attachments_http`.
fn body_too_large_response() -> Response {
    (
        StatusCode::PAYLOAD_TOO_LARGE,
        Json(serde_json::json!({"error":{"code":"BODY_TOO_LARGE","message":"Request exceeds 4 KB."}})),
    )
        .into_response()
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
fn private_json(value: serde_json::Value) -> Response {
    let mut response = (StatusCode::OK, Json(value)).into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response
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
fn target<'a>(
    state: &'a PortalQuickAccessHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<(String, &'a Entry), BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    let entry = state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)?;
    Ok((host.to_owned(), entry))
}

async fn quick_read(
    State(state): State<Arc<PortalQuickAccessHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let snapshot = portal_quick_access_headers(&headers);
    let result: Result<QuickAccessPreferenceWire, BusinessError> = async {
        let (host, _) = target(&state, &headers, &slug)?;
        portal_quick_access_get(
            state.authority.as_ref(),
            state.preferences.as_ref(),
            PortalQuickAccessReadRequest {
                host: &host,
                holding_slug: &slug,
                headers: &snapshot,
            },
        )
        .await
    }
    .await;
    match result {
        Ok(preference) => private_json(serde_json::json!({"data": preference})),
        Err(error) => error_response(error),
    }
}

async fn quick_command(
    State(state): State<Arc<PortalQuickAccessHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let (host, entry) = match target(&state, &headers, &slug) {
        Ok(found) => found,
        Err(error) => return error_response(error),
    };
    match unique_header(&headers, header::ORIGIN) {
        Ok(origin) if origin == Some(entry.origin.as_str()) => {}
        Ok(_) => return error_response(origin_forbidden()),
        Err(error) => return error_response(error),
    }
    let key = match unique_header(&headers, KEY_HEADER.clone()) {
        Ok(value) => match value.filter(|value| !value.is_empty()) {
            Some(key) => key,
            None => return error_response(key_required()),
        },
        Err(error) => return error_response(error),
    };
    let bytes = match to_bytes(request.into_body(), BODY_LIMIT + 1).await {
        Ok(bytes) => bytes,
        Err(_) => return body_too_large_response(),
    };
    if bytes.len() > BODY_LIMIT {
        return body_too_large_response();
    }
    let snapshot = portal_quick_access_headers(&headers);
    let result = portal_quick_access_post(
        state.authority.as_ref(),
        state.source.as_ref(),
        state.preferences.as_ref(),
        PortalQuickAccessSaveRequest {
            host: &host,
            holding_slug: &slug,
            headers: &snapshot,
            body: &bytes,
            key,
        },
    )
    .await;
    match result {
        Ok(preference) => private_json(serde_json::json!({"data": preference})),
        Err(error) => error_response(error),
    }
}

/// Build the owner router for the exact retired portal-product quick-access
/// path. Composition supplies the verified authority, the portal-item source
/// and the existing preference owner; duplicate or malformed targets are
/// rejected before any route is installed.
pub fn customer_portal_quick_access_http_router(
    targets: Vec<PortalQuickAccessTarget>,
    authority: Arc<dyn PortalQuickAccessAuthority>,
    source: Arc<dyn PortalQuickAccessSource>,
    preferences: Arc<dyn PortalQuickAccessPreferences>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.context_key.is_empty()
            || !valid_origin(&target.origin)
            || !valid_slug(&target.holding_slug)
            || configured
                .insert(
                    (target.host, target.holding_slug),
                    Entry {
                        origin: target.origin,
                        context_key: target.context_key,
                    },
                )
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    let expected: BTreeMap<(String, String), String> = configured
        .iter()
        .map(|((host, slug), entry)| ((host.clone(), slug.clone()), entry.context_key.clone()))
        .collect();
    let authority: Arc<dyn PortalQuickAccessAuthority> = Arc::new(ScopedAuthority {
        inner: authority,
        expected: Arc::new(expected),
    });
    Ok(Router::new()
        .route(
            "/api/customer-portal/{holding_slug}/quick-access",
            get(quick_read).post(quick_command),
        )
        .with_state(Arc::new(PortalQuickAccessHttpState {
            targets: configured,
            authority,
            source,
            preferences,
        })))
}

/// The active Holding binding id on the Control database: the one
/// `context_key` every quick-access target and verified request is scoped
/// to (the same row the portal session proof resolves).
pub const BINDING_ID_SQL: &str =
    "SELECT holding_id FROM holding_bindings WHERE holding_id=$1 AND slug=$2 AND status='active'";

/// Resolve the active binding id for one registered Holding. A missing or
/// malformed Holding is a configuration error, never a silent re-scope.
pub async fn holding_binding_id(
    connection: &mut PgConnection,
    holding_id: &str,
    holding_slug: &str,
) -> Result<String, BusinessError> {
    if holding_id.is_empty() || holding_slug.is_empty() {
        return Err(configuration_invalid());
    }
    sqlx::query_scalar::<_, String>(BINDING_ID_SQL)
        .bind(holding_id)
        .bind(holding_slug)
        .fetch_optional(connection)
        .await
        .map_err(|_| configuration_invalid())?
        .ok_or_else(configuration_invalid)
}

fn resolve_target(
    host: String,
    origin: String,
    holding_slug: String,
    context_key: String,
) -> Result<PortalQuickAccessTarget, BusinessError> {
    if host.is_empty()
        || context_key.is_empty()
        || !valid_origin(&origin)
        || !valid_slug(&holding_slug)
    {
        return Err(configuration_invalid());
    }
    Ok(PortalQuickAccessTarget {
        host,
        origin,
        holding_slug,
        context_key,
    })
}

/// Build one registered router target: resolve the Holding's active binding
/// id on the Control connection, then validate the exact target facts the
/// router enforces. Composition calls this once per registered Host at
/// assembly time; no target is derived from request input.
pub async fn portal_quick_access_target(
    connection: &mut PgConnection,
    host: String,
    origin: String,
    holding_slug: String,
    holding_id: &str,
) -> Result<PortalQuickAccessTarget, BusinessError> {
    if host.is_empty()
        || holding_id.is_empty()
        || !valid_origin(&origin)
        || !valid_slug(&holding_slug)
    {
        return Err(configuration_invalid());
    }
    let context_key = holding_binding_id(connection, holding_id, &holding_slug).await?;
    resolve_target(host, origin, holding_slug, context_key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::portal_quick_access::{
        PortalQuickAccessActor, PortalQuickAccessFuture, PortalQuickAccessSaveInput,
        PortalQuickAccessVerified, PortalQuickAccessVerifyRequest,
    };
    use crate::domain::portal_quick_access::PortalItemWire;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const HOST: &str = "acme.example.test";
    const ORIGIN: &str = "https://acme.example.test";
    const SLUG: &str = "acme";

    fn target() -> PortalQuickAccessTarget {
        PortalQuickAccessTarget {
            host: HOST.into(),
            origin: ORIGIN.into(),
            holding_slug: SLUG.into(),
            context_key: "binding-1".into(),
        }
    }

    struct Authority;
    impl PortalQuickAccessAuthority for Authority {
        fn verify<'a>(
            &'a self,
            _: PortalQuickAccessVerifyRequest<'a>,
        ) -> PortalQuickAccessFuture<'a, PortalQuickAccessVerified> {
            Box::pin(async move {
                Ok(PortalQuickAccessVerified {
                    actor: PortalQuickAccessActor {
                        user_id: "u1".into(),
                        email: "reader@example.test".into(),
                        session_id: "s1".into(),
                    },
                    context_key: "binding-1".into(),
                    audience: None,
                    environment: None,
                })
            })
        }
    }

    struct Source;
    impl PortalQuickAccessSource for Source {
        fn items<'a>(
            &'a self,
            _: &'a PortalQuickAccessActor,
            _: &'a str,
        ) -> PortalQuickAccessFuture<'a, Vec<PortalItemWire>> {
            Box::pin(async move {
                Ok(vec![PortalItemWire {
                    binding_id: "b-9".into(),
                    ..PortalItemWire::default()
                }])
            })
        }
    }

    struct Preferences;
    impl PortalQuickAccessPreferences for Preferences {
        fn read<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
        ) -> PortalQuickAccessFuture<'a, QuickAccessPreferenceWire> {
            Box::pin(async move {
                Ok(QuickAccessPreferenceWire {
                    pinned_ids: None,
                    version: 0,
                })
            })
        }
        fn save<'a>(
            &'a self,
            input: &'a PortalQuickAccessSaveInput,
        ) -> PortalQuickAccessFuture<'a, QuickAccessPreferenceWire> {
            Box::pin(async move {
                Ok(QuickAccessPreferenceWire {
                    pinned_ids: input.pinned_ids.clone(),
                    version: input.expected_version + 1,
                })
            })
        }
    }

    fn router(targets: Vec<PortalQuickAccessTarget>) -> Result<Router, BusinessError> {
        customer_portal_quick_access_http_router(
            targets,
            Arc::new(Authority),
            Arc::new(Source),
            Arc::new(Preferences),
        )
    }

    #[test]
    fn target_resolution_fails_closed_on_malformed_facts() {
        assert_eq!(
            BINDING_ID_SQL,
            "SELECT holding_id FROM holding_bindings WHERE holding_id=$1 AND slug=$2 AND status='active'"
        );
        let resolved = resolve_target(HOST.into(), ORIGIN.into(), SLUG.into(), "binding-1".into())
            .expect("valid target");
        assert_eq!(resolved, target());
        for (host, origin, slug, context_key) in [
            (
                String::new(),
                ORIGIN.into(),
                SLUG.into(),
                "binding-1".into(),
            ),
            (
                HOST.into(),
                "http://acme.example.test".into(),
                SLUG.into(),
                "binding-1".into(),
            ),
            (HOST.into(), ORIGIN.into(), "Bad".into(), "binding-1".into()),
            (HOST.into(), ORIGIN.into(), SLUG.into(), String::new()),
        ] {
            let rejected = resolve_target(host, origin, slug, context_key);
            assert_eq!(
                rejected.unwrap_err().code,
                "CUSTOMER_PORTAL_QUICK_ACCESS_CONFIGURATION_INVALID"
            );
        }
    }

    #[test]
    fn router_configuration_fails_closed_on_duplicates_and_bad_targets() {
        assert!(router(vec![target()]).is_ok());
        assert!(router(vec![target(), target()]).is_err());
        assert!(router(vec![]).is_err());
        assert!(
            router(vec![PortalQuickAccessTarget {
                host: String::new(),
                ..target()
            }])
            .is_err()
        );
        assert!(
            router(vec![PortalQuickAccessTarget {
                holding_slug: "Bad".into(),
                ..target()
            }])
            .is_err()
        );
        assert!(
            router(vec![PortalQuickAccessTarget {
                origin: "http://acme.example.test".into(),
                ..target()
            }])
            .is_err()
        );
        assert!(
            router(vec![PortalQuickAccessTarget {
                context_key: String::new(),
                ..target()
            }])
            .is_err()
        );
    }

    #[tokio::test]
    async fn actual_router_serves_quick_access_and_enforces_origin_and_key() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("listener");
        let addr = listener.local_addr().expect("addr");
        let _server = tokio::spawn(async move {
            let _ = erpx_platform_runtime_server::public::http_support::serve(
                listener,
                router(vec![target()]).expect("router"),
            )
            .await;
        });
        async fn raw(addr: std::net::SocketAddr, request: String) -> String {
            let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect");
            stream.write_all(request.as_bytes()).await.expect("write");
            let mut bytes = Vec::new();
            stream.read_to_end(&mut bytes).await.expect("read");
            String::from_utf8_lossy(&bytes).into_owned()
        }
        let path = format!("/api/customer-portal/{SLUG}/quick-access");
        let get = raw(
            addr,
            format!("GET {path} HTTP/1.1\r\nHost: {HOST}\r\nConnection: close\r\n\r\n"),
        )
        .await;
        assert!(get.starts_with("HTTP/1.1 200"), "{get}");
        assert!(get.contains("cache-control: private, no-store"), "{get}");
        assert_eq!(body_of(&get), r#"{"data":{"pinnedIds":null,"version":0}}"#);

        let payload = r#"{"pinnedIds":["order:b-9"],"expectedVersion":0}"#;
        let post = raw(
            addr,
            format!(
                "POST {path} HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\nIdempotency-Key: cmd-1\r\ncontent-type: application/json\r\ncontent-length: {}\r\nConnection: close\r\n\r\n{payload}",
                payload.len()
            ),
        )
        .await;
        assert!(post.starts_with("HTTP/1.1 200"), "{post}");
        assert!(post.contains("cache-control: private, no-store"), "{post}");
        assert_eq!(
            body_of(&post),
            r#"{"data":{"pinnedIds":["order:b-9"],"version":1}}"#
        );

        let bad_origin = raw(
            addr,
            format!(
                "POST {path} HTTP/1.1\r\nHost: {HOST}\r\nOrigin: https://evil.example.test\r\nIdempotency-Key: cmd-1\r\ncontent-length: {}\r\nConnection: close\r\n\r\n{payload}",
                payload.len()
            ),
        )
        .await;
        assert!(bad_origin.starts_with("HTTP/1.1 403"), "{bad_origin}");
        assert_eq!(
            body_of(&bad_origin),
            r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#
        );

        let no_key = raw(
            addr,
            format!(
                "POST {path} HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\ncontent-length: {}\r\nConnection: close\r\n\r\n{payload}",
                payload.len()
            ),
        )
        .await;
        assert!(no_key.starts_with("HTTP/1.1 422"), "{no_key}");
        assert_eq!(
            body_of(&no_key),
            r#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"A command key is required."}}"#
        );

        let unknown = raw(
            addr,
            format!(
                "GET {path} HTTP/1.1\r\nHost: unknown.example.test\r\nConnection: close\r\n\r\n"
            ),
        )
        .await;
        assert!(unknown.starts_with("HTTP/1.1 404"), "{unknown}");
        assert_eq!(
            body_of(&unknown),
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#
        );

        // The retired route read the body with `boundedBody(request, 4096)`:
        // excess bytes are the exact 413 below, at and above the limit.
        for size in [BODY_LIMIT + 1, BODY_LIMIT + 64] {
            let oversized = "x".repeat(size);
            let response = raw(
                addr,
                format!(
                    "POST {path} HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\nIdempotency-Key: cmd-1\r\ncontent-type: application/json\r\ncontent-length: {size}\r\nConnection: close\r\n\r\n{oversized}"
                ),
            )
            .await;
            assert!(response.starts_with("HTTP/1.1 413"), "{response}");
            assert_eq!(
                body_of(&response),
                r#"{"error":{"code":"BODY_TOO_LARGE","message":"Request exceeds 4 KB."}}"#
            );
        }

        // Exactly at the 4096-byte bound the retired `boundedBody` admitted
        // the bytes (excess is strictly greater), and JSON trailing
        // whitespace does not change the parsed shape.
        let padded = format!("{}{}", payload, " ".repeat(BODY_LIMIT - payload.len()));
        assert_eq!(padded.len(), BODY_LIMIT);
        let at_limit = raw(
            addr,
            format!(
                "POST {path} HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\nIdempotency-Key: cmd-1\r\ncontent-type: application/json\r\ncontent-length: {}\r\nConnection: close\r\n\r\n{padded}",
                padded.len()
            ),
        )
        .await;
        assert!(at_limit.starts_with("HTTP/1.1 200"), "{at_limit}");
        assert_eq!(
            body_of(&at_limit),
            r#"{"data":{"pinnedIds":["order:b-9"],"version":1}}"#
        );

        // The retired GET ignored the request headers entirely: a foreign
        // Origin on GET is not classified, unlike POST.
        let get_foreign_origin = raw(
            addr,
            format!(
                "GET {path} HTTP/1.1\r\nHost: {HOST}\r\nOrigin: https://evil.example.test\r\nConnection: close\r\n\r\n"
            ),
        )
        .await;
        assert!(
            get_foreign_origin.starts_with("HTTP/1.1 200"),
            "{get_foreign_origin}"
        );
        assert_eq!(
            body_of(&get_foreign_origin),
            r#"{"data":{"pinnedIds":null,"version":0}}"#
        );

        // Registered host with an unregistered slug is the same target miss
        // as an unknown host.
        let unknown_slug = raw(
            addr,
            format!(
                "GET /api/customer-portal/unknown/quick-access HTTP/1.1\r\nHost: {HOST}\r\nConnection: close\r\n\r\n"
            ),
        )
        .await;
        assert!(unknown_slug.starts_with("HTTP/1.1 404"), "{unknown_slug}");
        assert_eq!(
            body_of(&unknown_slug),
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#
        );

        // POST without an Origin header never equals the registered origin.
        let no_origin = raw(
            addr,
            format!(
                "POST {path} HTTP/1.1\r\nHost: {HOST}\r\nIdempotency-Key: cmd-1\r\ncontent-length: {}\r\nConnection: close\r\n\r\n{payload}",
                payload.len()
            ),
        )
        .await;
        assert!(no_origin.starts_with("HTTP/1.1 403"), "{no_origin}");
        assert_eq!(
            body_of(&no_origin),
            r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#
        );

        // An empty Idempotency-Key is no key, exactly as the retired
        // falsy header check classified it.
        let empty_key = raw(
            addr,
            format!(
                "POST {path} HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\nIdempotency-Key:\r\ncontent-length: {}\r\nConnection: close\r\n\r\n{payload}",
                payload.len()
            ),
        )
        .await;
        assert!(empty_key.starts_with("HTTP/1.1 422"), "{empty_key}");
        assert_eq!(
            body_of(&empty_key),
            r#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"A command key is required."}}"#
        );

        // Unparseable JSON is the retired route's SyntaxError classification.
        let invalid_json = raw(
            addr,
            format!(
                "POST {path} HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\nIdempotency-Key: cmd-1\r\ncontent-type: application/json\r\ncontent-length: 1\r\nConnection: close\r\n\r\n{{"
            ),
        )
        .await;
        assert!(invalid_json.starts_with("HTTP/1.1 422"), "{invalid_json}");
        assert_eq!(
            body_of(&invalid_json),
            r#"{"error":{"code":"INVALID_JSON","message":"Invalid JSON."}}"#
        );

        // Duplicate pins fail the strict body shape before the store runs.
        let duplicates = r#"{"pinnedIds":["order:a","order:a"],"expectedVersion":0}"#;
        let duplicate_pins = raw(
            addr,
            format!(
                "POST {path} HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\nIdempotency-Key: cmd-1\r\ncontent-type: application/json\r\ncontent-length: {}\r\nConnection: close\r\n\r\n{duplicates}",
                duplicates.len()
            ),
        )
        .await;
        assert!(
            duplicate_pins.starts_with("HTTP/1.1 422"),
            "{duplicate_pins}"
        );
        assert_eq!(
            body_of(&duplicate_pins),
            r#"{"error":{"code":"INVALID_SHORTCUTS","message":"Choose up to six unique shortcuts."}}"#
        );

        // Ambiguous duplicated transport headers are malformed requests, as
        // in the sibling portal routers, never a silent first value.
        let malformed_body = r#"{"error":{"code":"CUSTOMER_PORTAL_QUICK_ACCESS_REQUEST_INVALID","message":"Review the portal quick-access request."}}"#;
        let duplicate_origin = raw(
            addr,
            format!(
                "POST {path} HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\nOrigin: {ORIGIN}\r\nIdempotency-Key: cmd-1\r\ncontent-length: {}\r\nConnection: close\r\n\r\n{payload}",
                payload.len()
            ),
        )
        .await;
        assert!(
            duplicate_origin.starts_with("HTTP/1.1 422"),
            "{duplicate_origin}"
        );
        assert_eq!(body_of(&duplicate_origin), malformed_body);

        let duplicate_key = raw(
            addr,
            format!(
                "POST {path} HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\nIdempotency-Key: cmd-1\r\nIdempotency-Key: cmd-2\r\ncontent-length: {}\r\nConnection: close\r\n\r\n{payload}",
                payload.len()
            ),
        )
        .await;
        assert!(duplicate_key.starts_with("HTTP/1.1 422"), "{duplicate_key}");
        assert_eq!(body_of(&duplicate_key), malformed_body);
    }

    fn body_of(response: &str) -> &str {
        response.split("\r\n\r\n").nth(1).unwrap_or("")
    }

    struct MismatchedAuthority;
    impl PortalQuickAccessAuthority for MismatchedAuthority {
        fn verify<'a>(
            &'a self,
            _: PortalQuickAccessVerifyRequest<'a>,
        ) -> PortalQuickAccessFuture<'a, PortalQuickAccessVerified> {
            Box::pin(async move {
                Ok(PortalQuickAccessVerified {
                    actor: PortalQuickAccessActor {
                        user_id: "u1".into(),
                        email: "reader@example.test".into(),
                        session_id: "s1".into(),
                    },
                    context_key: "binding-other".into(),
                    audience: None,
                    environment: None,
                })
            })
        }
    }

    #[tokio::test]
    async fn authority_binding_mismatch_against_the_target_is_rejected() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("listener");
        let addr = listener.local_addr().expect("addr");
        let mismatched = customer_portal_quick_access_http_router(
            vec![target()],
            Arc::new(MismatchedAuthority),
            Arc::new(Source),
            Arc::new(Preferences),
        )
        .expect("router");
        let _server = tokio::spawn(async move {
            let _ = erpx_platform_runtime_server::public::http_support::serve(listener, mismatched)
                .await;
        });
        let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect");
        stream
            .write_all(
                format!(
                    "GET /api/customer-portal/{SLUG}/quick-access HTTP/1.1\r\nHost: {HOST}\r\nConnection: close\r\n\r\n"
                )
                .as_bytes(),
            )
            .await
            .expect("write");
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.expect("read");
        let response = String::from_utf8_lossy(&bytes).into_owned();
        assert!(response.starts_with("HTTP/1.1 422"), "{response}");
        assert_eq!(
            body_of(&response),
            r#"{"error":{"code":"CUSTOMER_PORTAL_QUICK_ACCESS_CONFIGURATION_INVALID","message":"Use exact distinct registered portal targets."}}"#
        );
    }

    struct UnauthenticatedAuthority;
    impl PortalQuickAccessAuthority for UnauthenticatedAuthority {
        fn verify<'a>(
            &'a self,
            _: PortalQuickAccessVerifyRequest<'a>,
        ) -> PortalQuickAccessFuture<'a, PortalQuickAccessVerified> {
            Box::pin(async move {
                Err(BusinessError::new(
                    FailureKind::Unauthenticated,
                    "UNAUTHENTICATED",
                    "Sign in to continue.",
                ))
            })
        }
    }

    #[tokio::test]
    async fn authority_unauthenticated_error_passes_through_with_its_status() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("listener");
        let addr = listener.local_addr().expect("addr");
        let unauthenticated = customer_portal_quick_access_http_router(
            vec![target()],
            Arc::new(UnauthenticatedAuthority),
            Arc::new(Source),
            Arc::new(Preferences),
        )
        .expect("router");
        let _server = tokio::spawn(async move {
            let _ = erpx_platform_runtime_server::public::http_support::serve(
                listener,
                unauthenticated,
            )
            .await;
        });
        let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect");
        stream
            .write_all(
                format!(
                    "GET /api/customer-portal/{SLUG}/quick-access HTTP/1.1\r\nHost: {HOST}\r\nConnection: close\r\n\r\n"
                )
                .as_bytes(),
            )
            .await
            .expect("write");
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.expect("read");
        let response = String::from_utf8_lossy(&bytes).into_owned();
        assert!(response.starts_with("HTTP/1.1 401"), "{response}");
        assert_eq!(
            body_of(&response),
            r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in to continue."}}"#
        );
    }
}
