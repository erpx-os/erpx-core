use std::sync::Arc;

use dioxus::prelude::*;
use erpx_support_product_ui::{
    HttpSupportPort, IncidentList, IncidentRecord, PortalList, PortalRecord, ServiceTeamList,
    SessionList, SessionRecord, SlaList, SupportHome, SupportPort, TicketList, TicketRecord,
};

#[derive(Clone)]
struct Port(Arc<dyn SupportPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Home,
    Tickets,
    Ticket,
    Incidents,
    Incident,
    Sessions,
    Session,
    Sla,
    Portal,
    PortalRecord,
    ServiceTeams,
}

impl Screen {
    fn all() -> [Screen; 11] {
        [
            Screen::Home,
            Screen::Tickets,
            Screen::Ticket,
            Screen::Incidents,
            Screen::Incident,
            Screen::Sessions,
            Screen::Session,
            Screen::Sla,
            Screen::Portal,
            Screen::PortalRecord,
            Screen::ServiceTeams,
        ]
    }

    fn key(self) -> &'static str {
        match self {
            Screen::Home => "sup-home",
            Screen::Tickets => "sup-tickets",
            Screen::Ticket => "sup-ticket",
            Screen::Incidents => "sup-incidents",
            Screen::Incident => "sup-incident",
            Screen::Sessions => "sup-sessions",
            Screen::Session => "sup-session",
            Screen::Sla => "sup-sla",
            Screen::Portal => "sup-portal",
            Screen::PortalRecord => "sup-portal-record",
            Screen::ServiceTeams => "sup-service-teams",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Screen::Home => "Home",
            Screen::Tickets => "Tickets",
            Screen::Ticket => "Ticket",
            Screen::Incidents => "Incidents",
            Screen::Incident => "Incident",
            Screen::Sessions => "Sessions",
            Screen::Session => "Session",
            Screen::Sla => "SLA",
            Screen::Portal => "Portal",
            Screen::PortalRecord => "Portal record",
            Screen::ServiceTeams => "Service teams",
        }
    }

    fn ticket_lookup(self) -> bool {
        matches!(self, Screen::Ticket)
    }

    fn incident_lookup(self) -> bool {
        matches!(self, Screen::Incident)
    }

    fn session_lookup(self) -> bool {
        matches!(self, Screen::Session)
    }

    fn portal_lookup(self) -> bool {
        matches!(self, Screen::PortalRecord)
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
    SupportHome(port.0, slug)
}

#[component]
fn TicketsView(port: Port, slug: String) -> Element {
    TicketList(port.0, slug)
}

#[component]
fn TicketView(port: Port, slug: String, id: String) -> Element {
    TicketRecord(port.0, slug, id)
}

#[component]
fn IncidentsView(port: Port, slug: String) -> Element {
    IncidentList(port.0, slug)
}

#[component]
fn IncidentView(port: Port, slug: String, id: String) -> Element {
    IncidentRecord(port.0, slug, id)
}

#[component]
fn SessionsView(port: Port, slug: String) -> Element {
    SessionList(port.0, slug)
}

#[component]
fn SessionView(port: Port, slug: String, id: String) -> Element {
    SessionRecord(port.0, slug, id)
}

#[component]
fn SlaView(port: Port, slug: String) -> Element {
    SlaList(port.0, slug)
}

#[component]
fn PortalView(port: Port, slug: String) -> Element {
    PortalList(port.0, slug)
}

#[component]
fn PortalRecordView(port: Port, slug: String, id: String) -> Element {
    PortalRecord(port.0, slug, id)
}

#[component]
fn ServiceTeamsView(port: Port, slug: String) -> Element {
    ServiceTeamList(port.0, slug)
}

