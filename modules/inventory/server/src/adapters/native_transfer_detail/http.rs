//! Owner-local axum router for the native stock-transfer detail read.
//!
//! Target, header and Company/branch isolation follow the transfer-list
//! reference: a request is served only on an exact registered Holding host/slug
//! pair, with one Company context header, one optional bounded branch header and
//! a body carrying only the transfer id. No TypeScript SQL, no fallback reader
//! and no caller-supplied predicate exists behind this route.

use crate::adapters::native_transfer_detail::application::{
    InventoryTransferDetailRead, not_found, read_transfer_detail,
};
use crate::adapters::native_transfer_detail::domain::{
    TransferDetailRequest, valid_id, valid_slug,
};
use crate::adapters::native_transfer_detail::postgres::PgInventoryTransferDetailRead as PgReader;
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

const CONTEXT_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const HDR_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const MAX_BODY: usize = 1024;

pub type TransferDetailAuthorityFuture<'a> =
    Pin<Box<dyn Future<Output = Result<ActorScope, BusinessError>> + Send + 'a>>;

pub trait TransferDetailAuthority: Send + Sync {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
    ) -> TransferDetailAuthorityFuture<'a>;
}

/// Exact registered Holding target injected by composition.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransferDetailTarget {
    pub host: String,
    pub holding_slug: String,
}

struct Entry {
    reader: Arc<dyn InventoryTransferDetailRead>,
    authority: Option<Arc<dyn TransferDetailAuthority>>,
}

