//! Owner-local HTTP ingress for the native Projects attachment intake.
//!
//! The router validates exact registered Host/Holding targets, Origin,
//! Idempotency-Key, media type, ids, query and body bounds, then forwards only
//! transport facts. Account/session resolution, Company scope, Projects
//! purchase admission, the retained serializable unit, the Files ledger and the
//! private store all remain composition responsibilities behind
//! [`ProjectAttachmentIntakeHttpBackend`].
use serde::Deserialize;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, routing::get, routing::post, routing::put, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, RecordId};
use std::{
    collections::BTreeMap,
    future::Future,
    pin::Pin,
    sync::Arc,
};

const CREATE_LIMIT: usize = 8 * 1024;
const RESERVE_LIMIT: usize = 64 * 1024;
const UPLOAD_LIMIT: usize = 10 * 1024 * 1024;
const MAX_MEDIA_TYPE: usize = 100;
const PROJECT_ATTACHMENT_PURPOSES: [&str; 3] = ["project_document", "deliverable", "handoff"];

/// Exact retained create body for the closed `project` target.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectAttachmentSetBody {
    pub target_type: String,
    pub target_id: String,
    pub component_kind: String,
    #[serde(default)]
    pub component_ref: Option<String>,
    pub purpose_key: String,
    pub expected_target_version: i64,
}

/// Exact retained reserve body.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectAttachmentFileBody {
    pub filename: String,
    pub media_type: String,
    pub bytes: i64,
    #[serde(default)]
    pub caption: Option<String>,
    #[serde(default)]
    pub supersedes_link_id: Option<String>,
}

pub type ProjectAttachmentIntakeHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct ProjectAttachmentSetCreateHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a str,
    pub input: &'a ProjectAttachmentSetBody,
}

pub struct ProjectAttachmentReserveHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a str,
    pub set_id: &'a str,
    pub input: &'a ProjectAttachmentFileBody,
}

pub struct ProjectAttachmentCompleteHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub upload_id: &'a str,
    pub content_type: &'a str,
    pub bytes: &'a [u8],
}

pub struct ProjectAttachmentCompleteSetHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub set_id: &'a str,
    pub upload_id: &'a str,
    pub content_type: &'a str,
    pub bytes: &'a [u8],
}

pub struct ProjectAttachmentUploadStatusHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub upload_id: &'a str,
}

#[derive(Clone, Debug)]
pub struct ProjectAttachmentIntakeHttpResponse {
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}

impl ProjectAttachmentIntakeHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

/// Composition-owned Account session, scope, purchase and owner-unit adapter.
/// The router never mints a session, actor, Company, version or storage key.
pub trait ProjectAttachmentIntakeHttpBackend: Send + Sync {
    fn create<'a>(
        &'a self,
        request: ProjectAttachmentSetCreateHttpRequest<'a>,
    ) -> ProjectAttachmentIntakeHttpFuture<'a, ProjectAttachmentIntakeHttpResponse>;
    fn reserve<'a>(
        &'a self,
        request: ProjectAttachmentReserveHttpRequest<'a>,
    ) -> ProjectAttachmentIntakeHttpFuture<'a, ProjectAttachmentIntakeHttpResponse>;
    fn complete<'a>(
        &'a self,
        request: ProjectAttachmentCompleteHttpRequest<'a>,
    ) -> ProjectAttachmentIntakeHttpFuture<'a, ProjectAttachmentIntakeHttpResponse>;
    fn complete_set<'a>(
        &'a self,
        _request: ProjectAttachmentCompleteSetHttpRequest<'a>,
    ) -> ProjectAttachmentIntakeHttpFuture<'a, ProjectAttachmentIntakeHttpResponse> {
        Box::pin(async move {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PROJECT_ATTACHMENT_INTAKE_UNAVAILABLE",
                "Project attachment intake is unavailable.",
            ))
        })
    }
    fn status<'a>(
        &'a self,
        request: ProjectAttachmentUploadStatusHttpRequest<'a>,
    ) -> ProjectAttachmentIntakeHttpFuture<'a, ProjectAttachmentIntakeHttpResponse>;
}

pub struct ProjectAttachmentIntakeHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn ProjectAttachmentIntakeHttpBackend>,
}

