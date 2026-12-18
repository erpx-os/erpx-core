//! Native notification statement HTTP ingress for caller-owned transactions.
use crate::adapters::notification_statement::{
    NotificationStatement, NotificationStatementInput,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 32 * 1024;
pub type StatementFuture<'a> =
    Pin<Box<dyn Future<Output = Result<NotificationStatement, BusinessError>> + Send + 'a>>;
pub type StatementExecuteFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Option<Value>, BusinessError>> + Send + 'a>>;
pub struct StatementRequest<'a> {
    pub host: &'a str,
    pub headers: &'a HeaderMap,
    pub input: NotificationStatementInput,
}
pub trait StatementBackend: Send + Sync {
    fn statement<'a>(&'a self, request: StatementRequest<'a>) -> StatementFuture<'a>;

    fn execute_plan<'a>(&'a self, _request: StatementRequest<'a>) -> StatementExecuteFuture<'a> {
        Box::pin(async { Ok(None) })
    }
}
#[derive(Clone)]
pub struct StatementTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn StatementBackend>,
}
struct AppState {
    targets: BTreeMap<(String, String), StatementTarget>,
    company_targets: BTreeMap<String, StatementTarget>,
    holding_targets: BTreeMap<String, StatementTarget>,
    /// A single-target system deployment can serve any dynamic Company id; the
    /// statement backend reads the real company from the request body. Multiple
    /// targets stay fail-closed.
    default_company: Option<StatementTarget>,
}
fn malformed() -> BusinessError {
    BusinessError::invalid(
        "NOTIFICATION_STATEMENT_INVALID",
        "Use one notification statement request.",
    )
}
fn check_origin(headers: &HeaderMap, t: &StatementTarget) -> Result<(), BusinessError> {
    let mut origins = headers.get_all(header::ORIGIN).iter();
    let first = origins.next().and_then(|v| v.to_str().ok());
    if origins.next().is_some() || first != Some(t.origin.as_str()) {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        ));
    }
    Ok(())
}

fn check_host(headers: &HeaderMap, t: &StatementTarget) -> Result<(), BusinessError> {
    let mut hosts = headers.get_all(header::HOST).iter();
    let host = hosts
        .next()
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .split(':')
        .next()
        .unwrap_or_default()
        .to_owned();
    if hosts.next().is_some() {
        return Err(malformed());
    }
    if host != t.host.split(':').next().unwrap_or_default() {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "NOT_FOUND",
            "Not found.",
        ));
    }
    Ok(())
}

fn context_company(headers: &HeaderMap) -> Result<Option<String>, BusinessError> {
    let mut values = headers.get_all("x-erpx-context-company").iter();
    match values.next() {
        None => Ok(None),
        Some(value) => {
            if values.next().is_some() {
                return Err(malformed());
            }
            let company = value.to_str().map_err(|_| malformed())?.to_owned();
            if company.is_empty() {
                return Err(malformed());
            }
            Ok(Some(company))
        }
    }
}

fn apply_context_company(
    headers: &HeaderMap,
    input: &mut NotificationStatementInput,
) -> Result<(), BusinessError> {
    if let Some(company) = context_company(headers)? {
        if !input.company_id.is_empty() && input.company_id != company {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "COMPANY_FORBIDDEN",
                "Use the current Company context.",
            ));
        }
        if input.company_id.is_empty() {
            input.company_id = company;
        }
    }
    Ok(())
}

