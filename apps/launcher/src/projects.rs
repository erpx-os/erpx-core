use std::sync::Arc;

use dioxus::prelude::*;
use erpx_projects_product_ui::{
    HttpProjectsPort, MilestoneList, ProjectActuals, ProjectAttachments, ProjectGraphRecord,
    ProjectHandoffs, ProjectList, ProjectMembers, ProjectRecord, ProjectStructure, ProjectTasks,
    ProjectWorkers, ProjectsHome, ProjectsPort, WbsRecord,
};

#[derive(Clone)]
struct Port(Arc<dyn ProjectsPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Home,
    Projects,
    Record,
    Milestones,
    Members,
    Wbs,
    Actuals,
    Graph,
    Handoffs,
    Structure,
    Attachments,
    Tasks,
    Workers,
}

impl Screen {
    fn all() -> [Screen; 13] {
        [
            Screen::Home,
            Screen::Projects,
            Screen::Record,
            Screen::Milestones,
            Screen::Members,
            Screen::Wbs,
            Screen::Actuals,
            Screen::Graph,
            Screen::Handoffs,
            Screen::Structure,
            Screen::Attachments,
            Screen::Tasks,
            Screen::Workers,
        ]
    }

    fn key(self) -> &'static str {
        match self {
            Screen::Home => "proj-home",
            Screen::Projects => "proj-projects",
            Screen::Record => "proj-record",
            Screen::Milestones => "proj-milestones",
            Screen::Members => "proj-members",
            Screen::Wbs => "proj-wbs",
            Screen::Actuals => "proj-actuals",
            Screen::Graph => "proj-graph",
            Screen::Handoffs => "proj-handoffs",
            Screen::Structure => "proj-structure",
            Screen::Attachments => "proj-attachments",
            Screen::Tasks => "proj-tasks",
            Screen::Workers => "proj-workers",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Screen::Home => "Home",
            Screen::Projects => "Projects",
            Screen::Record => "Project record",
            Screen::Milestones => "Milestones",
            Screen::Members => "Members",
            Screen::Wbs => "Work breakdown",
            Screen::Actuals => "Actuals",
            Screen::Graph => "Project graph",
            Screen::Handoffs => "Handoffs",
            Screen::Structure => "Structure",
            Screen::Attachments => "Attachments",
            Screen::Tasks => "Tasks",
            Screen::Workers => "Workers",
        }
    }
}

fn id_ok(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty()
        && text.chars().count() <= 100
        && !text.contains('/')
        && !text.contains('\\')
        && !text
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
}

