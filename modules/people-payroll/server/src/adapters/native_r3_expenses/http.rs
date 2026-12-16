//! Owner-local axum ingress for the native R3 expenses catch-all and preview.
//! Exact Host/Holding/Origin targets, bounded paths, Idempotency-Key, payload
//! envelope, status codes and headers are owned here. Owner SQL is in
//! `postgres`; cross-owner facts are injected as ports, never stubbed.

use super::application::{
    ExpenseAiPort, ExpenseCommandPort, ExpenseCrossPorts, ExpenseOptionsPort, ExpenseOwnerRead,
    ExpensePreviewPort, OwnerFuture,
};
use super::domain::{
    ExpenseActor, ExpensePath, ExpenseTarget, command_key_required, invalid, not_found,
    origin_forbidden, valid_id, valid_slug,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode,
    body::to_bytes,
    header,
    routing::{get, post},
    serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_BRANCH: HeaderName = HeaderName::from_static("x-erpx-context-branch");
const CONTEXT_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-context-department");
const CONTEXT_REVIEWER: HeaderName = HeaderName::from_static("x-erpx-context-expense-reviewer");
const CONTEXT_ACCOUNT_READ: HeaderName =
    HeaderName::from_static("x-erpx-context-expense-account-read");
const CONTEXT_PEOPLE_MANAGER: HeaderName = HeaderName::from_static("x-erpx-context-people-manager");
const CONTEXT_PAY: HeaderName = HeaderName::from_static("x-erpx-context-expense-pay");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");
const BODY_LIMIT: usize = 64 * 1024;

/// Everything the owner needs from other owners. Composition supplies real
/// implementations; the router fails closed when a target is not configured.
pub struct ExpensePorts {
    pub owner: Arc<dyn ExpenseOwnerRead>,
    pub options: Arc<dyn ExpenseOptionsPort>,
    pub preview: Arc<dyn ExpensePreviewPort>,
    pub commands: Arc<dyn ExpenseCommandPort>,
    pub ai: Arc<dyn ExpenseAiPort>,
    pub cross: Arc<ExpenseCrossPorts>,
}

struct AppState {
    targets: BTreeMap<(String, String), (String, Arc<ExpensePorts>)>,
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

fn bounded(mut response: Response) -> Response {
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

fn ok(code: StatusCode, data: Value) -> Response {
    bounded((code, Json(json!({"data": data}))).into_response())
}

fn unique(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
        .transpose()
}

fn required(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    let value = unique(headers, name)?
        .filter(|v| valid_id(v))
        .ok_or_else(invalid)?;
    Ok(value.to_owned())
}

fn optional(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    match unique(headers, name)? {
        Some(value) if !valid_id(value) => Err(invalid()),
        Some(value) => Ok(Some(value.to_owned())),
        None => Ok(None),
    }
}

fn actor(headers: &HeaderMap) -> Result<ExpenseActor, BusinessError> {
    Ok(ExpenseActor {
        company_id: required(headers, CONTEXT_COMPANY)?,
        user_id: required(headers, CONTEXT_USER)?,
        assignment_id: required(headers, CONTEXT_ASSIGNMENT)?,
        branch_id: optional(headers, CONTEXT_BRANCH)?,
        department_id: optional(headers, CONTEXT_DEPARTMENT)?,
        reviewer_read: matches!(unique(headers, CONTEXT_REVIEWER)?, Some("1" | "true")),
        account_read: matches!(unique(headers, CONTEXT_ACCOUNT_READ)?, Some("1" | "true")),
        can_manage_people: matches!(unique(headers, CONTEXT_PEOPLE_MANAGER)?, Some("1" | "true")),
        can_pay: matches!(unique(headers, CONTEXT_PAY)?, Some("1" | "true")),
    })
}

/// The exact request Host for the sealed-authority command path
/// (same parse `target` performs; the command port receives it with
/// the headers so composition never re-derives it from the URI).
fn host_of(headers: &HeaderMap) -> Result<String, BusinessError> {
    unique(headers, header::HOST)?
        .filter(|v| !v.is_empty() && v.len() <= 253)
        .map(str::to_owned)
        .ok_or_else(not_found)
}

fn target<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
    check_origin: bool,
) -> Result<&'a Arc<ExpensePorts>, BusinessError> {
    let host = unique(headers, header::HOST)?
        .filter(|v| !v.is_empty() && v.len() <= 253)
        .ok_or_else(not_found)?;
    let (origin, ports) = state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(not_found)?;
    if check_origin && unique(headers, header::ORIGIN)?.is_some_and(|value| value != origin) {
        return Err(origin_forbidden());
    }
    Ok(ports)
}

fn key(headers: &HeaderMap) -> Result<String, BusinessError> {
    let value = unique(headers, KEY_HEADER)?
        .filter(|v| !v.is_empty() && v.len() <= 200 && valid_id(v))
        .ok_or_else(command_key_required)?;
    Ok(value.to_owned())
}

async fn body(request: Request) -> Result<Value, BusinessError> {
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| invalid())?;
    serde_json::from_slice(&bytes).map_err(|_| invalid())
}

