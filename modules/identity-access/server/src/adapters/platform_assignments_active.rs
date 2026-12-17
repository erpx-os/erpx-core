//! Platform `assignments/active` owner handler on the exact TS wire.
//!
//! GET resolves the selected Platform assignment only. POST proves the
//! Erpx manage authority, then applies the TS route order — body schema,
//! assignment membership, optional-Origin check, provider seed lookup,
//! server-derived CAS select with `remember=true` — and projects
//! `{id, role}` plus the `erpx_assignment_platform` cookie whose `Secure`
//! attribute follows the request scheme. Payloads carry no href-like keys,
//! so the TS `canonicalDestinationLinks` projection is the identity here
//! (pinned by the router tests below) and no cross-owner link rewrite runs.
//!
//! Composition owns session verification, company-hint resolution, the
//! Holding/Control transaction boundaries and idempotency-key generation;
//! it implements [`PlatformAssignmentsActivePort`] and mounts
//! [`platform_assignments_active_router`]. Unknown helpers such as the TS
//! JSON-syntax 500 are normalized to the route's `422 VALIDATION_FAILED`.

use super::erpx_manage_authority::{
    ManageErpxRequest, read_platform_facts, require_manage_erpx_context,
};
use super::provider_context::{
    ProviderContextActor, ProviderContextSelection, read_provider_context, select_provider_context,
};
use crate::domain::erpx_manage_authority as gate;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Request, Response, Router, State,
    StatusCode,
    body::to_bytes,
    header,
    routing::get,
    serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Serialize;
use serde_json::json;
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

const ORIGIN: HeaderName = HeaderName::from_static("origin");
const FORWARDED_PROTO: HeaderName = HeaderName::from_static("x-forwarded-proto");
const BODY_LIMIT: usize = 16 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformSelected {
    pub user_id: String,
    pub assignment_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlatformSelectOutcome {
    pub id: String,
    pub role: String,
    pub selected_id: String,
}

pub type PlatformSelectedFuture<'a> =
    Pin<Box<dyn Future<Output = Result<PlatformSelected, BusinessError>> + Send + 'a>>;
pub type PlatformSelectFuture<'a> =
    Pin<Box<dyn Future<Output = Result<PlatformSelectOutcome, BusinessError>> + Send + 'a>>;

/// Browser boundary supplied by composition. `select` receives the raw body
/// because the TS route validates it only after the manage gate; `origin`
/// is the optional `Origin` header and `expected_origin` the target origin
/// the request URL must match when `Origin` is present.
pub trait PlatformAssignmentsActivePort: Send + Sync {
    fn read_selected<'a>(&'a self, headers: &'a HeaderMap) -> PlatformSelectedFuture<'a>;
    fn select<'a>(
        &'a self,
        headers: &'a HeaderMap,
        body: Vec<u8>,
        origin: Option<String>,
        expected_origin: &str,
    ) -> PlatformSelectFuture<'a>;
}

pub struct PlatformAssignmentsActiveTarget {
    pub host: String,
    pub origin: String,
    pub port: Arc<dyn PlatformAssignmentsActivePort>,
}

struct PlatformAssignmentsActiveState {
    targets: BTreeMap<String, (String, Arc<dyn PlatformAssignmentsActivePort>)>,
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PLATFORM_ASSIGNMENTS_ACTIVE_CONFIGURATION_INVALID",
        "Use exact distinct public Host targets.",
    )
}

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "PROVIDER_CONTEXT_REQUEST_INVALID",
        "Use one bounded Platform role request.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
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
        Json(json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn unique_header(
    headers: &HeaderMap,
    name: HeaderName,
) -> Result<Option<&str>, BusinessError> {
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
    state: &'a PlatformAssignmentsActiveState,
    headers: &HeaderMap,
) -> Result<(&'a str, &'a Arc<dyn PlatformAssignmentsActivePort>), BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(not_found)?;
    let (origin, port) = state.targets.get(host).ok_or_else(not_found)?;
    Ok((origin.as_str(), port))
}

/// GET core: Platform context only, mirroring `requirePlatformContext`.
pub async fn read_platform_assignment_selected(
    control: &mut sqlx::PgConnection,
    user_id: &str,
    session_id: &str,
    is_admin_host: bool,
    selected_cookie: Option<&str>,
    now: i64,
) -> Result<PlatformSelected, BusinessError> {
    let facts = read_platform_facts(
        &mut *control,
        user_id,
        session_id,
        is_admin_host,
        selected_cookie,
        now,
    )
    .await?;
    Ok(PlatformSelected {
        user_id: facts.user_id,
        assignment_id: facts.assignment_id,
    })
}

