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
use erpx_legal_server::public::legal_signing_http::{
    LegalSigningActorFuture, LegalSigningHttpBackend, LegalSigningHttpCommandRequest,
    LegalSigningHttpFuture, LegalSigningHttpSessionRequest,
};
use erpx_legal_server::public::record_policy::legal_kind_capability;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{collections::BTreeMap, path::PathBuf, sync::Arc};

pub struct LegalRecordPageTarget {
    pub host: String,
    pub holding_slug: String,
    pub backend: Arc<dyn LegalSigningHttpBackend>,
}

struct LegalRecordPageState {
    targets: BTreeMap<(String, String), Arc<dyn LegalSigningHttpBackend>>,
    bundle: LocalWebBundleFormsState,
}

struct PageRef {
    holding_slug: String,
    kind: String,
    record_id: String,
    section: &'static str,
    branch_slug: Option<String>,
    department_slug: Option<String>,
    at_record: bool,
}

fn page_valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

fn page_scope_segment_ok(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && !value.contains('%')
        && value != "."
        && value != ".."
        && value.trim() == value
        && !value.chars().any(char::is_whitespace)
        && !value.chars().any(char::is_control)
}

fn page_id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.chars().count() <= 200
        && id.trim() == id
        && id != "."
        && id != ".."
        && !id.chars().any(|ch| ch.is_whitespace() || ch.is_control() || ch == '/' || ch == '\\')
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

fn page_section(segment: &str) -> Option<&'static str> {
    match segment {
        "documents" => Some("documents"),
        "activity" => Some("activity"),
        _ => None,
    }
}

fn page_query_section_ok(query: Option<&str>, section: &str) -> bool {
    let Some(query) = query else {
        return true;
    };
    let mut found: Option<String> = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let Some(name) = page_pct_decode(name) else {
            return false;
        };
        if name != "section" && name != "recordSection" {
            continue;
        }
        if found.is_some() {
            return false;
        }
        let Some(value) = page_pct_decode(value) else {
            return false;
        };
        if value.is_empty() {
            return false;
        }
        found = Some(value);
    }
    found.as_deref().is_none_or(|value| value == section)
}

fn page_ref(
    slug: &str,
    kind_raw: &str,
    id_raw: &str,
    section_raw: &str,
    branch_slug: Option<String>,
    department_slug: Option<String>,
    at_record: bool,
) -> Option<PageRef> {
    let kind = page_pct_decode(kind_raw)?;
    if legal_kind_capability(&kind).is_err() {
        return None;
    }
    let record_id = page_pct_decode(id_raw)?;
    if !page_id_ok(&record_id) {
        return None;
    }
    let section_decoded = page_pct_decode(section_raw)?;
    let section = page_section(&section_decoded)?;
    Some(PageRef {
        holding_slug: slug.to_owned(),
        kind,
        record_id,
        section,
        branch_slug,
        department_slug,
        at_record,
    })
}

fn parse_holdings_page(path: &str, query: Option<&str>) -> Option<PageRef> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 3 || parts[0] != "" || parts[1] != "holdings" {
        return None;
    }
    let slug = parts[2];
    if !page_valid_slug(slug) {
        return None;
    }
    let rest = &parts[3..];
    let services_at = (0..rest.len().saturating_sub(1))
        .find(|&index| rest[index] == "services" && rest[index + 1] == "legal")?;
    let scope = &rest[..services_at];
    let (scope_core, at_record) = match scope.last() {
        Some(&"@record") => (&scope[..scope.len() - 1], true),
        _ => (scope, false),
    };
    let (branch_slug, department_slug) = match scope_core {
        [] => (None, None),
        ["branches", branch] => {
            if !page_scope_segment_ok(branch) {
                return None;
            }
            (Some((*branch).to_owned()), None)
        }
        ["departments", department] => {
            if !page_scope_segment_ok(department) {
                return None;
            }
            (None, Some((*department).to_owned()))
        }
        ["branches", branch, "departments", department] => {
            if !page_scope_segment_ok(branch) || !page_scope_segment_ok(department) {
                return None;
            }
            (
                Some((*branch).to_owned()),
                Some((*department).to_owned()),
            )
        }
        _ => return None,
    };
    let tail = &rest[services_at + 2..];
    if tail.len() != 3 {
        return None;
    }
    let page = page_ref(
        slug,
        tail[0],
        tail[1],
        tail[2],
        branch_slug,
        department_slug,
        at_record,
    )?;
    if !page_query_section_ok(query, page.section) {
        return None;
    }
    Some(page)
}

