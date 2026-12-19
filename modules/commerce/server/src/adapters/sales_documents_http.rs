//! Owner-local HTTP ingress for the native Commerce quotation/sales-order
//! documents page read (`commerceSalesDocuments` successor).
//!
//! Transport facts only: registered Host/Holding target, exact origin and
//! bounded exact query parsing. The Account session, `commerce.read`
//! permission, purchased-history admission (`requireCommercePurchasedRead`
//! successor), Company/branch/department authority and the serializable
//! owner unit (including `lock_sales_documents_sources`) remain composition
//! responsibilities supplied through the backend trait; the router never
//! mints a session, actor, Company scope, permission or package admission.
use crate::adapters::order_http::{
    CommerceOriginPolicy, bounded, error_response, missing, origin_forbidden, unique_header,
    valid_origin,
};
use crate::adapters::sales_documents::{SalesDocumentsQuery, read_sales_documents};
use crate::domain::order::{request_invalid, source_invalid};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, Path, Request, Response, Router, State, get, serde_json,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::{future::Future, pin::Pin, sync::Arc};

pub type CommerceSalesDocumentsHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct CommerceSalesDocumentsHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub query: SalesDocumentsQuery,
}

/// Composition-owned session, permission, purchase and owner-unit adapter.
/// The backend resolves the full selected WorkContext, enforces
/// `commerce.read` plus the purchased history read for the requested kind,
/// locks the document sources, and runs `read_sales_documents`.
pub trait CommerceSalesDocumentsHttpBackend: Send + Sync {
    fn sales_documents<'a>(
        &'a self,
        request: CommerceSalesDocumentsHttpRequest<'a>,
    ) -> CommerceSalesDocumentsHttpFuture<'a, Value>;
}

/// Convenience for composition backends: run the owner read on the supplied
/// connection and map persistence failures to business errors.
pub async fn read_sales_documents_page(
    c: &mut sqlx::PgConnection,
    company: &str,
    branch: Option<&str>,
    department: Option<&str>,
    query: &SalesDocumentsQuery,
) -> Result<Value, BusinessError> {
    read_sales_documents(c, company, branch, department, query)
        .await
        .map_err(|error| match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => BusinessError::new(
                FailureKind::Unavailable,
                "COMMERCE_SALES_DOCUMENTS_UNAVAILABLE",
                "The sales documents page is unavailable.",
            ),
        })
}

pub struct CommerceSalesDocumentsHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn CommerceSalesDocumentsHttpBackend>,
}

pub struct CommerceSalesDocumentsHttpState {
    targets: BTreeMap<(String, String), CommerceSalesDocumentsHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a CommerceSalesDocumentsHttpTarget,
    host: &'a str,
}

fn parse_query(raw: Option<&str>) -> Result<SalesDocumentsQuery, BusinessError> {
    let mut query = SalesDocumentsQuery {
        view: String::new(),
        q: String::new(),
        status: String::new(),
        start_date: None,
        end_date: None,
        cursor: None,
    };
    let Some(raw) = raw.filter(|value| !value.is_empty()) else {
        return Err(request_invalid());
    };
    let mut seen = BTreeSet::new();
    for (key, value) in url::form_urlencoded::parse(raw.as_bytes()) {
        if value.chars().count() > 2000
            || value.chars().any(char::is_control)
            || key.chars().any(char::is_control)
            || !seen.insert(key.to_string())
        {
            return Err(request_invalid());
        }
        match key.as_ref() {
            "view" => query.view = value.into_owned(),
            "q" => query.q = value.into_owned(),
            "status" => query.status = value.into_owned(),
            "startDate" if !value.is_empty() => query.start_date = Some(value.into_owned()),
            "endDate" if !value.is_empty() => query.end_date = Some(value.into_owned()),
            "cursor" if !value.is_empty() => query.cursor = Some(value.into_owned()),
            "startDate" | "endDate" | "cursor" => {}
            _ => return Err(request_invalid()),
        }
    }
    if query.view.is_empty() {
        return Err(request_invalid());
    }
    Ok(query)
}

