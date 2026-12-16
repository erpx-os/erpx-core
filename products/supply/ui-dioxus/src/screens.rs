use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{Bill, BillPage, Rfq, RfqPage, SupplyError, SupplyPort};

const CSS: &str = include_str!("supply.css");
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
    Fail(&'a SupplyError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, SupplyError>>) -> View<'a, T> {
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

pub fn error_line(error: &SupplyError) -> String {
    match error {
        SupplyError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        SupplyError::NotFound => "That record was not found.".to_owned(),
        SupplyError::Unavailable(message) => message.clone(),
        SupplyError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &SupplyError) -> bool {
    matches!(
        error,
        SupplyError::Unauthorized | SupplyError::Unavailable(_)
    )
}

pub fn rfq_row(rfq: &Rfq) -> Row {
    Row {
        id: rfq.id.clone(),
        title: if rfq.title.trim().is_empty() {
            rfq.id.clone()
        } else {
            rfq.title.clone()
        },
        sub: join_bits(&[&rfq.status, &rfq.currency]),
        tag: rfq.needed_date.clone(),
    }
}

pub fn bill_row(bill: &Bill) -> Row {
    Row {
        id: bill.id.clone(),
        title: if bill.reference.trim().is_empty() {
            bill.id.clone()
        } else {
            bill.reference.clone()
        },
        sub: join_bits(&[&bill.supplier, &bill.state]),
        tag: money(bill.total_minor, &bill.currency),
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

pub fn rfq_rows(page: &RfqPage) -> Vec<Row> {
    page.items.iter().map(rfq_row).collect()
}

pub fn bill_rows(page: &BillPage) -> Vec<Row> {
    page.items.iter().map(bill_row).collect()
}

pub fn find_rfq<'a>(page: &'a RfqPage, id: &str) -> Option<&'a Rfq> {
    page.items.iter().find(|rfq| rfq.id == id)
}

pub fn find_bill<'a>(page: &'a BillPage, id: &str) -> Option<&'a Bill> {
    page.items.iter().find(|bill| bill.id == id)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Show(String),
    Missing(String),
}

pub fn pick_rfq(page: &RfqPage, id: &str) -> Pick {
    match find_rfq(page, id) {
        Some(rfq) => Pick::Show(rfq.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn pick_bill(page: &BillPage, id: &str) -> Pick {
    match find_bill(page, id) {
        Some(bill) => Pick::Show(bill.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

fn tile<T>(value: View<T>, of: impl Fn(&T) -> usize) -> (String, String) {
    match value {
        View::Wait => ("…".to_owned(), "Loading".to_owned()),
        View::Fail(error) => ("!".to_owned(), error_line(error)),
        View::Ready(page) => (of(page).to_string(), "Loaded".to_owned()),
    }
}

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "sup-head",
            p { class: "sup-eyebrow", "Supply · {slug}" }
            h1 { class: "sup-title", "{title}" }
        }
    }
}

fn fail_block(error: &SupplyError, retry: Callback<()>) -> Element {
    if *error == SupplyError::Unauthorized {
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

fn rfq_detail(rfq: &Rfq) -> Element {
    rsx! {
        dl { class: "sup-fields",
            div { class: "sup-field", dt { "Title" } dd { "{rfq.title}" } }
            div { class: "sup-field", dt { "Status" } dd { "{rfq.status}" } }
            div { class: "sup-field", dt { "Currency" } dd { "{rfq.currency}" } }
            div { class: "sup-field", dt { "Needed" } dd { "{rfq.needed_date}" } }
        }
    }
}

fn bill_detail(bill: &Bill) -> Element {
    rsx! {
        dl { class: "sup-fields",
            div { class: "sup-field", dt { "Reference" } dd { "{bill.reference}" } }
            div { class: "sup-field", dt { "Supplier" } dd { "{bill.supplier}" } }
            div { class: "sup-field", dt { "Order" } dd { "{bill.order_number}" } }
            div { class: "sup-field", dt { "Total" } dd { "{money(bill.total_minor, &bill.currency)}" } }
            div { class: "sup-field", dt { "State" } dd { "{bill.state}" } }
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
pub fn SupplyHome(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let rfqs = use_resource(move || {
        let p = first.clone();
        async move { p.list_rfqs().await }
    });
    let second = port.clone();
    let bills = use_resource(move || {
        let p = second.clone();
        async move { p.list_bills().await }
    });
    let got_rfqs = rfqs.read();
    let (rfq_value, rfq_caption) = tile(view((*got_rfqs).as_ref()), |page: &RfqPage| {
        page.items.len()
    });
    let got_bills = bills.read();
    let (bill_value, bill_caption) = tile(view((*got_bills).as_ref()), |page: &BillPage| {
        page.items.len()
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Supply home", &holding_slug)}
            section { class: "sup-tiles", aria_label: "Supply summary",
                div { class: "sup-tile",
                    span { class: "sup-tile-label", "Requests for quotation" }
                    span { class: "sup-tile-value", "{rfq_value}" }
                    span { class: "sup-tile-caption", "{rfq_caption}" }
                }
                div { class: "sup-tile",
                    span { class: "sup-tile-label", "Supplier bills" }
                    span { class: "sup-tile-value", "{bill_value}" }
                    span { class: "sup-tile-caption", "{bill_caption}" }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn RfqList(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_rfqs().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_rfq(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (rfq_rows(page), None),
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
            {head("Requests for quotation", &holding_slug)}
            section { class: "sup-card", aria_label: "Requests for quotation",
                h2 { class: "sup-h2", "Requests for quotation" }
                if waiting {
                    p { class: "sup-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "sup-empty",
                        p { class: "sup-empty-title", "No requests yet" }
                        p { class: "sup-muted", "New requests for quotation will appear here as soon as they arrive." }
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
                section { class: "sup-card", aria_label: "Quotation request record",
                    h2 { class: "sup-h2", "Request {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(rfq)) => rfq_detail(rfq),
                        View::Ready(None) => not_found("Request not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn RfqRecord(port: Arc<dyn SupplyPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_rfq(&want).await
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
            {head("Request for quotation", &holding_slug)}
            section { class: "sup-card", aria_label: "Quotation request record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(rfq)) => rfq_detail(rfq),
                    View::Ready(None) => not_found("Request not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn BillList(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_bills().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_bill(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (bill_rows(page), None),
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
            {head("Supplier bills", &holding_slug)}
            section { class: "sup-card", aria_label: "Supplier bills",
                h2 { class: "sup-h2", "Supplier bills" }
                if waiting {
                    p { class: "sup-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "sup-empty",
                        p { class: "sup-empty-title", "No supplier bills yet" }
                        p { class: "sup-muted", "New supplier bills will appear here as soon as they arrive." }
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
                section { class: "sup-card", aria_label: "Supplier bill record",
                    h2 { class: "sup-h2", "Bill {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(bill)) => bill_detail(bill),
                        View::Ready(None) => not_found("Bill not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn BillRecord(port: Arc<dyn SupplyPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_bill(&want).await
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
            {head("Supplier bill", &holding_slug)}
            section { class: "sup-card", aria_label: "Supplier bill record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(bill)) => bill_detail(bill),
                    View::Ready(None) => not_found("Bill not found"),
                }
            }
        }
    }
}
