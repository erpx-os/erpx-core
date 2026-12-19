use std::sync::Arc;

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::*;
use erpx_service_product_ui::port::{
    Card, CollabPage, DispatchRoster, Exception, ExceptionDetail, ExceptionPage, Fut, Job,
    JobDetail, JobPage, OpenContext, Person, Policy, Relation, ServiceError, ServicePort,
    Support, SupportDetail,
};
use erpx_service_product_ui::screens::{
    CollaborationList, ExceptionList, ExceptionRecord, JobList, JobRecord, ServiceHome,
    SupportRecord,
};

#[derive(Clone)]
struct Port(Arc<dyn ServicePort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, PartialEq, Props)]
struct RootProps {
    port: Port,
    holding_slug: String,
    id: String,
}

fn home_root(props: RootProps) -> Element {
    ServiceHome(props.port.0, props.holding_slug)
}

fn job_list_root(props: RootProps) -> Element {
    JobList(props.port.0, props.holding_slug)
}

fn job_record_root(props: RootProps) -> Element {
    JobRecord(props.port.0, props.holding_slug, props.id)
}

fn exception_list_root(props: RootProps) -> Element {
    ExceptionList(props.port.0, props.holding_slug)
}

fn exception_record_root(props: RootProps) -> Element {
    ExceptionRecord(props.port.0, props.holding_slug, props.id)
}

fn support_record_root(props: RootProps) -> Element {
    SupportRecord(props.port.0, props.holding_slug, props.id)
}

fn collaboration_root(props: RootProps) -> Element {
    CollaborationList(props.port.0, props.holding_slug)
}

#[derive(Default)]
struct Rendered {
    texts: Vec<String>,
    tags: Vec<String>,
}

impl Rendered {
    fn has(&self, needle: &str) -> bool {
        self.texts.iter().any(|text| text.contains(needle))
    }

    fn short_texts(&self) -> Vec<&str> {
        self.texts
            .iter()
            .map(String::as_str)
            .filter(|text| text.len() <= 160)
            .collect()
    }
}

fn collect(out: &mut Rendered, mutations: &Mutations) {
    for edit in &mutations.edits {
        match edit {
            Mutation::CreateText { value } | Mutation::SetText { value } => {
                out.texts.push(value.clone());
            }
            Mutation::CreateElement { tag, .. } => out.tags.push(tag.clone()),
            Mutation::SetAttribute {
                value: AttributeValue::Text(value),
                ..
            } => out.texts.push(value.clone()),
            _ => {}
        }
    }
}

fn render<P: Clone + PartialEq + 'static>(root: fn(P) -> Element, props: P) -> Rendered {
    let mut dom = VirtualDom::new_with_props(root, props);
    let mut out = Rendered::default();
    collect(&mut out, &dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect(&mut out, &mutations);
        if done {
            break;
        }
    }
    out
}

fn assert_has(rendered: &Rendered, needle: &str) {
    assert!(
        rendered.has(needle),
        "missing {needle:?} in texts {:?} tags {:?}",
        rendered.short_texts(),
        rendered.tags
    );
}

fn assert_lacks(rendered: &Rendered, needle: &str) {
    assert!(
        !rendered.has(needle),
        "unexpected {needle:?} in texts {:?} tags {:?}",
        rendered.short_texts(),
        rendered.tags
    );
}

fn props(fake: Fake, id: &str) -> RootProps {
    RootProps {
        port: Port(Arc::new(fake)),
        holding_slug: "acme".to_owned(),
        id: id.to_owned(),
    }
}

fn job(
    id: &str,
    issue: &str,
    site: &str,
    status: &str,
    technician: &str,
    scheduled_at: Option<i64>,
    version: i64,
) -> Job {
    Job {
        id: id.to_owned(),
        issue: issue.to_owned(),
        site: site.to_owned(),
        status: status.to_owned(),
        technician: technician.to_owned(),
        scheduled_at,
        version,
        exception_reason: String::new(),
        can_work: true,
        can_release_billing: false,
    }
}

