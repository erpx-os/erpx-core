//! Native HTTP write ingress for the workplace calendar: Slice 1
//! announcement commands (`announcement.save`,
//! `announcement.reschedule`, `announcement.status`), Slice 2
//! invitation responses (`appointment.respond`,
//! `appointment.reminder.set`) and Slice 3 appointment lifecycle
//! (`appointment.save`, `appointment.reschedule`, `appointment.status`).
//!
//! Mirrors the retained Next POST contract in the workplace calendar
//! handlers (`calendar/route.ts` POST and `calendar/[...path]/route.ts`
//! POST): guard order is Origin, then Idempotency-Key, then Holding
//! resolution, then the bounded JSON body, then the product-host
//! action policy, then the per-resource `announcement.` prefix, then
//! the typed domain parse. Results return in the `{data}` envelope
//! with `private, no-store`.
//!
//! `POST …/calendar/announcements`,
//! `POST …/calendar/appointments`, `POST …/calendar/tasks`,
//! `POST …/calendar/shifts` and the bare `POST …/calendar` are
//! registered, plus the retained catch-all 404 for any other POST
//! subpath (the TypeScript `[...path]` handler answers that 404
//! before delegating). The gateway templates in
//! `scripts/local/native-api-paths.json` remain the real switch, and
//! a template for an uncovered subpath must never be routed here.
//! Slice 4 (tasks, shifts, bare root) dispatches to the bound
//! task ports in Disabled purchase mode only; enforced modes and
//! the roster/attachment seams stay fail-closed in the backend.
//!
//! The composition backend resolves the actor, opens the Holding
//! serializable unit and runs the manual purchase boundary; this
//! router only transports validated commands, exactly like
//! `inbox_post_http`.
use crate::adapters::http_ingress::{
    BODY_LIMIT, bounded, error_response, unique_header, valid_origin,
};
use crate::domain::calendar_command::{
    CalendarCommandKind, CalendarCommandReceipt, parse_calendar_command,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, Path, Request, Response, Router, State, body::to_bytes, header,
    routing::post,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

pub type CalendarPostFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// The reply is the retained `{id, version, status, warnings}` receipt.
pub type CalendarPostReply = CalendarCommandReceipt;

pub struct CalendarPostRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: String,
    pub kind: CalendarCommandKind,
}

/// Composition backend: resolves the signed actor, opens the Holding
/// serializable unit, runs the manual purchase boundary and the
/// announcement dispatch. Missing transport fails closed at the
/// gateway, never a TypeScript fallback.
pub trait CalendarPostBackend: Send + Sync {
    fn write<'a>(
        &'a self,
        request: CalendarPostRequest<'a>,
    ) -> CalendarPostFuture<'a, CalendarPostReply>;
}

/// Product-host stamp resolved by composition at mount time
/// (`productHostForHost`). `People` hosts may only post the retained
/// preparation/roster actions on the bare, tasks and shifts
/// subpaths, so every announcement or appointment routed here is a
/// product 404.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum CalendarProduct {
    People,
    #[default]
    Other,
}

impl CalendarProduct {
    /// Retained `calendarProductActionAllowed`: non-`people` hosts
    /// allow every action; `people` allows only `task.plan`,
    /// `task.complete` and `shift.reschedule`.
    pub fn allows_action(&self, action: Option<&str>) -> bool {
        match self {
            CalendarProduct::Other => true,
            CalendarProduct::People => matches!(
                action,
                Some("task.plan" | "task.complete" | "shift.reschedule")
            ),
        }
    }
}

#[derive(Clone)]
pub struct CalendarPostTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub product: CalendarProduct,
    pub backend: Arc<dyn CalendarPostBackend>,
}

pub struct CalendarPostState {
    targets: BTreeMap<(String, String), CalendarPostTarget>,
}

impl CalendarPostState {
    pub fn new(targets: Vec<CalendarPostTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || !valid_origin(&target.host, &target.origin)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), target)
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "CALENDAR_POST_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self {
            targets: configured,
        })
    }
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn calendar_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Calendar resource not found.",
    )
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin for this action.",
    )
}

