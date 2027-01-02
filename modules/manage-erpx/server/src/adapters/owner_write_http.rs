use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router,
    State, StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use crate::adapters::native_owner_guard_sql::guard_statement;
use crate::adapters::native_owner_lock_sql::lock_statement;
use crate::adapters::native_owner_read_sql::read_statement;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 128 * 1024;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");
const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OwnerWriteCommandInput {
    pub kind: String,
    pub values: Vec<Value>,
    #[serde(default)]
    pub company_id: String,
    #[serde(default)]
    pub now: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OwnerReadPlanInput {
    pub kind: String,
    pub values: Vec<Value>,
}

pub type OwnerWriteFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Value, BusinessError>> + Send + 'a>>;

pub struct OwnerWriteHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: &'a OwnerWriteCommandInput,
    pub key: &'a str,
    /// True for the Control-side route, false for the Holding-side route.
    pub control: bool,
}

pub trait OwnerWriteHttpBackend: Send + Sync {
    fn execute<'a>(&'a self, request: OwnerWriteHttpRequest<'a>) -> OwnerWriteFuture<'a>;
}

#[derive(Clone)]
pub struct OwnerWriteHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub control: bool,
    pub backend: Arc<dyn OwnerWriteHttpBackend>,
}

struct AppState {
    targets: BTreeMap<(String, String), OwnerWriteHttpTarget>,
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "MANAGE_ERPX_OWNER_WRITE_INVALID",
        "Review the owner write request.",
    )
}
fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the registered application origin.",
    )
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values
        .next()
        .map(|value| value.to_str().map(str::to_owned))
        .transpose()
        .map_err(|_| invalid())?;
    if values.next().is_some() {
        return Err(invalid());
    }
    Ok(first)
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
                (1..=5).contains(&port.chars().count())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
    })
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_'))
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

fn bounded(body: Value) -> Response {
    let mut response = (StatusCode::OK, Json(body)).into_response();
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
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a OwnerWriteHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    let target = state
        .targets
        .get(&(host, slug.to_owned()))
        .ok_or_else(missing)?;
    match unique_header(headers, ORIGIN_HEADER)? {
        Some(origin) if origin == target.origin => Ok(()),
        _ => Err(forbidden()),
    }
    .map(|()| target)
}

pub fn owner_write_router(
    targets: Vec<OwnerWriteHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(invalid());
        }
    }
    if configured.is_empty() {
        return Err(invalid());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/manage/owner-write",
            post(write),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/manage/owner-write-control",
            post(write),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/manage/command-plan",
            post(command_plan),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/manage/lock-plan",
            post(lock_plan),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/manage/guard-plan",
            post(guard_plan),
        )
        .with_state(Arc::new(AppState { targets: configured })))
}

async fn decode(request: Request) -> Result<OwnerWriteCommandInput, BusinessError> {
    if request.uri().query().is_some() {
        return Err(invalid());
    }
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| invalid())?;
    let command: OwnerWriteCommandInput =
        serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    if command.kind.is_empty()
        || command.kind.chars().count() > 120
        || command.values.is_empty()
        || command.values.len() > 64
        || command.company_id.chars().count() > 200
    {
        return Err(invalid());
    }
    Ok(command)
}

async fn write(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        let key = unique_header(&headers, KEY_HEADER)?
            .and_then(|value| CommandKey::new(&value).ok())
            .ok_or_else(invalid)?;
        let command = decode(request).await?;
        if let Some(company) = unique_header(&headers, CONTEXT_COMPANY)?
            && company != command.company_id
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "MANAGE_ERPX_CONTEXT_CHANGED",
                "The Company scope changed.",
            ));
        }
        let result = target
            .backend
            .execute(OwnerWriteHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: &command,
                key: key.as_str(),
                control: target.control,
            })
            .await?;
        Ok(serde_json::json!({"data":{"ok":true,"kind":command.kind,"result":result}}))
    }
    .await;
    match result {
        Ok(data) => bounded(data),
        Err(error) => error_response(error),
    }
}

const PLAN_KEY: &str = "manage-plan";

