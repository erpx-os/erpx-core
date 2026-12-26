//! Native HTTP ingress for the Projects `[[...path]]` catch-all.
//!
//! Census of the retained TypeScript route
//! `modules/projects/ui/src/routes/api/v1/holdings/[holdingSlug]/projects/[[...path]]/route.ts`,
//! which binds `staffHandler("projects")` (`staff-api.ts` in the
//! work-projection server application):
//!
//! - GET bare — `listProjects(actor)`.
//! - GET `{project_id}/milestones[...]` — `listProjectMilestones(actor, id)`;
//!   later segments are ignored, exactly as TS checks only `p[1]`.
//! - GET `{project_id}/work-logs[...]` — `listProjectWorkLogs(actor, id)`.
//! - GET `{project_id}` and every other `{project_id}/...` — the detail
//!   assembly `{project, members, tasks}` (`getProject`, then
//!   `facts.projectMembers`, then Operations `listTasks`). The TS
//!   fall-through for unknown second segments is retained here; the
//!   composition backend owns the assembly order.
//! - POST bare or `{project_id}` — `project.save` (create / edit).
//! - POST `{project_id}/milestones[/{record_id}]` — `milestone.save`;
//!   POST `{project_id}/milestones/{record_id}/transition[...]` —
//!   `milestone.transition` (checked first, as in TS).
//! - POST `{project_id}/work-logs[/{record_id}]` — `work-log.save`; the
//!   TS branch drops `p[2]`, so no record id is forwarded here;
//!   POST `{project_id}/work-logs/{record_id}/review[...]` —
//!   `work-log.review` (checked first, as in TS).
//! - Every other POST subpath — 404 `NOT_FOUND` "Staff action not found.",
//!   after the same origin/key/body checks, exactly as the TS else-branch.
//!
//! POST transport order mirrors TS: an `Origin` header, when present, must
//! equal the registered Holding origin (403 `ORIGIN_FORBIDDEN`); a present
//! non-empty unique `Idempotency-Key` is required (422
//! `COMMAND_KEY_REQUIRED`); the JSON body parses as any JSON value (422
//! `INVALID_JSON`). Only then does dispatch run. Zod schema validation
//! stays with the typed sibling slices (`project_save_http`,
//! `project_commands_http`, `project_actuals_http`): this router forwards
//! the parsed JSON value and transport facts, and the composition backend
//! delegates each command kind to its typed owner slice.
//!
//! Transport facts only: exact registered Host/Holding target and the
//! `{data}` envelope with `Cache-Control: private, no-store`. Work-context
//! resolution, purchase admission, each owner read/write and the detail
//! members/tasks merge belong to the composition backend implementing
//! [`ProjectsCatchallBackend`]; the router never mints an actor.

use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

/// Retained native-client body bound for Projects commands.
const BODY_LIMIT: usize = 64 * 1024;

pub type ProjectsCatchallFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectsCatchallReadKind<'a> {
    List,
    Detail(&'a str),
    Milestones(&'a str),
    WorkLogs(&'a str),
}

pub struct ProjectsCatchallReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: ProjectsCatchallReadKind<'a>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectsCatchallCommandKind {
    ProjectSave,
    MilestoneSave,
    MilestoneTransition,
    WorkLogSave,
    WorkLogReview,
}

pub struct ProjectsCatchallCommandRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: ProjectsCatchallCommandKind,
    pub project_id: Option<&'a str>,
    pub record_id: Option<&'a str>,
    pub key: &'a str,
    pub input: &'a Value,
}

/// Composition-owned Work context, owner reads and command writes.
/// `read` returns the fully assembled TS `data` value for the kind;
/// `command` returns the native receipt (`{id, version[, state]}`),
/// which the router answers as `{data}`.
pub trait ProjectsCatchallBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: ProjectsCatchallReadRequest<'a>,
    ) -> ProjectsCatchallFuture<'a, Value>;
    fn command<'a>(
        &'a self,
        request: ProjectsCatchallCommandRequest<'a>,
    ) -> ProjectsCatchallFuture<'a, Value>;
}

#[derive(Clone)]
pub struct ProjectsCatchallTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn ProjectsCatchallBackend>,
}

