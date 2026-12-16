//! Owner-local axum ingress for `GET|POST .../leave/admin`. Origin,
//! `Idempotency-Key`, the full `leaveAdminSchema` gate, the
//! `{data: ...}` envelope and status codes mirror the retained Next
//! route (POST answers `201`); the six administration reads and the
//! `administerLeave` command run with SQLx in `postgres`.
//! `leave.policy.manage` is checked from the context permissions
//! header, as the route's `requireCompanyAuthority` did server-side.

use super::application::{LeaveAdminCommandPort, LeaveAdminFuture, LeaveAdminRead};
use super::domain::{
    LeaveAdminActor, LeaveAdminTarget, MAX_BODY, company_authority_required, configuration_invalid,
    forbidden, invalid, not_found, origin_forbidden, parse_admin_input, unavailable, valid_id,
    valid_origin, valid_slug,
};
use super::postgres::PgLeaveAdminRead;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

/// Everything the owner needs to serve leave administration. Composition
/// injects the Pg reader and the retained command engine.
pub struct LeaveAdminPorts {
    pub read: Arc<dyn LeaveAdminRead>,
    pub command: Arc<dyn LeaveAdminCommandPort>,
}

impl LeaveAdminPorts {
    pub fn with_pg(pool: DatabasePool, command: Arc<dyn LeaveAdminCommandPort>) -> Arc<Self> {
        Arc::new(Self {
            read: Arc::new(PgLeaveAdminRead::new(pool)),
            command,
        })
    }
}

struct AppState {
    targets: BTreeMap<(String, String), (LeaveAdminTarget, Arc<LeaveAdminPorts>)>,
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

fn unique(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid("VALIDATION_FAILED", "Duplicate header."));
    }
    first
        .map(|value| {
            value
                .to_str()
                .map_err(|_| invalid("VALIDATION_FAILED", "Invalid header."))
        })
        .transpose()
}

fn required(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    let value = unique(headers, name)?
        .filter(|v| valid_id(v))
        .ok_or_else(|| invalid("VALIDATION_FAILED", "Missing context header."))?;
    Ok(value.to_owned())
}

fn actor(headers: &HeaderMap) -> Result<LeaveAdminActor, BusinessError> {
    let permissions = unique(headers, CONTEXT_PERMISSIONS)?
        .map(|raw| {
            raw.split(',')
                .map(|p| p.trim().to_owned())
                .filter(|p| !p.is_empty())
                .collect()
        })
        .unwrap_or_default();
    Ok(LeaveAdminActor {
        company_id: required(headers, CONTEXT_COMPANY)?,
        user_id: required(headers, CONTEXT_USER)?,
        assignment_id: required(headers, CONTEXT_ASSIGNMENT)?,
        permissions,
    })
}

fn configure(
    entries: impl IntoIterator<Item = (LeaveAdminTarget, Arc<LeaveAdminPorts>)>,
) -> Result<BTreeMap<(String, String), (LeaveAdminTarget, Arc<LeaveAdminPorts>)>, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, ports) in entries {
        if target.host.is_empty()
            || target.host.len() > 253
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || configured
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    (target, ports),
                )
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(configured)
}

fn finish(targets: BTreeMap<(String, String), (LeaveAdminTarget, Arc<LeaveAdminPorts>)>) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/leave/admin",
            get(data).post(command),
        )
        .with_state(Arc::new(AppState { targets }))
}

/// Router for the lead to mount on the private native People Payroll axum
/// service. Each target carries its reader and command ports.
pub fn router(
    targets: Vec<(LeaveAdminTarget, Arc<LeaveAdminPorts>)>,
) -> Result<Router, BusinessError> {
    Ok(finish(configure(targets)?))
}

/// Reader-injection path used by owner-local contract tests.
pub fn router_with_ports(
    targets: Vec<(LeaveAdminTarget, Arc<LeaveAdminPorts>)>,
) -> Result<Router, BusinessError> {
    router(targets)
}

