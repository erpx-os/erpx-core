//! Owner-local HTTP ingress for the native R3 supplier-bill workspace read.
//!
//! Transport facts only: registered Host/Holding target, exact browser origin,
//! bounded private JSON and business-error mapping. Account session resolution,
//! current Company scope, commercial purchased-package admission and the owner
//! SQL read remain composition responsibilities supplied through the backend
//! trait. The router never mints a session, actor, Company or purchase and never
//! executes SQL itself.
use crate::adapters::native_r3_supplier_bill_workspace_read::PgSupplierBillWorkspaceRead;
use crate::domain::native_r3_supplier_bill_workspace::WorkspaceActor;
use erpx_platform_runtime_server::public::http_support::{
    header, routing::get, HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response,
    Router, State, StatusCode,
};
use erpx_platform_runtime_server::public::postgres::{
    PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use std::{
    collections::BTreeMap,
    future::Future,
    pin::Pin,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

pub type SupplierBillWorkspaceHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct SupplierBillWorkspaceHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

#[derive(Clone, Debug)]
pub struct SupplierBillWorkspaceHttpResponse {
    /// Exact retained `supplierBillWorkspace` data: the projected bill rows.
    /// The router never reshapes or invents any field.
    pub data: serde_json::Value,
}

impl SupplierBillWorkspaceHttpResponse {
    /// The retained route returns only `{data}` (plus `Cache-Control`); no
    /// `context` object is added here so the envelope stays byte-compatible.
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data})
    }
}

pub trait SupplierBillWorkspaceHttpBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: SupplierBillWorkspaceHttpRequest<'a>,
    ) -> SupplierBillWorkspaceHttpFuture<'a, SupplierBillWorkspaceHttpResponse>;
}

pub struct SupplierBillWorkspaceHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn SupplierBillWorkspaceHttpBackend>,
}

struct SupplierBillWorkspaceHttpState {
    targets: BTreeMap<(String, String), SupplierBillWorkspaceHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "PROCUREMENT_REQUEST_INVALID",
        "Use one unambiguous Procurement supplier-bill workspace request.",
    )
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

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (rest, None),
        };
        !host.is_empty()
            && !host
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|port| {
                (1..=5).contains(&port.chars().count())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
    })
}

pub fn supplier_bill_workspace_router(
    targets: Vec<SupplierBillWorkspaceHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(BusinessError::invalid(
                "PROCUREMENT_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/supplier-bills",
            get(read_workspace),
        )
        .with_state(Arc::new(SupplierBillWorkspaceHttpState {
            targets: configured,
        })))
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

fn target<'a>(
    state: &'a SupplierBillWorkspaceHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a SupplierBillWorkspaceHttpTarget, BusinessError> {
    let host = unique_header(headers, "host")?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

async fn read_workspace(
    State(state): State<Arc<SupplierBillWorkspaceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        if request.uri().query().is_some() {
            return Err(request_invalid());
        }
        let target = target(&state, request.headers(), &slug)?;
        if unique_header(request.headers(), "origin")?.is_some_and(|value| value != target.origin) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        let reply = target
            .backend
            .read(SupplierBillWorkspaceHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: request.headers(),
            })
            .await?;
        if !reply.data.is_array() {
            return Err(unavailable());
        }
        Ok(reply)
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

/// Composition-owned actor resolution port, mirroring
/// `PostingPrereqSessionPort` in finance: builds the proof-derived
/// [`WorkspaceActor`] from the Account session and selected work context
/// for the registered target proved by the router. Resolution needs
/// Account-session and permission lookups, so it is async and an
/// unresolvable session is an error, never a default actor. The backend
/// never mints a session, actor or Company; purchased-package admission
/// and Company scope are composition facts enforced while resolving
/// this actor.
pub trait SupplierBillWorkspaceActorPort: Send + Sync {
    fn resolve<'a>(
        &'a self,
        request: SupplierBillWorkspaceHttpRequest<'a>,
    ) -> SupplierBillWorkspaceHttpFuture<'a, WorkspaceActor>;
}

fn now_millis() -> TimestampMillis {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0);
    TimestampMillis::new(millis)
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SUPPLIER_BILL_WORKSPACE_UNAVAILABLE",
        "The Procurement supplier-bill workspace is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// Concrete in-crate Pg backend for [`SupplierBillWorkspaceHttpBackend`],
