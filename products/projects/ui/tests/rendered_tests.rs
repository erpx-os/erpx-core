use std::any::Any;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use dioxus::dioxus_vdom::{
    AttributeValue, ElementId, Event, Mutation, Mutations, RenderTargetId,
};
use dioxus::html::geometry::{ClientPoint, ElementPoint, PagePoint, ScreenPoint};
use dioxus::html::input_data::{MouseButton, MouseButtonSet};
use dioxus::html::{
    AnimationData, BeforeInputData, CancelData, ClipboardData, Code, CompositionData, DragData,
    FileData, FocusData, FormData, FormValue, HasFileData, HasFormData, HasKeyboardData,
    HasMouseData, HtmlEventConverter, ImageData,
    InteractionElementOffset, InteractionLocation, Key, KeyboardData, Location, MediaData,
    Modifiers, ModifiersInteraction, MountedData, MouseData, NamedKey, PlatformEventData,
    PointerData, PointerInteraction, ResizeData, ScrollData,
    SelectionData, ToggleData, TouchData, TransitionData, VisibleData, WheelData,
    set_event_converter,
};
use dioxus::prelude::*;
use erpx_projects_product_ui::port::{
    AttachmentSet, AttachmentSetPage, CostAllocation, CostAllocationPage, CostSource,
    CostSourcePage, Fut, GraphActual, GraphPackage, GraphTask, GraphTotals, HandoffPage,
    HandoffView, MemberPage, Milestone, MilestonePage, Project, ProjectAccess, ProjectGraph,
    ProjectMember, ProjectPage, ProjectTask, ProjectTaskPage, ProjectsError, ProjectsPort,
    SaveProject, SaveReceipt, TaskCreationOptions, TaskCreationWorkspace, Wbs, WorkLog,
    WorkLogPage, WorkerSelection, WorkerStartupView,
};
use erpx_projects_product_ui::screens::{
    MilestoneList, ProjectActuals, ProjectAttachments, ProjectGraphRecord, ProjectHandoffs,
    ProjectList, ProjectMembers, ProjectRecord, ProjectRecordSection, ProjectStructure,
    ProjectTasks, ProjectWorkers, ProjectsHome, WbsRecord,
};

#[derive(Clone)]
struct Port(Arc<dyn ProjectsPort>);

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
    ProjectsHome(props.port.0, props.holding_slug)
}

fn project_list_root(props: RootProps) -> Element {
    ProjectList(props.port.0, props.holding_slug)
}

fn project_record_root(props: RootProps) -> Element {
    ProjectRecord(props.port.0, props.holding_slug, props.id)
}

fn milestone_list_root(props: RootProps) -> Element {
    MilestoneList(props.port.0, props.holding_slug, props.id)
}

fn members_root(props: RootProps) -> Element {
    ProjectMembers(props.port.0, props.holding_slug, props.id)
}

fn wbs_root(props: RootProps) -> Element {
    WbsRecord(props.port.0, props.holding_slug, props.id)
}

fn actuals_root(props: RootProps) -> Element {
    ProjectActuals(props.port.0, props.holding_slug, props.id)
}

fn graph_root(props: RootProps) -> Element {
    ProjectGraphRecord(props.port.0, props.holding_slug, props.id)
}

fn handoffs_root(props: RootProps) -> Element {
    ProjectHandoffs(props.port.0, props.holding_slug, props.id)
}

fn tasks_root(props: RootProps) -> Element {
    ProjectTasks(props.port.0, props.holding_slug, props.id)
}

fn structure_root(props: RootProps) -> Element {
    ProjectStructure(props.port.0, props.holding_slug, props.id)
}

fn attachments_root(props: RootProps) -> Element {
    ProjectAttachments(props.port.0, props.holding_slug, props.id)
}

fn workers_root(props: RootProps) -> Element {
    ProjectWorkers(props.port.0, props.holding_slug, props.id)
}

#[derive(Clone, PartialEq, Props)]
struct SectionProps {
    port: Port,
    holding_slug: String,
    id: String,
    section: String,
}

