//! Owner-local axum ingress for
//! `POST .../people/hire-handoffs/{id}/pay-groups` (the GET workspace
//! read on the same path lives in `native_r3_people_core`). Dispatch
//! mirrors the retired route exactly: Origin first, then work-context
//! headers, `Idempotency-Key: COMMAND_KEY_REQUIRED`, strict
//! `hireHandoffPayGroupSchema` body, 201 `{data}`. Company-HR and
//! payroll-preparation authority, purchase admission, accepted-hire
//! eligibility and command replay/commit stay with the retained engine
//! behind composition ports; the five People-owned statements execute
//! in `postgres`. There is no TypeScript SQL or fallback here.

use super::application::{HirePayGroupEnginePort, HirePayGroupStorePort};
use super::domain::{
    HirePayGroupActor, HirePayGroupTarget, MAX_BODY, MAX_KEY, configuration_invalid, invalid,
    not_found, origin_forbidden, valid_hire_pay_group, valid_id, valid_origin, valid_slug,
};
use super::engine::PgHirePayGroupEngine;
use super::postgres::PgHirePayGroupStore;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");
const CONTEXT_ROLE: HeaderName = HeaderName::from_static("x-erpx-context-role");
const CONTEXT_BRANCH: HeaderName = HeaderName::from_static("x-erpx-context-branch");
const CONTEXT_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-context-department");
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

/// Everything the owner needs to create a hire-handoff pay group.
/// Composition injects the retained engine port and the Pg store used
/// inside it.
pub struct HirePayGroupPorts {
    pub engine: Arc<dyn HirePayGroupEnginePort>,
    pub writes: Arc<dyn HirePayGroupStorePort>,
}

impl HirePayGroupPorts {
    pub fn with_pg(pool: DatabasePool, engine: Arc<dyn HirePayGroupEnginePort>) -> Arc<Self> {
        Arc::new(Self {
            engine,
            writes: Arc::new(PgHirePayGroupStore::new(pool)),
        })
    }

    /// Production wiring: the owner-local `PgHirePayGroupEngine`
    /// (authority/locks/replay on one serializable unit) plus the Pg
    /// statement store, both over the Holding pool.
    pub fn with_production_pg(pool: DatabasePool) -> Arc<Self> {
        Arc::new(Self {
            engine: Arc::new(PgHirePayGroupEngine::new(pool.clone())),
            writes: Arc::new(PgHirePayGroupStore::new(pool)),
        })
    }
}

struct AppState {
    targets: BTreeMap<(String, String), (HirePayGroupTarget, Arc<HirePayGroupPorts>)>,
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

fn optional(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    Ok(unique(headers, name)?
        .filter(|value| valid_id(value))
        .map(str::to_owned))
}

fn actor(headers: &HeaderMap) -> Result<HirePayGroupActor, BusinessError> {
    let permissions = unique(headers, CONTEXT_PERMISSIONS)?
        .map(|raw| {
            raw.split(',')
                .map(|p| p.trim().to_owned())
                .filter(|p| !p.is_empty())
                .collect()
        })
        .unwrap_or_default();
    Ok(HirePayGroupActor {
        company_id: required(headers, CONTEXT_COMPANY)?,
        user_id: required(headers, CONTEXT_USER)?,
        assignment_id: required(headers, CONTEXT_ASSIGNMENT)?,
        permissions,
        role: optional(headers, CONTEXT_ROLE)?,
        branch_id: optional(headers, CONTEXT_BRANCH)?,
        department_id: optional(headers, CONTEXT_DEPARTMENT)?,
    })
}

fn configure(
    entries: impl IntoIterator<Item = (HirePayGroupTarget, Arc<HirePayGroupPorts>)>,
) -> Result<BTreeMap<(String, String), (HirePayGroupTarget, Arc<HirePayGroupPorts>)>, BusinessError>
{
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

fn finish(
    targets: BTreeMap<(String, String), (HirePayGroupTarget, Arc<HirePayGroupPorts>)>,
) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/people/hire-handoffs/{id}/pay-groups",
            post(create_pay_group),
        )
        .with_state(Arc::new(AppState { targets }))
}

/// Router for the lead to mount on the private native People Payroll
/// axum service (merged with the `native_r3_people_core` GET router).
/// Each target carries its engine port and write store.
pub fn router(
    targets: Vec<(HirePayGroupTarget, Arc<HirePayGroupPorts>)>,
) -> Result<Router, BusinessError> {
    Ok(finish(configure(targets)?))
}

/// Reader-injection path used by owner-local contract tests.
pub fn router_with_ports(
    targets: Vec<(HirePayGroupTarget, Arc<HirePayGroupPorts>)>,
) -> Result<Router, BusinessError> {
    router(targets)
}

fn ports_for<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a (HirePayGroupTarget, Arc<HirePayGroupPorts>), BusinessError> {
    let host = unique(headers, header::HOST)?
        .filter(|host| !host.is_empty() && host.len() <= 253)
        .ok_or_else(not_found)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(not_found)
}

