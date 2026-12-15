//! Consolidated axum ingress for the exact retired route
//! `GET|POST /api/v1/holdings/{holding_slug}/people/hire-handoffs/{id}/pay-groups`.
//!
//! Dispatch mirrors the retired handler in order. GET: work-context
//! headers, `people.manage` (`PERMISSION_REQUIRED`), Company scope
//! and accepted-source/read shaping in
//! `native_r3_people_core::hire_pay_group_workspace`, strict
//! `recruit.offers` purchase block and the deferred
//! `canCreatePayGroup` decision via `HireWorkspaceGatePort`
//! (`PgHireWorkspaceGate`), 200 `{data}`. POST: Origin first
//! (`ORIGIN_FORBIDDEN`), work-context headers,
//! `Idempotency-Key: COMMAND_KEY_REQUIRED`, strict
//! `hireHandoffPayGroupSchema` body, then the retained creation
//! engine on one serializable Holding unit
//! (`native_r3_hire_handoff_pay_group::PgHirePayGroupEngine`:
//! `leases()` fences — package settlement, hire command receipts,
//! Talent owner sources, hire people sources, queued authority,
//! scheduled features, Company purchase advisory/grant rows —
//! queued-command authority for `people.manage` then
//! `payroll.prepare`, production module activation, source row +
//! image witness, enforced purchase boundary, envelope-bound
//! replay/commit, finance flush, final authority/image re-reads),
//! 201 `{data}`. Every response carries
//! `Cache-Control: private, no-store`.
//!
//! This file owns only transport, target resolution and the GET
//! enrichment composition; SQL and lock semantics stay in the two
//! sibling engines named above, injected as ports. No TypeScript
//! SQL or fallback is added.

use crate::domain::native_r3_hire_pay_groups::{
    Actor, MAX_BODY, MAX_KEY, PATH, Target, can_create_gate_needed, command_key_required,
    configuration_invalid, enrich_workspace, has_permission, invalid, not_found, origin_forbidden,
    permission_required, valid_hire_pay_group, valid_id, valid_origin, valid_slug,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, get, header, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};

use super::native_r3_hire_handoff_pay_group::{
    HirePayGroupActor, HirePayGroupEnginePort, HireWorkspaceActor, HireWorkspaceGatePort,
    PgHirePayGroupEngine, PgHireWorkspaceGate,
};
use super::native_r3_people_core::{PgPeopleCoreRead, hire_pay_group_workspace};

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");
const CONTEXT_ROLE: HeaderName = HeaderName::from_static("x-erpx-context-role");
const CONTEXT_BRANCH: HeaderName = HeaderName::from_static("x-erpx-context-branch");
const CONTEXT_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-context-department");
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

pub type HirePayGroupsFuture<'a, T> =
    std::pin::Pin<Box<dyn std::future::Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// GET workspace read behind a port: retained
/// `hireHandoffWorkspace(actor, id, {strictProduct: true})` shaping
/// (people-core reader) plus strict purchase block and deferred
/// can-create decision (workspace gate). Defined here so this
/// transport module never names people-core-internal DTOs.
pub trait HireWorkspaceReadPort: Send + Sync {
    fn workspace<'a>(
        &'a self,
        actor: &'a Actor,
        handoff_id: &'a str,
    ) -> HirePayGroupsFuture<'a, Value>;
}

/// Production workspace reader over one Holding pool.
pub struct PgHireWorkspace {
    store: PgPeopleCoreRead,
    gate: PgHireWorkspaceGate,
}

impl PgHireWorkspace {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            store: PgPeopleCoreRead::new(pool.clone()),
            gate: PgHireWorkspaceGate::new(pool),
        }
    }
}

impl HireWorkspaceReadPort for PgHireWorkspace {
    fn workspace<'a>(&'a self, actor: &'a Actor, handoff_id: &'a str) -> HirePayGroupsFuture<'a, Value> {
        Box::pin(async move {
            let data = hire_pay_group_workspace(
                &self.store,
                &actor.company_id,
                handoff_id,
                actor.branch_id.as_deref(),
                actor.department_id.as_deref(),
                &actor.permissions,
            )
            .await?;
            let gate_actor = HireWorkspaceActor {
                company_id: actor.company_id.clone(),
                user_id: actor.user_id.clone(),
                assignment_id: actor.assignment_id.clone(),
                permissions: actor.permissions.clone(),
                role: actor.role.clone(),
                branch_id: actor.branch_id.clone(),
                department_id: actor.department_id.clone(),
            };
            let purchase = self.gate.hire_purchase(&gate_actor, handoff_id, true).await?;
            let can_create = if can_create_gate_needed(&data) {
                self.gate.hire_can_create(&gate_actor, handoff_id).await?
            } else {
                false
            };
            Ok(enrich_workspace(data, purchase, can_create))
        })
    }
}

