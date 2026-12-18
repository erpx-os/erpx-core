use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse};
use erpx_projects_product_ui::port::{
    CostAllocation, CostSource, CostSourcePage, CreateCost, CreateCostReceipt, CreateMilestone,
    DecideCost, DecideWorkLog, Fut, HttpProjectsPort, Milestone, MilestonePage, Project,
    ProjectPage, ProjectsError, ProjectsPort, ReviseMilestone, SaveProject, SaveWorkLog,
    TransitionMilestone, Wbs, save_command_key,
};
use erpx_projects_product_ui::screens::{
    Pick, cost_source_rows, create_cost_draft, create_cost_key, day_text, error_line,
    find_cost_source, find_milestone, find_project, first_project_id, milestone_rows,
    pick_cost_source, pick_milestone, pick_project, project_rows, retryable, revise_cost_draft,
    revise_cost_key,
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
    posting: Arc<Option<(u16, String)>>,
    post_fail: Arc<Option<String>>,
}

impl Rec {
    fn new(status: u16, body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Ok((status, body.to_owned()))),
            posting: Arc::new(None),
            post_fail: Arc::new(None),
        }
    }

    fn posting(status: u16, body: &str, post_status: u16, post_body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Ok((status, body.to_owned()))),
            posting: Arc::new(Some((post_status, post_body.to_owned()))),
            post_fail: Arc::new(None),
        }
    }

    fn down(message: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Err(message.to_owned())),
            posting: Arc::new(None),
            post_fail: Arc::new(None),
        }
    }

    fn post_down(message: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Ok((200, "{}".to_owned()))),
            posting: Arc::new(None),
            post_fail: Arc::new(Some(message.to_owned())),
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
        if let Some(message) = self.post_fail.as_ref() {
            return Err(message.clone());
        }
        match self.posting.as_ref() {
            Some((status, reply_body)) => Ok(TransportResponse {
                status: *status,
                body: reply_body.clone(),
            }),
            None => Err("post is not used by reads".to_owned()),
        }
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("PATCH {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        Err("patch is not used by reads".to_owned())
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
        state: "planned".to_owned(),
        due_at: 1_768_435_200_000,
        owner: "Ada".to_owned(),
        owner_user_id: "user-1".to_owned(),
        version: 1,
        overdue: false,
        depends_on: vec!["Site prep".to_owned()],
        blocked_by: Vec::new(),
    }
}

fn sample_source() -> CostSource {
    CostSource {
        source_line_id: "line-1".to_owned(),
        journal_id: "journal-1".to_owned(),
        journal_number: "JV-7".to_owned(),
        entry_date: "2026-01-10".to_owned(),
        currency: "THB".to_owned(),
        account_id: "acct-1".to_owned(),
        account_code: "5100".to_owned(),
        account_name: "Site costs".to_owned(),
        description: "Materials".to_owned(),
        debit_minor: "15000".to_owned(),
        remaining_minor: "9000".to_owned(),
        debit: "150".to_owned(),
        remaining: "90".to_owned(),
    }
}

struct Mock {
    projects: Vec<Project>,
    milestones: Vec<Milestone>,
    sources: Vec<CostSource>,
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
            sources: vec![sample_source()],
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

    fn list_cost_sources<'a>(&'a self, project_id: &'a str) -> Fut<'a, CostSourcePage> {
        let items = if project_id == "project-1" {
            self.sources.clone()
        } else {
            Vec::new()
        };
        let page = CostSourcePage { items };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn create_cost_allocation<'a>(
        &'a self,
        input: &'a CreateCost,
    ) -> Fut<'a, CreateCostReceipt> {
        let receipt = match (&input.expected_id, input.expected_version) {
            (Some(id), Some(version)) => CreateCostReceipt {
                id: id.clone(),
                version: version + 1,
                state: "draft".to_owned(),
            },
            _ => CreateCostReceipt {
                id: format!("project-cost-{}", input.key),
                version: 1,
                state: "draft".to_owned(),
            },
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(receipt),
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
    assert_eq!(rows[0].sub, "planned · Ada · 2026-01-15");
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
fn http_get_project_by_id_only_never_lists() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"project-1","company_id":"co1","branch_id":null,"department_id":null,"title":"Alpha","description":"Site build","owner_user_id":"user-1","lifecycle_status":"active","version":2,"updated_at":1768435200000}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_project("project-1")).expect("project");
    assert_eq!(got.expect("some project").title, "Alpha");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1"
    );
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"a/b","company_id":"co1","branch_id":null,"department_id":null,"title":"Alpha","description":"Site build","owner_user_id":"user-1","lifecycle_status":"active","version":2,"updated_at":1768435200000}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_project("a/b")).expect("project");
    assert_eq!(got.expect("some project").id, "a/b");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/a%2Fb"
    );
}

#[test]
fn http_get_project_denied_transport_generic_404_never_none() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PACKAGE_REQUIRED","message":"This Project work requires its purchased capability or retained history."}}"#,
    ));
    let err = run(port.get_project("project-1")).expect_err("denied detail must fail");
    assert_eq!(
        err,
        ProjectsError::Forbidden(
            "This Project work requires its purchased capability or retained history."
                .to_owned()
        )
    );
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_project("project-1")).expect_err("transport detail must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.get_project("project-1")).expect_err("generic 404 detail must fail");
    assert_eq!(err, ProjectsError::Unavailable("Not found.".to_owned()));
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"PROJECT_READ_UNAVAILABLE","message":"The current projects could not be read."}}"#,
    ));
    let err = run(port.get_project("project-1")).expect_err("server error detail must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("The current projects could not be read.".to_owned())
    );
}

#[test]
fn http_list_milestones_parse_page() {
    let rec = Rec::new(
        200,
        r#"{"data":[{"id":"ms-1","company_id":"co1","project_id":"project-1","parent_milestone_id":null,"ordinal_position":1,"title":"Foundation","description":"Pour slab","due_at":1768435200000,"owner_user_id":"user-1","owner_name":"Ada","state":"planned","is_overdue":false,"version":1,"created_by":"user-1","completed_at":null,"created_at":1768435200000,"updated_at":1768435200000,"depends_on_ids":["ms-0"],"depends_on_titles":["Site prep"],"blocked_by_titles":[],"blocked_by_count":0}]}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_milestones("project-1")).expect("page");
    assert_eq!(page.items.len(), 1);
    let ms = &page.items[0];
    assert_eq!(ms.title, "Foundation");
    assert_eq!(ms.owner, "Ada");
    assert_eq!(ms.state, "planned");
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
        r#"{"data":{"project":{"id":"project-1","company_id":"co1","branch_id":null,"department_id":null,"title":"Alpha","description":"Site build","owner_user_id":"user-1","lifecycle_status":"active","version":2,"updated_at":1768435200000},"milestones":[{"id":"ms-1","company_id":"co1","project_id":"project-1","parent_milestone_id":null,"ordinal_position":1,"title":"Foundation","description":"Pour slab","due_at":1768435200000,"owner_user_id":"user-1","owner_name":"Ada","state":"planned","is_overdue":true,"version":1,"created_by":"user-1","completed_at":null,"created_at":1768435200000,"updated_at":1768435200000,"depends_on_ids":[],"depends_on_titles":[],"blocked_by_titles":[],"blocked_by_count":0}]},"context":{}}"#,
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
    let err = run(port.get_wbs("project-1")).expect_err("must be forbidden");
    assert_eq!(err, ProjectsError::Forbidden("No access".to_owned()));
}

#[test]
fn http_not_found_detail_is_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"PROJECT_NOT_FOUND","message":"Project not found."}}"#,
    ));
    assert_eq!(run(port.get_project("gone")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"PROJECT_NOT_FOUND","message":"Project not found."}}"#,
    ));
    assert_eq!(run(port.get_wbs("gone")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"PROJECT_NOT_FOUND","message":"Project not found."}}"#,
    ));
    let err = run(port.list_milestones("gone")).expect_err("absent parent must fail");
    assert_eq!(err, ProjectsError::NotFound);
}

