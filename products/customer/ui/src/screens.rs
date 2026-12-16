use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Customer, CustomerError, CustomerPage, CustomerPort, Doc, DocPage, TimelinePage,
};

const CSS: &str = include_str!("customer.css");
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
    Fail(&'a CustomerError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, CustomerError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn error_line(error: &CustomerError) -> String {
    match error {
        CustomerError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        CustomerError::NotFound => "That record was not found.".to_owned(),
        CustomerError::Unavailable(message) => message.clone(),
        CustomerError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &CustomerError) -> bool {
    matches!(
        error,
        CustomerError::Unauthorized | CustomerError::Unavailable(_)
    )
}

fn join_bits(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<&str>>()
        .join(" · ")
}

pub fn customer_row(customer: &Customer) -> Row {
    Row {
        id: customer.id.clone(),
        title: customer.name.clone(),
        sub: customer.code.clone(),
        amount: String::new(),
    }
}

pub fn doc_row(doc: &Doc) -> Row {
    Row {
        id: doc.id.clone(),
        title: doc.number.clone(),
        sub: join_bits(&[&doc.kind, &doc.state]),
        amount: doc.due_date.clone(),
    }
}

pub fn customer_rows(page: &CustomerPage) -> Vec<Row> {
    page.items.iter().map(customer_row).collect()
}

pub fn doc_rows(page: &DocPage) -> Vec<Row> {
    page.items.iter().map(doc_row).collect()
}

pub fn timeline_rows(page: &TimelinePage) -> Vec<Row> {
    page.items
        .iter()
        .map(|item| Row {
            id: item.id.clone(),
            title: item.title.clone(),
            sub: join_bits(&[&item.source_type, &item.status]),
            amount: String::new(),
        })
        .collect()
}

pub fn find_customer<'a>(page: &'a CustomerPage, id: &str) -> Option<&'a Customer> {
    page.items.iter().find(|customer| customer.id == id)
}

pub fn find_doc<'a>(page: &'a DocPage, id: &str) -> Option<&'a Doc> {
    page.items.iter().find(|doc| doc.id == id)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Show(String),
    Missing(String),
}

