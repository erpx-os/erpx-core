use std::sync::Arc;

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::*;
use erpx_projects_product_ui::port::{
    CostAllocation, CostAllocationPage, CostSource, CostSourcePage, Fut, MemberPage, Milestone,
    MilestonePage, Project, ProjectMember, ProjectPage, ProjectsError, ProjectsPort, Wbs, WorkLog,
    WorkLogPage,
};
use erpx_projects_product_ui::screens::{
    MilestoneList, ProjectActuals, ProjectList, ProjectMembers, ProjectRecord, ProjectsHome,
    WbsRecord,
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

#[derive(Clone)]
struct Fake {
    projects: Vec<Project>,
    milestones: Vec<Milestone>,
    members: Vec<ProjectMember>,
    logs: Vec<WorkLog>,
    costs: Vec<CostAllocation>,
    sources: Vec<CostSource>,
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
            fail: None,
        }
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

    fn list_cost_allocations<'a>(
        &'a self,
        project_id: &'a str,
    ) -> Fut<'a, CostAllocationPage> {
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


