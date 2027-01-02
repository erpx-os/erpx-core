use std::any::Any;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use dioxus::dioxus_vdom::{AttributeValue, ElementId, Event, Mutation, Mutations, RenderTargetId};
use dioxus::html::geometry::{ClientPoint, ElementPoint, PagePoint, ScreenPoint};
use dioxus::html::input_data::{MouseButton, MouseButtonSet};
use dioxus::html::{
    AnimationData, BeforeInputData, CancelData, ClipboardData, Code, CompositionData, DragData,
    FileData, FocusData, FormData, FormValue, HasFileData, HasFormData, HasKeyboardData,
    HasMouseData, HtmlEventConverter, ImageData, InteractionElementOffset, InteractionLocation,
    Key, KeyboardData, Location, MediaData, Modifiers, ModifiersInteraction, MountedData,
    NamedKey,
    MouseData, PlatformEventData, PointerData, PointerInteraction, ResizeData, ScrollData,
    SelectionData, ToggleData, TouchData, TransitionData, VisibleData, WheelData,
    set_event_converter,
};
use dioxus::prelude::*;
use erpx_learn_product_ui::port::{
    Assignment, AssignmentChange, AssignmentDetail, AssignmentPage, AssignmentRequest,
    Certificate, Course,
    CoursePage, DocumentLink, DocumentPage, DocumentSet, Fut, Handoff, HistoryEvent, LearnError,
    LearnPort, Person, PurchaseControls, WorkerSelection, WorkerView, WorkspaceAccess,
};
use erpx_learn_product_ui::screens::{
    AssignmentList, AssignmentRecord, AssignmentRecordPaneSection, AssignmentRecordSection,
    CourseList, CourseRecord, CourseRecordSection,
    LearnHome, LearnerRecord, LearnerRecordPaneSection, LearnerSettings, MineList,
};

#[derive(Clone)]
struct Port(Arc<dyn LearnPort>);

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
    LearnHome(props.port.0, props.holding_slug)
}

fn course_list_root(props: RootProps) -> Element {
    CourseList(props.port.0, props.holding_slug, None)
}

fn course_search_root(props: RootProps) -> Element {
    CourseList(
        props.port.0,
        props.holding_slug,
        Some("Priv".to_owned()),
    )
}

fn course_record_root(props: RootProps) -> Element {
    CourseRecord(props.port.0, props.holding_slug, props.id)
}

fn course_overview_root(props: RootProps) -> Element {
    CourseRecordSection(
        props.port.0,
        props.holding_slug,
        props.id,
        Some("overview".to_owned()),
    )
}

fn course_unknown_root(props: RootProps) -> Element {
    CourseRecordSection(
        props.port.0,
        props.holding_slug,
        props.id,
        Some("history".to_owned()),
    )
}

fn assignment_list_root(props: RootProps) -> Element {
    AssignmentList(props.port.0, props.holding_slug)
}

fn assignment_record_root(props: RootProps) -> Element {
    AssignmentRecord(props.port.0, props.holding_slug, props.id)
}

fn mine_root(props: RootProps) -> Element {
    MineList(props.port.0, props.holding_slug, None, None)
}

fn mine_search_root(props: RootProps) -> Element {
    MineList(
        props.port.0,
        props.holding_slug,
        Some("Privacy".to_owned()),
        None,
    )
}

fn settings_root(props: RootProps) -> Element {
    LearnerSettings(props.port.0, props.holding_slug, None)
}

fn learner_root(props: RootProps) -> Element {
    LearnerRecord(props.port.0, props.holding_slug, props.id)
}

fn learner_pane_root(props: RootProps) -> Element {
    LearnerRecordPaneSection(props.port.0, props.holding_slug, props.id, None)
}

fn selected_settings_root(props: RootProps) -> Element {
    LearnerSettings(props.port.0, props.holding_slug, Some(props.id))
}

fn assignment_overview_root(props: RootProps) -> Element {
    AssignmentRecordSection(
        props.port.0,
        props.holding_slug,
        props.id,
        Some("overview".to_owned()),
    )
}

fn assignment_unknown_root(props: RootProps) -> Element {
    AssignmentRecordSection(
        props.port.0,
        props.holding_slug,
        props.id,
        Some("documents".to_owned()),
    )
}

