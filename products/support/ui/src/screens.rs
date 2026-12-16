use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Incident, IncidentPage, SupportError, SupportPort, Ticket, TicketPage,
};

const CSS: &str = include_str!("support.css");
const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub tag: String,
}

pub enum View<'a, T> {
    Wait,
    Fail(&'a SupportError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, SupportError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn error_line(error: &SupportError) -> String {
    match error {
        SupportError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        SupportError::NotFound => "That record was not found.".to_owned(),
        SupportError::Unavailable(message) => message.clone(),
        SupportError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &SupportError) -> bool {
    matches!(
        error,
        SupportError::Unauthorized | SupportError::Unavailable(_)
    )
}

pub fn ticket_row(ticket: &Ticket) -> Row {
    let owner = if ticket.owner_name.trim().is_empty() {
        ticket.owner_id.clone()
    } else {
        ticket.owner_name.clone()
    };
    Row {
        id: ticket.id.clone(),
        title: ticket.title.clone(),
        sub: join_bits(&[&ticket.status, &owner]),
        tag: ticket.source_kind.clone(),
    }
}

pub fn incident_row(incident: &Incident) -> Row {
    Row {
        id: incident.id.clone(),
        title: incident.title.clone(),
        sub: join_bits(&[&incident.severity, &incident.status]),
        tag: incident.due_date.clone(),
    }
}

fn join_bits(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<&str>>()
        .join(" · ")
}

pub fn ticket_rows(page: &TicketPage) -> Vec<Row> {
    page.items.iter().map(ticket_row).collect()
}

pub fn incident_rows(page: &IncidentPage) -> Vec<Row> {
    page.items.iter().map(incident_row).collect()
}

pub fn find_ticket<'a>(page: &'a TicketPage, id: &str) -> Option<&'a Ticket> {
    page.items.iter().find(|ticket| ticket.id == id)
}

pub fn find_incident<'a>(page: &'a IncidentPage, id: &str) -> Option<&'a Incident> {
    page.items.iter().find(|incident| incident.id == id)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Show(String),
    Missing(String),
}

