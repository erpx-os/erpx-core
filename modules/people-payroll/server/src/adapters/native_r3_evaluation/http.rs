//! Owner-local axum ingress for `GET|POST .../people/evaluation[...]`. The
//! route table, Origin/`Idempotency-Key` rules, `{data: ...}` envelope and
//! `Cache-Control` mirror the retired Next route; People-owned reads run
//! with SQLx in `postgres`, workspace/AI/commands are composition ports.

use super::application::{
    EvaluationAiPort, EvaluationCommandPort, EvaluationRead, EvaluationWorkspacePort,
};
use super::domain::{
    EvaluationActor, EvaluationCommandKind, EvaluationTarget, MAX_BODY, MAX_KEY,
    assessment_not_found, command_not_found, configuration_invalid, endpoint_not_found,
    evidence_not_found, invalid, not_found, origin_forbidden, valid_id, valid_origin,
    valid_slug,
};
use super::postgres::PgEvaluationRead;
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

/// Everything the owner needs to serve evaluation. Composition injects the
/// Pg reader plus workspace, AI and command ports.
pub struct EvaluationPorts {
    pub read: Arc<dyn EvaluationRead>,
    pub workspace: Arc<dyn EvaluationWorkspacePort>,
    pub ai: Arc<dyn EvaluationAiPort>,
    pub command: Arc<dyn EvaluationCommandPort>,
}

impl EvaluationPorts {
    pub fn with_pg(
        pool: DatabasePool,
        workspace: Arc<dyn EvaluationWorkspacePort>,
        ai: Arc<dyn EvaluationAiPort>,
        command: Arc<dyn EvaluationCommandPort>,
    ) -> Arc<Self> {
        Arc::new(Self {
            read: Arc::new(PgEvaluationRead::new(pool)),
            workspace,
            ai,
            command,
        })
    }
}

type EvaluationTargets = BTreeMap<(String, String), (EvaluationTarget, Arc<EvaluationPorts>)>;

struct AppState {
    targets: EvaluationTargets,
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

fn actor(headers: &HeaderMap) -> Result<EvaluationActor, BusinessError> {
    let permissions = unique(headers, CONTEXT_PERMISSIONS)?
        .map(|raw| {
            raw.split(',')
                .map(|p| p.trim().to_owned())
                .filter(|p| !p.is_empty())
                .collect()
        })
        .unwrap_or_default();
    Ok(EvaluationActor {
        company_id: required(headers, CONTEXT_COMPANY)?,
        user_id: required(headers, CONTEXT_USER)?,
        assignment_id: required(headers, CONTEXT_ASSIGNMENT)?,
        permissions,
    })
}

fn configure(
    entries: impl IntoIterator<Item = (EvaluationTarget, Arc<EvaluationPorts>)>,
) -> Result<EvaluationTargets, BusinessError> {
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

fn finish(targets: BTreeMap<(String, String), (EvaluationTarget, Arc<EvaluationPorts>)>) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/people/evaluation",
            get(workspace).post(command_root),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/evaluation/compare",
            get(workspace),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/evaluation/assessments/{id}",
            get(detail),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/evaluation/evidence/{id}",
            get(evidence),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/evaluation/ai/{id}",
            get(ai_status),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/evaluation/{*rest}",
            get(unknown_get).post(command),
        )
        .with_state(Arc::new(AppState { targets }))
}

/// Router for the lead to mount on the private native People Payroll axum
/// service. Each target carries its evaluation ports.
pub fn router(
    targets: Vec<(EvaluationTarget, Arc<EvaluationPorts>)>,
) -> Result<Router, BusinessError> {
    Ok(finish(configure(targets)?))
}

/// Reader-injection path used by owner-local contract tests.
pub fn router_with_ports(
    targets: Vec<(EvaluationTarget, Arc<EvaluationPorts>)>,
) -> Result<Router, BusinessError> {
    router(targets)
}

fn ports_for<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a (EvaluationTarget, Arc<EvaluationPorts>), BusinessError> {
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

fn query_value(query: Option<&str>) -> Value {
    let mut map = serde_json::Map::new();
    if let Some(query) = query {
        for pair in query.split('&') {
            if let Some((key, value)) = pair.split_once('=') {
                map.insert(
                    key.to_owned(),
                    json!(value.replace('+', " ").replace("%20", " ")),
                );
            }
        }
    }
    Value::Object(map)
}

async fn workspace(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let query = query_value(request.uri().query());
    let result = async {
        let (_, ports) = ports_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        ports.workspace.workspace(&who, &query).await
    }
    .await;
    match result {
        Ok(value) => ok(value),
        Err(error) => error_response(error),
    }
}

async fn detail(
    State(state): State<Arc<AppState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let (_, ports) = ports_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        if !valid_id(&id) {
            return Err(assessment_not_found());
        }
        ports
            .read
            .detail(&who, &id)
            .await?
            .ok_or_else(assessment_not_found)
    }
    .await;
    match result {
        Ok(value) => ok(value),
        Err(error) => error_response(error),
    }
}

