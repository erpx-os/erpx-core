//! Owner-local axum router for the native stock-transit GET reads.
//!
//! Exact registered Holding target, one Company header, one optional
//! bounded branch header; `{data}` envelope and `Cache-Control:
//! private, no-store` identical to the retained TS GET route. Composition
//! mounts this router; no TS SQL or fallback exists behind it.

use crate::adapters::native_transit_reads::application::{
    InventoryTransitRead, detail_envelope, list_envelope,
};
use crate::adapters::native_transit_reads::domain::{
    DETAIL_PATH, LIST_PATH, TransitDetailRequest, TransitListRequest, invalid, valid_id, valid_slug,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, routing::get, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use crate::adapters::native_transit_reads::postgres::PgInventoryTransitRead as PgReader;
use crate::domain::native_command::ActorScope;

const CONTEXT_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const HDR_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");

pub type TransitAuthorityFuture<'a> =
    Pin<Box<dyn Future<Output = Result<ActorScope, BusinessError>> + Send + 'a>>;

pub trait TransitAuthority: Send + Sync {
    fn resolve<'a>(&'a self, host: &'a str, headers: &'a HeaderMap) -> TransitAuthorityFuture<'a>;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransitTarget {
    pub host: String,
    pub holding_slug: String,
}

struct Entry {
    reader: Arc<dyn InventoryTransitRead>,
    authority: Option<Arc<dyn TransitAuthority>>,
}

struct TransitState {
    readers: BTreeMap<(String, String), Entry>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn config_invalid() -> BusinessError {
    invalid(
        "INVENTORY_TRANSIT_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid(
            "INVENTORY_TRANSIT_REQUEST_INVALID",
            "Use one bounded native Inventory transit read.",
        ));
    }
    first
        .map(|value| {
            value.to_str().map_err(|_| {
                invalid(
                    "INVENTORY_TRANSIT_REQUEST_INVALID",
                    "Use one bounded native Inventory transit read.",
                )
            })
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

async fn scope(
    state: &TransitState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<(Arc<dyn InventoryTransitRead>, TransitListRequest), BusinessError> {
    if !valid_slug(slug) {
        return Err(invalid(
            "INVENTORY_TRANSIT_SLUG_INVALID",
            "Use one bounded native Inventory transit read.",
        ));
    }
    let host = unique_header(headers, header::HOST)?
        .filter(|h| !h.is_empty())
        .ok_or_else(missing)?;
    let entry = state
        .readers
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)?;
    let session = match (&entry.authority, headers.get_all(HDR_USER).iter().next()) {
        (Some(authority), None) => Some(authority.resolve(host, headers).await?),
        _ => None,
    };
    let scope = ActorScope::from_headers_or_session(headers, CONTEXT_BRANCH, session)?;
    scope.require(crate::application::native_command::READ_PERMISSION)?;
    let company = scope.company.clone();
    let branch = scope.branch.clone();
    let request = TransitListRequest { company, branch };
    request.validate()?;
    Ok((entry.reader.clone(), request))
}

async fn list(
    State(state): State<Arc<TransitState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let (reader, request) = scope(&state, request.headers(), &slug).await?;
        Ok(list_envelope(reader.list(&request).await?))
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

async fn detail(
    State(state): State<Arc<TransitState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        if !valid_id(&id) {
            return Err(invalid(
                "INVENTORY_TRANSIT_ID_INVALID",
                "Use one bounded transport identity.",
            ));
        }
        let (reader, scoped) = scope(&state, request.headers(), &slug).await?;
        let request = TransitDetailRequest {
            id,
            company: scoped.company,
            branch: scoped.branch,
        };
        request.validate()?;
        Ok(detail_envelope(reader.detail(&request).await?))
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

fn state(
    entries: Vec<(
        TransitTarget,
        Arc<dyn InventoryTransitRead>,
        Option<Arc<dyn TransitAuthority>>,
    )>,
) -> Result<TransitState, BusinessError> {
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
            return Err(config_invalid());
        }
    }
    if readers.is_empty() {
        return Err(config_invalid());
    }
    Ok(TransitState { readers })
}

fn build(state: TransitState) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(LIST_PATH, get(list))
        .route(DETAIL_PATH, get(detail))
        .with_state(Arc::new(state)))
}

pub fn router(pool: DatabasePool, targets: Vec<TransitTarget>) -> Result<Router, BusinessError> {
    router_with_reader(Arc::new(PgReader::new(pool)), targets)
}