struct ProjectsCatchallState {
    targets: BTreeMap<(String, String), ProjectsCatchallTarget>,
}

fn resource_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Staff resource not found.",
    )
}

fn action_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Staff action not found.",
    )
}

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "PROJECTS_REQUEST_INVALID",
        "Use one unambiguous Projects request header value.",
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

/// One router for the whole `[[...path]]` route: the bare collection and
/// the `{*path}` catch-all, GET and POST only (other methods answer the
/// axum 405 default, as the TS route exports only GET and POST).
pub fn projects_catchall_router(
    targets: Vec<ProjectsCatchallTarget>,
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
            "/api/v1/holdings/{holding_slug}/projects",
            get(read_bare).post(write_bare),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/projects/{*path}",
            get(read_path).post(write_path),
        )
        .with_state(Arc::new(ProjectsCatchallState {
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
        Json(json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn bounded(body: Value) -> Response {
    let mut response = (StatusCode::OK, Json(json!({ "data": body }))).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

fn target<'a>(
    state: &'a ProjectsCatchallState,
    headers: &HeaderMap,
    slug: &str,
    missing: fn() -> BusinessError,
) -> Result<&'a ProjectsCatchallTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

/// Catch-all segments, mirroring the TS `p` array. Empty segments (from
/// a trailing or doubled slash) drop out; Next.js normalizes those URLs
/// before the TS handler ever sees them.
fn segments(path: Option<&str>) -> Vec<&str> {
    path.map(|value| value.split('/').filter(|part| !part.is_empty()).collect())
        .unwrap_or_default()
}

async fn dispatch_read(
    state: &ProjectsCatchallState,
    headers: &HeaderMap,
    slug: &str,
    parts: &[&str],
) -> Result<Value, BusinessError> {
    let target = target(state, headers, slug, resource_not_found)?;
    let kind = match (parts.first(), parts.get(1)) {
        (Some(id), Some(second)) if *second == "milestones" => {
            ProjectsCatchallReadKind::Milestones(id)
        }
        (Some(id), Some(second)) if *second == "work-logs" => {
            ProjectsCatchallReadKind::WorkLogs(id)
        }
        (Some(id), _) => ProjectsCatchallReadKind::Detail(id),
        (None, _) => ProjectsCatchallReadKind::List,
    };
    target
        .backend
        .read(ProjectsCatchallReadRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers,
            kind,
        })
        .await
}

async fn read_bare(
    State(state): State<Arc<ProjectsCatchallState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    match dispatch_read(&state, &headers, &slug, &[]).await {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

async fn read_path(
    State(state): State<Arc<ProjectsCatchallState>>,
    Path((slug, path)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let parts = segments(Some(&path));
    match dispatch_read(&state, &headers, &slug, &parts).await {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

fn check_write_origin(
    target: &ProjectsCatchallTarget,
    headers: &HeaderMap,
) -> Result<(), BusinessError> {
    match unique_header(headers, header::ORIGIN)? {
        None => Ok(()),
        Some(value) if value == target.origin => Ok(()),
        Some(_) => Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        )),
    }
}

fn command_key(headers: &HeaderMap) -> Result<String, BusinessError> {
    unique_header(headers, HeaderName::from_static("idempotency-key"))?
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| {
            BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
        })
}

async fn write_input(request: Request) -> Result<Value, BusinessError> {
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| {
            BusinessError::invalid("INPUT_TOO_LARGE", "Shorten the content before saving.")
        })?;
    serde_json::from_slice(&bytes)
        .map_err(|_| BusinessError::invalid("INVALID_JSON", "Use valid JSON."))
}

/// POST dispatch in TS branch order: transition and review first (they
/// match on `p[3]` regardless of extra segments), then the two `len <= 3`
/// saves, then `project.save` for `len < 2`; everything else is the TS
/// 404 action answer. `work-log.save` forwards no record id, as in TS.
fn write_kind<'a>(
    parts: &[&'a str],
) -> Result<
    (
        ProjectsCatchallCommandKind,
        Option<&'a str>,
        Option<&'a str>,
    ),
    BusinessError,
> {
    let second = parts.get(1).copied();
    let third = parts.get(3).copied();
    if second == Some("milestones") && third == Some("transition") {
        return Ok((
            ProjectsCatchallCommandKind::MilestoneTransition,
            parts.first().copied(),
            parts.get(2).copied(),
        ));
    }
    if second == Some("work-logs") && third == Some("review") {
        return Ok((
            ProjectsCatchallCommandKind::WorkLogReview,
            parts.first().copied(),
            parts.get(2).copied(),
        ));
    }
    if second == Some("work-logs") && parts.len() <= 3 {
        return Ok((
            ProjectsCatchallCommandKind::WorkLogSave,
            parts.first().copied(),
            None,
        ));
    }
    if second == Some("milestones") && parts.len() <= 3 {
        return Ok((
            ProjectsCatchallCommandKind::MilestoneSave,
            parts.first().copied(),
            parts.get(2).copied(),
        ));
    }
    if parts.len() < 2 {
        return Ok((
            ProjectsCatchallCommandKind::ProjectSave,
            parts.first().copied(),
            None,
        ));
    }
    Err(action_not_found())
}

async fn dispatch_write(
    state: &ProjectsCatchallState,
    headers: &HeaderMap,
    slug: &str,
    path: Option<String>,
    request: Request,
) -> Result<Value, BusinessError> {
    let target = target(state, headers, slug, action_not_found)?;
    check_write_origin(target, headers)?;
    let key = command_key(headers)?;
    let input = write_input(request).await?;
    let parts = segments(path.as_deref());
    let (kind, project_id, record_id) = write_kind(&parts)?;
    target
        .backend
        .command(ProjectsCatchallCommandRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers,
            kind,
            project_id,
            record_id,
            key: &key,
            input: &input,
        })
        .await
}

async fn write_bare(
    State(state): State<Arc<ProjectsCatchallState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    match dispatch_write(&state, &headers, &slug, None, request).await {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

async fn write_path(
    State(state): State<Arc<ProjectsCatchallState>>,
    Path((slug, path)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    match dispatch_write(&state, &headers, &slug, Some(path), request).await {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::body::{Body, to_bytes};
    use std::sync::Mutex;

    #[derive(Default)]
    struct Fake {
        reads: Mutex<Vec<String>>,
        commands: Mutex<Vec<String>>,
    }

    fn label(kind: ProjectsCatchallReadKind<'_>) -> String {
        match kind {
            ProjectsCatchallReadKind::List => "list".into(),
            ProjectsCatchallReadKind::Detail(id) => format!("detail:{id}"),
            ProjectsCatchallReadKind::Milestones(id) => format!("milestones:{id}"),
            ProjectsCatchallReadKind::WorkLogs(id) => format!("work-logs:{id}"),
        }
    }

    impl ProjectsCatchallBackend for Fake {
        fn read<'a>(
            &'a self,
            request: ProjectsCatchallReadRequest<'a>,
        ) -> ProjectsCatchallFuture<'a, Value> {
            self.reads.lock().unwrap().push(label(request.kind));
            Box::pin(async move { Ok(json!({"kind": label(request.kind)})) })
        }

        fn command<'a>(
            &'a self,
            request: ProjectsCatchallCommandRequest<'a>,
        ) -> ProjectsCatchallFuture<'a, Value> {
            self.commands.lock().unwrap().push(format!(
                "{:?}:{}:{}:{}",
                request.kind,
                request.project_id.unwrap_or("-"),
                request.record_id.unwrap_or("-"),
                request.key
            ));
            Box::pin(async move {
                Ok(json!({"id": request.record_id.unwrap_or("project-1"), "version": 2}))
            })
        }
    }

    fn state() -> (Arc<Fake>, Arc<ProjectsCatchallState>) {
        let fake = Arc::new(Fake::default());
        let target = ProjectsCatchallTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.jesadakorn.com".into(),
            backend: fake.clone() as Arc<dyn ProjectsCatchallBackend>,
        };
        let mut targets = BTreeMap::new();
        targets.insert((target.host.clone(), target.holding_slug.clone()), target);
        (fake, Arc::new(ProjectsCatchallState { targets }))
    }

    fn request(method: &str, uri: &str, headers: &[(&str, &str)], body: &'static str) -> Request {
        let mut builder = Request::builder().method(method).uri(uri);
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    async fn payload(response: Response) -> (StatusCode, Value) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    const HOST: [(&str, &str); 1] = [("host", "acme.jesadakorn.com")];
    const WRITE: [(&str, &str); 4] = [
        ("host", "acme.jesadakorn.com"),
        ("origin", "https://acme.jesadakorn.com"),
        ("idempotency-key", "key-1"),
        ("content-type", "application/json"),
    ];

    #[tokio::test]
    async fn get_dispatch_matches_ts_branches() {
        let (fake, state) = state();
        let base = "/api/v1/holdings/acme/projects";
        for (suffix, expected) in [
            ("", "list"),
            ("/project-1", "detail:project-1"),
            ("/project-1/milestones", "milestones:project-1"),
            ("/project-1/milestones/extra", "milestones:project-1"),
            ("/project-1/work-logs", "work-logs:project-1"),
            ("/project-1/work-logs/extra", "work-logs:project-1"),
            ("/project-1/anything", "detail:project-1"),
            ("/project-1/graph", "detail:project-1"),
            ("/milestones", "detail:milestones"),
        ] {
            let response = read_path(
                State(state.clone()),
                Path(("acme".into(), suffix.trim_start_matches('/').to_owned())),
                request("GET", &format!("{base}{suffix}"), &HOST, ""),
            )
            .await;
            let (status, value) = payload(response).await;
            assert_eq!(status, StatusCode::OK, "{suffix}");
            assert_eq!(value["data"]["kind"], expected, "{suffix}");
        }
        let response = read_bare(
            State(state.clone()),
            Path("acme".into()),
            request("GET", base, &HOST, ""),
        )
        .await;
        let (status, value) = payload(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["kind"], "list");
        assert_eq!(
            fake.reads.lock().unwrap().as_slice(),
            [
                "list",
                "detail:project-1",
                "milestones:project-1",
                "milestones:project-1",
                "work-logs:project-1",
                "work-logs:project-1",
                "detail:project-1",
                "detail:project-1",
                "detail:milestones",
                "list",
            ]
        );
    }

    #[tokio::test]
    async fn post_dispatch_matches_ts_branches() {
        let (fake, state) = state();
        let base = "/api/v1/holdings/acme/projects";
        for (suffix, expected) in [
            ("", "ProjectSave:-:-:key-1"),
            ("/project-1", "ProjectSave:project-1:-:key-1"),
            ("/project-1/milestones", "MilestoneSave:project-1:-:key-1"),
            (
                "/project-1/milestones/milestone-1",
                "MilestoneSave:project-1:milestone-1:key-1",
            ),
            (
                "/project-1/milestones/milestone-1/transition",
                "MilestoneTransition:project-1:milestone-1:key-1",
            ),
            (
                "/project-1/milestones/milestone-1/transition/extra",
                "MilestoneTransition:project-1:milestone-1:key-1",
            ),
            ("/project-1/work-logs", "WorkLogSave:project-1:-:key-1"),
            (
                "/project-1/work-logs/log-1",
                "WorkLogSave:project-1:-:key-1",
            ),
            (
                "/project-1/work-logs/log-1/review",
                "WorkLogReview:project-1:log-1:key-1",
            ),
            (
                "/project-1/work-logs/log-1/review/extra",
                "WorkLogReview:project-1:log-1:key-1",
            ),
        ] {
            let response = write_path(
                State(state.clone()),
                Path(("acme".into(), suffix.trim_start_matches('/').to_owned())),
                request("POST", &format!("{base}{suffix}"), &WRITE, "{}"),
            )
            .await;
            let (status, value) = payload(response).await;
            assert_eq!(status, StatusCode::OK, "{suffix}: {value}");
            assert_eq!(
                fake.commands.lock().unwrap().last().unwrap(),
                expected,
                "{suffix}"
            );
        }
        let response = write_bare(
            State(state.clone()),
            Path("acme".into()),
            request("POST", base, &WRITE, "{}"),
        )
        .await;
        let (status, _) = payload(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            fake.commands.lock().unwrap().last().unwrap(),
            "ProjectSave:-:-:key-1"
        );
    }

    #[tokio::test]
    async fn post_unknown_subpaths_are_the_ts_action_404() {
        let (_, state) = state();
        for suffix in [
            "project-1/bogus",
            "project-1/milestones/milestone-1/bogus",
            "project-1/work-logs/log-1/bogus",
            "project-1/graph",
        ] {
            let response = write_path(
                State(state.clone()),
                Path(("acme".into(), suffix.to_owned())),
                request("POST", "/api/v1/holdings/acme/projects/x", &WRITE, "{}"),
            )
            .await;
            let (status, value) = payload(response).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{suffix}: {value}");
            assert_eq!(value["error"]["code"], "NOT_FOUND");
            assert_eq!(value["error"]["message"], "Staff action not found.");
        }
    }

    #[tokio::test]
    async fn post_origin_key_and_body_checks_precede_dispatch() {
        let (fake, state) = state();
        // Bad origin -> 403, even for an unknown subpath.
        let mut headers = WRITE.to_vec();
        headers[1] = ("origin", "https://evil.example.test");
        let response = write_path(
            State(state.clone()),
            Path(("acme".into(), "project-1/bogus".into())),
            request("POST", "/api/v1/holdings/acme/projects/x", &headers, "{}"),
        )
        .await;
        let (status, value) = payload(response).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(value["error"]["code"], "ORIGIN_FORBIDDEN");

        // Missing key -> COMMAND_KEY_REQUIRED, before body parsing.
        let headers = [
            ("host", "acme.jesadakorn.com"),
            ("origin", "https://acme.jesadakorn.com"),
        ];
        let response = write_path(
            State(state.clone()),
            Path(("acme".into(), "project-1".into())),
            request(
                "POST",
                "/api/v1/holdings/acme/projects/x",
                &headers,
                "not json",
            ),
        )
        .await;
        let (status, value) = payload(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "COMMAND_KEY_REQUIRED");

        // Invalid JSON -> INVALID_JSON, before the action 404.
        let response = write_path(
            State(state.clone()),
            Path(("acme".into(), "project-1/bogus".into())),
            request(
                "POST",
                "/api/v1/holdings/acme/projects/x",
                &WRITE,
                "not json",
            ),
        )
        .await;
        let (status, value) = payload(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "INVALID_JSON");
        assert!(fake.commands.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn missing_origin_passes_like_ts_and_unknown_targets_404() {
        let (_, state) = state();
        let headers = [
            ("host", "acme.jesadakorn.com"),
            ("idempotency-key", "key-1"),
        ];
        let response = write_bare(
            State(state.clone()),
            Path("acme".into()),
            request("POST", "/api/v1/holdings/acme/projects", &headers, "{}"),
        )
        .await;
        let (status, _) = payload(response).await;
        assert_eq!(status, StatusCode::OK);

        let response = read_bare(
            State(state.clone()),
            Path("missing".into()),
            request("GET", "/api/v1/holdings/missing/projects", &HOST, ""),
        )
        .await;
        let (status, value) = payload(response).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(value["error"]["message"], "Staff resource not found.");

        let response = write_bare(
            State(state),
            Path("missing".into()),
            request("POST", "/api/v1/holdings/missing/projects", &WRITE, "{}"),
        )
        .await;
        let (status, value) = payload(response).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(value["error"]["message"], "Staff action not found.");
    }

    #[test]
    fn router_configuration_requires_distinct_exact_targets() {
        let backend = Arc::new(Fake::default()) as Arc<dyn ProjectsCatchallBackend>;
        let target = || ProjectsCatchallTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.jesadakorn.com".into(),
            backend: backend.clone(),
        };
        assert!(projects_catchall_router(vec![target()]).is_ok());
        assert_eq!(
            projects_catchall_router(vec![target(), target()])
                .err()
                .unwrap()
                .code,
            "PROJECTS_CONFIGURATION_INVALID"
        );
        assert!(
            projects_catchall_router(vec![ProjectsCatchallTarget {
                origin: "http://acme.jesadakorn.com".into(),
                ..target()
            }])
            .is_err()
        );
    }

    #[test]
    fn segments_drop_empty_parts() {
        assert_eq!(segments(None), Vec::<&str>::new());
        assert_eq!(segments(Some("a/b")), ["a", "b"]);
        assert_eq!(segments(Some("a/")), ["a"]);
        assert_eq!(segments(Some("a//b")), ["a", "b"]);
    }
}
