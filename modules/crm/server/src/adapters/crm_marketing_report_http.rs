//! Native HTTP ingress for `GET /reports/crm-marketing`.
//!
//! This is the transport successor of the retired shared Next route: it keeps
//! the exact registered-host/origin admission, bounded query and
//! `{Cache-Control: private, no-store}` envelope, but delegates the read to the
//! owner port. No SQL or TypeScript fallback lives in this module; the owner
//! report adapter (`sales_report.rs`) executes the statement on composition's
//! serializable unit.
use crate::application::crm_marketing_report::{
    CrmMarketingReportFuture, CrmMarketingReportPayload,
};
use crate::domain::crm_marketing_report::{CrmMarketingReportQuery, request_invalid};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Query, Request, Response, Router, State,
    StatusCode, get, header, to_bytes,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Native route mounted by composition for the reports/crm-marketing family.
pub const CRM_MARKETING_REPORT_PATH: &str = "/api/v1/holdings/{holding_slug}/reports/crm-marketing";

const QUERY_LIMIT: usize = 4096;

pub struct CrmMarketingReportRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub query: CrmMarketingReportQuery,
}

/// Composition-owned session, Company scope and owner-unit adapter.
pub trait CrmMarketingReportBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: CrmMarketingReportRequest<'a>,
    ) -> CrmMarketingReportFuture<'a, CrmMarketingReportPayload>;
}

pub struct CrmMarketingReportTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn CrmMarketingReportBackend>,
}

type Targets = BTreeMap<(String, String), CrmMarketingReportTarget>;

struct CrmMarketingReportState {
    targets: Targets,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "CRM_MARKETING_REPORT_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b':'))
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(request_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| request_invalid()))
        .transpose()
}

fn find_target<'a>(
    targets: &'a Targets,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a CrmMarketingReportTarget, BusinessError> {
    let host = unique_header(headers, "host")?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    let target = targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)?;
    let mut origins = headers.get_all("origin").iter();
    if origins
        .next()
        .is_some_and(|value| value.to_str().ok() != Some(target.origin.as_str()))
        || origins.next().is_some()
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "REPORT_ORIGIN",
            "The report is available from its Holding origin.",
        ));
    }
    Ok(target)
}

/// Register one exact `host` + `holding_slug` target per registered Holding.
pub fn crm_marketing_report_router(
    targets: Vec<CrmMarketingReportTarget>,
) -> Result<Router, BusinessError> {
    let mut registered = BTreeMap::new();
    for target in targets {
        if !valid_host(&target.host)
            || target.origin.strip_prefix("https://") != Some(target.host.as_str())
            || !valid_slug(&target.holding_slug)
            || registered
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if registered.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Router::new()
        .route(CRM_MARKETING_REPORT_PATH, get(read))
        .with_state(Arc::new(CrmMarketingReportState {
            targets: registered,
        })))
}