pub fn pick_customer(page: &CustomerPage, id: &str) -> Pick {
    match find_customer(page, id) {
        Some(customer) => Pick::Show(customer.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn pick_doc(page: &DocPage, id: &str) -> Pick {
    match find_doc(page, id) {
        Some(doc) => Pick::Show(doc.id.clone()),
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
        div { class: "cus-head",
            p { class: "cus-eyebrow", "Customer · {slug}" }
            h1 { class: "cus-title", "{title}" }
        }
    }
}

fn fail_block(error: &CustomerError, retry: Callback<()>) -> Element {
    if *error == CustomerError::Unauthorized {
        rsx! {
            div { class: "cus-signin", role: "alert",
                p { class: "cus-signin-title", "Sign-in required" }
                p { class: "cus-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "cus-btn cus-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "cus-load-error",
                p { class: "cus-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "cus-btn cus-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

fn timeline_detail(page: &TimelinePage) -> Element {
    let customer = &page.customer;
    rsx! {
        dl { class: "cus-fields",
            div { class: "cus-field", dt { "Customer" } dd { "{customer.name}" } }
            div { class: "cus-field", dt { "Code" } dd { "{customer.code}" } }
        }
        div { class: "cus-rows",
            for row in timeline_rows(page) {
                div { key: "{row.id}", class: "cus-row",
                    span {
                        span { class: "cus-row-title", "{row.title}" }
                        span { class: "cus-row-sub", "{row.sub}" }
                    }
                }
            }
        }
    }
}

fn doc_detail(doc: &Doc) -> Element {
    rsx! {
        dl { class: "cus-fields",
            div { class: "cus-field", dt { "Number" } dd { "{doc.number}" } }
            div { class: "cus-field", dt { "Kind" } dd { "{doc.kind}" } }
            div { class: "cus-field", dt { "State" } dd { "{doc.state}" } }
            div { class: "cus-field", dt { "Due" } dd { "{doc.due_date}" } }
            div { class: "cus-field", dt { "Currency" } dd { "{doc.currency}" } }
            div { class: "cus-field", dt { "Shared files" } dd { "{doc.shared_files}" } }
        }
    }
}

#[allow(non_snake_case)]
pub fn CustomerHome(port: Arc<dyn CustomerPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let customers = use_resource(move || {
        let p = first.clone();
        async move { p.list_customers(None).await }
    });
    let second = port.clone();
    let docs = use_resource(move || {
        let p = second.clone();
        async move { p.list_docs().await }
    });
    let got_customers = customers.read();
    let (cus_value, cus_caption) =
        tile(view((*got_customers).as_ref()), |page: &CustomerPage| {
            (page.items.len(), page.next_cursor.is_some())
        });
    let got_docs = docs.read();
    let (doc_value, doc_caption) = tile(view((*got_docs).as_ref()), |page: &DocPage| {
        (page.items.len(), false)
    });
    rsx! {
        div { class: "cus-root",
            style { "{CSS}" }
            {head("Customer home", &holding_slug)}
            section { class: "cus-tiles", aria_label: "Customer summary",
                div { class: "cus-tile",
                    span { class: "cus-tile-label", "Customers" }
                    span { class: "cus-tile-value", "{cus_value}" }
                    span { class: "cus-tile-caption", "{cus_caption}" }
                }
                div { class: "cus-tile",
                    span { class: "cus-tile-label", "Portal documents" }
                    span { class: "cus-tile-value", "{doc_value}" }
                    span { class: "cus-tile-caption", "{doc_caption}" }
                }
            }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "cus-empty",
            p { class: "cus-empty-title", "{title}" }
            p { class: "cus-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

#[allow(non_snake_case)]
pub fn CustomerList(port: Arc<dyn CustomerPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_customers(None).await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_customer(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (customer_rows(page), None),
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
        div { class: "cus-root",
            style { "{CSS}" }
            {head("Customers", &holding_slug)}
            section { class: "cus-card", aria_label: "Customers",
                h2 { class: "cus-h2", "Customers" }
                if waiting {
                    p { class: "cus-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "cus-empty",
                        p { class: "cus-empty-title", "No customers yet" }
                        p { class: "cus-muted", "New customers will appear here as soon as they arrive." }
                    }
                }
                div { class: "cus-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "cus-row cus-row-active" } else { "cus-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "cus-row-title", "{row.title}" }
                                span { class: "cus-row-sub", "{row.sub}" }
                            }
                            span { class: "cus-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "cus-card", aria_label: "Customer record",
                    h2 { class: "cus-h2", "Customer {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "cus-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(page)) => timeline_detail(page),
                        View::Ready(None) => not_found("Customer not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CustomerRecord(
    port: Arc<dyn CustomerPort>,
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
                p.get_customer(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "cus-root",
            style { "{CSS}" }
            {head("Customer", &holding_slug)}
            section { class: "cus-card", aria_label: "Customer record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "cus-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(page)) => timeline_detail(page),
                    View::Ready(None) => not_found("Customer not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn DocList(port: Arc<dyn CustomerPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_docs().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_doc(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (doc_rows(page), None),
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
        div { class: "cus-root",
            style { "{CSS}" }
            {head("Portal documents", &holding_slug)}
            section { class: "cus-card", aria_label: "Portal documents",
                h2 { class: "cus-h2", "Portal documents" }
                if waiting {
                    p { class: "cus-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "cus-empty",
                        p { class: "cus-empty-title", "No documents yet" }
                        p { class: "cus-muted", "New documents will appear here as soon as they arrive." }
                    }
                }
                div { class: "cus-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "cus-row cus-row-active" } else { "cus-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "cus-row-title", "{row.title}" }
                                span { class: "cus-row-sub", "{row.sub}" }
                            }
                            span { class: "cus-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "cus-card", aria_label: "Document record",
                    h2 { class: "cus-h2", "Document {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "cus-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(doc)) => doc_detail(doc),
                        View::Ready(None) => not_found("Document not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn DocRecord(
    port: Arc<dyn CustomerPort>,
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
                p.get_doc(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "cus-root",
            style { "{CSS}" }
            {head("Document", &holding_slug)}
            section { class: "cus-card", aria_label: "Document record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "cus-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(doc)) => doc_detail(doc),
                    View::Ready(None) => not_found("Document not found"),
                }
            }
        }
    }
}
