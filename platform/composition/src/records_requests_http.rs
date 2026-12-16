//! Native Axum ingress for the Records employee-request draft save.
//!
//! Transport only: registered Host/Holding target, exact application origin,
//! Idempotency-Key, bounded JSON body and business-error mapping. Account
//! session, current Company/assignment context, owner validation, SQL and the
//! command ledger stay in composition/Records behind the backend trait.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, get, header, post, serde_json,
};
use crate::records_request_ai::QueueRequestAiInput;
use crate::records_override::EmployeeRequestOverrideInput;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_records_server::public::employee_request_save::SaveEmployeeRequestInput;
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const API_TRANSPORT_HEADER: HeaderName = HeaderName::from_static("x-erpx-api-transport");
/// Plain Holding/Company routing scope, not an authority, IAM or cookie input.
const COMPANY_HEADER: HeaderName = HeaderName::from_static("x-erpx-context-company");

pub type RecordsRequestsFuture<'a> =
    Pin<Box<dyn Future<Output = Result<(Value, Value), BusinessError>> + Send + 'a>>;

/// Typed detail options for server-internal callers. `includeEvidence=false`
/// omits events/children/attachments and `uploadPolicy=true` adds the native
/// edit/work/reply + purpose projection. Defaults preserve the public detail.
#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DetailVariantInput {
    #[serde(default = "default_true")]
    pub include_evidence: bool,
    #[serde(default)]
    pub upload_policy: bool,
}

fn default_true() -> bool {
    true
}

pub trait RecordsRequestsBackend: Send + Sync {
    fn save<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        request_id: Option<String>,
        input: SaveEmployeeRequestInput,
    ) -> RecordsRequestsFuture<'a>;

    /// One employee-request detail in the caller's authorized workspace.
    fn detail<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        request_id: String,
    ) -> RecordsRequestsFuture<'a>;

    /// Employee requests visible in the caller's authorized workspace.
    fn list<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
    ) -> RecordsRequestsFuture<'a>;

    fn act<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        request_id: String,
        input: crate::records_command::ActEmployeeRequestInput,
    ) -> RecordsRequestsFuture<'a>;

    /// Read-only route preview for a draft or a new employee request.
    fn preview<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        request_id: Option<String>,
        input: SaveEmployeeRequestInput,
    ) -> RecordsRequestsFuture<'a>;

    /// Read the retained request-AI status projection.
    fn ai_status<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        request_id: String,
    ) -> RecordsRequestsFuture<'a>;

    /// Queue one request-AI preparation under an Idempotency-Key.
    fn ai_queue<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        request_id: String,
        input: QueueRequestAiInput,
        key: String,
    ) -> RecordsRequestsFuture<'a>;

    /// Un-gated, company-and-id-scoped override read for server-internal
    /// callers. No workspace/visibility or Account-session check is applied.
    /// The default keeps finite mock backends compiling; the mounted Records
    /// backend overrides it with the real owner read.
    fn override_read<'a>(
        &'a self,
        _host: &'a str,
        _headers: &'a HeaderMap,
        _request_id: String,
        _input: EmployeeRequestOverrideInput,
    ) -> RecordsRequestsFuture<'a> {
        Box::pin(async { Err(unavailable_backend()) })
    }

    /// Typed detail variant for server-internal callers. The default keeps
    /// finite mock backends compiling; the mounted Records backend overrides it.
    fn detail_variant<'a>(
        &'a self,
        _host: &'a str,
        _headers: &'a HeaderMap,
        _request_id: String,
        _input: DetailVariantInput,
    ) -> RecordsRequestsFuture<'a> {
        Box::pin(async { Err(unavailable_backend()) })
    }
}

fn unavailable_backend() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "RECORDS_OVERRIDE_READ_UNAVAILABLE",
        "The native employee-request override read is unavailable.",
    )
}

pub struct RecordsRequestsTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn RecordsRequestsBackend>,
}

struct AppState {
    targets: BTreeMap<(String, String), RecordsRequestsTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn invalid() -> BusinessError {
    BusinessError::invalid(
        "REQUEST_INVALID",
        "Use one bounded employee-request draft.",
    )
}
fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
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
fn unique<'a>(
    headers: &'a HeaderMap,
    name: HeaderName,
) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
        .transpose()
}
fn target<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a RecordsRequestsTarget, BusinessError> {
    let host = unique(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}
fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_'))
}
fn valid_origin(value: &str) -> bool {
    value.strip_prefix("https://").is_some_and(|rest| {
        !rest.is_empty()
            && !rest
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
    })
}
fn valid_request_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 180
        && !value.contains('\0')
        && !value.bytes().any(|byte| byte.is_ascii_control())
}