fn target<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a StatementTarget, BusinessError> {
    let mut hosts = headers.get_all(header::HOST).iter();
    let host = hosts
        .next()
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .split(':')
        .next()
        .unwrap_or_default()
        .to_owned();
    if hosts.next().is_some() {
        return Err(malformed());
    }
    let t = state
        .targets
        .get(&(host, slug.to_owned()))
        .ok_or_else(|| BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found."))?;
    check_origin(headers, t)?;
    Ok(t)
}
fn error(error: BusinessError) -> Response {
    let status = match error.kind {
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::InvalidInput => StatusCode::BAD_REQUEST,
        FailureKind::Conflict => StatusCode::CONFLICT,
        _ => StatusCode::SERVICE_UNAVAILABLE,
    };
    (
        status,
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}
async fn statement(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let t = target(&state, request.headers(), &slug)?;
        let headers = request.headers().clone();
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| malformed())?;
        let mut input: NotificationStatementInput =
            serde_json::from_slice(&bytes).map_err(|_| malformed())?;
        apply_context_company(&headers, &mut input)?;
        if let Some(value) = t
            .backend
            .execute_plan(StatementRequest {
                host: &t.host,
                headers: &headers,
                input: input.clone(),
            })
            .await?
        {
            return Ok(value);
        }
        let statement = t
            .backend
            .statement(StatementRequest {
                host: &t.host,
                headers: &headers,
                input,
            })
            .await?;
        serde_json::to_value(statement).map_err(|_| malformed())
    }
    .await;
    match result {
        Ok(s) => (StatusCode::OK, Json(serde_json::json!({"data":s}))).into_response(),
        Err(e) => error(e),
    }
}
async fn system_statement(
    State(state): State<Arc<AppState>>,
    Path(company_id): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let t = state
            .company_targets
            .get(&company_id)
            .or(state.default_company.as_ref())
            .ok_or_else(|| BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found."))?;
        let headers = request.headers().clone();
        if let Some(company) = context_company(&headers)?
            && company != company_id
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "COMPANY_FORBIDDEN",
                "Use the current Company context.",
            ));
        }
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| malformed())?;
        let mut input: NotificationStatementInput =
            serde_json::from_slice(&bytes).map_err(|_| malformed())?;
        if !input.company_id.is_empty() && input.company_id != company_id {
            return Err(malformed());
        }
        if input.company_id.is_empty() {
            input.company_id = company_id.clone();
        }
        if let Some(value) = t
            .backend
            .execute_plan(StatementRequest {
                host: &t.host,
                headers: &headers,
                input: input.clone(),
            })
            .await?
        {
            return Ok(value);
        }
        let statement = t
            .backend
            .statement(StatementRequest {
                host: &t.host,
                headers: &headers,
                input,
            })
            .await?;
        serde_json::to_value(statement).map_err(|_| malformed())
    }
    .await;
    match result {
        Ok(s) => (StatusCode::OK, Json(serde_json::json!({"data":s}))).into_response(),
        Err(e) => error(e),
    }
}

/// Company-keyed system route. No browser Origin/Host checks: this is reachable
/// only on the private native API and is used by system workers that hold a
/// Company id but no browser WorkContext.
pub fn system_notification_statement_router(
    pairs: Vec<(String, StatementTarget)>,
) -> Result<Router, BusinessError> {
    let mut company_targets = BTreeMap::new();
    for (company, target) in pairs {
        if company.is_empty() || company_targets.insert(company, target).is_some() {
            return Err(BusinessError::invalid(
                "NOTIFICATION_STATEMENT_CONFIG_INVALID",
                "Use exact distinct companies.",
            ));
        }
    }
    let default_company = if company_targets.len() == 1 {
        company_targets.values().next().cloned()
    } else {
        None
    };
    Ok(Router::new()
        .route(
            "/api/v1/companies/{company_id}/collaboration/notification-statement",
            post(system_statement),
        )
        .with_state(Arc::new(AppState {
            targets: BTreeMap::new(),
            company_targets,
            holding_targets: BTreeMap::new(),
            default_company,
        })))
}

async fn holding_statement(
    State(state): State<Arc<AppState>>,
    Path(holding_id): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let t = state
            .holding_targets
            .get(&holding_id)
            .ok_or_else(|| BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found."))?;
        check_host(request.headers(), t)?;
        check_origin(request.headers(), t)?;
        let headers = request.headers().clone();
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| malformed())?;
        let mut input: NotificationStatementInput =
            serde_json::from_slice(&bytes).map_err(|_| malformed())?;
        apply_context_company(&headers, &mut input)?;
        if let Some(value) = t
            .backend
            .execute_plan(StatementRequest {
                host: &t.host,
                headers: &headers,
                input: input.clone(),
            })
            .await?
        {
            return Ok(value);
        }
        let statement = t
            .backend
            .statement(StatementRequest {
                host: &t.host,
                headers: &headers,
                input,
            })
            .await?;
        serde_json::to_value(statement).map_err(|_| malformed())
    }
    .await;
    match result {
        Ok(s) => (StatusCode::OK, Json(serde_json::json!({"data":s}))).into_response(),
        Err(e) => error(e),
    }
}