pub fn pick_ticket(page: &TicketPage, id: &str) -> Pick {
    match find_ticket(page, id) {
        Some(ticket) => Pick::Show(ticket.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn pick_incident(page: &IncidentPage, id: &str) -> Pick {
    match find_incident(page, id) {
        Some(incident) => Pick::Show(incident.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

fn tile<T>(value: View<T>, of: impl Fn(&T) -> usize) -> (String, String) {
    match value {
        View::Wait => ("…".to_owned(), "Loading".to_owned()),
        View::Fail(error) => ("!".to_owned(), error_line(error)),
        View::Ready(page) => (of(page).to_string(), "In this workspace".to_owned()),
    }
}

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "sup-head",
            p { class: "sup-eyebrow", "Support · {slug}" }
            h1 { class: "sup-title", "{title}" }
        }
    }
}

fn fail_block(error: &SupportError, retry: Callback<()>) -> Element {
    if *error == SupportError::Unauthorized {
        rsx! {
            div { class: "sup-signin", role: "alert",
                p { class: "sup-signin-title", "Sign-in required" }
                p { class: "sup-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "sup-btn sup-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "sup-load-error",
                p { class: "sup-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "sup-btn sup-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

fn ticket_detail(ticket: &Ticket) -> Element {
    if ticket.managed {
        rsx! {
            div { class: "sup-empty",
                p { class: "sup-empty-title", "Managed in Field Service" }
                p { class: "sup-muted", "This case is managed in Field Service. Continue its service order to change its state." }
            }
            dl { class: "sup-fields",
                div { class: "sup-field", dt { "Title" } dd { "{ticket.title}" } }
                div { class: "sup-field", dt { "Status" } dd { "{ticket.status}" } }
            }
        }
    } else {
        rsx! {
            dl { class: "sup-fields",
                div { class: "sup-field", dt { "Title" } dd { "{ticket.title}" } }
                div { class: "sup-field", dt { "Issue" } dd { "{ticket.issue}" } }
                div { class: "sup-field", dt { "Status" } dd { "{ticket.status}" } }
                div { class: "sup-field", dt { "Due" } dd { "{ticket.due_date}" } }
                div { class: "sup-field", dt { "Owner" } dd { "{ticket.owner_name}" } }
                div { class: "sup-field", dt { "Customer" } dd { "{ticket.customer_name}" } }
                div { class: "sup-field", dt { "Order" } dd { "{ticket.order_number}" } }
                div { class: "sup-field", dt { "Resolution" } dd { "{ticket.resolution}" } }
                div { class: "sup-field", dt { "Source" } dd { "{ticket.source_kind}" } }
                div { class: "sup-field", dt { "Version" } dd { "{ticket.version}" } }
            }
        }
    }
}

fn incident_detail(incident: &Incident) -> Element {
    rsx! {
        dl { class: "sup-fields",
            div { class: "sup-field", dt { "Title" } dd { "{incident.title}" } }
            div { class: "sup-field", dt { "Impact" } dd { "{incident.impact}" } }
            div { class: "sup-field", dt { "Severity" } dd { "{incident.severity}" } }
            div { class: "sup-field", dt { "Status" } dd { "{incident.status}" } }
            div { class: "sup-field", dt { "Due" } dd { "{incident.due_date}" } }
            div { class: "sup-field", dt { "Owner" } dd { "{incident.owner_id}" } }
            div { class: "sup-field", dt { "Version" } dd { "{incident.version}" } }
        }
    }
}

#[allow(non_snake_case)]
pub fn SupportHome(port: Arc<dyn SupportPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let tickets = use_resource(move || {
        let p = first.clone();
        async move { p.list_tickets().await }
    });
    let second = port.clone();
    let incidents = use_resource(move || {
        let p = second.clone();
        async move { p.list_incidents().await }
    });
    let got_tickets = tickets.read();
    let (tick_value, tick_caption) =
        tile(view((*got_tickets).as_ref()), |page: &TicketPage| {
            page.items.len()
        });
    let got_incidents = incidents.read();
    let (inc_value, inc_caption) =
        tile(view((*got_incidents).as_ref()), |page: &IncidentPage| {
            page.items.len()
        });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Support home", &holding_slug)}
            section { class: "sup-tiles", aria_label: "Support summary",
                div { class: "sup-tile",
                    span { class: "sup-tile-label", "Tickets" }
                    span { class: "sup-tile-value", "{tick_value}" }
                    span { class: "sup-tile-caption", "{tick_caption}" }
                }
                div { class: "sup-tile",
                    span { class: "sup-tile-label", "Incidents" }
                    span { class: "sup-tile-value", "{inc_value}" }
                    span { class: "sup-tile-caption", "{inc_caption}" }
                }
            }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "sup-empty",
            p { class: "sup-empty-title", "{title}" }
            p { class: "sup-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

#[allow(non_snake_case)]
pub fn TicketList(port: Arc<dyn SupportPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_tickets().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_ticket(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (ticket_rows(page), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let got_record = record.read();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Tickets", &holding_slug)}
            section { class: "sup-card", aria_label: "Tickets",
                h2 { class: "sup-h2", "Tickets" }
                if waiting {
                    p { class: "sup-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "sup-empty",
                        p { class: "sup-empty-title", "No tickets yet" }
                        p { class: "sup-muted", "New tickets will appear here as soon as they arrive." }
                    }
                }
                div { class: "sup-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "sup-row sup-row-active" } else { "sup-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "sup-row-title", "{row.title}" }
                                span { class: "sup-row-sub", "{row.sub}" }
                            }
                            span { class: "sup-row-tag", "{row.tag}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "sup-card", aria_label: "Ticket record",
                    h2 { class: "sup-h2", "Ticket {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(ticket)) => ticket_detail(ticket),
                        View::Ready(None) => not_found("Ticket not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn TicketRecord(
    port: Arc<dyn SupportPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_ticket(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Ticket", &holding_slug)}
            section { class: "sup-card", aria_label: "Ticket record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(ticket)) => ticket_detail(ticket),
                    View::Ready(None) => not_found("Ticket not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn IncidentList(port: Arc<dyn SupportPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_incidents().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_incident(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (incident_rows(page), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let got_record = record.read();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Incidents", &holding_slug)}
            section { class: "sup-card", aria_label: "Incidents",
                h2 { class: "sup-h2", "Incidents" }
                if waiting {
                    p { class: "sup-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "sup-empty",
                        p { class: "sup-empty-title", "No incidents yet" }
                        p { class: "sup-muted", "New incidents will appear here as soon as they arrive." }
                    }
                }
                div { class: "sup-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "sup-row sup-row-active" } else { "sup-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "sup-row-title", "{row.title}" }
                                span { class: "sup-row-sub", "{row.sub}" }
                            }
                            span { class: "sup-row-tag", "{row.tag}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "sup-card", aria_label: "Incident record",
                    h2 { class: "sup-h2", "Incident {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(incident)) => incident_detail(incident),
                        View::Ready(None) => not_found("Incident not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn IncidentRecord(
    port: Arc<dyn SupportPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_incident(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Incident", &holding_slug)}
            section { class: "sup-card", aria_label: "Incident record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(incident)) => incident_detail(incident),
                    View::Ready(None) => not_found("Incident not found"),
                }
            }
        }
    }
}