struct ProjectAttachmentIntakeHttpState {
    targets: BTreeMap<(String, String), ProjectAttachmentIntakeHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "PROJECTS_REQUEST_INVALID",
        "Use one unambiguous Project file intake request.",
    )
}

fn policy_unknown() -> BusinessError {
    BusinessError::invalid(
        "ATTACHMENT_POLICY_UNKNOWN",
        "This file purpose is not registered for the selected record and context.",
    )
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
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
                (1..=5).contains(&port.len())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
    })
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

pub fn project_attachment_intake_router(
    targets: Vec<ProjectAttachmentIntakeHttpTarget>,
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
                "PROJECTS_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    let base = "/api/v1/holdings/{holding_slug}/project-attachments";
    Ok(Router::new()
        .route(
            &format!("{base}/attachment-sets"),
            post(create_set),
        )
        .route(
            &format!("{base}/attachment-sets/{{set_id}}/files"),
            post(reserve),
        )
        .route(&format!("{base}/uploads/{{upload_id}}/content"), put(complete))
        .route(
            "/api/v1/holdings/{holding_slug}/attachment-sets/{set_id}/uploads/{upload_id}/content",
            put(complete_set),
        )
        .route(&format!("{base}/uploads/{{upload_id}}/status"), get(status))
        .with_state(Arc::new(ProjectAttachmentIntakeHttpState {
            targets: configured,
        })))
}

fn status_code(kind: FailureKind) -> StatusCode {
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
        status_code(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn private_headers(response: &mut Response) {
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
}

fn bounded(status: StatusCode, value: serde_json::Value) -> Response {
    let mut response = (status, Json(value)).into_response();
    private_headers(&mut response);
    response
}

fn target<'a>(
    state: &'a ProjectAttachmentIntakeHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a ProjectAttachmentIntakeHttpTarget, BusinessError> {
    let host = unique_header(headers, "host")?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn reject_query(request: &Request) -> Result<(), BusinessError> {
    if request.uri().query().is_some() {
        return Err(request_invalid());
    }
    Ok(())
}

fn command_facts<'a>(
    target: &ProjectAttachmentIntakeHttpTarget,
    headers: &'a HeaderMap,
    key: Option<&'a str>,
    content_type: Option<&'a str>,
    expected_content_type: &str,
) -> Result<&'a str, BusinessError> {
    let key = key.ok_or_else(|| {
        BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
    })?;
    CommandKey::new(key)?;
    let origin = unique_header(headers, "origin")?.ok_or_else(origin_forbidden)?;
    if origin != target.origin {
        return Err(origin_forbidden());
    }
    let actual = content_type
        .ok_or_else(request_invalid)?
        .split(';')
        .next()
        .unwrap_or_default()
        .trim();
    if actual != expected_content_type {
        return Err(request_invalid());
    }
    Ok(key)
}

async fn json_body<const LIMIT: usize, T: serde::de::DeserializeOwned>(
    request: Request,
) -> Result<T, BusinessError> {
    let bytes = to_bytes(request.into_body(), LIMIT)
        .await
        .map_err(|_| request_invalid())?;
    serde_json::from_slice(&bytes).map_err(|_| request_invalid())
}

fn valid_purpose(value: &str) -> bool {
    PROJECT_ATTACHMENT_PURPOSES.contains(&value)
}

async fn create_set(
    State(state): State<Arc<ProjectAttachmentIntakeHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        reject_query(&request)?;
        let target = target(&state, &headers, &slug)?;
        let key = unique_header(&headers, "idempotency-key")?;
        let key = command_facts(
            target,
            &headers,
            key,
            unique_header(&headers, "content-type")?,
            "application/json",
        )?
        .to_owned();
        let input: ProjectAttachmentSetBody = json_body::<CREATE_LIMIT, _>(request).await?;
        if input.target_type != "project"
            || input.expected_target_version < 1
            || input.target_id.len() > 180
            || RecordId::new(input.target_id.as_str()).is_err()
            || input
                .component_ref
                .as_deref()
                .is_some_and(|value| value.trim().encode_utf16().count() > 180)
        {
            return Err(request_invalid());
        }
        if input.component_kind != "record" || !valid_purpose(&input.purpose_key) {
            return Err(policy_unknown());
        }
        target
            .backend
            .create(ProjectAttachmentSetCreateHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                key: &key,
                input: &input,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(StatusCode::CREATED, reply.value()),
        Err(error) => error_response(error),
    }
}

