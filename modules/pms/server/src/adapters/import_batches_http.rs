//! Native PMS import-batch list HTTP ingress for the `.../pms/imports` family.
//!
//! Rust owns the exact registered Host/Holding target, the bounded query facts,
//! the application use case and the complete response payload. The handler
//! executes no SQL: it calls the application use case, which delegates to the
//! sqlx adapter. Account session resolution and IAM authority remain
//! composition responsibilities behind the selected target and header scope.
use std::{collections::BTreeMap, sync::Arc};

use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, routing::get,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::json;

use crate::adapters::import_batches_postgres::PgPmsImportBatchRead;
use crate::application::import_batches::{PmsImportBatchFuture, pms_import_batches};
use crate::domain::import_batches::{PmsImportBatchFacts, PmsImportBatchView, request_invalid};

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const QUERY_LIMIT: usize = 4 * 1024;

/// Exact registered Holding target for the mounted owner router.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImportBatchTarget {
    pub host: String,
    pub holding_slug: String,
}

/// Bounded owner reader injected into the router. Production supplies the
/// sqlx adapter; tests inject a reader that proves the payload without a DB.
pub trait ImportBatchRead: Send + Sync {
    fn batches<'a>(
        &'a self,
        facts: &'a PmsImportBatchFacts,
    ) -> PmsImportBatchFuture<'a, Vec<PmsImportBatchView>, BusinessError>;
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_IMPORT_BATCHES_UNAVAILABLE",
        "The native import batch read is unavailable.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PMS_IMPORT_BATCHES_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_'
        })
}

fn valid_token(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.len() <= max
        && value.chars().count() <= max
        && !value.chars().any(char::is_control)
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(request_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| request_invalid()))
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
        Json(json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

/// Serialize the envelope as a struct, not a `serde_json::Value`, so each
/// row keeps the retained field order (`id,cutover_date,...report`); a
/// `Value` map would alphabetize the row keys.
#[derive(serde::Serialize)]
struct BatchesEnvelope {
    data: Vec<PmsImportBatchView>,
}

fn bounded(batches: Vec<PmsImportBatchView>) -> Response {
    let mut response = (StatusCode::OK, Json(BatchesEnvelope { data: batches })).into_response();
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

fn hex(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}

fn percent_decode(value: &str) -> Result<String, BusinessError> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = bytes.get(index + 1).copied().and_then(hex);
            let low = bytes.get(index + 2).copied().and_then(hex);
            let (Some(high), Some(low)) = (high, low) else {
                return Err(request_invalid());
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
    String::from_utf8(out).map_err(|_| request_invalid())
}

/// Bounded `property` query fact with duplicate-name refusal.
fn query_property(request: &Request) -> Result<String, BusinessError> {
    let Some(raw) = request.uri().query() else {
        return Err(request_invalid());
    };
    if raw.len() > QUERY_LIMIT {
        return Err(request_invalid());
    }
    let mut property = None;
    for pair in raw.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let name = percent_decode(name)?;
        if name != "property" {
            continue;
        }
        if property.is_some() {
            return Err(request_invalid());
        }
        property = Some(percent_decode(value)?);
    }
    let value = property.ok_or_else(request_invalid)?;
    if !valid_token(&value, 160) {
        return Err(request_invalid());
    }
    Ok(value)
}

struct BatchState {
    targets: BTreeMap<(String, String), Arc<dyn ImportBatchRead>>,
}

fn configured_targets(
    entries: impl IntoIterator<Item = (ImportBatchTarget, Arc<dyn ImportBatchRead>)>,
) -> Result<BTreeMap<(String, String), Arc<dyn ImportBatchRead>>, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, reader) in entries {
        if target.host.is_empty()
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
    Ok(configured)
}

fn read_router_from(configured: BTreeMap<(String, String), Arc<dyn ImportBatchRead>>) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/pms/imports",
            get(import_batches),
        )
        .with_state(Arc::new(BatchState {
            targets: configured,
        }))
}

/// Reader-injection path for tests: one distinct reader per Holding.
pub fn router_with_readers(
    entries: Vec<(ImportBatchTarget, Arc<dyn ImportBatchRead>)>,
) -> Result<Router, BusinessError> {
    Ok(read_router_from(configured_targets(entries)?))
}

/// Mount entry point with a single shared injected reader.
pub fn router_with_reader(
    reader: Arc<dyn ImportBatchRead>,
    targets: Vec<ImportBatchTarget>,
) -> Result<Router, BusinessError> {
    router_with_readers(
        targets
            .into_iter()
            .map(|target| (target, reader.clone()))
            .collect(),
    )
}