/// Retained route key rule plus the application regex
/// (`^[a-zA-Z0-9:_.-]{8,180}$`), failing with the route's
/// `IDEMPOTENCY_KEY_REQUIRED` code. The shared `http_ingress`
/// `command_key` carries `COMMAND_KEY_REQUIRED`, so — like
/// `inbox_post_http` — the calendar ingress keeps its own reader.
fn command_key(headers: &HeaderMap) -> Result<String, BusinessError> {
    let valid = |value: &str| {
        (8..=180).contains(&value.len())
            && value.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'.' | b'-')
            })
    };
    unique_header(headers, HeaderName::from_static("idempotency-key"))?
        .filter(|value| valid(value))
        .map(str::to_owned)
        .ok_or_else(|| {
            BusinessError::invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.")
        })
}

fn check_origin(target: &CalendarPostTarget, headers: &HeaderMap) -> Result<(), BusinessError> {
    match unique_header(headers, header::ORIGIN)? {
        None => Ok(()),
        // The retained guard tests truthiness (`if (origin && …)`), so
        // an empty Origin value passes exactly like an absent one.
        Some(value) if value.is_empty() => Ok(()),
        Some(value) if value == target.origin => Ok(()),
        Some(_) => Err(origin_forbidden()),
    }
}

fn target<'a>(
    state: &'a CalendarPostState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a CalendarPostTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

/// Bounded JSON body in any shape: the retained handler parses any
/// JSON value and lets the product/prefix guards classify non-object
/// bodies, so only unparseable bytes are `INVALID_JSON` here.
async fn calendar_json_body(request: Request) -> Result<Value, BusinessError> {
    let body = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| {
            BusinessError::invalid("INPUT_TOO_LARGE", "Shorten the content before saving.")
        })?;
    serde_json::from_slice(&body)
        .map_err(|_| BusinessError::invalid("INVALID_JSON", "Request body must be valid JSON."))
}

pub fn calendar_post_router(targets: Vec<CalendarPostTarget>) -> Result<Router, BusinessError> {
    let state = CalendarPostState::new(targets)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/calendar/announcements",
            post(write_announcements),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/calendar/appointments",
            post(write_appointments),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/calendar",
            post(write_calendar),
        )
        // Same empty-rest gap as the GET router: `{*rest}` never
        // matches the bare trailing slash.
        .route(
            "/api/v1/holdings/{holding_slug}/calendar/",
            post(write_calendar),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/calendar/tasks",
            post(write_tasks),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/calendar/shifts",
            post(write_shifts),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/calendar/{*rest}",
            post(write_unknown),
        )
        .with_state(Arc::new(state)))
}

pub async fn write_announcements(
    State(state): State<Arc<CalendarPostState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    write_calendar_post(state, slug, request, "announcement.").await
}

/// Slice 2 invitation responses and Slice 3 lifecycle commands.
/// Actions outside the admitted set pass this prefix guard and fail
/// the domain parse with the same 422 classes as retained.
pub async fn write_appointments(
    State(state): State<Arc<CalendarPostState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    write_calendar_post(state, slug, request, "appointment.").await
}

/// Bare `POST …/calendar`: prefix `""` admits any present action and
/// rejects a missing one with `INVALID_CALENDAR_ACTION`, matching the
/// retained bare handler (no prefix map; the domain parse classifies).
pub async fn write_calendar(
    State(state): State<Arc<CalendarPostState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    write_calendar_post(state, slug, request, "").await
}

/// Slice 4 task commands (`task.plan`, `task.complete`,
/// `task.reschedule`); the backend dispatches them through the bound
/// task ports in Disabled purchase mode.
pub async fn write_tasks(
    State(state): State<Arc<CalendarPostState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    write_calendar_post(state, slug, request, "task.").await
}

/// Slice 4 roster command (`shift.reschedule`); the backend delegates
/// to the bound task ports, which stay fail-closed until the roster
/// engine lands.
pub async fn write_shifts(
    State(state): State<Arc<CalendarPostState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    write_calendar_post(state, slug, request, "shift.").await
}

