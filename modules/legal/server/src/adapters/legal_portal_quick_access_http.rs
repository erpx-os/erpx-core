//! Native legal-portal quick-access HTTP ingress.
//!
//! Transport facts only: exact registered Host/Holding targets and the one
//! retired portal-product path. The verified portal session, the Holding
//! binding id, the share list and the preference store remain composition
//! responsibilities behind the application ports; this router never
//! resolves a cookie, mints a session or falls back to TypeScript.
use crate::adapters::native_r3_legal_portal::domain::valid_predicate;
use crate::application::legal_portal_quick_access::{
    LegalPortalQuickAccessAuthority, LegalPortalQuickAccessFuture,
    LegalPortalQuickAccessPreferences, LegalPortalQuickAccessReadRequest,
    LegalPortalQuickAccessSaveRequest, LegalPortalQuickAccessSource,
    LegalPortalQuickAccessVerified, LegalPortalQuickAccessVerifyRequest,
    legal_portal_quick_access_get, legal_portal_quick_access_post,
};
use crate::domain::legal_portal_quick_access::{BODY_LIMIT, QuickAccessPreferenceWire, valid_slug};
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
pub struct LegalPortalQuickAccessTarget {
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
    inner: Arc<dyn LegalPortalQuickAccessAuthority>,
    expected: Arc<BTreeMap<(String, String), String>>,
}

impl LegalPortalQuickAccessAuthority for ScopedAuthority {
    fn verify<'a>(
        &'a self,
        request: LegalPortalQuickAccessVerifyRequest<'a>,
    ) -> LegalPortalQuickAccessFuture<'a, LegalPortalQuickAccessVerified> {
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

struct LegalPortalQuickAccessHttpState {
    targets: BTreeMap<(String, String), Entry>,
    predicate: Arc<str>,
    authority: Arc<dyn LegalPortalQuickAccessAuthority>,
    source: Arc<dyn LegalPortalQuickAccessSource>,
    preferences: Arc<dyn LegalPortalQuickAccessPreferences>,
}

