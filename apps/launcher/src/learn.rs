use std::sync::Arc;

use dioxus::prelude::*;
use erpx_learn_product_ui::{
    record_section, AssignmentList, AssignmentRecordSection, CourseList, CourseRecord,
    HttpLearnPort, LearnGuard, LearnIndex, LearnPort, LearnerRecord, LearnerSettings, MineList,
};

use crate::role_choice::{
    CHANGED, FAIL, HttpRolePort, NO_ROLE, RoleEntry, RoleError, RoleOption, RolePort, RoleWrap, go,
    launch_path, pick_still_valid, role_query, roles_revoked, visible_options,
};
use crate::select::{gate, Gate};

const CSS: &str = include_str!("../../../products/learn/ui-dioxus/src/learn.css");

#[derive(Clone)]
struct Port(Arc<dyn LearnPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Home,
    Courses,
    Course,
    Assignments,
    Assignment,
    Mine,
    Settings,
    Learner,
    RoleChoice,
}

impl Screen {
    fn all() -> [Screen; 8] {
        [
            Screen::Home,
            Screen::Courses,
            Screen::Course,
            Screen::Assignments,
            Screen::Assignment,
            Screen::Mine,
            Screen::Settings,
            Screen::Learner,
        ]
    }

    fn key(self) -> &'static str {
        match self {
            Screen::Home => "learn-home",
            Screen::Courses => "learn-courses",
            Screen::Course => "learn-course",
            Screen::Assignments => "learn-assignments",
            Screen::Assignment => "learn-assignment",
            Screen::Mine => "learn-mine",
            Screen::Settings => "learn-settings",
            Screen::Learner => "learn-learner",
            Screen::RoleChoice => "learn-role-choice",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Screen::Home => "Home",
            Screen::Courses => "Courses",
            Screen::Course => "Course",
            Screen::Assignments => "Assignments",
            Screen::Assignment => "Assignment",
            Screen::Mine => "Mine",
            Screen::Settings => "Learner settings",
            Screen::Learner => "Learner",
            Screen::RoleChoice => "Work role",
        }
    }
}

fn clean_id(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()
        && text != "."
        && text != ".."
        && text.chars().count() <= 200
        && !text.contains('%')
        && !text.contains('\\')
        && !text
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace() || ch == '/' || ch == '?' || ch == '#'))
    .then(|| text.to_owned())
}

fn slug_ok(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 128
        && text.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
        })
}

fn path_slug(raw: &str) -> Option<String> {
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() >= 3 && parts[0].is_empty() && parts[1] == "learn" {
        return slug_ok(parts[2]).then(|| parts[2].to_owned());
    }
    if parts.len() >= 7
        && parts[0].is_empty()
        && parts[1] == "holdings"
        && parts[3] == "knowledge"
        && parts[4] == "learning"
        && parts[5] == "records"
        && parts[6] == "learning_course"
    {
        return slug_ok(parts[2]).then(|| parts[2].to_owned());
    }
    if parts.len() >= 6
        && parts[0].is_empty()
        && parts[1] == "holdings"
        && parts[3] == "knowledge"
        && parts[4] == "learning"
        && parts[5] == "assignments"
    {
        return slug_ok(parts[2]).then(|| parts[2].to_owned());
    }
    None
}

fn holding_slug(mounted: &str, raw: Option<&str>) -> Option<String> {
    let from_path = raw.and_then(path_slug);
    if slug_ok(mounted) {
        return (from_path.is_none() || from_path.as_deref() == Some(mounted))
            .then(|| mounted.to_owned());
    }
    from_path
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Course(String),
    Assignment(String, &'static str),
    Learner(String),
    RoleChoice(RoleEntry),
}

fn assignment_section(section: &str) -> Option<&'static str> {
    record_section(Some(section)).filter(|_| !section.is_empty())
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    Nav,
    Tab(Screen),
    Link(Link),
    Unavailable,
}

fn entry_for_holding_course(slug: &str, raw: &str) -> Entry {
    if !erpx_ui::valid_return_path(raw) {
        return Entry::Unavailable;
    }
    if !crate::select::record_section_query_ok(raw, &["overview"]) {
        return Entry::Unavailable;
    }
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    let parts: Vec<&str> = path.split('/').collect();
    let len_ok = parts.len() == 8 || (parts.len() == 9 && parts[8] == "overview");
    if !len_ok
        || parts[0] != ""
        || parts[1] != "holdings"
        || parts[2] != slug
        || parts[3] != "knowledge"
        || parts[4] != "learning"
        || parts[5] != "records"
        || parts[6] != "learning_course"
    {
        return Entry::Unavailable;
    }
    let id = parts[7];
    if id.trim() != id || clean_id(id).is_none() {
        return Entry::Unavailable;
    }
    Entry::Link(Link::Course(id.to_owned()))
}

fn entry_for_holding_assignment(slug: &str, raw: &str) -> Entry {
    if !erpx_ui::valid_return_path(raw) {
        return Entry::Unavailable;
    }
    if !crate::select::record_section_query_ok(raw, &["overview"]) {
        return Entry::Unavailable;
    }
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    let parts: Vec<&str> = path.split('/').collect();
    let len_ok = parts.len() == 7 || parts.len() == 8;
    if !len_ok
        || parts[0] != ""
        || parts[1] != "holdings"
        || parts[2] != slug
        || parts[3] != "knowledge"
        || parts[4] != "learning"
        || parts[5] != "assignments"
    {
        return Entry::Unavailable;
    }
    let id = parts[6];
    if id.trim() != id || clean_id(id).is_none() {
        return Entry::Unavailable;
    }
    let section = if parts.len() == 7 {
        "overview"
    } else {
        match assignment_section(parts[7]) {
            Some(section) => section,
            None => return Entry::Unavailable,
        }
    };
    Entry::Link(Link::Assignment(id.to_owned(), section))
}

