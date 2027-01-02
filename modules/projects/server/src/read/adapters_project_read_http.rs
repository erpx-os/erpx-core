//! Owner-local HTTP ingress for the native Projects staff reads.
//!
//! Covers the browser families the retained staff handler still serves for
//! the `projects` resource: `GET .../projects` (visible list),
//! `GET .../projects/{project_id}` (visible point read; composition merges
//! the member roster and Operations task list) and
//! `GET .../projects/{project_id}/milestones`. Transport facts only: exact
//! responsibilities supplied through the backend trait; the SQL is executed
//! by this crate's sqlx adapter over the validated scope.

use crate::read::application_project_read::ProjectMilestones;
use crate::read::domain_project_read::ProjectRow;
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

pub type ProjectReadHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct ProjectReadHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub company: &'a str,
    pub user: &'a str,
    /// `None` only for the list read.
    pub project_id: Option<&'a str>,
    pub headers: &'a HeaderMap,
}

pub trait ProjectReadHttpBackend: Send + Sync {
    /// Resolve the session and read policy, then run the owner query through
    /// `PgProjectRead`. A missing or invisible point read fails with
    /// `PROJECT_NOT_FOUND`, mirroring the retained `getProject`.
    fn list_projects<'a>(
        &'a self,
        request: ProjectReadHttpRequest<'a>,
    ) -> ProjectReadHttpFuture<'a, Vec<ProjectRow>>;
    fn read_project<'a>(
        &'a self,
        request: ProjectReadHttpRequest<'a>,
    ) -> ProjectReadHttpFuture<'a, ProjectRow>;
    fn list_milestones<'a>(
        &'a self,
        request: ProjectReadHttpRequest<'a>,
    ) -> ProjectReadHttpFuture<'a, ProjectMilestones>;
}

pub struct ProjectReadHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn ProjectReadHttpBackend>,
}

