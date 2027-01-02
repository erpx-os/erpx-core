use crate::adapters::purchase_request_progress::PgPurchaseProgress;
use crate::domain::purchase_request_progress::ProgressActor;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    header, routing::get, serde_json,
};
use erpx_platform_runtime_server::public::postgres::{
    PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use std::{
    collections::BTreeMap, future::Future, pin::Pin, sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

pub type PurchaseProgressHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct PurchaseProgressHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub request_id: &'a str,
    pub headers: &'a HeaderMap,
}

#[derive(Clone, Debug)]
pub struct PurchaseProgressHttpResponse {
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}

impl PurchaseProgressHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

pub trait PurchaseProgressHttpBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: PurchaseProgressHttpRequest<'a>,
    ) -> PurchaseProgressHttpFuture<'a, PurchaseProgressHttpResponse>;
}

pub trait PurchaseProgressActorPort: Send + Sync {
    fn resolve<'a>(
        &'a self,
        request: PurchaseProgressHttpRequest<'a>,
    ) -> PurchaseProgressHttpFuture<'a, ProgressActor>;
}

pub struct PurchaseProgressHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn PurchaseProgressHttpBackend>,
}

struct PurchaseProgressHttpState {
    targets: BTreeMap<(String, String), PurchaseProgressHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "PROCUREMENT_REQUEST_INVALID",
        "Use one unambiguous purchase request progress request.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PURCHASE_REQUEST_PROGRESS_UNAVAILABLE",
        "The purchase request progress service is unavailable.",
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

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

pub fn purchase_request_progress_router(
    targets: Vec<PurchaseProgressHttpTarget>,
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
            "/api/v1/holdings/{holding_slug}/procurement/requisitions/{id}/progress",
            get(read_progress),
        )
        .with_state(Arc::new(PurchaseProgressHttpState {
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

async fn read_progress(
    State(state): State<Arc<PurchaseProgressHttpState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = serve(&state, &slug, &id, request.headers(), request.uri().query().is_some()).await;
    match result {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

async fn serve(
    state: &PurchaseProgressHttpState,
    slug: &str,
    request_id: &str,
    headers: &HeaderMap,
    query_present: bool,
) -> Result<serde_json::Value, BusinessError> {
    if query_present || request_id.trim().is_empty() {
        return Err(request_invalid());
    }
    let host = unique_header(headers, "host")?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    let target = state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)?;
    if unique_header(headers, "origin")?.is_some_and(|value| value != target.origin) {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        ));
    }
    let response = target
        .backend
        .read(PurchaseProgressHttpRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            request_id,
            headers,
        })
        .await?;
    if !response.data.is_object() || !response.context.is_object() {
        return Err(unavailable());
    }
    Ok(response.value())
}

fn now_millis() -> TimestampMillis {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0);
    TimestampMillis::new(millis)
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

pub struct PgPurchaseProgressHttpBackend {
    unit: PgUnitOfWork,
    actor_port: Arc<dyn PurchaseProgressActorPort>,
}

impl PgPurchaseProgressHttpBackend {
    pub fn new(unit: PgUnitOfWork, actor_port: Arc<dyn PurchaseProgressActorPort>) -> Self {
        Self { unit, actor_port }
    }
}

impl PurchaseProgressHttpBackend for PgPurchaseProgressHttpBackend {
    fn read<'a>(
        &'a self,
        request: PurchaseProgressHttpRequest<'a>,
    ) -> PurchaseProgressHttpFuture<'a, PurchaseProgressHttpResponse> {
        Box::pin(async move {
            let request_id = request.request_id.to_owned();
            let holding_slug = request.holding_slug.to_owned();
            let mut actor = self.actor_port.resolve(request).await?;
            actor.require_holding(&holding_slug)?;
            self.unit
                .run_with_context(
                    TransactionOptions::default(),
                    &mut actor,
                    move |connection, actor| {
                        let request_id = request_id.clone();
                        Box::pin(async move {
                            let now = now_millis();
                            let mut repository = PgPurchaseProgress::new(connection);
                            let progress =
                                crate::application::purchase_request_progress::purchase_request_progress(
                                    actor,
                                    &mut repository,
                                    &request_id,
                                    now,
                                )
                                .await
                                .map_err(PgTransactionError::Business)?;
                            Ok(PurchaseProgressHttpResponse {
                                data: serde_json::to_value(&progress)
                                    .map_err(|_| PgTransactionError::Business(unavailable()))?,
                                context: serde_json::json!({
                                    "userId": actor.user_id,
                                    "canPurchase": actor.can_purchase(),
                                    "canFinance": actor.can_finance(),
                                }),
                            })
                        })
                    },
                )
                .await
                .map_err(business)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Noop;

    impl PurchaseProgressHttpBackend for Noop {
        fn read<'a>(
            &'a self,
            _request: PurchaseProgressHttpRequest<'a>,
        ) -> PurchaseProgressHttpFuture<'a, PurchaseProgressHttpResponse> {
            Box::pin(async { Err(missing()) })
        }
    }

    #[test]
    fn router_requires_exact_distinct_registered_targets() {
        let target = || PurchaseProgressHttpTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.jesadakorn.com".into(),
            backend: Arc::new(Noop),
        };
        assert!(purchase_request_progress_router(vec![target()]).is_ok());
        assert!(purchase_request_progress_router(vec![target(), target()]).is_err());
    }
}
