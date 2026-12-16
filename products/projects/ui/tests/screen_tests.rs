use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse};
use erpx_projects_product_ui::port::{
    Fut, HttpProjectsPort, Milestone, MilestonePage, Project, ProjectPage, ProjectsError,
    ProjectsPort, Wbs,
};
use erpx_projects_product_ui::screens::{
    Pick, day_text, error_line, find_milestone, find_project, first_project_id, milestone_rows,
    pick_milestone, pick_project, project_rows, retryable,
};

fn run<T>(future: impl Future<Output = T>) -> T {
    let mut future = Box::pin(future);
    let waker = Waker::noop();
    let mut cx = TaskContext::from_waker(&waker);
    loop {
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(value) => return value,
            Poll::Pending => std::thread::yield_now(),
        }
    }
}

#[derive(Clone)]
struct Rec {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    reply: Arc<Result<(u16, String), String>>,
}

impl Rec {
    fn new(status: u16, body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Ok((status, body.to_owned()))),
        }
    }

    fn down(message: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Err(message.to_owned())),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for Rec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        match self.reply.as_ref() {
            Ok((status, body)) => Ok(TransportResponse {
                status: *status,
                body: body.clone(),
            }),
            Err(message) => Err(message.clone()),
        }
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("POST {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        Err("post is not used by reads".to_owned())
    }
}

fn sample_project(id: &str, title: &str) -> Project {
    Project {
        id: id.to_owned(),
        title: title.to_owned(),
        description: "Site build".to_owned(),
        owner: "user-1".to_owned(),
        state: "active".to_owned(),
        version: 2,
        updated_at: 1_768_435_200_000,
    }
}

fn sample_milestone(id: &str, title: &str) -> Milestone {
    Milestone {
        id: id.to_owned(),
        project_id: "project-1".to_owned(),
        title: title.to_owned(),
        description: "Pour slab".to_owned(),
        state: "open".to_owned(),
        due_at: 1_768_435_200_000,
        owner: "Ada".to_owned(),
        overdue: false,
        depends_on: vec!["Site prep".to_owned()],
        blocked_by: Vec::new(),
    }
}

struct Mock {
    projects: Vec<Project>,
    milestones: Vec<Milestone>,
    fail: Option<ProjectsError>,
}

impl Mock {
    fn sample() -> Self {
        Self {
            projects: vec![
                sample_project("project-1", "Alpha"),
                sample_project("project-2", "Beta"),
            ],
            milestones: vec![sample_milestone("ms-1", "Foundation")],
            fail: None,
        }
    }
}

impl ProjectsPort for Mock {
    fn list_projects<'a>(&'a self) -> Fut<'a, ProjectPage> {
        let page = ProjectPage {
            items: self.projects.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_project<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Project>> {
        let found = self.projects.iter().find(|pro| pro.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_milestones<'a>(&'a self, project_id: &'a str) -> Fut<'a, MilestonePage> {
        let items = if project_id == "project-1" {
            self.milestones.clone()
        } else {
            Vec::new()
        };
        let page = MilestonePage { items };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_wbs<'a>(&'a self, project_id: &'a str) -> Fut<'a, Option<Wbs>> {
        let found = self
            .projects
            .iter()
            .find(|pro| pro.id == project_id)
            .map(|project| Wbs {
                project: project.clone(),
                milestones: self.milestones.clone(),
            });
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }
}

#[test]
fn mock_project_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_projects()).expect("project page");
    let rows = project_rows(&page);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "Alpha");
    assert_eq!(rows[0].sub, "active · user-1");
    assert_eq!(pick_project(&page, "project-2"), Pick::Show("project-2".to_owned()));
    assert_eq!(
        pick_project(&page, "gone"),
        Pick::Missing("gone".to_owned())
    );
    assert_eq!(first_project_id(&page).as_deref(), Some("project-1"));
    let found = run(mock.get_project("project-2")).expect("project read");
    assert_eq!(found.map(|pro| pro.title), Some("Beta".to_owned()));
    let absent = run(mock.get_project("gone")).expect("missing read");
    assert_eq!(absent, None);
    assert!(find_project(&page, "project-1").is_some());
}

