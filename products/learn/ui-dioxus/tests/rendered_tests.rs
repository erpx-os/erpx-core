use std::sync::Arc;

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::*;
use erpx_learn_product_ui::port::{
    Assignment, AssignmentDetail, AssignmentPage, Certificate, Course, CoursePage,
    DocumentLink, DocumentPage, DocumentSet, Fut, Handoff, HistoryEvent, LearnError, LearnPort,
    Person, WorkerSelection, WorkerView, WorkspaceAccess,
};
use erpx_learn_product_ui::screens::{
    AssignmentList, AssignmentRecord, CourseList, CourseRecord, LearnHome, LearnerRecord,
    LearnerRecordPaneSection, LearnerSettings, MineList,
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
    CourseList(props.port.0, props.holding_slug)
}

fn course_record_root(props: RootProps) -> Element {
    CourseRecord(props.port.0, props.holding_slug, props.id)
}

fn assignment_list_root(props: RootProps) -> Element {
    AssignmentList(props.port.0, props.holding_slug)
}

fn assignment_record_root(props: RootProps) -> Element {
    AssignmentRecord(props.port.0, props.holding_slug, props.id)
}

fn mine_root(props: RootProps) -> Element {
    MineList(props.port.0, props.holding_slug)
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

#[derive(Clone)]
struct Fake {
    courses: Vec<Course>,
    assignments: Vec<Assignment>,
    fail: Option<LearnError>,
    pending: bool,
    course_docs: DocumentPage,
    cert_docs: DocumentPage,
    docs_fail: Option<LearnError>,
    own: bool,
    docs_ok: bool,
}

impl Fake {
    fn sample() -> Self {
        Self {
            courses: sample_courses(),
            assignments: sample_assignments(),
            fail: None,
            pending: false,
            course_docs: sample_course_docs(),
            cert_docs: sample_cert_docs(),
            docs_fail: None,
            own: false,
            docs_ok: false,
        }
    }

    fn failing(error: LearnError) -> Self {
        let mut fake = Self::sample();
        fake.fail = Some(error);
        fake
    }

    fn empty() -> Self {
        Self {
            courses: Vec::new(),
            assignments: Vec::new(),
            fail: None,
            pending: false,
            course_docs: DocumentPage { items: Vec::new() },
            cert_docs: DocumentPage { items: Vec::new() },
            docs_fail: None,
            own: false,
            docs_ok: false,
        }
    }

    fn hanging() -> Self {
        Self {
            courses: sample_courses(),
            assignments: sample_assignments(),
            fail: None,
            pending: true,
            course_docs: sample_course_docs(),
            cert_docs: sample_cert_docs(),
            docs_fail: None,
            own: false,
            docs_ok: false,
        }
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
        let found = self.assignments.iter().find(|item| item.id == id).map(|item| {
            let mut detail = sample_detail(item);
            if own {
                detail.actor_id = "p1".to_owned();
            }
            if !docs_ok {
                detail.can_read_documents = false;
                detail.can_manage_documents = false;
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

    fn get_workspace_access<'a>(&'a self) -> Fut<'a, WorkspaceAccess> {
        let access = sample_access();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(access),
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
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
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
fn mine_list_unauthorized_shows_sign_in() {
    let rendered = render(
        mine_root,
        props(Fake::failing(LearnError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Niran · in_progress");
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
