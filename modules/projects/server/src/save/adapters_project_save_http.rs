//! Owner-local HTTP ingress for native Projects create/edit commands.
//!
//! The router validates the exact Host/Holding target, Origin, Idempotency-Key,
//! media type, query and body bounds, parses camel-case owner input, then
//! forwards only transport facts and normalized owner input. Account/session,
//! Company scope, active-staff facts, purchase admission and the serializable
//! owner unit remain composition responsibilities supplied through the backend
//! trait.
use crate::commands::domain_project_commands::js_trim;
use crate::save::domain_project_save::SaveProjectCommand;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};
use serde::Deserialize;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 8 * 1024;

pub type ProjectSaveHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct ProjectSaveHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    /// `None` is a create; `Some` is an edit of the current project.
    pub project_id: Option<&'a str>,
    pub key: &'a str,
    pub headers: &'a HeaderMap,
    pub input: &'a SaveProjectCommand,
}

#[derive(Clone, Debug)]
pub struct ProjectSaveHttpResponse {
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}

impl ProjectSaveHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

pub trait ProjectSaveHttpBackend: Send + Sync {
    fn save<'a>(
        &'a self,
        request: ProjectSaveHttpRequest<'a>,
    ) -> ProjectSaveHttpFuture<'a, ProjectSaveHttpResponse>;
}

pub struct ProjectSaveHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn ProjectSaveHttpBackend>,
}

