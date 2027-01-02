//! Native Records self-service summary HTTP ingress.
//!
//! Transport facts only: a registered Host/Holding target, no query, an
//! empty body and the retained `X-ERPX-Work-Count` reply header. Session
//! resolution, the four owner source reads and the domain assembly input
//! remain composition responsibilities behind [`SelfServiceHttpBackend`];
//! the router never mints a session, actor, Company or permission.
use crate::domain::record_search::valid_slug;
use crate::domain::self_service::{
    SelfServiceActor, SelfServiceSummary, configuration_invalid, request_invalid,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

pub type SelfServiceApplication =
    crate::application::self_service::SelfServiceApplication<HeaderMap>;

pub trait ActorPort: Send + Sync {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> crate::application::self_service::SelfServiceFuture<'a, SelfServiceActor>;
}

struct ActorBridge(Arc<dyn ActorPort>);

impl ActorPort for ActorBridge {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> crate::application::self_service::SelfServiceFuture<'a, SelfServiceActor> {
        self.0.resolve(host, holding_slug, headers)
    }
}

impl<T: ActorPort + ?Sized> crate::application::self_service::ActorPort<HeaderMap> for T {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> crate::application::self_service::SelfServiceFuture<'a, SelfServiceActor> {
        <T as ActorPort>::resolve(self, host, holding_slug, headers)
    }
}

pub type SelfServiceHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Composition-owned session and owner-source adapter. It resolves the
/// current WorkContext, settles the schedule/leave/overtime/work sources,
/// and returns the domain-assembled summary.
pub trait SelfServiceHttpBackend: Send + Sync {
    fn summary<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> SelfServiceHttpFuture<'a, SelfServiceSummary>;
}

pub struct SelfServiceHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn SelfServiceHttpBackend>,
}

struct SelfServiceHttpState {
    targets: BTreeMap<(String, String), SelfServiceHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    request_invalid()
}
fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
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
fn bounded(body: Value, work_count: Option<usize>) -> Response {
    let mut response = (StatusCode::OK, Json(body)).into_response();
    let count = work_count.map_or("unknown".to_owned(), |count| count.to_string());
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    if let Ok(value) = HeaderValue::from_str(&count) {
        response
            .headers_mut()
            .insert(HeaderName::from_static("x-erpx-work-count"), value);
    }
    response
}
fn target<'a>(
    state: &'a SelfServiceHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a SelfServiceHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}
fn ensure_no_query(request: &Request) -> Result<(), BusinessError> {
    match request.uri().query() {
        None | Some("") => Ok(()),
        Some(_) => Err(malformed()),
    }
}
async fn ensure_empty_body(request: Request) -> Result<(), BusinessError> {
    let bytes = to_bytes(request.into_body(), 0)
        .await
        .map_err(|_| malformed())?;
    if bytes.is_empty() {
        Ok(())
    } else {
        Err(malformed())
    }
}

