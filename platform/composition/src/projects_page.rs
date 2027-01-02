use crate::private_development_api::{
    LocalWebBundleFormsState, local_web_bundle_page_serve, local_web_bundle_registered_host_entry,
};
use axum::{
    Router,
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Json, Response},
    routing::get,
};
use erpx_identity_access_server::public::account_inbound_http::unique_request_header;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use erpx_projects_server::public::project_read_http::{
    ProjectReadHttpBackend, ProjectReadHttpRequest,
};
use std::{collections::BTreeMap, future::Future, path::PathBuf, pin::Pin, sync::Arc};

pub type ProjectsPageAuthorityFuture<'a> =
    Pin<Box<dyn Future<Output = Result<(), BusinessError>> + Send + 'a>>;

pub trait ProjectsPageAuthority: Send + Sync {
    fn authorize<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        project_id: &'a str,
        headers: &'a HeaderMap,
    ) -> ProjectsPageAuthorityFuture<'a>;

    fn authorize_page<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> ProjectsPageAuthorityFuture<'a>;
}

pub struct ProjectReadPageAuthority(pub Arc<crate::project_read::ProjectReadBackend>);

impl ProjectsPageAuthority for ProjectReadPageAuthority {
    fn authorize<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        project_id: &'a str,
        headers: &'a HeaderMap,
    ) -> ProjectsPageAuthorityFuture<'a> {
        Box::pin(async move {
            self.0
                .read_project(ProjectReadHttpRequest {
                    host,
                    holding_slug,
                    company: "",
                    user: "",
                    project_id: Some(project_id),
                    headers,
                })
                .await?;
            Ok(())
        })
    }

    fn authorize_page<'a>(
        &'a self,
        host: &'a str,
        _holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> ProjectsPageAuthorityFuture<'a> {
        Box::pin(async move { self.0.authorize_page_read(host, headers).await })
    }
}

pub struct ProjectsPageTarget {
    pub host: String,
    pub holding_slug: String,
    pub company: CompanyId,
    pub authority: Arc<dyn ProjectsPageAuthority>,
}

struct ProjectsPageState {
    targets: BTreeMap<(String, String, String), Arc<dyn ProjectsPageAuthority>>,
    bundle: LocalWebBundleFormsState,
}

struct PageRef {
    holding_slug: String,
    branch_slug: Option<String>,
    department_slug: Option<String>,
    project_id: Option<String>,
}

fn page_valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

fn decoded_page_slug(segment: &str) -> Option<String> {
    let slug = page_pct_decode(segment)?;
    page_valid_slug(&slug).then_some(slug)
}

fn page_pct_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let pair = value.get(index + 1..index + 3)?;
            out.push(u8::from_str_radix(pair, 16).ok()?);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn project_id_ok(id: &str) -> bool {
    id.trim() == id
        && !id.is_empty()
        && id != "."
        && id != ".."
        && id.chars().count() <= 180
        && !id.contains('/')
        && !id.contains('\\')
        && !id
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
}

fn worker_id_ok(id: &str) -> bool {
    !id.is_empty()
        && id != "."
        && id != ".."
        && id.len() <= 180
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

fn record_section(segment: &str) -> Option<&'static str> {
    match segment {
        "overview" => Some("overview"),
        "tasks" => Some("tasks"),
        "structure" => Some("structure"),
        "actuals" => Some("actuals"),
        "handoff" => Some("handoff"),
        "documents" => Some("documents"),
        _ => None,
    }
}

fn typed_section(segment: &str) -> bool {
    matches!(segment, "wbs" | "milestones" | "members" | "graph")
}

fn query_section_value(value: &str) -> Option<&'static str> {
    match value {
        "wbs" => Some("structure"),
        _ => record_section(value),
    }
}

fn view_query(query: Option<&str>) -> Result<Option<&'static str>, ()> {
    let Some(query) = query else {
        return Ok(None);
    };
    let mut view = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        if page_pct_decode(key).ok_or(())? != "view" {
            continue;
        }
        if view.is_some() {
            return Err(());
        }
        let value = page_pct_decode(value).ok_or(())?;
        if value.is_empty() {
            return Err(());
        }
        view = Some(record_section(&value).ok_or(())?);
    }
    Ok(view)
}

fn section_query(query: Option<&str>) -> Result<Option<&'static str>, ()> {
    let Some(query) = query else {
        return Ok(None);
    };
    let mut section = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        if page_pct_decode(key).ok_or(())? != "recordSection" {
            continue;
        }
        if section.is_some() {
            return Err(());
        }
        let value = page_pct_decode(value).ok_or(())?;
        if value.is_empty() {
            return Err(());
        }
        section = Some(query_section_value(&value).ok_or(())?);
    }
    Ok(section)
}

fn worker_query(query: Option<&str>) -> Result<(Option<String>, Option<String>), ()> {
    let Some(query) = query else {
        return Ok((None, None));
    };
    let mut account = None;
    let mut person = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let key = page_pct_decode(key).ok_or(())?;
        let slot = match key.as_str() {
            "accountId" => &mut account,
            "personId" => &mut person,
            _ => continue,
        };
        if slot.is_some() {
            return Err(());
        }
        let value = page_pct_decode(value).ok_or(())?;
        if !worker_id_ok(&value) {
            return Err(());
        }
        *slot = Some(value);
    }
    Ok((account, person))
}