fn bounded(value: Value) -> Response {
    let mut response = Json(value).into_response();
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

fn error_response(error: BusinessError) -> Response {
    let status = match error.kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    };
    (
        status,
        Json(json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

async fn read(
    State(state): State<Arc<CrmMarketingReportState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = find_target(&state.targets, request.headers(), &slug)?;
        let bytes = request.uri().query().unwrap_or("").as_bytes();
        if bytes.len() > QUERY_LIMIT
            || bytes.iter().enumerate().any(|(index, byte)| {
                *byte == b'%'
                    && !bytes
                        .get(index + 1..index + 3)
                        .is_some_and(|hex| hex.iter().all(u8::is_ascii_hexdigit))
            })
        {
            return Err(request_invalid());
        }
        let Query(query) = Query::<CrmMarketingReportQuery>::try_from_uri(request.uri())
            .map_err(|_| request_invalid())?;
        query.validate()?;
        let (parts, body) = request.into_parts();
        to_bytes(body, 0).await.map_err(|_| request_invalid())?;
        target
            .backend
            .read(CrmMarketingReportRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &parts.headers,
                query,
            })
            .await
    }
    .await;
    // The retired TS handler wraps every report in {data}; the executor
    // returns the bare report for both kinds, so wrap at this shared point.
    result.map_or_else(error_response, |value| bounded(json!({"data": value})))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_is_the_retired_shared_route() {
        assert_eq!(
            CRM_MARKETING_REPORT_PATH,
            "/api/v1/holdings/{holding_slug}/reports/crm-marketing"
        );
    }

    #[test]
    fn duplicate_registered_targets_are_rejected() {
        struct Backend;
        impl CrmMarketingReportBackend for Backend {
            fn read<'a>(
                &'a self,
                _: CrmMarketingReportRequest<'a>,
            ) -> CrmMarketingReportFuture<'a, CrmMarketingReportPayload> {
                Box::pin(async { Ok(json!({})) })
            }
        }
        assert_eq!(
            crm_marketing_report_router(vec![]).unwrap_err().code,
            "CRM_MARKETING_REPORT_CONFIGURATION_INVALID"
        );
        let target = || CrmMarketingReportTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(Backend),
        };
        assert!(crm_marketing_report_router(vec![target()]).is_ok());
        assert_eq!(
            crm_marketing_report_router(vec![target(), target()])
                .unwrap_err()
                .code,
            "CRM_MARKETING_REPORT_CONFIGURATION_INVALID"
        );
    }

    #[test]
    fn origin_must_match_the_registered_host() {
        struct Backend;
        impl CrmMarketingReportBackend for Backend {
            fn read<'a>(
                &'a self,
                _: CrmMarketingReportRequest<'a>,
            ) -> CrmMarketingReportFuture<'a, CrmMarketingReportPayload> {
                Box::pin(async { Ok(json!({})) })
            }
        }
        let mut targets = BTreeMap::new();
        targets.insert(
            ("acme.jesadakorn.com".to_owned(), "acme".to_owned()),
            CrmMarketingReportTarget {
                host: "acme.jesadakorn.com".to_owned(),
                holding_slug: "acme".to_owned(),
                origin: "https://acme.jesadakorn.com".to_owned(),
                backend: Arc::new(Backend),
            },
        );
        let mut headers = HeaderMap::new();
        headers.insert("host", HeaderValue::from_static("acme.jesadakorn.com"));
        headers.insert(
            "origin",
            HeaderValue::from_static("https://other.example.com"),
        );
        let error = find_target(&targets, &headers, "acme")
            .err()
            .expect("origin mismatch is rejected");
        assert_eq!(error.code, "REPORT_ORIGIN");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    use erpx_platform_runtime_server::public::http_support::serve;
    use std::sync::Mutex;

    const REPORT_PATH: &str = "/api/v1/holdings/acme/reports/crm-marketing";
    const HOST: &str = "acme.jesadakorn.com";
    const ORIGIN: &str = "https://acme.jesadakorn.com";

    struct Probe {
        seen: Arc<Mutex<Vec<(String, Option<String>)>>>,
    }

    impl CrmMarketingReportBackend for Probe {
        fn read<'a>(
            &'a self,
            request: CrmMarketingReportRequest<'a>,
        ) -> CrmMarketingReportFuture<'a, CrmMarketingReportPayload> {
            self.seen.lock().expect("seen").push((
                format!("{:?}", request.query.kind()),
                request.query.campaign_id.clone(),
            ));
            Box::pin(async move {
                if request.query.campaign_id.as_deref() == Some("backend-error") {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "REPORT_ACCESS_REQUIRED",
                        "The original current report authority and purchased history are required.",
                    ));
                }
                Ok(json!({"ok": true}))
            })
        }
    }

    async fn serve_probe() -> (
        std::net::SocketAddr,
        Arc<Mutex<Vec<(String, Option<String>)>>>,
        tokio::task::JoinHandle<()>,
    ) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = crm_marketing_report_router(vec![CrmMarketingReportTarget {
            host: HOST.to_owned(),
            holding_slug: "acme".to_owned(),
            origin: ORIGIN.to_owned(),
            backend: Arc::new(Probe { seen: seen.clone() }),
        }])
        .expect("router");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        (addr, seen, server)
    }

    fn get(path: &str, host: &str, origins: &[&str]) -> String {
        let mut request = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n");
        for origin in origins {
            request.push_str(&format!("Origin: {origin}\r\n"));
        }
        request.push_str("\r\n");
        request
    }

    async fn roundtrip(addr: std::net::SocketAddr, raw: String) -> (u16, String, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect");
        stream.write_all(raw.as_bytes()).await.expect("write");
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.expect("read");
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .expect("status line");
        let head = text.split("\r\n\r\n").next().unwrap_or("").to_lowercase();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        (status, body, head)
    }

    #[tokio::test]
    async fn success_body_is_exact_and_forwards_kind_and_filters() {
        let (addr, seen, server) = serve_probe().await;
        let (status, body, head) = roundtrip(
            addr,
            get(
                &format!("{REPORT_PATH}?kind=marketing&campaignId=campaign-1"),
                HOST,
                &[ORIGIN],
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body, r#"{"data":{"ok":true}}"#);
        assert!(head.contains("cache-control: private, no-store"), "{head}");
        assert_eq!(
            seen.lock().expect("seen").clone(),
            vec![("Marketing".to_owned(), Some("campaign-1".to_owned()))]
        );
        server.abort();
    }

    #[tokio::test]
    async fn error_bodies_are_exact_for_every_http_branch() {
        let (addr, _seen, server) = serve_probe().await;
        let not_found = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
        let origin_forbidden = r#"{"error":{"code":"REPORT_ORIGIN","message":"The report is available from its Holding origin."}}"#;
        let invalid = r#"{"error":{"code":"CRM_SALES_REPORT_REQUEST_INVALID","message":"Review the report filters and use valid ISO dates."}}"#;
        let cases: Vec<(String, u16, &str)> = vec![
            // Unknown target wins over a bad query (retired route resolves the
            // work context before parsing the compatibility query).
            (
                get(
                    &format!("{REPORT_PATH}?kind=bogus"),
                    "other.example.test",
                    &[],
                ),
                404,
                not_found,
            ),
            (
                get(REPORT_PATH, HOST, &["https://evil.example.test"]),
                403,
                origin_forbidden,
            ),
            (
                get(REPORT_PATH, HOST, &[ORIGIN, ORIGIN]),
                403,
                origin_forbidden,
            ),
            (
                get(&format!("{REPORT_PATH}?wat=1"), HOST, &[ORIGIN]),
                422,
                invalid,
            ),
            (
                get(&format!("{REPORT_PATH}?kind=bogus"), HOST, &[ORIGIN]),
                422,
                invalid,
            ),
            (
                get(&format!("{REPORT_PATH}?kind=crm&kind=crm"), HOST, &[ORIGIN]),
                422,
                invalid,
            ),
            (
                get(&format!("{REPORT_PATH}?from=28/11/2026"), HOST, &[ORIGIN]),
                422,
                invalid,
            ),
            (
                get(
                    &format!("{REPORT_PATH}?kind=marketing&campaignId=backend-error"),
                    HOST,
                    &[ORIGIN],
                ),
                403,
                r#"{"error":{"code":"REPORT_ACCESS_REQUIRED","message":"The original current report authority and purchased history are required."}}"#,
            ),
        ];
        for (raw, status, body) in cases {
            let (actual_status, actual_body, _head) = roundtrip(addr, raw).await;
            assert_eq!(actual_status, status);
            assert_eq!(actual_body, body);
        }
        server.abort();
    }
}