impl CommerceSalesDocumentsHttpState {
    pub fn new(
        targets: Vec<CommerceSalesDocumentsHttpTarget>,
    ) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, CommerceOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<CommerceSalesDocumentsHttpTarget>,
        policy: CommerceOriginPolicy,
    ) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || target.holding_slug.chars().count() > 128
                || !target.holding_slug.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'_' | b'-')
                })
                || !valid_origin(&target.origin, &target.host, policy)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), target)
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "COMMERCE_SALES_DOCUMENTS_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self {
            targets: configured,
        })
    }

    fn target<'a>(
        &'a self,
        headers: &'a HeaderMap,
        holding_slug: &str,
    ) -> Result<ParsedTarget<'a>, BusinessError> {
        let host = unique_header(headers, "host")?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let target = self
            .targets
            .get(&(host.to_owned(), holding_slug.to_owned()))
            .ok_or_else(missing)?;
        let origin = unique_header(headers, "origin")?;
        if origin.is_some_and(|value| value != target.origin) {
            return Err(origin_forbidden());
        }
        Ok(ParsedTarget { target, host })
    }

    /// Exact GET handler used by both the Router and owner tests.
    pub async fn sales_documents(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self.sales_documents_inner(headers, holding_slug, query_raw).await {
            Ok(page) => bounded(serde_json::json!({"data": page})),
            Err(error) => error_response(error),
        }
    }

    async fn sales_documents_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Result<Value, BusinessError> {
        let target = self.target(headers, holding_slug)?;
        let query = parse_query(query_raw)?;
        let page = target
            .target
            .backend
            .sales_documents(CommerceSalesDocumentsHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                headers,
                query,
            })
            .await?;
        let object = page.as_object().ok_or_else(source_invalid)?;
        if !object.contains_key("items")
            || !object.contains_key("nextCursor")
            || !object.contains_key("previousCursor")
            || !object.contains_key("hasMore")
        {
            return Err(source_invalid());
        }
        Ok(page)
    }
}