fn clean_id(text: &str) -> Option<String> {
    let text = text.trim();
    id_ok(text).then(|| text.to_owned())
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Record(String),
    Milestones(String),
    Members(String),
    Wbs(String),
    Actuals(String),
    Graph(String),
    Handoffs(String),
    Structure(String),
    Attachments(String),
    Tasks(String),
    Workers(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    Nav,
    Link(Link),
    Unavailable,
}

fn entry_for(slug: &str, raw: Option<String>) -> Entry {
    let Some(raw) = raw else {
        return Entry::Nav;
    };
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    if path.starts_with("/projects/") {
        return entry_for_project(path, slug);
    }
    if path.starts_with("/holdings/") {
        return entry_for_holding(path, slug);
    }
    Entry::Nav
}

fn entry_for_project(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "projects" && parts[2] == slug {
        return Entry::Nav;
    }
    if parts.len() == 4 && parts[1] == "projects" && parts[2] == slug && parts[3] == "workers" {
        return Entry::Link(Link::Workers(String::new()));
    }
    if parts.len() != 5 || parts[0] != "" || parts[1] != "projects" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let id = parts[4];
    if id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    match parts[3] {
        "record" => Entry::Link(Link::Record(id.to_owned())),
        "milestones" => Entry::Link(Link::Milestones(id.to_owned())),
        "members" => Entry::Link(Link::Members(id.to_owned())),
        "wbs" => Entry::Link(Link::Wbs(id.to_owned())),
        "actuals" => Entry::Link(Link::Actuals(id.to_owned())),
        "graph" => Entry::Link(Link::Graph(id.to_owned())),
        "handoffs" => Entry::Link(Link::Handoffs(id.to_owned())),
        "structure" => Entry::Link(Link::Structure(id.to_owned())),
        "attachments" => Entry::Link(Link::Attachments(id.to_owned())),
        "tasks" => Entry::Link(Link::Tasks(id.to_owned())),
        "workers" => Entry::Link(Link::Workers(id.to_owned())),
        _ => Entry::Unavailable,
    }
}

fn entry_for_holding(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 || parts[1] != "holdings" || parts[3] != "projects-routines" {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if parts.len() == 4 {
        return Entry::Nav;
    }
    if parts[4] != "projects" {
        return Entry::Nav;
    }
    if parts.len() == 5 {
        return Entry::Nav;
    }
    if parts[5] == "settings" {
        if parts.len() == 6 {
            return Entry::Link(Link::Workers(String::new()));
        }
        if parts.len() == 7 && parts[6] == "workers" {
            return Entry::Link(Link::Workers(String::new()));
        }
        if parts.len() == 8 && parts[6] == "workers" {
            let person = parts[7];
            if person.trim() != person || !id_ok(person) {
                return Entry::Unavailable;
            }
            return Entry::Link(Link::Workers(person.to_owned()));
        }
        return Entry::Unavailable;
    }
    if parts.len() > 8 || (parts.len() == 8 && !(parts[6] == "tasks" && parts[7] == "new")) {
        return Entry::Unavailable;
    }
    let id = parts[5];
    if id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    if parts.len() == 6 {
        return Entry::Link(Link::Record(id.to_owned()));
    }
    match parts[6] {
        "overview" | "record" => Entry::Link(Link::Record(id.to_owned())),
        "milestones" => Entry::Link(Link::Milestones(id.to_owned())),
        "members" => Entry::Link(Link::Members(id.to_owned())),
        "wbs" => Entry::Link(Link::Wbs(id.to_owned())),
        "actuals" => Entry::Link(Link::Actuals(id.to_owned())),
        "graph" => Entry::Link(Link::Graph(id.to_owned())),
        "handoff" | "handoffs" => Entry::Link(Link::Handoffs(id.to_owned())),
        "structure" => Entry::Link(Link::Structure(id.to_owned())),
        "documents" | "attachments" => Entry::Link(Link::Attachments(id.to_owned())),
        "tasks" => Entry::Link(Link::Tasks(id.to_owned())),
        _ => Entry::Unavailable,
    }
}

fn raw_route(slug: &str) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        let location = web_sys::window()?.location();
        let raw = format!(
            "{}{}{}",
            location.pathname().ok()?,
            location.search().unwrap_or_default(),
            location.hash().unwrap_or_default()
        );
        Some(raw)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if let Some(route) = crate::select::setting("ERPX_PROJECTS_ROUTE") {
            return Some(route);
        }
        synthesized_route(slug)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Gate {
    Open(erpx_client::Context),
    SignInRequired,
}

fn gate(context: Option<erpx_client::Context>) -> Gate {
    match context {
        Some(context) => Gate::Open(context),
        None => Gate::SignInRequired,
    }
}

#[cfg(target_arch = "wasm32")]
fn company_selector() -> Option<String> {
    crate::select::stored_company_selector()
}

#[cfg(not(target_arch = "wasm32"))]
fn company_selector() -> Option<String> {
    None
}

fn live_context(
    base: &str,
    slug: &str,
    headers: &[(String, String)],
    fallback: Option<erpx_client::Context>,
) -> (Option<erpx_client::Context>, Option<String>) {
    let mut inbox = erpx_client::HttpInbox::new(
        base.to_owned(),
        slug.to_owned(),
        headers.to_vec(),
        erpx_ui::live_transport(),
    )
    .with_requested_company(company_selector());
    let _ = inbox.bootstrap();
    let user_id = inbox
        .work_context()
        .and_then(|work| work.user_id().map(str::to_owned));
    (inbox.context().cloned().or(fallback), user_id)
}

fn synthesized_route(slug: &str) -> Option<String> {
    if slug.is_empty() {
        return None;
    }
    if let Some(id) =
        crate::select::setting("ERPX_PROJECTS_RECORD_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/projects/{slug}/record/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_PROJECTS_MILESTONES_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/projects/{slug}/milestones/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_PROJECTS_MEMBERS_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/projects/{slug}/members/{id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_PROJECTS_WBS_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/projects/{slug}/wbs/{id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_PROJECTS_ACTUALS_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/projects/{slug}/actuals/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_PROJECTS_GRAPH_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/projects/{slug}/graph/{id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_PROJECTS_HANDOFFS_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/projects/{slug}/handoffs/{id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_PROJECTS_STRUCTURE_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/projects/{slug}/structure/{id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_PROJECTS_ATTACHMENTS_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/projects/{slug}/attachments/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_PROJECTS_TASKS_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/projects/{slug}/tasks/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_PROJECTS_WORKERS_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/projects/{slug}/workers/{id}"));
    }
    crate::select::setting("ERPX_PROJECTS_PROJECT_ID")
        .and_then(|value| clean_id(&value))
        .map(|id| format!("/projects/{slug}/record/{id}"))
}