fn assignment_pane_root(props: RootProps) -> Element {
    AssignmentRecordPaneSection(
        props.port.0,
        props.holding_slug,
        props.id,
        Some("overview".to_owned()),
    )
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

fn sample_courses() -> Vec<Course> {
    vec![
        Course {
            id: "c1".to_owned(),
            title: "Safety basics".to_owned(),
            description: "Shop floor safety".to_owned(),
            provider: "Acme Learn".to_owned(),
            duration_min: 45,
            required_for: "All staff".to_owned(),
            state: "published".to_owned(),
            version: 1,
            created_by: "u1".to_owned(),
            can_read_documents: true,
            can_manage_documents: true,
        },
        Course {
            id: "c2".to_owned(),
            title: "Privacy".to_owned(),
            description: "Data handling".to_owned(),
            provider: "Northstar".to_owned(),
            duration_min: 30,
            required_for: String::new(),
            state: "draft".to_owned(),
            version: 1,
            created_by: "u1".to_owned(),
            can_read_documents: false,
            can_manage_documents: false,
        },
    ]
}

fn sample_assignments() -> Vec<Assignment> {
    vec![
        Assignment {
            id: "a1".to_owned(),
            course_id: "c1".to_owned(),
            course_title: "Safety basics".to_owned(),
            learner_name: "Niran".to_owned(),
            due_date: "2026-01-15".to_owned(),
            state: "in_progress".to_owned(),
            score_bps: Some(9000),
        },
        Assignment {
            id: "a2".to_owned(),
            course_id: "c2".to_owned(),
            course_title: "Privacy".to_owned(),
            learner_name: "Mali".to_owned(),
            due_date: "2026-02-01".to_owned(),
            state: "assigned".to_owned(),
            score_bps: None,
        },
        Assignment {
            id: "a3".to_owned(),
            course_id: "c1".to_owned(),
            course_title: "Safety basics".to_owned(),
            learner_name: "Niran".to_owned(),
            due_date: "2026-01-20".to_owned(),
            state: "completed".to_owned(),
            score_bps: Some(8000),
        },
    ]
}

fn sample_detail(assignment: &Assignment) -> AssignmentDetail {
    AssignmentDetail {
        assignment: assignment.clone(),
        attendance: "attended".to_owned(),
        result_evidence: "evidence-sheet-42".to_owned(),
        completion_reason: "passed-the-practical".to_owned(),
        required_for: "All staff".to_owned(),
        history: vec![HistoryEvent {
            id: "h1".to_owned(),
            action: "complete".to_owned(),
            actor_id: "u2".to_owned(),
            reason: "passed-the-practical".to_owned(),
            state: "completed".to_owned(),
            created_at: 1768435200,
        }],
        handoff: Some(Handoff {
            id: "ho1".to_owned(),
            status: "ready".to_owned(),
            eligibility_code: "ELIG-7".to_owned(),
            source_assignment_version: 3,
        }),
        certificate: Some(Certificate {
            id: "cert1".to_owned(),
            completion_kind: "completion".to_owned(),
            eligibility_code: "ELIG-7".to_owned(),
            valid_from: "2026-01-10".to_owned(),
            expires_on: "2027-01-10".to_owned(),
            evidence_ref: "cert-evidence-7".to_owned(),
            source_assignment_version: 3,
            revocation_id: String::new(),
        }),
        benefit_code: Some("BENEFIT-9".to_owned()),
        version: 3,
        learner_id: "p1".to_owned(),
        learner_eligible: true,
        can_write: true,
        can_review: true,
        can_read_documents: true,
        can_manage_documents: true,
        actor_id: "u1".to_owned(),
    }
}

fn sample_access() -> WorkspaceAccess {
    WorkspaceAccess {
        can_write: true,
        can_review: true,
        actor_id: "u1".to_owned(),
        people: vec![
            Person {
                id: "p1".to_owned(),
                name: "Niran".to_owned(),
            },
            Person {
                id: "p2".to_owned(),
                name: "Mali".to_owned(),
            },
        ],
    }
}

fn sample_document(filename: &str, id: &str) -> DocumentLink {
    DocumentLink {
        id: id.to_owned(),
        filename: filename.to_owned(),
        media_type: "application/pdf".to_owned(),
        bytes: Some(2048),
        source_state: Some("available".to_owned()),
        link_state: "bound".to_owned(),
        preview_available: true,
        created_at: 10,
        expires_at: 999,
    }
}

fn sample_course_docs() -> DocumentPage {
    DocumentPage {
        items: vec![DocumentSet {
            id: "set-1".to_owned(),
            state: "bound".to_owned(),
            required_count: 0,
            expected_target_version: 1,
            links: vec![sample_document("workbook.pdf", "link-1")],
        }],
    }
}

fn sample_cert_docs() -> DocumentPage {
    DocumentPage {
        items: vec![DocumentSet {
            id: "set-9".to_owned(),
            state: "bound".to_owned(),
            required_count: 0,
            expected_target_version: 3,
            links: vec![sample_document("certificate.pdf", "link-9")],
        }],
    }
}

struct Gate {
    open: AtomicBool,
    waker: std::sync::Mutex<Option<std::task::Waker>>,
}

impl Gate {
    fn new() -> Self {
        Self {
            open: AtomicBool::new(false),
            waker: std::sync::Mutex::new(None),
        }
    }

    fn release(&self) {
        self.open.store(true, Ordering::Relaxed);
        let waker = self
            .waker
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take();
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    async fn wait(&self) {
        std::future::poll_fn(|cx| {
            if self.open.load(Ordering::Relaxed) {
                std::task::Poll::Ready(())
            } else {
                let mut slot = self
                    .waker
                    .lock()
                    .unwrap_or_else(|error| error.into_inner());
                *slot = Some(cx.waker().clone());
                std::task::Poll::Pending
            }
        })
        .await
    }
}

#[derive(Clone)]
struct Fake {
    courses: Vec<Course>,
    assignments: Vec<Assignment>,
    fail: Option<LearnError>,
    access_fail: Option<LearnError>,
    purchases_fail: Option<LearnError>,
    hang_access: bool,
    pending: bool,
    course_docs: DocumentPage,
    cert_docs: DocumentPage,
    docs_fail: Option<LearnError>,
    own: bool,
    docs_ok: bool,
    write_ok: bool,
    review_ok: bool,
    stale: bool,
    hang_write: bool,
    write_gate: Option<(Arc<Gate>, LearnError)>,
    write_unavailable: bool,
    write_calls: Arc<AtomicUsize>,
    write_keys: Arc<std::sync::Mutex<Vec<String>>>,
}

impl Fake {
    fn sample() -> Self {
        Self {
            courses: sample_courses(),
            assignments: sample_assignments(),
            fail: None,
            access_fail: None,
            purchases_fail: None,
            hang_access: false,
            pending: false,
            course_docs: sample_course_docs(),
            cert_docs: sample_cert_docs(),
            docs_fail: None,
            own: false,
            docs_ok: false,
            write_ok: true,
            review_ok: true,
            stale: false,
            hang_write: false,
            write_gate: None,
            write_unavailable: false,
            write_calls: Arc::new(AtomicUsize::new(0)),
            write_keys: Arc::new(std::sync::Mutex::new(Vec::new())),
        }
    }

    fn failing(error: LearnError) -> Self {
        let mut fake = Self::sample();
        fake.fail = Some(error);
        fake
    }

    fn access_failing(error: LearnError) -> Self {
        let mut fake = Self::sample();
        fake.access_fail = Some(error);
        fake
    }

    fn purchases_failing(error: LearnError) -> Self {
        let mut fake = Self::sample();
        fake.purchases_fail = Some(error);
        fake
    }

    fn access_pending() -> Self {
        let mut fake = Self::sample();
        fake.hang_access = true;
        fake
    }

    fn empty() -> Self {
        Self {
            courses: Vec::new(),
            assignments: Vec::new(),
            fail: None,
            access_fail: None,
            purchases_fail: None,
            hang_access: false,
            pending: false,
            course_docs: DocumentPage { items: Vec::new() },
            cert_docs: DocumentPage { items: Vec::new() },
            docs_fail: None,
            own: false,
            docs_ok: false,
            write_ok: true,
            review_ok: true,
            stale: false,
            hang_write: false,
            write_gate: None,
            write_unavailable: false,
            write_calls: Arc::new(AtomicUsize::new(0)),
            write_keys: Arc::new(std::sync::Mutex::new(Vec::new())),
        }
    }

    fn hanging() -> Self {
        Self {
            courses: sample_courses(),
            assignments: sample_assignments(),
            fail: None,
            access_fail: None,
            purchases_fail: None,
            hang_access: false,
            pending: true,
            course_docs: sample_course_docs(),
            cert_docs: sample_cert_docs(),
            docs_fail: None,
            own: false,
            docs_ok: false,
            write_ok: true,
            review_ok: true,
            stale: false,
            hang_write: false,
            write_gate: None,
            write_unavailable: false,
            write_calls: Arc::new(AtomicUsize::new(0)),
            write_keys: Arc::new(std::sync::Mutex::new(Vec::new())),
        }
    }

    fn pending_write() -> Self {
        let mut fake = Self::sample();
        fake.hang_write = true;
        fake
    }

    fn gated_write(gate: Arc<Gate>, error: LearnError) -> Self {
        let mut fake = Self::sample();
        fake.write_gate = Some((gate, error));
        fake
    }

    fn unavailable_write() -> Self {
        let mut fake = Self::sample();
        fake.write_unavailable = true;
        fake
    }

    fn no_docs() -> Self {
        let mut fake = Self::sample();
        fake.course_docs = DocumentPage { items: Vec::new() };
        fake.cert_docs = DocumentPage { items: Vec::new() };
        fake
    }

    fn docs_denied() -> Self {
        let mut fake = Self::sample();
        fake.docs_fail = Some(LearnError::Unauthorized);
        fake
    }

    fn completed_own() -> Self {
        let mut fake = Self::sample();
        fake.own = true;
        fake.docs_ok = true;
        fake
    }

    fn reader_other() -> Self {
        let mut fake = Self::sample();
        fake.docs_ok = true;
        fake
    }

    fn completed_own_no_docs() -> Self {
        let mut fake = Self::completed_own();
        fake.cert_docs = DocumentPage { items: Vec::new() };
        fake
    }

    fn denied_role() -> Self {
        let mut fake = Self::sample();
        fake.write_ok = false;
        fake.review_ok = false;
        fake
    }

    fn stale_version() -> Self {
        let mut fake = Self::sample();
        fake.docs_ok = true;
        fake.stale = true;
        fake
    }

    fn draft_reviewable() -> Self {
        let mut fake = Self::sample();
        fake.courses[1].created_by = "u2".to_owned();
        fake
    }

    fn draft_reviewable_denied() -> Self {
        let mut fake = Self::denied_role();
        fake.courses[1].created_by = "u2".to_owned();
        fake
    }

    fn draft_reviewable_stale() -> Self {
        let mut fake = Self::draft_reviewable();
        fake.courses[1].version = 0;
        fake
    }
}

impl LearnPort for Fake {
    fn list_courses<'a>(&'a self) -> Fut<'a, CoursePage> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let page = CoursePage {
            items: self.courses.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_course<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Course>> {
        let found = self.courses.iter().find(|course| course.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_assignments<'a>(&'a self) -> Fut<'a, AssignmentPage> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let page = AssignmentPage {
            items: self.assignments.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_assignment<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Assignment>> {
        let found = self
            .assignments
            .iter()
            .find(|item| item.id == id)
            .cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_assignments_personal<'a>(&'a self, personal: bool) -> Fut<'a, AssignmentPage> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let items = if personal {
            self.assignments
                .iter()
                .filter(|item| item.learner_name == "Niran")
                .cloned()
                .collect()
        } else {
            self.assignments.clone()
        };
        let page = AssignmentPage { items };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_assignment_detail<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<AssignmentDetail>> {
        let own = self.own;
        let docs_ok = self.docs_ok;
        let write_ok = self.write_ok;
        let review_ok = self.review_ok;
        let stale = self.stale;
        let found = self.assignments.iter().find(|item| item.id == id).map(|item| {
            let mut detail = sample_detail(item);
            if own {
                detail.actor_id = "p1".to_owned();
            }
            if !docs_ok {
                detail.can_read_documents = false;
                detail.can_manage_documents = false;
            }
            if !write_ok {
                detail.can_write = false;
            }
            if !review_ok {
                detail.can_review = false;
            }
            if stale {
                detail.version = 0;
            }
            detail
        });
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_course_documents<'a>(
        &'a self,
        _course_id: &'a str,
        _expected_version: i64,
    ) -> Fut<'a, DocumentPage> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let page = self.course_docs.clone();
        let fail = self.docs_fail.clone().or_else(|| self.fail.clone());
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn list_certificate_documents<'a>(
        &'a self,
        _assignment_id: &'a str,
        _expected_version: i64,
    ) -> Fut<'a, DocumentPage> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let page = self.cert_docs.clone();
        let fail = self.docs_fail.clone().or_else(|| self.fail.clone());
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn change_assignment<'a>(
        &'a self,
        _id: &'a str,
        _change: &'a AssignmentChange,
        key: &'a str,
    ) -> Fut<'a, AssignmentDetail> {
        self.write_calls.fetch_add(1, Ordering::Relaxed);
        self.write_keys
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .push(key.to_owned());
        if let Some((gate, error)) = self.write_gate.clone() {
            return Box::pin(async move {
                gate.wait().await;
                Err(error)
            });
        }
        if self.hang_write {
            return Box::pin(std::future::pending());
        }
        if self.write_unavailable {
            return Box::pin(async move {
                Err(LearnError::Unavailable(
                    "Learning service is unavailable.".to_owned(),
                ))
            });
        }
        Box::pin(async move {
            Err(LearnError::Invalid(
                "This workspace cannot record Learning actions.".to_owned(),
            ))
        })
    }

    fn create_assignment<'a>(
        &'a self,
        _request: &'a AssignmentRequest,
        key: &'a str,
    ) -> Fut<'a, Assignment> {
        self.write_calls.fetch_add(1, Ordering::Relaxed);
        self.write_keys
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .push(key.to_owned());
        if self.hang_write {
            return Box::pin(std::future::pending());
        }
        Box::pin(async move {
            Err(LearnError::Invalid(
                "This workspace cannot enroll learners.".to_owned(),
            ))
        })
    }

    fn get_workspace_access<'a>(&'a self) -> Fut<'a, WorkspaceAccess> {
        if self.hang_access {
            return Box::pin(std::future::pending());
        }
        let mut access = sample_access();
        access.can_write = self.write_ok;
        access.can_review = self.review_ok;
        let fail = self.access_fail.clone().or_else(|| self.fail.clone());
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(access),
            }
        })
    }

    fn get_purchase_controls<'a>(&'a self) -> Fut<'a, Option<PurchaseControls>> {
        let fail = self.purchases_fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(None),
            }
        })
    }

    fn get_worker_startup<'a>(
        &'a self,
        _selection: &'a WorkerSelection,
    ) -> Fut<'a, WorkerView> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Err(LearnError::Unavailable(
                    "Learning worker setup is not available in this fake.".to_owned(),
                )),
            }
        })
    }
}

