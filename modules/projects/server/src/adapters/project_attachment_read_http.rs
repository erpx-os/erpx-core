//! Owner-local HTTP ingress for native Projects attachment reads.
//!
//! The router validates exact registered Host/Holding targets, bounded ids and
//! query, empty GET bodies, then forwards only transport facts. Account/session
//! resolution, current Company scope, Projects read authority, the retained
//! transaction and Files bytes remain composition responsibilities behind
//! [`ProjectAttachmentReadHttpBackend`].
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode,
    body::{Body, to_bytes},
    header,
    routing::get,
    serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 0;

pub type ProjectAttachmentReadHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct ProjectAttachmentReadSetsHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub project_id: &'a str,
}

pub struct ProjectAttachmentReadLinksHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub project_id: &'a str,
    pub set_id: &'a str,
}

pub struct ProjectAttachmentReadStatusHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub project_id: &'a str,
    pub link_id: &'a str,
}

pub struct ProjectAttachmentReadContentHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub project_id: &'a str,
    pub link_id: &'a str,
    pub variant: &'a str,
}

pub struct ProjectAttachmentReadLinksBySetHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub set_id: &'a str,
}

pub struct ProjectAttachmentReadStatusByLinkHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub link_id: &'a str,
}

pub struct ProjectAttachmentReadContentByLinkHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub link_id: &'a str,
    pub variant: &'a str,
}

#[derive(Clone, Debug)]
pub struct ProjectAttachmentReadHttpResponse {
    pub data: Value,
    pub context: Value,
}

impl ProjectAttachmentReadHttpResponse {
    pub fn value(self) -> Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

#[derive(Clone, Debug)]
pub struct ProjectAttachmentContentHttpResponse {
    pub media_type: String,
    pub filename: String,
    pub inline: bool,
    pub body: Vec<u8>,
}

/// Composition-owned Account session, current scope, Projects authority and
/// retained unit adapter. The router never mints an actor, Company or version.
pub trait ProjectAttachmentReadHttpBackend: Send + Sync {
    fn sets<'a>(
        &'a self,
        request: ProjectAttachmentReadSetsHttpRequest<'a>,
    ) -> ProjectAttachmentReadHttpFuture<'a, ProjectAttachmentReadHttpResponse>;
    fn links<'a>(
        &'a self,
        request: ProjectAttachmentReadLinksHttpRequest<'a>,
    ) -> ProjectAttachmentReadHttpFuture<'a, ProjectAttachmentReadHttpResponse>;
    fn status<'a>(
        &'a self,
        request: ProjectAttachmentReadStatusHttpRequest<'a>,
    ) -> ProjectAttachmentReadHttpFuture<'a, ProjectAttachmentReadHttpResponse>;
    fn content<'a>(
        &'a self,
        request: ProjectAttachmentReadContentHttpRequest<'a>,
    ) -> ProjectAttachmentReadHttpFuture<'a, ProjectAttachmentContentHttpResponse>;
    fn links_by_set<'a>(
        &'a self,
        request: ProjectAttachmentReadLinksBySetHttpRequest<'a>,
    ) -> ProjectAttachmentReadHttpFuture<'a, ProjectAttachmentReadHttpResponse>;
    fn status_by_link<'a>(
        &'a self,
        request: ProjectAttachmentReadStatusByLinkHttpRequest<'a>,
    ) -> ProjectAttachmentReadHttpFuture<'a, ProjectAttachmentReadHttpResponse>;
    fn content_by_link<'a>(
        &'a self,
        request: ProjectAttachmentReadContentByLinkHttpRequest<'a>,
    ) -> ProjectAttachmentReadHttpFuture<'a, ProjectAttachmentContentHttpResponse>;
}

pub struct ProjectAttachmentReadHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn ProjectAttachmentReadHttpBackend>,
}

struct ProjectAttachmentReadHttpState {
    targets: BTreeMap<(String, String), ProjectAttachmentReadHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "PROJECTS_REQUEST_INVALID",
        "Use one unambiguous Project file read request.",
    )
}

fn set_missing() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ATTACHMENT_SET_NOT_FOUND",
        "Attachment set not found.",
    )
}

fn link_missing() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ATTACHMENT_LINK_NOT_FOUND",
        "File link not found.",
    )
}

