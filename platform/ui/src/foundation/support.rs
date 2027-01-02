use std::sync::Arc;

use dioxus::prelude::*;

use super::client_config::{default_base, live_config, setting};
use super::company_selector::stored_company_selector;
use super::{
    Live, SupportRecord, blocked_transport, client_transport, held_context, upload_segment_ok,
    with_selector_header,
};

#[cfg(target_arch = "wasm32")]
use super::recruit_xhr_text;

#[derive(Clone)]
pub(super) struct SupportPort(pub(super) Arc<dyn erpx_support_product_ui::SupportPort>);

impl PartialEq for SupportPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub(super) fn live_support_port(
    held: Option<erpx_client::Context>,
    user_id: Option<String>,
) -> SupportPort {
    let context = held_context(held);
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let (base, slug, anchor, transport, bytes) = match live_config() {
        Ok(config) => (
            config.base.clone(),
            config.slug.clone(),
            config.anchor.clone(),
            client_transport(config.fingerprint.clone()),
            Some(support_bytes(
                client_transport(config.fingerprint.clone()),
                config.base.clone(),
                config.slug.clone(),
            )),
        ),
        Err(error) => (
            default_base(),
            String::new(),
            String::new(),
            blocked_transport(error),
            None,
        ),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let headers = {
        let mut headers = headers;
        if let Some(host) = anchor.split("://").nth(1).filter(|host| !host.is_empty()) {
            headers.push(("host".to_owned(), host.to_owned()));
        }
        headers
    };
    #[cfg(target_arch = "wasm32")]
    let _ = &anchor;
    let headers = with_selector_header(headers, context.as_ref(), stored_company_selector());
    let mut http = erpx_support_product_ui::HttpSupportPort::new(base, slug, headers, transport);
    if let Some(bytes) = bytes {
        http = http.with_upload_transport(bytes);
    }
    if let Some(context) = context {
        http = http.with_context(context);
    }
    if let Some(user_id) = user_id {
        http = http.with_context_user(user_id);
    }
    SupportPort(Arc::new(http))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SupportScreen {
    Home,
    Tickets,
    Ticket,
    DeskTickets,
    DeskTicket,
    DeskNew,
    CaseTickets,
    CaseTicket,
    Incidents,
    Incident,
    Sessions,
    Session,
    Sla,
    SlaRecord,
    Portal,
    PortalRecord,
    ServiceTeams,
    ServiceTeamRecord,
}

pub(super) fn support_id(text: &str) -> Option<String> {
    let id = text.trim();
    (!id.is_empty()).then(|| id.to_owned())
}

#[cfg(test)]
#[test]
fn support_id_trims_and_rejects_empty() {
    assert_eq!(support_id("  T-1  "), Some("T-1".to_owned()));
    assert_eq!(support_id(""), None);
    assert_eq!(support_id("   "), None);
}

#[component]
pub(super) fn SupportHomeView(port: SupportPort, slug: String) -> Element {
    erpx_support_product_ui::SupportHome(port.0, slug)
}

#[component]
pub(super) fn TicketListView(port: SupportPort, slug: String) -> Element {
    erpx_support_product_ui::TicketList(port.0, slug)
}

#[component]
pub(super) fn DeskListView(port: SupportPort, slug: String) -> Element {
    erpx_support_product_ui::DeskList(port.0, slug)
}

#[component]
pub(super) fn CaseListView(port: SupportPort, slug: String) -> Element {
    erpx_support_product_ui::CaseList(port.0, slug)
}

#[component]
pub(super) fn TicketRecordView(port: SupportPort, slug: String, id: String) -> Element {
    erpx_support_product_ui::TicketRecord(port.0, slug, id)
}

#[component]
pub(super) fn DeskRecordView(port: SupportPort, slug: String, id: String) -> Element {
    erpx_support_product_ui::DeskRecord(port.0, slug, id)
}

#[component]
pub(super) fn DeskNewView(port: SupportPort, slug: String, kind: String, from: String) -> Element {
    erpx_support_product_ui::DeskNew(port.0, slug, kind, from)
}

#[component]
pub(super) fn CaseRecordView(port: SupportPort, slug: String, id: String) -> Element {
    erpx_support_product_ui::CaseRecord(port.0, slug, id)
}

#[component]
pub(super) fn IncidentListView(port: SupportPort, slug: String) -> Element {
    erpx_support_product_ui::IncidentList(port.0, slug)
}

#[component]
pub(super) fn IncidentRecordView(port: SupportPort, slug: String, id: String) -> Element {
    erpx_support_product_ui::IncidentRecord(port.0, slug, id)
}

#[component]
pub(super) fn SessionListView(port: SupportPort, slug: String) -> Element {
    erpx_support_product_ui::SessionList(port.0, slug)
}

#[component]
pub(super) fn SessionRecordView(port: SupportPort, slug: String, id: String) -> Element {
    erpx_support_product_ui::SessionRecord(port.0, slug, id)
}

#[component]
pub(super) fn SlaListView(port: SupportPort, slug: String) -> Element {
    erpx_support_product_ui::SlaList(port.0, slug)
}

#[component]
pub(super) fn SlaRecordView(port: SupportPort, slug: String, id: String) -> Element {
    erpx_support_product_ui::SlaRecord(port.0, slug, id)
}

#[component]
pub(super) fn PortalListView(port: SupportPort, slug: String) -> Element {
    erpx_support_product_ui::PortalList(port.0, slug)
}

#[component]
pub(super) fn PortalRecordView(port: SupportPort, slug: String, id: String) -> Element {
    erpx_support_product_ui::PortalRecord(port.0, slug, id)
}

#[component]
pub(super) fn ServiceTeamListView(port: SupportPort, slug: String) -> Element {
    erpx_support_product_ui::ServiceTeamList(port.0, slug)
}

#[component]
pub(super) fn ServiceTeamRecordView(port: SupportPort, slug: String, id: String) -> Element {
    erpx_support_product_ui::ServiceTeamRecord(port.0, slug, id)
}

#[component]
pub(super) fn SupportPanel(port: SupportPort, slug: String, record: Option<SupportRecord>) -> Element {
    let mut screen = use_signal(|| SupportScreen::Home);
    let mut desk_dirty = use_signal(|| false);
    let mut desk_pending = use_signal(|| false);
    let mut desk_release = use_signal(|| 0u64);
    let mut desk_guard = use_context_provider(|| erpx_support_product_ui::DeskNewGuard {
        dirty: desk_dirty,
        pending: desk_pending,
        release: desk_release,
    });
    let mut pending_screen = use_signal(|| None::<SupportScreen>);
    let go = Callback::new(move |target: SupportScreen| {
        if target != SupportScreen::DeskNew && *desk_guard.dirty.peek() {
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
    let mut ticket_text = use_signal(String::new);
    let mut ticket_id = use_signal(|| None::<String>);
    let mut desk_text = use_signal(String::new);
    let mut desk_id = use_signal(|| None::<String>);
    let mut desk_new_kind_text = use_signal(String::new);
    let mut desk_new_from_text = use_signal(String::new);
    let mut desk_new_kind = use_signal(|| None::<String>);
    let mut desk_new_from = use_signal(String::new);
    let mut case_text = use_signal(String::new);
    let mut case_id = use_signal(|| None::<String>);
    let mut incident_text = use_signal(String::new);
    let mut incident_id = use_signal(|| None::<String>);
    let mut session_text = use_signal(String::new);
    let mut session_id = use_signal(|| None::<String>);
    let mut sla_text = use_signal(String::new);
    let mut sla_id = use_signal(|| None::<String>);
    let mut portal_text = use_signal(String::new);
    let mut portal_id = use_signal(|| None::<String>);
    let mut team_text = use_signal(String::new);
    let mut team_id = use_signal(|| None::<String>);
    let now = *screen.read();
    let ticket_value = ticket_text.read().clone();
    let desk_value = desk_text.read().clone();
    let desk_new_kind_value = desk_new_kind_text.read().clone();
    let desk_new_from_value = desk_new_from_text.read().clone();
    let case_value = case_text.read().clone();
    let incident_value = incident_text.read().clone();
    let session_value = session_text.read().clone();
    let sla_value = sla_text.read().clone();
    let portal_value = portal_text.read().clone();
    let team_value = team_text.read().clone();
    let ticket = ticket_id.read().clone();
    let desk = desk_id.read().clone();
    let desk_new_kind_open = desk_new_kind.read().clone();
    let desk_new_from_open = desk_new_from.read().clone();
    let case_id_value = case_id.read().clone();
    let incident = incident_id.read().clone();
    let session = session_id.read().clone();
    let sla = sla_id.read().clone();
    let portal = portal_id.read().clone();
    let team = team_id.read().clone();
    rsx! {
        section { class: "fx-card", aria_label: "Support",
            nav { class: "fx-tiles", aria_label: "Support screens",
                button {
                    class: if now == SupportScreen::Home { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::Home { "true" } else { "false" },
                    aria_label: "Open support home",
                    onclick: move |_| go.call(SupportScreen::Home),
                    span { class: "fx-tile-label", "Home" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SupportScreen::Tickets { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::Tickets { "true" } else { "false" },
                    aria_label: "Open tickets",
                    onclick: move |_| go.call(SupportScreen::Tickets),
                    span { class: "fx-tile-label", "Tickets" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SupportScreen::Ticket { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::Ticket { "true" } else { "false" },
                    aria_label: "Open ticket",
                    onclick: move |_| go.call(SupportScreen::Ticket),
                    span { class: "fx-tile-label", "Ticket" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SupportScreen::DeskTickets { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::DeskTickets { "true" } else { "false" },
                    aria_label: "Open desk tickets",
                    onclick: move |_| go.call(SupportScreen::DeskTickets),
                    span { class: "fx-tile-label", "Desk tickets" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SupportScreen::DeskTicket { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::DeskTicket { "true" } else { "false" },
                    aria_label: "Open desk ticket",
                    onclick: move |_| go.call(SupportScreen::DeskTicket),
                    span { class: "fx-tile-label", "Desk ticket" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SupportScreen::DeskNew { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::DeskNew { "true" } else { "false" },
                    aria_label: "Open new desk request",
                    onclick: move |_| go.call(SupportScreen::DeskNew),
                    span { class: "fx-tile-label", "New desk request" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SupportScreen::CaseTickets { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::CaseTickets { "true" } else { "false" },
                    aria_label: "Open cases",
                    onclick: move |_| go.call(SupportScreen::CaseTickets),
                    span { class: "fx-tile-label", "Cases" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SupportScreen::CaseTicket { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::CaseTicket { "true" } else { "false" },
                    aria_label: "Open case",
                    onclick: move |_| go.call(SupportScreen::CaseTicket),
                    span { class: "fx-tile-label", "Case" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SupportScreen::Incidents { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::Incidents { "true" } else { "false" },
                    aria_label: "Open incidents",
                    onclick: move |_| go.call(SupportScreen::Incidents),
                    span { class: "fx-tile-label", "Incidents" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SupportScreen::Incident { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::Incident { "true" } else { "false" },
                    aria_label: "Open incident",
                    onclick: move |_| go.call(SupportScreen::Incident),
                    span { class: "fx-tile-label", "Incident" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SupportScreen::Sessions { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::Sessions { "true" } else { "false" },
                    aria_label: "Open sessions",
                    onclick: move |_| go.call(SupportScreen::Sessions),
                    span { class: "fx-tile-label", "Sessions" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SupportScreen::Session { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::Session { "true" } else { "false" },
                    aria_label: "Open session",
                    onclick: move |_| go.call(SupportScreen::Session),
                    span { class: "fx-tile-label", "Session" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SupportScreen::Sla { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::Sla { "true" } else { "false" },
                    aria_label: "Open SLA",
                    onclick: move |_| go.call(SupportScreen::Sla),
                    span { class: "fx-tile-label", "SLA" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SupportScreen::SlaRecord { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::SlaRecord { "true" } else { "false" },
                    aria_label: "Open SLA record",
                    onclick: move |_| go.call(SupportScreen::SlaRecord),
                    span { class: "fx-tile-label", "SLA record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SupportScreen::Portal { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::Portal { "true" } else { "false" },
                    aria_label: "Open portal",
                    onclick: move |_| go.call(SupportScreen::Portal),
                    span { class: "fx-tile-label", "Portal" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SupportScreen::PortalRecord { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::PortalRecord { "true" } else { "false" },
                    aria_label: "Open portal record",
                    onclick: move |_| go.call(SupportScreen::PortalRecord),
                    span { class: "fx-tile-label", "Portal record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SupportScreen::ServiceTeams { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::ServiceTeams { "true" } else { "false" },
                    aria_label: "Open service teams",
                    onclick: move |_| go.call(SupportScreen::ServiceTeams),
                    span { class: "fx-tile-label", "Service teams" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SupportScreen::ServiceTeamRecord { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::ServiceTeamRecord { "true" } else { "false" },
                    aria_label: "Open service team record",
                    onclick: move |_| go.call(SupportScreen::ServiceTeamRecord),
                    span { class: "fx-tile-label", "Service team record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
            }
            match now {
                SupportScreen::Home => rsx! {
                    SupportHomeView { port: port.clone(), slug: slug.clone() }
                },
                SupportScreen::Tickets => rsx! {
                    TicketListView { port: port.clone(), slug: slug.clone() }
                },
                SupportScreen::Ticket => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{ticket_value}",
                            placeholder: "Ticket ID",
                            aria_label: "Ticket ID",
                            oninput: move |evt| ticket_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: support_id(&ticket_value).is_none(),
                            onclick: move |_| ticket_id.set(support_id(&ticket_text.read())),
                            "Open ticket"
                        }
                    }
                    if let Some(id) = &ticket {
                        div { key: "{id}",
                            TicketRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a ticket ID to open the ticket." }
                    }
                },
                SupportScreen::DeskTickets => rsx! {
                    DeskListView { port: port.clone(), slug: slug.clone() }
                },
                SupportScreen::DeskNew => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{desk_new_kind_value}",
                            placeholder: "Request kind",
                            aria_label: "Request kind",
                            oninput: move |evt| desk_new_kind_text.set(evt.value()),
                        }
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{desk_new_from_value}",
                            placeholder: "Parent request ID",
                            aria_label: "Parent request ID",
                            oninput: move |evt| desk_new_from_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: !(erpx_support_product_ui::desk_request_kind(&desk_new_kind_value).is_some() && (desk_new_from_value.trim().is_empty() || support_id(&desk_new_from_value).is_some())),
                            onclick: move |_| {
                                if let Some(kind) = erpx_support_product_ui::desk_request_kind(&desk_new_kind_text.read()) {
                                    desk_new_kind.set(Some(kind.to_owned()));
                                    desk_new_from.set(support_id(&desk_new_from_text.read()).unwrap_or_default());
                                }
                            },
                            "New desk request"
                        }
                    }
                    if let Some(kind) = &desk_new_kind_open {
                        div { key: "desk-new-{kind}-{desk_new_from_open}",
                            DeskNewView { port: port.clone(), slug: slug.clone(), kind: kind.clone(), from: desk_new_from_open.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a request kind to open a new desk request." }
                    }
                },
                SupportScreen::DeskTicket => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{desk_value}",
                            placeholder: "Desk ticket ID",
                            aria_label: "Desk ticket ID",
                            oninput: move |evt| desk_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: support_id(&desk_value).is_none(),
                            onclick: move |_| desk_id.set(support_id(&desk_text.read())),
                            "Open desk ticket"
                        }
                    }
                    if let Some(id) = &desk {
                        div { key: "{id}",
                            DeskRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a desk ticket ID to open the desk ticket." }
                    }
                },
                SupportScreen::CaseTickets => rsx! {
                    CaseListView { port: port.clone(), slug: slug.clone() }
                },
                SupportScreen::CaseTicket => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{case_value}",
                            placeholder: "Case ID",
                            aria_label: "Case ID",
                            oninput: move |evt| case_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: support_id(&case_value).is_none(),
                            onclick: move |_| case_id.set(support_id(&case_text.read())),
                            "Open case"
                        }
                    }
                    if let Some(id) = &case_id_value {
                        div { key: "{id}",
                            CaseRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a case ID to open the case." }
                    }
                },
                SupportScreen::Incidents => rsx! {
                    IncidentListView { port: port.clone(), slug: slug.clone() }
                },
                SupportScreen::Incident => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{incident_value}",
                            placeholder: "Incident ID",
                            aria_label: "Incident ID",
                            oninput: move |evt| incident_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: support_id(&incident_value).is_none(),
                            onclick: move |_| incident_id.set(support_id(&incident_text.read())),
                            "Open incident"
                        }
                    }
                    if let Some(id) = &incident {
                        div { key: "{id}",
                            IncidentRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an incident ID to open the incident." }
                    }
                },
                SupportScreen::Sessions => rsx! {
                    SessionListView { port: port.clone(), slug: slug.clone() }
                },
                SupportScreen::Session => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{session_value}",
                            placeholder: "Session ID",
                            aria_label: "Session ID",
                            oninput: move |evt| session_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: support_id(&session_value).is_none(),
                            onclick: move |_| session_id.set(support_id(&session_text.read())),
                            "Open session"
                        }
                    }
                    if let Some(id) = &session {
                        div { key: "{id}",
                            SessionRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a session ID to open the session." }
                    }
                },
                SupportScreen::Sla => rsx! {
                    SlaListView { port: port.clone(), slug: slug.clone() }
                },
                SupportScreen::SlaRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{sla_value}",
                            placeholder: "SLA policy ID",
                            aria_label: "SLA policy ID",
                            oninput: move |evt| sla_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: support_id(&sla_value).is_none(),
                            onclick: move |_| sla_id.set(support_id(&sla_text.read())),
                            "Open SLA record"
                        }
                    }
                    if let Some(id) = &sla {
                        div { key: "{id}",
                            SlaRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an SLA policy ID to open the SLA record." }
                    }
                },
                SupportScreen::Portal => rsx! {
                    PortalListView { port: port.clone(), slug: slug.clone() }
                },
                SupportScreen::PortalRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{portal_value}",
                            placeholder: "Portal binding ID",
                            aria_label: "Portal binding ID",
                            oninput: move |evt| portal_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: support_id(&portal_value).is_none(),
                            onclick: move |_| portal_id.set(support_id(&portal_text.read())),
                            "Open portal record"
                        }
                    }
                    if let Some(id) = &portal {
                        div { key: "{id}",
                            PortalRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a portal binding ID to open the portal record." }
                    }
                },
                SupportScreen::ServiceTeams => rsx! {
                    ServiceTeamListView { port: port.clone(), slug: slug.clone() }
                },
                SupportScreen::ServiceTeamRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{team_value}",
                            placeholder: "Service team ID",
                            aria_label: "Service team ID",
                            oninput: move |evt| team_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: support_id(&team_value).is_none(),
                            onclick: move |_| team_id.set(support_id(&team_text.read())),
                            "Open service team record"
                        }
                    }
                    if let Some(id) = &team {
                        div { key: "{id}",
                            ServiceTeamRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a service team ID to open the service team record." }
                    }
                },
            }
            match &record {
                Some(SupportRecord::Ticket(id)) if !(now == SupportScreen::Ticket && ticket.as_ref() == Some(id)) => rsx! {
                    div { key: "support-record-ticket-{slug}-{id}",
                        TicketRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                    }
                },
                Some(SupportRecord::Incident(id)) if !(now == SupportScreen::Incident && incident.as_ref() == Some(id)) => rsx! {
                    div { key: "support-record-incident-{slug}-{id}",
                        IncidentRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                    }
                },
                Some(SupportRecord::Session(id)) if !(now == SupportScreen::Session && session.as_ref() == Some(id)) => rsx! {
                    div { key: "support-record-session-{slug}-{id}",
                        SessionRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                    }
                },
                Some(SupportRecord::Sla(id)) if !(now == SupportScreen::SlaRecord && sla.as_ref() == Some(id)) => rsx! {
                    div { key: "support-record-sla-{slug}-{id}",
                        SlaRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                    }
                },
                Some(SupportRecord::ServiceTeam(id)) if !(now == SupportScreen::ServiceTeamRecord && team.as_ref() == Some(id)) => rsx! {
                    div { key: "support-record-service-team-{slug}-{id}",
                        ServiceTeamRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                    }
                },
                _ => rsx! {},
            }
        }
    }
}

pub(super) struct SupportBytes {
    inner: Live,
    base: String,
    slug: String,
}

pub(super) fn support_upload_ok(base: &str, slug: &str, url: &str) -> bool {
    let base = base.trim_end_matches('/');
    if !erpx_client::slug(slug)
        || url.is_empty()
        || url.bytes().any(|byte| {
            byte <= b' ' || byte == b'\\' || byte == b'?' || byte == b'#'
        })
    {
        return false;
    }
    let prefix = format!("{base}/api/v1/holdings/{slug}/support-attachments/uploads/");
    let Some(intent) = url
        .strip_prefix(&prefix)
        .and_then(|rest| rest.strip_suffix("/content"))
    else {
        return false;
    };
    upload_segment_ok(intent)
}

pub(super) fn support_bytes(
    inner: Live,
    base: String,
    slug: String,
) -> Arc<dyn erpx_support_product_ui::BytesTransport> {
    Arc::new(SupportBytes { inner, base, slug })
}

#[cfg(not(target_arch = "wasm32"))]
impl erpx_support_product_ui::BytesTransport for SupportBytes {
    fn put_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<erpx_client::TransportResponse, String> {
        if !support_upload_ok(&self.base, &self.slug, url) {
            return Err("evidence upload URL refused".to_owned());
        }
        self.inner.send("PUT", url, headers, Some(body))
    }
}

#[cfg(target_arch = "wasm32")]
impl erpx_support_product_ui::BytesTransport for SupportBytes {
    fn put_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<erpx_client::TransportResponse, String> {
        if let Some(error) = &self.inner.blocked {
            return Err(error.clone());
        }
        if !support_upload_ok(&self.base, &self.slug, url) {
            return Err("evidence upload URL refused".to_owned());
        }
        let xhr = web_sys::XmlHttpRequest::new().map_err(recruit_xhr_text)?;
        xhr.open_with_async("PUT", url, false)
            .map_err(recruit_xhr_text)?;
        xhr.set_with_credentials(true);
        for (name, value) in headers {
            if !name.eq_ignore_ascii_case("cookie") {
                xhr.set_request_header(name, value).map_err(recruit_xhr_text)?;
            }
        }
        let array = web_sys::js_sys::Uint8Array::new_with_length(body.len() as u32);
        array.copy_from(body);
        xhr.send_with_opt_js_u8_array(Some(&array))
            .map_err(recruit_xhr_text)?;
        Ok(erpx_client::TransportResponse {
            status: xhr.status().map_err(recruit_xhr_text)?,
            body: xhr
                .response_text()
                .map_err(recruit_xhr_text)?
                .unwrap_or_default(),
        })
    }
}