#[test]
fn mock_milestone_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_milestones("project-1")).expect("milestone page");
    let rows = milestone_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Foundation");
    assert_eq!(rows[0].sub, "open · Ada · 2026-01-15");
    assert_eq!(pick_milestone(&page, "ms-1"), Pick::Show("ms-1".to_owned()));
    assert_eq!(pick_milestone(&page, "nope"), Pick::Missing("nope".to_owned()));
    assert!(find_milestone(&page, "ms-1").is_some());
    let wbs = run(mock.get_wbs("project-1"))
        .expect("wbs read")
        .expect("some wbs");
    assert_eq!(wbs.project.title, "Alpha");
    assert_eq!(wbs.milestones.len(), 1);
    assert_eq!(wbs.milestones[0].depends_on, vec!["Site prep".to_owned()]);
    let absent = run(mock.get_wbs("gone")).expect("missing wbs");
    assert_eq!(absent, None);
}

#[test]
fn empty_pages_have_no_rows() {
    let projects = ProjectPage { items: Vec::new() };
    let milestones = MilestonePage { items: Vec::new() };
    assert!(project_rows(&projects).is_empty());
    assert!(milestone_rows(&milestones).is_empty());
    assert_eq!(first_project_id(&projects), None);
    assert_eq!(pick_project(&projects, "x"), Pick::Missing("x".to_owned()));
    assert_eq!(pick_milestone(&milestones, "x"), Pick::Missing("x".to_owned()));
}

#[test]
fn day_text_formats_dates() {
    assert_eq!(day_text(1_768_435_200_000), "2026-01-15");
    assert_eq!(day_text(1_709_164_800_000), "2024-02-29");
    assert_eq!(day_text(1_798_675_200_000), "2026-12-31");
    assert_eq!(day_text(0), "—");
    assert_eq!(day_text(-1), "—");
}

#[test]
fn error_lines_and_retry_flags() {
    assert!(error_line(&ProjectsError::Unauthorized).contains("Sign-in required"));
    assert!(retryable(&ProjectsError::Unauthorized));
    assert_eq!(
        error_line(&ProjectsError::NotFound),
        "That record was not found."
    );
    assert!(!retryable(&ProjectsError::NotFound));
    assert_eq!(
        error_line(&ProjectsError::Unavailable("down".to_owned())),
        "down"
    );
    assert!(retryable(&ProjectsError::Unavailable("down".to_owned())));
    assert!(!retryable(&ProjectsError::Invalid("bad".to_owned())));
}

#[test]
fn mock_failure_surfaces_error() {
    let mut mock = Mock::sample();
    mock.fail = Some(ProjectsError::Unavailable("down".to_owned()));
    let err = run(mock.list_projects()).expect_err("page must fail");
    assert_eq!(err, ProjectsError::Unavailable("down".to_owned()));
}

fn ctx() -> Context {
    Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context")
}

fn http(transport: Rec) -> HttpProjectsPort<Rec> {
    HttpProjectsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            ("x-erpx-context-user".to_owned(), "user-1".to_owned()),
            (
                "x-erpx-context-company".to_owned(),
                "stale".to_owned(),
            ),
        ],
        transport,
    )
    .with_context(ctx())
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

#[test]
fn http_list_projects_request_shape() {
    let rec = Rec::new(200, r#"{"data":[]}"#);
    let port = http(rec.clone());
    let page = run(port.list_projects()).expect("page");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects"
    );
    assert_eq!(header(&calls[0].2, "host"), Some("acme.jesadakorn.com"));
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-assignment"),
        Some("asg1")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-revision"), Some("7"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-assignment-version"),
        Some("3")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("bkk"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-department"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("user-1"));
}

#[test]
fn http_list_projects_parse_page() {
    let rec = Rec::new(
        200,
        r#"{"data":[{"id":"project-1","company_id":"co1","branch_id":null,"department_id":null,"title":"Alpha","description":"Site build","owner_user_id":"user-1","lifecycle_status":"active","version":2,"updated_at":1768435200000}]}"#,
    );
    let port = http(rec);
    let page = run(port.list_projects()).expect("page");
    assert_eq!(page.items.len(), 1);
    let pro = &page.items[0];
    assert_eq!(pro.id, "project-1");
    assert_eq!(pro.title, "Alpha");
    assert_eq!(pro.owner, "user-1");
    assert_eq!(pro.state, "active");
    assert_eq!(pro.version, 2);
    assert_eq!(pro.updated_at, 1_768_435_200_000);
}