/// following the sibling `PgRfqHttpBackend` pattern. Composition binds the
/// session by supplying an [`SupplierBillWorkspaceActorPort`]; the
/// retained read then runs through the platform serializable unit over
/// the existing [`PgSupplierBillWorkspaceRead`] port, which retries the
/// whole read on serialization failures exactly like the retained TS
/// boundary. The backend never opens a second transaction of its own
/// and never grants authority: the `finance.read` and work-context
/// gates stay in the application layer.
pub struct PgSupplierBillWorkspaceHttpBackend {
    unit: PgUnitOfWork,
    actor_port: Arc<dyn SupplierBillWorkspaceActorPort>,
}

impl PgSupplierBillWorkspaceHttpBackend {
    pub fn new(unit: PgUnitOfWork, actor_port: Arc<dyn SupplierBillWorkspaceActorPort>) -> Self {
        Self { unit, actor_port }
    }
}

impl SupplierBillWorkspaceHttpBackend for PgSupplierBillWorkspaceHttpBackend {
    fn read<'a>(
        &'a self,
        request: SupplierBillWorkspaceHttpRequest<'a>,
    ) -> SupplierBillWorkspaceHttpFuture<'a, SupplierBillWorkspaceHttpResponse> {
        Box::pin(async move {
            let mut actor = self.actor_port.resolve(request).await?;
            let now = now_millis();
            let rows = self
                .unit
                .run_with_context(
                    TransactionOptions::default(),
                    &mut actor,
                    move |connection, actor| {
                        Box::pin(async move {
                            let mut repository =
                                PgSupplierBillWorkspaceRead::new(connection);
                            crate::application::native_r3_supplier_bill_workspace::supplier_bill_workspace(
                                actor,
                                &mut repository,
                                now,
                            )
                            .await
                        })
                    },
                )
                .await
                .map_err(business)?;
            Ok(SupplierBillWorkspaceHttpResponse {
                data: serde_json::json!(rows),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_is_exactly_data() {
        let reply = SupplierBillWorkspaceHttpResponse {
            data: serde_json::json!([{"id": "bill-1"}]),
        };
        assert_eq!(
            reply.value(),
            serde_json::json!({"data": [{"id": "bill-1"}]})
        );
    }

    struct StubActorPort;

    impl SupplierBillWorkspaceActorPort for StubActorPort {
        fn resolve<'a>(
            &'a self,
            request: SupplierBillWorkspaceHttpRequest<'a>,
        ) -> SupplierBillWorkspaceHttpFuture<'a, WorkspaceActor> {
            Box::pin(async move {
                let _ = (request.host, request.holding_slug, request.headers);
                Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "SUPPLIER_BILL_WORKSPACE_UNAVAILABLE",
                    "stub actor port",
                ))
            })
        }
    }

    #[test]
    fn pg_backend_type_implements_the_trait() {
        fn assert_backend<T: SupplierBillWorkspaceHttpBackend>() {}
        assert_backend::<PgSupplierBillWorkspaceHttpBackend>();
        let _port: Arc<dyn SupplierBillWorkspaceActorPort> = Arc::new(StubActorPort);
    }

    #[test]
    fn business_errors_pass_through_unchanged() {
        let error = BusinessError::new(FailureKind::Forbidden, "PERMISSION_REQUIRED", "denied");
        let mapped = business(PgTransactionError::Business(error));
        assert_eq!(mapped.kind, FailureKind::Forbidden);
        assert_eq!(mapped.code, "PERMISSION_REQUIRED");
    }

    #[test]
    fn persistence_errors_map_to_workspace_unavailable() {
        use erpx_platform_runtime_server::public::postgres::PersistenceError;
        let mapped = business(PgTransactionError::<BusinessError>::Persistence(
            PersistenceError::new("WORKSPACE_SQL_FAILED"),
        ));
        assert_eq!(mapped.kind, FailureKind::Unavailable);
        assert_eq!(mapped.code, "SUPPLIER_BILL_WORKSPACE_UNAVAILABLE");
    }

    #[test]
    fn invalid_origin_is_rejected() {
        assert!(!valid_origin("http://acme.jesadakorn.com"));
        assert!(!valid_origin("https://acme.jesadakorn.com/evil"));
        assert!(valid_origin("https://acme.jesadakorn.com"));
    }
}
