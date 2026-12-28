use std::sync::Arc;

use dioxus::prelude::*;
use erpx_apps_product_ui::{
    AppsPort, BytesTransport, HttpAppsPort, StaffTaskCompose, StaffTaskList, StaffTaskRecord,
};
use erpx_projects_product_ui::{
    HttpProjectsPort, MilestoneList, ProjectActuals, ProjectAttachments, ProjectGraphRecord,
    ProjectHandoffs, ProjectLink, ProjectList, ProjectMembers, ProjectStructure, ProjectTasks,
    ProjectWorkers, ProjectsPort, ProjectsRoot, WbsRecord, project_link_of, projects_root_href,
    record_link_of,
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

#[derive(Clone)]
struct AppsPortWrap(Arc<dyn AppsPort>);

impl PartialEq for AppsPortWrap {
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

struct AppsBytes {
    base: String,
    #[cfg(not(target_arch = "wasm32"))]
    inner: erpx_ui::Live,
}

fn upload_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hi = char::from(*bytes.get(index + 1)?).to_digit(16)?;
            let lo = char::from(*bytes.get(index + 2)?).to_digit(16)?;
            out.push((hi * 16 + lo) as u8);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn evidence_segment_ok(segment: &str) -> bool {
    if segment.is_empty() {
        return false;
    }
    let mut decoded = segment.to_owned();
    for _ in 0..8 {
        if decoded == "." || decoded == ".." {
            return false;
        }
        if decoded.chars().any(|ch| {
            ch.is_control() || ch == '/' || ch == '\\' || ch == '?' || ch == '#' || ch == '@'
        }) {
            return false;
        }
        let Some(next) = upload_decode(&decoded) else {
            return false;
        };
        if next == decoded {
            return true;
        }
        decoded = next;
    }
    false
}

fn evidence_upload_ok(base: &str, url: &str) -> bool {
    let base = base.trim_end_matches('/');
    if url.is_empty()
        || url.chars().any(|ch| {
            ch.is_control()
                || ch.is_whitespace()
                || ch == '\\'
                || ch == '@'
                || ch == '?'
                || ch == '#'
        })
    {
        return false;
    }
    let rest = if base.is_empty() {
        url
    } else {
        let Some(rest) = url.strip_prefix(base) else {
            return false;
        };
        rest
    };
    rest.starts_with("/api/v1/holdings/")
        && rest.contains("/uploads/")
        && rest.ends_with("/content")
        && rest.split('/').skip(1).all(evidence_segment_ok)
}

fn apps_bytes(base: String) -> Arc<dyn BytesTransport> {
    #[cfg(not(target_arch = "wasm32"))]
    let bytes: Arc<dyn BytesTransport> = Arc::new(AppsBytes {
        base,
        inner: erpx_ui::live_transport(),
    });
    #[cfg(target_arch = "wasm32")]
    let bytes: Arc<dyn BytesTransport> = Arc::new(AppsBytes { base });
    bytes
}

#[cfg(target_arch = "wasm32")]
impl BytesTransport for AppsBytes {
    fn put_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<erpx_client::TransportResponse, String> {
        if !evidence_upload_ok(&self.base, url) {
            return Err("evidence upload URL refused".to_owned());
        }
        <erpx_client::Browser as BytesTransport>::put_bytes(
            &erpx_client::Browser,
            url,
            headers,
            body,
        )
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl BytesTransport for AppsBytes {
    fn put_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<erpx_client::TransportResponse, String> {
        if !evidence_upload_ok(&self.base, url) {
            return Err("evidence upload URL refused".to_owned());
        }
        self.inner.put_bytes(url, headers, body)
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
    StaffTasks,
    StaffTaskNew,
    StaffTaskRecord,
    Operations,
    Routines,
    OperationRecord,
    RoutineRecord,
    WorkFlowRecord,
    WorkQueue,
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
            Screen::StaffTasks => "proj-staff-tasks",
            Screen::StaffTaskNew => "proj-staff-task-new",
            Screen::StaffTaskRecord => "proj-staff-task-record",
            Screen::Operations => "proj-operations",
            Screen::Routines => "proj-routines",
            Screen::OperationRecord => "proj-operation-record",
            Screen::RoutineRecord => "proj-routine-record",
            Screen::WorkFlowRecord => "proj-workflow-record",
            Screen::WorkQueue => "proj-work-queue",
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
            Screen::StaffTasks => "Staff tasks",
            Screen::StaffTaskNew => "New staff task",
            Screen::StaffTaskRecord => "Staff task record",
            Screen::Operations => "Operations",
            Screen::Routines => "Routines",
            Screen::OperationRecord => "Operation record",
            Screen::RoutineRecord => "Routine record",
            Screen::WorkFlowRecord => "Work record",
            Screen::WorkQueue => "Work queue",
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
    !text.is_empty() && text != "." && text != ".."
        && text.len() <= 180
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

fn clean_wid(text: &str) -> Option<String> {
    let text = text.trim();
    wid_ok(text).then(|| text.to_owned())
}

fn pick_ok(text: &str, worker: bool) -> bool {
    if worker {
        clean_wid(text).is_some()
    } else {
        id_ok(text)
    }
}

fn clean_pick(text: &str, worker: bool) -> Option<String> {
    if worker {
        clean_wid(text)
    } else {
        clean_id(text)
    }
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
    StaffTasks(&'static str, String, bool),
    StaffTaskNew(Option<String>, Option<String>),
    Operations,
    Routines,
    StaffTask(String, &'static str),
    Operation(String, &'static str),
    Routine(String, &'static str),
    WorkFlow(String, String, &'static str, &'static str),
    WorkQueue,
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

fn query_seed(query: Option<&str>, key: &str) -> Option<Option<String>> {
    let mut found: Option<Option<String>> = None;
    for (name, raw) in query_pairs(query) {
        if name != key {
            continue;
        }
        if found.is_some() {
            return None;
        }
        found = Some(pct(&raw).and_then(|value| clean_id(&value)));
    }
    match found {
        Some(Some(value)) => Some(Some(value)),
        Some(None) => None,
        None => Some(None),
    }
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
    let Some(query) = query else {
        return Some(None);
    };
    let mut found: Option<&'static str> = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key_raw, raw) = match pair.split_once('=') {
            Some((key, value)) => (key, value),
            None => (pair, ""),
        };
        if pct(key_raw)? != "recordSection" {
            continue;
        }
        if found.is_some() || raw.is_empty() {
            return None;
        }
        found = Some(section_of(&pct(raw)?)?);
    }
    Some(found)
}

fn view_section(raw: &str) -> Option<&'static str> {
    match raw {
        "overview" => Some("overview"),
        "tasks" => Some("tasks"),
        "structure" => Some("structure"),
        "actuals" => Some("actuals"),
        "handoff" => Some("handoff"),
        "documents" => Some("documents"),
        _ => None,
    }
}

fn query_view(query: Option<&str>) -> Option<Option<&'static str>> {
    let Some(query) = query else {
        return Some(None);
    };
    let mut found: Option<&'static str> = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key_raw, raw) = match pair.split_once('=') {
            Some((key, value)) => (key, value),
            None => (pair, ""),
        };
        if pct(key_raw)? != "view" {
            continue;
        }
        if found.is_some() || raw.is_empty() {
            return None;
        }
        found = Some(view_section(&pct(raw)?)?);
    }
    Some(found)
}

fn section_sel(query: Option<&str>) -> Option<Option<&'static str>> {
    let section = query_section(query)?;
    let view = query_view(query)?;
    match (section, view) {
        (Some(left), Some(right)) if left != right => None,
        (Some(left), _) => Some(Some(left)),
        (_, Some(right)) => Some(Some(right)),
        (None, None) => Some(None),
    }
}

fn section_ok(query: Option<&str>) -> bool {
    let Some(query) = query else {
        return true;
    };
    let mut seen = false;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key_raw, raw) = match pair.split_once('=') {
            Some((key, value)) => (key, value),
            None => (pair, ""),
        };
        let Some(key) = pct(key_raw) else {
            return false;
        };
        if key != "recordSection" && key != "section" {
            continue;
        }
        if seen {
            return false;
        }
        seen = true;
        let Some(value) = pct(raw) else {
            return false;
        };
        if section_of(&value) != Some("overview") {
            return false;
        }
    }
    true
}

fn query_type(query: Option<&str>) -> Option<Option<String>> {
    let Some(query) = query else {
        return Some(None);
    };
    let mut found: Option<String> = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key_raw, raw) = match pair.split_once('=') {
            Some((key, value)) => (key, value),
            None => (pair, ""),
        };
        if pct(key_raw)? != "type" {
            continue;
        }
        if found.is_some() {
            return None;
        }
        found = Some(pct(raw)?);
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
    let next_slug = next_slug_of(&role.next);
    if next_slug.as_deref() != Some(slug) {
        return Entry::Unavailable;
    }
    Entry::Link(Link::RoleChoice(role))
}

fn dom_rest(path: &str) -> Option<&str> {
    let rest = path.strip_prefix("/dom")?;
    rest.starts_with('/').then_some(rest)
}

fn dom_product(query: Option<&str>) -> Option<bool> {
    let query = query?;
    let mut state: Option<bool> = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key_raw, raw) = match pair.split_once('=') {
            Some((key, value)) => (key, value),
            None => (pair, ""),
        };
        let Some(key) = pct(key_raw) else {
            continue;
        };
        if key != "product" {
            continue;
        }
        if key_raw != "product" {
            return Some(false);
        }
        if state.is_some() {
            return Some(false);
        }
        state = Some(pct(raw).as_deref() == Some("projects"));
    }
    state
}

fn next_slug_of(next: &str) -> Option<String> {
    let scoped = match dom_rest(next) {
        Some(rest)
            if rest.starts_with("/projects/")
                || rest == "/projects"
                || rest.starts_with("/holdings/")
                || rest == "/holdings" =>
        {
            rest
        }
        _ => next,
    };
    scoped.split('/').nth(2).and_then(pct)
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
    if let Some(rest) = dom_rest(path) {
        if rest == "/choose-work-role" {
            return role_entry_for(slug, query);
        }
        if rest.starts_with("/choose-work-role/") {
            return Entry::Unavailable;
        }
        if rest == "/launch" || rest.starts_with("/launch/") {
            return Entry::Unavailable;
        }
        if !rest.starts_with("/projects/") && !rest.starts_with("/holdings/") {
            return Entry::Nav;
        }
        return match dom_product(query) {
            Some(true) => entry_for(
                slug,
                Some(match query {
                    Some(query) => format!("{rest}?{query}"),
                    None => rest.to_owned(),
                }),
            ),
            Some(false) => Entry::Unavailable,
            None => Entry::Nav,
        };
    }
    if path.starts_with("/projects/") {
        return entry_for_project(path, slug, query);
    }
    if path.starts_with("/holdings/") {
        return entry_for_holding(path, slug, query);
    }
    if path == "/launch" || path.starts_with("/launch/") {
        return Entry::Unavailable;
    }
    Entry::Nav
}

fn launch_arrival(raw: Option<&str>) -> bool {
    raw.map(|raw| {
        let path = raw.split(['?', '#']).next().unwrap_or(raw);
        dom_rest(path).unwrap_or(path) == "/launch"
    }) == Some(true)
}

fn launch_role(slug: &str, raw: &str) -> Option<RoleEntry> {
    if raw.contains('#') {
        return None;
    }
    let query = raw.split_once('?')?.1;
    let mut company_count = 0;
    let mut next_count = 0;
    for (key, _) in query_pairs(Some(query)) {
        match key.as_str() {
            "companyId" => company_count += 1,
            "next" => next_count += 1,
            _ => {}
        }
    }
    if company_count != 1 || next_count != 1 {
        return None;
    }
    let role = role_query(raw)?;
    let next_slug = next_slug_of(&role.next);
    (next_slug.as_deref() == Some(slug)).then_some(role)
}

fn launch_next(slug: &str, raw: Option<&str>) -> Option<String> {
    let raw = raw.filter(|raw| launch_arrival(Some(raw)))?;
    launch_role(slug, raw).map(|role| role.next)
}

fn launch_entry(slug: &str, company: Option<&str>, raw: Option<&str>) -> Option<Entry> {
    let raw = raw.filter(|raw| launch_arrival(Some(raw)))?;
    let Some(role) = launch_role(slug, raw) else {
        return Some(Entry::Unavailable);
    };
    if company != Some(role.company.as_str()) {
        return Some(Entry::Unavailable);
    }
    let target = match dom_rest(&role.next) {
        Some(rest) if rest.starts_with("/projects/") || rest.starts_with("/holdings/") => {
            match role.next.split_once('?') {
                Some((_, query)) => format!("{rest}?{query}"),
                None => rest.to_owned(),
            }
        }
        _ => role.next.clone(),
    };
    Some(entry_for(slug, Some(target)))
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
        return match query_sel(query) {
            Some(sel) => Entry::Link(Link::Workers(sel)),
            None => Entry::Unavailable,
        };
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
    let section = section_sel(query);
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
        "workers" if wid_ok(&id) => match (section, query_sel(query)) {
            (Some(None), Some(sel)) => {
                if sel
                    .person
                    .as_deref()
                    .map_or(true, |person| person == id.as_str())
                {
                    Entry::Link(Link::Workers(Wsel {
                        account: sel.account,
                        person: Some(id),
                    }))
                } else {
                    Entry::Unavailable
                }
            }
            _ => Entry::Unavailable,
        },
        _ => Entry::Unavailable,
    }
}

fn holding_record(path: &str, query: Option<&str>, slug: &str, id: String) -> Entry {
    let raw = match query {
        Some(query) => format!("{path}?{query}"),
        None => path.to_owned(),
    };
    let Some(link) = record_link_of(&raw) else {
        return Entry::Unavailable;
    };
    if link.slug != slug || link.id != id {
        return Entry::Unavailable;
    }
    match (query_section(query), query_view(query)) {
        (Some(record), Some(view)) => {
            let explicit = record.is_some() || path.split('/').count() == 7;
            if explicit && view.is_some_and(|view| view != link.section) {
                return Entry::Unavailable;
            }
            let section = if explicit {
                link.section
            } else {
                view.unwrap_or(link.section)
            };
            record_entry(link.id, section)
        }
        _ => Entry::Unavailable,
    }
}

fn scope_seg_ok(raw: &str) -> bool {
    pct(raw).is_some_and(|value| wid_ok(&value))
}

fn scoped_parts(parts: &[&str]) -> Option<Result<Vec<String>, ()>> {
    let seg = |index: usize| parts.get(index).copied().unwrap_or("");
    let branch_at = seg(3) == "branches" && seg(5) == "projects-routines";
    let dept_at = seg(3) == "branches"
        && seg(5) == "departments"
        && seg(7) == "projects-routines";
    let head_at = seg(3) == "departments" && seg(5) == "projects-routines";
    let branch_rec_at =
        seg(3) == "branches" && seg(5) == "@record" && seg(6) == "projects-routines";
    let dept_rec_at = seg(3) == "branches"
        && seg(5) == "departments"
        && seg(7) == "@record"
        && seg(8) == "projects-routines";
    let head_rec_at =
        seg(3) == "departments" && seg(5) == "@record" && seg(6) == "projects-routines";
    let at = if branch_at && scope_seg_ok(seg(4)) {
        6
    } else if dept_at && scope_seg_ok(seg(4)) && scope_seg_ok(seg(6)) {
        8
    } else if head_at && scope_seg_ok(seg(4)) {
        6
    } else if branch_rec_at && scope_seg_ok(seg(4)) && seg(4) != "@record" {
        7
    } else if dept_rec_at
        && scope_seg_ok(seg(4))
        && seg(4) != "@record"
        && scope_seg_ok(seg(6))
        && seg(6) != "@record"
    {
        9
    } else if head_rec_at && scope_seg_ok(seg(4)) && seg(4) != "@record" {
        7
    } else if branch_at || dept_at || head_at || branch_rec_at || dept_rec_at || head_rec_at {
        return Some(Err(()));
    } else {
        return None;
    };
    let mut norm = vec![
        String::new(),
        parts[1].to_owned(),
        parts[2].to_owned(),
        "projects-routines".to_owned(),
    ];
    norm.extend(parts[at..].iter().map(|seg| seg.to_string()));
    Some(Ok(norm))
}