#[derive(Clone, Debug)]
pub struct PlatformSelectInput {
    pub manage: ManageErpxRequest,
    pub audience: Option<String>,
}

pub struct PlatformSelectRequest<'a> {
    pub body: &'a [u8],
    pub origin: Option<&'a str>,
    pub expected_origin: &'a str,
    pub idempotency_key: &'a str,
    pub now: i64,
}

fn valid_key(key: &str) -> bool {
    (8..=128).contains(&key.chars().count())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b':' | b'-'))
}

/// POST core in exact TS route order. `idempotency_key` is generated by
/// composition (UUIDv4); the owner only validates its bounded shape.
pub async fn select_platform_assignment(
    control: &mut sqlx::PgConnection,
    holding: &mut sqlx::PgConnection,
    input: &PlatformSelectInput,
    request: PlatformSelectRequest<'_>,
) -> Result<PlatformSelectOutcome, BusinessError> {
    let PlatformSelectRequest {
        body,
        origin,
        expected_origin,
        idempotency_key,
        now,
    } = request;
    let context =
        require_manage_erpx_context(&mut *control, &mut *holding, &input.manage, now).await?;
    let assignment_id = gate::parse_platform_assignment_body(body)?;
    if !context
        .platform_assignment_ids
        .iter()
        .any(|id| id == &assignment_id)
    {
        return Err(gate::platform_assignment_unavailable());
    }
    if origin.is_some_and(|value| value != expected_origin) {
        return Err(gate::platform_origin_forbidden());
    }
    if !valid_key(idempotency_key) {
        return Err(malformed());
    }
    let actor = ProviderContextActor {
        user_id: input.manage.user_id.clone(),
        session_id: input.manage.session_id.clone(),
        audience: input.audience.clone(),
        selected_cookie: input.manage.selected_cookie.clone(),
        remember: true,
    };
    let seed = read_provider_context(&mut *control, &actor, now).await?;
    let choice = seed
        .choices
        .iter()
        .find(|choice| choice.id == assignment_id)
        .ok_or_else(gate::platform_assignment_unavailable)?;
    let choice_id = choice.id.clone();
    let choice_label = choice.label.clone();
    let selection = ProviderContextSelection {
        account_key: seed.account_key.clone(),
        expected_context: seed.context_key.clone(),
        expected_revision: seed.revision,
        assignment_id: choice.id.clone(),
        choice_version: choice.version.clone(),
    };
    let after =
        select_provider_context(&mut *control, &actor, &selection, idempotency_key, now).await?;
    Ok(PlatformSelectOutcome {
        id: choice_id,
        role: choice_label,
        selected_id: after.selected_id,
    })
}

pub fn platform_assignments_active_router(
    targets: Vec<PlatformAssignmentsActiveTarget>,
) -> Result<Router, BusinessError> {
    let mut configured: BTreeMap<String, (String, Arc<dyn PlatformAssignmentsActivePort>)> =
        BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.origin.is_empty()
            || configured
                .insert(target.host.clone(), (target.origin.clone(), target.port))
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Router::new()
        .route(
            "/api/v1/platform/assignments/active",
            get(read_selected).post(select),
        )
        .with_state(Arc::new(PlatformAssignmentsActiveState {
            targets: configured,
        })))
}

async fn read_selected(
    State(state): State<Arc<PlatformAssignmentsActiveState>>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (_, port) = target(&state, &headers)?;
        port.read_selected(&headers).await
    }
    .await;
    match result {
        Ok(selected) => {
            let mut response = (StatusCode::OK, Json(json!({"data": selected}))).into_response();
            response.headers_mut().insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("private, no-store"),
            );
            response
        }
        Err(error) => error_response(error),
    }
}

fn secure_request(request: &Request) -> bool {
    if request.uri().scheme_str() == Some("https") {
        return true;
    }
    request
        .headers()
        .get(FORWARDED_PROTO)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.split(',').next().is_some_and(|v| v.trim() == "https"))
}