/// Catch-all subpaths are derived from the URI so the axum handler needs only
/// the `Request` extractor; path segments are never trusted as identifiers.
fn catch_all(request: &Request) -> (&str, &str) {
    let rest = request
        .uri()
        .path()
        .strip_prefix("/api/v1/holdings/")
        .unwrap_or("");
    let (slug, tail) = rest.split_once('/').unwrap_or((rest, ""));
    let sub = tail
        .strip_prefix("expenses")
        .unwrap_or("")
        .trim_start_matches('/');
    (slug, sub)
}

fn segments(path: &str) -> Result<Vec<String>, BusinessError> {
    let parts = path
        .split('/')
        .filter(|part| !part.is_empty())
        .map(|part| part.to_owned())
        .collect::<Vec<_>>();
    if parts.len() > super::domain::MAX_PATH_SEGMENTS
        || parts.iter().any(|p| !super::domain::valid_segment(p))
    {
        return Err(invalid());
    }
    Ok(parts)
}

fn configure(
    entries: impl IntoIterator<Item = (ExpenseTarget, Arc<ExpensePorts>)>,
) -> Result<BTreeMap<(String, String), (String, Arc<ExpensePorts>)>, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, ports) in entries {
        if target.host.is_empty()
            || target.host.len() > 253
            || !valid_slug(&target.holding_slug)
            || target.origin.is_empty()
            || target.origin.len() > 512
            || configured
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    (target.origin.clone(), ports),
                )
                .is_some()
        {
            return Err(BusinessError::invalid(
                "PEOPLE_PAYROLL_EXPENSES_CONFIG_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    if configured.is_empty() {
        return Err(BusinessError::invalid(
            "PEOPLE_PAYROLL_EXPENSES_CONFIG_INVALID",
            "Use exact distinct registered Holding targets.",
        ));
    }
    Ok(configured)
}

fn finish(targets: BTreeMap<(String, String), (String, Arc<ExpensePorts>)>) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/expenses/preview",
            post(preview),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/expenses",
            get(root_get).post(root_post),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/expenses/{*path}",
            get(path_get).post(path_post),
        )
        .with_state(Arc::new(AppState { targets }))
}

/// Router for the lead to mount on the private native People Payroll axum
/// service. Composition supplies a `PgExpenseOwnerRead` in `ExpensePorts`.
pub fn router(targets: Vec<(ExpenseTarget, Arc<ExpensePorts>)>) -> Result<Router, BusinessError> {
    Ok(finish(configure(targets)?))
}

/// Same constructor name used by the other native R3 owner slices; the owner
/// reader and every cross-owner port travel in one `ExpensePorts` bundle.
pub fn router_with_ports(
    targets: Vec<(ExpenseTarget, Arc<ExpensePorts>)>,
) -> Result<Router, BusinessError> {
    router(targets)
}

async fn root_get(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let ports = target(&state, &headers, &slug, false)?;
        let who = actor(&headers)?;
        let expenses = ports.owner.list(&who, &ports.cross).await?;
        let options = ports.options.options(&who).await?;
        Ok::<_, BusinessError>(json!({"expenses": expenses, "options": options}))
    }
    .await;
    match result {
        Ok(data) => ok(StatusCode::OK, data),
        Err(error) => error_response(error),
    }
}

async fn root_post(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let ports = target(&state, &headers, &slug, true)?;
        let who = actor(&headers)?;
        let key = key(&headers)?;
        let host = host_of(&headers)?;
        let payload = body(request).await?;
        let path = ExpensePath::Root;
        let data = ports
            .commands
            .execute(&host, &headers, &who, &path, &payload, &key)
            .await?;
        Ok::<_, BusinessError>(data)
    }
    .await;
    match result {
        Ok(data) => ok(StatusCode::CREATED, data),
        Err(error) => error_response(error),
    }
}

async fn path_get(State(state): State<Arc<AppState>>, request: Request) -> Response {
    let headers = request.headers().clone();
    let (slug, sub) = {
        let (slug, sub) = catch_all(&request);
        (slug.to_owned(), sub.to_owned())
    };
    let result = async move {
        let ports = target(&state, &headers, &slug, false)?;
        let who = actor(&headers)?;
        let parsed = ExpensePath::parse(&segments(&sub)?)?;
        match parsed {
            ExpensePath::Root => Err(not_found()),
            ExpensePath::Detail(id) => {
                Ok(ports.owner.detail_bundle(&who, &id, &ports.cross).await?)
            }
            ExpensePath::AiStatus(id) => {
                let payment = payment_query(request.uri().query())?;
                Ok(ports.ai.status(&who, &id, payment.as_deref()).await?)
            }
            _ => Err(not_found()),
        }
    }
    .await;
    match result {
        Ok(data) => ok(StatusCode::OK, data),
        Err(error) => error_response(error),
    }
}

