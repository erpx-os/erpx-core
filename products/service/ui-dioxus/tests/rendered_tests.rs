use std::any::Any;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use dioxus::dioxus_vdom::{AttributeValue, ElementId, Event, Mutation, Mutations, RenderTargetId};
use dioxus::html::geometry::{ClientPoint, ElementPoint, PagePoint, ScreenPoint};
use dioxus::html::input_data::{MouseButton, MouseButtonSet};
use dioxus::html::{
    AnimationData, BeforeInputData, CancelData, ClipboardData, Code, CompositionData, DragData,
    FocusData, FormData, HasKeyboardData, HasMouseData, HtmlEventConverter, ImageData,
    InteractionElementOffset, InteractionLocation, Key, KeyboardData, Location, MediaData,
    Modifiers, ModifiersInteraction, MountedData, MouseData, NamedKey, PlatformEventData,
    PointerData, PointerInteraction, ResizeData, ScrollData, SelectionData, ToggleData,
    TouchData, TransitionData, VisibleData, WheelData, set_event_converter,
};
use dioxus::prelude::*;
use erpx_service_product_ui::port::{
    Card, CollabPage, DispatchAction, DispatchRoster, Exception, ExceptionDetail, ExceptionPage,
    Fut, Job, JobDetail, JobPage, OpenContext, Person, Policy, Relation, ServiceError,
    ServicePort, Support, SupportDetail,
};
use erpx_service_product_ui::screens::{
    CollaborationList, ExceptionList, ExceptionRecord, JobList, JobRecord, JobRecordSection,
    ServiceHome, SupportRecord,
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

#[derive(Clone, PartialEq, Props)]
struct SwitchProps {
    first: RootProps,
    second: RootProps,
}

fn switchable_job_record_root(props: SwitchProps) -> Element {
    let first = props.first.clone();
    let mut current = use_signal(move || first.clone());
    let second = props.second.clone();
    let now = current.read().clone();
    let port = now.port.0.clone();
    let slug = now.holding_slug.clone();
    let id = now.id.clone();
    let switch_key = "switch-session";
    rsx! {
        button { key: "{switch_key}", onclick: move |_| current.set(second.clone()), "switch session" }
        {JobRecord(port, slug, id)}
    }
}

#[derive(Clone, PartialEq, Props)]
struct SectionProps {
    port: Port,
    holding_slug: String,
    id: String,
    section: String,
}

fn job_record_section_root(props: SectionProps) -> Element {
    JobRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

#[derive(Clone, PartialEq, Props)]
struct SwitchSectionProps {
    first: SectionProps,
    second: SectionProps,
}

fn switchable_job_section_root(props: SwitchSectionProps) -> Element {
    let first = props.first.clone();
    let mut current = use_signal(move || first.clone());
    let second = props.second.clone();
    let now = current.read().clone();
    let port = now.port.0.clone();
    let slug = now.holding_slug.clone();
    let id = now.id.clone();
    let section = now.section.clone();
    let switch_key = "switch-section-session";
    rsx! {
        button { key: "{switch_key}", onclick: move |_| current.set(second.clone()), "switch section" }
        {JobRecordSection(port, slug, id, section)}
    }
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

fn section_props(fake: Fake, id: &str, section: &str) -> SectionProps {
    SectionProps {
        port: Port(Arc::new(fake)),
        holding_slug: "acme".to_owned(),
        id: id.to_owned(),
        section: section.to_owned(),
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

struct Gate {
    state: Mutex<GateState>,
}

struct GateState {
    open: bool,
    wakers: Vec<std::task::Waker>,
}

impl Gate {
    fn closed() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(GateState {
                open: false,
                wakers: Vec::new(),
            }),
        })
    }

    fn waiting(&self) -> usize {
        self.state.lock().expect("gate").wakers.len()
    }

    fn release(&self) {
        let wakers = {
            let mut state = self.state.lock().expect("gate");
            state.open = true;
            std::mem::take(&mut state.wakers)
        };
        for waker in wakers {
            waker.wake();
        }
    }

    async fn wait(&self) {
        std::future::poll_fn(|cx| {
            let mut state = self.state.lock().expect("gate");
            if state.open {
                std::task::Poll::Ready(())
            } else {
                state.wakers.push(cx.waker().clone());
                std::task::Poll::Pending
            }
        })
        .await;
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
    submit_calls: Arc<AtomicUsize>,
    submit_keys: Arc<Mutex<Vec<String>>>,
    submit_error: Option<ServiceError>,
    submit_pending: bool,
    detail_gate: Option<Arc<Gate>>,
    list_gate: Option<Arc<Gate>>,
    detail_calls: Arc<AtomicUsize>,
    consumptions: Vec<serde_json::Value>,
    billing: Option<serde_json::Value>,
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
            submit_calls: Arc::new(AtomicUsize::new(0)),
            submit_keys: Arc::new(Mutex::new(Vec::new())),
            submit_error: None,
            submit_pending: false,
            detail_gate: None,
            list_gate: None,
            detail_calls: Arc::new(AtomicUsize::new(0)),
            consumptions: Vec::new(),
            billing: None,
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

    fn finance_links() -> Self {
        let mut fake = Self::sample();
        fake.consumptions = vec![serde_json::json!({"id": "cons1", "product_name": "Gasket", "quantity_milli": 2000, "currency": "THB", "value_minor": 1250, "journal_status": "posted", "journal_id": "jrnl-1"})];
        fake.billing = Some(serde_json::json!({"id": "bill1", "currency": "THB", "amount_minor": 1500, "status": "released", "invoice_id": "inv-1"}));
        fake
    }

    fn finance_no_links() -> Self {
        let mut fake = Self::sample();
        fake.consumptions = vec![serde_json::json!({"id": "cons1", "product_name": "Gasket", "quantity_milli": 2000, "currency": "THB", "value_minor": 1250, "journal_status": "posted"})];
        fake.billing = Some(serde_json::json!({"id": "bill1", "currency": "THB", "amount_minor": 1500, "status": "released"}));
        fake
    }

    fn visit_exception_pending() -> Self {
        let mut fake = Self::sample();
        fake.submit_pending = true;
        fake
    }

    fn visit_exception_unavailable() -> Self {
        let mut fake = Self::sample();
        fake.submit_error = Some(ServiceError::Unavailable(
            "visit store unreachable".to_owned(),
        ));
        fake
    }

    fn visit_pending() -> Self {
        let mut fake = Self::sample();
        fake.submit_pending = true;
        fake
    }

    fn visit_unavailable() -> Self {
        let mut fake = Self::sample();
        fake.submit_error = Some(ServiceError::Unavailable(
            "dispatch store unreachable".to_owned(),
        ));
        fake
    }

    fn visit_forbidden() -> Self {
        let mut fake = Self::sample();
        fake.submit_error = Some(ServiceError::Forbidden);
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

    fn ready_gated<'a, T: std::marker::Send + 'a>(&'a self, value: T) -> Fut<'a, T> {
        let gate = self.list_gate.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            if let Some(gate) = gate {
                gate.wait().await;
            }
            match fail {
                Some(error) => Err(error),
                None => Ok(value),
            }
        })
    }
}

impl ServicePort for Fake {
    fn list_jobs<'a>(&'a self) -> Fut<'a, JobPage> {
        self.ready_gated(JobPage {
            items: self.jobs.clone(),
        })
    }

    fn get_job<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Job>> {
        let found = self.jobs.iter().find(|job| job.id == id).cloned();
        self.ready(found)
    }

    fn list_exceptions<'a>(&'a self) -> Fut<'a, ExceptionPage> {
        self.ready_gated(ExceptionPage {
            items: self.exceptions.clone(),
        })
    }

    fn get_exception<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Exception>> {
        let found = self.exceptions.iter().find(|exc| exc.id == id).cloned();
        self.ready(found)
    }

    fn get_job_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<JobDetail>> {
        self.detail_calls.fetch_add(1, Ordering::SeqCst);
        let found = self.jobs.iter().find(|job| job.id == id).cloned();
        let gate = self.detail_gate.clone();
        let fail = self.fail.clone();
        let consumptions = self.consumptions.clone();
        let billing = self.billing.clone();
        Box::pin(async move {
            if let Some(gate) = gate {
                gate.wait().await;
            }
            match fail {
                Some(error) => Err(error),
                None => Ok(found.map(|job| JobDetail {
                    job,
                    can_use_parts: true,
                    can_edit_visit_files: false,
                    parts: vec![serde_json::json!({"title": "Valve kit", "status": "reserved"})],
                    consumptions,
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
                    billing,
                })),
            }
        })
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

    fn report_visit_exception<'a>(
        &'a self,
        id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, Job> {
        self.submit_calls.fetch_add(1, Ordering::SeqCst);
        self.submit_keys
            .lock()
            .expect("submit keys")
            .push(key.to_owned());
        let pending = self.submit_pending;
        let error = self.submit_error.clone();
        let found = self
            .jobs
            .iter()
            .find(|job| job.id == id)
            .cloned()
            .expect("submitted job");
        Box::pin(async move {
            if pending {
                std::future::pending::<()>().await;
            }
            match error {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn visit_action<'a>(
        &'a self,
        id: &'a str,
        _action: DispatchAction,
        _expected_version: i64,
        _technician_id: Option<&'a str>,
        _scheduled_at: Option<i64>,
        _reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, Job> {
        self.submit_calls.fetch_add(1, Ordering::SeqCst);
        self.submit_keys
            .lock()
            .expect("submit keys")
            .push(key.to_owned());
        let pending = self.submit_pending;
        let error = self.submit_error.clone();
        let found = self
            .jobs
            .iter()
            .find(|job| job.id == id)
            .cloned()
            .expect("submitted job");
        Box::pin(async move {
            if pending {
                std::future::pending::<()>().await;
            }
            match error {
                Some(error) => Err(error),
                None => Ok(found),
            }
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
fn service_home_forbidden_shows_error_tiles_retry_and_no_false_zeroes() {
    let rendered = render(
        home_root,
        props(Fake::failing(ServiceError::Forbidden), ""),
    );
    assert_has(&rendered, "No permission");
    assert_has(&rendered, "don't have permission to do this in this workspace");
    assert_has(&rendered, "Try again");
    assert!(
        rendered.texts.iter().any(|text| text == "!"),
        "home tiles without error marker in texts {:?}",
        rendered.short_texts()
    );
    assert!(
        !rendered.texts.iter().any(|text| text == "0"),
        "home showed false zeroes in texts {:?}",
        rendered.short_texts()
    );
    assert_lacks(&rendered, "First page");
    assert_lacks(&rendered, "Open jobs");
    assert_lacks(&rendered, "Scheduled jobs");
    assert_lacks(&rendered, "On the way");
}

#[test]
fn service_home_loading_shows_ellipsis_tiles_without_zeroes() {
    let mut fake = Fake::sample();
    fake.list_gate = Some(Gate::closed());
    let gate = fake.list_gate.clone().expect("list gate");
    let mut live = Live::start_rendered(home_root, props(fake, ""));
    assert!(gate.waiting() > 0, "home list futures must be in flight");
    assert!(live.showing("Loading"), "home tiles without loading");
    assert!(live.showing("…"), "home tiles without ellipsis");
    assert!(
        live.tree.els.iter().all(|el| el.text != "0"),
        "home showed false zeroes while loading"
    );
    assert!(!live.showing("First page"), "home claimed a loaded page");
    assert!(!live.showing("Open jobs"), "home claimed loaded queue");
    gate.release();
    live.settle();
    assert!(live.showing("First page"), "home never loaded after release");
    assert!(live.showing("Open jobs"), "home queue never loaded");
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
fn job_record_with_finance_read_shows_journal_and_invoice_links() {
    let rendered = render(job_record_root, props(Fake::finance_links(), "job1"));
    assert_has(&rendered, "Consumptions (1)");
    assert_has(&rendered, "Gasket");
    assert_has(&rendered, "Review accounting");
    assert_has(&rendered, "/finance/journals/jrnl-1");
    assert_has(&rendered, "Billing (1)");
    assert_has(&rendered, "Review the source invoice");
    assert_has(&rendered, "/finance/invoices/inv-1");
}

#[test]
fn job_record_without_finance_read_shows_no_finance_links() {
    let rendered = render(job_record_root, props(Fake::finance_no_links(), "job1"));
    assert_has(&rendered, "Compressor fault");
    assert_has(&rendered, "Consumptions (1)");
    assert_has(&rendered, "Gasket");
    assert_has(&rendered, "Gasket · cons1");
    assert_lacks(&rendered, "Review accounting");
    assert_lacks(&rendered, "/finance/journals/");
    assert_has(&rendered, "Billing (1)");
    assert_lacks(&rendered, "Review the source invoice");
    assert_lacks(&rendered, "/finance/invoices/");
}

#[test]
fn job_record_read_only_suppresses_actions() {
    let rendered = render(job_record_root, props(Fake::read_only(), "job1"));
    assert_has(&rendered, "Compressor fault");
    assert_has(&rendered, "Plant 2");
    assert_has(&rendered, "View only");
    assert_has(&rendered, "cannot be dispatched here");
    assert_has(&rendered, "cannot be reserved here");
    assert_has(&rendered, "cannot be opened here");
    assert_lacks(&rendered, "Schedule visit");
    assert_lacks(&rendered, "Choose technician");
    assert_lacks(&rendered, "Scheduled at (UTC)");
    assert_lacks(&rendered, "Reserve parts");
    assert_lacks(&rendered, "Queue policy");
    assert_lacks(&rendered, "Field response · field");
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
fn exception_list_renders_active_summary_excluding_closed_and_cancelled() {
    let mut fake = Fake::sample();
    fake.exceptions = ["open", "awaiting_review", "escalated", "closed", "cancelled"]
        .iter()
        .enumerate()
        .map(|(index, status)| Exception {
            id: format!("exc{}", index + 1),
            title: format!("Exception {status}"),
            issue: "No visit recorded".to_owned(),
            status: status.to_string(),
            priority: "normal".to_owned(),
            area: "field_service".to_owned(),
            source_id: "job1".to_owned(),
            version: 1,
            resolved_by: None,
        })
        .collect();
    let rendered = render(exception_list_root, props(fake, ""));
    assert_has(&rendered, "3 active · 1 awaiting independent review");
    assert_has(&rendered, "Exception closed");
    assert_has(&rendered, "Exception cancelled");
    assert_has(&rendered, "Exception awaiting_review");
}

#[test]
fn exception_list_forbidden_shows_permission_without_summary_or_empty_state() {
    let rendered = render(
        exception_list_root,
        props(Fake::failing(ServiceError::Forbidden), ""),
    );
    assert_has(&rendered, "No permission");
    assert_has(&rendered, "don't have permission to do this in this workspace");
    assert_has(&rendered, "Try again");
    assert_lacks(&rendered, "awaiting independent review");
    assert_lacks(&rendered, "No exceptions yet");
    assert_lacks(&rendered, "Visit overdue");
}

#[test]
fn exception_list_loading_shows_loading_without_summary() {
    let mut fake = Fake::sample();
    fake.list_gate = Some(Gate::closed());
    let gate = fake.list_gate.clone().expect("list gate");
    let mut live = Live::start_rendered(exception_list_root, props(fake, ""));
    assert!(
        gate.waiting() > 0,
        "exception list future must be in flight"
    );
    assert!(live.showing("Loading…"), "exceptions without loading");
    assert!(
        !live.showing("awaiting independent review"),
        "exceptions showed a summary while loading"
    );
    assert!(
        !live.showing("No exceptions yet"),
        "exceptions claimed an empty loaded page while loading"
    );
    gate.release();
    live.settle();
    assert!(
        live.showing("1 active · 0 awaiting independent review"),
        "exceptions summary never loaded"
    );
    assert!(live.showing("Visit overdue"), "exception row never loaded");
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
fn exception_record_read_only_suppresses_actions() {
    let rendered = render(exception_record_root, props(Fake::read_only(), "exc1"));
    assert_has(&rendered, "Visit overdue");
    assert_has(&rendered, "View only");
    assert_has(&rendered, "cannot be updated here");
    assert_has(&rendered, "Not allowed");
    assert_lacks(&rendered, "Acknowledge");
    assert_lacks(&rendered, "Assign owner");
    assert_lacks(&rendered, "Set priority");
    assert_lacks(&rendered, "Escalate");
    assert_lacks(&rendered, "Cancel");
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
fn support_record_forbidden_shows_no_permission_final_dom() {
    let supported = Live::start_rendered(support_record_root, props(Fake::sample(), "t1"));
    assert!(supported.showing("Gate locked"));
    assert!(supported.showing("Gate locked on arrival"));
    let forbidden = Live::start_rendered(
        support_record_root,
        props(Fake::failing(ServiceError::Forbidden), "t1"),
    );
    assert!(forbidden.showing("No permission"));
    assert!(forbidden.showing(
        "don't have permission to do this in this workspace"
    ));
    assert!(forbidden.showing("Try again"));
    assert!(!forbidden.showing("Gate locked"));
    assert!(!forbidden.showing("Gate locked on arrival"));
    assert!(!forbidden.showing("Support case not found"));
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

#[test]
fn collaboration_rows_offer_submit_only_when_writable() {
    let submits = |live: &Live, section: &str, label: &str| {
        section_buttons(&live.tree, section_node(&live.tree, section), label).len()
    };

    let mut writable = Live::start_collaboration(Fake::sample());
    assert_eq!(submits(&writable, "Link records", "Create link"), 1);
    assert_eq!(
        submits(&writable, "Create action card", "Create action card"),
        1
    );
    writable.click_containing("field_service_order · job1");
    assert_eq!(submits(&writable, "Remove link", "Remove link"), 1);
    writable.click_containing("Confirm site access");
    assert_eq!(submits(&writable, "Action card", "Complete card"), 1);

    let mut read_only = Live::start_collaboration(Fake::read_only());
    assert_eq!(submits(&read_only, "Link records", "Create link"), 0);
    assert_eq!(
        submits(&read_only, "Create action card", "Create action card"),
        0
    );
    read_only.click_containing("field_service_order · job1");
    assert!(read_only.showing("this link cannot be removed here"));
    assert_eq!(submits(&read_only, "Remove link", "Remove link"), 0);
    read_only.click_containing("Confirm site access");
    assert!(read_only.showing("this action card cannot be changed here"));
    assert_eq!(submits(&read_only, "Action card", "Complete card"), 0);
}

#[test]
fn collaboration_card_source_link_follows_validated_href() {
    let mut valid = Live::start_collaboration(Fake::sample());
    assert!(valid.showing("Confirm site access"));
    assert!(source_links(&valid.tree).is_empty());
    valid.click_containing("Confirm site access");
    assert!(valid.showing("Action card"));
    assert_eq!(
        source_links(&valid.tree),
        vec!["/field-service/job1".to_owned()]
    );

    let mut absolute_fake = Fake::sample();
    absolute_fake.cards[0].source_href = "https://example.com/field-service/job1".to_owned();
    let mut absolute = Live::start_collaboration(absolute_fake);
    absolute.click_containing("Confirm site access");
    assert!(absolute.showing("Compressor fault · job1"));
    assert!(source_links(&absolute.tree).is_empty());
    assert!(!absolute.showing("example.com"));

    let mut nested_fake = Fake::sample();
    nested_fake.cards[0].source_href = "/field-service/job1/extra".to_owned();
    let mut nested = Live::start_collaboration(nested_fake);
    nested.click_containing("Confirm site access");
    assert!(nested.showing("Compressor fault · job1"));
    assert!(source_links(&nested.tree).is_empty());
    assert!(!nested.showing("/field-service/job1/extra"));

    let mut view_only = Live::start_collaboration(Fake::read_only());
    view_only.click_containing("Confirm site access");
    assert_eq!(
        source_links(&view_only.tree),
        vec!["/field-service/job1".to_owned()]
    );
    assert!(!view_only.showing("Create link"));

    let denied = Live::start_collaboration(Fake::failing(ServiceError::Unauthorized));
    assert!(denied.showing("Sign-in required"));
    assert!(!denied.showing("Confirm site access"));
    assert!(source_links(&denied.tree).is_empty());
}

#[test]
fn job_record_supported_then_forbidden_clears_detail() {
    let supported = render(job_record_root, props(Fake::sample(), "job1"));
    assert_has(&supported, "Compressor fault");
    assert_has(&supported, "Plant 2");
    assert_has(&supported, "Valve kit");
    assert_has(&supported, "Schedule visit");
    assert_has(&supported, "Reserve parts");

    let denied = render(
        job_record_root,
        props(Fake::failing(ServiceError::Forbidden), "job1"),
    );
    assert_has(&denied, "No permission");
    assert_has(&denied, "don't have permission to do this in this workspace");
    assert_has(&denied, "Try again");
    assert_lacks(&denied, "Compressor fault");
    assert_lacks(&denied, "Plant 2");
    assert_lacks(&denied, "Valve kit");
    assert_lacks(&denied, "Schedule visit");
    assert_lacks(&denied, "Reserve parts");
}

struct El {
    tag: String,
    text: String,
    attrs: Vec<(String, String)>,
    kids: Vec<usize>,
    parent: Option<usize>,
}

struct Tree {
    els: Vec<El>,
    by_id: HashMap<usize, usize>,
    stack: Vec<usize>,
}

impl Tree {
    fn new() -> Self {
        Self {
            els: vec![El {
                tag: String::new(),
                text: String::new(),
                attrs: Vec::new(),
                kids: Vec::new(),
                parent: None,
            }],
            by_id: HashMap::from([(0, 0)]),
            stack: Vec::new(),
        }
    }

    fn top(&self) -> usize {
        *self.stack.last().expect("mutation stack")
    }

    fn detach(&mut self, idx: usize) {
        if let Some(parent) = self.els[idx].parent.take() {
            self.els[parent].kids.retain(|kid| *kid != idx);
        }
    }

    fn insert(&mut self, parent: usize, at: usize, items: &[usize]) {
        for (offset, item) in items.iter().enumerate() {
            self.detach(*item);
            self.els[*item].parent = Some(parent);
            self.els[parent].kids.insert(at + offset, *item);
        }
    }

    fn clone_sub(&mut self, idx: usize) -> usize {
        let src = &self.els[idx];
        let copy = El {
            tag: src.tag.clone(),
            text: src.text.clone(),
            attrs: src.attrs.clone(),
            kids: Vec::new(),
            parent: None,
        };
        let at = self.els.len();
        self.els.push(copy);
        let kids = self.els[idx].kids.clone();
        for kid in kids {
            let kid_copy = self.clone_sub(kid);
            self.els[kid_copy].parent = Some(at);
            self.els[at].kids.push(kid_copy);
        }
        at
    }

    fn apply(&mut self, mutations: Mutations) {
        for edit in mutations.edits {
            match edit {
                Mutation::PushId { id } => {
                    let node = self.by_id[&id.raw()];
                    self.stack.push(node);
                }
                Mutation::SetId { id } => {
                    let node = self.top();
                    self.by_id.insert(id.raw(), node);
                }
                Mutation::Child { index } => {
                    let parent = self.top();
                    let kid = self.els[parent].kids[index];
                    *self.stack.last_mut().expect("mutation stack") = kid;
                }
                Mutation::Pop => {
                    self.stack.pop();
                }
                Mutation::CreateElement { tag, .. } => {
                    let at = self.els.len();
                    self.els.push(El {
                        tag,
                        text: String::new(),
                        attrs: Vec::new(),
                        kids: Vec::new(),
                        parent: None,
                    });
                    self.stack.push(at);
                }
                Mutation::CreateText { value } => {
                    let at = self.els.len();
                    self.els.push(El {
                        tag: String::new(),
                        text: value,
                        attrs: Vec::new(),
                        kids: Vec::new(),
                        parent: None,
                    });
                    self.stack.push(at);
                }
                Mutation::Clone => {
                    let node = self.top();
                    let copy = self.clone_sub(node);
                    *self.stack.last_mut().expect("mutation stack") = copy;
                }
                Mutation::AppendChildren { m } => {
                    let parent_at = self.stack.len() - m - 1;
                    let parent = self.stack[parent_at];
                    let items: Vec<usize> = self.stack.drain(parent_at + 1..).collect();
                    let at = self.els[parent].kids.len();
                    self.insert(parent, at, &items);
                }
                Mutation::ReplaceWith { m } => {
                    let target_at = self.stack.len() - m - 1;
                    let target = self.stack[target_at];
                    let items: Vec<usize> = self.stack.drain(target_at + 1..).collect();
                    self.stack.pop();
                    if let Some(parent) = self.els[target].parent {
                        let at = self
                            .els[parent]
                            .kids
                            .iter()
                            .position(|kid| *kid == target)
                            .expect("replace target");
                        self.detach(target);
                        self.insert(parent, at, &items);
                    }
                }
                Mutation::InsertAfter { m } => {
                    let anchor_at = self.stack.len() - m - 1;
                    let anchor = self.stack[anchor_at];
                    let items: Vec<usize> = self.stack.drain(anchor_at + 1..).collect();
                    if let Some(parent) = self.els[anchor].parent {
                        let at = self
                            .els[parent]
                            .kids
                            .iter()
                            .position(|kid| *kid == anchor)
                            .expect("insert anchor")
                            + 1;
                        self.insert(parent, at, &items);
                    }
                }
                Mutation::InsertBefore { m } => {
                    let anchor_at = self.stack.len() - m - 1;
                    let anchor = self.stack[anchor_at];
                    let items: Vec<usize> = self.stack.drain(anchor_at + 1..).collect();
                    if let Some(parent) = self.els[anchor].parent {
                        let at = self
                            .els[parent]
                            .kids
                            .iter()
                            .position(|kid| *kid == anchor)
                            .expect("insert anchor");
                        self.insert(parent, at, &items);
                    }
                }
                Mutation::SetAttribute { name, value, .. } => {
                    let node = self.top();
                    let text = match value {
                        AttributeValue::Text(found) => Some(found),
                        AttributeValue::Int(found) => Some(found.to_string()),
                        AttributeValue::Float(found) => Some(found.to_string()),
                        AttributeValue::Bool(found) => Some(found.to_string()),
                        AttributeValue::None | AttributeValue::Any(_) | AttributeValue::Listener(_) => None,
                    };
                    self.els[node].attrs.retain(|(key, _)| *key != name);
                    if let Some(text) = text {
                        self.els[node].attrs.push((name, text));
                    }
                }
                Mutation::SetText { value } => {
                    let node = self.top();
                    self.els[node].text = value;
                }
                Mutation::NewEventListener { .. } | Mutation::RemoveEventListener { .. } => {}
                Mutation::Remove => {
                    if let Some(node) = self.stack.pop() {
                        self.detach(node);
                    }
                }
            }
        }
    }

    fn text_of(&self, idx: usize) -> String {
        let mut text = self.els[idx].text.clone();
        for kid in self.els[idx].kids.clone() {
            text.push_str(&self.text_of(kid));
        }
        text
    }

    fn live(&self) -> Vec<usize> {
        fn walk(tree: &Tree, idx: usize, out: &mut Vec<usize>) {
            out.push(idx);
            for kid in tree.els[idx].kids.clone() {
                walk(tree, kid, out);
            }
        }
        let mut live = Vec::new();
        walk(self, 0, &mut live);
        live
    }

    fn attr(&self, idx: usize, name: &str) -> Option<&str> {
        self.els[idx]
            .attrs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    fn id_of(&self, node: usize) -> ElementId {
        self.by_id
            .iter()
            .find(|(_, found)| **found == node)
            .map(|(raw, _)| ElementId::from_raw(*raw))
            .expect("element id")
    }
}

fn button_node(tree: &Tree, label: &str) -> usize {
    tree.live()
        .into_iter()
        .find(|idx| tree.els[*idx].tag == "button" && tree.text_of(*idx).trim() == label)
        .expect("button element")
}

fn button_disabled(tree: &Tree, label: &str) -> bool {
    tree.attr(button_node(tree, label), "disabled") == Some("true")
}

fn section_node(tree: &Tree, label: &str) -> usize {
    tree.live()
        .into_iter()
        .find(|idx| {
            tree.els[*idx].tag == "section"
                && tree.els[*idx]
                    .attrs
                    .iter()
                    .any(|(key, value)| (key == "aria-label" || key == "aria_label") && value == label)
        })
        .expect("section element")
}

fn section_buttons(tree: &Tree, section: usize, label: &str) -> Vec<usize> {
    fn walk(tree: &Tree, idx: usize, label: &str, out: &mut Vec<usize>) {
        if tree.els[idx].tag == "button" && tree.text_of(idx).trim() == label {
            out.push(idx);
        }
        for kid in tree.els[idx].kids.clone() {
            walk(tree, kid, label, out);
        }
    }
    let mut out = Vec::new();
    walk(tree, section, label, &mut out);
    out
}

fn source_links(tree: &Tree) -> Vec<String> {
    tree.live()
        .into_iter()
        .filter(|idx| tree.els[*idx].tag == "a")
        .filter_map(|idx| tree.attr(idx, "href").map(str::to_owned))
        .collect()
}

fn field_node(tree: &Tree, id_part: &str) -> usize {
    tree.live()
        .into_iter()
        .find(|idx| tree.attr(*idx, "id").is_some_and(|id| id.contains(id_part)))
        .expect("field element")
}

fn field_disabled(tree: &Tree, id_part: &str) -> bool {
    tree.attr(field_node(tree, id_part), "disabled") == Some("true")
}

struct FormText {
    value: String,
}

impl dioxus::html::HasFileData for FormText {
    fn files(&self) -> Vec<dioxus::html::FileData> {
        Vec::new()
    }
}

impl dioxus::html::HasFormData for FormText {
    fn value(&self) -> String {
        self.value.clone()
    }

    fn valid(&self) -> bool {
        true
    }

    fn values(&self) -> Vec<(String, dioxus::html::FormValue)> {
        vec![(
            "value".to_owned(),
            dioxus::html::FormValue::Text(self.value.clone()),
        )]
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct ClickData;

impl InteractionLocation for ClickData {
    fn client_coordinates(&self) -> ClientPoint {
        ClientPoint::new(0.0, 0.0)
    }

    fn screen_coordinates(&self) -> ScreenPoint {
        ScreenPoint::new(0.0, 0.0)
    }

    fn page_coordinates(&self) -> PagePoint {
        PagePoint::new(0.0, 0.0)
    }
}

impl InteractionElementOffset for ClickData {
    fn element_coordinates(&self) -> ElementPoint {
        ElementPoint::new(0.0, 0.0)
    }
}

impl ModifiersInteraction for ClickData {
    fn modifiers(&self) -> Modifiers {
        Modifiers::empty()
    }
}

impl PointerInteraction for ClickData {
    fn trigger_button(&self) -> Option<MouseButton> {
        Some(MouseButton::Primary)
    }

    fn held_buttons(&self) -> MouseButtonSet {
        MouseButtonSet::new()
    }
}

impl HasMouseData for ClickData {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct EnterData;

impl ModifiersInteraction for EnterData {
    fn modifiers(&self) -> Modifiers {
        Modifiers::empty()
    }
}

impl HasKeyboardData for EnterData {
    fn key(&self) -> Key {
        Key::Named(NamedKey::Enter)
    }

    fn code(&self) -> Code {
        Code::Enter
    }

    fn location(&self) -> Location {
        Location::Standard
    }

    fn is_auto_repeating(&self) -> bool {
        false
    }

    fn is_composing(&self) -> bool {
        false
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct Conv;

impl HtmlEventConverter for Conv {
    fn convert_animation_data(&self, _event: &PlatformEventData) -> AnimationData {
        panic!("unsupported test event conversion")
    }

    fn convert_before_input_data(&self, _event: &PlatformEventData) -> BeforeInputData {
        panic!("unsupported test event conversion")
    }

    fn convert_cancel_data(&self, _event: &PlatformEventData) -> CancelData {
        panic!("unsupported test event conversion")
    }

    fn convert_clipboard_data(&self, _event: &PlatformEventData) -> ClipboardData {
        panic!("unsupported test event conversion")
    }

    fn convert_composition_data(&self, _event: &PlatformEventData) -> CompositionData {
        panic!("unsupported test event conversion")
    }

    fn convert_drag_data(&self, _event: &PlatformEventData) -> DragData {
        panic!("unsupported test event conversion")
    }

    fn convert_focus_data(&self, _event: &PlatformEventData) -> FocusData {
        panic!("unsupported test event conversion")
    }

    fn convert_form_data(&self, event: &PlatformEventData) -> FormData {
        let data = event.downcast::<FormText>().expect("form text events carry text");
        FormData::new(FormText {
            value: data.value.clone(),
        })
    }

    fn convert_image_data(&self, _event: &PlatformEventData) -> ImageData {
        panic!("unsupported test event conversion")
    }

    fn convert_keyboard_data(&self, event: &PlatformEventData) -> KeyboardData {
        event
            .downcast::<KeyboardData>()
            .expect("test keys carry keyboard data");
        KeyboardData::new(EnterData)
    }

    fn convert_media_data(&self, _event: &PlatformEventData) -> MediaData {
        panic!("unsupported test event conversion")
    }

    fn convert_mounted_data(&self, _event: &PlatformEventData) -> MountedData {
        panic!("unsupported test event conversion")
    }

    fn convert_mouse_data(&self, event: &PlatformEventData) -> MouseData {
        event
            .downcast::<MouseData>()
            .expect("test clicks carry mouse data");
        MouseData::new(ClickData)
    }

    fn convert_pointer_data(&self, _event: &PlatformEventData) -> PointerData {
        panic!("unsupported test event conversion")
    }

    fn convert_resize_data(&self, _event: &PlatformEventData) -> ResizeData {
        panic!("unsupported test event conversion")
    }

    fn convert_scroll_data(&self, _event: &PlatformEventData) -> ScrollData {
        panic!("unsupported test event conversion")
    }

    fn convert_selection_data(&self, _event: &PlatformEventData) -> SelectionData {
        panic!("unsupported test event conversion")
    }

    fn convert_toggle_data(&self, _event: &PlatformEventData) -> ToggleData {
        panic!("unsupported test event conversion")
    }

    fn convert_touch_data(&self, _event: &PlatformEventData) -> TouchData {
        panic!("unsupported test event conversion")
    }

    fn convert_transition_data(&self, _event: &PlatformEventData) -> TransitionData {
        panic!("unsupported test event conversion")
    }

    fn convert_visible_data(&self, _event: &PlatformEventData) -> VisibleData {
        panic!("unsupported test event conversion")
    }

    fn convert_wheel_data(&self, _event: &PlatformEventData) -> WheelData {
        panic!("unsupported test event conversion")
    }
}

fn install_converter() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| set_event_converter(Box::new(Conv)));
}

struct Live {
    dom: VirtualDom,
    tree: Tree,
}

impl Live {
    fn start_job3(fake: Fake) -> Self {
        install_converter();
        let mut live = Self {
            dom: VirtualDom::new_with_props(job_record_root, props(fake, "job3")),
            tree: Tree::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn start_switchable(first: RootProps, second: RootProps) -> Self {
        install_converter();
        let mut live = Self {
            dom: VirtualDom::new_with_props(
                switchable_job_record_root,
                SwitchProps { first, second },
            ),
            tree: Tree::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn start_switchable_job3(first: Fake, second: Fake) -> Self {
        Self::start_switchable(props(first, "job3"), props(second, "job3"))
    }

    fn start_switchable_section(first: SectionProps, second: SectionProps) -> Self {
        install_converter();
        let mut live = Self {
            dom: VirtualDom::new_with_props(
                switchable_job_section_root,
                SwitchSectionProps { first, second },
            ),
            tree: Tree::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn start_collaboration(fake: Fake) -> Self {
        install_converter();
        let mut live = Self {
            dom: VirtualDom::new_with_props(collaboration_root, props(fake, "")),
            tree: Tree::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn start_rendered<P: Clone + PartialEq + 'static>(root: fn(P) -> Element, props: P) -> Self {
        install_converter();
        let mut live = Self {
            dom: VirtualDom::new_with_props(root, props),
            tree: Tree::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn click_containing(&mut self, text: &str) {
        let node = self
            .tree
            .live()
            .into_iter()
            .find(|idx| {
                self.tree.els[*idx].tag == "button" && self.tree.text_of(*idx).contains(text)
            })
            .expect("button containing text");
        let id = self.tree.id_of(node);
        self.click_id(id);
    }

    fn settle(&mut self) {
        for _ in 0..48 {
            self.dom.process_events();
            let mutations = self.dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            self.tree.apply(mutations);
            if done {
                break;
            }
        }
    }

    fn showing(&self, needle: &str) -> bool {
        self.tree.text_of(0).contains(needle)
    }

    fn click_id(&mut self, id: ElementId) {
        let event = Event::new(
            Rc::new(PlatformEventData::new(Box::new(MouseData::new(
                ClickData,
            )))) as Rc<dyn Any>,
            true,
        );
        self.dom
            .runtime()
            .handle_event_for_target(RenderTargetId::ROOT, "click", event, id);
        self.settle();
    }

    fn click(&mut self, label: &str) {
        let id = self.tree.id_of(button_node(&self.tree, label));
        self.click_id(id);
    }

    fn click_if_enabled(&mut self, label: &str) -> bool {
        if button_disabled(&self.tree, label) {
            return false;
        }
        self.click(label);
        true
    }

    fn fill(&mut self, id_part: &str, value: &str) {
        let id = self.tree.id_of(field_node(&self.tree, id_part));
        let event = Event::new(
            Rc::new(PlatformEventData::new(Box::new(FormText {
                value: value.to_owned(),
            }))) as Rc<dyn Any>,
            true,
        );
        self.dom
            .runtime()
            .handle_event_for_target(RenderTargetId::ROOT, "input", event, id);
        self.settle();
    }

    fn press_enter(&mut self, id: ElementId) {
        let event = Event::new(
            Rc::new(PlatformEventData::new(Box::new(KeyboardData::new(
                EnterData,
            )))) as Rc<dyn Any>,
            true,
        );
        self.dom
            .runtime()
            .handle_event_for_target(RenderTargetId::ROOT, "keydown", event, id);
        self.settle();
    }
}

#[test]
fn job_record_visit_exception_pending_blocks_second_submit() {
    let fake = Fake::visit_exception_pending();
    let calls = fake.submit_calls.clone();
    let keys = fake.submit_keys.clone();
    let mut live = Live::start_job3(fake);
    live.fill(
        "svc-visit-exception-reason",
        "Gate locked and visitor waiting",
    );
    assert!(live.showing("Report exception"));
    assert!(!button_disabled(&live.tree, "Report exception"));
    assert!(live.click_if_enabled("Report exception"));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(live.showing("Saving…"));
    assert!(button_disabled(&live.tree, "Saving…"));
    assert!(!live.click_if_enabled("Saving…"));
    let field_id = live.tree.id_of(field_node(&live.tree, "svc-visit-exception-reason"));
    live.press_enter(field_id);
    let save_id = live.tree.id_of(button_node(&live.tree, "Saving…"));
    live.press_enter(save_id);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(keys.lock().expect("submit keys").len(), 1);
}

#[test]
fn job_record_visit_exception_unavailable_locks_and_replays_same_key() {
    let fake = Fake::visit_exception_unavailable();
    let calls = fake.submit_calls.clone();
    let keys = fake.submit_keys.clone();
    let mut live = Live::start_job3(fake);
    live.fill(
        "svc-visit-exception-reason",
        "Gate locked and visitor waiting",
    );
    assert!(live.showing("Report exception"));
    assert!(!button_disabled(&live.tree, "Report exception"));
    assert!(live.click_if_enabled("Report exception"));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(live.showing("visit store unreachable"));
    let section = section_node(&live.tree, "Report visit exception");
    let buttons = section_buttons(&live.tree, section, "Try again");
    assert_eq!(buttons.len(), 2);
    assert_eq!(live.tree.attr(buttons[0], "disabled"), Some("true"));
    assert_eq!(live.tree.attr(buttons[1], "disabled"), None);
    assert!(field_disabled(&live.tree, "svc-visit-exception-reason"));
    let locked_id = live.tree.id_of(buttons[0]);
    live.click_id(locked_id);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let field_id = live.tree.id_of(field_node(&live.tree, "svc-visit-exception-reason"));
    live.press_enter(field_id);
    let save_id = live.tree.id_of(buttons[0]);
    live.press_enter(save_id);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let retry_id = live.tree.id_of(buttons[1]);
    live.click_id(retry_id);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    let recorded = keys.lock().expect("submit keys").clone();
    assert_eq!(recorded.len(), 2);
    assert_eq!(recorded[0], recorded[1]);
    let section = section_node(&live.tree, "Report visit exception");
    let buttons = section_buttons(&live.tree, section, "Try again");
    assert_eq!(buttons.len(), 2);
    assert_eq!(live.tree.attr(buttons[0], "disabled"), Some("true"));
}

fn arm_dispatch(live: &mut Live) {
    live.click("Dispatch technician");
    live.fill("svc-reason", "Customer confirmed the visit window");
    let section = section_node(&live.tree, "Dispatch");
    let buttons = section_buttons(&live.tree, section, "Dispatch technician");
    assert_eq!(buttons.len(), 2, "dispatch chip and submit buttons");
    assert_ne!(live.tree.attr(buttons[1], "disabled"), Some("true"));
}

fn submit_dispatch(live: &mut Live) {
    let section = section_node(&live.tree, "Dispatch");
    let buttons = section_buttons(&live.tree, section, "Dispatch technician");
    assert_eq!(buttons.len(), 2, "dispatch chip and submit buttons");
    let submit_id = live.tree.id_of(buttons[1]);
    live.click_id(submit_id);
}

#[test]
fn job_record_dispatch_pending_blocks_second_submit() {
    let fake = Fake::visit_pending();
    let calls = fake.submit_calls.clone();
    let keys = fake.submit_keys.clone();
    let mut live = Live::start_rendered(job_record_root, props(fake, "job2"));
    arm_dispatch(&mut live);
    submit_dispatch(&mut live);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(live.showing("Saving…"));
    assert!(button_disabled(&live.tree, "Saving…"));
    assert!(!live.click_if_enabled("Saving…"));
    let save_id = live.tree.id_of(button_node(&live.tree, "Saving…"));
    live.press_enter(save_id);
    let save_id = live.tree.id_of(button_node(&live.tree, "Saving…"));
    live.click_id(save_id);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(keys.lock().expect("submit keys").len(), 1);
}

#[test]
fn job_record_dispatch_forbidden_resubmit_mints_new_key() {
    let fake = Fake::visit_forbidden();
    let calls = fake.submit_calls.clone();
    let keys = fake.submit_keys.clone();
    let mut live = Live::start_rendered(job_record_root, props(fake, "job2"));
    arm_dispatch(&mut live);
    submit_dispatch(&mut live);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(live.showing("You don't have permission to do this in this workspace"));
    assert!(!field_disabled(&live.tree, "svc-reason"));
    let section = section_node(&live.tree, "Dispatch");
    let buttons = section_buttons(&live.tree, section, "Dispatch technician");
    assert_eq!(buttons.len(), 2);
    assert_ne!(live.tree.attr(buttons[1], "disabled"), Some("true"));
    submit_dispatch(&mut live);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    let recorded = keys.lock().expect("submit keys").clone();
    assert_eq!(recorded.len(), 2);
    assert_ne!(recorded[0], recorded[1]);
}

#[test]
fn job_list_dispatch_unavailable_replays_same_key() {
    let fake = Fake::visit_unavailable();
    let calls = fake.submit_calls.clone();
    let keys = fake.submit_keys.clone();
    let mut live = Live::start_rendered(job_list_root, props(fake, ""));
    live.click_containing("Pump leak");
    arm_dispatch(&mut live);
    submit_dispatch(&mut live);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(live.showing("dispatch store unreachable"));
    let section = section_node(&live.tree, "Dispatch");
    let buttons = section_buttons(&live.tree, section, "Try again");
    assert_eq!(buttons.len(), 2);
    assert_eq!(live.tree.attr(buttons[0], "disabled"), Some("true"));
    assert_eq!(live.tree.attr(buttons[1], "disabled"), None);
    assert!(field_disabled(&live.tree, "svc-reason"));
    let locked_id = live.tree.id_of(buttons[0]);
    live.click_id(locked_id);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    let recorded = keys.lock().expect("submit keys").clone();
    assert_eq!(recorded.len(), 2);
    assert_eq!(recorded[0], recorded[1]);
    let section = section_node(&live.tree, "Dispatch");
    let buttons = section_buttons(&live.tree, section, "Try again");
    assert_eq!(buttons.len(), 2);
    assert_eq!(live.tree.attr(buttons[0], "disabled"), Some("true"));
}

struct SwitchRun {
    live: Live,
    gate: Arc<Gate>,
    fresh_calls: Arc<AtomicUsize>,
    stale_calls: Arc<AtomicUsize>,
}

fn start_switched(stale: Fake, fresh: Fake) -> SwitchRun {
    let gate = stale.detail_gate.clone().expect("detail gate");
    let stale_calls = stale.submit_calls.clone();
    let fresh_calls = fresh.submit_calls.clone();
    let mut live = Live::start_switchable_job3(stale, fresh);
    assert!(gate.waiting() > 0, "stale detail future must be in flight");
    assert!(!live.showing("Stale session aircon"));
    live.click("switch session");
    assert!(live.showing("Fresh session aircon"));
    SwitchRun {
        live,
        gate,
        fresh_calls,
        stale_calls,
    }
}

fn assert_fresh_action(run: &mut SwitchRun) {
    run.live.fill(
        "svc-visit-exception-reason",
        "Gate locked and visitor waiting",
    );
    assert!(run.live.showing("Report exception"));
    assert!(run.live.click_if_enabled("Report exception"));
    assert_eq!(run.fresh_calls.load(Ordering::SeqCst), 1);
    assert_eq!(run.stale_calls.load(Ordering::SeqCst), 0);
    assert!(run.live.showing("Fresh session aircon"));
}

#[test]
fn job_record_switch_before_stale_detail_resolves_never_shows_stale() {
    let mut stale = Fake::sample();
    stale.jobs[2].issue = "Stale session aircon".to_owned();
    stale.detail_gate = Some(Gate::closed());
    let mut fresh = Fake::sample();
    fresh.jobs[2].issue = "Fresh session aircon".to_owned();
    let mut run = start_switched(stale, fresh);
    run.gate.release();
    run.live.settle();
    assert!(run.live.showing("Fresh session aircon"));
    assert!(!run.live.showing("Stale session aircon"));
    assert_fresh_action(&mut run);
    assert!(!run.live.showing("Stale session aircon"));
}

#[test]
fn job_record_switch_before_stale_detail_fails_never_shows_stale_error() {
    let mut stale =
        Fake::failing(ServiceError::Unavailable("stale session store down".to_owned()));
    stale.detail_gate = Some(Gate::closed());
    let mut fresh = Fake::sample();
    fresh.jobs[2].issue = "Fresh session aircon".to_owned();
    let mut run = start_switched(stale, fresh);
    run.gate.release();
    run.live.settle();
    assert!(run.live.showing("Fresh session aircon"));
    assert!(!run.live.showing("stale session store down"));
    assert_fresh_action(&mut run);
    assert!(!run.live.showing("stale session store down"));
}

#[test]
fn job_record_switch_to_forbidden_clears_previous_detail() {
    let previous = [
        "Compressor fault",
        "Plant 2",
        "Valve kit",
        "Schedule visit",
        "Reserve parts",
    ];
    let mut live = Live::start_switchable(
        props(Fake::sample(), "job1"),
        props(Fake::failing(ServiceError::Forbidden), "job2"),
    );
    for needle in previous {
        assert!(
            live.showing(needle),
            "previous job must render before switch: {needle}"
        );
    }
    live.click("switch session");
    assert!(live.showing("No permission"));
    assert!(live.showing(
        "don't have permission to do this in this workspace"
    ));
    assert!(live.showing("Try again"));
    for needle in previous {
        assert!(
            !live.showing(needle),
            "previous job detail leaked after denial: {needle}"
        );
    }
}

#[test]
fn job_record_section_denied_renders_not_found_final_dom_without_fetch() {
    for section in ["parts", "history", "billing", "", "Overview"] {
        let fake = Fake::sample();
        let calls = fake.detail_calls.clone();
        let mut live = Live::start_rendered(
            job_record_section_root,
            section_props(fake, "job1", section),
        );
        assert!(
            live.showing("Job not found"),
            "section {section:?} without not-found in final DOM"
        );
        assert!(
            live.showing("It may belong to another workspace"),
            "section {section:?} without workspace text in final DOM"
        );
        assert!(
            !live.showing("Compressor fault"),
            "section {section:?} leaked detail in final DOM"
        );
        assert!(
            !live.showing("Valve kit"),
            "section {section:?} leaked parts in final DOM"
        );
        assert!(
            !live.showing("Schedule visit"),
            "section {section:?} leaked dispatch in final DOM"
        );
        assert!(
            !live.showing("Try again"),
            "section {section:?} offered retry in final DOM"
        );
        assert_eq!(
            calls.load(Ordering::SeqCst),
            0,
            "section {section:?} fetched detail"
        );
        live.settle();
        assert_eq!(
            calls.load(Ordering::SeqCst),
            0,
            "section {section:?} fetched detail after settle"
        );
    }
}

#[test]
fn job_record_section_overview_renders_detail_final_dom() {
    let fake = Fake::sample();
    let calls = fake.detail_calls.clone();
    let live = Live::start_rendered(
        job_record_section_root,
        section_props(fake, "job1", "overview"),
    );
    assert!(live.showing("Service · acme"));
    assert!(live.showing("Compressor fault"));
    assert!(live.showing("Plant 2"));
    assert!(live.showing("Valve kit"));
    assert!(live.showing("Schedule visit"));
    assert!(live.showing("Reserve parts"));
    assert!(!live.showing("Job not found"));
    assert!(calls.load(Ordering::SeqCst) > 0);
}

#[test]
fn job_record_section_overview_fetch_failures_fail_closed_final_dom() {
    let unauthorized = Live::start_rendered(
        job_record_section_root,
        section_props(
            Fake::failing(ServiceError::Unauthorized),
            "job1",
            "overview",
        ),
    );
    assert!(unauthorized.showing("Sign-in required"));
    assert!(unauthorized.showing("session has expired"));
    assert!(!unauthorized.showing("Compressor fault"));
    assert!(!unauthorized.showing("Valve kit"));

    let forbidden = Live::start_rendered(
        job_record_section_root,
        section_props(Fake::failing(ServiceError::Forbidden), "job1", "overview"),
    );
    assert!(forbidden.showing("No permission"));
    assert!(forbidden.showing(
        "don't have permission to do this in this workspace"
    ));
    assert!(forbidden.showing("Try again"));
    assert!(!forbidden.showing("Compressor fault"));
    assert!(!forbidden.showing("Valve kit"));

    let missing = Live::start_rendered(
        job_record_section_root,
        section_props(Fake::sample(), "gone", "overview"),
    );
    assert!(missing.showing("Job not found"));
    assert!(!missing.showing("Compressor fault"));

    let not_found = Live::start_rendered(
        job_record_section_root,
        section_props(
            Fake::failing(ServiceError::NotFound),
            "job1",
            "overview",
        ),
    );
    assert!(not_found.showing("That record was not found."));
    assert!(!not_found.showing("Compressor fault"));
    assert!(!not_found.showing("Valve kit"));
}

#[test]
fn job_record_section_denied_then_overview_recovers_final_dom() {
    let mut live = Live::start_switchable_section(
        section_props(Fake::sample(), "job1", "parts"),
        section_props(Fake::sample(), "job1", "overview"),
    );
    assert!(live.showing("Job not found"));
    assert!(!live.showing("Compressor fault"));
    live.click("switch section");
    assert!(live.showing("Compressor fault"));
    assert!(live.showing("Valve kit"));
    assert!(!live.showing("Job not found"));
}

#[test]
fn job_record_section_forbidden_then_authorized_recovers_final_dom() {
    let mut live = Live::start_switchable_section(
        section_props(Fake::failing(ServiceError::Forbidden), "job1", "overview"),
        section_props(Fake::sample(), "job1", "overview"),
    );
    assert!(live.showing("No permission"));
    assert!(!live.showing("Compressor fault"));
    live.click("switch section");
    assert!(live.showing("Compressor fault"));
    assert!(live.showing("Schedule visit"));
    assert!(!live.showing("No permission"));
}

#[test]
fn tree_insert_after_and_before_preserve_order() {
    let mut tree = Tree::new();
    tree.apply(Mutations {
        edits: vec![
            Mutation::PushId {
                id: ElementId::from_raw(0),
            },
            Mutation::CreateElement {
                tag: "div".to_owned(),
                ns: None,
            },
            Mutation::CreateText {
                value: "a".to_owned(),
            },
            Mutation::CreateText {
                value: "c".to_owned(),
            },
            Mutation::AppendChildren { m: 2 },
            Mutation::AppendChildren { m: 1 },
            Mutation::Child { index: 0 },
            Mutation::Child { index: 0 },
            Mutation::CreateText {
                value: "b1".to_owned(),
            },
            Mutation::CreateText {
                value: "b2".to_owned(),
            },
            Mutation::InsertAfter { m: 2 },
            Mutation::Pop,
            Mutation::PushId {
                id: ElementId::from_raw(0),
            },
            Mutation::Child { index: 0 },
            Mutation::Child { index: 3 },
            Mutation::CreateText {
                value: "x1".to_owned(),
            },
            Mutation::CreateText {
                value: "x2".to_owned(),
            },
            Mutation::InsertBefore { m: 2 },
        ],
    });
    assert_eq!(tree.text_of(0), "ab1b2x1x2c");
}
