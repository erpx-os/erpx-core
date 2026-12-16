use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{LegalDetail, LegalError, LegalPort, LegalRecord, RecordPage};

const CSS: &str = include_str!("legal.css");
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
    Fail(&'a LegalError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, LegalError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn error_line(error: &LegalError) -> String {
    match error {
        LegalError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        LegalError::NotFound => "That record was not found.".to_owned(),
        LegalError::Unavailable(message) => message.clone(),
        LegalError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &LegalError) -> bool {
    matches!(
        error,
        LegalError::Unauthorized | LegalError::Unavailable(_)
    )
}

pub fn record_row(record: &LegalRecord) -> Row {
    Row {
        id: record.id.clone(),
        title: record.title.clone(),
        sub: join_bits(&[&record.state, &record.priority]),
        amount: record.due_date.clone(),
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

pub fn record_rows(page: &RecordPage) -> Vec<Row> {
    page.items.iter().map(record_row).collect()
}

pub fn find_record<'a>(page: &'a RecordPage, id: &str) -> Option<&'a LegalRecord> {
    page.items.iter().find(|record| record.id == id)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Show(String),
    Missing(String),
}

pub fn pick_record(page: &RecordPage, id: &str) -> Pick {
    match find_record(page, id) {
        Some(record) => Pick::Show(record.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

fn tile<T>(value: View<T>, of: impl Fn(&T) -> (usize, bool)) -> (String, String) {
    match value {
        View::Wait => ("…".to_owned(), "Loading".to_owned()),
        View::Fail(error) => ("!".to_owned(), error_line(error)),
        View::Ready(page) => {
            let (count, more) = of(page);
            let caption = if more {
                "First page · more available"
            } else {
                "First page"
            };
            (count.to_string(), caption.to_owned())
        }
    }
}

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "leg-head",
            p { class: "leg-eyebrow", "Legal · {slug}" }
            h1 { class: "leg-title", "{title}" }
        }
    }
}

fn fail_block(error: &LegalError, retry: Callback<()>) -> Element {
    if *error == LegalError::Unauthorized {
        rsx! {
            div { class: "leg-signin", role: "alert",
                p { class: "leg-signin-title", "Sign-in required" }
                p { class: "leg-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "leg-btn leg-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "leg-load-error",
                p { class: "leg-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "leg-btn leg-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

fn detail_block(detail: &LegalDetail) -> Element {
    let record = &detail.record;
    rsx! {
        dl { class: "leg-fields",
            div { class: "leg-field", dt { "Title" } dd { "{record.title}" } }
            div { class: "leg-field", dt { "State" } dd { "{record.state}" } }
            div { class: "leg-field", dt { "Priority" } dd { "{record.priority}" } }
            div { class: "leg-field", dt { "Classification" } dd { "{record.classification}" } }
            div { class: "leg-field", dt { "Jurisdiction" } dd { "{record.jurisdiction}" } }
            div { class: "leg-field", dt { "Due" } dd { "{record.due_date}" } }
            div { class: "leg-field", dt { "Owner" } dd { "{record.owner_id}" } }
            div { class: "leg-field", dt { "Documents" } dd { "{detail.doc_count}" } }
            div { class: "leg-field", dt { "Events" } dd { "{detail.event_count}" } }
            div { class: "leg-field", dt { "Comments" } dd { "{detail.comment_count}" } }
            div { class: "leg-field", dt { "Description" } dd { "{record.description}" } }
        }
    }
}

#[allow(non_snake_case)]
pub fn LegalHome(port: Arc<dyn LegalPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let requests = use_resource(move || {
        let p = first.clone();
        async move { p.list_requests(1).await }
    });
    let second = port.clone();
    let contracts = use_resource(move || {
        let p = second.clone();
        async move { p.list_contracts(1).await }
    });
    let got_requests = requests.read();
    let (req_value, req_caption) = tile(view((*got_requests).as_ref()), |page: &RecordPage| {
        (page.items.len(), page.has_more)
    });
    let got_contracts = contracts.read();
    let (con_value, con_caption) = tile(view((*got_contracts).as_ref()), |page: &RecordPage| {
        (page.items.len(), page.has_more)
    });
    rsx! {
        div { class: "leg-root",
            style { "{CSS}" }
            {head("Legal home", &holding_slug)}
            section { class: "leg-tiles", aria_label: "Legal summary",
                div { class: "leg-tile",
                    span { class: "leg-tile-label", "Requests" }
                    span { class: "leg-tile-value", "{req_value}" }
                    span { class: "leg-tile-caption", "{req_caption}" }
                }
                div { class: "leg-tile",
                    span { class: "leg-tile-label", "Contracts" }
                    span { class: "leg-tile-value", "{con_value}" }
                    span { class: "leg-tile-caption", "{con_caption}" }
                }
            }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "leg-empty",
            p { class: "leg-empty-title", "{title}" }
            p { class: "leg-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

#[allow(non_snake_case)]
pub fn RequestList(port: Arc<dyn LegalPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_requests(1).await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_request(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (record_rows(page), None),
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
        div { class: "leg-root",
            style { "{CSS}" }
            {head("Requests", &holding_slug)}
            section { class: "leg-card", aria_label: "Legal requests",
                h2 { class: "leg-h2", "Requests" }
                if waiting {
                    p { class: "leg-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "leg-empty",
                        p { class: "leg-empty-title", "No requests yet" }
                        p { class: "leg-muted", "New requests will appear here as soon as they arrive." }
                    }
                }
                div { class: "leg-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "leg-row leg-row-active" } else { "leg-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "leg-row-title", "{row.title}" }
                                span { class: "leg-row-sub", "{row.sub}" }
                            }
                            span { class: "leg-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "leg-card", aria_label: "Request record",
                    h2 { class: "leg-h2", "Request {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "leg-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => detail_block(detail),
                        View::Ready(None) => not_found("Request not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn RequestRecord(
    port: Arc<dyn LegalPort>,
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
                p.get_request(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "leg-root",
            style { "{CSS}" }
            {head("Request", &holding_slug)}
            section { class: "leg-card", aria_label: "Request record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "leg-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => detail_block(detail),
                    View::Ready(None) => not_found("Request not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ContractList(port: Arc<dyn LegalPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_contracts(1).await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_contract(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (record_rows(page), None),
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
        div { class: "leg-root",
            style { "{CSS}" }
            {head("Contracts", &holding_slug)}
            section { class: "leg-card", aria_label: "Legal contracts",
                h2 { class: "leg-h2", "Contracts" }
                if waiting {
                    p { class: "leg-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "leg-empty",
                        p { class: "leg-empty-title", "No contracts yet" }
                        p { class: "leg-muted", "New contracts will appear here as soon as they arrive." }
                    }
                }
                div { class: "leg-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "leg-row leg-row-active" } else { "leg-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "leg-row-title", "{row.title}" }
                                span { class: "leg-row-sub", "{row.sub}" }
                            }
                            span { class: "leg-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "leg-card", aria_label: "Contract record",
                    h2 { class: "leg-h2", "Contract {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "leg-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => detail_block(detail),
                        View::Ready(None) => not_found("Contract not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ContractRecord(
    port: Arc<dyn LegalPort>,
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
                p.get_contract(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "leg-root",
            style { "{CSS}" }
            {head("Contract", &holding_slug)}
            section { class: "leg-card", aria_label: "Contract record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "leg-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => detail_block(detail),
                    View::Ready(None) => not_found("Contract not found"),
                }
            }
        }
    }
}