#[derive(Clone)]
struct Fake {
    jobs: Vec<Job>,
    exceptions: Vec<Exception>,
    people: Vec<Person>,
    policies: Vec<Policy>,
    supports: Vec<SupportDetail>,
    relations: Vec<Relation>,
    cards: Vec<Card>,
    can_write: bool,
    can_review: bool,
    fail: Option<ServiceError>,
}

impl Fake {
    fn sample() -> Self {
        Self {
            jobs: vec![
                job("job1", "Compressor fault", "Plant 2", "open", "tech1", Some(1_700_003_600_000), 3),
                job("job2", "Pump leak", "Depot", "scheduled", "tech2", None, 1),
                job("job3", "Aircon inspection", "Office", "in_visit", "tech1", Some(1_700_003_600_000), 2),
            ],
            exceptions: vec![Exception {
                id: "exc1".to_owned(),
                title: "Visit overdue".to_owned(),
                issue: "No visit recorded".to_owned(),
                status: "open".to_owned(),
                priority: "high".to_owned(),
                area: "field_service".to_owned(),
                source_id: "job1".to_owned(),
                version: 2,
                resolved_by: None,
            }],
            people: vec![Person {
                id: "tech1".to_owned(),
                name: "Tech One".to_owned(),
            }],
            policies: vec![Policy {
                id: "pol1".to_owned(),
                name: "Field response".to_owned(),
                area: "field".to_owned(),
                version: 2,
            }],
            supports: vec![SupportDetail {
                support: Support {
                    id: "t1".to_owned(),
                    title: "Gate locked".to_owned(),
                    issue: "Gate locked on arrival".to_owned(),
                    status: "open".to_owned(),
                    source_kind: "field_service".to_owned(),
                    version: 2,
                },
                managed_in_field_service: true,
                history: vec![serde_json::json!({"action": "opened", "id": "sh1"})],
            }],
            relations: vec![Relation {
                id: "rel1".to_owned(),
                source_type: "field_service_order".to_owned(),
                source_id: "job1".to_owned(),
                target_type: "support_ticket".to_owned(),
                target_id: "t1".to_owned(),
                relation: "related".to_owned(),
                status: "active".to_owned(),
                version: 1,
            }],
            cards: vec![Card {
                id: "card1".to_owned(),
                title: "Confirm site access".to_owned(),
                status: "open".to_owned(),
                source_id: "job1".to_owned(),
                source_title: "Compressor fault".to_owned(),
                source_href: "/field-service/job1".to_owned(),
                owner_id: "tech1".to_owned(),
                owner_name: Some("Tech One".to_owned()),
                owner_eligible: true,
                due_at: 1_800_000_000_000,
                version: 2,
                completion_evidence: None,
            }],
            can_write: true,
            can_review: true,
            fail: None,
        }
    }

    fn empty() -> Self {
        let mut fake = Self::sample();
        fake.jobs.clear();
        fake.exceptions.clear();
        fake.supports.clear();
        fake.relations.clear();
        fake.cards.clear();
        fake
    }

    fn failing(error: ServiceError) -> Self {
        let mut fake = Self::sample();
        fake.fail = Some(error);
        fake
    }

    fn read_only() -> Self {
        let mut fake = Self::sample();
        fake.can_write = false;
        fake.can_review = false;
        fake
    }

    fn ready<'a, T: std::marker::Send + 'a>(&'a self, value: T) -> Fut<'a, T> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(value),
            }
        })
    }
}