async fn path_post(State(state): State<Arc<AppState>>, request: Request) -> Response {
    let headers = request.headers().clone();
    let (slug, sub) = {
        let (slug, sub) = catch_all(&request);
        (slug.to_owned(), sub.to_owned())
    };
    let result = async move {
        let ports = target(&state, &headers, &slug, true)?;
        let who = actor(&headers)?;
        let key = key(&headers)?;
        let parsed = ExpensePath::from_post(&segments(&sub)?)?;
        if parsed == ExpensePath::Root {
            return Err(not_found());
        }
        let host = host_of(&headers)?;
        let payload = body(request).await?;
        let data = if let ExpensePath::RequestAi(id) = &parsed {
            ports.ai.request(&who, id, &payload, &key).await?
        } else {
            ports
                .commands
                .execute(&host, &headers, &who, &parsed, &payload, &key)
                .await?
        };
        Ok::<_, BusinessError>(data)
    }
    .await;
    match result {
        Ok(data) => ok(StatusCode::OK, data),
        Err(error) => error_response(error),
    }
}

async fn preview(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let ports = target(&state, &headers, &slug, true)?;
        let who = actor(&headers)?;
        let payload = body(request).await?;
        let id = payload.get("id").and_then(Value::as_str);
        ports.preview.preview(&who, &payload, id).await
    }
    .await;
    match result {
        Ok(data) => ok(StatusCode::OK, data),
        Err(error) => error_response(error),
    }
}