fn lookup(
    title: &'static str,
    open: &'static str,
    prompt: &'static str,
    mut text: Signal<String>,
    mut picked: Signal<Option<String>>,
) -> Element {
    let value = text.read().clone();
    rsx! {
        div { class: "proj-root",
            section { class: "proj-card", aria_label: "{title}",
                h2 { class: "proj-h2", "{title}" }
                div { class: "proj-form",
                    label { class: "proj-label", "{prompt}" }
                    input {
                        class: "proj-input",
                        type: "text",
                        value: "{value}",
                        placeholder: "{prompt}",
                        aria_label: "{prompt}",
                        oninput: move |evt| text.set(evt.value()),
                        onkeydown: move |event| {
                            if event.key() == Key::Named(NamedKey::Enter) {
                                if let Some(query) = clean_id(&text.read()) {
                                    picked.set(Some(query));
                                }
                            }
                        },
                    }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        type: "button",
                        disabled: !id_ok(&value),
                        onclick: move |_| {
                            if let Some(query) = clean_id(&text.read()) {
                                picked.set(Some(query));
                            }
                        },
                        "{open}"
                    }
                }
            }
        }
    }
}

#[component]
fn HomeView(port: Port, slug: String) -> Element {
    ProjectsHome(port.0, slug)
}

#[component]
fn ProjectsView(port: Port, slug: String) -> Element {
    ProjectList(port.0, slug)
}

#[component]
fn RecordView(port: Port, slug: String, id: String) -> Element {
    ProjectRecord(port.0, slug, id)
}

#[component]
fn MilestonesView(port: Port, slug: String, id: String) -> Element {
    MilestoneList(port.0, slug, id)
}

#[component]
fn MembersView(port: Port, slug: String, id: String) -> Element {
    ProjectMembers(port.0, slug, id)
}

#[component]
fn WbsView(port: Port, slug: String, id: String) -> Element {
    WbsRecord(port.0, slug, id)
}

#[component]
fn ActualsView(port: Port, slug: String, id: String) -> Element {
    ProjectActuals(port.0, slug, id)
}

#[component]
fn GraphView(port: Port, slug: String, id: String) -> Element {
    ProjectGraphRecord(port.0, slug, id)
}

#[component]
fn HandoffsView(port: Port, slug: String, id: String) -> Element {
    ProjectHandoffs(port.0, slug, id)
}

#[component]
fn StructureView(port: Port, slug: String, id: String) -> Element {
    ProjectStructure(port.0, slug, id)
}

#[component]
fn AttachmentsView(port: Port, slug: String, id: String) -> Element {
    ProjectAttachments(port.0, slug, id)
}

#[component]
fn TasksView(port: Port, slug: String, id: String) -> Element {
    ProjectTasks(port.0, slug, id)
}

