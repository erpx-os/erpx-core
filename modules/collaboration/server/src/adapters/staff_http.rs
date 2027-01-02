//! Native HTTP ingress for the Workplace staff catch-all reads.
//!
//! Census of the retained TypeScript `staffHandler` (Work Projection
//! `application/staff-api.ts`, resource `"staff"` bound at
//! `/api/v1/holdings/{holdingSlug}/staff/[[...path]]`):
//!
//! - GET `staff/notifications` — native here (pinned-actor executor
//!   `crate::adapters::staff_notifications::list_staff_notifications`).
//! - GET `staff/people?departmentId=&levelId=` — native here; the
//!   `activeStaff` gate runs before the people read, as in TS.
//! - GET `staff/settings` — native here (`staffSettings`).
//! - Every other GET subpath — 404 `NOT_FOUND` "Staff resource not found.",
//!   exactly as TS.
//! - POST `staff/notifications/{id}/read` — native here
//!   (`markStaffNotificationRead`): optional `Origin` must equal the
//!   registered Holding origin, a non-empty unique `Idempotency-Key`
//!   is required, the JSON body is parsed (any JSON value, as TS) and
//!   the answer is `{data:{id}}`. Every other POST subpath — 404
//!   `NOT_FOUND` "Staff action not found.", after the same origin/key/
//!   body checks, exactly as the TS else-branch.
//!
//! The sibling `approvals` catch-all (`staffHandler("approvals")` at
//! `/api/v1/holdings/{holdingSlug}/approvals/[[...path]]`) shares this
//! router's targets: GET (bare or any subpath, which TS ignores) runs
//! the `companyAuthority` gate first — false falls through to the same
//! staff 404 — then `facts.approvalQueue(companyId, beta ? 1 : 0)`,
//! whose SQL lives in `staff_facts::staff_approval_queue`.
//!
//! Remaining writes stay with the retained TS handler and are not
//! routed here: (other catch-alls, other owners) projects create/save,
//! milestone save/transition, work-log save/review, and approvals
//! reroute (task-kind already native via Operations).
//!
//! Transport facts only: exact registered Host/Holding target and the
//! `{data}` envelope with `Cache-Control: private, no-store`. Work-context
//! resolution, each owner read and the notification-read write belong
//! to the composition backend implementing [`StaffHttpBackend`]; the
//! router never mints an actor.
use crate::adapters::http_ingress::{BODY_LIMIT, valid_origin};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router,
    State, StatusCode,
    body::to_bytes,
    header,
    routing::get,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

pub type StaffHttpFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub enum StaffReadKind {
    Notifications,
    People {
        department_id: Option<String>,
        level_id: Option<String>,
    },
    Settings,
    Approvals,
}

pub struct StaffHttpReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: StaffReadKind,
}

/// Validated POST `staff/notifications/{id}/read` transport facts. The
/// composition backend resolves the signed actor and `now`, then runs
/// the TS `markStaffNotificationRead` branch: native-owned Field
/// deliveries delegate to the Field state port, every other id runs
/// the legacy `staff_notifications` read update (see
/// `staff_facts::mark_staff_notification_read`).
pub struct StaffHttpWriteRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub id: &'a str,
    pub key: &'a str,
}

/// Composition-owned Work context, gate and owner reads. `require_active_staff`
/// mirrors the TS `activeStaff(companyId, userId)` await that precedes the
/// people list; the router calls it before the people read and never after.
/// `require_company_authority` mirrors the TS `companyAuthority(actor)`
/// boolean (default `organization.manage` role) gating the approvals
/// queue branch; the router calls it before the queue read, and a `false`
/// answer falls through to the staff 404 exactly as the TS branch does.
pub trait StaffHttpBackend: Send + Sync {
    fn require_active_staff<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> StaffHttpFuture<'a, ()>;
    fn require_company_authority<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> StaffHttpFuture<'a, bool>;
    fn read<'a>(
        &'a self,
        request: StaffHttpReadRequest<'a>,
    ) -> StaffHttpFuture<'a, Value>;
    /// The TS `markNotificationRead(actor, id, key, now)` port. The
    /// router has already checked origin, key and JSON body in TS
    /// order; the backend owns the actor, the clock and the
    /// native-owned/legacy branch. Success always answers `{id}`.
    fn mark_staff_notification_read<'a>(
        &'a self,
        request: StaffHttpWriteRequest<'a>,
    ) -> StaffHttpFuture<'a, ()>;
}