impl ServicePort for Fake {
    fn list_jobs<'a>(&'a self) -> Fut<'a, JobPage> {
        self.ready(JobPage {
            items: self.jobs.clone(),
        })
    }

    fn get_job<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Job>> {
        let found = self.jobs.iter().find(|job| job.id == id).cloned();
        self.ready(found)
    }

    fn list_exceptions<'a>(&'a self) -> Fut<'a, ExceptionPage> {
        self.ready(ExceptionPage {
            items: self.exceptions.clone(),
        })
    }

    fn get_exception<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Exception>> {
        let found = self.exceptions.iter().find(|exc| exc.id == id).cloned();
        self.ready(found)
    }

    fn get_job_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<JobDetail>> {
        let found = self.jobs.iter().find(|job| job.id == id).cloned();
        self.ready(found.map(|job| JobDetail {
            job,
            can_use_parts: true,
            can_edit_visit_files: false,
            parts: vec![serde_json::json!({"title": "Valve kit", "status": "reserved"})],
            consumptions: Vec::new(),
            history: vec![serde_json::json!({"action": "opened", "id": "h1"})],
            stock: vec![serde_json::json!({
                "warehouse_id": "wh1",
                "product_id": "p1",
                "sku": "VLV-1",
                "product_name": "Valve",
                "warehouse_name": "Main",
                "unit": "pcs",
                "available_milli": 2500
            })],
            lots: Vec::new(),
            billing: None,
        }))
    }

    fn dispatch_roster<'a>(&'a self) -> Fut<'a, DispatchRoster> {
        self.ready(DispatchRoster {
            people: self.people.clone(),
            can_write: self.can_write,
        })
    }

    fn get_exception_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<ExceptionDetail>> {
        let found = self.exceptions.iter().find(|exc| exc.id == id).cloned();
        self.ready(found.map(|exception| ExceptionDetail {
            exception,
            owner_id: Some("tech1".to_owned()),
            policy_id: Some("pol1".to_owned()),
            actor_id: Some("tech1".to_owned()),
            can_write: self.can_write,
            can_review: self.can_review,
            history: vec![serde_json::json!({"action": "raised", "id": "eh1"})],
            source: serde_json::json!({
                "kind": "field_service_order",
                "title": "Compressor fault",
                "status": "open",
                "version": 3,
                "id": "job1"
            }),
        }))
    }

    fn get_support<'a>(&'a self, id: &'a str) -> Fut<'a, Option<SupportDetail>> {
        let found = self
            .supports
            .iter()
            .find(|detail| detail.support.id == id)
            .cloned();
        self.ready(found)
    }

    fn open_context<'a>(&'a self) -> Fut<'a, OpenContext> {
        self.ready(OpenContext {
            policies: self.policies.clone(),
            people: self.people.clone(),
            can_write: self.can_write,
        })
    }

    fn list_collaboration<'a>(&'a self) -> Fut<'a, CollabPage> {
        self.ready(CollabPage {
            relations: self.relations.clone(),
            cards: self.cards.clone(),
            people: self.people.clone(),
            can_write: self.can_write,
            can_review: self.can_review,
        })
    }
}

