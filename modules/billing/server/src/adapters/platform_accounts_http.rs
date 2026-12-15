//! Native owner read for `GET /api/v1/platform/billing` (platform accounts
//! list, no `holdingId` query).
//!
//! The retained TypeScript platform branch fetched the allow-listed
//! `billing_rd_platform_accounts` owner statement and executed it on its
//! own Control pool (R2 plan-only). This router executes the identical
//! fixed statement in Rust on the Control pool owned by this crate: exact
//! registered Platform hosts, the `x-erpx-platform-role` gate shared with
//! the platform target read, and the `{data:{accounts:[...]}}` envelope
//! with snake_case row keys exactly as the retained SQL returned them.
//! A `holdingId` query selects the workspace view, which stays with the
//! composition platform-workspace dispatch; this router answers it 404 so
//! the two reads can never be confused behind one gateway pin.

use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Query, Response, Router, State,
    StatusCode, get, header, serde_json,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Serialize;
use sqlx::Row;
use std::{
    collections::{BTreeMap, BTreeSet},
    future::Future,
    pin::Pin,
    sync::Arc,
};

/// Byte-identical to the allow-listed `billing_rd_platform_accounts` owner
/// statement (`adapters/billing_owner_write.rs`, kind
/// [`crate::domain::billing_owner_write::BILLING_RD_PLATFORM_ACCOUNTS`]);
/// a unit test below pins the equality so the two copies cannot drift.
pub const PLATFORM_ACCOUNTS_SQL: &str = "SELECT h.holding_id,h.slug,h.display_name,a.version,a.payment_mode FROM holding_bindings h LEFT JOIN (SELECT \"holding_id\",\"version\",\"payment_mode\" FROM billing_accounts) a ON a.holding_id=h.holding_id WHERE h.holding_id <> 'h003' ORDER BY h.display_name";

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PlatformBillingAccount {
    pub holding_id: String,
    pub slug: String,
    pub display_name: String,
    pub version: Option<i32>,
    pub payment_mode: Option<String>,
}

pub type PlatformAccountsFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Owner reader port. Composition injects nothing; the pool-backed reader
/// below is the production implementation and unit tests inject a probe.
pub trait PlatformBillingAccountsRead: Send + Sync {
    fn accounts<'a>(&'a self) -> PlatformAccountsFuture<'a, Vec<PlatformBillingAccount>>;
}

/// Deterministic reader used by unit tests.
pub struct ProbePlatformBillingAccountsRead<F> {
    load: F,
}

impl<F> ProbePlatformBillingAccountsRead<F>
where
    F: for<'a> Fn(&'a ()) -> PlatformAccountsFuture<'a, Vec<PlatformBillingAccount>> + Send + Sync,
{
    pub fn new(load: F) -> Self {
        Self { load }
    }
}

impl<F> PlatformBillingAccountsRead for ProbePlatformBillingAccountsRead<F>
where
    F: for<'a> Fn(&'a ()) -> PlatformAccountsFuture<'a, Vec<PlatformBillingAccount>> + Send + Sync,
{
    fn accounts<'a>(&'a self) -> PlatformAccountsFuture<'a, Vec<PlatformBillingAccount>> {
        (self.load)(&())
    }
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PLATFORM_BILLING_ACCOUNTS_UNAVAILABLE",
        "The native Billing platform accounts read is unavailable.",
    )
}

