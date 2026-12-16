use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    FinanceError, FinancePort, Invoice, InvoicePage, Journal, JournalPage,
};

const CSS: &str = include_str!("finance.css");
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
    Fail(&'a FinanceError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, FinanceError>>) -> View<'a, T> {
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

pub fn error_line(error: &FinanceError) -> String {
    match error {
        FinanceError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        FinanceError::NotFound => "That record was not found.".to_owned(),
        FinanceError::Unavailable(message) => message.clone(),
        FinanceError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &FinanceError) -> bool {
    matches!(
        error,
        FinanceError::Unauthorized | FinanceError::Unavailable(_)
    )
}

pub fn invoice_row(invoice: &Invoice) -> Row {
    Row {
        id: invoice.id.clone(),
        title: invoice.number.clone(),
        sub: join_bits(&[&invoice.counterparty, &invoice.state]),
        amount: money(invoice.total_minor, &invoice.currency),
    }
}

pub fn journal_row(journal: &Journal) -> Row {
    Row {
        id: journal.id.clone(),
        title: journal.number.clone(),
        sub: join_bits(&[&journal.memo, &journal.state]),
        amount: money(journal.total_minor, &journal.currency),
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

pub fn invoice_rows(page: &InvoicePage) -> Vec<Row> {
    page.items.iter().map(invoice_row).collect()
}

pub fn journal_rows(page: &JournalPage) -> Vec<Row> {
    page.items.iter().map(journal_row).collect()
}

pub fn find_invoice<'a>(page: &'a InvoicePage, id: &str) -> Option<&'a Invoice> {
    page.items.iter().find(|invoice| invoice.id == id)
}

pub fn find_journal<'a>(page: &'a JournalPage, id: &str) -> Option<&'a Journal> {
    page.items.iter().find(|journal| journal.id == id)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Show(String),
    Missing(String),
}

pub fn pick_invoice(page: &InvoicePage, id: &str) -> Pick {
    match find_invoice(page, id) {
        Some(invoice) => Pick::Show(invoice.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn pick_journal(page: &JournalPage, id: &str) -> Pick {
    match find_journal(page, id) {
        Some(journal) => Pick::Show(journal.id.clone()),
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
        div { class: "fin-head",
            p { class: "fin-eyebrow", "Finance · {slug}" }
            h1 { class: "fin-title", "{title}" }
        }
    }
}

fn fail_block(error: &FinanceError, retry: Callback<()>) -> Element {
    if *error == FinanceError::Unauthorized {
        rsx! {
            div { class: "fin-signin", role: "alert",
                p { class: "fin-signin-title", "Sign-in required" }
                p { class: "fin-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "fin-btn fin-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "fin-load-error",
                p { class: "fin-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "fin-btn fin-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

fn invoice_detail(invoice: &Invoice) -> Element {
    rsx! {
        dl { class: "fin-fields",
            div { class: "fin-field", dt { "Number" } dd { "{invoice.number}" } }
            div { class: "fin-field", dt { "Counterparty" } dd { "{invoice.counterparty}" } }
            div { class: "fin-field", dt { "Total" } dd { "{money(invoice.total_minor, &invoice.currency)}" } }
            div { class: "fin-field", dt { "State" } dd { "{invoice.state}" } }
        }
    }
}

fn journal_detail(journal: &Journal) -> Element {
    rsx! {
        dl { class: "fin-fields",
            div { class: "fin-field", dt { "Number" } dd { "{journal.number}" } }
            div { class: "fin-field", dt { "Memo" } dd { "{journal.memo}" } }
            div { class: "fin-field", dt { "Total" } dd { "{money(journal.total_minor, &journal.currency)}" } }
            div { class: "fin-field", dt { "State" } dd { "{journal.state}" } }
        }
    }
}

#[allow(non_snake_case)]
pub fn FinanceHome(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let invoices = use_resource(move || {
        let p = first.clone();
        async move { p.list_invoices(None).await }
    });
    let second = port.clone();
    let journals = use_resource(move || {
        let p = second.clone();
        async move { p.list_journals(None).await }
    });
    let got_invoices = invoices.read();
    let (inv_value, inv_caption) = tile(view((*got_invoices).as_ref()), |page: &InvoicePage| {
        (page.items.len(), page.next_cursor.is_some())
    });
    let got_journals = journals.read();
    let (jou_value, jou_caption) = tile(view((*got_journals).as_ref()), |page: &JournalPage| {
        (page.items.len(), page.next_cursor.is_some())
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Finance home", &holding_slug)}
            section { class: "fin-tiles", aria_label: "Finance summary",
                div { class: "fin-tile",
                    span { class: "fin-tile-label", "Invoices" }
                    span { class: "fin-tile-value", "{inv_value}" }
                    span { class: "fin-tile-caption", "{inv_caption}" }
                }
                div { class: "fin-tile",
                    span { class: "fin-tile-label", "Journals" }
                    span { class: "fin-tile-value", "{jou_value}" }
                    span { class: "fin-tile-caption", "{jou_caption}" }
                }
            }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "fin-empty",
            p { class: "fin-empty-title", "{title}" }
            p { class: "fin-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

#[allow(non_snake_case)]
pub fn InvoiceList(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_invoices(None).await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_invoice(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (invoice_rows(page), None),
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
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Invoices", &holding_slug)}
            section { class: "fin-card", aria_label: "Invoices",
                h2 { class: "fin-h2", "Invoices" }
                if waiting {
                    p { class: "fin-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "fin-empty",
                        p { class: "fin-empty-title", "No invoices yet" }
                        p { class: "fin-muted", "New invoices will appear here as soon as they arrive." }
                    }
                }
                div { class: "fin-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "fin-row fin-row-active" } else { "fin-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "fin-row-title", "{row.title}" }
                                span { class: "fin-row-sub", "{row.sub}" }
                            }
                            span { class: "fin-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "fin-card", aria_label: "Invoice record",
                    h2 { class: "fin-h2", "Invoice {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "fin-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(invoice)) => invoice_detail(invoice),
                        View::Ready(None) => not_found("Invoice not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn InvoiceRecord(
    port: Arc<dyn FinancePort>,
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
                p.get_invoice(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Invoice", &holding_slug)}
            section { class: "fin-card", aria_label: "Invoice record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "fin-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(invoice)) => invoice_detail(invoice),
                    View::Ready(None) => not_found("Invoice not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn JournalList(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_journals(None).await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_journal(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (journal_rows(page), None),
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
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Journals", &holding_slug)}
            section { class: "fin-card", aria_label: "Journals",
                h2 { class: "fin-h2", "Journals" }
                if waiting {
                    p { class: "fin-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "fin-empty",
                        p { class: "fin-empty-title", "No journals yet" }
                        p { class: "fin-muted", "New journals will appear here as soon as they arrive." }
                    }
                }
                div { class: "fin-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "fin-row fin-row-active" } else { "fin-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "fin-row-title", "{row.title}" }
                                span { class: "fin-row-sub", "{row.sub}" }
                            }
                            span { class: "fin-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "fin-card", aria_label: "Journal record",
                    h2 { class: "fin-h2", "Journal {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "fin-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(journal)) => journal_detail(journal),
                        View::Ready(None) => not_found("Journal not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn JournalRecord(
    port: Arc<dyn FinancePort>,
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
                p.get_journal(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Journal", &holding_slug)}
            section { class: "fin-card", aria_label: "Journal record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "fin-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(journal)) => journal_detail(journal),
                    View::Ready(None) => not_found("Journal not found"),
                }
            }
        }
    }
}