pub fn router_with_reader(
    reader: Arc<dyn InventoryTransitRead>,
    targets: Vec<TransitTarget>,
) -> Result<Router, BusinessError> {
    let entries = targets
        .into_iter()
        .map(|target| (target, reader.clone(), None))
        .collect();
    build(state(entries)?)
}

pub fn router_for_holdings(
    targets: Vec<(TransitTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    let entries = targets
        .into_iter()
        .map(|(target, pool)| {
            (
                target,
                Arc::new(PgReader::new(pool)) as Arc<dyn InventoryTransitRead>,
                None,
            )
        })
        .collect();
    build(state(entries)?)
}

pub fn router_for_holdings_with_authority(
    targets: Vec<(TransitTarget, DatabasePool, Arc<dyn TransitAuthority>)>,
) -> Result<Router, BusinessError> {
    let entries = targets
        .into_iter()
        .map(|(target, pool, authority)| {
            (
                target,
                Arc::new(PgReader::new(pool)) as Arc<dyn InventoryTransitRead>,
                Some(authority),
            )
        })
        .collect();
    build(state(entries)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::body::Body;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct StubReader;
    impl InventoryTransitRead for StubReader {
        fn list<'a>(
            &'a self,
            _r: &'a TransitListRequest,
        ) -> crate::adapters::native_transit_reads::application::TransitReadFuture<
            'a,
            Vec<serde_json::Value>,
        > {
            Box::pin(async { Ok(vec![]) })
        }
        fn detail<'a>(
            &'a self,
            _r: &'a TransitDetailRequest,
        ) -> crate::adapters::native_transit_reads::application::TransitReadFuture<
            'a,
            crate::adapters::native_transit_reads::application::TransitDetail,
        > {
            Box::pin(async { Err(crate::adapters::native_transit_reads::domain::not_found()) })
        }
    }

    #[test]
    fn router_requires_registered_distinct_targets() {
        assert!(router_for_holdings(vec![]).is_err());
        assert!(
            router_with_reader(
                Arc::new(StubReader),
                vec![
                    TransitTarget {
                        host: "acme.example.com".into(),
                        holding_slug: "acme".into()
                    },
                    TransitTarget {
                        host: "acme.example.com".into(),
                        holding_slug: "acme".into()
                    },
                ],
            )
            .is_err()
        );
        assert!(
            router_with_reader(
                Arc::new(StubReader),
                vec![TransitTarget {
                    host: "acme.example.com".into(),
                    holding_slug: "acme".into()
                }],
            )
            .is_ok()
        );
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
    fn duplicate_context_headers_are_rejected() {
        let mut headers = HeaderMap::new();
        let company = HeaderName::from_static("x-erpx-context-company");
        headers.append(company.clone(), HeaderValue::from_static("company-1"));
        headers.append(company.clone(), HeaderValue::from_static("company-2"));
        assert!(unique_header(&headers, company).is_err());
    }

    struct FakeAuthority {
        result: Result<ActorScope, BusinessError>,
        calls: Arc<AtomicUsize>,
    }

    impl TransitAuthority for FakeAuthority {
        fn resolve<'a>(
            &'a self,
            _host: &'a str,
            _headers: &'a HeaderMap,
        ) -> TransitAuthorityFuture<'a> {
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

    impl InventoryTransitRead for CountingReader {
        fn list<'a>(
            &'a self,
            _r: &'a TransitListRequest,
        ) -> crate::adapters::native_transit_reads::application::TransitReadFuture<
            'a,
            Vec<serde_json::Value>,
        > {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                Ok(vec![])
            })
        }
        fn detail<'a>(
            &'a self,
            _r: &'a TransitDetailRequest,
        ) -> crate::adapters::native_transit_reads::application::TransitReadFuture<
            'a,
            crate::adapters::native_transit_reads::application::TransitDetail,
        > {
            Box::pin(async move { Err(crate::adapters::native_transit_reads::domain::not_found()) })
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
        let authority: Arc<dyn TransitAuthority> = Arc::new(FakeAuthority {
            result,
            calls: authority_calls.clone(),
        });
        let built = state(vec![(
            TransitTarget {
                host: "h.test".into(),
                holding_slug: "acme".into(),
            },
            Arc::new(CountingReader {
                calls: reader_calls.clone(),
            }) as Arc<dyn InventoryTransitRead>,
            Some(authority),
        )])
        .unwrap();
        let mut builder = Request::builder()
            .uri("/api/v1/holdings/acme/stock-transit")
            .header("host", "h.test");
        for (name, value) in headers.iter() {
            builder = builder.header(name.clone(), value.clone());
        }
        let request = builder.body(Body::empty()).unwrap();
        let response = list(State(Arc::new(built)), Path("acme".to_owned()), request).await;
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
