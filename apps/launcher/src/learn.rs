use std::sync::Arc;

use dioxus::prelude::*;
use erpx_learn_product_ui::{
    AssignmentList, AssignmentRecord, CourseList, CourseRecord, HttpLearnPort, LearnHome,
    LearnPort, LearnerRecordPaneSection, LearnerSettings, MineList,
};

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

fn lookup_ready(value: &str) -> bool {
    let trimmed = value.trim();
    !trimmed.is_empty()
        && trimmed.chars().count() <= 200
        && !trimmed.chars().any(char::is_control)
}

fn clean_id(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()
        && text.chars().count() <= 200
        && !text
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace() || ch == '/' || ch == '?' || ch == '#'))
    .then(|| text.to_owned())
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
    LearnerRecordPaneSection(port.0, slug, id, None)
}

#[component]
pub fn LearnStandalone() -> Element {
    let stand = crate::select::stand("LEARN");
    let mut http = HttpLearnPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    );
    if let Some(context) = crate::select::context("LEARN") {
        http = http.with_context(context);
    }
    let port: Arc<dyn LearnPort> = Arc::new(http);
    let entry = entry_for(&stand.slug, raw_route(&stand.slug));
    let slug = stand.slug;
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
                                    let query = course_text.read().trim().to_owned();
                                    if lookup_ready(&query) {
                                        course_id.set(Some(query));
                                    }
                                }
                            },
                        }
                        button {
                            class: "lrn-btn lrn-btn-ghost",
                            type: "button",
                            disabled: !lookup_ready(&course_value),
                            onclick: move |_| {
                                let query = course_text.read().trim().to_owned();
                                if lookup_ready(&query) {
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
                                    let query = assignment_text.read().trim().to_owned();
                                    if lookup_ready(&query) {
                                        assignment_id.set(Some(query));
                                    }
                                }
                            },
                        }
                        button {
                            class: "lrn-btn lrn-btn-ghost",
                            type: "button",
                            disabled: !lookup_ready(&assignment_value),
                            onclick: move |_| {
                                let query = assignment_text.read().trim().to_owned();
                                if lookup_ready(&query) {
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
                                    let query = learner_text.read().trim().to_owned();
                                    if lookup_ready(&query) {
                                        learner_id.set(Some(query));
                                    }
                                }
                            },
                        }
                        button {
                            class: "lrn-btn lrn-btn-ghost",
                            type: "button",
                            disabled: !lookup_ready(&learner_value),
                            onclick: move |_| {
                                let query = learner_text.read().trim().to_owned();
                                if lookup_ready(&query) {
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
    rsx! {
        nav { class: "lrn-controls", aria_label: "Learn screens",
            for tab in Screen::all() {
                button {
                    key: "{tab.key()}",
                    class: if tab == active { "lrn-btn" } else { "lrn-btn lrn-btn-ghost" },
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
    use super::{Entry, Link, Screen, clean_id, entry_for, lookup_ready};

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
    fn lookup_ready_needs_bounded_nonblank_text() {
        assert!(!lookup_ready(""));
        assert!(!lookup_ready("  "));
        assert!(lookup_ready(" c1 "));
        assert!(lookup_ready("a1"));
        assert!(lookup_ready("  a1  "));
        assert!(!lookup_ready("a\n1"));
        assert!(!lookup_ready(&"x".repeat(201)));
        assert!(lookup_ready(&"x".repeat(200)));
        assert_eq!(clean_id("  c1  ").as_deref(), Some("c1"));
        assert_eq!(clean_id(""), None);
        assert_eq!(clean_id("   "), None);
        assert_eq!(clean_id("a 1"), None);
        assert_eq!(clean_id("a\n1"), None);
        assert_eq!(clean_id("a/1"), None);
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
    }
}
