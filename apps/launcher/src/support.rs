use std::sync::Arc;

use dioxus::prelude::*;
use erpx_support_product_ui::{
    CaseList, CaseRecord, DeskList, DeskNew, DeskNewGuard, DeskRecord, HttpSupportPort,
    IncidentList,
    IncidentRecord, PortalList, PortalRecord, ServiceTeamList, SessionList, SessionRecord, SlaList,
    SupportHome, SupportPort, TicketList, TicketRecord, desk_request_kind,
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
    Desk,
    DeskRecord,
    DeskNew,
    Case,
    CaseRecord,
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
    fn all() -> [Screen; 15] {
        [
            Screen::Home,
            Screen::Tickets,
            Screen::Ticket,
            Screen::Desk,
            Screen::DeskRecord,
            Screen::Case,
            Screen::CaseRecord,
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
            Screen::Desk => "sup-desk",
            Screen::DeskRecord => "sup-desk-record",
            Screen::DeskNew => "sup-desk-new",
            Screen::Case => "sup-case",
            Screen::CaseRecord => "sup-case-record",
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
            Screen::Desk => "Desk",
            Screen::DeskRecord => "Desk record",
            Screen::DeskNew => "New desk request",
            Screen::Case => "Cases",
            Screen::CaseRecord => "Case record",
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

    fn desk_lookup(self) -> bool {
        matches!(self, Screen::DeskRecord)
    }

    fn case_lookup(self) -> bool {
        matches!(self, Screen::CaseRecord)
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
        && !trimmed
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
}

fn clean_id(text: &str) -> Option<String> {
    let text = text.trim();
    lookup_ready(text).then(|| text.to_owned())
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Ticket(String),
    Desk(String),
    DeskNew { kind: String, from: String },
    Case(String),
    Incident(String),
    Session(String),
    PortalRecord(String),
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
    if !path.starts_with("/support/") {
        return Entry::Nav;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "support" && parts[2] == slug {
        return Entry::Nav;
    }
    if parts.len() == 4 && parts[1] == "support" && parts[2] == slug && parts[3] == "desk-new" {
        return desk_new_entry(&raw);
    }
    if parts.len() != 5 || parts[0] != "" || parts[1] != "support" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let id = parts[4];
    if id.trim() != id || clean_id(id).is_none() {
        return Entry::Unavailable;
    }
    match parts[3] {
        "ticket" => Entry::Link(Link::Ticket(id.to_owned())),
        "desk" => Entry::Link(Link::Desk(id.to_owned())),
        "case" => Entry::Link(Link::Case(id.to_owned())),
        "incident" => Entry::Link(Link::Incident(id.to_owned())),
        "session" => Entry::Link(Link::Session(id.to_owned())),
        "portal" => Entry::Link(Link::PortalRecord(id.to_owned())),
        _ => Entry::Unavailable,
    }
}

#[allow(dead_code)]
pub(crate) fn entry_path(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    let valid_slug = |value: &str| {
        !value.is_empty()
            && value.len() <= 128
            && value.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_'
            })
    };
    match parts.as_slice() {
        ["", "support", slug] => valid_slug(slug),
        ["", "support", slug, "desk-new"] => valid_slug(slug),
        ["", "support", slug, kind, id] => {
            valid_slug(slug)
                && matches!(
                    *kind,
                    "ticket" | "desk" | "case" | "incident" | "session" | "portal"
                )
                && clean_id(id).is_some_and(|value| value == *id)
        }
        _ => false,
    }
}

fn desk_new_entry(raw: &str) -> Entry {
    let query = raw
        .split_once('?')
        .map(|(_, query)| query.split('#').next().unwrap_or_default())
        .unwrap_or_default();
    let mut kind: Option<&str> = None;
    let mut from: Option<&str> = None;
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        match name {
            "kind" if kind.is_none() => kind = Some(value),
            "from" if from.is_none() => from = Some(value),
            _ => {}
        }
    }
    let Some(kind) = desk_request_kind(kind.unwrap_or_default()) else {
        return Entry::Unavailable;
    };
    let from = match from.unwrap_or_default().trim() {
        "" => String::new(),
        value => match clean_id(value) {
            Some(id) => id,
            None => return Entry::Unavailable,
        },
    };
    Entry::Link(Link::DeskNew {
        kind: kind.to_owned(),
        from,
    })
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
        if let Some(route) = crate::select::setting("ERPX_SUPPORT_ROUTE") {
            return Some(route);
        }
        synthesized_route(slug)
    }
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
    fallback: Option<erpx_client::Context>,
) -> (Option<erpx_client::Context>, Option<String>) {
    let mut inbox = erpx_client::HttpInbox::new(
        base.to_owned(),
        slug.to_owned(),
        headers.to_vec(),
        erpx_ui::live_transport(),
    )
    .with_requested_company(company_selector());
    let _ = inbox.bootstrap();
    let user_id = inbox
        .work_context()
        .and_then(|work| work.user_id().map(str::to_owned));
    (inbox.context().cloned().or(fallback), user_id)
}