async fn evidence(
    State(state): State<Arc<AppState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let (_, ports) = ports_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        if !valid_id(&id) {
            return Err(evidence_not_found());
        }
        ports
            .read
            .evidence(&who, &id)
            .await?
            .ok_or_else(evidence_not_found)
    }
    .await;
    match result {
        Ok(value) => ok(value),
        Err(error) => error_response(error),
    }
}

async fn ai_status(
    State(state): State<Arc<AppState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let (_, ports) = ports_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        if !valid_id(&id) {
            return Err(endpoint_not_found());
        }
        ports.ai.status(&who, &id).await
    }
    .await;
    match result {
        Ok(value) => ok(value),
        Err(error) => error_response(error),
    }
}

async fn unknown_get(
    State(state): State<Arc<AppState>>,
    Path((slug, _rest)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let _ = ports_for(&state, &headers, &slug)?;
        let _ = actor(&headers)?;
        Err::<Value, BusinessError>(endpoint_not_found())
    }
    .await;
    match result {
        Ok(value) => ok(value),
        Err(error) => error_response(error),
    }
}

async fn run_command(
    state: &AppState,
    slug: &str,
    rest: &str,
    headers: &HeaderMap,
    request: Request,
) -> Result<Value, BusinessError> {
    let (target, ports) = ports_for(state, headers, slug)?;
    if let Some(origin) = unique(headers, ORIGIN_HEADER)? && origin != target.origin {
        return Err(origin_forbidden());
    }
    let key = unique(headers, KEY_HEADER)?
        .filter(|key| !key.is_empty() && key.len() <= MAX_KEY)
        .ok_or_else(|| invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required."))?
        .to_owned();
    let who = actor(headers)?;
    let segments: Vec<&str> = rest.split('/').filter(|s| !s.is_empty()).collect();
    let Some((kind, has_id)) = EvaluationCommandKind::from_path(&segments) else {
        return Err(command_not_found());
    };
    let id = if has_id {
        let candidate = segments[1];
        if !valid_id(candidate) {
            return Err(command_not_found());
        }
        Some(candidate.to_owned())
    } else {
        None
    };
    let bytes = to_bytes(request.into_body(), MAX_BODY)
        .await
        .map_err(|_| invalid("VALIDATION_FAILED", "Invalid evaluation request body."))?;
    let body: Value = serde_json::from_slice(&bytes)
        .map_err(|_| invalid("VALIDATION_FAILED", "Invalid evaluation request body."))?;
    ports
        .command
        .command(&who, kind, id.as_deref(), &body, &key)
        .await
}

async fn command(
    State(state): State<Arc<AppState>>,
    Path((slug, rest)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    match run_command(&state, &slug, &rest, &headers, request).await {
        Ok(value) => ok(value),
        Err(error) => error_response(error),
    }
}

async fn command_root(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    match run_command(&state, &slug, "", &headers, request).await {
        Ok(value) => ok(value),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::super::application::EvaluationFuture;
    use super::super::domain::unavailable;
    use super::*;

    struct FakeRead {
        detail: Option<Value>,
        evidence: Option<Value>,
    }
    impl EvaluationRead for FakeRead {
        fn definitions<'a>(&'a self, _: &'a str) -> EvaluationFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(vec![]) })
        }
        fn assessments<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: &'a str,
        ) -> EvaluationFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(vec![]) })
        }
        fn detail<'a>(
            &'a self,
            _: &'a EvaluationActor,
            _: &'a str,
        ) -> EvaluationFuture<'a, Option<Value>> {
            let detail = self.detail.clone();
            Box::pin(async move { Ok(detail) })
        }
        fn evidence<'a>(
            &'a self,
            _: &'a EvaluationActor,
            _: &'a str,
        ) -> EvaluationFuture<'a, Option<Value>> {
            let evidence = self.evidence.clone();
            Box::pin(async move { Ok(evidence) })
        }
    }

    struct FakeWorkspace;
    impl EvaluationWorkspacePort for FakeWorkspace {
        fn workspace<'a>(
            &'a self,
            _: &'a EvaluationActor,
            query: &'a Value,
        ) -> EvaluationFuture<'a, Value> {
            let query = query.clone();
            Box::pin(async move { Ok(json!({"workspace": true, "query": query})) })
        }
    }

    struct FakeAi;
    impl EvaluationAiPort for FakeAi {
        fn status<'a>(
            &'a self,
            _: &'a EvaluationActor,
            id: &'a str,
        ) -> EvaluationFuture<'a, Value> {
            let id = id.to_owned();
            Box::pin(async move { Ok(json!({"id": id, "state": "idle"})) })
        }
    }

    struct FakeCommand;
    impl EvaluationCommandPort for FakeCommand {
        fn command<'a>(
            &'a self,
            _: &'a EvaluationActor,
            kind: EvaluationCommandKind,
            id: Option<&'a str>,
            _: &'a Value,
            _: &'a str,
        ) -> EvaluationFuture<'a, Value> {
            let id = id.map(str::to_owned);
            Box::pin(async move { Ok(json!({"kind": format!("{kind:?}"), "id": id})) })
        }
    }

    struct DownCommand;
    impl EvaluationCommandPort for DownCommand {
        fn command<'a>(
            &'a self,
            _: &'a EvaluationActor,
            _: EvaluationCommandKind,
            _: Option<&'a str>,
            _: &'a Value,
            _: &'a str,
        ) -> EvaluationFuture<'a, Value> {
            Box::pin(async move { Err(unavailable()) })
        }
    }

    fn ports(command: Arc<dyn EvaluationCommandPort>) -> Arc<EvaluationPorts> {
        Arc::new(EvaluationPorts {
            read: Arc::new(FakeRead {
                detail: Some(json!({"assessment": {"id": "as-1"}})),
                evidence: Some(json!({"id": "ev-1"})),
            }),
            workspace: Arc::new(FakeWorkspace),
            ai: Arc::new(FakeAi),
            command,
        })
    }

    fn target() -> EvaluationTarget {
        EvaluationTarget {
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

    async fn serve(ports: Arc<EvaluationPorts>, raw: String) -> (u16, Value) {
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
        "Host: acme.test\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-user: u-1\r\nx-erpx-context-assignment: a-1\r\n"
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
    async fn get_dispatch_and_unknown_paths_are_stable() {
        let base = "/api/v1/holdings/acme/people/evaluation";
        let (code, body) = serve(
            ports(Arc::new(FakeCommand)),
            format!(
                "GET {base}?cycleId=c-1 HTTP/1.1\r\n{}Connection: close\r\n\r\n",
                headers()
            ),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["query"]["cycleId"], json!("c-1"));

        let (code, body) = serve(
            ports(Arc::new(FakeCommand)),
            format!(
                "GET {base}/assessments/as-1 HTTP/1.1\r\n{}Connection: close\r\n\r\n",
                headers()
            ),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["assessment"]["id"], json!("as-1"));

        let (code, body) = serve(
            ports(Arc::new(FakeCommand)),
            format!(
                "GET {base}/assessments/as-9/extra HTTP/1.1\r\n{}Connection: close\r\n\r\n",
                headers()
            ),
        )
        .await;
        assert_eq!(code, 404);
        assert_eq!(
            body["error"]["message"],
            json!("Evaluation endpoint not found.")
        );

        let (code, body) = serve(
            ports(Arc::new(FakeCommand)),
            format!(
                "GET {base}/ai/as-1 HTTP/1.1\r\n{}Connection: close\r\n\r\n",
                headers()
            ),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["state"], json!("idle"));
    }

    #[tokio::test]
    async fn post_requires_key_and_dispatches_kinds() {
        let base = "/api/v1/holdings/acme/people/evaluation";
        let no_key = format!(
            "POST {base}/assessments/as-1/save HTTP/1.1\r\n{}Content-Length: 2\r\nConnection: close\r\n\r\n{{}}",
            headers()
        );
        let (code, body) = serve(ports(Arc::new(FakeCommand)), no_key).await;
        assert_eq!(code, 422);
        assert_eq!(body["error"]["code"], json!("COMMAND_KEY_REQUIRED"));

        let unknown = format!(
            "POST {base}/bogus HTTP/1.1\r\n{}Idempotency-Key: k1\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}",
            headers()
        );
        let (code, body) = serve(ports(Arc::new(FakeCommand)), unknown).await;
        assert_eq!(code, 404);
        assert_eq!(
            body["error"]["message"],
            json!("Evaluation command not found.")
        );

        let go = format!(
            "POST {base}/assessments/as-1/transition HTTP/1.1\r\n{}Idempotency-Key: k1\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}",
            headers()
        );
        let (code, body) = serve(ports(Arc::new(FakeCommand)), go).await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["kind"], json!("TransitionAssessment"));
        assert_eq!(body["data"]["id"], json!("as-1"));

        let (code, _) = serve(ports(Arc::new(DownCommand)), format!(
            "POST {base}/criteria HTTP/1.1\r\n{}Idempotency-Key: k1\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}",
            headers()
        ))
        .await;
        assert_eq!(code, 503);
    }

    #[tokio::test]
    async fn census_get_compare_and_evidence_dispatch() {
        let base = "/api/v1/holdings/acme/people/evaluation";
        let (code, body) = serve(
            ports(Arc::new(FakeCommand)),
            format!(
                "GET {base}/compare?year=2026 HTTP/1.1\r\n{}Connection: close\r\n\r\n",
                headers()
            ),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["query"]["year"], json!("2026"));

        let (code, body) = serve(
            ports(Arc::new(FakeCommand)),
            format!(
                "GET {base}/evidence/ev-1 HTTP/1.1\r\n{}Connection: close\r\n\r\n",
                headers()
            ),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["id"], json!("ev-1"));
    }

    #[tokio::test]
    async fn census_all_eleven_post_subpaths_dispatch() {
        let base = "/api/v1/holdings/acme/people/evaluation";
        let cases: Vec<(&str, &str, Option<&str>)> = vec![
            ("/criteria", "SaveDefinition", None),
            ("/market-import", "ImportMarket", None),
            ("/assessments", "CreateAssessment", None),
            ("/assessments/as-1/save", "SaveAssessment", Some("as-1")),
            (
                "/assessments/as-1/transition",
                "TransitionAssessment",
                Some("as-1"),
            ),
            ("/assessments/as-1/evidence", "AddEvidence", Some("as-1")),
            (
                "/assessments/as-1/compensation",
                "CreateCompensationDraft",
                Some("as-1"),
            ),
            ("/basis/en-1", "ConfirmPayBasis", Some("en-1")),
            (
                "/compensation/dr-1/approve",
                "ApproveCompensation",
                Some("dr-1"),
            ),
            (
                "/compensation/dr-1/cancel",
                "CancelCompensation",
                Some("dr-1"),
            ),
            ("/ai", "QueueAi", None),
        ];
        for (suffix, kind, id) in cases {
            let (code, body) = serve(
                ports(Arc::new(FakeCommand)),
                format!(
                    "POST {base}{suffix} HTTP/1.1\r\n{}Idempotency-Key: k1\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}",
                    headers()
                ),
            )
            .await;
            assert_eq!(code, 200, "{suffix}");
            assert_eq!(body["data"]["kind"], json!(kind), "{suffix}");
            assert_eq!(
                body["data"]["id"],
                id.map(Value::from).unwrap_or(Value::Null),
                "{suffix}"
            );
        }
    }

    #[tokio::test]
    async fn census_post_negatives_match_the_retired_route() {
        let base = "/api/v1/holdings/acme/people/evaluation";
        // Bare POST has no command subpath: TS 404 command-not-found.
        let (code, body) = serve(
            ports(Arc::new(FakeCommand)),
            format!("POST {base} HTTP/1.1\r\n{}Idempotency-Key: k1\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}", headers()),
        )
        .await;
        assert_eq!(code, 404);
        assert_eq!(
            body["error"]["message"],
            json!("Evaluation command not found.")
        );

        // Foreign Origin is rejected before dispatch.
        let (code, body) = serve(
            ports(Arc::new(FakeCommand)),
            format!("POST {base}/criteria HTTP/1.1\r\n{}Origin: https://evil.test\r\nIdempotency-Key: k1\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}", headers()),
        )
        .await;
        assert_eq!(code, 403);
        assert_eq!(body["error"]["code"], json!("ORIGIN_FORBIDDEN"));

        // Malformed JSON body is a validation failure.
        let (code, body) = serve(
            ports(Arc::new(FakeCommand)),
            format!("POST {base}/criteria HTTP/1.1\r\n{}Idempotency-Key: k1\r\nContent-Length: 1\r\nConnection: close\r\n\r\nx", headers()),
        )
        .await;
        assert_eq!(code, 422);
        assert_eq!(body["error"]["code"], json!("VALIDATION_FAILED"));
    }
}
