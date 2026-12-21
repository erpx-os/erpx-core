use std::sync::Arc;

use dioxus::prelude::*;
use erpx_projects_product_ui::{
    HttpProjectsPort, MilestoneList, ProjectActuals, ProjectAttachments, ProjectGraphRecord,
    ProjectHandoffs, ProjectLink, ProjectList, ProjectMembers, ProjectStructure, ProjectTasks,
    ProjectWorkers, ProjectsHome, ProjectsPort, WbsRecord, project_link_of,
    screens::{ProjectRecordSection, ProjectTaskNew},
};

use crate::role_choice::{
    CHANGED, FAIL, HttpRolePort, NO_ROLE, RoleEntry, RoleError, RoleOption, RolePort, RoleWrap, go,
    launch_path, pick_still_valid, role_query, roles_revoked, visible_options,
};
use crate::select::{Gate, gate};

#[derive(Clone)]
struct Port(Arc<dyn ProjectsPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Scope {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    user: Option<String>,
    context: erpx_client::Context,
}

fn port_scope(
    base: &str,
    slug: &str,
    headers: &[(String, String)],
    context: &erpx_client::Context,
    user: Option<&str>,
) -> Scope {
    Scope {
        base: base.to_owned(),
        slug: slug.to_owned(),
        headers: headers.to_vec(),
        user: user.map(str::to_owned),
        context: context.clone(),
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
    TaskNew,
    Workers,
    RoleChoice,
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
            Screen::TaskNew => "proj-task-new",
            Screen::Workers => "proj-workers",
            Screen::RoleChoice => "proj-role-choice",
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
            Screen::TaskNew => "New task",
            Screen::Workers => "Workers",
            Screen::RoleChoice => "Work role",
        }
    }
}

fn id_ok(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty()
        && text.chars().count() <= 180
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

fn wid_ok(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 180
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

fn clean_wid(text: &str) -> Option<String> {
    let text = text.trim();
    wid_ok(text).then(|| text.to_owned())
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Wsel {
    account: Option<String>,
    person: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Record(String),
    Section(String, &'static str),
    Milestones(String),
    Members(String),
    Wbs(String),
    Actuals(String),
    Graph(String),
    Handoffs(String),
    Structure(String),
    Attachments(String),
    Tasks(String),
    TaskNew(String, Option<String>),
    Workers(Wsel),
    RoleChoice(RoleEntry),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    Nav,
    List,
    Link(Link),
    Unavailable,
}

fn decoded_link(raw_slug: &str, raw_id: &str) -> Option<ProjectLink> {
    project_link_of(&format!(
        "/holdings/{raw_slug}/projects-routines/projects/{raw_id}"
    ))
}

fn decoded_slug(raw_slug: &str) -> Option<String> {
    decoded_link(raw_slug, "x").map(|link| link.slug)
}

fn decoded_id(raw_slug: &str, raw_id: &str) -> Option<String> {
    let link = decoded_link(raw_slug, raw_id)?;
    id_ok(&link.id).then(|| link.id)
}

fn decoded_worker_id(raw_slug: &str, raw_id: &str) -> Option<String> {
    let link = decoded_link(raw_slug, raw_id)?;
    wid_ok(&link.id).then(|| link.id)
}

fn pct(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let digit = |byte: u8| -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        }
    };
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hi = digit(*bytes.get(index + 1)?)?;
            let lo = digit(*bytes.get(index + 2)?)?;
            out.push(hi * 16 + lo);
            index += 3;
        } else if bytes[index] == b'+' {
            out.push(b' ');
            index += 1;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn query_pairs(query: Option<&str>) -> Vec<(String, String)> {
    let Some(query) = query else {
        return Vec::new();
    };
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| match pair.split_once('=') {
            Some((key, value)) => (pct(key).unwrap_or_default(), value.to_owned()),
            None => (pct(pair).unwrap_or_default(), String::new()),
        })
        .collect()
}

fn query_sel(query: Option<&str>) -> Option<Wsel> {
    let mut sel = Wsel::default();
    for (key, raw) in query_pairs(query) {
        let slot = match key.as_str() {
            "accountId" => &mut sel.account,
            "personId" => &mut sel.person,
            _ => continue,
        };
        if slot.is_some() {
            return None;
        }
        *slot = Some(clean_wid(&pct(&raw)?)?);
    }
    Some(sel)
}

fn query_due(query: Option<&str>) -> Option<String> {
    let mut due: Option<Option<String>> = None;
    for (key, raw) in query_pairs(query) {
        if key != "dueDate" {
            continue;
        }
        if due.is_some() {
            return None;
        }
        due = Some(pct(&raw).and_then(|value| clean_id(&value)));
    }
    due.flatten()
}

fn section_of(raw: &str) -> Option<&'static str> {
    match raw {
        "overview" | "record" => Some("overview"),
        "tasks" => Some("tasks"),
        "structure" => Some("structure"),
        "actuals" => Some("actuals"),
        "handoff" | "handoffs" => Some("handoff"),
        "documents" | "attachments" => Some("documents"),
        _ => None,
    }
}

fn query_section(query: Option<&str>) -> Option<Option<&'static str>> {
    let mut found: Option<&'static str> = None;
    for (key, raw) in query_pairs(query) {
        if key != "recordSection" {
            continue;
        }
        if found.is_some() {
            return None;
        }
        found = Some(section_of(&pct(&raw)?)?);
    }
    Some(found)
}

fn record_entry(id: String, section: &'static str) -> Entry {
    if section == "overview" {
        Entry::Link(Link::Record(id))
    } else {
        Entry::Link(Link::Section(id, section))
    }
}

fn entry_if_absent(section: Option<Option<&'static str>>, link: Link) -> Entry {
    match section {
        Some(None) => Entry::Link(link),
        _ => Entry::Unavailable,
    }
}

fn role_entry_for(slug: &str, query: Option<&str>) -> Entry {
    let Some(query) = query else {
        return Entry::Unavailable;
    };
    let Some(role) = role_query(&format!("?{query}")) else {
        return Entry::Unavailable;
    };
    let next_slug = role.next.split('/').nth(2).and_then(pct);
    if next_slug.as_deref() != Some(slug) {
        return Entry::Unavailable;
    }
    Entry::Link(Link::RoleChoice(role))
}

fn entry_for(slug: &str, raw: Option<String>) -> Entry {
    let Some(raw) = raw else {
        return Entry::Nav;
    };
    let head = raw.split('#').next().unwrap_or_default();
    let (path, query) = match head.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (head, None),
    };
    if path == "/choose-work-role" || path.starts_with("/choose-work-role/") {
        if path != "/choose-work-role" {
            return Entry::Unavailable;
        }
        return role_entry_for(slug, query);
    }
    if path.starts_with("/projects/") {
        return entry_for_project(path, slug, query);
    }
    if path.starts_with("/holdings/") {
        return entry_for_holding(path, slug, query);
    }
    Entry::Nav
}

fn entry_for_project(path: &str, slug: &str, query: Option<&str>) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "projects" && decoded_slug(parts[2]).as_deref() == Some(slug)
    {
        return Entry::List;
    }
    if parts.len() == 4
        && parts[1] == "projects"
        && decoded_slug(parts[2]).as_deref() == Some(slug)
        && parts[3] == "workers"
    {
        return Entry::Link(Link::Workers(Wsel::default()));
    }
    if parts.len() != 5 || parts[0] != "" || parts[1] != "projects" {
        return Entry::Unavailable;
    }
    let Some(link) = decoded_link(parts[2], parts[4]) else {
        return Entry::Unavailable;
    };
    if link.slug != slug || !id_ok(&link.id) {
        return Entry::Unavailable;
    }
    let id = link.id;
    let section = query_section(query);
    match parts[3] {
        "record" => match section {
            Some(section) => record_entry(id, section.unwrap_or("overview")),
            None => Entry::Unavailable,
        },
        "milestones" => entry_if_absent(section, Link::Milestones(id)),
        "members" => entry_if_absent(section, Link::Members(id)),
        "wbs" => entry_if_absent(section, Link::Wbs(id)),
        "actuals" => entry_if_absent(section, Link::Actuals(id)),
        "graph" => entry_if_absent(section, Link::Graph(id)),
        "handoffs" => entry_if_absent(section, Link::Handoffs(id)),
        "structure" => entry_if_absent(section, Link::Structure(id)),
        "attachments" => entry_if_absent(section, Link::Attachments(id)),
        "tasks" => entry_if_absent(section, Link::Tasks(id)),
        "workers" if wid_ok(&id) => entry_if_absent(
            section,
            Link::Workers(Wsel {
                account: None,
                person: Some(id),
            }),
        ),
        _ => Entry::Unavailable,
    }
}