#[derive(Clone)]
pub struct StaffHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub backend: Arc<dyn StaffHttpBackend>,
}

struct StaffHttpState {
    targets: BTreeMap<(String, String), StaffHttpTarget>,
}

#[derive(Default)]
struct ReadQuery {
    department_id: Option<String>,
    level_id: Option<String>,
}

/// TS `new URL(request.url).searchParams.get(name)` semantics: the
/// first value wins, an empty value stays an empty string, and
/// malformed pairs never reject. (Axum's `Query` extractor would
/// answer a plain-text 400 for a repeated key, where TS reads 200.)
fn read_query(raw: Option<&str>) -> ReadQuery {
    let mut query = ReadQuery::default();
    if let Some(raw) = raw {
        for (name, value) in url::form_urlencoded::parse(raw.as_bytes()) {
            match name.as_ref() {
                "departmentId" if query.department_id.is_none() => {
                    query.department_id = Some(value.into_owned());
                }
                "levelId" if query.level_id.is_none() => {
                    query.level_id = Some(value.into_owned());
                }
                _ => {}
            }
        }
    }
    query
}

fn staff_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Staff resource not found.",
    )
}

fn staff_action_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Staff action not found.",
    )
}

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "STAFF_REQUEST_INVALID",
        "Use one unambiguous request header value.",
    )
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(request_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| request_invalid()))
        .transpose()
}

pub fn staff_router(targets: Vec<StaffHttpTarget>) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.holding_slug.is_empty()
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(BusinessError::invalid(
                "STAFF_HTTP_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/staff",
            get(read_staff_bare).post(write_staff_bare),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/staff/{*path}",
            get(read_staff).post(write_staff),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/approvals",
            get(read_approvals_bare),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/approvals/{*path}",
            get(read_approvals),
        )
        .with_state(Arc::new(StaffHttpState {
            targets: configured,
        })))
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

fn bounded(body: Value) -> Response {
    let mut response = (StatusCode::OK, Json(json!({ "data": body }))).into_response();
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
    state: &'a StaffHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a StaffHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(staff_not_found)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(staff_not_found)
}

/// Dispatch on the first catch-all segment only, mirroring the TS
/// `p[0] === "notifications" | "people" | "settings"` checks (later segments
/// do not change the GET answer).
async fn dispatch(
    state: &StaffHttpState,
    headers: &HeaderMap,
    slug: &str,
    first: Option<&str>,
    query: &ReadQuery,
) -> Result<Value, BusinessError> {
    let target = target(state, headers, slug)?;
    match first {
        Some("notifications") => {
            target
                .backend
                .read(StaffHttpReadRequest {
                    host: &target.host,
                    holding_slug: &target.holding_slug,
                    headers,
                    kind: StaffReadKind::Notifications,
                })
                .await
        }
        Some("people") => {
            target
                .backend
                .require_active_staff(&target.host, &target.holding_slug, headers)
                .await?;
            target
                .backend
                .read(StaffHttpReadRequest {
                    host: &target.host,
                    holding_slug: &target.holding_slug,
                    headers,
                    kind: StaffReadKind::People {
                        department_id: query.department_id.clone(),
                        level_id: query.level_id.clone(),
                    },
                })
                .await
        }
        Some("settings") => {
            target
                .backend
                .read(StaffHttpReadRequest {
                    host: &target.host,
                    holding_slug: &target.holding_slug,
                    headers,
                    kind: StaffReadKind::Settings,
                })
                .await
        }
        _ => Err(staff_not_found()),
    }
}