/// Mount entry point with one shared Pg pool.
pub fn router(
    pool: DatabasePool,
    targets: Vec<ImportBatchTarget>,
) -> Result<Router, BusinessError> {
    router_with_reader(Arc::new(PgImportBatchRead::new(pool)), targets)
}

/// Mount entry point with one Pg reader per Holding pool. `pools[i]` belongs to
/// `targets[i]`, so no Holding can reach another's data.
pub fn router_for_holdings(
    targets: Vec<(ImportBatchTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    router_with_readers(
        targets
            .into_iter()
            .map(|(target, pool)| {
                let reader: Arc<dyn ImportBatchRead> = Arc::new(PgImportBatchRead::new(pool));
                (target, reader)
            })
            .collect(),
    )
}

async fn import_batches(
    State(state): State<Arc<BatchState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let host = unique_header(request.headers(), header::HOST)?
            .filter(|host| !host.is_empty())
            .ok_or_else(not_found)?;
        let reader = state
            .targets
            .get(&(host.to_owned(), slug.clone()))
            .ok_or_else(not_found)?;
        let company = unique_header(request.headers(), CONTEXT_COMPANY)?
            .filter(|value| valid_token(value, 200))
            .ok_or_else(request_invalid)?
            .to_owned();
        let property = query_property(&request)?;
        let facts = PmsImportBatchFacts {
            company_id: company,
            property_id: property,
        };
        let batches = reader.batches(&facts).await?;
        Ok::<_, BusinessError>(batches)
    }
    .await;
    match result {
        Ok(batches) => bounded(batches),
        Err(error) => error_response(error),
    }
}

/// sqlx-backed owner reader. Executes the retained statements on the owner
/// pool inside a bounded unit; no other owner's table is read.
pub struct PgImportBatchRead {
    pool: DatabasePool,
}