fn record_section_root(props: SectionProps) -> Element {
    ProjectRecordSection(props.port.0, props.holding_slug, props.id, props.section)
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

fn sample_milestone() -> Milestone {
    Milestone {
        id: "ms-1".to_owned(),
        project_id: "project-1".to_owned(),
        title: "Foundation".to_owned(),
        description: "Pour slab".to_owned(),
        state: "planned".to_owned(),
        version: 1,
        due_at: 1_768_435_200_000,
        owner: "Ada".to_owned(),
        owner_user_id: "user-1".to_owned(),
        overdue: false,
        parent_milestone_id: None,
        ordinal_position: 1,
        depends_on_ids: vec!["ms-0".to_owned()],
        depends_on: vec!["Site prep".to_owned()],
        blocked_by: Vec::new(),
    }
}

fn sample_prerequisite() -> Milestone {
    Milestone {
        id: "ms-0".to_owned(),
        project_id: "project-1".to_owned(),
        title: "Site prep".to_owned(),
        description: "Clear site".to_owned(),
        state: "planned".to_owned(),
        version: 1,
        due_at: 1_768_435_200_000,
        owner: "Ada".to_owned(),
        owner_user_id: "user-1".to_owned(),
        overdue: false,
        parent_milestone_id: None,
        ordinal_position: 0,
        depends_on_ids: Vec::new(),
        depends_on: Vec::new(),
        blocked_by: Vec::new(),
    }
}

fn sample_log() -> WorkLog {
    WorkLog {
        id: "log-1".to_owned(),
        project_id: "project-1".to_owned(),
        user_id: "user-1".to_owned(),
        work_date: "2026-01-12".to_owned(),
        minutes: 90,
        state: "submitted".to_owned(),
        version: 1,
        reviewed_by: String::new(),
        rejection_reason: String::new(),
        created_at: 1_768_435_200_000,
        updated_at: 1_768_435_200_000,
        is_actor: true,
        can_review: false,
    }
}

fn sample_cost() -> CostAllocation {
    CostAllocation {
        id: "cost-1".to_owned(),
        project_id: "project-1".to_owned(),
        journal_line_id: "line-1".to_owned(),
        amount: "120.50".to_owned(),
        currency: "THB".to_owned(),
        journal_status: "posted".to_owned(),
        state: "draft".to_owned(),
        version: 1,
        created_by: "user-1".to_owned(),
        approved_by: String::new(),
        rejection_reason: String::new(),
        entry_date: "2026-01-10".to_owned(),
        journal_number: "JV-7".to_owned(),
        account_code: "5100".to_owned(),
        account_name: "Site costs".to_owned(),
        can_review: false,
        is_creator: true,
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

fn sample_graph(can_read_costs: bool, is_owner: bool) -> ProjectGraph {
    let task = GraphTask {
        id: "task-1".to_owned(),
        title: "Pour slab task".to_owned(),
        state: "open".to_owned(),
        version: 1,
        assignee_user_id: "user-1".to_owned(),
        milestone_id: Some("ms-1".to_owned()),
        binding_version: Some(1),
    };
    ProjectGraph {
        project: sample_project("project-1", "Alpha"),
        packages: vec![GraphPackage {
            milestone: sample_milestone(),
            wbs: "1".to_owned(),
            depth: 0,
            tasks: vec![task.clone()],
            approved_minutes: 125,
            cost_by_currency: vec![("THB".to_owned(), 7501)],
        }],
        tasks: vec![task],
        actuals: vec![GraphActual {
            id: "ga-1".to_owned(),
            milestone_id: "ms-1".to_owned(),
            source_kind: "work_log".to_owned(),
            source_id: "log-1".to_owned(),
            source_version: 2,
            minutes: Some(125),
            amount_minor: None,
            currency: None,
            user_id: Some("user-1".to_owned()),
            current_source_version: 2,
            source_state: "approved".to_owned(),
            journal_status: None,
            journal_id: None,
        }],
        edges: Vec::new(),
        unassigned_tasks: Vec::new(),
        can_read_costs,
        is_project_owner: is_owner,
        totals: GraphTotals {
            approved_minutes: 125,
            cost_by_currency: vec![("THB".to_owned(), 7501)],
        },
    }
}

fn sample_handoff() -> HandoffView {
    HandoffView {
        id: "handoff-1".to_owned(),
        project_id: "project-1".to_owned(),
        source_project_version: 2,
        recipient_id: "user-2".to_owned(),
        status: "pending".to_owned(),
        version: 1,
        snapshot_sha256: "a".repeat(64),
        evidence: "All fictional work is ready for acceptance.".to_owned(),
        prepared_by: "user-1".to_owned(),
        prepared_at: 1_768_435_200_000,
        decided_by: String::new(),
        decided_at: None,
        decision_reason: String::new(),
        approved_minutes: 125,
        can_read_costs: true,
        is_project_owner: true,
        is_recipient: false,
        is_preparer: true,
    }
}

fn sample_task_record() -> ProjectTask {
    ProjectTask {
        id: "task-1".to_owned(),
        title: "Pour slab task".to_owned(),
        description: "Pour the slab".to_owned(),
        creator_user_id: "user-1".to_owned(),
        assignee_user_id: "user-2".to_owned(),
        due_at: Some(1_768_435_200_000),
        project_id: Some("project-1".to_owned()),
        state: "open".to_owned(),
        version: 1,
        created_at: 1_768_435_200_000,
        updated_at: 1_768_435_200_000,
    }
}

fn sample_set() -> AttachmentSet {
    AttachmentSet {
        id: "set-1".to_owned(),
        target_type: "project".to_owned(),
        target_id: "project-1".to_owned(),
        component_kind: "evidence".to_owned(),
        component_ref: None,
        purpose_key: "completion".to_owned(),
        expected_target_version: 2,
        policy_version: 1,
        classification: "internal".to_owned(),
        required_count: 1,
        max_files: 5,
        state: "staged".to_owned(),
        created_at: 1_768_435_200_000,
        updated_at: 1_768_435_200_000,
        links: Vec::new(),
    }
}

fn sample_worker_view() -> WorkerStartupView {
    WorkerStartupView {
        company_id: "co1".to_owned(),
        available: true,
        schema_available: true,
        context_key: None,
        account: None,
        person: None,
        engagement: None,
        placement: None,
        readiness: "ready".to_owned(),
        can_prepare: false,
        can_link: false,
        can_preview_placement: false,
        can_submit_placement: false,
        can_cancel_placement: false,
        branches: Vec::new(),
        departments: Vec::new(),
        levels: Vec::new(),
        positions: Vec::new(),
        managers: Vec::new(),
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
        self.open.store(true, Ordering::SeqCst);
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
            if self.open.load(Ordering::SeqCst) {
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
    projects: Vec<Project>,
    milestones: Vec<Milestone>,
    members: Vec<ProjectMember>,
    logs: Vec<WorkLog>,
    costs: Vec<CostAllocation>,
    sources: Vec<CostSource>,
    access: ProjectAccess,
    graph: Option<ProjectGraph>,
    tasks: Vec<ProjectTask>,
    handoffs: Vec<HandoffView>,
    sets: Vec<AttachmentSet>,
    worker: WorkerStartupView,
    fail: Option<ProjectsError>,
    fail_lists: Option<ProjectsError>,
    fail_record: Option<ProjectsError>,
    fail_record_first: Option<ProjectsError>,
    record_first_failed: Arc<AtomicBool>,
    record_override: Option<Project>,
    record_version_after_first: Option<i64>,
    record_missing: bool,
    deny_record_id: Option<String>,
    record_gate: Option<Arc<Gate>>,
    gate_first_record: bool,
    stale_after_first: bool,
    save_calls: Arc<AtomicUsize>,
    save_error: Option<ProjectsError>,
    save_pending: bool,
    stamp: String,
    list_gate: Option<Arc<Gate>>,
    logs_gate: Option<Arc<Gate>>,
    list_calls: Arc<AtomicUsize>,
    get_calls: Arc<AtomicUsize>,
}

impl Fake {
    fn sample() -> Self {
        Self {
            projects: vec![
                sample_project("project-1", "Alpha"),
                sample_project("project-2", "Beta"),
            ],
            milestones: vec![sample_prerequisite(), sample_milestone()],
            members: vec![
                ProjectMember {
                    user_id: "user-1".to_owned(),
                },
                ProjectMember {
                    user_id: "user-2".to_owned(),
                },
            ],
            logs: vec![sample_log()],
            costs: vec![sample_cost()],
            sources: vec![sample_source()],
            access: ProjectAccess {
                is_owner: true,
                can_write: true,
            },
            graph: Some(sample_graph(true, true)),
            tasks: Vec::new(),
            handoffs: vec![sample_handoff()],
            sets: Vec::new(),
            worker: sample_worker_view(),
            fail: None,
            fail_lists: None,
            fail_record: None,
            fail_record_first: None,
            record_first_failed: Arc::new(AtomicBool::new(false)),
            record_override: None,
            record_version_after_first: None,
            record_missing: false,
            deny_record_id: None,
            record_gate: None,
            gate_first_record: false,
            stale_after_first: false,
            save_calls: Arc::new(AtomicUsize::new(0)),
            save_error: None,
            save_pending: false,
            stamp: String::new(),
            list_gate: None,
            logs_gate: None,
            list_calls: Arc::new(AtomicUsize::new(0)),
            get_calls: Arc::new(AtomicUsize::new(0)),
        }
    }

    fn readonly() -> Self {
        let mut fake = Self::sample();
        fake.access = ProjectAccess {
            is_owner: false,
            can_write: false,
        };
        fake
    }

    fn with_task() -> Self {
        let mut fake = Self::sample();
        fake.tasks = vec![sample_task_record()];
        fake
    }

    fn with_set() -> Self {
        let mut fake = Self::sample();
        fake.sets = vec![sample_set()];
        fake
    }

    fn graph_locked() -> Self {
        let mut fake = Self::sample();
        fake.graph = Some(sample_graph(false, false));
        fake
    }

    fn without_handoffs() -> Self {
        let mut fake = Self::sample();
        fake.handoffs.clear();
        fake
    }

    fn failing(error: ProjectsError) -> Self {
        let mut fake = Self::sample();
        fake.fail = Some(error);
        fake
    }

    fn save_unavailable() -> Self {
        let mut fake = Self::sample();
        fake.save_error = Some(ProjectsError::Unavailable(
            "Connection lost after submit".to_owned(),
        ));
        fake
    }

    fn save_conflict() -> Self {
        let mut fake = Self::sample();
        fake.save_error = Some(ProjectsError::Conflict(
            "Project was changed by someone else".to_owned(),
        ));
        fake
    }

    fn save_pending() -> Self {
        let mut fake = Self::sample();
        fake.save_pending = true;
        fake
    }

    fn failing_lists(error: ProjectsError) -> Self {
        let mut fake = Self::sample();
        fake.fail_lists = Some(error);
        fake
    }

    fn denied_record() -> Self {
        let mut fake = Self::sample();
        fake.fail_record = Some(ProjectsError::Forbidden(
            "Projects access is denied for your role".to_owned(),
        ));
        fake
    }

    fn second_record_denied() -> Self {
        let mut fake = Self::sample();
        fake.deny_record_id = Some("project-2".to_owned());
        fake
    }

    fn record_transient_failure(error: ProjectsError) -> Self {
        let mut fake = Self::with_task();
        fake.fail_record_first = Some(error);
        fake
    }

    fn stale_record() -> Self {
        let mut fake = Self::sample();
        fake.record_missing = true;
        fake
    }

    fn inner_stale_record() -> Self {
        let mut fake = Self::sample();
        fake.stale_after_first = true;
        fake
    }

    fn worker_unavailable() -> Self {
        let mut fake = Self::sample();
        let mut view = sample_worker_view();
        view.available = false;
        view.schema_available = false;
        view.readiness = "schema-required".to_owned();
        view.can_prepare = true;
        view.can_link = true;
        view.can_preview_placement = true;
        view.can_submit_placement = true;
        view.can_cancel_placement = true;
        fake.worker = view;
        fake
    }

    fn mismatched_record() -> Self {
        let mut fake = Self::sample();
        let mut foreign = sample_project("project-2", "BetaForeignTitle");
        foreign.description = "Foreign beta detail must stay hidden".to_owned();
        foreign.owner = "foreign-owner".to_owned();
        fake.record_override = Some(foreign);
        fake
    }

    fn without_projects() -> Self {
        let mut fake = Self::sample();
        fake.projects.clear();
        fake
    }

    fn without_milestones() -> Self {
        let mut fake = Self::sample();
        fake.milestones.clear();
        fake
    }

    fn without_members() -> Self {
        let mut fake = Self::sample();
        fake.members.clear();
        fake
    }

    fn without_actuals() -> Self {
        let mut fake = Self::sample();
        fake.logs.clear();
        fake.costs.clear();
        fake.sources.clear();
        fake
    }

    fn gated_old_list(gate: Arc<Gate>, fail: Option<ProjectsError>) -> Self {
        let mut fake = Self::sample();
        fake.stamp = "4:acme;company-1:user-1".to_owned();
        fake.list_gate = Some(gate);
        fake.fail = fail;
        fake.projects = vec![sample_project("project-1", "OldScopeSecret")];
        fake
    }

    fn new_scope() -> Self {
        let mut fake = Self::sample();
        fake.stamp = "4:acme;company-2:user-2".to_owned();
        let mut project = sample_project("project-1", "NewScopeProject");
        project.description = "New scope site build".to_owned();
        fake.projects = vec![project];
        fake
    }
}

impl ProjectsPort for Fake {
    fn scope_stamp(&self) -> String {
        self.stamp.clone()
    }

    fn list_projects<'a>(&'a self) -> Fut<'a, ProjectPage> {
        self.list_calls.fetch_add(1, Ordering::SeqCst);
        let gate = self.list_gate.clone();
        let page = ProjectPage {
            items: self.projects.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            if let Some(gate) = gate {
                gate.wait().await;
            }
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_project<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Project>> {
        let call = self.get_calls.fetch_add(1, Ordering::SeqCst) + 1;
        let mut found = if self.record_missing || (self.stale_after_first && call > 1) {
            None
        } else {
            match &self.record_override {
                Some(project) => Some(project.clone()),
                None => self.projects.iter().find(|pro| pro.id == id).cloned(),
            }
        };
        if call > 1 {
            if let Some(version) = self.record_version_after_first {
                if let Some(project) = &mut found {
                    project.version = version;
                }
            }
        }
        let transient = match &self.fail_record_first {
            Some(error) if !self.record_first_failed.swap(true, Ordering::SeqCst) => {
                Some(error.clone())
            }
            _ => None,
        };
        let fail = match &self.deny_record_id {
            Some(denied_id) if denied_id == id => Some(ProjectsError::Forbidden(
                "Projects access is denied for your role".to_owned(),
            )),
            _ => transient
                .or_else(|| self.fail_record.clone())
                .or_else(|| self.fail.clone()),
        };
        let gate = if call > 1 || self.gate_first_record {
            self.record_gate.clone()
        } else {
            None
        };
        Box::pin(async move {
            if let Some(gate) = gate {
                gate.wait().await;
            }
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

    fn list_members<'a>(&'a self, project_id: &'a str) -> Fut<'a, MemberPage> {
        let items = if project_id == "project-1" {
            self.members.clone()
        } else {
            Vec::new()
        };
        let page = MemberPage { items };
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

    fn list_work_logs<'a>(&'a self, project_id: &'a str) -> Fut<'a, WorkLogPage> {
        let items = if project_id == "project-1" {
            self.logs.clone()
        } else {
            Vec::new()
        };
        let page = WorkLogPage { items };
        let gate = self.logs_gate.clone();
        let fail = self.fail_lists.clone().or_else(|| self.fail.clone());
        Box::pin(async move {
            if let Some(gate) = gate {
                gate.wait().await;
            }
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn list_cost_allocations<'a>(&'a self, project_id: &'a str) -> Fut<'a, CostAllocationPage> {
        let items = if project_id == "project-1" {
            self.costs.clone()
        } else {
            Vec::new()
        };
        let page = CostAllocationPage { items };
        let fail = self.fail_lists.clone().or_else(|| self.fail.clone());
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
        let fail = self.fail_lists.clone().or_else(|| self.fail.clone());
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn project_access<'a>(&'a self, _project_id: &'a str) -> Fut<'a, ProjectAccess> {
        let access = self.access.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(access),
            }
        })
    }

    fn get_project_graph<'a>(&'a self, project_id: &'a str) -> Fut<'a, Option<ProjectGraph>> {
        let found = if project_id == "project-1" {
            self.graph.clone()
        } else {
            None
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_project_tasks<'a>(&'a self, project_id: &'a str) -> Fut<'a, ProjectTaskPage> {
        let items = if project_id == "project-1" {
            self.tasks.clone()
        } else {
            Vec::new()
        };
        let page = ProjectTaskPage { items };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_project_task_creation_workspace<'a>(
        &'a self,
        project_id: &'a str,
    ) -> Fut<'a, TaskCreationWorkspace> {
        let found = self
            .projects
            .iter()
            .find(|pro| pro.id == project_id)
            .cloned();
        let fail = self.fail.clone();
        let can_write = self.access.can_write;
        let empty = project_id.is_empty();
        Box::pin(async move {
            if empty {
                return Err(ProjectsError::Invalid("project id is required".into()));
            }
            if let Some(error) = fail {
                return Err(error);
            }
            let Some(project) = found else {
                return Err(ProjectsError::NotFound);
            };
            if can_write {
                Ok(TaskCreationWorkspace {
                    project,
                    can_create: true,
                    reason: None,
                    options: TaskCreationOptions::default(),
                })
            } else {
                Ok(TaskCreationWorkspace {
                    project,
                    can_create: false,
                    reason: Some(
                        "New tasks are unavailable for this Project under your current role and purchase."
                            .to_owned(),
                    ),
                    options: TaskCreationOptions::default(),
                })
            }
        })
    }

    fn list_handoffs<'a>(&'a self, project_id: &'a str) -> Fut<'a, HandoffPage> {
        let items = if project_id == "project-1" {
            self.handoffs.clone()
        } else {
            Vec::new()
        };
        let page = HandoffPage { items };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn list_attachment_sets<'a>(&'a self, project_id: &'a str) -> Fut<'a, AttachmentSetPage> {
        let items = if project_id == "project-1" {
            self.sets.clone()
        } else {
            Vec::new()
        };
        let page = AttachmentSetPage { items };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_worker_startup<'a>(
        &'a self,
        _selection: &'a WorkerSelection,
    ) -> Fut<'a, WorkerStartupView> {
        let view = self.worker.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(view),
            }
        })
    }

    fn save_project<'a>(&'a self, _input: &'a SaveProject) -> Fut<'a, SaveReceipt> {
        self.save_calls.fetch_add(1, Ordering::SeqCst);
        let pending = self.save_pending;
        let error = self.save_error.clone();
        Box::pin(async move {
            if pending {
                std::future::pending::<()>().await;
            }
            match error {
                Some(error) => Err(error),
                None => Ok(SaveReceipt {
                    id: "project-1".to_owned(),
                    version: 3,
                }),
            }
        })
    }
}

#[test]
fn project_list_renders_rows() {
    let rendered = render(project_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Projects · acme");
    assert_has(&rendered, "Search projects");
    assert_has(&rendered, "Alpha");
    assert_has(&rendered, "Beta");
    assert_has(&rendered, "active · user-1");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn project_record_renders_detail() {
    let rendered = render(project_record_root, props(Fake::sample(), "project-1"));
    assert_has(&rendered, "Alpha");
    assert_has(&rendered, "Site build");
    assert_has(&rendered, "user-1");
    assert_has(&rendered, "active");
    assert_has(&rendered, "2026-01-15");
    assert_has(&rendered, "Edit project");
    assert_has(&rendered, "Save project");
    assert_lacks(&rendered, "Prepare a Project worker");
}

#[test]
fn project_record_prepare_worker_link_only_for_eligible_preparable_view() {
    let mut fake = Fake::sample();
    fake.worker.can_prepare = true;
    let rendered = render(project_record_root, props(fake, "project-1"));
    assert_has(&rendered, "Prepare a Project worker");
    assert_has(
        &rendered,
        "/holdings/acme/projects-routines/projects/settings/workers",
    );
    let mut stale = Fake::mismatched_record();
    stale.worker.can_prepare = true;
    let rendered = render(project_record_root, props(stale, "project-1"));
    assert_has(&rendered, "Project not found");
    assert_lacks(&rendered, "Prepare a Project worker");
    let rendered = render(
        project_record_root,
        props(Fake::worker_unavailable(), "project-1"),
    );
    assert_lacks(&rendered, "Prepare a Project worker");
}

#[test]
fn projects_home_renders_tiles_and_first_project() {
    let rendered = render(home_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Projects · acme");
    assert_has(&rendered, "Projects home");
    assert_has(&rendered, "Visible projects");
    assert_has(&rendered, "Milestones in first project");
    assert_has(&rendered, "Members in first project");
    assert_has(&rendered, "Alpha");
    assert_has(&rendered, "Foundation");
    assert_has(&rendered, "planned · Ada · 2026-01-15");
}

#[test]
fn milestone_list_renders_rows() {
    let rendered = render(milestone_list_root, props(Fake::sample(), "project-1"));
    assert_has(&rendered, "Foundation");
    assert_has(&rendered, "planned · Ada · 2026-01-15");
    assert_has(&rendered, "Add milestone");
}

#[test]
fn project_members_renders_rows() {
    let rendered = render(members_root, props(Fake::sample(), "project-1"));
    assert_has(&rendered, "user-1");
    assert_has(&rendered, "user-2");
    assert_has(&rendered, "Member");
}

#[test]
fn wbs_record_renders_project_and_milestones() {
    let rendered = render(wbs_root, props(Fake::sample(), "project-1"));
    assert_has(&rendered, "Projects · acme");
    assert_has(&rendered, "Work breakdown");
    assert_has(&rendered, "Alpha");
    assert_has(&rendered, "Site build");
    assert_has(&rendered, "Foundation");
    assert_has(&rendered, "Site prep");
    assert_has(&rendered, "planned · Ada");
}

#[test]
fn project_actuals_renders_time_cost_and_sources() {
    let rendered = render(actuals_root, props(Fake::sample(), "project-1"));
    assert_has(&rendered, "Time entries");
    assert_has(&rendered, "2026-01-12");
    assert_has(&rendered, "90 min");
    assert_has(&rendered, "Cost allocations");
    assert_has(&rendered, "120.50 · THB");
    assert_has(&rendered, "Posted expense lines");
    assert_has(&rendered, "90 · THB");
    assert_has(&rendered, "Log time");
}

#[test]
fn project_list_empty_shows_empty_state() {
    let rendered = render(project_list_root, props(Fake::without_projects(), ""));
    assert_has(&rendered, "No projects yet");
    assert_lacks(&rendered, "Alpha");
}

#[test]
fn milestone_list_empty_shows_empty_state() {
    let rendered = render(
        milestone_list_root,
        props(Fake::without_milestones(), "project-1"),
    );
    assert_has(&rendered, "No milestones yet");
    assert_lacks(&rendered, "Foundation");
}

#[test]
fn project_members_empty_shows_empty_state() {
    let rendered = render(members_root, props(Fake::without_members(), "project-1"));
    assert_has(&rendered, "No members yet");
    assert_lacks(&rendered, "user-2");
}

#[test]
fn project_actuals_empty_sections_show_empty_states() {
    let rendered = render(actuals_root, props(Fake::without_actuals(), "project-1"));
    assert_has(&rendered, "No time entries yet");
    assert_has(&rendered, "No cost allocations yet");
    assert_has(&rendered, "No posted expense lines");
    assert_lacks(&rendered, "120.50");
}

#[test]
fn project_actuals_denied_hides_log_time_and_cost_values() {
    let fake = Fake::failing_lists(ProjectsError::Forbidden(
        "Projects access is denied for your role".to_owned(),
    ));
    let denied = Live::start_with(actuals_root, props(fake, "project-1")).rendered();
    assert_has(
        &denied,
        "Only a project member can log time on this project.",
    );
    assert_has(
        &denied,
        "Posted expense lines need the finance read permission.",
    );
    assert_lacks(&denied, "Log time");
    assert_lacks(&denied, "120.50");
    assert_lacks(&denied, "JV-7");
    let allowed = render(actuals_root, props(Fake::sample(), "project-1"));
    assert_has(&allowed, "draft · JV-7 · 2026-01-10");
}

#[test]
fn project_actuals_loading_hides_log_time_until_permission_resolves() {
    let gate = Arc::new(Gate::new());
    let mut fake = Fake::failing_lists(ProjectsError::Forbidden(
        "Projects access is denied for your role".to_owned(),
    ));
    fake.logs_gate = Some(gate.clone());
    let mut live = Live::start_with(actuals_root, props(fake, "project-1"));
    assert!(live.showing("Loading…"));
    assert!(!live.showing("Log time"));
    assert!(!has_button(&live.tree, "Log time"));
    gate.release();
    live.settle();
    assert!(live.showing("Only a project member can log time on this project."));
    assert!(!live.showing("Log time"));
    assert!(!has_button(&live.tree, "Log time"));
}

#[test]
fn project_actuals_record_loading_hides_lists_until_record_resolves() {
    let gate = Arc::new(Gate::new());
    let mut fake = Fake::sample();
    fake.record_gate = Some(gate.clone());
    let mut live = Live::start_with(actuals_root, props(fake, "project-1"));
    assert!(live.showing("Time entries"));
    assert!(live.showing("Cost allocations"));
    assert!(live.showing("Posted expense lines"));
    assert!(!live.showing("Log time"));
    assert!(!has_button(&live.tree, "Log time"));
    assert!(!live.showing("90 min"));
    assert!(!live.showing("120.50"));
    assert!(!live.showing("90 · THB"));
    gate.release();
    live.settle();
    assert!(live.showing("Log time"));
    assert!(live.showing("90 min"));
    assert!(live.showing("120.50"));
    assert!(live.showing("90 · THB"));
}

#[test]
fn project_actuals_stale_record_hides_lists() {
    let rendered = render(actuals_root, props(Fake::inner_stale_record(), "project-1"));
    assert_has(&rendered, "Time entries");
    assert_has(&rendered, "Cost allocations");
    assert_has(&rendered, "Posted expense lines");
    assert_lacks(&rendered, "Log time");
    assert_lacks(&rendered, "90 min");
    assert_lacks(&rendered, "120.50");
    assert_lacks(&rendered, "90 · THB");
    assert_lacks(&rendered, "No time entries yet");
    assert_lacks(&rendered, "No cost allocations yet");
    assert_lacks(&rendered, "No posted expense lines");
    assert_lacks(&rendered, "Project not found");
    assert_lacks(&rendered, "Try again");
}

#[test]
fn project_actuals_denied_record_shows_denied_message() {
    let rendered = render(actuals_root, props(Fake::denied_record(), "project-1"));
    assert_has(&rendered, "Projects access is denied for your role");
    assert_lacks(&rendered, "Time entries");
    assert_lacks(&rendered, "Log time");
    assert_lacks(&rendered, "90 min");
    assert_lacks(&rendered, "120.50");
    assert_lacks(&rendered, "90 · THB");
}

#[test]
fn project_list_denied_shows_denied_message() {
    let fake = Fake::failing(ProjectsError::Forbidden(
        "Projects access is denied for your role".to_owned(),
    ));
    let rendered = render(project_list_root, props(fake, ""));
    assert_has(&rendered, "Projects access is denied for your role");
    assert_lacks(&rendered, "Alpha");
}

#[test]
fn project_record_denied_shows_denied_message() {
    let fake = Fake::failing(ProjectsError::Forbidden(
        "Projects access is denied for your role".to_owned(),
    ));
    let rendered = render(project_record_root, props(fake, "project-1"));
    assert_has(&rendered, "Projects access is denied for your role");
    assert_lacks(&rendered, "Site build");
}

#[test]
fn record_section_denied_shows_unavailable() {
    let live = Live::start_with(
        record_section_root,
        section_props(Fake::denied_record(), "project-1", "tasks"),
    );
    assert!(live.showing("Record unavailable"));
    assert!(live.showing("This record is unavailable in your current work scope."));
    assert!(!live.showing("Projects access is denied for your role"));
    assert!(!live.showing("Alpha"));
    assert!(!live.showing("Site build"));
    assert!(!live.showing("Project tasks"));
    assert!(!has_button(&live.tree, "Try again"));
}

#[test]
fn record_section_unsupported_shows_unavailable_without_request() {
    let fake = Fake::sample();
    let gets = fake.get_calls.clone();
    let lists = fake.list_calls.clone();
    let live = Live::start_with(
        record_section_root,
        section_props(fake, "project-1", "handoffs"),
    );
    assert!(live.showing("Record unavailable"));
    assert!(live.showing("This record is unavailable in your current work scope."));
    assert!(!live.showing("Alpha"));
    assert!(!live.showing("Site build"));
    assert!(!live.showing("Project handoffs"));
    assert!(!has_button(&live.tree, "Try again"));
    assert_eq!(gets.load(Ordering::SeqCst), 0);
    assert_eq!(lists.load(Ordering::SeqCst), 0);
}

#[test]
fn record_section_transient_failure_recovers_on_retry() {
    let fake = Fake::record_transient_failure(ProjectsError::Unavailable(
        "RECORD-SECTION-TRANSIENT-UNAVAILABLE".to_owned(),
    ));
    let gets = fake.get_calls.clone();
    let mut live = Live::start_with(
        record_section_root,
        section_props(fake, "project-1", "tasks"),
    );
    assert!(live.showing("RECORD-SECTION-TRANSIENT-UNAVAILABLE"));
    assert!(has_button(&live.tree, "Try again"));
    assert!(!live.showing("Record unavailable"));
    assert!(!live.showing("Project tasks"));
    assert!(!live.showing("Pour slab task"));
    assert!(gets.load(Ordering::SeqCst) >= 1);
    live.click("Try again");
    assert!(live.showing("Project tasks"));
    assert!(live.showing("Pour slab task"));
    assert!(!live.showing("RECORD-SECTION-TRANSIENT-UNAVAILABLE"));
    assert!(!live.showing("Record unavailable"));
    assert!(!has_button(&live.tree, "Try again"));
    assert!(gets.load(Ordering::SeqCst) >= 2);
}

#[test]
fn record_section_missing_shows_unavailable_without_panel() {
    let live = Live::start_with(
        record_section_root,
        section_props(Fake::sample(), "gone", "tasks"),
    );
    assert!(live.showing("Record unavailable"));
    assert!(live.showing("This record is unavailable in your current work scope."));
    assert!(!live.showing("Alpha"));
    assert!(!live.showing("Site build"));
    assert!(!live.showing("Project tasks"));
    assert!(!live.showing("Pour slab task"));
    assert!(!has_button(&live.tree, "Try again"));
}

#[test]
fn project_list_unauthorized_shows_sign_in_message() {
    let rendered = render(
        project_list_root,
        props(Fake::failing(ProjectsError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Alpha");
}

#[test]
fn project_record_missing_shows_not_found() {
    let rendered = render(project_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Project not found");
    assert_lacks(&rendered, "Site build");
}

#[test]
fn project_record_mismatched_shows_not_found() {
    let rendered = render(
        project_record_root,
        props(Fake::mismatched_record(), "project-1"),
    );
    assert_has(&rendered, "Project not found");
    assert_lacks(&rendered, "BetaForeignTitle");
    assert_lacks(&rendered, "Foreign beta detail must stay hidden");
    assert_lacks(&rendered, "foreign-owner");
    assert_lacks(&rendered, "Edit project");
    assert_lacks(&rendered, "Save project");
}

#[test]
fn wbs_record_missing_shows_not_found() {
    let rendered = render(wbs_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Work breakdown not found");
    assert_lacks(&rendered, "Foundation");
}

#[test]
fn project_graph_renders_totals_and_package() {
    let rendered = render(graph_root, props(Fake::sample(), "project-1"));
    assert_has(&rendered, "Project graph");
    assert_has(&rendered, "Alpha");
    assert_has(&rendered, "Foundation");
    assert_has(&rendered, "Pour slab task");
    assert_has(&rendered, "125 approved minutes · THB 7501");
    assert_has(&rendered, "THB 7501");
    assert_has(&rendered, "125 minutes · approved");
    assert_lacks(&rendered, "Member view");
}

#[test]
fn project_graph_cost_locked_hides_costs() {
    let rendered = render(graph_root, props(Fake::graph_locked(), "project-1"));
    assert_has(&rendered, "Member view");
    assert_has(&rendered, "Cost actuals need the finance read permission.");
    assert_has(&rendered, "125 approved minutes");
    assert_lacks(&rendered, "7501");
}

#[test]
fn project_graph_missing_shows_not_found() {
    let rendered = render(graph_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Project graph not found");
    assert_lacks(&rendered, "Alpha");
}

#[test]
fn project_graph_denied_shows_denied_message() {
    let fake = Fake::failing(ProjectsError::Forbidden(
        "Projects access is denied for your role".to_owned(),
    ));
    let rendered = render(graph_root, props(fake, "project-1"));
    assert_has(&rendered, "Projects access is denied for your role");
    assert_lacks(&rendered, "Alpha");
}

#[test]
fn project_handoffs_renders_rows() {
    let rendered = render(handoffs_root, props(Fake::sample(), "project-1"));
    assert_has(&rendered, "Project handoffs");
    assert_has(&rendered, "pending");
    assert_has(&rendered, "user-2");
    assert_lacks(&rendered, "Only the project owner can prepare a handoff.");
}

#[test]
fn project_handoffs_empty_shows_empty_state() {
    let rendered = render(handoffs_root, props(Fake::without_handoffs(), "project-1"));
    assert_has(&rendered, "No handoffs yet");
    assert_lacks(&rendered, "pending");
}

#[test]
fn project_handoffs_readonly_shows_locked_prepare() {
    let rendered = render(handoffs_root, props(Fake::readonly(), "project-1"));
    assert_has(&rendered, "Only the project owner can prepare a handoff.");
    assert_has(&rendered, "pending");
}

#[test]
fn project_tasks_renders_rows() {
    let rendered = render(tasks_root, props(Fake::with_task(), "project-1"));
    assert_has(&rendered, "Project tasks");
    assert_has(&rendered, "Pour slab task");
    assert_lacks(&rendered, "No tasks yet");
}

#[test]
fn project_tasks_empty_shows_empty_state() {
    let rendered = render(tasks_root, props(Fake::sample(), "project-1"));
    assert_has(&rendered, "No tasks yet");
    assert_lacks(&rendered, "Pour slab task");
}

#[test]
fn project_tasks_denied_shows_locked_create() {
    let fake = Fake::failing(ProjectsError::Forbidden(
        "Projects access is denied for your role".to_owned(),
    ));
    let rendered = render(tasks_root, props(fake, "project-1"));
    assert_has(
        &rendered,
        "Only a project member can create tasks on this project.",
    );
    assert_lacks(&rendered, "No tasks yet");
}

#[test]
fn project_structure_renders_packages() {
    let rendered = render(structure_root, props(Fake::sample(), "project-1"));
    assert_has(&rendered, "Work packages");
    assert_has(&rendered, "Foundation");
    assert_lacks(&rendered, "No work packages yet");
}

#[test]
fn project_structure_empty_shows_empty_state() {
    let rendered = render(
        structure_root,
        props(Fake::without_milestones(), "project-1"),
    );
    assert_has(&rendered, "No work packages yet");
    assert_lacks(&rendered, "Foundation");
}

#[test]
fn project_attachments_renders_rows() {
    let rendered = render(attachments_root, props(Fake::with_set(), "project-1"));
    assert_has(&rendered, "Project attachments");
    assert_has(&rendered, "staged");
    assert_lacks(&rendered, "No file sets yet");
}

#[test]
fn project_attachments_empty_shows_empty_state() {
    let rendered = render(attachments_root, props(Fake::sample(), "project-1"));
    assert_has(&rendered, "No file sets yet");
    assert_lacks(&rendered, "staged");
}

#[test]
fn project_attachments_readonly_shows_locked_documents() {
    let rendered = render(attachments_root, props(Fake::readonly(), "project-1"));
    assert_has(
        &rendered,
        "Only the project owner can stage or bind project files.",
    );
    assert_has(&rendered, "No file sets yet");
}

#[test]
fn project_workers_renders_preparation() {
    let rendered = render(workers_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Prepare a Project worker");
    assert_has(&rendered, "Search Company accounts");
    assert_lacks(&rendered, "Worker preparation needs Company-HR authority.");
}

#[test]
fn project_workers_denied_shows_locked_message() {
    let fake = Fake::failing(ProjectsError::Forbidden(
        "Projects access is denied for your role".to_owned(),
    ));
    let rendered = render(workers_root, props(fake, ""));
    assert_has(&rendered, "Worker preparation needs Company-HR authority.");
    assert_lacks(&rendered, "Search Company accounts");
}

#[test]
fn project_workers_unavailable_hides_searches_and_actions() {
    let rendered = render(workers_root, props(Fake::worker_unavailable(), ""));
    assert_has(&rendered, "Prepare a Project worker");
    assert_has(&rendered, "Worker status");
    assert_has(
        &rendered,
        "Worker preparation is not ready. Contact your administrator to finish setup.",
    );
    assert_lacks(&rendered, "Search Company accounts");
    assert_lacks(&rendered, "Search eligible accounts");
    assert_lacks(&rendered, "Search employee profiles");
    assert_lacks(&rendered, "Search to list eligible accounts");
    assert_lacks(&rendered, "Prepare employee profile");
    assert_lacks(&rendered, "Link original employee profile");
    assert_lacks(&rendered, "Worker preparation needs Company-HR authority.");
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

    fn attr(&self, idx: usize, name: &str) -> Option<&str> {
        self.els[idx]
            .attrs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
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

fn button_disabled(tree: &Tree, needle: &str) -> bool {
    let idx = live_els(tree)
        .into_iter()
        .find(|idx| tree.els[*idx].tag == "button" && tree.text_of(*idx).contains(needle))
        .expect("button not found");
    tree.attr(idx, "disabled") == Some("true")
}

fn has_button(tree: &Tree, needle: &str) -> bool {
    live_els(tree)
        .into_iter()
        .any(|idx| tree.els[idx].tag == "button" && tree.text_of(idx).contains(needle))
}

fn field_id(tree: &Tree, id_part: &str) -> ElementId {
    let idx = live_els(tree)
        .into_iter()
        .find(|idx| tree.attr(*idx, "id").is_some_and(|id| id.contains(id_part)))
        .expect("field not found");
    tree.id_of(idx).expect("field element id")
}

fn link_href(tree: &Tree, needle: &str) -> Option<String> {
    live_els(tree).into_iter().find_map(|idx| {
        if tree.els[idx].tag == "a" && tree.text_of(idx).contains(needle) {
            tree.attr(idx, "href").map(ToOwned::to_owned)
        } else {
            None
        }
    })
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
        vec![("value".to_owned(), FormValue::Text(self.value.clone()))]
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
        let data = event
            .downcast::<FormText>()
            .expect("test inputs carry form text");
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

#[derive(Clone)]
struct SwitchProps {
    first: Port,
    second: Port,
    switched: Arc<AtomicBool>,
}

impl PartialEq for SwitchProps {
    fn eq(&self, other: &Self) -> bool {
        self.first == other.first
            && self.second == other.second
            && Arc::ptr_eq(&self.switched, &other.switched)
    }
}

fn project_list_switch_root(props: SwitchProps) -> Element {
    if props.switched.load(Ordering::SeqCst) {
        ProjectList(props.second.0, "acme".to_owned())
    } else {
        ProjectList(props.first.0, "acme".to_owned())
    }
}

fn project_record_switch_root(props: SwitchProps) -> Element {
    if props.switched.load(Ordering::SeqCst) {
        ProjectRecord(props.second.0, "acme".to_owned(), "project-1".to_owned())
    } else {
        ProjectRecord(props.first.0, "acme".to_owned(), "project-1".to_owned())
    }
}

struct Live {
    dom: VirtualDom,
    tree: Tree,
    switched: Option<Arc<AtomicBool>>,
}

impl Live {
    fn start(fake: Fake) -> Self {
        Self::start_with(project_list_root, props(fake, ""))
    }

    fn start_with<P: Clone + PartialEq + 'static>(root: fn(P) -> Element, props: P) -> Self {
        install_converter();
        let mut live = Self {
            dom: VirtualDom::new_with_props(root, props),
            tree: Tree::new(),
            switched: None,
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn start_switch(first: Fake, second: Fake) -> Self {
        install_converter();
        let switched = Arc::new(AtomicBool::new(false));
        let mut live = Self {
            dom: VirtualDom::new_with_props(
                project_list_switch_root,
                SwitchProps {
                    first: Port(Arc::new(first)),
                    second: Port(Arc::new(second)),
                    switched: switched.clone(),
                },
            ),
            tree: Tree::new(),
            switched: Some(switched),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn start_record_switch(first: Fake, second: Fake) -> Self {
        install_converter();
        let switched = Arc::new(AtomicBool::new(false));
        let mut live = Self {
            dom: VirtualDom::new_with_props(
                project_record_switch_root,
                SwitchProps {
                    first: Port(Arc::new(first)),
                    second: Port(Arc::new(second)),
                    switched: switched.clone(),
                },
            ),
            tree: Tree::new(),
            switched: Some(switched),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn flip(&mut self) {
        if let Some(switched) = &self.switched {
            switched.store(true, Ordering::SeqCst);
        }
        self.dom.mark_all_dirty();
        self.settle();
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

    fn click_if_enabled(&mut self, needle: &str) -> bool {
        if button_disabled(&self.tree, needle) {
            return false;
        }
        self.click(needle);
        true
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

    fn fill(&mut self, id_part: &str, value: &str) {
        let id = field_id(&self.tree, id_part);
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

    fn showing(&self, needle: &str) -> bool {
        self.tree.text_of(0).contains(needle)
    }

    fn rendered(&self) -> Rendered {
        let mut out = Rendered::default();
        for idx in live_els(&self.tree) {
            let el = &self.tree.els[idx];
            if !el.tag.is_empty() && el.tag != "#root" {
                out.tags.push(el.tag.clone());
            }
            if !el.text.is_empty() {
                out.texts.push(el.text.clone());
            }
            for (_, value) in &el.attrs {
                out.texts.push(value.clone());
            }
        }
        out
    }
}

#[test]
fn project_list_pick_shows_detail_and_record_link() {
    let mut live = Live::start(Fake::sample());
    assert_eq!(link_href(&live.tree, "Open project record"), None);
    live.click("Alpha");
    assert!(live.showing("Site build"));
    assert_eq!(
        link_href(&live.tree, "Open project record").as_deref(),
        Some("/holdings/acme/projects-routines/projects/project-1")
    );
}

#[test]
fn project_list_stale_record_suppresses_detail_and_link() {
    let mut live = Live::start(Fake::stale_record());
    live.click("Alpha");
    assert!(live.showing("Project not found"));
    assert!(!live.showing("Site build"));
    assert_eq!(link_href(&live.tree, "Open project record"), None);
}

#[test]
fn project_list_mismatched_record_suppresses_detail_action_and_link() {
    let mut live = Live::start(Fake::mismatched_record());
    live.click("Alpha");
    assert!(live.showing("Project project-1"));
    assert!(live.showing("Project not found"));
    assert!(!live.showing("BetaForeignTitle"));
    assert!(!live.showing("Foreign beta detail must stay hidden"));
    assert!(!live.showing("foreign-owner"));
    assert!(!live.showing("Open project record"));
    assert!(!live.showing("Edit project"));
    assert!(!live.showing("Save project"));
    assert!(!has_button(&live.tree, "Save project"));
    assert_eq!(link_href(&live.tree, "Open project record"), None);
}

#[test]
fn project_list_denied_record_suppresses_detail_and_link() {
    let mut live = Live::start(Fake::denied_record());
    live.click("Alpha");
    assert!(live.showing("Projects access is denied for your role"));
    assert!(!live.showing("Open project record"));
    assert_eq!(link_href(&live.tree, "Open project record"), None);
}

#[test]
fn project_list_milestone_tab_shows_scoped_detail() {
    let mut live = Live::start(Fake::sample());
    live.click("Alpha");
    live.click("Milestones");
    assert!(live.showing("Foundation"));
    assert!(!live.showing("Pour slab"));
    live.click("Foundation");
    assert!(live.showing("Foundation"));
    assert!(live.showing("Pour slab"));
    assert!(live.showing("Site prep"));
}

#[test]
fn project_list_milestone_tab_denied_hides_milestones() {
    let mut live = Live::start(Fake::denied_record());
    live.click("Alpha");
    live.click("Milestones");
    assert!(live.showing("Only the project owner can change milestones."));
    assert!(!live.showing("Foundation"));
    assert!(!live.showing("Pour slab"));
    assert!(!live.showing("Site prep"));
}

#[test]
fn project_list_milestone_tab_stale_hides_milestones() {
    let mut live = Live::start(Fake::stale_record());
    live.click("Alpha");
    live.click("Milestones");
    assert!(!live.showing("Foundation"));
    assert!(!live.showing("Pour slab"));
    assert!(!live.showing("Site prep"));
}

#[test]
fn project_editor_save_unavailable_unknown_blocks_resubmit() {
    let fake = Fake::save_unavailable();
    let saves = fake.save_calls.clone();
    let mut live = Live::start(fake);
    live.click("Alpha");
    assert!(live.showing("Save project"));
    assert!(!button_disabled(&live.tree, "Save project"));
    assert!(live.click_if_enabled("Save project"));
    assert_eq!(saves.load(Ordering::SeqCst), 1);
    assert!(live.showing("Result unknown. Do not submit again yet."));
    assert!(live.showing("Reload and check current state"));
    assert!(!live.showing("Try again"));
    assert!(button_disabled(&live.tree, "Save project"));
    assert!(!live.click_if_enabled("Save project"));
    let title_id = field_id(&live.tree, "proj-title-project-1");
    live.press_enter(title_id);
    let save_id = button_id(&live.tree, "Save project");
    live.press_enter(save_id);
    assert_eq!(saves.load(Ordering::SeqCst), 1);
    live.click("Reload and check current state");
    assert_eq!(saves.load(Ordering::SeqCst), 1);
    assert!(!live.showing("Result unknown. Do not submit again yet."));
    assert!(live.showing("Save project"));
    assert!(!button_disabled(&live.tree, "Save project"));
    assert_eq!(saves.load(Ordering::SeqCst), 1);
}

#[test]
fn project_editor_save_pending_blocks_second_submit() {
    let fake = Fake::save_pending();
    let saves = fake.save_calls.clone();
    let mut live = Live::start(fake);
    live.click("Alpha");
    assert!(live.showing("Save project"));
    assert!(!button_disabled(&live.tree, "Save project"));
    assert!(live.click_if_enabled("Save project"));
    assert_eq!(saves.load(Ordering::SeqCst), 1);
    assert!(live.showing("Saving…"));
    assert!(button_disabled(&live.tree, "Saving…"));
    assert!(!live.click_if_enabled("Saving…"));
    let title_id = field_id(&live.tree, "proj-title-project-1");
    live.press_enter(title_id);
    let save_id = button_id(&live.tree, "Saving…");
    live.press_enter(save_id);
    assert_eq!(saves.load(Ordering::SeqCst), 1);
}

#[test]
fn project_create_pending_blocks_repeat_create() {
    let fake = Fake::save_pending();
    let saves = fake.save_calls.clone();
    let mut live = Live::start(fake);
    assert!(live.showing("New project"));
    assert!(live.showing("Create project"));
    assert!(!button_disabled(&live.tree, "Create project"));
    let before = live.tree.text_of(0);
    live.fill("proj-new-title", "Gamma Site");
    assert!(live.click_if_enabled("Create project"));
    assert_eq!(saves.load(Ordering::SeqCst), 1);
    assert!(live.showing("Creating…"));
    assert!(button_disabled(&live.tree, "Creating…"));
    for _ in 0..3 {
        assert!(!live.click_if_enabled("Creating…"));
        live.click("Creating…");
        assert_eq!(saves.load(Ordering::SeqCst), 1);
    }
    assert!(!live.showing("Project created"));
    assert_eq!(
        live.tree.text_of(0).matches("Alpha").count(),
        before.matches("Alpha").count()
    );
    assert_eq!(
        live.tree.text_of(0).matches("Beta").count(),
        before.matches("Beta").count()
    );
    assert_eq!(saves.load(Ordering::SeqCst), 1);
}

#[test]
fn project_editor_save_conflict_keeps_try_again_retry() {
    let fake = Fake::save_conflict();
    let saves = fake.save_calls.clone();
    let mut live = Live::start(fake);
    live.click("Alpha");
    assert!(live.showing("Save project"));
    assert!(!button_disabled(&live.tree, "Save project"));
    assert!(live.click_if_enabled("Save project"));
    assert_eq!(saves.load(Ordering::SeqCst), 1);
    assert!(live.showing("Project was changed by someone else"));
    assert!(!live.showing("Result unknown. Do not submit again yet."));
    assert!(live.showing("Try again"));
    assert!(button_disabled(&live.tree, "Save project"));
    live.click("Try again");
    assert_eq!(saves.load(Ordering::SeqCst), 2);
    assert!(live.showing("Project was changed by someone else"));
    assert!(!live.showing("Result unknown. Do not submit again yet."));
}

#[test]
fn deferred_old_session_list_error_after_port_switch_never_presents() {
    let gate = Arc::new(Gate::new());
    let old = Fake::gated_old_list(
        gate.clone(),
        Some(ProjectsError::Forbidden(
            "STALE-OLD-SESSION-ERROR".to_owned(),
        )),
    );
    let old_calls = old.list_calls.clone();
    let old_gets = old.get_calls.clone();
    let new = Fake::new_scope();
    let new_calls = new.list_calls.clone();
    let new_gets = new.get_calls.clone();
    let mut live = Live::start_switch(old, new);
    assert!(live.showing("Loading…"));
    assert!(!live.showing("OldScopeSecret"));
    assert!(!live.showing("NewScopeProject"));
    let old_before = old_calls.load(Ordering::SeqCst);
    assert!(old_before >= 1);
    live.flip();
    assert!(live.showing("NewScopeProject"));
    assert!(!live.showing("OldScopeSecret"));
    assert!(!live.showing("STALE-OLD-SESSION-ERROR"));
    assert!(new_calls.load(Ordering::SeqCst) >= 1);
    gate.release();
    live.settle();
    assert!(live.showing("NewScopeProject"));
    assert!(!live.showing("OldScopeSecret"));
    assert!(!live.showing("STALE-OLD-SESSION-ERROR"));
    assert_eq!(old_calls.load(Ordering::SeqCst), old_before);
    live.click("NewScopeProject");
    assert!(live.showing("New scope site build"));
    assert!(!live.showing("OldScopeSecret"));
    assert!(!live.showing("STALE-OLD-SESSION-ERROR"));
    assert!(new_gets.load(Ordering::SeqCst) >= 1);
    assert_eq!(old_gets.load(Ordering::SeqCst), 0);
    assert_eq!(old_calls.load(Ordering::SeqCst), old_before);
}

#[test]
fn project_record_port_switch_after_access_removal_clears_prior_detail_until_denied() {
    let gate = Arc::new(Gate::new());
    let mut first = Fake::sample();
    first.stamp = "4:acme;company-1:user-1".to_owned();
    let mut second = Fake::denied_record();
    second.stamp = "4:acme;company-2:user-2".to_owned();
    second.record_gate = Some(gate.clone());
    second.gate_first_record = true;
    let saves = second.save_calls.clone();
    let mut live = Live::start_record_switch(first, second);
    assert!(live.showing("Alpha"));
    assert!(live.showing("Site build"));
    assert!(has_button(&live.tree, "Save project"));
    live.flip();
    assert!(live.showing("Loading…"));
    assert!(!live.showing("Alpha"));
    assert!(!live.showing("Site build"));
    assert!(!has_button(&live.tree, "Save project"));
    gate.release();
    live.settle();
    assert!(live.showing("Projects access is denied for your role"));
    assert!(!live.showing("Alpha"));
    assert!(!live.showing("Site build"));
    assert!(!has_button(&live.tree, "Save project"));
    assert_eq!(saves.load(Ordering::SeqCst), 0);
}

#[test]
fn project_record_confirmed_save_reload_mounts_editor_only_at_receipt_version() {
    let mut fake = Fake::sample();
    fake.record_version_after_first = Some(3);
    let saves = fake.save_calls.clone();
    let mut live = Live::start_with(project_record_root, props(fake, "project-1"));
    assert!(live.showing("Alpha"));
    assert!(has_button(&live.tree, "Save project"));
    live.click("Save project");
    assert!(live.showing("Project saved"));
    assert!(live.showing("Recorded members for project project-1: 2 assigned."));
    assert_eq!(saves.load(Ordering::SeqCst), 1);
    live.click("Reload project");
    assert!(live.showing("Version 3"));
    assert!(has_button(&live.tree, "Save project"));
    assert_eq!(saves.load(Ordering::SeqCst), 1);
}

#[test]
fn project_record_reload_below_receipt_version_withholds_editor_and_prepare() {
    let mut fake = Fake::sample();
    fake.record_version_after_first = Some(2);
    fake.worker.can_prepare = true;
    let saves = fake.save_calls.clone();
    let mut live = Live::start_with(project_record_root, props(fake, "project-1"));
    assert!(has_button(&live.tree, "Save project"));
    live.click("Save project");
    assert!(live.showing("Project saved"));
    assert!(!live.showing("Recorded members for project project-1: 2 assigned."));
    assert_eq!(saves.load(Ordering::SeqCst), 1);
    live.click("Reload project");
    assert!(live.showing("Alpha"));
    assert!(live.showing("Site build"));
    assert!(!live.showing("Edit project"));
    assert!(!has_button(&live.tree, "Save project"));
    assert!(!live.showing("Prepare a Project worker"));
    assert_eq!(saves.load(Ordering::SeqCst), 1);
}

#[test]
fn project_record_reload_ahead_of_receipt_version_withholds_editor_and_prepare() {
    let mut fake = Fake::sample();
    fake.record_version_after_first = Some(4);
    fake.worker.can_prepare = true;
    let saves = fake.save_calls.clone();
    let mut live = Live::start_with(project_record_root, props(fake, "project-1"));
    assert!(has_button(&live.tree, "Save project"));
    live.click("Save project");
    assert!(live.showing("Project saved"));
    assert!(!live.showing("Recorded members for project project-1: 2 assigned."));
    assert_eq!(saves.load(Ordering::SeqCst), 1);
    live.click("Reload project");
    assert!(live.showing("Alpha"));
    assert!(live.showing("Site build"));
    assert!(!live.showing("Edit project"));
    assert!(!has_button(&live.tree, "Save project"));
    assert!(!live.showing("Prepare a Project worker"));
    assert_eq!(saves.load(Ordering::SeqCst), 1);
}

#[test]
fn deferred_old_session_list_content_after_port_switch_never_presents() {
    let gate = Arc::new(Gate::new());
    let old = Fake::gated_old_list(gate.clone(), None);
    let old_calls = old.list_calls.clone();
    let old_gets = old.get_calls.clone();
    let new = Fake::new_scope();
    let new_gets = new.get_calls.clone();
    let mut live = Live::start_switch(old, new);
    assert!(live.showing("Loading…"));
    assert!(!live.showing("OldScopeSecret"));
    let old_before = old_calls.load(Ordering::SeqCst);
    assert!(old_before >= 1);
    live.flip();
    assert!(live.showing("NewScopeProject"));
    assert!(!live.showing("OldScopeSecret"));
    gate.release();
    live.settle();
    assert!(live.showing("NewScopeProject"));
    assert!(!live.showing("OldScopeSecret"));
    assert_eq!(old_calls.load(Ordering::SeqCst), old_before);
    live.click("NewScopeProject");
    assert!(live.showing("New scope site build"));
    assert!(!live.showing("OldScopeSecret"));
    assert!(new_gets.load(Ordering::SeqCst) >= 1);
    assert_eq!(old_gets.load(Ordering::SeqCst), 0);
}

#[test]
fn project_list_port_switch_after_pick_drops_picked_detail_until_new_pick() {
    let mut first = Fake::sample();
    first.stamp = "4:acme;company-1:user-1".to_owned();
    let first_gets = first.get_calls.clone();
    let new = Fake::new_scope();
    let new_gets = new.get_calls.clone();
    let mut live = Live::start_switch(first, new);
    live.click("Alpha");
    assert!(live.showing("Site build"));
    assert!(has_button(&live.tree, "Save project"));
    let first_before = first_gets.load(Ordering::SeqCst);
    assert!(first_before >= 1);
    live.flip();
    assert!(live.showing("NewScopeProject"));
    assert!(!live.showing("New scope site build"));
    assert!(!live.showing("Site build"));
    assert!(!has_button(&live.tree, "Save project"));
    assert_eq!(link_href(&live.tree, "Open project record"), None);
    assert_eq!(first_gets.load(Ordering::SeqCst), first_before);
    live.click("NewScopeProject");
    assert!(live.showing("New scope site build"));
    assert!(has_button(&live.tree, "Save project"));
    assert!(new_gets.load(Ordering::SeqCst) >= 1);
    assert_eq!(first_gets.load(Ordering::SeqCst), first_before);
}

#[test]
fn project_list_search_submit_closes_detail_and_retains_filter() {
    let mut live = Live::start(Fake::sample());
    live.fill("proj-search", "Alpha");
    live.click("Search");
    assert!(live.showing("Alpha"));
    assert!(!live.showing("Beta"));
    live.click("Alpha");
    assert!(live.showing("Site build"));
    assert_eq!(
        link_href(&live.tree, "Open project record").as_deref(),
        Some("/holdings/acme/projects-routines/projects/project-1")
    );
    live.click("Search");
    assert!(!live.showing("Site build"));
    assert!(!live.showing("Open project record"));
    assert_eq!(link_href(&live.tree, "Open project record"), None);
    assert!(live.showing("Alpha"));
    assert!(!live.showing("Beta"));
    assert!(live.showing("Clear"));
    live.click("Clear");
    assert!(live.showing("Alpha"));
    assert!(live.showing("Beta"));
    assert!(!live.showing("Site build"));
}

#[test]
fn project_list_denied_second_record_after_success_hides_first_and_recovers() {
    let fake = Fake::second_record_denied();
    let saves = fake.save_calls.clone();
    let mut live = Live::start(fake);
    live.click("Alpha");
    assert!(live.showing("Project project-1"));
    assert!(live.showing("Site build"));
    assert!(has_button(&live.tree, "Save project"));
    assert_eq!(
        link_href(&live.tree, "Open project record").as_deref(),
        Some("/holdings/acme/projects-routines/projects/project-1")
    );
    live.click("Beta");
    assert!(live.showing("Project project-2"));
    assert!(live.showing("Projects access is denied for your role"));
    assert!(!live.showing("Site build"));
    assert!(!live.showing("Open project record"));
    assert!(!has_button(&live.tree, "Save project"));
    assert_eq!(link_href(&live.tree, "Open project record"), None);
    assert_eq!(saves.load(Ordering::SeqCst), 0);
    live.click("Alpha");
    assert!(live.showing("Project project-1"));
    assert!(live.showing("Site build"));
    assert!(has_button(&live.tree, "Save project"));
    assert!(!live.showing("Projects access is denied for your role"));
    assert_eq!(
        link_href(&live.tree, "Open project record").as_deref(),
        Some("/holdings/acme/projects-routines/projects/project-1")
    );
    assert_eq!(saves.load(Ordering::SeqCst), 0);
}
