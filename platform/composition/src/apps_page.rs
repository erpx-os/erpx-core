use crate::private_development_api::{
    LocalWebBundleFormsState, local_web_bundle_registered_host_entry, local_web_bundle_serve,
};
use axum::{
    Router,
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Json, Response},
    routing::get,
};
use erpx_operations_server::public::staff_work_http::{
    StaffWorkHttpBackend, StaffWorkHttpReadKind, StaffWorkHttpReadRequest,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{collections::BTreeMap, future::Future, path::PathBuf, pin::Pin, sync::Arc};

pub type AppsStaffTaskPageFuture<'a> =
    Pin<Box<dyn Future<Output = Result<(), BusinessError>> + Send + 'a>>;

pub trait AppsStaffTaskPageAuthority: Send + Sync {
    fn authorize<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> AppsStaffTaskPageFuture<'a>;
}

pub struct StaffTaskPageAuthority(pub Arc<dyn StaffWorkHttpBackend>);

impl AppsStaffTaskPageAuthority for StaffTaskPageAuthority {
    fn authorize<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> AppsStaffTaskPageFuture<'a> {
        Box::pin(async move {
            self.0
                .read(StaffWorkHttpReadRequest {
                    host,
                    holding_slug,
                    headers,
                    kind: StaffWorkHttpReadKind::Workspace { project_id: None },
                })
                .await?;
            Ok(())
        })
    }
}

pub struct AppsStaffTaskPageTarget {
    pub host: String,
    pub holding_slug: String,
    pub authority: Arc<dyn AppsStaffTaskPageAuthority>,
}

struct AppsStaffTaskPageState {
    targets: BTreeMap<(String, String), Arc<dyn AppsStaffTaskPageAuthority>>,
    bundle: LocalWebBundleFormsState,
}

struct PageRef {
    holding_slug: String,
}

fn page_valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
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

fn page_task_id_ok(id: &str) -> bool {
    !id.is_empty()
        && id != "new"
        && id.trim() == id
        && id != "."
        && id != ".."
        && id.chars().count() <= 180
        && !id.contains('/')
        && !id.contains('\\')
        && !id.contains('%')
        && !id.chars().any(|character| character.is_control() || character.is_whitespace())
}

fn list_query_ok(query: Option<&str>) -> bool {
    let Some(query) = query else {
        return true;
    };
    let mut queue_seen = false;
    let mut search_seen = false;
    let mut create_seen = false;
    let mut section_seen = false;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (raw_key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
        let Some(key) = page_pct_decode(&raw_key.replace('+', " ")) else {
            return false;
        };
        let Some(value) = page_pct_decode(&raw_value.replace('+', " ")) else {
            return false;
        };
        match key.as_str() {
            "queue" => {
                if queue_seen
                    || !matches!(
                        value.as_str(),
                        "todo" | "waiting" | "blocked" | "delegated" | "completed" | "all" | "assigned"
                    )
                {
                    return false;
                }
                queue_seen = true;
            }
            "q" => {
                if search_seen || value.chars().any(char::is_control) {
                    return false;
                }
                search_seen = true;
            }
            "new" => {
                if create_seen {
                    return false;
                }
                create_seen = true;
            }
            "recordSection" | "section" => {
                if section_seen || !matches!(value.as_str(), "overview" | "record") {
                    return false;
                }
                section_seen = true;
            }
            _ => return false,
        }
    }
    true
}

fn record_query_ok(query: Option<&str>) -> bool {
    let Some(query) = query else {
        return true;
    };
    let mut seen = false;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (raw_key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
        let Some(key) = page_pct_decode(raw_key) else {
            return false;
        };
        if key != "recordSection" && key != "section" {
            return false;
        }
        if seen {
            return false;
        }
        seen = true;
        let Some(value) = page_pct_decode(raw_value) else {
            return false;
        };
        if value != "overview" && value != "record" {
            return false;
        }
    }
    true
}

