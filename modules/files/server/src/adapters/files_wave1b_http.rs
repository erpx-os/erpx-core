//! ONE owner-local axum command router for native Files writes.
//!
//! Transport facts only: typed kind allow-list, exact registered Host/Holding,
//! exact browser Origin, one Idempotency-Key, bounded JSON and error mapping.
//! The backend executes the write in a caller-owned serializable unit.
use crate::application::files_wave1b::{
    ActorContext, CommandResult, FilesCommandInput, actor_id_valid, context_mismatch, validate,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 256 * 1024;
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");
const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const PLAN_MODE: HeaderName = HeaderName::from_static("x-erpx-files-plan-mode");

pub type FilesCommandFuture<'a> =
    Pin<Box<dyn Future<Output = Result<CommandResult, BusinessError>> + Send + 'a>>;
pub type FilesCommandPlanFuture<'a> = Pin<
    Box<
        dyn Future<
                Output = Result<
                    Vec<crate::adapters::files_wave1b_postgres::PlannedStatement>,
                    BusinessError,
                >,
            > + Send
            + 'a,
    >,
>;

pub struct FilesCommandRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub input: &'a FilesCommandInput,
    pub key: &'a CommandKey,
}

pub type FilesPlanExecuteFuture<'a> =
    Pin<Box<dyn Future<Output = Result<serde_json::Value, BusinessError>> + Send + 'a>>;

pub struct FilesPlanExecuteRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: &'a str,
    pub sql: &'a str,
    pub values: &'a [serde_json::Value],
}

pub trait FilesPlanExecutePort: Send + Sync {
    fn execute_plan<'a>(
        &'a self,
        request: FilesPlanExecuteRequest<'a>,
    ) -> FilesPlanExecuteFuture<'a>;
}

pub trait FilesCommandBackend: Send + Sync {
    fn execute<'a>(&'a self, request: FilesCommandRequest<'a>) -> FilesCommandFuture<'a>;
    /// Caller-unit plan: owner SQL for the command plus its ledger, executed by
    /// the caller inside its open transaction.
    fn plan<'a>(&'a self, _request: FilesCommandRequest<'a>) -> FilesCommandPlanFuture<'a> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "FILES_COMMAND_PLAN_UNAVAILABLE",
                "The native Files command plan is unavailable.",
            ))
        })
    }
}

#[derive(Clone)]
pub struct FilesCommandTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn FilesCommandBackend>,
}

struct AppState {
    targets: BTreeMap<(String, String), FilesCommandTarget>,
    plan_executor: Option<Arc<dyn FilesPlanExecutePort>>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    BusinessError::invalid("FILES_COMMAND_INVALID", "Use one bounded Files command.")
}
fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the registered application origin.",
    )
}
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "FILES_COMMAND_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

pub(crate) fn unique_header(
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

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        !rest.is_empty()
            && !rest
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
    })
}
pub(crate) fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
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
fn bounded(body: serde_json::Value) -> Response {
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
) -> Result<&'a FilesCommandTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}
pub(crate) fn actor_context(
    headers: &HeaderMap,
) -> Result<ActorContext, BusinessError> {
    use crate::application::files_wave1b::unauthenticated;
    use erpx_platform_shared_server::public::CompanyId;
    let company = unique_header(headers, CONTEXT_COMPANY)?
        .filter(|value| actor_id_valid(value))
        .ok_or_else(unauthenticated)?;
    let user = unique_header(headers, CONTEXT_USER)?
        .filter(|value| actor_id_valid(value))
        .ok_or_else(unauthenticated)?;
    let assignment = unique_header(headers, CONTEXT_ASSIGNMENT)?
        .filter(|value| actor_id_valid(value))
        .ok_or_else(unauthenticated)?;
    let company = CompanyId::new(company).map_err(|_| unauthenticated())?;
    ActorContext::new(company, user, assignment)
}

fn check_body_company(actor: &ActorContext, input: &FilesCommandInput) -> Result<(), BusinessError> {
    if input.company_id != actor.company.as_str() {
        return Err(context_mismatch());
    }
    Ok(())
}

fn plan_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FILES_COMMAND_PLAN_UNAVAILABLE",
        "The native Files command plan is unavailable.",
    )
}

fn mutation_key(headers: &HeaderMap) -> Result<CommandKey, BusinessError> {
    unique_header(headers, KEY_HEADER)?
        .ok_or_else(|| {
            BusinessError::invalid(
                "COMMAND_KEY_REQUIRED",
                "Use a valid Idempotency-Key for this action.",
            )
        })
        .and_then(CommandKey::new)
}

