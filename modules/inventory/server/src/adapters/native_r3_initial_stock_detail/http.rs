//! Owner-local Axum ingress for the R3 POS Initial Physical Stock detail read.
//!
//! One reader per exact registered Holding `(host, slug)` pair; one Company
//! header, one optional branch header and one actor header. Every SQL predicate
//! is owned by the Postgres adapter; this transport adds none.

use super::application::{InitialStockDetailRead, read_detail};
use super::domain::{DetailQuery, READ_PATH, valid_id, valid_slug};
use super::postgres::PgInitialStockDetailRead;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, routing::get, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

#[cfg(test)]
const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");

pub type DetailAuthorityFuture<'a> =
    Pin<Box<dyn Future<Output = Result<crate::domain::native_command::ActorScope, BusinessError>> + Send + 'a>>;

pub trait InitialStockDetailAuthority: Send + Sync {
    fn resolve<'a>(&'a self, host: &'a str, headers: &'a HeaderMap) -> DetailAuthorityFuture<'a>;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DetailTarget {
    pub host: String,
    pub holding_slug: String,
}

struct DetailEntry {
    reader: Arc<dyn InitialStockDetailRead>,
    authority: Arc<dyn InitialStockDetailAuthority>,
}

struct DetailState {
    readers: BTreeMap<(String, String), DetailEntry>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn invalid(code: &'static str) -> BusinessError {
    BusinessError::invalid(code, "Use one bounded native POS Initial Stock read.")
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "POS_INITIAL_STOCK_DETAIL_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn unique_header(
    headers: &HeaderMap,
    name: HeaderName,
) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid("POS_INITIAL_STOCK_DETAIL_REQUEST_INVALID"));
    }
    first
        .map(|value| {
            value
                .to_str()
                .map_err(|_| invalid("POS_INITIAL_STOCK_DETAIL_REQUEST_INVALID"))
        })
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

fn bounded(value: serde_json::Value) -> Response {
    let mut response = (StatusCode::OK, Json(value)).into_response();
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

fn state(
    targets: Vec<(
        DetailTarget,
        Arc<dyn InitialStockDetailRead>,
        Arc<dyn InitialStockDetailAuthority>,
    )>,
) -> Result<DetailState, BusinessError> {
    let mut readers = BTreeMap::new();
    for (target, reader, authority) in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || readers
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    DetailEntry { reader, authority },
                )
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if readers.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(DetailState { readers })
}

/// Mount entry point with one shared pool-backed owner reader.
pub fn router(
    pool: DatabasePool,
    targets: Vec<DetailTarget>,
    authority: Arc<dyn InitialStockDetailAuthority>,
) -> Result<Router, BusinessError> {
    let reader: Arc<dyn InitialStockDetailRead> = Arc::new(PgInitialStockDetailRead::new(pool));
    let entries = targets
        .into_iter()
        .map(|target| (target, reader.clone(), authority.clone()))
        .collect();
    Ok(Router::new()
        .route(READ_PATH, get(read))
        .with_state(Arc::new(state(entries)?)))
}

/// Per-Holding reader injection: each `(target, pool, authority)` triple owns
/// its own pool and session authority backend.
pub fn router_for_holdings(
    targets: Vec<(
        DetailTarget,
        DatabasePool,
        Arc<dyn InitialStockDetailAuthority>,
    )>,
) -> Result<Router, BusinessError> {
    let entries = targets
        .into_iter()
        .map(|(target, pool, authority)| {
            (
                target,
                Arc::new(PgInitialStockDetailRead::new(pool)) as Arc<dyn InitialStockDetailRead>,
                authority,
            )
        })
        .collect();
    Ok(Router::new()
        .route(READ_PATH, get(read))
        .with_state(Arc::new(state(entries)?)))
}

