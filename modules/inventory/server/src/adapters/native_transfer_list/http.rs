//! Owner-local axum router for the native stock-transfer list read.
//!
//! Target, header and Company/branch isolation follow the owner-read reference:
//! a request is served only on an exact registered Holding host/slug pair, with
//! one Company context header, one optional bounded branch header and an empty
//! body. No TypeScript SQL, no fallback reader and no caller-supplied predicate
//! exists behind this route.

use crate::adapters::native_transfer_list::application::InventoryTransferListRead;
use crate::adapters::native_transfer_list::domain::{
    READ_PATH, TransferListRequest, valid_slug,
};
use crate::domain::native_command::ActorScope;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use crate::adapters::native_transfer_list::postgres::PgInventoryTransferListRead as PgReader;

const CONTEXT_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const HDR_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const MAX_BODY: usize = 1024;

pub type TransferListAuthorityFuture<'a> =
    Pin<Box<dyn Future<Output = Result<ActorScope, BusinessError>> + Send + 'a>>;

pub trait TransferListAuthority: Send + Sync {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
    ) -> TransferListAuthorityFuture<'a>;
}

/// Exact registered Holding target injected by composition.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransferTarget {
    pub host: String,
    pub holding_slug: String,
}

struct Entry {
    reader: Arc<dyn InventoryTransferListRead>,
    authority: Option<Arc<dyn TransferListAuthority>>,
}

