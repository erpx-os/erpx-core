//! Native Records drawer-detail (supplement) HTTP ingress.
//!
//! Transport facts only: a registered Host/Holding target, one bounded record
//! path and one optional bounded history page. Normal Account session
//! resolution, selected Company/branch/department scope, current IAM authority,
//! cross-owner link admission and the serializable owner unit remain
//! composition responsibilities behind [`RecordsDetailsHttpBackend`].
use crate::domain::record_context::{MAX_RECORD_ID, validate_request};
use crate::domain::record_details::{RecordDetailsQuery, is_record_kind, record_target_required};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

pub type RecordsDetailsHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub enum RecordsDetailsHttpCommand {
    Supplement {
        module_id: String,
        record_id: String,
        page: u32,
    },
}

pub struct RecordsDetailsHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: RecordsDetailsHttpCommand,
}

#[derive(Clone, Debug)]
pub struct RecordsDetailsHttpResponse {
    /// Owner drawer detail. The backend adds the validated current context.
    pub data: Value,
    pub context: Value,
}

impl RecordsDetailsHttpResponse {
    pub fn value(self) -> Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

/// Composition-owned Account session, scope and owner-unit adapter. The router
/// never mints a session, actor, Company, module or permission.
pub trait RecordsDetailsHttpBackend: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: RecordsDetailsHttpRequest<'a>,
    ) -> RecordsDetailsHttpFuture<'a, RecordsDetailsHttpResponse>;
}

pub struct RecordsDetailsHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn RecordsDetailsHttpBackend>,
}

struct RecordsDetailsHttpState {
    targets: BTreeMap<(String, String), RecordsDetailsHttpTarget>,
}

const QUERY_LIMIT: usize = 1_024;

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    crate::domain::record_details::page_invalid()
}
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "RECORDS_DETAILS_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}
fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(malformed());
    }
    first
        .map(|value| value.to_str().map_err(|_| malformed()))
        .transpose()
}
fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        !rest.is_empty()
            && !rest
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
    })
}
fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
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
fn bounded(body: Value) -> Response {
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
fn target<'a>(
    state: &'a RecordsDetailsHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a RecordsDetailsHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn page(query: Option<&str>) -> Result<Option<String>, BusinessError> {
    let raw = query.unwrap_or_default();
    if raw.chars().count() > QUERY_LIMIT {
        return Err(malformed());
    }
    let mut value = None;
    for pair in raw.split('&').filter(|pair| !pair.is_empty()) {
        let (key, entry) = pair.split_once('=').ok_or_else(malformed)?;
        if key != "page" || value.replace(entry.to_owned()).is_some() {
            return Err(malformed());
        }
    }
    Ok(value)
}

async fn ensure_empty_body(request: Request) -> Result<(), BusinessError> {
    let bytes = to_bytes(request.into_body(), 0)
        .await
        .map_err(|_| malformed())?;
    if bytes.is_empty() {
        Ok(())
    } else {
        Err(malformed())
    }
}

pub fn records_details_http_router(
    targets: Vec<RecordsDetailsHttpTarget>,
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
            return Err(configuration_invalid());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/records/{module_id}/{record_id}/detail",
            get(read_detail),
        )
        .with_state(Arc::new(RecordsDetailsHttpState {
            targets: configured,
        })))
}

async fn read_detail(
    State(state): State<Arc<RecordsDetailsHttpState>>,
    Path((slug, module_id, record_id)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let target = target(&state, &headers, &slug)?;
        let page = page(request.uri().query())?;
        validate_request(&module_id, &record_id).map_err(|_| missing())?;
        let command = RecordDetailsQuery::new(&module_id, &record_id, page.as_deref())?;
        ensure_empty_body(request).await?;
        target
            .backend
            .execute(RecordsDetailsHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: RecordsDetailsHttpCommand::Supplement {
                    module_id: command.module_id().to_owned(),
                    record_id: command.record_id().to_owned(),
                    page: command.page(),
                },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

/// Strict legacy drawer query: exactly one `kind`, one `id` and at most one
/// `page`. `kind` must be a drawer route kind and `id` bounded, mirroring the
/// retained Next `record-details` route rejection.
fn legacy_target(query: Option<&str>) -> Result<(String, String, Option<String>), BusinessError> {
    let raw = query.unwrap_or_default();
    if raw.chars().count() > QUERY_LIMIT {
        return Err(record_target_required());
    }
    let (mut kind, mut id, mut page) = (None, None, None);
    for pair in raw.split('&').filter(|pair| !pair.is_empty()) {
        let (key, entry) = pair.split_once('=').ok_or_else(record_target_required)?;
        let slot = match key {
            "kind" => &mut kind,
            "id" => &mut id,
            "page" => &mut page,
            _ => return Err(record_target_required()),
        };
        if slot.replace(entry.to_owned()).is_some() {
            return Err(record_target_required());
        }
    }
    let (kind, id) = match (kind, id) {
        (Some(kind), Some(id)) => (kind, id),
        _ => return Err(record_target_required()),
    };
    if !is_record_kind(&kind) || id.is_empty() || id.chars().count() > MAX_RECORD_ID {
        return Err(record_target_required());
    }
    Ok((kind, id, page))
}

/// Legacy `GET /record-details?kind=&id=` ingress on the same registered
/// targets and backend as the native detail path. Composition decides
/// whether a browser holding still routes here; the Next route is retained.
pub fn records_details_query_http_router(
    targets: Vec<RecordsDetailsHttpTarget>,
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
            return Err(configuration_invalid());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/record-details",
            get(read_detail_query),
        )
        .with_state(Arc::new(RecordsDetailsHttpState {
            targets: configured,
        })))
}

async fn read_detail_query(
    State(state): State<Arc<RecordsDetailsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let target = target(&state, &headers, &slug)?;
        let (kind, id, page) = legacy_target(request.uri().query())?;
        let command = RecordDetailsQuery::new(&kind, &id, page.as_deref())?;
        ensure_empty_body(request).await?;
        target
            .backend
            .execute(RecordsDetailsHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: RecordsDetailsHttpCommand::Supplement {
                    module_id: command.module_id().to_owned(),
                    record_id: command.record_id().to_owned(),
                    page: command.page(),
                },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_query_requires_one_known_kind_and_bounded_id() {
        let (kind, id, page) = legacy_target(Some("kind=order&id=rec-1")).unwrap();
        assert_eq!((kind.as_str(), id.as_str()), ("order", "rec-1"));
        assert!(page.is_none());
        let (_, _, page) = legacy_target(Some("id=rec-1&page=3&kind=invoice")).unwrap();
        assert_eq!(page.as_deref(), Some("3"));
        for bad in [
            None,
            Some("kind=order"),
            Some("id=rec-1"),
            Some("kind=nope&id=rec-1"),
            Some("kind=order&id="),
            Some("kind=order&id=rec-1&id=rec-2"),
            Some("kind=order&id=rec-1&extra=1"),
            Some("kind=order&id"),
        ] {
            assert_eq!(
                legacy_target(bad).unwrap_err().code,
                "RECORD_TARGET_REQUIRED",
                "{bad:?}"
            );
        }
        let long = format!("kind=order&id={}", "x".repeat(181));
        assert!(legacy_target(Some(&long)).is_err());
    }
}