fn ports_for<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a (LeaveAdminTarget, Arc<LeaveAdminPorts>), BusinessError> {
    let host = unique(headers, header::HOST)?
        .filter(|host| !host.is_empty() && host.len() <= 253)
        .ok_or_else(not_found)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(not_found)
}

fn ok(code: StatusCode, data: Value) -> Response {
    let mut response = (code, Json(json!({"data": data}))).into_response();
    for (name, value) in [
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

async fn data(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let (_, ports) = ports_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        if !who.has("leave.policy.manage") {
            return Err(company_authority_required());
        }
        ports.read.administration(&who.company_id).await
    }
    .await;
    match result {
        Ok(value) => {
            let mut response = ok(StatusCode::OK, value);
            response.headers_mut().insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("private, no-store"),
            );
            response
        }
        Err(error) => error_response(error),
    }
}

async fn command(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let (target, ports) = ports_for(&state, &headers, &slug)?;
        if let Some(origin) = unique(&headers, ORIGIN_HEADER)? {
            if origin != target.origin {
                return Err(origin_forbidden());
            }
        }
        // Retained route order: Origin, key presence, schema parse, then
        // work-context/permission. Key format (8..180) stays with the
        // command's commit gate, as retained.
        let key = unique(&headers, KEY_HEADER)?
            .filter(|key| !key.is_empty())
            .ok_or_else(|| invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required."))?
            .to_owned();
        let bytes = to_bytes(request.into_body(), MAX_BODY)
            .await
            .map_err(|_| invalid("VALIDATION_FAILED", "Invalid leave administration request."))?;
        let body: Value = serde_json::from_slice(&bytes)
            .map_err(|_| invalid("VALIDATION_FAILED", "Invalid leave administration request."))?;
        parse_admin_input(&body)?;
        let who = actor(&headers)?;
        if !who.has("leave.policy.manage") {
            return Err(forbidden());
        }
        ports.command.administer(&who, &body, &key).await
    }
    .await;
    match result {
        Ok(value) => ok(StatusCode::CREATED, value),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeRead;
    impl LeaveAdminRead for FakeRead {
        fn administration<'a>(&'a self, _: &'a str) -> LeaveAdminFuture<'a, Value> {
            Box::pin(async move {
                Ok(
                    json!({"types": [], "policies": [], "calendars": [], "engagements": [], "assignments": [], "eligibilities": []}),
                )
            })
        }
    }

    struct FakeCommand;
    impl LeaveAdminCommandPort for FakeCommand {
        fn administer<'a>(
            &'a self,
            _: &'a LeaveAdminActor,
            body: &'a Value,
            _: &'a str,
        ) -> LeaveAdminFuture<'a, Value> {
            let resource = body.get("resource").cloned().unwrap_or(Value::Null);
            Box::pin(async move { Ok(json!({"resource": resource, "id": "new-1"})) })
        }
    }

    struct DownCommand;
    impl LeaveAdminCommandPort for DownCommand {
        fn administer<'a>(
            &'a self,
            _: &'a LeaveAdminActor,
            _: &'a Value,
            _: &'a str,
        ) -> LeaveAdminFuture<'a, Value> {
            Box::pin(async move { Err(unavailable()) })
        }
    }

    fn ports(command: Arc<dyn LeaveAdminCommandPort>) -> Arc<LeaveAdminPorts> {
        Arc::new(LeaveAdminPorts {
            read: Arc::new(FakeRead),
            command,
        })
    }

    fn target() -> LeaveAdminTarget {
        LeaveAdminTarget {
            host: "acme.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.test".into(),
        }
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).to_string();
        let code = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|v| v.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        (code, serde_json::from_str(&body).unwrap_or(Value::Null))
    }

    async fn serve(ports: Arc<LeaveAdminPorts>, raw: String) -> (u16, Value) {
        let router = router_with_ports(vec![(target(), ports)]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let result = http(addr, raw).await;
        server.abort();
        result
    }

    fn headers(permissions: &str) -> String {
        format!(
            "Host: acme.test\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-user: u-1\r\nx-erpx-context-assignment: a-1\r\nx-erpx-context-permissions: {permissions}\r\n"
        )
    }

    #[test]
    fn targets_must_be_exact_and_distinct() {
        assert!(router_with_ports(vec![(target(), ports(Arc::new(FakeCommand)))]).is_ok());
        assert!(
            router_with_ports(vec![
                (target(), ports(Arc::new(FakeCommand))),
                (target(), ports(Arc::new(FakeCommand))),
            ])
            .is_err()
        );
    }

    #[tokio::test]
    async fn get_gates_on_permission_and_post_creates() {
        let denied = format!(
            "GET /api/v1/holdings/acme/leave/admin HTTP/1.1\r\n{}Connection: close\r\n\r\n",
            headers("people.read")
        );
        let (code, body) = serve(ports(Arc::new(FakeCommand)), denied).await;
        assert_eq!(code, 403);
        assert_eq!(body["error"]["code"], json!("COMPANY_AUTHORITY_REQUIRED"));

        let allowed = format!(
            "GET /api/v1/holdings/acme/leave/admin HTTP/1.1\r\n{}Connection: close\r\n\r\n",
            headers("leave.policy.manage")
        );
        let (code, body) = serve(ports(Arc::new(FakeCommand)), allowed).await;
        assert_eq!(code, 200);
        assert!(body["data"]["types"].is_array());

        let calendar =
            "{\"resource\":\"calendar\",\"name\":\"Holidays\",\"timezone\":\"Asia/Bangkok\"}";
        let post = format!(
            "POST /api/v1/holdings/acme/leave/admin HTTP/1.1\r\n{}Idempotency-Key: k1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            headers("leave.policy.manage"),
            calendar.len(),
            calendar
        );
        let (code, body) = serve(ports(Arc::new(FakeCommand)), post).await;
        assert_eq!(code, 201);
        assert_eq!(body["data"]["resource"], json!("calendar"));

        let bogus = "{\"resource\":\"bogus\"}";
        let bad_resource = format!(
            "POST /api/v1/holdings/acme/leave/admin HTTP/1.1\r\n{}Idempotency-Key: k1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            headers("leave.policy.manage"),
            bogus.len(),
            bogus
        );
        let (code, body) = serve(ports(Arc::new(FakeCommand)), bad_resource).await;
        assert_eq!(code, 422);
        assert_eq!(body["error"]["code"], json!("VALIDATION_FAILED"));

        let incomplete = "{\"resource\":\"calendar\",\"name\":\"Holidays\"}";
        let missing_timezone = format!(
            "POST /api/v1/holdings/acme/leave/admin HTTP/1.1\r\n{}Idempotency-Key: k1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            headers("leave.policy.manage"),
            incomplete.len(),
            incomplete
        );
        let (code, body) = serve(ports(Arc::new(FakeCommand)), missing_timezone).await;
        assert_eq!(code, 422);
        assert_eq!(body["error"]["code"], json!("VALIDATION_FAILED"));

        let denied_post = format!(
            "POST /api/v1/holdings/acme/leave/admin HTTP/1.1\r\n{}Idempotency-Key: k1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            headers("people.read"),
            calendar.len(),
            calendar
        );
        let (code, body) = serve(ports(Arc::new(FakeCommand)), denied_post).await;
        assert_eq!(code, 403);
        assert_eq!(body["error"]["code"], json!("PERMISSION_REQUIRED"));

        // Retained route parses the schema before the permission gate.
        let (code, body) = serve(
            ports(Arc::new(FakeCommand)),
            format!(
                "POST /api/v1/holdings/acme/leave/admin HTTP/1.1\r\n{}Idempotency-Key: k1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                headers("people.read"),
                bogus.len(),
                bogus
            ),
        )
        .await;
        assert_eq!(code, 422);
        assert_eq!(body["error"]["code"], json!("VALIDATION_FAILED"));

        let (code, _) = serve(ports(Arc::new(DownCommand)), format!(
            "POST /api/v1/holdings/acme/leave/admin HTTP/1.1\r\n{}Idempotency-Key: k1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            headers("leave.policy.manage"),
            calendar.len(),
            calendar
        )).await;
        assert_eq!(code, 503);
    }
}