struct DetailState {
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
        "INVENTORY_TRANSFER_DETAIL_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid("INVENTORY_TRANSFER_DETAIL_REQUEST_INVALID"));
    }
    first
        .map(|value| {
            value
                .to_str()
                .map_err(|_| invalid("INVENTORY_TRANSFER_DETAIL_REQUEST_INVALID"))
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
pub fn router(
    pool: DatabasePool,
    targets: Vec<TransferDetailTarget>,
) -> Result<Router, BusinessError> {
    let reader: Arc<dyn InventoryTransferDetailRead> = Arc::new(PgReader::new(pool));
    let entries = targets
        .into_iter()
        .map(|target| (target, reader.clone(), None))
        .collect();
    Ok(Router::new()
        .route(
            crate::adapters::native_transfer_detail::domain::READ_PATH,
            post(read),
        )
        .with_state(Arc::new(state(entries)?)))
}

fn state(
    entries: Vec<(
        TransferDetailTarget,
        Arc<dyn InventoryTransferDetailRead>,
        Option<Arc<dyn TransferDetailAuthority>>,
    )>,
) -> Result<DetailState, BusinessError> {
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
    Ok(DetailState { readers })
}

/// Build the router with one independent owner reader per Holding target.
/// Each `(TransferDetailTarget, DatabasePool)` pair is keyed by the exact
/// `(host, holding_slug)` tuple so a Holding can only reach its own pool.
pub fn router_for_holdings(
    targets: Vec<(TransferDetailTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    let entries = targets
        .into_iter()
        .map(|(target, pool)| {
            (
                target,
                Arc::new(PgReader::new(pool)) as Arc<dyn InventoryTransferDetailRead>,
                None,
            )
        })
        .collect();
    Ok(Router::new()
        .route(
            crate::adapters::native_transfer_detail::domain::READ_PATH,
            post(read),
        )
        .with_state(Arc::new(state(entries)?)))
}

pub fn router_for_holdings_with_authority(
    targets: Vec<(
        TransferDetailTarget,
        DatabasePool,
        Arc<dyn TransferDetailAuthority>,
    )>,
) -> Result<Router, BusinessError> {
    let entries = targets
        .into_iter()
        .map(|(target, pool, authority)| {
            (
                target,
                Arc::new(PgReader::new(pool)) as Arc<dyn InventoryTransferDetailRead>,
                Some(authority),
            )
        })
        .collect();
    Ok(Router::new()
        .route(
            crate::adapters::native_transfer_detail::domain::READ_PATH,
            post(read),
        )
        .with_state(Arc::new(state(entries)?)))
}

/// The wire body carries only the bounded transfer id. Every other key, a
/// non-string id and any non-scalar value is rejected before the reader runs.
fn parse_body(bytes: &[u8]) -> Result<String, BusinessError> {
    let body: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|_| invalid("INVENTORY_TRANSFER_DETAIL_REQUEST_INVALID"))?;
    let object = body
        .as_object()
        .ok_or_else(|| invalid("INVENTORY_TRANSFER_DETAIL_REQUEST_INVALID"))?;
    if object.len() != 1 {
        return Err(invalid("INVENTORY_TRANSFER_DETAIL_REQUEST_INVALID"));
    }
    let id = object
        .get("id")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| invalid("INVENTORY_TRANSFER_DETAIL_REQUEST_INVALID"))?;
    if !valid_id(id) {
        return Err(invalid("INVENTORY_TRANSFER_DETAIL_ID_INVALID"));
    }
    Ok(id.to_owned())
}

async fn read(
    State(state): State<Arc<DetailState>>,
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
            .map_err(|_| invalid("INVENTORY_TRANSFER_DETAIL_REQUEST_INVALID"))?;
        let id = parse_body(&bytes)?;
        let request = TransferDetailRequest {
            company,
            branch,
            id,
        };
        let response = read_transfer_detail(&*entry.reader, &request).await?;
        response.row.ok_or_else(not_found)
    }
    .await;
    match result {
        Ok(row) => bounded(row),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_parse_admits_only_one_bounded_transfer_id() {
        assert_eq!(parse_body(br#"{"id":"transfer-1"}"#).unwrap(), "transfer-1");
        assert!(parse_body(b"").is_err());
        assert!(parse_body(b"{}").is_err());
        assert!(parse_body(br#"{"id":"transfer-1","extra":1}"#).is_err());
        assert!(parse_body(br#"{"transferId":"transfer-1"}"#).is_err());
        assert!(parse_body(br#"{"id":"bad id"}"#).is_err());
    }

    #[test]
    fn router_requires_registered_distinct_targets() {
        assert!(router_for_holdings(vec![]).is_err());
    }

    #[test]
    fn missing_row_is_a_closed_not_found_error() {
        assert_eq!(not_found().code, "TRANSFER_NOT_FOUND");
        assert_eq!(error_response(not_found()).status(), StatusCode::NOT_FOUND);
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

    #[test]
    fn router_with_authority_requires_registered_targets() {
        assert!(router_for_holdings_with_authority(vec![]).is_err());
    }

    struct FakeAuthority {
        result: Result<ActorScope, BusinessError>,
        calls: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl TransferDetailAuthority for FakeAuthority {
        fn resolve<'a>(
            &'a self,
            _host: &'a str,
            _headers: &'a HeaderMap,
        ) -> TransferDetailAuthorityFuture<'a> {
            Box::pin(async move {
                self.calls
                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                match &self.result {
                    Ok(scope) => Ok(scope.clone()),
                    Err(error) => Err(error.clone()),
                }
            })
        }
    }

    struct CountingReader {
        calls: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl InventoryTransferDetailRead for CountingReader {
        fn get<'a>(
            &'a self,
            _request: &'a TransferDetailRequest,
        ) -> crate::adapters::native_transfer_detail::application::TransferDetailFuture<
            'a,
            Option<serde_json::Value>,
        > {
            Box::pin(async move {
                self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Ok(Some(
                    serde_json::json!({"id":"transfer-1","company_id":"company-1"}),
                ))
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
    ) -> (
        StatusCode,
        Arc<std::sync::atomic::AtomicUsize>,
        Arc<std::sync::atomic::AtomicUsize>,
    ) {
        use erpx_platform_runtime_server::public::http_support::body::Body;
        use std::sync::atomic::Ordering;
        let authority_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let reader_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let authority: Arc<dyn TransferDetailAuthority> = Arc::new(FakeAuthority {
            result,
            calls: authority_calls.clone(),
        });
        let built = state(vec![(
            TransferDetailTarget {
                host: "h.test".into(),
                holding_slug: "acme".into(),
            },
            Arc::new(CountingReader {
                calls: reader_calls.clone(),
            }) as Arc<dyn InventoryTransferDetailRead>,
            Some(authority),
        )])
        .unwrap();
        let mut builder = Request::builder()
            .method("POST")
            .uri("/api/v1/holdings/acme/inventory/native-transfer-detail/read")
            .header("host", "h.test");
        for (name, value) in headers.iter() {
            builder = builder.header(name.clone(), value.clone());
        }
        let request = builder.body(Body::from(r#"{"id":"transfer-1"}"#)).unwrap();
        let response = read(State(Arc::new(built)), Path("acme".to_owned()), request).await;
        let _ = Ordering::SeqCst;
        (response.status(), authority_calls, reader_calls)
    }

    #[tokio::test]
    async fn session_actor_without_stamps_reads_detail() {
        use std::sync::atomic::Ordering;
        let (status, authority_calls, reader_calls) =
            call(Ok(session_scope()), HeaderMap::new()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(authority_calls.load(Ordering::SeqCst), 1);
        assert_eq!(reader_calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn denied_session_actor_never_reaches_reader() {
        use std::sync::atomic::Ordering;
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
        use std::sync::atomic::Ordering;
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
        use std::sync::atomic::Ordering;
        let (status, authority_calls, reader_calls) =
            call(Ok(session_scope()), stamped(true)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(authority_calls.load(Ordering::SeqCst), 0);
        assert_eq!(reader_calls.load(Ordering::SeqCst), 0);
    }
}