fn parse_page(path: &str, query: Option<&str>) -> Option<PageRef> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 3 || parts[0] != "" || parts[1] != "holdings" {
        return None;
    }
    let slug = decoded_page_slug(parts[2])?;
    let rest = &parts[3..];
    let (branch_raw, department_raw, tail): (Option<&str>, Option<&str>, &[&str]) = match rest {
        ["projects-routines", tail @ ..] => (None, None, tail),
        ["@record", "projects-routines", tail @ ..] => (None, None, tail),
        ["branches", branch, "projects-routines", tail @ ..] => (Some(*branch), None, tail),
        ["departments", department, "projects-routines", tail @ ..] => {
            (None, Some(*department), tail)
        }
        [
            "branches",
            branch,
            "departments",
            department,
            "projects-routines",
            tail @ ..,
        ] => (Some(*branch), Some(*department), tail),
        [
            "branches",
            branch,
            "@record",
            "projects-routines",
            tail @ ..,
        ] => (Some(*branch), None, tail),
        [
            "departments",
            department,
            "@record",
            "projects-routines",
            tail @ ..,
        ] => (None, Some(*department), tail),
        [
            "branches",
            branch,
            "departments",
            department,
            "@record",
            "projects-routines",
            tail @ ..,
        ] => (Some(*branch), Some(*department), tail),
        _ => return None,
    };
    let branch_slug = match branch_raw {
        Some(branch) => Some(decoded_page_slug(branch)?),
        None => None,
    };
    let department_slug = match department_raw {
        Some(department) => Some(decoded_page_slug(department)?),
        None => None,
    };
    let page = PageRef {
        holding_slug: slug,
        branch_slug,
        department_slug,
        project_id: None,
    };
    if tail.is_empty() || (tail.len() == 1 && tail[0] == "projects") {
        return Some(page);
    }
    if tail[0] != "projects" {
        return None;
    }
    match &tail[1..] {
        ["settings"] => {
            worker_query(query).ok()?;
            Some(page)
        }
        ["settings", "workers"] => {
            worker_query(query).ok()?;
            Some(page)
        }
        ["settings", "workers", person_raw] => {
            let path_person = page_pct_decode(person_raw)?;
            if !worker_id_ok(&path_person) {
                return None;
            }
            let (_, query_person) = worker_query(query).ok()?;
            if query_person
                .as_ref()
                .is_some_and(|found| found != &path_person)
            {
                return None;
            }
            Some(page)
        }
        [id_raw] => {
            let id = page_pct_decode(id_raw)?;
            if !project_id_ok(&id) {
                return None;
            }
            let query_section = section_query(query).ok()?;
            let query_view = view_query(query).ok()?;
            if let (Some(section), Some(view)) = (query_section, query_view) {
                if section != view {
                    return None;
                }
            }
            Some(PageRef {
                project_id: Some(id),
                ..page
            })
        }
        [id_raw, segment_raw] => {
            if *id_raw == "settings" {
                return None;
            }
            let id = page_pct_decode(id_raw)?;
            if !project_id_ok(&id) {
                return None;
            }
            let segment = page_pct_decode(segment_raw)?;
            if let Some(section) = record_section(&segment) {
                let query_section = section_query(query).ok()?;
                let query_view = view_query(query).ok()?;
                if query_section.is_none_or(|found| found == section)
                    && query_view.is_none_or(|found| found == section)
                {
                    return Some(PageRef {
                        project_id: Some(id.clone()),
                        ..page
                    });
                }
                return None;
            }
            let query_section = section_query(query).ok()?;
            if typed_section(&segment)
                && view_query(query).ok()? == None
                && (query_section.is_none()
                    || (segment == "wbs" && query_section == Some("structure")))
            {
                return Some(PageRef {
                    project_id: Some(id),
                    ..page
                });
            }
            None
        }
        [id_raw, first, second] => {
            if *id_raw == "settings" {
                return None;
            }
            let id = page_pct_decode(id_raw)?;
            if !project_id_ok(&id) {
                return None;
            }
            if page_pct_decode(first).as_deref() == Some("tasks")
                && page_pct_decode(second).as_deref() == Some("new")
                && section_query(query).ok()? == None
                && view_query(query).ok()? == None
            {
                return Some(page);
            }
            None
        }
        _ => None,
    }
}

