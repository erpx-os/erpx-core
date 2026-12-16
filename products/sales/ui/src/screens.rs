use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{Doc, DocPage, SalesError, SalesPort};

const CSS: &str = include_str!("sales.css");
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
    Fail(&'a SalesError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, SalesError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn money(minor: i64, currency: &str) -> String {
    let sign = if minor < 0 { "-" } else { "" };
    let abs = minor.unsigned_abs();
    let whole = grouped(abs / 100);
    let text = format!("{sign}{whole}.{:02}", abs % 100);
    if currency.trim().is_empty() {
        text
    } else {
        format!("{text} {currency}")
    }
}

fn grouped(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub fn error_line(error: &SalesError) -> String {
    match error {
        SalesError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        SalesError::NotFound => "That record was not found.".to_owned(),
        SalesError::Unavailable(message) => message.clone(),
        SalesError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &SalesError) -> bool {
    matches!(
        error,
        SalesError::Unauthorized | SalesError::Unavailable(_)
    )
}

pub fn doc_row(doc: &Doc) -> Row {
    Row {
        id: doc.id.clone(),
        title: doc.number.clone(),
        sub: join_bits(&[&doc.counterparty, &doc.state]),
        amount: money(doc.total_minor, &doc.currency),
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

pub fn doc_rows(page: &DocPage) -> Vec<Row> {
    page.items.iter().map(doc_row).collect()
}

pub fn find_doc<'a>(page: &'a DocPage, id: &str) -> Option<&'a Doc> {
    page.items.iter().find(|doc| doc.id == id)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Show(String),
    Missing(String),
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
        div { class: "sal-head",
            p { class: "sal-eyebrow", "Sales · {slug}" }
            h1 { class: "sal-title", "{title}" }
        }
    }
}

fn fail_block(error: &SalesError, retry: Callback<()>) -> Element {
    if *error == SalesError::Unauthorized {
        rsx! {
            div { class: "sal-signin", role: "alert",
                p { class: "sal-signin-title", "Sign-in required" }
                p { class: "sal-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "sal-btn sal-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "sal-load-error",
                p { class: "sal-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "sal-btn sal-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

fn doc_detail(doc: &Doc) -> Element {
    rsx! {
        dl { class: "sal-fields",
            div { class: "sal-field", dt { "Number" } dd { "{doc.number}" } }
            div { class: "sal-field", dt { "Counterparty" } dd { "{doc.counterparty}" } }
            div { class: "sal-field", dt { "Total" } dd { "{money(doc.total_minor, &doc.currency)}" } }
            div { class: "sal-field", dt { "State" } dd { "{doc.state}" } }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "sal-empty",
            p { class: "sal-empty-title", "{title}" }
            p { class: "sal-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

#[allow(non_snake_case)]
pub fn SalesHome(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let quotes = use_resource(move || {
        let p = first.clone();
        async move { p.list_quotes(None).await }
    });
    let second = port.clone();
    let orders = use_resource(move || {
        let p = second.clone();
        async move { p.list_orders(None).await }
    });
    let got_quotes = quotes.read();
    let (quo_value, quo_caption) = tile(view((*got_quotes).as_ref()), |page: &DocPage| {
        (page.items.len(), page.next_cursor.is_some())
    });
    let got_orders = orders.read();
    let (ord_value, ord_caption) = tile(view((*got_orders).as_ref()), |page: &DocPage| {
        (page.items.len(), page.next_cursor.is_some())
    });
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head("Sales home", &holding_slug)}
            section { class: "sal-tiles", aria_label: "Sales summary",
                div { class: "sal-tile",
                    span { class: "sal-tile-label", "Quotations" }
                    span { class: "sal-tile-value", "{quo_value}" }
                    span { class: "sal-tile-caption", "{quo_caption}" }
                }
                div { class: "sal-tile",
                    span { class: "sal-tile-label", "Sales orders" }
                    span { class: "sal-tile-value", "{ord_value}" }
                    span { class: "sal-tile-caption", "{ord_caption}" }
                }
            }
        }
    }
}

fn list_screen(
    port: Arc<dyn SalesPort>,
    holding_slug: String,
    kind: &'static str,
    title: &'static str,
    singular: &'static str,
) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            if kind == "quote" {
                p.list_quotes(None).await
            } else {
                p.list_orders(None).await
            }
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) if kind == "quote" => p.get_quote(&id).await,
                Some(id) => p.get_order(&id).await,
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
    let empty = format!("No {} yet", title.to_lowercase());
    let missing = format!("{singular} not found");
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head(title, &holding_slug)}
            section { class: "sal-card", aria_label: "{title}",
                h2 { class: "sal-h2", "{title}" }
                if waiting {
                    p { class: "sal-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "sal-empty",
                        p { class: "sal-empty-title", "{empty}" }
                        p { class: "sal-muted", "New records will appear here as soon as they arrive." }
                    }
                }
                div { class: "sal-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "sal-row sal-row-active" } else { "sal-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "sal-row-title", "{row.title}" }
                                span { class: "sal-row-sub", "{row.sub}" }
                            }
                            span { class: "sal-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "sal-card", aria_label: "{singular} record",
                    h2 { class: "sal-h2", "{singular} {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "sal-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(doc)) => doc_detail(doc),
                        View::Ready(None) => not_found(&missing),
                    }
                }
            }
        }
    }
}

fn record_screen(
    port: Arc<dyn SalesPort>,
    holding_slug: String,
    id: String,
    kind: &'static str,
    title: &'static str,
    singular: &'static str,
) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else if kind == "quote" {
                p.get_quote(&want).await
            } else {
                p.get_order(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let missing = format!("{singular} not found");
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head(title, &holding_slug)}
            section { class: "sal-card", aria_label: "{singular} record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "sal-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(doc)) => doc_detail(doc),
                    View::Ready(None) => not_found(&missing),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn QuoteList(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    list_screen(port, holding_slug, "quote", "Quotations", "Quotation")
}

#[allow(non_snake_case)]
pub fn QuoteRecord(port: Arc<dyn SalesPort>, holding_slug: String, id: String) -> Element {
    record_screen(port, holding_slug, id, "quote", "Quotation", "Quotation")
}

#[allow(non_snake_case)]
pub fn OrderList(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    list_screen(port, holding_slug, "sales", "Sales orders", "Sales order")
}

#[allow(non_snake_case)]
pub fn OrderRecord(port: Arc<dyn SalesPort>, holding_slug: String, id: String) -> Element {
    record_screen(port, holding_slug, id, "sales", "Sales order", "Sales order")
}