fn persistence(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// Pool-backed owner reader. The fixed statement carries no binds; the
/// transport supplies nothing but the verified platform gate.
pub struct PgPlatformBillingAccountsRead {
    pool: DatabasePool,
}

impl PgPlatformBillingAccountsRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl PlatformBillingAccountsRead for PgPlatformBillingAccountsRead {
    fn accounts<'a>(&'a self) -> PlatformAccountsFuture<'a, Vec<PlatformBillingAccount>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                Box::pin(async move {
                    let rows = sqlx::query(PLATFORM_ACCOUNTS_SQL)
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    rows.iter()
                        .map(|row| {
                            Ok(PlatformBillingAccount {
                                holding_id: row.try_get("holding_id").map_err(|_| unavailable())?,
                                slug: row.try_get("slug").map_err(|_| unavailable())?,
                                display_name: row
                                    .try_get("display_name")
                                    .map_err(|_| unavailable())?,
                                version: row.try_get("version").map_err(|_| unavailable())?,
                                payment_mode: row
                                    .try_get("payment_mode")
                                    .map_err(|_| unavailable())?,
                            })
                        })
                        .collect::<Result<Vec<_>, BusinessError>>()
                        .map_err(PgTransactionError::Business)
                })
            })
            .await
            .map_err(persistence)
        })
    }
}

// ---------------------------------------------------------------------------
// public: router constructor + handler
// ---------------------------------------------------------------------------

const ROLE: HeaderName = HeaderName::from_static("x-erpx-platform-role");

struct PlatformBillingAccountsState {
    hosts: BTreeSet<String>,
    reader: Arc<dyn PlatformBillingAccountsRead>,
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

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "PLATFORM_BILLING_ACCOUNTS_REQUEST_INVALID",
        "Use one bounded platform billing accounts read.",
    )
}

fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FORBIDDEN",
        "Platform billing permission required.",
    )
}

fn error_response(error: BusinessError) -> Response {
    let mut response = (
        status(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response();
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

fn unique_header<'a>(
    headers: &'a HeaderMap,
    name: HeaderName,
) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(request_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| request_invalid()))
        .transpose()
}

fn route(hosts: Vec<String>, reader: Arc<dyn PlatformBillingAccountsRead>) -> Router {
    Router::new()
        .route("/api/v1/platform/billing", get(accounts))
        .with_state(Arc::new(PlatformBillingAccountsState {
            hosts: hosts.into_iter().collect(),
            reader,
        }))
}

/// Composition-facing constructor: exact registered Platform hosts share
/// one Control pool owned by this crate.
pub fn router(hosts: Vec<String>, pool: DatabasePool) -> Router {
    route(
        hosts,
        Arc::new(PgPlatformBillingAccountsRead::new(pool)) as Arc<dyn PlatformBillingAccountsRead>,
    )
}

/// Test-facing constructor with a deterministic owner reader.
pub fn router_with_reader(
    hosts: Vec<String>,
    reader: Arc<dyn PlatformBillingAccountsRead>,
) -> Router {
    route(hosts, reader)
}

