use std::sync::Arc;

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::*;
use erpx_projects_product_ui::port::{
    AttachmentSet, AttachmentSetPage, CostAllocation, CostAllocationPage, CostSource,
    CostSourcePage, Fut, GraphActual, GraphPackage, GraphTask, GraphTotals, HandoffPage,
    HandoffView, MemberPage, Milestone, MilestonePage, Project, ProjectAccess, ProjectGraph,
    ProjectMember, ProjectPage, ProjectTask, ProjectTaskPage, ProjectsError, ProjectsPort, Wbs,
    WorkLog, WorkLogPage, WorkerSelection, WorkerStartupView,
};
use erpx_projects_product_ui::screens::{
    MilestoneList, ProjectActuals, ProjectAttachments, ProjectGraphRecord, ProjectHandoffs,
    ProjectList, ProjectMembers, ProjectRecord, ProjectStructure, ProjectTasks, ProjectWorkers,
    ProjectsHome, WbsRecord,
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
        depends_on: vec!["Site prep".to_owned()],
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
}

impl Fake {
    fn sample() -> Self {
        Self {
            projects: vec![
                sample_project("project-1", "Alpha"),
                sample_project("project-2", "Beta"),
            ],
            milestones: vec![sample_milestone()],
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
}

impl ProjectsPort for Fake {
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
        let fail = self.fail.clone();
        Box::pin(async move {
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