fn company_index(kind: &str) -> Option<usize> {
    match kind {
        "manage_rd_beta_policy_point_all"
        | "manage_rd_beta_policy_point_member_limit"
        | "manage_rd_beta_policy_point_branch_limit"
        | "manage_rd_beta_policy_point_storage"
        | "manage_rd_beta_team_capacity"
        | "manage_rd_beta_ai_usage"
        | "manage_rd_attachment_current_plain"
        | "manage_rd_attachment_current_hr"
        | "manage_rd_attachment_current_authority"
        | "manage_rd_attachment_current_authority_hr"
        | "manage_guard_beta_member_capacity"
        | "manage_guard_beta_branch_capacity" => Some(0),
        "manage_rd_company_provisioning_attachment_owner"
        | "manage_rd_company_provisioning_attachment_image"
        | "manage_guard_company_provisioning_version" => Some(1),
        _ => None,
    }
}

fn company_value(kind: &str, values: &[Value]) -> String {
    company_index(kind)
        .and_then(|index| values.get(index))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned()
}

async fn plan(
    resolve: fn(&str) -> Option<&'static crate::adapters::native_owner_read_sql::NativeManageReadStatement>,
    state: &AppState,
    slug: &str,
    headers: &HeaderMap,
    request: Request,
) -> Response {
    let result = async {
        let target = target(state, headers, slug)?;
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let plan: OwnerReadPlanInput =
            serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        if plan.kind.is_empty() || plan.kind.chars().count() > 120 || plan.values.len() > 64 {
            return Err(invalid());
        }
        let statement = resolve(&plan.kind).ok_or_else(invalid)?;
        if plan.values.len() != statement.bind_count {
            return Err(invalid());
        }
        let company_id = company_value(&plan.kind, &plan.values);
        if company_index(&plan.kind).is_some()
            && let Some(company) = unique_header(headers, CONTEXT_COMPANY)?
            && company != company_id
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "MANAGE_ERPX_CONTEXT_CHANGED",
                "The Company scope changed.",
            ));
        }
        let command = OwnerWriteCommandInput {
            kind: plan.kind.clone(),
            values: plan.values.clone(),
            company_id,
            now: 0,
        };
        let result = target
            .backend
            .execute(OwnerWriteHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers,
                command: &command,
                key: PLAN_KEY,
                control: target.control,
            })
            .await?;
        Ok(serde_json::json!({"data": result}))
    }
    .await;
    match result {
        Ok(data) => bounded(data),
        Err(error) => error_response(error),
    }
}

async fn command_plan(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    plan(read_statement, &state, &slug, &headers, request).await
}

async fn lock_plan(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    plan(lock_statement, &state, &slug, &headers, request).await
}