async fn read_staff_bare(
    State(state): State<Arc<StaffHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let query = read_query(request.uri().query());
    match dispatch(&state, &headers, &slug, None, &query).await {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

async fn read_staff(
    State(state): State<Arc<StaffHttpState>>,
    Path((slug, path)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let query = read_query(request.uri().query());
    let first = path.split('/').next().filter(|segment| !segment.is_empty());
    match dispatch(&state, &headers, &slug, first, &query).await {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

/// Approvals queue dispatch, mirroring the TS GET branch: the
/// `companyAuthority` await gates the queue read, a false answer falls
/// through to the staff 404, and no path segment or query is consulted.
/// The backend resolves the actor (company, beta) inside the gate/read
/// and runs `staff_facts::staff_approval_queue`; POST reroute is not
/// routed here.
async fn dispatch_approvals(
    state: &StaffHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<Value, BusinessError> {
    let target = target(state, headers, slug)?;
    if !target
        .backend
        .require_company_authority(&target.host, &target.holding_slug, headers)
        .await?
    {
        return Err(staff_not_found());
    }
    target
        .backend
        .read(StaffHttpReadRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers,
            kind: StaffReadKind::Approvals,
        })
        .await
}

async fn read_approvals_bare(
    State(state): State<Arc<StaffHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    match dispatch_approvals(&state, &headers, &slug).await {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

async fn read_approvals(
    State(state): State<Arc<StaffHttpState>>,
    Path((slug, _path)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    match dispatch_approvals(&state, &headers, &slug).await {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

/// TS else-branch order: optional Origin against the registered
/// public origin, then a present non-empty Idempotency-Key, then the
/// JSON body (`request.json()` accepts any JSON value; the read
/// branch ignores it). Only then does the notifications/read branch
/// dispatch; every other POST subpath is the TS 404 action answer.
fn check_write_origin(target: &StaffHttpTarget, headers: &HeaderMap) -> Result<(), BusinessError> {
    match unique_header(headers, header::ORIGIN)? {
        None => Ok(()),
        Some(value) if valid_origin(&target.host, value) => Ok(()),
        Some(_) => Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        )),
    }
}

fn command_key(headers: &HeaderMap) -> Result<String, BusinessError> {
    unique_header(headers, HeaderName::from_static("idempotency-key"))?
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| {
            BusinessError::invalid(
                "COMMAND_KEY_REQUIRED",
                "Idempotency-Key is required.",
            )
        })
}

async fn write_input(request: Request) -> Result<Value, BusinessError> {
    let bytes = to_bytes(request.into_body(), BODY_LIMIT).await.map_err(|_| {
        BusinessError::invalid("INPUT_TOO_LARGE", "Shorten the content before saving.")
    })?;
    serde_json::from_slice(&bytes).map_err(|_| {
        BusinessError::invalid("INVALID_JSON", "Use valid JSON.")
    })
}

async fn write_dispatch(
    state: &StaffHttpState,
    headers: &HeaderMap,
    slug: &str,
    path: Option<String>,
    request: Request,
) -> Result<String, BusinessError> {
    let target = target(state, headers, slug)?;
    check_write_origin(target, headers)?;
    let key = command_key(headers)?;
    let _input = write_input(request).await?;
    let mut segments = path
        .as_deref()
        .map(|value| value.split('/'))
        .into_iter()
        .flatten();
    let id = match (
        segments.next().filter(|segment| *segment == "notifications"),
        segments.next().filter(|segment| !segment.is_empty()),
        segments.next().filter(|segment| *segment == "read"),
    ) {
        (Some(_), Some(id), Some(_)) => id.to_owned(),
        _ => return Err(staff_action_not_found()),
    };
    target
        .backend
        .mark_staff_notification_read(StaffHttpWriteRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers,
            id: &id,
            key: &key,
        })
        .await?;
    Ok(id)
}

async fn write_staff_bare(
    State(state): State<Arc<StaffHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    match write_dispatch(&state, &headers, &slug, None, request).await {
        Ok(id) => bounded(json!({ "id": id })),
        Err(error) => error_response(error),
    }
}

async fn write_staff(
    State(state): State<Arc<StaffHttpState>>,
    Path((slug, path)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    match write_dispatch(&state, &headers, &slug, Some(path), request).await {
        Ok(id) => bounded(json!({ "id": id })),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::body::{Body, to_bytes};
    use std::sync::Mutex;

    #[derive(Default)]
    struct FakeBackend {
        calls: Mutex<Vec<String>>,
        failure: Option<BusinessError>,
        gate_failure: Option<BusinessError>,
        writes: Mutex<Vec<String>>,
        write_failure: Option<BusinessError>,
        authority_denied: bool,
        authority_failure: Option<BusinessError>,
    }

    impl StaffHttpBackend for FakeBackend {
        fn require_active_staff<'a>(
            &'a self,
            _host: &'a str,
            _holding_slug: &'a str,
            _headers: &'a HeaderMap,
        ) -> StaffHttpFuture<'a, ()> {
            self.calls.lock().unwrap().push("gate".into());
            Box::pin(async move {
                match &self.gate_failure {
                    Some(error) => Err(error.clone()),
                    None => Ok(()),
                }
            })
        }

        fn read<'a>(
            &'a self,
            request: StaffHttpReadRequest<'a>,
        ) -> StaffHttpFuture<'a, Value> {
            let label = match &request.kind {
                StaffReadKind::Notifications => "notifications".to_owned(),
                StaffReadKind::People {
                    department_id,
                    level_id,
                } => format!(
                    "people:{}:{}",
                    department_id.as_deref().unwrap_or("-"),
                    level_id.as_deref().unwrap_or("-")
                ),
                StaffReadKind::Settings => "settings".to_owned(),
                StaffReadKind::Approvals => "approvals".to_owned(),
            };
            self.calls.lock().unwrap().push(label);
            Box::pin(async move {
                match &self.failure {
                    Some(error) => Err(error.clone()),
                    None => Ok(json!({"ok": true})),
                }
            })
        }

        fn require_company_authority<'a>(
            &'a self,
            _host: &'a str,
            _holding_slug: &'a str,
            _headers: &'a HeaderMap,
        ) -> StaffHttpFuture<'a, bool> {
            self.calls.lock().unwrap().push("authority".into());
            Box::pin(async move {
                match &self.authority_failure {
                    Some(error) => Err(error.clone()),
                    None => Ok(!self.authority_denied),
                }
            })
        }

        fn mark_staff_notification_read<'a>(
            &'a self,
            request: StaffHttpWriteRequest<'a>,
        ) -> StaffHttpFuture<'a, ()> {
            self.writes
                .lock()
                .unwrap()
                .push(format!("read:{}:{}", request.id, request.key));
            Box::pin(async move {
                match &self.write_failure {
                    Some(error) => Err(error.clone()),
                    None => Ok(()),
                }
            })
        }
    }

    fn state(backend: Arc<FakeBackend>) -> Arc<StaffHttpState> {
        Arc::new(StaffHttpState {
            targets: BTreeMap::from([(
                ("acme.example.test".into(), "acme".into()),
                StaffHttpTarget {
                    host: "acme.example.test".into(),
                    holding_slug: "acme".into(),
                    backend,
                },
            )]),
        })
    }

    fn get() -> Request {
        Request::builder()
            .method("GET")
            .header("host", "acme.example.test")
            .body(Body::empty())
            .unwrap()
    }

    fn get_with_uri(uri: &str) -> Request {
        Request::builder()
            .method("GET")
            .uri(uri)
            .header("host", "acme.example.test")
            .body(Body::empty())
            .unwrap()
    }

    fn post(body: &str) -> Request {
        Request::builder()
            .method("POST")
            .header("host", "acme.example.test")
            .header("origin", "https://acme.example.test")
            .header("idempotency-key", "key-1")
            .body(Body::from(body.to_owned()))
            .unwrap()
    }

    async fn body(response: Response) -> (StatusCode, Value) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[test]
    fn router_rejects_duplicate_or_empty_targets() {
        let backend = Arc::new(FakeBackend::default());
        let target = |backend: Arc<dyn StaffHttpBackend>| StaffHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            backend,
        };
        assert!(staff_router(vec![
            target(backend.clone()),
            target(backend.clone())
        ])
        .is_err());
        assert!(staff_router(vec![StaffHttpTarget {
            host: String::new(),
            ..target(backend)
        }])
        .is_err());
    }

    #[tokio::test]
    async fn notifications_read_returns_bounded_envelope() {
        let backend = Arc::new(FakeBackend::default());
        let response = read_staff(
            State(state(backend.clone())),
            Path(("acme".into(), "notifications".into())),
            get(),
        )
        .await;
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["ok"], true);
        assert_eq!(backend.calls.lock().unwrap().as_slice(), ["notifications"]);
    }

    #[tokio::test]
    async fn people_read_gates_first_and_passes_query_filters() {
        let backend = Arc::new(FakeBackend::default());
        let response = read_staff(
            State(state(backend.clone())),
            Path(("acme".into(), "people".into())),
            get_with_uri("/api/v1/holdings/acme/staff/people?departmentId=dept-1"),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::OK);
        assert_eq!(
            backend.calls.lock().unwrap().as_slice(),
            ["gate", "people:dept-1:-"]
        );
    }

    #[tokio::test]
    async fn people_gate_failure_short_circuits_the_read() {
        let backend = Arc::new(FakeBackend {
            gate_failure: Some(BusinessError::new(
                FailureKind::Forbidden,
                "STAFF_NOT_ACTIVE",
                "inactive",
            )),
            ..FakeBackend::default()
        });
        let response = read_staff(
            State(state(backend.clone())),
            Path(("acme".into(), "people".into())),
            get(),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(value["error"]["code"], "STAFF_NOT_ACTIVE");
        assert_eq!(backend.calls.lock().unwrap().as_slice(), ["gate"]);
    }

    #[tokio::test]
    async fn settings_and_unknown_subpaths_match_ts_answers() {
        let backend = Arc::new(FakeBackend::default());
        let shared = state(backend.clone());
        let response = read_staff(
            State(shared.clone()),
            Path(("acme".into(), "settings".into())),
            get(),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::OK);

        for path in ["levels", "notifications2", "approvals"] {
            let response = read_staff(
                State(shared.clone()),
                Path(("acme".into(), path.into())),
                get(),
            )
            .await;
            let (status, value) = body(response).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
            assert_eq!(value["error"]["code"], "NOT_FOUND", "{path}");
            assert_eq!(value["error"]["message"], "Staff resource not found.", "{path}");
        }

        let response = read_staff_bare(
            State(shared),
            Path("acme".into()),
            get(),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::NOT_FOUND);
        assert_eq!(backend.calls.lock().unwrap().as_slice(), ["settings"]);
    }

    #[tokio::test]
    async fn unregistered_host_or_slug_is_staff_not_found() {
        let backend = Arc::new(FakeBackend::default());
        let shared = state(backend.clone());
        let response = read_staff(
            State(shared.clone()),
            Path(("other".into(), "notifications".into())),
            get(),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::NOT_FOUND);
        let mut wrong_host = get();
        wrong_host
            .headers_mut()
            .insert("host", HeaderValue::from_static("other.test"));
        let response = read_staff(
            State(shared),
            Path(("acme".into(), "notifications".into())),
            wrong_host,
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::NOT_FOUND);
        assert!(backend.calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn backend_failure_maps_through_error_envelope() {
        let backend = Arc::new(FakeBackend {
            failure: Some(BusinessError::new(
                FailureKind::Unavailable,
                "STAFF_READ_UNAVAILABLE",
                "down",
            )),
            ..FakeBackend::default()
        });
        let response = read_staff(
            State(state(backend)),
            Path(("acme".into(), "notifications".into())),
            get(),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(value["error"]["code"], "STAFF_READ_UNAVAILABLE");
    }

    #[tokio::test]
    async fn notification_read_returns_id_envelope_and_reaches_backend() {
        let backend = Arc::new(FakeBackend::default());
        let response = write_staff(
            State(state(backend.clone())),
            Path(("acme".into(), "notifications/n-1/read".into())),
            post("{}"),
        )
        .await;
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"], json!({"id": "n-1"}));
        assert_eq!(backend.writes.lock().unwrap().as_slice(), ["read:n-1:key-1"]);
        assert!(backend.calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn notification_read_accepts_any_json_body_and_extra_tail_segment() {
        let backend = Arc::new(FakeBackend::default());
        let shared = state(backend.clone());
        // TS `request.json()` accepts any JSON value and the read
        // branch checks only p[0]/p[2]; a trailing segment still reads.
        let response = write_staff(
            State(shared),
            Path(("acme".into(), "notifications/n-2/read/extra".into())),
            post("[]"),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::OK);
        assert_eq!(backend.writes.lock().unwrap().as_slice(), ["read:n-2:key-1"]);
    }

    #[tokio::test]
    async fn write_origin_failure_precedes_the_key_check() {
        let backend = Arc::new(FakeBackend::default());
        let request = Request::builder()
            .method("POST")
            .header("host", "acme.example.test")
            .header("origin", "https://evil.test")
            .body(Body::from("{}"))
            .unwrap();
        let response = write_staff(
            State(state(backend.clone())),
            Path(("acme".into(), "notifications/n-1/read".into())),
            request,
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(value["error"]["code"], "ORIGIN_FORBIDDEN");
        assert_eq!(value["error"]["message"], "Use the application origin.");
        assert!(backend.writes.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn write_without_key_is_command_key_required() {
        let backend = Arc::new(FakeBackend::default());
        let mut request = post("{}");
        request.headers_mut().remove("idempotency-key");
        let response = write_staff(
            State(state(backend.clone())),
            Path(("acme".into(), "notifications/n-1/read".into())),
            request,
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "COMMAND_KEY_REQUIRED");
        assert_eq!(
            value["error"]["message"],
            "Idempotency-Key is required."
        );
        assert!(backend.writes.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn write_with_invalid_json_is_invalid_json_before_dispatch() {
        let backend = Arc::new(FakeBackend::default());
        let response = write_staff(
            State(state(backend.clone())),
            Path(("acme".into(), "notifications/n-1/read".into())),
            post("not json"),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "INVALID_JSON");
        assert_eq!(value["error"]["message"], "Use valid JSON.");
        assert!(backend.writes.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn other_post_subpaths_are_staff_action_not_found() {
        let backend = Arc::new(FakeBackend::default());
        let shared = state(backend.clone());
        for path in ["notifications/n-1", "notifications/read", "projects/p-1"] {
            let response = write_staff(
                State(shared.clone()),
                Path(("acme".into(), path.into())),
                post("{}"),
            )
            .await;
            let (status, value) = body(response).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
            assert_eq!(value["error"]["code"], "NOT_FOUND", "{path}");
            assert_eq!(
                value["error"]["message"], "Staff action not found.",
                "{path}"
            );
        }
        let response = write_staff_bare(
            State(shared),
            Path("acme".into()),
            post("{}"),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::NOT_FOUND);
        assert!(backend.writes.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn write_backend_failure_maps_through_error_envelope() {
        let backend = Arc::new(FakeBackend {
            write_failure: Some(BusinessError::new(
                FailureKind::Unavailable,
                "STAFF_NOTIFICATION_READ_UNAVAILABLE",
                "down",
            )),
            ..FakeBackend::default()
        });
        let response = write_staff(
            State(state(backend)),
            Path(("acme".into(), "notifications/n-1/read".into())),
            post("{}"),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            value["error"]["code"],
            "STAFF_NOTIFICATION_READ_UNAVAILABLE"
        );
    }

    #[tokio::test]
    async fn write_to_unregistered_target_is_staff_not_found() {
        let backend = Arc::new(FakeBackend::default());
        let response = write_staff(
            State(state(backend.clone())),
            Path(("other".into(), "notifications/n-1/read".into())),
            post("{}"),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(value["error"]["message"], "Staff resource not found.");
        assert!(backend.writes.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn approvals_queue_gates_on_company_authority_then_reads() {
        let backend = Arc::new(FakeBackend::default());
        let shared = state(backend.clone());
        // Bare and any subpath both read the queue, as the TS branch
        // consults no path segment.
        for response in [
            read_approvals_bare(State(shared.clone()), Path("acme".into()), get()).await,
            read_approvals(
                State(shared.clone()),
                Path(("acme".into(), "inst-1/reroute".into())),
                get(),
            )
            .await,
        ] {
            assert_eq!(
                response.headers()[header::CACHE_CONTROL],
                "private, no-store"
            );
            let (status, value) = body(response).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(value["data"]["ok"], true);
        }
        assert_eq!(
            backend.calls.lock().unwrap().as_slice(),
            ["authority", "approvals", "authority", "approvals"]
        );
    }

    #[tokio::test]
    async fn approvals_without_company_authority_is_staff_not_found() {
        let backend = Arc::new(FakeBackend {
            authority_denied: true,
            ..FakeBackend::default()
        });
        let response = read_approvals_bare(
            State(state(backend.clone())),
            Path("acme".into()),
            get(),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(value["error"]["code"], "NOT_FOUND");
        assert_eq!(value["error"]["message"], "Staff resource not found.");
        assert_eq!(backend.calls.lock().unwrap().as_slice(), ["authority"]);
    }

    #[tokio::test]
    async fn approvals_authority_failure_short_circuits_the_read() {
        let backend = Arc::new(FakeBackend {
            authority_failure: Some(BusinessError::new(
                FailureKind::Unavailable,
                "STAFF_AUTHORITY_UNAVAILABLE",
                "down",
            )),
            ..FakeBackend::default()
        });
        let response = read_approvals(
            State(state(backend.clone())),
            Path(("acme".into(), "anything".into())),
            get(),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(value["error"]["code"], "STAFF_AUTHORITY_UNAVAILABLE");
        assert_eq!(backend.calls.lock().unwrap().as_slice(), ["authority"]);
    }

    async fn start_router(backend: Arc<FakeBackend>) -> std::net::SocketAddr {
        use erpx_platform_runtime_server::public::http_support::serve;
        let router = staff_router(vec![StaffHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            backend,
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        addr
    }

    async fn raw_http(addr: std::net::SocketAddr, raw: String) -> String {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    fn raw_body(resp: &str) -> &str {
        resp.split("\r\n\r\n").nth(1).unwrap_or("")
    }

    fn raw_status(resp: &str) -> u16 {
        resp.lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
    }

    fn raw_get(path: &str, host: &str) -> String {
        format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n")
    }

    fn raw_post(path: &str, body: &str, origin: Option<&str>, key: Option<&str>) -> String {
        let mut raw = format!(
            "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
            body.len()
        );
        if let Some(origin) = origin {
            raw.push_str(&format!("Origin: {origin}\r\n"));
        }
        if let Some(key) = key {
            raw.push_str(&format!("Idempotency-Key: {key}\r\n"));
        }
        raw.push_str("\r\n");
        raw.push_str(body);
        raw
    }

    const BOUNDED_HEADERS: [&str; 4] = [
        "cache-control: private, no-store",
        "referrer-policy: no-referrer",
        "x-content-type-options: nosniff",
        "content-type: application/json",
    ];

    #[tokio::test]
    async fn router_success_bodies_are_byte_exact_with_bounded_headers() {
        let backend = Arc::new(FakeBackend::default());
        let addr = start_router(backend.clone()).await;

        for path in [
            "/api/v1/holdings/acme/staff/notifications",
            "/api/v1/holdings/acme/staff/settings",
            "/api/v1/holdings/acme/approvals",
            "/api/v1/holdings/acme/approvals/inst-1/reroute",
        ] {
            let resp = raw_http(addr, raw_get(path, "acme.example.test")).await;
            assert_eq!(raw_status(&resp), 200, "{path}: {resp}");
            for header in BOUNDED_HEADERS {
                assert!(resp.contains(header), "{path} missing {header} in {resp}");
            }
            assert_eq!(raw_body(&resp), r#"{"data":{"ok":true}}"#, "{path}");
        }

        let resp = raw_http(
            addr,
            raw_get(
                "/api/v1/holdings/acme/staff/people?departmentId=dept-1&levelId=lev-1",
                "acme.example.test",
            ),
        )
        .await;
        assert_eq!(raw_status(&resp), 200, "{resp}");
        assert_eq!(raw_body(&resp), r#"{"data":{"ok":true}}"#);

        let resp = raw_http(
            addr,
            raw_post(
                "/api/v1/holdings/acme/staff/notifications/n-1/read",
                "{}",
                Some("https://acme.example.test"),
                Some("key-1"),
            ),
        )
        .await;
        assert_eq!(raw_status(&resp), 200, "{resp}");
        for header in BOUNDED_HEADERS {
            assert!(resp.contains(header), "missing {header} in {resp}");
        }
        assert_eq!(raw_body(&resp), r#"{"data":{"id":"n-1"}}"#);
        assert_eq!(
            backend.calls.lock().unwrap().as_slice(),
            ["notifications", "settings", "authority", "approvals", "authority", "approvals", "gate", "people:dept-1:lev-1"]
        );
        assert_eq!(backend.writes.lock().unwrap().as_slice(), ["read:n-1:key-1"]);
    }

    #[tokio::test]
    async fn router_error_bodies_are_byte_exact() {
        let addr = start_router(Arc::new(FakeBackend::default())).await;
        let resource_not_found =
            r#"{"error":{"code":"NOT_FOUND","message":"Staff resource not found."}}"#;

        for (path, host) in [
            ("/api/v1/holdings/acme/staff", "acme.example.test"),
            ("/api/v1/holdings/acme/staff/levels", "acme.example.test"),
            ("/api/v1/holdings/acme/staff/notifications", "other.example.test"),
            ("/api/v1/holdings/other/staff/notifications", "acme.example.test"),
        ] {
            let resp = raw_http(addr, raw_get(path, host)).await;
            assert_eq!(raw_status(&resp), 404, "{path}: {resp}");
            assert_eq!(raw_body(&resp), resource_not_found, "{path}");
        }

        let denied_addr = start_router(Arc::new(FakeBackend {
            authority_denied: true,
            ..FakeBackend::default()
        }))
        .await;
        let resp = raw_http(
            denied_addr,
            raw_get("/api/v1/holdings/acme/approvals", "acme.example.test"),
        )
        .await;
        assert_eq!(raw_status(&resp), 404, "{resp}");
        assert_eq!(raw_body(&resp), resource_not_found);

        let resp = raw_http(
            addr,
            raw_post(
                "/api/v1/holdings/acme/staff/projects/p-1",
                "{}",
                Some("https://acme.example.test"),
                Some("key-1"),
            ),
        )
        .await;
        assert_eq!(raw_status(&resp), 404, "{resp}");
        assert_eq!(
            raw_body(&resp),
            r#"{"error":{"code":"NOT_FOUND","message":"Staff action not found."}}"#
        );

        let resp = raw_http(
            addr,
            raw_post(
                "/api/v1/holdings/acme/staff/notifications/n-1/read",
                "{}",
                Some("https://evil.test"),
                Some("key-1"),
            ),
        )
        .await;
        assert_eq!(raw_status(&resp), 403, "{resp}");
        assert_eq!(
            raw_body(&resp),
            r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#
        );

        let resp = raw_http(
            addr,
            raw_post(
                "/api/v1/holdings/acme/staff/notifications/n-1/read",
                "{}",
                Some("https://acme.example.test"),
                None,
            ),
        )
        .await;
        assert_eq!(raw_status(&resp), 422, "{resp}");
        assert_eq!(
            raw_body(&resp),
            r#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"Idempotency-Key is required."}}"#
        );

        for body in ["not json", ""] {
            let resp = raw_http(
                addr,
                raw_post(
                    "/api/v1/holdings/acme/staff/notifications/n-1/read",
                    body,
                    Some("https://acme.example.test"),
                    Some("key-1"),
                ),
            )
            .await;
            assert_eq!(raw_status(&resp), 422, "{body:?}: {resp}");
            assert_eq!(
                raw_body(&resp),
                r#"{"error":{"code":"INVALID_JSON","message":"Use valid JSON."}}"#,
                "{body:?}"
            );
        }
    }

    #[tokio::test]
    async fn router_people_query_first_value_wins_like_url_search_params() {
        let backend = Arc::new(FakeBackend::default());
        let addr = start_router(backend.clone()).await;
        // TS `searchParams.get` returns the first value, and an empty
        // value stays an empty string rather than becoming undefined.
        let resp = raw_http(
            addr,
            raw_get(
                "/api/v1/holdings/acme/staff/people?departmentId=dept-1&departmentId=dept-2&levelId=",
                "acme.example.test",
            ),
        )
        .await;
        assert_eq!(raw_status(&resp), 200, "{resp}");
        assert_eq!(
            backend.calls.lock().unwrap().as_slice(),
            ["gate", "people:dept-1:"]
        );
    }
}