fn synthesized_route(slug: &str) -> Option<String> {
    if slug.is_empty() {
        return None;
    }
    if let Some(id) =
        crate::select::setting("ERPX_SUPPORT_TICKET_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/support/{slug}/ticket/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_SUPPORT_DESK_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/support/{slug}/desk/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_SUPPORT_CASE_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/support/{slug}/case/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_SUPPORT_INCIDENT_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/support/{slug}/incident/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_SUPPORT_SESSION_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/support/{slug}/session/{id}"));
    }
    crate::select::setting("ERPX_SUPPORT_PORTAL_ID")
        .and_then(|value| clean_id(&value))
        .map(|id| format!("/support/{slug}/portal/{id}"))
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
fn DeskView(port: Port, slug: String) -> Element {
    DeskList(port.0, slug)
}

#[component]
fn DeskRecordView(port: Port, slug: String, id: String) -> Element {
    DeskRecord(port.0, slug, id)
}

#[component]
fn DeskNewView(port: Port, slug: String, kind: String, from: String) -> Element {
    DeskNew(port.0, slug, kind, from)
}

#[component]
fn CaseView(port: Port, slug: String) -> Element {
    CaseList(port.0, slug)
}

#[component]
fn CaseRecordView(port: Port, slug: String, id: String) -> Element {
    CaseRecord(port.0, slug, id)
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
    let fallback = crate::select::context("SUPPORT");
    let held = use_signal(|| live_context(&stand.base, &stand.slug, &stand.headers, fallback));
    let (held_context, held_user) = held.read().clone();
    let mut desk_dirty = use_signal(|| false);
    let mut desk_pending = use_signal(|| false);
    let mut desk_release = use_signal(|| 0u64);
    let mut desk_guard = use_context_provider(|| DeskNewGuard {
        dirty: desk_dirty,
        pending: desk_pending,
        release: desk_release,
    });
    let mut pending_screen = use_signal(|| None::<Screen>);
    let Gate::Open(context) = gate(held_context) else {
        return rsx! {
            div { class: "sup-root",
                section { class: "sup-card", aria_label: "Support sign in required",
                    h2 { class: "sup-h2", "Sign in required" }
                    p { class: "sup-muted", "Sign in and choose a company workspace to open Support." }
                }
            }
        };
    };
    let mut http = HttpSupportPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    )
    .with_context(context);
    if let Some(user_id) = held_user {
        http = http.with_context_user(user_id);
    }
    let port: Arc<dyn SupportPort> = Arc::new(http);
    let entry = entry_for(&stand.slug, raw_route(&stand.slug));
    let slug = stand.slug;
    let linked_screen = match &entry {
        Entry::Link(Link::Ticket(_)) => Screen::Ticket,
        Entry::Link(Link::Desk(_)) => Screen::DeskRecord,
        Entry::Link(Link::DeskNew { .. }) => Screen::DeskNew,
        Entry::Link(Link::Case(_)) => Screen::CaseRecord,
        Entry::Link(Link::Incident(_)) => Screen::Incident,
        Entry::Link(Link::Session(_)) => Screen::Session,
        Entry::Link(Link::PortalRecord(_)) => Screen::PortalRecord,
        Entry::Nav | Entry::Unavailable => Screen::Home,
    };
    let linked_ticket = match &entry {
        Entry::Link(Link::Ticket(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_desk = match &entry {
        Entry::Link(Link::Desk(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_case = match &entry {
        Entry::Link(Link::Case(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_incident = match &entry {
        Entry::Link(Link::Incident(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_session = match &entry {
        Entry::Link(Link::Session(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_portal = match &entry {
        Entry::Link(Link::PortalRecord(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_desk_new = match &entry {
        Entry::Link(Link::DeskNew { kind, from }) => Some((kind.clone(), from.clone())),
        _ => None,
    };
    let mut screen = use_signal(|| linked_screen);
    let go = Callback::new(move |target: Screen| {
        if target != Screen::DeskNew && *desk_guard.dirty.peek() {
            pending_screen.set(Some(target));
            desk_guard.pending.set(true);
        } else {
            screen.set(target);
        }
    });
    use_effect(move || {
        if *desk_guard.release.read() > 0 {
            if let Some(target) = pending_screen.write().take() {
                screen.set(target);
            }
        }
    });
    let mut ticket_text = use_signal(|| linked_ticket.clone().unwrap_or_default());
    let mut ticket_id = use_signal(|| linked_ticket.clone());
    let mut desk_text = use_signal(|| linked_desk.clone().unwrap_or_default());
    let mut desk_id = use_signal(|| linked_desk.clone());
    let mut case_text = use_signal(|| linked_case.clone().unwrap_or_default());
    let mut case_id = use_signal(|| linked_case.clone());
    let mut incident_text = use_signal(|| linked_incident.clone().unwrap_or_default());
    let mut incident_id = use_signal(|| linked_incident.clone());
    let mut session_text = use_signal(|| linked_session.clone().unwrap_or_default());
    let mut session_id = use_signal(|| linked_session.clone());
    let mut portal_text = use_signal(|| linked_portal.clone().unwrap_or_default());
    let mut portal_id = use_signal(|| linked_portal.clone());
    let desk_new = use_signal(|| linked_desk_new.clone());
    let active = *screen.read();
    let ticket_value = ticket_text.read().clone();
    let open_ticket = ticket_id.read().clone();
    let desk_value = desk_text.read().clone();
    let open_desk = desk_id.read().clone();
    let case_value = case_text.read().clone();
    let open_case = case_id.read().clone();
    let incident_value = incident_text.read().clone();
    let open_incident = incident_id.read().clone();
    let session_value = session_text.read().clone();
    let open_session = session_id.read().clone();
    let portal_value = portal_text.read().clone();
    let open_portal = portal_id.read().clone();
    let open_desk_new = desk_new.read().clone();
    let view = Port(port.clone());
    if entry == Entry::Unavailable {
        return rsx! {
            div { class: "sup-root",
                section { class: "sup-card", aria_label: "Support record link unavailable",
                    h2 { class: "sup-h2", "Record link unavailable" }
                    p { class: "sup-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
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
        Screen::Desk => rsx! {
            div { key: "{active.key()}",
                DeskView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::DeskRecord => {
            if let Some(id) = &open_desk {
                rsx! {
                    div { key: "sup-desk-record-{id}",
                        DeskRecordView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        },
        Screen::DeskNew => {
            if let Some((kind, from)) = &open_desk_new {
                rsx! {
                    div { key: "sup-desk-new-{kind}-{from}",
                        DeskNewView { port: view.clone(), slug: slug.clone(), kind: kind.clone(), from: from.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        },
        Screen::Case => rsx! {
            div { key: "{active.key()}",
                CaseView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::CaseRecord => {
            if let Some(id) = &open_case {
                rsx! {
                    div { key: "sup-case-record-{id}",
                        CaseRecordView { port: view.clone(), slug: slug.clone(), id: id.clone() }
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
                    onclick: move |_| go.call(tabbed),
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
        if active.desk_lookup() {
            div { class: "sup-root",
                section { class: "sup-card", aria_label: "Desk record lookup",
                    h2 { class: "sup-h2", "{active.label()}" }
                    label { class: "sup-form-label", r#for: "sup-lookup-desk",
                        "Desk ticket ID"
                        input {
                            id: "sup-lookup-desk",
                            class: "sup-input",
                            type: "text",
                            value: "{desk_value}",
                            placeholder: "Desk ticket ID",
                            aria_label: "Desk ticket ID",
                            oninput: move |evt| desk_text.set(evt.value()),
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    let query = desk_text.read().trim().to_owned();
                                    if lookup_ready(&query) {
                                        desk_id.set(Some(query));
                                    }
                                }
                            },
                        }
                    }
                    button {
                        class: "sup-btn",
                        type: "button",
                        disabled: !lookup_ready(&desk_value),
                        onclick: move |_| {
                            let query = desk_text.read().trim().to_owned();
                            if lookup_ready(&query) {
                                desk_id.set(Some(query));
                            }
                        },
                        "Open desk record"
                    }
                }
            }
        }
        if active.case_lookup() {
            div { class: "sup-root",
                section { class: "sup-card", aria_label: "Case record lookup",
                    h2 { class: "sup-h2", "{active.label()}" }
                    label { class: "sup-form-label", r#for: "sup-lookup-case",
                        "Case ID"
                        input {
                            id: "sup-lookup-case",
                            class: "sup-input",
                            type: "text",
                            value: "{case_value}",
                            placeholder: "Case ID",
                            aria_label: "Case ID",
                            oninput: move |evt| case_text.set(evt.value()),
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    let query = case_text.read().trim().to_owned();
                                    if lookup_ready(&query) {
                                        case_id.set(Some(query));
                                    }
                                }
                            },
                        }
                    }
                    button {
                        class: "sup-btn",
                        type: "button",
                        disabled: !lookup_ready(&case_value),
                        onclick: move |_| {
                            let query = case_text.read().trim().to_owned();
                            if lookup_ready(&query) {
                                case_id.set(Some(query));
                            }
                        },
                        "Open case record"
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
    use super::{Entry, Gate, Link, Screen, clean_id, entry_for, entry_path, gate, lookup_ready};

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 15);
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
        assert!(!lookup_ready("ticket 1"));
        assert!(!lookup_ready(&"x".repeat(201)));
        assert!(lookup_ready(&"x".repeat(200)));
        assert_eq!(clean_id("  ticket-1  ").as_deref(), Some("ticket-1"));
        assert_eq!(clean_id("ticket 1"), None);
        assert_eq!(clean_id(&"x".repeat(201)), None);
    }

    #[test]
    fn entry_links_open_typed_records_in_the_matching_workspace() {
        assert_eq!(entry_for("acme", None), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/support/acme/ticket/ticket-1".to_owned())),
            Entry::Link(Link::Ticket("ticket-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/support/acme/desk/ticket-1".to_owned())),
            Entry::Link(Link::Desk("ticket-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/support/acme/case/ticket-1".to_owned())),
            Entry::Link(Link::Case("ticket-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/support/acme/incident/incident-1".to_owned())),
            Entry::Link(Link::Incident("incident-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/support/acme/session/session-1".to_owned())),
            Entry::Link(Link::Session("session-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/support/acme/portal/portal-1".to_owned())),
            Entry::Link(Link::PortalRecord("portal-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/support/acme/ticket/ticket-1?tab=pay".to_owned())),
            Entry::Link(Link::Ticket("ticket-1".to_owned()))
        );
        assert_eq!(entry_for("acme", Some("/".to_owned())), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/support/acme".to_owned())),
            Entry::Nav
        );
        assert_eq!(entry_for("acme", Some("/nowhere".to_owned())), Entry::Nav);
    }

    #[test]
    fn entry_fails_closed_on_unscoped_or_malformed_record_links() {
        assert_eq!(
            entry_for("acme", Some("/support/other/ticket/ticket-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/support/acme/ticket/".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/support/acme/ticket".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/support/acme/bogus/record-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/support//acme/ticket/ticket-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/support/acme/ticket/has space".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/support/acme/ticket/{}", "x".repeat(201)))
            ),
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
    fn standalone_mount_bootstraps_and_gates_before_any_support_fetch() {
        let source = include_str!("support.rs");
        let start = source.find("pub fn SupportStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount.find("live_context").expect("bootstrap");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpSupportPort::new").expect("port");
        let view = mount.find("HomeView").expect("view");
        assert!(boot < gate_at && gate_at < port && port < view);
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
        assert!(mount.contains("Sign in required"));
    }

    #[test]
    fn entry_path_accepts_support_deep_links_only() {
        for path in [
            "/support/local",
            "/support/local/desk-new",
            "/support/local/ticket/supbrowser-desk-1",
            "/support/acme/desk/req-1",
            "/support/acme/case/case-1",
            "/support/acme/incident/inc-1",
            "/support/acme/session/ses-1",
            "/support/acme/portal/por-1",
        ] {
            assert!(entry_path(path), "{path}");
        }
        for path in [
            "/support",
            "/support/",
            "/support/local/unknown/req-1",
            "/support/local/ticket/",
            "/support/local/ticket/a/b",
            "/support/ACME/ticket/req-1",
            "/dom/support/local/ticket/req-1",
            "/support/local/desk-new/extra",
        ] {
            assert!(!entry_path(path), "{path}");
        }
    }

    #[test]
    fn desk_new_entry_parses_valid_kind_and_from_and_fails_closed() {
        assert_eq!(
            entry_for(
                "acme",
                Some("/support/acme/desk-new?kind=service&from=req-1".to_owned())
            ),
            Entry::Link(Link::DeskNew {
                kind: "service".to_owned(),
                from: "req-1".to_owned(),
            })
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/support/acme/desk-new?from=req-1&kind=equipment".to_owned())
            ),
            Entry::Link(Link::DeskNew {
                kind: "equipment".to_owned(),
                from: "req-1".to_owned(),
            })
        );
        assert_eq!(
            entry_for("acme", Some("/support/acme/desk-new".to_owned())),
            Entry::Link(Link::DeskNew {
                kind: "purchase".to_owned(),
                from: String::new(),
            })
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/support/acme/desk-new?kind=purchase".to_owned())
            ),
            Entry::Link(Link::DeskNew {
                kind: "purchase".to_owned(),
                from: String::new(),
            })
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/support/acme/desk-new?kind=bogus&from=req-1".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/support/acme/desk-new?kind=service&from=has space".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/support/acme/desk-new?kind=service&from={}",
                    "x".repeat(201)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/support/other/desk-new?kind=service&from=req-1".to_owned())
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn standalone_mounts_desk_new_behind_the_gate() {
        let source = include_str!("support.rs");
        let start = source.find("pub fn SupportStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpSupportPort::new").expect("port");
        let desk_new = mount.find("DeskNewView").expect("desk new view");
        assert!(gate_at < port && port < desk_new);
        assert!(mount.contains("Link::DeskNew"));
        assert!(mount.contains("Screen::DeskNew"));
        assert_eq!(Screen::DeskNew.key(), "sup-desk-new");
        assert_eq!(Screen::DeskNew.label(), "New desk request");
        assert!(!Screen::all().contains(&Screen::DeskNew));
    }
}