struct ProjectReadHttpState {
    targets: BTreeMap<(String, String), ProjectReadHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "PROJECTS_REQUEST_INVALID",
        "Use one unambiguous Projects read request.",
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

/// `GET /api/v1/holdings/{holding_slug}/projects`,
/// `GET /api/v1/holdings/{holding_slug}/projects/{project_id}` and
/// `GET /api/v1/holdings/{holding_slug}/projects/{project_id}/milestones`.
pub fn projects_read_router(targets: Vec<ProjectReadHttpTarget>) -> Result<Router, BusinessError> {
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
            "/api/v1/holdings/{holding_slug}/projects",
            get(list_projects),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/projects/{project_id}",
            get(read_project),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/projects/{project_id}/milestones",
            get(list_milestones),
        )
        .with_state(Arc::new(ProjectReadHttpState {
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

fn bounded(data: serde_json::Value) -> Response {
    bounded_proof(data, None)
}

fn bounded_proof(data: serde_json::Value, proof: Option<(bool, bool)>) -> Response {
    let mut envelope = serde_json::json!({"data": data});
    if let Some((is_owner, can_write)) = proof {
        envelope["is_owner"] = serde_json::json!(is_owner);
        envelope["can_write"] = serde_json::json!(can_write);
    }
    let mut response = (StatusCode::OK, Json(envelope)).into_response();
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
    state: &'a ProjectReadHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a ProjectReadHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

struct Resolved {
    target_index: (String, String),
    company: String,
    project_id: Option<String>,
}

fn resolve(
    state: &ProjectReadHttpState,
    request: &Request,
    slug: &str,
    project_id: Option<&str>,
) -> Result<Resolved, BusinessError> {
    if request.uri().query().is_some() {
        return Err(request_invalid());
    }
    let target = target(state, request.headers(), slug)?;
    let company = required_context(request.headers(), CONTEXT_COMPANY)?;
    let project_id = project_id
        .map(|value| RecordId::new(value).map(|id| id.as_str().to_owned()))
        .transpose()
        .map_err(|_| request_invalid())?;
    Ok(Resolved {
        target_index: (target.host.clone(), target.holding_slug.clone()),
        company,
        project_id,
    })
}

fn backend<'a>(
    state: &'a ProjectReadHttpState,
    resolved: &'a Resolved,
    request: &'a Request,
) -> (ProjectReadHttpRequest<'a>, &'a ProjectReadHttpTarget) {
    let target = state
        .targets
        .get(&resolved.target_index)
        .expect("resolved target stays registered");
    (
        ProjectReadHttpRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            company: &resolved.company,
            user: "",
            project_id: resolved.project_id.as_deref(),
            headers: request.headers(),
        },
        target,
    )
}

async fn list_projects(
    State(state): State<Arc<ProjectReadHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let resolved = resolve(&state, &request, &slug, None)?;
        let (http_request, target) = backend(&state, &resolved, &request);
        let rows = target.backend.list_projects(http_request).await?;
        serde_json::to_value(rows).map_err(|_| request_invalid())
    }
    .await;
    match result {
        Ok(data) => bounded(data),
        Err(error) => error_response(error),
    }
}

async fn read_project(
    State(state): State<Arc<ProjectReadHttpState>>,
    Path((slug, project_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let resolved = resolve(&state, &request, &slug, Some(&project_id))?;
        let (http_request, target) = backend(&state, &resolved, &request);
        let row = target.backend.read_project(http_request).await?;
        let proof = (row.is_owner, row.can_write);
        let data = serde_json::to_value(row).map_err(|_| request_invalid())?;
        Ok::<_, BusinessError>((data, proof))
    }
    .await;
    match result {
        Ok((data, proof)) => bounded_proof(data, Some(proof)),
        Err(error) => error_response(error),
    }
}

async fn list_milestones(
    State(state): State<Arc<ProjectReadHttpState>>,
    Path((slug, project_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let resolved = resolve(&state, &request, &slug, Some(&project_id))?;
        let (http_request, target) = backend(&state, &resolved, &request);
        let reply = target.backend.list_milestones(http_request).await?;
        let proof = (reply.is_owner, reply.can_write);
        let data = serde_json::to_value(reply.milestones).map_err(|_| request_invalid())?;
        Ok::<_, BusinessError>((data, proof))
    }
    .await;
    match result {
        Ok((data, proof)) => bounded_proof(data, Some(proof)),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Empty;
    impl ProjectReadHttpBackend for Empty {
        fn list_projects<'a>(
            &'a self,
            _: ProjectReadHttpRequest<'a>,
        ) -> ProjectReadHttpFuture<'a, Vec<ProjectRow>> {
            Box::pin(async { Ok(Vec::new()) })
        }

        fn read_project<'a>(
            &'a self,
            _: ProjectReadHttpRequest<'a>,
        ) -> ProjectReadHttpFuture<'a, ProjectRow> {
            Box::pin(async {
                Err(BusinessError::new(
                    FailureKind::NotFound,
                    "PROJECT_NOT_FOUND",
                    "Project not found.",
                ))
            })
        }

        fn list_milestones<'a>(
            &'a self,
            _: ProjectReadHttpRequest<'a>,
        ) -> ProjectReadHttpFuture<'a, ProjectMilestones> {
            Box::pin(async {
                Ok(ProjectMilestones {
                    milestones: Vec::new(),
                    is_owner: false,
                    can_write: false,
                })
            })
        }
    }

    fn target() -> ProjectReadHttpTarget {
        ProjectReadHttpTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.jesadakorn.com".into(),
            backend: Arc::new(Empty) as Arc<dyn ProjectReadHttpBackend>,
        }
    }

    #[test]
    fn duplicate_targets_are_refused() {
        assert_eq!(
            projects_read_router(vec![target(), target()])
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
    fn empty_list_has_exact_data_envelope() {
        let response = bounded(serde_json::json!([]));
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

    use erpx_platform_runtime_server::public::http_support::body::to_bytes;
    use std::sync::Mutex;

    #[derive(Clone, Copy)]
    enum FakeMode {
        Ok,
        ProjectNotFound,
        Unavailable,
    }

    struct Fake {
        mode: FakeMode,
        seen: Arc<Mutex<Vec<(String, String, String, String, String)>>>,
    }

    impl Fake {
        fn record(&self, request: &ProjectReadHttpRequest<'_>) {
            self.seen.lock().unwrap().push((
                request.host.to_owned(),
                request.holding_slug.to_owned(),
                request.company.to_owned(),
                request.user.to_owned(),
                request.project_id.unwrap_or_default().to_owned(),
            ));
        }
    }

    fn fake_not_found() -> BusinessError {
        BusinessError::new(
            FailureKind::NotFound,
            "PROJECT_NOT_FOUND",
            "Project not found.",
        )
    }

    fn fake_unavailable() -> BusinessError {
        BusinessError::new(
            FailureKind::Unavailable,
            "PROJECT_READ_UNAVAILABLE",
            "The current projects could not be read.",
        )
    }

    impl ProjectReadHttpBackend for Fake {
        fn list_projects<'a>(
            &'a self,
            request: ProjectReadHttpRequest<'a>,
        ) -> ProjectReadHttpFuture<'a, Vec<ProjectRow>> {
            self.record(&request);
            Box::pin(async move {
                match self.mode {
                    FakeMode::Ok => Ok(vec![project_row()]),
                    FakeMode::ProjectNotFound => Err(fake_not_found()),
                    FakeMode::Unavailable => Err(fake_unavailable()),
                }
            })
        }

        fn read_project<'a>(
            &'a self,
            request: ProjectReadHttpRequest<'a>,
        ) -> ProjectReadHttpFuture<'a, ProjectRow> {
            self.record(&request);
            Box::pin(async move {
                match self.mode {
                    FakeMode::Ok => Ok(project_row()),
                    FakeMode::ProjectNotFound => Err(fake_not_found()),
                    FakeMode::Unavailable => Err(fake_unavailable()),
                }
            })
        }

        fn list_milestones<'a>(
            &'a self,
            request: ProjectReadHttpRequest<'a>,
        ) -> ProjectReadHttpFuture<'a, ProjectMilestones> {
            self.record(&request);
            Box::pin(async move {
                match self.mode {
                    FakeMode::Ok => Ok(ProjectMilestones {
                        milestones: vec![milestone_row()],
                        is_owner: true,
                        can_write: true,
                    }),
                    FakeMode::ProjectNotFound => Err(fake_not_found()),
                    FakeMode::Unavailable => Err(fake_unavailable()),
                }
            })
        }
    }

    fn project_row() -> ProjectRow {
        ProjectRow {
            id: "project-1".into(),
            company_id: "company-1".into(),
            branch_id: Some("branch-1".into()),
            department_id: None,
            title: "Alpha".into(),
            description: "First project".into(),
            owner_user_id: "user-1".into(),
            lifecycle_status: "active".into(),
            version: 3,
            updated_at: 42,
            is_owner: true,
            can_write: true,
        }
    }

    fn milestone_row() -> crate::wbs::domain_project_wbs::MilestoneRow {
        crate::wbs::domain_project_wbs::MilestoneRow {
            id: "milestone-1".into(),
            company_id: "company-1".into(),
            project_id: "project-1".into(),
            parent_milestone_id: None,
            ordinal_position: 2,
            title: "Foundation".into(),
            description: "Lay the base".into(),
            due_at: 100,
            owner_user_id: "user-1".into(),
            owner_name: None,
            state: "planned".into(),
            is_overdue: true,
            version: 2,
            created_by: "user-1".into(),
            completed_at: None,
            created_at: 10,
            updated_at: 20,
            depends_on_ids: vec!["milestone-0".into()],
            depends_on_titles: vec!["Discovery".into()],
            blocked_by_titles: vec!["Discovery".into()],
            blocked_by_count: 1,
        }
    }

    fn fake_state(
        mode: FakeMode,
    ) -> (
        Arc<Mutex<Vec<(String, String, String, String, String)>>>,
        Arc<ProjectReadHttpState>,
    ) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let fake = Fake {
            mode,
            seen: seen.clone(),
        };
        let target = ProjectReadHttpTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.jesadakorn.com".into(),
            backend: Arc::new(fake) as Arc<dyn ProjectReadHttpBackend>,
        };
        let mut targets = BTreeMap::new();
        targets.insert(
            (target.host.clone(), target.holding_slug.clone()),
            target,
        );
        (seen, Arc::new(ProjectReadHttpState { targets }))
    }

    const GOOD_HEADERS: [(&str, &str); 3] = [
        ("host", "acme.jesadakorn.com"),
        ("x-erpx-context-company", "company-1"),
        ("x-erpx-context-user", "user-1"),
    ];
    const LIST_URI: &str = "/api/v1/holdings/acme/projects";
    const PROJECT_URI: &str = "/api/v1/holdings/acme/projects/project-1";
    const MILESTONES_URI: &str = "/api/v1/holdings/acme/projects/project-1/milestones";

    fn get_request(uri: &str, headers: &[(&str, &str)]) -> Request {
        let mut builder = Request::builder().method("GET").uri(uri);
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        builder
            .body(
                erpx_platform_runtime_server::public::http_support::body::Body::empty(),
            )
            .unwrap()
    }

    async fn payload(response: Response) -> (StatusCode, serde_json::Value) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[tokio::test]
    async fn success_bodies_are_exact() {
        let empty_state = Arc::new(ProjectReadHttpState {
            targets: BTreeMap::from([(
                ("acme.jesadakorn.com".to_owned(), "acme".to_owned()),
                target(),
            )]),
        });
        let response = list_projects(
            State(empty_state),
            Path("acme".to_owned()),
            get_request(LIST_URI, &GOOD_HEADERS),
        )
        .await;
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
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        assert_eq!(bytes.as_ref(), b"{\"data\":[]}");

        let project_json = serde_json::json!({
            "id": "project-1",
            "company_id": "company-1",
            "branch_id": "branch-1",
            "department_id": null,
            "title": "Alpha",
            "description": "First project",
            "owner_user_id": "user-1",
            "lifecycle_status": "active",
            "version": 3,
            "updated_at": 42,
            "is_owner": true,
            "can_write": true,
        });
        let (seen, state) = fake_state(FakeMode::Ok);
        let response = list_projects(
            State(state.clone()),
            Path("acme".to_owned()),
            get_request(LIST_URI, &GOOD_HEADERS),
        )
        .await;
        let (status, value) = payload(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value, serde_json::json!({"data": [project_json.clone()]}));

        let response = read_project(
            State(state.clone()),
            Path(("acme".to_owned(), "project-1".to_owned())),
            get_request(PROJECT_URI, &GOOD_HEADERS),
        )
        .await;
        let (status, value) = payload(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            value,
            serde_json::json!({"data": project_json, "is_owner": true, "can_write": true})
        );

        let response = list_milestones(
            State(state),
            Path(("acme".to_owned(), "project-1".to_owned())),
            get_request(MILESTONES_URI, &GOOD_HEADERS),
        )
        .await;
        let (status, value) = payload(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            value,
            serde_json::json!({"data": [{
                "id": "milestone-1",
                "company_id": "company-1",
                "project_id": "project-1",
                "parent_milestone_id": null,
                "ordinal_position": 2,
                "title": "Foundation",
                "description": "Lay the base",
                "due_at": 100,
                "owner_user_id": "user-1",
                "owner_name": null,
                "state": "planned",
                "is_overdue": true,
                "version": 2,
                "created_by": "user-1",
                "completed_at": null,
                "created_at": 10,
                "updated_at": 20,
                "depends_on_ids": ["milestone-0"],
                "depends_on_titles": ["Discovery"],
                "blocked_by_titles": ["Discovery"],
                "blocked_by_count": 1,
            }], "is_owner": true, "can_write": true})
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                (
                    "acme.jesadakorn.com".to_owned(),
                    "acme".to_owned(),
                    "company-1".to_owned(),
                    "".to_owned(),
                    "".to_owned(),
                ),
                (
                    "acme.jesadakorn.com".to_owned(),
                    "acme".to_owned(),
                    "company-1".to_owned(),
                    "".to_owned(),
                    "project-1".to_owned(),
                ),
                (
                    "acme.jesadakorn.com".to_owned(),
                    "acme".to_owned(),
                    "company-1".to_owned(),
                    "".to_owned(),
                    "project-1".to_owned(),
                ),
            ]
        );
    }

    #[tokio::test]
    async fn backend_errors_pin_exact_bodies() {
        const NOT_FOUND_BODY: (&str, &str) = ("PROJECT_NOT_FOUND", "Project not found.");
        let (_seen, state) = fake_state(FakeMode::ProjectNotFound);
        let response = read_project(
            State(state.clone()),
            Path(("acme".to_owned(), "project-1".to_owned())),
            get_request(PROJECT_URI, &GOOD_HEADERS),
        )
        .await;
        let (status, value) = payload(response).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            value,
            serde_json::json!({"error": {"code": NOT_FOUND_BODY.0, "message": NOT_FOUND_BODY.1}})
        );
        let response = list_milestones(
            State(state),
            Path(("acme".to_owned(), "project-1".to_owned())),
            get_request(MILESTONES_URI, &GOOD_HEADERS),
        )
        .await;
        let (status, value) = payload(response).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            value,
            serde_json::json!({"error": {"code": NOT_FOUND_BODY.0, "message": NOT_FOUND_BODY.1}})
        );

        let (_seen, state) = fake_state(FakeMode::Unavailable);
        let response = list_milestones(
            State(state),
            Path(("acme".to_owned(), "project-1".to_owned())),
            get_request(MILESTONES_URI, &GOOD_HEADERS),
        )
        .await;
        let (status, value) = payload(response).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            value,
            serde_json::json!({"error": {"code": "PROJECT_READ_UNAVAILABLE", "message": "The current projects could not be read."}})
        );
    }

    #[tokio::test]
    async fn transport_rejections_pin_exact_bodies() {
        const REQUEST_INVALID: (&str, &str) = (
            "PROJECTS_REQUEST_INVALID",
            "Use one unambiguous Projects read request.",
        );
        const NOT_FOUND: (&str, &str) = ("NOT_FOUND", "Not found.");
        let no_company: [(&str, &str); 2] = [
            ("host", "acme.jesadakorn.com"),
            ("x-erpx-context-user", "user-1"),
        ];
        let no_user: [(&str, &str); 2] = [
            ("host", "acme.jesadakorn.com"),
            ("x-erpx-context-company", "company-1"),
        ];
        let no_host: [(&str, &str); 2] = [
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-user", "user-1"),
        ];
        let empty_company: [(&str, &str); 3] = [
            ("host", "acme.jesadakorn.com"),
            ("x-erpx-context-company", ""),
            ("x-erpx-context-user", "user-1"),
        ];
        let cases: Vec<(
            &str,
            &str,
            &[(&str, &str)],
            StatusCode,
            (&str, &str),
        )> = vec![
            (
                "other",
                "/api/v1/holdings/other/projects",
                &GOOD_HEADERS,
                StatusCode::NOT_FOUND,
                NOT_FOUND,
            ),
            (
                "acme",
                LIST_URI,
                &no_host,
                StatusCode::NOT_FOUND,
                NOT_FOUND,
            ),
            (
                "acme",
                "/api/v1/holdings/acme/projects?view=all",
                &GOOD_HEADERS,
                StatusCode::UNPROCESSABLE_ENTITY,
                REQUEST_INVALID,
            ),
            (
                "acme",
                LIST_URI,
                &no_company,
                StatusCode::UNPROCESSABLE_ENTITY,
                REQUEST_INVALID,
            ),
            (
                "acme",
                LIST_URI,
                &empty_company,
                StatusCode::UNPROCESSABLE_ENTITY,
                REQUEST_INVALID,
            ),
        ];
        for (slug, uri, headers, status, (code, message)) in cases {
            let (_seen, state) = fake_state(FakeMode::Ok);
            let response = list_projects(
                State(state),
                Path(slug.to_owned()),
                get_request(uri, headers),
            )
            .await;
            let (actual, value) = payload(response).await;
            assert_eq!(actual, status, "{code}");
            assert_eq!(
                value,
                serde_json::json!({"error": {"code": code, "message": message}}),
                "{code}"
            );
        }

        let (_seen, state) = fake_state(FakeMode::Ok);
        let mut request = get_request(LIST_URI, &GOOD_HEADERS);
        request
            .headers_mut()
            .append(CONTEXT_COMPANY, HeaderValue::from_static("company-2"));
        let response =
            list_projects(State(state), Path("acme".to_owned()), request).await;
        let (status, value) = payload(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            value,
            serde_json::json!({"error": {"code": REQUEST_INVALID.0, "message": REQUEST_INVALID.1}})
        );

        let (seen, state) = fake_state(FakeMode::Ok);
        let response = list_projects(
            State(state),
            Path("acme".to_owned()),
            get_request(LIST_URI, &no_user),
        )
        .await;
        let (status, value) = payload(response).await;
        assert_eq!(status, StatusCode::OK);
        assert!(value.get("data").is_some(), "{value}");
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [(
                "acme.jesadakorn.com".to_owned(),
                "acme".to_owned(),
                "company-1".to_owned(),
                "".to_owned(),
                "".to_owned(),
            )]
        );
    }

    #[tokio::test]
    async fn invalid_project_id_pins_exact_body() {
        const REQUEST_INVALID: (&str, &str) = (
            "PROJECTS_REQUEST_INVALID",
            "Use one unambiguous Projects read request.",
        );
        let expected = serde_json::json!({"error": {"code": REQUEST_INVALID.0, "message": REQUEST_INVALID.1}});
        let (_seen, state) = fake_state(FakeMode::Ok);
        let response = read_project(
            State(state.clone()),
            Path(("acme".to_owned(), String::new())),
            get_request(PROJECT_URI, &GOOD_HEADERS),
        )
        .await;
        let (status, value) = payload(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value, expected);
        let response = list_milestones(
            State(state),
            Path(("acme".to_owned(), "x".repeat(201))),
            get_request(MILESTONES_URI, &GOOD_HEADERS),
        )
        .await;
        let (status, value) = payload(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value, expected);
    }
}