/// Legacy source prefixes and their registered workspace path. Mirrors the
/// work-projection Rust port of `canonicalDestinationLinks` for work
/// attention hrefs; the full `canonicalUiHref` record routing remains a
/// composition presentation fact.
const ROUTE_PREFIXES: &[(&str, &str)] = &[
    ("manage-erpx/billing/usage", "erpx-management/usage"),
    ("manage-erpx/iam", "erpx-management/iam"),
    ("manage-erpx", "erpx-management"),
    ("finance/group-editions", "finance/reports/group-editions"),
    (
        "finance/hospitality-settings",
        "finance/setup/hospitality-settings",
    ),
    (
        "finance/book-adjustments",
        "finance/accounting/book-adjustments",
    ),
    ("finance/supplier-batches", "finance/cash/supplier-batches"),
    ("finance/accounting", "finance/accounting/journals"),
    ("finance/thai-documents", "finance/setup/thai-documents"),
    (
        "finance/hotel-documents",
        "finance/accounting/hotels/documents",
    ),
    (
        "finance/hotel-accounts",
        "finance/accounting/hotels/accounts",
    ),
    (
        "finance/statement-packages",
        "finance/reports/statement-packages",
    ),
    ("finance/invoices", "finance/documents/invoices"),
    ("finance/payments", "finance/cash/payments"),
    ("finance/refunds", "finance/cash/refunds"),
    ("finance/collections", "finance/cash/collections"),
    ("finance/restaurants", "finance/accounting/restaurants"),
    ("finance/hotels", "finance/accounting/hotels"),
    ("finance/engines", "finance/accounting/engines"),
    ("finance/assets", "finance/accounting/assets"),
    ("finance/reports", "finance/reports/company"),
    ("finance/sales", "finance/documents/sales"),
    ("finance/contracts", "finance/documents/contracts"),
    ("finance/due-drafts", "finance/documents/due-drafts"),
    ("finance/hospitality", "finance/setup/hospitality-settings"),
    ("finance/journal", "finance/accounting/journals"),
    ("finance", "finance/today"),
    ("people/settings", "people-organization/people/hr-settings"),
    ("people/payslips", "people-organization/people/payslips"),
    (
        "people/organization",
        "people-organization/people/organization",
    ),
    ("people/clearance", "people-organization/people/clearance"),
    (
        "people/hire-handoffs",
        "people-organization/people/hire-handoffs",
    ),
    ("people/evaluation", "people-organization/people/evaluation"),
    ("people/directory", "people-organization/people/directory"),
    ("people/payroll", "people-organization/people/payroll"),
    ("people/roster", "people-organization/people/roster"),
    ("people/access", "people-organization/people/users-access"),
    ("people/move", "people-organization/people/move"),
    ("people", "people-organization/people/directory"),
    ("payroll", "people-organization/people/payroll"),
    ("talent", "people-organization/talent"),
    ("benefits", "people-organization/benefits"),
    ("customer-followups", "customers-sales/sales/followups"),
    (
        "customer-duplicates",
        "customers-sales/customers/reviews/duplicates",
    ),
    (
        "customer-identity",
        "customers-sales/customers/reviews/identity",
    ),
    (
        "support/ticket-portal",
        "customers-sales/customers/service/portal",
    ),
    (
        "support/incidents",
        "customers-sales/customers/service/incidents",
    ),
    (
        "support/sessions",
        "customers-sales/customers/service/sessions",
    ),
    ("support/sla", "customers-sales/customers/service/sla"),
    ("support", "customers-sales/customers/service/cases"),
    ("customers", "customers-sales/customers/directory"),
    ("marketing", "customers-sales/marketing"),
    ("ecommerce", "customers-sales/ecommerce"),
    ("crm", "customers-sales/sales/pipeline"),
    ("sales", "customers-sales/sales/pipeline"),
    ("procurement-rfqs", "purchasing/rfqs"),
    ("supplier-bills", "purchasing/supplier-bills"),
    ("landed-costs", "purchasing/landed-costs"),
    ("stock-counts", "inventory-quality/counts"),
    ("stock-transfers", "inventory-quality/transfers"),
    ("stock-transit", "inventory-quality/transit"),
    ("maintenance/plans", "services/assets/plans"),
    ("maintenance", "services/assets/maintenance"),
    ("field-service", "services/field-service"),
    ("quality", "inventory-quality/quality"),
    ("routine-templates", "projects-routines/routines"),
    ("staff-tasks", "projects-routines/tasks"),
    ("projects", "projects-routines/projects"),
    ("operations", "projects-routines/operations"),
    ("requests", "services/desk"),
    ("assets", "services/assets/register"),
    ("legal", "services/legal"),
    ("planning", "production/planning"),
    ("manufacturing", "production/manufacturing"),
    ("hospitality/setup", "pms/setup"),
    ("handbook", "knowledge/handbook/published"),
    ("knowledge", "knowledge/handbook/published"),
    ("learning", "knowledge/learning/assignments"),
    ("future-features", "knowledge/roadmap"),
    ("executive", "insights/executive"),
    ("technology", "administration/technology"),
    ("settings", "administration"),
    ("agents", "administration/agents"),
    ("usage", "administration/usage"),
    ("feed", "home"),
];

