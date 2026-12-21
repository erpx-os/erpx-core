use std::sync::Arc;

use dioxus::prelude::*;
use erpx_learn_product_ui::{
    AssignmentList, AssignmentRecord, CourseList, CourseRecord, HttpLearnPort, LearnGuard,
    LearnHome, LearnPort, LearnerRecord, LearnerSettings, MineList,
};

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
    let mut parts = path.split('/');
    if parts.next() != Some("") || parts.next() != Some("learn") {
        return None;
    }
    let slug = parts.next()?;
    slug_ok(slug).then(|| slug.to_owned())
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
    Assignment(String),
    Learner(String),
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
    if !path.starts_with("/learn/") {
        return Entry::Nav;
    }
    if !erpx_ui::valid_return_path(&raw) {
        return Entry::Unavailable;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "learn" && parts[2] == slug {
        return Entry::Nav;
    }
    if parts.len() != 5 || parts[0] != "" || parts[1] != "learn" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let id = parts[4];
    if id.trim() != id || clean_id(id).is_none() {
        return Entry::Unavailable;
    }
    match parts[3] {
        "course" => Entry::Link(Link::Course(id.to_owned())),
        "assignment" => Entry::Link(Link::Assignment(id.to_owned())),
        "learner" => Entry::Link(Link::Learner(id.to_owned())),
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
        if let Some(route) = crate::select::setting("ERPX_LEARN_ROUTE") {
            return Some(route);
        }
        synthesized_route(slug)
    }
}