async fn save(
    State(state): State<Arc<AppState>>,
    Path((holding_slug, request_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    save_inner(state, holding_slug, Some(request_id), request).await
}
async fn create(
    State(state): State<Arc<AppState>>,
    Path(holding_slug): Path<String>,
    request: Request,
) -> Response {
    save_inner(state, holding_slug, None, request).await
}
async fn action(
    State(state): State<Arc<AppState>>,
    Path((holding_slug, request_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async {
        let headers = request.headers().clone();
        let target = target(&state, &headers, &holding_slug)?;
        if let Some(origin) = unique(&headers, ORIGIN_HEADER)?
            && origin != target.origin
        {
            return Err(origin_forbidden());
        }
        let key = unique(&headers, KEY_HEADER)?.ok_or_else(|| {
            BusinessError::invalid(
                "COMMAND_KEY_REQUIRED",
                "Idempotency-Key is required.",
            )
        })?;
        if key.is_empty() || key.len() > 180 || key.contains('\0') {
            return Err(invalid());
        }
        if headers
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.split(';').next())
            .map(str::trim)
            != Some("application/json")
        {
            return Err(invalid());
        }
        let host = unique(&headers, header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?
            .to_owned();
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let input: crate::records_command::ActEmployeeRequestInput =
            serde_json::from_slice(&body).map_err(|_| invalid())?;
        let (data, context) = target
            .backend
            .act(&host, &headers, request_id, input)
            .await?;
        Ok(bounded(serde_json::json!({"data": data, "context": context})))
    }
    .await;
    match result {
        Ok(response) => response,
        Err(error) => error_response(error),
    }
}

async fn ai_status(
    State(state): State<Arc<AppState>>,
    Path((holding_slug, request_id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let result = async {
        if !valid_request_id(&request_id) {
            return Err(invalid());
        }
        let target = target(&state, &headers, &holding_slug)?;
        if let Some(origin) = unique(&headers, ORIGIN_HEADER)?
            && origin != target.origin
        {
            return Err(origin_forbidden());
        }
        let host = unique(&headers, header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?
            .to_owned();
        let (data, context) = target.backend.ai_status(&host, &headers, request_id).await?;
        Ok(bounded(serde_json::json!({"data": data, "context": context})))
    }
    .await;
    match result {
        Ok(response) => response,
        Err(error) => error_response(error),
    }
}

async fn ai_queue(
    State(state): State<Arc<AppState>>,
    Path((holding_slug, request_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async {
        if !valid_request_id(&request_id) {
            return Err(invalid());
        }
        let headers = request.headers().clone();
        let target = target(&state, &headers, &holding_slug)?;
        if let Some(origin) = unique(&headers, ORIGIN_HEADER)?
            && origin != target.origin
        {
            return Err(origin_forbidden());
        }
        let key = unique(&headers, KEY_HEADER)?.ok_or_else(|| {
            BusinessError::invalid(
                "COMMAND_KEY_REQUIRED",
                "Idempotency-Key is required.",
            )
        })?;
        if key.is_empty() || key.len() > 180 || key.contains('\0') {
            return Err(invalid());
        }
        if headers
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.split(';').next())
            .map(str::trim)
            != Some("application/json")
        {
            return Err(invalid());
        }
        let host = unique(&headers, header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?
            .to_owned();
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let input: QueueRequestAiInput =
            serde_json::from_slice(&body).map_err(|_| invalid())?;
        let (data, context) = target
            .backend
            .ai_queue(&host, &headers, request_id, input, key.to_owned())
            .await?;
        Ok(bounded(serde_json::json!({"data": data, "context": context})))
    }
    .await;
    match result {
        Ok(response) => response,
        Err(error) => error_response(error),
    }
}

/// `POST /requests/{id}/override`. This is the one deliberately un-gated route:
/// a server-internal caller supplies a plain Company scope plus the request id
/// (and optionally plain actor identifiers); no session/cookie/authority is
/// read and no workspace/visibility filter is applied.
async fn override_read(
    State(state): State<Arc<AppState>>,
    Path((holding_slug, request_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async {
        if !valid_request_id(&request_id) {
            return Err(invalid());
        }
        let headers = request.headers().clone();
        let target = target(&state, &headers, &holding_slug)?;
        if let Some(origin) = unique(&headers, ORIGIN_HEADER)?
            && origin != target.origin
        {
            return Err(origin_forbidden());
        }
        let scoped_company = unique(&headers, COMPANY_HEADER)?
            .filter(|value| crate::records_override::valid_id(value))
            .ok_or_else(invalid)?
            .to_owned();
        if headers
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.split(';').next())
            .map(str::trim)
            != Some("application/json")
        {
            return Err(invalid());
        }
        let host = unique(&headers, header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?
            .to_owned();
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let input: EmployeeRequestOverrideInput =
            serde_json::from_slice(&body).map_err(|_| invalid())?;
        if !crate::records_override::valid_input(&input) || input.company_id != scoped_company {
            return Err(invalid());
        }
        let (data, context) = target
            .backend
            .override_read(&host, &headers, request_id, input)
            .await?;
        Ok(bounded(serde_json::json!({"data": data, "context": context})))
    }
    .await;
    match result {
        Ok(response) => response,
        Err(error) => error_response(error),
    }
}

#[derive(serde::Deserialize, serde::Serialize)]
struct PublicPreviewStep {
    label: String,
    person: String,
}

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct PublicPreview {
    steps: Vec<PublicPreviewStep>,
    blockers: Vec<String>,
    #[serde(
        default,
        deserialize_with = "preview_text",
        skip_serializing_if = "Option::is_none"
    )]
    setup_path: Option<String>,
    #[serde(
        default,
        deserialize_with = "preview_text",
        skip_serializing_if = "Option::is_none"
    )]
    team: Option<String>,
}

fn preview_text<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<String>, D::Error> {
    serde::Deserialize::deserialize(input).map(Some)
}

fn public_preview(data: Value) -> Result<PublicPreview, BusinessError> {
    let unavailable = || {
        BusinessError::new(
            FailureKind::Unavailable,
            "RECORDS_NATIVE_REQUEST_UNAVAILABLE",
            "The native employee-request service is unavailable.",
        )
    };
    let preview: PublicPreview = serde_json::from_value(data).map_err(|_| unavailable())?;
    if preview
        .steps
        .iter()
        .any(|step| step.label.len() > 200 || step.person.len() > 300)
        || preview.blockers.iter().any(|blocker| blocker.len() > 1000)
        || preview.team.as_ref().is_some_and(|team| team.len() > 300)
        || preview.setup_path.as_ref().is_some_and(|path| {
            path.len() > 300
                || !path.starts_with('/')
                || path.starts_with("//")
                || path.contains(['\\', '<', '>'])
        })
    {
        return Err(unavailable());
    }
    Ok(preview)
}

async fn preview(
    State(state): State<Arc<AppState>>,
    Path(holding_slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let headers = request.headers().clone();
        let target = target(&state, &headers, &holding_slug)?;
        let public = unique(&headers, API_TRANSPORT_HEADER)? == Some("public");
        if let Some(origin) = unique(&headers, ORIGIN_HEADER)?
            && origin != target.origin
        {
            return Err(origin_forbidden());
        }
        if headers
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.split(';').next())
            .map(str::trim)
            != Some("application/json")
        {
            return Err(invalid());
        }
        let host = unique(&headers, header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?
            .to_owned();
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let value: Value = serde_json::from_slice(&body).map_err(|_| invalid())?;
        let Some(mut object) = value.as_object().cloned() else {
            return Err(invalid());
        };
        let id = match object.remove("id") {
            Some(Value::String(id)) => {
                if !valid_request_id(&id) {
                    return Err(invalid());
                }
                Some(id)
            }
            Some(_) => return Err(invalid()),
            None => None,
        };
        let input: SaveEmployeeRequestInput =
            serde_json::from_value(Value::Object(object)).map_err(|_| invalid())?;
        let (data, context) = target.backend.preview(&host, &headers, id, input).await?;
        if public {
            return Ok(bounded(serde_json::json!({"data": public_preview(data)?})));
        }
        Ok(bounded(
            serde_json::json!({"data": data, "context": context}),
        ))
    }
    .await;
    match result {
        Ok(response) => response,
        Err(error) => error_response(error),
    }
}

async fn save_inner(
    state: Arc<AppState>,
    holding_slug: String,
    request_id: Option<String>,
    request: Request,
) -> Response {
    let result = async {
        let headers = request.headers().clone();
        let target = target(&state, &headers, &holding_slug)?;
        if let Some(origin) = unique(&headers, ORIGIN_HEADER)?
            && origin != target.origin
        {
            return Err(origin_forbidden());
        }
        let key = unique(&headers, KEY_HEADER)?.ok_or_else(|| {
            BusinessError::invalid(
                "COMMAND_KEY_REQUIRED",
                "Idempotency-Key is required.",
            )
        })?;
        if key.is_empty() || key.len() > 180 || key.contains('\0') {
            return Err(invalid());
        }
        if headers
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.split(';').next())
            .map(str::trim)
            != Some("application/json")
        {
            return Err(invalid());
        }
        let host = unique(&headers, header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?
            .to_owned();
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let input: SaveEmployeeRequestInput =
            serde_json::from_slice(&body).map_err(|_| invalid())?;
        let (data, context) = target
            .backend
            .save(&host, &headers, request_id, input)
            .await?;
        Ok(bounded(serde_json::json!({"data": data, "context": context})))
    }
    .await;
    match result {
        Ok(response) => response,
        Err(error) => error_response(error),
    }
}

async fn detail(
    State(state): State<Arc<AppState>>,
    Path((holding_slug, request_id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let result = async {
        if !valid_request_id(&request_id) {
            return Err(invalid());
        }
        let target = target(&state, &headers, &holding_slug)?;
        if let Some(origin) = unique(&headers, ORIGIN_HEADER)?
            && origin != target.origin
        {
            return Err(origin_forbidden());
        }
        let host = unique(&headers, header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?
            .to_owned();
        let (data, context) = target.backend.detail(&host, &headers, request_id).await?;
        Ok(bounded(serde_json::json!({"data": data, "context": context})))
    }
    .await;
    match result {
        Ok(response) => response,
        Err(error) => error_response(error),
    }
}

/// `POST /requests/{id}/detail`: the same authorized detail with explicit typed
/// evidence/upload-policy options for server-internal callers.
async fn detail_variant(
    State(state): State<Arc<AppState>>,
    Path((holding_slug, request_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async {
        if !valid_request_id(&request_id) {
            return Err(invalid());
        }
        let headers = request.headers().clone();
        let target = target(&state, &headers, &holding_slug)?;
        if let Some(origin) = unique(&headers, ORIGIN_HEADER)?
            && origin != target.origin
        {
            return Err(origin_forbidden());
        }
        if headers
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.split(';').next())
            .map(str::trim)
            != Some("application/json")
        {
            return Err(invalid());
        }
        let host = unique(&headers, header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?
            .to_owned();
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let input: DetailVariantInput =
            serde_json::from_slice(&body).map_err(|_| invalid())?;
        let (data, context) = target
            .backend
            .detail_variant(&host, &headers, request_id, input)
            .await?;
        Ok(bounded(serde_json::json!({"data": data, "context": context})))
    }
    .await;
    match result {
        Ok(response) => response,
        Err(error) => error_response(error),
    }
}

async fn list(
    State(state): State<Arc<AppState>>,
    Path(holding_slug): Path<String>,
    headers: HeaderMap,
) -> Response {
    let result = async {
        let target = target(&state, &headers, &holding_slug)?;
        if let Some(origin) = unique(&headers, ORIGIN_HEADER)?
            && origin != target.origin
        {
            return Err(origin_forbidden());
        }
        let host = unique(&headers, header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?
            .to_owned();
        let (data, context) = target.backend.list(&host, &headers).await?;
        Ok(bounded(serde_json::json!({"data": data, "context": context})))
    }
    .await;
    match result {
        Ok(response) => response,
        Err(error) => error_response(error),
    }
}

pub fn records_requests_router(
    targets: Vec<RecordsRequestsTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || configured
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    target,
                )
                .is_some()
        {
            return Err(BusinessError::invalid(
                "RECORDS_REQUESTS_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    if configured.is_empty() {
        return Err(BusinessError::invalid(
            "RECORDS_REQUESTS_CONFIGURATION_INVALID",
            "Use at least one registered Holding target.",
        ));
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/requests",
            get(list).post(create),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/requests/preview",
            post(preview),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/requests/{request_id}",
            get(detail).post(save),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/requests/{request_id}/actions",
            post(action),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/requests/{request_id}/override",
            post(override_read),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/requests/{request_id}/detail",
            post(detail_variant),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/requests/{request_id}/ai",
            get(ai_status).post(ai_queue),
        )
        .with_state(Arc::new(AppState {
            targets: configured,
        })))
}
