//! Owner-local axum ingress for `GET|POST .../people/roster`. The exact
//! `{data: ...}` envelope, `Cache-Control`, Origin and `Idempotency-Key`
//! rules mirror the retired Next route; the People-owned rows are read with
//! SQLx in `postgres` and the command engine stays a composition port.

use super::application::{RosterCommandPort, RosterFuture, RosterPurchasePort, RosterRead};
use super::domain::{
    MAX_BODY, MAX_KEY, RosterActor, RosterTarget, configuration_invalid, invalid, not_found,
    origin_forbidden, roster_unavailable, scope_error, valid_id, valid_monday, valid_origin,
    valid_slug, validate_roster_command,
};
use super::postgres::PgRosterRead;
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
const CONTEXT_PERSON: HeaderName = HeaderName::from_static("x-erpx-context-person");
const CONTEXT_ROLE: HeaderName = HeaderName::from_static("x-erpx-context-role");
const WORKSPACE_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const WORKSPACE_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

/// Everything the owner needs to serve roster. Composition injects the
/// command engine alongside the Pg reader; the purchase gate is optional
/// exactly as enforcement-disabled is in the retained adapter (`None`
/// port or a `None` result both leave the payload untouched).
pub struct RosterPorts {
    pub read: Arc<dyn RosterRead>,
    pub command: Arc<dyn RosterCommandPort>,
    pub purchase: Option<Arc<dyn RosterPurchasePort>>,
}

impl RosterPorts {
    pub fn with_pg(pool: DatabasePool, command: Arc<dyn RosterCommandPort>) -> Arc<Self> {
        Arc::new(Self {
            read: Arc::new(PgRosterRead::new(pool)),
            command,
            purchase: None,
        })
    }

    pub fn with_pg_and_purchase(
        pool: DatabasePool,
        command: Arc<dyn RosterCommandPort>,
        purchase: Arc<dyn RosterPurchasePort>,
    ) -> Arc<Self> {
        Arc::new(Self {
            read: Arc::new(PgRosterRead::new(pool)),
            command,
            purchase: Some(purchase),
        })
    }
}

/// Retained adapter purchase merge: attach `purchase`, and without
/// settle-existing authority clear every request's permitted actions.
fn apply_purchase(data: &mut Value, purchase: &Value) {
    let settle = purchase
        .get("settleExisting")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if !settle
        && let Some(requests) = data.get_mut("requests").and_then(Value::as_array_mut)
    {
        for request in requests {
            if let Some(object) = request.as_object_mut() {
                object.insert("permittedActions".to_owned(), json!([]));
            }
        }
    }
    if let Some(object) = data.as_object_mut() {
        object.insert("purchase".to_owned(), purchase.clone());
    }
}

struct AppState {
    targets: BTreeMap<(String, String), (RosterTarget, Arc<RosterPorts>)>,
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

fn actor(headers: &HeaderMap) -> Result<RosterActor, BusinessError> {
    let permissions = unique(headers, CONTEXT_PERMISSIONS)?
        .map(|raw| {
            raw.split(',')
                .map(|p| p.trim().to_owned())
                .filter(|p| !p.is_empty())
                .collect()
        })
        .unwrap_or_default();
    Ok(RosterActor {
        company_id: required(headers, CONTEXT_COMPANY)?,
        user_id: required(headers, CONTEXT_USER)?,
        assignment_id: required(headers, CONTEXT_ASSIGNMENT)?,
        permissions,
        role: unique(headers, CONTEXT_ROLE)?
            .filter(|value| valid_id(value))
            .map(str::to_owned),
        branch_id: unique(headers, WORKSPACE_BRANCH)?
            .filter(|value| valid_id(value))
            .map(str::to_owned),
        department_id: unique(headers, WORKSPACE_DEPARTMENT)?
            .filter(|value| valid_id(value))
            .map(str::to_owned),
    })
}

fn configure(
    entries: impl IntoIterator<Item = (RosterTarget, Arc<RosterPorts>)>,
) -> Result<BTreeMap<(String, String), (RosterTarget, Arc<RosterPorts>)>, BusinessError> {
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

fn finish(targets: BTreeMap<(String, String), (RosterTarget, Arc<RosterPorts>)>) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/people/roster",
            get(data).post(command),
        )
        .with_state(Arc::new(AppState { targets }))
}