/// Everything the consolidated route needs: the POST creation
/// engine and the GET workspace reader.
pub struct HirePayGroupsPorts {
    pub engine: Arc<dyn HirePayGroupEnginePort>,
    pub workspace: Arc<dyn HireWorkspaceReadPort>,
}

impl HirePayGroupsPorts {
    /// Production wiring over one Holding pool: retained creation
    /// engine plus the Pg workspace reader (people-core reads +
    /// workspace gate on the same pool).
    pub fn with_production_pg(pool: DatabasePool) -> Arc<Self> {
        Arc::new(Self {
            engine: Arc::new(PgHirePayGroupEngine::new(pool.clone())),
            workspace: Arc::new(PgHireWorkspace::new(pool)),
        })
    }

    /// Injection path for owner-local contract tests.
    pub fn with_ports(
        engine: Arc<dyn HirePayGroupEnginePort>,
        workspace: Arc<dyn HireWorkspaceReadPort>,
    ) -> Arc<Self> {
        Arc::new(Self { engine, workspace })
    }
}

struct AppState {
    targets: BTreeMap<(String, String), (Target, Arc<HirePayGroupsPorts>)>,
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
    let mut response = (
        status(error.kind),
        Json(json!({"error": {"code": error.code, "message": error.message}})),
    )
        .into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response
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

fn unique<'a>(headers: &'a HeaderMap, name: HeaderName) -> Result<Option<&'a str>, BusinessError> {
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
    unique(headers, name)?
        .filter(|v| valid_id(v))
        .ok_or_else(|| invalid("VALIDATION_FAILED", "Missing context header."))
        .map(str::to_owned)
}

fn optional(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    Ok(unique(headers, name)?
        .filter(|value| valid_id(value))
        .map(str::to_owned))
}

/// Bounded WorkContext from gateway headers. Company/user are
/// required identities; assignment stays optional here because GET
/// must not synthesize one (POST converts absence to the retained
/// `VALIDATION_FAILED` missing-header denial at dispatch).
fn actor(headers: &HeaderMap) -> Result<Actor, BusinessError> {
    let permissions = unique(headers, CONTEXT_PERMISSIONS)?
        .map(|raw| {
            raw.split(',')
                .map(|p| p.trim().to_owned())
                .filter(|p| !p.is_empty())
                .collect()
        })
        .unwrap_or_default();
    Ok(Actor {
        company_id: required(headers, CONTEXT_COMPANY)?,
        user_id: required(headers, CONTEXT_USER)?,
        assignment_id: optional(headers, CONTEXT_ASSIGNMENT)?,
        permissions,
        role: optional(headers, CONTEXT_ROLE)?,
        branch_id: optional(headers, CONTEXT_BRANCH)?,
        department_id: optional(headers, CONTEXT_DEPARTMENT)?,
    })
}

fn configure(
    entries: impl IntoIterator<Item = (Target, Arc<HirePayGroupsPorts>)>,
) -> Result<BTreeMap<(String, String), (Target, Arc<HirePayGroupsPorts>)>, BusinessError> {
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

/// Router for the lead to mount on the private native People
/// Payroll axum service. One exact path, GET workspace + POST
/// creation, each target carrying its ports.
pub fn router(
    targets: Vec<(Target, Arc<HirePayGroupsPorts>)>,
) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(PATH, get(get_workspace).post(create_pay_group))
        .with_state(Arc::new(AppState {
            targets: configure(targets)?,
        })))
}

fn ports_for<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a (Target, Arc<HirePayGroupsPorts>), BusinessError> {
    let host = unique(headers, header::HOST)?
        .filter(|host| !host.is_empty() && host.len() <= 253)
        .ok_or_else(not_found)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(not_found)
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
        .ok_or_else(command_key_required)
}