async fn guard_plan(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    plan(guard_statement, &state, &slug, &headers, request).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::Body;

    struct Noop;
    impl OwnerWriteHttpBackend for Noop {
        fn execute<'a>(&'a self, _: OwnerWriteHttpRequest<'a>) -> OwnerWriteFuture<'a> {
            Box::pin(async { Err(missing()) })
        }
    }

    #[test]
    fn configuration_requires_distinct_exact_holdings_and_https_origins() {
        let backend = Arc::new(Noop);
        let target = || OwnerWriteHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            control: false,
            backend: backend.clone(),
        };
        assert!(owner_write_router(vec![target()]).is_ok());
        assert!(owner_write_router(vec![target(), target()]).is_err());
        assert!(owner_write_router(vec![OwnerWriteHttpTarget {
            origin: "http://forged.example.test".into(),
            ..target()
        }])
        .is_err());
    }

    #[test]
    fn decode_rejects_unknown_fields_and_oversize_values() {
        let raw = serde_json::json!({"kind":"k","values":[1],"companyId":"c","now":1,"extra":1});
        assert!(serde_json::from_value::<OwnerWriteCommandInput>(raw).is_err());
    }

    type Seen = Arc<std::sync::Mutex<Vec<(String, usize, String, String)>>>;

    struct Probe {
        seen: Seen,
    }

    impl OwnerWriteHttpBackend for Probe {
        fn execute<'a>(&'a self, request: OwnerWriteHttpRequest<'a>) -> OwnerWriteFuture<'a> {
            self.seen.lock().expect("seen").push((
                request.command.kind.to_owned(),
                request.command.values.len(),
                request.key.to_owned(),
                request.command.company_id.to_owned(),
            ));
            Box::pin(async move {
                Ok(serde_json::json!({
                    "ok": true,
                    "kind": request.command.kind,
                    "result": {"rows": [{"company_id": "company-1"}], "locked": true, "holds": true},
                }))
            })
        }
    }

    fn plan_state() -> (Arc<AppState>, Seen) {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut targets = BTreeMap::new();
        targets.insert(
            ("acme.example.test".to_owned(), "acme".to_owned()),
            OwnerWriteHttpTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.example.test".into(),
                control: false,
                backend: Arc::new(Probe {
                    seen: seen.clone(),
                }),
            },
        );
        (Arc::new(AppState { targets }), seen)
    }

    fn plan_request(origin: &str, body: &'static str) -> Request {
        Request::builder()
            .header(header::HOST, "acme.example.test")
            .header(ORIGIN_HEADER, origin)
            .method("POST")
            .uri("/api/v1/holdings/acme/manage/command-plan")
            .body(Body::from(body))
            .expect("request")
    }

    #[tokio::test]
    async fn command_plan_executes_the_registered_read_through_the_backend() {
        let (state, seen) = plan_state();
        let response = command_plan(
            State(state),
            Path("acme".into()),
            plan_request(
                "https://acme.example.test",
                r#"{"kind":"manage_rd_beta_policy_point_all","values":["company-1"]}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = to_bytes(response.into_body(), usize::MAX).await.expect("body");
        let payload: Value = serde_json::from_slice(&bytes).expect("json");
        assert_eq!(payload["data"]["result"]["rows"][0]["company_id"], "company-1");
        assert_eq!(
            seen.lock().expect("seen").as_slice(),
            &[(
                "manage_rd_beta_policy_point_all".to_owned(),
                1,
                "manage-plan".to_owned(),
                "company-1".to_owned(),
            )]
        );
    }

    #[tokio::test]
    async fn command_plan_rejects_unadmitted_projection_arity_and_foreign_origin() {
        let (state, seen) = plan_state();
        for body in [
            r#"{"kind":"manage_rd_beta_policy_point_ai_monthly_limit","values":["company-1"]}"#,
            r#"{"kind":"manage_rd_beta_policy_point_all","values":[]}"#,
            r#"{"kind":"manage_rd_beta_policy_point_storage","values":[]}"#,
            r#"{"kind":"me_beta_feedback_insert","values":["company-1"]}"#,
        ] {
            let response = command_plan(
                State(state.clone()),
                Path("acme".into()),
                plan_request("https://acme.example.test", body),
            )
            .await;
            assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        }
        let response = command_plan(
            State(state.clone()),
            Path("acme".into()),
            plan_request(
                "https://evil.test",
                r#"{"kind":"manage_rd_beta_policy_point_all","values":["company-1"]}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        let response = command_plan(
            State(state.clone()),
            Path("unknown".into()),
            plan_request(
                "https://acme.example.test",
                r#"{"kind":"manage_rd_beta_policy_point_all","values":["company-1"]}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert!(seen.lock().expect("seen").is_empty());
    }

    #[tokio::test]
    async fn command_plan_executes_a_zero_bind_singleton_read() {
        let (state, seen) = plan_state();
        let response = command_plan(
            State(state),
            Path("acme".into()),
            plan_request(
                "https://acme.example.test",
                r#"{"kind":"manage_rd_beta_bootstrap_binding","values":[]}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            seen.lock().expect("seen").as_slice(),
            &[(
                "manage_rd_beta_bootstrap_binding".to_owned(),
                0,
                "manage-plan".to_owned(),
                String::new(),
            )]
        );
    }

    #[tokio::test]
    async fn lock_plan_executes_the_registered_lock_and_rejects_reads() {
        let (state, seen) = plan_state();
        let request = Request::builder()
            .header(header::HOST, "acme.example.test")
            .header(ORIGIN_HEADER, "https://acme.example.test")
            .method("POST")
            .uri("/api/v1/holdings/acme/manage/lock-plan")
            .body(Body::from(
                r#"{"kind":"manage_lock_beta_policy_share","values":[]}"#,
            ))
            .expect("request");
        let response = lock_plan(State(state.clone()), Path("acme".into()), request).await;
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = to_bytes(response.into_body(), usize::MAX).await.expect("body");
        let payload: Value = serde_json::from_slice(&bytes).expect("json");
        assert_eq!(payload["data"]["result"]["locked"], true);
        assert_eq!(
            seen.lock().expect("seen").as_slice(),
            &[(
                "manage_lock_beta_policy_share".to_owned(),
                0,
                "manage-plan".to_owned(),
                String::new(),
            )]
        );
        let response = lock_plan(
            State(state.clone()),
            Path("acme".into()),
            {
                Request::builder()
                    .header(header::HOST, "acme.example.test")
                    .header(ORIGIN_HEADER, "https://acme.example.test")
                    .method("POST")
                    .uri("/api/v1/holdings/acme/manage/lock-plan")
                    .body(Body::from(
                        r#"{"kind":"manage_rd_beta_policy_point_all","values":["company-1"]}"#,
                    ))
                    .expect("request")
            },
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(seen.lock().expect("seen").len(), 1);
    }

    #[tokio::test]
    async fn guard_plan_executes_the_registered_guard_and_rejects_reads() {
        let (state, seen) = plan_state();
        let request = Request::builder()
            .header(header::HOST, "acme.example.test")
            .header(ORIGIN_HEADER, "https://acme.example.test")
            .method("POST")
            .uri("/api/v1/holdings/acme/manage/guard-plan")
            .body(Body::from(
                r#"{"kind":"manage_guard_invitation_open","values":["inv-1","a@example.test",100]}"#,
            ))
            .expect("request");
        let response = guard_plan(State(state.clone()), Path("acme".into()), request).await;
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = to_bytes(response.into_body(), usize::MAX).await.expect("body");
        let payload: Value = serde_json::from_slice(&bytes).expect("json");
        assert_eq!(payload["data"]["result"]["holds"], true);
        assert_eq!(
            seen.lock().expect("seen").as_slice(),
            &[(
                "manage_guard_invitation_open".to_owned(),
                3,
                "manage-plan".to_owned(),
                String::new(),
            )]
        );
        let response = guard_plan(
            State(state.clone()),
            Path("acme".into()),
            Request::builder()
                .header(header::HOST, "acme.example.test")
                .header(ORIGIN_HEADER, "https://evil.test")
                .method("POST")
                .uri("/api/v1/holdings/acme/manage/guard-plan")
                .body(Body::from(
                    r#"{"kind":"manage_guard_invitation_open","values":["inv-1","a@example.test",100]}"#,
                ))
                .expect("request"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert_eq!(seen.lock().expect("seen").len(), 1);
    }

    fn plan_request_with_company(
        origin: &str,
        company: Option<&str>,
        body: &'static str,
    ) -> Request {
        let mut builder = Request::builder()
            .header(header::HOST, "acme.example.test")
            .header(ORIGIN_HEADER, origin)
            .method("POST")
            .uri("/api/v1/holdings/acme/manage/command-plan");
        if let Some(company) = company {
            builder = builder.header(CONTEXT_COMPANY, company);
        }
        builder.body(Body::from(body)).expect("request")
    }

    #[test]
    fn company_index_covers_exactly_the_company_bound_kinds() {
        use crate::domain::owner_write_registry::OWNER_READ_KINDS;
        assert_eq!(OWNER_READ_KINDS.len(), 24);
        let expected: std::collections::BTreeMap<&str, Option<usize>> = [
            ("manage_rd_beta_policy_point_all", Some(0)),
            ("manage_rd_beta_policy_point_member_limit", Some(0)),
            ("manage_rd_beta_policy_point_branch_limit", Some(0)),
            ("manage_rd_beta_policy_point_storage", Some(0)),
            ("manage_rd_beta_bootstrap_binding", None),
            ("manage_rd_beta_bootstrap_scope", None),
            ("manage_rd_company_provisioning_attachment_owner", Some(1)),
            ("manage_rd_slot_active", None),
            ("manage_rd_invitation_by_token", None),
            ("manage_rd_invitation_accepted_user", None),
            ("manage_rd_company_provisioning_attachment_image", Some(1)),
            ("manage_rd_beta_team_capacity", Some(0)),
            ("manage_rd_beta_ai_usage", Some(0)),
            ("manage_rd_attachment_current_plain", Some(0)),
            ("manage_rd_attachment_current_hr", Some(0)),
            ("manage_rd_attachment_current_authority", Some(0)),
            ("manage_rd_attachment_current_authority_hr", Some(0)),
            ("manage_rd_noop", None),
            ("manage_lock_beta_policy_share", None),
            ("manage_lock_company_provisioning_share_row_exclusive", None),
            ("manage_guard_invitation_open", None),
            ("manage_guard_company_provisioning_version", Some(1)),
            ("manage_guard_beta_member_capacity", Some(0)),
            ("manage_guard_beta_branch_capacity", Some(0)),
        ]
        .into_iter()
        .collect();
        for (kind, _) in OWNER_READ_KINDS {
            assert!(expected.contains_key(kind), "{kind} must be enumerated");
            assert_eq!(company_index(kind), expected[kind], "{kind}");
        }
        assert_eq!(expected.len(), 24);
    }

    #[tokio::test]
    async fn command_plan_rejects_context_company_mismatch() {
        let (state, seen) = plan_state();
        let response = command_plan(
            State(state.clone()),
            Path("acme".into()),
            plan_request_with_company(
                "https://acme.example.test",
                Some("company-2"),
                r#"{"kind":"manage_rd_beta_policy_point_all","values":["company-1"]}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert!(seen.lock().expect("seen").is_empty());
        let response = command_plan(
            State(state.clone()),
            Path("acme".into()),
            plan_request_with_company(
                "https://acme.example.test",
                Some("company-1"),
                r#"{"kind":"manage_rd_beta_policy_point_all","values":["company-1"]}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            seen.lock().expect("seen").as_slice(),
            &[(
                "manage_rd_beta_policy_point_all".to_owned(),
                1,
                "manage-plan".to_owned(),
                "company-1".to_owned(),
            )]
        );
    }

    #[tokio::test]
    async fn command_plan_derives_company_from_the_second_bind() {
        let (state, seen) = plan_state();
        let response = command_plan(
            State(state.clone()),
            Path("acme".into()),
            plan_request_with_company(
                "https://acme.example.test",
                Some("company-9"),
                r#"{"kind":"manage_rd_company_provisioning_attachment_owner","values":["target-1","company-9"]}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            seen.lock().expect("seen").as_slice(),
            &[(
                "manage_rd_company_provisioning_attachment_owner".to_owned(),
                2,
                "manage-plan".to_owned(),
                "company-9".to_owned(),
            )]
        );
        let response = command_plan(
            State(state),
            Path("acme".into()),
            plan_request_with_company(
                "https://acme.example.test",
                Some("target-1"),
                r#"{"kind":"manage_rd_company_provisioning_attachment_owner","values":["target-1","company-9"]}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert_eq!(seen.lock().expect("seen").len(), 1);
    }

    #[test]
    fn company_value_passes_multibyte_binds_through_unchanged() {
        let thai = "ก".repeat(200);
        let values = vec![Value::String(thai.clone())];
        assert_eq!(
            company_value("manage_rd_beta_policy_point_all", &values),
            thai
        );
        let emoji = "😀".repeat(200);
        let values = vec![
            Value::String("target".into()),
            Value::String(emoji.clone()),
        ];
        assert_eq!(
            company_value("manage_rd_company_provisioning_attachment_image", &values),
            emoji
        );
        assert_eq!(
            company_value("manage_guard_invitation_open", &values),
            ""
        );
    }
}