pub fn holding_notification_statement_router(
    pairs: Vec<(String, StatementTarget)>,
) -> Result<Router, BusinessError> {
    let mut holding_targets = BTreeMap::new();
    for (holding, target) in pairs {
        if holding.is_empty()
            || target.host.is_empty()
            || target.holding_slug.is_empty()
            || target.origin.is_empty()
            || holding_targets.insert(holding, target).is_some()
        {
            return Err(BusinessError::invalid(
                "NOTIFICATION_STATEMENT_CONFIG_INVALID",
                "Use exact distinct holdings.",
            ));
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_id}/collaboration/notification-statement-by-holding",
            post(holding_statement),
        )
        .with_state(Arc::new(AppState {
            targets: BTreeMap::new(),
            company_targets: BTreeMap::new(),
            holding_targets,
            default_company: None,
        })))
}

pub fn notification_statement_router(
    targets: Vec<StatementTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for t in targets {
        if t.host.is_empty()
            || t.holding_slug.is_empty()
            || t.origin.is_empty()
            || configured
                .insert((t.host.clone(), t.holding_slug.clone()), t)
                .is_some()
        {
            return Err(BusinessError::invalid(
                "NOTIFICATION_STATEMENT_CONFIG_INVALID",
                "Use exact distinct targets.",
            ));
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/collaboration/notification-statement",
            post(statement),
        )
        .with_state(Arc::new(AppState {
            targets: configured,
            company_targets: BTreeMap::new(),
            holding_targets: BTreeMap::new(),
            default_company: None,
        })))
}
// keep imports used
#[allow(dead_code)]
fn _company_marker(_: CompanyId, _: HeaderName) {}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::{
        StatusCode, body::Body, body::to_bytes, serde_json::json,
    };
    use std::sync::Mutex;

    type Seen = (
        String,
        String,
        String,
        String,
        i64,
        String,
        i64,
        String,
        Option<String>,
    );

    #[derive(Default)]
    struct FakeBackend {
        seen: Mutex<Vec<Seen>>,
        failure: Mutex<Option<BusinessError>>,
    }

    impl FakeBackend {
        fn failing(failure: BusinessError) -> Arc<Self> {
            Arc::new(Self {
                seen: Mutex::new(Vec::new()),
                failure: Mutex::new(Some(failure)),
            })
        }
    }

    impl StatementBackend for FakeBackend {
        fn statement<'a>(&'a self, request: StatementRequest<'a>) -> StatementFuture<'a> {
            let input = &request.input;
            self.seen.lock().unwrap().push((
                request.host.to_owned(),
                input.company_id.clone(),
                input.user_id.clone(),
                input.record_type.clone(),
                input.record_version,
                input.message.clone(),
                input.now,
                input.idempotency_key.clone(),
                input.kind.clone(),
            ));
            let failure = self.failure.lock().unwrap().clone();
            Box::pin(async move {
                if let Some(failure) = failure {
                    return Err(failure);
                }
                Ok(NotificationStatement {
                    sql: "INSERT INTO t VALUES(?,?,?,?,?,?,?,?)".to_owned(),
                    values: vec![json!("record-1"), json!(3)],
                })
            })
        }
    }

    const BODY: &str = r#"{"companyId":"company-1","userId":"user-1","recordType":"task","recordId":"record-1","recordVersion":3,"message":"hello","now":42,"idempotencyKey":"key-1","kind":"customer_portal"}"#;
    const SUCCESS: &str =
        r#"{"data":{"sql":"INSERT INTO t VALUES(?,?,?,?,?,?,?,?)","values":["record-1",3]}}"#;
    const MALFORMED: &str = r#"{"error":{"code":"NOTIFICATION_STATEMENT_INVALID","message":"Use one notification statement request."}}"#;
    const NOT_FOUND: &str = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
    const ORIGIN_FORBIDDEN: &str =
        r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#;

    fn target(backend: Arc<dyn StatementBackend>) -> StatementTarget {
        StatementTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }
    }

    fn holding_state(t: StatementTarget) -> Arc<AppState> {
        Arc::new(AppState {
            targets: BTreeMap::from([((t.host.clone(), t.holding_slug.clone()), t)]),
            company_targets: BTreeMap::new(),
            holding_targets: BTreeMap::new(),
            default_company: None,
        })
    }

    fn system_state(pairs: Vec<(String, StatementTarget)>) -> Arc<AppState> {
        let default_company = if pairs.len() == 1 {
            Some(pairs[0].1.clone())
        } else {
            None
        };
        Arc::new(AppState {
            targets: BTreeMap::new(),
            company_targets: pairs.into_iter().collect(),
            holding_targets: BTreeMap::new(),
            default_company,
        })
    }

    fn holding_system_state(pairs: Vec<(String, StatementTarget)>) -> Arc<AppState> {
        Arc::new(AppState {
            targets: BTreeMap::new(),
            company_targets: BTreeMap::new(),
            holding_targets: pairs.into_iter().collect(),
            default_company: None,
        })
    }

    fn post(hosts: &[&str], origins: &[&str], body: &str) -> Request {
        let mut builder = Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/json");
        for host in hosts {
            builder = builder.header("host", *host);
        }
        for origin in origins {
            builder = builder.header("origin", *origin);
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    async fn reply(response: Response) -> (StatusCode, String) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }

    fn assert_config_error(error: BusinessError, code: &str, message: &str) {
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, code);
        assert_eq!(error.message, message);
    }

    #[test]
    fn notification_statement_routers_reject_empty_or_duplicate_configuration() {
        let backend: Arc<dyn StatementBackend> = Arc::new(FakeBackend::default());
        let good = target(backend.clone());
        assert!(notification_statement_router(vec![good.clone()]).is_ok());
        for mutate in [
            |t: &mut StatementTarget| t.host = String::new(),
            |t: &mut StatementTarget| t.holding_slug = String::new(),
            |t: &mut StatementTarget| t.origin = String::new(),
        ] {
            let mut bad = good.clone();
            mutate(&mut bad);
            assert_config_error(
                notification_statement_router(vec![bad]).unwrap_err(),
                "NOTIFICATION_STATEMENT_CONFIG_INVALID",
                "Use exact distinct targets.",
            );
        }
        assert_config_error(
            notification_statement_router(vec![good.clone(), good.clone()]).unwrap_err(),
            "NOTIFICATION_STATEMENT_CONFIG_INVALID",
            "Use exact distinct targets.",
        );
        assert!(
            system_notification_statement_router(vec![("company-1".into(), good.clone(),)]).is_ok()
        );
        assert_config_error(
            system_notification_statement_router(vec![(String::new(), good.clone())]).unwrap_err(),
            "NOTIFICATION_STATEMENT_CONFIG_INVALID",
            "Use exact distinct companies.",
        );
        assert_config_error(
            system_notification_statement_router(vec![
                ("company-1".into(), good.clone()),
                ("company-1".into(), good.clone()),
            ])
            .unwrap_err(),
            "NOTIFICATION_STATEMENT_CONFIG_INVALID",
            "Use exact distinct companies.",
        );
        assert!(
            holding_notification_statement_router(vec![("holding-1".into(), good.clone(),)])
                .is_ok()
        );
        assert_config_error(
            holding_notification_statement_router(vec![(String::new(), good.clone())]).unwrap_err(),
            "NOTIFICATION_STATEMENT_CONFIG_INVALID",
            "Use exact distinct holdings.",
        );
        assert_config_error(
            holding_notification_statement_router(vec![
                ("holding-1".into(), good.clone()),
                ("holding-1".into(), good),
            ])
            .unwrap_err(),
            "NOTIFICATION_STATEMENT_CONFIG_INVALID",
            "Use exact distinct holdings.",
        );
    }

    #[tokio::test]
    async fn notification_statement_holding_route_success_exact_bytes_and_input() {
        let backend = Arc::new(FakeBackend::default());
        let state = holding_state(target(backend.clone()));
        let response = statement(
            State(state),
            Path("acme".into()),
            post(
                &["acme.example.test:8443"],
                &["https://acme.example.test"],
                BODY,
            ),
        )
        .await;
        assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
        assert_eq!(reply(response).await, (StatusCode::OK, SUCCESS.to_owned()));
        assert_eq!(
            backend.seen.lock().unwrap().as_slice(),
            [(
                "acme.example.test".to_owned(),
                "company-1".to_owned(),
                "user-1".to_owned(),
                "task".to_owned(),
                3,
                "hello".to_owned(),
                42,
                "key-1".to_owned(),
                Some("customer_portal".to_owned()),
            )]
        );
    }

    #[tokio::test]
    async fn notification_statement_holding_route_enforces_host_and_exact_origin() {
        let backend = Arc::new(FakeBackend::default());
        let state = holding_state(target(backend.clone()));
        let origin = ["https://acme.example.test"];
        for (slug, hosts) in [
            ("nope", &["acme.example.test"][..]),
            ("acme", &["other.example.test"][..]),
            ("acme", &[][..]),
        ] {
            let response = statement(
                State(state.clone()),
                Path(slug.into()),
                post(hosts, &origin, BODY),
            )
            .await;
            assert_eq!(
                reply(response).await,
                (StatusCode::NOT_FOUND, NOT_FOUND.to_owned()),
                "{slug} {hosts:?}"
            );
        }
        for origins in [
            &[][..],
            &["https://evil.example.test"][..],
            &["https://acme.example.test", "https://acme.example.test"][..],
        ] {
            let response = statement(
                State(state.clone()),
                Path("acme".into()),
                post(&["acme.example.test"], origins, BODY),
            )
            .await;
            assert_eq!(
                reply(response).await,
                (StatusCode::FORBIDDEN, ORIGIN_FORBIDDEN.to_owned()),
                "{origins:?}"
            );
        }
        let response = statement(
            State(state),
            Path("acme".into()),
            post(&["acme.example.test", "acme.example.test"], &origin, BODY),
        )
        .await;
        assert_eq!(
            reply(response).await,
            (StatusCode::BAD_REQUEST, MALFORMED.to_owned())
        );
        assert!(backend.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn notification_statement_rejects_malformed_unknown_and_oversized_bodies() {
        let backend = Arc::new(FakeBackend::default());
        let state = holding_state(target(backend.clone()));
        let headers: [&str; 1] = ["acme.example.test"];
        let origin: [&str; 1] = ["https://acme.example.test"];
        let oversized = format!(
            r#"{{"companyId":"company-1","userId":"user-1","recordType":"task","recordId":"record-1","recordVersion":3,"message":"{}","now":42,"idempotencyKey":"key-1"}}"#,
            "x".repeat(BODY_LIMIT)
        );
        for body in [
            "{".to_owned(),
            BODY.replace("\"kind\"", "\"bogus\":1,\"kind\""),
            BODY.replace(r#""now":42,"#, ""),
            oversized,
        ] {
            let response = statement(
                State(state.clone()),
                Path("acme".into()),
                post(&headers, &origin, &body),
            )
            .await;
            assert_eq!(
                reply(response).await,
                (StatusCode::BAD_REQUEST, MALFORMED.to_owned())
            );
        }
        assert!(backend.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn notification_statement_error_kinds_map_to_exact_status_and_bytes() {
        for (kind, status, code, message) in [
            (
                FailureKind::Unauthenticated,
                StatusCode::UNAUTHORIZED,
                "UNAUTHENTICATED",
                "Sign in.",
            ),
            (
                FailureKind::InvalidInput,
                StatusCode::BAD_REQUEST,
                "NOTIFICATION_STATEMENT_INVALID",
                "Review the notification request.",
            ),
            (
                FailureKind::Forbidden,
                StatusCode::FORBIDDEN,
                "FORBIDDEN",
                "No.",
            ),
            (
                FailureKind::NotFound,
                StatusCode::NOT_FOUND,
                "NOT_FOUND",
                "Not found.",
            ),
            (
                FailureKind::Conflict,
                StatusCode::CONFLICT,
                "CONFLICT",
                "Again.",
            ),
            (
                FailureKind::Unavailable,
                StatusCode::SERVICE_UNAVAILABLE,
                "UNAVAILABLE",
                "Later.",
            ),
        ] {
            let backend = FakeBackend::failing(BusinessError::new(kind, code, message));
            let state = holding_state(target(backend.clone()));
            let response = statement(
                State(state),
                Path("acme".into()),
                post(&["acme.example.test"], &["https://acme.example.test"], BODY),
            )
            .await;
            assert_eq!(
                reply(response).await,
                (
                    status,
                    format!(r#"{{"error":{{"code":"{code}","message":"{message}"}}}}"#)
                ),
                "{code}"
            );
        }
    }

    #[tokio::test]
    async fn notification_statement_system_route_is_company_keyed_without_browser_headers() {
        let backend = Arc::new(FakeBackend::default());
        let state = system_state(vec![("company-1".into(), target(backend.clone()))]);
        let response = system_statement(
            State(state.clone()),
            Path("company-1".into()),
            post(&[], &[], BODY),
        )
        .await;
        assert_eq!(reply(response).await, (StatusCode::OK, SUCCESS.to_owned()));
        let response = system_statement(
            State(state.clone()),
            Path("any-other-company".into()),
            post(&[], &[], BODY),
        )
        .await;
        assert_eq!(
            reply(response).await,
            (StatusCode::BAD_REQUEST, MALFORMED.to_owned())
        );
        assert_eq!(backend.seen.lock().unwrap().len(), 1);
        let response =
            system_statement(State(state), Path("company-1".into()), post(&[], &[], "{")).await;
        assert_eq!(
            reply(response).await,
            (StatusCode::BAD_REQUEST, MALFORMED.to_owned())
        );
        assert_eq!(backend.seen.lock().unwrap().len(), 1);

        let backend = Arc::new(FakeBackend::default());
        let mut second = target(backend.clone());
        second.holding_slug = "globex".into();
        let state = system_state(vec![
            ("company-1".into(), target(backend.clone())),
            ("company-2".into(), second),
        ]);
        let response =
            system_statement(State(state), Path("company-3".into()), post(&[], &[], BODY)).await;
        assert_eq!(
            reply(response).await,
            (StatusCode::NOT_FOUND, NOT_FOUND.to_owned())
        );
        assert!(backend.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn notification_statement_holding_system_route_is_holding_keyed_without_fallback() {
        let backend = Arc::new(FakeBackend::default());
        let state = holding_system_state(vec![("holding-1".into(), target(backend.clone()))]);
        let response = holding_statement(
            State(state.clone()),
            Path("holding-1".into()),
            post(&[], &[], BODY),
        )
        .await;
        assert_eq!(
            reply(response).await,
            (StatusCode::NOT_FOUND, NOT_FOUND.to_owned())
        );
        let response = holding_statement(
            State(state.clone()),
            Path("holding-1".into()),
            post(&["acme.example.test"], &["https://evil.example.test"], BODY),
        )
        .await;
        assert_eq!(
            reply(response).await,
            (StatusCode::FORBIDDEN, ORIGIN_FORBIDDEN.to_owned())
        );
        assert!(backend.seen.lock().unwrap().is_empty());
        let response = holding_statement(
            State(state.clone()),
            Path("holding-1".into()),
            post(
                &["acme.example.test"],
                &["https://acme.example.test"],
                BODY,
            ),
        )
        .await;
        assert_eq!(reply(response).await, (StatusCode::OK, SUCCESS.to_owned()));
        let response = holding_statement(
            State(state),
            Path("holding-2".into()),
            post(
                &["acme.example.test"],
                &["https://acme.example.test"],
                BODY,
            ),
        )
        .await;
        assert_eq!(
            reply(response).await,
            (StatusCode::NOT_FOUND, NOT_FOUND.to_owned())
        );
        assert_eq!(backend.seen.lock().unwrap().len(), 1);
    }

    struct ExecutingBackend {
        seen: Mutex<Vec<String>>,
        statements: Mutex<usize>,
        mode: Mutex<&'static str>,
    }

    impl ExecutingBackend {
        fn new(mode: &'static str) -> Self {
            Self {
                seen: Mutex::new(Vec::new()),
                statements: Mutex::new(0),
                mode: Mutex::new(mode),
            }
        }
    }

    impl StatementBackend for ExecutingBackend {
        fn statement<'a>(&'a self, _request: StatementRequest<'a>) -> StatementFuture<'a> {
            *self.statements.lock().unwrap() += 1;
            Box::pin(async {
                Ok(NotificationStatement {
                    sql: "INSERT INTO t VALUES(?,?,?,?,?,?,?,?)".to_owned(),
                    values: vec![json!("record-1"), json!(3)],
                })
            })
        }

        fn execute_plan<'a>(&'a self, request: StatementRequest<'a>) -> StatementExecuteFuture<'a> {
            self.seen.lock().unwrap().push(format!(
                "{}|{}|{}|{}",
                request.host,
                request.input.company_id,
                request.input.record_id,
                request.input.idempotency_key
            ));
            let mode = *self.mode.lock().unwrap();
            Box::pin(async move {
                match mode {
                    "execute" => Ok(Some(json!({
                        "sql": "INSERT INTO staff_notifications VALUES(?,?,?,?,?,?,?,?)",
                        "values": ["record-1", 3],
                        "affected": 1,
                    }))),
                    "deny" => Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "PLAN_DENIED",
                        "Denied.",
                    )),
                    _ => Ok(None),
                }
            })
        }
    }

    #[tokio::test]
    async fn holding_route_executes_with_full_payload_before_planning() {
        let backend = Arc::new(ExecutingBackend::new("execute"));
        let app_state = holding_state(target(
            backend.clone() as Arc<dyn StatementBackend>
        ));
        let response = statement(
            State(app_state.clone()),
            Path("acme".into()),
            post(&["acme.example.test"], &["https://acme.example.test"], BODY),
        )
        .await;
        assert_eq!(reply(response).await.0, StatusCode::OK);
        let response = statement(
            State(app_state.clone()),
            Path("acme".into()),
            post(&["acme.example.test"], &["https://acme.example.test"], BODY),
        )
        .await;
        let (status, text) = reply(response).await;
        assert_eq!(status, StatusCode::OK);
        let payload: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(payload["data"]["affected"], json!(1));
        assert_eq!(
            backend.seen.lock().unwrap().as_slice(),
            [
                "acme.example.test|company-1|record-1|key-1",
                "acme.example.test|company-1|record-1|key-1",
            ]
        );
        assert_eq!(*backend.statements.lock().unwrap(), 0);
        let missing = statement(
            State(app_state.clone()),
            Path("unknown".into()),
            post(&["acme.example.test"], &["https://acme.example.test"], BODY),
        )
        .await;
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);
        let forbidden = statement(
            State(app_state),
            Path("acme".into()),
            post(&["acme.example.test"], &["https://evil.test"], BODY),
        )
        .await;
        assert_eq!(forbidden.status(), StatusCode::FORBIDDEN);
        assert_eq!(backend.seen.lock().unwrap().len(), 2);
        assert_eq!(*backend.statements.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn deferral_keeps_planning_and_denial_fails_closed() {
        let deferring = Arc::new(ExecutingBackend::new("defer"));
        let app_state = holding_state(target(
            deferring.clone() as Arc<dyn StatementBackend>
        ));
        let response = statement(
            State(app_state),
            Path("acme".into()),
            post(&["acme.example.test"], &["https://acme.example.test"], BODY),
        )
        .await;
        assert_eq!(reply(response).await, (StatusCode::OK, SUCCESS.to_owned()));
        assert_eq!(*deferring.statements.lock().unwrap(), 1);
        let denying = Arc::new(ExecutingBackend::new("deny"));
        let app_state = holding_state(target(
            denying.clone() as Arc<dyn StatementBackend>
        ));
        let response = statement(
            State(app_state),
            Path("acme".into()),
            post(&["acme.example.test"], &["https://acme.example.test"], BODY),
        )
        .await;
        let (status, text) = reply(response).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let payload: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(payload["error"]["code"], json!("PLAN_DENIED"));
        assert_eq!(*denying.statements.lock().unwrap(), 0);
    }
}