async fn body_value(request: Request) -> Result<Value, BusinessError> {
    let bytes = to_bytes(request.into_body(), MAX_BODY)
        .await
        .map_err(|_| invalid("VALIDATION_FAILED", "Invalid hire pay-group request body."))?;
    serde_json::from_slice(&bytes).map_err(|_| invalid("INVALID_JSON", "Use valid JSON."))
}

fn engine_actor(actor: &Actor) -> Result<HirePayGroupActor, BusinessError> {
    let assignment_id = actor
        .assignment_id
        .clone()
        .ok_or_else(|| invalid("VALIDATION_FAILED", "Missing context header."))?;
    Ok(HirePayGroupActor {
        company_id: actor.company_id.clone(),
        user_id: actor.user_id.clone(),
        assignment_id,
        permissions: actor.permissions.clone(),
        role: actor.role.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
    })
}

/// GET: retained `hireHandoffWorkspace(actor, id, {strictProduct: true})`.
/// Permission first (retained code, pre-checked here because the
/// people-core reader would otherwise answer its HR-settings code),
/// then Company scope + accepted-source shaping in the reader,
/// then the strict purchase block and, only when no receipt +
/// eligible + no same-currency groups, the can-create decision.
async fn get_workspace(
    State(state): State<Arc<AppState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (_target, ports) = ports_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        if !has_permission(&who, "people.manage") {
            return Err(permission_required());
        }
        if !valid_id(&id) {
            return Err(invalid("VALIDATION_FAILED", "Invalid hire handoff."));
        }
        Ok::<_, BusinessError>(ports.workspace.workspace(&who, &id).await?)
    }
    .await;
    match result {
        Ok(value) => respond(StatusCode::OK, value),
        Err(error) => error_response(error),
    }
}