fn resolve_context(
    live: Option<erpx_client::Context>,
    fallback: Option<erpx_client::Context>,
) -> Result<Option<erpx_client::Context>, ()> {
    if let (Some(live), Some(fallback)) = (&live, &fallback) {
        let contested = live.company() != fallback.company()
            || live.assignment() != fallback.assignment()
            || live.revision() != fallback.revision()
            || live.assignment_version() != fallback.assignment_version();
        if contested {
            return Err(());
        }
    }
    Ok(live.or(fallback))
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
) -> Option<erpx_client::Context> {
    let mut inbox = erpx_client::HttpInbox::new(
        base.to_owned(),
        slug.to_owned(),
        headers.to_vec(),
        erpx_ui::live_transport(),
    )
    .with_requested_company(company_selector());
    let _ = inbox.bootstrap();
    inbox.context().cloned()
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
    LearnHome(port.0, slug)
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
fn AssignmentView(port: Port, slug: String, id: String) -> Element {
    AssignmentRecord(port.0, slug, id)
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

#[component]
pub fn LearnStandalone() -> Element {
    let stand = crate::select::stand("LEARN");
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
    let held = use_signal(|| live_context(&stand.base, &slug, &stand.headers));
    let context = match resolve_context(held.read().clone(), fallback) {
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
    let http = HttpLearnPort::new(
        stand.base,
        slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    )
    .with_context(context);
    let port: Arc<dyn LearnPort> = Arc::new(http);
    let entry = entry_for(&slug, raw);
    let linked_screen = match &entry {
        Entry::Link(Link::Course(_)) => Screen::Course,
        Entry::Link(Link::Assignment(_)) => Screen::Assignment,
        Entry::Link(Link::Learner(_)) => Screen::Learner,
        Entry::Nav | Entry::Unavailable => Screen::Home,
    };
    let linked_course = match &entry {
        Entry::Link(Link::Course(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_assignment = match &entry {
        Entry::Link(Link::Assignment(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_learner = match &entry {
        Entry::Link(Link::Learner(id)) => Some(id.clone()),
        _ => None,
    };
    let mut screen = use_signal(|| linked_screen);
    let mut course_text = use_signal(|| linked_course.clone().unwrap_or_default());
    let mut course_id = use_signal(|| linked_course.clone());
    let mut assignment_text = use_signal(|| linked_assignment.clone().unwrap_or_default());
    let mut assignment_id = use_signal(|| linked_assignment.clone());
    let mut learner_text = use_signal(|| linked_learner.clone().unwrap_or_default());
    let mut learner_id = use_signal(|| linked_learner.clone());
    let learn_dirty = use_signal(|| false);
    let learn_pending = use_signal(|| false);
    let learn_release = use_signal(|| 0u64);
    let mut learn_guard = use_context_provider(|| LearnGuard {
        dirty: learn_dirty,
        pending: learn_pending,
        release: learn_release,
    });
    let mut pending_screen = use_signal(|| None::<Screen>);
    let go = Callback::new(move |target: Screen| {
        if target != *screen.peek() && *learn_guard.dirty.peek() {
            pending_screen.set(Some(target));
            learn_guard.pending.set(true);
        } else {
            screen.set(target);
        }
    });
    use_effect(move || {
        if *learn_guard.release.read() > 0 {
            if let Some(target) = pending_screen.write().take() {
                screen.set(target);
            }
        }
    });
    let active = *screen.read();
    let course_value = course_text.read().clone();
    let open_course = course_id.read().clone();
    let assignment_value = assignment_text.read().clone();
    let open_assignment = assignment_id.read().clone();
    let learner_value = learner_text.read().clone();
    let open_learner = learner_id.read().clone();
    let view = Port(port.clone());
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
            div { key: "{Screen::Home.key()}",
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Courses => rsx! {
            div { key: "{Screen::Courses.key()}",
                CoursesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Course => rsx! {
            div { class: "lrn-root",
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
                div { key: "learn-course-{id}",
                    CourseView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Assignments => rsx! {
            div { key: "{Screen::Assignments.key()}",
                AssignmentsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Assignment => rsx! {
            div { class: "lrn-root",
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
                                }
                            },
                            "Open assignment"
                        }
                    }
                }
            }
            if let Some(id) = &open_assignment {
                div { key: "learn-assignment-{id}",
                    AssignmentView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Mine => rsx! {
            div { key: "{Screen::Mine.key()}",
                MineView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Settings => rsx! {
            div { key: "{Screen::Settings.key()}",
                SettingsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Learner => rsx! {
            div { class: "lrn-root",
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
                div { key: "learn-learner-{id}",
                    LearnerView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
    };
    let mut keep_pending = learn_pending;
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
                        onclick: move |_| keep_pending.set(false),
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
        Entry, Gate, Link, Screen, clean_id, entry_for, gate, holding_slug, path_slug,
        resolve_context, slug_ok,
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
            Entry::Link(Link::Assignment("a1".to_owned()))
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
    fn resolve_context_rejects_contested_stamps_and_keeps_agreeing_ones() {
        let live = erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("live");
        let agreeing = erpx_client::Context::new("co-acme", "as-7", 4, 2, Some("main".to_owned()), None)
            .expect("agree");
        let other_company =
            erpx_client::Context::new("co-other", "as-7", 4, 2, None, None).expect("other");
        let stale_revision =
            erpx_client::Context::new("co-acme", "as-7", 3, 2, None, None).expect("stale");
        assert_eq!(resolve_context(None, None), Ok(None));
        assert_eq!(
            resolve_context(Some(live.clone()), None),
            Ok(Some(live.clone()))
        );
        assert_eq!(
            resolve_context(None, Some(live.clone())),
            Ok(Some(live.clone()))
        );
        assert!(resolve_context(Some(agreeing.clone()), Some(live.clone())).is_ok());
        assert_eq!(
            resolve_context(Some(agreeing), Some(live.clone())),
            Ok(Some(
                erpx_client::Context::new("co-acme", "as-7", 4, 2, Some("main".to_owned()), None)
                    .expect("agree")
            ))
        );
        assert_eq!(
            resolve_context(Some(other_company), Some(live.clone())),
            Err(())
        );
        assert_eq!(
            resolve_context(Some(live), Some(stale_revision)),
            Err(())
        );
    }

    #[test]
    fn standalone_mount_bootstraps_and_gates_before_any_learn_fetch() {
        let source = include_str!("learn.rs");
        let start = source.find("pub fn LearnStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount.find("live_context").expect("bootstrap");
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
        let resolved = mount.find("resolve_context").expect("resolved context");
        assert!(checked < port && derived < port && resolved < gate_at);
        assert!(mount.contains("Workspace unavailable"));
        assert!(mount.contains("Configuration unavailable"));
    }
}