fn parse_list_page(path: &str, query: Option<&str>) -> Option<PageRef> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 || parts[0] != "" || parts[1] != "holdings" || parts[3] != "staff-tasks" {
        return None;
    }
    if !(parts.len() == 4 || (parts.len() == 5 && parts[4].is_empty())) {
        return None;
    }
    if !page_valid_slug(parts[2]) || !list_query_ok(query) {
        return None;
    }
    Some(PageRef {
        holding_slug: parts[2].to_owned(),
    })
}

fn parse_record_page(path: &str, query: Option<&str>) -> Option<PageRef> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 6
        || parts[0] != ""
        || parts[1] != "holdings"
        || parts[3] != "projects-routines"
        || parts[4] != "tasks"
    {
        return None;
    }
    if parts.len() > 7 {
        return None;
    }
    if !page_valid_slug(parts[2]) {
        return None;
    }
    let id = page_pct_decode(parts[5])?;
    if !page_task_id_ok(&id) {
        return None;
    }
    if parts.len() == 7 && parts[6] != "overview" {
        return None;
    }
    if !record_query_ok(query) {
        return None;
    }
    Some(PageRef {
        holding_slug: parts[2].to_owned(),
    })
}

fn parse_staff_task_page(path: &str, query: Option<&str>) -> Option<PageRef> {
    parse_record_page(path, query).or_else(|| parse_list_page(path, query))
}

fn page_authority(
    state: &AppsStaffTaskPageState,
    headers: &HeaderMap,
    slug: &str,
) -> Option<(String, Arc<dyn AppsStaffTaskPageAuthority>)> {
    if !local_web_bundle_registered_host_entry(&state.bundle.hosts, headers, slug) {
        return None;
    }
    let mut hosts = headers.get_all(header::HOST).iter();
    let host = hosts.next()?;
    if hosts.next().is_some() {
        return None;
    }
    let presented = host.to_str().ok()?;
    let authority = state.targets.get(&(presented.to_owned(), slug.to_owned()))?;
    Some((presented.to_owned(), authority.clone()))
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

fn page_status(kind: FailureKind) -> StatusCode {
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
        page_status(error.kind),
        Json(serde_json::json!({"error": {"code": error.code, "message": error.message}})),
    )
        .into_response();
    page_headers(&mut response);
    response
}

async fn apps_staff_task_page(
    State(state): State<Arc<AppsStaffTaskPageState>>,
    uri: axum::http::Uri,
    headers: HeaderMap,
) -> Response {
    let Some(page) = parse_staff_task_page(uri.path(), uri.query()) else {
        return page_not_found();
    };
    let Some((host, authority)) = page_authority(&state, &headers, &page.holding_slug) else {
        return page_not_found();
    };
    match authority.authorize(&host, &page.holding_slug, &headers).await {
        Ok(()) => local_web_bundle_serve(&state.bundle.dir, "").await,
        Err(error) => page_error(error),
    }
}