fn variant_invalid() -> BusinessError {
    BusinessError::invalid("ATTACHMENT_VARIANT", "Choose original or preview.")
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

fn record_id(value: &str, missing: fn() -> BusinessError) -> Result<(), BusinessError> {
    RecordId::new(value).map(|_| ()).map_err(|_| missing())
}

pub fn project_attachment_read_router(
    targets: Vec<ProjectAttachmentReadHttpTarget>,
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
                "PROJECTS_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/projects/{project_id}/attachment-sets",
            get(sets),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/projects/{project_id}/attachment-sets/{set_id}/links",
            get(links),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/projects/{project_id}/attachment-links/{link_id}/status",
            get(status),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/projects/{project_id}/attachment-links/{link_id}/content",
            get(content),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/project-attachments/sets/{set_id}/links",
            get(links_by_set),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/project-attachments/links/{link_id}/status",
            get(status_by_link),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/project-attachments/links/{link_id}/content",
            get(content_by_link),
        )
        .with_state(Arc::new(ProjectAttachmentReadHttpState {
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

fn bounded(value: Value) -> Response {
    let mut response = (StatusCode::OK, Json(value)).into_response();
    private_headers(&mut response);
    response
}

fn encode_filename(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            )
        {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

pub fn project_attachment_file_response(content: ProjectAttachmentContentHttpResponse) -> Response {
    let media_type = HeaderValue::from_str(&content.media_type)
        .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
    let disposition = HeaderValue::from_str(&format!(
        "{}; filename*=UTF-8''{}",
        if content.inline {
            "inline"
        } else {
            "attachment"
        },
        encode_filename(&content.filename)
    ))
    .unwrap_or_else(|_| HeaderValue::from_static("attachment"));
    let mut response = Response::new(Body::from(content.body));
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, media_type);
    headers.insert(header::CONTENT_DISPOSITION, disposition);
    headers.insert(
        HeaderName::from_static("accept-ranges"),
        HeaderValue::from_static("none"),
    );
    if content.inline {
        headers.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("sandbox; default-src 'none'"),
        );
    }
    private_headers(&mut response);
    response
}

fn target<'a>(
    state: &'a ProjectAttachmentReadHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a ProjectAttachmentReadHttpTarget, BusinessError> {
    let host = unique_header(headers, "host")?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

async fn ensure_empty_body(request: Request) -> Result<(), BusinessError> {
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| request_invalid())?;
    if bytes.is_empty() {
        Ok(())
    } else {
        Err(request_invalid())
    }
}

fn reject_query(request: &Request) -> Result<(), BusinessError> {
    if request.uri().query().is_some_and(|value| !value.is_empty()) {
        return Err(request_invalid());
    }
    Ok(())
}

fn content_variant(query: Option<&str>) -> Result<&'static str, BusinessError> {
    let mut variant = None;
    for pair in query
        .unwrap_or_default()
        .split('&')
        .filter(|pair| !pair.is_empty())
    {
        let (key, value) = pair.split_once('=').ok_or_else(request_invalid)?;
        if key != "variant" || variant.is_some() {
            return Err(request_invalid());
        }
        variant = Some(value);
    }
    match variant {
        None | Some("original") => Ok("original"),
        Some("preview") => Ok("preview"),
        Some(_) => Err(variant_invalid()),
    }
}

async fn sets(
    State(state): State<Arc<ProjectAttachmentReadHttpState>>,
    Path((slug, project_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        reject_query(&request)?;
        let target = target(&state, &headers, &slug)?;
        record_id(&project_id, missing)?;
        ensure_empty_body(request).await?;
        target
            .backend
            .sets(ProjectAttachmentReadSetsHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                project_id: &project_id,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn links(
    State(state): State<Arc<ProjectAttachmentReadHttpState>>,
    Path((slug, project_id, set_id)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        reject_query(&request)?;
        let target = target(&state, &headers, &slug)?;
        record_id(&project_id, missing)?;
        record_id(&set_id, set_missing)?;
        ensure_empty_body(request).await?;
        target
            .backend
            .links(ProjectAttachmentReadLinksHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                project_id: &project_id,
                set_id: &set_id,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn status(
    State(state): State<Arc<ProjectAttachmentReadHttpState>>,
    Path((slug, project_id, link_id)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        reject_query(&request)?;
        let target = target(&state, &headers, &slug)?;
        record_id(&project_id, missing)?;
        record_id(&link_id, link_missing)?;
        ensure_empty_body(request).await?;
        target
            .backend
            .status(ProjectAttachmentReadStatusHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                project_id: &project_id,
                link_id: &link_id,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn content(
    State(state): State<Arc<ProjectAttachmentReadHttpState>>,
    Path((slug, project_id, link_id)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let variant = content_variant(request.uri().query())?;
        let target = target(&state, &headers, &slug)?;
        record_id(&project_id, missing)?;
        record_id(&link_id, link_missing)?;
        ensure_empty_body(request).await?;
        target
            .backend
            .content(ProjectAttachmentReadContentHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                project_id: &project_id,
                link_id: &link_id,
                variant,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => project_attachment_file_response(reply),
        Err(error) => error_response(error),
    }
}

async fn links_by_set(
    State(state): State<Arc<ProjectAttachmentReadHttpState>>,
    Path((slug, set_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        reject_query(&request)?;
        let target = target(&state, &headers, &slug)?;
        record_id(&set_id, set_missing)?;
        ensure_empty_body(request).await?;
        target
            .backend
            .links_by_set(ProjectAttachmentReadLinksBySetHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                set_id: &set_id,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn status_by_link(
    State(state): State<Arc<ProjectAttachmentReadHttpState>>,
    Path((slug, link_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        reject_query(&request)?;
        let target = target(&state, &headers, &slug)?;
        record_id(&link_id, link_missing)?;
        ensure_empty_body(request).await?;
        target
            .backend
            .status_by_link(ProjectAttachmentReadStatusByLinkHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                link_id: &link_id,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn content_by_link(
    State(state): State<Arc<ProjectAttachmentReadHttpState>>,
    Path((slug, link_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let variant = content_variant(request.uri().query())?;
        let target = target(&state, &headers, &slug)?;
        record_id(&link_id, link_missing)?;
        ensure_empty_body(request).await?;
        target
            .backend
            .content_by_link(ProjectAttachmentReadContentByLinkHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                link_id: &link_id,
                variant,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => project_attachment_file_response(reply),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::serde_json;
    use std::sync::Mutex;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[derive(Default)]
    struct Probe {
        seen: Mutex<Vec<String>>,
        fail: Option<FailureKind>,
    }

    impl Probe {
        fn record(&self, value: String) -> Result<(), BusinessError> {
            self.seen.lock().unwrap().push(value);
            match self.fail {
                Some(kind) => Err(BusinessError::new(
                    kind,
                    "SYNTHETIC_READ_FAILURE",
                    "Synthetic read failure.",
                )),
                None => Ok(()),
            }
        }
    }

    impl ProjectAttachmentReadHttpBackend for Probe {
        fn sets<'a>(
            &'a self,
            request: ProjectAttachmentReadSetsHttpRequest<'a>,
        ) -> ProjectAttachmentReadHttpFuture<'a, ProjectAttachmentReadHttpResponse> {
            Box::pin(async move {
                self.record(format!(
                    "sets|{}|{}|{}",
                    request.host, request.holding_slug, request.project_id
                ))?;
                Ok(ProjectAttachmentReadHttpResponse {
                    data: serde_json::json!([]),
                    context: serde_json::json!({"userId": "actor"}),
                })
            })
        }

        fn links<'a>(
            &'a self,
            request: ProjectAttachmentReadLinksHttpRequest<'a>,
        ) -> ProjectAttachmentReadHttpFuture<'a, ProjectAttachmentReadHttpResponse> {
            Box::pin(async move {
                self.record(format!(
                    "links|{}|{}|{}|{}",
                    request.host, request.holding_slug, request.project_id, request.set_id
                ))?;
                Ok(ProjectAttachmentReadHttpResponse {
                    data: serde_json::json!([]),
                    context: serde_json::json!({"userId": "actor"}),
                })
            })
        }

        fn status<'a>(
            &'a self,
            request: ProjectAttachmentReadStatusHttpRequest<'a>,
        ) -> ProjectAttachmentReadHttpFuture<'a, ProjectAttachmentReadHttpResponse> {
            Box::pin(async move {
                self.record(format!(
                    "status|{}|{}|{}|{}",
                    request.host, request.holding_slug, request.project_id, request.link_id
                ))?;
                Ok(ProjectAttachmentReadHttpResponse {
                    data: serde_json::json!({"linkId": request.link_id}),
                    context: serde_json::json!({"userId": "actor"}),
                })
            })
        }

        fn content<'a>(
            &'a self,
            request: ProjectAttachmentReadContentHttpRequest<'a>,
        ) -> ProjectAttachmentReadHttpFuture<'a, ProjectAttachmentContentHttpResponse> {
            Box::pin(async move {
                self.record(format!(
                    "content|{}|{}|{}|{}|{}",
                    request.host,
                    request.holding_slug,
                    request.project_id,
                    request.link_id,
                    request.variant
                ))?;
                Ok(ProjectAttachmentContentHttpResponse {
                    media_type: "application/pdf".into(),
                    filename: "plan .pdf".into(),
                    inline: request.variant == "preview",
                    body: b"hello".to_vec(),
                })
            })
        }

        fn links_by_set<'a>(
            &'a self,
            request: ProjectAttachmentReadLinksBySetHttpRequest<'a>,
        ) -> ProjectAttachmentReadHttpFuture<'a, ProjectAttachmentReadHttpResponse> {
            Box::pin(async move {
                self.record(format!(
                    "linksBySet|{}|{}|{}",
                    request.host, request.holding_slug, request.set_id
                ))?;
                Ok(ProjectAttachmentReadHttpResponse {
                    data: serde_json::json!([]),
                    context: serde_json::json!({"userId": "actor"}),
                })
            })
        }

        fn status_by_link<'a>(
            &'a self,
            request: ProjectAttachmentReadStatusByLinkHttpRequest<'a>,
        ) -> ProjectAttachmentReadHttpFuture<'a, ProjectAttachmentReadHttpResponse> {
            Box::pin(async move {
                self.record(format!(
                    "statusByLink|{}|{}|{}",
                    request.host, request.holding_slug, request.link_id
                ))?;
                Ok(ProjectAttachmentReadHttpResponse {
                    data: serde_json::json!({"linkId": request.link_id}),
                    context: serde_json::json!({"userId": "actor"}),
                })
            })
        }

        fn content_by_link<'a>(
            &'a self,
            request: ProjectAttachmentReadContentByLinkHttpRequest<'a>,
        ) -> ProjectAttachmentReadHttpFuture<'a, ProjectAttachmentContentHttpResponse> {
            Box::pin(async move {
                self.record(format!(
                    "contentByLink|{}|{}|{}|{}",
                    request.host, request.holding_slug, request.link_id, request.variant
                ))?;
                Ok(ProjectAttachmentContentHttpResponse {
                    media_type: "application/pdf".into(),
                    filename: "plan .pdf".into(),
                    inline: request.variant == "preview",
                    body: b"hello".to_vec(),
                })
            })
        }
    }

    fn exact_error(code: &str, message: &str) -> String {
        format!(r#"{{"error":{{"code":"{code}","message":"{message}"}}}}"#)
    }

    const NOT_FOUND: (&str, &str) = ("NOT_FOUND", "Not found.");
    const REQUEST_INVALID: (&str, &str) = (
        "PROJECTS_REQUEST_INVALID",
        "Use one unambiguous Project file read request.",
    );
    const SET_NOT_FOUND: (&str, &str) = ("ATTACHMENT_SET_NOT_FOUND", "Attachment set not found.");
    const LINK_NOT_FOUND: (&str, &str) = ("ATTACHMENT_LINK_NOT_FOUND", "File link not found.");
    const VARIANT_INVALID: (&str, &str) = ("ATTACHMENT_VARIANT", "Choose original or preview.");
    const CONFIG_INVALID: (&str, &str) = (
        "PROJECTS_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    );

    fn target(
        backend: Arc<dyn ProjectAttachmentReadHttpBackend>,
    ) -> ProjectAttachmentReadHttpTarget {
        ProjectAttachmentReadHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }
    }

    #[test]
    fn configuration_errors_pin_exact_code_and_message() {
        let backend: Arc<dyn ProjectAttachmentReadHttpBackend> = Arc::new(Probe::default());
        let cases = [
            project_attachment_read_router(vec![target(backend.clone()), target(backend.clone())])
                .unwrap_err(),
            project_attachment_read_router(vec![ProjectAttachmentReadHttpTarget {
                host: String::new(),
                ..target(backend.clone())
            }])
            .unwrap_err(),
            project_attachment_read_router(vec![ProjectAttachmentReadHttpTarget {
                holding_slug: "Acme".into(),
                ..target(backend.clone())
            }])
            .unwrap_err(),
            project_attachment_read_router(vec![ProjectAttachmentReadHttpTarget {
                holding_slug: "x".repeat(129),
                ..target(backend.clone())
            }])
            .unwrap_err(),
            project_attachment_read_router(vec![ProjectAttachmentReadHttpTarget {
                origin: "http://acme.example.test".into(),
                ..target(backend.clone())
            }])
            .unwrap_err(),
            project_attachment_read_router(vec![ProjectAttachmentReadHttpTarget {
                origin: "https://acme.example.test/evil".into(),
                ..target(backend.clone())
            }])
            .unwrap_err(),
            project_attachment_read_router(vec![ProjectAttachmentReadHttpTarget {
                origin: "https://acme.example.test:0".into(),
                ..target(backend.clone())
            }])
            .unwrap_err(),
            project_attachment_read_router(vec![ProjectAttachmentReadHttpTarget {
                origin: "https://acme.example.test:abc".into(),
                ..target(backend.clone())
            }])
            .unwrap_err(),
        ];
        for error in cases {
            assert_eq!(error.code, CONFIG_INVALID.0);
            assert_eq!(error.message, CONFIG_INVALID.1);
        }
        assert!(
            project_attachment_read_router(vec![ProjectAttachmentReadHttpTarget {
                origin: "https://acme.example.test:8443".into(),
                ..target(backend.clone())
            }])
            .is_ok()
        );
        assert!(project_attachment_read_router(vec![target(backend)]).is_ok());
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, String, Vec<u8>) {
        let bytes = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
            stream.write_all(raw.as_bytes()).await.unwrap();
            let mut bytes = Vec::new();
            stream.read_to_end(&mut bytes).await.unwrap();
            bytes
        })
        .await
        .expect("bounded HTTP test exchange");
        let split = bytes
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .unwrap();
        let head = String::from_utf8_lossy(&bytes[..split]).to_string();
        let status = head
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        (status, head, bytes[split + 4..].to_vec())
    }

    async fn serve(
        backend: Arc<dyn ProjectAttachmentReadHttpBackend>,
    ) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let router = project_attachment_read_router(vec![target(backend)]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        (addr, server)
    }

    fn get(path: &str, host: &str) -> String {
        format!(
            "GET {path} HTTP/1.1\r\nHost: {host}\r\nCookie: erpx=session\r\nConnection: close\r\n\r\n"
        )
    }

    fn get_with_body(path: &str, host: &str, body: &str) -> String {
        format!(
            "GET {path} HTTP/1.1\r\nHost: {host}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[tokio::test]
    async fn router_generated_errors_pin_exact_bodies() {
        let probe = Arc::new(Probe::default());
        let backend: Arc<dyn ProjectAttachmentReadHttpBackend> = probe.clone();
        let (addr, server) = serve(backend).await;
        let long_id = "x".repeat(201);
        let cases: Vec<(String, u16, String)> = vec![
            (
                "unknown slug".into(),
                404,
                get(
                    "/api/v1/holdings/other/projects/project-1/attachment-sets",
                    "acme.example.test",
                ),
            ),
            (
                "unknown host".into(),
                404,
                get(
                    "/api/v1/holdings/acme/projects/project-1/attachment-sets",
                    "other.example.test",
                ),
            ),
            (
                "query on sets".into(),
                422,
                get(
                    "/api/v1/holdings/acme/projects/project-1/attachment-sets?purposeKey=handoff",
                    "acme.example.test",
                ),
            ),
            (
                "query on links".into(),
                422,
                get(
                    "/api/v1/holdings/acme/projects/project-1/attachment-sets/set-1/links?x=1",
                    "acme.example.test",
                ),
            ),
            (
                "query on status".into(),
                422,
                get(
                    "/api/v1/holdings/acme/projects/project-1/attachment-links/link-1/status?x=1",
                    "acme.example.test",
                ),
            ),
            (
                "query on links by set".into(),
                422,
                get(
                    "/api/v1/holdings/acme/project-attachments/sets/set-1/links?x=1",
                    "acme.example.test",
                ),
            ),
            (
                "query on status by link".into(),
                422,
                get(
                    "/api/v1/holdings/acme/project-attachments/links/link-1/status?x=1",
                    "acme.example.test",
                ),
            ),
            (
                "invalid project id".into(),
                404,
                get(
                    &format!("/api/v1/holdings/acme/projects/{long_id}/attachment-sets"),
                    "acme.example.test",
                ),
            ),
            (
                "invalid set id on links".into(),
                404,
                get(
                    &format!(
                        "/api/v1/holdings/acme/projects/project-1/attachment-sets/{long_id}/links"
                    ),
                    "acme.example.test",
                ),
            ),
            (
                "invalid set id on links by set".into(),
                404,
                get(
                    &format!("/api/v1/holdings/acme/project-attachments/sets/{long_id}/links"),
                    "acme.example.test",
                ),
            ),
            (
                "invalid link id on status".into(),
                404,
                get(
                    &format!(
                        "/api/v1/holdings/acme/projects/project-1/attachment-links/{long_id}/status"
                    ),
                    "acme.example.test",
                ),
            ),
            (
                "invalid link id on status by link".into(),
                404,
                get(
                    &format!("/api/v1/holdings/acme/project-attachments/links/{long_id}/status"),
                    "acme.example.test",
                ),
            ),
            (
                "variant other".into(),
                422,
                get(
                    "/api/v1/holdings/acme/projects/project-1/attachment-links/link-1/content?variant=other",
                    "acme.example.test",
                ),
            ),
            (
                "variant empty".into(),
                422,
                get(
                    "/api/v1/holdings/acme/project-attachments/links/link-1/content?variant=",
                    "acme.example.test",
                ),
            ),
            (
                "variant duplicated".into(),
                422,
                get(
                    "/api/v1/holdings/acme/projects/project-1/attachment-links/link-1/content?variant=original&variant=preview",
                    "acme.example.test",
                ),
            ),
            (
                "content unknown param".into(),
                422,
                get(
                    "/api/v1/holdings/acme/projects/project-1/attachment-links/link-1/content?x=1",
                    "acme.example.test",
                ),
            ),
            (
                "content bare variant key".into(),
                422,
                get(
                    "/api/v1/holdings/acme/project-attachments/links/link-1/content?variant",
                    "acme.example.test",
                ),
            ),
        ];
        let expected_bodies = [
            exact_error(NOT_FOUND.0, NOT_FOUND.1),
            exact_error(NOT_FOUND.0, NOT_FOUND.1),
            exact_error(REQUEST_INVALID.0, REQUEST_INVALID.1),
            exact_error(REQUEST_INVALID.0, REQUEST_INVALID.1),
            exact_error(REQUEST_INVALID.0, REQUEST_INVALID.1),
            exact_error(REQUEST_INVALID.0, REQUEST_INVALID.1),
            exact_error(REQUEST_INVALID.0, REQUEST_INVALID.1),
            exact_error(NOT_FOUND.0, NOT_FOUND.1),
            exact_error(SET_NOT_FOUND.0, SET_NOT_FOUND.1),
            exact_error(SET_NOT_FOUND.0, SET_NOT_FOUND.1),
            exact_error(LINK_NOT_FOUND.0, LINK_NOT_FOUND.1),
            exact_error(LINK_NOT_FOUND.0, LINK_NOT_FOUND.1),
            exact_error(VARIANT_INVALID.0, VARIANT_INVALID.1),
            exact_error(VARIANT_INVALID.0, VARIANT_INVALID.1),
            exact_error(REQUEST_INVALID.0, REQUEST_INVALID.1),
            exact_error(REQUEST_INVALID.0, REQUEST_INVALID.1),
            exact_error(REQUEST_INVALID.0, REQUEST_INVALID.1),
        ];
        for ((label, status, raw), expected_body) in cases.iter().zip(expected_bodies) {
            let (actual_status, _, body) = http(addr, raw.clone()).await;
            assert_eq!(actual_status, *status, "{label}");
            assert_eq!(body, expected_body.as_bytes(), "{label}");
        }
        assert!(probe.seen.lock().unwrap().is_empty());
        server.abort();
    }

    #[tokio::test]
    async fn get_with_body_pins_exact_rejection_without_backend_call() {
        let probe = Arc::new(Probe::default());
        let backend: Arc<dyn ProjectAttachmentReadHttpBackend> = probe.clone();
        let (addr, server) = serve(backend).await;
        for path in [
            "/api/v1/holdings/acme/projects/project-1/attachment-sets",
            "/api/v1/holdings/acme/project-attachments/links/link-1/content?variant=preview",
        ] {
            let (status, _, body) =
                http(addr, get_with_body(path, "acme.example.test", "{}")).await;
            assert_eq!(status, 422, "{path}");
            assert_eq!(
                body,
                exact_error(REQUEST_INVALID.0, REQUEST_INVALID.1).as_bytes(),
                "{path}"
            );
        }
        assert!(probe.seen.lock().unwrap().is_empty());
        server.abort();
    }

    #[tokio::test]
    async fn non_get_method_pins_status_and_empty_body() {
        let probe = Arc::new(Probe::default());
        let backend: Arc<dyn ProjectAttachmentReadHttpBackend> = probe.clone();
        let (addr, server) = serve(backend).await;
        let raw = "POST /api/v1/holdings/acme/projects/project-1/attachment-sets HTTP/1.1\r\nHost: acme.example.test\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string();
        let (status, _, body) = http(addr, raw).await;
        assert_eq!(status, 405);
        assert!(
            body.is_empty(),
            "actual body: {:?}",
            String::from_utf8_lossy(&body)
        );
        assert!(probe.seen.lock().unwrap().is_empty());
        server.abort();
    }

    #[tokio::test]
    async fn json_success_pins_exact_bytes_and_private_headers() {
        let probe = Arc::new(Probe::default());
        let backend: Arc<dyn ProjectAttachmentReadHttpBackend> = probe.clone();
        let (addr, server) = serve(backend).await;
        let list_body = serde_json::to_string(&serde_json::json!({
            "data": [],
            "context": {"userId": "actor"}
        }))
        .unwrap();
        let status_body = serde_json::to_string(&serde_json::json!({
            "data": {"linkId": "link-1"},
            "context": {"userId": "actor"}
        }))
        .unwrap();
        for (path, expected) in [
            (
                "/api/v1/holdings/acme/projects/project-1/attachment-sets",
                list_body.as_str(),
            ),
            (
                "/api/v1/holdings/acme/projects/project-1/attachment-sets/set-1/links",
                list_body.as_str(),
            ),
            (
                "/api/v1/holdings/acme/projects/project-1/attachment-links/link-1/status",
                status_body.as_str(),
            ),
            (
                "/api/v1/holdings/acme/project-attachments/sets/set-1/links",
                list_body.as_str(),
            ),
            (
                "/api/v1/holdings/acme/project-attachments/links/link-1/status",
                status_body.as_str(),
            ),
        ] {
            let (status, head, body) = http(addr, get(path, "acme.example.test")).await;
            assert_eq!(status, 200, "{path}");
            assert_eq!(body, expected.as_bytes(), "{path}");
            let lower = head.to_ascii_lowercase();
            assert!(lower.contains("content-type: application/json"), "{path}");
            assert!(lower.contains("cache-control: private, no-store"), "{path}");
            assert!(lower.contains("referrer-policy: no-referrer"), "{path}");
            assert!(lower.contains("x-content-type-options: nosniff"), "{path}");
        }
        assert_eq!(
            probe.seen.lock().unwrap().as_slice(),
            [
                "sets|acme.example.test|acme|project-1",
                "links|acme.example.test|acme|project-1|set-1",
                "status|acme.example.test|acme|project-1|link-1",
                "linksBySet|acme.example.test|acme|set-1",
                "statusByLink|acme.example.test|acme|link-1",
            ]
        );
        server.abort();
    }

    #[tokio::test]
    async fn backend_error_mapping_pins_exact_status_and_body() {
        for (kind, expected_status) in [
            (FailureKind::InvalidInput, 422),
            (FailureKind::Unauthenticated, 401),
            (FailureKind::Forbidden, 403),
            (FailureKind::NotFound, 404),
            (FailureKind::Conflict, 409),
            (FailureKind::Unavailable, 503),
        ] {
            let backend: Arc<dyn ProjectAttachmentReadHttpBackend> = Arc::new(Probe {
                seen: Mutex::new(Vec::new()),
                fail: Some(kind),
            });
            let (addr, server) = serve(backend).await;
            let (status, _, body) = http(
                addr,
                get(
                    "/api/v1/holdings/acme/projects/project-1/attachment-sets",
                    "acme.example.test",
                ),
            )
            .await;
            server.abort();
            assert_eq!(status, expected_status, "{kind:?}");
            assert_eq!(
                body,
                exact_error("SYNTHETIC_READ_FAILURE", "Synthetic read failure.").as_bytes(),
                "{kind:?}"
            );
        }
    }

    #[tokio::test]
    async fn content_success_pins_exact_headers_and_bytes() {
        let probe = Arc::new(Probe::default());
        let backend: Arc<dyn ProjectAttachmentReadHttpBackend> = probe.clone();
        let (addr, server) = serve(backend).await;
        for (path, disposition, expect_csp) in [
            (
                "/api/v1/holdings/acme/projects/project-1/attachment-links/link-1/content?variant=preview",
                "inline; filename*=utf-8''plan%20.pdf",
                true,
            ),
            (
                "/api/v1/holdings/acme/projects/project-1/attachment-links/link-1/content",
                "attachment; filename*=utf-8''plan%20.pdf",
                false,
            ),
            (
                "/api/v1/holdings/acme/project-attachments/links/link-1/content?variant=original",
                "attachment; filename*=utf-8''plan%20.pdf",
                false,
            ),
            (
                "/api/v1/holdings/acme/project-attachments/links/link-1/content?variant=preview",
                "inline; filename*=utf-8''plan%20.pdf",
                true,
            ),
        ] {
            let (status, head, body) = http(addr, get(path, "acme.example.test")).await;
            assert_eq!(status, 200, "{path}");
            assert_eq!(body, b"hello", "{path}");
            let lower = head.to_ascii_lowercase();
            assert!(lower.contains("content-type: application/pdf"), "{path}");
            assert!(
                lower.contains(&format!("content-disposition: {disposition}")),
                "{path}: {head}"
            );
            assert!(lower.contains("cache-control: private, no-store"), "{path}");
            assert!(lower.contains("referrer-policy: no-referrer"), "{path}");
            assert!(lower.contains("x-content-type-options: nosniff"), "{path}");
            assert!(lower.contains("accept-ranges: none"), "{path}");
            if expect_csp {
                assert!(
                    lower.contains("content-security-policy: sandbox; default-src 'none'"),
                    "{path}"
                );
            } else {
                assert!(!lower.contains("content-security-policy:"), "{path}");
            }
        }
        assert_eq!(
            probe.seen.lock().unwrap().as_slice(),
            [
                "content|acme.example.test|acme|project-1|link-1|preview",
                "content|acme.example.test|acme|project-1|link-1|original",
                "contentByLink|acme.example.test|acme|link-1|original",
                "contentByLink|acme.example.test|acme|link-1|preview",
            ]
        );
        server.abort();
    }

    #[tokio::test]
    async fn file_response_pins_encoding_csp_and_media_fallback() {
        let unicode = project_attachment_file_response(ProjectAttachmentContentHttpResponse {
            media_type: "application/pdf".into(),
            filename: "résumé (2) &more.pdf".into(),
            inline: false,
            body: b"bytes".to_vec(),
        });
        assert_eq!(
            unicode
                .headers()
                .get(header::CONTENT_DISPOSITION)
                .unwrap()
                .to_str()
                .unwrap(),
            "attachment; filename*=UTF-8''r%C3%A9sum%C3%A9%20(2)%20%26more.pdf"
        );
        assert!(
            unicode
                .headers()
                .get(header::CONTENT_SECURITY_POLICY)
                .is_none()
        );
        assert_eq!(
            to_bytes(unicode.into_body(), 65536).await.unwrap().as_ref(),
            b"bytes"
        );

        let specials = project_attachment_file_response(ProjectAttachmentContentHttpResponse {
            media_type: "application/pdf\u{7f}".into(),
            filename: "it's (ok)!~*.pdf".into(),
            inline: true,
            body: Vec::new(),
        });
        assert_eq!(
            specials
                .headers()
                .get(header::CONTENT_TYPE)
                .unwrap()
                .to_str()
                .unwrap(),
            "application/octet-stream"
        );
        assert_eq!(
            specials
                .headers()
                .get(header::CONTENT_DISPOSITION)
                .unwrap()
                .to_str()
                .unwrap(),
            "inline; filename*=UTF-8''it's%20(ok)!~*.pdf"
        );
        assert_eq!(
            specials
                .headers()
                .get(header::CONTENT_SECURITY_POLICY)
                .unwrap()
                .to_str()
                .unwrap(),
            "sandbox; default-src 'none'"
        );
    }
}