/// Router for the lead to mount on the private native People Payroll axum
/// service. Each target carries its reader and command ports.
pub fn router(targets: Vec<(RosterTarget, Arc<RosterPorts>)>) -> Result<Router, BusinessError> {
    Ok(finish(configure(targets)?))
}

/// Reader-injection path used by owner-local contract tests.
pub fn router_with_ports(
    targets: Vec<(RosterTarget, Arc<RosterPorts>)>,
) -> Result<Router, BusinessError> {
    router(targets)
}

fn ports_for<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a (RosterTarget, Arc<RosterPorts>), BusinessError> {
    let host = unique(headers, header::HOST)?
        .filter(|host| !host.is_empty() && host.len() <= 253)
        .ok_or_else(not_found)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(not_found)
}

fn ok(data: Value) -> Response {
    let mut response = (StatusCode::OK, Json(json!({"data": data}))).into_response();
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

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = |at: usize| -> Option<u8> {
                    let digit = |byte: u8| -> Option<u8> {
                        match byte {
                            b'0'..=b'9' => Some(byte - b'0'),
                            b'a'..=b'f' => Some(byte - b'a' + 10),
                            b'A'..=b'F' => Some(byte - b'A' + 10),
                            _ => None,
                        }
                    };
                    Some(digit(bytes[at])? * 16 + digit(bytes[at + 1])?)
                };
                match hex(index + 1) {
                    Some(byte) => {
                        out.push(byte);
                        index += 3;
                    }
                    None => {
                        out.push(bytes[index]);
                        index += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Retained `searchParams.get(name)`: first occurrence wins, percent-decoded;
/// a bare key yields `""`.
fn query_param(query: Option<&str>, name: &str) -> Option<String> {
    let query = query?;
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        if percent_decode(key) == name {
            return Some(percent_decode(value));
        }
    }
    None
}

async fn data(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let query = request.uri().query().map(str::to_owned);
    let result = async {
        let (_, ports) = ports_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        if who.permissions.iter().any(|p| p == "beta") {
            return Err(roster_unavailable());
        }
        // Retained selection inputs: only the explicit department query
        // value crosses the port (an empty parameter counts as absent);
        // scoped selection against staff/first department happens in the
        // reader, where the department list is read. A malformed explicit
        // department can never be scoped in, so it fails as retained.
        let department = match query_param(query.as_deref(), "department") {
            Some(department) if !department.is_empty() => Some(department),
            _ => None,
        };
        if department.as_deref().is_some_and(|d| !valid_id(d)) {
            return Err(scope_error());
        }
        let week = query_param(query.as_deref(), "week");
        // A missing week defaults to the current Bangkok Monday in the
        // reader; a present non-Monday fails as the retained route did.
        if week.as_deref().is_some_and(|value| !valid_monday(value)) {
            return Err(invalid("ROSTER_WEEK", "Choose a valid Monday."));
        }
        // Retained adapter order: the purchase gate runs before the data
        // read and fails the GET before any roster row is read.
        let purchase = match &ports.purchase {
            Some(port) => port.purchased_access(&who).await?,
            None => None,
        };
        let person = unique(&headers, CONTEXT_PERSON)?
            .filter(|v| valid_id(v))
            .map(str::to_owned);
        let mut value = ports
            .read
            .data(
                &who,
                department.as_deref(),
                week.as_deref(),
                person.as_deref(),
            )
            .await?;
        if let Some(purchase) = &purchase {
            apply_purchase(&mut value, purchase);
        }
        Ok(value)
    }
    .await;
    match result {
        Ok(value) => ok(value),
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
        let key = unique(&headers, KEY_HEADER)?
            .filter(|key| !key.is_empty() && key.len() <= MAX_KEY)
            .ok_or_else(|| invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required."))?
            .to_owned();
        let who = actor(&headers)?;
        let bytes = to_bytes(request.into_body(), MAX_BODY)
            .await
            .map_err(|_| invalid("INVALID_JSON", "Request body must be valid JSON."))?;
        let body: Value = serde_json::from_slice(&bytes)
            .map_err(|_| invalid("INVALID_JSON", "Request body must be valid JSON."))?;
        // Retained order in `rosterCommand`: schema first, then the
        // beta-workspace gate, then the transaction.
        validate_roster_command(&body)?;
        if who.permissions.iter().any(|p| p == "beta") {
            return Err(roster_unavailable());
        }
        ports.command.command(&who, &body, &key).await
    }
    .await;
    match result {
        Ok(value) => (StatusCode::OK, Json(json!({"data": value}))).into_response(),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::super::domain::unavailable;
    use super::*;

    struct FakeRead;
    impl RosterRead for FakeRead {
        fn data<'a>(
            &'a self,
            _: &'a RosterActor,
            department: Option<&'a str>,
            week: Option<&'a str>,
            _: Option<&'a str>,
        ) -> RosterFuture<'a, Value> {
            let department = department.map(str::to_owned);
            let week = week.map(str::to_owned);
            Box::pin(async move {
                Ok(json!({"departmentId": department, "weekStart": week, "weeks": [],
                          "requests": [{"id": "rq-1", "permittedActions": ["withdraw"]}]}))
            })
        }
    }

    struct FakeCommand;
    impl RosterCommandPort for FakeCommand {
        fn command<'a>(
            &'a self,
            actor: &'a RosterActor,
            body: &'a Value,
            _: &'a str,
        ) -> RosterFuture<'a, Value> {
            let action = body.get("action").cloned().unwrap_or(Value::Null);
            let role = actor.role.clone();
            Box::pin(async move { Ok(json!({"id": "rec-1", "action": action, "role": role})) })
        }
    }

    struct DownCommand;
    impl RosterCommandPort for DownCommand {
        fn command<'a>(
            &'a self,
            _: &'a RosterActor,
            _: &'a Value,
            _: &'a str,
        ) -> RosterFuture<'a, Value> {
            Box::pin(async move { Err(unavailable()) })
        }
    }

    struct FakePurchase(bool);
    impl RosterPurchasePort for FakePurchase {
        fn purchased_access<'a>(
            &'a self,
            _: &'a RosterActor,
        ) -> RosterFuture<'a, Option<Value>> {
            let settle = self.0;
            Box::pin(async move {
                Ok(Some(json!({"newWork": true, "settleExisting": settle,
                                "history": true, "revision": "rev-1"})))
            })
        }
    }

    struct DownPurchase;
    impl RosterPurchasePort for DownPurchase {
        fn purchased_access<'a>(
            &'a self,
            _: &'a RosterActor,
        ) -> RosterFuture<'a, Option<Value>> {
            Box::pin(async move { Err(unavailable()) })
        }
    }

    fn ports(command: Arc<dyn RosterCommandPort>) -> Arc<RosterPorts> {
        Arc::new(RosterPorts {
            read: Arc::new(FakeRead),
            command,
            purchase: None,
        })
    }

    fn ports_with_purchase(purchase: Arc<dyn RosterPurchasePort>) -> Arc<RosterPorts> {
        Arc::new(RosterPorts {
            read: Arc::new(FakeRead),
            command: Arc::new(FakeCommand),
            purchase: Some(purchase),
        })
    }

    fn target() -> RosterTarget {
        RosterTarget {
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

    async fn serve(ports: Arc<RosterPorts>, raw: String) -> (u16, Value) {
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

    fn headers() -> &'static str {
        "Host: acme.test\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-user: u-1\r\nx-erpx-context-assignment: a-1\r\nx-erpx-context-permissions: roster.read\r\n"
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
    async fn get_validates_monday_and_envelopes() {
        let good = format!(
            "GET /api/v1/holdings/acme/people/roster?department=dept-1&week=2026-11-23 HTTP/1.1\r\n{}Connection: close\r\n\r\n",
            headers()
        );
        let (code, body) = serve(ports(Arc::new(FakeCommand)), good).await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["departmentId"], json!("dept-1"));
        assert_eq!(body["data"]["weekStart"], json!("2026-11-23"));

        let bad = format!(
            "GET /api/v1/holdings/acme/people/roster?week=2026-11-24 HTTP/1.1\r\n{}Connection: close\r\n\r\n",
            headers()
        );
        let (code, body) = serve(ports(Arc::new(FakeCommand)), bad).await;
        assert_eq!(code, 422);
        assert_eq!(body["error"]["code"], json!("ROSTER_WEEK"));

        // Percent-decoding matches `searchParams`: %2D decodes before use.
        let encoded = format!(
            "GET /api/v1/holdings/acme/people/roster?department=dept%2D1&week=2026-11-23 HTTP/1.1\r\n{}Connection: close\r\n\r\n",
            headers()
        );
        let (code, body) = serve(ports(Arc::new(FakeCommand)), encoded).await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["departmentId"], json!("dept-1"));

        // A bare week key is an empty week, not a missing one.
        let bare = format!(
            "GET /api/v1/holdings/acme/people/roster?week HTTP/1.1\r\n{}Connection: close\r\n\r\n",
            headers()
        );
        let (code, body) = serve(ports(Arc::new(FakeCommand)), bare).await;
        assert_eq!(code, 422);
        assert_eq!(body["error"]["code"], json!("ROSTER_WEEK"));

        // Without an explicit department the reader applies the retained
        // scoped selection; the workspace department header alone is not
        // the query selection and crosses only as a department-list bind.
        let scoped = format!(
            "GET /api/v1/holdings/acme/people/roster HTTP/1.1\r\n{}x-erpx-workspace-department: dept-9\r\nConnection: close\r\n\r\n",
            headers()
        );
        let (code, body) = serve(ports(Arc::new(FakeCommand)), scoped).await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["departmentId"], Value::Null);

        // A malformed explicit department can never be scoped in.
        let malformed = format!(
            "GET /api/v1/holdings/acme/people/roster?department=bad%20id HTTP/1.1\r\n{}Connection: close\r\n\r\n",
            headers()
        );
        let (code, body) = serve(ports(Arc::new(FakeCommand)), malformed).await;
        assert_eq!(code, 403);
        assert_eq!(body["error"]["code"], json!("ROSTER_SCOPE"));

        // Missing week is passed through for the reader-side Monday default.
        let defaulted = format!(
            "GET /api/v1/holdings/acme/people/roster HTTP/1.1\r\n{}Connection: close\r\n\r\n",
            headers()
        );
        let (code, body) = serve(ports(Arc::new(FakeCommand)), defaulted).await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["weekStart"], Value::Null);
    }

    #[tokio::test]
    async fn get_purchase_gate_attaches_and_clears_actions() {
        let request = format!(
            "GET /api/v1/holdings/acme/people/roster?week=2026-11-23 HTTP/1.1\r\n{}Connection: close\r\n\r\n",
            headers()
        );
        // No settle-existing authority: purchase attaches and every
        // request action is cleared, as the retained adapter did.
        let (code, body) = serve(
            ports_with_purchase(Arc::new(FakePurchase(false))),
            request.clone(),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["purchase"]["settleExisting"], json!(false));
        assert_eq!(body["data"]["purchase"]["revision"], json!("rev-1"));
        assert_eq!(
            body["data"]["requests"][0]["permittedActions"],
            json!([])
        );

        // Settle-existing authority keeps the reader's actions.
        let (code, body) = serve(
            ports_with_purchase(Arc::new(FakePurchase(true))),
            request.clone(),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["purchase"]["settleExisting"], json!(true));
        assert_eq!(
            body["data"]["requests"][0]["permittedActions"],
            json!(["withdraw"])
        );

        // A failing purchase gate fails the GET before the read.
        let (code, _) = serve(ports_with_purchase(Arc::new(DownPurchase)), request).await;
        assert_eq!(code, 503);

        // Without a purchase port (enforcement disabled) nothing changes.
        let (code, body) = serve(ports(Arc::new(FakeCommand)), format!(
            "GET /api/v1/holdings/acme/people/roster?week=2026-11-23 HTTP/1.1\r\n{}Connection: close\r\n\r\n",
            headers()
        ))
        .await;
        assert_eq!(code, 200);
        assert!(body["data"].get("purchase").is_none());
        assert_eq!(
            body["data"]["requests"][0]["permittedActions"],
            json!(["withdraw"])
        );
    }

    #[tokio::test]
    async fn post_requires_key_and_origin() {
        let no_key = format!(
            "POST /api/v1/holdings/acme/people/roster HTTP/1.1\r\n{}Content-Length: 2\r\nConnection: close\r\n\r\n{{}}",
            headers()
        );
        let (code, body) = serve(ports(Arc::new(FakeCommand)), no_key).await;
        assert_eq!(code, 422);
        assert_eq!(body["error"]["code"], json!("IDEMPOTENCY_KEY_REQUIRED"));

        let wrong_origin = format!(
            "POST /api/v1/holdings/acme/people/roster HTTP/1.1\r\n{}Origin: https://evil.test\r\nIdempotency-Key: k1\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}",
            headers()
        );
        let (code, body) = serve(ports(Arc::new(FakeCommand)), wrong_origin).await;
        assert_eq!(code, 403);
        assert_eq!(body["error"]["code"], json!("ORIGIN_FORBIDDEN"));

        let ok_body =
            "{\"action\":\"week.create\",\"departmentId\":\"dept-1\",\"weekStart\":\"2026-11-23\"}";
        let ok_post = format!(
            "POST /api/v1/holdings/acme/people/roster HTTP/1.1\r\n{}Idempotency-Key: k1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            headers(),
            ok_body.len(),
            ok_body
        );
        let (code, body) = serve(ports(Arc::new(FakeCommand)), ok_post).await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["action"], json!("week.create"));

        // Schema-invalid bodies never reach the command port.
        let bad_body = "{\"action\":\"week.create\"}";
        let (code, body) = serve(ports(Arc::new(FakeCommand)), format!(
            "POST /api/v1/holdings/acme/people/roster HTTP/1.1\r\n{}Idempotency-Key: k1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            headers(),
            bad_body.len(),
            bad_body
        )).await;
        assert_eq!(code, 422);
        assert_eq!(body["error"]["code"], json!("VALIDATION_FAILED"));

        // Beta workspaces are unavailable for commands too, after schema.
        let beta_headers = "Host: acme.test\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-user: u-1\r\nx-erpx-context-assignment: a-1\r\nx-erpx-context-permissions: roster.read,beta\r\n";
        let (code, body) = serve(ports(Arc::new(FakeCommand)), format!(
            "POST /api/v1/holdings/acme/people/roster HTTP/1.1\r\n{}Idempotency-Key: k1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            beta_headers,
            ok_body.len(),
            ok_body
        )).await;
        assert_eq!(code, 403);
        assert_eq!(body["error"]["code"], json!("ROSTER_UNAVAILABLE"));

        let (code, _) = serve(ports(Arc::new(DownCommand)), format!(
            "POST /api/v1/holdings/acme/people/roster HTTP/1.1\r\n{}Idempotency-Key: k1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            headers(),
            ok_body.len(),
            ok_body
        )).await;
        assert_eq!(code, 503);
    }

    #[tokio::test]
    async fn post_role_header_reaches_command_port() {
        let ok_body =
            "{\"action\":\"week.create\",\"departmentId\":\"dept-1\",\"weekStart\":\"2026-11-23\"}";
        let with_role = format!(
            "POST /api/v1/holdings/acme/people/roster HTTP/1.1\r\n{}x-erpx-context-role: hr_admin\r\nIdempotency-Key: k1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            headers(),
            ok_body.len(),
            ok_body
        );
        let (code, body) = serve(ports(Arc::new(FakeCommand)), with_role).await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["role"], json!("hr_admin"));

        // Absent on GET and POST alike: the read never requires it.
        let without_role = format!(
            "POST /api/v1/holdings/acme/people/roster HTTP/1.1\r\n{}Idempotency-Key: k1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            headers(),
            ok_body.len(),
            ok_body
        );
        let (code, body) = serve(ports(Arc::new(FakeCommand)), without_role).await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["role"], Value::Null);
    }
}
