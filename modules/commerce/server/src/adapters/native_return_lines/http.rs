//! Owner-local axum ingress for the native Commerce return-line read.
//!
//! Exact Holding targets, unique Host/Company/Record headers, bounded
//! identities, no-store responses and explicit error mapping. The handler
//! never constructs SQL: it calls the application port, whose adapter executes
//! the owner statement.

use super::application::{CommerceReturnLineRead, read_lines};
use super::domain::{project, valid_id};
use super::postgres::PgCommerceReturnLineRead;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, routing::get, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{collections::BTreeMap, sync::Arc};

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_RECORD: HeaderName = HeaderName::from_static("x-erpx-context-record");

/// Exact registered Holding target; composition supplies these explicitly.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LaneTarget {
    pub host: String,
    pub holding_slug: String,
}

type Reader = Arc<dyn CommerceReturnLineRead>;

struct LaneState {
    targets: BTreeMap<(String, String), Reader>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "COMMERCE_RETURN_LINE_READ_REQUEST_INVALID",
        "Use one bounded Commerce return-line read.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "COMMERCE_RETURN_LINE_READ_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_'
        })
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
        .transpose()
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

fn state_with_readers(entries: Vec<(LaneTarget, Reader)>) -> Result<Arc<LaneState>, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, reader) in entries {
        if target.host.is_empty()
            || target.host.chars().count() > 253
            || !valid_slug(&target.holding_slug)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), reader)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Arc::new(LaneState {
        targets: configured,
    }))
}

/// Mountable router. Composition supplies one pool and exact targets; the
/// owner owns the reader, its SQL and its response projection.
pub fn router(pool: DatabasePool, targets: Vec<LaneTarget>) -> Result<Router, BusinessError> {
    router_for_holdings(
        targets
            .into_iter()
            .map(|target| (target, pool.clone()))
            .collect(),
    )
}

/// Per-Holding mount: each target carries its own pool, so a request can only
/// read its own Holding and never falls back to another target.
pub fn router_for_holdings(
    targets: Vec<(LaneTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    let readers = targets
        .into_iter()
        .map(|(target, pool)| {
            (
                target,
                Arc::new(PgCommerceReturnLineRead::new(pool)) as Reader,
            )
        })
        .collect();
    Ok(mount(state_with_readers(readers)?))
}

/// Reader-injected constructor used by the owner's own tests.
pub fn router_with_reader(
    reader: Reader,
    targets: Vec<LaneTarget>,
) -> Result<Router, BusinessError> {
    Ok(mount(state_with_readers(
        targets
            .into_iter()
            .map(|target| (target, reader.clone()))
            .collect(),
    )?))
}

fn mount(state: Arc<LaneState>) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/return-lines",
            get(read),
        )
        .with_state(state)
}

/// Pure request processing shared by the router and the unit tests.
async fn process(
    headers: &HeaderMap,
    slug: &str,
    lane: &LaneState,
) -> Result<serde_json::Value, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|host| !host.is_empty() && host.chars().count() <= 253)
        .ok_or_else(missing)?;
    let company = unique_header(headers, CONTEXT_COMPANY)?
        .filter(|value| valid_id(value))
        .ok_or_else(invalid)?;
    let order_id = unique_header(headers, CONTEXT_RECORD)?
        .filter(|value| valid_id(value))
        .ok_or_else(invalid)?;
    let reader = lane
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)?;
    let lines = read_lines(reader.as_ref(), company, order_id).await?;
    Ok(project(lines))
}