fn staff_tasks_query(query: Option<&str>) -> Option<(&'static str, String, bool)> {
    let mut queue: Option<&'static str> = None;
    let mut search: Option<String> = None;
    let mut create: Option<bool> = None;
    let mut seen_section = false;
    if let Some(query) = query {
        for pair in query.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (raw_key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
            let key = pct(raw_key)?;
            let value = pct(raw_value)?;
            match key.as_str() {
                "queue" => {
                    if queue.is_some() {
                        return None;
                    }
                    queue = Some(match value.as_str() {
                        "todo" => "todo",
                        "waiting" => "waiting",
                        "completed" => "completed",
                        "all" => "all",
                        _ => return None,
                    });
                }
                "q" => {
                    if search.is_some() || value.chars().any(char::is_control) {
                        return None;
                    }
                    search = Some(value);
                }
                "new" => {
                    if create.is_some() {
                        return None;
                    }
                    create = Some(!value.is_empty());
                }
                "recordSection" | "section" => {
                    if seen_section || (value != "overview" && value != "record") {
                        return None;
                    }
                    seen_section = true;
                }
                _ => return None,
            }
        }
    }
    Some((
        queue.unwrap_or("all"),
        search.unwrap_or_default(),
        create.unwrap_or(false),
    ))
}

fn entry_for_holding(path: &str, slug: &str, query: Option<&str>) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() >= 4 && parts[1] == "holdings" && parts[3] == "choose-work-role" {
        if decoded_slug(parts[2]).as_deref() != Some(slug) || parts.len() != 4 {
            return Entry::Unavailable;
        }
        return role_entry_for(slug, query);
    }
    if parts.len() >= 4 && parts[1] == "holdings" && parts[3] == "work" {
        return entry_for_work(slug, &parts, query);
    }
    if parts.len() >= 4 && parts[1] == "holdings" && parts[3] == "staff-tasks" {
        if decoded_slug(parts[2]).as_deref() != Some(slug)
            || !(parts.len() == 4 || (parts.len() == 5 && parts[4].is_empty()))
        {
            return Entry::Unavailable;
        }
        return match staff_tasks_query(query) {
            Some((queue, search, create)) => {
                Entry::Link(Link::StaffTasks(queue, search, create))
            }
            None => Entry::Unavailable,
        };
    }
    if parts.len() >= 4 && parts[1] == "holdings" && parts[3] == "requests" {
        if decoded_slug(parts[2]).as_deref() != Some(slug)
            || parts.len() != 4
            || !section_ok(query)
        {
            return Entry::Unavailable;
        }
        return Entry::Link(Link::WorkQueue);
    }
    if parts.len() < 4 || parts[1] != "holdings" {
        return Entry::Nav;
    }
    let record_scoped_at = [3usize, 5, 7].into_iter().find(|&index| {
        parts.get(index) == Some(&"@record")
            && (index == 3
                || (index == 5
                    && matches!(parts.get(3), Some(&"branches" | &"departments")))
                || (index == 7
                    && parts.get(3) == Some(&"branches")
                    && parts.get(5) == Some(&"departments")))
    });
    if let Some(at) = record_scoped_at {
        if parts.get(at + 1) != Some(&"projects-routines")
            && parts.contains(&"projects-routines")
        {
            return Entry::Unavailable;
        }
    }
    let mut owned: Vec<String> = Vec::new();
    let mut norm_path = String::new();
    let parts: Vec<&str> = if parts[3] == "projects-routines" {
        parts
    } else if parts[3] == "@record" && parts.get(4) == Some(&"projects-routines") {
        owned = vec![
            String::new(),
            parts[1].to_owned(),
            parts[2].to_owned(),
            "projects-routines".to_owned(),
        ];
        owned.extend(parts[5..].iter().map(|seg| seg.to_string()));
        norm_path = owned.join("/");
        owned.iter().map(String::as_str).collect()
    } else {
        match scoped_parts(&parts) {
            Some(Ok(norm)) => {
                owned = norm;
                norm_path = owned.join("/");
                owned.iter().map(String::as_str).collect()
            }
            Some(Err(())) => return Entry::Unavailable,
            None => return Entry::Nav,
        }
    };
    let path: &str = if owned.is_empty() { path } else { &norm_path };
    if decoded_slug(parts[2]).as_deref() != Some(slug) {
        return Entry::Unavailable;
    }
    if parts.len() == 4 {
        return Entry::List;
    }
    if parts[4] != "projects" {
        return entry_for_routine(&parts, query);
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
            let Some(sel) = query_sel(query) else {
                return Entry::Unavailable;
            };
            if !sel
                .person
                .as_deref()
                .map_or(true, |found| found == person.as_str())
            {
                return Entry::Unavailable;
            }
            return Entry::Link(Link::Workers(Wsel {
                account: sel.account,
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
        return holding_record(path, query, slug, id);
    }
    if parts.len() == 8 {
        return match section_sel(query) {
            Some(None) => Entry::Link(Link::TaskNew(id, query_due(query))),
            _ => Entry::Unavailable,
        };
    }
    let section = section_sel(query);
    let seg = pct(parts[6]);
    match seg.as_deref() {
        Some("milestones") => entry_if_absent(section, Link::Milestones(id)),
        Some("members") => entry_if_absent(section, Link::Members(id)),
        Some("wbs") => entry_if_absent(section, Link::Wbs(id)),
        Some("graph") => entry_if_absent(section, Link::Graph(id)),
        _ => holding_record(path, query, slug, id),
    }
}

fn entry_for_routine(parts: &[&str], query: Option<&str>) -> Entry {
    let kind = pct(parts[4]);
    if !matches!(kind.as_deref(), Some("tasks" | "operations" | "routines")) {
        return Entry::Nav;
    }
    if parts.len() == 5 {
        return match kind.as_deref() {
            Some("tasks") => match staff_tasks_query(query) {
                Some((queue, search, create)) => {
                    Entry::Link(Link::StaffTasks(queue, search, create))
                }
                None => Entry::Unavailable,
            },
            Some("operations") if section_ok(query) => Entry::Link(Link::Operations),
            Some("routines") if section_ok(query) => Entry::Link(Link::Routines),
            _ => Entry::Unavailable,
        };
    }
    if parts.len() > 7 {
        return Entry::Unavailable;
    }
    let Some(id) = decoded_id(parts[2], parts[5]) else {
        return Entry::Unavailable;
    };
    if kind.as_deref() == Some("tasks") && id == "new" {
        return if parts.len() == 6 && section_ok(query) {
            match (query_seed(query, "projectId"), query_seed(query, "dueDate")) {
                (Some(project), Some(due)) => Entry::Link(Link::StaffTaskNew(project, due)),
                _ => Entry::Unavailable,
            }
        } else {
            Entry::Unavailable
        };
    }
    if parts.len() == 7 && pct(parts[6]).as_deref() != Some("overview") {
        return Entry::Unavailable;
    }
    if !section_ok(query) {
        return Entry::Unavailable;
    }
    Entry::Link(match kind.as_deref() {
        Some("tasks") => Link::StaffTask(id, "overview"),
        Some("operations") => Link::Operation(id, "overview"),
        Some("routines") => Link::Routine(id, "overview"),
        _ => return Entry::Unavailable,
    })
}

fn entry_for_work(slug: &str, parts: &[&str], query: Option<&str>) -> Entry {
    if parts.len() == 4 {
        return match query_type(query) {
            Some(Some(kind)) if kind == "service_request" => {
                if decoded_slug(parts[2]).as_deref() != Some(slug) || !section_ok(query) {
                    Entry::Unavailable
                } else {
                    Entry::Link(Link::WorkQueue)
                }
            }
            Some(_) => Entry::Nav,
            None => Entry::Unavailable,
        };
    }
    if parts.len() <= 5 {
        return Entry::Nav;
    }
    if parts.len() == 6
        || parts.len() > 8
        || decoded_slug(parts[2]).as_deref() != Some(slug)
    {
        return Entry::Unavailable;
    }
    let view = pct(parts[4]);
    if !matches!(view.as_deref(), Some("routing" | "department-approvals")) {
        return Entry::Unavailable;
    }
    let Some(kind) = pct(parts[5]).and_then(|value| clean_id(&value)) else {
        return Entry::Unavailable;
    };
    let Some(id) = decoded_id(parts[2], parts[6]) else {
        return Entry::Unavailable;
    };
    if parts.len() == 8 && pct(parts[7]).as_deref() != Some("overview") {
        return Entry::Unavailable;
    }
    if !section_ok(query) {
        return Entry::Unavailable;
    }
    Entry::Link(Link::WorkFlow(
        id,
        kind,
        match view.as_deref() {
            Some("department-approvals") => "department-approvals",
            _ => "routing",
        },
        "overview",
    ))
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

fn login_path(raw: Option<&str>) -> bool {
    raw.map(|raw| raw.split(['?', '#']).next().unwrap_or_default()) == Some("/login")
}

fn login_param(raw: &str, key: &str) -> Option<String> {
    let query = raw.split('#').next()?.split_once('?')?.1;
    let mut found: Option<String> = None;
    for (name, value) in query_pairs(Some(query)) {
        if name == key {
            if found.is_some() {
                return None;
            }
            found = Some(pct(&value)?);
        }
    }
    found
}

fn login_next(raw: Option<&str>) -> Option<String> {
    let raw = raw?;
    if !login_path(Some(raw)) {
        return Some(raw.to_owned());
    }
    login_param(raw, "next").filter(|value| !value.is_empty())
}

fn login_expired(raw: Option<&str>) -> Option<bool> {
    let raw = raw?;
    if !login_path(Some(raw)) {
        return None;
    }
    (login_param(raw, "reason").as_deref() == Some("sign_in")).then_some(true)
}

fn pct_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn has_credential_param(value: &str) -> bool {
    let query = match value
        .split('#')
        .next()
        .unwrap_or_default()
        .split_once('?')
    {
        Some((_, query)) => query,
        None => return false,
    };
    query_pairs(Some(query)).iter().any(|(name, _)| {
        let name = name.trim();
        ["code", "state", "token", "session_token", "error", "_rsc"]
            .iter()
            .any(|key| name.eq_ignore_ascii_case(key))
    })
}

fn account_login_href(slug: &str, next: Option<String>) -> String {
    let origin = crate::select::ACCOUNT_ORIGIN;
    match next.filter(|value| {
        if !erpx_ui::valid_return_path(value) || has_credential_param(value) {
            return false;
        }
        let Some(decoded) = pct(
            value
                .split('#')
                .next()
                .unwrap_or_default()
                .split('?')
                .next()
                .unwrap_or_default(),
        ) else {
            return false;
        };
        decoded != "/login"
            && !matches!(
                decoded.split('/').nth(1),
                Some("sso" | "api" | "login" | "product-entry")
            )
            && entry_for(slug, Some(value.clone())) != Entry::Unavailable
    }) {
        Some(next) => format!("{origin}/login?next={}", pct_encode(&next)),
        None => format!("{origin}/login"),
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
                && previous.module() == next.module()
                && previous.destination() == next.destination()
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
        Entry::Link(Link::StaffTasks(..)) => Screen::StaffTasks,
        Entry::Link(Link::StaffTaskNew(..)) => Screen::StaffTaskNew,
        Entry::Link(Link::Operations) => Screen::Operations,
        Entry::Link(Link::Routines) => Screen::Routines,
        Entry::Link(Link::StaffTask(..)) => Screen::StaffTaskRecord,
        Entry::Link(Link::Operation(..)) => Screen::OperationRecord,
        Entry::Link(Link::Routine(..)) => Screen::RoutineRecord,
        Entry::Link(Link::WorkFlow(..)) => Screen::WorkFlowRecord,
        Entry::Link(Link::WorkQueue) => Screen::WorkQueue,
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
            Link::StaffTaskNew(project, due) => {
                (project.clone(), Wsel::default(), due.clone(), "overview")
            }
            Link::RoleChoice(_) | Link::StaffTasks(..) | Link::Operations | Link::Routines
            | Link::WorkQueue => {
                (None, Wsel::default(), None, "overview")
            }
            Link::StaffTask(id, section)
            | Link::Operation(id, section)
            | Link::Routine(id, section) => {
                (Some(id.clone()), Wsel::default(), None, *section)
            }
            Link::WorkFlow(id, _, _, section) => {
                (Some(id.clone()), Wsel::default(), None, *section)
            }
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

const DRAWER_CLOSE_ID: &str = "proj-drawer-close";
const DRAWER_BACK_ID: &str = "proj-drawer-back";
const DRAWER_FOOT_ID: &str = "proj-drawer-foot-close";

fn pane_for(entry: &Entry) -> Option<Screen> {
    match entry {
        Entry::Link(Link::Record(_)) => Some(Screen::Projects),
        Entry::Link(Link::Section(..)) => Some(Screen::Projects),
        _ => None,
    }
}

#[cfg(target_arch = "wasm32")]
fn cycle_drawer_focus(reverse: bool) {
    let script = r#"(()=>{const d=document.querySelector("aside.fx-drawer");if(!d)return;const f=[...d.querySelectorAll('a[href],button:not([disabled]),input:not([disabled]),select:not([disabled]),textarea:not([disabled]),[tabindex]:not([tabindex="-1"])')].filter(e=>e.getClientRects().length>0);if(!f.length)return;const i=f.indexOf(document.activeElement);const n=f.length;const t=i<0?(__REV__?n-1:0):__REV__?(i-1+n)%n:(i+1)%n;f[t].focus();})()"#
        .replace("__REV__", if reverse { "true" } else { "false" });
    document::eval(&script);
}

#[cfg(not(target_arch = "wasm32"))]
fn cycle_drawer_focus(_reverse: bool) {}

#[cfg(target_arch = "wasm32")]
fn defer_focus(id: &'static str) {
    let script = r##"requestAnimationFrame(()=>requestAnimationFrame(()=>{const t=document.getElementById(__ID__);if(t&&!t.disabled&&t.getClientRects().length){t.focus();return;}const q=s=>[...document.querySelectorAll(s)].find(e=>e.getClientRects().length>0);const f=q("#proj-search:not([disabled])")||q(".proj-root .proj-btn:not([disabled])")||q(".proj-tab:not([disabled])");f?.focus();}));"##
        .replace("__ID__", &format!("{id:?}"));
    document::eval(&script);
}

#[cfg(not(target_arch = "wasm32"))]
fn defer_focus(_id: &'static str) {}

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
    worker: bool,
) -> Element {
    let value = text.read().clone();
    let ok = pick_ok(&value, worker);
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
                                if let Some(query) = clean_pick(&text.read(), worker) {
                                    picked.set(Some(query));
                                    if worker {
                                        sel.set(Wsel::default());
                                    }
                                    due.set(None);
                                    section.set("overview");
                                }
                            }
                        },
                    }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        type: "button",
                        disabled: !ok,
                        onclick: move |_| {
                            if let Some(query) = clean_pick(&text.read(), worker) {
                                picked.set(Some(query));
                                if worker {
                                    sel.set(Wsel::default());
                                }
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
    ProjectsRoot(port.0, slug)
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
fn StaffTasksView(
    port: AppsPortWrap,
    slug: String,
    queue: &'static str,
    initial_query: String,
    create_requested: bool,
) -> Element {
    StaffTaskList(port.0, slug, queue, initial_query, create_requested)
}

#[component]
fn StaffTaskNewView(
    port: AppsPortWrap,
    slug: String,
    project: Option<String>,
    due: Option<String>,
) -> Element {
    let seeded = project.is_some() || due.is_some();
    rsx! {
        div { class: "proj-root",
            if seeded {
                section { class: "proj-card", aria_label: "New staff task link details",
                    p { class: "proj-muted", role: "alert",
                        "This link carries "
                        if let Some(project) = &project {
                            "project {project}"
                        }
                        if project.is_some() && due.is_some() {
                            " and "
                        }
                        if let Some(due) = &due {
                            "due date {due}"
                        }
                        ". Enter these values in the form below."
                    }
                }
            }
            {StaffTaskCompose(port.0, slug, "new")}
        }
    }
}

#[component]
fn OperationsView(slug: String) -> Element {
    let _ = slug;
    rsx! {
        div { class: "proj-root", key: "{Screen::Operations.key()}",
            section { class: "proj-card", aria_label: "Operations unavailable",
                h2 { class: "proj-h2", "Operations unavailable" }
                p { class: "proj-muted", role: "alert", "Operations are not available in this app yet." }
            }
        }
    }
}

#[component]
fn RoutinesView(slug: String) -> Element {
    let _ = slug;
    rsx! {
        div { class: "proj-root", key: "{Screen::Routines.key()}",
            section { class: "proj-card", aria_label: "Routines unavailable",
                h2 { class: "proj-h2", "Routines unavailable" }
                p { class: "proj-muted", role: "alert", "Routines are not available in this app yet." }
            }
        }
    }
}

#[component]
fn StaffTaskRecordView(port: AppsPortWrap, slug: String, id: String) -> Element {
    StaffTaskRecord(port.0, slug, id)
}

#[component]
fn OperationRecordView(id: String, section: &'static str) -> Element {
    let _ = section;
    rsx! {
        div { class: "proj-root", key: "proj-operation-record-{id}",
            section { class: "proj-card", aria_label: "Operation record unavailable",
                h2 { class: "proj-h2", "Operation record unavailable" }
                p { class: "proj-muted", role: "alert", "This record is not available in this app yet." }
            }
        }
    }
}

#[component]
fn RoutineRecordView(id: String, section: &'static str) -> Element {
    let _ = section;
    rsx! {
        div { class: "proj-root", key: "proj-routine-record-{id}",
            section { class: "proj-card", aria_label: "Routine record unavailable",
                h2 { class: "proj-h2", "Routine record unavailable" }
                p { class: "proj-muted", role: "alert", "This record is not available in this app yet." }
            }
        }
    }
}

#[component]
fn WorkFlowRecordView(id: String, section: &'static str) -> Element {
    let _ = section;
    rsx! {
        div { class: "proj-root", key: "proj-workflow-record-{id}",
            section { class: "proj-card", aria_label: "Work record unavailable",
                h2 { class: "proj-h2", "Work record unavailable" }
                p { class: "proj-muted", role: "alert", "This record is not available in this app yet." }
            }
        }
    }
}

#[component]
fn WorkQueueView(slug: String) -> Element {
    let _ = slug;
    rsx! {
        div { class: "proj-root", key: "{Screen::WorkQueue.key()}",
            section { class: "proj-card", aria_label: "Work queue unavailable",
                h2 { class: "proj-h2", "Work queue unavailable" }
                p { class: "proj-muted", role: "alert", "Work items are not available in this app yet." }
            }
        }
    }
}

fn worker_selection_ok(person: &str, account: Option<&str>) -> bool {
    (person.is_empty() || wid_ok(person)) && account.map_or(true, wid_ok)
}

fn seeded_selection(
    account: &Option<String>,
    person: &Option<String>,
    selection: &erpx_projects_product_ui::WorkerSelection,
) -> erpx_projects_product_ui::WorkerSelection {
    if selection.account_id.is_none() && selection.person_id == *person {
        erpx_projects_product_ui::WorkerSelection {
            account_id: account.clone(),
            person_id: selection.person_id.clone(),
        }
    } else {
        selection.clone()
    }
}

struct WorkerSeedPort {
    inner: Arc<dyn ProjectsPort>,
    account: Option<String>,
    person: Option<String>,
}

impl erpx_projects_product_ui::ProjectsPort for WorkerSeedPort {
    fn scope_stamp(&self) -> String {
        self.inner.scope_stamp()
    }

    fn list_projects<'a>(
        &'a self,
    ) -> erpx_projects_product_ui::port::Fut<'a, erpx_projects_product_ui::ProjectPage> {
        Box::pin(async move { self.inner.list_projects().await })
    }

    fn get_project<'a>(
        &'a self,
        id: &'a str,
    ) -> erpx_projects_product_ui::port::Fut<'a, Option<erpx_projects_product_ui::Project>> {
        Box::pin(async move { self.inner.get_project(id).await })
    }

    fn list_milestones<'a>(
        &'a self,
        project_id: &'a str,
    ) -> erpx_projects_product_ui::port::Fut<'a, erpx_projects_product_ui::MilestonePage> {
        Box::pin(async move { self.inner.list_milestones(project_id).await })
    }

    fn get_wbs<'a>(
        &'a self,
        project_id: &'a str,
    ) -> erpx_projects_product_ui::port::Fut<'a, Option<erpx_projects_product_ui::Wbs>> {
        Box::pin(async move { self.inner.get_wbs(project_id).await })
    }

    fn get_worker_startup<'a>(
        &'a self,
        selection: &'a erpx_projects_product_ui::WorkerSelection,
    ) -> erpx_projects_product_ui::port::Fut<'a, erpx_projects_product_ui::WorkerStartupView> {
        Box::pin(async move {
            let seeded = seeded_selection(&self.account, &self.person, selection);
            self.inner.get_worker_startup(&seeded).await
        })
    }

    fn list_worker_accounts<'a>(
        &'a self,
        query: &'a str,
    ) -> erpx_projects_product_ui::port::Fut<'a, erpx_projects_product_ui::WorkerAccountsPage> {
        Box::pin(async move { self.inner.list_worker_accounts(query).await })
    }

    fn list_worker_people<'a>(
        &'a self,
        query: &'a str,
    ) -> erpx_projects_product_ui::port::Fut<'a, erpx_projects_product_ui::WorkerPeoplePage> {
        Box::pin(async move { self.inner.list_worker_people(query).await })
    }

    fn prepare_worker<'a>(
        &'a self,
        input: &'a erpx_projects_product_ui::PrepareWorker,
    ) -> erpx_projects_product_ui::port::Fut<'a, erpx_projects_product_ui::PrepareWorkerReceipt> {
        Box::pin(async move { self.inner.prepare_worker(input).await })
    }

    fn preview_worker_placement<'a>(
        &'a self,
        person_id: &'a str,
        input: &'a erpx_projects_product_ui::WorkerPlacement,
    ) -> erpx_projects_product_ui::port::Fut<'a, erpx_projects_product_ui::PlacementPreview> {
        Box::pin(async move { self.inner.preview_worker_placement(person_id, input).await })
    }

    fn submit_worker_placement<'a>(
        &'a self,
        person_id: &'a str,
        input: &'a erpx_projects_product_ui::WorkerPlacement,
    ) -> erpx_projects_product_ui::port::Fut<'a, erpx_projects_product_ui::PlacementReceipt> {
        Box::pin(async move { self.inner.submit_worker_placement(person_id, input).await })
    }

    fn cancel_worker_placement<'a>(
        &'a self,
        person_id: &'a str,
        case_id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> erpx_projects_product_ui::port::Fut<'a, erpx_projects_product_ui::CancelWorkerReceipt> {
        Box::pin(async move {
            self.inner
                .cancel_worker_placement(person_id, case_id, expected_version, key)
                .await
        })
    }
}