/// The retired route read only `payment` from the AI query string.
fn payment_query(query: Option<&str>) -> Result<Option<String>, BusinessError> {
    let mut found = None;
    for pair in query.unwrap_or("").split('&').filter(|p| !p.is_empty()) {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        if name != "payment" || found.replace(value.to_owned()).is_some() {
            return Err(invalid());
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::super::application::{
        ExpenseAiAllowedPort, ExpenseApprovalPort, ExpenseAttachmentsPort, ExpenseDepartmentPort,
        ExpenseHeartbeatPort, ExpensePayersPort, ExpensePreviewRoutePort, ExpenseProviderPort,
        ExpensePurchasePort, StaffFacts,
    };
    use super::super::domain::Decision;
    use super::*;

    fn row() -> Value {
        json!({"id": "e-1", "status": "draft", "claimant_user_id": "u-1", "created_by": "u-1"})
    }

    struct OwnerProbe;
    impl ExpenseOwnerRead for OwnerProbe {
        fn list<'a>(
            &'a self,
            _: &'a ExpenseActor,
            _: &'a ExpenseCrossPorts,
        ) -> OwnerFuture<'a, Vec<Value>> {
            Box::pin(async { Ok(vec![row()]) })
        }
        fn detail<'a>(
            &'a self,
            _: &'a ExpenseActor,
            id: &'a str,
            _: &'a ExpenseCrossPorts,
        ) -> OwnerFuture<'a, Value> {
            let mut value = row();
            value["id"] = json!(id);
            Box::pin(async move { Ok(value) })
        }
        fn detail_bundle<'a>(
            &'a self,
            _: &'a ExpenseActor,
            id: &'a str,
            _: &'a ExpenseCrossPorts,
        ) -> OwnerFuture<'a, Value> {
            let mut expense = row();
            expense["id"] = json!(id);
            Box::pin(async move {
                Ok(json!({
                    "paymentDrafts": [], "paymentAttachments": [], "approval": {},
                    "permittedActions": ["save"], "expense": expense,
                    "attachments": [], "history": [], "payments": [], "decisions": [],
                }))
            })
        }
    }

    struct ApprovalProbe;
    impl ExpenseApprovalPort for ApprovalProbe {
        fn view<'a>(&'a self, _: &'a ExpenseActor, _: &'a str) -> OwnerFuture<'a, Value> {
            Box::pin(async { Ok(json!({"canDecide": false})) })
        }
        fn flow<'a>(&'a self, _: &'a ExpenseActor, _: &'a str) -> OwnerFuture<'a, Value> {
            Box::pin(async { Ok(json!({"canAct": false})) })
        }
    }
    struct PayersProbe;
    impl ExpensePayersPort for PayersProbe {
        fn payers<'a>(&'a self, _: &'a ExpenseActor, _: &'a Value) -> OwnerFuture<'a, Vec<String>> {
            Box::pin(async { Ok(vec![]) })
        }
    }
    struct PurchaseProbe;
    impl ExpensePurchasePort for PurchaseProbe {
        fn access<'a>(&'a self, _: &'a ExpenseActor) -> OwnerFuture<'a, Option<(bool, bool)>> {
            Box::pin(async { Ok(None) })
        }
    }
    struct DepartmentProbe;
    impl ExpenseDepartmentPort for DepartmentProbe {
        fn blocked_reason<'a>(
            &'a self,
            _: &'a ExpenseActor,
            _: &'a Value,
        ) -> OwnerFuture<'a, Option<String>> {
            Box::pin(async { Ok(None) })
        }
    }
    struct StaffProbe;
    impl super::super::application::ExpenseStaffPort for StaffProbe {
        fn facts<'a>(&'a self, _: &'a ExpenseActor, _: &'a str) -> OwnerFuture<'a, StaffFacts> {
            Box::pin(async { Ok(StaffFacts::default()) })
        }
    }
    struct RouteProbe;
    impl ExpensePreviewRoutePort for RouteProbe {
        fn route<'a>(
            &'a self,
            _: &'a ExpenseActor,
            _: &'a str,
            _: &'a [String],
            _: &'a str,
        ) -> OwnerFuture<'a, Value> {
            Box::pin(async { Ok(json!({"ok": true})) })
        }
    }
    struct ProviderProbe;
    impl ExpenseProviderPort for ProviderProbe {
        fn configuration<'a>(
            &'a self,
            _: &'a ExpenseActor,
        ) -> OwnerFuture<'a, (Option<String>, Option<String>)> {
            Box::pin(async { Ok((None, Some("AI is unavailable. Continue manually.".into()))) })
        }
    }
    struct HeartbeatProbe;
    impl ExpenseHeartbeatPort for HeartbeatProbe {
        fn ready<'a>(&'a self, _: &'a ExpenseActor) -> OwnerFuture<'a, bool> {
            Box::pin(async { Ok(false) })
        }
    }
    struct AiAllowedProbe;
    impl ExpenseAiAllowedPort for AiAllowedProbe {
        fn allowed<'a>(
            &'a self,
            _: &'a ExpenseActor,
            _: &'a Value,
            _: Option<&'a str>,
        ) -> OwnerFuture<'a, bool> {
            Box::pin(async { Ok(false) })
        }
    }
    struct AttachmentsProbe;
    impl ExpenseAttachmentsPort for AttachmentsProbe {
        fn flags<'a>(&'a self, _: &'a ExpenseActor) -> OwnerFuture<'a, (bool, bool)> {
            Box::pin(async { Ok((false, false)) })
        }
    }

    macro_rules! probe {
        ($name:ident: $port:ident :: fn $method:ident<'a>($($arg:tt)*)) => {
            struct $name;
            impl $port for $name {
                fn $method<'a>($($arg)*) -> OwnerFuture<'a, Value> {
                    Box::pin(async { Ok(json!({"ok": true})) })
                }
            }
        };
    }

    probe!(OptionsProbe: ExpenseOptionsPort::fn options<'a>(&'a self, _: &'a ExpenseActor));
    probe!(PreviewProbe: ExpensePreviewPort::fn preview<'a>(&'a self, _: &'a ExpenseActor, _: &'a Value, _: Option<&'a str>));
    probe!(CommandProbe: ExpenseCommandPort::fn execute<'a>(&'a self, _: &'a str, _: &'a HeaderMap, _: &'a ExpenseActor, _: &'a ExpensePath, _: &'a Value, _: &'a str));
    struct AiProbe;
    impl ExpenseAiPort for AiProbe {
        fn status<'a>(
            &'a self,
            _: &'a ExpenseActor,
            _: &'a str,
            _: Option<&'a str>,
        ) -> OwnerFuture<'a, Value> {
            Box::pin(async { Ok(json!({"ok": true})) })
        }
        fn request<'a>(
            &'a self,
            _: &'a ExpenseActor,
            _: &'a str,
            _: &'a Value,
            _: &'a str,
        ) -> OwnerFuture<'a, Value> {
            Box::pin(async { Ok(json!({"ok": true})) })
        }
    }

    struct RecordingCommands {
        seen: Arc<std::sync::Mutex<Vec<String>>>,
    }
    impl ExpenseCommandPort for RecordingCommands {
        fn execute<'a>(
            &'a self,
            _: &'a str,
            _: &'a HeaderMap,
            _: &'a ExpenseActor,
            path: &'a ExpensePath,
            body: &'a Value,
            key: &'a str,
        ) -> OwnerFuture<'a, Value> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("{path:?}|{key}|{body}"));
            Box::pin(async { Ok(json!({"ok": true})) })
        }
    }
    struct RecordingPreview {
        seen: Arc<std::sync::Mutex<Vec<Option<String>>>>,
    }
    impl ExpensePreviewPort for RecordingPreview {
        fn preview<'a>(
            &'a self,
            _: &'a ExpenseActor,
            _: &'a Value,
            current_id: Option<&'a str>,
        ) -> OwnerFuture<'a, Value> {
            self.seen
                .lock()
                .unwrap()
                .push(current_id.map(str::to_owned));
            Box::pin(async { Ok(json!({"ok": true})) })
        }
    }

    fn recording_ports(
        commands: Arc<std::sync::Mutex<Vec<String>>>,
        preview: Arc<std::sync::Mutex<Vec<Option<String>>>>,
    ) -> Arc<ExpensePorts> {
        Arc::new(ExpensePorts {
            owner: Arc::new(OwnerProbe),
            options: Arc::new(OptionsProbe),
            preview: Arc::new(RecordingPreview { seen: preview }),
            commands: Arc::new(RecordingCommands { seen: commands }),
            ai: Arc::new(AiProbe),
            cross: Arc::new(ExpenseCrossPorts {
                approval: Arc::new(ApprovalProbe),
                payers: Arc::new(PayersProbe),
                purchase: Arc::new(PurchaseProbe),
                department: Arc::new(DepartmentProbe),
                staff: Arc::new(StaffProbe),
                route: Arc::new(RouteProbe),
                provider: Arc::new(ProviderProbe),
                heartbeat: Arc::new(HeartbeatProbe),
                ai_allowed: Arc::new(AiAllowedProbe),
                attachments: Arc::new(AttachmentsProbe),
            }),
        })
    }

    fn ports() -> Arc<ExpensePorts> {
        Arc::new(ExpensePorts {
            owner: Arc::new(OwnerProbe),
            options: Arc::new(OptionsProbe),
            preview: Arc::new(PreviewProbe),
            commands: Arc::new(CommandProbe),
            ai: Arc::new(AiProbe),
            cross: Arc::new(ExpenseCrossPorts {
                approval: Arc::new(ApprovalProbe),
                payers: Arc::new(PayersProbe),
                purchase: Arc::new(PurchaseProbe),
                department: Arc::new(DepartmentProbe),
                staff: Arc::new(StaffProbe),
                route: Arc::new(RouteProbe),
                provider: Arc::new(ProviderProbe),
                heartbeat: Arc::new(HeartbeatProbe),
                ai_allowed: Arc::new(AiAllowedProbe),
                attachments: Arc::new(AttachmentsProbe),
            }),
        })
    }

    fn target() -> ExpenseTarget {
        ExpenseTarget {
            host: "acme.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.test".into(),
        }
    }

    fn test_router() -> Router {
        router_with_ports(vec![(target(), ports())]).unwrap()
    }

    #[test]
    fn targets_must_be_exact_and_distinct() {
        assert!(router_with_ports(vec![(target(), ports())]).is_ok());
        assert!(router_with_ports(vec![(target(), ports()), (target(), ports())]).is_err());
        assert!(router_with_ports(vec![]).is_err());
    }

    #[test]
    fn envelopes_and_paths_are_stable() {
        let data = ok(StatusCode::CREATED, json!({"id":"e-1"}));
        assert_eq!(data.status(), StatusCode::CREATED);
        assert_eq!(data.headers()[header::CACHE_CONTROL], "private, no-store");
        assert_eq!(
            ExpensePath::parse(&["e-1".to_owned(), "approve".to_owned()]).unwrap(),
            ExpensePath::Decision("e-1".into(), Decision::Approve)
        );
        assert!(ExpensePath::parse(&["e-1".to_owned(), "nope".to_owned()]).is_err());
        assert_eq!(
            payment_query(Some("payment=p-1")).unwrap(),
            Some("p-1".into())
        );
        assert!(payment_query(Some("payment=a&payment=b")).is_err());
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, String, serde_json::Value) {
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
            .and_then(|v| v.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        (
            status,
            text,
            serde_json::from_str(&body).unwrap_or(Value::Null),
        )
    }

    #[tokio::test]
    async fn router_serves_every_route_shape() {
        let router = test_router();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let headers = "Host: acme.test\r\nOrigin: https://acme.test\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-user: u-1\r\nx-erpx-context-assignment: a-1\r\n";
        let req = |method: &str, path: &str, extra: &str, body: &str| {
            format!(
                "{method} {path} HTTP/1.1\r\n{headers}{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
        };

        let (code, text, body) =
            http(addr, req("GET", "/api/v1/holdings/acme/expenses", "", "")).await;
        assert_eq!(code, 200);
        assert!(
            text.to_ascii_lowercase()
                .contains("cache-control: private, no-store")
        );
        assert_eq!(body["data"]["expenses"][0]["id"], json!("e-1"));
        assert_eq!(body["data"]["options"]["ok"], json!(true));

        let (code, _, body) = http(
            addr,
            req("GET", "/api/v1/holdings/acme/expenses/e-2", "", ""),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["expense"]["id"], json!("e-2"));
        assert_eq!(body["data"]["permittedActions"], json!(["save"]));

        let (code, _, body) = http(
            addr,
            req(
                "GET",
                "/api/v1/holdings/acme/expenses/e-2/ai?payment=p-1",
                "",
                "",
            ),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["ok"], json!(true));

        let (code, _, body) = http(
            addr,
            req("GET", "/api/v1/holdings/acme/expenses/e-2/unknown", "", ""),
        )
        .await;
        assert_eq!(code, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");

        let (code, _, body) = http(
            addr,
            req("POST", "/api/v1/holdings/acme/expenses", "", "{}"),
        )
        .await;
        assert_eq!(code, 422);
        assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");

        let (code, _, body) = http(
            addr,
            req(
                "POST",
                "/api/v1/holdings/acme/expenses",
                "Idempotency-Key: k-1\r\n",
                "{}",
            ),
        )
        .await;
        assert_eq!(code, 201);
        assert_eq!(body["data"]["ok"], json!(true));

        let (code, _, _) = http(
            addr,
            req(
                "POST",
                "/api/v1/holdings/acme/expenses/e-1/approve",
                "Idempotency-Key: k-1\r\n",
                "{}",
            ),
        )
        .await;
        assert_eq!(code, 200);

        let (code, _, body) = http(
            addr,
            req("POST", "/api/v1/holdings/acme/expenses/preview", "", "{}"),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["ok"], json!(true));

        server.abort();
    }

    #[tokio::test]
    async fn origin_is_checked_on_writes() {
        let router = test_router();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let raw = "POST /api/v1/holdings/acme/expenses/preview HTTP/1.1\r\nHost: acme.test\r\nOrigin: https://evil.test\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-user: u-1\r\nx-erpx-context-assignment: a-1\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}";
        let (code, _, body) = http(addr, raw.to_owned()).await;
        assert_eq!(code, 403);
        assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
        server.abort();
    }

    /// The retained TypeScript catch-all exported POST only and dispatched
    /// exactly four actions; the preview route is a separate POST with no
    /// Idempotency-Key. Pin the native dispatch for those five shapes.
    #[tokio::test]
    async fn ts_catch_all_arms_dispatch_and_preview_needs_no_key() {
        let commands_seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let preview_seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let router = router_with_ports(vec![(
            target(),
            recording_ports(commands_seen.clone(), preview_seen.clone()),
        )])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let headers = "Host: acme.test\r\nOrigin: https://acme.test\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-user: u-1\r\nx-erpx-context-assignment: a-1\r\n";
        let req = |method: &str, path: &str, extra: &str, body: &str| {
            format!(
                "{method} {path} HTTP/1.1\r\n{headers}{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
        };
        let key = "Idempotency-Key: k-1\r\n";

        for (path, body) in [
            (
                "/api/v1/holdings/acme/expenses/e-1/reverse",
                "{\"expectedVersion\":2,\"periodId\":\"per-1\",\"entryDate\":\"2026-01-02\",\"reason\":\"Duplicate posting\"}",
            ),
            (
                "/api/v1/holdings/acme/expenses/e-1/post",
                "{\"expectedVersion\":2,\"periodId\":\"per-1\",\"entryDate\":\"2026-01-02\"}",
            ),
            (
                "/api/v1/holdings/acme/expenses/e-1/attachments/a-1/revoke",
                "{\"expectedVersion\":2}",
            ),
            (
                "/api/v1/holdings/acme/expenses/e-1/payments/p-1/attachments/a-1/revoke",
                "{\"expectedVersion\":2}",
            ),
        ] {
            let (code, _, _) = http(addr, req("POST", path, key, body)).await;
            assert_eq!(code, 200, "POST {path}");
        }
        let seen = commands_seen.lock().unwrap();
        assert_eq!(seen.len(), 4, "{seen:?}");
        assert!(seen[0].starts_with("Reverse(\"e-1\")|k-1|"), "{}", seen[0]);
        assert!(seen[1].starts_with("Post(\"e-1\")|k-1|"), "{}", seen[1]);
        assert!(
            seen[2].starts_with("AttachmentRevoke(\"e-1\", \"a-1\")|k-1|"),
            "{}",
            seen[2]
        );
        // The 6-segment payment-slip revoke must not collapse into the
        // 4-segment claim receipt revoke (the TS route checks it first).
        assert!(
            seen[3].starts_with("PaymentSlipRevoke(\"e-1\", \"p-1\", \"a-1\")|k-1|"),
            "{}",
            seen[3]
        );
        drop(seen);

        // Missing Idempotency-Key fails before dispatch, as the TS route did.
        let (code, _, body) = http(
            addr,
            req(
                "POST",
                "/api/v1/holdings/acme/expenses/e-1/reverse",
                "",
                "{}",
            ),
        )
        .await;
        assert_eq!(code, 422);
        assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");
        assert_eq!(commands_seen.lock().unwrap().len(), 4);

        // Unknown actions stay 404, never a fall-through command.
        let (code, _, body) = http(
            addr,
            req("POST", "/api/v1/holdings/acme/expenses/e-1/nope", key, "{}"),
        )
        .await;
        assert_eq!(code, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
        assert_eq!(commands_seen.lock().unwrap().len(), 4);

        // Preview: no Idempotency-Key, string body id forwarded as the
        // current-claim selector, non-JSON rejected before the port.
        let (code, _, _) = http(
            addr,
            req(
                "POST",
                "/api/v1/holdings/acme/expenses/preview",
                "",
                "{\"id\":\"e-9\",\"personId\":\"p-1\"}",
            ),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(*preview_seen.lock().unwrap(), vec![Some("e-9".to_owned())]);

        let (code, _, _) = http(
            addr,
            req(
                "POST",
                "/api/v1/holdings/acme/expenses/preview",
                "",
                "not-json",
            ),
        )
        .await;
        assert_eq!(code, 422);
        assert_eq!(preview_seen.lock().unwrap().len(), 1);

        server.abort();
    }

    struct RecordingAi {
        seen: Arc<std::sync::Mutex<Vec<String>>>,
    }
    impl ExpenseAiPort for RecordingAi {
        fn status<'a>(
            &'a self,
            _: &'a ExpenseActor,
            id: &'a str,
            payment: Option<&'a str>,
        ) -> OwnerFuture<'a, Value> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("status|{id}|{}", payment.unwrap_or("-")));
            Box::pin(async { Ok(json!({"ok": true})) })
        }
        fn request<'a>(
            &'a self,
            _: &'a ExpenseActor,
            id: &'a str,
            body: &'a Value,
            key: &'a str,
        ) -> OwnerFuture<'a, Value> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("request|{id}|{key}|{body}"));
            Box::pin(async { Ok(json!({"ok": true})) })
        }
    }

    fn wave2_ports(
        commands: Arc<std::sync::Mutex<Vec<String>>>,
        ai: Arc<std::sync::Mutex<Vec<String>>>,
    ) -> Arc<ExpensePorts> {
        Arc::new(ExpensePorts {
            owner: Arc::new(OwnerProbe),
            options: Arc::new(OptionsProbe),
            preview: Arc::new(PreviewProbe),
            commands: Arc::new(RecordingCommands { seen: commands }),
            ai: Arc::new(RecordingAi { seen: ai }),
            cross: Arc::new(ExpenseCrossPorts {
                approval: Arc::new(ApprovalProbe),
                payers: Arc::new(PayersProbe),
                purchase: Arc::new(PurchaseProbe),
                department: Arc::new(DepartmentProbe),
                staff: Arc::new(StaffProbe),
                route: Arc::new(RouteProbe),
                provider: Arc::new(ProviderProbe),
                heartbeat: Arc::new(HeartbeatProbe),
                ai_allowed: Arc::new(AiAllowedProbe),
                attachments: Arc::new(AttachmentsProbe),
            }),
        })
    }

    async fn wave2_server(
        ports: Arc<ExpensePorts>,
    ) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let router = router_with_ports(vec![(target(), ports)]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        (addr, server)
    }

    /// Wave 2: the remaining gateway-pinned POST arms (root create, draft
    /// save on `{id}`, submit, accounting, payment save/cancel/confirm and
    /// the three decisions) dispatch to the command port with the exact
    /// `ExpensePath`, key and body. Wave 1 pinned the four retained-TS arms.
    #[tokio::test]
    async fn remaining_post_arms_dispatch_exactly() {
        let commands_seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let ai_seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let (addr, server) =
            wave2_server(wave2_ports(commands_seen.clone(), ai_seen.clone())).await;
        let headers = "Host: acme.test\r\nOrigin: https://acme.test\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-user: u-1\r\nx-erpx-context-assignment: a-1\r\n";
        let req = |method: &str, path: &str, extra: &str, body: &str| {
            format!(
                "{method} {path} HTTP/1.1\r\n{headers}{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
        };
        let key = "Idempotency-Key: k-2\r\n";

        for (path, body, expected_code) in [
            (
                "/api/v1/holdings/acme/expenses",
                "{\"personId\":\"p-1\"}",
                201,
            ),
            (
                "/api/v1/holdings/acme/expenses/e-1",
                "{\"expectedVersion\":2}",
                200,
            ),
            (
                "/api/v1/holdings/acme/expenses/e-1/submit",
                "{\"expectedVersion\":2}",
                200,
            ),
            (
                "/api/v1/holdings/acme/expenses/e-1/accounting",
                "{\"expectedVersion\":2}",
                200,
            ),
            (
                "/api/v1/holdings/acme/expenses/e-1/payments",
                "{\"amount\":10}",
                200,
            ),
            (
                "/api/v1/holdings/acme/expenses/e-1/payments/p-1",
                "{\"expectedVersion\":2}",
                200,
            ),
            (
                "/api/v1/holdings/acme/expenses/e-1/payments/p-1/cancel",
                "{\"expectedVersion\":2}",
                200,
            ),
            (
                "/api/v1/holdings/acme/expenses/e-1/payments/p-1/confirm",
                "{\"expectedVersion\":2}",
                200,
            ),
            (
                "/api/v1/holdings/acme/expenses/e-1/approve",
                "{\"expectedVersion\":2}",
                200,
            ),
            (
                "/api/v1/holdings/acme/expenses/e-1/reject",
                "{\"expectedVersion\":2,\"reason\":\"No receipt\"}",
                200,
            ),
            (
                "/api/v1/holdings/acme/expenses/e-1/cancel",
                "{\"expectedVersion\":2}",
                200,
            ),
        ] {
            let (code, _, _) = http(addr, req("POST", path, key, body)).await;
            assert_eq!(code, expected_code, "POST {path}");
        }
        let seen = commands_seen.lock().unwrap();
        let prefixes = [
            "Root|k-2|",
            "Detail(\"e-1\")|k-2|",
            "Submit(\"e-1\")|k-2|",
            "Accounting(\"e-1\")|k-2|",
            "Payments(\"e-1\")|k-2|",
            "PaymentSave(\"e-1\", \"p-1\")|k-2|",
            "PaymentCancel(\"e-1\", \"p-1\")|k-2|",
            "PaymentConfirm(\"e-1\", \"p-1\")|k-2|",
            "Decision(\"e-1\", Approve)|k-2|",
            "Decision(\"e-1\", Reject)|k-2|",
            "Decision(\"e-1\", Cancel)|k-2|",
        ];
        assert_eq!(seen.len(), prefixes.len(), "{seen:?}");
        for (entry, prefix) in seen.iter().zip(prefixes) {
            assert!(entry.starts_with(prefix), "{prefix} vs {entry}");
        }
        assert!(seen[0].contains("\"personId\":\"p-1\""), "{}", seen[0]);
        assert!(seen[9].contains("\"reason\":\"No receipt\""), "{}", seen[9]);
        drop(seen);
        assert!(ai_seen.lock().unwrap().is_empty());

        server.abort();
    }

    /// Wave 2: POST `{id}/ai` is the AI request port, never a command; GET
    /// on the same path is the status read. POST-only arms stay 404 on GET.
    #[tokio::test]
    async fn ai_request_routes_to_ai_port_and_get_fences() {
        let commands_seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let ai_seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let (addr, server) =
            wave2_server(wave2_ports(commands_seen.clone(), ai_seen.clone())).await;
        let headers = "Host: acme.test\r\nOrigin: https://acme.test\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-user: u-1\r\nx-erpx-context-assignment: a-1\r\n";
        let req = |method: &str, path: &str, extra: &str, body: &str| {
            format!(
                "{method} {path} HTTP/1.1\r\n{headers}{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
        };
        let key = "Idempotency-Key: k-3\r\n";

        // Missing key fails before the AI port, as for every command.
        let (code, _, body) = http(
            addr,
            req("POST", "/api/v1/holdings/acme/expenses/e-1/ai", "", "{}"),
        )
        .await;
        assert_eq!(code, 422);
        assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");
        assert!(ai_seen.lock().unwrap().is_empty());
        assert!(commands_seen.lock().unwrap().is_empty());

        // With a key the request reaches only the AI port.
        let (code, _, _) = http(
            addr,
            req(
                "POST",
                "/api/v1/holdings/acme/expenses/e-1/ai",
                key,
                "{\"expectedVersion\":2}",
            ),
        )
        .await;
        assert_eq!(code, 200);
        {
            let seen = ai_seen.lock().unwrap();
            assert_eq!(seen.len(), 1, "{seen:?}");
            assert!(
                seen[0].starts_with("request|e-1|k-3|{\"expectedVersion\":2}"),
                "{}",
                seen[0]
            );
        }
        assert!(commands_seen.lock().unwrap().is_empty());

        // GET status forwards the single payment selector.
        let (code, _, _) = http(
            addr,
            req(
                "GET",
                "/api/v1/holdings/acme/expenses/e-1/ai?payment=p-1",
                "",
                "",
            ),
        )
        .await;
        assert_eq!(code, 200);
        {
            let seen = ai_seen.lock().unwrap();
            assert_eq!(seen.len(), 2, "{seen:?}");
            assert_eq!(seen[1], "status|e-1|p-1");
        }

        // Duplicate payment selectors are invalid before the port.
        let (code, _, body) = http(
            addr,
            req(
                "GET",
                "/api/v1/holdings/acme/expenses/e-1/ai?payment=a&payment=b",
                "",
                "",
            ),
        )
        .await;
        assert_eq!(code, 422);
        assert_eq!(
            body["error"]["code"],
            "PEOPLE_PAYROLL_EXPENSES_REQUEST_INVALID"
        );
        assert_eq!(ai_seen.lock().unwrap().len(), 2);

        // POST-only arms stay 404 on GET, never a command fall-through.
        for path in [
            "/api/v1/holdings/acme/expenses/e-1/submit",
            "/api/v1/holdings/acme/expenses/e-1/payments",
            "/api/v1/holdings/acme/expenses/e-1/payments/p-1/confirm",
            "/api/v1/holdings/acme/expenses/e-1/approve",
        ] {
            let (code, _, body) = http(addr, req("GET", path, "", "")).await;
            assert_eq!(code, 404, "GET {path}");
            assert_eq!(body["error"]["code"], "NOT_FOUND");
        }
        assert!(commands_seen.lock().unwrap().is_empty());

        server.abort();
    }
}