async fn read(
    State(lane): State<Arc<LaneState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = process(request.headers(), &slug, &lane).await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::super::application::ReturnLineFuture;
    use super::super::domain::ReturnLine;
    use super::*;
    use std::sync::Mutex;

    #[derive(Clone)]
    struct Probe {
        seen: Arc<Mutex<Vec<(String, String)>>>,
    }

    impl CommerceReturnLineRead for Probe {
        fn read<'a>(
            &'a self,
            company: &'a str,
            order_id: &'a str,
        ) -> ReturnLineFuture<'a, Vec<ReturnLine>> {
            let seen = self.seen.clone();
            let company = company.to_owned();
            let order_id = order_id.to_owned();
            Box::pin(async move {
                seen.lock().expect("lock").push((company, order_id));
                Ok(vec![ReturnLine {
                    id: "fl-1".to_owned(),
                    fulfillment_id: "f-1".to_owned(),
                    order_line_id: "ol-1".to_owned(),
                    quantity_milli: 2000,
                    value_minor: 500,
                    subtotal_minor: 500,
                    tax_minor: 35,
                    product_id: "p-1".to_owned(),
                    item_type: "stock".to_owned(),
                    description: "part".to_owned(),
                    sku: "SKU-1".to_owned(),
                    returned_milli: 1000,
                }])
            })
        }
    }

    fn target(host: &str, slug: &str) -> LaneTarget {
        LaneTarget {
            host: host.to_owned(),
            holding_slug: slug.to_owned(),
        }
    }

    fn headers(host: &str, company: &str, record: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_str(host).expect("host"));
        headers.insert(
            CONTEXT_COMPANY,
            HeaderValue::from_str(company).expect("company"),
        );
        headers.insert(
            CONTEXT_RECORD,
            HeaderValue::from_str(record).expect("record"),
        );
        headers
    }

    #[tokio::test]
    async fn complete_payload_and_company_scope() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let probe = Probe { seen: seen.clone() };
        let lane = state_with_readers(vec![(
            target("acme.example.test", "acme"),
            Arc::new(probe) as Reader,
        )])
        .expect("state");
        let value = process(&headers("acme.example.test", "co-1", "o-1"), "acme", &lane)
            .await
            .expect("read");
        assert_eq!(value["data"][0]["id"], "fl-1");
        assert_eq!(value["data"][0]["returned_milli"], 1000);
        assert_eq!(value["data"][0]["sku"], "SKU-1");
        assert_eq!(value["data"][0].as_object().expect("row").len(), 12);
        assert_eq!(
            *seen.lock().expect("lock"),
            vec![("co-1".to_owned(), "o-1".to_owned())]
        );
    }

    #[tokio::test]
    async fn wrong_host_duplicate_headers_and_bad_scope_fail_closed() {
        let lane = state_with_readers(vec![(
            target("acme.example.test", "acme"),
            Arc::new(Probe {
                seen: Arc::new(Mutex::new(Vec::new())),
            }) as Reader,
        )])
        .expect("state");
        assert_eq!(
            process(
                &headers("attacker.example.test", "co-1", "o-1"),
                "acme",
                &lane
            )
            .await
            .unwrap_err()
            .kind,
            FailureKind::NotFound
        );
        assert_eq!(
            process(
                &headers("acme.example.test", "bad company!", "o-1"),
                "acme",
                &lane
            )
            .await
            .unwrap_err()
            .kind,
            FailureKind::InvalidInput
        );
        assert_eq!(
            process(
                &headers("acme.example.test", "co-1", "bad id!"),
                "acme",
                &lane
            )
            .await
            .unwrap_err()
            .kind,
            FailureKind::InvalidInput
        );
        let mut duplicate = headers("acme.example.test", "co-1", "o-1");
        duplicate.append(CONTEXT_COMPANY, HeaderValue::from_static("co-2"));
        assert_eq!(
            process(&duplicate, "acme", &lane).await.unwrap_err().kind,
            FailureKind::InvalidInput
        );
    }

    #[test]
    fn router_requires_exact_distinct_targets() {
        let reader: Reader = Arc::new(Probe {
            seen: Arc::new(Mutex::new(Vec::new())),
        });
        assert!(
            router_with_reader(reader.clone(), vec![target("acme.example.test", "acme")]).is_ok()
        );
        assert!(router_with_reader(reader.clone(), vec![]).is_err());
        assert!(
            router_with_reader(
                reader.clone(),
                vec![
                    target("acme.example.test", "acme"),
                    target("acme.example.test", "acme")
                ],
            )
            .is_err()
        );
        assert!(router_with_reader(reader, vec![target("", "acme")],).is_err());
    }

    async fn serve(probe: Probe) -> std::net::SocketAddr {
        let reader: Reader = Arc::new(probe);
        let router =
            router_with_reader(reader, vec![target("acme.example.test", "acme")]).expect("router");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        addr
    }

    async fn http(addr: std::net::SocketAddr, raw: &str) -> (u16, String, String) {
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
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        (status, text, body)
    }

    fn get(path: &str, host: Option<&str>, company: Option<&str>, record: Option<&str>) -> String {
        let host = host.map_or_else(String::new, |value| format!("Host: {value}\r\n"));
        let company = company.map_or_else(String::new, |value| {
            format!("x-erpx-context-company: {value}\r\n")
        });
        let record = record.map_or_else(String::new, |value| {
            format!("x-erpx-context-record: {value}\r\n")
        });
        format!("GET {path} HTTP/1.1\r\n{host}{company}{record}Connection: close\r\n\r\n")
    }

    #[tokio::test]
    async fn router_success_exact_bytes_and_bounded_headers() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = serve(Probe { seen: seen.clone() }).await;
        let raw = get(
            "/api/v1/holdings/acme/commerce/return-lines",
            Some("acme.example.test"),
            Some("co-1"),
            Some("o-1"),
        );
        let (status, text, body) = http(addr, &raw).await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            "{\"data\":[{\"description\":\"part\",\"fulfillment_id\":\"f-1\",\"id\":\"fl-1\",\"item_type\":\"stock\",\"order_line_id\":\"ol-1\",\"product_id\":\"p-1\",\"quantity_milli\":2000,\"returned_milli\":1000,\"sku\":\"SKU-1\",\"subtotal_minor\":500,\"tax_minor\":35,\"value_minor\":500}]}"
        );
        let headers = text.to_ascii_lowercase();
        assert!(
            headers.contains("content-type: application/json"),
            "{headers}"
        );
        assert!(
            headers.contains("cache-control: private, no-store"),
            "{headers}"
        );
        assert!(
            headers.contains("referrer-policy: no-referrer"),
            "{headers}"
        );
        assert!(
            headers.contains("x-content-type-options: nosniff"),
            "{headers}"
        );
        assert_eq!(
            *seen.lock().expect("lock"),
            vec![("co-1".to_owned(), "o-1".to_owned())]
        );
    }

    #[tokio::test]
    async fn router_errors_exact_codes_and_statuses() {
        let addr = serve(Probe {
            seen: Arc::new(Mutex::new(Vec::new())),
        })
        .await;
        let path = "/api/v1/holdings/acme/commerce/return-lines";
        let not_found = "{\"error\":{\"code\":\"NOT_FOUND\",\"message\":\"Not found.\"}}";
        let invalid = "{\"error\":{\"code\":\"COMMERCE_RETURN_LINE_READ_REQUEST_INVALID\",\"message\":\"Use one bounded Commerce return-line read.\"}}";
        for (raw, status, body) in [
            (
                get(path, Some("attacker.example.test"), Some("co-1"), Some("o-1")),
                404,
                not_found,
            ),
            (
                get(
                    "/api/v1/holdings/other/commerce/return-lines",
                    Some("acme.example.test"),
                    Some("co-1"),
                    Some("o-1"),
                ),
                404,
                not_found,
            ),
            (
                get(path, Some("acme.example.test"), Some("bad company!"), Some("o-1")),
                422,
                invalid,
            ),
            (
                get(path, Some("acme.example.test"), Some("co-1"), Some("bad id!")),
                422,
                invalid,
            ),
            (
                get(path, Some("acme.example.test"), Some("co-1"), None),
                422,
                invalid,
            ),
            (
                "GET /api/v1/holdings/acme/commerce/return-lines HTTP/1.1\r\nHost: acme.example.test\r\nx-erpx-context-company: co-1\r\nx-erpx-context-company: co-2\r\nx-erpx-context-record: o-1\r\nConnection: close\r\n\r\n"
                    .to_owned(),
                422,
                invalid,
            ),
            (
                "GET /api/v1/holdings/acme/commerce/return-lines HTTP/1.0\r\nx-erpx-context-company: co-1\r\nx-erpx-context-record: o-1\r\nConnection: close\r\n\r\n"
                    .to_owned(),
                404,
                not_found,
            ),
        ] {
            let (actual_status, _text, actual_body) = http(addr, &raw).await;
            assert_eq!(actual_status, status, "raw: {raw:?}");
            assert_eq!(actual_body, body, "raw: {raw:?}");
        }
    }

    #[tokio::test]
    async fn router_rejects_wrong_method_and_trailing_slash() {
        let addr = serve(Probe {
            seen: Arc::new(Mutex::new(Vec::new())),
        })
        .await;
        let post = "POST /api/v1/holdings/acme/commerce/return-lines HTTP/1.1\r\nHost: acme.example.test\r\nx-erpx-context-company: co-1\r\nx-erpx-context-record: o-1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        let (status, _text, body) = http(addr, post).await;
        assert_eq!(status, 405);
        assert_eq!(body, "");
        let slash = get(
            "/api/v1/holdings/acme/commerce/return-lines/",
            Some("acme.example.test"),
            Some("co-1"),
            Some("o-1"),
        );
        let (status, _text, body) = http(addr, &slash).await;
        assert_eq!(status, 404);
        assert_eq!(body, "");
    }
}
