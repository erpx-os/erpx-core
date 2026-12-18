use std::sync::Arc;

use dioxus::prelude::*;
use erpx_legal_product_ui::{
    ContractList, ContractRecord, DeadlineList, HttpLegalPort, KINDS, KindList, KindRecord,
    LegalHome, LegalPort, MatterList, MatterRecord, RequestList, RequestRecord, checked_target,
    kind_title, valid_kind,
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
    checked_target(text).is_some()
}

fn clean_id(text: &str) -> Option<String> {
    checked_target(text)
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Request(String),
    Matter(String),
    Contract(String),
    Kind(&'static str, String),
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
    if !path.starts_with("/legal/") {
        return Entry::Nav;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "legal" && parts[2] == slug {
        return Entry::Nav;
    }
    if parts.len() != 5 || parts[0] != "" || parts[1] != "legal" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let id = parts[4];
    if checked_target(id).as_deref() != Some(id) || id.chars().any(char::is_whitespace) {
        return Entry::Unavailable;
    }
    match parts[3] {
        "request" => Entry::Link(Link::Request(id.to_owned())),
        "matter" => Entry::Link(Link::Matter(id.to_owned())),
        "contract" => Entry::Link(Link::Contract(id.to_owned())),
        kind if valid_kind(kind) => Entry::Link(Link::Kind(
            KINDS
                .iter()
                .copied()
                .find(|known| *known == kind)
                .unwrap_or("request"),
            id.to_owned(),
        )),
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
        if let Some(route) = crate::select::setting("ERPX_LEGAL_ROUTE") {
            return Some(route);
        }
        synthesized_route(slug)
    }
}

fn synthesized_route(slug: &str) -> Option<String> {
    if slug.is_empty() {
        return None;
    }
    if let Some(id) = crate::select::setting("ERPX_LEGAL_REQUEST_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/legal/{slug}/request/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_LEGAL_MATTER_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/legal/{slug}/matter/{id}"));
    }
    crate::select::setting("ERPX_LEGAL_CONTRACT_ID")
        .and_then(|value| clean_id(&value))
        .map(|id| format!("/legal/{slug}/contract/{id}"))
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
    let entry = entry_for(&stand.slug, raw_route(&stand.slug));
    let slug = stand.slug;
    let linked_kind = match &entry {
        Entry::Link(Link::Request(_)) => "request",
        Entry::Link(Link::Matter(_)) => "matter",
        Entry::Link(Link::Contract(_)) => "contract",
        Entry::Link(Link::Kind(kind, _)) => *kind,
        Entry::Nav | Entry::Unavailable => "request",
    };
    let linked_id = match &entry {
        Entry::Link(Link::Request(id) | Link::Matter(id) | Link::Contract(id)) => Some(id.clone()),
        Entry::Link(Link::Kind(_, id)) => Some(id.clone()),
        Entry::Nav | Entry::Unavailable => None,
    };
    let linked_screen = if matches!(entry, Entry::Link(_)) {
        Screen::Record
    } else {
        Screen::Home
    };
    let mut screen = use_signal(|| linked_screen);
    let mut kind_pick = use_signal(|| "request");
    let mut record_kind = use_signal(|| linked_kind);
    let mut record_text = use_signal(|| linked_id.clone().unwrap_or_default());
    let mut record_id = use_signal(|| linked_id.clone());
    let active = *screen.read();
    let kind_now = *kind_pick.read();
    let record_kind_now = *record_kind.read();
    let record_value = record_text.read().clone();
    let open_record = record_id.read().clone();
    let view = Port(port.clone());
    if entry == Entry::Unavailable {
        return rsx! {
            div { class: "leg-root",
                section { class: "leg-card", aria_label: "Legal record link unavailable",
                    h2 { class: "leg-h2", "Record link unavailable" }
                    p { class: "leg-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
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
                                    if let Some(query) = clean_id(&record_text.read()) {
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
                                if let Some(query) = clean_id(&record_text.read()) {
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
    use super::{Entry, Link, Screen, clean_id, entry_for, lookup_ready};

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
    fn lookup_ready_needs_a_product_valid_id() {
        assert!(!lookup_ready(""));
        assert!(!lookup_ready("   "));
        assert!(lookup_ready(" r1 "));
        assert!(lookup_ready(&"x".repeat(200)));
        assert!(!lookup_ready(&"x".repeat(201)));
        assert!(!lookup_ready("r\n1"));
        assert_eq!(clean_id("  r1  ").as_deref(), Some("r1"));
        assert_eq!(clean_id(""), None);
        assert_eq!(clean_id("   "), None);
        assert_eq!(clean_id(&"x".repeat(201)), None);
    }

    #[test]
    fn entry_links_open_typed_records_in_the_matching_workspace() {
        assert_eq!(entry_for("acme", None), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/legal/acme/request/r1".to_owned())),
            Entry::Link(Link::Request("r1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/matter/m1".to_owned())),
            Entry::Link(Link::Matter("m1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/contract/c1".to_owned())),
            Entry::Link(Link::Contract("c1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/obligation/o1".to_owned())),
            Entry::Link(Link::Kind("obligation", "o1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/request/r1?tab=docs".to_owned())),
            Entry::Link(Link::Request("r1".to_owned()))
        );
        assert_eq!(entry_for("acme", Some("/".to_owned())), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/legal/acme".to_owned())),
            Entry::Nav
        );
        assert_eq!(entry_for("acme", Some("/nowhere".to_owned())), Entry::Nav);
    }

    #[test]
    fn entry_fails_closed_on_unscoped_or_malformed_record_links() {
        assert_eq!(
            entry_for("acme", Some("/legal/other/request/r1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/request/".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/request".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/bogus/r1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/legal//acme/request/r1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/request/has space".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/request/ r1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/legal/acme/matter/{}", "x".repeat(201)))
            ),
            Entry::Unavailable
        );
    }
}
