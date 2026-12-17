use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    BindingScope, PortalError, PortalPage, PortalPort, PortalRecord, Thread, TicketItem,
    TicketProjection,
};

const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub amount: String,
}

pub enum View<'a, T> {
    Wait,
    Fail(&'a PortalError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, PortalError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn error_line(error: &PortalError) -> String {
    match error {
        PortalError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        PortalError::NotFound => "That record was not found.".to_owned(),
        PortalError::Unavailable(message) => message.clone(),
        PortalError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &PortalError) -> bool {
    matches!(
        error,
        PortalError::Unauthorized | PortalError::Unavailable(_)
    )
}

pub fn record_row(record: &PortalRecord) -> Row {
    Row {
        id: record.binding_id.clone(),
        title: record.number.clone(),
        sub: format!(
            "{} · {} · due {}",
            record.kind, record.state, record.due_date
        ),
        amount: record.currency.clone(),
    }
}

pub fn record_rows(page: &PortalPage) -> Vec<Row> {
    page.items.iter().map(record_row).collect()
}

pub fn ticket_row(item: &TicketItem) -> Row {
    Row {
        id: item.id.clone(),
        title: item.subject.clone(),
        sub: format!("{} · {}", item.customer_name, item.ticket_id),
        amount: item.version.to_string(),
    }
}

pub fn ticket_rows(projection: &TicketProjection) -> Vec<Row> {
    projection.items.iter().map(ticket_row).collect()
}

pub fn thread_row(thread: &Thread) -> Row {
    Row {
        id: thread.request_id.clone(),
        title: thread.note.clone(),
        sub: match &thread.response {
            Some(response) => response.message.clone(),
            None => "Awaiting a response".to_owned(),
        },
        amount: thread.requested_at.to_string(),
    }
}

pub fn thread_rows(threads: &[Thread]) -> Vec<Row> {
    threads.iter().map(thread_row).collect()
}

#[component]
pub fn RecordDetail(scope: Option<BindingScope>, threads: Vec<Thread>) -> Element {
    let threads = thread_rows(&threads);
    let scope_line = match &scope {
        Some(scope) => format!("Company {} · version {}", scope.company_id, scope.version),
        None => "This document is not available to your account.".to_owned(),
    };
    rsx! {
        section { class: "portal-record-detail",
            p { class: "portal-record-scope", "{scope_line}" }
            if threads.is_empty() {
                p { "No support threads yet." }
            } else {
                ul {
                    for row in threads {
                        li { key: "{row.id}",
                            span { "{row.title}" }
                            span { " · {row.sub}" }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PortalHome(port: Arc<dyn PortalPort>) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_records().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let scope = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_record_scope(&id).await,
                None => Ok(None),
            }
        }
    });
    let third = port.clone();
    let threads = use_resource(move || {
        let p = third.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.list_support_threads(&id).await,
                None => Ok(None),
            }
        }
    });
    let page = list.read();
    match view(page.as_ref()) {
        View::Wait => rsx! { p { "Loading your documents…" } },
        View::Fail(error) => rsx! { p { class: "portal-error", "{error_line(error)}" } },
        View::Ready(page) => {
            let rows = record_rows(page);
            let scope_value = scope.read();
            let threads_value = threads.read();
            let detail = match view(scope_value.as_ref()) {
                View::Ready(scope) => {
                    let picked_threads = match view(threads_value.as_ref()) {
                        View::Ready(threads) => threads.clone().unwrap_or_default(),
                        _ => Vec::new(),
                    };
                    rsx! {
                        RecordDetail {
                            scope: scope.clone(),
                            threads: picked_threads,
                        }
                    }
                }
                _ => rsx! {},
            };
            rsx! {
                main { class: "portal-home",
                    h1 { "Customer documents" }
                    p { "Only documents explicitly approved for your verified account are shown." }
                    if rows.is_empty() {
                        p { "No approved documents yet" }
                    } else {
                        ul { class: "portal-record-list",
                            for row in rows {
                                li { key: "{row.id}",
                                    button {
                                        onclick: move |_| picked.set(Some(row.id.clone())),
                                        "{row.title} · {row.sub} · {row.amount}"
                                    }
                                }
                            }
                        }
                    }
                    {detail}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn TicketList(port: Arc<dyn PortalPort>) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_tickets().await }
    });
    let page = list.read();
    match view(page.as_ref()) {
        View::Wait => rsx! { p { "Loading your tickets…" } },
        View::Fail(error) => rsx! { p { class: "portal-error", "{error_line(error)}" } },
        View::Ready(projection) => {
            let rows = ticket_rows(projection);
            rsx! {
                main { class: "portal-tickets",
                    h1 { "Support tickets" }
                    if rows.is_empty() {
                        p { "No support tickets yet." }
                    } else {
                        ul { class: "portal-ticket-list",
                            for row in rows {
                                li { key: "{row.id}", "{row.title} · {row.sub} · v{row.amount}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn EnrollNotice(verified: bool) -> Element {
    rsx! {
        main { class: "portal-enroll",
            h1 { "Accept Customer Portal invitation" }
            if verified {
                p { "Your email is verified. Continue to accept the invitation." }
            } else {
                p { "Verify your email, then continue to accept the invitation." }
            }
        }
    }
}
