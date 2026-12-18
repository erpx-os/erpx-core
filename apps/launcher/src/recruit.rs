use std::sync::Arc;

use dioxus::prelude::*;
use erpx_recruit_product_ui::{
    ApplicationList, ApplicationRecord, CandidatePipeline, CandidatePrivacyRecord,
    HttpRecruitPort, RecruitHome, RecruitPort, RequisitionList, RequisitionRecord,
};

#[derive(Clone)]
struct Port(Arc<dyn RecruitPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Home,
    Requisitions,
    Requisition,
    Pipeline,
    Applications,
    Application,
    Privacy,
}

impl Screen {
    fn all() -> [Screen; 7] {
        [
            Screen::Home,
            Screen::Requisitions,
            Screen::Requisition,
            Screen::Pipeline,
            Screen::Applications,
            Screen::Application,
            Screen::Privacy,
        ]
    }

    fn key(self) -> &'static str {
        match self {
            Screen::Home => "rec-home",
            Screen::Requisitions => "rec-requisitions",
            Screen::Requisition => "rec-requisition",
            Screen::Pipeline => "rec-pipeline",
            Screen::Applications => "rec-applications",
            Screen::Application => "rec-application",
            Screen::Privacy => "rec-privacy",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Screen::Home => "Home",
            Screen::Requisitions => "Requisitions",
            Screen::Requisition => "Requisition",
            Screen::Pipeline => "Candidate pipeline",
            Screen::Applications => "Applications",
            Screen::Application => "Application",
            Screen::Privacy => "Candidate privacy",
        }
    }
}

fn ready(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty() && text.chars().count() <= 200 && !text.chars().any(char::is_control)
}

fn lookup(
    title: &'static str,
    open: &'static str,
    mut text: Signal<String>,
    mut picked: Signal<Option<String>>,
) -> Element {
    let value = text.read().clone();
    rsx! {
        div { class: "rec-root",
            section { class: "rec-card", aria_label: "{title}",
                h2 { class: "rec-h2", "{title}" }
                input {
                    class: "rec-input",
                    type: "text",
                    value: "{value}",
                    placeholder: "{title} ID",
                    aria_label: "{title} ID",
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
                    class: "rec-btn rec-btn-ghost",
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

#[component]
fn HomeView(port: Port, slug: String) -> Element {
    RecruitHome(port.0, slug)
}

#[component]
fn ReqsView(port: Port, slug: String) -> Element {
    RequisitionList(port.0, slug)
}

#[component]
fn ReqView(port: Port, slug: String, id: String) -> Element {
    RequisitionRecord(port.0, slug, id)
}

#[component]
fn PipelineView(port: Port, slug: String) -> Element {
    CandidatePipeline(port.0, slug)
}

#[component]
fn AppsView(port: Port, slug: String) -> Element {
    ApplicationList(port.0, slug)
}

#[component]
fn AppView(port: Port, slug: String, id: String) -> Element {
    ApplicationRecord(port.0, slug, id)
}

#[component]
fn PrivacyView(port: Port, slug: String, candidate_id: String) -> Element {
    CandidatePrivacyRecord(port.0, slug, candidate_id)
}

#[component]
pub fn RecruitStandalone() -> Element {
    let stand = crate::select::stand("RECRUIT");
    let mut http = HttpRecruitPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    );
    if let Some(context) = crate::select::context("RECRUIT") {
        http = http.with_context(context);
    }
    let port: Arc<dyn RecruitPort> = Arc::new(http);
    let slug = stand.slug;
    let mut screen = use_signal(|| Screen::Home);
    let req_text = use_signal(String::new);
    let req_id = use_signal(|| None::<String>);
    let app_text = use_signal(String::new);
    let app_id = use_signal(|| None::<String>);
    let cand_text = use_signal(String::new);
    let cand_id = use_signal(|| None::<String>);
    let active = *screen.read();
    let open_req = req_id.read().clone();
    let open_app = app_id.read().clone();
    let open_cand = cand_id.read().clone();
    let view = Port(port.clone());
    let body = match active {
        Screen::Home => rsx! {
            div {
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Requisitions => rsx! {
            div {
                ReqsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Requisition => rsx! {
            { lookup("Requisition", "Open requisition", req_text, req_id) }
            if let Some(id) = &open_req {
                div { key: "rec-requisition-{id}",
                    ReqView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Pipeline => rsx! {
            div {
                PipelineView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Applications => rsx! {
            div {
                AppsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Application => rsx! {
            { lookup("Application", "Open application", app_text, app_id) }
            if let Some(id) = &open_app {
                div { key: "rec-application-{id}",
                    AppView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Privacy => rsx! {
            { lookup("Candidate", "Open candidate privacy", cand_text, cand_id) }
            if let Some(id) = &open_cand {
                div { key: "rec-privacy-{id}",
                    PrivacyView { port: view.clone(), slug: slug.clone(), candidate_id: id.clone() }
                }
            }
        },
    };
    rsx! {
        nav { aria_label: "Recruit screens",
            button {
                class: if active == Screen::Home { "rec-btn" } else { "rec-btn rec-btn-ghost" },
                type: "button",
                aria_pressed: if active == Screen::Home { "true" } else { "false" },
                onclick: move |_| screen.set(Screen::Home),
                "{Screen::Home.label()}"
            }
            button {
                class: if active == Screen::Requisitions { "rec-btn" } else { "rec-btn rec-btn-ghost" },
                type: "button",
                aria_pressed: if active == Screen::Requisitions { "true" } else { "false" },
                onclick: move |_| screen.set(Screen::Requisitions),
                "{Screen::Requisitions.label()}"
            }
            button {
                class: if active == Screen::Requisition { "rec-btn" } else { "rec-btn rec-btn-ghost" },
                type: "button",
                aria_pressed: if active == Screen::Requisition { "true" } else { "false" },
                onclick: move |_| screen.set(Screen::Requisition),
                "{Screen::Requisition.label()}"
            }
            button {
                class: if active == Screen::Pipeline { "rec-btn" } else { "rec-btn rec-btn-ghost" },
                type: "button",
                aria_pressed: if active == Screen::Pipeline { "true" } else { "false" },
                onclick: move |_| screen.set(Screen::Pipeline),
                "{Screen::Pipeline.label()}"
            }
            button {
                class: if active == Screen::Applications { "rec-btn" } else { "rec-btn rec-btn-ghost" },
                type: "button",
                aria_pressed: if active == Screen::Applications { "true" } else { "false" },
                onclick: move |_| screen.set(Screen::Applications),
                "{Screen::Applications.label()}"
            }
            button {
                class: if active == Screen::Application { "rec-btn" } else { "rec-btn rec-btn-ghost" },
                type: "button",
                aria_pressed: if active == Screen::Application { "true" } else { "false" },
                onclick: move |_| screen.set(Screen::Application),
                "{Screen::Application.label()}"
            }
            button {
                class: if active == Screen::Privacy { "rec-btn" } else { "rec-btn rec-btn-ghost" },
                type: "button",
                aria_pressed: if active == Screen::Privacy { "true" } else { "false" },
                onclick: move |_| screen.set(Screen::Privacy),
                "{Screen::Privacy.label()}"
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
    fn ready_needs_bounded_nonblank_id() {
        assert!(ready("req-1"));
        assert!(ready("  req-1  "));
        assert!(!ready(""));
        assert!(!ready("   "));
        assert!(!ready("req\n1"));
        assert!(!ready(&"x".repeat(201)));
        assert!(ready(&"x".repeat(200)));
    }
}