fn role_entry_for(slug: &str, query: Option<&str>) -> Entry {
    let Some(query) = query else {
        return Entry::Unavailable;
    };
    let Some(role) = role_query(&format!("?{query}")) else {
        return Entry::Unavailable;
    };
    if role.next.split('/').nth(2) != Some(slug) {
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
    if path == "/choose-work-role" {
        return role_entry_for(slug, query);
    }
    if path.starts_with("/choose-work-role/") {
        return Entry::Unavailable;
    }
    if path.starts_with("/holdings/") {
        let parts: Vec<&str> = path.split('/').collect();
        if parts.len() >= 4 && parts[3] == "choose-work-role" {
            if parts[2] != slug || parts.len() != 4 {
                return Entry::Unavailable;
            }
            return role_entry_for(slug, query);
        }
        if parts.len() >= 7
            && parts[1] == "holdings"
            && parts[3] == "knowledge"
            && parts[4] == "learning"
            && parts[5] == "records"
            && parts[6] == "learning_course"
        {
            return entry_for_holding_course(slug, &raw);
        }
        if parts.len() >= 7
            && parts[1] == "holdings"
            && parts[3] == "knowledge"
            && parts[4] == "learning"
            && parts[5] == "assignments"
        {
            return entry_for_holding_assignment(slug, &raw);
        }
        return Entry::Nav;
    }
    if !path.starts_with("/learn/") {
        return Entry::Nav;
    }
    if !erpx_ui::valid_return_path(&raw) {
        return Entry::Unavailable;
    }
    let section_query_ok = crate::select::record_section_query_ok(&raw, &["overview"]);
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "learn" && parts[2] == slug {
        return Entry::Nav;
    }
    if parts.len() == 4 && parts[1] == "learn" && parts[2] == slug {
        return match parts[3] {
            "courses" => Entry::Tab(Screen::Courses),
            "assignments" => Entry::Tab(Screen::Assignments),
            "mine" => Entry::Tab(Screen::Mine),
            "settings" => Entry::Tab(Screen::Settings),
            _ => Entry::Unavailable,
        };
    }
    if parts.len() == 5
        && parts[1] == "learn"
        && parts[2] == slug
        && parts[3] == "settings"
        && parts[4] == "learners"
    {
        return Entry::Tab(Screen::Settings);
    }
    if parts.len() == 6 && parts[0] == "" && parts[1] == "learn" && parts[2] == slug {
        let id = parts[4];
        let section = parts[5];
        if id.trim() != id
            || clean_id(id).is_none()
            || section.is_empty()
            || record_section(Some(section)).is_none()
            || !section_query_ok
        {
            return Entry::Unavailable;
        }
        return match parts[3] {
            "course" => Entry::Link(Link::Course(id.to_owned())),
            "assignment" => match assignment_section(section) {
                Some(section) => Entry::Link(Link::Assignment(id.to_owned(), section)),
                None => Entry::Unavailable,
            },
            _ => Entry::Unavailable,
        };
    }
    if parts.len() != 5 || parts[0] != "" || parts[1] != "learn" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let id = parts[4];
    if id.trim() != id || clean_id(id).is_none() {
        return Entry::Unavailable;
    }
    match parts[3] {
        "course" if section_query_ok => Entry::Link(Link::Course(id.to_owned())),
        "assignment" if section_query_ok => {
            Entry::Link(Link::Assignment(id.to_owned(), "overview"))
        }
        "learner" => Entry::Link(Link::Learner(id.to_owned())),
        _ => Entry::Unavailable,
    }
}

fn follow(prev: &Entry, next: &Entry) -> Option<(Screen, Option<Link>)> {
    if prev == next {
        return None;
    }
    match next {
        Entry::Nav => Some((Screen::Home, None)),
        Entry::Tab(tab) => Some((*tab, None)),
        Entry::Unavailable => None,
        Entry::Link(link) => Some((
            match link {
                Link::Course(_) => Screen::Course,
                Link::Assignment(..) => Screen::Assignment,
                Link::Learner(_) => Screen::Learner,
                Link::RoleChoice(_) => Screen::RoleChoice,
            },
            Some(link.clone()),
        )),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum RouteAction {
    Stay,
    Apply(Screen, Option<Link>),
    Defer(Screen, Option<Link>),
}

fn route_action(
    current: Screen,
    current_link: Option<&Link>,
    dirty: bool,
    prev: &Entry,
    next: &Entry,
) -> RouteAction {
    let Some((target, link)) = follow(prev, next) else {
        return RouteAction::Stay;
    };
    if dirty && (target != current || link.as_ref() != current_link) {
        return RouteAction::Defer(target, link);
    }
    RouteAction::Apply(target, link)
}

fn apply_link(
    link: Option<Link>,
    mut course_text: Signal<String>,
    mut course_id: Signal<Option<String>>,
    mut assignment_text: Signal<String>,
    mut assignment_id: Signal<Option<String>>,
    mut assignment_section: Signal<&'static str>,
    mut learner_text: Signal<String>,
    mut learner_id: Signal<Option<String>>,
) {
    match link {
        Some(Link::Course(id)) => {
            course_text.set(id.clone());
            course_id.set(Some(id));
        }
        Some(Link::Assignment(id, section)) => {
            assignment_text.set(id.clone());
            assignment_id.set(Some(id));
            assignment_section.set(section);
        }
        Some(Link::Learner(id)) => {
            learner_text.set(id.clone());
            learner_id.set(Some(id));
        }
        Some(Link::RoleChoice(_)) => {}
        None => {}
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
        if let Some(route) = crate::select::setting("ERPX_LEARN_ROUTE") {
            return Some(route);
        }
        synthesized_route(slug)
    }
}

fn stamp(key: &mut String, value: &str) {
    key.push_str(&value.len().to_string());
    key.push(':');
    key.push_str(value);
    key.push('|');
}

fn view_key(
    screen: Screen,
    slug: &str,
    context: &erpx_client::Context,
    id: Option<&str>,
) -> String {
    let mut key = String::new();
    stamp(&mut key, screen.key());
    stamp(&mut key, slug);
    stamp(&mut key, context.company());
    stamp(&mut key, context.assignment());
    stamp(&mut key, &context.revision().to_string());
    stamp(&mut key, &context.assignment_version().to_string());
    stamp(&mut key, context.branch().unwrap_or_default());
    stamp(&mut key, context.department().unwrap_or_default());
    stamp(&mut key, id.unwrap_or_default());
    key
}

fn stamp_opt(key: &mut String, value: Option<&str>) {
    match value {
        Some(value) => {
            key.push('1');
            stamp(key, value);
        }
        None => key.push_str("0;"),
    }
}

fn private_header(name: &str) -> bool {
    name.eq_ignore_ascii_case("cookie")
        || name.eq_ignore_ascii_case("authorization")
        || name.eq_ignore_ascii_case("x-erpx-context-proof")
}

fn port_key(
    base: &str,
    slug: &str,
    headers: &[(String, String)],
    context: &erpx_client::Context,
    actor: Option<&str>,
) -> String {
    let mut key = String::new();
    stamp(&mut key, base);
    stamp(&mut key, slug);
    stamp_opt(&mut key, actor);
    stamp(&mut key, context.company());
    stamp(&mut key, context.assignment());
    stamp(&mut key, &context.revision().to_string());
    stamp(&mut key, &context.assignment_version().to_string());
    stamp_opt(&mut key, context.branch());
    stamp_opt(&mut key, context.department());
    stamp_opt(&mut key, context.module());
    stamp_opt(&mut key, context.destination());
    match context.proof() {
        Some(proof) => {
            key.push('1');
            stamp(&mut key, &proof.len().to_string());
        }
        None => key.push_str("0;"),
    }
    stamp(&mut key, &headers.len().to_string());
    for (name, value) in headers {
        stamp(&mut key, name);
        if private_header(name) {
            stamp(&mut key, &value.len().to_string());
        } else {
            stamp(&mut key, value);
        }
    }
    key
}

fn synthesized_route(slug: &str) -> Option<String> {
    if slug.is_empty() {
        return None;
    }
    if let Some(id) =
        crate::select::setting("ERPX_LEARN_COURSE_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/learn/{slug}/course/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_LEARN_ASSIGNMENT_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/learn/{slug}/assignment/{id}"));
    }
    crate::select::setting("ERPX_LEARN_LEARNER_ID")
        .and_then(|value| clean_id(&value))
        .map(|id| format!("/learn/{slug}/learner/{id}"))
}

#[component]
fn HomeView(port: Port, slug: String) -> Element {
    LearnIndex(port.0, slug)
}

#[component]
fn CoursesView(port: Port, slug: String) -> Element {
    CourseList(port.0, slug)
}

#[component]
fn CourseView(port: Port, slug: String, id: String) -> Element {
    CourseRecord(port.0, slug, id)
}

#[component]
fn AssignmentsView(port: Port, slug: String) -> Element {
    AssignmentList(port.0, slug)
}

#[component]
fn AssignmentView(port: Port, slug: String, id: String, section: &'static str) -> Element {
    AssignmentRecordSection(port.0, slug, id, Some(section.to_owned()))
}

#[component]
fn MineView(port: Port, slug: String) -> Element {
    MineList(port.0, slug)
}

#[component]
fn SettingsView(port: Port, slug: String) -> Element {
    LearnerSettings(port.0, slug, None)
}

#[component]
fn LearnerView(port: Port, slug: String, id: String) -> Element {
    LearnerRecord(port.0, slug, id)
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
        div { class: "lrn-root",
            section { class: "lrn-card", aria_label: "Choose a work role",
                h2 { class: "lrn-h2", "Choose a work role" }
                p { class: "lrn-muted", "Choose the role to use in this workspace." }
                if changed || revoked {
                    p { class: "lrn-muted", role: "alert", "{CHANGED}" }
                }
                if !failure.read().is_empty() {
                    p { class: "lrn-muted", role: "alert", "{failure.read().clone()}" }
                }
                match got {
                    None => rsx! { p { class: "lrn-muted", "Loading…" } },
                    Some(Err(error)) => rsx! {
                        p { class: "lrn-muted", role: "alert", "{error}" }
                        button {
                            class: "lrn-btn lrn-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                let next = *epoch.read();
                                epoch.set(next.wrapping_add(1));
                            },
                            "Check again"
                        }
                    },
                    Some(Ok(_)) if shown_options.is_empty() => rsx! {
                        p { class: "lrn-muted", role: "alert", "{NO_ROLE}" }
                    },
                    Some(Ok(_)) => rsx! {
                        for option in shown_options.clone() {
                            div { key: "{role_row_key(&company, &option)}", class: "lrn-form",
                                strong { "{option.label}" }
                                button {
                                    class: "lrn-btn lrn-btn-ghost",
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
                        a { class: "lrn-btn", href: "{path}", "Open workspace" }
                    } else {
                        button {
                            class: "lrn-btn",
                            type: "button",
                            onclick: move |_| {
                                let picked = match pick.read().clone() {
                                    Some(picked) => picked,
                                    None => return,
                                };
                                if !pick_valid {
                                    failure.set(CHANGED.to_owned());
                                    let next = *epoch.read();
                                    epoch.set(next.wrapping_add(1));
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
                                        let next = *epoch.read();
                                        epoch.set(next.wrapping_add(1));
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
pub fn LearnStandalone() -> Element {
    let route_tick = crate::select::use_route_tick();
    let mut stand = crate::select::stand("LEARN");
    let fallback = match crate::select::context_checked("LEARN") {
        Ok(context) => context,
        Err(problem) => {
            let problem = problem.to_string();
            return rsx! {
                div { class: "lrn-root",
                    style { "{CSS}" }
                    section { class: "lrn-card", aria_label: "Learn configuration unavailable",
                        h2 { class: "lrn-h2", "Configuration unavailable" }
                        p { class: "lrn-muted", "Learn configuration is incomplete or invalid ({problem}). Fix the configuration and reopen Learn." }
                    }
                }
            };
        }
    };
    let raw = raw_route(&stand.slug);
    let Some(slug) = holding_slug(&stand.slug, raw.as_deref()) else {
        return rsx! {
            div { class: "lrn-root",
                style { "{CSS}" }
                section { class: "lrn-card", aria_label: "Learn workspace unavailable",
                    h2 { class: "lrn-h2", "Workspace unavailable" }
                    p { class: "lrn-muted", "No holding workspace could be identified for Learn. Open Learn from a holding workspace link and sign in there." }
                }
            }
        };
    };
    stand.slug.clone_from(&slug);
    let (live, actor, denied) = crate::select::use_bound_context(&stand);
    let context = match crate::select::resolve_context(live, fallback, denied) {
        Ok(context) => context,
        Err(()) => {
            return rsx! {
                div { class: "lrn-root",
                    style { "{CSS}" }
                    section { class: "lrn-card", aria_label: "Learn sign in required",
                        h2 { class: "lrn-h2", "Sign in required" }
                        p { class: "lrn-muted", "The signed-in workspace and the configured workspace disagree. Sign in again and choose one company workspace to open Learn." }
                    }
                }
            };
        }
    };
    let Gate::Open(context) = gate(context) else {
        return rsx! {
            div { class: "lrn-root",
                style { "{CSS}" }
                section { class: "lrn-card", aria_label: "Learn sign in required",
                    h2 { class: "lrn-h2", "Sign in required" }
                    p { class: "lrn-muted", "Sign in and choose a company workspace to open Learn." }
                }
            }
        };
    };
    let key_context = context.clone();
    let key = port_key(
        &stand.base,
        &slug,
        &stand.headers,
        &context,
        actor.as_deref(),
    );
    let proof = context.proof().map(str::to_owned);
    let role_company = context.company().to_owned();
    let mut port_memo = use_signal({
        let key = key.clone();
        let headers = stand.headers.clone();
        let proof = proof.clone();
        move || {
            (
                key,
                headers,
                proof,
                None::<Arc<dyn LearnPort>>,
                None::<Arc<dyn RolePort>>,
            )
        }
    });
    let current = port_memo.read().clone();
    if current.0 != key || current.1 != stand.headers || current.2 != proof || current.3.is_none() || current.4.is_none() {
        let http = HttpLearnPort::new(
            stand.base.clone(),
            slug.clone(),
            stand.headers.clone(),
            erpx_ui::live_transport(),
        )
        .with_context(context);
        let role_http = HttpRolePort::new(
            stand.base.clone(),
            slug.clone(),
            stand.headers.clone(),
            role_company.clone(),
            erpx_ui::live_transport(),
        );
        port_memo.set((
            key.clone(),
            stand.headers.clone(),
            proof.clone(),
            Some(Arc::new(http) as Arc<dyn LearnPort>),
            Some(Arc::new(role_http) as Arc<dyn RolePort>),
        ));
    }
    let port: Arc<dyn LearnPort> = port_memo.read().clone().3.expect("memoized learn port");
    let role_port: Arc<dyn RolePort> = port_memo
        .read()
        .clone()
        .4
        .expect("memoized role port");
    let entry = entry_for(&slug, raw);
    let linked_screen = match &entry {
        Entry::Link(Link::Course(_)) => Screen::Course,
        Entry::Link(Link::Assignment(..)) => Screen::Assignment,
        Entry::Link(Link::Learner(_)) => Screen::Learner,
        Entry::Link(Link::RoleChoice(_)) => Screen::RoleChoice,
        Entry::Tab(tab) => *tab,
        Entry::Nav | Entry::Unavailable => Screen::Home,
    };
    let linked_course = match &entry {
        Entry::Link(Link::Course(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_assignment = match &entry {
        Entry::Link(Link::Assignment(id, _)) => Some(id.clone()),
        _ => None,
    };
    let linked_assignment_section = match &entry {
        Entry::Link(Link::Assignment(_, section)) => *section,
        _ => "overview",
    };
    let linked_learner = match &entry {
        Entry::Link(Link::Learner(id)) => Some(id.clone()),
        _ => None,
    };
    let role_now = match &entry {
        Entry::Link(Link::RoleChoice(role)) => Some(role.clone()),
        _ => None,
    };
    let mut screen = use_signal(|| linked_screen);
    let mut course_text = use_signal(|| linked_course.clone().unwrap_or_default());
    let mut course_id = use_signal(|| linked_course.clone());
    let mut assignment_text = use_signal(|| linked_assignment.clone().unwrap_or_default());
    let mut assignment_id = use_signal(|| linked_assignment.clone());
    let mut assignment_section = use_signal(|| linked_assignment_section);
    let mut learner_text = use_signal(|| linked_learner.clone().unwrap_or_default());
    let mut learner_id = use_signal(|| linked_learner.clone());
    let mut seen_entry = use_signal(|| entry.clone());
    let _seen_route = route_tick;
    let learn_dirty = use_signal(|| false);
    let mut learn_pending = use_signal(|| false);
    let learn_release = use_signal(|| 0u64);
    let mut learn_guard = use_context_provider(|| LearnGuard {
        dirty: learn_dirty,
        pending: learn_pending,
        release: learn_release,
    });
    let mut pending_route = use_signal(|| None::<(Screen, Option<Link>)>);
    let effect_entry = entry.clone();
    use_effect(move || {
        let prev = seen_entry.read().clone();
        if prev != effect_entry {
            seen_entry.set(effect_entry.clone());
            let current = *screen.peek();
            let current_link = match current {
                Screen::Course => course_id.peek().clone().map(Link::Course),
                Screen::Assignment => assignment_id
                    .peek()
                    .clone()
                    .map(|id| Link::Assignment(id, *assignment_section.peek())),
                Screen::Learner => learner_id.peek().clone().map(Link::Learner),
                Screen::RoleChoice => match &prev {
                    Entry::Link(link) => Some(link.clone()),
                    _ => None,
                },
                _ => None,
            };
            match route_action(
                current,
                current_link.as_ref(),
                *learn_dirty.peek(),
                &prev,
                &effect_entry,
            ) {
                RouteAction::Stay => {}
                RouteAction::Apply(target, link) => {
                    screen.set(target);
                    apply_link(
                        link,
                        course_text,
                        course_id,
                        assignment_text,
                        assignment_id,
                        assignment_section,
                        learner_text,
                        learner_id,
                    );
                }
                RouteAction::Defer(target, link) => {
                    pending_route.set(Some((target, link)));
                    learn_pending.set(true);
                }
            }
        }
    });
    let go = Callback::new(move |target: Screen| {
        if target != *screen.peek() && *learn_guard.dirty.peek() {
            pending_route.set(Some((target, None)));
            learn_guard.pending.set(true);
        } else {
            screen.set(target);
        }
    });
    use_effect(move || {
        if *learn_guard.release.read() > 0 {
            if let Some((target, link)) = pending_route.write().take() {
                screen.set(target);
                apply_link(
                    link,
                    course_text,
                    course_id,
                    assignment_text,
                    assignment_id,
                    assignment_section,
                    learner_text,
                    learner_id,
                );
            }
        }
    });
    let active = *screen.read();
    let course_value = course_text.read().clone();
    let open_course = course_id.read().clone();
    let assignment_value = assignment_text.read().clone();
    let open_assignment = assignment_id.read().clone();
    let open_assignment_section = *assignment_section.read();
    let learner_value = learner_text.read().clone();
    let open_learner = learner_id.read().clone();
    let view = Port(port.clone());
    let home_key = view_key(Screen::Home, &slug, &key_context, None);
    let courses_key = view_key(Screen::Courses, &slug, &key_context, None);
    let course_key = view_key(Screen::Course, &slug, &key_context, None);
    let course_record_key = view_key(Screen::Course, &slug, &key_context, open_course.as_deref());
    let assignments_key = view_key(Screen::Assignments, &slug, &key_context, None);
    let assignment_key = view_key(Screen::Assignment, &slug, &key_context, None);
    let assignment_record_key = view_key(
        Screen::Assignment,
        &slug,
        &key_context,
        open_assignment.as_deref(),
    );
    let mine_key = view_key(Screen::Mine, &slug, &key_context, None);
    let settings_key = view_key(Screen::Settings, &slug, &key_context, None);
    let learner_key = view_key(Screen::Learner, &slug, &key_context, None);
    let learner_record_key = view_key(
        Screen::Learner,
        &slug,
        &key_context,
        open_learner.as_deref(),
    );
    if entry == Entry::Unavailable {
        return rsx! {
            div { class: "lrn-root",
                style { "{CSS}" }
                section { class: "lrn-card", aria_label: "Learn record link unavailable",
                    h2 { class: "lrn-h2", "Record link unavailable" }
                    p { class: "lrn-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                }
            }
        };
    }
    let body = match active {
        Screen::Home => rsx! {
            div { key: "{home_key}",
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Courses => rsx! {
            div { key: "{courses_key}",
                CoursesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Course => rsx! {
            div { class: "lrn-root",
                key: "{course_key}",
                style { "{CSS}" }
                section { class: "lrn-card", aria_label: "Course record",
                    h2 { class: "lrn-h2", "Course record" }
                    div { class: "lrn-form",
                        input {
                            class: "lrn-input",
                            type: "text",
                            value: "{course_value}",
                            placeholder: "Course number",
                            aria_label: "Course number",
                            oninput: move |evt| course_text.set(evt.value()),
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    if let Some(query) = clean_id(&course_text.read()) {
                                        course_id.set(Some(query));
                                    }
                                }
                            },
                        }
                        button {
                            class: "lrn-btn lrn-btn-ghost",
                            type: "button",
                            disabled: clean_id(&course_value).is_none(),
                            onclick: move |_| {
                                if let Some(query) = clean_id(&course_text.read()) {
                                    course_id.set(Some(query));
                                }
                            },
                            "Open course"
                        }
                    }
                }
            }
            if let Some(id) = &open_course {
                div { key: "{course_record_key}",
                    CourseView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Assignments => rsx! {
            div { key: "{assignments_key}",
                AssignmentsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Assignment => rsx! {
            div { class: "lrn-root",
                key: "{assignment_key}",
                style { "{CSS}" }
                section { class: "lrn-card", aria_label: "Assignment record",
                    h2 { class: "lrn-h2", "Assignment record" }
                    div { class: "lrn-form",
                        input {
                            class: "lrn-input",
                            type: "text",
                            value: "{assignment_value}",
                            placeholder: "Assignment number",
                            aria_label: "Assignment number",
                            oninput: move |evt| assignment_text.set(evt.value()),
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    if let Some(query) = clean_id(&assignment_text.read()) {
                                        assignment_id.set(Some(query));
                                        assignment_section.set("overview");
                                    }
                                }
                            },
                        }
                        button {
                            class: "lrn-btn lrn-btn-ghost",
                            type: "button",
                            disabled: clean_id(&assignment_value).is_none(),
                            onclick: move |_| {
                                if let Some(query) = clean_id(&assignment_text.read()) {
                                    assignment_id.set(Some(query));
                                    assignment_section.set("overview");
                                }
                            },
                            "Open assignment"
                        }
                    }
                }
            }
            if let Some(id) = &open_assignment {
                div { key: "{assignment_record_key}-{open_assignment_section}",
                    AssignmentView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_assignment_section }
                }
            }
        },
        Screen::Mine => rsx! {
            div { key: "{mine_key}",
                MineView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Settings => rsx! {
            div { key: "{settings_key}",
                SettingsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Learner => rsx! {
            div { class: "lrn-root",
                key: "{learner_key}",
                style { "{CSS}" }
                section { class: "lrn-card", aria_label: "Learner record",
                    h2 { class: "lrn-h2", "Learner record" }
                    div { class: "lrn-form",
                        input {
                            class: "lrn-input",
                            type: "text",
                            value: "{learner_value}",
                            placeholder: "Learner number",
                            aria_label: "Learner number",
                            oninput: move |evt| learner_text.set(evt.value()),
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    if let Some(query) = clean_id(&learner_text.read()) {
                                        learner_id.set(Some(query));
                                    }
                                }
                            },
                        }
                        button {
                            class: "lrn-btn lrn-btn-ghost",
                            type: "button",
                            disabled: clean_id(&learner_value).is_none(),
                            onclick: move |_| {
                                if let Some(query) = clean_id(&learner_text.read()) {
                                    learner_id.set(Some(query));
                                }
                            },
                            "Open learner"
                        }
                    }
                }
            }
            if let Some(id) = &open_learner {
                div { key: "{learner_record_key}",
                    LearnerView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::RoleChoice => rsx! {
            match &role_now {
                Some(role) if role.company == role_company => rsx! {
                    div { key: "{Screen::RoleChoice.key()}",
                        RoleChoiceView { port: RoleWrap(role_port.clone()), company: role.company.clone(), next: role.next.clone(), changed: role.changed }
                    }
                },
                _ => rsx! {
                    div { key: "{Screen::RoleChoice.key()}",
                        section { class: "lrn-card", aria_label: "Learn work role link unavailable",
                            h2 { class: "lrn-h2", "Work role link unavailable" }
                            p { class: "lrn-muted", "This work role link is unavailable for the signed-in workspace. Return to Apps to choose a workspace." }
                        }
                    }
                },
            }
        },
    };
    let mut keep_pending = learn_pending;
    let mut keep_route = pending_route;
    let mut drop_pending = learn_pending;
    let mut drop_dirty = learn_dirty;
    let mut drop_release = learn_release;
    let learn_pending_now = *learn_pending.read();
    rsx! {
        nav { class: "lrn-controls", aria_label: "Learn screens",
            for tab in Screen::all() {
                button {
                    key: "{tab.key()}",
                    class: if tab == active { "lrn-btn" } else { "lrn-btn lrn-btn-ghost" },
                    type: "button",
                    aria_pressed: if tab == active { "true" } else { "false" },
                    onclick: move |_| go.call(tab),
                    "{tab.label()}"
                }
            }
        }
        if learn_pending_now {
            div { class: "lrn-root",
                section { class: "lrn-card", role: "alert", aria_label: "Discard changes",
                    h2 { class: "lrn-h2", "Discard changes?" }
                    p { class: "lrn-muted", "Your draft has unsaved changes. Leaving this screen will lose the draft." }
                    button {
                        class: "lrn-btn lrn-btn-ghost",
                        type: "button",
                        onclick: move |_| {
                            keep_route.set(None);
                            keep_pending.set(false);
                        },
                        "Keep editing"
                    }
                    button {
                        class: "lrn-btn",
                        type: "button",
                        onclick: move |_| {
                            drop_pending.set(false);
                            drop_dirty.set(false);
                            let next = drop_release.peek().saturating_add(1);
                            drop_release.set(next);
                        },
                        "Discard draft"
                    }
                }
            }
        }
        { body }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        assignment_section, clean_id, entry_for, follow, gate, holding_slug, path_slug, port_key,
        role_row_key, route_action, slug_ok, view_key, Entry, Gate, Link, RouteAction, Screen,
    };

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 8);
        for (index, tab) in all.iter().enumerate() {
            assert!(!tab.label().is_empty());
            assert!(!all[..index].iter().any(|seen| seen.key() == tab.key()));
            assert!(!all[..index].iter().any(|seen| seen.label() == tab.label()));
        }
    }

    #[test]
    fn manual_lookup_uses_clean_id_bounds_for_all_records() {
        assert_eq!(clean_id(" c1 ").as_deref(), Some("c1"));
        assert_eq!(clean_id("a1").as_deref(), Some("a1"));
        assert_eq!(clean_id(" p1 ").as_deref(), Some("p1"));
        assert_eq!(clean_id("c.v1").as_deref(), Some("c.v1"));
        assert_eq!(clean_id(""), None);
        assert_eq!(clean_id("   "), None);
        assert_eq!(clean_id("a 1"), None);
        assert_eq!(clean_id("a\n1"), None);
        assert_eq!(clean_id("a/1"), None);
        assert_eq!(clean_id("a\\1"), None);
        assert_eq!(clean_id("a%2fb"), None);
        assert_eq!(clean_id("%2e%2e"), None);
        assert_eq!(clean_id("."), None);
        assert_eq!(clean_id(".."), None);
        assert_eq!(clean_id("a?b"), None);
        assert_eq!(clean_id("a#b"), None);
        assert_eq!(clean_id(&"x".repeat(201)), None);
        assert_eq!(clean_id(&"x".repeat(200)).is_some(), true);
    }

    #[test]
    fn entry_links_open_typed_records_in_the_matching_workspace() {
        assert_eq!(entry_for("acme", None), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/c1".to_owned())),
            Entry::Link(Link::Course("c1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/assignment/a1".to_owned())),
            Entry::Link(Link::Assignment("a1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/learner/p1".to_owned())),
            Entry::Link(Link::Learner("p1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/c1?tab=pay".to_owned())),
            Entry::Link(Link::Course("c1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/c1#details".to_owned())),
            Entry::Link(Link::Course("c1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/c.v1".to_owned())),
            Entry::Link(Link::Course("c.v1".to_owned()))
        );
        assert_eq!(entry_for("acme", Some("/".to_owned())), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/learn/acme".to_owned())),
            Entry::Nav
        );
        assert_eq!(entry_for("acme", Some("/nowhere".to_owned())), Entry::Nav);
    }

    #[test]
    fn entry_fails_closed_on_unscoped_or_malformed_record_links() {
        assert_eq!(
            entry_for("acme", Some("/learn/other/course/c1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/bogus/c1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn//acme/course/c1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/has space".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/learn/acme/assignment/{}", "x".repeat(201)))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/..".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/.".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/learner/%2e%2e".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/learner/.%2e".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/c%2f1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/c%5c1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/c\\1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/%zz".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/c%".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/co%2frse/c1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/c1/extra".to_owned())),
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
    fn holding_slug_derives_from_the_link_when_the_host_carries_none() {
        assert!(slug_ok("acme"));
        assert!(slug_ok("a1-b_c"));
        assert!(slug_ok(&"x".repeat(128)));
        assert!(!slug_ok(""));
        assert!(!slug_ok("ACME"));
        assert!(!slug_ok("ac.me"));
        assert!(!slug_ok("ac me"));
        assert!(!slug_ok(&"x".repeat(129)));
        assert_eq!(path_slug("/learn/acme/course/c1").as_deref(), Some("acme"));
        assert_eq!(path_slug("/learn/acme?x=1").as_deref(), Some("acme"));
        assert_eq!(path_slug("/learn/"), None);
        assert_eq!(path_slug("/learn//course/c1"), None);
        assert_eq!(path_slug("/nowhere/acme"), None);
        assert_eq!(
            path_slug("x/holdings/acme/knowledge/learning/records/learning_course/c1"),
            None
        );
        assert_eq!(path_slug("x/learn/acme/course/c1"), None);
        assert_eq!(
            holding_slug(
                "",
                Some("x/holdings/acme/knowledge/learning/records/learning_course/c1")
            ),
            None
        );
        assert_eq!(holding_slug("acme", None), Some("acme".to_owned()));
        assert_eq!(
            holding_slug("acme", Some("/learn/acme/course/c1")),
            Some("acme".to_owned())
        );
        assert_eq!(
            holding_slug("acme", Some("/learn/acme")),
            Some("acme".to_owned())
        );
        assert_eq!(
            holding_slug("", Some("/learn/acme/course/c1")),
            Some("acme".to_owned())
        );
        assert_eq!(
            holding_slug("ACME", Some("/learn/acme/course/c1")),
            Some("acme".to_owned())
        );
    }

    #[test]
    fn holding_slug_fails_closed_on_conflicting_or_absent_slugs() {
        assert_eq!(holding_slug("acme", Some("/learn/other/course/c1")), None);
        assert_eq!(holding_slug("", None), None);
        assert_eq!(holding_slug("", Some("/")), None);
        assert_eq!(holding_slug("", Some("/?product=learn")), None);
        assert_eq!(holding_slug("", Some("/learn//course/c1")), None);
        assert_eq!(holding_slug("", Some("/learn/ACME/course/c1")), None);
        assert_eq!(holding_slug("", Some("/learn/ac.me/course/c1")), None);
        assert_eq!(holding_slug("", Some("/learn/%2e%2e/course/c1")), None);
        assert_eq!(holding_slug("", Some("/learn/ac%5cme/course/c1")), None);
        assert_eq!(holding_slug("", Some("/learn/ac%2fme/course/c1")), None);
    }

    #[test]
    fn standalone_mount_bootstraps_and_gates_before_any_learn_fetch() {
        let source = include_str!("learn.rs");
        let start = source.find("pub fn LearnStandalone").expect("mount");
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
        assert!(!source.contains(concat!("fn live_", "context(")));
        assert!(!source.contains(concat!("fn company_", "selector()")));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpLearnPort::new").expect("port");
        let view = mount.find("HomeView").expect("view");
        assert!(boot < gate_at && gate_at < port && port < view);
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains("Sign in required"));
        assert!(source.contains("products/learn/ui-dioxus/src/learn.css"));
        assert_eq!(mount.matches("style { \"{CSS}\" }").count(), 8);
        let checked = mount.find("context_checked").expect("checked context");
        let derived = mount.find("holding_slug").expect("derived slug");
        let bound_slug = mount
            .find("stand.slug.clone_from(&slug)")
            .expect("bound slug");
        let resolved = mount.find("resolve_context").expect("resolved context");
        assert!(checked < port && derived < port && resolved < gate_at);
        assert!(derived < boot && boot < resolved);
        assert!(checked < derived && derived < bound_slug && bound_slug < boot);
        assert!(mount.contains("resolve_context(live, fallback, denied)"));
        assert!(mount.contains("disagree"));
        assert!(mount.contains("Workspace unavailable"));
        assert!(mount.contains("Configuration unavailable"));
    }

    #[test]
    fn view_key_changes_on_role_course_or_workspace_switch() {
        let held = erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        let base = view_key(Screen::Course, "acme", &held, Some("c1"));
        assert_eq!(base, view_key(Screen::Course, "acme", &held, Some("c1")));
        let role = erpx_client::Context::new("co-acme", "as-9", 4, 2, None, None).expect("context");
        assert_ne!(base, view_key(Screen::Course, "acme", &role, Some("c1")));
        let company =
            erpx_client::Context::new("co-other", "as-7", 4, 2, None, None).expect("context");
        assert_ne!(base, view_key(Screen::Course, "acme", &company, Some("c1")));
        let revised =
            erpx_client::Context::new("co-acme", "as-7", 5, 2, None, None).expect("context");
        assert_ne!(base, view_key(Screen::Course, "acme", &revised, Some("c1")));
        assert_ne!(base, view_key(Screen::Course, "acme", &held, Some("c2")));
        assert_ne!(base, view_key(Screen::Course, "other", &held, Some("c1")));
        assert_ne!(
            base,
            view_key(Screen::Assignment, "acme", &held, Some("c1"))
        );
        assert_ne!(base, view_key(Screen::Course, "acme", &held, None));
        let left = erpx_client::Context::new("a-b", "c", 1, 1, None, None).expect("context");
        let right = erpx_client::Context::new("a", "b-c", 1, 1, None, None).expect("context");
        assert_ne!(
            view_key(Screen::Course, "acme", &left, Some("c1")),
            view_key(Screen::Course, "acme", &right, Some("c1"))
        );
    }

    #[test]
    fn same_window_navigation_follows_the_new_entry_and_keeps_manual_picks() {
        let first = entry_for("acme", Some("/learn/acme/course/c1".to_owned()));
        let second = entry_for("acme", Some("/learn/acme/assignment/a1".to_owned()));
        assert_eq!(
            follow(&first, &second),
            Some((
                Screen::Assignment,
                Some(Link::Assignment("a1".to_owned(), "overview"))
            ))
        );
        let next_course = entry_for("acme", Some("/learn/acme/course/c2".to_owned()));
        assert_eq!(
            follow(&first, &next_course),
            Some((Screen::Course, Some(Link::Course("c2".to_owned()))))
        );
        let learner = entry_for("acme", Some("/learn/acme/learner/p1".to_owned()));
        assert_eq!(
            follow(&first, &learner),
            Some((Screen::Learner, Some(Link::Learner("p1".to_owned()))))
        );
        let root = entry_for("acme", Some("/learn/acme".to_owned()));
        assert_eq!(follow(&second, &root), Some((Screen::Home, None)));
        assert_eq!(follow(&first, &first), None);
        assert_eq!(follow(&Entry::Nav, &Entry::Nav), None);
        let foreign = entry_for("acme", Some("/learn/other/course/c1".to_owned()));
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&first, &foreign), None);
        assert_eq!(
            follow(&foreign, &first),
            Some((Screen::Course, Some(Link::Course("c1".to_owned()))))
        );
    }

    #[test]
    fn second_window_uses_its_own_route_context_and_view_keys() {
        assert_eq!(
            entry_for("other", Some("/learn/other/course/c1".to_owned())),
            Entry::Link(Link::Course("c1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/learn/other/course/c1".to_owned())),
            Entry::Unavailable
        );
        let live = erpx_client::Context::new("co-other", "as-9", 7, 3, None, None).expect("live");
        let fallback = erpx_client::Context::new(
            "co-other",
            "as-9",
            7,
            3,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("fallback");
        let resolved = crate::select::resolve_context(Some(live.clone()), Some(fallback), false)
            .expect("resolved")
            .expect("context");
        assert_eq!(resolved.company(), "co-other");
        assert_eq!(resolved.assignment(), "as-9");
        assert_eq!(resolved.branch(), Some("main"));
        assert_eq!(resolved.department(), Some("ops"));
        let first = erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("first");
        assert_eq!(
            crate::select::resolve_context(Some(live.clone()), Some(first.clone()), false),
            Err(())
        );
        assert_eq!(
            crate::select::resolve_context(Some(live.clone()), Some(live.clone()), true),
            Err(())
        );
        assert_ne!(
            view_key(Screen::Course, "acme", &first, Some("c1")),
            view_key(Screen::Course, "other", &resolved, Some("c1"))
        );
        assert_eq!(
            view_key(Screen::Course, "other", &resolved, Some("c1")),
            view_key(Screen::Course, "other", &resolved, Some("c1"))
        );
    }

    #[test]
    fn changed_bound_context_fails_closed_and_fallback_only_opens_learn_gate() {
        let fallback = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("fallback");
        assert_eq!(
            crate::select::resolve_context(None, Some(fallback.clone()), true),
            Err(())
        );
        assert_eq!(crate::select::resolve_context(None, None, true), Err(()));
        assert_eq!(
            gate(crate::select::resolve_context(None, None, false).expect("resolved")),
            Gate::SignInRequired
        );
        let opened =
            crate::select::resolve_context(None, Some(fallback.clone()), false).expect("resolved");
        let Gate::Open(open) = gate(opened) else {
            panic!("fallback-only context must open the learn gate");
        };
        assert_eq!(open.company(), "co-acme");
        assert_eq!(open.assignment(), "as-7");
        assert_eq!(open.revision(), 4);
        assert_eq!(open.assignment_version(), 2);
        assert_eq!(open.branch(), Some("main"));
        assert_eq!(open.department(), Some("ops"));
        let sparse_live =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("live");
        let merged =
            crate::select::resolve_context(Some(sparse_live.clone()), Some(fallback), false)
                .expect("resolved")
                .expect("context");
        assert_eq!(merged.branch(), Some("main"));
        assert_eq!(merged.department(), Some("ops"));
        assert_ne!(
            view_key(Screen::Course, "acme", &sparse_live, Some("c1")),
            view_key(Screen::Course, "acme", &merged, Some("c1"))
        );
    }

    #[test]
    fn back_navigation_defers_to_the_guard_when_dirty_and_applies_when_clean() {
        let course = entry_for("acme", Some("/learn/acme/course/c1".to_owned()));
        let root = entry_for("acme", Some("/learn/acme".to_owned()));
        let assignment = entry_for("acme", Some("/learn/acme/assignment/a1".to_owned()));
        let next_course = entry_for("acme", Some("/learn/acme/course/c2".to_owned()));
        let current = Some(Link::Course("c1".to_owned()));
        assert_eq!(
            route_action(Screen::Course, current.as_ref(), true, &course, &root),
            RouteAction::Defer(Screen::Home, None)
        );
        assert_eq!(
            route_action(Screen::Course, current.as_ref(), false, &course, &root),
            RouteAction::Apply(Screen::Home, None)
        );
        assert_eq!(
            route_action(Screen::Course, current.as_ref(), true, &course, &assignment),
            RouteAction::Defer(
                Screen::Assignment,
                Some(Link::Assignment("a1".to_owned(), "overview"))
            )
        );
        assert_eq!(
            route_action(
                Screen::Course,
                current.as_ref(),
                true,
                &course,
                &next_course
            ),
            RouteAction::Defer(Screen::Course, Some(Link::Course("c2".to_owned())))
        );
        assert_eq!(
            route_action(
                Screen::Course,
                current.as_ref(),
                false,
                &course,
                &next_course
            ),
            RouteAction::Apply(Screen::Course, Some(Link::Course("c2".to_owned())))
        );
        assert_eq!(
            route_action(Screen::Course, current.as_ref(), true, &course, &course),
            RouteAction::Stay
        );
        assert_eq!(
            route_action(Screen::Home, None, true, &root, &root),
            RouteAction::Stay
        );
        let foreign = entry_for("acme", Some("/learn/other/course/c1".to_owned()));
        assert_eq!(
            route_action(Screen::Course, current.as_ref(), true, &course, &foreign),
            RouteAction::Stay
        );
        assert_eq!(
            route_action(Screen::Course, current.as_ref(), false, &course, &foreign),
            RouteAction::Stay
        );
    }

    #[test]
    fn route_tick_is_read_first_and_back_navigation_passes_the_guard() {
        let source = include_str!("learn.rs");
        let start = source.find("pub fn LearnStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let tick = mount
            .find("crate::select::use_route_tick()")
            .expect("route tick");
        let stand = mount.find("crate::select::stand").expect("stand");
        assert!(tick < stand);
        assert_eq!(mount.matches("use_route_tick()").count(), 1);
        assert!(mount.contains("route_action("));
        assert!(mount.contains("pending_route"));
    }

    #[test]
    fn legacy_list_and_section_deep_links_open_tabs_and_records() {
        assert_eq!(
            entry_for("acme", Some("/learn/acme/courses".to_owned())),
            Entry::Tab(Screen::Courses)
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/assignments".to_owned())),
            Entry::Tab(Screen::Assignments)
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/mine".to_owned())),
            Entry::Tab(Screen::Mine)
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/settings".to_owned())),
            Entry::Tab(Screen::Settings)
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/settings/learners".to_owned())),
            Entry::Tab(Screen::Settings)
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/courses?x=1".to_owned())),
            Entry::Tab(Screen::Courses)
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/c1/overview".to_owned())),
            Entry::Link(Link::Course("c1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/learn/acme/assignment/a1/overview".to_owned())
            ),
            Entry::Link(Link::Assignment("a1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for("acme", Some("/learn/other/courses".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/other/course/c1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/c1/extra".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/learner/p1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/c1/".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/settings/bogus".to_owned())),
            Entry::Unavailable
        );
    }

    #[test]
    fn legacy_holding_course_record_link_opens_typed_course_in_scope() {
        let legacy = "/holdings/acme/knowledge/learning/records/learning_course/c1";
        assert_eq!(
            entry_for("acme", Some(legacy.to_owned())),
            Entry::Link(Link::Course("c1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some(legacy.to_owned())),
            entry_for("acme", Some("/learn/acme/course/c1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some(format!("{legacy}?recordSection=overview"))),
            Entry::Link(Link::Course("c1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some(format!("{legacy}#details"))),
            Entry::Link(Link::Course("c1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some(format!("{legacy}/overview"))),
            Entry::Link(Link::Course("c1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some(format!("{legacy}/overview"))),
            entry_for("acme", Some("/learn/acme/course/c1/overview".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("{legacy}/overview?recordSection=overview"))
            ),
            Entry::Link(Link::Course("c1".to_owned()))
        );
        assert_eq!(path_slug(legacy).as_deref(), Some("acme"));
        assert_eq!(holding_slug("", Some(legacy)), Some("acme".to_owned()));
        assert_eq!(holding_slug("acme", Some(legacy)), Some("acme".to_owned()));
        let shallow = entry_for("acme", Some("/learn/acme".to_owned()));
        assert_eq!(
            follow(&shallow, &entry_for("acme", Some(legacy.to_owned()))),
            Some((Screen::Course, Some(Link::Course("c1".to_owned()))))
        );
        for raw in [
            "/holdings/other/knowledge/learning/records/learning_course/c1",
            "/holdings/acme/knowledge/learning/records/learning_course",
            "/holdings/acme/knowledge/learning/records/learning_course/",
            "/holdings/acme/knowledge/learning/records/learning_course/c1/overview/",
            "/holdings/acme/knowledge/learning/records/learning_course/c1/overview?recordSection=history",
            "/holdings/acme/knowledge/learning/records/learning_course/c1/extra",
            "/holdings/acme/knowledge/learning/records/learning_course/has space",
            "/holdings/acme/knowledge/learning/records/learning_course/ c1",
            "/holdings/acme/knowledge/learning/records/learning_course/c1 ",
            "/holdings/acme/knowledge/learning/records/learning_course/c%2f1",
            "/holdings/acme/knowledge/learning/records/learning_course/c\\1",
            "/holdings/acme/knowledge/learning/records/learning_course/..",
            "/holdings/acme/knowledge/learning/records/learning_course/c1?recordSection=history",
            "/holdings/acme/knowledge/learning/records/learning_course/c1?recordSection=overview&recordSection=overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            holding_slug(
                "acme",
                Some("/holdings/other/knowledge/learning/records/learning_course/c1")
            ),
            None
        );
        assert_eq!(
            holding_slug(
                "",
                Some("/holdings/ACME/knowledge/learning/records/learning_course/c1")
            ),
            None
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/knowledge/learning/courses".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/@record/knowledge/learning/records/learning_course/c1"
                        .to_owned()
                )
            ),
            Entry::Nav
        );
    }

    #[test]
    fn legacy_holding_assignment_record_link_opens_typed_assignment_in_scope() {
        let legacy = "/holdings/acme/knowledge/learning/assignments/a1/overview";
        assert_eq!(
            entry_for("acme", Some(legacy.to_owned())),
            Entry::Link(Link::Assignment("a1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for("acme", Some(legacy.to_owned())),
            entry_for("acme", Some("/learn/acme/assignment/a1/overview".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/knowledge/learning/assignments/a1".to_owned())
            ),
            Entry::Link(Link::Assignment("a1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/knowledge/learning/assignments/a1".to_owned())
            ),
            entry_for("acme", Some("/learn/acme/assignment/a1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some(format!("{legacy}?recordSection=overview"))),
            Entry::Link(Link::Assignment("a1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for("acme", Some(format!("{legacy}#details"))),
            Entry::Link(Link::Assignment("a1".to_owned(), "overview"))
        );
        assert_eq!(path_slug(legacy).as_deref(), Some("acme"));
        assert_eq!(holding_slug("", Some(legacy)), Some("acme".to_owned()));
        assert_eq!(holding_slug("acme", Some(legacy)), Some("acme".to_owned()));
        let shallow = entry_for("acme", Some("/learn/acme".to_owned()));
        assert_eq!(
            follow(&shallow, &entry_for("acme", Some(legacy.to_owned()))),
            Some((
                Screen::Assignment,
                Some(Link::Assignment("a1".to_owned(), "overview"))
            ))
        );
        for raw in [
            "/holdings/other/knowledge/learning/assignments/a1/overview",
            "/holdings/acme/knowledge/learning/assignments/",
            "/holdings/acme/knowledge/learning/assignments/a1/",
            "/holdings/acme/knowledge/learning/assignments/a1/history",
            "/holdings/acme/knowledge/learning/assignments/a1/Overview",
            "/holdings/acme/knowledge/learning/assignments/a1/extra",
            "/holdings/acme/knowledge/learning/assignments/a1/overview/extra",
            "/holdings/acme/knowledge/learning/assignments/has space/overview",
            "/holdings/acme/knowledge/learning/assignments/ a1/overview",
            "/holdings/acme/knowledge/learning/assignments/a1 /overview",
            "/holdings/acme/knowledge/learning/assignments/a%2f1/overview",
            "/holdings/acme/knowledge/learning/assignments/a\\1/overview",
            "/holdings/acme/knowledge/learning/assignments/../overview",
            "/holdings/acme/knowledge/learning/assignments/a1/overview?recordSection=history",
            "/holdings/acme/knowledge/learning/assignments/a1/history?recordSection=overview",
            "/holdings/acme/knowledge/learning/assignments/a1?recordSection=history",
            "/holdings/acme/knowledge/learning/assignments/a1/overview?recordSection=overview&recordSection=overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            holding_slug(
                "acme",
                Some("/holdings/other/knowledge/learning/assignments/a1/overview")
            ),
            None
        );
        assert_eq!(
            holding_slug(
                "",
                Some("/holdings/ACME/knowledge/learning/assignments/a1/overview")
            ),
            None
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/knowledge/learning/assignments".to_owned())
            ),
            Entry::Nav
        );
    }

    #[test]
    fn section_query_on_course_and_assignment_links_fails_closed_on_conflict() {
        assert_eq!(
            entry_for(
                "acme",
                Some("/learn/acme/course/c1?recordSection=overview".to_owned())
            ),
            Entry::Link(Link::Course("c1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/learn/acme/assignment/a1?section=overview".to_owned())
            ),
            Entry::Link(Link::Assignment("a1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/learn/acme/course/c1?%72ecordSection=%6fverview".to_owned())
            ),
            Entry::Link(Link::Course("c1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/learn/acme/course/c1/overview?recordSection=overview".to_owned())
            ),
            Entry::Link(Link::Course("c1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/learn/acme/learner/p1?recordSection=overview".to_owned())
            ),
            Entry::Link(Link::Learner("p1".to_owned()))
        );
        for raw in [
            "/learn/acme/course/c1?recordSection=history",
            "/learn/acme/course/c1?recordSection=overview&recordSection=overview",
            "/learn/acme/course/c1?section=overview&record%53ection=history",
            "/learn/acme/course/c1/overview?recordSection=history",
            "/learn/acme/assignment/a1?recordSection=",
            "/learn/acme/assignment/a1?recordSection=%zz",
            "/learn/acme/assignment/a1?recordSection=%68istory",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
    }

    #[test]
    fn assignment_record_section_preserves_validated_section() {
        assert_eq!(assignment_section("overview"), Some("overview"));
        assert_eq!(assignment_section("history"), None);
        assert_eq!(assignment_section(""), None);
        assert_eq!(assignment_section("Overview"), None);
        assert_eq!(assignment_section(" overview"), None);
        for raw in [
            "/learn/acme/assignment/a1",
            "/learn/acme/assignment/a1/overview",
            "/learn/acme/assignment/a1?section=overview",
            "/learn/acme/assignment/a1?recordSection=overview",
            "/learn/acme/assignment/a1/overview?recordSection=overview",
            "/learn/acme/assignment/a1/overview?section=%6fverview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Assignment("a1".to_owned(), "overview")),
                "{raw}"
            );
        }
        for raw in [
            "/learn/acme/assignment/a1/history",
            "/learn/acme/assignment/a1/Overview",
            "/learn/acme/assignment/a1/overview?recordSection=history",
            "/learn/acme/assignment/a1/overview?section=overview&section=overview",
            "/learn/acme/assignment/a1?section=history",
            "/learn/other/assignment/a1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
    }

    #[test]
    fn assignment_section_link_follows_and_defers_when_dirty() {
        let course = entry_for("acme", Some("/learn/acme/course/c1".to_owned()));
        let sectioned = entry_for(
            "acme",
            Some("/learn/acme/assignment/a1/overview".to_owned()),
        );
        let link = Some(Link::Assignment("a1".to_owned(), "overview"));
        assert_eq!(
            follow(&course, &sectioned),
            Some((Screen::Assignment, link.clone()))
        );
        let current = Some(Link::Course("c1".to_owned()));
        assert_eq!(
            route_action(
                Screen::Assignment,
                link.as_ref(),
                true,
                &sectioned,
                &sectioned
            ),
            RouteAction::Stay
        );
        assert_eq!(
            route_action(Screen::Course, current.as_ref(), true, &course, &sectioned),
            RouteAction::Defer(Screen::Assignment, link)
        );
        assert_eq!(
            route_action(Screen::Course, current.as_ref(), false, &course, &sectioned),
            RouteAction::Apply(
                Screen::Assignment,
                Some(Link::Assignment("a1".to_owned(), "overview"))
            )
        );
    }

    #[test]
    fn assignment_record_section_renders_through_section_surface() {
        let source = include_str!("learn.rs");
        let prod = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(
            prod.contains("AssignmentRecordSection(port.0, slug, id, Some(section.to_owned()))")
        );
        assert!(!prod.contains("AssignmentRecord(port.0, slug, id)"));
        let start = source.find("pub fn LearnStandalone").expect("mount");
        let rest = &source[start..];
        let mount = &rest[..rest.find("#[cfg(test)]").expect("tests")];
        assert!(source.contains("assignment_section.set(section)"));
        assert!(mount.contains("assignment_section.set(\"overview\")"));
        assert!(mount.contains("section: open_assignment_section"));
        assert!(mount.contains("Link::Assignment(id, _)"));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let view_at = mount.find("AssignmentView").expect("assignment view");
        assert!(gate_at < view_at);
    }

    #[test]
    fn legacy_list_links_follow_back_transition_and_defer_when_dirty() {
        let course = entry_for("acme", Some("/learn/acme/course/c1".to_owned()));
        let overview = entry_for("acme", Some("/learn/acme/course/c1/overview".to_owned()));
        assert_eq!(overview, course);
        let courses = entry_for("acme", Some("/learn/acme/courses".to_owned()));
        assert_eq!(follow(&course, &courses), Some((Screen::Courses, None)));
        let current = Some(Link::Course("c1".to_owned()));
        assert_eq!(
            route_action(Screen::Course, current.as_ref(), true, &course, &courses),
            RouteAction::Defer(Screen::Courses, None)
        );
        assert_eq!(
            route_action(Screen::Course, current.as_ref(), false, &course, &courses),
            RouteAction::Apply(Screen::Courses, None)
        );
        let mine = entry_for("acme", Some("/learn/acme/mine".to_owned()));
        let root = entry_for("acme", Some("/learn/acme".to_owned()));
        assert_eq!(follow(&mine, &root), Some((Screen::Home, None)));
        assert_eq!(follow(&courses, &courses), None);
        let foreign = entry_for("acme", Some("/learn/other/courses".to_owned()));
        assert_eq!(follow(&course, &foreign), None);
    }

    #[test]
    fn port_key_stable_until_actor_scope_or_slug_changes() {
        let context = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let headers = vec![
            ("host".to_owned(), "acme.example".to_owned()),
            ("cookie".to_owned(), "session=a".to_owned()),
        ];
        let first = port_key(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &context,
            Some("u-1"),
        );
        assert_eq!(
            first,
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &context,
                Some("u-1")
            )
        );
        assert_ne!(
            first,
            port_key(
                "http://127.0.0.1:3101",
                "acme",
                &headers,
                &context,
                Some("u-1")
            )
        );
        assert_ne!(
            first,
            port_key(
                "http://127.0.0.1:3100",
                "north",
                &headers,
                &context,
                Some("u-1")
            )
        );
        assert_ne!(
            first,
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &context,
                Some("u-2")
            )
        );
        assert_ne!(
            first,
            port_key("http://127.0.0.1:3100", "acme", &headers, &context, None)
        );
        let other_host = vec![
            ("host".to_owned(), "north.example".to_owned()),
            ("cookie".to_owned(), "session=a".to_owned()),
        ];
        assert_ne!(
            first,
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &other_host,
                &context,
                Some("u-1")
            )
        );
        let no_cookie = vec![("host".to_owned(), "acme.example".to_owned())];
        assert_ne!(
            first,
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &no_cookie,
                &context,
                Some("u-1")
            )
        );
        let other_cookie = vec![
            ("host".to_owned(), "acme.example".to_owned()),
            ("cookie".to_owned(), "session=b".to_owned()),
        ];
        let rotated = port_key(
            "http://127.0.0.1:3100",
            "acme",
            &other_cookie,
            &context,
            Some("u-1"),
        );
        assert_eq!(first, rotated);
        assert!(!rotated.contains("session=a"));
        assert!(!rotated.contains("session=b"));
        for changed in [
            erpx_client::Context::new(
                "co-other",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-9",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                5,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                3,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("side".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("sales".to_owned()),
            )
            .expect("context"),
            context.clone().with_module("learn".to_owned()),
            context.clone().with_destination("main".to_owned()),
            context.clone().with_proof("proof-a".to_owned()),
        ] {
            assert_ne!(
                first,
                port_key(
                    "http://127.0.0.1:3100",
                    "acme",
                    &headers,
                    &changed,
                    Some("u-1")
                )
            );
        }
        let proof_a = context.clone().with_proof("proof-a".to_owned());
        let proof_b = context.clone().with_proof("proof-b".to_owned());
        let key_a = port_key(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &proof_a,
            Some("u-1"),
        );
        assert_eq!(
            key_a,
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &proof_b,
                Some("u-1")
            )
        );
        assert!(!key_a.contains("proof-a"));
        let left = erpx_client::Context::new("a-b", "c", 1, 1, None, None).expect("context");
        let right = erpx_client::Context::new("a", "b-c", 1, 1, None, None).expect("context");
        assert_ne!(
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &left,
                Some("u-1")
            ),
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &right,
                Some("u-1")
            )
        );
    }

    #[test]
    fn standalone_port_is_memoized_on_actor_scope_headers_and_slug() {
        let source = include_str!("learn.rs");
        let start = source.find("pub fn LearnStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("let (live, actor, denied)"));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let key_at = mount.find("let key = port_key(").expect("port key");
        let memo_at = mount
            .find("let mut port_memo = use_signal")
            .expect("port memo");
        let port_at = mount.find("HttpLearnPort::new").expect("port");
        let screen_at = mount.find("let mut screen = use_signal").expect("screen");
        assert!(gate_at < key_at && key_at < memo_at && memo_at < port_at);
        assert!(memo_at < screen_at);
        assert!(mount.contains("actor.as_deref()"));
        assert!(mount.contains("current.1 != stand.headers"));
        assert!(mount.contains("current.2 != proof"));
        assert!(mount.contains("memoized learn port"));
        assert_eq!(mount.matches("Arc::new(http)").count(), 1);
        assert!(!mount.contains("let port: Arc<dyn LearnPort> = Arc::new(http)"));
    }

    #[test]
    fn bare_nav_mounts_learn_index_and_non_bare_routes_stay() {
        let raws: [Option<String>; 4] = [
            None,
            Some("/".to_owned()),
            Some("/learn/acme".to_owned()),
            Some("/nowhere".to_owned()),
        ];
        for raw in raws {
            assert_eq!(entry_for("acme", raw), Entry::Nav);
        }
        let course = entry_for("acme", Some("/learn/acme/course/c1".to_owned()));
        let root = entry_for("acme", Some("/learn/acme".to_owned()));
        assert_eq!(follow(&Entry::Nav, &Entry::Nav), None);
        assert_eq!(follow(&course, &root), Some((Screen::Home, None)));
        assert_eq!(
            follow(&root, &course),
            Some((Screen::Course, Some(Link::Course("c1".to_owned()))))
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/courses".to_owned())),
            Entry::Tab(Screen::Courses)
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/assignments".to_owned())),
            Entry::Tab(Screen::Assignments)
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/mine".to_owned())),
            Entry::Tab(Screen::Mine)
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/settings".to_owned())),
            Entry::Tab(Screen::Settings)
        );
        assert_eq!(course, Entry::Link(Link::Course("c1".to_owned())));
        assert_eq!(
            entry_for("acme", Some("/learn/acme/assignment/a1".to_owned())),
            Entry::Link(Link::Assignment("a1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/learner/p1".to_owned())),
            Entry::Link(Link::Learner("p1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/learn/other/courses".to_owned())),
            Entry::Unavailable
        );
        let source = include_str!("learn.rs");
        let prod = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(prod.contains("LearnIndex, LearnPort"));
        assert!(prod.contains("LearnIndex(port.0, slug)"));
        assert!(!prod.contains("LearnHome(port.0, slug)"));
        assert!(prod.contains("CourseList(port.0, slug)"));
        let start = source.find("pub fn LearnStandalone").expect("mount");
        let rest = &source[start..];
        let mount = &rest[..rest.find("#[cfg(test)]").expect("tests")];
        assert!(mount.contains("Screen::Home =>"));
        assert!(mount.find("Gate::Open").expect("gate") < mount.find("HomeView").expect("view"));
    }

    #[test]
    fn choose_work_role_deep_link_validates_company_and_slug_before_reads() {
        let next = "%2Fholdings%2Facme%2Fknowledge%2Flearning%2Fcourses";
        let role = Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
            company: "co-acme".to_owned(),
            next: "/holdings/acme/knowledge/learning/courses".to_owned(),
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
            Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
                company: "co-acme".to_owned(),
                next: "/holdings/acme/knowledge/learning/courses".to_owned(),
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
            Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
                company: "co-northstar".to_owned(),
                next: "/holdings/northstar/home".to_owned(),
                changed: false,
            }))
        );
        for raw in [
            "/choose-work-role".to_owned(),
            "/choose-work-role?companyId=co-acme".to_owned(),
            "/choose-work-role?next=%2Fholdings%2Facme%2Fhome".to_owned(),
            format!("/choose-work-role/extra?companyId=co-acme&next={next}"),
            "/choose-work-role?companyId=co-acme&next=%2Fholdings%2Fother%2Fhome".to_owned(),
            "/choose-work-role?companyId=co%20acme&next=%2Fholdings%2Facme%2Fhome".to_owned(),
            "/choose-work-role?companyId=co-acme&next=%2Fchoose-work-role".to_owned(),
            "/holdings/other/choose-work-role?companyId=co-acme&next=%2Fholdings%2Fother%2Fhome"
                .to_owned(),
            format!("/holdings/acme/choose-work-role/extra?companyId=co-acme&next={next}"),
            "/holdings/acme/choose-work-role".to_owned(),
            format!("/learn/acme/choose-work-role?companyId=co-acme&next={next}"),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "foreign or malformed work role link must fail closed: {raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/choose-work-role?companyId=co-acme&next={next}&extra=1#frag"
                ))
            ),
            role.clone()
        );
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
            follow(&Entry::Nav, &role),
            Some((
                Screen::RoleChoice,
                Some(Link::RoleChoice(crate::role_choice::RoleEntry {
                    company: "co-acme".to_owned(),
                    next: "/holdings/acme/knowledge/learning/courses".to_owned(),
                    changed: false,
                }))
            ))
        );
        assert_eq!(follow(&role, &role), None);
        let course = entry_for("acme", Some("/learn/acme/course/c1".to_owned()));
        let current = Some(Link::Course("c1".to_owned()));
        assert_eq!(
            route_action(Screen::Course, current.as_ref(), true, &course, &role),
            RouteAction::Defer(
                Screen::RoleChoice,
                Some(Link::RoleChoice(crate::role_choice::RoleEntry {
                    company: "co-acme".to_owned(),
                    next: "/holdings/acme/knowledge/learning/courses".to_owned(),
                    changed: false,
                }))
            )
        );
        assert!(!Screen::all().contains(&Screen::RoleChoice));
        assert_eq!(Screen::RoleChoice.key(), "learn-role-choice");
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
        let source = include_str!("learn.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("role_query(&format!(\"?{query}\"))"));
        assert!(production.contains("role.next.split('/').nth(2) != Some(slug)"));
        let start = source.find("pub fn LearnStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert!(mount.contains("role.company == role_company"));
        assert!(mount.contains("RoleChoiceView"));
        assert!(mount.contains("HttpRolePort::new"));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let role_at = mount.find("role.company == role_company").expect("role gate");
        assert!(gate_at < role_at);
    }
}
