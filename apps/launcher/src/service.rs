use std::sync::Arc;

use dioxus::prelude::*;
use erpx_service_product_ui::{
    CollaborationList, ExceptionList, ExceptionRecord, HttpServicePort, JobList, JobRecord,
    ServiceHome, ServicePort, SupportRecord,
};

#[derive(Clone)]
struct Port(Arc<dyn ServicePort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Home,
    Jobs,
    Job,
    Exceptions,
    Exception,
    Support,
    Collaboration,
}

impl Screen {
    fn all() -> [Screen; 7] {
        [
            Screen::Home,
            Screen::Jobs,
            Screen::Job,
            Screen::Exceptions,
            Screen::Exception,
            Screen::Support,
            Screen::Collaboration,
        ]
    }

    fn key(self) -> &'static str {
        match self {
            Screen::Home => "svc-home",
            Screen::Jobs => "svc-jobs",
            Screen::Job => "svc-job",
            Screen::Exceptions => "svc-exceptions",
            Screen::Exception => "svc-exception",
            Screen::Support => "svc-support",
            Screen::Collaboration => "svc-collaboration",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Screen::Home => "Home",
            Screen::Jobs => "Jobs",
            Screen::Job => "Job",
            Screen::Exceptions => "Exceptions",
            Screen::Exception => "Exception",
            Screen::Support => "Support",
            Screen::Collaboration => "Collaboration",
        }
    }
}

fn ready(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty() && text.chars().count() <= 100
}

#[component]
fn HomeView(port: Port, slug: String) -> Element {
    ServiceHome(port.0, slug)
}

#[component]
fn JobsView(port: Port, slug: String) -> Element {
    JobList(port.0, slug)
}

#[component]
fn JobView(port: Port, slug: String, id: String) -> Element {
    JobRecord(port.0, slug, id)
}

#[component]
fn ExceptionsView(port: Port, slug: String) -> Element {
    ExceptionList(port.0, slug)
}

#[component]
fn ExceptionView(port: Port, slug: String, id: String) -> Element {
    ExceptionRecord(port.0, slug, id)
}

#[component]
fn SupportView(port: Port, slug: String, id: String) -> Element {
    SupportRecord(port.0, slug, id)
}

#[component]
fn CollaborationView(port: Port, slug: String) -> Element {
    CollaborationList(port.0, slug)
}