/// Build the exact registered-Holding router. Every command proves Host,
/// Holding, browser Origin and one Idempotency-Key before the backend runs.
pub fn files_command_router(targets: Vec<FilesCommandTarget>) -> Result<Router, BusinessError> {
    files_command_router_with_plan_executor(targets, None)
}

pub fn files_command_router_with_plan_executor(
    targets: Vec<FilesCommandTarget>,
    plan_executor: Option<Arc<dyn FilesPlanExecutePort>>,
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
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/files/commands",
            post(command),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/files/command-plan",
            post(plan_command),
        )
        .with_state(Arc::new(AppState {
            targets: configured,
            plan_executor,
        })))
}

async fn command(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let headers = request.headers().clone();
        let origin = unique_header(&headers, header::ORIGIN)?.ok_or_else(forbidden)?;
        if origin != target.origin {
            return Err(forbidden());
        }
        let key = mutation_key(&headers)?;
        let actor = actor_context(&headers)?;
        if request.uri().query().is_some() {
            return Err(malformed());
        }
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| malformed())?;
        let input: FilesCommandInput = serde_json::from_slice(&bytes).map_err(|_| malformed())?;
        check_body_company(&actor, &input)?;
        validate(&input)?;
        target
            .backend
            .execute(FilesCommandRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                input: &input,
                key: &key,
            })
            .await
    }
    .await;
    match result {
        Ok(result) => bounded(serde_json::json!({"data": result})),
        Err(error) => error_response(error),
    }
}