#[component]
fn WorkersView(port: Port, slug: String, person: String) -> Element {
    ProjectWorkers(port.0, slug, person)
}

#[component]
pub fn ProjectsStandalone() -> Element {
    let stand = crate::select::stand("PROJECTS");
    let fallback = crate::select::context("PROJECTS");
    let held = use_signal(|| live_context(&stand.base, &stand.slug, &stand.headers, fallback));
    let (held_context, held_user) = held.read().clone();
    let Gate::Open(context) = gate(held_context) else {
        return rsx! {
            div { class: "proj-root",
                section { class: "proj-card", aria_label: "Projects sign in required",
                    h2 { class: "proj-h2", "Sign in required" }
                    p { class: "proj-muted", "Sign in and choose a company workspace to open Projects." }
                }
            }
        };
    };
    let mut http = HttpProjectsPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    )
    .with_context(context);
    if let Some(user_id) = held_user {
        http = http.with_context_user(user_id);
    }
    let port: Arc<dyn ProjectsPort> = Arc::new(http);
    let entry = entry_for(&stand.slug, raw_route(&stand.slug));
    let slug = stand.slug;
    let linked_screen = match &entry {
        Entry::Link(Link::Record(_)) => Screen::Record,
        Entry::Link(Link::Milestones(_)) => Screen::Milestones,
        Entry::Link(Link::Members(_)) => Screen::Members,
        Entry::Link(Link::Wbs(_)) => Screen::Wbs,
        Entry::Link(Link::Actuals(_)) => Screen::Actuals,
        Entry::Link(Link::Graph(_)) => Screen::Graph,
        Entry::Link(Link::Handoffs(_)) => Screen::Handoffs,
        Entry::Link(Link::Structure(_)) => Screen::Structure,
        Entry::Link(Link::Attachments(_)) => Screen::Attachments,
        Entry::Link(Link::Tasks(_)) => Screen::Tasks,
        Entry::Link(Link::Workers(_)) => Screen::Workers,
        Entry::Nav | Entry::Unavailable => Screen::Home,
    };
    let linked_id = match &entry {
        Entry::Link(
            link @ (Link::Record(_)
            | Link::Milestones(_)
            | Link::Members(_)
            | Link::Wbs(_)
            | Link::Actuals(_)
            | Link::Graph(_)
            | Link::Handoffs(_)
            | Link::Structure(_)
            | Link::Attachments(_)
            | Link::Tasks(_)
            | Link::Workers(_)),
        ) => Some(match link {
            Link::Record(id)
            | Link::Milestones(id)
            | Link::Members(id)
            | Link::Wbs(id)
            | Link::Actuals(id)
            | Link::Graph(id)
            | Link::Handoffs(id)
            | Link::Structure(id)
            | Link::Attachments(id)
            | Link::Tasks(id)
            | Link::Workers(id) => id.clone(),
        }),
        Entry::Nav | Entry::Unavailable => None,
    };
    let mut screen = use_signal(|| linked_screen);
    let text = use_signal(|| linked_id.clone().unwrap_or_default());
    let picked = use_signal(|| linked_id.clone());
    let active = *screen.read();
    let open = picked.read().clone();
    let view = Port(port.clone());
    if entry == Entry::Unavailable {
        return rsx! {
            div { class: "proj-root",
                section { class: "proj-card", aria_label: "Projects record link unavailable",
                    h2 { class: "proj-h2", "Record link unavailable" }
                    p { class: "proj-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                }
            }
        };
    }
    let body = match active {
        Screen::Home => rsx! {
            div { key: "{active.key()}",
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Projects => rsx! {
            div { key: "{active.key()}",
                ProjectsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Record => rsx! {
            { lookup("Project record", "Open project", "Project ID", text, picked) }
            if let Some(id) = &open {
                div { key: "proj-record-{id}",
                    RecordView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Milestones => rsx! {
            { lookup("Milestones", "Open milestones", "Project ID", text, picked) }
            if let Some(id) = &open {
                div { key: "proj-milestones-{id}",
                    MilestonesView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Members => rsx! {
            { lookup("Members", "Open members", "Project ID", text, picked) }
            if let Some(id) = &open {
                div { key: "proj-members-{id}",
                    MembersView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Wbs => rsx! {
            { lookup("Work breakdown", "Open work breakdown", "Project ID", text, picked) }
            if let Some(id) = &open {
                div { key: "proj-wbs-{id}",
                    WbsView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Actuals => rsx! {
            { lookup("Actuals", "Open actuals", "Project ID", text, picked) }
            if let Some(id) = &open {
                div { key: "proj-actuals-{id}",
                    ActualsView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Graph => rsx! {
            { lookup("Project graph", "Open project graph", "Project ID", text, picked) }
            if let Some(id) = &open {
                div { key: "proj-graph-{id}",
                    GraphView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Handoffs => rsx! {
            { lookup("Handoffs", "Open handoffs", "Project ID", text, picked) }
            if let Some(id) = &open {
                div { key: "proj-handoffs-{id}",
                    HandoffsView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Structure => rsx! {
            { lookup("Structure", "Open structure", "Project ID", text, picked) }
            if let Some(id) = &open {
                div { key: "proj-structure-{id}",
                    StructureView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Attachments => rsx! {
            { lookup("Attachments", "Open attachments", "Project ID", text, picked) }
            if let Some(id) = &open {
                div { key: "proj-attachments-{id}",
                    AttachmentsView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Tasks => rsx! {
            { lookup("Tasks", "Open tasks", "Project ID", text, picked) }
            if let Some(id) = &open {
                div { key: "proj-tasks-{id}",
                    TasksView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Workers => rsx! {
            { lookup("Workers", "Open worker", "Person ID", text, picked) }
            if let Some(id) = &open {
                div { key: "proj-workers-{id}",
                    WorkersView { port: view.clone(), slug: slug.clone(), person: id.clone() }
                }
            }
        },
    };
    rsx! {
        nav { class: "proj-tabs", aria_label: "Project screens",
            for tab in Screen::all() {
                button {
                    key: "{tab.key()}",
                    class: if tab == active { "proj-tab proj-tab-active" } else { "proj-tab" },
                    type: "button",
                    aria_pressed: if tab == active { "true" } else { "false" },
                    onclick: move |_| screen.set(tab),
                    "{tab.label()}"
                }
            }
        }
        { body }
    }
}

#[cfg(test)]
mod tests {
    use super::{Entry, Gate, Link, Screen, clean_id, entry_for, gate, id_ok};

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 13);
        for (index, tab) in all.iter().enumerate() {
            assert!(!tab.label().is_empty());
            assert!(!all[..index].iter().any(|seen| seen.key() == tab.key()));
            assert!(!all[..index].iter().any(|seen| seen.label() == tab.label()));
        }
    }

    #[test]
    fn lookup_open_requires_a_bounded_valid_id() {
        assert!(id_ok("project-1"));
        assert!(id_ok("  project-1  "));
        assert!(id_ok(&"x".repeat(100)));
        assert!(!id_ok(""));
        assert!(!id_ok("   "));
        assert!(!id_ok("project\n1"));
        assert!(!id_ok("project 1"));
        assert!(!id_ok("project/1"));
        assert!(!id_ok("project\\1"));
        assert!(!id_ok(&"x".repeat(101)));
        assert_eq!(clean_id("  project-1  ").as_deref(), Some("project-1"));
        assert_eq!(clean_id(""), None);
        assert_eq!(clean_id("   "), None);
        assert_eq!(clean_id("project 1"), None);
        assert_eq!(clean_id(&"x".repeat(101)), None);
    }

    #[test]
    fn entry_links_open_typed_records_in_the_matching_workspace() {
        assert_eq!(entry_for("acme", None), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/projects/acme/record/p1".to_owned())),
            Entry::Link(Link::Record("p1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/projects/acme/milestones/p1".to_owned())),
            Entry::Link(Link::Milestones("p1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/projects/acme/members/p1".to_owned())),
            Entry::Link(Link::Members("p1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/projects/acme/wbs/p1".to_owned())),
            Entry::Link(Link::Wbs("p1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/projects/acme/actuals/p1".to_owned())),
            Entry::Link(Link::Actuals("p1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/projects/acme/graph/p1".to_owned())),
            Entry::Link(Link::Graph("p1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/projects/acme/handoffs/p1".to_owned())),
            Entry::Link(Link::Handoffs("p1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/projects/acme/structure/p1".to_owned())),
            Entry::Link(Link::Structure("p1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/projects/acme/attachments/p1".to_owned())),
            Entry::Link(Link::Attachments("p1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/projects/acme/record/p1?tab=details".to_owned())),
            Entry::Link(Link::Record("p1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/projects/p1".to_owned())
            ),
            Entry::Link(Link::Record("p1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/projects/p1/wbs".to_owned())
            ),
            Entry::Link(Link::Wbs("p1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/projects/p1/overview".to_owned())
            ),
            Entry::Link(Link::Record("p1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/projects/p1/structure".to_owned())
            ),
            Entry::Link(Link::Structure("p1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/projects/p1/handoff".to_owned())
            ),
            Entry::Link(Link::Handoffs("p1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/projects/p1/documents".to_owned())
            ),
            Entry::Link(Link::Attachments("p1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/projects/acme/tasks/p1".to_owned())),
            Entry::Link(Link::Tasks("p1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/projects/acme/workers/person-1".to_owned())),
            Entry::Link(Link::Workers("person-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/projects/acme/workers".to_owned())),
            Entry::Link(Link::Workers(String::new()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/projects/p1/tasks".to_owned())
            ),
            Entry::Link(Link::Tasks("p1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/projects/p1/tasks/new".to_owned())
            ),
            Entry::Link(Link::Tasks("p1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/projects/settings".to_owned())
            ),
            Entry::Link(Link::Workers(String::new()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/projects/settings/workers".to_owned())
            ),
            Entry::Link(Link::Workers(String::new()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/projects/settings/workers/person-1".to_owned())
            ),
            Entry::Link(Link::Workers("person-1".to_owned()))
        );
        assert_eq!(entry_for("acme", Some("/".to_owned())), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/projects/acme".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/projects".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(entry_for("acme", Some("/nowhere".to_owned())), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/finance".to_owned())),
            Entry::Nav
        );
    }

    #[test]
    fn entry_fails_closed_on_unscoped_or_malformed_record_links() {
        assert_eq!(
            entry_for("acme", Some("/projects/other/record/p1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/projects/acme/record/".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/projects/acme/record".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/projects/acme/bogus/p1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/projects//acme/record/p1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/projects/acme/record/has space".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/projects/acme/record/{}", "x".repeat(101)))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/other/projects-routines/projects/p1".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/projects/".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/projects/p1/tasks/archive".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/projects/settings/bogus".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/projects/settings/workers/has space".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/projects/other/tasks/p1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/projects/other/workers".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/projects/acme/workers/has space".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/projects/p1/wbs/extra".to_owned())
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn gate_requires_a_live_context_and_open_carries_the_four_stamps() {
        assert_eq!(gate(None), Gate::SignInRequired);
        let context =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        let Gate::Open(open) = gate(Some(context)) else {
            panic!("held context must open the gate");
        };
        assert_eq!(open.company(), "co-acme");
        assert_eq!(open.assignment(), "as-7");
        assert_eq!(open.revision(), 4);
        assert_eq!(open.assignment_version(), 2);
    }

    #[test]
    fn standalone_mount_bootstraps_and_gates_before_any_projects_fetch() {
        let source = include_str!("projects.rs");
        let start = source.find("pub fn ProjectsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount.find("live_context").expect("bootstrap");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpProjectsPort::new").expect("port");
        let view = mount.find("HomeView").expect("view");
        assert!(boot < gate_at && gate_at < port && port < view);
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
        assert!(mount.contains("Sign in required"));
        assert!(mount.contains("TasksView"));
        assert!(mount.contains("WorkersView"));
        assert!(mount.contains("Person ID"));
    }
}