#[component]
pub fn ServiceStandalone() -> Element {
    let stand = crate::select::stand("SERVICE");
    let mut http = HttpServicePort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    );
    if let Some(context) = crate::select::context("SERVICE") {
        http = http.with_context(context);
    }
    let port: Arc<dyn ServicePort> = Arc::new(http);
    let slug = stand.slug;
    let mut screen = use_signal(|| Screen::Home);
    let mut job_text = use_signal(String::new);
    let mut job_id = use_signal(|| None::<String>);
    let mut exc_text = use_signal(String::new);
    let mut exc_id = use_signal(|| None::<String>);
    let mut sup_text = use_signal(String::new);
    let mut sup_id = use_signal(|| None::<String>);
    let active = *screen.read();
    let job_value = job_text.read().clone();
    let open_job = job_id.read().clone();
    let exc_value = exc_text.read().clone();
    let open_exc = exc_id.read().clone();
    let sup_value = sup_text.read().clone();
    let open_sup = sup_id.read().clone();
    let view = Port(port.clone());
    let body = match active {
        Screen::Home => rsx! {
            div { key: "{Screen::Home.key()}",
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Jobs => rsx! {
            div { key: "{Screen::Jobs.key()}",
                JobsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Job => rsx! {
            div { class: "svc-root",
                section { class: "svc-card", aria_label: "Job lookup",
                    h2 { class: "svc-h2", "Job" }
                    div { class: "svc-form",
                        div { class: "svc-filter",
                            input {
                                class: "svc-input",
                                type: "text",
                                value: "{job_value}",
                                placeholder: "Job number",
                                aria_label: "Job number",
                                oninput: move |evt| job_text.set(evt.value()),
                                onkeydown: move |event| {
                                    if event.key() == Key::Named(NamedKey::Enter) {
                                        let query = job_text.read().trim().to_owned();
                                        if ready(&query) {
                                            job_id.set(Some(query));
                                        }
                                    }
                                },
                            }
                        }
                        button {
                            class: "svc-btn",
                            type: "button",
                            disabled: !ready(&job_value),
                            onclick: move |_| {
                                let query = job_text.read().trim().to_owned();
                                if ready(&query) {
                                    job_id.set(Some(query));
                                }
                            },
                            "Open job"
                        }
                    }
                }
            }
            if let Some(id) = &open_job {
                div { key: "svc-job-{id}",
                    JobView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Exceptions => rsx! {
            div { key: "{Screen::Exceptions.key()}",
                ExceptionsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Exception => rsx! {
            div { class: "svc-root",
                section { class: "svc-card", aria_label: "Exception lookup",
                    h2 { class: "svc-h2", "Exception" }
                    div { class: "svc-form",
                        div { class: "svc-filter",
                            input {
                                class: "svc-input",
                                type: "text",
                                value: "{exc_value}",
                                placeholder: "Exception number",
                                aria_label: "Exception number",
                                oninput: move |evt| exc_text.set(evt.value()),
                                onkeydown: move |event| {
                                    if event.key() == Key::Named(NamedKey::Enter) {
                                        let query = exc_text.read().trim().to_owned();
                                        if ready(&query) {
                                            exc_id.set(Some(query));
                                        }
                                    }
                                },
                            }
                        }
                        button {
                            class: "svc-btn",
                            type: "button",
                            disabled: !ready(&exc_value),
                            onclick: move |_| {
                                let query = exc_text.read().trim().to_owned();
                                if ready(&query) {
                                    exc_id.set(Some(query));
                                }
                            },
                            "Open exception"
                        }
                    }
                }
            }
            if let Some(id) = &open_exc {
                div { key: "svc-exception-{id}",
                    ExceptionView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Support => rsx! {
            div { class: "svc-root",
                section { class: "svc-card", aria_label: "Support case lookup",
                    h2 { class: "svc-h2", "Support" }
                    div { class: "svc-form",
                        div { class: "svc-filter",
                            input {
                                class: "svc-input",
                                type: "text",
                                value: "{sup_value}",
                                placeholder: "Support case number",
                                aria_label: "Support case number",
                                oninput: move |evt| sup_text.set(evt.value()),
                                onkeydown: move |event| {
                                    if event.key() == Key::Named(NamedKey::Enter) {
                                        let query = sup_text.read().trim().to_owned();
                                        if ready(&query) {
                                            sup_id.set(Some(query));
                                        }
                                    }
                                },
                            }
                        }
                        button {
                            class: "svc-btn",
                            type: "button",
                            disabled: !ready(&sup_value),
                            onclick: move |_| {
                                let query = sup_text.read().trim().to_owned();
                                if ready(&query) {
                                    sup_id.set(Some(query));
                                }
                            },
                            "Open support case"
                        }
                    }
                }
            }
            if let Some(id) = &open_sup {
                div { key: "svc-support-{id}",
                    SupportView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Collaboration => rsx! {
            div { key: "{Screen::Collaboration.key()}",
                CollaborationView { port: view.clone(), slug: slug.clone() }
            }
        },
    };
    rsx! {
        nav { class: "svc-actions", aria_label: "Service screens",
            for tab in Screen::all() {
                button {
                    key: "{tab.key()}",
                    class: if tab == active { "svc-btn" } else { "svc-btn svc-btn-ghost" },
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
    use super::{ready, Screen};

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
    fn lookup_needs_a_short_id() {
        assert!(!ready(""));
        assert!(!ready("   "));
        assert!(ready("job-1"));
        assert!(ready(&"a".repeat(100)));
        assert!(!ready(&"a".repeat(101)));
    }
}