async fn sales_documents_handler(
    State(state): State<Arc<CommerceSalesDocumentsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .sales_documents(&parts.headers, &slug, parts.uri.query())
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn commerce_sales_documents_http_router(
    targets: Vec<CommerceSalesDocumentsHttpTarget>,
) -> Result<Router, BusinessError> {
    commerce_sales_documents_http_router_with_origin_policy(
        targets,
        CommerceOriginPolicy::Production,
    )
}

pub fn commerce_sales_documents_http_router_with_origin_policy(
    targets: Vec<CommerceSalesDocumentsHttpTarget>,
    policy: CommerceOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = CommerceSalesDocumentsHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/sales-documents",
            get(sales_documents_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
        fail: Option<BusinessError>,
        bad_page: bool,
    }

    impl CommerceSalesDocumentsHttpBackend for Probe {
        fn sales_documents<'a>(
            &'a self,
            request: CommerceSalesDocumentsHttpRequest<'a>,
        ) -> CommerceSalesDocumentsHttpFuture<'a, Value> {
            self.seen.lock().unwrap().push(format!(
                "{}|{}|{}|{}|{}|{}|{}|{}",
                request.host,
                request.holding_slug,
                request.query.view,
                request.query.q,
                request.query.status,
                request.query.start_date.as_deref().unwrap_or(""),
                request.query.end_date.as_deref().unwrap_or(""),
                request.query.cursor.as_deref().unwrap_or(""),
            ));
            let fail = self.fail.clone();
            let bad_page = self.bad_page;
            Box::pin(async move {
                if let Some(error) = fail {
                    return Err(error);
                }
                if bad_page {
                    return Ok(serde_json::json!({"items": []}));
                }
                Ok(serde_json::json!({
                    "items": [{
                        "id": "order-1",
                        "number": "QT-1",
                        "party_name": "Acme",
                        "page_key": "2026-01-01 00:00:00+00"
                    }],
                    "nextCursor": null,
                    "previousCursor": null,
                    "hasMore": false
                }))
            })
        }
    }

    async fn server(probe: Probe) -> std::net::SocketAddr {
        let router = commerce_sales_documents_http_router(vec![
            CommerceSalesDocumentsHttpTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.example.test".into(),
                backend: Arc::new(probe),
            },
        ])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router)
                    .await;
        });
        addr
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, Value, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (status, serde_json::from_str(body).unwrap_or(Value::Null), text)
    }

    fn get(path: &str, host: &str, origin: Option<&str>) -> String {
        let origin = origin.map_or_else(String::new, |v| format!("Origin: {v}\r\n"));
        format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n{origin}Connection: close\r\n\r\n")
    }

    const ROUTE: &str = "/api/v1/holdings/acme/commerce/sales-documents";

    fn probe(seen: Arc<Mutex<Vec<String>>>) -> Probe {
        Probe { seen, fail: None, bad_page: false }
    }

    #[test]
    fn target_configuration_requires_distinct_exact_holdings() {
        let backend: Arc<dyn CommerceSalesDocumentsHttpBackend> = Arc::new(probe(
            Arc::new(Mutex::new(Vec::new())),
        ));
        let target = || CommerceSalesDocumentsHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        };
        assert!(commerce_sales_documents_http_router(vec![target()]).is_ok());
        assert!(commerce_sales_documents_http_router(vec![target(), target()]).is_err());
        assert!(
            commerce_sales_documents_http_router(vec![CommerceSalesDocumentsHttpTarget {
                origin: "http://acme.example.test".into(),
                ..target()
            }])
            .is_err()
        );
    }

    #[tokio::test]
    async fn success_page_exact_body_and_query_forwarding() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = server(probe(seen.clone())).await;
        let path = format!(
            "{ROUTE}?view=quote&q=acme&status=draft&startDate=2026-01-01&endDate=2026-01-31&cursor=a%2Bb%3Dc"
        );
        // Absent Origin is served; present Origin must be exact.
        let (status, body, headers) = http(addr, get(&path, "acme.example.test", None)).await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            serde_json::json!({"data":{
                "items":[{
                    "id":"order-1","number":"QT-1","party_name":"Acme",
                    "page_key":"2026-01-01 00:00:00+00"
                }],
                "nextCursor":null,"previousCursor":null,"hasMore":false
            }})
        );
        assert!(headers.contains("cache-control: private, no-store"), "{headers}");
        assert!(headers.contains("referrer-policy: no-referrer"), "{headers}");
        assert!(headers.contains("x-content-type-options: nosniff"), "{headers}");

        let (status, _) = {
            let (status, body, _) = http(
                addr,
                get(&path, "acme.example.test", Some("https://acme.example.test")),
            )
            .await;
            assert_eq!(body["data"]["hasMore"], false);
            (status, body)
        };
        assert_eq!(status, 200);
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                "acme.example.test|acme|quote|acme|draft|2026-01-01|2026-01-31|a+b=c",
                "acme.example.test|acme|quote|acme|draft|2026-01-01|2026-01-31|a+b=c",
            ]
        );
    }

    #[tokio::test]
    async fn transport_rejections_exact_bodies() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = server(probe(seen.clone())).await;
        let query = "?view=sales&q=acme";
        let not_found =
            serde_json::json!({"error":{"code":"NOT_FOUND","message":"Not found."}});
        let request_invalid = serde_json::json!({"error":{
            "code":"COMMERCE_ORDER_REQUEST_INVALID",
            "message":"Use one bounded Commerce order request."
        }});
        for (raw, expected_status, expected_body) in [
            (
                get(&format!("{ROUTE}{query}"), "missing.example.test", None),
                404,
                not_found.clone(),
            ),
            (
                get(
                    "/api/v1/holdings/missing/commerce/sales-documents?view=sales",
                    "acme.example.test",
                    None,
                ),
                404,
                not_found,
            ),
            (
                get(
                    &format!("{ROUTE}{query}"),
                    "acme.example.test",
                    Some("https://evil.example.test"),
                ),
                403,
                serde_json::json!({"error":{
                    "code":"ORIGIN_FORBIDDEN","message":"Use the application origin."
                }}),
            ),
            (get(ROUTE, "acme.example.test", None), 422, request_invalid.clone()),
            (
                get(&format!("{ROUTE}?q=acme"), "acme.example.test", None),
                422,
                request_invalid.clone(),
            ),
            (
                get(&format!("{ROUTE}?view=sales&view=quote"), "acme.example.test", None),
                422,
                request_invalid.clone(),
            ),
            (
                get(&format!("{ROUTE}?view=sales&bogus=1"), "acme.example.test", None),
                422,
                request_invalid,
            ),
        ] {
            let (status, body, _) = http(addr, raw).await;
            assert_eq!(status, expected_status);
            assert_eq!(body, expected_body);
        }
        assert!(seen.lock().unwrap().is_empty());

        let post = format!(
            "POST {ROUTE}{query} HTTP/1.1\r\nHost: acme.example.test\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        let (status, _, _) = http(addr, post).await;
        assert_eq!(status, 405);
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn backend_error_and_malformed_page_exact_bodies() {
        let failing = Probe {
            seen: Arc::new(Mutex::new(Vec::new())),
            fail: Some(BusinessError::new(
                FailureKind::Conflict,
                "COMMERCE_SALES_DOCUMENTS_CHANGED",
                "Synthetic changed sales document source.",
            )),
            bad_page: false,
        };
        let addr = server(failing).await;
        let (status, body, _) = http(
            addr,
            get(&format!("{ROUTE}?view=sales"), "acme.example.test", None),
        )
        .await;
        assert_eq!(status, 409);
        assert_eq!(
            body,
            serde_json::json!({"error":{
                "code":"COMMERCE_SALES_DOCUMENTS_CHANGED",
                "message":"Synthetic changed sales document source."
            }})
        );

        let malformed = Probe {
            seen: Arc::new(Mutex::new(Vec::new())),
            fail: None,
            bad_page: true,
        };
        let addr = server(malformed).await;
        let (status, body, _) = http(
            addr,
            get(&format!("{ROUTE}?view=sales"), "acme.example.test", None),
        )
        .await;
        assert_eq!(status, 503);
        assert_eq!(
            body,
            serde_json::json!({"error":{
                "code":"COMMERCE_ORDER_SOURCE_INVALID",
                "message":"The current Commerce order source is invalid."
            }})
        );
    }

    #[test]
    fn parse_query_requires_view_and_exact_keys() {
        let query = parse_query(Some("view=quote&q=acme&status=draft")).unwrap();
        assert_eq!(query.view, "quote");
        assert_eq!(query.q, "acme");
        assert_eq!(query.status, "draft");
        assert!(parse_query(Some("q=acme")).is_err());
        assert!(parse_query(None).is_err());
        assert!(parse_query(Some("view=sales&view=quote")).is_err());
        assert!(parse_query(Some("view=sales&bogus=1")).is_err());
        assert!(parse_query(Some("view=sales&startDate=")).is_ok());
    }
}