fn word_chars(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// `^(?:href|\w*Href|\w*_href)$`, restricted to ASCII word characters.
fn is_destination_key(key: &str) -> bool {
    key == "href"
        || key
            .strip_suffix("Href")
            .is_some_and(|prefix| prefix.is_empty() || word_chars(prefix))
        || key
            .strip_suffix("_href")
            .is_some_and(|prefix| prefix.is_empty() || word_chars(prefix))
}

/// Mirrors `canonicalDestinationLink` for native owner hrefs.
fn canonical_destination_link(href: &str) -> String {
    if href.starts_with("/api/") {
        return href.to_owned();
    }
    if href.starts_with("/holdings/")
        || href.starts_with("/platform")
        || href.starts_with("http://")
        || href.starts_with("https://")
    {
        return href.to_owned();
    }
    let rest = href.strip_prefix('/').unwrap_or(href);
    let source = rest.split(['?', '#']).next().unwrap_or("");
    let matched = ROUTE_PREFIXES
        .iter()
        .filter(|(prefix, _)| source == *prefix || source.starts_with(&format!("{prefix}/")))
        .max_by_key(|(prefix, _)| prefix.len());
    let Some((prefix, path)) = matched else {
        return href.to_owned();
    };
    let tail = &rest[prefix.len()..];
    format!("/holdings/__route_scope/{path}{tail}")
        .strip_prefix("/holdings/__route_scope")
        .unwrap_or_default()
        .to_owned()
}

/// Port of the retained handler's `canonicalDestinationLinks({data})`:
/// only string values under destination keys change.
fn canonical_destination_links(value: &mut Value) {
    match value {
        Value::Array(items) => {
            for item in items {
                canonical_destination_links(item);
            }
        }
        Value::Object(map) => {
            for (key, item) in map.iter_mut() {
                if is_destination_key(key)
                    && let Value::String(href) = item
                {
                    *href = canonical_destination_link(href);
                } else {
                    canonical_destination_links(item);
                }
            }
        }
        _ => {}
    }
}

/// Pure target check, exercised without a live pool.
pub fn validate_targets(targets: &[SelfServiceHttpTarget]) -> Result<(), BusinessError> {
    let mut seen = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || seen
                .insert((&target.host, &target.holding_slug), ())
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if targets.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(())
}

pub fn self_service_http_router(
    targets: Vec<SelfServiceHttpTarget>,
) -> Result<Router, BusinessError> {
    validate_targets(&targets)?;
    let configured = targets
        .into_iter()
        .map(|target| ((target.host.clone(), target.holding_slug.clone()), target))
        .collect();
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/self-service/summary",
            get(read_summary),
        )
        .with_state(Arc::new(SelfServiceHttpState {
            targets: configured,
        })))
}

