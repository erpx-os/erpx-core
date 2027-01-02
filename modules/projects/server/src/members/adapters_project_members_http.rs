//! Owner-local HTTP ingress for the native Projects member-roster read.
//!
//! resolution, selected-context checks and the project read policy are
//! composition responsibilities supplied through the backend trait. The SQL
//! is executed by this crate's sqlx adapter; no TypeScript prepares or executes
//! it and no TS reader fallback exists in this slice.

use crate::members::domain_project_members::{ProjectMembers, ProjectMemberScope};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");

pub type ProjectMemberHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct ProjectMemberHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub company: &'a str,
    pub user: &'a str,
    pub project_id: &'a str,
    pub scope: &'a ProjectMemberScope,
    pub headers: &'a HeaderMap,
}

pub trait ProjectMemberHttpBackend: Send + Sync {
    /// Resolve the session and read policy, then run the owner query through
    /// `PgProjectMembers`. Return the complete retained member roster.
    fn read<'a>(
        &'a self,
        request: ProjectMemberHttpRequest<'a>,
    ) -> ProjectMemberHttpFuture<'a, ProjectMembers>;
}

pub struct ProjectMemberHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn ProjectMemberHttpBackend>,
}

struct ProjectMemberHttpState {
    targets: BTreeMap<(String, String), ProjectMemberHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "PROJECTS_REQUEST_INVALID",
        "Use one unambiguous Projects member request.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PROJECTS_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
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

/// `GET /api/v1/holdings/{holding_slug}/projects/{project_id}/members`.
pub fn project_members_router(
    targets: Vec<ProjectMemberHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.holding_slug.is_empty()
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
            "/api/v1/holdings/{holding_slug}/projects/{project_id}/members",
            get(read_members),
        )
        .with_state(Arc::new(ProjectMemberHttpState {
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

fn bounded(reply: ProjectMembers) -> Response {
    let mut response = (
        StatusCode::OK,
        Json(serde_json::json!({
            "data": reply.members,
            "is_owner": reply.is_owner,
            "can_write": reply.can_write,
        })),
    )
        .into_response();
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

fn unique_header(
    headers: &HeaderMap,
    name: HeaderName,
) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(request_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| request_invalid()))
        .transpose()
}

fn required_context(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    let value = unique_header(headers, name)?
        .filter(|value| RecordId::new(*value).is_ok())
        .ok_or_else(request_invalid)?;
    Ok(value.to_owned())
}

fn target<'a>(
    state: &'a ProjectMemberHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a ProjectMemberHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

async fn read_members(
    State(state): State<Arc<ProjectMemberHttpState>>,
    Path((slug, project_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        if request.uri().query().is_some() {
            return Err(request_invalid());
        }
        let target = target(&state, request.headers(), &slug)?;
        let company = required_context(request.headers(), CONTEXT_COMPANY)?;
        let scope = ProjectMemberScope::new(&company, &project_id).map_err(|_| request_invalid())?;
        target
            .backend
            .read(ProjectMemberHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                company: &company,
                user: "",
                project_id: scope.project_id.as_str(),
                scope: &scope,
                headers: request.headers(),
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::{body::to_bytes, serve};
    use std::sync::Mutex;

    struct Empty;
    impl ProjectMemberHttpBackend for Empty {
        fn read<'a>(
            &'a self,
            _: ProjectMemberHttpRequest<'a>,
        ) -> ProjectMemberHttpFuture<'a, ProjectMembers> {
            Box::pin(async {
                Ok(ProjectMembers {
                    members: Vec::new(),
                    is_owner: false,
                    can_write: false,
                })
            })
        }
    }

    fn target() -> ProjectMemberHttpTarget {
        ProjectMemberHttpTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.jesadakorn.com".into(),
            backend: Arc::new(Empty) as Arc<dyn ProjectMemberHttpBackend>,
        }
    }

    #[test]
    fn duplicate_targets_are_refused() {
        assert_eq!(
            project_members_router(vec![target(), target()])
                .err()
                .unwrap()
                .code,
            "PROJECTS_CONFIGURATION_INVALID"
        );
    }

    #[test]
    fn only_exact_https_origins_are_registered() {
        assert!(valid_origin("https://acme.jesadakorn.com"));
        assert!(valid_origin("https://acme.jesadakorn.com:8443"));
        assert!(!valid_origin("http://acme.jesadakorn.com"));
        assert!(!valid_origin("https://acme.jesadakorn.com/path"));
        assert!(!valid_origin("https://acme.jesadakorn.com:0"));
    }

    #[test]
    fn duplicate_company_context_is_rejected() {
        let mut headers = HeaderMap::new();
        headers.append(CONTEXT_COMPANY, HeaderValue::from_static("company"));
        headers.append(CONTEXT_COMPANY, HeaderValue::from_static("company"));
        assert_eq!(
            required_context(&headers, CONTEXT_COMPANY)
                .unwrap_err()
                .code,
            "PROJECTS_REQUEST_INVALID"
        );
    }

    #[test]
    fn empty_roster_has_exact_data_envelope() {
        let response = bounded(ProjectMembers {
            members: Vec::new(),
            is_owner: false,
            can_write: false,
        });
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response
                .headers()
                .get(header::CACHE_CONTROL)
                .unwrap()
                .to_str()
                .unwrap(),
            "private, no-store"
        );
    }

    fn row(user_id: &str) -> crate::members::domain_project_members::ProjectMemberRow {
        crate::members::domain_project_members::ProjectMemberRow {
            user_id: user_id.into(),
        }
    }

    fn reply(is_owner: bool, can_write: bool) -> ProjectMembers {
        ProjectMembers {
            members: vec![row("owner"), row("member")],
            is_owner,
            can_write,
        }
    }

    async fn body_text(response: Response) -> String {
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    #[tokio::test]
    async fn success_bodies_are_byte_exact() {
        let response = bounded(reply(true, true));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response
                .headers()
                .get(header::CACHE_CONTROL)
                .unwrap()
                .to_str()
                .unwrap(),
            "private, no-store"
        );
        assert_eq!(
            response
                .headers()
                .get(header::REFERRER_POLICY)
                .unwrap()
                .to_str()
                .unwrap(),
            "no-referrer"
        );
        assert_eq!(
            response
                .headers()
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .unwrap()
                .to_str()
                .unwrap(),
            "nosniff"
        );
        assert_eq!(
            body_text(response).await,
            r#"{"can_write":true,"data":[{"user_id":"owner"},{"user_id":"member"}],"is_owner":true}"#
        );
        let response = bounded(ProjectMembers {
            members: Vec::new(),
            is_owner: false,
            can_write: false,
        });
        assert_eq!(
            body_text(response).await,
            r#"{"can_write":false,"data":[],"is_owner":false}"#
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
            r#"{"error":{"code":"PROJECTS_REQUEST_INVALID","message":"Use one unambiguous Projects member request."}}"#
        );

        let response = error_response(BusinessError::new(
            FailureKind::Unavailable,
            "PROJECT_MEMBERS_UNAVAILABLE",
            "The current project member roster could not be read.",
        ));
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            body_text(response).await,
            r#"{"error":{"code":"PROJECT_MEMBERS_UNAVAILABLE","message":"The current project member roster could not be read."}}"#
        );
    }

    #[test]
    fn every_failure_kind_has_its_retained_status() {
        assert_eq!(
            status(FailureKind::InvalidInput),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(status(FailureKind::Unauthenticated), StatusCode::UNAUTHORIZED);
        assert_eq!(status(FailureKind::Forbidden), StatusCode::FORBIDDEN);
        assert_eq!(status(FailureKind::NotFound), StatusCode::NOT_FOUND);
        assert_eq!(status(FailureKind::Conflict), StatusCode::CONFLICT);
        assert_eq!(status(FailureKind::Unavailable), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[test]
    fn origin_ports_are_exact() {
        assert!(valid_origin("https://acme.jesadakorn.com:443"));
        assert!(!valid_origin("https://acme.jesadakorn.com:"));
        assert!(!valid_origin("https://acme.jesadakorn.com:65536"));
        assert!(!valid_origin("HTTPS://acme.jesadakorn.com"));
    }

    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
        fail: bool,
    }

    impl ProjectMemberHttpBackend for Probe {
        fn read<'a>(
            &'a self,
            request: ProjectMemberHttpRequest<'a>,
        ) -> ProjectMemberHttpFuture<'a, ProjectMembers> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "{}|{}|{}|{}|{}",
                    request.company,
                    request.user,
                    request.project_id,
                    request.host,
                    request.holding_slug
                ));
                if self.fail {
                    return Err(BusinessError::new(
                        FailureKind::Unavailable,
                        "PROJECT_MEMBERS_UNAVAILABLE",
                        "The current project member roster could not be read.",
                    ));
                }
                if request.project_id == "project-empty" {
                    return Ok(ProjectMembers {
                        members: Vec::new(),
                        is_owner: false,
                        can_write: false,
                    });
                }
                Ok(reply(true, true))
            })
        }
    }

    fn probe_target(host: &str, slug: &str, backend: Arc<Probe>) -> ProjectMemberHttpTarget {
        ProjectMemberHttpTarget {
            host: host.into(),
            holding_slug: slug.into(),
            origin: format!("https://{host}"),
            backend,
        }
    }

    async fn raw_http(addr: std::net::SocketAddr, raw: &str) -> (u16, String, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8(bytes).unwrap();
        let mut parts = text.splitn(2, "\r\n\r\n");
        let head = parts.next().unwrap_or_default().to_ascii_lowercase();
        let body = parts.next().unwrap_or_default().to_owned();
        let status = head
            .split_whitespace()
            .nth(1)
            .and_then(|value| value.parse().ok())
            .unwrap();
        (status, head, body)
    }

    const CONTEXT: &str = "x-erpx-context-company: company-1\r\nx-erpx-context-user: user-1\r\n";

    #[tokio::test]
    async fn router_serves_exact_roster_and_rejections() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let ok = Arc::new(Probe {
            seen: seen.clone(),
            fail: false,
        });
        let failing = Arc::new(Probe {
            seen: seen.clone(),
            fail: true,
        });
        let router = project_members_router(vec![
            probe_target("acme.jesadakorn.com", "acme", ok),
            probe_target("fail.jesadakorn.com", "fail", failing),
        ])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let get = |path: &str, host: &str, context: &str| {
            format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n{context}Connection: close\r\n\r\n")
        };
        let members = "/api/v1/holdings/acme/projects/project-1/members";
        let invalid_body = r#"{"error":{"code":"PROJECTS_REQUEST_INVALID","message":"Use one unambiguous Projects member request."}}"#;

        let (code, head, body) =
            raw_http(addr, &get(members, "acme.jesadakorn.com", CONTEXT)).await;
        assert_eq!(code, 200);
        assert_eq!(
            body,
            r#"{"can_write":true,"data":[{"user_id":"owner"},{"user_id":"member"}],"is_owner":true}"#
        );
        assert!(head.contains("cache-control: private, no-store"));
        assert!(head.contains("referrer-policy: no-referrer"));
        assert!(head.contains("x-content-type-options: nosniff"));
        assert!(head.contains("content-type: application/json"));

        let (code, _, body) = raw_http(
            addr,
            &get(
                "/api/v1/holdings/acme/projects/project-empty/members",
                "acme.jesadakorn.com",
                CONTEXT,
            ),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(
            body,
            r#"{"can_write":false,"data":[],"is_owner":false}"#
        );

        let (code, _, body) = raw_http(
            addr,
            &get(&format!("{members}?view=all"), "acme.jesadakorn.com", CONTEXT),
        )
        .await;
        assert_eq!(code, 422);
        assert_eq!(body, invalid_body);

        let (code, _, body) = raw_http(
            addr,
            &get(
                members,
                "acme.jesadakorn.com",
                "x-erpx-context-company: company-1\r\n",
            ),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(
            body,
            r#"{"can_write":true,"data":[{"user_id":"owner"},{"user_id":"member"}],"is_owner":true}"#
        );

        let (code, _, body) = raw_http(
            addr,
            &get(
                members,
                "acme.jesadakorn.com",
                "x-erpx-context-company: company-1\r\nx-erpx-context-company: company-1\r\nx-erpx-context-user: user-1\r\n",
            ),
        )
        .await;
        assert_eq!(code, 422);
        assert_eq!(body, invalid_body);

        let (code, _, body) = raw_http(
            addr,
            &get(
                "/api/v1/holdings/missing/projects/project-1/members",
                "acme.jesadakorn.com",
                CONTEXT,
            ),
        )
        .await;
        assert_eq!(code, 404);
        assert_eq!(
            body,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#
        );

        let (code, _, body) = raw_http(
            addr,
            &get(
                "/api/v1/holdings/fail/projects/project-1/members",
                "fail.jesadakorn.com",
                CONTEXT,
            ),
        )
        .await;
        assert_eq!(code, 503);
        assert_eq!(
            body,
            r#"{"error":{"code":"PROJECT_MEMBERS_UNAVAILABLE","message":"The current project member roster could not be read."}}"#
        );

        assert_eq!(
            seen.lock().unwrap().clone(),
            vec![
                "company-1||project-1|acme.jesadakorn.com|acme".to_owned(),
                "company-1||project-empty|acme.jesadakorn.com|acme".to_owned(),
                "company-1||project-1|acme.jesadakorn.com|acme".to_owned(),
                "company-1||project-1|fail.jesadakorn.com|fail".to_owned(),
            ]
        );
        server.abort();
    }
}