pub fn apps_staff_task_pages_router(
    targets: Vec<AppsStaffTaskPageTarget>,
    dir: PathBuf,
) -> Result<Router, &'static str> {
    let hosts: Vec<(String, String)> = targets
        .iter()
        .map(|target| (target.host.clone(), target.holding_slug.clone()))
        .collect();
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !page_valid_slug(&target.holding_slug)
            || configured
                .insert((target.host, target.holding_slug), target.authority)
                .is_some()
        {
            return Err("PRIVATE_API_APPS_STAFF_TASK_PAGES_INVALID");
        }
    }
    if configured.is_empty() {
        return Err("PRIVATE_API_APPS_STAFF_TASK_PAGES_INVALID");
    }
    Ok(Router::new()
        .route(
            "/holdings/{holding_slug}/staff-tasks",
            get(apps_staff_task_page),
        )
        .route(
            "/holdings/{holding_slug}/staff-tasks/",
            get(apps_staff_task_page),
        )
        .route(
            "/holdings/{holding_slug}/projects-routines/tasks/{task_id}",
            get(apps_staff_task_page),
        )
        .route(
            "/holdings/{holding_slug}/projects-routines/tasks/{task_id}/overview",
            get(apps_staff_task_page),
        )
        .with_state(Arc::new(AppsStaffTaskPageState {
            targets: configured,
            bundle: LocalWebBundleFormsState { dir, hosts },
        })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    #[derive(Clone, Copy)]
    enum PageResult {
        Authorized,
        Unauthenticated,
        Forbidden,
    }

    struct StubAuthority {
        result: PageResult,
    }

    impl AppsStaffTaskPageAuthority for StubAuthority {
        fn authorize<'a>(
            &'a self,
            _host: &'a str,
            _holding_slug: &'a str,
            _headers: &'a HeaderMap,
        ) -> AppsStaffTaskPageFuture<'a> {
            let result = self.result;
            Box::pin(async move {
                match result {
                    PageResult::Authorized => Ok(()),
                    PageResult::Unauthenticated => Err(BusinessError::new(
                        FailureKind::Unauthenticated,
                        "UNAUTHENTICATED",
                        "Sign in required.",
                    )),
                    PageResult::Forbidden => Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "STAFF_WORK_SCOPE_REQUIRED",
                        "Choose the authorized staff workspace.",
                    )),
                }
            })
        }
    }

    fn target_with(result: PageResult) -> AppsStaffTaskPageTarget {
        AppsStaffTaskPageTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            authority: Arc::new(StubAuthority { result }),
        }
    }

    fn page_target(host: &str, slug: &str) -> AppsStaffTaskPageTarget {
        AppsStaffTaskPageTarget {
            host: host.into(),
            holding_slug: slug.into(),
            authority: Arc::new(StubAuthority {
                result: PageResult::Authorized,
            }),
        }
    }

    fn test_dir() -> PathBuf {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "erpx-apps-staff-task-page-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("dom")).unwrap();
        std::fs::write(root.join("dom").join("index.html"), "dom index").unwrap();
        root.join("dom")
    }

    async fn get_page(router: &Router, uri: &str, hosts: &[&str]) -> (StatusCode, String, String) {
        let mut builder = Request::builder().method("GET").uri(uri);
        for host in hosts {
            builder = builder.header("host", *host);
        }
        let response = router
            .clone()
            .oneshot(builder.body(Body::empty()).unwrap())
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

    fn json_body(body: &str) -> serde_json::Value {
        serde_json::from_str(body).unwrap_or(serde_json::Value::Null)
    }

    #[test]
    fn apps_staff_task_id_validators_match_launcher_grammar() {
        assert!(page_task_id_ok("t1"));
        assert!(page_task_id_ok("a?b"));
        assert!(page_task_id_ok("a#b"));
        assert!(page_task_id_ok("café"));
        assert!(page_task_id_ok("t@1"));
        assert!(page_task_id_ok("a?companyId=x"));
        assert!(page_task_id_ok(&"x".repeat(180)));
        assert!(!page_task_id_ok(""));
        assert!(!page_task_id_ok("new"));
        assert!(!page_task_id_ok("."));
        assert!(!page_task_id_ok(".."));
        assert!(!page_task_id_ok(" t1"));
        assert!(!page_task_id_ok("t1 "));
        assert!(!page_task_id_ok("has space"));
        assert!(!page_task_id_ok("a/b"));
        assert!(!page_task_id_ok("a\\b"));
        assert!(!page_task_id_ok("a%b"));
        assert!(!page_task_id_ok(&"x".repeat(181)));
    }

    #[test]
    fn apps_staff_task_page_parser_accepts_approved_forms_only() {
        for (path, query) in [
            ("/holdings/acme/staff-tasks", None),
            ("/holdings/acme/staff-tasks/", None),
            ("/holdings/acme/staff-tasks", Some("queue=todo")),
            ("/holdings/acme/staff-tasks", Some("queue=waiting&q=Dock+check")),
            ("/holdings/acme/staff-tasks", Some("queue=completed&q=%44ock&new=task")),
            ("/holdings/acme/staff-tasks", Some("queue=blocked")),
            (
                "/holdings/acme/staff-tasks",
                Some("queue=blocked&q=Dock+check"),
            ),
            ("/holdings/acme/staff-tasks", Some("queue=delegated")),
            (
                "/holdings/acme/staff-tasks",
                Some("queue=assigned&new=task"),
            ),
            ("/holdings/acme/staff-tasks", Some("new=")),
            ("/holdings/acme/staff-tasks", Some("recordSection=overview")),
            ("/holdings/acme/staff-tasks", Some("section=record")),
            ("/holdings/acme/projects-routines/tasks/t1", None),
            ("/holdings/acme/projects-routines/tasks/t1/overview", None),
            (
                "/holdings/acme/projects-routines/tasks/t1",
                Some("recordSection=record"),
            ),
            (
                "/holdings/acme/projects-routines/tasks/t1/overview",
                Some("section=overview"),
            ),
            (
                "/holdings/acme/projects-routines/tasks/a%3Fb",
                Some("recordSection=overview"),
            ),
            (
                "/holdings/acme/projects-routines/tasks/caf%C3%A9",
                Some("section=over%76iew"),
            ),
        ] {
            assert!(
                parse_staff_task_page(path, query).is_some(),
                "{path}?{query:?}"
            );
        }
        for (path, query) in [
            ("/holdings/acme/staff-tasks/t1", None),
            ("/holdings/acme/staff-tasks//", None),
            ("/holdings/acme/staff-tasks", Some("queue=bogus")),
            ("/holdings/acme/staff-tasks", Some("queue=")),
            ("/holdings/acme/staff-tasks", Some("queue=todo&queue=all")),
            ("/holdings/acme/staff-tasks", Some("queue=Blocked")),
            (
                "/holdings/acme/staff-tasks",
                Some("queue=blocked&queue=blocked"),
            ),
            ("/holdings/acme/staff-tasks", Some("q=a&q=b")),
            ("/holdings/acme/staff-tasks", Some("new=a&new=b")),
            ("/holdings/acme/staff-tasks", Some("unknown=x")),
            ("/holdings/acme/staff-tasks", Some("token=x")),
            ("/holdings/acme/staff-tasks", Some("companyId=co-other")),
            ("/holdings/acme/staff-tasks", Some("recordSection=tasks")),
            (
                "/holdings/acme/staff-tasks",
                Some("recordSection=overview&section=record"),
            ),
            ("/holdings/acme/staff-tasks", Some("q=%00")),
            ("/holdings/acme/staff-tasks", Some("queue=%zz")),
            ("/holdings//staff-tasks", None),
            ("/holdings/acme/projects-routines/tasks", None),
            ("/holdings/acme/projects-routines/tasks/new", None),
            ("/holdings/acme/projects-routines/tasks/%6eew", None),
            ("/holdings/acme/projects-routines/tasks/has space", None),
            ("/holdings/acme/projects-routines/tasks/a%2Fb", None),
            ("/holdings/acme/projects-routines/tasks/%zz", None),
            ("/holdings/acme/projects-routines/tasks/a%25b", None),
            ("/holdings/acme/projects-routines/tasks/%2e%2e", None),
            ("/holdings/acme/projects-routines/tasks/t1/", None),
            ("/holdings/acme/projects-routines/tasks/t1/history", None),
            ("/holdings/acme/projects-routines/tasks/t1/Overview", None),
            (
                "/holdings/acme/projects-routines/tasks/t1/overview/extra",
                None,
            ),
            (
                "/holdings/acme/projects-routines/tasks/t1",
                Some("recordSection=bogus"),
            ),
            (
                "/holdings/acme/projects-routines/tasks/t1",
                Some("recordSection=%zz"),
            ),
            (
                "/holdings/acme/projects-routines/tasks/t1",
                Some("recordSection=overview&section=overview"),
            ),
            (
                "/holdings/acme/projects-routines/tasks/t1",
                Some("%73ection=bogus"),
            ),
            (
                "/holdings/acme/projects-routines/tasks/t1",
                Some("token=x"),
            ),
            (
                "/holdings/acme/projects-routines/tasks/t1",
                Some("companyId=co-other"),
            ),
            ("/holdings/acme/projects-routines/tasks/t1", Some("x=1")),
            (
                "/holdings/acme/projects-routines/tasks/t1/overview",
                Some("recordSection=tasks"),
            ),
            ("/holdings/ACME/staff-tasks", None),
            ("/holdings/%61cme/staff-tasks", None),
            ("/holdings/acme/@record/staff-tasks", None),
            ("/holdings/acme/branches/bkk/staff-tasks", None),
            ("/holdings/acme/branches/bkk/projects-routines/tasks/t1", None),
        ] {
            assert!(
                parse_staff_task_page(path, query).is_none(),
                "{path}?{query:?}"
            );
        }
        assert!(
            parse_staff_task_page(
                &format!("/holdings/acme/projects-routines/tasks/{}", "x".repeat(181)),
                None,
            )
            .is_none()
        );
        let scoped = parse_staff_task_page("/holdings/other/staff-tasks", None)
            .expect("scoped slug checked by target lookup");
        assert_eq!(scoped.holding_slug, "other");
    }

    #[test]
    fn apps_staff_task_pages_reject_empty_duplicate_and_invalid_targets() {
        let dir = test_dir();
        assert_eq!(
            apps_staff_task_pages_router(vec![], dir.clone()).map(|_| ()).unwrap_err(),
            "PRIVATE_API_APPS_STAFF_TASK_PAGES_INVALID"
        );
        assert_eq!(
            apps_staff_task_pages_router(
                vec![
                    target_with(PageResult::Authorized),
                    target_with(PageResult::Authorized),
                ],
                dir.clone(),
            )
            .map(|_| ())
            .unwrap_err(),
            "PRIVATE_API_APPS_STAFF_TASK_PAGES_INVALID"
        );
        assert_eq!(
            apps_staff_task_pages_router(
                vec![AppsStaffTaskPageTarget {
                    host: "acme.example.test".into(),
                    holding_slug: "ACME".into(),
                    authority: Arc::new(StubAuthority {
                        result: PageResult::Authorized,
                    }),
                }],
                dir.clone(),
            )
            .map(|_| ())
            .unwrap_err(),
            "PRIVATE_API_APPS_STAFF_TASK_PAGES_INVALID"
        );
        assert_eq!(
            apps_staff_task_pages_router(
                vec![AppsStaffTaskPageTarget {
                    host: String::new(),
                    holding_slug: "acme".into(),
                    authority: Arc::new(StubAuthority {
                        result: PageResult::Authorized,
                    }),
                }],
                dir.clone(),
            )
            .map(|_| ())
            .unwrap_err(),
            "PRIVATE_API_APPS_STAFF_TASK_PAGES_INVALID"
        );
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[tokio::test]
    async fn apps_staff_task_pages_serve_shell_only_on_exact_registered_host() {
        let dir = test_dir();
        let router =
            apps_staff_task_pages_router(vec![target_with(PageResult::Authorized)], dir.clone())
                .expect("router");
        for uri in [
            "/holdings/acme/staff-tasks",
            "/holdings/acme/staff-tasks/",
            "/holdings/acme/staff-tasks?queue=todo",
            "/holdings/acme/staff-tasks?queue=waiting&q=Dock+check",
            "/holdings/acme/staff-tasks?queue=completed&q=%44ock&new=task",
            "/holdings/acme/staff-tasks?queue=blocked",
            "/holdings/acme/staff-tasks?queue=blocked&q=Dock+check",
            "/holdings/acme/staff-tasks?queue=delegated",
            "/holdings/acme/staff-tasks?queue=assigned&new=task",
            "/holdings/acme/staff-tasks?new=",
            "/holdings/acme/staff-tasks?recordSection=overview",
            "/holdings/acme/staff-tasks?section=record",
            "/holdings/acme/staff-tasks/?queue=all",
            "/holdings/acme/projects-routines/tasks/t1",
            "/holdings/acme/projects-routines/tasks/t1/overview",
            "/holdings/acme/projects-routines/tasks/t1?recordSection=overview",
            "/holdings/acme/projects-routines/tasks/t1?section=record",
            "/holdings/acme/projects-routines/tasks/t1/overview?section=overview",
            "/holdings/acme/projects-routines/tasks/a%3Fb?recordSection=overview",
            "/holdings/acme/projects-routines/tasks/caf%C3%A9",
            "/holdings/acme/projects-routines/tasks/t%401",
        ] {
            let (status, content_type, body) =
                get_page(&router, uri, &["acme.example.test"]).await;
            assert_eq!(status, StatusCode::OK, "{uri}");
            assert!(content_type.starts_with("text/html"), "{uri} {content_type}");
            assert!(body.contains("dom index"), "{uri} {body}");
        }
        let long_id = format!(
            "/holdings/acme/projects-routines/tasks/{}",
            "x".repeat(180)
        );
        let (status, _, body) = get_page(&router, &long_id, &["acme.example.test"]).await;
        assert_eq!(status, StatusCode::OK, "{long_id}");
        assert!(body.contains("dom index"), "{body}");
        let record = "/holdings/acme/projects-routines/tasks/t1";
        let list = "/holdings/acme/staff-tasks";
        let overlong = format!(
            "/holdings/acme/projects-routines/tasks/{}",
            "x".repeat(181)
        );
        for (uri, present) in [
            (record.to_owned(), vec![]),
            (record.to_owned(), vec!["northstar.example.test"]),
            (record.to_owned(), vec!["unknown.example.test"]),
            (record.to_owned(), vec!["ACME.EXAMPLE.TEST"]),
            (record.to_owned(), vec!["acme.example.test:443"]),
            (record.to_owned(), vec!["acme.example.test:8443"]),
            (
                record.to_owned(),
                vec!["acme.example.test", "northstar.example.test"],
            ),
            (
                "/holdings/northstar/projects-routines/tasks/t1".to_owned(),
                vec!["acme.example.test"],
            ),
            ("/holdings/ACME/staff-tasks".to_owned(), vec!["acme.example.test"]),
            (
                "/holdings/%61cme/staff-tasks".to_owned(),
                vec!["acme.example.test"],
            ),
            ("/holdings/acme/staff-tasks/t1".to_owned(), vec!["acme.example.test"]),
            (
                "/holdings/acme/staff-tasks/extra".to_owned(),
                vec!["acme.example.test"],
            ),
            (
                "/holdings/acme/projects-routines/tasks".to_owned(),
                vec!["acme.example.test"],
            ),
            (
                "/holdings/acme/projects-routines/tasks/new".to_owned(),
                vec!["acme.example.test"],
            ),
            (
                "/holdings/acme/projects-routines/tasks/%6eew".to_owned(),
                vec!["acme.example.test"],
            ),
            (format!("{record}/"), vec!["acme.example.test"]),
            (format!("{record}/history"), vec!["acme.example.test"]),
            (format!("{record}/Overview"), vec!["acme.example.test"]),
            (
                "/holdings/acme/projects-routines/tasks/a%2Fb".to_owned(),
                vec!["acme.example.test"],
            ),
            (
                "/holdings/acme/projects-routines/tasks/a%20b".to_owned(),
                vec!["acme.example.test"],
            ),
            (
                "/holdings/acme/projects-routines/tasks/a%25b".to_owned(),
                vec!["acme.example.test"],
            ),
            (overlong, vec!["acme.example.test"]),
            (format!("{record}?recordSection=bogus"), vec!["acme.example.test"]),
            (format!("{record}?recordSection=tasks"), vec!["acme.example.test"]),
            (
                format!("{record}?recordSection=overview&section=overview"),
                vec!["acme.example.test"],
            ),
            (format!("{record}?token=x"), vec!["acme.example.test"]),
            (
                format!("{record}?companyId=co-other"),
                vec!["acme.example.test"],
            ),
            (format!("{record}?x=1"), vec!["acme.example.test"]),
            (format!("{list}?queue=bogus"), vec!["acme.example.test"]),
            (format!("{list}?queue="), vec!["acme.example.test"]),
            (
                format!("{list}?queue=todo&queue=all"),
                vec!["acme.example.test"],
            ),
            (format!("{list}?queue=Blocked"), vec!["acme.example.test"]),
            (
                format!("{list}?queue=blocked&queue=blocked"),
                vec!["acme.example.test"],
            ),
            (format!("{list}?q=a&q=b"), vec!["acme.example.test"]),
            (format!("{list}?new=a&new=b"), vec!["acme.example.test"]),
            (format!("{list}?unknown=x"), vec!["acme.example.test"]),
            (format!("{list}?token=x"), vec!["acme.example.test"]),
            (
                format!("{list}?companyId=co-other"),
                vec!["acme.example.test"],
            ),
            (format!("{list}?recordSection=tasks"), vec!["acme.example.test"]),
            (
                format!("{list}?recordSection=overview&section=record"),
                vec!["acme.example.test"],
            ),
            (format!("{list}?q=%00"), vec!["acme.example.test"]),
            (
                "/holdings/acme/@record/staff-tasks".to_owned(),
                vec!["acme.example.test"],
            ),
            (
                "/holdings/acme/branches/bkk/staff-tasks".to_owned(),
                vec!["acme.example.test"],
            ),
            (
                "/holdings/acme/branches/bkk/projects-routines/tasks/t1".to_owned(),
                vec!["acme.example.test"],
            ),
        ] {
            let (status, _, _) = get_page(&router, &uri, &present).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{uri} {present:?}");
        }
        let ambiguous = apps_staff_task_pages_router(
            vec![
                target_with(PageResult::Authorized),
                page_target("amb.example.test", "acme"),
                page_target("amb.example.test", "northstar"),
            ],
            dir.clone(),
        )
        .expect("router");
        for (uri, present) in [
            (record.to_owned(), vec!["amb.example.test"]),
            (
                "/holdings/northstar/projects-routines/tasks/t1".to_owned(),
                vec!["amb.example.test"],
            ),
        ] {
            let (status, _, _) = get_page(&ambiguous, &uri, &present).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{uri} {present:?}");
        }
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(record)
                    .header("host", "acme.example.test")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[tokio::test]
    async fn apps_staff_task_pages_reject_unauthenticated_request() {
        let dir = test_dir();
        let router = apps_staff_task_pages_router(
            vec![target_with(PageResult::Unauthenticated)],
            dir.clone(),
        )
        .expect("router");
        let (status, _, body) = get_page(
            &router,
            "/holdings/acme/projects-routines/tasks/t1",
            &["acme.example.test"],
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(json_body(&body)["error"]["code"], "UNAUTHENTICATED");
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[tokio::test]
    async fn apps_staff_task_pages_reject_cross_scope_actor() {
        let dir = test_dir();
        let router = apps_staff_task_pages_router(
            vec![target_with(PageResult::Forbidden)],
            dir.clone(),
        )
        .expect("router");
        let (status, _, body) = get_page(
            &router,
            "/holdings/acme/staff-tasks",
            &["acme.example.test"],
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(
            json_body(&body)["error"]["code"],
            "STAFF_WORK_SCOPE_REQUIRED"
        );
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}