fn respond(code: StatusCode, data: Value) -> Response {
    let mut response = (code, Json(json!({"data": data}))).into_response();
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

fn check_origin(headers: &HeaderMap, expected: &str) -> Result<(), BusinessError> {
    if let Some(origin) = unique(headers, ORIGIN_HEADER)? {
        if origin != expected {
            return Err(origin_forbidden());
        }
    }
    Ok(())
}

fn command_key(headers: &HeaderMap) -> Result<String, BusinessError> {
    unique(headers, KEY_HEADER)?
        .filter(|key| !key.is_empty() && key.len() <= MAX_KEY)
        .map(str::to_owned)
        .ok_or_else(|| invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required."))
}

async fn body_value(request: Request) -> Result<Value, BusinessError> {
    let bytes = to_bytes(request.into_body(), MAX_BODY)
        .await
        .map_err(|_| invalid("VALIDATION_FAILED", "Invalid hire pay-group request body."))?;
    serde_json::from_slice(&bytes).map_err(|_| invalid("INVALID_JSON", "Use valid JSON."))
}

async fn create_pay_group(
    State(state): State<Arc<AppState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (target, ports) = ports_for(&state, &headers, &slug)?;
        check_origin(&headers, &target.origin)?;
        let who = actor(&headers)?;
        let key = command_key(&headers)?;
        let body = body_value(request).await?;
        if !valid_id(&id) || !valid_hire_pay_group(&body) {
            return Err(invalid(
                "VALIDATION_FAILED",
                "Invalid hire pay-group preparation.",
            ));
        }
        ports.engine.create_pay_group(&who, &id, &body, &key).await
    }
    .await;
    match result {
        Ok(value) => respond(StatusCode::CREATED, value),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::super::application::HirePayGroupFuture;
    use super::super::domain::{hire_handoff_not_found, unavailable};
    use super::*;

    struct FakeEngine {
        down: bool,
        missing: bool,
    }

    impl HirePayGroupEnginePort for FakeEngine {
        fn create_pay_group<'a>(
            &'a self,
            _: &'a HirePayGroupActor,
            handoff_id: &'a str,
            body: &'a Value,
            key: &'a str,
        ) -> HirePayGroupFuture<'a, Value> {
            let down = self.down;
            let missing = self.missing;
            let handoff_id = handoff_id.to_owned();
            let key = key.to_owned();
            let currency = body
                .pointer("/input/currency")
                .cloned()
                .unwrap_or(Value::Null);
            Box::pin(async move {
                if down {
                    return Err(unavailable());
                }
                if missing {
                    return Err(hire_handoff_not_found());
                }
                Ok(json!({
                    "id": format!("paygrp-{key}"),
                    "handoffId": handoff_id,
                    "status": "active",
                    "currency": currency
                }))
            })
        }

        fn can_create_pay_group<'a>(
            &'a self,
            _: &'a HirePayGroupActor,
            _: &'a str,
        ) -> HirePayGroupFuture<'a, bool> {
            Box::pin(async move { Ok(false) })
        }
    }

    struct FakeWrites;
    impl HirePayGroupStorePort for FakeWrites {
        fn execute<'a>(&'a self, _: &'a str, _: &'a [Value]) -> HirePayGroupFuture<'a, u64> {
            Box::pin(async move { Ok(1) })
        }
    }

    fn ports(down: bool, missing: bool) -> Arc<HirePayGroupPorts> {
        Arc::new(HirePayGroupPorts {
            engine: Arc::new(FakeEngine { down, missing }),
            writes: Arc::new(FakeWrites),
        })
    }

    fn target() -> HirePayGroupTarget {
        HirePayGroupTarget {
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

    async fn serve(ports: Arc<HirePayGroupPorts>, raw: String) -> (u16, Value) {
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

    fn post(path: &str, body: &str, extra: &str) -> String {
        format!(
            "POST {path} HTTP/1.1\r\nHost: acme.test\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-user: u-1\r\nx-erpx-context-assignment: a-1\r\nContent-Length: {}\r\nConnection: close\r\n{}\r\n{}",
            body.len(),
            extra,
            body
        )
    }

    fn valid_body() -> String {
        r#"{"expectedOfferVersion":3,"expectedCandidateVersion":2,"input":{"name":"Monthly THB","countryCode":"TH","currency":"THB","frequency":"monthly"}}"#.to_owned()
    }

    struct ScopeEngine;

    impl HirePayGroupEnginePort for ScopeEngine {
        fn create_pay_group<'a>(
            &'a self,
            actor: &'a HirePayGroupActor,
            _: &'a str,
            _: &'a Value,
            _: &'a str,
        ) -> HirePayGroupFuture<'a, Value> {
            let scoped = actor.branch_id.is_some() || actor.department_id.is_some();
            let role = actor.role.clone();
            Box::pin(async move {
                if scoped {
                    return Err(super::super::domain::company_hr_scope_required());
                }
                Ok(json!({"id": role.unwrap_or_default()}))
            })
        }

        fn can_create_pay_group<'a>(
            &'a self,
            actor: &'a HirePayGroupActor,
            _: &'a str,
        ) -> HirePayGroupFuture<'a, bool> {
            let allowed = super::super::domain::can_create_precheck(actor);
            Box::pin(async move { Ok(allowed) })
        }
    }

    #[tokio::test]
    async fn hire_scope_and_role_headers_reach_the_engine() {
        let scoped_ports = Arc::new(HirePayGroupPorts {
            engine: Arc::new(ScopeEngine),
            writes: Arc::new(FakeWrites),
        });
        let path = "/api/v1/holdings/acme/people/hire-handoffs/handoff-1/pay-groups";
        let (code, body) = serve(
            scoped_ports.clone(),
            post(
                path,
                &valid_body(),
                "x-erpx-context-branch: branch-1\r\nx-erpx-context-role: hr-role\r\nIdempotency-Key: k1\r\n",
            ),
        )
        .await;
        assert_eq!(code, 403);
        assert_eq!(body["error"]["code"], json!("COMPANY_HR_SCOPE_REQUIRED"));

        let (code, body) = serve(
            scoped_ports,
            post(
                path,
                &valid_body(),
                "x-erpx-context-role: hr-role\r\nIdempotency-Key: k1\r\n",
            ),
        )
        .await;
        assert_eq!(code, 201);
        assert_eq!(body["data"]["id"], json!("hr-role"));
    }

    #[test]
    fn targets_must_be_exact_and_distinct() {
        assert!(router_with_ports(vec![(target(), ports(false, false))]).is_ok());
        assert!(
            router_with_ports(vec![
                (target(), ports(false, false)),
                (target(), ports(false, false))
            ])
            .is_err()
        );
    }

    #[tokio::test]
    async fn dispatch_matches_the_retired_route() {
        let path = "/api/v1/holdings/acme/people/hire-handoffs/handoff-1/pay-groups";

        // Create answers 201 with the retired result shape.
        let (code, body) = serve(
            ports(false, false),
            post(path, &valid_body(), "Idempotency-Key: k1\r\n"),
        )
        .await;
        assert_eq!(code, 201);
        assert_eq!(body["data"]["id"], json!("paygrp-k1"));
        assert_eq!(body["data"]["handoffId"], json!("handoff-1"));
        assert_eq!(body["data"]["status"], json!("active"));
        assert_eq!(body["data"]["currency"], json!("THB"));

        // Missing Idempotency-Key is COMMAND_KEY_REQUIRED.
        let (code, body) = serve(ports(false, false), post(path, &valid_body(), "")).await;
        assert_eq!(code, 422);
        assert_eq!(body["error"]["code"], json!("COMMAND_KEY_REQUIRED"));

        // Bad Origin is forbidden first.
        let (code, body) = serve(
            ports(false, false),
            post(
                path,
                &valid_body(),
                "Origin: https://evil.test\r\nIdempotency-Key: k1\r\n",
            ),
        )
        .await;
        assert_eq!(code, 403);
        assert_eq!(body["error"]["code"], json!("ORIGIN_FORBIDDEN"));

        // Strict schema failures are 422.
        let (code, _) = serve(
            ports(false, false),
            post(
                path,
                r#"{"expectedOfferVersion":0,"expectedCandidateVersion":2,"input":{"name":"Monthly THB","countryCode":"TH","currency":"THB","frequency":"monthly"}}"#,
                "Idempotency-Key: k1\r\n",
            ),
        )
        .await;
        assert_eq!(code, 422);
        let (code, _) = serve(
            ports(false, false),
            post(
                path,
                r#"{"expectedOfferVersion":3,"expectedCandidateVersion":2,"input":{"name":"Monthly THB","countryCode":"TH","currency":"THB","frequency":"daily"}}"#,
                "Idempotency-Key: k1\r\n",
            ),
        )
        .await;
        assert_eq!(code, 422);

        // Invalid JSON maps to INVALID_JSON.
        let (code, body) = serve(
            ports(false, false),
            post(path, "not-json", "Idempotency-Key: k1\r\n"),
        )
        .await;
        assert_eq!(code, 422);
        assert_eq!(body["error"]["code"], json!("INVALID_JSON"));

        // Retained-engine 404 and 503 pass through.
        let (code, body) = serve(
            ports(false, true),
            post(path, &valid_body(), "Idempotency-Key: k1\r\n"),
        )
        .await;
        assert_eq!(code, 404);
        assert_eq!(body["error"]["code"], json!("HIRE_HANDOFF_NOT_FOUND"));
        let (code, body) = serve(
            ports(true, false),
            post(path, &valid_body(), "Idempotency-Key: k1\r\n"),
        )
        .await;
        assert_eq!(code, 503);
        assert_eq!(
            body["error"]["code"],
            json!("PEOPLE_PAYROLL_HIRE_PAY_GROUP_UNAVAILABLE")
        );
    }
}
