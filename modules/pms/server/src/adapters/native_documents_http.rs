//! Owner-local axum router for the native PMS document entrypoint reads.
//!
//! Both routes are isolated by an exact Host + registered Holding slug and a
//! single Company identity header. The owner executes the SQL with sqlx and
//! returns the complete retired payload; a missing/malformed native reply fails
//! closed in the TypeScript transport instead of falling back to TS SQL.

use crate::adapters::native_documents_postgres::PgDocumentRead;
use crate::application::native_documents::{
    DocumentQuery, DocumentRead, PostingQuery,
};
use crate::domain::native_documents::{
    invalid_configuration, invalid_request, unavailable, valid_id,
    valid_slug,
};
#[cfg(test)]
use crate::application::native_documents::DocumentFuture;
#[cfg(test)]
use crate::domain::native_documents::{DocumentRow, RelatedPosting};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, routing::get, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::Arc;

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");

const QUERY_LIMIT: usize = 4 * 1024;

/// Registered Holding target. Host and slug must both match one config entry.
pub struct DocumentTarget {
    pub host: String,
    pub holding_slug: String,
}

/// Deterministic reader used by unit tests. Production uses the Pg reader.
#[cfg(test)]
pub struct ProbeDocumentRead<L, P> {
    load: L,
    postings: P,
}

#[cfg(test)]
impl<L, P> ProbeDocumentRead<L, P>
where
    L: Fn(&str, &DocumentQuery) -> DocumentFuture<'static, Option<DocumentRow>> + Send + Sync,
    P: Fn(&str, &PostingQuery) -> DocumentFuture<'static, Option<Vec<RelatedPosting>>>
        + Send
        + Sync,
{
    pub fn new(load: L, postings: P) -> Self {
        Self { load, postings }
    }
}

#[cfg(test)]
impl<L, P> DocumentRead for ProbeDocumentRead<L, P>
where
    L: Fn(&str, &DocumentQuery) -> DocumentFuture<'static, Option<DocumentRow>> + Send + Sync,
    P: Fn(&str, &PostingQuery) -> DocumentFuture<'static, Option<Vec<RelatedPosting>>>
        + Send
        + Sync,
{
    fn load<'a>(
        &'a self,
        company: &'a str,
        query: &'a DocumentQuery,
    ) -> DocumentFuture<'a, Option<DocumentRow>> {
        (self.load)(company, query)
    }

    fn postings<'a>(
        &'a self,
        company: &'a str,
        query: &'a PostingQuery,
    ) -> DocumentFuture<'a, Option<Vec<RelatedPosting>>> {
        (self.postings)(company, query)
    }
}

type Readers = BTreeMap<(String, String), Arc<dyn DocumentRead>>;

struct LaneState {
    targets: Readers,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn permissions(headers: &HeaderMap) -> Result<Vec<String>, BusinessError> {
    match unique_header(headers, CONTEXT_PERMISSIONS)? {
        Some(value) => Ok(value
            .split(',')
            .map(|value| value.trim().to_owned())
            .collect()),
        None => Ok(Vec::new()),
    }
}

fn held(permissions: &[String], name: &str) -> bool {
    permissions.iter().any(|permission| permission == name)
}

fn authorized(permissions: &[String]) -> Result<(), BusinessError> {
    if !held(permissions, "pms.read") && !held(permissions, "finance.read") {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "PMS_NATIVE_DOCUMENTS_FORBIDDEN",
            "The document read is not permitted.",
        ));
    }
    if !held(permissions, "pms.cashier") && !held(permissions, "pms.reports") {
        return Err(missing());
    }
    Ok(())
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

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid_request());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid_request()))
        .transpose()
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn percent_decode(value: &str) -> Result<String, BusinessError> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = bytes.get(index + 1).copied().and_then(hex_value);
            let low = bytes.get(index + 2).copied().and_then(hex_value);
            let (Some(high), Some(low)) = (high, low) else {
                return Err(invalid_request());
            };
            out.push(high * 16 + low);
            index += 3;
        } else if bytes[index] == b'+' {
            out.push(b' ');
            index += 1;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).map_err(|_| invalid_request())
}