async fn read(
    State(state): State<Arc<DetailState>>,
    Path((slug, count_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        if !valid_slug(&slug) || !valid_id(&count_id) {
            return Err(invalid("POS_INITIAL_STOCK_DETAIL_REQUEST_INVALID"));
        }
        let host = unique_header(request.headers(), header::HOST)?
            .filter(|host| !host.is_empty())
            .ok_or_else(missing)?;
        let entry = state
            .readers
            .get(&(host.to_owned(), slug.clone()))
            .ok_or_else(missing)?;
        let scope = entry.authority.resolve(&host, request.headers()).await?;
        scope.require(crate::application::native_command::READ_PERMISSION)?;
        let company = scope.company.clone();
        let branch = scope.branch.clone();
        let actor_id = scope.user.clone();
        let query = DetailQuery {
            company_id: company,
            branch_id: branch,
            count_id,
            actor_id,
        };
        read_detail(entry.reader.as_ref(), &query)
            .await?
            .ok_or_else(missing)
    }
    .await;
    match result {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_r3_initial_stock_detail::domain::{
        CountRow, DecisionRow, DetailRow, LineRow, LotRow,
    };
    use erpx_platform_runtime_server::public::http_support::body::Body;
    use std::sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    };

    struct FakeAuthority {
        result: Result<crate::domain::native_command::ActorScope, BusinessError>,
        calls: Arc<AtomicUsize>,
    }

    impl InitialStockDetailAuthority for FakeAuthority {
        fn resolve<'a>(
            &'a self,
            _host: &'a str,
            _headers: &'a HeaderMap,
        ) -> DetailAuthorityFuture<'a> {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                match &self.result {
                    Ok(scope) => Ok(scope.clone()),
                    Err(error) => Err(error.clone()),
                }
            })
        }
    }

    struct FakeReader {
        calls: Arc<AtomicUsize>,
        query: Arc<Mutex<Option<DetailQuery>>>,
    }

    impl InitialStockDetailRead for FakeReader {
        fn read<'a>(
            &'a self,
            query: &'a DetailQuery,
        ) -> crate::adapters::native_r3_initial_stock_detail::application::DetailFuture<'a>
        {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                *self.query.lock().unwrap() = Some(query.clone());
                Ok(Some(DetailRow {
                    count: CountRow {
                        id: "count-1".into(),
                        number: "CNT-1".into(),
                        status: "draft".into(),
                        version: 1,
                        count_date: "2026-01-10".into(),
                        reason: "Opening".into(),
                        warehouse_id: "warehouse-1".into(),
                        warehouse_name: "Main".into(),
                        created_by: "user-1".into(),
                        prepared_by: "user-1".into(),
                        journal_id: None,
                    },
                    line: Some(LineRow {
                        product_id: "product-1".into(),
                        sku: "SKU-1".into(),
                        description: "Product".into(),
                        unit: "ea".into(),
                        tracking_mode: "none".into(),
                        counted_quantity_milli: 1500,
                        counted_value_minor: 1250,
                        unit_cost_minor: None,
                    }),
                    lots: vec![LotRow {
                        lot_code: None,
                        serial_number: None,
                        manufactured_date: None,
                        expiry_date: None,
                        counted_quantity_milli: 1500,
                        unit_cost_minor: None,
                    }],
                    decisions: vec![DecisionRow {
                        action: "created".into(),
                        reason: None,
                        actor_name: "User One".into(),
                        created_at: 1,
                    }],
                }))
            })
        }
    }

    fn scope(permissions: Vec<String>) -> crate::domain::native_command::ActorScope {
        crate::domain::native_command::ActorScope::from_session(
            "user-1".into(),
            "company-1".into(),
            Some("branch-1".into()),
            "assignment-1".into(),
            2,
            3,
            permissions,
            vec!["inventory".into(), "pos".into()],
        )
        .unwrap()
    }

    async fn call(
        result: Result<crate::domain::native_command::ActorScope, BusinessError>,
    ) -> (StatusCode, Arc<AtomicUsize>, Arc<Mutex<Option<DetailQuery>>>) {
        let authority_calls = Arc::new(AtomicUsize::new(0));
        let reader_calls = Arc::new(AtomicUsize::new(0));
        let query = Arc::new(Mutex::new(None));
        let authority: Arc<dyn InitialStockDetailAuthority> = Arc::new(FakeAuthority {
            result,
            calls: authority_calls.clone(),
        });
        let reader: Arc<dyn InitialStockDetailRead> = Arc::new(FakeReader {
            calls: reader_calls.clone(),
            query: query.clone(),
        });
        let built = state(vec![(
            DetailTarget {
                host: "h.test".into(),
                holding_slug: "acme".into(),
            },
            reader,
            authority,
        )])
        .unwrap();
        let request = Request::builder()
            .uri("/api/v1/holdings/acme/pos/initial-physical-stock/count-1")
            .header("host", "h.test")
            .body(Body::empty())
            .unwrap();
        let response = read(
            State(Arc::new(built)),
            Path(("acme".to_owned(), "count-1".to_owned())),
            request,
        )
        .await;
        assert_eq!(authority_calls.load(Ordering::SeqCst), 1);
        (response.status(), reader_calls, query)
    }

    #[tokio::test]
    async fn session_actor_without_stamp_headers_reads_detail() {
        let (status, reader_calls, query) =
            call(Ok(scope(vec!["inventory.read".into()]))).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(reader_calls.load(Ordering::SeqCst), 1);
        let query = query.lock().unwrap().clone().unwrap();
        assert_eq!(query.company_id, "company-1");
        assert_eq!(query.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(query.actor_id, "user-1");
        assert_eq!(query.count_id, "count-1");
    }

    #[tokio::test]
    async fn denied_session_actor_never_reaches_reader() {
        let (status, reader_calls, query) =
            call(Err(crate::domain::native_command::unauthenticated())).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(reader_calls.load(Ordering::SeqCst), 0);
        assert!(query.lock().unwrap().is_none());
    }

    #[tokio::test]
    async fn wrong_permission_session_actor_never_reaches_reader() {
        let (status, reader_calls, query) = call(Ok(scope(vec!["pos.read".into()]))).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(reader_calls.load(Ordering::SeqCst), 0);
        assert!(query.lock().unwrap().is_none());
    }

    #[test]
    fn rejects_duplicate_context_headers() {
        let mut headers = HeaderMap::new();
        headers.append(CONTEXT_COMPANY, HeaderValue::from_static("company-1"));
        headers.append(CONTEXT_COMPANY, HeaderValue::from_static("company-2"));
        assert!(unique_header(&headers, CONTEXT_COMPANY).is_err());
        assert_eq!(
            unique_header(
                &headers,
                HeaderName::from_static("x-erpx-workspace-branch")
            )
            .unwrap(),
            None
        );
    }
}