#[test]
fn http_generic_not_found_is_unavailable() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.get_project("gone")).expect_err("generic 404 must fail");
    assert_eq!(err, ProjectsError::Unavailable("Not found.".to_owned()));
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.get_wbs("gone")).expect_err("generic 404 must fail");
    assert_eq!(err, ProjectsError::Unavailable("Not found.".to_owned()));
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"gone"}}"#,
    ));
    let err = run(port.list_projects()).expect_err("list 404 must fail");
    assert_eq!(err, ProjectsError::Unavailable("gone".to_owned()));
    let port = http(Rec::new(404, r#"{"error":{"message":"gone"}}"#));
    let err = run(port.get_project("gone")).expect_err("codeless 404 must fail");
    assert_eq!(err, ProjectsError::Unavailable("gone".to_owned()));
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

const PROJ: &str = r#"{"id":"project-1","company_id":"co1","branch_id":null,"department_id":null,"title":"Alpha","description":"Site build","owner_user_id":"user-1","lifecycle_status":"active","version":2,"updated_at":1768435200000}"#;
const MS: &str = r#"{"id":"ms-1","company_id":"co1","project_id":"project-1","parent_milestone_id":null,"ordinal_position":1,"title":"Foundation","description":"Pour slab","due_at":1768435200000,"owner_user_id":"user-1","owner_name":"Ada","state":"planned","is_overdue":false,"version":1,"created_by":"user-1","completed_at":null,"created_at":1768435200000,"updated_at":1768435200000,"depends_on_ids":["ms-0"],"depends_on_titles":["Site prep"],"blocked_by_titles":[],"blocked_by_count":0}"#;

fn bad_project() -> ProjectsError {
    ProjectsError::Unavailable("malformed project row in projects response".to_owned())
}

fn bad_milestone() -> ProjectsError {
    ProjectsError::Unavailable("malformed milestone row in projects response".to_owned())
}

#[test]
fn http_malformed_project_rows_are_unavailable() {
    let cases: Vec<String> = vec![
        format!(r#"{{"data":[{}]}}"#, PROJ.replace(r#""title":"Alpha","#, "")),
        format!(r#"{{"data":[{}]}}"#, PROJ.replace(r#""version":2,"#, "")),
        format!(
            r#"{{"data":[{}]}}"#,
            PROJ.replace(r#""version":2"#, r#""version":0"#)
        ),
        format!(
            r#"{{"data":[{}]}}"#,
            PROJ.replace(r#""lifecycle_status":"active""#, r#""lifecycle_status":"archived""#)
        ),
        format!(
            r#"{{"data":[{}]}}"#,
            PROJ.replace(r#""updated_at":1768435200000"#, r#""updated_at":"soon""#)
        ),
        r#"{"data":[{"id":"project-9","name":"Alpha","status":"active","owner":"user-1","version":2,"updatedAt":1768435200000}]}"#
            .to_owned(),
        format!(r#"{{"data":[{PROJ},{{"title":"NoId"}}]}}"#),
    ];
    for body in cases {
        let err = run(http(Rec::new(200, &body)).list_projects()).expect_err("must fail");
        assert_eq!(err, bad_project(), "{body}");
    }
    for body in [
        format!(r#"{{"data":{{"items":[{PROJ}]}}}}"#),
        r#"{"data":null}"#.to_owned(),
        r#"{"data":"gone"}"#.to_owned(),
    ] {
        let err = run(http(Rec::new(200, &body)).list_projects()).expect_err("must fail");
        assert_eq!(
            err,
            ProjectsError::Unavailable("malformed project list in projects response".to_owned()),
            "{body}"
        );
    }
}

#[test]
fn http_malformed_milestone_rows_are_unavailable() {
    let cases: Vec<String> = vec![
        format!(r#"{{"data":[{}]}}"#, MS.replace(r#""is_overdue":false,"#, "")),
        format!(
            r#"{{"data":[{}]}}"#,
            MS.replace(r#""depends_on_titles":["Site prep"],"#, "")
        ),
        format!(
            r#"{{"data":[{}]}}"#,
            MS.replace(r#""depends_on_titles":["Site prep"]"#, r#""depends_on_titles":[7]"#)
        ),
        format!(
            r#"{{"data":[{}]}}"#,
            MS.replace(r#""state":"planned""#, r#""state":"open""#)
        ),
        format!(r#"{{"data":[{}]}}"#, MS.replace(r#""owner_name":"Ada","#, "")),
        format!(
            r#"{{"data":[{}]}}"#,
            MS.replace(r#""project_id":"project-1""#, r#""project_id":"project-2""#)
        ),
        format!(r#"{{"data":[{MS},{{"title":"NoId"}}]}}"#),
    ];
    for body in cases {
        let err = run(http(Rec::new(200, &body)).list_milestones("project-1"))
            .expect_err("must fail");
        assert_eq!(err, bad_milestone(), "{body}");
    }
}

#[test]
fn http_milestone_owner_name_null_is_empty_owner() {
    let body = format!(
        r#"{{"data":[{}]}}"#,
        MS.replace(r#""owner_name":"Ada""#, r#""owner_name":null"#)
    );
    let page = run(http(Rec::new(200, &body)).list_milestones("project-1")).expect("page");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].owner, "");
}

#[test]
fn http_get_project_malformed_detail_is_unavailable() {
    let body = format!(r#"{{"data":{}}}"#, PROJ.replace(r#""title":"Alpha","#, ""));
    let err = run(http(Rec::new(200, &body)).get_project("project-1")).expect_err("must fail");
    assert_eq!(err, bad_project());
    let body = format!(r#"{{"data":{PROJ}}}"#);
    let err = run(http(Rec::new(200, &body)).get_project("project-2")).expect_err("must fail");
    assert_eq!(err, bad_project());
    let body = r#"{"data":{"project":{"id":"project-1"}}}"#.to_owned();
    let err = run(http(Rec::new(200, &body)).get_project("project-1")).expect_err("must fail");
    assert_eq!(err, bad_project());
}

#[test]
fn http_get_wbs_malformed_detail_is_unavailable() {
    let bad_wbs = ProjectsError::Unavailable("malformed wbs row in projects response".to_owned());
    let cases: Vec<(String, ProjectsError)> = vec![
        (format!(r#"{{"data":{{"project":{PROJ}}}}}"#), bad_wbs.clone()),
        (r#"{"data":{"milestones":[]}}"#.to_owned(), bad_wbs.clone()),
        (
            format!(r#"{{"data":{{"project":{PROJ},"milestones":"none"}}}}"#),
            bad_wbs,
        ),
        (
            format!(
                r#"{{"data":{{"project":{},"milestones":[{MS}]}}}}"#,
                PROJ.replace(r#""id":"project-1""#, r#""id":"project-9""#)
            ),
            bad_project(),
        ),
        (
            format!(
                r#"{{"data":{{"project":{PROJ},"milestones":[{}]}}}}"#,
                MS.replace(r#""project_id":"project-1""#, r#""project_id":"project-2""#)
            ),
            bad_milestone(),
        ),
    ];
    for (body, want) in cases {
        let err = run(http(Rec::new(200, &body)).get_wbs("project-1")).expect_err("must fail");
        assert_eq!(err, want, "{body}");
    }
}

#[test]
fn http_denied_and_transport_never_empty_or_none() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PACKAGE_REQUIRED","message":"This Project work requires its purchased capability or retained history."}}"#,
    ));
    let err = run(port.list_projects()).expect_err("denied list must fail");
    assert_eq!(
        err,
        ProjectsError::Forbidden(
            "This Project work requires its purchased capability or retained history."
                .to_owned()
        )
    );
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_project("project-1")).expect_err("transport must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_wbs("project-1")).expect_err("transport must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"PROJECT_WBS_SOURCE_INVALID","message":"The current project work structure is invalid."}}"#,
    ));
    let err = run(port.get_wbs("project-1")).expect_err("server error must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("The current project work structure is invalid.".to_owned())
    );
}

fn assert_ctx(headers: &[(String, String)], company: &str, branch: Option<&str>) {
    assert_eq!(header(headers, "x-erpx-context-company"), Some(company));
    assert_eq!(header(headers, "x-erpx-workspace-branch"), branch);
}

#[test]
fn http_context_headers_on_every_read() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"project-1","company_id":"co1","branch_id":null,"department_id":null,"title":"Alpha","description":"Site build","owner_user_id":"user-1","lifecycle_status":"active","version":2,"updated_at":1768435200000}}"#,
    );
    let port = http(rec.clone());
    assert!(run(port.get_project("project-1"))
        .expect("project")
        .is_some());
    assert_ctx(&rec.calls()[0].2, "co1", Some("bkk"));
    assert_eq!(header(&rec.calls()[0].2, "x-erpx-context-assignment"), Some("asg1"));
    assert_eq!(header(&rec.calls()[0].2, "x-erpx-context-revision"), Some("7"));
    assert_eq!(
        header(&rec.calls()[0].2, "x-erpx-context-assignment-version"),
        Some("3")
    );
    assert_eq!(header(&rec.calls()[0].2, "x-erpx-workspace-department"), None);
    let rec = Rec::new(
        200,
        r#"{"data":[{"id":"ms-1","company_id":"co1","project_id":"project-1","parent_milestone_id":null,"ordinal_position":1,"title":"Foundation","description":"Pour slab","due_at":1768435200000,"owner_user_id":"user-1","owner_name":"Ada","state":"planned","is_overdue":false,"version":1,"created_by":"user-1","completed_at":null,"created_at":1768435200000,"updated_at":1768435200000,"depends_on_ids":[],"depends_on_titles":[],"blocked_by_titles":[],"blocked_by_count":0}]}"#,
    );
    let port = http(rec.clone());
    assert_eq!(run(port.list_milestones("project-1")).expect("page").items.len(), 1);
    assert_ctx(&rec.calls()[0].2, "co1", Some("bkk"));
    let rec = Rec::new(
        200,
        r#"{"data":{"project":{"id":"project-1","company_id":"co1","branch_id":null,"department_id":null,"title":"Alpha","description":"Site build","owner_user_id":"user-1","lifecycle_status":"active","version":2,"updated_at":1768435200000},"milestones":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    assert!(run(port.get_wbs("project-1")).expect("wbs").is_some());
    assert_ctx(&rec.calls()[0].2, "co1", Some("bkk"));
    let rec = Rec::new(200, r#"{"data":[{"user_id":"user-1"}]}"#);
    let port = http(rec.clone());
    assert_eq!(run(port.list_members("project-1")).expect("page").items.len(), 1);
    assert_ctx(&rec.calls()[0].2, "co1", Some("bkk"));
}

#[test]
fn http_second_window_context_never_leaks_first_window() {
    let rec_a = Rec::new(200, r#"{"data":[]}"#);
    let port_a = http(rec_a.clone());
    let rec_b = Rec::new(200, r#"{"data":[]}"#);
    let port_b = HttpProjectsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("x-erpx-workspace-branch".to_owned(), "bkk".to_owned())],
        rec_b.clone(),
    )
    .with_context(
        Context::new("co2", "asg9", 11, 5, None, Some("ops".to_owned()))
            .expect("context"),
    );
    assert!(run(port_b.list_projects()).expect("page").items.is_empty());
    let sent_b = &rec_b.calls()[0].2;
    assert_ctx(sent_b, "co2", None);
    assert_eq!(header(sent_b, "x-erpx-context-assignment"), Some("asg9"));
    assert_eq!(header(sent_b, "x-erpx-context-revision"), Some("11"));
    assert_eq!(
        header(sent_b, "x-erpx-workspace-department"),
        Some("ops")
    );
    assert!(run(port_a.list_projects()).expect("page").items.is_empty());
    assert_ctx(&rec_a.calls()[0].2, "co1", Some("bkk"));
    assert_eq!(header(&rec_a.calls()[0].2, "x-erpx-workspace-department"), None);
}

#[test]
fn http_without_context_sends_no_context_headers() {
    let rec = Rec::new(200, r#"{"data":[]}"#);
    let port = HttpProjectsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
            ("x-erpx-context-revision".to_owned(), "7".to_owned()),
            ("x-erpx-workspace-branch".to_owned(), "bkk".to_owned()),
        ],
        rec.clone(),
    );
    assert!(run(port.list_projects()).expect("page").items.is_empty());
    let sent = &rec.calls()[0].2;
    assert_eq!(header(sent, "x-erpx-context-company"), None);
    assert_eq!(header(sent, "x-erpx-context-assignment"), None);
    assert_eq!(header(sent, "x-erpx-context-revision"), None);
    assert_eq!(header(sent, "x-erpx-context-assignment-version"), None);
    assert_eq!(header(sent, "x-erpx-workspace-branch"), None);
    assert_eq!(header(sent, "host"), Some("acme.jesadakorn.com"));
}

#[test]
fn http_save_post_sends_context_and_idempotency_once() {
    let input = SaveProject {
        id: None,
        title: "Alpha build".to_owned(),
        description: "Site build".to_owned(),
        member_user_ids: vec!["user-1".to_owned()],
        expected_version: 0,
    };
    let key = save_command_key(&input);
    let body = format!("{{\"data\":{{\"id\":\"project-{key}\",\"version\":1}}}}");
    let rec = Rec::posting(200, "{}", 200, &body);
    let port: HttpProjectsPort<Rec> = HttpProjectsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            ("content-type".to_owned(), "text/plain".to_owned()),
            ("idempotency-key".to_owned(), "stale".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
        ],
        rec.clone(),
    )
    .with_context(ctx());
    let receipt = run(port.save_project(&input)).expect("receipt");
    assert_eq!(receipt.id, format!("project-{key}"));
    assert_eq!(receipt.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains("Alpha build"));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    let content_types = calls[0]
        .2
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("content-type"))
        .count();
    assert_eq!(content_types, 1);
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    let keys = calls[0]
        .2
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
        .count();
    assert_eq!(keys, 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
}

const LOG_JSON: &str = r#"{"id":"log-1","project_id":"project-1","user_id":"user-2","work_date":"2026-01-14","minutes":480,"state":"submitted","version":1,"reviewed_by":null,"rejection_reason":"","created_at":1768435200000,"updated_at":1768435200000,"is_actor":false,"can_review":true}"#;
const COST_JSON: &str = r#"{"id":"alloc-1","project_id":"project-1","journal_line_id":"line-1","amount_minor":"15000","amount":"150.00","state":"draft","version":1,"created_by":"user-2","approved_by":null,"rejection_reason":"","created_at":1768435200000,"updated_at":1768435200000,"journal_id":"journal-1","journal_number":"JV-7","entry_date":"2026-01-10","currency":"THB","journal_status":"posted","account_code":"5100","account_name":"Site costs","can_review":true,"is_creator":false}"#;

#[test]
fn http_list_work_logs_parse_page_and_context() {
    let body = format!(r#"{{"data":[{LOG_JSON}]}}"#);
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let page = run(port.list_work_logs("project-1")).expect("log page");
    assert_eq!(page.items.len(), 1);
    let found = &page.items[0];
    assert_eq!(found.id, "log-1");
    assert_eq!(found.work_date, "2026-01-14");
    assert_eq!(found.minutes, 480);
    assert!(found.can_review);
    assert!(!found.is_actor);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/work-logs"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    let err = run(http(Rec::new(
        404,
        r#"{"error":{"code":"PROJECT_NOT_FOUND","message":"Project not found."}}"#,
    ))
    .list_work_logs("gone"))
    .expect_err("absent project must fail");
    assert_eq!(err, ProjectsError::NotFound);
}

#[test]
fn http_list_cost_allocations_parse_and_finance_gate() {
    let body = format!(r#"{{"data":[{COST_JSON}]}}"#);
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let page = run(port.list_cost_allocations("project-1")).expect("cost page");
    assert_eq!(page.items.len(), 1);
    let found = &page.items[0];
    assert_eq!(found.amount, "150.00");
    assert_eq!(found.state, "draft");
    assert_eq!(found.currency, "THB");
    assert_eq!(found.journal_number, "JV-7");
    assert!(found.can_review);
    assert!(!found.is_creator);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/cost-allocations"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FINANCE_PERMISSION_REQUIRED","message":"The finance permission is required for project cost actuals."}}"#,
    ));
    let err = run(port.list_cost_allocations("project-1")).expect_err("finance gate must fail");
    assert_eq!(
        err,
        ProjectsError::Forbidden(
            "The finance permission is required for project cost actuals.".to_owned()
        )
    );
    let bad = format!(
        r#"{{"data":[{}]}}"#,
        COST_JSON.replace(r#""amount_minor":"15000""#, r#""amount_minor":15000"#)
    );
    let err = run(http(Rec::new(200, &bad)).list_cost_allocations("project-1"))
        .expect_err("numeric minor must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable(
            "malformed cost allocation row in projects response".to_owned()
        )
    );
}

#[test]
fn http_decide_cost_posts_and_reads_receipt() {
    let input = DecideCost {
        project_id: "project-1".to_owned(),
        allocation_id: "alloc-1".to_owned(),
        action: "reject".to_owned(),
        expected_version: 1,
        reason: "  Amount does not match the journal  ".to_owned(),
        key: "proj-cost-decide-0123456789abcdef0123456789abcdef-v1".to_owned(),
    };
    let rec = Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"alloc-1","version":2,"state":"rejected"}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(port.decide_cost(&input)).expect("decision");
    assert_eq!(receipt.id, "alloc-1");
    assert_eq!(receipt.version, 2);
    assert_eq!(receipt.state, "rejected");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""action":"reject""#));
    assert!(calls[0].0.contains(r#""expectedVersion":1"#));
    assert!(
        calls[0].0.contains(r#""reason":"Amount does not match the journal""#)
    );
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/cost-allocations/alloc-1/decision"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("proj-cost-decide-0123456789abcdef0123456789abcdef-v1")
    );
    let port = http(Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"alloc-1","version":2,"state":"approved"}}"#,
    ));
    let err = run(port.decide_cost(&input)).expect_err("wrong state must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable(
            "malformed cost decision row in projects response".to_owned()
        )
    );
    let rec = Rec::posting(200, "{}", 200, "{}");
    let port = http(rec.clone());
    let mut bad = input.clone();
    bad.reason = " no ".to_owned();
    let err = run(port.decide_cost(&bad)).expect_err("short reason must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Enter a reason of 3 to 2000 characters.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn mock_cost_source_list_then_allocate_and_revise() {
    let mock = Mock::sample();
    let page = run(mock.list_cost_sources("project-1")).expect("source page");
    let rows = cost_source_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "90 · THB");
    assert_eq!(rows[0].sub, "JV-7 · 2026-01-10 · 5100");
    assert_eq!(
        pick_cost_source(&page, "line-1"),
        Pick::Show("line-1".to_owned())
    );
    assert_eq!(
        pick_cost_source(&page, "gone"),
        Pick::Missing("gone".to_owned())
    );
    let found = find_cost_source(&page, "line-1").expect("picked source");
    let key = create_cost_key("0123456789abcdef0123456789abcdef");
    let draft = create_cost_draft("project-1", found, "90", &key).expect("draft");
    let receipt = run(mock.create_cost_allocation(&draft)).expect("create receipt");
    assert_eq!(receipt.id, format!("project-cost-{key}"));
    assert_eq!(receipt.version, 1);
    assert_eq!(receipt.state, "draft");
    let own = CostAllocation {
        id: "alloc-1".to_owned(),
        project_id: "project-1".to_owned(),
        journal_line_id: "line-1".to_owned(),
        amount: "150.00".to_owned(),
        currency: "THB".to_owned(),
        state: "rejected".to_owned(),
        version: 2,
        created_by: "user-1".to_owned(),
        approved_by: String::new(),
        rejection_reason: "Amount does not match the journal".to_owned(),
        entry_date: "2026-01-10".to_owned(),
        journal_number: "JV-7".to_owned(),
        account_code: "5100".to_owned(),
        account_name: "Site costs".to_owned(),
        can_review: false,
        is_creator: true,
    };
    let revise_key = revise_cost_key("0123456789abcdef0123456789abcdef", 2);
    let revise = revise_cost_draft("project-1", &own, "45.50", &revise_key).expect("revise");
    let revised = run(mock.create_cost_allocation(&revise)).expect("revise receipt");
    assert_eq!(revised.id, "alloc-1");
    assert_eq!(revised.version, 3);
    assert_eq!(revised.state, "draft");
    let mut down = Mock::sample();
    down.fail = Some(ProjectsError::Unavailable("down".to_owned()));
    let err = run(down.create_cost_allocation(&draft)).expect_err("create must fail");
    assert_eq!(err, ProjectsError::Unavailable("down".to_owned()));
    let err = run(down.list_cost_sources("project-1")).expect_err("list must fail");
    assert_eq!(err, ProjectsError::Unavailable("down".to_owned()));
}

#[test]
fn http_list_cost_sources_down_never_empty() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_cost_sources("project-1")).expect_err("transport must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"PROJECT_ACTUALS_LANE27_UNAVAILABLE","message":"The native Projects actuals service is unavailable."}}"#,
    ));
    let err = run(port.list_cost_sources("project-1")).expect_err("server error must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("The native Projects actuals service is unavailable.".to_owned())
    );
}

#[test]
fn http_create_cost_sends_context_and_idempotency_once() {
    let input = CreateCost {
        project_id: "project-1".to_owned(),
        source_line_id: "line-1".to_owned(),
        amount: "90".to_owned(),
        expected_version: None,
        expected_id: None,
        key: "proj-cost-new-0123456789abcdef0123456789abcdef".to_owned(),
    };
    let body = format!(
        "{{\"data\":{{\"id\":\"project-cost-{}\",\"version\":1,\"state\":\"draft\"}}}}",
        input.key
    );
    let rec = Rec::posting(200, "{}", 200, &body);
    let port: HttpProjectsPort<Rec> = HttpProjectsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            ("content-type".to_owned(), "text/plain".to_owned()),
            ("idempotency-key".to_owned(), "stale".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
        ],
        rec.clone(),
    )
    .with_context(ctx());
    let receipt = run(port.create_cost_allocation(&input)).expect("receipt");
    assert_eq!(receipt.id, format!("project-cost-{}", input.key));
    assert_eq!(receipt.version, 1);
    assert_eq!(receipt.state, "draft");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""projectId":"project-1""#));
    assert!(calls[0].0.contains(r#""sourceLineId":"line-1""#));
    assert!(calls[0].0.contains(r#""amount":"90""#));
    assert!(!calls[0].0.contains("expectedVersion"));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/cost-allocations"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    let keys = calls[0]
        .2
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
        .count();
    assert_eq!(keys, 1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
}

fn upd_save() -> SaveProject {
    SaveProject {
        id: Some("project-1".to_owned()),
        title: "  Alpha site  ".to_owned(),
        description: "  Pour slab  ".to_owned(),
        member_user_ids: vec!["user-1".to_owned(), "user-2".to_owned()],
        expected_version: 2,
    }
}

fn trans() -> TransitionMilestone {
    TransitionMilestone {
        project_id: "project-1".to_owned(),
        milestone_id: "milestone-1".to_owned(),
        action: "start".to_owned(),
        expected_version: 2,
        reason: "  Kick off foundation  ".to_owned(),
        key: "mile-trans-0123456789abcdef0123456789abcdef-v2".to_owned(),
    }
}

fn new_ms() -> CreateMilestone {
    CreateMilestone {
        project_id: "project-1".to_owned(),
        title: "  Pour slab  ".to_owned(),
        description: "  Ground floor  ".to_owned(),
        due_at: "2026-03-01T00:00:00Z".to_owned(),
        owner_user_id: "user-2".to_owned(),
        reason: "  Scope confirmed  ".to_owned(),
        key: "mile-new-0123456789abcdef0123456789abcdef".to_owned(),
    }
}

fn rev_ms() -> ReviseMilestone {
    ReviseMilestone {
        project_id: "project-1".to_owned(),
        milestone_id: "milestone-1".to_owned(),
        title: "  Pour slab  ".to_owned(),
        description: "  Ground floor  ".to_owned(),
        due_at: "2026-03-01T00:00:00Z".to_owned(),
        owner_user_id: "user-2".to_owned(),
        expected_version: 2,
        reason: "  Scope confirmed  ".to_owned(),
        key: "mile-revise-0123456789abcdef0123456789abcdef-v2".to_owned(),
    }
}

fn save_log() -> SaveWorkLog {
    SaveWorkLog {
        project_id: "project-1".to_owned(),
        work_date: "2026-01-14".to_owned(),
        minutes: 480,
        expected_version: None,
        expected_id: None,
        key: "proj-time-0123456789abcdef0123456789abcdef".to_owned(),
    }
}

fn decide_log() -> DecideWorkLog {
    DecideWorkLog {
        project_id: "project-1".to_owned(),
        log_id: "log-1".to_owned(),
        action: "approve".to_owned(),
        expected_version: 1,
        reason: "  Reviewed against site diary  ".to_owned(),
        key: "proj-time-decide-0123456789abcdef0123456789abcdef-v1".to_owned(),
    }
}

fn decide_cost_w() -> DecideCost {
    DecideCost {
        project_id: "project-1".to_owned(),
        allocation_id: "alloc-1".to_owned(),
        action: "approve".to_owned(),
        expected_version: 1,
        reason: "  Checked against posted journal  ".to_owned(),
        key: "proj-cost-decide-0123456789abcdef0123456789abcdef-v1".to_owned(),
    }
}

fn create_cost_w() -> CreateCost {
    CreateCost {
        project_id: "project-1".to_owned(),
        source_line_id: "line-1".to_owned(),
        amount: "90".to_owned(),
        expected_version: None,
        expected_id: None,
        key: "proj-cost-new-0123456789abcdef0123456789abcdef".to_owned(),
    }
}

#[test]
fn http_save_update_posts_and_reads_receipt() {
    let input = upd_save();
    let key = save_command_key(&input);
    let rec = Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"project-1","version":3}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(port.save_project(&input)).expect("update receipt");
    assert_eq!(receipt.id, "project-1");
    assert_eq!(receipt.version, 3);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""title":"Alpha site""#));
    assert!(calls[0].0.contains(r#""description":"Pour slab""#));
    assert!(calls[0].0.contains(r#""memberUserIds":["user-1","user-2"]"#));
    assert!(calls[0].0.contains(r#""expectedVersion":2"#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
}

#[test]
fn http_save_validates_before_any_request() {
    let rec = Rec::posting(200, "{}", 200, "{}");
    let port = http(rec.clone());
    let mut bad = upd_save();
    bad.title = " x ".to_owned();
    let err = run(port.save_project(&bad)).expect_err("short title must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Enter a title of 2 to 200 characters.".to_owned())
    );
    let mut bad = upd_save();
    bad.expected_version = 0;
    let err = run(port.save_project(&bad)).expect_err("stale version must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Reload the project and try again.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_save_forbidden_and_conflict_never_succeed() {
    let input = upd_save();
    let key = save_command_key(&input);
    let rec = Rec::posting(
        200,
        "{}",
        403,
        r#"{"error":{"code":"PROJECT_OWNER_REQUIRED","message":"Only owner"}}"#,
    );
    let err = run(http(rec.clone()).save_project(&input)).expect_err("denied must fail");
    assert_eq!(err, ProjectsError::Forbidden("Only owner".to_owned()));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert!(!retryable(&err));
    let rec = Rec::posting(
        200,
        "{}",
        409,
        r#"{"error":{"code":"PROJECT_SOURCE_CHANGED","message":"Reload it"}}"#,
    );
    let err = run(http(rec).save_project(&input)).expect_err("conflict must fail");
    assert_eq!(err, ProjectsError::Conflict("Reload it".to_owned()));
}

#[test]
fn http_save_result_unknown_retries_with_same_key() {
    let input = upd_save();
    let key = save_command_key(&input);
    let rec = Rec::post_down("connection dropped mid-write");
    let err = run(http(rec.clone()).save_project(&input)).expect_err("lost reply must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("connection dropped mid-write".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let rec = Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"project-1","version":3}}"#,
    );
    let receipt = run(http(rec.clone()).save_project(&input)).expect("retry receipt");
    assert_eq!(receipt.id, "project-1");
    assert_eq!(receipt.version, 3);
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(key.as_str())
    );
    let err = run(http(Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"project-2","version":3}}"#,
    ))
    .save_project(&input))
    .expect_err("wrong receipt id must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("malformed save row in projects response".to_owned())
    );
}

#[test]
fn http_transition_posts_and_reads_receipt() {
    let input = trans();
    let rec = Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"milestone-1","version":3,"state":"in_progress"}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(port.transition_milestone(&input)).expect("transition receipt");
    assert_eq!(receipt.id, "milestone-1");
    assert_eq!(receipt.version, 3);
    assert_eq!(receipt.state, "in_progress");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""action":"start""#));
    assert!(calls[0].0.contains(r#""expectedVersion":2"#));
    assert!(calls[0].0.contains(r#""reason":"Kick off foundation""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/milestones/milestone-1/transition"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
}

#[test]
fn http_transition_validates_before_any_request() {
    let rec = Rec::posting(200, "{}", 200, "{}");
    let port = http(rec.clone());
    let mut bad = trans();
    bad.reason = " x ".to_owned();
    let err = run(port.transition_milestone(&bad)).expect_err("short reason must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Enter a reason of 3 to 2000 characters.".to_owned())
    );
    let mut bad = trans();
    bad.action = "pause".to_owned();
    let err = run(port.transition_milestone(&bad)).expect_err("bad action must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Choose a supported milestone transition.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_transition_forbidden_conflict_and_missing_never_succeed() {
    let input = trans();
    let rec = Rec::posting(
        200,
        "{}",
        403,
        r#"{"error":{"code":"PROJECT_OWNER_REQUIRED","message":"Only owner"}}"#,
    );
    let err = run(http(rec.clone()).transition_milestone(&input)).expect_err("denied must fail");
    assert_eq!(err, ProjectsError::Forbidden("Only owner".to_owned()));
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let err = run(http(Rec::posting(
        200,
        "{}",
        409,
        r#"{"error":{"code":"PROJECT_MILESTONE_CHANGED","message":"Reload it"}}"#,
    ))
    .transition_milestone(&input))
    .expect_err("conflict must fail");
    assert_eq!(err, ProjectsError::Conflict("Reload it".to_owned()));
    let err = run(http(Rec::posting(
        200,
        "{}",
        404,
        r#"{"error":{"code":"PROJECT_MILESTONE_NOT_FOUND","message":"Gone"}}"#,
    ))
    .transition_milestone(&input))
    .expect_err("missing must fail");
    assert_eq!(err, ProjectsError::NotFound);
}

#[test]
fn http_transition_result_unknown_retries_with_same_key() {
    let input = trans();
    let rec = Rec::post_down("connection dropped mid-write");
    let err = run(http(rec.clone()).transition_milestone(&input))
        .expect_err("lost reply must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("connection dropped mid-write".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let rec = Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"milestone-1","version":3,"state":"in_progress"}}"#,
    );
    let receipt = run(http(rec.clone()).transition_milestone(&input)).expect("retry receipt");
    assert_eq!(receipt.state, "in_progress");
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let err = run(http(Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"milestone-1","version":3,"state":"completed"}}"#,
    ))
    .transition_milestone(&input))
    .expect_err("wrong receipt state must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable(
            "malformed milestone transition row in projects response".to_owned()
        )
    );
}

#[test]
fn http_create_milestone_posts_and_reads_receipt() {
    let input = new_ms();
    let want_id = format!("milestone-{}", input.key);
    let body = format!(r#"{{"data":{{"id":"{want_id}","version":1}}}}"#);
    let rec = Rec::posting(200, "{}", 200, &body);
    let port = http(rec.clone());
    let receipt = run(port.create_milestone(&input)).expect("create receipt");
    assert_eq!(receipt.id, want_id);
    assert_eq!(receipt.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""title":"Pour slab""#));
    assert!(calls[0].0.contains(r#""description":"Ground floor""#));
    assert!(calls[0].0.contains(r#""dueAt":"2026-03-01T00:00:00Z""#));
    assert!(calls[0].0.contains(r#""ownerUserId":"user-2""#));
    assert!(calls[0].0.contains(r#""reason":"Scope confirmed""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/milestones"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
}

#[test]
fn http_create_milestone_validates_before_any_request() {
    let rec = Rec::posting(200, "{}", 200, "{}");
    let port = http(rec.clone());
    let mut bad = new_ms();
    bad.due_at = "2026-02-30T00:00:00Z".to_owned();
    let err = run(port.create_milestone(&bad)).expect_err("bad due must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Enter a valid due date.".to_owned())
    );
    let mut bad = new_ms();
    bad.title = " x ".to_owned();
    let err = run(port.create_milestone(&bad)).expect_err("short title must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Enter a title of 2 to 200 characters.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_create_milestone_forbidden_conflict_and_missing_never_succeed() {
    let input = new_ms();
    let rec = Rec::posting(
        200,
        "{}",
        403,
        r#"{"error":{"code":"PROJECT_OWNER_REQUIRED","message":"Only owner"}}"#,
    );
    let err = run(http(rec.clone()).create_milestone(&input)).expect_err("denied must fail");
    assert_eq!(err, ProjectsError::Forbidden("Only owner".to_owned()));
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let err = run(http(Rec::posting(
        200,
        "{}",
        409,
        r#"{"error":{"code":"PROJECT_SOURCE_CHANGED","message":"Reload it"}}"#,
    ))
    .create_milestone(&input))
    .expect_err("conflict must fail");
    assert_eq!(err, ProjectsError::Conflict("Reload it".to_owned()));
    let err = run(http(Rec::posting(
        200,
        "{}",
        404,
        r#"{"error":{"code":"PROJECT_NOT_FOUND","message":"Gone"}}"#,
    ))
    .create_milestone(&input))
    .expect_err("missing must fail");
    assert_eq!(err, ProjectsError::NotFound);
}

#[test]
fn http_create_milestone_result_unknown_retries_with_same_key() {
    let input = new_ms();
    let want_id = format!("milestone-{}", input.key);
    let rec = Rec::post_down("connection dropped mid-write");
    let err = run(http(rec.clone()).create_milestone(&input))
        .expect_err("lost reply must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("connection dropped mid-write".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let body = format!(r#"{{"data":{{"id":"{want_id}","version":1}}}}"#);
    let rec = Rec::posting(200, "{}", 200, &body);
    let receipt = run(http(rec.clone()).create_milestone(&input)).expect("retry receipt");
    assert_eq!(receipt.id, want_id);
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let err = run(http(Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"milestone-other","version":1}}"#,
    ))
    .create_milestone(&input))
    .expect_err("wrong receipt id must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable(
            "malformed milestone create row in projects response".to_owned()
        )
    );
}

#[test]
fn http_revise_milestone_posts_and_reads_receipt() {
    let input = rev_ms();
    let rec = Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"milestone-1","version":3}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(port.revise_milestone(&input)).expect("revise receipt");
    assert_eq!(receipt.id, "milestone-1");
    assert_eq!(receipt.version, 3);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""title":"Pour slab""#));
    assert!(calls[0].0.contains(r#""dueAt":"2026-03-01T00:00:00Z""#));
    assert!(calls[0].0.contains(r#""ownerUserId":"user-2""#));
    assert!(calls[0].0.contains(r#""expectedVersion":2"#));
    assert!(calls[0].0.contains(r#""reason":"Scope confirmed""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/milestones/milestone-1"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
}

#[test]
fn http_revise_milestone_validates_before_any_request() {
    let rec = Rec::posting(200, "{}", 200, "{}");
    let port = http(rec.clone());
    let mut bad = rev_ms();
    bad.expected_version = 0;
    let err = run(port.revise_milestone(&bad)).expect_err("bad version must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Reload the milestone and try again.".to_owned())
    );
    let mut bad = rev_ms();
    bad.key = "short".to_owned();
    let err = run(port.revise_milestone(&bad)).expect_err("bad key must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Reload the milestone and try again.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_revise_milestone_forbidden_conflict_and_missing_never_succeed() {
    let input = rev_ms();
    let rec = Rec::posting(
        200,
        "{}",
        403,
        r#"{"error":{"code":"PROJECT_OWNER_REQUIRED","message":"Only owner"}}"#,
    );
    let err = run(http(rec.clone()).revise_milestone(&input)).expect_err("denied must fail");
    assert_eq!(err, ProjectsError::Forbidden("Only owner".to_owned()));
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let err = run(http(Rec::posting(
        200,
        "{}",
        409,
        r#"{"error":{"code":"PROJECT_MILESTONE_CHANGED","message":"Reload it"}}"#,
    ))
    .revise_milestone(&input))
    .expect_err("conflict must fail");
    assert_eq!(err, ProjectsError::Conflict("Reload it".to_owned()));
    let err = run(http(Rec::posting(
        200,
        "{}",
        404,
        r#"{"error":{"code":"PROJECT_MILESTONE_NOT_FOUND","message":"Gone"}}"#,
    ))
    .revise_milestone(&input))
    .expect_err("missing must fail");
    assert_eq!(err, ProjectsError::NotFound);
}

#[test]
fn http_revise_milestone_result_unknown_retries_with_same_key() {
    let input = rev_ms();
    let rec = Rec::post_down("connection dropped mid-write");
    let err = run(http(rec.clone()).revise_milestone(&input))
        .expect_err("lost reply must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("connection dropped mid-write".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let rec = Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"milestone-1","version":3}}"#,
    );
    let receipt = run(http(rec.clone()).revise_milestone(&input)).expect("retry receipt");
    assert_eq!(receipt.version, 3);
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let err = run(http(Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"milestone-1","version":3,"state":"in_progress"}}"#,
    ))
    .revise_milestone(&input))
    .expect_err("stateful receipt must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable(
            "malformed milestone revise row in projects response".to_owned()
        )
    );
}

#[test]
fn http_save_work_log_posts_new_and_revise_receipts() {
    let input = save_log();
    let want_id = format!("project-time-{}", input.key);
    let body = format!(
        r#"{{"data":{{"id":"{want_id}","version":1,"state":"submitted"}}}}"#
    );
    let rec = Rec::posting(200, "{}", 200, &body);
    let port = http(rec.clone());
    let receipt = run(port.save_work_log(&input)).expect("new log receipt");
    assert_eq!(receipt.id, want_id);
    assert_eq!(receipt.version, 1);
    assert_eq!(receipt.state, "submitted");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""workDate":"2026-01-14""#));
    assert!(calls[0].0.contains(r#""minutes":480"#));
    assert!(!calls[0].0.contains("expectedVersion"));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/work-logs"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let mut revise = save_log();
    revise.expected_id = Some("log-9".to_owned());
    revise.expected_version = Some(2);
    let rec = Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"log-9","version":3,"state":"submitted"}}"#,
    );
    let receipt = run(http(rec.clone()).save_work_log(&revise)).expect("revise receipt");
    assert_eq!(receipt.id, "log-9");
    assert_eq!(receipt.version, 3);
    assert_eq!(receipt.state, "submitted");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.contains(r#""expectedVersion":2"#));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(revise.key.as_str())
    );
}

#[test]
fn http_save_work_log_validates_before_any_request() {
    let rec = Rec::posting(200, "{}", 200, "{}");
    let port = http(rec.clone());
    let mut bad = save_log();
    bad.minutes = 0;
    let err = run(port.save_work_log(&bad)).expect_err("bad minutes must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Enter minutes between 1 and 1440.".to_owned())
    );
    let mut bad = save_log();
    bad.work_date = "2026-02-30".to_owned();
    let err = run(port.save_work_log(&bad)).expect_err("bad date must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Enter a valid work date.".to_owned())
    );
    let mut bad = save_log();
    bad.expected_id = Some("log-9".to_owned());
    let err = run(port.save_work_log(&bad)).expect_err("half revision must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Reload the time entry and try again.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_save_work_log_forbidden_and_conflict_never_succeed() {
    let input = save_log();
    let rec = Rec::posting(
        200,
        "{}",
        403,
        r#"{"error":{"code":"PROJECT_TIME_WRITE_FORBIDDEN","message":"Only active project members can log time."}}"#,
    );
    let err = run(http(rec.clone()).save_work_log(&input)).expect_err("denied must fail");
    assert_eq!(
        err,
        ProjectsError::Forbidden("Only active project members can log time.".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let err = run(http(Rec::posting(
        200,
        "{}",
        409,
        r#"{"error":{"code":"PROJECT_TIME_CHANGED","message":"This time entry changed. Reload and try again."}}"#,
    ))
    .save_work_log(&input))
    .expect_err("conflict must fail");
    assert_eq!(
        err,
        ProjectsError::Conflict(
            "This time entry changed. Reload and try again.".to_owned()
        )
    );
}

#[test]
fn http_save_work_log_result_unknown_retries_with_same_key() {
    let input = save_log();
    let want_id = format!("project-time-{}", input.key);
    let rec = Rec::post_down("connection dropped mid-write");
    let err = run(http(rec.clone()).save_work_log(&input))
        .expect_err("lost reply must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("connection dropped mid-write".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let body = format!(
        r#"{{"data":{{"id":"{want_id}","version":1,"state":"submitted"}}}}"#
    );
    let rec = Rec::posting(200, "{}", 200, &body);
    let receipt = run(http(rec.clone()).save_work_log(&input)).expect("retry receipt");
    assert_eq!(receipt.id, want_id);
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let bad = format!(
        r#"{{"data":{{"id":"{want_id}","version":1,"state":"approved"}}}}"#
    );
    let err = run(http(Rec::posting(200, "{}", 200, &bad)).save_work_log(&input))
        .expect_err("wrong receipt state must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable(
            "malformed work log save row in projects response".to_owned()
        )
    );
}

#[test]
fn http_decide_work_log_posts_and_reads_receipt() {
    let input = decide_log();
    let rec = Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"log-1","version":2,"state":"approved"}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(port.decide_work_log(&input)).expect("decision receipt");
    assert_eq!(receipt.id, "log-1");
    assert_eq!(receipt.version, 2);
    assert_eq!(receipt.state, "approved");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""action":"approve""#));
    assert!(calls[0].0.contains(r#""expectedVersion":1"#));
    assert!(calls[0].0.contains(r#""reason":"Reviewed against site diary""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/work-logs/log-1/decision"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
}

#[test]
fn http_decide_work_log_validates_before_any_request() {
    let rec = Rec::posting(200, "{}", 200, "{}");
    let port = http(rec.clone());
    let mut bad = decide_log();
    bad.action = "cancel".to_owned();
    let err = run(port.decide_work_log(&bad)).expect_err("bad action must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Choose approve or reject.".to_owned())
    );
    let mut bad = decide_log();
    bad.reason = " no ".to_owned();
    let err = run(port.decide_work_log(&bad)).expect_err("short reason must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Enter a reason of 3 to 2000 characters.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_decide_work_log_forbidden_and_conflict_never_succeed() {
    let input = decide_log();
    let rec = Rec::posting(
        200,
        "{}",
        403,
        r#"{"error":{"code":"PROJECT_TIME_REVIEW_FORBIDDEN","message":"Only the project owner can review time entries."}}"#,
    );
    let err = run(http(rec.clone()).decide_work_log(&input)).expect_err("denied must fail");
    assert_eq!(
        err,
        ProjectsError::Forbidden(
            "Only the project owner can review time entries.".to_owned()
        )
    );
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let err = run(http(Rec::posting(
        200,
        "{}",
        409,
        r#"{"error":{"code":"PROJECT_TIME_CHANGED","message":"This time entry changed. Reload and try again."}}"#,
    ))
    .decide_work_log(&input))
    .expect_err("conflict must fail");
    assert_eq!(
        err,
        ProjectsError::Conflict(
            "This time entry changed. Reload and try again.".to_owned()
        )
    );
}

#[test]
fn http_decide_work_log_result_unknown_retries_with_same_key() {
    let input = decide_log();
    let rec = Rec::post_down("connection dropped mid-write");
    let err = run(http(rec.clone()).decide_work_log(&input))
        .expect_err("lost reply must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("connection dropped mid-write".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let rec = Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"log-1","version":2,"state":"approved"}}"#,
    );
    let receipt = run(http(rec.clone()).decide_work_log(&input)).expect("retry receipt");
    assert_eq!(receipt.state, "approved");
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let err = run(http(Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"log-1","version":2,"state":"rejected"}}"#,
    ))
    .decide_work_log(&input))
    .expect_err("wrong receipt state must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable(
            "malformed work log decision row in projects response".to_owned()
        )
    );
}

#[test]
fn http_decide_cost_forbidden_and_conflict_never_succeed() {
    let input = decide_cost_w();
    let rec = Rec::posting(
        200,
        "{}",
        403,
        r#"{"error":{"code":"FINANCE_PERMISSION_REQUIRED","message":"The finance permission is required to approve project costs."}}"#,
    );
    let err = run(http(rec.clone()).decide_cost(&input)).expect_err("denied must fail");
    assert_eq!(
        err,
        ProjectsError::Forbidden(
            "The finance permission is required to approve project costs.".to_owned()
        )
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/cost-allocations/alloc-1/decision"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let err = run(http(Rec::posting(
        200,
        "{}",
        409,
        r#"{"error":{"code":"PROJECT_COST_REVIEW_STALE","message":"This allocation changed. Reload and try again."}}"#,
    ))
    .decide_cost(&input))
    .expect_err("conflict must fail");
    assert_eq!(
        err,
        ProjectsError::Conflict(
            "This allocation changed. Reload and try again.".to_owned()
        )
    );
}

#[test]
fn http_decide_cost_validates_action_before_any_request() {
    let rec = Rec::posting(200, "{}", 200, "{}");
    let port = http(rec.clone());
    let mut bad = decide_cost_w();
    bad.action = "hold".to_owned();
    let err = run(port.decide_cost(&bad)).expect_err("bad action must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Choose approve or reject.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_decide_cost_result_unknown_retries_with_same_key() {
    let input = decide_cost_w();
    let rec = Rec::post_down("connection dropped mid-write");
    let err = run(http(rec.clone()).decide_cost(&input)).expect_err("lost reply must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("connection dropped mid-write".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let rec = Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"alloc-1","version":2,"state":"approved"}}"#,
    );
    let receipt = run(http(rec.clone()).decide_cost(&input)).expect("retry receipt");
    assert_eq!(receipt.id, "alloc-1");
    assert_eq!(receipt.state, "approved");
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
}

#[test]
fn http_create_cost_revise_posts_and_reads_receipt() {
    let mut input = create_cost_w();
    input.amount = "45.50".to_owned();
    input.expected_id = Some("alloc-1".to_owned());
    input.expected_version = Some(2);
    input.key = "proj-cost-revise-0123456789abcdef0123456789abcdef-v2".to_owned();
    let rec = Rec::posting(
        200,
        "{}",
        200,
        r#"{"data":{"id":"alloc-1","version":3,"state":"draft"}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(port.create_cost_allocation(&input)).expect("revise receipt");
    assert_eq!(receipt.id, "alloc-1");
    assert_eq!(receipt.version, 3);
    assert_eq!(receipt.state, "draft");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""projectId":"project-1""#));
    assert!(calls[0].0.contains(r#""sourceLineId":"line-1""#));
    assert!(calls[0].0.contains(r#""amount":"45.50""#));
    assert!(calls[0].0.contains(r#""expectedVersion":2"#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/projects/project-1/cost-allocations"
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
}

#[test]
fn http_create_cost_validates_before_any_request() {
    let rec = Rec::posting(200, "{}", 200, "{}");
    let port = http(rec.clone());
    let mut bad = create_cost_w();
    bad.amount = "0".to_owned();
    let err = run(port.create_cost_allocation(&bad)).expect_err("zero amount must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid(
            "Enter an amount greater than zero with up to two decimals.".to_owned()
        )
    );
    let mut bad = create_cost_w();
    bad.expected_id = Some("alloc-1".to_owned());
    let err = run(port.create_cost_allocation(&bad)).expect_err("half revision must fail");
    assert_eq!(
        err,
        ProjectsError::Invalid("Reload the cost allocation and try again.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_create_cost_forbidden_and_conflict_never_succeed() {
    let input = create_cost_w();
    let rec = Rec::posting(
        200,
        "{}",
        403,
        r#"{"error":{"code":"FINANCE_PERMISSION_REQUIRED","message":"The finance permission is required to allocate project costs."}}"#,
    );
    let err = run(http(rec.clone()).create_cost_allocation(&input))
        .expect_err("denied must fail");
    assert_eq!(
        err,
        ProjectsError::Forbidden(
            "The finance permission is required to allocate project costs.".to_owned()
        )
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    assert_ctx(&calls[0].2, "co1", Some("bkk"));
    let err = run(http(Rec::posting(
        200,
        "{}",
        409,
        r#"{"error":{"code":"PROJECT_COST_ALLOCATION_STALE","message":"This expense line changed. Reload and try again."}}"#,
    ))
    .create_cost_allocation(&input))
    .expect_err("conflict must fail");
    assert_eq!(
        err,
        ProjectsError::Conflict(
            "This expense line changed. Reload and try again.".to_owned()
        )
    );
}

#[test]
fn http_create_cost_result_unknown_retries_with_same_key() {
    let input = create_cost_w();
    let want_id = format!("project-cost-{}", input.key);
    let rec = Rec::post_down("connection dropped mid-write");
    let err = run(http(rec.clone()).create_cost_allocation(&input))
        .expect_err("lost reply must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable("connection dropped mid-write".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let body = format!(
        r#"{{"data":{{"id":"{want_id}","version":1,"state":"draft"}}}}"#
    );
    let rec = Rec::posting(200, "{}", 200, &body);
    let receipt = run(http(rec.clone()).create_cost_allocation(&input)).expect("retry receipt");
    assert_eq!(receipt.id, want_id);
    assert_eq!(
        header(&rec.calls()[0].2, "idempotency-key"),
        Some(input.key.as_str())
    );
    let bad = format!(
        r#"{{"data":{{"id":"{want_id}","version":1,"state":"approved"}}}}"#
    );
    let err = run(http(Rec::posting(200, "{}", 200, &bad)).create_cost_allocation(&input))
        .expect_err("wrong receipt state must fail");
    assert_eq!(
        err,
        ProjectsError::Unavailable(
            "malformed cost allocation create row in projects response".to_owned()
        )
    );
}