/// One bounded query fact with duplicate-name refusal. Missing, malformed or
/// duplicated names fail with the same JSON error as an invalid value, so no
/// extractor rejection body leaks onto the wire.
fn query_param(request: &Request, name: &str) -> Result<String, BusinessError> {
    let raw = request.uri().query().ok_or_else(invalid_request)?;
    if raw.chars().count() > QUERY_LIMIT {
        return Err(invalid_request());
    }
    let mut found = None;
    for pair in raw.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        if percent_decode(key)? != name {
            continue;
        }
        if found.is_some() {
            return Err(invalid_request());
        }
        found = Some(percent_decode(value)?);
    }
    found.ok_or_else(invalid_request)
}

fn reader_map(
    targets: Vec<(DocumentTarget, Arc<dyn DocumentRead>)>,
) -> Result<Readers, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, reader) in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), reader)
                .is_some()
        {
            return Err(invalid_configuration());
        }
    }
    if configured.is_empty() {
        return Err(invalid_configuration());
    }
    Ok(configured)
}

fn route(state: Arc<LaneState>) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/pms/native-documents/document",
            get(document),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/pms/native-documents/postings",
            get(postings),
        )
        .with_state(state)
}

/// Composition-facing constructor: one owner reader per registered Holding,
/// built from that Holding's own database pool.
pub fn router_for_holdings(
    targets: Vec<(DocumentTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    let readers = targets
        .into_iter()
        .map(|(target, pool)| {
            (
                target,
                Arc::new(PgDocumentRead::new(pool)) as Arc<dyn DocumentRead>,
            )
        })
        .collect();
    Ok(route(Arc::new(LaneState {
        targets: reader_map(readers)?,
    })))
}

/// Test-facing constructor: inject one deterministic reader per target.
pub fn router_with_readers(
    targets: Vec<(DocumentTarget, Arc<dyn DocumentRead>)>,
) -> Result<Router, BusinessError> {
    Ok(route(Arc::new(LaneState {
        targets: reader_map(targets)?,
    })))
}

/// Test-facing constructor: one injected reader shared by all targets.
pub fn router_with_reader(
    reader: Arc<dyn DocumentRead>,
    targets: Vec<DocumentTarget>,
) -> Result<Router, BusinessError> {
    router_with_readers(
        targets
            .into_iter()
            .map(|target| (target, reader.clone()))
            .collect(),
    )
}

/// Keep the fail-closed code reachable from the owner's public surface.
pub fn unavailable_error() -> BusinessError {
    unavailable()
}

#[derive(Debug, Deserialize)]
pub struct DocumentParams {
    pub id: String,
}

#[derive(Debug, Deserialize)]
pub struct PostingParams {
    pub property: String,
    pub id: String,
}

async fn document(
    State(state): State<Arc<LaneState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let host = unique_header(request.headers(), header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let reader = state
            .targets
            .get(&(host.to_owned(), slug.clone()))
            .ok_or_else(missing)?;
        let company = unique_header(request.headers(), CONTEXT_COMPANY)?
            .filter(|value| valid_id(value))
            .ok_or_else(invalid_request)?;
        let id = query_param(&request, "id")?;
        if !valid_id(&id) {
            return Err(invalid_request());
        }
        authorized(&permissions(request.headers())?)?;
        let row = reader.load(company, &DocumentQuery { id }).await?;
        let row = row.map(|row| {
            serde_json::json!({
                "id": row.id,
                "property_id": row.property_id,
                "guest_account_id": row.guest_account_id,
                "kind": row.kind,
                "finance_id": row.finance_id,
                "snapshot_json": row.snapshot_json,
                "created_at": row.created_at,
            })
        });
        Ok::<_, BusinessError>(serde_json::json!({"document": row}))
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

async fn postings(
    State(state): State<Arc<LaneState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let host = unique_header(request.headers(), header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let reader = state
            .targets
            .get(&(host.to_owned(), slug.clone()))
            .ok_or_else(missing)?;
        let company = unique_header(request.headers(), CONTEXT_COMPANY)?
            .filter(|value| valid_id(value))
            .ok_or_else(invalid_request)?;
        let property = query_param(&request, "property")?;
        let id = query_param(&request, "id")?;
        if !valid_id(&property) || !valid_id(&id) {
            return Err(invalid_request());
        }
        let permissions = permissions(request.headers())?;
        authorized(&permissions)?;
        let rows = if held(&permissions, "finance.read") {
            reader
                .postings(
                    company,
                    &PostingQuery {
                        property,
                        document: id,
                    },
                )
                .await?
        } else {
            None
        };
        let rows = rows.map(|rows| {
            rows.into_iter()
                .map(|row| serde_json::json!({"journal_id": row.journal_id}))
                .collect::<Vec<_>>()
        });
        Ok::<_, BusinessError>(serde_json::json!({"postings": rows}))
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::serve;
    use std::sync::Mutex;

    const HOST: &str = "acme.example.test";

    fn row() -> DocumentRow {
        DocumentRow {
            id: "doc-1".to_owned(),
            property_id: "property-1".to_owned(),
            guest_account_id: "guest-1".to_owned(),
            kind: "receipt".to_owned(),
            finance_id: Some("finance-1".to_owned()),
            snapshot_json: "{\"amount\":100}".to_owned(),
            created_at: 99,
        }
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes);
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (
            status,
            serde_json::from_str(body).unwrap_or(serde_json::Value::Null),
        )
    }

    async fn serve_probe(
        seen: Arc<Mutex<Vec<(String, String)>>>,
        answer: Option<DocumentRow>,
        postings: Option<Vec<RelatedPosting>>,
    ) -> (u16, tokio::task::JoinHandle<()>) {
        let seen_load = seen.clone();
        let seen_postings = seen.clone();
        let probe = Arc::new(ProbeDocumentRead::new(
            move |company, query| {
                let company = company.to_owned();
                let id = query.id.clone();
                let seen = seen_load.clone();
                let answer = answer.clone();
                Box::pin(async move {
                    seen.lock().unwrap().push((company, id));
                    Ok::<Option<DocumentRow>, BusinessError>(answer)
                })
            },
            move |company, query| {
                let company = company.to_owned();
                let key = format!("{}:{}", query.property, query.document);
                let seen = seen_postings.clone();
                let postings = postings.clone();
                Box::pin(async move {
                    seen.lock().unwrap().push((company, key));
                    Ok::<Option<Vec<RelatedPosting>>, BusinessError>(postings)
                })
            },
        ));
        let router = router_with_reader(
            probe,
            vec![DocumentTarget {
                host: HOST.to_owned(),
                holding_slug: "acme".to_owned(),
            }],
        )
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        (addr.port(), server)
    }

    fn document_request(host: &str, company: &str, id: &str) -> String {
        format!(
            "GET /api/v1/holdings/acme/pms/native-documents/document?id={id} HTTP/1.1\r\n\
             Host: {host}\r\n\
             Accept: application/json\r\n\
             Connection: close\r\n\
             x-erpx-context-company: {company}\r\n\
             x-erpx-context-permissions: pms.read,pms.cashier\r\n\r\n"
        )
    }

    fn postings_request(host: &str, company: &str, property: &str, id: &str) -> String {
        format!(
            "GET /api/v1/holdings/acme/pms/native-documents/postings?property={property}&id={id} HTTP/1.1\r\n\
             Host: {host}\r\n\
             Accept: application/json\r\n\
             Connection: close\r\n\
             x-erpx-context-company: {company}\r\n\
             x-erpx-context-permissions: pms.read,pms.cashier,finance.read\r\n\r\n"
        )
    }

    #[tokio::test]
    async fn document_payload_parity_and_company_scope() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (port, server) = serve_probe(seen.clone(), Some(row()), None).await;
        let (status, body) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            document_request(HOST, "company", "doc-1"),
        )
        .await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(
            body,
            serde_json::json!({"document": {
                "id": "doc-1",
                "property_id": "property-1",
                "guest_account_id": "guest-1",
                "kind": "receipt",
                "finance_id": "finance-1",
                "snapshot_json": "{\"amount\":100}",
                "created_at": 99,
            }})
        );
        assert_eq!(
            *seen.lock().unwrap(),
            vec![("company".to_owned(), "doc-1".to_owned())]
        );
    }

    #[tokio::test]
    async fn postings_payload_parity() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let postings = Some(vec![
            RelatedPosting {
                journal_id: "j-1".to_owned(),
            },
            RelatedPosting {
                journal_id: "j-2".to_owned(),
            },
        ]);
        let (port, server) = serve_probe(seen.clone(), None, postings).await;
        let (status, body) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            postings_request(HOST, "company", "property-1", "doc-1"),
        )
        .await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(
            body,
            serde_json::json!({"postings": [
                {"journal_id": "j-1"},
                {"journal_id": "j-2"},
            ]})
        );
        assert_eq!(
            *seen.lock().unwrap(),
            vec![("company".to_owned(), "property-1:doc-1".to_owned())]
        );
    }

    #[tokio::test]
    async fn absent_document_is_null() {
        let (port, server) = serve_probe(Arc::new(Mutex::new(Vec::new())), None, None).await;
        let (status, body) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            document_request(HOST, "company", "doc-1"),
        )
        .await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(body, serde_json::json!({"document": null}));
    }

    #[tokio::test]
    async fn wrong_host_fails_closed() {
        let (port, server) = serve_probe(Arc::new(Mutex::new(Vec::new())), Some(row()), None).await;
        let (status, body) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            document_request("attacker.example.test", "company", "doc-1"),
        )
        .await;
        server.abort();
        assert_eq!(status, 404);
        assert_eq!(
            body,
            serde_json::json!({"error": {"code": "NOT_FOUND", "message": "Not found."}})
        );
    }

    #[tokio::test]
    async fn invalid_identity_fails_closed() {
        let (port, server) = serve_probe(Arc::new(Mutex::new(Vec::new())), Some(row()), None).await;
        let (status, body) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            document_request(HOST, "bad company id!", "doc-1"),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            serde_json::json!({"error": {
                "code": "PMS_NATIVE_DOCUMENTS_REQUEST_INVALID",
                "message": "Use one bounded document read.",
            }})
        );
        let (status, body) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            document_request(HOST, "company", "bad%20id!"),
        )
        .await;
        server.abort();
        assert_eq!(status, 422);
        assert_eq!(
            body,
            serde_json::json!({"error": {
                "code": "PMS_NATIVE_DOCUMENTS_REQUEST_INVALID",
                "message": "Use one bounded document read.",
            }})
        );
    }

    #[tokio::test]
    async fn document_without_finance_id_and_absent_postings_are_exact_nulls() {
        let mut row = row();
        row.finance_id = None;
        let (port, server) = serve_probe(Arc::new(Mutex::new(Vec::new())), Some(row), None).await;
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let (status, body) = http(addr, document_request(HOST, "company", "doc-1")).await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            serde_json::json!({"document": {
                "id": "doc-1",
                "property_id": "property-1",
                "guest_account_id": "guest-1",
                "kind": "receipt",
                "finance_id": null,
                "snapshot_json": "{\"amount\":100}",
                "created_at": 99,
            }})
        );
        let (status, body) = http(
            addr,
            postings_request(HOST, "company", "property-1", "doc-1"),
        )
        .await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(body, serde_json::json!({"postings": null}));
    }

    #[tokio::test]
    async fn empty_postings_is_exact_empty_array() {
        let (port, server) =
            serve_probe(Arc::new(Mutex::new(Vec::new())), None, Some(vec![])).await;
        let (status, body) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            postings_request(HOST, "company", "property-1", "doc-1"),
        )
        .await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(body, serde_json::json!({"postings": []}));
    }

    #[tokio::test]
    async fn missing_and_duplicate_company_headers_fail_closed() {
        let (port, server) = serve_probe(Arc::new(Mutex::new(Vec::new())), Some(row()), None).await;
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let rejected = serde_json::json!({"error": {
            "code": "PMS_NATIVE_DOCUMENTS_REQUEST_INVALID",
            "message": "Use one bounded document read.",
        }});
        let missing = format!(
            "GET /api/v1/holdings/acme/pms/native-documents/document?id=doc-1 HTTP/1.1\r\n\
             Host: {HOST}\r\n\
             Accept: application/json\r\n\
             Connection: close\r\n\r\n"
        );
        let (status, body) = http(addr, missing).await;
        assert_eq!(status, 422);
        assert_eq!(body, rejected);
        let duplicate = format!(
            "GET /api/v1/holdings/acme/pms/native-documents/document?id=doc-1 HTTP/1.1\r\n\
             Host: {HOST}\r\n\
             Accept: application/json\r\n\
             Connection: close\r\n\
             x-erpx-context-company: company\r\n\
             x-erpx-context-company: company\r\n\r\n"
        );
        let (status, body) = http(addr, duplicate).await;
        server.abort();
        assert_eq!(status, 422);
        assert_eq!(body, rejected);
    }

    #[tokio::test]
    async fn wrong_slug_fails_closed() {
        let (port, server) = serve_probe(Arc::new(Mutex::new(Vec::new())), Some(row()), None).await;
        let raw = format!(
            "GET /api/v1/holdings/other/pms/native-documents/document?id=doc-1 HTTP/1.1\r\n\
             Host: {HOST}\r\n\
             Accept: application/json\r\n\
             Connection: close\r\n\
             x-erpx-context-company: company\r\n\r\n"
        );
        let (status, body) = http(std::net::SocketAddr::from(([127, 0, 0, 1], port)), raw).await;
        server.abort();
        assert_eq!(status, 404);
        assert_eq!(
            body,
            serde_json::json!({"error": {"code": "NOT_FOUND", "message": "Not found."}})
        );
    }

    #[tokio::test]
    async fn missing_and_duplicate_query_params_fail_closed() {
        let (port, server) =
            serve_probe(Arc::new(Mutex::new(Vec::new())), Some(row()), Some(vec![])).await;
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let rejected = serde_json::json!({"error": {
            "code": "PMS_NATIVE_DOCUMENTS_REQUEST_INVALID",
            "message": "Use one bounded document read.",
        }});
        let head = format!(
            "Host: {HOST}\r\nAccept: application/json\r\nConnection: close\r\n\
             x-erpx-context-company: company\r\n\r\n"
        );
        for raw in [
            format!("GET /api/v1/holdings/acme/pms/native-documents/document HTTP/1.1\r\n{head}"),
            format!(
                "GET /api/v1/holdings/acme/pms/native-documents/document?id=doc-1&id=doc-2 HTTP/1.1\r\n{head}"
            ),
            format!(
                "GET /api/v1/holdings/acme/pms/native-documents/postings?id=doc-1 HTTP/1.1\r\n{head}"
            ),
            format!(
                "GET /api/v1/holdings/acme/pms/native-documents/postings?property=property-1 HTTP/1.1\r\n{head}"
            ),
            format!(
                "GET /api/v1/holdings/acme/pms/native-documents/postings?property=property-1&property=property-1&id=doc-1 HTTP/1.1\r\n{head}"
            ),
        ] {
            let (status, body) = http(addr, raw).await;
            assert_eq!(status, 422);
            assert_eq!(body, rejected);
        }
        let (status, body) = http(
            addr,
            postings_request(HOST, "company", "bad%20id!", "doc-1"),
        )
        .await;
        server.abort();
        assert_eq!(status, 422);
        assert_eq!(body, rejected);
    }

    #[tokio::test]
    async fn reader_failure_is_exact_503_for_both_routes() {
        let probe = Arc::new(ProbeDocumentRead::new(
            |_, _| {
                Box::pin(async { Err::<Option<DocumentRow>, BusinessError>(unavailable_error()) })
            },
            |_, _| {
                Box::pin(async {
                    Err::<Option<Vec<RelatedPosting>>, BusinessError>(unavailable_error())
                })
            },
        ));
        let router = router_with_reader(
            probe,
            vec![DocumentTarget {
                host: HOST.to_owned(),
                holding_slug: "acme".to_owned(),
            }],
        )
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let socket = std::net::SocketAddr::from(([127, 0, 0, 1], addr.port()));
        let expected = serde_json::json!({"error": {
            "code": "PMS_NATIVE_DOCUMENTS_UNAVAILABLE",
            "message": "The native PMS document read is unavailable.",
        }});
        let (status, body) = http(socket, document_request(HOST, "company", "doc-1")).await;
        assert_eq!(status, 503);
        assert_eq!(body, expected);
        let (status, body) = http(
            socket,
            postings_request(HOST, "company", "property-1", "doc-1"),
        )
        .await;
        server.abort();
        assert_eq!(status, 503);
        assert_eq!(body, expected);
    }

    #[test]
    fn configuration_requires_exact_distinct_targets() {
        // The composition-facing surface stays reachable through the public
        // re-export (`crate::public::native_documents`).
        let _ = crate::public::native_documents::router_for_holdings;
        let _ = crate::public::native_documents::router_with_reader;
        let _ = crate::public::native_documents::router_with_readers;
        let _ = crate::public::native_documents::DocumentTarget {
            host: HOST.to_owned(),
            holding_slug: "acme".to_owned(),
        };
        let reader = Arc::new(ProbeDocumentRead::new(
            |_, _| Box::pin(async { Ok::<Option<DocumentRow>, BusinessError>(None) }),
            |_, _| Box::pin(async { Ok::<Option<Vec<RelatedPosting>>, BusinessError>(None) }),
        ));
        let target = || DocumentTarget {
            host: HOST.to_owned(),
            holding_slug: "acme".to_owned(),
        };
        assert!(router_with_reader(reader.clone(), vec![target()]).is_ok());
        assert!(router_with_reader(reader.clone(), vec![target(), target()]).is_err());
        assert!(router_with_reader(reader, vec![]).is_err());
    }

    async fn raw_http(addr: std::net::SocketAddr, raw: String) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    fn raw_body(resp: &str) -> &str {
        resp.split("\r\n\r\n").nth(1).unwrap_or("")
    }

    fn raw_status(resp: &str) -> &str {
        resp.lines().next().unwrap_or("")
    }

    const DOC_200: &str = r#"{"document":{"id":"doc-1","property_id":"property-1","guest_account_id":"guest-1","kind":"receipt","finance_id":"finance-1","snapshot_json":"{\"amount\":100}","created_at":99}}"#;
    const ERR_403: &str = r#"{"error":{"code":"PMS_NATIVE_DOCUMENTS_FORBIDDEN","message":"The document read is not permitted."}}"#;
    const ERR_404: &str = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
    const ERR_422: &str = r#"{"error":{"code":"PMS_NATIVE_DOCUMENTS_REQUEST_INVALID","message":"Use one bounded document read."}}"#;
    const ERR_503: &str = r#"{"error":{"code":"PMS_NATIVE_DOCUMENTS_UNAVAILABLE","message":"The native PMS document read is unavailable."}}"#;

    #[tokio::test]
    async fn success_and_error_bodies_are_byte_exact() {
        let (port, server) = serve_probe(
            Arc::new(Mutex::new(Vec::new())),
            Some(row()),
            Some(vec![RelatedPosting {
                journal_id: "j-1".to_owned(),
            }]),
        )
        .await;
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let head = format!(
            "Host: {HOST}\r\nAccept: application/json\r\nConnection: close\r\n\
             x-erpx-context-company: company\r\n\
             x-erpx-context-permissions: pms.read,pms.cashier,finance.read\r\n\r\n"
        );
        let resp = raw_http(
            addr,
            format!(
                "GET /api/v1/holdings/acme/pms/native-documents/document?id=doc-1 HTTP/1.1\r\n{head}"
            ),
        )
        .await;
        assert!(raw_status(&resp).contains(" 200 "), "{resp}");
        assert_eq!(raw_body(&resp), DOC_200);
        let resp = raw_http(
            addr,
            format!(
                "GET /api/v1/holdings/acme/pms/native-documents/postings?property=property-1&id=doc-1 HTTP/1.1\r\n{head}"
            ),
        )
        .await;
        assert!(raw_status(&resp).contains(" 200 "), "{resp}");
        assert_eq!(raw_body(&resp), r#"{"postings":[{"journal_id":"j-1"}]}"#);
        let resp = raw_http(
            addr,
            format!(
                "GET /api/v1/holdings/acme/pms/native-documents/document?id=doc-1 HTTP/1.1\r\n\
                 Host: attacker.example.test\r\nAccept: application/json\r\nConnection: close\r\n\
                 x-erpx-context-company: company\r\n\r\n"
            ),
        )
        .await;
        assert!(raw_status(&resp).contains(" 404 "), "{resp}");
        assert_eq!(raw_body(&resp), ERR_404);
        let resp = raw_http(
            addr,
            format!(
                "GET /api/v1/holdings/acme/pms/native-documents/document?id=bad%20id! HTTP/1.1\r\n{head}"
            ),
        )
        .await;
        server.abort();
        assert!(raw_status(&resp).contains(" 422 "), "{resp}");
        assert_eq!(raw_body(&resp), ERR_422);

        let probe = Arc::new(ProbeDocumentRead::new(
            |_, _| {
                Box::pin(async { Err::<Option<DocumentRow>, BusinessError>(unavailable_error()) })
            },
            |_, _| {
                Box::pin(async {
                    Err::<Option<Vec<RelatedPosting>>, BusinessError>(unavailable_error())
                })
            },
        ));
        let router = router_with_reader(
            probe,
            vec![DocumentTarget {
                host: HOST.to_owned(),
                holding_slug: "acme".to_owned(),
            }],
        )
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let down_addr =
            std::net::SocketAddr::from(([127, 0, 0, 1], listener.local_addr().unwrap().port()));
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let resp = raw_http(
            down_addr,
            format!(
                "GET /api/v1/holdings/acme/pms/native-documents/document?id=doc-1 HTTP/1.1\r\n{head}"
            ),
        )
        .await;
        server.abort();
        assert!(raw_status(&resp).contains(" 503 "), "{resp}");
        assert_eq!(raw_body(&resp), ERR_503);
    }

    #[tokio::test]
    async fn duplicate_postings_id_and_malformed_queries_fail_closed() {
        let (port, server) = serve_probe(Arc::new(Mutex::new(Vec::new())), Some(row()), None).await;
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let head = format!(
            "Host: {HOST}\r\nAccept: application/json\r\nConnection: close\r\n\
             x-erpx-context-company: company\r\n\r\n"
        );
        let big = "x".repeat(5000);
        for raw in [
            format!(
                "GET /api/v1/holdings/acme/pms/native-documents/postings?property=property-1&id=doc-1&id=doc-2 HTTP/1.1\r\n{head}"
            ),
            format!(
                "GET /api/v1/holdings/acme/pms/native-documents/document?id=%zz HTTP/1.1\r\n{head}"
            ),
            format!(
                "GET /api/v1/holdings/acme/pms/native-documents/document?id=%ff HTTP/1.1\r\n{head}"
            ),
            format!(
                "GET /api/v1/holdings/acme/pms/native-documents/document?id= HTTP/1.1\r\n{head}"
            ),
            format!(
                "GET /api/v1/holdings/acme/pms/native-documents/document?id HTTP/1.1\r\n{head}"
            ),
            format!(
                "GET /api/v1/holdings/acme/pms/native-documents/document?id=doc+1 HTTP/1.1\r\n{head}"
            ),
            format!(
                "GET /api/v1/holdings/acme/pms/native-documents/document?id={big} HTTP/1.1\r\n{head}"
            ),
        ] {
            let resp = raw_http(addr, raw).await;
            assert!(raw_status(&resp).contains(" 422 "), "{resp}");
            assert_eq!(raw_body(&resp), ERR_422);
        }
        server.abort();
    }

    #[tokio::test]
    async fn duplicate_host_and_missing_host_fail_closed() {
        let (port, server) = serve_probe(Arc::new(Mutex::new(Vec::new())), Some(row()), None).await;
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let dup_host = format!(
            "GET /api/v1/holdings/acme/pms/native-documents/document?id=doc-1 HTTP/1.1\r\n\
             Host: {HOST}\r\nHost: {HOST}\r\nAccept: application/json\r\nConnection: close\r\n\
             x-erpx-context-company: company\r\n\r\n"
        );
        let resp = raw_http(addr, dup_host).await;
        assert!(raw_status(&resp).contains(" 422 "), "{resp}");
        assert_eq!(raw_body(&resp), ERR_422);
        let no_host =
            "GET /api/v1/holdings/acme/pms/native-documents/document?id=doc-1 HTTP/1.0\r\n\
             x-erpx-context-company: company\r\n\r\n"
                .to_owned();
        let resp = raw_http(addr, no_host).await;
        server.abort();
        assert!(raw_status(&resp).contains(" 404 "), "{resp}");
        assert_eq!(raw_body(&resp), ERR_404);
    }

    #[tokio::test]
    async fn encoded_valid_id_and_extra_param_succeed() {
        let (port, server) = serve_probe(Arc::new(Mutex::new(Vec::new())), Some(row()), None).await;
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let head = format!(
            "Host: {HOST}\r\nAccept: application/json\r\nConnection: close\r\n\
             x-erpx-context-company: company\r\n\
             x-erpx-context-permissions: pms.read,pms.cashier\r\n\r\n"
        );
        for raw in [
            format!(
                "GET /api/v1/holdings/acme/pms/native-documents/document?id=doc%2D1 HTTP/1.1\r\n{head}"
            ),
            format!(
                "GET /api/v1/holdings/acme/pms/native-documents/document?id=doc-1&foo=bar HTTP/1.1\r\n{head}"
            ),
        ] {
            let resp = raw_http(addr, raw).await;
            assert!(raw_status(&resp).contains(" 200 "), "{resp}");
            assert_eq!(raw_body(&resp), DOC_200);
        }
        server.abort();
    }

    #[tokio::test]
    async fn permissions_gate_document_and_postings() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let postings = Some(vec![RelatedPosting {
            journal_id: "j-1".to_owned(),
        }]);
        let (port, server) = serve_probe(seen.clone(), Some(row()), postings).await;
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let document = |permissions: Option<&str>| {
            let extra = permissions
                .map(|value| format!("x-erpx-context-permissions: {value}\r\n"))
                .unwrap_or_default();
            format!(
                "GET /api/v1/holdings/acme/pms/native-documents/document?id=doc-1 HTTP/1.1\r\n\
                 Host: {HOST}\r\nAccept: application/json\r\nConnection: close\r\n\
                 x-erpx-context-company: company\r\n{extra}\r\n"
            )
        };
        let postings = |permissions: &str| {
            format!(
                "GET /api/v1/holdings/acme/pms/native-documents/postings?property=property-1&id=doc-1 HTTP/1.1\r\n\
                 Host: {HOST}\r\nAccept: application/json\r\nConnection: close\r\n\
                 x-erpx-context-company: company\r\n\
                 x-erpx-context-permissions: {permissions}\r\n\r\n"
            )
        };
        let mut resp = raw_http(addr, document(None)).await;
        assert!(raw_status(&resp).contains(" 403 "), "{resp}");
        assert_eq!(raw_body(&resp), ERR_403);
        resp = raw_http(addr, document(Some("pms.cashier"))).await;
        assert!(raw_status(&resp).contains(" 403 "), "{resp}");
        assert_eq!(raw_body(&resp), ERR_403);
        resp = raw_http(addr, document(Some("pms.read"))).await;
        assert!(raw_status(&resp).contains(" 404 "), "{resp}");
        assert_eq!(raw_body(&resp), ERR_404);
        resp = raw_http(addr, document(Some("finance.read,pms.reports"))).await;
        assert!(raw_status(&resp).contains(" 200 "), "{resp}");
        assert_eq!(raw_body(&resp), DOC_200);
        assert_eq!(
            *seen.lock().unwrap(),
            vec![("company".to_owned(), "doc-1".to_owned())]
        );
        seen.lock().unwrap().clear();
        resp = raw_http(addr, postings("pms.read,pms.cashier")).await;
        assert!(raw_status(&resp).contains(" 200 "), "{resp}");
        assert_eq!(raw_body(&resp), r#"{"postings":null}"#);
        assert!(seen.lock().unwrap().is_empty());
        resp = raw_http(addr, postings("finance.read,pms.reports")).await;
        assert!(raw_status(&resp).contains(" 200 "), "{resp}");
        assert_eq!(raw_body(&resp), r#"{"postings":[{"journal_id":"j-1"}]}"#);
        assert_eq!(
            *seen.lock().unwrap(),
            vec![("company".to_owned(), "property-1:doc-1".to_owned())]
        );
        let duplicate = format!(
            "GET /api/v1/holdings/acme/pms/native-documents/document?id=doc-1 HTTP/1.1\r\n\
             Host: {HOST}\r\nAccept: application/json\r\nConnection: close\r\n\
             x-erpx-context-company: company\r\n\
             x-erpx-context-permissions: pms.read,pms.cashier\r\n\
             x-erpx-context-permissions: pms.read,pms.cashier\r\n\r\n"
        );
        resp = raw_http(addr, duplicate).await;
        server.abort();
        assert!(raw_status(&resp).contains(" 422 "), "{resp}");
        assert_eq!(raw_body(&resp), ERR_422);
    }

    #[tokio::test]
    async fn unsupported_method_is_405_with_empty_body() {
        let (port, server) = serve_probe(Arc::new(Mutex::new(Vec::new())), Some(row()), None).await;
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let raw = format!(
            "POST /api/v1/holdings/acme/pms/native-documents/document?id=doc-1 HTTP/1.1\r\n\
             Host: {HOST}\r\nAccept: application/json\r\nConnection: close\r\n\
             x-erpx-context-company: company\r\n\r\n"
        );
        let resp = raw_http(addr, raw).await;
        server.abort();
        assert!(raw_status(&resp).contains(" 405 "), "{resp}");
        assert_eq!(raw_body(&resp), "");
    }
}