#[component]
fn WorkersView(port: Port, slug: String, person: String, account: Option<String>) -> Element {
    if !worker_selection_ok(&person, account.as_deref()) {
        return rsx! {
            div { class: "proj-root",
                section { class: "proj-card", aria_label: "Projects worker link unavailable",
                    h2 { class: "proj-h2", "Worker link unavailable" }
                    p { class: "proj-muted", "This worker link carries an invalid account or person selection. Enter a valid account or person id to open workers." }
                }
            }
        };
    }
    let seed_person = if person.is_empty() {
        None
    } else {
        Some(person.clone())
    };
    let seeded: Arc<dyn ProjectsPort> = Arc::new(WorkerSeedPort {
        inner: port.0,
        account,
        person: seed_person,
    });
    ProjectWorkers(seeded, slug, person)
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

fn sign_in_required(slug: &str, raw: Option<String>) -> Element {
    let front =
        crate::select::account_origin().and_then(|origin| erpx_ui::live_front_access(&origin));
    let next = if launch_arrival(raw.as_deref()) {
        launch_next(slug, raw.as_deref())
    } else {
        login_next(raw.as_deref())
    };
    let expired = login_expired(raw.as_deref());
    match front {
        Some(port) => rsx! {
            div { class: "proj-root",
                erpx_ui::Login {
                    port: port,
                    next: next,
                    forgot_href: None,
                    verify_href: None,
                    session_expired: expired,
                }
            }
        },
        None => {
            let href = account_login_href(slug, next);
            rsx! {
                div { class: "proj-root",
                    section { class: "proj-card", aria_label: "Projects sign in required",
                        h2 { class: "proj-h2", "Sign in required" }
                        p { class: "proj-muted", "Sign in and choose a company workspace to open Projects." }
                        a { class: "proj-btn", href: "{href}", "Sign in to Account" }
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
    let raw = raw_route(&stand.slug);
    if login_path(raw.as_deref()) {
        return sign_in_required(&stand.slug, raw);
    }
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
        move || {
            (
                scoped,
                None::<Arc<dyn ProjectsPort>>,
                None::<Arc<dyn RolePort>>,
                None::<Arc<dyn AppsPort>>,
            )
        }
    });
    let Gate::Open(context) = opened else {
        return sign_in_required(&stand.slug, raw);
    };
    let scope = scoped.expect("open gate carries a port scope");
    let current = memo.read().clone();
    if current.0.as_ref() != Some(&scope)
        || current.1.is_none()
        || current.2.is_none()
        || current.3.is_none()
    {
        let mut http = HttpProjectsPort::new(
            scope.base.clone(),
            scope.slug.clone(),
            scope.headers.clone(),
            erpx_ui::live_transport(),
        )
        .with_context(scope.context.clone());
        if let Some(bytes) =
            erpx_ui::live_transport().projects_upload_transport(&scope.base)
        {
            http = http.with_upload_transport(bytes);
        }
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
        let mut apps_http = HttpAppsPort::new(
            scope.base.clone(),
            scope.slug.clone(),
            scope.headers.clone(),
            erpx_ui::live_transport(),
        )
        .with_context(scope.context.clone())
        .with_upload_transport(apps_bytes(scope.base.clone()));
        if let Some(user_id) = &scope.user {
            apps_http = apps_http.with_context_user(user_id.clone());
        }
        let apps_built: Arc<dyn AppsPort> = Arc::new(apps_http);
        memo.set((
            Some(scope.clone()),
            Some(built),
            Some(role_built),
            Some(apps_built),
        ));
    }
    let port = memo.read().clone().1.expect("memoized projects port");
    let role_port = memo.read().clone().2.expect("memoized role port");
    let role_stamp = format!("{:p}", Arc::as_ptr(&role_port) as *const ());
    let apps_port = memo.read().clone().3.expect("memoized apps port");
    let live_role = Some(context);
    let raw_now = raw_route(&stand.slug);
    let entry = launch_entry(
        &stand.slug,
        live_role.as_ref().map(|context| context.company()),
        raw_now.as_deref(),
    )
    .unwrap_or_else(|| entry_for(&stand.slug, raw_now));
    let slug = stand.slug;
    let role_now = match &entry {
        Entry::Link(Link::RoleChoice(role)) => Some(role.clone()),
        _ => None,
    };
    let linked = sync_target(&entry);
    let mut screen = use_signal(|| linked.screen);
    let mut text = use_signal(|| match linked.screen {
        Screen::Workers
        | Screen::StaffTaskRecord
        | Screen::OperationRecord
        | Screen::RoutineRecord
        | Screen::WorkFlowRecord => String::new(),
        _ => linked.id.clone().unwrap_or_default(),
    });
    let mut worker_text = use_signal(|| match linked.screen {
        Screen::Workers => linked.id.clone().unwrap_or_default(),
        _ => String::new(),
    });
    let mut record_text = use_signal(|| match linked.screen {
        Screen::StaffTaskRecord
        | Screen::OperationRecord
        | Screen::RoutineRecord
        | Screen::WorkFlowRecord => linked.id.clone().unwrap_or_default(),
        _ => String::new(),
    });
    let mut picked = use_signal(|| match linked.screen {
        Screen::Workers
        | Screen::StaffTaskRecord
        | Screen::OperationRecord
        | Screen::RoutineRecord
        | Screen::WorkFlowRecord => None,
        _ => linked.id.clone(),
    });
    let mut worker_pick = use_signal(|| match linked.screen {
        Screen::Workers => linked.id.clone(),
        _ => None,
    });
    let mut record_pick = use_signal(|| match linked.screen {
        Screen::StaffTaskRecord
        | Screen::OperationRecord
        | Screen::RoutineRecord
        | Screen::WorkFlowRecord => linked.id.clone(),
        _ => None,
    });
    let mut sel = use_signal(|| linked.workers.clone());
    let mut due = use_signal(|| linked.due.clone());
    let mut section = use_signal(|| linked.section);
    let linked_staff = match &entry {
        Entry::Link(Link::StaffTasks(queue, search, create)) => {
            Some((*queue, search.clone(), *create))
        }
        _ => None,
    };
    let mut staff_queue = use_signal(|| {
        linked_staff
            .clone()
            .map(|(queue, _, _)| queue)
            .unwrap_or("all")
    });
    let mut staff_search = use_signal(|| {
        linked_staff
            .clone()
            .map(|(_, search, _)| search)
            .unwrap_or_default()
    });
    let mut staff_create = use_signal(|| {
        linked_staff
            .clone()
            .map(|(_, _, create)| create)
            .unwrap_or(false)
    });
    let mut seen_role = use_signal(|| live_role.clone());
    let mut seen_entry = use_signal(|| Some(entry.clone()));
    let mut drawer = use_signal(|| pane_for(&entry));
    let _seen_route = route_tick;
    let seen_now = seen_entry.read().clone();
    if let Some(target) = route_sync(&seen_now, &entry) {
        let pane = pane_for(&entry);
        drawer.set(pane);
        if pane.is_some() {
            defer_focus(DRAWER_CLOSE_ID);
        }
        seen_entry.set(Some(entry.clone()));
        screen.set(target.screen);
        if target.screen == Screen::Workers {
            worker_text.set(target.id.clone().unwrap_or_default());
            worker_pick.set(target.id.clone());
        } else if matches!(
            target.screen,
            Screen::StaffTaskRecord
                | Screen::OperationRecord
                | Screen::RoutineRecord
                | Screen::WorkFlowRecord
        ) {
            record_text.set(target.id.clone().unwrap_or_default());
            record_pick.set(target.id.clone());
        } else {
            text.set(target.id.clone().unwrap_or_default());
            picked.set(target.id.clone());
        }
        sel.set(target.workers.clone());
        due.set(target.due.clone());
        section.set(target.section);
        match &entry {
            Entry::Link(Link::StaffTasks(queue, search, create)) => {
                staff_queue.set(*queue);
                staff_search.set(search.clone());
                staff_create.set(*create);
            }
            _ => {
                staff_queue.set("all");
                staff_search.set(String::new());
                staff_create.set(false);
            }
        }
    }
    let active = *screen.read();
    let previous_role = seen_role.read().clone();
    let open = keep_picked(
        previous_role.as_ref(),
        live_role.as_ref(),
        picked.read().clone(),
    );
    let worker_open = keep_picked(
        previous_role.as_ref(),
        live_role.as_ref(),
        worker_pick.read().clone(),
    );
    let record_open = keep_picked(
        previous_role.as_ref(),
        live_role.as_ref(),
        record_pick.read().clone(),
    );
    let worker_sel = sel.read().clone();
    let task_due = due.read().clone();
    let record_section = *section.read();
    let record_drawer = *drawer.read() == Some(Screen::Projects) && open.is_some();
    let drawer_return = projects_root_href(&slug)
        .and_then(|href| erpx_ui::safe_nav_href(&href).then_some(href));
    let person_now = worker_open.clone().unwrap_or_default();
    let staff_project = open.clone();
    let staff_project_text = staff_project.clone().unwrap_or_default();
    let staff_queue_text = *staff_queue.read();
    let staff_search_text = staff_search.read().clone();
    let staff_create_text = *staff_create.read();
    let worker_account_text = worker_sel.account.clone().unwrap_or_default();
    let task_due_text = task_due.clone().unwrap_or_default();
    let effect_role = live_role.clone();
    use_effect(move || {
        if !same_role(seen_role.read().as_ref(), effect_role.as_ref()) {
            seen_role.set(effect_role.clone());
            drawer.set(None);
            picked.set(None);
            worker_pick.set(None);
            record_pick.set(None);
            text.set(String::new());
            worker_text.set(String::new());
            record_text.set(String::new());
            sel.set(Wsel::default());
            due.set(None);
            section.set("overview");
            staff_queue.set("all");
            staff_search.set(String::new());
            staff_create.set(false);
        }
    });
    let view = Port(port.clone());
    let apps_view = AppsPortWrap(apps_port);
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
            div { key: "{Screen::Projects.key()}",
                ProjectsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Record => rsx! {
            if record_drawer {
                div { key: "{Screen::Projects.key()}",
                    ProjectsView { port: view.clone(), slug: slug.clone() }
                }
                div {
                    class: "fx-backdrop",
                    aria_hidden: "true",
                    onclick: move |_| {
                        drawer.set(None);
                        screen.set(Screen::Projects);
                        picked.set(None);
                        section.set("overview");
                        defer_focus("proj-search");
                    },
                }
                aside {
                    class: "fx-drawer",
                    role: "dialog",
                    aria_modal: "true",
                    aria_label: "Project record",
                    onkeydown: move |evt| {
                        if evt.key() == Key::Named(NamedKey::Escape) {
                            drawer.set(None);
                            screen.set(Screen::Projects);
                            picked.set(None);
                            section.set("overview");
                            defer_focus("proj-search");
                        }
                        if evt.key() == Key::Named(NamedKey::Tab) {
                            evt.prevent_default();
                            cycle_drawer_focus(evt.modifiers().contains(Modifiers::SHIFT));
                        }
                    },
                    div { class: "fx-drawer-head",
                        h2 { class: "fx-h2", "Project record" }
                        button {
                            class: "fx-close",
                            id: DRAWER_CLOSE_ID,
                            autofocus: true,
                            r#type: "button",
                            aria_label: "Close project record",
                            onclick: move |_| {
                                drawer.set(None);
                                screen.set(Screen::Projects);
                                picked.set(None);
                                section.set("overview");
                                defer_focus("proj-search");
                            },
                            "×"
                        }
                    }
                    div { class: "fx-drawer-body",
                        if let Some(id) = &open {
                            div { key: "proj-record-{id}-{record_section}",
                                RecordView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: record_section }
                            }
                        }
                    }
                    div { class: "fx-drawer-foot",
                        if let Some(href) = &drawer_return {
                            a {
                                class: "fx-btn fx-btn-ghost",
                                id: DRAWER_BACK_ID,
                                href: "{href}",
                                "Back to projects"
                            }
                        }
                        button {
                            class: "fx-btn fx-btn-ghost",
                            id: DRAWER_FOOT_ID,
                            r#type: "button",
                            onclick: move |_| {
                                drawer.set(None);
                                screen.set(Screen::Projects);
                                picked.set(None);
                                section.set("overview");
                                defer_focus("proj-search");
                            },
                            "Close"
                        }
                    }
                }
            }
            if !record_drawer {
                { lookup("Project record", "Open project", "Project ID", text, picked, sel, due, section, false) }
                if let Some(id) = &open {
                    div { key: "proj-record-{id}-{record_section}",
                        RecordView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: record_section }
                    }
                }
            }
        },
        Screen::Milestones => rsx! {
            { lookup("Milestones", "Open milestones", "Project ID", text, picked, sel, due, section, false) }
            if let Some(id) = &open {
                div { key: "proj-milestones-{id}",
                    MilestonesView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Members => rsx! {
            { lookup("Members", "Open members", "Project ID", text, picked, sel, due, section, false) }
            if let Some(id) = &open {
                div { key: "proj-members-{id}",
                    MembersView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Wbs => rsx! {
            { lookup("Work breakdown", "Open work breakdown", "Project ID", text, picked, sel, due, section, false) }
            if let Some(id) = &open {
                div { key: "proj-wbs-{id}",
                    WbsView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Actuals => rsx! {
            { lookup("Actuals", "Open actuals", "Project ID", text, picked, sel, due, section, false) }
            if let Some(id) = &open {
                div { key: "proj-actuals-{id}",
                    ActualsView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Graph => rsx! {
            { lookup("Project graph", "Open project graph", "Project ID", text, picked, sel, due, section, false) }
            if let Some(id) = &open {
                div { key: "proj-graph-{id}",
                    GraphView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Handoffs => rsx! {
            { lookup("Handoffs", "Open handoffs", "Project ID", text, picked, sel, due, section, false) }
            if let Some(id) = &open {
                div { key: "proj-handoffs-{id}",
                    HandoffsView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Structure => rsx! {
            { lookup("Structure", "Open structure", "Project ID", text, picked, sel, due, section, false) }
            if let Some(id) = &open {
                div { key: "proj-structure-{id}",
                    StructureView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Attachments => rsx! {
            { lookup("Attachments", "Open attachments", "Project ID", text, picked, sel, due, section, false) }
            if let Some(id) = &open {
                div { key: "proj-attachments-{id}",
                    AttachmentsView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Tasks => rsx! {
            { lookup("Tasks", "Open tasks", "Project ID", text, picked, sel, due, section, false) }
            if let Some(id) = &open {
                div { key: "proj-tasks-{id}",
                    TasksView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::TaskNew => rsx! {
            { lookup("New task", "Open new task", "Project ID", text, picked, sel, due, section, false) }
            if let Some(id) = &open {
                div { key: "proj-task-new-{id}-{task_due_text}",
                    TaskNewView { port: view.clone(), slug: slug.clone(), id: id.clone(), due: task_due.clone() }
                }
            }
        },
        Screen::StaffTasks => rsx! {
            div { key: "proj-staff-tasks-{staff_queue_text}-{staff_search_text}-{staff_create_text}",
                StaffTasksView { port: apps_view.clone(), slug: slug.clone(), queue: staff_queue_text, initial_query: staff_search.read().clone(), create_requested: staff_create_text }
            }
        },
        Screen::StaffTaskNew => rsx! {
            div { key: "proj-staff-task-new-{staff_project_text}-{task_due_text}",
                StaffTaskNewView { port: apps_view.clone(), slug: slug.clone(), project: staff_project.clone(), due: task_due.clone() }
            }
        },
        Screen::Operations => rsx! {
            div { key: "{Screen::Operations.key()}",
                OperationsView { slug: slug.clone() }
            }
        },
        Screen::Routines => rsx! {
            div { key: "{Screen::Routines.key()}",
                RoutinesView { slug: slug.clone() }
            }
        },
        Screen::StaffTaskRecord => rsx! {
            { lookup("Staff task", "Open staff task", "Task ID", record_text, record_pick, sel, due, section, false) }
            if let Some(id) = &record_open {
                div { key: "proj-staff-task-record-{id}-{record_section}",
                    StaffTaskRecordView { port: apps_view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::OperationRecord => rsx! {
            { lookup("Operation", "Open operation", "Operation ID", record_text, record_pick, sel, due, section, false) }
            if let Some(id) = &record_open {
                div { key: "proj-operation-record-{id}-{record_section}",
                    OperationRecordView { id: id.clone(), section: record_section }
                }
            }
        },
        Screen::RoutineRecord => rsx! {
            { lookup("Routine", "Open routine", "Routine ID", record_text, record_pick, sel, due, section, false) }
            if let Some(id) = &record_open {
                div { key: "proj-routine-record-{id}-{record_section}",
                    RoutineRecordView { id: id.clone(), section: record_section }
                }
            }
        },
        Screen::WorkFlowRecord => rsx! {
            { lookup("Work record", "Open work record", "Work ID", record_text, record_pick, sel, due, section, false) }
            if let Some(id) = &record_open {
                div { key: "proj-workflow-record-{id}-{record_section}",
                    WorkFlowRecordView { id: id.clone(), section: record_section }
                }
            }
        },
        Screen::WorkQueue => rsx! {
            div { key: "{Screen::WorkQueue.key()}",
                WorkQueueView { slug: slug.clone() }
            }
        },
        Screen::Workers => rsx! {
            { lookup("Workers", "Open worker", "Person ID", worker_text, worker_pick, sel, due, section, true) }
            div { key: "proj-workers-{person_now}-{worker_account_text}",
                WorkersView { port: view.clone(), slug: slug.clone(), person: person_now.clone(), account: worker_sel.account.clone() }
            }
        },
        Screen::RoleChoice => rsx! {
            match &role_now {
                Some(role) if role.company == scope.context.company() => rsx! {
                    div { key: "{active.key()}-{role_stamp}-{role.company}-{role.next}-{role.changed}",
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
                    onclick: move |_| {
                        drawer.set(None);
                        screen.set(tab);
                    },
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
        Entry, Gate, Link, RoleEntry, Screen, Target, Wsel, account_login_href, clean_id,
        clean_pick, clean_wid, entry_for, evidence_upload_ok, gate, id_ok, keep_picked, launch_entry, launch_next,
        login_expired, login_next, login_path, pane_for, pick_ok, port_scope, role_row_key,
        route_sync, same_role, section_of, seeded_selection,
        sync_target, wid_ok, worker_selection_ok,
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
    fn evidence_upload_guard_allows_only_same_base_evidence_content_paths() {
        let base = "https://acme.example.test";
        let set_scoped = "https://acme.example.test/api/v1/holdings/acme/attachment-sets/set-1/uploads/intent-1/content";
        assert!(evidence_upload_ok(base, set_scoped));
        assert!(evidence_upload_ok(
            base,
            "https://acme.example.test/api/v1/holdings/acme/uploads/intent-1/content"
        ));
        assert!(evidence_upload_ok(
            "",
            "/api/v1/holdings/acme/attachment-sets/set-1/uploads/intent-1/content"
        ));
        for denied in [
            "https://evil.example.test/api/v1/holdings/acme/attachment-sets/set-1/uploads/intent-1/content",
            "https://acme.example.test/api/v1/holdings/acme/attachment-sets/set-1/uploads/intent-1/content?x=1",
            "https://acme.example.test/api/v1/holdings/acme/attachment-sets/set-1/uploads/intent-1/content#x",
            "https://acme.example.test/api/v1/holdings/acme/attachment-sets/set-1/uploads/../content",
            "https://acme.example.test/api/v1/holdings/acme/attachment-sets/set-1/uploads/%2e%2e/content",
            "https://acme.example.test/api/v1/holdings/acme/learning/courses",
        ] {
            assert!(!evidence_upload_ok(base, denied), "{denied}");
        }
        let source = include_str!("projects.rs");
        let start = source.find("pub fn ProjectsStandalone").expect("mount");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let mount = &source[start..tests_at];
        assert!(mount.contains(".with_upload_transport(apps_bytes(scope.base.clone()))"));
        assert!(mount.contains("projects_upload_transport(&scope.base)"));
        assert!(mount.contains("http = http.with_upload_transport(bytes);"));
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
        assert!(!wid_ok("."));
        assert!(!wid_ok(".."));
        assert_eq!(clean_wid(".."), None);
        assert!(id_ok("café"));
        assert_eq!(clean_wid("  person-1  ").as_deref(), Some("person-1"));
        assert_eq!(clean_wid("café"), None);
        assert_eq!(clean_wid(&"é".repeat(91)), None);
        assert!(pick_ok("café", false));
        assert!(!pick_ok("café", true));
        assert_eq!(clean_pick("café", false).as_deref(), Some("café"));
        assert_eq!(clean_pick("café", true), None);
        assert_eq!(clean_pick("person-1", true).as_deref(), Some("person-1"));
        assert_eq!(clean_pick("  person-1  ", true).as_deref(), Some("person-1"));
        assert!(!pick_ok("..", true));
        assert!(!pick_ok("person@1", true));
        assert!(!pick_ok("", true));
        assert!(!pick_ok("project 1", false));
        let source = include_str!("projects.rs");
        let lookup_at = source.find("fn lookup(").expect("lookup");
        let after = &source[lookup_at..];
        let end = after.find("#[component]").expect("lookup end");
        let lookup_src = &after[..end];
        assert_eq!(lookup_src.matches("clean_pick(&text.read(), worker)").count(), 2);
        assert!(lookup_src.contains("let ok = pick_ok(&value, worker);"));
        assert!(lookup_src.contains("disabled: !ok"));
        assert_eq!(lookup_src.matches("sel.set(Wsel::default())").count(), 2);
        assert_eq!(lookup_src.matches("if worker {").count(), 2);
        assert!(!lookup_src.contains("clean_id(&text.read())"));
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
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/%61cme/projects-routines/projects".to_owned())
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
        for raw in [
            "/holdings/other/projects-routines/projects",
            "/holdings/%6fther/projects-routines/projects",
            "/holdings/other/projects-routines",
            "/holdings//projects-routines/projects",
            "/holdings/../projects-routines/projects",
            "/holdings/%2e%2e/projects-routines/projects",
            "/holdings/a%2Fb/projects-routines/projects",
            "/holdings/%zz/projects-routines/projects",
            "/projects/other",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "unscoped projects list must fail closed"
            );
        }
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
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/other/projects-routines/projects/p1/wbs".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/%6fther/projects-routines/projects/p1/wbs".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/projects/other/wbs/p1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/projects-routines/projects/p1/wbs?recordSection=tasks"
                        .to_owned()
                )
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/projects/acme/wbs/p1?recordSection=tasks".to_owned())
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
    fn record_slot_deep_link_opens_typed_record_in_matching_workspace() {
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/projects-routines/projects/p1".to_owned())
            ),
            Entry::Link(Link::Record("p1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/projects-routines/projects/p1/overview".to_owned())
            ),
            Entry::Link(Link::Record("p1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/projects-routines/projects/p1/tasks".to_owned())
            ),
            Entry::Link(Link::Section("p1".to_owned(), "tasks"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/projects-routines/projects/p1/wbs".to_owned())
            ),
            Entry::Link(Link::Wbs("p1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/@record/projects-routines/projects/p1?recordSection=tasks"
                        .to_owned()
                )
            ),
            Entry::Link(Link::Section("p1".to_owned(), "tasks"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/branches/main/@record/projects-routines/projects/p1"
                        .to_owned()
                )
            ),
            Entry::Link(Link::Record("p1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/departments/ops/@record/projects-routines/projects/p1"
                        .to_owned()
                )
            ),
            Entry::Link(Link::Record("p1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/branches/main/departments/ops/@record/projects-routines/projects/p1/wbs"
                        .to_owned()
                )
            ),
            Entry::Link(Link::Wbs("p1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/@record/projects-routines/projects/settings/workers/person-1"
                        .to_owned()
                )
            ),
            Entry::Link(Link::Workers(Wsel {
                account: None,
                person: Some("person-1".to_owned())
            }))
        );
        assert_eq!(
            entry_for(
                "northstar",
                Some("/holdings/northstar/@record/projects-routines/projects/p9".to_owned())
            ),
            Entry::Link(Link::Record("p9".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/other/@record/projects-routines/projects/p1".to_owned()
                )
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/@record/@record/projects-routines/projects/p1".to_owned()
                )
            ),
            Entry::Unavailable
        );
        for raw in [
            "/holdings/acme/branches/@record/projects-routines/projects/p1".to_owned(),
            "/holdings/acme/branches/main/departments/@record/projects-routines/projects/p1"
                .to_owned(),
            "/holdings/acme/departments/@record/projects-routines/projects/p1".to_owned(),
            "/holdings/acme/branches/@record/@record/projects-routines/projects/p1".to_owned(),
            "/holdings/acme/branches/main%20desk/projects-routines/projects/p1".to_owned(),
            "/holdings/acme/branches/caf%C3%A9/projects-routines/projects/p1".to_owned(),
            format!(
                "/holdings/acme/branches/{}/projects-routines/projects/p1",
                "x".repeat(181)
            ),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "invalid scope segment must fail closed: {raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/projects-routines/projects/p1/bogus".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/finance/journals/jrn-1".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/projects/@record".to_owned())
            ),
            Entry::Link(Link::Record("@record".to_owned()))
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
                account: Some("acct-1".to_owned()),
                person: Some("person-1".to_owned())
            }))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "{base}/settings/workers/person-1?personId=person-1&accountId=acct-1"
                ))
            ),
            Entry::Link(Link::Workers(Wsel {
                account: Some("acct-1".to_owned()),
                person: Some("person-1".to_owned())
            }))
        );
        for raw in [
            format!("{base}/settings/workers/person-1?accountId=caf%C3%A9"),
            format!("{base}/settings/workers/person-1?accountId=acct-1&accountId=acct-2"),
            format!("{base}/settings/workers/person-1?personId=person-2"),
            format!("{base}/settings/workers/person-1?personId=has%20space"),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw)),
                Entry::Unavailable,
                "malformed or conflicting path workers selection must fail closed"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/projects/acme/workers/person-1?accountId=acct-1".to_owned())
            ),
            Entry::Link(Link::Workers(Wsel {
                account: Some("acct-1".to_owned()),
                person: Some("person-1".to_owned())
            }))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/projects/acme/workers?accountId=caf%C3%A9".to_owned())
            ),
            Entry::Unavailable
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
            format!("{base}/settings/workers?personId=.."),
            format!("{base}/settings/workers?personId=%2e%2e"),
            format!("{base}/settings/workers?accountId=."),
            format!("{base}/settings/workers/.."),
            format!("{base}/settings/workers/%2e"),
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
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some(format!("{base}/handoffs"))),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some(format!("{base}/attachments"))),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some(format!("{base}/actuals"))),
            Entry::Link(Link::Section("p1".to_owned(), "actuals"))
        );
        assert_eq!(
            entry_for("acme", Some(format!("{base}/hand%6fffs"))),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some(format!("{base}/milestones"))),
            Entry::Link(Link::Milestones("p1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some(format!("{base}?recordSection=handoffs"))),
            Entry::Unavailable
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
            format!("{base}?recordSection%zz=tasks"),
            format!("{base}?%zz=x&recordSection=tasks"),
            format!("{base}/milestones?%zz=x"),
            "/projects/acme/record/p1?recordSection%zz=tasks".to_owned(),
            "/holdings/other/projects-routines/projects/p1/tasks".to_owned(),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "bad record section must fail closed: {raw}"
            );
        }
        assert_eq!(
            pane_for(&entry_for(
                "acme",
                Some(format!("{base}/structure?recordSection=structure"))
            )),
            Some(Screen::Projects)
        );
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
        assert!(production.contains("record_link_of(&raw)"));
    }

    #[test]
    fn branch_scoped_detail_links_keep_exact_view_selection() {
        let direct = "/holdings/acme/projects-routines/projects/p1";
        let branch = "/holdings/acme/branches/main-desk/projects-routines/projects/p1";
        let dept = "/holdings/acme/departments/ops/projects-routines/projects/p1";
        let branch_dept =
            "/holdings/acme/branches/main-desk/departments/ops/projects-routines/projects/p1";
        assert_eq!(
            entry_for("acme", Some(branch.to_owned())),
            Entry::Link(Link::Record("p1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some(format!("{branch_dept}/tasks"))),
            Entry::Link(Link::Section("p1".to_owned(), "tasks"))
        );
        assert_eq!(
            entry_for("acme", Some(format!("{dept}/wbs"))),
            Entry::Link(Link::Wbs("p1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some(format!("{branch}?view=tasks"))),
            Entry::Link(Link::Section("p1".to_owned(), "tasks"))
        );
        assert_eq!(
            entry_for("acme", Some(format!("{direct}?view=actuals"))),
            Entry::Link(Link::Section("p1".to_owned(), "actuals"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("{direct}/documents?view=documents"))
            ),
            Entry::Link(Link::Section("p1".to_owned(), "documents"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("{branch}/tasks/new?dueDate=2026-01-15"))
            ),
            Entry::Link(Link::TaskNew(
                "p1".to_owned(),
                Some("2026-01-15".to_owned())
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/branches/main-desk/projects-routines/tasks/new?projectId=p9&dueDate=2026-01-15"
                        .to_owned()
                )
            ),
            Entry::Link(Link::StaffTaskNew(
                Some("p9".to_owned()),
                Some("2026-01-15".to_owned())
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/branches/main-desk/projects-routines/projects/settings/workers?personId=person-1"
                        .to_owned()
                )
            ),
            Entry::Link(Link::Workers(Wsel {
                account: None,
                person: Some("person-1".to_owned())
            }))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/projects/acme/record/p1?view=structure".to_owned())
            ),
            Entry::Link(Link::Section("p1".to_owned(), "structure"))
        );
        assert_eq!(
            route_sync(
                &Some(Entry::Link(Link::Record("p1".to_owned()))),
                &entry_for("acme", Some(format!("{branch}?view=tasks")))
            ),
            Some(Target {
                screen: Screen::Record,
                id: Some("p1".to_owned()),
                workers: Wsel::default(),
                due: None,
                section: "tasks",
            })
        );
        for raw in [
            format!("{direct}?view=bogus"),
            format!("{direct}?view="),
            format!("{direct}?view=handoffs"),
            format!("{direct}?view=tasks&view=tasks"),
            format!("{direct}?view=%zz"),
            format!("{direct}/tasks?view=structure"),
            format!("{direct}?recordSection=structure&view=tasks"),
            format!("{direct}/wbs?view=tasks"),
            format!("{direct}/tasks/new?view=tasks"),
            format!("{branch}?view=bogus"),
            "/projects/acme/record/p1?view=bogus".to_owned(),
            "/projects/acme/milestones/p1?view=tasks".to_owned(),
            "/holdings/acme/branches/%2e%2e/projects-routines/projects/p1".to_owned(),
            "/holdings/acme/branches/a%2Fb/projects-routines/projects/p1".to_owned(),
            "/holdings/acme/branches/%zz/projects-routines/projects/p1".to_owned(),
            "/holdings/acme/departments/%2e/projects-routines/projects/p1".to_owned(),
            "/holdings/other/branches/main-desk/projects-routines/projects/p1".to_owned(),
            "/holdings/acme/branches/main-desk/projects-routines/projects/p1/bogus".to_owned(),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "invalid selector must fail closed: {raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/branches/main-desk".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/branches/main-desk/finance".to_owned())
            ),
            Entry::Nav
        );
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
    fn back_forward_record_id_change_resyncs_before_render() {
        let base = "/holdings/acme/projects-routines/projects";
        let first = entry_for("acme", Some(format!("{base}/p1")));
        let second = entry_for("acme", Some(format!("{base}/p2")));
        assert_eq!(
            route_sync(&Some(first.clone()), &second),
            Some(target(Screen::Record, Some("p2")))
        );
        assert_eq!(
            route_sync(&Some(second), &first),
            Some(target(Screen::Record, Some("p1")))
        );
        let source = include_str!("projects.rs");
        let start = source.find("pub fn ProjectsStandalone").expect("mount");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let mount = &source[start..tests_at];
        let sync_at = mount
            .find("let seen_now = seen_entry.read().clone();")
            .expect("render-time route resync");
        let active_at = mount.find("let active = *screen.read();").expect("active");
        assert!(sync_at < active_at);
        assert!(mount.contains("picked.set(target.id.clone());"));
        assert!(!mount.contains("let effect_entry = entry.clone();"));
    }

    #[test]
    fn worker_and_record_picks_never_overwrite_selected_project() {
        assert_eq!(
            sync_target(&Entry::Link(Link::Workers(Wsel {
                account: Some("acct-1".to_owned()),
                person: Some("person-9".to_owned()),
            }))),
            Target {
                screen: Screen::Workers,
                id: Some("person-9".to_owned()),
                workers: Wsel {
                    account: Some("acct-1".to_owned()),
                    person: Some("person-9".to_owned()),
                },
                due: None,
                section: "overview",
            }
        );
        assert_eq!(
            sync_target(&Entry::Link(Link::StaffTask(
                "task-9".to_owned(),
                "overview"
            ))),
            Target {
                screen: Screen::StaffTaskRecord,
                id: Some("task-9".to_owned()),
                workers: Wsel::default(),
                due: None,
                section: "overview",
            }
        );
        let source = include_str!("projects.rs");
        let start = source.find("pub fn ProjectsStandalone").expect("mount");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let mount = &source[start..tests_at];
        assert!(mount.contains("let mut worker_pick = use_signal"));
        assert!(mount.contains("let mut record_pick = use_signal"));
        assert!(mount.contains("let mut worker_text = use_signal"));
        assert!(mount.contains("let mut record_text = use_signal"));
        assert!(mount.contains("worker_text.set(target.id.clone().unwrap_or_default());"));
        assert!(mount.contains("record_text.set(target.id.clone().unwrap_or_default());"));
        assert!(mount.contains("worker_pick.set(target.id.clone());"));
        assert!(mount.contains("record_pick.set(target.id.clone())"));
        assert!(mount.contains("picked.set(target.id.clone());"));
        assert!(mount.contains("worker_pick.set(None);"));
        assert!(mount.contains("record_pick.set(None);"));
        assert!(mount.contains("let person_now = worker_open.clone().unwrap_or_default();"));
        for literal in [
            "lookup(\"Workers\", \"Open worker\", \"Person ID\", worker_text, worker_pick, sel, due, section, true)",
            "lookup(\"Staff task\", \"Open staff task\", \"Task ID\", record_text, record_pick, sel, due, section, false)",
            "lookup(\"Operation\", \"Open operation\", \"Operation ID\", record_text, record_pick, sel, due, section, false)",
            "lookup(\"Routine\", \"Open routine\", \"Routine ID\", record_text, record_pick, sel, due, section, false)",
            "lookup(\"Work record\", \"Open work record\", \"Work ID\", record_text, record_pick, sel, due, section, false)",
            "lookup(\"Project record\", \"Open project\", \"Project ID\", text, picked, sel, due, section, false)",
        ] {
            assert!(mount.contains(literal), "separate pick lookup required: {literal}");
        }
        assert_eq!(mount.matches("if let Some(id) = &record_open").count(), 4);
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
        for changed in [
            held.clone().with_module("ops"),
            held.clone().with_destination("ops"),
        ] {
            assert!(!same_role(Some(&held), Some(&changed)));
            assert_eq!(
                keep_picked(Some(&held), Some(&changed), Some("p1".to_owned())),
                None
            );
        }
        assert!(same_role(
            Some(&held),
            Some(&held.clone().with_proof("proof-b"))
        ));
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
        assert!(mount.contains("worker_text.set(String::new())"));
        assert!(mount.contains("record_text.set(String::new())"));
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
        assert_eq!(mount.matches("return sign_in_required(&stand.slug, raw);").count(), 2);
        let sign_in_at = mount
            .rfind("return sign_in_required(&stand.slug, raw);")
            .expect("sign-in gate");
        assert!(gate_at < sign_in_at && sign_in_at < port);
        assert!(source.contains("fn sign_in_required(slug: &str, raw: Option<String>)"));
        assert!(source.contains("\"Sign in required\""));
        assert!(mount.contains("TasksView"));
        assert!(mount.contains("WorkersView"));
        assert!(mount.contains("Person ID"));
    }

    #[test]
    fn home_view_delegates_to_owner_keyed_projects_root() {
        let source = include_str!("projects.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains(
            "fn HomeView(port: Port, slug: String) -> Element {\n    ProjectsRoot(port.0, slug)\n}"
        ));
        assert!(
            !production.contains("ProjectsHome"),
            "launcher must not call ProjectsHome directly; ProjectsRoot owns the keyed remount"
        );
        assert_eq!(production.matches("ProjectsRoot(port.0, slug)").count(), 1);
        let start = source.find("pub fn ProjectsStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert!(mount.contains("HomeView { port: view.clone(), slug: slug.clone() }"));
        assert!(mount.contains(".with_context(scope.context.clone())"));
        assert!(mount.contains("class: \"fx-drawer\""));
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
        let raw_at = mount
            .find("let raw_now = raw_route(&stand.slug);")
            .expect("raw_now");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_now)")
            .expect("entry");
        assert!(hook_at < gate_at && gate_at < raw_at && raw_at < entry_at);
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
    fn role_choice_remounts_when_port_or_entry_context_changes() {
        let source = include_str!("projects.rs");
        let start = source.find("pub fn ProjectsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("Arc::as_ptr(&role_port)"));
        assert!(mount.contains(
            "key: \"{active.key()}-{role_stamp}-{role.company}-{role.next}-{role.changed}\""
        ));
        let role_at = mount.find("RoleChoiceView").expect("role view");
        let key_at = mount
            .find("\"{active.key()}-{role_stamp}-{role.company}-{role.next}-{role.changed}\"")
            .expect("role mount key");
        assert!(key_at < role_at);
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

    #[test]
    fn valid_account_worker_link_opens_screen_and_invalid_selection_fails_closed() {
        let entry = entry_for(
            "acme",
            Some(
                "/holdings/acme/projects-routines/projects/settings/workers?accountId=acct-1"
                    .to_owned(),
            ),
        );
        let Entry::Link(Link::Workers(sel)) = &entry else {
            panic!("valid account worker link must resolve to workers");
        };
        assert!(worker_selection_ok(
            sel.person.as_deref().unwrap_or_default(),
            sel.account.as_deref()
        ));
        assert_eq!(sync_target(&entry).screen, Screen::Workers);
        assert!(worker_selection_ok("", Some("acct-1")));
        assert!(worker_selection_ok("person-1", Some("acct-1")));
        assert!(worker_selection_ok("person-1", None));
        assert!(worker_selection_ok("", None));
        assert!(!worker_selection_ok("has space", None));
        assert!(!worker_selection_ok("has space", Some("acct-1")));
        assert!(!worker_selection_ok("person-1", Some("has space")));
        assert!(!worker_selection_ok("person-1", Some("café")));
        assert!(!worker_selection_ok("", Some("")));
        let source = include_str!("projects.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("worker_selection_ok(&person, account.as_deref())"));
        assert!(production.contains("ProjectWorkers(seeded, slug, person)"));
        assert!(production.contains("seeded_selection(&self.account, &self.person, selection)"));
        assert!(!production.contains("account selection that cannot be applied here yet"));
        let both_account = Some("acct-1".to_owned());
        let both_person = Some("person-1".to_owned());
        assert_eq!(
            seeded_selection(
                &both_account,
                &both_person,
                &erpx_projects_product_ui::WorkerSelection {
                    account_id: None,
                    person_id: Some("person-1".to_owned()),
                },
            ),
            erpx_projects_product_ui::WorkerSelection {
                account_id: Some("acct-1".to_owned()),
                person_id: Some("person-1".to_owned()),
            }
        );
        let other_person = erpx_projects_product_ui::WorkerSelection {
            account_id: None,
            person_id: Some("person-9".to_owned()),
        };
        assert_eq!(
            seeded_selection(&both_account, &both_person, &other_person),
            other_person
        );
        let explicit = erpx_projects_product_ui::WorkerSelection {
            account_id: Some("acct-9".to_owned()),
            person_id: Some("person-1".to_owned()),
        };
        assert_eq!(
            seeded_selection(&both_account, &both_person, &explicit),
            explicit
        );
        assert_eq!(
            seeded_selection(
                &both_account,
                &None,
                &erpx_projects_product_ui::WorkerSelection::default(),
            ),
            erpx_projects_product_ui::WorkerSelection {
                account_id: Some("acct-1".to_owned()),
                person_id: None,
            }
        );
    }

    #[test]
    fn routine_record_links_preserve_holding_record_and_section() {
        let base = "/holdings/acme/projects-routines";
        for (raw, link, screen) in [
            (
                format!("{base}/tasks/t1"),
                Link::StaffTask("t1".to_owned(), "overview"),
                Screen::StaffTaskRecord,
            ),
            (
                format!("{base}/tasks/t1/overview"),
                Link::StaffTask("t1".to_owned(), "overview"),
                Screen::StaffTaskRecord,
            ),
            (
                format!("{base}/tasks/t1?recordSection=overview"),
                Link::StaffTask("t1".to_owned(), "overview"),
                Screen::StaffTaskRecord,
            ),
            (
                format!("{base}/tasks/t1?recordSection=record"),
                Link::StaffTask("t1".to_owned(), "overview"),
                Screen::StaffTaskRecord,
            ),
            (
                format!("{base}/tasks/t1?section=overview"),
                Link::StaffTask("t1".to_owned(), "overview"),
                Screen::StaffTaskRecord,
            ),
            (
                format!("{base}/operations/op1"),
                Link::Operation("op1".to_owned(), "overview"),
                Screen::OperationRecord,
            ),
            (
                format!("{base}/operations/op1/overview?recordSection=overview"),
                Link::Operation("op1".to_owned(), "overview"),
                Screen::OperationRecord,
            ),
            (
                format!("{base}/routines/r1/overview"),
                Link::Routine("r1".to_owned(), "overview"),
                Screen::RoutineRecord,
            ),
            (
                "/holdings/acme/projects-routines/%74asks/t1".to_owned(),
                Link::StaffTask("t1".to_owned(), "overview"),
                Screen::StaffTaskRecord,
            ),
            (
                format!("{base}/tasks/t1/over%76iew"),
                Link::StaffTask("t1".to_owned(), "overview"),
                Screen::StaffTaskRecord,
            ),
            (
                format!("{base}/routines/caf%C3%A9"),
                Link::Routine("café".to_owned(), "overview"),
                Screen::RoutineRecord,
            ),
            (
                "/holdings/%61cme/projects-routines/operations/op1".to_owned(),
                Link::Operation("op1".to_owned(), "overview"),
                Screen::OperationRecord,
            ),
        ] {
            let entry = entry_for("acme", Some(raw.clone()));
            assert_eq!(
                entry,
                Entry::Link(link.clone()),
                "valid routine record link must dispatch typed: {raw}"
            );
            let id = match &link {
                Link::StaffTask(id, _)
                | Link::Operation(id, _)
                | Link::Routine(id, _) => id.as_str(),
                _ => panic!("routine link"),
            };
            assert_eq!(
                sync_target(&entry),
                target(screen, Some(id)),
                "typed routine record must sync screen, record and section: {raw}"
            );
        }
        assert_eq!(
            entry_for(
                "northstar",
                Some("/holdings/northstar/projects-routines/routines/r9".to_owned())
            ),
            Entry::Link(Link::Routine("r9".to_owned(), "overview"))
        );
        assert_eq!(
            route_sync(
                &Some(Entry::Link(Link::StaffTask("t1".to_owned(), "overview"))),
                &Entry::Link(Link::Operation("t1".to_owned(), "overview"))
            ),
            Some(target(Screen::OperationRecord, Some("t1")))
        );
        assert_eq!(
            entry_for("acme", Some(format!("{base}/tasks"))),
            Entry::Link(Link::StaffTasks("all", String::new(), false))
        );
        assert_eq!(
            sync_target(&Entry::Link(Link::StaffTasks(
                "all",
                String::new(),
                false
            ))),
            target(Screen::StaffTasks, None)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("{base}/tasks?queue=todo&q=Inspect&new=task"))
            ),
            Entry::Link(Link::StaffTasks("todo", "Inspect".to_owned(), true))
        );
        assert_eq!(
            entry_for("acme", Some(format!("{base}/tasks?queue=bogus"))),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some(format!("{base}/tasks/new"))),
            Entry::Link(Link::StaffTaskNew(None, None))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("{base}/tasks/%6eew?dueDate=2026-01-15"))
            ),
            Entry::Link(Link::StaffTaskNew(None, Some("2026-01-15".to_owned())))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("{base}/tasks/new?projectId=p1&dueDate=2026-01-15"))
            ),
            Entry::Link(Link::StaffTaskNew(
                Some("p1".to_owned()),
                Some("2026-01-15".to_owned())
            ))
        );
        for raw in [
            format!("{base}/tasks/new?projectId=p1&projectId=p2"),
            format!("{base}/tasks/new?projectId=has%20space"),
            format!("{base}/tasks/new?projectId="),
            format!("{base}/tasks/new?dueDate=a&dueDate=b"),
            format!("{base}/tasks/new?dueDate=has%20space"),
            format!("{base}/tasks/new?dueDate=%zz"),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "malformed staff task seed must fail closed: {raw}"
            );
        }
        assert_eq!(
            sync_target(&Entry::Link(Link::StaffTaskNew(None, None))),
            target(Screen::StaffTaskNew, None)
        );
        assert_eq!(
            sync_target(&Entry::Link(Link::StaffTaskNew(
                Some("p1".to_owned()),
                Some("2026-01-15".to_owned())
            ))),
            Target {
                screen: Screen::StaffTaskNew,
                id: Some("p1".to_owned()),
                workers: Wsel::default(),
                due: Some("2026-01-15".to_owned()),
                section: "overview",
            }
        );
        assert_eq!(
            entry_for("acme", Some(format!("{base}/tasks/new?recordSection=tasks"))),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some(format!("{base}/operations"))),
            Entry::Link(Link::Operations)
        );
        assert_eq!(
            sync_target(&Entry::Link(Link::Operations)),
            target(Screen::Operations, None)
        );
        assert_eq!(
            entry_for("acme", Some(format!("{base}/routines"))),
            Entry::Link(Link::Routines)
        );
        assert_eq!(
            sync_target(&Entry::Link(Link::Routines)),
            target(Screen::Routines, None)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/other/projects-routines/operations".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("{base}/operations?recordSection=tasks"))
            ),
            Entry::Unavailable
        );
        for (raw, expected) in [(format!("{base}/bogus/x1"), Entry::Nav),
            ("/holdings/acme/handbook/h1".to_owned(), Entry::Nav),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                expected,
                "non-record routine navigation must stay unchanged: {raw}"
            );
        }
        assert!(!Screen::all().contains(&Screen::StaffTasks));
        assert!(!Screen::all().contains(&Screen::StaffTaskNew));
        assert!(!Screen::all().contains(&Screen::StaffTaskRecord));
        assert!(!Screen::all().contains(&Screen::OperationRecord));
        assert!(!Screen::all().contains(&Screen::RoutineRecord));
        assert!(!Screen::all().contains(&Screen::Operations));
        assert!(!Screen::all().contains(&Screen::Routines));
        assert_eq!(Screen::Operations.key(), "proj-operations");
        assert_eq!(Screen::Routines.key(), "proj-routines");
        assert_eq!(Screen::Operations.label(), "Operations");
        assert_eq!(Screen::Routines.label(), "Routines");
        assert_eq!(Screen::StaffTasks.key(), "proj-staff-tasks");
        assert_eq!(Screen::StaffTaskNew.key(), "proj-staff-task-new");
        assert_eq!(Screen::StaffTasks.label(), "Staff tasks");
        assert_eq!(Screen::StaffTaskNew.label(), "New staff task");
        assert_eq!(Screen::StaffTaskRecord.key(), "proj-staff-task-record");
        assert_eq!(Screen::OperationRecord.key(), "proj-operation-record");
        assert_eq!(Screen::RoutineRecord.key(), "proj-routine-record");
        assert_eq!(Screen::StaffTaskRecord.label(), "Staff task record");
        assert_eq!(Screen::OperationRecord.label(), "Operation record");
        assert_eq!(Screen::RoutineRecord.label(), "Routine record");
        let source = include_str!("projects.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("StaffTaskList(port.0, slug, queue, initial_query, create_requested)"));
        assert!(production.contains("StaffTaskCompose(port.0, slug, \"new\")"));
        assert!(production.contains("Operations are not available in this app yet."));
        assert!(production.contains("Routines are not available in this app yet."));
        assert!(production.contains("let seeded = project.is_some() || due.is_some()"));
        assert!(production.contains("Enter these values in the form below."));
        assert!(!production.contains("project or due date that cannot be applied here yet"));
        assert!(production.contains("StaffTaskRecord(port.0, slug, id)"));
        assert!(production.contains("HttpAppsPort::new"));
        assert!(production.contains("This record is not available in this app yet."));
        assert!(!production
            .contains("This record is unavailable in your current work scope."));
        let start = source.find("pub fn ProjectsStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        for view in [
            "StaffTasksView",
            "StaffTaskNewView",
            "StaffTaskRecordView",
            "OperationsView",
            "RoutinesView",
            "OperationRecordView",
            "RoutineRecordView",
        ] {
            let view_at = mount.find(view).expect("mounted routine record view");
            assert!(gate_at < view_at, "{view} must mount behind the gate");
            assert!(mount.contains("Screen::"), "routine record screens must mount");
        }
        assert!(mount.contains("Screen::StaffTasks =>"));
        assert!(mount.contains("Screen::StaffTaskNew =>"));
        assert!(mount.contains("Screen::StaffTaskRecord =>"));
        assert!(mount.contains("Screen::Operations =>"));
        assert!(mount.contains("Screen::Routines =>"));
        assert!(mount.contains("Screen::OperationRecord =>"));
        assert!(mount.contains("Screen::RoutineRecord =>"));
    }

    #[test]
    fn routine_record_links_fail_closed_without_nav_bypass() {
        let base = "/holdings/acme/projects-routines";
        for raw in [
            "/holdings/other/projects-routines/tasks/t1".to_owned(),
            "/holdings/other/projects-routines/operations/op1/overview".to_owned(),
            "/holdings/other/projects-routines/routines/r1".to_owned(),
            "/holdings/%6fther/projects-routines/tasks/t1".to_owned(),
            format!("{base}/tasks/"),
            format!("{base}/operations/"),
            format!("{base}/routines/"),
            format!("{base}/tasks/new/overview"),
            format!("{base}/tasks/t1/new"),
            format!("{base}/tasks/t1/history"),
            format!("{base}/operations/op1/tasks"),
            format!("{base}/routines/r1/record"),
            format!("{base}/tasks/t1/Overview"),
            format!("{base}/tasks/t1/overview/extra"),
            format!("{base}/tasks/has space"),
            format!("{base}/operations/a%2Fb"),
            format!("{base}/routines/%zz"),
            format!("{base}/tasks/{}", "x".repeat(181)),
            format!("{base}/tasks/t1?recordSection=bogus"),
            format!("{base}/tasks/t1?recordSection=tasks"),
            format!("{base}/tasks/t1?recordSection=%zz"),
            format!("{base}/tasks/t1/overview?recordSection=tasks"),
            format!("{base}/operations/op1?recordSection=history"),
            format!("{base}/routines/r1?recordSection=overview&recordSection=overview"),
            format!("{base}/tasks/t1?section=tasks"),
            format!("{base}/tasks/t1?section=overview&recordSection=overview"),
            format!("{base}/operations/op1?recordSection=overview&%73ection=overview"),
            format!("{base}/tasks/t1?section%FF=tasks"),
            format!("{base}/tasks/t1?section%zz=overview"),
            format!("{base}/tasks/t1?recordSection%FF=overview"),
            format!("{base}/operations/op1?%FF=overview"),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "denied routine record link must fail closed, never Nav: {raw}"
            );
        }
        assert_eq!(
            entry_for(
                "northstar",
                Some("/holdings/acme/projects-routines/tasks/t1".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/northstar/projects-routines/routines/r9".to_owned())
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn work_flow_record_links_preserve_holding_view_kind_and_section() {
        for (raw, link) in [
            (
                "/holdings/acme/work/routing/request/w1".to_owned(),
                Link::WorkFlow("w1".to_owned(), "request".to_owned(), "routing", "overview"),
            ),
            (
                "/holdings/acme/work/routing/staff_task/w1/overview".to_owned(),
                Link::WorkFlow(
                    "w1".to_owned(),
                    "staff_task".to_owned(),
                    "routing",
                    "overview",
                ),
            ),
            (
                "/holdings/acme/work/routing/request/w1?recordSection=overview".to_owned(),
                Link::WorkFlow("w1".to_owned(), "request".to_owned(), "routing", "overview"),
            ),
            (
                "/holdings/acme/work/routing/request/w1?section=overview".to_owned(),
                Link::WorkFlow("w1".to_owned(), "request".to_owned(), "routing", "overview"),
            ),
            (
                "/holdings/acme/work/department-approvals/expense/e1".to_owned(),
                Link::WorkFlow(
                    "e1".to_owned(),
                    "expense".to_owned(),
                    "department-approvals",
                    "overview",
                ),
            ),
            (
                "/holdings/acme/work/department-approvals/shift_swap/ovr-1/overview?recordSection=overview"
                    .to_owned(),
                Link::WorkFlow(
                    "ovr-1".to_owned(),
                    "shift_swap".to_owned(),
                    "department-approvals",
                    "overview",
                ),
            ),
            (
                "/holdings/acme/work/routing/request/caf%C3%A9".to_owned(),
                Link::WorkFlow(
                    "café".to_owned(),
                    "request".to_owned(),
                    "routing",
                    "overview",
                ),
            ),
            (
                "/holdings/%61cme/work/routing/request/w1".to_owned(),
                Link::WorkFlow("w1".to_owned(), "request".to_owned(), "routing", "overview"),
            ),
            (
                "/holdings/acme/work/%72outing/request/w1".to_owned(),
                Link::WorkFlow("w1".to_owned(), "request".to_owned(), "routing", "overview"),
            ),
            (
                "/holdings/acme/work/routing/re%71uest/w1".to_owned(),
                Link::WorkFlow("w1".to_owned(), "request".to_owned(), "routing", "overview"),
            ),
        ] {
            let entry = entry_for("acme", Some(raw.clone()));
            assert_eq!(
                entry,
                Entry::Link(link.clone()),
                "valid work record link must dispatch typed: {raw}"
            );
            let id = match &link {
                Link::WorkFlow(id, _, _, _) => id.as_str(),
                _ => panic!("work link"),
            };
            assert_eq!(
                sync_target(&entry),
                target(Screen::WorkFlowRecord, Some(id)),
                "typed work record must sync screen, record and section: {raw}"
            );
        }
        assert_eq!(
            entry_for(
                "northstar",
                Some("/holdings/northstar/work/routing/request/w9".to_owned())
            ),
            Entry::Link(Link::WorkFlow(
                "w9".to_owned(),
                "request".to_owned(),
                "routing",
                "overview"
            ))
        );
        assert_eq!(
            route_sync(
                &Some(Entry::Link(Link::WorkFlow(
                    "w1".to_owned(),
                    "request".to_owned(),
                    "routing",
                    "overview"
                ))),
                &Entry::Link(Link::WorkFlow(
                    "w1".to_owned(),
                    "request".to_owned(),
                    "department-approvals",
                    "overview"
                ))
            ),
            Some(target(Screen::WorkFlowRecord, Some("w1")))
        );
        assert_eq!(
            route_sync(
                &Some(Entry::Link(Link::WorkFlow(
                    "w1".to_owned(),
                    "request".to_owned(),
                    "routing",
                    "overview"
                ))),
                &Entry::Link(Link::WorkFlow(
                    "w1".to_owned(),
                    "request".to_owned(),
                    "routing",
                    "overview"
                ))
            ),
            None
        );
        for raw in [
            "/holdings/acme/work".to_owned(),
            "/holdings/acme/work/routing".to_owned(),
            "/holdings/acme/work/department-approvals".to_owned(),
            "/holdings/acme/work/bogus".to_owned(),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Nav,
                "non-record work navigation must stay unchanged: {raw}"
            );
        }
        assert!(!Screen::all().contains(&Screen::WorkFlowRecord));
        assert_eq!(Screen::WorkFlowRecord.key(), "proj-workflow-record");
        assert_eq!(Screen::WorkFlowRecord.label(), "Work record");
        let source = include_str!("projects.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("Work record unavailable"));
        assert!(!production.contains("department approver"));
        assert!(!production.contains("Decision on behalf"));
        let start = source.find("pub fn ProjectsStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let view_at = mount.find("WorkFlowRecordView").expect("mounted work record view");
        assert!(gate_at < view_at, "WorkFlowRecordView must mount behind the gate");
        assert!(mount.contains("Screen::WorkFlowRecord =>"));
    }

    #[test]
    fn work_flow_record_links_fail_closed_without_nav_bypass() {
        for raw in [
            "/holdings/other/work/routing/request/w1".to_owned(),
            "/holdings/other/work/department-approvals/expense/e1".to_owned(),
            "/holdings/%6fther/work/routing/request/w1".to_owned(),
            "/holdings/acme/work/routing/request".to_owned(),
            "/holdings/acme/work/routing/request/".to_owned(),
            "/holdings/acme/work/department-approvals/expense".to_owned(),
            "/holdings/acme/work/bogus/request/w1".to_owned(),
            "/holdings/acme/work/Routing/request/w1".to_owned(),
            "/holdings/acme/work/routing/request/w1/history".to_owned(),
            "/holdings/acme/work/routing/request/w1/record".to_owned(),
            "/holdings/acme/work/routing/request/w1/Overview".to_owned(),
            "/holdings/acme/work/routing/request/w1/overview/extra".to_owned(),
            "/holdings/acme/work/routing//w1".to_owned(),
            "/holdings/acme/work/routing/%zz/w1".to_owned(),
            "/holdings/acme/work/routing/has%20space/w1".to_owned(),
            "/holdings/acme/work/routing/a%2Fb/w1".to_owned(),
            "/holdings/acme/work/routing/request/has space".to_owned(),
            "/holdings/acme/work/routing/request/a%2Fb".to_owned(),
            "/holdings/acme/work/routing/request/%zz".to_owned(),
            format!("/holdings/acme/work/routing/request/{}", "x".repeat(181)),
            format!("/holdings/acme/work/routing/{}/w1", "x".repeat(181)),
            "/holdings/acme/work/routing/request/w1?recordSection=bogus".to_owned(),
            "/holdings/acme/work/routing/request/w1?recordSection=tasks".to_owned(),
            "/holdings/acme/work/routing/request/w1?recordSection=%zz".to_owned(),
            "/holdings/acme/work/routing/request/w1/overview?recordSection=tasks".to_owned(),
            "/holdings/acme/work/department-approvals/expense/e1?recordSection=history"
                .to_owned(),
            "/holdings/acme/work/routing/request/w1?recordSection=overview&recordSection=overview"
                .to_owned(),
            "/holdings/acme/work/routing/request/w1?section=tasks".to_owned(),
            "/holdings/acme/work/routing/request/w1?section=overview&recordSection=overview"
                .to_owned(),
            "/holdings/acme/work/routing/request/w1?section%FF=tasks".to_owned(),
            "/holdings/acme/work/routing/request/w1?section%zz=overview".to_owned(),
            "/holdings/acme/work/routing/request/w1?recordSection%FF=overview".to_owned(),
            "/holdings/acme/work/department-approvals/expense/e1?%FF=overview".to_owned(),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "denied work record link must fail closed, never Nav: {raw}"
            );
        }
        assert_eq!(
            entry_for(
                "northstar",
                Some("/holdings/acme/work/routing/request/w1".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/northstar/work/routing/request/w9".to_owned())
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn canonical_requests_and_staff_tasks_dispatch_typed() {
        for raw in [
            "/holdings/acme/staff-tasks".to_owned(),
            "/holdings/%61cme/staff-tasks".to_owned(),
            "/holdings/acme/staff-tasks?recordSection=overview".to_owned(),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Link(Link::StaffTasks("all", String::new(), false)),
                "canonical staff task list must dispatch typed: {raw}"
            );
        }
        assert_eq!(
            sync_target(&Entry::Link(Link::StaffTasks("all", String::new(), false))),
            target(Screen::StaffTasks, None)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/staff-tasks/".to_owned())
            ),
            Entry::Link(Link::StaffTasks("all", String::new(), false))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/staff-tasks?queue=waiting&q=Dock+check&new=task".to_owned())
            ),
            Entry::Link(Link::StaffTasks(
                "waiting",
                "Dock check".to_owned(),
                true
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/staff-tasks?queue=bogus".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/staff-tasks?token=x".to_owned())
            ),
            Entry::Unavailable
        );
        for raw in [
            "/holdings/acme/requests".to_owned(),
            "/holdings/%61cme/requests".to_owned(),
            "/holdings/acme/requests?section=overview".to_owned(),
            "/holdings/acme/work?type=service_request".to_owned(),
            "/holdings/%61cme/work?type=service_request".to_owned(),
            "/holdings/acme/work?type=service%5frequest".to_owned(),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Link(Link::WorkQueue),
                "requests redirect target must dispatch typed: {raw}"
            );
        }
        assert_eq!(
            sync_target(&Entry::Link(Link::WorkQueue)),
            target(Screen::WorkQueue, None)
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/work".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/work?type=staff_task".to_owned())
            ),
            Entry::Nav
        );
        for raw in [
            "/holdings/other/staff-tasks".to_owned(),
            "/holdings/other/requests".to_owned(),
            "/holdings/other/work?type=service_request".to_owned(),
            "/holdings/%6fther/staff-tasks".to_owned(),
            "/holdings/acme/staff-tasks/new".to_owned(),
            "/holdings/acme/staff-tasks/t1".to_owned(),
            "/holdings/acme/requests/new".to_owned(),
            "/holdings/acme/requests/r1".to_owned(),
            "/holdings/acme/staff-tasks?recordSection=tasks".to_owned(),
            "/holdings/acme/requests?recordSection=bogus".to_owned(),
            "/holdings/acme/work?type=service_request&recordSection=tasks".to_owned(),
            "/holdings/acme/work?type=service_request&type=service_request".to_owned(),
            "/holdings/acme/work?type=%zz".to_owned(),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "denied canonical work link must fail closed, never Nav: {raw}"
            );
        }
        assert_eq!(
            entry_for(
                "northstar",
                Some("/holdings/acme/staff-tasks".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "northstar",
                Some("/holdings/acme/work?type=service_request".to_owned())
            ),
            Entry::Unavailable
        );
        assert!(!Screen::all().contains(&Screen::WorkQueue));
        assert_eq!(Screen::WorkQueue.key(), "proj-work-queue");
        assert_eq!(Screen::WorkQueue.label(), "Work queue");
        let source = include_str!("projects.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("StaffTaskList(port.0, slug, queue, initial_query, create_requested)"));
        assert!(production.contains("Work queue unavailable"));
        assert!(production.contains("Work items are not available in this app yet."));
        let start = source.find("pub fn ProjectsStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let view_at = mount.find("WorkQueueView").expect("mounted work queue view");
        assert!(gate_at < view_at, "WorkQueueView must mount behind the gate");
        assert!(mount.contains("Screen::WorkQueue =>"));
    }

    #[test]
    fn record_entries_open_drawer_over_the_filtered_list_and_close_to_it() {
        assert_eq!(
            pane_for(&Entry::Link(Link::Record("p1".to_owned()))),
            Some(Screen::Projects)
        );
        assert_eq!(
            pane_for(&Entry::Link(Link::Section("p1".to_owned(), "tasks"))),
            Some(Screen::Projects)
        );
        assert_eq!(
            pane_for(&Entry::Link(Link::Section("p1".to_owned(), "handoff"))),
            Some(Screen::Projects)
        );
        assert_eq!(
            pane_for(&entry_for(
                "acme",
                Some("/projects/acme/record/p1".to_owned())
            )),
            Some(Screen::Projects)
        );
        assert_eq!(
            pane_for(&entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/projects/p1/tasks".to_owned())
            )),
            Some(Screen::Projects)
        );
        assert_eq!(
            pane_for(&entry_for(
                "acme",
                Some("/holdings/other/projects-routines/projects/p1".to_owned())
            )),
            None
        );
        assert_eq!(pane_for(&Entry::List), None);
        assert_eq!(pane_for(&Entry::Nav), None);
        assert_eq!(pane_for(&Entry::Unavailable), None);
        assert_eq!(
            pane_for(&Entry::Link(Link::Milestones("p1".to_owned()))),
            None
        );
        assert_eq!(pane_for(&Entry::Link(Link::Tasks("p1".to_owned()))), None);
        assert_eq!(
            pane_for(&Entry::Link(Link::Workers(Wsel::default()))),
            None
        );
        let source = include_str!("projects.rs");
        assert!(source.contains("fn pane_for(entry: &Entry) -> Option<Screen>"));
        let start = source.find("pub fn ProjectsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("let mut drawer = use_signal(|| pane_for(&entry));"));
        assert!(mount.contains("drawer.set(pane);"));
        assert!(mount.contains("defer_focus(DRAWER_CLOSE_ID)"));
        assert_eq!(mount.matches("autofocus: true").count(), 1);
        assert_eq!(mount.matches("id: DRAWER_CLOSE_ID").count(), 1);
        assert_eq!(mount.matches("id: DRAWER_BACK_ID").count(), 1);
        assert_eq!(mount.matches("id: DRAWER_FOOT_ID").count(), 1);
        assert_eq!(mount.matches("NamedKey::Tab").count(), 1);
        assert_eq!(mount.matches("evt.prevent_default()").count(), 1);
        assert_eq!(mount.matches("cycle_drawer_focus(").count(), 1);
        assert!(mount.contains(
            "cycle_drawer_focus(evt.modifiers().contains(Modifiers::SHIFT));"
        ));
        assert!(!mount.contains("drawer_focus.set"));
        assert!(!mount.contains("let mut drawer_focus"));
        assert!(!mount.contains("trap_next"));
        assert!(!mount.contains("targets.push"));
        assert!(source.contains("document.activeElement"));
        assert!(source.contains("aside.fx-drawer"));
        assert!(source.contains("querySelectorAll"));
        assert!(source.contains("(i+1)%n"));
        assert!(source.contains("(i-1+n)%n"));
        assert!(source.contains("getElementById(__ID__)"));
        assert!(source.contains("q(\"#proj-search:not([disabled])\")"));
        assert!(source.contains("q(\".proj-root .proj-btn:not([disabled])\")"));
        assert!(source.contains("q(\".proj-tab:not([disabled])\")"));
        assert!(
            source.find("q(\"#proj-search:not([disabled])\")").expect("search fallback")
                < source
                    .find("q(\".proj-root .proj-btn:not([disabled])\")")
                    .expect("retry fallback")
                && source
                    .find("q(\".proj-root .proj-btn:not([disabled])\")")
                    .expect("retry fallback")
                    < source
                        .find("q(\".proj-tab:not([disabled])\")")
                        .expect("tab fallback")
        );
        assert_eq!(mount.matches("defer_focus(\"proj-search\")").count(), 4);
        assert!(mount.contains("class: \"fx-backdrop\""));
        assert!(mount.contains("class: \"fx-drawer\""));
        assert!(mount.contains("role: \"dialog\""));
        assert!(mount.contains("aria_modal: \"true\""));
        assert!(mount.contains("NamedKey::Escape"));
        assert!(mount.contains("screen.set(Screen::Projects);"));
        assert!(mount.contains("picked.set(None);"));
        assert!(mount.contains("section.set(\"overview\");"));
        assert!(mount.contains("\"Back to projects\""));
        assert!(mount.contains("erpx_ui::safe_nav_href(&href).then_some(href)"));
        assert!(mount.contains("projects_root_href(&slug)"));
        assert!(mount.contains("record_drawer"));
        assert_eq!(
            mount
                .matches("ProjectsView { port: view.clone(), slug: slug.clone() }")
                .count(),
            2
        );
        assert!(mount.contains(
            "RecordView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: record_section }"
        ));
        let chips_at = mount.find("for tab in Screen::all()").expect("chips");
        let chips = &mount[chips_at..];
        assert!(chips.contains("drawer.set(None);"));
        assert!(
            chips.find("drawer.set(None);").expect("chip clears drawer")
                < chips.find("screen.set(tab)").expect("chip sets screen")
        );
        let unavailable_at = mount
            .find("entry == Entry::Unavailable")
            .expect("unavailable");
        assert!(!mount.contains("proj-projects-drawer-list"));
        let key_at: Vec<usize> = mount
            .match_indices("key: \"{Screen::Projects.key()}\"")
            .map(|(index, _)| index)
            .collect();
        assert_eq!(key_at.len(), 2);
        let drawer_at = mount.find("class: \"fx-drawer\"").expect("drawer");
        let port_at = mount.find("HttpProjectsPort::new").expect("scoped port");
        assert!(unavailable_at < drawer_at);
        assert!(port_at < drawer_at);
        assert!(key_at[0] < key_at[1]);
        assert!(key_at[1] < drawer_at);
    }

    #[test]
    fn login_alias_is_exact_and_reaches_the_form_without_a_scope() {
        assert!(login_path(Some("/login")));
        assert!(login_path(Some("/login?reason=sign_in")));
        assert!(login_path(Some(
            "/login?next=%2Fprojects%2Facme%2Frecord%2Fp1#top"
        )));
        assert!(login_path(Some("/login?connection=not-a-directory")));
        for route in [
            "/login/",
            "/loginx",
            "/login/extra",
            "/LOGIN",
            "/projects/acme/login",
            "/projects/other/login",
            "/holdings/acme/login",
            "/holdings/other/projects-routines/projects/p1",
        ] {
            assert!(!login_path(Some(route)), "{route}");
        }
        assert!(!login_path(None));
        let source = include_str!("projects.rs");
        let start = source.find("pub fn ProjectsStandalone").expect("mount");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let mount = &source[start..tests_at];
        let login_at = mount.find("login_path(raw.as_deref())").expect("login alias");
        let gate_at = mount.find("let Gate::Open(context) = opened").expect("gate");
        let port_at = mount.find("HttpProjectsPort::new").expect("port");
        assert!(login_at < gate_at && gate_at < port_at);
        assert!(mount.contains("return sign_in_required(&stand.slug, raw);"));
        assert!(source.contains("fn sign_in_required(slug: &str, raw: Option<String>)"));
        assert!(source.contains("account_login_href(slug, next)"));
        assert!(source.contains("crate::select::account_origin()"));
        assert!(source.contains("erpx_ui::live_front_access(&origin)"));
    }

    #[test]
    fn login_alias_unwraps_next_and_marks_session_expired() {
        let signed_in = "/login?reason=sign_in&next=%2Fprojects%2Facme%2Frecord%2Fp1";
        assert_eq!(
            login_next(Some(signed_in)).as_deref(),
            Some("/projects/acme/record/p1")
        );
        assert_eq!(login_expired(Some(signed_in)), Some(true));
        assert_eq!(
            login_next(Some("/login?next=%2Fprojects%2Facme&reason=sign_in")).as_deref(),
            Some("/projects/acme")
        );
        assert_eq!(
            login_next(Some("/login?next=%2Fprojects%2Facme#top")).as_deref(),
            Some("/projects/acme")
        );
        assert_eq!(
            login_next(Some("/login?n%65xt=%2Fprojects%2Facme")).as_deref(),
            Some("/projects/acme")
        );
        assert_eq!(
            login_next(Some("/login?next=%2Fprojects%2Facme%23top")).as_deref(),
            Some("/projects/acme#top")
        );
        assert_eq!(
            login_next(Some("/login?next=%2Fprojects%2Facme%3FrecordSection%3Dtasks"))
                .as_deref(),
            Some("/projects/acme?recordSection=tasks")
        );
        assert_eq!(
            login_next(Some("/projects/acme/record/p1")).as_deref(),
            Some("/projects/acme/record/p1")
        );
        assert_eq!(login_expired(Some("/projects/acme?reason=sign_in")), None);
        assert_eq!(login_next(Some("/login")), None);
        assert_eq!(login_next(Some("/login?reason=sign_in")), None);
        assert_eq!(login_next(Some("/login?next=")), None);
        assert_eq!(login_next(Some("/login#next=%2Fprojects%2Facme")), None);
        assert_eq!(
            login_next(Some("/login?next=%2Fprojects%2Facme&next=%2Flogin")),
            None
        );
        assert_eq!(
            login_expired(Some("/login?reason=sign_in&reason=other&next=%2Fprojects%2Facme")),
            None
        );
        assert_eq!(login_expired(Some("/login?reason=other")), None);
        assert_eq!(login_expired(Some("/login")), None);
        assert_eq!(login_next(None), None);
        assert_eq!(login_expired(None), None);
        assert_eq!(
            login_next(Some("/login?next=https%3A%2F%2Fevil.example%2Flogin")).as_deref(),
            Some("https://evil.example/login")
        );
        let blocked = login_next(Some(
            "/login?next=%2Flogin%3Fnext%3D%252Fprojects%252Facme",
        ));
        assert_eq!(blocked.as_deref(), Some("/login?next=%2Fprojects%2Facme"));
        assert_eq!(
            account_login_href("acme", blocked),
            "https://account-dev-erpx.jesadakorn.com/login"
        );
    }

    #[test]
    fn account_login_href_carries_only_validated_projects_returns() {
        let origin = crate::select::ACCOUNT_ORIGIN;
        assert_eq!(gate(None), Gate::SignInRequired);
        assert_eq!(
            account_login_href("acme", Some("/projects/acme/record/p1".to_owned())),
            format!("{origin}/login?next=/projects/acme/record/p1")
        );
        assert_eq!(
            account_login_href(
                "acme",
                Some("/projects/acme/record/p1?recordSection=tasks".to_owned())
            ),
            format!("{origin}/login?next=/projects/acme/record/p1%3FrecordSection%3Dtasks")
        );
        assert_eq!(
            account_login_href(
                "acme",
                login_next(Some("/login?next=%2Fprojects%2Facme%2Frecord%2Fp1"))
            ),
            format!("{origin}/login?next=/projects/acme/record/p1")
        );
        assert_eq!(
            account_login_href(
                "acme",
                Some("/holdings/acme/projects-routines/projects/p1".to_owned())
            ),
            format!("{origin}/login?next=/holdings/acme/projects-routines/projects/p1")
        );
        for rejected in [
            None,
            Some(String::new()),
            Some("https://evil.example/login".to_owned()),
            Some("//evil.example/login".to_owned()),
            Some("/login".to_owned()),
            Some("/login?next=%2Fprojects%2Facme".to_owned()),
            Some("/sso/authorize".to_owned()),
            Some("/api/auth/sign-in".to_owned()),
            Some("/product-entry".to_owned()),
            Some("/%6cogin".to_owned()),
            Some("/login%2fextra".to_owned()),
            Some("/%73so/authorize".to_owned()),
            Some("/projects/acme/record/p1?token=secret".to_owned()),
            Some("/projects/acme/record/p1?code=secret".to_owned()),
            Some("/projects/acme/record/p1?state=secret".to_owned()),
            Some("/projects/acme/record/p1?session_token=secret".to_owned()),
            Some("/projects/acme/record/p1?error=secret".to_owned()),
            Some("/projects/acme/record/p1?%74oken=secret".to_owned()),
            Some("/projects/acme/record/p1?Token=secret".to_owned()),
            Some("/has space".to_owned()),
            Some("relative/path".to_owned()),
            Some("/projects/other/record/p1".to_owned()),
            Some("/projects/other".to_owned()),
            Some("/holdings/other/projects-routines/projects/p1".to_owned()),
            Some("/holdings/%6fther/projects-routines/projects/p1".to_owned()),
        ] {
            assert_eq!(
                account_login_href("acme", rejected.clone()),
                format!("{origin}/login"),
                "{rejected:?}"
            );
        }
        assert_eq!(
            account_login_href("acme", Some("/".to_owned())),
            format!("{origin}/login?next=/")
        );
        assert_eq!(login_expired(Some("/login?reason=sign_in")), Some(true));
        assert_eq!(login_expired(Some("/login?reason=other")), None);
    }

    #[test]
    fn dom_projects_links_preserve_section_with_single_product_selector() {
        for (raw, want) in [
            (
                "/dom/projects/acme/record/p1?product=projects",
                Entry::Link(Link::Record("p1".to_owned())),
            ),
            (
                "/dom/projects/acme/record/p1?product=projects&recordSection=tasks",
                Entry::Link(Link::Section("p1".to_owned(), "tasks")),
            ),
            (
                "/dom/projects/acme/wbs/p1?product=projects",
                Entry::Link(Link::Wbs("p1".to_owned())),
            ),
            (
                "/dom/projects/acme/actuals/p1?product=projects",
                Entry::Link(Link::Actuals("p1".to_owned())),
            ),
            (
                "/dom/projects/acme/workers/person-1?product=projects",
                Entry::Link(Link::Workers(Wsel {
                    account: None,
                    person: Some("person-1".to_owned()),
                })),
            ),
            (
                "/dom/projects/acme?product=projects",
                Entry::List,
            ),
            (
                "/dom/holdings/acme/projects-routines/projects/p1/wbs?product=projects",
                Entry::Link(Link::Wbs("p1".to_owned())),
            ),
            (
                "/dom/holdings/acme/projects-routines/projects/p1/structure?product=projects",
                Entry::Link(Link::Section("p1".to_owned(), "structure")),
            ),
            (
                "/dom/holdings/acme/@record/projects-routines/projects/p1?product=projects",
                Entry::Link(Link::Record("p1".to_owned())),
            ),
            (
                "/dom/holdings/acme/branches/main-desk/projects-routines/projects/p1/wbs?product=projects",
                Entry::Link(Link::Wbs("p1".to_owned())),
            ),
            (
                "/dom/holdings/acme/projects-routines/projects/settings/workers/person-1?product=projects",
                Entry::Link(Link::Workers(Wsel {
                    account: None,
                    person: Some("person-1".to_owned()),
                })),
            ),
            (
                "/dom/holdings/acme/projects-routines/projects/p1/tasks/new?product=projects",
                Entry::Link(Link::TaskNew("p1".to_owned(), None)),
            ),
            (
                "/dom/projects/acme/record/p1?product=projects#top",
                Entry::Link(Link::Record("p1".to_owned())),
            ),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                want,
                "{raw}"
            );
        }
    }

    #[test]
    fn dom_projects_links_fail_closed_without_single_product_selector() {
        for raw in [
            "/dom/projects/acme/record/p1",
            "/dom/projects/acme/record/p1?tab=details",
            "/dom/book/acme?product=projects",
            "/dom/holdings/acme/finance?product=projects",
            "/dom/nowhere?product=projects",
            "/dom/?product=projects",
            "/dom?product=projects",
            "/dom/dom/projects/acme/record/p1?product=projects",
            "/blitz/projects/acme/record/p1?product=projects",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
        for raw in [
            "/dom/projects/acme/record/p1?product=finance",
            "/dom/projects/acme/record/p1?%70roduct=projects",
            "/dom/projects/acme/record/p1?product=people",
            "/dom/projects/acme/record/p1?product=",
            "/dom/projects/acme/record/p1?product",
            "/dom/projects/acme/record/p1?product=projects&product=projects",
            "/dom/projects/acme/record/p1?product=projects&%70roduct=projects",
            "/dom/projects/other/record/p1?product=projects",
            "/dom/holdings/other/projects-routines/projects/p1?product=projects",
            "/dom/projects/acme/record/?product=projects",
            "/dom/projects/acme/record/has space?product=projects",
            "/dom/projects//acme/record/p1?product=projects",
            "/dom/projects/acme/record/p1?product=projects&recordSection=tasks&recordSection=tasks",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let origin = crate::select::ACCOUNT_ORIGIN;
        assert_eq!(
            account_login_href(
                "acme",
                Some("/dom/holdings/acme/projects-routines/projects/p1/wbs?product=projects".to_owned())
            ),
            format!(
                "{origin}/login?next=/dom/holdings/acme/projects-routines/projects/p1/wbs%3Fproduct%3Dprojects"
            )
        );
        assert_eq!(
            account_login_href(
                "acme",
                Some("/dom/projects/acme/record/p1?product=finance".to_owned())
            ),
            format!("{origin}/login")
        );
        assert_eq!(
            account_login_href(
                "acme",
                Some("/dom/projects/acme/record/p1?product=projects&token=secret".to_owned())
            ),
            format!("{origin}/login")
        );
    }

    #[test]
    fn dom_launch_next_preserves_section_for_matching_company() {
        let record = "/launch?companyId=co-acme&next=%2Fdom%2Fholdings%2Facme%2Fprojects-routines%2Fprojects%2Fp1%2Fwbs";
        assert_eq!(
            launch_entry("acme", Some("co-acme"), Some(record)),
            Some(Entry::Link(Link::Wbs("p1".to_owned())))
        );
        assert_eq!(
            launch_next("acme", Some(record)).as_deref(),
            Some("/dom/holdings/acme/projects-routines/projects/p1/wbs")
        );
        assert_eq!(
            launch_entry("acme", Some("co-other"), Some(record)),
            Some(Entry::Unavailable)
        );
        assert_eq!(
            launch_entry(
                "acme",
                Some("co-acme"),
                Some("/launch?companyId=co-acme&next=%2Fdom%2Fholdings%2Fother%2Fprojects-routines%2Fprojects%2Fp1")
            ),
            Some(Entry::Unavailable)
        );
    }


    #[test]
    fn dom_launch_arrival_and_choose_role_mirror_bare_forms() {
        let record = "/launch?companyId=co-acme&next=%2Fdom%2Fholdings%2Facme%2Fprojects-routines%2Fprojects%2Fp1%2Fwbs%3Fproduct%3Dprojects";
        assert_eq!(
            launch_entry("acme", Some("co-acme"), Some(record)),
            Some(Entry::Link(Link::Wbs("p1".to_owned())))
        );
        let dom_record = "/dom/launch?companyId=co-acme&next=%2Fdom%2Fholdings%2Facme%2Fprojects-routines%2Fprojects%2Fp1%2Fwbs";
        assert_eq!(
            launch_entry("acme", Some("co-acme"), Some(dom_record)),
            Some(Entry::Link(Link::Wbs("p1".to_owned())))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/dom/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fprojects-routines%2Fprojects%2Fp1".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/dom/choose-work-role?companyId=co-acme&next=%2Fholdings%2Facme%2Fprojects-routines%2Fprojects%2Fp1%2Fwbs".to_owned())
            ),
            Entry::Link(Link::RoleChoice(RoleEntry {
                company: "co-acme".to_owned(),
                next: "/holdings/acme/projects-routines/projects/p1/wbs".to_owned(),
                changed: false,
            }))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/dom/choose-work-role?companyId=co-acme&next=%2Fdom%2Fholdings%2Facme%2Fprojects-routines%2Fprojects%2Fp1%2Fwbs%3Fproduct%3Dprojects".to_owned())
            ),
            Entry::Link(Link::RoleChoice(RoleEntry {
                company: "co-acme".to_owned(),
                next: "/dom/holdings/acme/projects-routines/projects/p1/wbs?product=projects".to_owned(),
                changed: false,
            }))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/dom/choose-work-role?companyId=co-acme&next=%2Fholdings%2Fother%2Fprojects-routines%2Fprojects%2Fp1".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/dom/choose-work-role/extra?companyId=co-acme&next=%2Fholdings%2Facme%2Fprojects-routines%2Fprojects%2Fp1".to_owned())
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn dom_next_outside_projects_scopes_fails_closed() {
        assert_eq!(
            launch_entry(
                "acme",
                Some("co-acme"),
                Some("/launch?companyId=co-acme&next=%2Fdom%2Fbook%2Facme")
            ),
            Some(Entry::Unavailable)
        );
        assert_eq!(
            launch_entry(
                "acme",
                Some("co-acme"),
                Some("/launch?companyId=co-acme&next=%2Fdom%2Fholdings%2Facme%2Fhome")
            ),
            Some(Entry::Nav)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/dom/choose-work-role?companyId=co-acme&next=%2Fdom%2Fbook%2Facme".to_owned())
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn launch_arrival_continues_only_scoped_next_for_matching_company() {
        let record = "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fprojects-routines%2Fprojects%2Fp1";
        assert_eq!(
            launch_entry("acme", Some("co-acme"), Some(record)),
            Some(Entry::Link(Link::Record("p1".to_owned())))
        );
        assert_eq!(
            launch_entry(
                "acme",
                Some("co-acme"),
                Some(
                    "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fprojects-routines%2Fprojects%2Fp1%2Fwbs"
                )
            ),
            Some(Entry::Link(Link::Wbs("p1".to_owned())))
        );
        assert_eq!(
            launch_entry(
                "acme",
                Some("co-acme"),
                Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome")
            ),
            Some(Entry::Nav)
        );
        assert_eq!(
            launch_next("acme", Some(record)).as_deref(),
            Some("/holdings/acme/projects-routines/projects/p1")
        );
        assert_eq!(
            account_login_href("acme", launch_next("acme", Some(record))),
            format!(
                "{}?next=/holdings/acme/projects-routines/projects/p1",
                format!("{}/login", crate::select::ACCOUNT_ORIGIN)
            )
        );
        assert_eq!(
            launch_entry("acme", Some("co-acme"), Some("/projects/acme/record/p1")),
            None
        );
        assert_eq!(
            launch_entry("acme", Some("co-acme"), Some("/launch/extra?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome")),
            None
        );
    }

    #[test]
    fn launch_arrival_fails_closed_without_granting_a_redirect() {
        let record = "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fprojects-routines%2Fprojects%2Fp1";
        for (company, raw) in [
            (Some("co-other"), record),
            (None, record),
            (Some("co-acme"), "/launch"),
            (Some("co-acme"), "/launch?companyId=co-acme"),
            (Some("co-acme"), "/launch?next=%2Fholdings%2Facme%2Fhome"),
            (
                Some("co-acme"),
                "/launch?companyId=co-acme&companyId=co-acme&next=%2Fholdings%2Facme%2Fhome",
            ),
            (
                Some("co-acme"),
                "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome&next=%2Fholdings%2Facme%2Fhome",
            ),
            (
                Some("co-acme"),
                "/launch?companyId=co-acme&next=https%3A%2F%2Fevil.example%2Fhome",
            ),
            (
                Some("co-acme"),
                "/launch?companyId=co-acme&next=%2F%2Fevil.example%2Fhome",
            ),
            (
                Some("co-acme"),
                "/launch?companyId=co-acme&next=%2Fholdings%2Fother%2Fprojects-routines%2Fprojects%2Fp1",
            ),
            (
                Some("co-acme"),
                "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome#frag",
            ),
            (
                Some("co-acme"),
                "/launch?companyId=co%20acme&next=%2Fholdings%2Facme%2Fhome",
            ),
        ] {
            assert_eq!(
                launch_entry("acme", company, Some(raw)),
                Some(Entry::Unavailable),
                "{company:?} {raw}"
            );
        }
        assert_eq!(
            launch_entry(
                "acme",
                Some("co-acme"),
                Some(
                    "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fprojects-routines%2Fprojects%2Fp1%3Ftoken%3Dsecret"
                )
            ),
            Some(Entry::Nav)
        );
        assert_eq!(
            entry_for("acme", Some(record.to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/launch/extra".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(launch_next("acme", Some("/launch?companyId=co-acme&next=https%3A%2F%2Fevil.example%2Fhome")), None);
        assert_eq!(
            launch_next(
                "acme",
                Some("/launch?companyId=co-acme&next=%2Fholdings%2Fother%2Fprojects-routines%2Fprojects%2Fp1")
            ),
            None
        );
        assert_eq!(
            account_login_href(
                "acme",
                launch_next("acme", Some("/launch?companyId=co-acme&next=https%3A%2F%2Fevil.example%2Fhome"))
            ),
            format!("{}/login", crate::select::ACCOUNT_ORIGIN)
        );
    }
}