fn entry_for_holding(path: &str, slug: &str, query: Option<&str>) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() >= 4 && parts[1] == "holdings" && parts[3] == "choose-work-role" {
        if decoded_slug(parts[2]).as_deref() != Some(slug) || parts.len() != 4 {
            return Entry::Unavailable;
        }
        return role_entry_for(slug, query);
    }
    if parts.len() < 4 || parts[1] != "holdings" || parts[3] != "projects-routines" {
        return Entry::Nav;
    }
    if decoded_slug(parts[2]).as_deref() != Some(slug) {
        return Entry::Unavailable;
    }
    if parts.len() == 4 {
        return Entry::List;
    }
    if parts[4] != "projects" {
        return Entry::Nav;
    }
    if parts.len() == 5 {
        return Entry::List;
    }
    if parts[5] == "settings" {
        if parts.len() == 6 {
            return match query_sel(query) {
                Some(sel) => Entry::Link(Link::Workers(sel)),
                None => Entry::Unavailable,
            };
        }
        if parts.len() == 7 && parts[6] == "workers" {
            return match query_sel(query) {
                Some(sel) => Entry::Link(Link::Workers(sel)),
                None => Entry::Unavailable,
            };
        }
        if parts.len() == 8 && parts[6] == "workers" {
            let Some(person) = decoded_worker_id(parts[2], parts[7]) else {
                return Entry::Unavailable;
            };
            return Entry::Link(Link::Workers(Wsel {
                account: None,
                person: Some(person),
            }));
        }
        return Entry::Unavailable;
    }
    if parts.len() > 8 || (parts.len() == 8 && !(parts[6] == "tasks" && parts[7] == "new")) {
        return Entry::Unavailable;
    }
    let Some(id) = decoded_id(parts[2], parts[5]) else {
        return Entry::Unavailable;
    };
    if parts.len() == 6 {
        return match query_section(query) {
            Some(section) => record_entry(id, section.unwrap_or("overview")),
            None => Entry::Unavailable,
        };
    }
    if parts.len() == 8 {
        return match query_section(query) {
            Some(None) => Entry::Link(Link::TaskNew(id, query_due(query))),
            _ => Entry::Unavailable,
        };
    }
    let section = query_section(query);
    let seg = pct(parts[6]);
    match seg.as_deref() {
        Some("milestones") => entry_if_absent(section, Link::Milestones(id)),
        Some("members") => entry_if_absent(section, Link::Members(id)),
        Some("wbs") => entry_if_absent(section, Link::Wbs(id)),
        Some("graph") => entry_if_absent(section, Link::Graph(id)),
        _ => {
            let path_section = seg.as_deref().and_then(section_of);
            match (path_section, section) {
                (Some(path), Some(found)) if found.is_none() || found == Some(path) => {
                    record_entry(id, path)
                }
                _ => Entry::Unavailable,
            }
        }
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

fn same_role(
    previous: Option<&erpx_client::Context>,
    next: Option<&erpx_client::Context>,
) -> bool {
    match (previous, next) {
        (None, None) => true,
        (Some(previous), Some(next)) => {
            previous.company() == next.company()
                && previous.assignment() == next.assignment()
                && previous.revision() == next.revision()
                && previous.assignment_version() == next.assignment_version()
                && previous.branch() == next.branch()
                && previous.department() == next.department()
        }
        (None, Some(_)) | (Some(_), None) => false,
    }
}

fn keep_picked(
    previous: Option<&erpx_client::Context>,
    next: Option<&erpx_client::Context>,
    picked: Option<String>,
) -> Option<String> {
    if same_role(previous, next) {
        picked
    } else {
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Target {
    screen: Screen,
    id: Option<String>,
    workers: Wsel,
    due: Option<String>,
    section: &'static str,
}

fn sync_target(entry: &Entry) -> Target {
    let screen = match entry {
        Entry::Link(Link::Record(_)) => Screen::Record,
        Entry::Link(Link::Section(..)) => Screen::Record,
        Entry::Link(Link::Milestones(_)) => Screen::Milestones,
        Entry::Link(Link::Members(_)) => Screen::Members,
        Entry::Link(Link::Wbs(_)) => Screen::Wbs,
        Entry::Link(Link::Actuals(_)) => Screen::Actuals,
        Entry::Link(Link::Graph(_)) => Screen::Graph,
        Entry::Link(Link::Handoffs(_)) => Screen::Handoffs,
        Entry::Link(Link::Structure(_)) => Screen::Structure,
        Entry::Link(Link::Attachments(_)) => Screen::Attachments,
        Entry::Link(Link::Tasks(_)) => Screen::Tasks,
        Entry::Link(Link::TaskNew(..)) => Screen::TaskNew,
        Entry::Link(Link::Workers(_)) => Screen::Workers,
        Entry::Link(Link::RoleChoice(_)) => Screen::RoleChoice,
        Entry::List => Screen::Projects,
        Entry::Nav | Entry::Unavailable => Screen::Home,
    };
    let (id, workers, due, section) = match entry {
        Entry::Link(link) => match link {
            Link::Record(id) => (Some(id.clone()), Wsel::default(), None, "overview"),
            Link::Section(id, section) => {
                (Some(id.clone()), Wsel::default(), None, *section)
            }
            Link::Milestones(id)
            | Link::Members(id)
            | Link::Wbs(id)
            | Link::Actuals(id)
            | Link::Graph(id)
            | Link::Handoffs(id)
            | Link::Structure(id)
            | Link::Attachments(id)
            | Link::Tasks(id) => (Some(id.clone()), Wsel::default(), None, "overview"),
            Link::TaskNew(id, due) => (Some(id.clone()), Wsel::default(), due.clone(), "overview"),
            Link::Workers(sel) => (sel.person.clone(), sel.clone(), None, "overview"),
            Link::RoleChoice(_) => (None, Wsel::default(), None, "overview"),
        },
        Entry::Nav | Entry::List | Entry::Unavailable => {
            (None, Wsel::default(), None, "overview")
        }
    };
    Target {
        screen,
        id,
        workers,
        due,
        section,
    }
}

fn route_sync(seen: &Option<Entry>, entry: &Entry) -> Option<Target> {
    if seen.as_ref() == Some(entry) {
        None
    } else {
        Some(sync_target(entry))
    }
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
    if let Some(id) =
        crate::select::setting("ERPX_PROJECTS_WBS_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/projects/{slug}/wbs/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_PROJECTS_ACTUALS_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/projects/{slug}/actuals/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_PROJECTS_GRAPH_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/projects/{slug}/graph/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_PROJECTS_HANDOFFS_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/projects/{slug}/handoffs/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_PROJECTS_STRUCTURE_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/projects/{slug}/structure/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_PROJECTS_ATTACHMENTS_ID").and_then(|value| clean_id(&value))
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
    mut sel: Signal<Wsel>,
    mut due: Signal<Option<String>>,
    mut section: Signal<&'static str>,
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
                                    sel.set(Wsel::default());
                                    due.set(None);
                                    section.set("overview");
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
                                sel.set(Wsel::default());
                                due.set(None);
                                section.set("overview");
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
fn RecordView(port: Port, slug: String, id: String, section: &'static str) -> Element {
    let Some(section) = section_of(section) else {
        return rsx! {
            div { class: "proj-root",
                section { class: "proj-card", aria_label: "Projects record link unavailable",
                    h2 { class: "proj-h2", "Record link unavailable" }
                    p { class: "proj-muted", "This record link carries a section that is not available. Open the project record overview." }
                }
            }
        };
    };
    ProjectRecordSection(port.0, slug, id, section.to_owned())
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
fn TaskNewView(port: Port, slug: String, id: String, due: Option<String>) -> Element {
    ProjectTaskNew(port.0, slug, id, due)
}

#[component]
fn WorkersView(port: Port, slug: String, person: String, account: Option<String>) -> Element {
    if !person.is_empty() && !wid_ok(&person) {
        return rsx! {
            div { class: "proj-root",
                section { class: "proj-card", aria_label: "Projects worker link unavailable",
                    h2 { class: "proj-h2", "Worker link unavailable" }
                    p { class: "proj-muted", "This worker link carries an invalid person selection. Enter a valid person id to open workers." }
                }
            }
        };
    }
    if account.is_some() {
        return rsx! {
            div { class: "proj-root",
                section { class: "proj-card", aria_label: "Projects worker link unavailable",
                    h2 { class: "proj-h2", "Worker link unavailable" }
                    p { class: "proj-muted", "This worker link carries an account selection that the current worker screen cannot apply yet. Select the account and person in the worker screen." }
                }
            }
        };
    }
    ProjectWorkers(port.0, slug, person)
}

fn role_row_key(company: &str, option: &RoleOption) -> String {
    format!(
        "{company}\u{1f}{}\u{1f}{}\u{1f}{}",
        option.id, option.version, option.href
    )
}

#[component]
fn RoleChoiceView(port: RoleWrap, company: String, next: String, changed: bool) -> Element {
    let first = port.0.clone();
    let confirm_port = port.0.clone();
    let confirm_company = company.clone();
    let confirm_next = next.clone();
    let mut epoch = use_signal(|| 0u64);
    let mut pick = use_signal(|| None::<RoleOption>);
    let mut revision = use_signal(|| 0i64);
    let mut failure = use_signal(String::new);
    let mut done = use_signal(|| None::<String>);
    let list = use_resource(move || {
        let p = first.clone();
        let _seen = epoch.read();
        async move { p.list() }
    });
    let got = list.read().clone();
    let company_key = company.clone();
    use_effect(move || {
        if let Some(Ok(list)) = &*list.read() {
            let held_pick = pick.read().clone();
            if held_pick.is_some() && !pick_still_valid(list, &company_key, held_pick.as_ref()) {
                pick.set(None);
            }
        }
    });
    let shown_options = match &got {
        Some(Ok(list)) => visible_options(list, &company),
        _ => Vec::new(),
    };
    let revoked = match &got {
        Some(Ok(list)) => roles_revoked(list, &company),
        _ => false,
    };
    let stamp = match &got {
        Some(Ok(list)) => list.revision,
        _ => 0,
    };
    let selected = pick.read().clone();
    let pick_valid = match &got {
        Some(Ok(list)) => pick_still_valid(list, &company, selected.as_ref()),
        _ => false,
    };
    rsx! {
        div { class: "proj-root",
            section { class: "proj-card", aria_label: "Choose a work role",
                h2 { class: "proj-h2", "Choose a work role" }
                p { class: "proj-muted", "Choose the role to use in this workspace." }
                if changed || revoked {
                    p { class: "proj-muted", role: "alert", "{CHANGED}" }
                }
                if !failure.read().is_empty() {
                    p { class: "proj-muted", role: "alert", "{failure.read().clone()}" }
                }
                match got {
                    None => rsx! { p { class: "proj-muted", "Loading…" } },
                    Some(Err(error)) => rsx! {
                        p { class: "proj-muted", role: "alert", "{error}" }
                        button {
                            class: "proj-btn proj-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                let next_epoch = epoch.read().wrapping_add(1);
                                epoch.set(next_epoch);
                            },
                            "Check again"
                        }
                    },
                    Some(Ok(_)) if shown_options.is_empty() => rsx! {
                        p { class: "proj-muted", role: "alert", "{NO_ROLE}" }
                    },
                    Some(Ok(_)) => rsx! {
                        for option in shown_options.clone() {
                            div { key: "{role_row_key(&company, &option)}", class: "proj-form",
                                strong { "{option.label}" }
                                button {
                                    class: "proj-btn proj-btn-ghost",
                                    type: "button",
                                    aria_label: "Choose {option.label}",
                                    onclick: move |_| {
                                        revision.set(stamp);
                                        pick.set(Some(option.clone()));
                                        failure.set(String::new());
                                        done.set(None);
                                    },
                                    "Choose"
                                }
                            }
                        }
                    },
                }
                if let Some(option) = &selected {
                    strong { "{option.label}" }
                    if let Some(path) = done.read().clone() {
                        a { class: "proj-btn", href: "{path}", "Open workspace" }
                    } else {
                        button {
                            class: "proj-btn",
                            type: "button",
                            onclick: move |_| {
                                let picked = match pick.read().clone() {
                                    Some(picked) => picked,
                                    None => return,
                                };
                                if !pick_valid {
                                    failure.set(CHANGED.to_owned());
                                    let next_epoch = epoch.read().wrapping_add(1);
                                    epoch.set(next_epoch);
                                    pick.set(None);
                                    return;
                                }
                                failure.set(String::new());
                                match confirm_port.select(&picked.id, picked.version, *revision.read()) {
                                    Ok(_) => {
                                        let path = launch_path(&confirm_company, &confirm_next);
                                        go(&path);
                                        done.set(Some(path));
                                    }
                                    Err(RoleError::Conflict(_)) => {
                                        failure.set(CHANGED.to_owned());
                                        let next_epoch = epoch.read().wrapping_add(1);
                                        epoch.set(next_epoch);
                                        pick.set(None);
                                    }
                                    Err(_) => failure.set(FAIL.to_owned()),
                                }
                            },
                            "Use this role"
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn ProjectsStandalone() -> Element {
    let route_tick = crate::select::use_route_tick();
    let stand = crate::select::stand("PROJECTS");
    let fallback = crate::select::context("PROJECTS");
    let (held_context, held_user, denied) = crate::select::use_bound_context(&stand);
    let held_context = crate::select::resolve_context(held_context, fallback, denied)
        .ok()
        .flatten();
    let opened = gate(held_context);
    let scoped = match &opened {
        Gate::Open(context) => Some(port_scope(
            &stand.base,
            &stand.slug,
            &stand.headers,
            context,
            held_user.as_deref(),
        )),
        Gate::SignInRequired => None,
    };
    let mut memo = use_signal({
        let scoped = scoped.clone();
        move || (scoped, None::<Arc<dyn ProjectsPort>>, None::<Arc<dyn RolePort>>)
    });
    let Gate::Open(context) = opened else {
        return rsx! {
            div { class: "proj-root",
                section { class: "proj-card", aria_label: "Projects sign in required",
                    h2 { class: "proj-h2", "Sign in required" }
                    p { class: "proj-muted", "Sign in and choose a company workspace to open Projects." }
                }
            }
        };
    };
    let scope = scoped.expect("open gate carries a port scope");
    let current = memo.read().clone();
    if current.0.as_ref() != Some(&scope) || current.1.is_none() || current.2.is_none() {
        let mut http = HttpProjectsPort::new(
            scope.base.clone(),
            scope.slug.clone(),
            scope.headers.clone(),
            erpx_ui::live_transport(),
        )
        .with_context(scope.context.clone());
        if let Some(user_id) = &scope.user {
            http = http.with_context_user(user_id.clone());
        }
        let built: Arc<dyn ProjectsPort> = Arc::new(http);
        let role_built: Arc<dyn RolePort> = Arc::new(HttpRolePort::new(
            scope.base.clone(),
            scope.slug.clone(),
            scope.headers.clone(),
            scope.context.company().to_owned(),
            erpx_ui::live_transport(),
        ));
        memo.set((Some(scope.clone()), Some(built), Some(role_built)));
    }
    let port = memo.read().clone().1.expect("memoized projects port");
    let role_port = memo.read().clone().2.expect("memoized role port");
    let live_role = Some(context);
    let entry = entry_for(&stand.slug, raw_route(&stand.slug));
    let slug = stand.slug;
    let role_now = match &entry {
        Entry::Link(Link::RoleChoice(role)) => Some(role.clone()),
        _ => None,
    };
    let linked = sync_target(&entry);
    let mut screen = use_signal(|| linked.screen);
    let mut text = use_signal(|| linked.id.clone().unwrap_or_default());
    let mut picked = use_signal(|| linked.id.clone());
    let mut sel = use_signal(|| linked.workers.clone());
    let mut due = use_signal(|| linked.due.clone());
    let mut section = use_signal(|| linked.section);
    let mut seen_role = use_signal(|| live_role.clone());
    let mut seen_entry = use_signal(|| Some(entry.clone()));
    let _seen_route = route_tick;
    let active = *screen.read();
    let previous_role = seen_role.read().clone();
    let open = keep_picked(
        previous_role.as_ref(),
        live_role.as_ref(),
        picked.read().clone(),
    );
    let worker_sel = sel.read().clone();
    let task_due = due.read().clone();
    let record_section = *section.read();
    let person_now = open.clone().unwrap_or_default();
    let worker_account_text = worker_sel.account.clone().unwrap_or_default();
    let task_due_text = task_due.clone().unwrap_or_default();
    let effect_role = live_role.clone();
    use_effect(move || {
        if !same_role(seen_role.read().as_ref(), effect_role.as_ref()) {
            seen_role.set(effect_role.clone());
            picked.set(None);
            text.set(String::new());
            sel.set(Wsel::default());
            due.set(None);
            section.set("overview");
        }
    });
    let effect_entry = entry.clone();
    use_effect(move || {
        let seen = seen_entry.read().clone();
        if let Some(target) = route_sync(&seen, &effect_entry) {
            seen_entry.set(Some(effect_entry.clone()));
            screen.set(target.screen);
            text.set(target.id.clone().unwrap_or_default());
            picked.set(target.id.clone());
            sel.set(target.workers.clone());
            due.set(target.due.clone());
            section.set(target.section);
        }
    });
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
            { lookup("Project record", "Open project", "Project ID", text, picked, sel, due, section) }
            if let Some(id) = &open {
                div { key: "proj-record-{id}-{record_section}",
                    RecordView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: record_section }
                }
            }
        },
        Screen::Milestones => rsx! {
            { lookup("Milestones", "Open milestones", "Project ID", text, picked, sel, due, section) }
            if let Some(id) = &open {
                div { key: "proj-milestones-{id}",
                    MilestonesView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Members => rsx! {
            { lookup("Members", "Open members", "Project ID", text, picked, sel, due, section) }
            if let Some(id) = &open {
                div { key: "proj-members-{id}",
                    MembersView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Wbs => rsx! {
            { lookup("Work breakdown", "Open work breakdown", "Project ID", text, picked, sel, due, section) }
            if let Some(id) = &open {
                div { key: "proj-wbs-{id}",
                    WbsView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Actuals => rsx! {
            { lookup("Actuals", "Open actuals", "Project ID", text, picked, sel, due, section) }
            if let Some(id) = &open {
                div { key: "proj-actuals-{id}",
                    ActualsView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Graph => rsx! {
            { lookup("Project graph", "Open project graph", "Project ID", text, picked, sel, due, section) }
            if let Some(id) = &open {
                div { key: "proj-graph-{id}",
                    GraphView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Handoffs => rsx! {
            { lookup("Handoffs", "Open handoffs", "Project ID", text, picked, sel, due, section) }
            if let Some(id) = &open {
                div { key: "proj-handoffs-{id}",
                    HandoffsView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Structure => rsx! {
            { lookup("Structure", "Open structure", "Project ID", text, picked, sel, due, section) }
            if let Some(id) = &open {
                div { key: "proj-structure-{id}",
                    StructureView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Attachments => rsx! {
            { lookup("Attachments", "Open attachments", "Project ID", text, picked, sel, due, section) }
            if let Some(id) = &open {
                div { key: "proj-attachments-{id}",
                    AttachmentsView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Tasks => rsx! {
            { lookup("Tasks", "Open tasks", "Project ID", text, picked, sel, due, section) }
            if let Some(id) = &open {
                div { key: "proj-tasks-{id}",
                    TasksView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::TaskNew => rsx! {
            { lookup("New task", "Open new task", "Project ID", text, picked, sel, due, section) }
            if let Some(id) = &open {
                div { key: "proj-task-new-{id}-{task_due_text}",
                    TaskNewView { port: view.clone(), slug: slug.clone(), id: id.clone(), due: task_due.clone() }
                }
            }
        },
        Screen::Workers => rsx! {
            { lookup("Workers", "Open worker", "Person ID", text, picked, sel, due, section) }
            div { key: "proj-workers-{person_now}-{worker_account_text}",
                WorkersView { port: view.clone(), slug: slug.clone(), person: person_now.clone(), account: worker_sel.account.clone() }
            }
        },
        Screen::RoleChoice => rsx! {
            match &role_now {
                Some(role) if role.company == scope.context.company() => rsx! {
                    div { key: "{active.key()}",
                        RoleChoiceView { port: RoleWrap(role_port.clone()), company: role.company.clone(), next: role.next.clone(), changed: role.changed }
                    }
                },
                _ => rsx! {
                    div { key: "{active.key()}",
                        section { class: "proj-card", aria_label: "Projects work role link unavailable",
                            h2 { class: "proj-h2", "Work role link unavailable" }
                            p { class: "proj-muted", "This work role link is unavailable for the signed-in workspace. Return to Apps to choose a workspace." }
                        }
                    }
                },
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
    use super::{
        Entry, Gate, Link, RoleEntry, Screen, Target, Wsel, clean_id, clean_wid, entry_for, gate,
        id_ok, keep_picked, port_scope, role_row_key, route_sync, same_role, section_of,
        sync_target, wid_ok,
    };

    fn target(screen: Screen, id: Option<&str>) -> Target {
        Target {
            screen,
            id: id.map(str::to_owned),
            workers: Wsel::default(),
            due: None,
            section: "overview",
        }
    }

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
        assert!(id_ok(&"x".repeat(180)));
        assert!(!id_ok(""));
        assert!(!id_ok("   "));
        assert!(!id_ok("project\n1"));
        assert!(!id_ok("project 1"));
        assert!(!id_ok("project/1"));
        assert!(!id_ok("project\\1"));
        assert!(!id_ok(&"x".repeat(181)));
        assert_eq!(clean_id("  project-1  ").as_deref(), Some("project-1"));
        assert_eq!(clean_id(""), None);
        assert_eq!(clean_id("   "), None);
        assert_eq!(clean_id("project 1"), None);
        assert_eq!(clean_id(&"x".repeat(150)).as_deref(), Some("x".repeat(150).as_str()));
        assert_eq!(clean_id(&"x".repeat(181)), None);
        assert!(wid_ok("person-1_2.3:4"));
        assert!(wid_ok(&"x".repeat(180)));
        assert!(!wid_ok(""));
        assert!(!wid_ok("café"));
        assert!(!wid_ok("person@1"));
        assert!(!wid_ok("person 1"));
        assert!(!wid_ok("person/1"));
        assert!(!wid_ok(&"x".repeat(181)));
        assert!(!wid_ok(&"é".repeat(91)));
        assert!(id_ok("café"));
        assert_eq!(clean_wid("  person-1  ").as_deref(), Some("person-1"));
        assert_eq!(clean_wid("café"), None);
        assert_eq!(clean_wid(&"é".repeat(91)), None);
    }

    #[test]
    fn entry_links_open_typed_records_in_the_matching_workspace() {
        assert_eq!(entry_for("acme", None), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/projects/acme/record/p1".to_owned())),
            Entry::Link(Link::Record("p1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/projects/acme/record/{}", "x".repeat(150)))
            ),
            Entry::Link(Link::Record("x".repeat(150)))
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
            entry_for(
                "acme",
                Some("/projects/acme/record/p1?tab=details".to_owned())
            ),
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
            Entry::Link(Link::Section("p1".to_owned(), "structure"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/projects/p1/handoff".to_owned())
            ),
            Entry::Link(Link::Section("p1".to_owned(), "handoff"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/projects/p1/documents".to_owned())
            ),
            Entry::Link(Link::Section("p1".to_owned(), "documents"))
        );
        assert_eq!(
            entry_for("acme", Some("/projects/acme/tasks/p1".to_owned())),
            Entry::Link(Link::Tasks("p1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/projects/acme/workers/person-1".to_owned())),
            Entry::Link(Link::Workers(Wsel {
                account: None,
                person: Some("person-1".to_owned())
            }))
        );
        assert_eq!(
            entry_for("acme", Some("/projects/acme/workers".to_owned())),
            Entry::Link(Link::Workers(Wsel::default()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/projects/p1/tasks".to_owned())
            ),
            Entry::Link(Link::Section("p1".to_owned(), "tasks"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/projects/p1/tasks/new".to_owned())
            ),
            Entry::Link(Link::TaskNew("p1".to_owned(), None))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/projects/settings".to_owned())
            ),
            Entry::Link(Link::Workers(Wsel::default()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/projects/settings/workers".to_owned())
            ),
            Entry::Link(Link::Workers(Wsel::default()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/projects-routines/projects/settings/workers/person-1"
                        .to_owned()
                )
            ),
            Entry::Link(Link::Workers(Wsel {
                account: None,
                person: Some("person-1".to_owned())
            }))
        );
        assert_eq!(entry_for("acme", Some("/".to_owned())), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/projects/acme".to_owned())),
            Entry::List
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines".to_owned())
            ),
            Entry::List
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/projects".to_owned())
            ),
            Entry::List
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
                Some(format!("/projects/acme/record/{}", "x".repeat(181)))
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
                Some(
                    "/holdings/acme/projects-routines/projects/settings/workers/has space"
                        .to_owned()
                )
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
            entry_for("acme", Some("/projects/acme/workers/caf%C3%A9".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/projects-routines/projects/settings/workers/caf%C3%A9"
                        .to_owned()
                )
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/projects/acme/workers/person-1_2.3:4".to_owned())
            ),
            Entry::Link(Link::Workers(Wsel {
                account: None,
                person: Some("person-1_2.3:4".to_owned())
            }))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/projects-routines/projects/settings/workers/person-1_2.3:4"
                        .to_owned()
                )
            ),
            Entry::Link(Link::Workers(Wsel {
                account: None,
                person: Some("person-1_2.3:4".to_owned())
            }))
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
    fn escaped_record_deep_link_decodes_to_the_typed_project_id() {
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/projects/caf%C3%A9".to_owned())
            ),
            Entry::Link(Link::Record("café".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/projects/caf%C3%A9/wbs".to_owned())
            ),
            Entry::Link(Link::Wbs("café".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/projects/acme/record/caf%C3%A9".to_owned())
            ),
            Entry::Link(Link::Record("café".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/%61cme/projects-routines/projects/p1".to_owned())
            ),
            Entry::Link(Link::Record("p1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/projects/a%2Fb".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/projects/a%20b".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/projects/%zz".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/other/projects-routines/projects/caf%C3%A9".to_owned())
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn second_window_routes_resolve_only_in_their_own_workspace() {
        assert_eq!(
            entry_for("northstar", Some("/projects/northstar/record/p9".to_owned())),
            Entry::Link(Link::Record("p9".to_owned()))
        );
        assert_eq!(
            entry_for(
                "northstar",
                Some("/holdings/northstar/projects-routines/projects/p9/wbs".to_owned())
            ),
            Entry::Link(Link::Wbs("p9".to_owned()))
        );
        assert_eq!(
            entry_for(
                "northstar",
                Some(
                    "/holdings/northstar/projects-routines/projects/settings/workers/person-9"
                        .to_owned()
                )
            ),
            Entry::Link(Link::Workers(Wsel {
                account: None,
                person: Some("person-9".to_owned())
            }))
        );
        assert_eq!(entry_for("northstar", None), Entry::Nav);
        assert_eq!(
            entry_for("northstar", Some("/projects/acme/record/p1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/projects/northstar/record/p9".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "northstar",
                Some("/holdings/acme/projects-routines/projects/p1".to_owned())
            ),
            Entry::Unavailable
        );
        let acme = erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        let northstar =
            erpx_client::Context::new("co-northstar", "as-7", 4, 2, None, None).expect("context");
        assert!(!same_role(Some(&acme), Some(&northstar)));
        assert_eq!(
            keep_picked(Some(&acme), Some(&northstar), Some("p1".to_owned())),
            None
        );
    }

    #[test]
    fn holding_task_new_and_workers_query_selection_match_legacy() {
        let base = "/holdings/acme/projects-routines/projects";
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("{base}/p1/tasks/new?dueDate=2026-01-15"))
            ),
            Entry::Link(Link::TaskNew(
                "p1".to_owned(),
                Some("2026-01-15".to_owned())
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("{base}/p1/tasks/new?dueDate=a&dueDate=b"))
            ),
            Entry::Link(Link::TaskNew("p1".to_owned(), None))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("{base}/p1/tasks/new?dueDate=has%20space"))
            ),
            Entry::Link(Link::TaskNew("p1".to_owned(), None))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("{base}/p1/tasks/new?other=x#?dueDate=2026-01-15"))
            ),
            Entry::Link(Link::TaskNew("p1".to_owned(), None))
        );
        assert_eq!(
            route_sync(
                &Some(Entry::Link(Link::Tasks("p1".to_owned()))),
                &Entry::Link(Link::TaskNew("p1".to_owned(), None))
            ),
            Some(target(Screen::TaskNew, Some("p1")))
        );
        assert_eq!(
            route_sync(
                &Some(Entry::Link(Link::Tasks("p1".to_owned()))),
                &Entry::Link(Link::TaskNew(
                    "p1".to_owned(),
                    Some("2026-01-15".to_owned())
                ))
            ),
            Some(Target {
                screen: Screen::TaskNew,
                id: Some("p1".to_owned()),
                workers: Wsel::default(),
                due: Some("2026-01-15".to_owned()),
                section: "overview",
            })
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("{base}/settings/workers?personId=person-1"))
            ),
            Entry::Link(Link::Workers(Wsel {
                account: None,
                person: Some("person-1".to_owned())
            }))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("{base}/settings/workers?accountId=acct-1"))
            ),
            Entry::Link(Link::Workers(Wsel {
                account: Some("acct-1".to_owned()),
                person: None
            }))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "{base}/settings/workers?accountId=acct-1&personId=caf%C3%A9"
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("{base}/settings/workers?accountId=caf%C3%A9"))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("{base}/settings/workers?personId=person-1_2.3:4"))
            ),
            Entry::Link(Link::Workers(Wsel {
                account: None,
                person: Some("person-1_2.3:4".to_owned())
            }))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "{base}/settings/workers?personId={}",
                    "é".repeat(91)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "{base}/settings/workers?personId={}",
                    "x".repeat(180)
                ))
            ),
            Entry::Link(Link::Workers(Wsel {
                account: None,
                person: Some("x".repeat(180))
            }))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "{base}/settings/workers?personId={}",
                    "x".repeat(181)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("{base}/settings?personId=person-1"))
            ),
            Entry::Link(Link::Workers(Wsel {
                account: None,
                person: Some("person-1".to_owned())
            }))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "{base}/settings/workers/person-1?accountId=acct-1"
                ))
            ),
            Entry::Link(Link::Workers(Wsel {
                account: None,
                person: Some("person-1".to_owned())
            }))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("{base}/settings/workers?userId=u-1&actorId=u-2"))
            ),
            Entry::Link(Link::Workers(Wsel::default()))
        );
        for raw in [
            format!("{base}/settings/workers?accountId=acct-1&accountId=acct-2"),
            format!("{base}/settings/workers?accountId="),
            format!("{base}/settings/workers?personId=has%20space"),
            format!("{base}/settings/workers?personId=a+b"),
            format!("{base}/settings/workers?personId=%zz"),
            format!("{base}/settings?accountId"),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw)),
                Entry::Unavailable,
                "malformed workers selection must fail closed"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/other/projects-routines/projects/settings/workers?personId=person-1"
                        .to_owned()
                )
            ),
            Entry::Unavailable
        );
        assert_eq!(
            route_sync(
                &Some(Entry::Link(Link::Workers(Wsel::default()))),
                &Entry::Link(Link::Workers(Wsel {
                    account: Some("acct-1".to_owned()),
                    person: None
                }))
            ),
            Some(Target {
                screen: Screen::Workers,
                id: None,
                workers: Wsel {
                    account: Some("acct-1".to_owned()),
                    person: None,
                },
                due: None,
                section: "overview",
            })
        );
        assert_eq!(
            sync_target(&Entry::Link(Link::Workers(Wsel {
                account: Some("acct-1".to_owned()),
                person: Some("person-1".to_owned()),
            }))),
            Target {
                screen: Screen::Workers,
                id: Some("person-1".to_owned()),
                workers: Wsel {
                    account: Some("acct-1".to_owned()),
                    person: Some("person-1".to_owned()),
                },
                due: None,
                section: "overview",
            }
        );
    }

    #[test]
    fn task_new_route_threads_creation_surface_and_denies_foreign_project() {
        let base = "/holdings/acme/projects-routines/projects";
        assert_eq!(
            entry_for("acme", Some(format!("{base}/p1/tasks/new"))),
            Entry::Link(Link::TaskNew("p1".to_owned(), None))
        );
        assert_eq!(
            sync_target(&Entry::Link(Link::TaskNew("p1".to_owned(), None))),
            target(Screen::TaskNew, Some("p1"))
        );
        assert_eq!(
            route_sync(
                &Some(Entry::Link(Link::Tasks("p1".to_owned()))),
                &Entry::Link(Link::TaskNew(
                    "p1".to_owned(),
                    Some("2026-01-15".to_owned())
                ))
            ),
            Some(Target {
                screen: Screen::TaskNew,
                id: Some("p1".to_owned()),
                workers: Wsel::default(),
                due: Some("2026-01-15".to_owned()),
                section: "overview",
            })
        );
        assert_eq!(
            route_sync(
                &Some(Entry::Link(Link::TaskNew("p1".to_owned(), None))),
                &Entry::Link(Link::Tasks("p1".to_owned()))
            ),
            Some(target(Screen::Tasks, Some("p1")))
        );
        assert_eq!(
            entry_for("acme", Some(format!("{base}/p1/tasks"))),
            Entry::Link(Link::Section("p1".to_owned(), "tasks"))
        );
        assert_eq!(
            entry_for("acme", Some("/projects/acme/tasks/p1".to_owned())),
            Entry::Link(Link::Tasks("p1".to_owned()))
        );
        for raw in [
            "/holdings/other/projects-routines/projects/p1/tasks/new".to_owned(),
            "/holdings/other/projects-routines/projects/p1/tasks/new?dueDate=2026-01-15"
                .to_owned(),
            "/holdings/%6fther/projects-routines/projects/p1/tasks/new".to_owned(),
            format!("{base}/p1/tasks/new/extra"),
            format!("{base}/p1/tasks/new?recordSection=tasks"),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "foreign or malformed new-task link must fail closed: {raw}"
            );
        }
        assert!(!Screen::all().contains(&Screen::TaskNew));
        assert_eq!(Screen::TaskNew.key(), "proj-task-new");
        assert_eq!(Screen::TaskNew.label(), "New task");
        assert!(
            !Screen::all()
                .iter()
                .any(|tab| tab.key() == Screen::TaskNew.key()
                    || tab.label() == Screen::TaskNew.label())
        );
        let source = include_str!("projects.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("ProjectTaskNew(port.0, slug, id, due)"));
        assert!(!production.contains("New task link unavailable"));
        let start = source.find("pub fn ProjectsStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert!(mount.contains("Screen::TaskNew =>"));
        assert!(mount.contains("TaskNewView"));
    }

    #[test]
    fn record_section_routes_canonical_aliases_and_fails_closed() {
        let base = "/holdings/acme/projects-routines/projects/p1";
        assert_eq!(section_of("overview"), Some("overview"));
        assert_eq!(section_of("record"), Some("overview"));
        assert_eq!(section_of("handoffs"), Some("handoff"));
        assert_eq!(section_of("attachments"), Some("documents"));
        assert_eq!(section_of("bogus"), None);
        assert_eq!(section_of("milestones"), None);
        assert_eq!(
            entry_for("acme", Some(format!("{base}/record"))),
            Entry::Link(Link::Record("p1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some(format!("{base}/handoffs"))),
            Entry::Link(Link::Section("p1".to_owned(), "handoff"))
        );
        assert_eq!(
            entry_for("acme", Some(format!("{base}/attachments"))),
            Entry::Link(Link::Section("p1".to_owned(), "documents"))
        );
        assert_eq!(
            entry_for("acme", Some(format!("{base}/actuals"))),
            Entry::Link(Link::Section("p1".to_owned(), "actuals"))
        );
        assert_eq!(
            entry_for("acme", Some(format!("{base}/hand%6fffs"))),
            Entry::Link(Link::Section("p1".to_owned(), "handoff"))
        );
        assert_eq!(
            entry_for("acme", Some(format!("{base}/milestones"))),
            Entry::Link(Link::Milestones("p1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some(format!("{base}?recordSection=handoffs"))),
            Entry::Link(Link::Section("p1".to_owned(), "handoff"))
        );
        assert_eq!(
            entry_for("acme", Some(format!("{base}?recordSection=overview"))),
            Entry::Link(Link::Record("p1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some(format!("{base}/tasks?recordSection=tasks"))),
            Entry::Link(Link::Section("p1".to_owned(), "tasks"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/projects/acme/record/p1?recordSection=documents".to_owned())
            ),
            Entry::Link(Link::Section("p1".to_owned(), "documents"))
        );
        for raw in [
            format!("{base}/bogus"),
            format!("{base}/Overview"),
            format!("{base}/tasks/"),
            format!("{base}?recordSection=bogus"),
            format!("{base}?recordSection="),
            format!("{base}?recordSection=%zz"),
            format!("{base}?recordSection=tasks&recordSection=tasks"),
            format!("{base}/tasks?recordSection=structure"),
            format!("{base}/tasks?recordSection=handoffs"),
            format!("{base}/milestones?recordSection=tasks"),
            format!("{base}/tasks/new?recordSection=tasks"),
            "/projects/acme/record/p1?recordSection=bogus".to_owned(),
            "/projects/acme/record/p1?recordSection=tasks&recordSection=tasks".to_owned(),
            "/projects/acme/milestones/p1?recordSection=tasks".to_owned(),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "bad record section must fail closed: {raw}"
            );
        }
        assert_eq!(
            sync_target(&Entry::Link(Link::Section("p1".to_owned(), "tasks"))),
            Target {
                screen: Screen::Record,
                id: Some("p1".to_owned()),
                workers: Wsel::default(),
                due: None,
                section: "tasks",
            }
        );
        assert_eq!(
            route_sync(
                &Some(Entry::Link(Link::Record("p1".to_owned()))),
                &Entry::Link(Link::Section("p1".to_owned(), "handoff"))
            ),
            Some(Target {
                screen: Screen::Record,
                id: Some("p1".to_owned()),
                workers: Wsel::default(),
                due: None,
                section: "handoff",
            })
        );
        let source = include_str!("projects.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("ProjectRecordSection(port.0, slug, id, section.to_owned())"));
        assert!(!production.contains("ProjectRecord(port.0, slug, id)"));
        assert!(production.contains("let Some(section) = section_of(section) else"));
    }

    #[test]
    fn route_change_resyncs_screen_and_pick() {
        let first = Entry::Link(Link::Record("p1".to_owned()));
        let second = Entry::Link(Link::Record("p2".to_owned()));
        let tasks = Entry::Link(Link::Tasks("p2".to_owned()));
        assert_eq!(
            route_sync(&None, &first),
            Some(target(Screen::Record, Some("p1")))
        );
        assert_eq!(
            route_sync(&Some(first.clone()), &second),
            Some(target(Screen::Record, Some("p2")))
        );
        assert_eq!(
            route_sync(&Some(second.clone()), &Entry::Nav),
            Some(target(Screen::Home, None))
        );
        assert_eq!(
            route_sync(&Some(second.clone()), &Entry::List),
            Some(target(Screen::Projects, None))
        );
        assert_eq!(route_sync(&Some(Entry::List), &Entry::List), None);
        assert_eq!(
            route_sync(&Some(second.clone()), &tasks),
            Some(target(Screen::Tasks, Some("p2")))
        );
        assert_eq!(
            route_sync(&Some(first.clone()), &Entry::Unavailable),
            Some(target(Screen::Home, None))
        );
        assert_eq!(route_sync(&Some(first.clone()), &first), None);
        assert_eq!(route_sync(&Some(Entry::Nav), &Entry::Nav), None);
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
    fn denied_or_changed_context_fails_closed_instead_of_opening() {
        let live = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("acme-br".to_owned()),
            Some("dept-1".to_owned()),
        )
        .expect("live");
        let fallback = live.clone();
        for held in [Some(live.clone()), None] {
            let resolved =
                crate::select::resolve_context(held, Some(fallback.clone()), true)
                    .ok()
                    .flatten();
            assert_eq!(gate(resolved), Gate::SignInRequired);
        }
        for changed in [
            erpx_client::Context::new(
                "co-other",
                "as-7",
                4,
                2,
                Some("acme-br".to_owned()),
                Some("dept-1".to_owned()),
            ),
            erpx_client::Context::new(
                "co-acme",
                "as-9",
                4,
                2,
                Some("acme-br".to_owned()),
                Some("dept-1".to_owned()),
            ),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                5,
                2,
                Some("acme-br".to_owned()),
                Some("dept-1".to_owned()),
            ),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                3,
                Some("acme-br".to_owned()),
                Some("dept-1".to_owned()),
            ),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("other-br".to_owned()),
                Some("dept-1".to_owned()),
            ),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("acme-br".to_owned()),
                Some("dept-2".to_owned()),
            ),
        ] {
            let changed = changed.expect("changed");
            let resolved =
                crate::select::resolve_context(Some(changed), Some(fallback.clone()), false)
                    .ok()
                    .flatten();
            assert_eq!(gate(resolved), Gate::SignInRequired);
        }
        let Gate::Open(open) = gate(
            crate::select::resolve_context(Some(live.clone()), Some(fallback.clone()), false)
                .ok()
                .flatten(),
        ) else {
            panic!("agreeing bound and fallback context must open the gate");
        };
        assert_eq!(open.company(), "co-acme");
        assert_eq!(open.assignment(), "as-7");
        assert_eq!(open.revision(), 4);
        assert_eq!(open.assignment_version(), 2);
        assert_eq!(open.branch(), Some("acme-br"));
        assert_eq!(open.department(), Some("dept-1"));
        let Gate::Open(override_open) = gate(
            crate::select::resolve_context(None, Some(fallback), false)
                .ok()
                .flatten(),
        ) else {
            panic!("admitted fallback company override must open the gate");
        };
        assert_eq!(override_open, live);
    }

    #[test]
    fn selection_is_invalidated_when_live_role_stamps_change() {
        let held = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("acme-br".to_owned()),
            None,
        )
        .expect("context");
        assert!(same_role(Some(&held), Some(&held)));
        assert_eq!(
            keep_picked(Some(&held), Some(&held), Some("p1".to_owned())),
            Some("p1".to_owned())
        );
        for changed in [
            erpx_client::Context::new("co-other", "as-7", 4, 2, Some("acme-br".to_owned()), None),
            erpx_client::Context::new("co-acme", "as-9", 4, 2, Some("acme-br".to_owned()), None),
            erpx_client::Context::new("co-acme", "as-7", 5, 2, Some("acme-br".to_owned()), None),
            erpx_client::Context::new("co-acme", "as-7", 4, 3, Some("acme-br".to_owned()), None),
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("other-br".to_owned()),
                None,
            ),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("acme-br".to_owned()),
                Some("dept-1".to_owned()),
            ),
        ] {
            let changed = changed.expect("context");
            assert!(!same_role(Some(&held), Some(&changed)));
            assert_eq!(
                keep_picked(Some(&held), Some(&changed), Some("p1".to_owned())),
                None
            );
        }
        assert!(!same_role(None, Some(&held)));
        assert!(!same_role(Some(&held), None));
        assert!(same_role(None, None));
        assert_eq!(keep_picked(None, Some(&held), Some("p1".to_owned())), None);
        let source = include_str!("projects.rs");
        let start = source.find("pub fn ProjectsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("keep_picked("));
        assert!(mount.contains("seen_role.set(effect_role.clone())"));
        assert!(mount.contains("picked.set(None)"));
        assert!(mount.contains("text.set(String::new())"));
    }

    #[test]
    fn standalone_mount_bootstraps_and_gates_before_any_projects_fetch() {
        let source = include_str!("projects.rs");
        let start = source.find("pub fn ProjectsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount
            .find("crate::select::use_bound_context(&stand)")
            .expect("bootstrap");
        assert!(
            !mount.contains("crate::select::live_context"),
            "mount-only live snapshot must not return"
        );
        assert!(!source[..start].contains("fn live_context"));
        assert!(!source[..start].contains("fn company_selector"));
        assert!(mount.contains(
            "let (held_context, held_user, denied) = crate::select::use_bound_context(&stand);"
        ));
        assert_eq!(
            mount.matches("crate::select::use_bound_context(&stand)").count(),
            1
        );
        assert!(
            !mount.contains(".or(fallback)"),
            "denied or contested context must not fall back insecurely"
        );
        let fallback_at = mount
            .find("crate::select::context(\"PROJECTS\")")
            .expect("fallback");
        let resolve_at = mount
            .find("crate::select::resolve_context(held_context, fallback, denied)")
            .expect("resolve");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpProjectsPort::new").expect("port");
        let view = mount.find("HomeView").expect("view");
        assert!(fallback_at < boot && boot < resolve_at);
        assert!(boot < resolve_at && resolve_at < gate_at && gate_at < port && port < view);
        assert!(mount.contains(".with_context(scope.context.clone())"));
        assert!(mount.contains(".with_context_user(user_id.clone())"));
        assert_eq!(mount.matches("let mut memo = use_signal").count(), 1);
        assert!(mount.contains("held_user.as_deref()"));
        assert!(mount.contains("current.0.as_ref() != Some(&scope)"));
        assert_eq!(mount.matches("HttpProjectsPort::new").count(), 1);
        assert!(mount.contains("memoized projects port"));
        assert!(mount.contains("Sign in required"));
        assert!(mount.contains("TasksView"));
        assert!(mount.contains("WorkersView"));
        assert!(mount.contains("Person ID"));
    }

    #[test]
    fn shared_route_tick_hook_replaces_local_popstate_watch_before_gate() {
        let source = include_str!("projects.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(!production.contains("watch_popstate"));
        assert!(!production.contains("add_event_listener_with_callback"));
        let start = source.find("pub fn ProjectsStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let hook_at = mount
            .find("crate::select::use_route_tick()")
            .expect("shared route tick hook");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        assert!(hook_at < gate_at && gate_at < entry_at);
        assert_eq!(mount.matches("crate::select::use_route_tick()").count(), 1);
        assert!(mount.contains("let _seen_route = route_tick;"));
        assert!(!mount.contains("route_tick.read()"));
        assert!(!mount.contains("watched"));
        let first = Entry::Link(Link::Record("p1".to_owned()));
        assert_eq!(route_sync(&Some(first.clone()), &first), None);
        let moved = Entry::Link(Link::Tasks("p1".to_owned()));
        assert_eq!(
            route_sync(&Some(first), &moved),
            Some(target(Screen::Tasks, Some("p1")))
        );
    }

    #[test]
    fn choose_work_role_deep_link_validates_company_and_slug_before_reads() {
        let next = "%2Fholdings%2Facme%2Fprojects-routines%2Fprojects%2Fp1";
        let role = Entry::Link(Link::RoleChoice(RoleEntry {
            company: "co-acme".to_owned(),
            next: "/holdings/acme/projects-routines/projects/p1".to_owned(),
            changed: false,
        }));
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/choose-work-role?companyId=co-acme&next={next}"))
            ),
            role.clone()
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/choose-work-role?companyId=co-acme&next={next}&notice=access-changed"
                ))
            ),
            Entry::Link(Link::RoleChoice(RoleEntry {
                company: "co-acme".to_owned(),
                next: "/holdings/acme/projects-routines/projects/p1".to_owned(),
                changed: true,
            }))
        );
        assert_eq!(
            entry_for(
                "northstar",
                Some(
                    "/choose-work-role?companyId=co-northstar&next=%2Fholdings%2Fnorthstar%2Fhome"
                        .to_owned()
                )
            ),
            Entry::Link(Link::RoleChoice(RoleEntry {
                company: "co-northstar".to_owned(),
                next: "/holdings/northstar/home".to_owned(),
                changed: false,
            }))
        );
        for raw in [
            "/choose-work-role".to_owned(),
            "/choose-work-role?companyId=co-acme".to_owned(),
            "/choose-work-role?next=%2Fholdings%2Facme%2Fhome".to_owned(),
            format!("/choose-work-role?companyId=co-acme&next={next}&extra=1#frag"),
            format!("/choose-work-role/extra?companyId=co-acme&next={next}"),
            "/choose-work-role?companyId=co-acme&next=%2Fholdings%2Fother%2Fhome".to_owned(),
            "/choose-work-role?companyId=co%20acme&next=%2Fholdings%2Facme%2Fhome".to_owned(),
            "/choose-work-role?companyId=co-acme&next=%2Fchoose-work-role".to_owned(),
            "/holdings/other/choose-work-role?companyId=co-acme&next=%2Fholdings%2Fother%2Fhome"
                .to_owned(),
            format!("/holdings/acme/choose-work-role/extra?companyId=co-acme&next={next}"),
            "/holdings/acme/choose-work-role".to_owned(),
        ] {
            let expected = if raw.contains("extra=1") {
                role.clone()
            } else {
                Entry::Unavailable
            };
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                expected,
                "foreign or malformed work role link must fail closed: {raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/choose-work-role?companyId=co-northstar&next=%2Fholdings%2Fnorthstar%2Fhome"
                        .to_owned()
                )
            ),
            Entry::Unavailable
        );
        assert_eq!(
            sync_target(&role),
            target(Screen::RoleChoice, None)
        );
        assert_eq!(
            route_sync(
                &Some(Entry::Link(Link::Record("p1".to_owned()))),
                &role
            ),
            Some(target(Screen::RoleChoice, None))
        );
        assert!(!Screen::all().contains(&Screen::RoleChoice));
        assert_eq!(Screen::RoleChoice.key(), "proj-role-choice");
        assert_eq!(Screen::RoleChoice.label(), "Work role");
        let option = crate::role_choice::RoleOption {
            id: "as-1".to_owned(),
            version: 2,
            label: "Owner".to_owned(),
            href: "/holdings/acme/home".to_owned(),
        };
        assert_ne!(
            role_row_key("co-acme", &option),
            role_row_key("co-other", &option)
        );
        let source = include_str!("projects.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("role_query(&format!(\"?{query}\"))"));
        assert!(production.contains("next_slug.as_deref() != Some(slug)"));
        let start = source.find("pub fn ProjectsStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert!(mount.contains("role.company == scope.context.company()"));
        assert!(mount.contains("RoleChoiceView"));
        assert!(mount.contains("HttpRolePort::new"));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let role_at = mount.find("role.company == scope.context.company()").expect("role gate");
        assert!(gate_at < role_at);
    }

    #[test]
    fn port_scope_stable_until_actor_header_scope_or_slug_changes() {
        let ctx =
            |company: &str, assignment: &str, revision: u64, version: u64, branch: Option<&str>| {
                erpx_client::Context::new(
                    company,
                    assignment,
                    revision,
                    version,
                    branch.map(str::to_owned),
                    Some("ops".to_owned()),
                )
                .expect("context")
            };
        let context = ctx("co-acme", "as-7", 4, 2, Some("main"));
        let headers = vec![("host".to_owned(), "acme.erpx.localhost:3443".to_owned())];
        let first = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &context,
            Some("u-1"),
        );
        assert_eq!(
            first,
            port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &context,
                Some("u-1")
            )
        );
        assert_ne!(
            first,
            port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &context,
                Some("u-2")
            )
        );
        assert_ne!(
            first,
            port_scope("http://127.0.0.1:3100", "acme", &headers, &context, None)
        );
        let other_headers = vec![("host".to_owned(), "beacon.erpx.localhost:3443".to_owned())];
        assert_ne!(
            first,
            port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &other_headers,
                &context,
                Some("u-1")
            )
        );
        assert_ne!(
            first,
            port_scope("http://127.0.0.1:3100", "acme", &[], &context, Some("u-1"))
        );
        assert_ne!(
            first,
            port_scope(
                "https://api.example.test",
                "acme",
                &headers,
                &context,
                Some("u-1")
            )
        );
        assert_ne!(
            first,
            port_scope(
                "http://127.0.0.1:3100",
                "beacon",
                &headers,
                &context,
                Some("u-1")
            )
        );
        for changed in [
            ctx("co-other", "as-7", 4, 2, Some("main")),
            ctx("co-acme", "as-9", 4, 2, Some("main")),
            ctx("co-acme", "as-7", 5, 2, Some("main")),
            ctx("co-acme", "as-7", 4, 3, Some("main")),
            ctx("co-acme", "as-7", 4, 2, Some("east")),
            ctx("co-acme", "as-7", 4, 2, None),
        ] {
            assert_ne!(
                first,
                port_scope(
                    "http://127.0.0.1:3100",
                    "acme",
                    &headers,
                    &changed,
                    Some("u-1")
                )
            );
        }
        for changed in [
            context.clone().with_module("ops"),
            context.clone().with_destination("ops"),
            context.clone().with_proof("proof-b"),
        ] {
            assert_ne!(
                first,
                port_scope(
                    "http://127.0.0.1:3100",
                    "acme",
                    &headers,
                    &changed,
                    Some("u-1")
                )
            );
        }
    }
}
