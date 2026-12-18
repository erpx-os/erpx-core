use std::sync::Arc;

use dioxus::prelude::*;
use erpx_learn_product_ui::{
    AssignmentList, AssignmentRecord, CourseList, CourseRecord, HttpLearnPort, LearnHome,
    LearnPort, LearnerRecord, LearnerSettings, MineList,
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
    let slug = stand.slug;
    let mut screen = use_signal(|| Screen::Home);
    let mut course_text = use_signal(String::new);
    let mut course_id = use_signal(|| None::<String>);
    let mut assignment_text = use_signal(String::new);
    let mut assignment_id = use_signal(|| None::<String>);
    let mut learner_text = use_signal(String::new);
    let mut learner_id = use_signal(|| None::<String>);
    let active = *screen.read();
    let course_value = course_text.read().clone();
    let open_course = course_id.read().clone();
    let assignment_value = assignment_text.read().clone();
    let open_assignment = assignment_id.read().clone();
    let learner_value = learner_text.read().clone();
    let open_learner = learner_id.read().clone();
    let view = Port(port.clone());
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
    use super::{Screen, lookup_ready};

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
    }
}