pub(crate) fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "LEGAL_PORTAL_CONFIG_INVALID",
        "Use exact distinct registered portal targets.",
    )
}
fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    BusinessError::invalid(
        "LEGAL_PORTAL_QUICK_ACCESS_REQUEST_INVALID",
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
/// `portal_quick_access_http` (customer-360).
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
                (1..=5).contains(&port.len())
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
    state: &'a LegalPortalQuickAccessHttpState,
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
    State(state): State<Arc<LegalPortalQuickAccessHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result: Result<QuickAccessPreferenceWire, BusinessError> = async {
        let (host, _) = target(&state, &headers, &slug)?;
        legal_portal_quick_access_get(
            state.authority.as_ref(),
            state.preferences.as_ref(),
            LegalPortalQuickAccessReadRequest {
                host: &host,
                holding_slug: &slug,
                headers: &headers,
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
    State(state): State<Arc<LegalPortalQuickAccessHttpState>>,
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
    let result = legal_portal_quick_access_post(
        state.authority.as_ref(),
        state.source.as_ref(),
        state.preferences.as_ref(),
        &state.predicate,
        LegalPortalQuickAccessSaveRequest {
            host: &host,
            holding_slug: &slug,
            headers: &headers,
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
/// path. Composition supplies the verified authority, the share source and
/// the existing preference owner; duplicate or malformed targets and an
/// invalid purchase predicate are rejected before any route is installed.
pub fn legal_portal_quick_access_http_router(
    targets: Vec<LegalPortalQuickAccessTarget>,
    predicate: impl AsRef<str>,
    authority: Arc<dyn LegalPortalQuickAccessAuthority>,
    source: Arc<dyn LegalPortalQuickAccessSource>,
    preferences: Arc<dyn LegalPortalQuickAccessPreferences>,
) -> Result<Router, BusinessError> {
    if !valid_predicate(predicate.as_ref()) {
        return Err(configuration_invalid());
    }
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
    let authority: Arc<dyn LegalPortalQuickAccessAuthority> = Arc::new(ScopedAuthority {
        inner: authority,
        expected: Arc::new(expected),
    });
    Ok(Router::new()
        .route(
            "/api/legal-portal/{holding_slug}/quick-access",
            get(quick_read).post(quick_command),
        )
        .with_state(Arc::new(LegalPortalQuickAccessHttpState {
            targets: configured,
            predicate: Arc::from(predicate.as_ref()),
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
) -> Result<LegalPortalQuickAccessTarget, BusinessError> {
    if host.is_empty()
        || context_key.is_empty()
        || !valid_origin(&origin)
        || !valid_slug(&holding_slug)
    {
        return Err(configuration_invalid());
    }
    Ok(LegalPortalQuickAccessTarget {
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
pub async fn legal_portal_quick_access_target(
    connection: &mut PgConnection,
    host: String,
    origin: String,
    holding_slug: String,
    holding_id: &str,
) -> Result<LegalPortalQuickAccessTarget, BusinessError> {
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
    use crate::adapters::native_r3_legal_portal::domain::PortalShareWire;
    use crate::application::legal_portal_quick_access::{
        LegalPortalQuickAccessActor, LegalPortalQuickAccessSaveInput,
    };
    use erpx_platform_runtime_server::public::http_support::body::Body;
    use std::sync::Mutex;

    const HOST: &str = "legal.example.test";
    const ORIGIN: &str = "https://legal.example.test";
    const SLUG: &str = "acme";

    fn target() -> LegalPortalQuickAccessTarget {
        LegalPortalQuickAccessTarget {
            host: HOST.into(),
            origin: ORIGIN.into(),
            holding_slug: SLUG.into(),
            context_key: "holding-1".into(),
        }
    }

    struct Authority;
    impl LegalPortalQuickAccessAuthority for Authority {
        fn verify<'a>(
            &'a self,
            _: LegalPortalQuickAccessVerifyRequest<'a>,
        ) -> LegalPortalQuickAccessFuture<'a, LegalPortalQuickAccessVerified> {
            Box::pin(async move {
                Ok(LegalPortalQuickAccessVerified {
                    actor: LegalPortalQuickAccessActor {
                        user_id: "u1".into(),
                        email: "reader@example.test".into(),
                        session_id: "s1".into(),
                    },
                    context_key: "holding-1".into(),
                    audience: None,
                    environment: None,
                })
            })
        }
    }

    struct Source;
    impl LegalPortalQuickAccessSource for Source {
        fn shares<'a>(
            &'a self,
            _: &'a LegalPortalQuickAccessActor,
            _: &'a str,
            _: &'a str,
        ) -> LegalPortalQuickAccessFuture<'a, Vec<PortalShareWire>> {
            Box::pin(async move {
                Ok(vec![PortalShareWire {
                    id: "s1".into(),
                    document_id: "d1".into(),
                    expires_at: 9,
                    user_id: None,
                    name: "Name".into(),
                    version: 1,
                    checksum: "sum".into(),
                }])
            })
        }
    }

    #[derive(Default)]
    struct Preferences {
        saved: Mutex<Vec<LegalPortalQuickAccessSaveInput>>,
    }
    impl LegalPortalQuickAccessPreferences for Preferences {
        fn read<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
        ) -> LegalPortalQuickAccessFuture<'a, QuickAccessPreferenceWire> {
            Box::pin(async move {
                Ok(QuickAccessPreferenceWire {
                    pinned_ids: None,
                    version: 2,
                })
            })
        }
        fn save<'a>(
            &'a self,
            input: &'a LegalPortalQuickAccessSaveInput,
        ) -> LegalPortalQuickAccessFuture<'a, QuickAccessPreferenceWire> {
            Box::pin(async move {
                self.saved.lock().unwrap().push(input.clone());
                Ok(QuickAccessPreferenceWire {
                    pinned_ids: input.pinned_ids.clone(),
                    version: input.expected_version + 1,
                })
            })
        }
    }

    fn state(
        preferences: Arc<dyn LegalPortalQuickAccessPreferences>,
    ) -> Arc<LegalPortalQuickAccessHttpState> {
        Arc::new(LegalPortalQuickAccessHttpState {
            targets: BTreeMap::from([(
                (HOST.to_owned(), SLUG.to_owned()),
                Entry {
                    origin: ORIGIN.to_owned(),
                    context_key: "holding-1".to_owned(),
                },
            )]),
            predicate: Arc::from("TRUE"),
            authority: Arc::new(Authority),
            source: Arc::new(Source),
            preferences,
        })
    }

    fn request(method: &str, origin: Option<&str>, key: Option<&str>, body: Vec<u8>) -> Request {
        let mut builder = Request::builder().method(method).header(header::HOST, HOST);
        if let Some(origin) = origin {
            builder = builder.header(header::ORIGIN, origin);
        }
        if let Some(key) = key {
            builder = builder.header(KEY_HEADER.clone(), key);
        }
        builder.body(Body::from(body)).expect("request")
    }

    fn router() -> Result<Router, BusinessError> {
        legal_portal_quick_access_http_router(
            vec![target()],
            "TRUE",
            Arc::new(Authority),
            Arc::new(Source),
            Arc::new(Preferences::default()),
        )
    }

    #[test]
    fn target_resolution_fails_closed_on_malformed_facts() {
        assert_eq!(
            BINDING_ID_SQL,
            "SELECT holding_id FROM holding_bindings WHERE holding_id=$1 AND slug=$2 AND status='active'"
        );
        let resolved = resolve_target(HOST.into(), ORIGIN.into(), SLUG.into(), "holding-1".into())
            .expect("valid target");
        assert_eq!(resolved, target());
        for (host, origin, slug, context_key) in [
            (
                String::new(),
                ORIGIN.into(),
                SLUG.into(),
                "holding-1".into(),
            ),
            (
                HOST.into(),
                "http://legal.example.test".into(),
                SLUG.into(),
                "holding-1".into(),
            ),
            (HOST.into(), ORIGIN.into(), "Bad".into(), "holding-1".into()),
            (HOST.into(), ORIGIN.into(), SLUG.into(), String::new()),
        ] {
            let rejected = resolve_target(host, origin, slug, context_key);
            assert_eq!(rejected.unwrap_err().code, "LEGAL_PORTAL_CONFIG_INVALID");
        }
    }

    #[test]
    fn router_configuration_fails_closed_on_duplicates_bad_targets_and_predicate() {
        assert!(router().is_ok());
        let duplicate = legal_portal_quick_access_http_router(
            vec![target(), target()],
            "TRUE",
            Arc::new(Authority),
            Arc::new(Source),
            Arc::new(Preferences::default()),
        );
        assert_eq!(duplicate.unwrap_err().code, "LEGAL_PORTAL_CONFIG_INVALID");
        let bad_predicate = legal_portal_quick_access_http_router(
            vec![target()],
            "TRUE OR 1=1",
            Arc::new(Authority),
            Arc::new(Source),
            Arc::new(Preferences::default()),
        );
        assert_eq!(
            bad_predicate.unwrap_err().code,
            "LEGAL_PORTAL_CONFIG_INVALID"
        );
        let empty = legal_portal_quick_access_http_router(
            vec![],
            "TRUE",
            Arc::new(Authority),
            Arc::new(Source),
            Arc::new(Preferences::default()),
        );
        assert_eq!(empty.unwrap_err().code, "LEGAL_PORTAL_CONFIG_INVALID");
    }

    #[tokio::test]
    async fn read_and_write_use_the_retired_shape_and_guards() {
        let preferences = Arc::new(Preferences::default());
        let dynamic: Arc<dyn LegalPortalQuickAccessPreferences> = preferences.clone();
        let shared = state(dynamic);
        let read = quick_read(
            State(shared.clone()),
            Path(SLUG.to_owned()),
            request("GET", None, None, vec![]),
        )
        .await;
        assert_eq!(read.status(), StatusCode::OK);
        assert_eq!(
            read.headers().get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        let body = to_bytes(read.into_body(), 4096).await.unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
            serde_json::json!({"data":{"pinnedIds":null,"version":2}})
        );

        let saved = quick_command(
            State(shared.clone()),
            Path(SLUG.to_owned()),
            request(
                "POST",
                Some(ORIGIN),
                Some("key-1"),
                br#"{"pinnedIds":["share:s1"],"expectedVersion":3}"#.to_vec(),
            ),
        )
        .await;
        assert_eq!(saved.status(), StatusCode::OK);
        let body = to_bytes(saved.into_body(), 4096).await.unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
            serde_json::json!({"data":{"pinnedIds":["share:s1"],"version":4}})
        );
        assert_eq!(preferences.saved.lock().unwrap().len(), 1);

        for (origin, key, body, expected) in [
            (
                Some("https://evil.example.test"),
                Some("key-1"),
                br#"{"pinnedIds":null,"expectedVersion":0}"#.to_vec(),
                StatusCode::FORBIDDEN,
            ),
            (
                Some(ORIGIN),
                None,
                br#"{"pinnedIds":null,"expectedVersion":0}"#.to_vec(),
                StatusCode::UNPROCESSABLE_ENTITY,
            ),
            (
                Some(ORIGIN),
                Some("key-1"),
                br#"{"pinnedIds":null}"#.to_vec(),
                StatusCode::UNPROCESSABLE_ENTITY,
            ),
            (
                Some(ORIGIN),
                Some("key-1"),
                vec![b'x'; BODY_LIMIT + 1],
                StatusCode::PAYLOAD_TOO_LARGE,
            ),
        ] {
            let response = quick_command(
                State(shared.clone()),
                Path(SLUG.to_owned()),
                request("POST", origin, key, body),
            )
            .await;
            assert_eq!(response.status(), expected);
        }
        assert_eq!(preferences.saved.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn scoped_authority_refuses_a_divergent_binding() {
        let scoped = ScopedAuthority {
            inner: Arc::new(Authority),
            expected: Arc::new(BTreeMap::from([(
                (HOST.to_owned(), SLUG.to_owned()),
                "other-binding".to_owned(),
            )])),
        };
        let headers = HeaderMap::new();
        let error = scoped
            .verify(LegalPortalQuickAccessVerifyRequest {
                host: HOST,
                holding_slug: SLUG,
                headers: &headers,
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, "LEGAL_PORTAL_CONFIG_INVALID");
    }
}
