//! Axum HTTP ingress for the native customer-access sources read.
//!
//! The handler validates transport facts, delegates to the application port
//! and returns the complete owner payload. It never prepares or executes SQL
//! and never falls back to a TypeScript route.
use crate::application::access_sources::SourcesFuture;
use crate::domain::access::AccessSourceRow;
use crate::domain::access_sources::AccessSourcesQuery;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, IntoResponse, Json, Path, Query, Request, Response, Router, State, StatusCode, get,
    header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Native route mounted by composition for the customer-access family.
pub const CUSTOMER_ACCESS_SOURCES_PATH: &str =
    "/api/v1/holdings/{holding_slug}/customer-access/sources";

#[derive(Clone, Debug, Default, Deserialize)]
pub struct AccessSourcesParams {
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub department: Option<String>,
}

pub struct AccessSourcesRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub query: AccessSourcesQuery,
}

/// Composition-owned session, Company scope, purchase admission and owner-unit
/// adapter. The router never mints a session or a Company and accepts no SQL.
pub trait AccessSourcesBackend: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: AccessSourcesRequest<'a>,
    ) -> SourcesFuture<'a, Vec<AccessSourceRow>>;
}

#[derive(Clone)]
pub struct AccessSourcesTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub company_id: String,
    pub backend: Arc<dyn AccessSourcesBackend>,
}

struct AccessSourcesState {
    targets: BTreeMap<(String, String, String), AccessSourcesTarget>,
}

fn invalid_input() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "CUSTOMER_ACCESS_SOURCES_REQUEST_INVALID",
        "Use one bounded customer-access source request.",
    )
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "CUSTOMER_ACCESS_SOURCES_CONFIG_INVALID",
        "Use exact distinct registered targets.",
    )
}

fn valid_origin(value: &str) -> bool {
    value.strip_prefix("https://").is_some_and(|rest| {
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (rest, None),
        };
        !host.is_empty()
            && !host
                .bytes()
                .any(|b| matches!(b, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|port| {
                (1..=5).contains(&port.chars().count())
                    && port.bytes().all(|b| b.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
    })
}

fn unique<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid_input());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid_input()))
        .transpose()
}

fn company_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_COMPANY_REQUIRED",
        "Select the Company before reading this Holding workspace.",
    )
}

fn context_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Your work role changed. Reload and review before submitting.",
    )
}

fn target<'a>(
    state: &'a AccessSourcesState,
    headers: &'a HeaderMap,
    slug: &str,
) -> Result<(&'a AccessSourcesTarget, &'a str), BusinessError> {
    let host = unique(headers, "host")?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    let requested = unique(headers, "x-erpx-context-company")?;
    let found = match requested {
        Some(company) => match state
            .targets
            .get(&(host.to_owned(), slug.to_owned(), company.to_owned()))
        {
            Some(found) => found,
            None => {
                let known = state
                    .targets
                    .keys()
                    .any(|(h, s, _)| h.as_str() == host && s.as_str() == slug);
                return Err(if known {
                    context_changed()
                } else {
                    missing()
                });
            }
        },
        None => {
            let mut candidates = state
                .targets
                .iter()
                .filter(|((h, s, _), _)| h.as_str() == host && s.as_str() == slug)
                .map(|(_, found)| found);
            let first = candidates.next().ok_or_else(missing)?;
            if candidates.next().is_some() {
                return Err(company_required());
            }
            first
        }
    };
    if unique(headers, "origin")?.is_some_and(|value| value != found.origin) {
        return Err(forbidden());
    }
    Ok((found, host))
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

/// Pin the complete four-field source payload. A partial projection or an
/// extra field fails closed instead of masquerading as parity.
fn valid_source(value: &Value) -> bool {
    value.as_object().is_some_and(|object| {
        object.len() == 4
            && ["id", "number", "name", "version"]
                .iter()
                .all(|key| object.contains_key(*key))
            && object["id"].as_str().is_some_and(|id| !id.is_empty())
            && object["number"].as_str().is_some_and(|n| !n.is_empty())
            && object["name"].as_str().is_some_and(|n| !n.is_empty())
            && object["version"].as_i64().is_some_and(|v| v >= 1)
    })
}

fn success(rows: Vec<AccessSourceRow>) -> Response {
    let sources: Vec<Value> = rows.iter().map(AccessSourceRow::to_json).collect();
    if !sources.iter().all(valid_source) {
        return error_response(BusinessError::new(
            FailureKind::Unavailable,
            "CUSTOMER_ACCESS_SOURCES_UNAVAILABLE",
            "The approved customer document list is not available.",
        ));
    }
    let mut response = (
        StatusCode::OK,
        Json(serde_json::json!({"data":{"sources":sources}})),
    )
        .into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, header::HeaderValue::from_static(value));
    }
    response
}