#[test]
fn service_home_renders_tiles() {
    let rendered = render(home_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Service · acme");
    assert_has(&rendered, "Service home");
    assert_has(&rendered, "Jobs");
    assert_has(&rendered, "Exceptions");
    assert_has(&rendered, "Awaiting scheduling");
    assert_has(&rendered, "Ready to dispatch");
    assert_has(&rendered, "Dispatched");
    assert_has(&rendered, "First page");
    assert_has(&rendered, "3");
    assert_has(&rendered, "1");
}

#[test]
fn service_home_empty_shows_zero_tiles() {
    let rendered = render(home_root, props(Fake::empty(), ""));
    assert_has(&rendered, "Service home");
    assert_has(&rendered, "Jobs");
    assert_has(&rendered, "Exceptions");
    assert_has(&rendered, "First page");
    assert_has(&rendered, "0");
    assert_lacks(&rendered, "Compressor fault");
}

#[test]
fn service_home_unavailable_shows_error_tile() {
    let rendered = render(
        home_root,
        props(
            Fake::failing(ServiceError::Unavailable("service store is down".to_owned())),
            "",
        ),
    );
    assert_has(&rendered, "service store is down");
    assert_has(&rendered, "Jobs");
    assert_lacks(&rendered, "First page");
}

#[test]
fn service_home_unauthorized_shows_sign_in_tile() {
    let rendered = render(
        home_root,
        props(Fake::failing(ServiceError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "First page");
}

#[test]
fn job_list_renders_rows_and_queues() {
    let rendered = render(job_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Service · acme");
    assert_has(&rendered, "Jobs");
    assert_has(&rendered, "Compressor fault");
    assert_has(&rendered, "Plant 2 · tech1");
    assert_has(&rendered, "open");
    assert_has(&rendered, "Pump leak");
    assert_has(&rendered, "Depot · tech2");
    assert_has(&rendered, "scheduled");
    assert_has(&rendered, "Aircon inspection");
    assert_has(&rendered, "in_visit");
    assert_has(&rendered, "Search jobs");
    assert_has(&rendered, "All (3)");
    assert_has(&rendered, "Open (1)");
    assert_has(&rendered, "Scheduled (1)");
    assert_has(&rendered, "Other (1)");
    assert_has(&rendered, "3 of 3 jobs");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn job_list_empty_shows_empty_state() {
    let rendered = render(job_list_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No jobs yet");
    assert_has(&rendered, "New jobs will appear here as soon as they arrive.");
    assert_lacks(&rendered, "Compressor fault");
}

#[test]
fn job_list_unavailable_shows_error() {
    let rendered = render(
        job_list_root,
        props(
            Fake::failing(ServiceError::Unavailable("service store is down".to_owned())),
            "",
        ),
    );
    assert_has(&rendered, "service store is down");
    assert_has(&rendered, "Try again");
    assert_lacks(&rendered, "Compressor fault");
    assert_lacks(&rendered, "No jobs yet");
}

#[test]
fn job_list_unauthorized_shows_sign_in() {
    let rendered = render(
        job_list_root,
        props(Fake::failing(ServiceError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_has(&rendered, "Try again");
    assert_lacks(&rendered, "Compressor fault");
}

#[test]
fn job_record_renders_detail_dispatch_reserve_and_open() {
    let rendered = render(job_record_root, props(Fake::sample(), "job1"));
    assert_has(&rendered, "Service · acme");
    assert_has(&rendered, "Issue");
    assert_has(&rendered, "Compressor fault");
    assert_has(&rendered, "Site");
    assert_has(&rendered, "Plant 2");
    assert_has(&rendered, "Status");
    assert_has(&rendered, "open");
    assert_has(&rendered, "Technician");
    assert_has(&rendered, "tech1");
    assert_has(&rendered, "Scheduled");
    assert_has(&rendered, "2023-11-14T23:13:20");
    assert_has(&rendered, "Version");
    assert_has(&rendered, "Not editable");
    assert_has(&rendered, "Parts (1)");
    assert_has(&rendered, "Valve kit");
    assert_has(&rendered, "Consumptions (0)");
    assert_has(&rendered, "No consumptions recorded yet.");
    assert_has(&rendered, "History (1)");
    assert_has(&rendered, "opened");
    assert_has(&rendered, "Spare stock (1)");
    assert_has(&rendered, "Valve");
    assert_has(&rendered, "Lots and serials (0)");
    assert_has(&rendered, "No lots listed.");
    assert_has(&rendered, "Billing (0)");
    assert_has(&rendered, "No billing record yet.");
    assert_has(&rendered, "Dispatch");
    assert_has(&rendered, "Schedule visit");
    assert_has(&rendered, "Choose technician");
    assert_has(&rendered, "Tech One");
    assert_has(&rendered, "Scheduled at (UTC)");
    assert_has(&rendered, "Reserve spare parts");
    assert_has(&rendered, "Valve · VLV-1 · Main · 2.5 pcs");
    assert_has(&rendered, "Reserve parts");
    assert_has(&rendered, "Open exception");
    assert_has(&rendered, "Queue policy");
    assert_has(&rendered, "Field response · field");
    assert_has(&rendered, "Choose person");
}

#[test]
fn job_record_in_visit_renders_completion_and_exception() {
    let rendered = render(job_record_root, props(Fake::sample(), "job3"));
    assert_has(&rendered, "Aircon inspection");
    assert_has(&rendered, "in_visit");
    assert_has(&rendered, "No dispatch actions are available while this job is in_visit.");
    assert_has(&rendered, "Complete visit");
    assert_has(&rendered, "Labor minutes");
    assert_has(&rendered, "Evidence");
    assert_has(&rendered, "Customer confirmation");
    assert_has(&rendered, "Report visit exception");
}

#[test]
fn job_record_missing_shows_not_found() {
    let rendered = render(job_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Job not found");
    assert_has(&rendered, "It may belong to another workspace");
    assert_lacks(&rendered, "Compressor fault");
}

#[test]
fn job_record_unavailable_shows_error() {
    let rendered = render(
        job_record_root,
        props(
            Fake::failing(ServiceError::Unavailable("service store is down".to_owned())),
            "job1",
        ),
    );
    assert_has(&rendered, "service store is down");
    assert_has(&rendered, "Try again");
    assert_lacks(&rendered, "Compressor fault");
    assert_lacks(&rendered, "Job not found");
}

#[test]
fn job_record_unauthorized_shows_sign_in() {
    let rendered = render(
        job_record_root,
        props(Fake::failing(ServiceError::Unauthorized), "job1"),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Compressor fault");
}

#[test]
fn exception_list_renders_rows() {
    let rendered = render(exception_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Service · acme");
    assert_has(&rendered, "Exceptions");
    assert_has(&rendered, "Visit overdue");
    assert_has(&rendered, "No visit recorded · field_service · open");
    assert_has(&rendered, "high");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn exception_list_empty_shows_empty_state() {
    let rendered = render(exception_list_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No exceptions yet");
    assert_has(&rendered, "New exceptions will appear here as soon as they arrive.");
    assert_lacks(&rendered, "Visit overdue");
}

#[test]
fn exception_list_unavailable_shows_error() {
    let rendered = render(
        exception_list_root,
        props(
            Fake::failing(ServiceError::Unavailable("service store is down".to_owned())),
            "",
        ),
    );
    assert_has(&rendered, "service store is down");
    assert_has(&rendered, "Try again");
    assert_lacks(&rendered, "Visit overdue");
    assert_lacks(&rendered, "No exceptions yet");
}

#[test]
fn exception_list_unauthorized_shows_sign_in() {
    let rendered = render(
        exception_list_root,
        props(Fake::failing(ServiceError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Visit overdue");
}

#[test]
fn exception_record_renders_detail_source_and_actions() {
    let rendered = render(exception_record_root, props(Fake::sample(), "exc1"));
    assert_has(&rendered, "Service · acme");
    assert_has(&rendered, "Exception");
    assert_has(&rendered, "Visit overdue");
    assert_has(&rendered, "No visit recorded");
    assert_has(&rendered, "Area");
    assert_has(&rendered, "field_service");
    assert_has(&rendered, "Priority");
    assert_has(&rendered, "high");
    assert_has(&rendered, "Source");
    assert_has(&rendered, "job1");
    assert_has(&rendered, "Owner");
    assert_has(&rendered, "tech1");
    assert_has(&rendered, "Write access");
    assert_has(&rendered, "Allowed");
    assert_has(&rendered, "Review access");
    assert_has(&rendered, "Source record");
    assert_has(&rendered, "field_service_order");
    assert_has(&rendered, "Compressor fault");
    assert_has(&rendered, "History (1)");
    assert_has(&rendered, "raised");
    assert_has(&rendered, "Exception actions");
    assert_has(&rendered, "Acknowledge");
    assert_has(&rendered, "Assign owner");
    assert_has(&rendered, "Set priority");
    assert_has(&rendered, "Escalate");
    assert_has(&rendered, "Cancel");
}

#[test]
fn exception_record_missing_shows_not_found() {
    let rendered = render(exception_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Exception not found");
    assert_has(&rendered, "It may belong to another workspace");
    assert_lacks(&rendered, "Visit overdue");
}

#[test]
fn exception_record_unavailable_shows_error() {
    let rendered = render(
        exception_record_root,
        props(
            Fake::failing(ServiceError::Unavailable("service store is down".to_owned())),
            "exc1",
        ),
    );
    assert_has(&rendered, "service store is down");
    assert_has(&rendered, "Try again");
    assert_lacks(&rendered, "Visit overdue");
    assert_lacks(&rendered, "Exception not found");
}

#[test]
fn exception_record_forbidden_shows_no_permission() {
    let rendered = render(
        exception_record_root,
        props(Fake::failing(ServiceError::Forbidden), "exc1"),
    );
    assert_has(&rendered, "No permission");
    assert_has(&rendered, "don't have permission to do this in this workspace");
    assert_has(&rendered, "Try again");
    assert_lacks(&rendered, "Visit overdue");
}

#[test]
fn exception_record_unauthorized_shows_sign_in() {
    let rendered = render(
        exception_record_root,
        props(Fake::failing(ServiceError::Unauthorized), "exc1"),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Visit overdue");
}

#[test]
fn support_record_renders_detail() {
    let rendered = render(support_record_root, props(Fake::sample(), "t1"));
    assert_has(&rendered, "Service · acme");
    assert_has(&rendered, "Support case");
    assert_has(&rendered, "Title");
    assert_has(&rendered, "Gate locked");
    assert_has(&rendered, "Status");
    assert_has(&rendered, "open");
    assert_has(&rendered, "Version");
    assert_has(&rendered, "Source");
    assert_has(&rendered, "field_service");
    assert_has(&rendered, "Gate locked on arrival");
    assert_has(&rendered, "This case is managed in Field Service.");
    assert_has(&rendered, "History (1)");
    assert_has(&rendered, "opened");
}

#[test]
fn support_record_missing_shows_not_found() {
    let rendered = render(support_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Support case not found");
    assert_has(&rendered, "It may belong to another workspace");
    assert_lacks(&rendered, "Gate locked");
}

#[test]
fn support_record_unavailable_shows_error() {
    let rendered = render(
        support_record_root,
        props(
            Fake::failing(ServiceError::Unavailable("service store is down".to_owned())),
            "t1",
        ),
    );
    assert_has(&rendered, "service store is down");
    assert_has(&rendered, "Try again");
    assert_lacks(&rendered, "Gate locked");
    assert_lacks(&rendered, "Support case not found");
}

#[test]
fn support_record_unauthorized_shows_sign_in() {
    let rendered = render(
        support_record_root,
        props(Fake::failing(ServiceError::Unauthorized), "t1"),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Gate locked");
}

#[test]
fn collaboration_list_renders_links_cards_and_forms() {
    let rendered = render(collaboration_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Service · acme");
    assert_has(&rendered, "Collaboration");
    assert_has(&rendered, "Link Service orders and route accountable actions");
    assert_has(&rendered, "field_service_order · job1 · related · support_ticket · t1");
    assert_has(&rendered, "active · 1");
    assert_has(&rendered, "Confirm site access");
    assert_has(&rendered, "Compressor fault · Tech One · open");
    assert_has(&rendered, "Link records");
    assert_has(&rendered, "Source type");
    assert_has(&rendered, "Field Service order");
    assert_has(&rendered, "Support ticket");
    assert_has(&rendered, "Create link");
    assert_has(&rendered, "Create action card");
    assert_has(&rendered, "Service order id");
    assert_has(&rendered, "Choose owner");
    assert_has(&rendered, "Tech One");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn collaboration_list_empty_shows_empty_states() {
    let rendered = render(collaboration_root, props(Fake::empty(), ""));
    assert_has(&rendered, "Collaboration");
    assert_has(&rendered, "No links yet");
    assert_has(&rendered, "Linked Service orders and support tickets will appear here.");
    assert_has(&rendered, "No action cards yet");
    assert_has(&rendered, "Accountable actions for Service orders will appear here.");
    assert_lacks(&rendered, "Confirm site access");
}

#[test]
fn collaboration_list_unavailable_shows_error() {
    let rendered = render(
        collaboration_root,
        props(
            Fake::failing(ServiceError::Unavailable("service store is down".to_owned())),
            "",
        ),
    );
    assert_has(&rendered, "service store is down");
    assert_has(&rendered, "Try again");
    assert_lacks(&rendered, "Confirm site access");
    assert_lacks(&rendered, "No links yet");
}

#[test]
fn collaboration_list_unauthorized_shows_sign_in() {
    let rendered = render(
        collaboration_root,
        props(Fake::failing(ServiceError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Confirm site access");
}

#[test]
fn collaboration_list_read_only_shows_view_only() {
    let rendered = render(collaboration_root, props(Fake::read_only(), ""));
    assert_has(&rendered, "Confirm site access");
    assert_has(&rendered, "View only");
    assert_has(&rendered, "records cannot be linked here");
    assert_has(&rendered, "action cards cannot be created here");
    assert_lacks(&rendered, "Create link");
    assert_lacks(&rendered, "Service order id");
    assert_lacks(&rendered, "What must be done?");
    assert_lacks(&rendered, "Choose owner");
}