async fn select(
    State(state): State<Arc<PlatformAssignmentsActiveState>>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (expected_origin, port) = target(&state, &headers)?;
        let expected_origin = expected_origin.to_owned();
        let secure = secure_request(&request);
        let origin = unique_header(&headers, ORIGIN)?.map(str::to_owned);
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| gate::platform_role_validation_failed())?;
        let outcome = port
            .select(&headers, bytes.to_vec(), origin, &expected_origin)
            .await?;
        let mut response = (
            StatusCode::OK,
            Json(json!({"data": {"id": outcome.id, "role": outcome.role}})),
        )
            .into_response();
        let cookie = if secure {
            format!(
                "erpx_assignment_platform={}; Path=/; HttpOnly; SameSite=Lax; Secure; Max-Age=43200; Priority=High",
                outcome.selected_id
            )
        } else {
            format!(
                "erpx_assignment_platform={}; Path=/; HttpOnly; SameSite=Lax; Max-Age=43200; Priority=High",
                outcome.selected_id
            )
        };
        if let Ok(value) = HeaderValue::from_str(&cookie) {
            response.headers_mut().insert(header::SET_COOKIE, value);
        }
        Ok::<Response, BusinessError>(response)
    }
    .await;
    match result {
        Ok(response) => response,
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::body::Body;
    use std::sync::Mutex;
    use tower::ServiceExt;

    struct FakePort {
        read: Result<PlatformSelected, BusinessError>,
        select: Result<PlatformSelectOutcome, BusinessError>,
        seen: Mutex<Option<(Vec<u8>, Option<String>, String)>>,
    }

    impl PlatformAssignmentsActivePort for FakePort {
        fn read_selected<'a>(&'a self, _headers: &'a HeaderMap) -> PlatformSelectedFuture<'a> {
            let read = self.read.clone();
            Box::pin(async move { read })
        }

        fn select<'a>(
            &'a self,
            _headers: &'a HeaderMap,
            body: Vec<u8>,
            origin: Option<String>,
            expected_origin: &str,
        ) -> PlatformSelectFuture<'a> {
            *self.seen.lock().expect("seen") = Some((body, origin, expected_origin.to_owned()));
            let select = self.select.clone();
            Box::pin(async move { select })
        }
    }

    fn selected() -> PlatformSelected {
        PlatformSelected {
            user_id: "user".into(),
            assignment_id: "pa1".into(),
        }
    }

    fn outcome() -> PlatformSelectOutcome {
        PlatformSelectOutcome {
            id: "pa2".into(),
            role: "Platform Admin".into(),
            selected_id: "pa2".into(),
        }
    }

    fn app(port: Arc<FakePort>) -> Router {
        platform_assignments_active_router(vec![PlatformAssignmentsActiveTarget {
            host: "admin.example.test".into(),
            origin: "https://admin.example.test".into(),
            port: port as Arc<dyn PlatformAssignmentsActivePort>,
        }])
        .expect("router")
    }

    fn request(method: &str, host: &str, body: &str, forwarded: Option<&str>) -> Request {
        let mut builder = Request::builder()
            .method(method)
            .uri("https://admin.example.test/api/v1/platform/assignments/active")
            .header("host", host);
        if let Some(proto) = forwarded {
            builder = builder.header("x-forwarded-proto", proto);
        }
        builder.body(Body::from(body.to_owned())).expect("request")
    }

    async fn body_json(response: Response) -> serde_json::Value {
        let bytes = to_bytes(response.into_body(), 64 * 1024)
            .await
            .expect("bytes");
        serde_json::from_slice(&bytes).expect("json")
    }

    #[tokio::test]
    async fn get_returns_selected_ids_with_no_store() {
        let port = Arc::new(FakePort {
            read: Ok(selected()),
            select: Ok(outcome()),
            seen: Mutex::new(None),
        });
        let response = app(port)
            .oneshot(request("GET", "admin.example.test", "", None))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        // Href-free payload: the destination-link projection is identity.
        assert_eq!(
            body_json(response).await,
            json!({"data": {"userId": "user", "assignmentId": "pa1"}})
        );
    }

    #[tokio::test]
    async fn get_unknown_host_is_404_and_port_errors_keep_codes() {
        let denied = Arc::new(FakePort {
            read: Err(gate::platform_session_revoked()),
            select: Ok(outcome()),
            seen: Mutex::new(None),
        });
        let router = app(denied);
        let response = router
            .clone()
            .oneshot(request("GET", "evil.example.test", "", None))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let response = router
            .oneshot(request("GET", "admin.example.test", "", None))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            body_json(response).await,
            json!({"error": {"code": "SESSION_REVOKED", "message": "Sign in again to continue."}})
        );
    }

    #[tokio::test]
    async fn post_projects_id_role_and_forwarded_https_cookie() {
        let port = Arc::new(FakePort {
            read: Ok(selected()),
            select: Ok(outcome()),
            seen: Mutex::new(None),
        });
        let mut req = request(
            "POST",
            "admin.example.test",
            r#"{"assignmentId":"pa2"}"#,
            Some("https"),
        );
        req.headers_mut().insert(
            ORIGIN,
            HeaderValue::from_static("https://admin.example.test"),
        );
        let response = app(port.clone()).oneshot(req).await.expect("response");
        assert_eq!(response.status(), StatusCode::OK);
        let cookie = response.headers()[header::SET_COOKIE]
            .to_str()
            .expect("cookie");
        assert!(
            cookie.starts_with("erpx_assignment_platform=pa2;"),
            "{cookie}"
        );
        assert!(cookie.contains("HttpOnly"), "{cookie}");
        assert!(cookie.contains("SameSite=Lax"), "{cookie}");
        assert!(cookie.contains("Secure"), "{cookie}");
        assert!(cookie.contains("Max-Age=43200"), "{cookie}");
        assert!(cookie.contains("Priority=High"), "{cookie}");
        assert_eq!(
            body_json(response).await,
            json!({"data": {"id": "pa2", "role": "Platform Admin"}})
        );
        let seen = port
            .seen
            .lock()
            .expect("seen")
            .clone()
            .expect("select seen");
        assert_eq!(seen.0, br#"{"assignmentId":"pa2"}"#.to_vec());
        assert_eq!(seen.1.as_deref(), Some("https://admin.example.test"));
        assert_eq!(seen.2, "https://admin.example.test");
    }

    #[tokio::test]
    async fn post_on_plain_http_omits_secure_attribute() {
        let port = Arc::new(FakePort {
            read: Ok(selected()),
            select: Ok(outcome()),
            seen: Mutex::new(None),
        });
        let mut req = request(
            "POST",
            "admin.example.test",
            r#"{"assignmentId":"pa2"}"#,
            None,
        );
        // Builder URI is https; downgrade the scheme to mirror a loopback
        // or staging http ingress behind the gateway.
        *req.uri_mut() = "http://admin.example.test/api/v1/platform/assignments/active"
            .parse()
            .expect("uri");
        let response = app(port).oneshot(req).await.expect("response");
        assert_eq!(response.status(), StatusCode::OK);
        let cookie = response.headers()[header::SET_COOKIE]
            .to_str()
            .expect("cookie");
        assert!(!cookie.contains("Secure"), "{cookie}");
    }

    #[tokio::test]
    async fn post_manage_denial_keeps_exact_code_and_status() {
        let port = Arc::new(FakePort {
            read: Ok(selected()),
            select: Err(gate::manage_selected_role_forbidden()),
            seen: Mutex::new(None),
        });
        let response = app(port)
            .oneshot(request("POST", "admin.example.test", "{}", None))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert_eq!(
            body_json(response).await,
            json!({"error": {"code": "MANAGE_ERPX_FORBIDDEN", "message": "The selected ERPX Holding role cannot access Manage ERPX."}})
        );
    }

    #[test]
    fn configuration_is_strict() {
        let port: Arc<dyn PlatformAssignmentsActivePort> = Arc::new(FakePort {
            read: Ok(selected()),
            select: Ok(outcome()),
            seen: Mutex::new(None),
        });
        assert!(platform_assignments_active_router(Vec::new()).is_err());
        assert!(
            platform_assignments_active_router(vec![PlatformAssignmentsActiveTarget {
                host: "".into(),
                origin: "https://admin.example.test".into(),
                port: port.clone(),
            }])
            .is_err()
        );
        assert!(
            platform_assignments_active_router(vec![
                PlatformAssignmentsActiveTarget {
                    host: "admin.example.test".into(),
                    origin: "https://admin.example.test".into(),
                    port: port.clone(),
                },
                PlatformAssignmentsActiveTarget {
                    host: "admin.example.test".into(),
                    origin: "https://other.example.test".into(),
                    port,
                },
            ])
            .is_err()
        );
    }
}