fn parse_standalone_page(path: &str, query: Option<&str>) -> Option<PageRef> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 6 || parts[0] != "" || parts[1] != "legal" {
        return None;
    }
    let slug = parts[2];
    if !page_valid_slug(slug) {
        return None;
    }
    let page = page_ref(slug, parts[3], parts[4], parts[5], None, None, false)?;
    if !page_query_section_ok(query, page.section) {
        return None;
    }
    Some(page)
}

fn parse_record_page(path: &str, query: Option<&str>) -> Option<PageRef> {
    parse_holdings_page(path, query).or_else(|| parse_standalone_page(path, query))
}

fn page_backend(
    state: &LegalRecordPageState,
    headers: &HeaderMap,
    slug: &str,
) -> Option<(String, Arc<dyn LegalSigningHttpBackend>)> {
    if !local_web_bundle_registered_host_entry(&state.bundle.hosts, headers, slug) {
        return None;
    }
    let mut hosts = headers.get_all(header::HOST).iter();
    let host = hosts.next()?;
    if hosts.next().is_some() {
        return None;
    }
    let presented = host.to_str().ok()?;
    let backend = state.targets.get(&(presented.to_owned(), slug.to_owned()))?;
    Some((presented.to_owned(), backend.clone()))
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

async fn page_authorized(
    backend: &Arc<dyn LegalSigningHttpBackend>,
    host: String,
    slug: &str,
    headers: HeaderMap,
) -> Result<(), Response> {
    let actor = backend
        .resolve_actor(LegalSigningHttpSessionRequest {
            host: &host,
            holding_slug: slug,
            headers: &headers,
        })
        .await
        .map_err(page_error)?;
    if !actor.can("legal.read") {
        return Err(page_error(BusinessError::new(
            FailureKind::Forbidden,
            "PERMISSION_REQUIRED",
            "Your selected role cannot read Legal records.",
        )));
    }
    Ok(())
}

async fn legal_record_page(
    State(state): State<Arc<LegalRecordPageState>>,
    uri: axum::http::Uri,
    headers: HeaderMap,
) -> Response {
    let Some(page) = parse_record_page(uri.path(), uri.query()) else {
        return page_not_found();
    };
    let Some((host, backend)) = page_backend(&state, &headers, &page.holding_slug) else {
        return page_not_found();
    };
    match page_authorized(&backend, host, &page.holding_slug, headers).await {
        Ok(()) => local_web_bundle_serve(&state.bundle.dir, "").await,
        Err(response) => response,
    }
}

pub fn legal_record_pages_router(
    targets: Vec<LegalRecordPageTarget>,
    dir: PathBuf,
) -> Result<Router, &'static str> {
    let hosts: Vec<(String, String)> = targets
        .iter()
        .map(|target| (target.host.clone(), target.holding_slug.clone()))
        .collect();
    let mut configured: BTreeMap<(String, String), Arc<dyn LegalSigningHttpBackend>> =
        BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !page_valid_slug(&target.holding_slug)
            || configured
                .insert((target.host, target.holding_slug), target.backend)
                .is_some()
        {
            return Err("PRIVATE_API_LEGAL_PAGES_INVALID");
        }
    }
    if configured.is_empty() {
        return Err("PRIVATE_API_LEGAL_PAGES_INVALID");
    }
    Ok(Router::new()
        .route(
            "/holdings/{holding_slug}/services/legal/{kind}/{record_id}/{section}",
            get(legal_record_page),
        )
        .route(
            "/holdings/{holding_slug}/@record/services/legal/{kind}/{record_id}/{section}",
            get(legal_record_page),
        )
        .route(
            "/holdings/{holding_slug}/branches/{branch_slug}/services/legal/{kind}/{record_id}/{section}",
            get(legal_record_page),
        )
        .route(
            "/holdings/{holding_slug}/branches/{branch_slug}/@record/services/legal/{kind}/{record_id}/{section}",
            get(legal_record_page),
        )
        .route(
            "/holdings/{holding_slug}/departments/{department_slug}/services/legal/{kind}/{record_id}/{section}",
            get(legal_record_page),
        )
        .route(
            "/holdings/{holding_slug}/departments/{department_slug}/@record/services/legal/{kind}/{record_id}/{section}",
            get(legal_record_page),
        )
        .route(
            "/holdings/{holding_slug}/branches/{branch_slug}/departments/{department_slug}/services/legal/{kind}/{record_id}/{section}",
            get(legal_record_page),
        )
        .route(
            "/holdings/{holding_slug}/branches/{branch_slug}/departments/{department_slug}/@record/services/legal/{kind}/{record_id}/{section}",
            get(legal_record_page),
        )
        .route(
            "/legal/{holding_slug}/{kind}/{record_id}/{section}",
            get(legal_record_page),
        )
        .with_state(Arc::new(LegalRecordPageState {
            targets: configured,
            bundle: LocalWebBundleFormsState { dir, hosts },
        })))
}