async fn reserve(
    State(state): State<Arc<ProjectAttachmentIntakeHttpState>>,
    Path((slug, set_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        reject_query(&request)?;
        let target = target(&state, &headers, &slug)?;
        if set_id.len() > 180 {
            return Err(request_invalid());
        }
        RecordId::new(set_id.as_str()).map_err(|_| request_invalid())?;
        let key = unique_header(&headers, "idempotency-key")?;
        let key = command_facts(
            target,
            &headers,
            key,
            unique_header(&headers, "content-type")?,
            "application/json",
        )?
        .to_owned();
        let input: ProjectAttachmentFileBody = json_body::<RESERVE_LIMIT, _>(request).await?;
        if input.filename.trim().is_empty()
            || input.filename.trim().encode_utf16().count() > 255
            || input.media_type.is_empty()
            || input.media_type.len() > MAX_MEDIA_TYPE
            || !(1..=10 * 1024 * 1024).contains(&input.bytes)
            || input
                .caption
                .as_deref()
                .is_some_and(|value| value.trim().encode_utf16().count() > 1000)
            || input
                .supersedes_link_id
                .as_deref()
                .is_some_and(|value| RecordId::new(value).is_err())
        {
            return Err(request_invalid());
        }
        target
            .backend
            .reserve(ProjectAttachmentReserveHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                key: &key,
                set_id: set_id.as_str(),
                input: &input,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(StatusCode::CREATED, reply.value()),
        Err(error) => error_response(error),
    }
}

async fn complete_set(
    State(state): State<Arc<ProjectAttachmentIntakeHttpState>>,
    Path((slug, set_id, upload_id)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        reject_query(&request)?;
        let target = target(&state, &headers, &slug)?;
        if set_id.len() > 180 || upload_id.len() > 180 {
            return Err(request_invalid());
        }
        RecordId::new(set_id.as_str()).map_err(|_| request_invalid())?;
        RecordId::new(upload_id.as_str()).map_err(|_| request_invalid())?;
        let origin = unique_header(&headers, "origin")?.ok_or_else(origin_forbidden)?;
        if origin != target.origin {
            return Err(origin_forbidden());
        }
        let content_type = unique_header(&headers, "content-type")?
            .ok_or_else(request_invalid)?
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_owned();
        if content_type.is_empty() || content_type.len() > MAX_MEDIA_TYPE {
            return Err(request_invalid());
        }
        let bytes = to_bytes(request.into_body(), UPLOAD_LIMIT)
            .await
            .map_err(|_| BusinessError::invalid(
                "UPLOAD_SIZE",
                "The uploaded bytes must exactly match the reserved size.",
            ))?;
        if bytes.is_empty() {
            return Err(BusinessError::invalid(
                "UPLOAD_SIZE",
                "The uploaded bytes must exactly match the reserved size.",
            ));
        }
        target
            .backend
            .complete_set(ProjectAttachmentCompleteSetHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                set_id: set_id.as_str(),
                upload_id: upload_id.as_str(),
                content_type: &content_type,
                bytes: &bytes,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(StatusCode::ACCEPTED, reply.value()),
        Err(error) => error_response(error),
    }
}

async fn complete(
    State(state): State<Arc<ProjectAttachmentIntakeHttpState>>,
    Path((slug, upload_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        reject_query(&request)?;
        let target = target(&state, &headers, &slug)?;
        if upload_id.len() > 180 {
            return Err(request_invalid());
        }
        RecordId::new(upload_id.as_str()).map_err(|_| request_invalid())?;
        let origin = unique_header(&headers, "origin")?.ok_or_else(origin_forbidden)?;
        if origin != target.origin {
            return Err(origin_forbidden());
        }
        let content_type = unique_header(&headers, "content-type")?
            .ok_or_else(request_invalid)?
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_owned();
        if content_type.is_empty() || content_type.len() > MAX_MEDIA_TYPE {
            return Err(request_invalid());
        }
        let bytes = to_bytes(request.into_body(), UPLOAD_LIMIT)
            .await
            .map_err(|_| BusinessError::invalid(
                "UPLOAD_SIZE",
                "The uploaded bytes must exactly match the reserved size.",
            ))?;
        if bytes.is_empty() {
            return Err(BusinessError::invalid(
                "UPLOAD_SIZE",
                "The uploaded bytes must exactly match the reserved size.",
            ));
        }
        target
            .backend
            .complete(ProjectAttachmentCompleteHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                upload_id: upload_id.as_str(),
                content_type: &content_type,
                bytes: &bytes,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(StatusCode::ACCEPTED, reply.value()),
        Err(error) => error_response(error),
    }
}

async fn status(
    State(state): State<Arc<ProjectAttachmentIntakeHttpState>>,
    Path((slug, upload_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        reject_query(&request)?;
        let target = target(&state, &headers, &slug)?;
        if upload_id.len() > 180 {
            return Err(request_invalid());
        }
        RecordId::new(upload_id.as_str()).map_err(|_| request_invalid())?;
        let body = to_bytes(request.into_body(), 0)
            .await
            .map_err(|_| request_invalid())?;
        if !body.is_empty() {
            return Err(request_invalid());
        }
        target
            .backend
            .status(ProjectAttachmentUploadStatusHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                upload_id: upload_id.as_str(),
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(StatusCode::OK, reply.value()),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::body::Body;
    use std::sync::Mutex;

    const BASE: &str = "/api/v1/holdings/acme/project-attachments";
    const GOOD_HEADERS: [(&str, &str); 4] = [
        ("host", "acme.example.test"),
        ("origin", "https://acme.example.test"),
        ("idempotency-key", "create-key-0001"),
        ("content-type", "application/json"),
    ];
    const NOT_FOUND_BODY: &[u8] = br#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
    const REQUEST_INVALID_BODY: &[u8] =
        br#"{"error":{"code":"PROJECTS_REQUEST_INVALID","message":"Use one unambiguous Project file intake request."}}"#;
    const ORIGIN_FORBIDDEN_BODY: &[u8] =
        br#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#;
    const COMMAND_KEY_REQUIRED_BODY: &[u8] =
        br#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"Idempotency-Key is required."}}"#;
    const POLICY_UNKNOWN_BODY: &[u8] = br#"{"error":{"code":"ATTACHMENT_POLICY_UNKNOWN","message":"This file purpose is not registered for the selected record and context."}}"#;
    const UPLOAD_SIZE_BODY: &[u8] = br#"{"error":{"code":"UPLOAD_SIZE","message":"The uploaded bytes must exactly match the reserved size."}}"#;
    const CREATE_BODY: &[u8] = br#"{"targetType":"project","targetId":"project-1","componentKind":"record","purposeKey":"project_document","expectedTargetVersion":3}"#;
    const RESERVE_BODY: &[u8] =
        br#"{"filename":"plan.pdf","mediaType":"application/pdf","bytes":5}"#;

    #[derive(Clone, Copy)]
    enum FakeMode {
        Ok,
        Conflict,
    }

    struct Fake {
        mode: FakeMode,
        seen: Arc<Mutex<Vec<String>>>,
    }

    fn failure(mode: FakeMode) -> Result<(), BusinessError> {
        match mode {
            FakeMode::Ok => Ok(()),
            FakeMode::Conflict => Err(BusinessError::new(
                FailureKind::Conflict,
                "ATTACHMENT_TARGET_CHANGED",
                "The record changed. Refresh before adding files.",
            )),
        }
    }

    impl ProjectAttachmentIntakeHttpBackend for Fake {
        fn create<'a>(
            &'a self,
            request: ProjectAttachmentSetCreateHttpRequest<'a>,
        ) -> ProjectAttachmentIntakeHttpFuture<'a, ProjectAttachmentIntakeHttpResponse> {
            Box::pin(async move {
                failure(self.mode)?;
                self.seen.lock().unwrap().push(format!(
                    "create:{}:{}:{}:{}:{}",
                    request.host,
                    request.holding_slug,
                    request.key,
                    request.input.target_id,
                    request.input.expected_target_version
                ));
                Ok(ProjectAttachmentIntakeHttpResponse {
                    data: serde_json::json!({"id": "set-1", "state": "draft"}),
                    context: serde_json::json!({"userId": "user-1"}),
                })
            })
        }

        fn reserve<'a>(
            &'a self,
            request: ProjectAttachmentReserveHttpRequest<'a>,
        ) -> ProjectAttachmentIntakeHttpFuture<'a, ProjectAttachmentIntakeHttpResponse> {
            Box::pin(async move {
                failure(self.mode)?;
                self.seen.lock().unwrap().push(format!(
                    "reserve:{}:{}:{}:{}:{}",
                    request.set_id,
                    request.key,
                    request.input.filename,
                    request.input.media_type,
                    request.input.bytes
                ));
                Ok(ProjectAttachmentIntakeHttpResponse {
                    data: serde_json::json!({"uploadIntentId": "upload-1"}),
                    context: serde_json::json!({"userId": "user-1"}),
                })
            })
        }

        fn complete<'a>(
            &'a self,
            request: ProjectAttachmentCompleteHttpRequest<'a>,
        ) -> ProjectAttachmentIntakeHttpFuture<'a, ProjectAttachmentIntakeHttpResponse> {
            Box::pin(async move {
                failure(self.mode)?;
                self.seen.lock().unwrap().push(format!(
                    "complete:{}:{}:{}:{}",
                    request.upload_id,
                    request.content_type,
                    request.bytes.len(),
                    request.bytes.first().copied().unwrap_or_default()
                ));
                Ok(ProjectAttachmentIntakeHttpResponse {
                    data: serde_json::json!({
                        "status": "scan_pending",
                        "uploadIntentId": request.upload_id,
                    }),
                    context: serde_json::json!({"userId": "user-1"}),
                })
            })
        }

        fn status<'a>(
            &'a self,
            request: ProjectAttachmentUploadStatusHttpRequest<'a>,
        ) -> ProjectAttachmentIntakeHttpFuture<'a, ProjectAttachmentIntakeHttpResponse> {
            Box::pin(async move {
                failure(self.mode)?;
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("status:{}", request.upload_id));
                Ok(ProjectAttachmentIntakeHttpResponse {
                    data: serde_json::json!({
                        "status": "reserved",
                        "uploadIntentId": request.upload_id,
                    }),
                    context: serde_json::json!({"userId": "user-1"}),
                })
            })
        }
    }

    fn plain_target() -> ProjectAttachmentIntakeHttpTarget {
        ProjectAttachmentIntakeHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(Fake {
                mode: FakeMode::Ok,
                seen: Arc::new(Mutex::new(Vec::new())),
            }),
        }
    }

    fn fake_state(
        mode: FakeMode,
    ) -> (
        Arc<Mutex<Vec<String>>>,
        Arc<ProjectAttachmentIntakeHttpState>,
    ) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let target = ProjectAttachmentIntakeHttpTarget {
            backend: Arc::new(Fake {
                mode,
                seen: seen.clone(),
            }),
            ..plain_target()
        };
        let mut targets = BTreeMap::new();
        targets.insert(
            (target.host.clone(), target.holding_slug.clone()),
            target,
        );
        (
            seen,
            Arc::new(ProjectAttachmentIntakeHttpState { targets }),
        )
    }

    fn request(
        method: &str,
        uri: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> Request {
        let mut builder = Request::builder().method(method).uri(uri);
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        builder.body(Body::from(body.to_vec())).unwrap()
    }

    async fn result(response: Response) -> (StatusCode, Vec<u8>) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, bytes.to_vec())
    }

    #[test]
    fn project_attachment_intake_configuration_pins_exact_error() {
        let expected = BusinessError::invalid(
            "PROJECTS_CONFIGURATION_INVALID",
            "Use exact distinct registered Holding targets.",
        );
        assert!(project_attachment_intake_router(vec![plain_target()]).is_ok());
        assert_eq!(
            project_attachment_intake_router(vec![plain_target(), plain_target()])
                .err()
                .unwrap(),
            expected
        );
        assert_eq!(
            project_attachment_intake_router(vec![ProjectAttachmentIntakeHttpTarget {
                origin: "http://acme.example.test".into(),
                ..plain_target()
            }])
            .err()
            .unwrap(),
            expected
        );
        assert_eq!(
            project_attachment_intake_router(vec![ProjectAttachmentIntakeHttpTarget {
                holding_slug: "ACME".into(),
                ..plain_target()
            }])
            .err()
            .unwrap(),
            expected
        );
        assert_eq!(
            project_attachment_intake_router(vec![ProjectAttachmentIntakeHttpTarget {
                host: String::new(),
                ..plain_target()
            }])
            .err()
            .unwrap(),
            expected
        );
    }

    #[tokio::test]
    async fn project_attachment_intake_success_pins_exact_bodies() {
        let (seen, state) = fake_state(FakeMode::Ok);

        let response = create_set(
            State(state.clone()),
            Path("acme".to_owned()),
            request(
                "POST",
                &format!("{BASE}/attachment-sets"),
                &GOOD_HEADERS,
                CREATE_BODY,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::CREATED);
        for (name, expected) in [
            (header::CACHE_CONTROL, "private, no-store"),
            (header::REFERRER_POLICY, "no-referrer"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::CONTENT_TYPE, "application/json"),
        ] {
            assert_eq!(
                response.headers().get(name).unwrap().to_str().unwrap(),
                expected
            );
        }
        let (_, bytes) = result(response).await;
        assert_eq!(
            bytes.as_slice(),
            br#"{"context":{"userId":"user-1"},"data":{"id":"set-1","state":"draft"}}"#
                as &[u8]
        );

        let response = reserve(
            State(state.clone()),
            Path(("acme".to_owned(), "set-1".to_owned())),
            request(
                "POST",
                &format!("{BASE}/attachment-sets/set-1/files"),
                &GOOD_HEADERS,
                RESERVE_BODY,
            ),
        )
        .await;
        let (code, bytes) = result(response).await;
        assert_eq!(code, StatusCode::CREATED);
        assert_eq!(
            bytes.as_slice(),
            br#"{"context":{"userId":"user-1"},"data":{"uploadIntentId":"upload-1"}}"# as &[u8]
        );

        let complete_headers: [(&str, &str); 3] = [
            ("host", "acme.example.test"),
            ("origin", "https://acme.example.test"),
            ("content-type", "application/pdf"),
        ];
        let response = complete(
            State(state.clone()),
            Path(("acme".to_owned(), "upload-1".to_owned())),
            request(
                "PUT",
                &format!("{BASE}/uploads/upload-1/content"),
                &complete_headers,
                b"%PDF-",
            ),
        )
        .await;
        let (code, bytes) = result(response).await;
        assert_eq!(code, StatusCode::ACCEPTED);
        assert_eq!(
            bytes.as_slice(),
            br#"{"context":{"userId":"user-1"},"data":{"status":"scan_pending","uploadIntentId":"upload-1"}}"#
                as &[u8]
        );

        let host_only: [(&str, &str); 1] = [("host", "acme.example.test")];
        let response = status(
            State(state.clone()),
            Path(("acme".to_owned(), "upload-1".to_owned())),
            request(
                "GET",
                &format!("{BASE}/uploads/upload-1/status"),
                &host_only,
                b"",
            ),
        )
        .await;
        let (code, bytes) = result(response).await;
        assert_eq!(code, StatusCode::OK);
        assert_eq!(
            bytes.as_slice(),
            br#"{"context":{"userId":"user-1"},"data":{"status":"reserved","uploadIntentId":"upload-1"}}"#
                as &[u8]
        );

        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                "create:acme.example.test:acme:create-key-0001:project-1:3",
                "reserve:set-1:create-key-0001:plan.pdf:application/pdf:5",
                "complete:upload-1:application/pdf:5:37",
                "status:upload-1",
            ]
        );
    }

    #[tokio::test]
    async fn project_attachment_intake_backend_error_pins_exact_body() {
        let (_seen, state) = fake_state(FakeMode::Conflict);
        let response = create_set(
            State(state),
            Path("acme".to_owned()),
            request(
                "POST",
                &format!("{BASE}/attachment-sets"),
                &GOOD_HEADERS,
                CREATE_BODY,
            ),
        )
        .await;
        let (code, bytes) = result(response).await;
        assert_eq!(code, StatusCode::CONFLICT);
        assert_eq!(
            bytes.as_slice(),
            br#"{"error":{"code":"ATTACHMENT_TARGET_CHANGED","message":"The record changed. Refresh before adding files."}}"#
                as &[u8]
        );
    }

    #[tokio::test]
    async fn project_attachment_intake_transport_rejections_pin_exact_bodies() {
        let (seen, state) = fake_state(FakeMode::Ok);

        let response = create_set(
            State(state.clone()),
            Path("other".to_owned()),
            request(
                "POST",
                "/api/v1/holdings/other/project-attachments/attachment-sets",
                &GOOD_HEADERS,
                CREATE_BODY,
            ),
        )
        .await;
        let (code, bytes) = result(response).await;
        assert_eq!(code, StatusCode::NOT_FOUND);
        assert_eq!(bytes.as_slice(), NOT_FOUND_BODY);

        let no_key: [(&str, &str); 3] = [
            ("host", "acme.example.test"),
            ("origin", "https://acme.example.test"),
            ("content-type", "application/json"),
        ];
        let response = create_set(
            State(state.clone()),
            Path("acme".to_owned()),
            request(
                "POST",
                &format!("{BASE}/attachment-sets"),
                &no_key,
                CREATE_BODY,
            ),
        )
        .await;
        let (code, bytes) = result(response).await;
        assert_eq!(code, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), COMMAND_KEY_REQUIRED_BODY);

        let wrong_origin: [(&str, &str); 4] = [
            ("host", "acme.example.test"),
            ("origin", "https://other.example.test"),
            ("idempotency-key", "create-key-0001"),
            ("content-type", "application/json"),
        ];
        let response = create_set(
            State(state.clone()),
            Path("acme".to_owned()),
            request(
                "POST",
                &format!("{BASE}/attachment-sets"),
                &wrong_origin,
                CREATE_BODY,
            ),
        )
        .await;
        let (code, bytes) = result(response).await;
        assert_eq!(code, StatusCode::FORBIDDEN);
        assert_eq!(bytes.as_slice(), ORIGIN_FORBIDDEN_BODY);

        let wrong_content_type: [(&str, &str); 4] = [
            ("host", "acme.example.test"),
            ("origin", "https://acme.example.test"),
            ("idempotency-key", "create-key-0001"),
            ("content-type", "text/plain"),
        ];
        let response = create_set(
            State(state.clone()),
            Path("acme".to_owned()),
            request(
                "POST",
                &format!("{BASE}/attachment-sets"),
                &wrong_content_type,
                CREATE_BODY,
            ),
        )
        .await;
        let (code, bytes) = result(response).await;
        assert_eq!(code, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        let response = create_set(
            State(state.clone()),
            Path("acme".to_owned()),
            request(
                "POST",
                &format!("{BASE}/attachment-sets?target=2"),
                &GOOD_HEADERS,
                CREATE_BODY,
            ),
        )
        .await;
        let (code, bytes) = result(response).await;
        assert_eq!(code, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        let response = create_set(
            State(state.clone()),
            Path("acme".to_owned()),
            request(
                "POST",
                &format!("{BASE}/attachment-sets"),
                &GOOD_HEADERS,
                br#"{"targetType":"project","targetId":"project-1","componentKind":"record","purposeKey":"payment_slip","expectedTargetVersion":3}"#,
            ),
        )
        .await;
        let (code, bytes) = result(response).await;
        assert_eq!(code, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), POLICY_UNKNOWN_BODY);

        let complete_headers: [(&str, &str); 3] = [
            ("host", "acme.example.test"),
            ("origin", "https://acme.example.test"),
            ("content-type", "application/pdf"),
        ];
        let response = complete(
            State(state.clone()),
            Path(("acme".to_owned(), "upload-1".to_owned())),
            request(
                "PUT",
                &format!("{BASE}/uploads/upload-1/content"),
                &complete_headers,
                b"",
            ),
        )
        .await;
        let (code, bytes) = result(response).await;
        assert_eq!(code, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), UPLOAD_SIZE_BODY);

        let host_only: [(&str, &str); 1] = [("host", "acme.example.test")];
        let response = status(
            State(state),
            Path(("acme".to_owned(), "upload-1".to_owned())),
            request(
                "GET",
                &format!("{BASE}/uploads/upload-1/status"),
                &host_only,
                b"x",
            ),
        )
        .await;
        let (code, bytes) = result(response).await;
        assert_eq!(code, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        assert!(seen.lock().unwrap().is_empty());
    }
}
