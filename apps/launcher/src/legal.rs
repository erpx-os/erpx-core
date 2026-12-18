use std::sync::Arc;

use dioxus::prelude::*;
use erpx_legal_product_ui::{
    ContractList, ContractRecord, DeadlineList, HttpLegalPort, KINDS, KindList, KindRecord,
    LegalHome, LegalPort, MatterList, MatterRecord, RequestList, RequestRecord, kind_title,
};

#[derive(Clone)]
struct Port(Arc<dyn LegalPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Home,
    Deadlines,
    Requests,
    Matters,
    Contracts,
    Kinds,
    Record,
}

impl Screen {
    fn all() -> [Screen; 7] {
        [
            Screen::Home,
            Screen::Deadlines,
            Screen::Requests,
            Screen::Matters,
            Screen::Contracts,
            Screen::Kinds,
            Screen::Record,
        ]
    }

    fn key(self) -> &'static str {
        match self {
            Screen::Home => "legal-home",
            Screen::Deadlines => "legal-deadlines",
            Screen::Requests => "legal-requests",
            Screen::Matters => "legal-matters",
            Screen::Contracts => "legal-contracts",
            Screen::Kinds => "legal-kinds",
            Screen::Record => "legal-record",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Screen::Home => "Home",
            Screen::Deadlines => "Deadlines",
            Screen::Requests => "Requests",
            Screen::Matters => "Matters",
            Screen::Contracts => "Contracts",
            Screen::Kinds => "Kinds",
            Screen::Record => "Record",
        }
    }
}

fn lookup_ready(text: &str) -> bool {
    !text.trim().is_empty()
}

#[component]
fn HomeView(port: Port, slug: String) -> Element {
    LegalHome(port.0, slug)
}

#[component]
fn DeadlinesView(port: Port, slug: String) -> Element {
    DeadlineList(port.0, slug)
}

#[component]
fn RequestsView(port: Port, slug: String) -> Element {
    RequestList(port.0, slug)
}

#[component]
fn MattersView(port: Port, slug: String) -> Element {
    MatterList(port.0, slug)
}

#[component]
fn ContractsView(port: Port, slug: String) -> Element {
    ContractList(port.0, slug)
}

#[component]
fn KindsView(port: Port, slug: String, kind: &'static str) -> Element {
    KindList(port.0, slug, kind)
}

#[component]
fn RequestView(port: Port, slug: String, id: String) -> Element {
    RequestRecord(port.0, slug, id)
}

#[component]
fn MatterView(port: Port, slug: String, id: String) -> Element {
    MatterRecord(port.0, slug, id)
}

#[component]
fn ContractView(port: Port, slug: String, id: String) -> Element {
    ContractRecord(port.0, slug, id)
}

#[component]
fn KindView(port: Port, slug: String, kind: &'static str, id: String) -> Element {
    KindRecord(port.0, slug, kind, id)
}

#[component]
pub fn LegalStandalone() -> Element {
    let stand = crate::select::stand("LEGAL");
    let mut http = HttpLegalPort::new(
        stand.base.clone(),
        stand.slug.clone(),
        stand.headers.clone(),
        erpx_ui::live_transport(),
    );
    if let Some(context) = crate::select::context("LEGAL") {
        http = http.with_context(context);
    }
    let port: Arc<dyn LegalPort> = Arc::new(http);
    let slug = stand.slug;
    let mut screen = use_signal(|| Screen::Home);
    let mut kind_pick = use_signal(|| "request");
    let mut record_kind = use_signal(|| "request");
    let mut record_text = use_signal(String::new);
    let mut record_id = use_signal(|| None::<String>);
    let active = *screen.read();
    let kind_now = *kind_pick.read();
    let record_kind_now = *record_kind.read();
    let record_value = record_text.read().clone();
    let open_record = record_id.read().clone();
    let view = Port(port.clone());
    let body = match active {
        Screen::Home => rsx! {
            div { key: "{active.key()}",
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Deadlines => rsx! {
            div { key: "{active.key()}",
                DeadlinesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Requests => rsx! {
            div { key: "{active.key()}",
                RequestsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Matters => rsx! {
            div { key: "{active.key()}",
                MattersView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Contracts => rsx! {
            div { key: "{active.key()}",
                ContractsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Kinds => rsx! {
            div { key: "{active.key()}",
            div { class: "leg-tools", role: "group", aria_label: "Legal kinds",
                for kind in KINDS {
                    button {
                        key: "{kind}",
                        class: "leg-toggle",
                        aria_pressed: if kind_now == kind { "true" } else { "false" },
                        onclick: move |_| kind_pick.set(kind),
                        "{kind_title(kind)}"
                    }
                }
            }
            div { key: "legal-kind-{kind_now}",
                KindsView { port: view.clone(), slug: slug.clone(), kind: kind_now }
            }
            }
        },
        Screen::Record => rsx! {
            div { class: "leg-root",
                section { class: "leg-card", aria_label: "Legal record",
                    h2 { class: "leg-h2", "Legal record" }
                    div { class: "leg-tools", role: "group", aria_label: "Legal record kinds",
                        for kind in KINDS {
                            button {
                                key: "{kind}",
                                class: "leg-toggle",
                                aria_pressed: if record_kind_now == kind { "true" } else { "false" },
                                onclick: move |_| {
                                    record_kind.set(kind);
                                    record_id.set(None);
                                },
                                "{kind_title(kind)}"
                            }
                        }
                    }
                    div { class: "leg-tools",
                        input {
                            class: "leg-input",
                            type: "text",
                            value: "{record_value}",
                            placeholder: "Record number",
                            aria_label: "Record number",
                            oninput: move |evt| record_text.set(evt.value()),
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    let query = record_text.read().trim().to_owned();
                                    if lookup_ready(&query) {
                                        record_id.set(Some(query));
                                    }
                                }
                            },
                        }
                        button {
                            class: "leg-btn leg-btn-ghost",
                            type: "button",
                            disabled: !lookup_ready(&record_value),
                            onclick: move |_| {
                                let query = record_text.read().trim().to_owned();
                                if lookup_ready(&query) {
                                    record_id.set(Some(query));
                                }
                            },
                            "Open record"
                        }
                    }
                }
            }
            if let Some(id) = &open_record {
                match record_kind_now {
                    "request" => rsx! {
                        div { key: "legal-record-request-{id}",
                            RequestView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    },
                    "matter" => rsx! {
                        div { key: "legal-record-matter-{id}",
                            MatterView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    },
                    "contract" => rsx! {
                        div { key: "legal-record-contract-{id}",
                            ContractView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    },
                    kind => rsx! {
                        div { key: "legal-record-{kind}-{id}",
                            KindView { port: view.clone(), slug: slug.clone(), kind, id: id.clone() }
                        }
                    },
                }
            }
        },
    };
    rsx! {
        div { class: "leg-tools", role: "group", aria_label: "Legal screens",
            for tab in Screen::all() {
                button {
                    key: "{tab.key()}",
                    class: "leg-toggle",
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
        assert_eq!(all.len(), 7);
        for (index, tab) in all.iter().enumerate() {
            assert!(!tab.label().is_empty());
            assert!(!all[..index].iter().any(|seen| seen.key() == tab.key()));
            assert!(!all[..index].iter().any(|seen| seen.label() == tab.label()));
        }
    }

    #[test]
    fn lookup_ready_needs_a_trimmed_id() {
        assert!(!lookup_ready(""));
        assert!(!lookup_ready("   "));
        assert!(lookup_ready(" r1 "));
    }
}