#[cfg(test)]
mod tests {
    use super::{LegalRecordPageTarget, legal_record_pages_router, parse_record_page};
    use axum::Router;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use erpx_legal_server::public::auxiliary::LegalAuxiliaryActor;
    use erpx_legal_server::public::legal_signing_http::{
        LegalSigningActorFuture, LegalSigningHttpBackend, LegalSigningHttpCommandRequest,
        LegalSigningHttpFuture, LegalSigningHttpSessionRequest,
    };
    use erpx_platform_shared_server::public::{
        AssignmentId, BusinessError, CompanyId, FailureKind, HoldingId, UserId,
    };
    use std::path::PathBuf;
    use std::sync::Arc;
    use tower::ServiceExt;

    enum PageBackendResult {
        Authorized(Vec<String>),
        Unauthenticated,
        Forbidden,
    }

    struct PageBackend {
        result: PageBackendResult,
    }

    impl LegalSigningHttpBackend for PageBackend {
        fn resolve_actor<'a>(
            &'a self,
            _request: LegalSigningHttpSessionRequest<'a>,
        ) -> LegalSigningActorFuture<'a> {
            let result = match &self.result {
                PageBackendResult::Authorized(permissions) => Ok(LegalAuxiliaryActor {
                    user_id: UserId::new("user-1").expect("user"),
                    assignment_id: AssignmentId::new("asg-1").expect("assignment"),
                    holding_id: HoldingId::new("holding-1").expect("holding"),
                    company_id: CompanyId::new("co-1").expect("company"),
                    branch_id: None,
                    department_id: None,
                    role: "legal_requester".into(),
                    permissions: permissions.clone(),
                }),
                PageBackendResult::Unauthenticated => Err(BusinessError::new(
                    FailureKind::Unauthenticated,
                    "UNAUTHENTICATED",
                    "Sign in to continue.",
                )),
                PageBackendResult::Forbidden => Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "LEGAL_SCOPE_REQUIRED",
                    "Choose the current authorized Company workspace.",
                )),
            };
            Box::pin(async move { result })
        }

        fn command<'a>(
            &'a self,
            _request: LegalSigningHttpCommandRequest<'a>,
        ) -> LegalSigningHttpFuture<'a> {
            Box::pin(async move {
                Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "LEGAL_PAGE_COMMAND_UNSUPPORTED",
                    "The page handler does not execute commands.",
                ))
            })
        }
    }

    fn page_target_with(result: PageBackendResult) -> LegalRecordPageTarget {
        LegalRecordPageTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            backend: Arc::new(PageBackend { result }),
        }
    }

    fn page_target(host: &str, slug: &str) -> LegalRecordPageTarget {
        LegalRecordPageTarget {
            host: host.into(),
            holding_slug: slug.into(),
            backend: Arc::new(PageBackend { result: authorized_read() }),
        }
    }

    fn authorized_read() -> PageBackendResult {
        PageBackendResult::Authorized(vec!["legal.read".into()])
    }

    fn test_dir() -> PathBuf {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "erpx-legal-record-page-test-{}-{}",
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
    fn legal_record_pages_reject_empty_duplicate_and_invalid_targets() {
        let dir = test_dir();
        assert_eq!(
            legal_record_pages_router(vec![], dir.clone()).map(|_| ()).unwrap_err(),
            "PRIVATE_API_LEGAL_PAGES_INVALID"
        );
        assert_eq!(
            legal_record_pages_router(
                vec![
                    page_target_with(PageBackendResult::Authorized(vec![])),
                    page_target_with(PageBackendResult::Authorized(vec![])),
                ],
                dir.clone(),
            )
            .map(|_| ())
            .unwrap_err(),
            "PRIVATE_API_LEGAL_PAGES_INVALID"
        );
        assert_eq!(
            legal_record_pages_router(
                vec![LegalRecordPageTarget {
                    host: "acme.example.test".into(),
                    holding_slug: "ACME".into(),
                    backend: Arc::new(PageBackend {
                        result: PageBackendResult::Authorized(vec![]),
                    }),
                }],
                dir.clone(),
            )
            .map(|_| ())
            .unwrap_err(),
            "PRIVATE_API_LEGAL_PAGES_INVALID"
        );
        assert_eq!(
            legal_record_pages_router(
                vec![LegalRecordPageTarget {
                    host: String::new(),
                    holding_slug: "acme".into(),
                    backend: Arc::new(PageBackend {
                        result: PageBackendResult::Authorized(vec![]),
                    }),
                }],
                dir.clone(),
            )
            .map(|_| ())
            .unwrap_err(),
            "PRIVATE_API_LEGAL_PAGES_INVALID"
        );
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn parse_record_page_accepts_documents_and_activity_only() {
        for (path, query, kind, id, section) in [
            (
                "/holdings/acme/services/legal/contract/c1/documents",
                None,
                "contract",
                "c1",
                "documents",
            ),
            (
                "/legal/acme/request/r1/activity",
                Some("section=activity"),
                "request",
                "r1",
                "activity",
            ),
            (
                "/holdings/acme/branches/main/departments/ops/@record/services/legal/matter/m1/documents",
                Some("recordSection=documents"),
                "matter",
                "m1",
                "documents",
            ),
            (
                "/holdings/acme/@record/services/legal/template/t1/activity",
                None,
                "template",
                "t1",
                "activity",
            ),
        ] {
            let page = parse_record_page(path, query).expect("page");
            assert_eq!(page.kind, kind);
            assert_eq!(page.record_id, id);
            assert_eq!(page.section, section);
        }
        for (path, query) in [
            ("/holdings/acme/services/legal/contract/c1/overview", None),
            ("/holdings/acme/services/legal/contract/c1/holds", None),
            ("/holdings/acme/services/legal/contract/c1", None),
            ("/holdings/acme/services/legal/citations/c9/documents", None),
            ("/holdings/acme/services/legal/bogus/c1/documents", None),
            (
                "/holdings/acme/services/legal/contract/c1/documents",
                Some("section=activity"),
            ),
            (
                "/holdings/acme/services/legal/contract/c1/documents",
                Some("section=documents&section=documents"),
            ),
            (
                "/holdings/acme/services/legal/contract/c1/documents",
                Some("recordSection=%zz"),
            ),
            (
                "/holdings/acme/services/legal/contract/has%20space/documents",
                None,
            ),
            (
                "/holdings/other/services/legal/contract/c1/documents",
                None,
            ),
        ] {
            let parsed = if path.starts_with("/holdings/other") {
                parse_record_page(path, query)
            } else {
                parse_record_page(path, query)
            };
            if path.starts_with("/holdings/other") {
                assert!(parsed.is_some());
            } else {
                assert!(parsed.is_none(), "{path} {query:?}");
            }
        }
        let scoped =
            parse_record_page("/holdings/other/services/legal/contract/c1/documents", None)
                .expect("parsed slug checked by target lookup");
        assert_eq!(scoped.holding_slug, "other");
        let scoped_page = parse_record_page(
            "/holdings/acme/branches/main/departments/ops/@record/services/legal/request/r1/activity",
            Some("recordSection=activity"),
        )
        .expect("scoped page");
        assert_eq!(scoped_page.branch_slug.as_deref(), Some("main"));
        assert_eq!(scoped_page.department_slug.as_deref(), Some("ops"));
        assert!(scoped_page.at_record);
    }

    #[tokio::test]
    async fn legal_record_pages_serve_shell_only_on_exact_registered_host() {
        let dir = test_dir();
        let router =
            legal_record_pages_router(vec![page_target_with(authorized_read())], dir.clone())
                .expect("router");
        for uri in [
            "/holdings/acme/services/legal/contract/c1/documents",
            "/holdings/acme/services/legal/contract/c1/activity",
            "/holdings/acme/services/legal/contract/c1/documents?x=1",
            "/holdings/acme/services/legal/request/r1/documents?section=documents",
            "/legal/acme/contract/c1/documents",
            "/legal/acme/matter/m1/activity?recordSection=activity",
            "/holdings/acme/@record/services/legal/template/t1/activity",
            "/holdings/acme/branches/main/services/legal/rule/r1/activity",
            "/holdings/acme/departments/ops/services/legal/license/l1/documents",
            "/holdings/acme/branches/main/departments/ops/@record/services/legal/compliance/k1/documents",
        ] {
            let (status, content_type, body) = get_page(&router, uri, &["acme.example.test"]).await;
            assert_eq!(status, StatusCode::OK, "{uri}");
            assert!(content_type.starts_with("text/html"), "{uri} {content_type}");
            assert!(body.contains("dom index"), "{uri} {body}");
        }
        let record = "/holdings/acme/services/legal/contract/c1/documents";
        for (uri, present) in [
            (record.to_owned(), vec![]),
            (record.to_owned(), vec!["northstar.example.test"]),
            (record.to_owned(), vec!["unknown.example.test"]),
            (record.to_owned(), vec!["ACME.EXAMPLE.TEST"]),
            (record.to_owned(), vec!["acme.example.test:443"]),
            (
                record.to_owned(),
                vec!["acme.example.test", "northstar.example.test"],
            ),
            (
                "/holdings/other/services/legal/contract/c1/documents".to_owned(),
                vec!["acme.example.test"],
            ),
            (
                "/holdings/ACME/services/legal/contract/c1/documents".to_owned(),
                vec!["acme.example.test"],
            ),
            (
                "/holdings/acme/services/legal/contract/c1/overview".to_owned(),
                vec!["acme.example.test"],
            ),
            (
                "/holdings/acme/services/legal/contract/c1/holds".to_owned(),
                vec!["acme.example.test"],
            ),
            (
                "/holdings/acme/services/legal/contract/c1".to_owned(),
                vec!["acme.example.test"],
            ),
            (
                "/holdings/acme/services/legal/citations/c9/documents".to_owned(),
                vec!["acme.example.test"],
            ),
            (
                "/holdings/acme/services/legal/bogus/c1/documents".to_owned(),
                vec!["acme.example.test"],
            ),
            (
                "/holdings/acme/services/legal/contract/c1/documents?section=activity".to_owned(),
                vec!["acme.example.test"],
            ),
            (
                "/holdings/acme/services/legal/contract/c1/documents?section=documents&section=documents"
                    .to_owned(),
                vec!["acme.example.test"],
            ),
            (
                "/holdings/acme/services/legal/contract/c1/documents?recordSection=%zz".to_owned(),
                vec!["acme.example.test"],
            ),
            (
                "/holdings/acme/services/legal/contract/has%20space/documents".to_owned(),
                vec!["acme.example.test"],
            ),
            (
                "/holdings/acme/services/legal/contract/c1/documents/extra".to_owned(),
                vec!["acme.example.test"],
            ),
            (
                "/holdings/acme/services/legal/contract/c1/documents/".to_owned(),
                vec!["acme.example.test"],
            ),
        ] {
            let (status, _, _) = get_page(&router, &uri, &present).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{uri} {present:?}");
        }
        let ambiguous = legal_record_pages_router(
            vec![
                page_target_with(authorized_read()),
                page_target("amb.example.test", "acme"),
                page_target("amb.example.test", "northstar"),
            ],
            dir.clone(),
        )
        .expect("router");
        for (uri, present) in [
            (record.to_owned(), vec!["amb.example.test"]),
            (
                "/holdings/northstar/services/legal/contract/c1/documents".to_owned(),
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
    async fn legal_record_pages_reject_unauthenticated_and_cross_scope() {
        let dir = test_dir();
        let router = legal_record_pages_router(
            vec![page_target_with(PageBackendResult::Unauthenticated)],
            dir.clone(),
        )
        .expect("router");
        let (status, _, body) = get_page(
            &router,
            "/holdings/acme/services/legal/contract/c1/documents",
            &["acme.example.test"],
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(json_body(&body)["error"]["code"], "UNAUTHENTICATED");
        let router = legal_record_pages_router(
            vec![page_target_with(PageBackendResult::Forbidden)],
            dir.clone(),
        )
        .expect("router");
        let (status, _, body) = get_page(
            &router,
            "/holdings/acme/services/legal/contract/c1/activity",
            &["acme.example.test"],
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(json_body(&body)["error"]["code"], "LEGAL_SCOPE_REQUIRED");
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[tokio::test]
    async fn legal_record_pages_require_legal_read_permission() {
        let dir = test_dir();
        for denied in [&[][..], &["legal.sign"][..], &["legal.edit"][..]] {
            let router = legal_record_pages_router(
                vec![page_target_with(PageBackendResult::Authorized(
                    denied.iter().map(|value| (*value).to_owned()).collect(),
                ))],
                dir.clone(),
            )
            .expect("router");
            let (status, _, body) = get_page(
                &router,
                "/holdings/acme/services/legal/contract/c1/documents",
                &["acme.example.test"],
            )
            .await;
            assert_eq!(status, StatusCode::FORBIDDEN);
            assert_eq!(json_body(&body)["error"]["code"], "PERMISSION_REQUIRED");
        }
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}