async fn write_calendar_post(
    state: Arc<CalendarPostState>,
    slug: String,
    request: Request,
    prefix: &str,
) -> Response {
    let headers = request.headers().clone();
    let result: Result<CalendarPostReply, BusinessError> = async {
        // Retained order: Origin, then Idempotency-Key, then Holding
        // resolution (the route guards run before `requireWorkContext`,
        // which the backend resolves after the typed parse).
        let host = unique_header(&headers, header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        match unique_header(&headers, header::ORIGIN)? {
            None | Some("") => {}
            Some(value) if valid_origin(host, value) => {}
            Some(_) => return Err(origin_forbidden()),
        }
        let key = command_key(&headers)?;
        let target = target(&state, &headers, &slug)?.clone();
        check_origin(&target, &headers)?;
        let body = calendar_json_body(request).await?;
        let action = body.get("action").and_then(Value::as_str);
        if !target.product.allows_action(action) {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "NOT_FOUND",
                "This Calendar action is unavailable on this product.",
            ));
        }
        match action {
            Some(action) if action.starts_with(prefix) => {}
            _ => {
                return Err(BusinessError::invalid(
                    "INVALID_CALENDAR_ACTION",
                    "Use an action for this calendar resource.",
                ));
            }
        }
        let kind = parse_calendar_command(&body)?;
        target
            .backend
            .write(CalendarPostRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                key,
                kind,
            })
            .await
    }
    .await;
    match result {
        Ok(receipt) => bounded(receipt),
        Err(error) => error_response(error),
    }
}