struct ProjectSaveHttpState {
    targets: BTreeMap<(String, String), ProjectSaveHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "PROJECTS_REQUEST_INVALID",
        "Use one unambiguous Projects command request.",
    )
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn command_key_required() -> BusinessError {
    BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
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

pub fn project_save_router(targets: Vec<ProjectSaveHttpTarget>) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.holding_slug.is_empty()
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
        .route("/api/v1/holdings/{holding_slug}/projects", post(create))
        .route(
            "/api/v1/holdings/{holding_slug}/projects/{project_id}",
            post(update),
        )
        .with_state(Arc::new(ProjectSaveHttpState {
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
    state: &'a ProjectSaveHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a ProjectSaveHttpTarget, BusinessError> {
    let host = unique_header(headers, "host")?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn command_facts<'a>(
    target: &'a ProjectSaveHttpTarget,
    headers: &'a HeaderMap,
    key: Option<&'a str>,
) -> Result<&'a str, BusinessError> {
    let key = key.ok_or_else(command_key_required)?;
    let origin = unique_header(headers, "origin")?.ok_or_else(origin_forbidden)?;
    if origin != target.origin {
        return Err(origin_forbidden());
    }
    let content_type = unique_header(headers, "content-type")?
        .ok_or_else(request_invalid)?
        .split(';')
        .next()
        .unwrap_or_default()
        .trim();
    if content_type != "application/json" {
        return Err(request_invalid());
    }
    Ok(key)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct SaveProjectBody {
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    member_user_ids: Vec<String>,
    #[serde(default = "default_version")]
    expected_version: i64,
}

const fn default_version() -> i64 {
    1
}

impl SaveProjectBody {
    pub(crate) fn command(self) -> SaveProjectCommand {
        SaveProjectCommand {
            // Zod `.trim()` uses ECMAScript whitespace only (U+FEFF yes,
            // U+0085 no); Rust `str::trim` differs on both.
            title: js_trim(&self.title).to_owned(),
            description: js_trim(&self.description).to_owned(),
            member_user_ids: self.member_user_ids,
            expected_version: self.expected_version,
        }
    }
}

async fn body<T: for<'de> Deserialize<'de>>(request: Request) -> Result<T, BusinessError> {
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| request_invalid())?;
    serde_json::from_slice(&bytes).map_err(|_| request_invalid())
}

async fn create(
    State(state): State<Arc<ProjectSaveHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    save(state, slug, None, request).await
}

async fn update(
    State(state): State<Arc<ProjectSaveHttpState>>,
    Path((slug, project_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    save(state, slug, Some(project_id), request).await
}

async fn save(
    state: Arc<ProjectSaveHttpState>,
    slug: String,
    project_id: Option<String>,
    request: Request,
) -> Response {
    let result = async move {
        if request.uri().query().is_some() {
            return Err(request_invalid());
        }
        let target = target(&state, request.headers(), &slug)?;
        let key = unique_header(request.headers(), "idempotency-key")?;
        let key = command_facts(target, request.headers(), key)?.to_owned();
        let headers = request.headers().clone();
        let project_id = project_id
            .map(RecordId::new)
            .transpose()
            .map_err(|_| request_invalid())?;
        let input: SaveProjectBody = body(request).await?;
        let input = input.command();
        target
            .backend
            .save(ProjectSaveHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                project_id: project_id.as_ref().map(RecordId::as_str),
                key: &key,
                headers: &headers,
                input: &input,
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

    async fn body_text(response: Response) -> String {
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    #[tokio::test]
    async fn success_body_is_byte_exact() {
        let response = bounded(
            ProjectSaveHttpResponse {
                data: serde_json::json!({"id": "project-1", "version": 2}),
                context: serde_json::json!({"userId": "user-1"}),
            }
            .value(),
        );
        assert_eq!(response.status(), StatusCode::OK);
        for (name, expected) in [
            (header::CACHE_CONTROL, "private, no-store"),
            (header::REFERRER_POLICY, "no-referrer"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ] {
            assert_eq!(
                response.headers().get(name).unwrap().to_str().unwrap(),
                expected
            );
        }
        assert_eq!(
            body_text(response).await,
            r#"{"context":{"userId":"user-1"},"data":{"id":"project-1","version":2}}"#
        );
    }

    #[tokio::test]
    async fn error_bodies_are_byte_exact() {
        let response = error_response(missing());
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            body_text(response).await,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#
        );

        let response = error_response(request_invalid());
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body_text(response).await,
            r#"{"error":{"code":"PROJECTS_REQUEST_INVALID","message":"Use one unambiguous Projects command request."}}"#
        );

        let response = error_response(origin_forbidden());
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert_eq!(
            body_text(response).await,
            r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#
        );

        let response = error_response(command_key_required());
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body_text(response).await,
            r#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"Idempotency-Key is required."}}"#
        );
    }

    #[test]
    fn every_failure_kind_has_its_retained_status() {
        assert_eq!(
            status(FailureKind::InvalidInput),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            status(FailureKind::Unauthenticated),
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(status(FailureKind::Forbidden), StatusCode::FORBIDDEN);
        assert_eq!(status(FailureKind::NotFound), StatusCode::NOT_FOUND);
        assert_eq!(status(FailureKind::Conflict), StatusCode::CONFLICT);
        assert_eq!(
            status(FailureKind::Unavailable),
            StatusCode::SERVICE_UNAVAILABLE
        );
    }

    #[test]
    fn only_exact_https_origins_are_registered() {
        assert!(valid_origin("https://acme.jesadakorn.com"));
        assert!(valid_origin("https://acme.jesadakorn.com:8443"));
        assert!(!valid_origin("http://acme.jesadakorn.com"));
        assert!(!valid_origin("https://acme.jesadakorn.com/path"));
        assert!(!valid_origin("https://acme.jesadakorn.com?x=1"));
        assert!(!valid_origin("https://acme.jesadakorn.com:0"));
        assert!(!valid_origin("https://acme.jesadakorn.com:"));
        assert!(!valid_origin("https://acme.jesadakorn.com:99999"));
        assert!(!valid_origin("https://user@acme.jesadakorn.com"));
        assert!(!valid_origin("HTTPS://acme.jesadakorn.com"));
        assert!(!valid_origin("https://"));
    }

    #[test]
    fn save_body_uses_retained_defaults_and_js_trim() {
        let body: SaveProjectBody =
            serde_json::from_slice(br#"{"title":"  Customer delivery  "}"#).unwrap();
        let command = body.command();
        assert_eq!(command.title, "Customer delivery");
        assert_eq!(command.description, "");
        assert!(command.member_user_ids.is_empty());
        assert_eq!(command.expected_version, 1);

        // Zod `.trim()` removes U+FEFF but not U+0085 (NEL).
        let body: SaveProjectBody = serde_json::from_slice(
            "{\"title\":\"\\ufeffCustomer\\ufeff\",\"description\":\"\\u0085Brief\\u0085\"}"
                .as_bytes(),
        )
        .unwrap();
        let command = body.command();
        assert_eq!(command.title, "Customer");
        assert_eq!(command.description, "\u{85}Brief\u{85}");
    }

    #[test]
    fn save_body_rejects_unknown_missing_and_mistyped_fields() {
        let parse = |raw: &[u8]| serde_json::from_slice::<SaveProjectBody>(raw);
        assert!(parse(br#"{"title":"Customer","ownerUserId":"intruder"}"#).is_err());
        assert!(parse(br#"{"description":"Brief"}"#).is_err());
        assert!(parse(br#"{"title":"Customer","expectedVersion":1.5}"#).is_err());
        assert!(parse(br#"{"title":"Customer","memberUserIds":"member"}"#).is_err());
        assert!(parse(br#"{"title":7}"#).is_err());
    }

    #[test]
    fn duplicate_or_non_text_headers_are_ambiguous() {
        let mut headers = HeaderMap::new();
        headers.append(header::HOST, HeaderValue::from_static("acme.example.test"));
        assert_eq!(
            unique_header(&headers, "host").unwrap(),
            Some("acme.example.test")
        );
        headers.append(header::HOST, HeaderValue::from_static("acme.example.test"));
        let error = unique_header(&headers, "host").unwrap_err();
        assert_eq!(error.code, "PROJECTS_REQUEST_INVALID");

        let mut headers = HeaderMap::new();
        headers.append(header::HOST, HeaderValue::from_bytes(&[0xff]).unwrap());
        let error = unique_header(&headers, "host").unwrap_err();
        assert_eq!(error.code, "PROJECTS_REQUEST_INVALID");

        assert_eq!(unique_header(&HeaderMap::new(), "host").unwrap(), None);
    }

    #[test]
    fn retained_body_bound_is_eight_kibibytes() {
        assert_eq!(BODY_LIMIT, 8 * 1024);
    }
}