/// POST: retained dispatch order — Origin, work context,
/// Idempotency-Key, strict body — then the sibling creation engine
/// (its own Company-HR/`payroll.prepare` authority, locks, purchase
/// boundary and envelope replay/commit run on one serializable
/// unit before any write is visible).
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
        let engine_who = engine_actor(&who)?;
        let key = command_key(&headers)?;
        let body = body_value(request).await?;
        if !valid_id(&id) || !valid_hire_pay_group(&body) {
            return Err(invalid(
                "VALIDATION_FAILED",
                "Invalid hire pay-group preparation.",
            ));
        }
        ports
            .engine
            .create_pay_group(&engine_who, &id, &body, &key)
            .await
    }
    .await;
    match result {
        Ok(value) => respond(StatusCode::CREATED, value),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::super::native_r3_hire_handoff_pay_group::HirePayGroupFuture;
    use super::*;

    struct FakeEngine;
    impl HirePayGroupEnginePort for FakeEngine {
        fn create_pay_group<'a>(
            &'a self,
            _: &'a HirePayGroupActor,
            handoff_id: &'a str,
            body: &'a Value,
            key: &'a str,
        ) -> HirePayGroupFuture<'a, Value> {
            let handoff_id = handoff_id.to_owned();
            let key = key.to_owned();
            let currency = body
                .pointer("/input/currency")
                .cloned()
                .unwrap_or(Value::Null);
            Box::pin(async move {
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
            Box::pin(async move { Ok(true) })
        }
    }

    struct FakeWorkspace;
    impl HireWorkspaceReadPort for FakeWorkspace {
        fn workspace<'a>(
            &'a self,
            actor: &'a Actor,
            handoff_id: &'a str,
        ) -> HirePayGroupsFuture<'a, Value> {
            let company_id = actor.company_id.clone();
            let handoff_id = handoff_id.to_owned();
            Box::pin(async move {
                Ok(json!({
                    "companyId": company_id,
                    "canCreatePayGroup": true,
                    "handoff": {"id": handoff_id, "currency": "THB"},
                    "receipt": null,
                    "payGroups": [],
                    "people": [],
                    "canConsume": true,
                    "purchase": {"newWork": true, "settleExisting": true, "history": true, "revision": 7}
                }))
            })
        }
    }

    fn ports() -> Arc<HirePayGroupsPorts> {
        HirePayGroupsPorts::with_ports(Arc::new(FakeEngine), Arc::new(FakeWorkspace))
    }

    fn target() -> Target {
        Target {
            host: "acme.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.test".into(),
        }
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, Value, String) {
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
        (code, serde_json::from_str(&body).unwrap_or(Value::Null), text)
    }

    async fn serve(raw: String) -> (u16, Value, String) {
        let router = router(vec![(target(), ports())]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let result = http(addr, raw).await;
        server.abort();
        result
    }

    const CONTEXT: &str = "x-erpx-context-company: acme-co\r\nx-erpx-context-user: u-1\r\nx-erpx-context-assignment: a-1\r\nx-erpx-context-permissions: people.manage,payroll.prepare\r\n";
    const PATH_URL: &str = "/api/v1/holdings/acme/people/hire-handoffs/handoff-1/pay-groups";

    fn get_request(extra: &str) -> String {
        format!(
            "GET {PATH_URL} HTTP/1.1\r\nHost: acme.test\r\n{CONTEXT}{extra}Connection: close\r\n\r\n"
        )
    }

    fn post_request(body: &str, extra: &str) -> String {
        format!(
            "POST {PATH_URL} HTTP/1.1\r\nHost: acme.test\r\n{CONTEXT}Content-Length: {}\r\nConnection: close\r\n{extra}\r\n{body}",
            body.len()
        )
    }

    fn valid_body() -> String {
        r#"{"expectedOfferVersion":3,"expectedCandidateVersion":2,"input":{"name":"Monthly THB","countryCode":"TH","currency":"THB","frequency":"monthly"}}"#.to_owned()
    }

    #[tokio::test]
    async fn get_answers_enriched_workspace_200() {
        let (code, body, head) = serve(get_request("")).await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["companyId"], json!("acme-co"));
        assert_eq!(body["data"]["handoff"]["id"], json!("handoff-1"));
        assert_eq!(body["data"]["canCreatePayGroup"], json!(true));
        assert_eq!(body["data"]["purchase"]["revision"], json!(7));
        assert_eq!(body["data"]["receipt"], Value::Null);
        assert!(head.to_lowercase().contains("cache-control: private, no-store"));
    }

    #[tokio::test]
    async fn get_without_people_manage_is_permission_required() {
        let raw = format!(
            "GET {PATH_URL} HTTP/1.1\r\nHost: acme.test\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-user: u-1\r\nConnection: close\r\n\r\n"
        );
        let (code, body, _) = serve(raw).await;
        assert_eq!(code, 403);
        assert_eq!(body["error"]["code"], json!("PERMISSION_REQUIRED"));
    }

    #[tokio::test]
    async fn post_dispatch_matches_the_retired_route() {
        let (code, body, _) = serve(post_request(&valid_body(), "Idempotency-Key: k1\r\n")).await;
        assert_eq!(code, 201);
        assert_eq!(body["data"]["id"], json!("paygrp-k1"));
        assert_eq!(body["data"]["handoffId"], json!("handoff-1"));
        assert_eq!(body["data"]["status"], json!("active"));
        assert_eq!(body["data"]["currency"], json!("THB"));

        let (code, body, _) = serve(post_request(&valid_body(), "")).await;
        assert_eq!(code, 422);
        assert_eq!(body["error"]["code"], json!("COMMAND_KEY_REQUIRED"));

        let (code, body, _) = serve(post_request(
            &valid_body(),
            "Origin: https://evil.test\r\nIdempotency-Key: k1\r\n",
        ))
        .await;
        assert_eq!(code, 403);
        assert_eq!(body["error"]["code"], json!("ORIGIN_FORBIDDEN"));

        let (code, body, _) = serve(post_request(
            r#"{"expectedOfferVersion":0,"expectedCandidateVersion":2,"input":{"name":"Monthly THB","countryCode":"TH","currency":"THB","frequency":"monthly"}}"#,
            "Idempotency-Key: k1\r\n",
        ))
        .await;
        assert_eq!(code, 422);
        assert_eq!(body["error"]["code"], json!("VALIDATION_FAILED"));
    }

    #[test]
    fn targets_must_be_exact_and_distinct() {
        assert!(router(vec![(target(), ports())]).is_ok());
        assert!(router(vec![(target(), ports()), (target(), ports())]).is_err());
        let mut bad = target();
        bad.origin = "http://acme.test".into();
        assert!(router(vec![(bad, ports())]).is_err());
    }
}