#[test]
fn learn_home_renders_progress_tiles_and_next_up() {
    let rendered = render(home_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Learn · acme");
    assert_has(&rendered, "Learn home");
    assert_has(&rendered, "Courses");
    assert_has(&rendered, "Enrollments");
    assert_has(&rendered, "In progress");
    assert_has(&rendered, "Finished");
    assert_has(&rendered, "1 of 3 finished (33%)");
    assert_has(&rendered, "Course progress");
    assert_has(&rendered, "Next up");
    assert_has(&rendered, "Safety basics");
    assert_has(&rendered, "In progress · Niran · Due 2026-01-15");
    assert_has(&rendered, "+1 more waiting after this one.");
    assert_has(&rendered, "All enrollments");
    assert!(rendered.tags.iter().any(|tag| tag == "section"));
}

#[test]
fn learn_home_pending_shows_loading_tiles() {
    let rendered = render(home_root, props(Fake::hanging(), ""));
    assert_has(&rendered, "Learn home");
    assert_has(&rendered, "Loading");
    assert_lacks(&rendered, "1 of 3 finished (33%)");
    assert_lacks(&rendered, "Safety basics");
}

#[test]
fn learn_home_unauthorized_shows_sign_in_and_no_progress() {
    let rendered = render(
        home_root,
        props(Fake::failing(LearnError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "1 of 3 finished (33%)");
    assert_lacks(&rendered, "Safety basics");
}

#[test]
fn learn_home_empty_has_no_progress_card() {
    let rendered = render(home_root, props(Fake::empty(), ""));
    assert_has(&rendered, "Learn home");
    assert_has(&rendered, "First page");
    assert_lacks(&rendered, "1 of 3 finished (33%)");
    assert_lacks(&rendered, "Next up");
}

#[test]
fn course_list_renders_rows() {
    let rendered = render(course_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Learn · acme");
    assert_has(&rendered, "Courses");
    assert_has(&rendered, "Safety basics");
    assert_has(&rendered, "Acme Learn · published");
    assert_has(&rendered, "45 min");
    assert_has(&rendered, "Privacy");
    assert_has(&rendered, "Northstar · draft");
    assert_has(&rendered, "30 min");
    assert_has(&rendered, "Create course");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn course_list_initial_search_filters_rows() {
    let rendered = render(course_search_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Privacy");
    assert_lacks(&rendered, "Safety basics");
}

#[test]
fn course_list_empty_shows_empty_state() {
    let rendered = render(course_list_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No courses yet");
    assert_lacks(&rendered, "Safety basics");
}

#[test]
fn course_list_unauthorized_shows_sign_in() {
    let rendered = render(
        course_list_root,
        props(Fake::failing(LearnError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Safety basics");
}

#[test]
fn course_list_package_required_shows_package_denial_without_create_or_empty() {
    let rendered = render(
        course_list_root,
        props(Fake::failing(LearnError::PackageRequired), ""),
    );
    assert_has(&rendered, "does not include this Learning command");
    assert_lacks(&rendered, "Sign-in required");
    assert_lacks(&rendered, "Safety basics");
    assert_lacks(&rendered, "No courses yet");
    assert_lacks(&rendered, "Create a course");
    assert_lacks(&rendered, "Loading course options");
}

#[test]
fn course_list_access_failure_shows_error_without_create_or_loading() {
    let rendered = render(
        course_list_root,
        props(
            Fake::access_failing(LearnError::Unavailable(
                "Learning workspace access is not available in this workspace.".to_owned(),
            )),
            "",
        ),
    );
    assert_has(&rendered, "Safety basics");
    assert_has(&rendered, "Learning workspace access is not available");
    assert_lacks(&rendered, "does not include this Learning command");
    assert_lacks(&rendered, "Create a course");
    assert_lacks(&rendered, "Create course");
    assert_lacks(&rendered, "Loading course options");
}

#[test]
fn course_list_purchases_failure_shows_error_without_create_or_package_denial() {
    let rendered = render(
        course_list_root,
        props(
            Fake::purchases_failing(LearnError::Unavailable(
                "purchase controls unavailable".to_owned(),
            )),
            "",
        ),
    );
    assert_has(&rendered, "Safety basics");
    assert_has(&rendered, "purchase controls unavailable");
    assert_lacks(&rendered, "does not include this Learning command");
    assert_lacks(&rendered, "Create a course");
    assert_lacks(&rendered, "Create course");
    assert_lacks(&rendered, "Loading course options");
}

#[test]
fn course_list_access_pending_shows_rows_without_create_or_loading() {
    let rendered = render(course_list_root, props(Fake::access_pending(), ""));
    assert_has(&rendered, "Safety basics");
    assert_has(&rendered, "45 min");
    assert_lacks(&rendered, "Create a course");
    assert_lacks(&rendered, "Create course");
    assert_lacks(&rendered, "Loading course options");
}

#[test]
fn course_list_gate_denied_shows_sign_in_without_course_leak() {
    let access_denied = render(
        course_list_root,
        props(Fake::access_failing(LearnError::Unauthorized), ""),
    );
    assert_has(&access_denied, "Sign-in required");
    assert_has(&access_denied, "session has expired");
    assert_lacks(&access_denied, "Safety basics");
    assert_lacks(&access_denied, "Privacy");
    assert_lacks(&access_denied, "Search courses");
    assert_lacks(&access_denied, "No courses yet");
    assert_lacks(&access_denied, "Create a course");
    assert_lacks(&access_denied, "Create course");

    let purchases_denied = render(
        course_list_root,
        props(Fake::purchases_failing(LearnError::Unauthorized), ""),
    );
    assert_has(&purchases_denied, "Sign-in required");
    assert_has(&purchases_denied, "session has expired");
    assert_lacks(&purchases_denied, "Safety basics");
    assert_lacks(&purchases_denied, "Privacy");
    assert_lacks(&purchases_denied, "Search courses");
    assert_lacks(&purchases_denied, "No courses yet");
    assert_lacks(&purchases_denied, "Create a course");
    assert_lacks(&purchases_denied, "Create course");
}

#[test]
fn course_record_renders_detail_and_enrollment_progress() {
    let rendered = render(course_record_root, props(Fake::sample(), "c1"));
    assert_has(&rendered, "Learn · acme");
    assert_has(&rendered, "Title");
    assert_has(&rendered, "Safety basics");
    assert_has(&rendered, "Shop floor safety");
    assert_has(&rendered, "Acme Learn");
    assert_has(&rendered, "45 min");
    assert_has(&rendered, "All staff");
    assert_has(&rendered, "published");
    assert_has(&rendered, "Enrollment progress");
    assert_has(&rendered, "1 of 2 finished (50%)");
    assert_has(&rendered, "Average score");
    assert_has(&rendered, "85%");
    assert_has(&rendered, "In progress · Due 2026-01-15");
    assert_has(&rendered, "Completed · Due 2026-01-20");
    assert_has(&rendered, "Choose learner");
    assert_has(&rendered, "Enroll learner");
    assert!(rendered.tags.iter().any(|tag| tag == "dl"));
}

#[test]
fn course_record_missing_shows_not_found() {
    let rendered = render(course_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Course not found");
    assert_has(&rendered, "It may belong to another workspace");
    assert_has(&rendered, "No enrollments for this course yet.");
    assert_lacks(&rendered, "Shop floor safety");
}

#[test]
fn course_record_unauthorized_shows_sign_in() {
    let rendered = render(
        course_record_root,
        props(Fake::failing(LearnError::Unauthorized), "c1"),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Shop floor safety");
}

#[test]
fn course_overview_renders_permitted_without_carryover_and_denied_shows_sign_in() {
    let overview = render(course_overview_root, props(Fake::sample(), "c1"));
    assert_has(&overview, "Learn · acme");
    assert_has(&overview, "Safety basics");
    assert_has(&overview, "Shop floor safety");
    assert_has(&overview, "45 min");
    assert_has(&overview, "Enrollment progress");
    assert_has(&overview, "1 of 2 finished (50%)");
    assert_lacks(&overview, "Privacy");
    assert_lacks(&overview, "2026-02-01");
    assert_lacks(&overview, "Course not found");
    assert_lacks(&overview, "Sign-in required");

    let denied = render(
        course_overview_root,
        props(Fake::failing(LearnError::Unauthorized), "c1"),
    );
    assert_has(&denied, "Sign-in required");
    assert_has(&denied, "session has expired");
    assert_lacks(&denied, "Safety basics");
    assert_lacks(&denied, "Shop floor safety");
    assert_lacks(&denied, "Enrollment progress");
    assert_lacks(&denied, "Enroll learner");

    let unknown = render(course_unknown_root, props(Fake::sample(), "c1"));
    assert_has(&unknown, "Course not found");
    assert_has(&unknown, "It may belong to another workspace");
    assert_lacks(&unknown, "Safety basics");
    assert_lacks(&unknown, "Shop floor safety");
    assert_lacks(&unknown, "Enrollment progress");
}

#[test]
fn assignment_list_renders_rows() {
    let rendered = render(assignment_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Learn · acme");
    assert_has(&rendered, "Assignments");
    assert_has(&rendered, "Safety basics");
    assert_has(&rendered, "Niran · in_progress");
    assert_has(&rendered, "90%");
    assert_has(&rendered, "Privacy");
    assert_has(&rendered, "Mali · assigned");
    assert_has(&rendered, "Niran · completed");
    assert_has(&rendered, "80%");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn assignment_list_empty_shows_empty_state() {
    let rendered = render(assignment_list_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No assignments yet");
    assert_lacks(&rendered, "Niran · in_progress");
}

#[test]
fn assignment_list_unauthorized_shows_sign_in() {
    let rendered = render(
        assignment_list_root,
        props(Fake::failing(LearnError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Niran · in_progress");
}

#[test]
fn assignment_record_renders_evidence_and_certificate() {
    let rendered = render(assignment_record_root, props(Fake::sample(), "a1"));
    assert_has(&rendered, "Learn · acme");
    assert_has(&rendered, "Assignment");
    assert_has(&rendered, "Safety basics");
    assert_has(&rendered, "Niran");
    assert_has(&rendered, "2026-01-15");
    assert_has(&rendered, "90%");
    assert_has(&rendered, "Attendance");
    assert_has(&rendered, "attended");
    assert_has(&rendered, "Result evidence");
    assert_has(&rendered, "evidence-sheet-42");
    assert_has(&rendered, "Completion reason");
    assert_has(&rendered, "passed-the-practical");
    assert_has(&rendered, "Progress history");
    assert_has(&rendered, "complete · completed");
    assert_has(&rendered, "Certificate");
    assert_has(&rendered, "cert-evidence-7");
    assert_has(&rendered, "ELIG-7");
    assert_has(&rendered, "Benefit handoff ready · ELIG-7");
    assert_has(&rendered, "Benefit continuation available · BENEFIT-9");
    assert_has(&rendered, "Review your Benefits eligibility");
    assert_has(
        &rendered,
        "/holdings/acme/people-organization/benefits/enrollments",
    );
    assert_has(
        &rendered,
        "Benefits checks the current employee, enrollment window and retained certificate before creating coverage.",
    );
    assert_has(&rendered, "Waive");
    assert_has(&rendered, "Cancel");
    assert_has(&rendered, "Revocation reason");
    assert_has(&rendered, "Revoke certificate");
    assert!(rendered.tags.iter().any(|tag| tag == "dl"));
    assert!(rendered.tags.iter().any(|tag| tag == "ol"));
}

#[test]
fn assignment_record_missing_shows_not_found() {
    let rendered = render(assignment_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Assignment not found");
    assert_has(&rendered, "It may belong to another workspace");
    assert_lacks(&rendered, "evidence-sheet-42");
}

#[test]
fn assignment_pane_deep_link_missing_shows_not_found_without_fallthrough_or_actions() {
    let rendered = render(assignment_pane_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Assignment not found");
    assert_has(&rendered, "It may belong to another workspace");
    assert_lacks(&rendered, "Safety basics");
    assert_lacks(&rendered, "Privacy");
    assert_lacks(&rendered, "Mali");
    assert_lacks(&rendered, "2026-02-01");
    assert_lacks(&rendered, "evidence-sheet-42");
    assert_lacks(&rendered, "cert-evidence-7");
    assert_lacks(&rendered, "Waive");
    assert_lacks(&rendered, "Cancel");
    assert_lacks(&rendered, "Revoke certificate");
}

#[test]
fn assignment_record_unauthorized_shows_sign_in() {
    let rendered = render(
        assignment_record_root,
        props(Fake::failing(LearnError::Unauthorized), "a1"),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "evidence-sheet-42");
    assert_lacks(&rendered, "cert-evidence-7");
}

#[test]
fn assignment_overview_renders_authorized_context_only_without_carryover() {
    let overview = render(assignment_overview_root, props(Fake::sample(), "a1"));
    assert_has(&overview, "Learn · acme");
    assert_has(&overview, "Assignment");
    assert_has(&overview, "Safety basics");
    assert_has(&overview, "Niran");
    assert_has(&overview, "2026-01-15");
    assert_has(&overview, "evidence-sheet-42");
    assert_has(&overview, "cert-evidence-7");
    assert_lacks(&overview, "Privacy");
    assert_lacks(&overview, "Mali");
    assert_lacks(&overview, "2026-02-01");
    assert_lacks(&overview, "2026-01-20");
    assert_lacks(&overview, "Assignment not found");
    assert_lacks(&overview, "Sign-in required");

    let denied = render(
        assignment_overview_root,
        props(Fake::failing(LearnError::Unauthorized), "a1"),
    );
    assert_has(&denied, "Sign-in required");
    assert_has(&denied, "session has expired");
    assert_lacks(&denied, "Safety basics");
    assert_lacks(&denied, "evidence-sheet-42");
    assert_lacks(&denied, "cert-evidence-7");

    let unknown = render(assignment_unknown_root, props(Fake::sample(), "a1"));
    assert_has(&unknown, "Assignment not found");
    assert_has(&unknown, "It may belong to another workspace");
    assert_lacks(&unknown, "Safety basics");
    assert_lacks(&unknown, "evidence-sheet-42");
    assert_lacks(&unknown, "cert-evidence-7");
}

#[test]
fn assignment_deep_link_denied_read_no_stale_details_valid_overview() {
    let valid_overview = render(assignment_overview_root, props(Fake::sample(), "a1"));
    assert_has(&valid_overview, "Safety basics");
    assert_has(&valid_overview, "Niran");
    assert_has(&valid_overview, "evidence-sheet-42");
    assert_has(&valid_overview, "cert-evidence-7");

    let denied_overview = render(
        assignment_overview_root,
        props(Fake::failing(LearnError::Unauthorized), "a1"),
    );
    assert_has(&denied_overview, "Sign-in required");
    assert_has(&denied_overview, "session has expired");
    assert_lacks(&denied_overview, "Safety basics");
    assert_lacks(&denied_overview, "Niran");
    assert_lacks(&denied_overview, "evidence-sheet-42");
    assert_lacks(&denied_overview, "cert-evidence-7");
    assert_lacks(&denied_overview, "ELIG-7");
    assert_lacks(&denied_overview, "BENEFIT-9");
    assert_lacks(&denied_overview, "passed-the-practical");

    let denied_record = render(
        assignment_record_root,
        props(Fake::failing(LearnError::Unauthorized), "a1"),
    );
    assert_has(&denied_record, "Sign-in required");
    assert_has(&denied_record, "session has expired");
    assert_lacks(&denied_record, "Safety basics");
    assert_lacks(&denied_record, "evidence-sheet-42");
    assert_lacks(&denied_record, "cert-evidence-7");
    assert_lacks(&denied_record, "Review your Benefits eligibility");
    assert_lacks(
        &denied_record,
        "/holdings/acme/people-organization/benefits/enrollments",
    );

    let valid_record = render(assignment_record_root, props(Fake::sample(), "a1"));
    assert_has(&valid_record, "Safety basics");
    assert_has(&valid_record, "evidence-sheet-42");
    assert_has(&valid_record, "Benefit continuation available · BENEFIT-9");
    assert_lacks(&valid_record, "Sign-in required");
    assert_lacks(&valid_record, "Assignment not found");
}

#[test]
fn mine_list_renders_personal_rows_only() {
    let rendered = render(mine_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Learn · acme");
    assert_has(&rendered, "My learning");
    assert_has(&rendered, "Niran · in_progress");
    assert_has(&rendered, "90%");
    assert_has(&rendered, "Niran · completed");
    assert_has(&rendered, "80%");
    assert_lacks(&rendered, "Mali");
}

#[test]
fn mine_list_initial_search_filters_rows() {
    let rendered = render(mine_search_root, props(Fake::sample(), ""));
    assert_has(&rendered, "No enrollments match your search.");
    assert_lacks(&rendered, "Niran · in_progress");
    assert_lacks(&rendered, "Niran · completed");
}

#[test]
fn mine_list_unauthorized_shows_sign_in() {
    let rendered = render(
        mine_root,
        props(Fake::failing(LearnError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Niran · in_progress");
    assert_lacks(&rendered, "No enrollments yet");
    assert_lacks(&rendered, "Search my learning");
}

#[test]
fn mine_list_shows_personal_course_progress_percentage() {
    let rendered = render(mine_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Course progress");
    assert_has(&rendered, "1 of 2 finished (50%)");
    assert_lacks(&rendered, "1 of 3 finished (33%)");
    let empty = render(mine_root, props(Fake::empty(), ""));
    assert_has(&empty, "No enrollments yet");
    assert_lacks(&empty, "finished (");
    let denied = render(
        mine_root,
        props(Fake::failing(LearnError::Unauthorized), ""),
    );
    assert_has(&denied, "Sign-in required");
    assert_lacks(&denied, "finished (");
}

#[test]
fn learner_settings_unauthorized_shows_sign_in() {
    let rendered = render(
        settings_root,
        props(Fake::failing(LearnError::Unauthorized), ""),
    );
    assert_has(&rendered, "Prepare a Learning learner");
    assert_has(&rendered, "Learner preparation");
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
}

#[test]
fn learner_record_unauthorized_shows_sign_in() {
    let rendered = render(
        learner_root,
        props(Fake::failing(LearnError::Unauthorized), "p1"),
    );
    assert_has(&rendered, "Prepare a Learning learner");
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
}

#[test]
fn learner_record_pane_loads_learner_record() {
    let rendered = render(learner_pane_root, props(Fake::sample(), "p1"));
    assert_has(&rendered, "Prepare a Learning learner");
    assert_has(&rendered, "Learner preparation");
    assert_lacks(&rendered, "Learner not found");
}

#[test]
fn learner_record_pane_unauthorized_shows_sign_in() {
    let rendered = render(
        learner_pane_root,
        props(Fake::failing(LearnError::Unauthorized), "p1"),
    );
    assert_has(&rendered, "Prepare a Learning learner");
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
}

#[test]
fn selected_learner_settings_render_authorized_context_only_without_carryover() {
    let selected = render(selected_settings_root, props(Fake::sample(), "p1"));
    assert_has(&selected, "Learn · acme");
    assert_has(&selected, "Prepare a Learning learner");
    assert_has(&selected, "Learner preparation");
    assert_has(&selected, "Learning worker setup is not available in this fake.");
    assert_lacks(&selected, "Sign-in required");
    assert_lacks(&selected, "Learner not found");
    assert_lacks(&selected, "Mali");
    assert_lacks(&selected, "Safety basics");
    assert_lacks(&selected, "evidence-sheet-42");

    let denied = render(
        selected_settings_root,
        props(Fake::failing(LearnError::Unauthorized), "p1"),
    );
    assert_has(&denied, "Prepare a Learning learner");
    assert_has(&denied, "Sign-in required");
    assert_has(&denied, "session has expired");
    assert_lacks(
        &denied,
        "Learning worker setup is not available in this fake.",
    );
    assert_lacks(&denied, "Mali");
    assert_lacks(&denied, "Safety basics");
}

#[test]
fn course_record_renders_course_documents() {
    let rendered = render(course_record_root, props(Fake::sample(), "c1"));
    assert_has(&rendered, "Course material");
    assert_has(&rendered, "workbook.pdf");
    assert_has(&rendered, "application/pdf");
    assert_has(&rendered, "Ready");
    assert!(rendered.tags.iter().any(|tag| tag == "ul"));
}

#[test]
fn course_record_empty_documents_shows_empty_state() {
    let rendered = render(course_record_root, props(Fake::no_docs(), "c1"));
    assert_has(&rendered, "Course material");
    assert_has(&rendered, "No documents yet.");
    assert_has(&rendered, "Safety basics");
    assert_lacks(&rendered, "workbook.pdf");
}

#[test]
fn course_record_denied_documents_shows_sign_in_without_files() {
    let rendered = render(course_record_root, props(Fake::docs_denied(), "c1"));
    assert_has(&rendered, "Course material");
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_has(&rendered, "Safety basics");
    assert_lacks(&rendered, "workbook.pdf");
}

#[test]
fn assignment_record_renders_certificate_documents_for_own_completion() {
    let rendered = render(assignment_record_root, props(Fake::completed_own(), "a3"));
    assert_has(&rendered, "Completion certificate");
    assert_has(&rendered, "certificate.pdf");
    assert_has(&rendered, "Ready");
}

#[test]
fn assignment_record_hides_certificate_documents_without_document_read() {
    let rendered = render(assignment_record_root, props(Fake::sample(), "a3"));
    assert_has(&rendered, "Safety basics");
    assert_lacks(&rendered, "Completion certificate");
    assert_lacks(&rendered, "certificate.pdf");
}

#[test]
fn assignment_record_shows_certificate_documents_for_document_reader() {
    let rendered = render(assignment_record_root, props(Fake::reader_other(), "a3"));
    assert_has(&rendered, "Completion certificate");
    assert_has(&rendered, "certificate.pdf");
    assert_has(&rendered, "Ready");
}

#[test]
fn assignment_record_empty_certificate_documents_shows_empty_state() {
    let rendered = render(
        assignment_record_root,
        props(Fake::completed_own_no_docs(), "a3"),
    );
    assert_has(&rendered, "Completion certificate");
    assert_has(&rendered, "No documents yet.");
    assert_lacks(&rendered, "certificate.pdf");
}

#[test]
fn assignment_record_denied_role_suppresses_actions_and_revoke() {
    let rendered = render(assignment_record_root, props(Fake::denied_role(), "a1"));
    assert_has(&rendered, "Safety basics");
    assert_has(&rendered, "evidence-sheet-42");
    assert_has(&rendered, "You do not have write access in this workspace");
    assert_has(
        &rendered,
        "Only a reviewer with write access can revoke this certificate.",
    );
    assert_lacks(&rendered, "Waive");
    assert_lacks(&rendered, "Cancel");
    assert_lacks(&rendered, "Revocation reason");
    assert_lacks(&rendered, "Revoke certificate");
}

#[test]
fn assignment_record_stale_version_suppresses_actions_and_revoke() {
    let rendered = render(assignment_record_root, props(Fake::stale_version(), "a1"));
    assert_has(&rendered, "Safety basics");
    assert_has(
        &rendered,
        "Refresh this enrollment before recording an action.",
    );
    assert_has(
        &rendered,
        "Refresh this enrollment before checking eligibility.",
    );
    assert_lacks(&rendered, "Waive");
    assert_lacks(&rendered, "Cancel");
    assert_lacks(&rendered, "Revocation reason");
    assert_lacks(&rendered, "Revoke certificate");
    assert_lacks(&rendered, "Completion certificate");
    assert_lacks(&rendered, "certificate.pdf");
}

#[test]
fn course_record_denied_role_suppresses_enroll_and_review() {
    let rendered = render(course_record_root, props(Fake::denied_role(), "c1"));
    assert_has(&rendered, "Safety basics");
    assert_has(
        &rendered,
        "Only a reviewer with write access can review this course.",
    );
    assert_has(
        &rendered,
        "Only a reviewer with write access can enroll learners.",
    );
    assert_lacks(&rendered, "Publish");
    assert_lacks(&rendered, "Reject");
    assert_lacks(&rendered, "Retire");
    assert_lacks(&rendered, "Choose learner");
    assert_lacks(&rendered, "Enroll learner");
}

#[test]
fn course_list_denied_role_suppresses_create() {
    let rendered = render(course_list_root, props(Fake::denied_role(), ""));
    assert_has(&rendered, "Safety basics");
    assert_has(
        &rendered,
        "Only a user with write access can create courses.",
    );
    assert_lacks(&rendered, "Create course");
}

#[test]
fn course_record_draft_review_actions_require_current_reviewer() {
    let authorized = render(course_record_root, props(Fake::draft_reviewable(), "c2"));
    assert_has(&authorized, "Privacy");
    assert_has(&authorized, "Data handling");
    assert_has(&authorized, "draft");
    assert_has(&authorized, "Review course");
    assert_has(&authorized, "Publish");
    assert_has(&authorized, "Reject");
    assert_has(&authorized, "Review reason");
    assert_has(
        &authorized,
        "Enrollments open when this course is published.",
    );
    assert_lacks(
        &authorized,
        "Only a reviewer with write access can review this course.",
    );

    let denied = render(
        course_record_root,
        props(Fake::draft_reviewable_denied(), "c2"),
    );
    assert_has(&denied, "Privacy");
    assert_has(
        &denied,
        "Only a reviewer with write access can review this course.",
    );
    assert_lacks(&denied, "Publish");
    assert_lacks(&denied, "Reject");

    let stale = render(
        course_record_root,
        props(Fake::draft_reviewable_stale(), "c2"),
    );
    assert_has(&stale, "Privacy");
    assert_has(&stale, "This course can no longer be reviewed.");
    assert_lacks(&stale, "Publish");
    assert_lacks(&stale, "Reject");
}

struct El {
    tag: String,
    text: String,
    attrs: Vec<(String, String)>,
    on: Vec<String>,
    kids: Vec<usize>,
    parent: Option<usize>,
}

impl El {
    fn blank(tag: &str) -> Self {
        Self {
            tag: tag.to_owned(),
            text: String::new(),
            attrs: Vec::new(),
            on: Vec::new(),
            kids: Vec::new(),
            parent: None,
        }
    }
}

struct Tree {
    els: Vec<El>,
    by_id: HashMap<usize, usize>,
    stack: Vec<usize>,
}

impl Tree {
    fn new() -> Self {
        Self {
            els: vec![El::blank("#root")],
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
            on: src.on.clone(),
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
                    self.els.push(El::blank(&tag));
                    self.stack.push(at);
                }
                Mutation::CreateText { value } => {
                    let at = self.els.len();
                    let mut el = El::blank("");
                    el.text = value;
                    self.els.push(el);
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
                    let kids = std::mem::take(&mut self.els[node].kids);
                    for kid in kids {
                        self.els[kid].parent = None;
                    }
                }
                Mutation::NewEventListener { name } => {
                    let node = self.top();
                    if !self.els[node].on.contains(&name) {
                        self.els[node].on.push(name);
                    }
                }
                Mutation::RemoveEventListener { name } => {
                    let node = self.top();
                    self.els[node].on.retain(|on| *on != name);
                }
                Mutation::Remove => {
                    if let Some(node) = self.stack.pop() {
                        self.detach(node);
                    }
                }
            }
        }
    }

    fn text_of(&self, idx: usize) -> String {
        let mut out = self.els[idx].text.clone();
        for kid in self.els[idx].kids.clone() {
            out.push_str(&self.text_of(kid));
        }
        out
    }

    fn id_of(&self, idx: usize) -> Option<ElementId> {
        self.by_id
            .iter()
            .find(|(_, node)| **node == idx)
            .map(|(raw, _)| ElementId::from_raw(*raw))
    }
}

fn live_els(tree: &Tree) -> Vec<usize> {
    fn walk(tree: &Tree, idx: usize, out: &mut Vec<usize>) {
        out.push(idx);
        for kid in tree.els[idx].kids.clone() {
            walk(tree, kid, out);
        }
    }
    let mut out = Vec::new();
    walk(tree, 0, &mut out);
    out
}

fn button_id(tree: &Tree, needle: &str) -> ElementId {
    let idx = live_els(tree)
        .into_iter()
        .find(|idx| tree.els[*idx].tag == "button" && tree.text_of(*idx).contains(needle))
        .expect("button not found");
    tree.id_of(idx).expect("button element id")
}

fn field_id(tree: &Tree, id: &str) -> ElementId {
    let idx = live_els(tree)
        .into_iter()
        .find(|idx| {
            tree.els[*idx]
                .attrs
                .iter()
                .any(|(key, value)| key == "id" && value == id)
        })
        .expect("field not found");
    tree.id_of(idx).expect("field element id")
}

fn submit_idx(tree: &Tree, needle: &str) -> usize {
    live_els(tree)
        .into_iter()
        .find(|idx| {
            tree.els[*idx].tag == "button"
                && tree.els[*idx]
                    .attrs
                    .iter()
                    .any(|(key, value)| key == "class" && value == "lrn-btn")
                && tree.text_of(*idx).contains(needle)
        })
        .expect("submit button not found")
}

fn submit_disabled_at(tree: &Tree, idx: usize) -> bool {
    tree.els[idx]
        .attrs
        .iter()
        .any(|(key, value)| key == "disabled" && value != "false")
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

struct FormText {
    value: String,
}

impl HasFileData for FormText {
    fn files(&self) -> Vec<FileData> {
        Vec::new()
    }
}

impl HasFormData for FormText {
    fn value(&self) -> String {
        self.value.clone()
    }

    fn valid(&self) -> bool {
        true
    }

    fn values(&self) -> Vec<(String, FormValue)> {
        vec![(
            "value".to_owned(),
            FormValue::Text(self.value.clone()),
        )]
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct KeyData {
    key: Key,
    code: Code,
}

impl ModifiersInteraction for KeyData {
    fn modifiers(&self) -> Modifiers {
        Modifiers::empty()
    }
}

impl HasKeyboardData for KeyData {
    fn key(&self) -> Key {
        self.key.clone()
    }

    fn code(&self) -> Code {
        self.code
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
        let data = event
            .downcast::<KeyData>()
            .expect("key events carry key data");
        KeyboardData::new(KeyData {
            key: data.key.clone(),
            code: data.code,
        })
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

#[derive(Clone)]
struct SwitchProps {
    first: Port,
    second: Port,
    gate: Arc<AtomicBool>,
}

impl PartialEq for SwitchProps {
    fn eq(&self, other: &Self) -> bool {
        self.first == other.first
            && self.second == other.second
            && Arc::ptr_eq(&self.gate, &other.gate)
    }
}

fn assignment_switch_root(props: SwitchProps) -> Element {
    if props.gate.load(Ordering::Relaxed) {
        AssignmentList(props.second.0, "other".to_owned())
    } else {
        AssignmentList(props.first.0, "acme".to_owned())
    }
}

fn course_switch_root(props: SwitchProps) -> Element {
    if props.gate.load(Ordering::Relaxed) {
        CourseList(props.second.0, "other".to_owned(), None)
    } else {
        CourseList(props.first.0, "acme".to_owned(), None)
    }
}

fn assignment_pane_switch_root(props: SwitchProps) -> Element {
    if props.gate.load(Ordering::Relaxed) {
        AssignmentRecordPaneSection(
            props.second.0,
            "other".to_owned(),
            "a1".to_owned(),
            Some("overview".to_owned()),
        )
    } else {
        AssignmentRecordPaneSection(
            props.first.0,
            "acme".to_owned(),
            "a1".to_owned(),
            Some("overview".to_owned()),
        )
    }
}

fn assignment_pane_unknown_switch_root(props: SwitchProps) -> Element {
    AssignmentRecordPaneSection(
        props.first.0,
        "acme".to_owned(),
        "a1".to_owned(),
        Some("documents".to_owned()),
    )
}

fn mine_switch_root(props: SwitchProps) -> Element {
    if props.gate.load(Ordering::Relaxed) {
        MineList(props.second.0, "other".to_owned(), None, None)
    } else {
        MineList(props.first.0, "acme".to_owned(), None, None)
    }
}

fn course_record_switch_root(props: SwitchProps) -> Element {
    if props.gate.load(Ordering::Relaxed) {
        CourseRecord(props.second.0, "other".to_owned(), "c2".to_owned())
    } else {
        CourseRecord(props.first.0, "acme".to_owned(), "c1".to_owned())
    }
}

struct Live {
    dom: VirtualDom,
    tree: Tree,
    gate: Arc<AtomicBool>,
}

impl Live {
    fn start(first: Fake, second: Fake) -> Self {
        Self::start_with(assignment_switch_root, first, second)
    }

    fn start_with(root: fn(SwitchProps) -> Element, first: Fake, second: Fake) -> Self {
        install_converter();
        let gate = Arc::new(AtomicBool::new(false));
        let mut live = Self {
            dom: VirtualDom::new_with_props(
                root,
                SwitchProps {
                    first: Port(Arc::new(first)),
                    second: Port(Arc::new(second)),
                    gate: gate.clone(),
                },
            ),
            tree: Tree::new(),
            gate,
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn settle(&mut self) {
        for _ in 0..64 {
            self.dom.process_events();
            let mutations = self.dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            self.tree.apply(mutations);
            if done {
                break;
            }
        }
    }

    fn click(&mut self, needle: &str) {
        let id = button_id(&self.tree, needle);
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

    fn send(&mut self, name: &str, data: Box<dyn Any>, id: ElementId) {
        let event = Event::new(
            Rc::new(PlatformEventData::new(data)) as Rc<dyn Any>,
            true,
        );
        self.dom
            .runtime()
            .handle_event_for_target(RenderTargetId::ROOT, name, event, id);
        self.settle();
    }

    fn fill_reason(&mut self, value: &str) {
        let id = field_id(&self.tree, "lrn-reason");
        self.send(
            "input",
            Box::new(FormText {
                value: value.to_owned(),
            }),
            id,
        );
    }

    fn fill_field(&mut self, id: &str, value: &str) {
        let el = field_id(&self.tree, id);
        self.send(
            "input",
            Box::new(FormText {
                value: value.to_owned(),
            }),
            el,
        );
    }

    fn select_field(&mut self, id: &str, value: &str) {
        let el = field_id(&self.tree, id);
        self.send(
            "change",
            Box::new(FormText {
                value: value.to_owned(),
            }),
            el,
        );
    }

    fn submit_disabled(&self, needle: &str) -> bool {
        submit_disabled_at(&self.tree, submit_idx(&self.tree, needle))
    }

    fn submit_listeners(&self, needle: &str) -> Vec<String> {
        self.tree.els[submit_idx(&self.tree, needle)].on.clone()
    }

    fn click_submit(&mut self, needle: &str) -> bool {
        let idx = submit_idx(&self.tree, needle);
        if submit_disabled_at(&self.tree, idx) {
            return false;
        }
        let id = self.tree.id_of(idx).expect("submit element id");
        self.send("click", Box::new(MouseData::new(ClickData)), id);
        true
    }

    fn force_click_submit(&mut self, needle: &str) {
        let idx = submit_idx(&self.tree, needle);
        let id = self.tree.id_of(idx).expect("submit element id");
        self.send("click", Box::new(MouseData::new(ClickData)), id);
    }

    fn press_enter(&mut self, needle: &str) {
        let idx = submit_idx(&self.tree, needle);
        let id = self.tree.id_of(idx).expect("submit element id");
        self.send(
            "keydown",
            Box::new(KeyData {
                key: Key::Named(NamedKey::Enter),
                code: Code::Enter,
            }),
            id,
        );
    }

    fn flip(&mut self) {
        self.gate.store(true, Ordering::Relaxed);
        self.dom.mark_all_dirty();
        self.settle();
    }

    fn showing(&self, needle: &str) -> bool {
        self.tree.text_of(0).contains(needle)
    }
}

#[test]
fn assignment_list_pick_loads_scoped_detail_then_denied_scope_clears_it() {
    let mut live = Live::start(Fake::sample(), Fake::denied_role());
    assert!(live.showing("Assignments"));
    assert!(!live.showing("evidence-sheet-42"));
    live.click("Niran · in_progress");
    assert!(live.showing("evidence-sheet-42"));
    assert!(live.showing("cert-evidence-7"));
    assert!(live.showing("Benefit handoff ready · ELIG-7"));
    assert!(live.showing("Waive"));
    live.flip();
    assert!(live.showing("Learn · other"));
    assert!(!live.showing("evidence-sheet-42"));
    assert!(!live.showing("cert-evidence-7"));
    live.click("Niran · in_progress");
    assert!(live.showing("evidence-sheet-42"));
    assert!(live.showing("You do not have write access in this workspace"));
    assert!(!live.showing("Waive"));
    assert!(!live.showing("Revoke certificate"));
}

#[test]
fn pending_assignment_submit_disables_and_blocks_replay_then_scope_switch_clears() {
    let fake = Fake::pending_write();
    let calls = fake.write_calls.clone();
    let keys = fake.write_keys.clone();
    let mut live = Live::start(fake, Fake::denied_role());
    live.click("Niran · in_progress");
    assert!(live.showing("evidence-sheet-42"));
    live.fill_reason("waive for documented cause");
    assert!(!live.submit_disabled("Waive"));
    assert!(live.click_submit("Waive"));
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert!(live.showing("Saving…"));
    assert!(live.submit_disabled("Saving…"));
    assert!(!live
        .submit_listeners("Saving…")
        .iter()
        .any(|name| name == "keydown"));
    assert!(!live.click_submit("Saving…"));
    live.press_enter("Saving…");
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert_eq!(
        keys.lock()
            .unwrap_or_else(|error| error.into_inner())
            .len(),
        1
    );
    live.force_click_submit("Saving…");
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert_eq!(
        keys.lock()
            .unwrap_or_else(|error| error.into_inner())
            .len(),
        1
    );
    live.flip();
    assert!(live.showing("Learn · other"));
    assert!(!live.showing("evidence-sheet-42"));
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}

#[test]
fn pending_enroll_submit_blocks_second_activation() {
    let fake = Fake::pending_write();
    let calls = fake.write_calls.clone();
    let keys = fake.write_keys.clone();
    let mut live = Live::start_with(course_record_switch_root, fake, Fake::sample());
    assert!(live.showing("Enroll a learner"));
    live.select_field("lrn-enroll-learner", "p1");
    live.fill_field("lrn-enroll-due", "2026-01-15");
    live.fill_field("lrn-enroll-reason", "enroll for documented cause");
    assert!(!live.submit_disabled("Enroll learner"));
    assert!(live.click_submit("Enroll learner"));
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert!(live.showing("Enrolling…"));
    assert!(live.submit_disabled("Enrolling…"));
    live.force_click_submit("Enrolling…");
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert_eq!(
        keys.lock()
            .unwrap_or_else(|error| error.into_inner())
            .len(),
        1
    );
}

#[test]
fn unknown_assignment_submit_replays_same_key_without_dismiss() {
    let fake = Fake::unavailable_write();
    let calls = fake.write_calls.clone();
    let keys = fake.write_keys.clone();
    let mut live = Live::start(fake, Fake::denied_role());
    live.click("Niran · in_progress");
    live.fill_reason("waive for documented cause");
    assert!(live.click_submit("Waive"));
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert!(live.showing("Learning service is unavailable."));
    assert!(!live.showing("Dismiss"));
    assert!(!live.submit_disabled("Waive"));
    assert!(live.click_submit("Waive"));
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    let seen = keys
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    assert_eq!(seen.len(), 2);
    assert!(!seen[0].is_empty());
    assert_eq!(seen[0], seen[1]);
    assert!(live.showing("Learning service is unavailable."));
    assert!(!live.showing("Dismiss"));
}

#[test]
fn deferred_old_session_write_resolving_after_scope_switch_never_presents() {
    let gate = Arc::new(Gate::new());
    let first = Fake::gated_write(
        gate.clone(),
        LearnError::Invalid("STALE-OLD-SESSION-ERROR".to_owned()),
    );
    let first_calls = first.write_calls.clone();
    let second = Fake::unavailable_write();
    let second_calls = second.write_calls.clone();
    let mut live = Live::start(first, second);
    live.click("Niran · in_progress");
    assert!(live.showing("evidence-sheet-42"));
    live.fill_reason("waive for documented cause");
    assert!(live.click_submit("Waive"));
    assert_eq!(first_calls.load(Ordering::Relaxed), 1);
    assert!(live.showing("Saving…"));
    live.flip();
    assert!(live.showing("Learn · other"));
    gate.release();
    live.settle();
    assert!(!live.showing("STALE-OLD-SESSION-ERROR"));
    assert!(!live.showing("evidence-sheet-42"));
    live.click("Niran · in_progress");
    assert!(live.showing("evidence-sheet-42"));
    live.fill_reason("waive for documented cause");
    assert!(live.click_submit("Waive"));
    assert_eq!(second_calls.load(Ordering::Relaxed), 1);
    assert_eq!(first_calls.load(Ordering::Relaxed), 1);
    assert!(live.showing("Learning service is unavailable."));
    assert!(!live.showing("STALE-OLD-SESSION-ERROR"));
}

#[test]
fn course_list_stale_scope_shows_loading_without_empty_state_or_rows() {
    let mut live = Live::start_with(course_switch_root, Fake::sample(), Fake::hanging());
    assert!(live.showing("Safety basics"));
    live.flip();
    assert!(live.showing("Learn · other"));
    assert!(live.showing("Loading…"));
    assert!(!live.showing("No courses yet"));
    assert!(!live.showing("Safety basics"));
    assert!(!live.showing("Search courses"));
    assert!(!live.showing("Create a course"));
}

#[test]
fn mine_list_stale_scope_shows_loading_without_empty_state_or_rows() {
    let mut live = Live::start_with(mine_switch_root, Fake::sample(), Fake::hanging());
    assert!(live.showing("Niran · in_progress"));
    live.flip();
    assert!(live.showing("Learn · other"));
    assert!(live.showing("Loading…"));
    assert!(!live.showing("No enrollments yet"));
    assert!(!live.showing("Niran · in_progress"));
    assert!(!live.showing("Search my learning"));
}

#[test]
fn assignment_record_pane_section_final_dom_denied_then_recovers() {
    let mut live = Live::start_with(
        assignment_pane_switch_root,
        Fake::failing(LearnError::Unauthorized),
        Fake::sample(),
    );
    assert!(live.showing("Sign-in required"));
    assert!(live.showing("session has expired"));
    assert!(live.showing("Try again"));
    assert!(!live.showing("Loading…"));
    assert!(!live.showing("Safety basics"));
    assert!(!live.showing("evidence-sheet-42"));
    assert!(!live.showing("cert-evidence-7"));
    assert!(!live.showing("ELIG-7"));
    assert!(!live.showing("BENEFIT-9"));
    live.flip();
    assert!(live.showing("Safety basics"));
    assert!(live.showing("evidence-sheet-42"));
    assert!(live.showing("cert-evidence-7"));
    assert!(!live.showing("Sign-in required"));
}

#[test]
fn assignment_record_pane_section_final_dom_failure_then_recovers() {
    let mut live = Live::start_with(
        assignment_pane_switch_root,
        Fake::failing(LearnError::Unavailable(
            "Learning service is unavailable.".to_owned(),
        )),
        Fake::sample(),
    );
    assert!(live.showing("Learning service is unavailable."));
    assert!(live.showing("Try again"));
    assert!(!live.showing("Sign-in required"));
    assert!(!live.showing("Loading…"));
    assert!(!live.showing("Safety basics"));
    assert!(!live.showing("evidence-sheet-42"));
    assert!(!live.showing("cert-evidence-7"));
    live.flip();
    assert!(live.showing("Safety basics"));
    assert!(live.showing("evidence-sheet-42"));
    assert!(!live.showing("Learning service is unavailable."));
}

#[test]
fn assignment_record_pane_section_unknown_shows_not_found_final_dom() {
    let live = Live::start_with(
        assignment_pane_unknown_switch_root,
        Fake::sample(),
        Fake::sample(),
    );
    assert!(live.showing("Assignment not found"));
    assert!(!live.showing("Safety basics"));
    assert!(!live.showing("evidence-sheet-42"));
    assert!(!live.showing("Sign-in required"));
}

#[test]
fn denied_roles_drive_signed_out_other_holding_non_learner_and_allowed() {
    let allowed = render(course_record_root, props(Fake::sample(), "c1"));
    assert_has(&allowed, "Safety basics");
    assert_has(&allowed, "Choose learner");
    assert_has(&allowed, "Enroll learner");
    assert_lacks(&allowed, "Sign-in required");

    let signed_out = render(
        course_record_root,
        props(Fake::failing(LearnError::Unauthorized), "c1"),
    );
    assert_has(&signed_out, "Sign-in required");
    assert_has(&signed_out, "session has expired");
    assert_lacks(&signed_out, "Safety basics");
    assert_lacks(&signed_out, "Choose learner");

    let non_learner = render(course_record_root, props(Fake::denied_role(), "c1"));
    assert_has(
        &non_learner,
        "Only a reviewer with write access can review this course.",
    );
    assert_has(
        &non_learner,
        "Only a reviewer with write access can enroll learners.",
    );
    assert_lacks(&non_learner, "Choose learner");
    assert_lacks(&non_learner, "Enroll learner");
    assert_lacks(&non_learner, "Sign-in required");

    let mut live = Live::start_with(
        course_record_switch_root,
        Fake::sample(),
        Fake::sample(),
    );
    assert!(live.showing("Safety basics"));
    assert!(live.showing("Learn · acme"));
    live.flip();
    assert!(live.showing("Learn · other"));
    assert!(live.showing("Privacy"));
    assert!(!live.showing("Safety basics"));
    assert!(!live.showing("Sign-in required"));
}