#[test]
fn http_get_project_parse_detail() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"project-1","company_id":"co1","branch_id":null,"department_id":null,"title":"Alpha","description":"Site build","owner_user_id":"user-1","lifecycle_status":"active","version":2,"updated_at":1768435200000}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_project("project-1")).expect("project");
    let pro = got.expect("some project");
    assert_eq!(pro.title, "Alpha");
    assert_eq!(pro.description, "Site build");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1"
    );
}

#[test]
fn http_list_milestones_parse_page() {
    let rec = Rec::new(
        200,
        r#"{"data":[{"id":"ms-1","company_id":"co1","project_id":"project-1","parent_milestone_id":null,"ordinal_position":1,"title":"Foundation","description":"Pour slab","due_at":1768435200000,"owner_user_id":"user-1","owner_name":"Ada","state":"open","is_overdue":false,"version":1,"created_by":"user-1","completed_at":null,"created_at":1768435200000,"updated_at":1768435200000,"depends_on_ids":["ms-0"],"depends_on_titles":["Site prep"],"blocked_by_titles":[],"blocked_by_count":0}]}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_milestones("project-1")).expect("page");
    assert_eq!(page.items.len(), 1);
    let ms = &page.items[0];
    assert_eq!(ms.title, "Foundation");
    assert_eq!(ms.owner, "Ada");
    assert_eq!(ms.state, "open");
    assert_eq!(ms.due_at, 1_768_435_200_000);
    assert!(!ms.overdue);
    assert_eq!(ms.depends_on, vec!["Site prep".to_owned()]);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/milestones"
    );
}

#[test]
fn http_get_wbs_parse_detail() {
    let rec = Rec::new(
        200,
        r#"{"data":{"project":{"id":"project-1","company_id":"co1","branch_id":null,"department_id":null,"title":"Alpha","description":"Site build","owner_user_id":"user-1","lifecycle_status":"active","version":2,"updated_at":1768435200000},"milestones":[{"id":"ms-1","company_id":"co1","project_id":"project-1","parent_milestone_id":null,"ordinal_position":1,"title":"Foundation","description":"Pour slab","due_at":1768435200000,"owner_user_id":"user-1","owner_name":"Ada","state":"open","is_overdue":true,"version":1,"created_by":"user-1","completed_at":null,"created_at":1768435200000,"updated_at":1768435200000,"depends_on_ids":[],"depends_on_titles":[],"blocked_by_titles":[],"blocked_by_count":0}]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_wbs("project-1")).expect("wbs");
    let wbs = got.expect("some wbs");
    assert_eq!(wbs.project.title, "Alpha");
    assert_eq!(wbs.milestones.len(), 1);
    assert!(wbs.milestones[0].overdue);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/wbs"
    );
}

#[test]
fn http_unauthorized_maps_to_error() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_projects()).expect_err("must be unauthorized");
    assert_eq!(err, ProjectsError::Unauthorized);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.get_wbs("project-1")).expect_err("must be unauthorized");
    assert_eq!(err, ProjectsError::Unauthorized);
}

#[test]
fn http_not_found_detail_is_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Project not found."}}"#,
    ));
    assert_eq!(run(port.get_project("gone")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(run(port.get_wbs("gone")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"gone"}}"#,
    ));
    let err = run(port.list_projects()).expect_err("list 404 must fail");
    assert_eq!(err, ProjectsError::NotFound);
}

#[test]
fn http_unavailable_on_transport_and_server_errors() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_milestones("project-1")).expect_err("must be unavailable");
    assert_eq!(
        err,
        ProjectsError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"PROJECT_READ_UNAVAILABLE","message":"The current projects could not be read."}}"#,
    ));
    let err = run(port.list_projects()).expect_err("must be unavailable");
    assert_eq!(
        err,
        ProjectsError::Unavailable("The current projects could not be read.".to_owned())
    );
}

#[test]
fn http_validation_errors_stay_local() {
    let rec = Rec::new(200, "{}");
    let port = HttpProjectsPort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    let err = run(port.list_projects()).expect_err("empty slug must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = http(Rec::new(200, "{}"));
    let err = run(port.get_project("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("project id is required".to_owned())
    );
    let err = run(port.list_milestones("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("project id is required".to_owned())
    );
    let err = run(port.get_wbs("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("project id is required".to_owned())
    );
}