struct ListState {
    readers: BTreeMap<(String, String), Entry>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn invalid(code: &'static str) -> BusinessError {
    BusinessError::invalid(code, "Use one bounded native Inventory transfer read.")
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "INVENTORY_TRANSFER_LIST_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid("INVENTORY_TRANSFER_LIST_REQUEST_INVALID"));
    }
    first
        .map(|value| {
            value
                .to_str()
                .map_err(|_| invalid("INVENTORY_TRANSFER_LIST_REQUEST_INVALID"))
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

/// Build the owner-local router. Composition mounts it; this module never
/// edits composition and never accepts a reader from the request.
pub fn router(pool: DatabasePool, targets: Vec<TransferTarget>) -> Result<Router, BusinessError> {
    router_with_reader(Arc::new(PgReader::new(pool)), targets)
}

/// Build the router with an injected owner reader. Production uses `router`;
/// this constructor keeps HTTP tests on the same validation and route shape
/// without opening a database connection.
fn state(
    entries: Vec<(
        TransferTarget,
        Arc<dyn InventoryTransferListRead>,
        Option<Arc<dyn TransferListAuthority>>,
    )>,
) -> Result<ListState, BusinessError> {
    let mut readers = BTreeMap::new();
    for (target, reader, authority) in entries {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || readers
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    Entry { reader, authority },
                )
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if readers.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(ListState { readers })
}

pub fn router_with_reader(
    reader: Arc<dyn InventoryTransferListRead>,
    targets: Vec<TransferTarget>,
) -> Result<Router, BusinessError> {
    let entries = targets
        .into_iter()
        .map(|target| (target, reader.clone(), None))
        .collect();
    Ok(Router::new()
        .route(READ_PATH, post(read))
        .with_state(Arc::new(state(entries)?)))
}

/// Build the router with one independent owner reader per Holding target.
/// Each `(TransferTarget, DatabasePool)` pair is keyed by the exact
/// `(host, holding_slug)` tuple so a Holding can only reach its own pool.
pub fn router_for_holdings(
    targets: Vec<(TransferTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    let entries = targets
        .into_iter()
        .map(|(target, pool)| {
            (
                target,
                Arc::new(PgReader::new(pool)) as Arc<dyn InventoryTransferListRead>,
                None,
            )
        })
        .collect();
    Ok(Router::new()
        .route(READ_PATH, post(read))
        .with_state(Arc::new(state(entries)?)))
}

pub fn router_for_holdings_with_authority(
    targets: Vec<(TransferTarget, DatabasePool, Arc<dyn TransferListAuthority>)>,
) -> Result<Router, BusinessError> {
    let entries = targets
        .into_iter()
        .map(|(target, pool, authority)| {
            (
                target,
                Arc::new(PgReader::new(pool)) as Arc<dyn InventoryTransferListRead>,
                Some(authority),
            )
        })
        .collect();
    Ok(Router::new()
        .route(READ_PATH, post(read))
        .with_state(Arc::new(state(entries)?)))
}

/// The wire body carries no data. An empty body or `{}` is admitted; every
/// other shape, key and non-scalar is rejected before the reader is invoked.
fn parse_body(bytes: &[u8]) -> Result<(), BusinessError> {
    if bytes.is_empty() {
        return Ok(());
    }
    let body: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|_| invalid("INVENTORY_TRANSFER_LIST_REQUEST_INVALID"))?;
    match body.as_object() {
        Some(object) if object.is_empty() => Ok(()),
        _ => Err(invalid("INVENTORY_TRANSFER_LIST_REQUEST_INVALID")),
    }
}

async fn read(
    State(state): State<Arc<ListState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let host = unique_header(request.headers(), header::HOST)?
            .filter(|host| !host.is_empty())
            .ok_or_else(missing)?;
        let entry = state
            .readers
            .get(&(host.to_owned(), slug.clone()))
            .ok_or_else(missing)?;
        let session = match (
            &entry.authority,
            request.headers().get_all(HDR_USER).iter().next(),
        ) {
            (Some(authority), None) => Some(authority.resolve(host, request.headers()).await?),
            _ => None,
        };
        let scope =
            ActorScope::from_headers_or_session(request.headers(), CONTEXT_BRANCH, session)?;
        scope.require(crate::application::native_command::READ_PERMISSION)?;
        let company = scope.company.clone();
        let branch = scope.branch.clone();
        let bytes = to_bytes(request.into_body(), MAX_BODY)
            .await
            .map_err(|_| invalid("INVENTORY_TRANSFER_LIST_REQUEST_INVALID"))?;
        parse_body(&bytes)?;
        let request = TransferListRequest { company, branch };
        request.validate()?;
        let rows = entry.reader.list(&request).await?;
        Ok::<_, BusinessError>(serde_json::json!({"rows": rows}))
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
    use erpx_platform_runtime_server::public::http_support::body::Body;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn body_parse_admits_only_empty_or_empty_object() {
        assert!(parse_body(b"").is_ok());
        assert!(parse_body(b"{}").is_ok());
        assert!(parse_body(br#"{"company":"company-1"}"#).is_err());
        assert!(parse_body(b"[]").is_err());
        assert!(parse_body(b"not json").is_err());
    }

    #[test]
    fn router_requires_registered_distinct_targets() {
        assert!(router_for_holdings(vec![]).is_err());
    }

    #[test]
    fn error_status_mapping_is_closed() {
        assert_eq!(
            status(FailureKind::InvalidInput),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(status(FailureKind::NotFound), StatusCode::NOT_FOUND);
        assert_eq!(
            status(FailureKind::Unavailable),
            StatusCode::SERVICE_UNAVAILABLE
        );
    }

    struct FakeAuthority {
        result: Result<ActorScope, BusinessError>,
        calls: Arc<AtomicUsize>,
    }

    impl TransferListAuthority for FakeAuthority {
        fn resolve<'a>(
            &'a self,
            _host: &'a str,
            _headers: &'a HeaderMap,
        ) -> TransferListAuthorityFuture<'a> {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                match &self.result {
                    Ok(scope) => Ok(scope.clone()),
                    Err(error) => Err(error.clone()),
                }
            })
        }
    }

    struct CountingReader {
        calls: Arc<AtomicUsize>,
    }

    impl InventoryTransferListRead for CountingReader {
        fn list<'a>(
            &'a self,
            _request: &'a TransferListRequest,
        ) -> crate::adapters::native_transfer_list::application::TransferListFuture<
            'a,
            Vec<serde_json::Value>,
        > {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                Ok(vec![])
            })
        }
    }

    fn session_scope() -> ActorScope {
        ActorScope::from_session(
            "user-1".into(),
            "company-1".into(),
            Some("branch-1".into()),
            "assignment-1".into(),
            2,
            3,
            vec!["inventory.read".into()],
            vec!["inventory".into()],
        )
        .unwrap()
    }

    fn stamped(missing_modules: bool) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in [
            ("x-erpx-context-user", "user-1"),
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-assignment", "assignment-1"),
            ("x-erpx-context-revision", "2"),
            ("x-erpx-context-assignment-version", "3"),
            ("x-erpx-context-permissions", "inventory.read"),
        ] {
            headers.insert(
                HeaderName::from_static(name),
                HeaderValue::from_static(value),
            );
        }
        if !missing_modules {
            headers.insert(
                HeaderName::from_static("x-erpx-context-modules"),
                HeaderValue::from_static("inventory"),
            );
        }
        headers
    }

    async fn call(
        result: Result<ActorScope, BusinessError>,
        headers: HeaderMap,
    ) -> (StatusCode, Arc<AtomicUsize>, Arc<AtomicUsize>) {
        let authority_calls = Arc::new(AtomicUsize::new(0));
        let reader_calls = Arc::new(AtomicUsize::new(0));
        let authority: Arc<dyn TransferListAuthority> = Arc::new(FakeAuthority {
            result,
            calls: authority_calls.clone(),
        });
        let built = state(vec![(
            TransferTarget {
                host: "h.test".into(),
                holding_slug: "acme".into(),
            },
            Arc::new(CountingReader {
                calls: reader_calls.clone(),
            }) as Arc<dyn InventoryTransferListRead>,
            Some(authority),
        )])
        .unwrap();
        let mut builder = Request::builder()
            .method("POST")
            .uri("/api/v1/holdings/acme/inventory/native-transfer-list/read")
            .header("host", "h.test");
        for (name, value) in headers.iter() {
            builder = builder.header(name.clone(), value.clone());
        }
        let request = builder.body(Body::empty()).unwrap();
        let response = read(State(Arc::new(built)), Path("acme".to_owned()), request).await;
        (response.status(), authority_calls, reader_calls)
    }

    #[tokio::test]
    async fn session_actor_without_stamps_reads_list() {
        let (status, authority_calls, reader_calls) =
            call(Ok(session_scope()), HeaderMap::new()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(authority_calls.load(Ordering::SeqCst), 1);
        assert_eq!(reader_calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn denied_session_actor_never_reaches_reader() {
        let (status, authority_calls, reader_calls) = call(
            Err(crate::domain::native_command::unauthenticated()),
            HeaderMap::new(),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(authority_calls.load(Ordering::SeqCst), 1);
        assert_eq!(reader_calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn stamped_valid_skips_session() {
        let (status, authority_calls, reader_calls) = call(
            Err(crate::domain::native_command::unauthenticated()),
            stamped(false),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(authority_calls.load(Ordering::SeqCst), 0);
        assert_eq!(reader_calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn stamped_invalid_ignores_session() {
        let (status, authority_calls, reader_calls) =
            call(Ok(session_scope()), stamped(true)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(authority_calls.load(Ordering::SeqCst), 0);
        assert_eq!(reader_calls.load(Ordering::SeqCst), 0);
    }
}