#[component]
pub fn SupportStandalone() -> Element {
    let stand = crate::select::stand("SUPPORT");
    let mut http = HttpSupportPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    );
    if let Some(context) = crate::select::context("SUPPORT") {
        http = http.with_context(context);
    }
    let port: Arc<dyn SupportPort> = Arc::new(http);
    let slug = stand.slug;
    let mut screen = use_signal(|| Screen::Home);
    let mut ticket_text = use_signal(String::new);
    let mut ticket_id = use_signal(|| None::<String>);
    let mut incident_text = use_signal(String::new);
    let mut incident_id = use_signal(|| None::<String>);
    let mut session_text = use_signal(String::new);
    let mut session_id = use_signal(|| None::<String>);
    let mut portal_text = use_signal(String::new);
    let mut portal_id = use_signal(|| None::<String>);
    let active = *screen.read();
    let ticket_value = ticket_text.read().clone();
    let open_ticket = ticket_id.read().clone();
    let incident_value = incident_text.read().clone();
    let open_incident = incident_id.read().clone();
    let session_value = session_text.read().clone();
    let open_session = session_id.read().clone();
    let portal_value = portal_text.read().clone();
    let open_portal = portal_id.read().clone();
    let view = Port(port.clone());
    let body = match active {
        Screen::Home => rsx! {
            div { key: "{active.key()}",
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Tickets => rsx! {
            div { key: "{active.key()}",
                TicketsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Ticket => {
            if let Some(id) = &open_ticket {
                rsx! {
                    div { key: "sup-ticket-{id}",
                        TicketView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        },
        Screen::Incidents => rsx! {
            div { key: "{active.key()}",
                IncidentsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Incident => {
            if let Some(id) = &open_incident {
                rsx! {
                    div { key: "sup-incident-{id}",
                        IncidentView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        },
        Screen::Sessions => rsx! {
            div { key: "{active.key()}",
                SessionsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Session => {
            if let Some(id) = &open_session {
                rsx! {
                    div { key: "sup-session-{id}",
                        SessionView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        }
        Screen::Sla => rsx! {
            div { key: "{active.key()}",
                SlaView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Portal => rsx! {
            div { key: "{active.key()}",
                PortalView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::PortalRecord => {
            if let Some(id) = &open_portal {
                rsx! {
                    div { key: "sup-portal-record-{id}",
                        PortalRecordView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        }
        Screen::ServiceTeams => rsx! {
            div { key: "{active.key()}",
                ServiceTeamsView { port: view.clone(), slug: slug.clone() }
            }
        },
    };
    rsx! {
        nav { class: "sup-actions", aria_label: "Support screens",
            for tabbed in Screen::all() {
                button {
                    key: "{tabbed.key()}",
                    class: if tabbed == active { "sup-btn" } else { "sup-btn sup-btn-ghost" },
                    type: "button",
                    aria_pressed: if tabbed == active { "true" } else { "false" },
                    onclick: move |_| screen.set(tabbed),
                    "{tabbed.label()}"
                }
            }
        }
        if active.ticket_lookup() {
            div { class: "sup-root",
                section { class: "sup-card", aria_label: "Ticket lookup",
                    h2 { class: "sup-h2", "{active.label()}" }
                    label { class: "sup-form-label", r#for: "sup-lookup-ticket",
                        "Ticket ID"
                        input {
                            id: "sup-lookup-ticket",
                            class: "sup-input",
                            type: "text",
                            value: "{ticket_value}",
                            placeholder: "Ticket ID",
                            aria_label: "Ticket ID",
                            oninput: move |evt| ticket_text.set(evt.value()),
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    let query = ticket_text.read().trim().to_owned();
                                    if lookup_ready(&query) {
                                        ticket_id.set(Some(query));
                                    }
                                }
                            },
                        }
                    }
                    button {
                        class: "sup-btn",
                        type: "button",
                        disabled: !lookup_ready(&ticket_value),
                        onclick: move |_| {
                            let query = ticket_text.read().trim().to_owned();
                            if lookup_ready(&query) {
                                ticket_id.set(Some(query));
                            }
                        },
                        "Open ticket"
                    }
                }
            }
        }
        if active.incident_lookup() {
            div { class: "sup-root",
                section { class: "sup-card", aria_label: "Incident lookup",
                    h2 { class: "sup-h2", "{active.label()}" }
                    label { class: "sup-form-label", r#for: "sup-lookup-incident",
                        "Incident ID"
                        input {
                            id: "sup-lookup-incident",
                            class: "sup-input",
                            type: "text",
                            value: "{incident_value}",
                            placeholder: "Incident ID",
                            aria_label: "Incident ID",
                            oninput: move |evt| incident_text.set(evt.value()),
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    let query = incident_text.read().trim().to_owned();
                                    if lookup_ready(&query) {
                                        incident_id.set(Some(query));
                                    }
                                }
                            },
                        }
                    }
                    button {
                        class: "sup-btn",
                        type: "button",
                        disabled: !lookup_ready(&incident_value),
                        onclick: move |_| {
                            let query = incident_text.read().trim().to_owned();
                            if lookup_ready(&query) {
                                incident_id.set(Some(query));
                            }
                        },
                        "Open incident"
                    }
                }
            }
        }
        if active.session_lookup() {
            div { class: "sup-root",
                section { class: "sup-card", aria_label: "Session lookup",
                    h2 { class: "sup-h2", "{active.label()}" }
                    label { class: "sup-form-label", r#for: "sup-lookup-session",
                        "Session ID"
                        input {
                            id: "sup-lookup-session",
                            class: "sup-input",
                            type: "text",
                            value: "{session_value}",
                            placeholder: "Session ID",
                            aria_label: "Session ID",
                            oninput: move |evt| session_text.set(evt.value()),
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    let query = session_text.read().trim().to_owned();
                                    if lookup_ready(&query) {
                                        session_id.set(Some(query));
                                    }
                                }
                            },
                        }
                    }
                    button {
                        class: "sup-btn",
                        type: "button",
                        disabled: !lookup_ready(&session_value),
                        onclick: move |_| {
                            let query = session_text.read().trim().to_owned();
                            if lookup_ready(&query) {
                                session_id.set(Some(query));
                            }
                        },
                        "Open session"
                    }
                }
            }
        }
        if active.portal_lookup() {
            div { class: "sup-root",
                section { class: "sup-card", aria_label: "Portal record lookup",
                    h2 { class: "sup-h2", "{active.label()}" }
                    label { class: "sup-form-label", r#for: "sup-lookup-portal",
                        "Portal ID"
                        input {
                            id: "sup-lookup-portal",
                            class: "sup-input",
                            type: "text",
                            value: "{portal_value}",
                            placeholder: "Portal ID",
                            aria_label: "Portal ID",
                            oninput: move |evt| portal_text.set(evt.value()),
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    let query = portal_text.read().trim().to_owned();
                                    if lookup_ready(&query) {
                                        portal_id.set(Some(query));
                                    }
                                }
                            },
                        }
                    }
                    button {
                        class: "sup-btn",
                        type: "button",
                        disabled: !lookup_ready(&portal_value),
                        onclick: move |_| {
                            let query = portal_text.read().trim().to_owned();
                            if lookup_ready(&query) {
                                portal_id.set(Some(query));
                            }
                        },
                        "Open portal record"
                    }
                }
            }
        }
        { body }
    }
}

#[cfg(test)]
mod tests {
    use super::{lookup_ready, Screen};

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 11);
        for (index, tab) in all.iter().enumerate() {
            assert!(!tab.label().is_empty());
            assert!(!all[..index].iter().any(|seen| seen.key() == tab.key()));
            assert!(!all[..index].iter().any(|seen| seen.label() == tab.label()));
        }
    }

    #[test]
    fn lookup_needs_bounded_nonblank_id() {
        assert!(lookup_ready("ticket-1"));
        assert!(lookup_ready("  ticket-1  "));
        assert!(!lookup_ready(""));
        assert!(!lookup_ready("   "));
        assert!(!lookup_ready("ticket\n1"));
        assert!(!lookup_ready(&"x".repeat(201)));
        assert!(lookup_ready(&"x".repeat(200)));
    }
}