impl PgImportBatchRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl ImportBatchRead for PgImportBatchRead {
    fn batches<'a>(
        &'a self,
        facts: &'a PmsImportBatchFacts,
    ) -> PmsImportBatchFuture<'a, Vec<PmsImportBatchView>, BusinessError> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let facts = facts.clone();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let facts = facts.clone();
                Box::pin(async move {
                    let mut reader = PgPmsImportBatchRead::new(connection);
                    // The use case over the Pg adapter already returns
                    // Result<_, PgTransactionError<BusinessError>>, exactly the
                    // output channel expected by `run`.
                    pms_import_batches(&facts, &mut reader).await
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::{
        body::{self, Body},
        serve,
    };

    struct Fake(Vec<PmsImportBatchView>);

    impl ImportBatchRead for Fake {
        fn batches<'a>(
            &'a self,
            _facts: &'a PmsImportBatchFacts,
        ) -> PmsImportBatchFuture<'a, Vec<PmsImportBatchView>, BusinessError> {
            let rows = self.0.clone();
            Box::pin(async move { Ok(rows) })
        }
    }

    struct Failing;

    impl ImportBatchRead for Failing {
        fn batches<'a>(
            &'a self,
            _facts: &'a PmsImportBatchFacts,
        ) -> PmsImportBatchFuture<'a, Vec<PmsImportBatchView>, BusinessError> {
            Box::pin(async move { Err(unavailable()) })
        }
    }

    fn view(
        id: &str,
        cutover_date: &str,
        state: &str,
        version: i32,
        created_by: &str,
        approved_by: Option<&str>,
        opening_journal_id: Option<&str>,
        created_at: i64,
        report: serde_json::Value,
    ) -> PmsImportBatchView {
        PmsImportBatchView {
            id: id.into(),
            cutover_date: cutover_date.into(),
            state: state.into(),
            version,
            created_by: created_by.into(),
            approved_by: approved_by.map(ToOwned::to_owned),
            opening_journal_id: opening_journal_id.map(ToOwned::to_owned),
            created_at,
            report,
        }
    }

    fn target() -> ImportBatchTarget {
        ImportBatchTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
        }
    }

    fn state(reader: Arc<dyn ImportBatchRead>) -> Arc<BatchState> {
        Arc::new(BatchState {
            targets: configured_targets(vec![(target(), reader)]).unwrap(),
        })
    }

    async fn call(uri: &str, company: Option<&str>) -> Response {
        let mut builder = Request::builder()
            .header(header::HOST, "acme.jesadakorn.com")
            .uri(uri);
        if let Some(company) = company {
            builder = builder.header(CONTEXT_COMPANY, company);
        }
        import_batches(
            State(state(Arc::new(Fake(vec![])))),
            Path("acme".to_owned()),
            builder.body(Body::empty()).unwrap(),
        )
        .await
    }

    async fn call_with(
        reader: Arc<dyn ImportBatchRead>,
        uri: &str,
        company: Option<&str>,
    ) -> Response {
        let mut builder = Request::builder()
            .header(header::HOST, "acme.jesadakorn.com")
            .uri(uri);
        if let Some(company) = company {
            builder = builder.header(CONTEXT_COMPANY, company);
        }
        import_batches(
            State(state(reader)),
            Path("acme".to_owned()),
            builder.body(Body::empty()).unwrap(),
        )
        .await
    }

    async fn body_text(response: Response) -> String {
        let bytes = body::to_bytes(response.into_body(), 1024 * 1024)
            .await
            .expect("body");
        String::from_utf8(bytes.to_vec()).expect("utf8")
    }

    #[test]
    fn rejects_invalid_target_configuration() {
        let reader: Arc<dyn ImportBatchRead> = Arc::new(Fake(vec![]));
        assert_eq!(
            router_with_reader(reader.clone(), vec![]).unwrap_err().code,
            "PMS_IMPORT_BATCHES_CONFIG_INVALID"
        );
        assert_eq!(
            router_with_reader(reader.clone(), vec![target(), target()])
                .unwrap_err()
                .code,
            "PMS_IMPORT_BATCHES_CONFIG_INVALID"
        );
        assert_eq!(
            router_with_reader(
                reader.clone(),
                vec![ImportBatchTarget {
                    host: "acme.jesadakorn.com".into(),
                    holding_slug: "Acme".into(),
                }]
            )
            .unwrap_err()
            .code,
            "PMS_IMPORT_BATCHES_CONFIG_INVALID"
        );
        assert!(router_with_reader(reader, vec![target()]).is_ok());
    }

    #[tokio::test]
    async fn foreign_host_and_missing_scope_fail_closed() {
        let builder = Request::builder()
            .header(header::HOST, "attacker.example.test")
            .uri("/api/v1/holdings/acme/pms/imports?property=property-1")
            .header(CONTEXT_COMPANY, "company");
        let response = import_batches(
            State(state(Arc::new(Fake(vec![])))),
            Path("acme".to_owned()),
            builder.body(Body::empty()).unwrap(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            body_text(response).await,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#
        );
        let missing_scope = call(
            "/api/v1/holdings/acme/pms/imports?property=property-1",
            None,
        )
        .await;
        assert_eq!(missing_scope.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body_text(missing_scope).await,
            r#"{"error":{"code":"PMS_IMPORT_BATCHES_REQUEST_INVALID","message":"Use one bounded import batch read."}}"#
        );
    }

    #[tokio::test]
    async fn invalid_query_is_rejected() {
        let missing_property = call("/api/v1/holdings/acme/pms/imports", Some("company")).await;
        assert_eq!(missing_property.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body_text(missing_property).await,
            r#"{"error":{"code":"PMS_IMPORT_BATCHES_REQUEST_INVALID","message":"Use one bounded import batch read."}}"#
        );
        let duplicate = call(
            "/api/v1/holdings/acme/pms/imports?property=a&property=b",
            Some("company"),
        )
        .await;
        assert_eq!(duplicate.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body_text(duplicate).await,
            r#"{"error":{"code":"PMS_IMPORT_BATCHES_REQUEST_INVALID","message":"Use one bounded import batch read."}}"#
        );
        let empty = call(
            "/api/v1/holdings/acme/pms/imports?property=",
            Some("company"),
        )
        .await;
        assert_eq!(empty.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body_text(empty).await,
            r#"{"error":{"code":"PMS_IMPORT_BATCHES_REQUEST_INVALID","message":"Use one bounded import batch read."}}"#
        );
    }

    #[tokio::test]
    async fn missing_host_and_duplicate_company_fail_closed() {
        let no_host = Request::builder()
            .uri("/api/v1/holdings/acme/pms/imports?property=property-1")
            .header(CONTEXT_COMPANY, "company");
        let response = import_batches(
            State(state(Arc::new(Fake(vec![])))),
            Path("acme".to_owned()),
            no_host.body(Body::empty()).unwrap(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            body_text(response).await,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#
        );
        let duplicate_company = Request::builder()
            .header(header::HOST, "acme.jesadakorn.com")
            .uri("/api/v1/holdings/acme/pms/imports?property=property-1")
            .header(CONTEXT_COMPANY, "company-a")
            .header(CONTEXT_COMPANY, "company-b");
        let response = import_batches(
            State(state(Arc::new(Fake(vec![])))),
            Path("acme".to_owned()),
            duplicate_company.body(Body::empty()).unwrap(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body_text(response).await,
            r#"{"error":{"code":"PMS_IMPORT_BATCHES_REQUEST_INVALID","message":"Use one bounded import batch read."}}"#
        );
    }

    #[tokio::test]
    async fn success_payload_is_byte_exact() {
        let reader: Arc<dyn ImportBatchRead> = Arc::new(Fake(vec![
            view(
                "batch-2",
                "2026-11-01",
                "preview",
                1,
                "manager",
                None,
                None,
                2,
                json!({"counts": {"rooms": 2}}),
            ),
            view(
                "batch-1",
                "2026-10-01",
                "applied",
                3,
                "preparer",
                Some("finance-1"),
                Some("journal-1"),
                1,
                json!({"errors": [], "canApprove": true}),
            ),
        ]));
        let response = call_with(
            reader,
            "/api/v1/holdings/acme/pms/imports?property=property-1",
            Some("company-1"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response
                .headers()
                .get(header::CACHE_CONTROL)
                .and_then(|value| value.to_str().ok()),
            Some("private, no-store")
        );
        assert_eq!(
            response
                .headers()
                .get(header::REFERRER_POLICY)
                .and_then(|value| value.to_str().ok()),
            Some("no-referrer")
        );
        assert_eq!(
            response
                .headers()
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .and_then(|value| value.to_str().ok()),
            Some("nosniff")
        );
        assert_eq!(
            response
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok()),
            Some("application/json")
        );
        assert_eq!(
            body_text(response).await,
            r#"{"data":[{"id":"batch-2","cutover_date":"2026-11-01","state":"preview","version":1,"created_by":"manager","approved_by":null,"opening_journal_id":null,"created_at":2,"report":{"counts":{"rooms":2}}},{"id":"batch-1","cutover_date":"2026-10-01","state":"applied","version":3,"created_by":"preparer","approved_by":"finance-1","opening_journal_id":"journal-1","created_at":1,"report":{"errors":[],"canApprove":true}}]}"#
        );
    }

    #[tokio::test]
    async fn empty_success_is_byte_exact() {
        let response = call(
            "/api/v1/holdings/acme/pms/imports?property=property-1",
            Some("company-1"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(body_text(response).await, r#"{"data":[]}"#);
    }

    #[tokio::test]
    async fn unavailable_reader_is_byte_exact() {
        let response = call_with(
            Arc::new(Failing),
            "/api/v1/holdings/acme/pms/imports?property=property-1",
            Some("company-1"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            body_text(response).await,
            r#"{"error":{"code":"PMS_IMPORT_BATCHES_UNAVAILABLE","message":"The native import batch read is unavailable."}}"#
        );
    }

    async fn raw_request(port: u16, raw: &str) -> (u16, String, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut buffer = Vec::new();
        stream.read_to_end(&mut buffer).await.unwrap();
        let text = String::from_utf8(buffer).unwrap();
        let (head, body) = text.split_once("\r\n\r\n").expect("http response head");
        let status: u16 = head
            .split_whitespace()
            .nth(1)
            .expect("status code")
            .parse()
            .unwrap();
        (status, head.to_owned(), body.to_owned())
    }

    #[tokio::test]
    async fn router_dispatch_is_byte_exact() {
        let reader: Arc<dyn ImportBatchRead> = Arc::new(Fake(vec![]));
        let router = router_with_reader(reader, vec![target()]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let (status, head, body) = raw_request(
            port,
            "GET /api/v1/holdings/acme/pms/imports?property=property-1 HTTP/1.1\r\n\
             Host: acme.jesadakorn.com\r\n\
             x-erpx-context-company: company-1\r\n\
             Connection: close\r\n\r\n",
        )
        .await;
        assert_eq!(status, 200);
        assert!(
            head.to_ascii_lowercase()
                .contains("content-type: application/json")
        );
        assert_eq!(body, r#"{"data":[]}"#);
        let (status, _, body) = raw_request(
            port,
            "POST /api/v1/holdings/acme/pms/imports?property=property-1 HTTP/1.1\r\n\
             Host: acme.jesadakorn.com\r\n\
             x-erpx-context-company: company-1\r\n\
             Content-Length: 0\r\n\
             Connection: close\r\n\r\n",
        )
        .await;
        assert_eq!(status, 405);
        assert_eq!(body, "");
        let (status, _, body) = raw_request(
            port,
            "GET /api/v1/holdings/acme/pms/import-batches?property=property-1 HTTP/1.1\r\n\
             Host: acme.jesadakorn.com\r\n\
             x-erpx-context-company: company-1\r\n\
             Connection: close\r\n\r\n",
        )
        .await;
        server.abort();
        assert_eq!(status, 404);
        assert_eq!(body, "");
    }
}