async fn plan_command(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let headers = request.headers().clone();
        let origin = unique_header(&headers, header::ORIGIN)?.ok_or_else(forbidden)?;
        if origin != target.origin {
            return Err(forbidden());
        }
        let key = mutation_key(&headers)?;
        let actor = actor_context(&headers)?;
        if request.uri().query().is_some() {
            return Err(malformed());
        }
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| malformed())?;
        let input: FilesCommandInput = serde_json::from_slice(&bytes).map_err(|_| malformed())?;
        check_body_company(&actor, &input)?;
        let caller_unit_statements = match unique_header(&headers, PLAN_MODE)? {
            None => false,
            Some("statements") => true,
            Some(_) => return Err(malformed()),
        };
        let kind = input.kind.clone();
        let statements = target
            .backend
            .plan(FilesCommandRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                input: &input,
                key: &key,
            })
            .await?;
        if crate::domain::files_wave1b::guard_statement(&kind).is_some()
            && statements.len() == 1
            && statements[0]
                .sql
                .trim_start()
                .to_ascii_lowercase()
                .starts_with("insert into command_assertions")
        {
            return Ok(serde_json::json!({"statements": statements}));
        }
        if crate::domain::files_wave1b::is_read(&kind)
            && statements.len() == 1
            && crate::adapters::files_plan_execute::holds_transaction_lock(&statements[0].sql)
        {
            return Ok(serde_json::json!({"statements": statements}));
        }
        if caller_unit_statements
            && statements.len() == 1
            && crate::adapters::files_plan_execute::executable_read(&kind, &statements[0].sql)
        {
            return Ok(serde_json::json!({"statements": statements}));
        }
        if let Some(executor) = &state.plan_executor
            && statements.len() == 1
            && crate::adapters::files_plan_execute::executable_read(&kind, &statements[0].sql)
        {
            let rows = executor
                .execute_plan(FilesPlanExecuteRequest {
                    host: &target.host,
                    holding_slug: &target.holding_slug,
                    headers: &headers,
                    kind: &kind,
                    sql: &statements[0].sql,
                    values: &statements[0].values,
                })
                .await?;
            return Ok(serde_json::json!({"rows": rows}));
        }
        if !crate::domain::files_wave1b::is_read(&kind) && statements.len() > 1 {
            return Ok(serde_json::json!({"statements": statements}));
        }
        Err(plan_unavailable())
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Noop;
    impl FilesCommandBackend for Noop {
        fn execute<'a>(&'a self, _: FilesCommandRequest<'a>) -> FilesCommandFuture<'a> {
            Box::pin(async { Ok(CommandResult::default()) })
        }
    }

    #[test]
    fn configuration_requires_distinct_exact_holdings() {
        let backend = Arc::new(Noop);
        let target = || FilesCommandTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        };
        assert!(files_command_router(vec![target()]).is_ok());
        assert!(files_command_router(vec![target(), target()]).is_err());
        assert!(
            files_command_router(vec![FilesCommandTarget {
                origin: "http://acme.example.test".into(),
                ..target()
            }])
            .is_err()
        );
    }

    struct ProbeBackend;

    impl FilesCommandBackend for ProbeBackend {
        fn execute<'a>(&'a self, _: FilesCommandRequest<'a>) -> FilesCommandFuture<'a> {
            Box::pin(async { Ok(CommandResult::default()) })
        }

        fn plan<'a>(&'a self, request: FilesCommandRequest<'a>) -> FilesCommandPlanFuture<'a> {
            Box::pin(async move {
                let statement = |sql: &str| {
                    vec![crate::adapters::files_wave1b_postgres::PlannedStatement {
                        sql: sql.to_owned(),
                        values: request.input.values.clone(),
                    }]
                };
                match request.input.kind.as_str() {
                    "RD_FILES_SET_BY_ID" => Ok(statement(
                        "SELECT id,company_id FROM attachment_sets WHERE id=? AND company_id=?",
                    )),
                    "RD_FILES_SET_LOCK" => Ok(statement(
                        "SELECT state FROM attachment_sets WHERE id=? AND company_id=? FOR UPDATE",
                    )),
                    "RD_FILES_ADVISORY" => Ok(statement(
                        "SELECT pg_advisory_xact_lock(hashtextextended(?,0))",
                    )),
                    "SR_001" => Ok(statement(
                        "INSERT INTO attachments(id,company_id) VALUES(?,?)",
                    )),
                    "SR_002" => Ok((0..5)
                        .map(|index| crate::adapters::files_wave1b_postgres::PlannedStatement {
                            sql: format!("INSERT INTO t{index}(id) VALUES(?)"),
                            values: request.input.values.clone(),
                        })
                        .collect()),
                    "files_guard_social_no_pending_uploads" => Ok(statement(
                        "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN (NOT EXISTS(SELECT 1 FROM upload_intents WHERE owner_type='social_draft' AND owner_id=? AND status IN ('pending','uploaded') AND expires_at>?)) THEN 1 ELSE 0 END)",
                    )),
                    "files_guard_social_publish_image" => Ok(statement(
                        "SELECT id FROM attachments WHERE id=? AND company_id=?",
                    )),
                    _ => Err(malformed()),
                }
            })
        }
    }

    struct ProbeExecutor {
        seen: Arc<std::sync::Mutex<Vec<String>>>,
        deny: bool,
    }

    impl FilesPlanExecutePort for ProbeExecutor {
        fn execute_plan<'a>(
            &'a self,
            request: FilesPlanExecuteRequest<'a>,
        ) -> FilesPlanExecuteFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "{}|{}|{}|{}|{}",
                    request.host,
                    request.holding_slug,
                    request.kind,
                    request.sql,
                    serde_json::to_string(request.values).unwrap()
                ));
                if self.deny {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "PLAN_DENIED",
                        "Denied.",
                    ));
                }
                Ok(serde_json::json!([{"id": "set-1", "company_id": "company-1"}]))
            })
        }
    }

    fn plan_state(executor: Option<Arc<dyn FilesPlanExecutePort>>) -> Arc<AppState> {
        let target = FilesCommandTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(ProbeBackend),
        };
        Arc::new(AppState {
            targets: BTreeMap::from([((target.host.clone(), target.holding_slug.clone()), target)]),
            plan_executor: executor,
        })
    }

    fn plan_post(kind: &str, values: serde_json::Value) -> Request {
        let body = serde_json::json!({
            "kind": kind,
            "values": values,
            "now": 1,
            "companyId": "company-1"
        });
        Request::builder()
            .method("POST")
            .uri("/api/v1/holdings/acme/files/command-plan")
            .header("host", "acme.example.test")
            .header("origin", "https://acme.example.test")
            .header("idempotency-key", "files-plan-test-1")
            .header("x-erpx-context-company", "company-1")
            .header("x-erpx-context-user", "user-1")
            .header("x-erpx-context-assignment", "assignment-1")
            .header("content-type", "application/json")
            .body(
                erpx_platform_runtime_server::public::http_support::body::Body::from(
                    body.to_string(),
                ),
            )
            .unwrap()
    }

    async fn plan_response(response: Response) -> (StatusCode, serde_json::Value) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), BODY_LIMIT).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[tokio::test]
    async fn command_plan_executes_owner_read_without_returning_sql() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let executor: Arc<dyn FilesPlanExecutePort> = Arc::new(ProbeExecutor {
            seen: seen.clone(),
            deny: false,
        });
        let state = plan_state(Some(executor));
        let (status, body) = plan_response(
            plan_command(
                State(state),
                Path("acme".into()),
                plan_post(
                    "RD_FILES_SET_BY_ID",
                    serde_json::json!(["set-1", "company-1"]),
                ),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["data"]["rows"][0]["id"], serde_json::json!("set-1"));
        assert!(body["data"].get("statements").is_none());
        assert!(!body.to_string().contains("SELECT"));
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert!(seen[0].contains("acme.example.test|acme|RD_FILES_SET_BY_ID"));
        assert!(seen[0].contains("set-1"));
    }

    #[tokio::test]
    async fn command_plan_returns_caller_unit_statements_for_executable_read() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let executor: Arc<dyn FilesPlanExecutePort> = Arc::new(ProbeExecutor {
            seen: seen.clone(),
            deny: false,
        });
        let state = plan_state(Some(executor));
        let mut request = plan_post(
            "RD_FILES_SET_BY_ID",
            serde_json::json!(["set-1", "company-1"]),
        );
        request
            .headers_mut()
            .insert(PLAN_MODE, HeaderValue::from_static("statements"));
        let (status, body) = plan_response(
            plan_command(State(state), Path("acme".into()), request).await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let statements = body["data"]["statements"].as_array().unwrap();
        assert_eq!(statements.len(), 1);
        assert!(
            statements[0]["sql"]
                .as_str()
                .unwrap()
                .starts_with("SELECT")
        );
        assert_eq!(
            statements[0]["values"],
            serde_json::json!(["set-1", "company-1"])
        );
        assert!(body["data"].get("rows").is_none());
        assert!(seen.lock().unwrap().is_empty());

        let state = plan_state(None);
        let mut request = plan_post("SR_001", serde_json::json!(["set-1", "company-1"]));
        request
            .headers_mut()
            .insert(PLAN_MODE, HeaderValue::from_static("statements"));
        let (status, body) = plan_response(
            plan_command(State(state), Path("acme".into()), request).await,
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            body["error"]["code"],
            serde_json::json!("FILES_COMMAND_PLAN_UNAVAILABLE")
        );
        assert!(!body.to_string().contains("INSERT"));

        let state = plan_state(None);
        let mut request = plan_post(
            "RD_FILES_SET_BY_ID",
            serde_json::json!(["set-1", "company-1"]),
        );
        request
            .headers_mut()
            .insert(PLAN_MODE, HeaderValue::from_static("rows"));
        let (status, body) = plan_response(
            plan_command(State(state), Path("acme".into()), request).await,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body["error"]["code"],
            serde_json::json!("FILES_COMMAND_INVALID")
        );
        assert!(!body.to_string().contains("SELECT"));
    }

    #[tokio::test]
    async fn command_plan_returns_lock_statements_and_refuses_writes_without_sql() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let executor: Arc<dyn FilesPlanExecutePort> = Arc::new(ProbeExecutor {
            seen: seen.clone(),
            deny: false,
        });
        let state = plan_state(Some(executor));
        for kind in ["RD_FILES_SET_LOCK", "RD_FILES_ADVISORY"] {
            let (status, body) = plan_response(
                plan_command(
                    State(state.clone()),
                    Path("acme".into()),
                    plan_post(kind, serde_json::json!(["set-1", "company-1"])),
                )
                .await,
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{kind}");
            let statements = body["data"]["statements"].as_array().unwrap();
            assert_eq!(statements.len(), 1, "{kind}");
            assert!(body["data"].get("rows").is_none(), "{kind}");
        }
        let (status, body) = plan_response(
            plan_command(State(plan_state(None)), Path("acme".into()), plan_post("RD_FILES_SET_LOCK", serde_json::json!(["set-1", "company-1"]))).await,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "lock without executor");
        assert_eq!(
            body["data"]["statements"].as_array().unwrap().len(),
            1,
            "lock without executor"
        );
        let (status, body) = plan_response(
            plan_command(
                State(state.clone()),
                Path("acme".into()),
                plan_post("SR_002", serde_json::json!(["set-1", "company-1"])),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "SR_002");
        assert_eq!(
            body["data"]["statements"].as_array().unwrap().len(),
            5,
            "SR_002"
        );
        assert!(body["data"].get("rows").is_none(), "SR_002");
        let (status, body) = plan_response(
            plan_command(
                State(state.clone()),
                Path("acme".into()),
                plan_post("SR_001", serde_json::json!(["set-1", "company-1"])),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "SR_001");
        assert_eq!(
            body["error"]["code"],
            serde_json::json!("FILES_COMMAND_PLAN_UNAVAILABLE"),
            "SR_001"
        );
        assert!(!body.to_string().contains("SELECT"), "SR_001");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn command_plan_without_executor_fails_closed_without_sql() {
        let state = plan_state(None);
        let (status, body) = plan_response(
            plan_command(
                State(state),
                Path("acme".into()),
                plan_post(
                    "RD_FILES_SET_BY_ID",
                    serde_json::json!(["set-1", "company-1"]),
                ),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            body["error"]["code"],
            serde_json::json!("FILES_COMMAND_PLAN_UNAVAILABLE")
        );
        assert!(!body.to_string().contains("SELECT"));
    }

    #[tokio::test]
    async fn command_plan_returns_guard_assertion_statements_without_executor() {
        for with_executor in [true, false] {
            let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
            let executor: Option<Arc<dyn FilesPlanExecutePort>> = with_executor.then_some(
                Arc::new(ProbeExecutor {
                    seen: seen.clone(),
                    deny: false,
                }) as Arc<dyn FilesPlanExecutePort>,
            );
            let state = plan_state(executor);
            let (status, body) = plan_response(
                plan_command(
                    State(state),
                    Path("acme".into()),
                    plan_post(
                        "files_guard_social_no_pending_uploads",
                        serde_json::json!(["draft-1", 1]),
                    ),
                )
                .await,
            )
            .await;
            assert_eq!(status, StatusCode::OK, "with_executor={with_executor}");
            let statements = body["data"]["statements"].as_array().unwrap();
            assert_eq!(statements.len(), 1, "with_executor={with_executor}");
            assert!(
                statements[0]["sql"]
                    .as_str()
                    .unwrap()
                    .starts_with("INSERT INTO command_assertions"),
                "with_executor={with_executor}"
            );
            assert!(body["data"].get("rows").is_none(), "with_executor={with_executor}");
            assert!(seen.lock().unwrap().is_empty(), "with_executor={with_executor}");
        }
    }

    #[tokio::test]
    async fn command_plan_refuses_guard_kind_without_assertion_statement() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let executor: Arc<dyn FilesPlanExecutePort> = Arc::new(ProbeExecutor {
            seen: seen.clone(),
            deny: false,
        });
        let state = plan_state(Some(executor));
        let (status, body) = plan_response(
            plan_command(
                State(state),
                Path("acme".into()),
                plan_post(
                    "files_guard_social_publish_image",
                    serde_json::json!(["set-1", "company-1"]),
                ),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            body["error"]["code"],
            serde_json::json!("FILES_COMMAND_PLAN_UNAVAILABLE")
        );
        assert!(!body.to_string().contains("SELECT"));
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn command_plan_unknown_holding_is_not_found_and_never_executes() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let executor: Arc<dyn FilesPlanExecutePort> = Arc::new(ProbeExecutor {
            seen: seen.clone(),
            deny: false,
        });
        let state = plan_state(Some(executor));
        let (status, body) = plan_response(
            plan_command(
                State(state),
                Path("unknown".into()),
                plan_post(
                    "RD_FILES_SET_BY_ID",
                    serde_json::json!(["set-1", "company-1"]),
                ),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["error"]["code"], serde_json::json!("NOT_FOUND"));
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn command_plan_without_actor_context_is_unauthenticated() {
        let state = plan_state(None);
        let mut request = plan_post(
            "RD_FILES_SET_BY_ID",
            serde_json::json!(["set-1", "company-1"]),
        );
        request.headers_mut().remove(CONTEXT_USER);
        let (status, body) = plan_response(
            plan_command(State(state), Path("acme".into()), request).await,
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(body["error"]["code"], serde_json::json!("SIGN_IN_REQUIRED"));
    }

    #[tokio::test]
    async fn command_plan_invalid_kind_and_denied_executor_fail_closed() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let executor: Arc<dyn FilesPlanExecutePort> = Arc::new(ProbeExecutor {
            seen: seen.clone(),
            deny: false,
        });
        let state = plan_state(Some(executor.clone()));
        let (status, _) = plan_response(
            plan_command(
                State(state),
                Path("acme".into()),
                plan_post("bogus.kind", serde_json::json!([])),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(seen.lock().unwrap().is_empty());

        let denying: Arc<dyn FilesPlanExecutePort> = Arc::new(ProbeExecutor {
            seen: seen.clone(),
            deny: true,
        });
        let state = plan_state(Some(denying));
        let (status, body) = plan_response(
            plan_command(
                State(state),
                Path("acme".into()),
                plan_post(
                    "RD_FILES_SET_BY_ID",
                    serde_json::json!(["set-1", "company-1"]),
                ),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(body["error"]["code"], serde_json::json!("PLAN_DENIED"));
        assert_eq!(seen.lock().unwrap().len(), 1);
    }
}