async fn accounts(
    State(state): State<Arc<PlatformBillingAccountsState>>,
    headers: HeaderMap,
    Query(values): Query<BTreeMap<String, String>>,
) -> Response {
    let result = async {
        let host = unique_header(&headers, header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        if !state.hosts.contains(host) {
            return Err(missing());
        }
        let role = unique_header(&headers, ROLE)?.ok_or_else(request_invalid)?;
        if role != "platform_admin" && role != "platform_auditor" {
            return Err(forbidden());
        }
        // `holdingId` selects the workspace view on the same path; that
        // read is the composition platform-workspace dispatch, never this
        // accounts list. Any other key is not a bounded accounts read.
        if values.contains_key("holdingId") {
            return Err(missing());
        }
        if !values.is_empty() {
            return Err(request_invalid());
        }
        let accounts = state.reader.accounts().await?;
        Ok::<_, BusinessError>(serde_json::json!({"data": {"accounts": accounts}}))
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
    use crate::adapters::billing_owner_write::{BillingOwnerWriteInput, billing_owner_statement};
    use crate::domain::billing_owner_write::BILLING_RD_PLATFORM_ACCOUNTS;
    use erpx_platform_runtime_server::public::http_support::serve;
    use erpx_platform_shared_server::public::HoldingId;
    use serde_json::{Value, json};

    const HOST: &str = "admin.jesadakorn.com";

    #[test]
    fn sql_matches_the_allow_listed_owner_statement() {
        let holding = HoldingId::new("h001").unwrap();
        let statement = billing_owner_statement(
            &holding,
            &BillingOwnerWriteInput {
                kind: BILLING_RD_PLATFORM_ACCOUNTS.to_owned(),
                values: vec![],
                now: 1,
            },
        )
        .expect("fixed owner statement");
        assert_eq!(statement.sql, PLATFORM_ACCOUNTS_SQL);
        assert!(statement.values.is_empty());
        assert!(PLATFORM_ACCOUNTS_SQL.starts_with("SELECT "));
        assert!(PLATFORM_ACCOUNTS_SQL.contains("holding_id <> 'h003'"));
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, String, Value) {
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
        let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
        let cache = head
            .lines()
            .find(|line| line.to_ascii_lowercase().starts_with("cache-control:"))
            .map(|line| line.split_once(':').unwrap().1.trim().to_owned())
            .unwrap_or_default();
        (
            status,
            cache,
            serde_json::from_str(body).unwrap_or(Value::Null),
        )
    }

    async fn serve_probe() -> (u16, tokio::task::JoinHandle<()>) {
        let reader = Arc::new(ProbePlatformBillingAccountsRead::new(|_| {
            Box::pin(async {
                Ok(vec![
                    PlatformBillingAccount {
                        holding_id: "h001".into(),
                        slug: "acme".into(),
                        display_name: "Acme".into(),
                        version: Some(3),
                        payment_mode: Some("manual".into()),
                    },
                    PlatformBillingAccount {
                        holding_id: "h002".into(),
                        slug: "northstar".into(),
                        display_name: "Northstar".into(),
                        version: None,
                        payment_mode: None,
                    },
                ])
            })
        }));
        let router = router_with_reader(vec![HOST.to_owned()], reader);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        (addr.port(), server)
    }

    fn request(path: &str, role: Option<&str>, host: &str) -> String {
        let role_line = role.map_or(String::new(), |r| format!("x-erpx-platform-role: {r}\r\n"));
        format!(
            "GET {path} HTTP/1.1\r\nHost: {host}\r\nAccept: application/json\r\nConnection: close\r\n{role_line}\r\n"
        )
    }

    #[tokio::test]
    async fn accounts_envelope_headers_and_null_join_fields() {
        let (port, server) = serve_probe().await;
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let (status, cache, body) = http(
            addr,
            request("/api/v1/platform/billing", Some("platform_auditor"), HOST),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(cache, "private, no-store");
        assert_eq!(body["data"]["accounts"][0]["slug"], json!("acme"));
        assert_eq!(body["data"]["accounts"][0]["version"], json!(3));
        assert!(body["data"]["accounts"][1]["version"].is_null());
        assert!(body["data"]["accounts"][1]["payment_mode"].is_null());
        server.abort();
    }

    #[tokio::test]
    async fn authority_and_query_guards_fail_closed() {
        let (port, server) = serve_probe().await;
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        // Non-platform role: 403 FORBIDDEN, same code as the retained branch.
        let (status, _, body) = http(
            addr,
            request("/api/v1/platform/billing", Some("company_user"), HOST),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "FORBIDDEN");
        // Missing role header: 422 request-invalid, never served.
        let (status, _, _) = http(addr, request("/api/v1/platform/billing", None, HOST)).await;
        assert_eq!(status, 422);
        // holdingId selects the workspace, not this list.
        let (status, _, body) = http(
            addr,
            request(
                "/api/v1/platform/billing?holdingId=h001",
                Some("platform_admin"),
                HOST,
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
        // Unknown query key: 422.
        let (status, _, _) = http(
            addr,
            request(
                "/api/v1/platform/billing?other=1",
                Some("platform_admin"),
                HOST,
            ),
        )
        .await;
        assert_eq!(status, 422);
        // Unregistered host: 404.
        let (status, _, _) = http(
            addr,
            request(
                "/api/v1/platform/billing",
                Some("platform_admin"),
                "other.test",
            ),
        )
        .await;
        server.abort();
        assert_eq!(status, 404);
    }
}