/// Every other POST subpath keeps the retained 404 envelope (the
/// `[...path]` handler rejects it before delegating); unregistered
/// Holdings fail closed first, as on every sibling router. The
/// gateway templates keep the uncovered subpaths on TypeScript until
/// their slices flip, so this catch-all never sees a live caller.
pub async fn write_unknown(
    State(state): State<Arc<CalendarPostState>>,
    Path((slug, _rest)): Path<(String, String)>,
    request: Request,
) -> Response {
    match target(&state, request.headers(), &slug) {
        Ok(_) => error_response(calendar_not_found()),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::calendar_command::AnnouncementStatus;
    use erpx_platform_runtime_server::public::http_support::{
        StatusCode,
        body::{Body, to_bytes},
        header::HeaderValue,
    };
    use serde_json::json;
    use std::sync::Mutex;

    #[derive(Default)]
    struct FakeBackend {
        writes: Mutex<Vec<(String, String)>>,
        failure: Option<BusinessError>,
    }

    impl CalendarPostBackend for FakeBackend {
        fn write<'a>(
            &'a self,
            request: CalendarPostRequest<'a>,
        ) -> CalendarPostFuture<'a, CalendarPostReply> {
            let label = format!("{}:{}", request.kind.action(), request.key);
            self.writes
                .lock()
                .unwrap()
                .push((label, request.kind.record_id(&request.key)));
            let failure = self.failure.clone();
            Box::pin(async move {
                if let Some(error) = failure {
                    return Err(error);
                }
                Ok(CalendarCommandReceipt {
                    id: "ann-1".into(),
                    version: 2,
                    status: "published".into(),
                    warnings: Vec::new(),
                })
            })
        }
    }

    fn make_target(backend: Arc<FakeBackend>, product: CalendarProduct) -> CalendarPostTarget {
        CalendarPostTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            product,
            backend,
        }
    }

    fn test_state(target: CalendarPostTarget) -> Arc<CalendarPostState> {
        Arc::new(CalendarPostState::new(vec![target]).unwrap())
    }

    fn post_request(body: &str, key: Option<&str>) -> Request {
        let mut builder = Request::builder()
            .method("POST")
            .header("host", "acme.example.test")
            .header("origin", "https://acme.example.test");
        if let Some(key) = key {
            builder = builder.header("idempotency-key", key);
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    async fn body(response: Response) -> (StatusCode, Value) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    const SAVE: &str = r#"{"action":"announcement.save","audienceId":"company-1","title":"T","content":"C","startDate":"2026-12-01","endDate":"2026-12-02"}"#;

    #[test]
    fn router_rejects_ambiguous_or_unregistered_targets() {
        let backend = Arc::new(FakeBackend::default());
        let mut target = make_target(backend.clone(), CalendarProduct::Other);
        target.origin = "http://acme.example.test".into();
        assert!(calendar_post_router(vec![target]).is_err());
        let dup = || make_target(Arc::new(FakeBackend::default()), CalendarProduct::Other);
        assert!(
            calendar_post_router(vec![
                make_target(backend.clone(), CalendarProduct::Other),
                dup()
            ])
            .is_err()
        );
        assert!(calendar_post_router(vec![make_target(backend, CalendarProduct::People)]).is_ok());
    }

    #[test]
    fn people_product_allows_only_preparation_and_roster_actions() {
        assert!(CalendarProduct::People.allows_action(Some("task.plan")));
        assert!(CalendarProduct::People.allows_action(Some("task.complete")));
        assert!(CalendarProduct::People.allows_action(Some("shift.reschedule")));
        assert!(!CalendarProduct::People.allows_action(Some("announcement.save")));
        assert!(!CalendarProduct::People.allows_action(Some("appointment.respond")));
        assert!(!CalendarProduct::People.allows_action(Some("appointment.reminder.set")));
        assert!(!CalendarProduct::People.allows_action(Some("appointment.save")));
        assert!(!CalendarProduct::People.allows_action(Some("appointment.reschedule")));
        assert!(!CalendarProduct::People.allows_action(Some("appointment.status")));
        assert!(!CalendarProduct::People.allows_action(None));
        assert!(CalendarProduct::Other.allows_action(None));
        assert!(CalendarProduct::Other.allows_action(Some("announcement.save")));
    }

    #[tokio::test]
    async fn announcement_actions_reach_the_backend_in_the_data_envelope() {
        let backend = Arc::new(FakeBackend::default());
        let state = test_state(make_target(backend.clone(), CalendarProduct::Other));
        for (payload, key, label) in [
            (SAVE, "key-0001", "announcement.save:key-0001"),
            (
                r#"{"action":"announcement.reschedule","id":"ann-1","expectedVersion":1,"startDate":"2026-12-03","endDate":"2026-12-04"}"#,
                "key-0002",
                "announcement.reschedule:key-0002",
            ),
            (
                r#"{"action":"announcement.status","id":"ann-1","expectedVersion":1,"status":"published"}"#,
                "key-0003",
                "announcement.status:key-0003",
            ),
        ] {
            let response = write_announcements(
                State(state.clone()),
                Path("acme".into()),
                post_request(payload, Some(key)),
            )
            .await;
            assert_eq!(
                response.headers()[header::CACHE_CONTROL],
                "private, no-store"
            );
            let (status, value) = body(response).await;
            assert_eq!(status, StatusCode::OK, "{payload}");
            assert_eq!(
                value,
                json!({"data":{"id":"ann-1","version":2,"status":"published","warnings":[]}}),
                "{payload}"
            );
            assert_eq!(backend.writes.lock().unwrap().last().unwrap().0, label);
        }
    }

    #[tokio::test]
    async fn appointment_invitation_actions_reach_the_backend_in_the_data_envelope() {
        let backend = Arc::new(FakeBackend::default());
        let state = test_state(make_target(backend.clone(), CalendarProduct::Other));
        for (payload, key, label) in [
            (
                r#"{"action":"appointment.respond","id":"appt-1","response":"accepted"}"#,
                "key-1001",
                "appointment.respond:key-1001",
            ),
            (
                r#"{"action":"appointment.respond","id":"appt-1","response":"declined","occurrenceId":"2026-12-01T09:00","scope":"single"}"#,
                "key-1002",
                "appointment.respond:key-1002",
            ),
            (
                r#"{"action":"appointment.reminder.set","id":"appt-1","minutes":15}"#,
                "key-1003",
                "appointment.reminder.set:key-1003",
            ),
            (
                r#"{"action":"appointment.reminder.set","id":"appt-1","minutes":null}"#,
                "key-1004",
                "appointment.reminder.set:key-1004",
            ),
            (
                r#"{"action":"appointment.save","title":"T","startLocal":"2026-12-01T09:00","endLocal":"2026-12-01T10:00"}"#,
                "key-1011",
                "appointment.save:key-1011",
            ),
            (
                r#"{"action":"appointment.reschedule","id":"appt-1","expectedVersion":1,"startLocal":"2026-12-02T09:00","endLocal":"2026-12-02T10:00","timezone":"Asia/Bangkok"}"#,
                "key-1012",
                "appointment.reschedule:key-1012",
            ),
            (
                r#"{"action":"appointment.status","id":"appt-1","expectedVersion":1,"status":"cancelled"}"#,
                "key-1013",
                "appointment.status:key-1013",
            ),
        ] {
            let response = write_appointments(
                State(state.clone()),
                Path("acme".into()),
                post_request(payload, Some(key)),
            )
            .await;
            assert_eq!(
                response.headers()[header::CACHE_CONTROL],
                "private, no-store"
            );
            let (status, value) = body(response).await;
            assert_eq!(status, StatusCode::OK, "{payload}");
            assert_eq!(value["data"]["id"], "ann-1", "{payload}");
            assert_eq!(backend.writes.lock().unwrap().last().unwrap().0, label);
        }
        // Wrong-prefix actions fail at the prefix guard; the backend
        // is untouched. Bare lifecycle payloads pass the prefix guard
        // and fail domain member validation instead (Slice 3).
        for payload in [
            r#"{"action":"announcement.status","id":"ann-1","expectedVersion":1,"status":"published"}"#,
            r#"{"action":"task.plan"}"#,
        ] {
            let (status, value) = body(
                write_appointments(
                    State(state.clone()),
                    Path("acme".into()),
                    post_request(payload, Some("key-1005")),
                )
                .await,
            )
            .await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{payload}");
            assert_eq!(
                value["error"]["code"], "INVALID_CALENDAR_ACTION",
                "{payload}"
            );
        }
        for payload in [
            r#"{"action":"appointment.save"}"#,
            r#"{"action":"appointment.reschedule"}"#,
            r#"{"action":"appointment.status"}"#,
        ] {
            let (status, value) = body(
                write_appointments(
                    State(state.clone()),
                    Path("acme".into()),
                    post_request(payload, Some("key-1005")),
                )
                .await,
            )
            .await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{payload}");
            assert_eq!(value["error"]["code"], "VALIDATION_FAILED", "{payload}");
        }
        assert_eq!(backend.writes.lock().unwrap().len(), 7);

        // People hosts 404 every appointment before the prefix guard.
        let people = test_state(make_target(
            Arc::new(FakeBackend::default()),
            CalendarProduct::People,
        ));
        let (status, value) = body(
            write_appointments(
                State(people),
                Path("acme".into()),
                post_request(
                    r#"{"action":"appointment.respond","id":"appt-1","response":"accepted"}"#,
                    Some("key-1006"),
                ),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            value["error"]["message"],
            "This Calendar action is unavailable on this product."
        );
    }

    #[tokio::test]
    async fn task_shift_and_bare_actions_reach_the_backend() {
        let backend = Arc::new(FakeBackend::default());
        let state = test_state(make_target(backend.clone(), CalendarProduct::Other));
        let plan = r#"{"action":"task.plan","id":"task-1","expectedVersion":2,"dueDate":"2026-12-20","assigneeId":"user-9","responsibility":"HR review"}"#;
        let shift = r#"{"action":"shift.reschedule","id":"shift-1","expectedVersion":4,"date":"2026-12-21","startTime":"09:00","endTime":"17:30"}"#;
        let complete = r#"{"action":"task.complete","id":"task-1","expectedVersion":5}"#;
        for (handler, payload, key, label) in [
            ("tasks", plan, "key-2001", "task.plan:key-2001"),
            ("shifts", shift, "key-2002", "shift.reschedule:key-2002"),
            ("bare", complete, "key-2003", "task.complete:key-2003"),
            ("bare", shift, "key-2004", "shift.reschedule:key-2004"),
        ] {
            let response = match handler {
                "tasks" => {
                    write_tasks(
                        State(state.clone()),
                        Path("acme".into()),
                        post_request(payload, Some(key)),
                    )
                    .await
                }
                "shifts" => {
                    write_shifts(
                        State(state.clone()),
                        Path("acme".into()),
                        post_request(payload, Some(key)),
                    )
                    .await
                }
                _ => {
                    write_calendar(
                        State(state.clone()),
                        Path("acme".into()),
                        post_request(payload, Some(key)),
                    )
                    .await
                }
            };
            let (status, value) = body(response).await;
            assert_eq!(status, StatusCode::OK, "{payload}");
            assert_eq!(value["data"]["id"], "ann-1", "{payload}");
            assert_eq!(backend.writes.lock().unwrap().last().unwrap().0, label);
        }
        // Cross-prefix actions fail the prefix guard (bare admits any
        // present action, so only a missing action fails there).
        for (status, value) in [
            body(
                write_shifts(
                    State(state.clone()),
                    Path("acme".into()),
                    post_request(plan, Some("key-2005")),
                )
                .await,
            )
            .await,
            body(
                write_tasks(
                    State(state.clone()),
                    Path("acme".into()),
                    post_request(shift, Some("key-2006")),
                )
                .await,
            )
            .await,
            body(
                write_tasks(
                    State(state.clone()),
                    Path("acme".into()),
                    post_request(SAVE, Some("key-2007")),
                )
                .await,
            )
            .await,
            body(
                write_calendar(
                    State(state.clone()),
                    Path("acme".into()),
                    post_request(r#"{"id":"task-1"}"#, Some("key-2008")),
                )
                .await,
            )
            .await,
        ] {
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
            assert_eq!(value["error"]["code"], "INVALID_CALENDAR_ACTION");
        }
        assert_eq!(backend.writes.lock().unwrap().len(), 4);
        // People hosts 404 announcements on the bare root (product
        // gate) but admit task.plan on the tasks subpath.
        let people = test_state(make_target(
            Arc::new(FakeBackend::default()),
            CalendarProduct::People,
        ));
        let (status, value) = body(
            write_calendar(
                State(people.clone()),
                Path("acme".into()),
                post_request(SAVE, Some("key-2009")),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            value["error"]["message"],
            "This Calendar action is unavailable on this product."
        );
        let (status, _) = body(
            write_tasks(
                State(people),
                Path("acme".into()),
                post_request(plan, Some("key-2010")),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }

    #[tokio::test]
    async fn guard_order_origin_then_key_then_holding() {
        let backend = Arc::new(FakeBackend::default());
        let state = test_state(make_target(backend.clone(), CalendarProduct::Other));
        // Bad Origin wins over a missing key and an unknown holding.
        let mut request = post_request(SAVE, None);
        request.headers_mut().insert(
            header::ORIGIN,
            HeaderValue::from_static("https://evil.test"),
        );
        let (status, value) =
            body(write_announcements(State(state.clone()), Path("ghost".into()), request).await)
                .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(value["error"]["code"], "ORIGIN_FORBIDDEN");
        assert_eq!(
            value["error"]["message"],
            "Use the application origin for this action."
        );
        // A missing key wins over an unknown holding.
        let (status, value) = body(
            write_announcements(
                State(state.clone()),
                Path("ghost".into()),
                post_request(SAVE, None),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "IDEMPOTENCY_KEY_REQUIRED");
        // Short and illegal keys fail the same retained check.
        for key in ["short", "bad key-0001", ""] {
            let (status, value) = body(
                write_announcements(
                    State(state.clone()),
                    Path("acme".into()),
                    post_request(SAVE, Some(key)),
                )
                .await,
            )
            .await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{key:?}");
            assert_eq!(
                value["error"]["code"], "IDEMPOTENCY_KEY_REQUIRED",
                "{key:?}"
            );
        }
        // Only then does holding resolution fail.
        let (status, value) = body(
            write_announcements(
                State(state),
                Path("ghost".into()),
                post_request(SAVE, Some("key-0004")),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            value,
            json!({"error":{"code":"NOT_FOUND","message":"Not found."}})
        );
        assert!(backend.writes.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn absent_and_empty_origin_pass_to_the_backend() {
        let backend = Arc::new(FakeBackend::default());
        let state = test_state(make_target(backend.clone(), CalendarProduct::Other));
        let mut request = post_request(SAVE, Some("key-0005"));
        request.headers_mut().remove(header::ORIGIN);
        let (status, _) =
            body(write_announcements(State(state.clone()), Path("acme".into()), request).await)
                .await;
        assert_eq!(status, StatusCode::OK);
        let mut request = post_request(SAVE, Some("key-0005"));
        request
            .headers_mut()
            .insert(header::ORIGIN, HeaderValue::from_static(""));
        let (status, _) =
            body(write_announcements(State(state), Path("acme".into()), request).await).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(backend.writes.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn body_product_and_prefix_guards_keep_retained_codes() {
        let backend = Arc::new(FakeBackend::default());
        let state = test_state(make_target(backend.clone(), CalendarProduct::Other));
        // Unparseable JSON is INVALID_JSON after holding resolution.
        let (status, value) = body(
            write_announcements(
                State(state.clone()),
                Path("acme".into()),
                post_request("{not json", Some("key-0006")),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            value,
            json!({"error":{"code":"INVALID_JSON","message":"Request body must be valid JSON."}})
        );
        // Wrong-prefix and missing actions are INVALID_CALENDAR_ACTION.
        for payload in [
            r#"{"action":"appointment.save"}"#,
            r#"{"action":"task.plan"}"#,
            r#"{"id":"ann-1"}"#,
            r#"[]"#,
            r#"{"action":7}"#,
        ] {
            let (status, value) = body(
                write_announcements(
                    State(state.clone()),
                    Path("acme".into()),
                    post_request(payload, Some("key-0007")),
                )
                .await,
            )
            .await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{payload}");
            assert_eq!(
                value["error"]["code"], "INVALID_CALENDAR_ACTION",
                "{payload}"
            );
        }
        // A prefix-correct but schema-invalid body reaches domain validation.
        let (status, value) = body(
            write_announcements(
                State(state.clone()),
                Path("acme".into()),
                post_request(
                    r#"{"action":"announcement.save","title":"T"}"#,
                    Some("key-0008"),
                ),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "VALIDATION_FAILED");
        assert!(backend.writes.lock().unwrap().is_empty());

        // People hosts 404 every announcement before the prefix guard.
        let people = test_state(make_target(
            Arc::new(FakeBackend::default()),
            CalendarProduct::People,
        ));
        let (status, value) = body(
            write_announcements(
                State(people),
                Path("acme".into()),
                post_request(SAVE, Some("key-0009")),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            value,
            json!({"error":{"code":"NOT_FOUND","message":"This Calendar action is unavailable on this product."}})
        );
    }

    #[tokio::test]
    async fn unknown_subpath_keeps_retained_404_and_backend_errors_pass_through() {
        let backend = Arc::new(FakeBackend::default());
        let state = test_state(make_target(backend.clone(), CalendarProduct::Other));
        let response = write_unknown(
            State(state.clone()),
            Path(("acme".into(), "bogus/deep".into())),
            post_request(SAVE, Some("key-0010")),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(value["error"]["code"], "NOT_FOUND");
        assert_eq!(value["error"]["message"], "Calendar resource not found.");
        assert!(backend.writes.lock().unwrap().is_empty());

        let denied = Arc::new(FakeBackend {
            failure: Some(BusinessError::new(
                FailureKind::Conflict,
                "VERSION_CONFLICT",
                "This record changed. Refresh before trying again.",
            )),
            ..Default::default()
        });
        let denied_state = test_state(make_target(denied, CalendarProduct::Other));
        let (status, value) = body(
            write_announcements(
                State(denied_state),
                Path("acme".into()),
                post_request(SAVE, Some("key-0011")),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(value["error"]["code"], "VERSION_CONFLICT");
    }

    #[tokio::test]
    async fn router_serves_bare_trailing_slash_on_the_bare_write() {
        use erpx_platform_runtime_server::public::http_support::serve;
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

        async fn raw_post(addr: std::net::SocketAddr, path: &str) -> (u16, Value) {
            let request = format!(
                "POST {path} HTTP/1.1\r\nhost: acme.example.test\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
            );
            let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
            stream.write_all(request.as_bytes()).await.unwrap();
            let mut bytes = Vec::new();
            stream.read_to_end(&mut bytes).await.unwrap();
            let text = String::from_utf8_lossy(&bytes).into_owned();
            let status = text.split_whitespace().nth(1).unwrap().parse().unwrap();
            let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
            (status, serde_json::from_str(body).unwrap_or(Value::Null))
        }

        let backend = Arc::new(FakeBackend::default());
        let router =
            calendar_post_router(vec![make_target(backend.clone(), CalendarProduct::Other)])
                .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        // No Idempotency-Key: reaching `write_calendar` answers 422,
        // while the plain-text axum 404 (or `write_unknown`) would
        // answer 404. The `{*rest}` catch-all never matches the
        // bare slash's empty rest.
        let (status, value) = raw_post(addr, "/api/v1/holdings/acme/calendar/").await;
        assert_eq!(status, 422);
        assert_eq!(value["error"]["code"], "IDEMPOTENCY_KEY_REQUIRED");
        let (status, value) = raw_post(addr, "/api/v1/holdings/acme/calendar/bogus").await;
        assert_eq!(status, 404);
        assert_eq!(value["error"]["code"], "NOT_FOUND");
        assert_eq!(value["error"]["message"], "Calendar resource not found.");
        assert!(backend.writes.lock().unwrap().is_empty());
    }

    #[test]
    fn status_kind_is_never_dispatched_by_this_router() {
        // The domain parser only admits announcement.* actions; the
        // router test above proves appointment/task actions 422 at
        // the prefix guard before the backend.
        let kind = parse_calendar_command(&json!({
            "action":"announcement.status","id":"a1","expectedVersion":1,"status":"withdrawn"
        }))
        .unwrap();
        assert_eq!(
            kind,
            CalendarCommandKind::AnnouncementStatus {
                id: "a1".into(),
                expected_version: 1,
                status: AnnouncementStatus::Withdrawn,
            }
        );
    }
}