async fn read_summary(
    State(state): State<Arc<SelfServiceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        let headers = request.headers().clone();
        ensure_empty_body(request).await?;
        target
            .backend
            .summary(&target.host, &target.holding_slug, &headers)
            .await
    }
    .await;
    match result {
        Ok(summary) => {
            let work_count = summary.work_count;
            let mut value = summary.value();
            canonical_destination_links(&mut value);
            bounded(value, work_count)
        }
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoopBackend;

    impl SelfServiceHttpBackend for NoopBackend {
        fn summary<'a>(
            &'a self,
            _host: &'a str,
            _holding_slug: &'a str,
            _headers: &'a HeaderMap,
        ) -> SelfServiceHttpFuture<'a, SelfServiceSummary> {
            Box::pin(async {
                Ok(SelfServiceSummary {
                    data: serde_json::json!({}),
                    work_count: None,
                })
            })
        }
    }

    fn target(host: &str, slug: &str) -> SelfServiceHttpTarget {
        SelfServiceHttpTarget {
            host: host.into(),
            holding_slug: slug.into(),
            origin: "https://acme.jesadakorn.com".into(),
            backend: Arc::new(NoopBackend),
        }
    }

    #[test]
    fn target_configuration_requires_exact_distinct_hosts() {
        assert!(validate_targets(&[target("acme.jesadakorn.com", "acme")]).is_ok());
        assert_eq!(
            validate_targets(&[target("acme.jesadakorn.com", "BAD SLUG")])
                .unwrap_err()
                .code,
            "NATIVE_RECORDS_SELF_SERVICE_CONFIG_INVALID"
        );
        assert!(
            validate_targets(&[
                target("acme.jesadakorn.com", "acme"),
                target("acme.jesadakorn.com", "acme"),
            ])
            .is_err()
        );
        assert!(validate_targets(&[]).is_err());
    }

    use erpx_platform_runtime_server::public::http_support::serve;
    use std::sync::Mutex;

    #[derive(Clone)]
    enum Outcome {
        Ok(SelfServiceSummary),
        Err(BusinessError),
    }

    struct FakeBackend {
        seen: Arc<Mutex<Vec<String>>>,
        outcome: Outcome,
    }

    impl SelfServiceHttpBackend for FakeBackend {
        fn summary<'a>(
            &'a self,
            host: &'a str,
            holding_slug: &'a str,
            _headers: &'a HeaderMap,
        ) -> SelfServiceHttpFuture<'a, SelfServiceSummary> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("{host}|{holding_slug}"));
                match &self.outcome {
                    Outcome::Ok(summary) => Ok(SelfServiceSummary {
                        data: summary.data.clone(),
                        work_count: summary.work_count,
                    }),
                    Outcome::Err(error) => {
                        Err(BusinessError::new(error.kind, error.code, error.message))
                    }
                }
            })
        }
    }

    fn fake_target(
        host: &str,
        slug: &str,
        seen: Arc<Mutex<Vec<String>>>,
        outcome: Outcome,
    ) -> SelfServiceHttpTarget {
        SelfServiceHttpTarget {
            host: host.into(),
            holding_slug: slug.into(),
            origin: format!("https://{host}"),
            backend: Arc::new(FakeBackend { seen, outcome }),
        }
    }

    async fn start(router: Router) -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        addr
    }

    async fn http(addr: std::net::SocketAddr, raw: &str) -> (u16, String, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        (status, body, text)
    }

    fn get(path: &str, host: &str) -> String {
        format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n")
    }

    #[tokio::test]
    async fn success_exact_bytes_and_headers() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = self_service_http_router(vec![
            fake_target(
                "acme.example.test",
                "acme",
                seen.clone(),
                Outcome::Ok(SelfServiceSummary {
                    data: serde_json::json!({
                        "companyId": "c1",
                        "nextShift": null,
                        "rosterRequired": true,
                    }),
                    work_count: Some(3),
                }),
            ),
            fake_target(
                "svc.example.test",
                "acme",
                seen.clone(),
                Outcome::Ok(SelfServiceSummary {
                    data: serde_json::json!({"companyId": "c2"}),
                    work_count: None,
                }),
            ),
        ])
        .unwrap();
        let addr = start(router).await;

        let (status, body, text) = http(
            addr,
            &get(
                "/api/v1/holdings/acme/self-service/summary",
                "acme.example.test",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            r#"{"data":{"companyId":"c1","nextShift":null,"rosterRequired":true}}"#
        );
        let lower = text.to_ascii_lowercase();
        assert!(lower.contains("cache-control: private, no-store"), "{text}");
        assert!(lower.contains("x-erpx-work-count: 3"), "{text}");
        assert!(lower.contains("referrer-policy: no-referrer"), "{text}");
        assert!(lower.contains("x-content-type-options: nosniff"), "{text}");

        let (status, body, text) = http(
            addr,
            &get(
                "/api/v1/holdings/acme/self-service/summary",
                "svc.example.test",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body, r#"{"data":{"companyId":"c2"}}"#);
        assert!(text.to_ascii_lowercase().contains("x-erpx-work-count: unknown"));

        assert_eq!(
            *seen.lock().unwrap(),
            vec![
                "acme.example.test|acme".to_owned(),
                "svc.example.test|acme".to_owned(),
            ]
        );
    }

    #[tokio::test]
    async fn backend_errors_map_to_exact_status_and_bytes() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let cases = [
            (
                "unauth.example.test",
                BusinessError::new(
                    FailureKind::Unauthenticated,
                    "UNAUTHENTICATED",
                    "Sign in to continue.",
                ),
                401,
                r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in to continue."}}"#,
            ),
            (
                "forbid.example.test",
                BusinessError::new(
                    FailureKind::Forbidden,
                    "FORBIDDEN",
                    "This action is unavailable in your current role.",
                ),
                403,
                r#"{"error":{"code":"FORBIDDEN","message":"This action is unavailable in your current role."}}"#,
            ),
            (
                "invalid.example.test",
                request_invalid(),
                422,
                r#"{"error":{"code":"RECORDS_SELF_SERVICE_REQUEST_INVALID","message":"Choose a valid self-service scope."}}"#,
            ),
            (
                "conflict.example.test",
                BusinessError::new(
                    FailureKind::Conflict,
                    "COMPANY_REQUIRED",
                    "Select an active Company to continue.",
                ),
                409,
                r#"{"error":{"code":"COMPANY_REQUIRED","message":"Select an active Company to continue."}}"#,
            ),
            (
                "down.example.test",
                BusinessError::new(
                    FailureKind::Unavailable,
                    "NATIVE_RECORDS_SELF_SERVICE_UNAVAILABLE",
                    "The native Records self-service summary is unavailable.",
                ),
                503,
                r#"{"error":{"code":"NATIVE_RECORDS_SELF_SERVICE_UNAVAILABLE","message":"The native Records self-service summary is unavailable."}}"#,
            ),
        ];
        let router = self_service_http_router(
            cases
                .iter()
                .map(|(host, error, _, _)| {
                    fake_target(
                        host,
                        "acme",
                        seen.clone(),
                        Outcome::Err(BusinessError::new(
                            error.kind,
                            error.code,
                            error.message,
                        )),
                    )
                })
                .collect(),
        )
        .unwrap();
        let addr = start(router).await;
        for (host, _, expected_status, expected_body) in &cases {
            let (status, body, _) = http(
                addr,
                &get("/api/v1/holdings/acme/self-service/summary", host),
            )
            .await;
            assert_eq!(status, *expected_status, "{host}");
            assert_eq!(body, *expected_body, "{host}");
        }
        assert_eq!(seen.lock().unwrap().len(), cases.len());
    }

    #[tokio::test]
    async fn transport_rejections_exact_bytes_and_skip_backend() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = self_service_http_router(vec![fake_target(
            "acme.example.test",
            "acme",
            seen.clone(),
            Outcome::Ok(SelfServiceSummary {
                data: serde_json::json!({"companyId": "c1"}),
                work_count: Some(0),
            }),
        )])
        .unwrap();
        let addr = start(router).await;
        let not_found = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
        let invalid = r#"{"error":{"code":"RECORDS_SELF_SERVICE_REQUEST_INVALID","message":"Choose a valid self-service scope."}}"#;
        for (raw, expected_status, expected_body) in [
            (
                get(
                    "/api/v1/holdings/acme/self-service/summary",
                    "unknown.example.test",
                ),
                404,
                not_found,
            ),
            (
                get(
                    "/api/v1/holdings/other/self-service/summary",
                    "acme.example.test",
                ),
                404,
                not_found,
            ),
            (
                get(
                    "/api/v1/holdings/acme/self-service/summary?x=1",
                    "acme.example.test",
                ),
                422,
                invalid,
            ),
            (
                "GET /api/v1/holdings/acme/self-service/summary HTTP/1.1\r\nHost: acme.example.test\r\nContent-Length: 2\r\nConnection: close\r\n\r\nxx"
                    .to_owned(),
                422,
                invalid,
            ),
            (
                "GET /api/v1/holdings/acme/self-service/summary HTTP/1.1\r\nHost: acme.example.test\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n"
                    .to_owned(),
                422,
                invalid,
            ),
            (
                "POST /api/v1/holdings/acme/self-service/summary HTTP/1.1\r\nHost: acme.example.test\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    .to_owned(),
                405,
                "",
            ),
        ] {
            let (status, body, _) = http(addr, &raw).await;
            assert_eq!(status, expected_status, "{raw}");
            assert_eq!(body, expected_body, "{raw}");
        }
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn destination_links_rewrite_href_fields_only() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = self_service_http_router(vec![fake_target(
            "acme.example.test",
            "acme",
            seen,
            Outcome::Ok(SelfServiceSummary {
                data: serde_json::json!({
                    "attention": [{
                        "href": "/finance/invoices/inv-1",
                        "apiHref": "/api/v1/holdings/acme/work/items/w1",
                        "path": "/finance/invoices/inv-1",
                    }],
                    "recentRequests": [{"detail_href": "/requests/req-9"}],
                }),
                work_count: Some(1),
            }),
        )])
        .unwrap();
        let addr = start(router).await;
        let (status, body, _) = http(
            addr,
            &get(
                "/api/v1/holdings/acme/self-service/summary",
                "acme.example.test",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            r#"{"data":{"attention":[{"apiHref":"/api/v1/holdings/acme/work/items/w1","href":"/finance/documents/invoices/inv-1","path":"/finance/invoices/inv-1"}],"recentRequests":[{"detail_href":"/services/desk/req-9"}]}}"#
        );
    }
}

impl SelfServiceHttpBackend for SelfServiceApplication {
    fn summary<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> SelfServiceHttpFuture<'a, SelfServiceSummary> {
        Box::pin(async move {
            let actor = self.actor.resolve(host, holding_slug, headers).await?;
            self.summary_for(&actor).await
        })
    }
}

pub struct SystemClock;

impl SystemClock {
    pub fn now_ms(&self) -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis() as i64)
            .unwrap_or(0)
    }
}

impl SelfServiceApplication {
    pub fn new(
        actor: Arc<dyn ActorPort>,
        staff: Arc<dyn crate::application::self_service::StaffPort>,
        shift: Arc<dyn crate::application::self_service::ShiftPort>,
        leave: Arc<dyn crate::application::self_service::LeavePort>,
        overtime: Arc<dyn crate::application::self_service::OvertimePort>,
        work: Arc<dyn crate::application::self_service::WorkPort>,
    ) -> Self {
        let clock = Arc::new(SystemClock);
        Self::new_with_clock(
            Arc::new(ActorBridge(actor)),
            staff,
            shift,
            leave,
            overtime,
            work,
            Arc::new(move || clock.now_ms()),
        )
    }
}