async fn read_sources(
    State(state): State<Arc<AccessSourcesState>>,
    Path(slug): Path<String>,
    Query(params): Query<AccessSourcesParams>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let (found, host) = target(&state, &headers, &slug)?;
        let query = AccessSourcesQuery {
            company_id: found.company_id.clone(),
            branch_id: params.branch,
            department_id: params.department,
        };
        found
            .backend
            .execute(AccessSourcesRequest {
                host,
                holding_slug: &found.holding_slug,
                headers: &headers,
                query,
            })
            .await
    }
    .await;
    match result {
        Ok(rows) => success(rows),
        Err(error) => error_response(error),
    }
}

/// Build the native customer-access sources router from exact registered
/// targets. Duplicate or malformed targets fail closed at construction.
pub fn customer_access_sources_router(
    targets: Vec<AccessSourcesTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.holding_slug.is_empty()
            || target.company_id.is_empty()
            || !valid_origin(&target.origin)
            || configured
                .insert(
                    (
                        target.host.clone(),
                        target.holding_slug.clone(),
                        target.company_id.clone(),
                    ),
                    target,
                )
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    Ok(Router::new()
        .route(CUSTOMER_ACCESS_SOURCES_PATH, get(read_sources))
        .with_state(Arc::new(AccessSourcesState {
            targets: configured,
        })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct FakeBackend;
    impl AccessSourcesBackend for FakeBackend {
        fn execute<'a>(
            &'a self,
            _: AccessSourcesRequest<'a>,
        ) -> SourcesFuture<'a, Vec<AccessSourceRow>> {
            Box::pin(async { Ok(vec![]) })
        }
    }

    fn fixture_target() -> AccessSourcesTarget {
        target_for("company-1")
    }

    fn target_for(company_id: &str) -> AccessSourcesTarget {
        AccessSourcesTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            company_id: company_id.into(),
            backend: Arc::new(FakeBackend),
        }
    }

    fn target_with_port() -> AccessSourcesTarget {
        AccessSourcesTarget {
            host: "acme.example.test:3100".into(),
            origin: "https://acme.example.test:3100".into(),
            ..fixture_target()
        }
    }

    async fn get_through_router(
        router: Router,
        host: &str,
        origin: Option<&str>,
    ) -> u16 {
        use erpx_platform_runtime_server::public::http_support::serve;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let mut socket = tokio::net::TcpStream::connect(address).await.unwrap();
        let origin_header = origin
            .map(|value| format!("Origin: {value}\r\n"))
            .unwrap_or_default();
        socket
            .write_all(
                format!(
                    "GET /api/v1/holdings/acme/customer-access/sources HTTP/1.1\r\nHost: {host}\r\n{origin_header}Connection: close\r\n\r\n"
                )
                .as_bytes(),
            )
            .await
            .unwrap();
        let mut bytes = Vec::new();
        socket.read_to_end(&mut bytes).await.unwrap();
        server.abort();
        let text = String::from_utf8_lossy(&bytes);
        text.lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap()
    }

    fn state(targets: Vec<AccessSourcesTarget>) -> AccessSourcesState {
        AccessSourcesState {
            targets: targets
                .into_iter()
                .map(|target| {
                    (
                        (
                            target.host.clone(),
                            target.holding_slug.clone(),
                            target.company_id.clone(),
                        ),
                        target,
                    )
                })
                .collect(),
        }
    }

    fn headers(company: Option<&str>) -> HeaderMap {
        use erpx_platform_runtime_server::public::http_support::{HeaderName, HeaderValue};
        let mut headers = HeaderMap::new();
        headers.insert(
            header::HOST,
            HeaderValue::from_static("acme.example.test"),
        );
        if let Some(company) = company {
            headers.insert(
                HeaderName::from_static("x-erpx-context-company"),
                HeaderValue::from_str(company).unwrap(),
            );
        }
        headers
    }

    fn err(result: Result<(&AccessSourcesTarget, &str), BusinessError>) -> BusinessError {
        match result {
            Err(error) => error,
            Ok(_) => panic!("expected target selection error"),
        }
    }

    #[test]
    fn configuration_rejects_invalid_targets() {
        assert!(customer_access_sources_router(vec![fixture_target()]).is_ok());
        assert!(customer_access_sources_router(vec![
            target_for("company-1"),
            target_for("company-2"),
        ])
        .is_ok());
        let mut bad = fixture_target();
        bad.company_id.clear();
        assert!(customer_access_sources_router(vec![bad]).is_err());
        let mut bad = fixture_target();
        bad.origin = "http://acme.example.test".into();
        assert!(customer_access_sources_router(vec![bad]).is_err());
        assert!(customer_access_sources_router(vec![fixture_target(), fixture_target()]).is_err());
        assert!(customer_access_sources_router(vec![target_with_port()]).is_ok());
        assert!(customer_access_sources_router(vec![fixture_target(), target_with_port()]).is_ok());
    }

    #[tokio::test]
    async fn router_matches_the_exact_registered_host_port_and_origin() {
        let router = customer_access_sources_router(vec![target_with_port()]).unwrap();
        assert_eq!(
            get_through_router(
                router.clone(),
                "acme.example.test:3100",
                Some("https://acme.example.test:3100"),
            )
            .await,
            200
        );
        assert_eq!(
            get_through_router(
                router.clone(),
                "acme.example.test:9999",
                Some("https://acme.example.test:3100"),
            )
            .await,
            404
        );
        assert_eq!(
            get_through_router(
                router.clone(),
                "acme.example.test",
                Some("https://acme.example.test:3100"),
            )
            .await,
            404
        );
        assert_eq!(
            get_through_router(
                router,
                "acme.example.test:3100",
                Some("https://acme.example.test"),
            )
            .await,
            403
        );
    }

    #[test]
    fn selection_picks_exact_company_and_preserves_single_target() {
        let multi = state(vec![target_for("company-1"), target_for("company-2")]);
        let picked_headers = headers(Some("company-2"));
        let picked = target(&multi, &picked_headers, "acme").unwrap();
        assert_eq!(picked.0.company_id, "company-2");
        let single = state(vec![target_for("company-1")]);
        assert_eq!(
            target(&single, &headers(None), "acme").unwrap().0.company_id,
            "company-1"
        );
        assert_eq!(
            target(&single, &headers(Some("company-1")), "acme")
                .unwrap()
                .0
                .company_id,
            "company-1"
        );
    }

    #[test]
    fn selection_never_falls_back_from_an_explicit_mismatched_company() {
        let multi = state(vec![target_for("company-1"), target_for("company-2")]);
        let missing_company = err(target(&multi, &headers(None), "acme"));
        assert_eq!(missing_company.code, "WORK_COMPANY_REQUIRED");
        assert_eq!(missing_company.kind, FailureKind::Conflict);
        let forged = err(target(&multi, &headers(Some("company-unknown")), "acme"));
        assert_eq!(forged.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(forged.kind, FailureKind::Conflict);
        let single = state(vec![target_for("company-1")]);
        let forged_single = err(target(&single, &headers(Some("company-unknown")), "acme"));
        assert_eq!(forged_single.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(forged_single.kind, FailureKind::Conflict);
    }

    #[test]
    fn selection_rejects_duplicate_company_header_and_404s_unknown_targets() {
        use erpx_platform_runtime_server::public::http_support::{HeaderName, HeaderValue};
        let multi = state(vec![target_for("company-1"), target_for("company-2")]);
        let mut duplicate = headers(Some("company-1"));
        duplicate.append(
            HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_static("company-2"),
        );
        assert_eq!(
            err(target(&multi, &duplicate, "acme")).kind,
            FailureKind::InvalidInput
        );
        let known = state(vec![target_for("company-1")]);
        let mut wrong_host = headers(Some("company-1"));
        wrong_host.insert(
            header::HOST,
            HeaderValue::from_static("unknown.example.test"),
        );
        assert_eq!(err(target(&known, &wrong_host, "acme")).code, "NOT_FOUND");
        assert_eq!(
            err(target(&known, &headers(Some("company-1")), "unknown")).code,
            "NOT_FOUND"
        );
        assert_eq!(
            err(target(&known, &headers(Some("company-unknown")), "unknown")).code,
            "NOT_FOUND"
        );
    }

    #[test]
    fn origin_is_still_checked_against_the_selected_company_target() {
        use erpx_platform_runtime_server::public::http_support::HeaderValue;
        let multi = state(vec![target_for("company-1"), target_for("company-2")]);
        let mut mismatched = headers(Some("company-2"));
        mismatched.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://other.example.test"),
        );
        assert_eq!(
            err(target(&multi, &mismatched, "acme")).kind,
            FailureKind::Forbidden
        );
    }

    #[test]
    fn payload_validation_requires_all_four_fields() {
        assert!(valid_source(
            &json!({"id":"a","number":"SO-1","name":"Acme","version":1})
        ));
        assert!(!valid_source(
            &json!({"id":"a","number":"SO-1","version":1})
        ));
        assert!(!valid_source(
            &json!({"id":"a","number":"SO-1","name":"Acme","version":0})
        ));
    }

    #[test]
    fn origin_is_checked_against_the_exact_registered_value() {
        assert!(valid_origin("https://acme.example.test"));
        assert!(valid_origin("https://acme.example.test:3100"));
        assert!(valid_origin("https://acme.example.test:65535"));
        assert!(!valid_origin("http://acme.example.test"));
        assert!(!valid_origin("https://acme.example.test/path"));
        assert!(!valid_origin("https://acme.example.test:3100/path"));
        assert!(!valid_origin("https://acme.example.test:0"));
        assert!(!valid_origin("https://acme.example.test:65536"));
        assert!(!valid_origin("https://acme.example.test:123456"));
        assert!(!valid_origin("https://acme.example.test:abc"));
        assert!(!valid_origin("https://acme.example.test:"));
        assert!(!valid_origin("https://acme.example.test:3100:9999"));
    }
}