fn page_authority(
    state: &ProjectsPageState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<Option<(String, Arc<dyn ProjectsPageAuthority>)>, BusinessError> {
    if !local_web_bundle_registered_host_entry(&state.bundle.hosts, headers, slug) {
        return Ok(None);
    }
    let mut hosts = headers.get_all(header::HOST).iter();
    let Some(host) = hosts.next() else {
        return Ok(None);
    };
    if hosts.next().is_some() {
        return Ok(None);
    }
    let Some(presented) = host.to_str().ok() else {
        return Ok(None);
    };
    let requested = unique_request_header(headers, "x-erpx-context-company")?;
    if let Some(company) = requested {
        let key = (presented.to_owned(), slug.to_owned(), company.to_owned());
        if let Some(authority) = state.targets.get(&key) {
            return Ok(Some((presented.to_owned(), authority.clone())));
        }
    }
    let mut candidates = state
        .targets
        .iter()
        .filter(|((h, s, _), _)| h.as_str() == presented && s.as_str() == slug)
        .map(|(_, authority)| authority.clone());
    let Some(authority) = candidates.next() else {
        return Ok(None);
    };
    if candidates.next().is_some() {
        let (code, message) = if requested.is_some() {
            (
                "WORK_CONTEXT_CHANGED",
                "Your work role changed. Reload and review before submitting.",
            )
        } else {
            (
                "WORK_COMPANY_REQUIRED",
                "Select the Company before reading this Holding workspace.",
            )
        };
        return Err(BusinessError::new(FailureKind::Conflict, code, message));
    }
    Ok(Some((presented.to_owned(), authority)))
}

fn page_headers(response: &mut Response) {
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

fn page_not_found() -> Response {
    (StatusCode::NOT_FOUND, "Not Found").into_response()
}

fn page_error_status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn page_error(error: BusinessError) -> Response {
    let mut response = (
        page_error_status(error.kind),
        Json(serde_json::json!({"error": {"code": error.code, "message": error.message}})),
    )
        .into_response();
    page_headers(&mut response);
    response
}

async fn projects_page(
    State(state): State<Arc<ProjectsPageState>>,
    uri: axum::http::Uri,
    headers: HeaderMap,
) -> Response {
    let Some(page) = parse_page(uri.path(), uri.query()) else {
        return page_not_found();
    };
    let (host, authority) = match page_authority(&state, &headers, &page.holding_slug) {
        Ok(Some(authority)) => authority,
        Ok(None) => return page_not_found(),
        Err(error) => return page_error(error),
    };
    let authorized = match &page.project_id {
        Some(project_id) => {
            authority
                .authorize(&host, &page.holding_slug, project_id, &headers)
                .await
        }
        None => {
            authority
                .authorize_page(&host, &page.holding_slug, &headers)
                .await
        }
    };
    if let Err(error) = authorized {
        return page_error(error);
    }
    local_web_bundle_page_serve(
        &state.bundle,
        &headers,
        &page.holding_slug,
        page.branch_slug.as_deref(),
        page.department_slug.as_deref(),
        true,
    )
    .await
}

pub fn projects_page_router(
    targets: Vec<ProjectsPageTarget>,
    dir: PathBuf,
) -> Result<Router, &'static str> {
    let hosts: Vec<(String, String)> = targets
        .iter()
        .map(|target| (target.host.clone(), target.holding_slug.clone()))
        .collect();
    let mut configured: BTreeMap<(String, String, String), Arc<dyn ProjectsPageAuthority>> =
        BTreeMap::new();
    for target in targets {
        let company = target.company.as_str().to_owned();
        if target.host.is_empty()
            || !page_valid_slug(&target.holding_slug)
            || configured
                .insert(
                    (target.host, target.holding_slug, company),
                    target.authority,
                )
                .is_some()
        {
            return Err("PRIVATE_API_PROJECTS_PAGES_INVALID");
        }
    }
    if configured.is_empty() {
        return Err("PRIVATE_API_PROJECTS_PAGES_INVALID");
    }
    Ok(Router::new()
        .route("/holdings/{holding_slug}/projects-routines", get(projects_page))
        .route(
            "/holdings/{holding_slug}/projects-routines/{s1}",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/projects-routines/{s1}/{s2}",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/projects-routines/{s1}/{s2}/{s3}",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/projects-routines/{s1}/{s2}/{s3}/{s4}",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/@record/projects-routines",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/@record/projects-routines/{s1}",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/@record/projects-routines/{s1}/{s2}",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/@record/projects-routines/{s1}/{s2}/{s3}",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/@record/projects-routines/{s1}/{s2}/{s3}/{s4}",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/branches/{branch_slug}/projects-routines",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/branches/{branch_slug}/projects-routines/{s1}",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/branches/{branch_slug}/projects-routines/{s1}/{s2}",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/branches/{branch_slug}/projects-routines/{s1}/{s2}/{s3}",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/branches/{branch_slug}/projects-routines/{s1}/{s2}/{s3}/{s4}",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/departments/{department_slug}/projects-routines",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/departments/{department_slug}/projects-routines/{s1}",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/departments/{department_slug}/projects-routines/{s1}/{s2}",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/departments/{department_slug}/projects-routines/{s1}/{s2}/{s3}",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/departments/{department_slug}/projects-routines/{s1}/{s2}/{s3}/{s4}",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/branches/{branch_slug}/departments/{department_slug}/projects-routines",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/branches/{branch_slug}/departments/{department_slug}/projects-routines/{s1}",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/branches/{branch_slug}/departments/{department_slug}/projects-routines/{s1}/{s2}",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/branches/{branch_slug}/departments/{department_slug}/projects-routines/{s1}/{s2}/{s3}",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/branches/{branch_slug}/departments/{department_slug}/projects-routines/{s1}/{s2}/{s3}/{s4}",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/branches/{branch_slug}/@record/projects-routines",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/branches/{branch_slug}/@record/projects-routines/{s1}",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/branches/{branch_slug}/@record/projects-routines/{s1}/{s2}",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/branches/{branch_slug}/@record/projects-routines/{s1}/{s2}/{s3}",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/branches/{branch_slug}/@record/projects-routines/{s1}/{s2}/{s3}/{s4}",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/departments/{department_slug}/@record/projects-routines",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/departments/{department_slug}/@record/projects-routines/{s1}",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/departments/{department_slug}/@record/projects-routines/{s1}/{s2}",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/departments/{department_slug}/@record/projects-routines/{s1}/{s2}/{s3}",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/departments/{department_slug}/@record/projects-routines/{s1}/{s2}/{s3}/{s4}",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/branches/{branch_slug}/departments/{department_slug}/@record/projects-routines",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/branches/{branch_slug}/departments/{department_slug}/@record/projects-routines/{s1}",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/branches/{branch_slug}/departments/{department_slug}/@record/projects-routines/{s1}/{s2}",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/branches/{branch_slug}/departments/{department_slug}/@record/projects-routines/{s1}/{s2}/{s3}",
            get(projects_page),
        )
        .route(
            "/holdings/{holding_slug}/branches/{branch_slug}/departments/{department_slug}/@record/projects-routines/{s1}/{s2}/{s3}/{s4}",
            get(projects_page),
        )
        .with_state(Arc::new(ProjectsPageState {
            targets: configured,
            bundle: LocalWebBundleFormsState { dir, hosts },
        })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;
    use tower::ServiceExt;

    fn test_hosts() -> Vec<(String, String)> {
        [
            ("acme.jesadakorn.com", "acme"),
            ("northstar.jesadakorn.com", "northstar"),
            ("amb.example.test", "acme"),
            ("amb.example.test", "northstar"),
        ]
        .iter()
        .map(|(host, slug)| (host.to_string(), slug.to_string()))
        .collect()
    }

    #[derive(Clone, Copy)]
    enum PageResult {
        Authorized,
        Unauthenticated,
        Forbidden,
    }

    struct StubAuthority {
        result: PageResult,
        record_calls: std::sync::atomic::AtomicUsize,
        page_calls: std::sync::atomic::AtomicUsize,
    }

    impl StubAuthority {
        fn outcome(&self) -> Result<(), BusinessError> {
            match self.result {
                PageResult::Authorized => Ok(()),
                PageResult::Unauthenticated => Err(BusinessError::new(
                    FailureKind::Unauthenticated,
                    "UNAUTHENTICATED",
                    "Sign in required.",
                )),
                PageResult::Forbidden => Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "PROJECT_NOT_FOUND",
                    "Project not found.",
                )),
            }
        }
    }

    impl ProjectsPageAuthority for StubAuthority {
        fn authorize<'a>(
            &'a self,
            _host: &'a str,
            _holding_slug: &'a str,
            _project_id: &'a str,
            _headers: &'a HeaderMap,
        ) -> ProjectsPageAuthorityFuture<'a> {
            self.record_calls
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let result = self.outcome();
            Box::pin(async move { result })
        }

        fn authorize_page<'a>(
            &'a self,
            _host: &'a str,
            _holding_slug: &'a str,
            _headers: &'a HeaderMap,
        ) -> ProjectsPageAuthorityFuture<'a> {
            self.page_calls
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let result = self.outcome();
            Box::pin(async move { result })
        }
    }

    fn target_with(result: PageResult) -> ProjectsPageTarget {
        ProjectsPageTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            company: CompanyId::new("co-acme").unwrap(),
            authority: Arc::new(StubAuthority {
                result,
                record_calls: std::sync::atomic::AtomicUsize::new(0),
                page_calls: std::sync::atomic::AtomicUsize::new(0),
            }),
        }
    }

    fn authorized_targets() -> Vec<ProjectsPageTarget> {
        test_hosts()
            .into_iter()
            .map(|(host, holding_slug)| ProjectsPageTarget {
                host,
                holding_slug,
                company: CompanyId::new("co-acme").unwrap(),
                authority: Arc::new(StubAuthority {
                    result: PageResult::Authorized,
                    record_calls: std::sync::atomic::AtomicUsize::new(0),
                    page_calls: std::sync::atomic::AtomicUsize::new(0),
                }),
            })
            .collect()
    }

    fn test_dir() -> PathBuf {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "erpx-projects-page-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("dom")).unwrap();
        std::fs::write(root.join("dom").join("index.html"), "dom index").unwrap();
        root.join("dom")
    }

    async fn get_with_hosts(
        router: &Router,
        uri: &str,
        hosts: &[&str],
    ) -> (StatusCode, String, String) {
        let mut builder = axum::http::Request::builder().uri(uri);
        for host in hosts {
            builder = builder.header("host", *host);
        }
        let response = router
            .clone()
            .oneshot(builder.body(axum::body::Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let content_type = response
            .headers()
            .get(axum::http::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (
            status,
            content_type,
            String::from_utf8_lossy(&bytes).into_owned(),
        )
    }

    async fn get_with_company(
        router: &Router,
        uri: &str,
        host: &str,
        company: Option<&str>,
    ) -> (StatusCode, String, String) {
        let mut builder = axum::http::Request::builder().uri(uri).header("host", host);
        if let Some(company) = company {
            builder = builder.header("x-erpx-context-company", company);
        }
        let response = router
            .clone()
            .oneshot(builder.body(axum::body::Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let content_type = response
            .headers()
            .get(axum::http::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (
            status,
            content_type,
            String::from_utf8_lossy(&bytes).into_owned(),
        )
    }

    fn counting_stub() -> Arc<StubAuthority> {
        Arc::new(StubAuthority {
            result: PageResult::Authorized,
            record_calls: std::sync::atomic::AtomicUsize::new(0),
            page_calls: std::sync::atomic::AtomicUsize::new(0),
        })
    }

    fn stub_calls(stub: &StubAuthority) -> (usize, usize) {
        (
            stub.record_calls.load(std::sync::atomic::Ordering::SeqCst),
            stub.page_calls.load(std::sync::atomic::Ordering::SeqCst),
        )
    }

    #[test]
    fn projects_page_validators_match_foundation_grammar() {
        assert!(project_id_ok("p1"));
        assert!(project_id_ok("project-1_2.3:4"));
        assert!(project_id_ok(&"a".repeat(180)));
        assert!(!project_id_ok(""));
        assert!(!project_id_ok("."));
        assert!(!project_id_ok(".."));
        assert!(!project_id_ok(" p1"));
        assert!(!project_id_ok("p1 "));
        assert!(!project_id_ok("p 1"));
        assert!(!project_id_ok("p/1"));
        assert!(!project_id_ok("p\\1"));
        assert!(!project_id_ok(&"a".repeat(181)));
        assert!(worker_id_ok("person-9"));
        assert!(worker_id_ok("person.1:2_3"));
        assert!(!worker_id_ok(""));
        assert!(!worker_id_ok(".."));
        assert!(!worker_id_ok("person 9"));
        assert!(!worker_id_ok("person/9"));
        assert!(!worker_id_ok(&"a".repeat(181)));
        assert_eq!(record_section("overview"), Some("overview"));
        assert_eq!(record_section("documents"), Some("documents"));
        assert_eq!(record_section("history"), None);
        assert!(typed_section("wbs"));
        assert!(!typed_section("tasks"));
    }

    #[test]
    fn projects_page_parser_matches_foundation_entry_grammar() {
        let accepted = [
            "/holdings/acme/projects-routines",
            "/holdings/acme/projects-routines/projects",
            "/holdings/acme/projects-routines/projects/p1",
            "/holdings/acme/projects-routines/projects/p1/tasks",
            "/holdings/acme/projects-routines/projects/p1/documents?recordSection=documents",
            "/holdings/acme/projects-routines/projects/p1?recordSection=actuals",
            "/holdings/acme/projects-routines/projects/p1/wbs",
            "/holdings/acme/projects-routines/projects/p1/milestones",
            "/holdings/acme/projects-routines/projects/p1/members",
            "/holdings/acme/projects-routines/projects/p1/graph",
            "/holdings/%61cme/projects-routines/projects/p1/wbs",
            "/holdings/%61cme/projects-routines/projects/p1/%77bs",
            "/holdings/acme/branches/%62kk/departments/%6fps/projects-routines/projects/p1/wbs",
            "/holdings/acme/projects-routines/projects/p1/wbs?recordSection=wbs",
            "/holdings/acme/projects-routines/projects/p1/wbs?recordSection=structure",
            "/holdings/acme/projects-routines/projects/p1/wbs?recordSection=%77bs",
            "/holdings/acme/@record/projects-routines/projects/p1/wbs?recordSection=wbs",
            "/holdings/acme/projects-routines/projects/p1?recordSection=wbs",
            "/holdings/acme/projects-routines/projects/p1?recordSection=wbs&view=structure",
            "/holdings/acme/projects-routines/projects/p1/tasks/new?dueDate=2026-01-01",
            "/holdings/acme/projects-routines/projects/settings",
            "/holdings/acme/projects-routines/projects/settings/workers",
            "/holdings/acme/projects-routines/projects/settings/workers/person-9?personId=person-9&accountId=a1",
            "/holdings/acme/projects-routines/projects/settings?accountId=a1&personId=p1",
            "/holdings/acme/@record/projects-routines/projects/p1/overview",
            "/holdings/acme/branches/bkk/projects-routines/projects/p1",
            "/holdings/acme/departments/ops/projects-routines/projects",
            "/holdings/acme/branches/bkk/departments/ops/projects-routines/projects/p1/graph",
            "/holdings/acme/branches/bkk/@record/projects-routines/projects/p1/tasks",
            "/holdings/acme/departments/ops/@record/projects-routines/projects/p1/wbs",
            "/holdings/acme/branches/bkk/departments/ops/@record/projects-routines/projects/settings/workers",
        ];
        for uri in accepted {
            let (path, query) = match uri.split_once('?') {
                Some((path, query)) => (path, Some(query)),
                None => (uri, None),
            };
            assert!(parse_page(path, query).is_some(), "{uri}");
        }
        let refused = [
            "/holdings/acme/projects-routines/",
            "/holdings/acme/projects-routines/projects/p1/",
            "/holdings/acme/projects-routines/projects/p1/history",
            "/holdings/acme/projects-routines/projects/p1/wbs?recordSection=tasks",
            "/holdings/acme/projects-routines/projects/p1/tasks?recordSection=overview",
            "/holdings/acme/projects-routines/projects/p1/tasks/new?recordSection=tasks",
            "/holdings/acme/projects-routines/projects/p1?recordSection=bogus",
            "/holdings/acme/projects-routines/projects/p1?recordSection=tasks&recordSection=tasks",
            "/holdings/acme/projects-routines/projects/settings/overview",
            "/holdings/acme/projects-routines/projects/settings/bogus",
            "/holdings/acme/projects-routines/projects/settings/workers/person-9?personId=other-1",
            "/holdings/acme/projects-routines/projects/settings/workers?personId=p1&personId=p2",
            "/holdings/acme/projects-routines/projects/settings/workers?accountId=",
            "/holdings/acme/projects-routines/tasks/t1",
            "/holdings/acme/projects-routines/projects/%2e%2e",
            "/holdings/acme/projects-routines/projects/p1/extra/deep",
            "/holdings/acme/branches/BKK/projects-routines/projects/p1",
            "/holdings/%2561cme/projects-routines/projects/p1/wbs",
            "/holdings/acme/branches/BKK/projects-routines/projects/p1/wbs",
            "/holdings/acme/branches/ma%2Fy/projects-routines/projects/p1/wbs",
            "/holdings/acme/projects-routines/projects/p1/wbs?recordSection=bogus",
            "/holdings/acme/projects-routines/projects/p1/wbs?recordSection=",
            "/holdings/acme/projects-routines/projects/p1/wbs?recordSection=%zz",
            "/holdings/acme/projects-routines/projects/p1/wbs?recordSection=wbs&recordSection=wbs",
            "/holdings/acme/projects-routines/projects/p1/wbs?view=tasks",
            "/holdings/acme/projects-routines/projects/p1/wbs?view=structure",
            "/holdings/acme/projects-routines/projects/p1/wbs?view=bogus",
            "/holdings/acme/projects-routines/projects/p1?view=wbs",
            "/holdings/acme/projects-routines/projects/p1?recordSection=wbs&view=tasks",
            "/holdings/acme/projects-routines/projects/p1/milestones?recordSection=structure",
            "/holdings/acme/projects-routines/other",
        ];
        for uri in refused {
            let (path, query) = match uri.split_once('?') {
                Some((path, query)) => (path, Some(query)),
                None => (uri, None),
            };
            assert!(parse_page(path, query).is_none(), "{uri}");
        }
        let long_id = format!("project-{}", "a".repeat(172));
        for uri in [
            format!("/holdings/acme/projects-routines/projects/{long_id}"),
            format!("/holdings/acme/projects-routines/projects/{long_id}/wbs"),
            format!("/holdings/%61cme/projects-routines/projects/{long_id}/%77bs"),
        ] {
            let (path, query) = match uri.split_once('?') {
                Some((path, query)) => (path, Some(query)),
                None => (uri.as_str(), None),
            };
            assert!(parse_page(path, query).is_some(), "{uri}");
        }
        let overlong = format!(
            "/holdings/acme/projects-routines/projects/{}",
            "a".repeat(181)
        );
        assert!(parse_page(&overlong, None).is_none());
        let overlong_wbs = format!(
            "/holdings/acme/projects-routines/projects/{}/wbs",
            "a".repeat(181)
        );
        assert!(parse_page(&overlong_wbs, None).is_none());
    }

    #[test]
    fn projects_page_parser_records_project_id_only_for_record_tails() {
        let record = parse_page(
            "/holdings/acme/@record/projects-routines/projects/p1/tasks",
            None,
        )
        .expect("record");
        assert_eq!(record.project_id.as_deref(), Some("p1"));
        let typed =
            parse_page("/holdings/acme/projects-routines/projects/p1/wbs", None).expect("typed");
        assert_eq!(typed.project_id.as_deref(), Some("p1"));
        let typed_query = parse_page(
            "/holdings/acme/projects-routines/projects/p1/wbs",
            Some("recordSection=wbs"),
        )
        .expect("typed wbs query");
        assert_eq!(typed_query.project_id.as_deref(), Some("p1"));
        let task_new = parse_page(
            "/holdings/acme/projects-routines/projects/p1/tasks/new",
            None,
        )
        .expect("task new");
        assert_eq!(task_new.project_id, None);
        let list = parse_page("/holdings/acme/projects-routines/projects", None).expect("list");
        assert_eq!(list.project_id, None);
    }

    #[test]
    fn projects_pages_reject_empty_duplicate_and_invalid_targets() {
        let dir = test_dir();
        assert_eq!(
            projects_page_router(vec![], dir.clone())
                .map(|_| ())
                .unwrap_err(),
            "PRIVATE_API_PROJECTS_PAGES_INVALID"
        );
        assert_eq!(
            projects_page_router(
                vec![
                    target_with(PageResult::Authorized),
                    target_with(PageResult::Authorized),
                ],
                dir.clone(),
            )
            .map(|_| ())
            .unwrap_err(),
            "PRIVATE_API_PROJECTS_PAGES_INVALID"
        );
        assert_eq!(
            projects_page_router(
                vec![ProjectsPageTarget {
                    host: String::new(),
                    holding_slug: "acme".into(),
                    company: CompanyId::new("co-acme").unwrap(),
                    authority: Arc::new(StubAuthority {
                        result: PageResult::Authorized,
                        record_calls: std::sync::atomic::AtomicUsize::new(0),
                        page_calls: std::sync::atomic::AtomicUsize::new(0),
                    }),
                }],
                dir.clone(),
            )
            .map(|_| ())
            .unwrap_err(),
            "PRIVATE_API_PROJECTS_PAGES_INVALID"
        );
        assert_eq!(
            projects_page_router(
                vec![ProjectsPageTarget {
                    host: "acme.example.test".into(),
                    holding_slug: "ACME".into(),
                    company: CompanyId::new("co-acme").unwrap(),
                    authority: Arc::new(StubAuthority {
                        result: PageResult::Authorized,
                        record_calls: std::sync::atomic::AtomicUsize::new(0),
                        page_calls: std::sync::atomic::AtomicUsize::new(0),
                    }),
                }],
                dir.clone(),
            )
            .map(|_| ())
            .unwrap_err(),
            "PRIVATE_API_PROJECTS_PAGES_INVALID"
        );
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[tokio::test]
    async fn projects_pages_serve_shell_and_authorized_records_only_on_exact_registered_host() {
        let dir = test_dir();
        let router = projects_page_router(authorized_targets(), dir.clone()).expect("router");
        for uri in [
            "/holdings/acme/projects-routines",
            "/holdings/acme/projects-routines/projects",
            "/holdings/acme/projects-routines/projects/p1",
            "/holdings/acme/projects-routines/projects/p1/tasks",
            "/holdings/acme/projects-routines/projects/p1/wbs",
            "/holdings/acme/projects-routines/projects/p1/tasks/new?dueDate=2026-01-01",
            "/holdings/acme/projects-routines/projects/settings/workers/person-9?personId=person-9",
            "/holdings/acme/@record/projects-routines/projects/p1/overview",
            "/holdings/acme/branches/bkk/departments/ops/projects-routines/projects/p1/graph",
            "/holdings/%61cme/projects-routines/projects/p1/wbs",
            "/holdings/acme/projects-routines/projects/p1/wbs?recordSection=wbs",
        ] {
            let (status, content_type, body) =
                get_with_hosts(&router, uri, &["acme.jesadakorn.com"]).await;
            assert_eq!(status, StatusCode::OK, "{uri}");
            assert!(
                content_type.starts_with("text/html"),
                "{uri} {content_type}"
            );
            assert!(body.contains("dom index"), "{uri} {body}");
        }
        let record = "/holdings/acme/projects-routines/projects/p1";
        let overlong = format!(
            "/holdings/acme/projects-routines/projects/{}",
            "a".repeat(181)
        );
        for (uri, present) in [
            (record.to_owned(), vec![]),
            (record.to_owned(), vec!["northstar.jesadakorn.com"]),
            (record.to_owned(), vec!["unknown.example.test"]),
            (record.to_owned(), vec!["ACME.jesadakorn.com"]),
            (record.to_owned(), vec!["acme.jesadakorn.com:443"]),
            (
                record.to_owned(),
                vec!["acme.jesadakorn.com", "northstar.jesadakorn.com"],
            ),
            (record.to_owned(), vec!["amb.example.test"]),
            (
                "/holdings/northstar/projects-routines/projects/p1".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/other/projects-routines/projects/p1".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/%2561cme/projects-routines/projects/p1/wbs".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/%6fther/projects-routines/projects/p1/wbs".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/projects-routines/projects/p1/wbs?recordSection=tasks".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/projects-routines/".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/projects-routines/projects/p1/history".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/projects-routines/projects/settings/overview".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (
                "/holdings/acme/projects-routines/tasks/t1".to_owned(),
                vec!["acme.jesadakorn.com"],
            ),
            (overlong, vec!["acme.jesadakorn.com"]),
        ] {
            let (status, _, _) = get_with_hosts(&router, &uri, &present).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{uri} {present:?}");
        }
        assert!(projects_page_router(vec![], dir.clone()).is_err());
        let response = router
            .clone()
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri(record)
                    .header("host", "acme.jesadakorn.com")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[tokio::test]
    async fn projects_pages_map_record_authority_failures() {
        let dir = test_dir();
        let denied = projects_page_router(vec![target_with(PageResult::Forbidden)], dir.clone())
            .expect("router");
        let (status, _, body) = get_with_hosts(
            &denied,
            "/holdings/acme/@record/projects-routines/projects/p1",
            &["acme.example.test"],
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(body.contains("PROJECT_NOT_FOUND"), "{body}");
        let (status, _, body) = get_with_hosts(
            &denied,
            "/holdings/acme/projects-routines",
            &["acme.example.test"],
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(body.contains("PROJECT_NOT_FOUND"), "{body}");
        assert!(!body.contains("dom index"), "{body}");
        let unauthenticated =
            projects_page_router(vec![target_with(PageResult::Unauthenticated)], dir.clone())
                .expect("router");
        let (status, _, _) = get_with_hosts(
            &unauthenticated,
            "/holdings/acme/projects-routines/projects/p1",
            &["acme.example.test"],
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[tokio::test]
    async fn projects_pages_require_user_read_for_non_record_pages_only() {
        let dir = test_dir();
        let counting = Arc::new(StubAuthority {
            result: PageResult::Authorized,
            record_calls: std::sync::atomic::AtomicUsize::new(0),
            page_calls: std::sync::atomic::AtomicUsize::new(0),
        });
        let router = projects_page_router(
            vec![ProjectsPageTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                company: CompanyId::new("co-acme").unwrap(),
                authority: counting.clone(),
            }],
            dir.clone(),
        )
        .expect("router");
        let (status, _, body) = get_with_hosts(
            &router,
            "/holdings/acme/projects-routines/projects/p1",
            &["acme.example.test"],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("dom index"), "{body}");
        assert_eq!(
            counting
                .record_calls
                .load(std::sync::atomic::Ordering::SeqCst),
            1
        );
        assert_eq!(
            counting
                .page_calls
                .load(std::sync::atomic::Ordering::SeqCst),
            0
        );
        for uri in [
            "/holdings/acme/projects-routines",
            "/holdings/acme/projects-routines/projects",
            "/holdings/acme/projects-routines/projects/settings/workers",
            "/holdings/acme/projects-routines/projects/p1/tasks/new",
        ] {
            let (status, _, body) = get_with_hosts(&router, uri, &["acme.example.test"]).await;
            assert_eq!(status, StatusCode::OK, "{uri}");
            assert!(body.contains("dom index"), "{uri} {body}");
        }
        assert_eq!(
            counting
                .record_calls
                .load(std::sync::atomic::Ordering::SeqCst),
            1
        );
        assert_eq!(
            counting
                .page_calls
                .load(std::sync::atomic::Ordering::SeqCst),
            4
        );
        let unauthenticated =
            projects_page_router(vec![target_with(PageResult::Unauthenticated)], dir.clone())
                .expect("router");
        for uri in [
            "/holdings/acme/projects-routines",
            "/holdings/acme/projects-routines/projects",
            "/holdings/acme/projects-routines/projects/settings/workers/person-9?personId=person-9",
            "/holdings/acme/projects-routines/projects/p1/tasks/new",
        ] {
            let (status, _, body) =
                get_with_hosts(&unauthenticated, uri, &["acme.example.test"]).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}");
            assert!(!body.contains("dom index"), "{uri} {body}");
        }
        let denied = projects_page_router(vec![target_with(PageResult::Forbidden)], dir.clone())
            .expect("router");
        let (status, _, body) = get_with_hosts(
            &denied,
            "/holdings/acme/projects-routines/projects",
            &["acme.example.test"],
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(!body.contains("dom index"), "{body}");
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[tokio::test]
    async fn projects_pages_select_company_target_for_rendered_and_headerless_loads() {
        let dir = test_dir();
        let first = counting_stub();
        let second = counting_stub();
        let router = projects_page_router(
            vec![
                ProjectsPageTarget {
                    host: "acme.example.test".into(),
                    holding_slug: "acme".into(),
                    company: CompanyId::new("co-one").unwrap(),
                    authority: first.clone(),
                },
                ProjectsPageTarget {
                    host: "acme.example.test".into(),
                    holding_slug: "acme".into(),
                    company: CompanyId::new("co-two").unwrap(),
                    authority: second.clone(),
                },
            ],
            dir.clone(),
        )
        .expect("router");
        let list = "/holdings/acme/projects-routines/projects";
        let record = "/holdings/acme/projects-routines/projects/p1";
        for uri in [list, record] {
            let (status, _, body) = get_with_company(&router, uri, "acme.example.test", None).await;
            assert_eq!(status, StatusCode::CONFLICT, "{uri}");
            assert!(body.contains("WORK_COMPANY_REQUIRED"), "{uri} {body}");
            assert!(!body.contains("dom index"), "{uri} {body}");
        }
        assert_eq!(stub_calls(&first), (0, 0));
        assert_eq!(stub_calls(&second), (0, 0));
        let (status, _, body) =
            get_with_company(&router, list, "acme.example.test", Some("co-two")).await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("dom index"), "{body}");
        assert_eq!(stub_calls(&first), (0, 0));
        assert_eq!(stub_calls(&second), (0, 1));
        let (status, _, _) =
            get_with_company(&router, record, "acme.example.test", Some("co-two")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(stub_calls(&first), (0, 0));
        assert_eq!(stub_calls(&second), (1, 1));
        let (status, _, body) =
            get_with_company(&router, list, "acme.example.test", Some("co-unknown")).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert!(body.contains("WORK_CONTEXT_CHANGED"), "{body}");
        assert!(!body.contains("dom index"), "{body}");
        assert_eq!(stub_calls(&first), (0, 0));
        assert_eq!(stub_calls(&second), (1, 1));
        let (status, _, _) =
            get_with_company(&router, list, "unknown.example.test", Some("co-two")).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(stub_calls(&second), (1, 1));
        let response = router
            .clone()
            .oneshot(
                axum::http::Request::builder()
                    .uri(list)
                    .header("host", "acme.example.test")
                    .header("x-erpx-context-company", "co-one")
                    .header("x-erpx-context-company", "co-two")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(stub_calls(&first), (0, 0));
        assert_eq!(stub_calls(&second), (1, 1));
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[tokio::test]
    async fn projects_pages_headerless_load_uses_the_sole_company_target() {
        let dir = test_dir();
        let sole = counting_stub();
        let router = projects_page_router(
            vec![ProjectsPageTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                company: CompanyId::new("co-one").unwrap(),
                authority: sole.clone(),
            }],
            dir.clone(),
        )
        .expect("router");
        let list = "/holdings/acme/projects-routines/projects";
        let record = "/holdings/acme/projects-routines/projects/p1";
        let (status, _, body) = get_with_company(&router, list, "acme.example.test", None).await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("dom index"), "{body}");
        let (status, _, _) = get_with_company(&router, record, "acme.example.test", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(stub_calls(&sole), (1, 1));
        let (status, _, _) =
            get_with_company(&router, list, "acme.example.test", Some("co-unknown")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(stub_calls(&sole), (1, 2));
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}
