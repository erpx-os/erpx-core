use std::sync::Arc;

use dioxus::prelude::*;
use erpx_projects_product_ui::{
    HttpProjectsPort, MilestoneList, ProjectActuals, ProjectList, ProjectMembers, ProjectRecord,
    ProjectsHome, ProjectsPort, WbsRecord,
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
}

impl Screen {
    fn all() -> [Screen; 7] {
        [
            Screen::Home,
            Screen::Projects,
            Screen::Record,
            Screen::Milestones,
            Screen::Members,
            Screen::Wbs,
            Screen::Actuals,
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
        }
    }
}

fn ready(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty() && text.chars().count() <= 100
}

fn lookup(
    title: &'static str,
    open: &'static str,
    mut text: Signal<String>,
    mut picked: Signal<Option<String>>,
) -> Element {
    let value = text.read().clone();
    rsx! {
        div { class: "proj-root",
            section { class: "proj-card", aria_label: "{title}",
                h2 { class: "proj-h2", "{title}" }
                div { class: "proj-form",
                    label { class: "proj-label", "Project ID" }
                    input {
                        class: "proj-input",
                        type: "text",
                        value: "{value}",
                        placeholder: "Project ID",
                        aria_label: "Project ID",
                        oninput: move |evt| text.set(evt.value()),
                        onkeydown: move |event| {
                            if event.key() == Key::Named(NamedKey::Enter) {
                                let query = text.read().trim().to_owned();
                                if ready(&query) {
                                    picked.set(Some(query));
                                }
                            }
                        },
                    }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        type: "button",
                        disabled: !ready(&value),
                        onclick: move |_| {
                            let query = text.read().trim().to_owned();
                            if ready(&query) {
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
pub fn ProjectsStandalone() -> Element {
    let stand = crate::select::stand("PROJECTS");
    let mut http = HttpProjectsPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    );
    if let Some(context) = crate::select::context("PROJECTS") {
        http = http.with_context(context);
    }
    let port: Arc<dyn ProjectsPort> = Arc::new(http);
    let slug = stand.slug;
    let mut screen = use_signal(|| Screen::Home);
    let text = use_signal(String::new);
    let picked = use_signal(|| None::<String>);
    let active = *screen.read();
    let open = picked.read().clone();
    let view = Port(port.clone());
    let body = match active {
        Screen::Home => rsx! {
            div {
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Projects => rsx! {
            div {
                ProjectsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Record => rsx! {
            { lookup("Project record", "Open project", text, picked) }
            if let Some(id) = &open {
                div { key: "proj-record-{id}",
                    RecordView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Milestones => rsx! {
            { lookup("Milestones", "Open milestones", text, picked) }
            if let Some(id) = &open {
                div { key: "proj-milestones-{id}",
                    MilestonesView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Members => rsx! {
            { lookup("Members", "Open members", text, picked) }
            if let Some(id) = &open {
                div { key: "proj-members-{id}",
                    MembersView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Wbs => rsx! {
            { lookup("Work breakdown", "Open work breakdown", text, picked) }
            if let Some(id) = &open {
                div { key: "proj-wbs-{id}",
                    WbsView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Actuals => rsx! {
            { lookup("Actuals", "Open actuals", text, picked) }
            if let Some(id) = &open {
                div { key: "proj-actuals-{id}",
                    ActualsView { port: view.clone(), slug: slug.clone(), id: id.clone() }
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
    use super::{Screen, ready};

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 7);
        for (index, tab) in all.iter().enumerate() {
            assert!(!tab.label().is_empty());
            assert!(!all[..index].iter().any(|seen| seen.key() == tab.key()));
            assert!(!all[..index].iter().any(|seen| seen.label() == tab.label()));
        }
    }

    #[test]
    fn lookup_ready_needs_short_nonblank_text() {
        assert!(ready("project-1"));
        assert!(ready("  project-1  "));
        assert!(!ready(""));
        assert!(!ready("   "));
        assert!(!ready(&"x".repeat(101)));
    }
}
