use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{PosError, PosPort, Sale, SalePage, Shift, ShiftPage};

const CSS: &str = include_str!("pos.css");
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
    Fail(&'a PosError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, PosError>>) -> View<'a, T> {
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

pub fn error_line(error: &PosError) -> String {
    match error {
        PosError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        PosError::NotFound => "That record was not found.".to_owned(),
        PosError::Unavailable(message) => message.clone(),
        PosError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &PosError) -> bool {
    matches!(
        error,
        PosError::Unauthorized | PosError::Unavailable(_)
    )
}

pub fn sale_row(sale: &Sale) -> Row {
    Row {
        id: sale.id.clone(),
        title: sale.number.clone(),
        sub: join_bits(&[&sale.business_date, &sale.state]),
        amount: money(sale.total_minor, &sale.currency),
    }
}

pub fn shift_row(shift: &Shift) -> Row {
    let title = if shift.register_name.trim().is_empty() {
        shift.id.clone()
    } else {
        shift.register_name.clone()
    };
    Row {
        id: shift.id.clone(),
        title,
        sub: join_bits(&[&shift.business_date, &shift.state]),
        amount: money(
            shift.expected_minor.unwrap_or(shift.opening_minor),
            "",
        ),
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

pub fn sale_rows(page: &SalePage) -> Vec<Row> {
    page.items.iter().map(sale_row).collect()
}

pub fn shift_rows(page: &ShiftPage) -> Vec<Row> {
    page.items.iter().map(shift_row).collect()
}

pub fn find_sale<'a>(page: &'a SalePage, id: &str) -> Option<&'a Sale> {
    page.items.iter().find(|sale| sale.id == id)
}

pub fn find_shift<'a>(page: &'a ShiftPage, id: &str) -> Option<&'a Shift> {
    page.items.iter().find(|shift| shift.id == id)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Show(String),
    Missing(String),
}

pub fn pick_sale(page: &SalePage, id: &str) -> Pick {
    match find_sale(page, id) {
        Some(sale) => Pick::Show(sale.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn pick_shift(page: &ShiftPage, id: &str) -> Pick {
    match find_shift(page, id) {
        Some(shift) => Pick::Show(shift.id.clone()),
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
        div { class: "pos-head",
            p { class: "pos-eyebrow", "Point of sale · {slug}" }
            h1 { class: "pos-title", "{title}" }
        }
    }
}

fn fail_block(error: &PosError, retry: Callback<()>) -> Element {
    if *error == PosError::Unauthorized {
        rsx! {
            div { class: "pos-signin", role: "alert",
                p { class: "pos-signin-title", "Sign-in required" }
                p { class: "pos-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "pos-btn pos-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "pos-load-error",
                p { class: "pos-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "pos-btn pos-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

fn sale_detail(sale: &Sale) -> Element {
    rsx! {
        dl { class: "pos-fields",
            div { class: "pos-field", dt { "Number" } dd { "{sale.number}" } }
            div { class: "pos-field", dt { "Business date" } dd { "{sale.business_date}" } }
            div { class: "pos-field", dt { "Total" } dd { "{money(sale.total_minor, &sale.currency)}" } }
            div { class: "pos-field", dt { "State" } dd { "{sale.state}" } }
        }
    }
}

fn shift_detail(shift: &Shift) -> Element {
    let expected = shift
        .expected_minor
        .map(|value| money(value, ""))
        .unwrap_or_else(|| "—".to_owned());
    let variance = shift
        .variance_minor
        .map(|value| money(value, ""))
        .unwrap_or_else(|| "—".to_owned());
    rsx! {
        dl { class: "pos-fields",
            div { class: "pos-field", dt { "Register" } dd { "{shift.register_name}" } }
            div { class: "pos-field", dt { "Business date" } dd { "{shift.business_date}" } }
            div { class: "pos-field", dt { "State" } dd { "{shift.state}" } }
            div { class: "pos-field", dt { "Opening" } dd { "{money(shift.opening_minor, \"\")}" } }
            div { class: "pos-field", dt { "Expected" } dd { "{expected}" } }
            div { class: "pos-field", dt { "Variance" } dd { "{variance}" } }
        }
    }
}

#[allow(non_snake_case)]
pub fn PosHome(port: Arc<dyn PosPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let sales = use_resource(move || {
        let p = first.clone();
        async move { p.list_sales(None).await }
    });
    let second = port.clone();
    let shifts = use_resource(move || {
        let p = second.clone();
        async move { p.list_shifts().await }
    });
    let got_sales = sales.read();
    let (sal_value, sal_caption) = tile(view((*got_sales).as_ref()), |page: &SalePage| {
        (page.items.len(), page.next_cursor.is_some())
    });
    let got_shifts = shifts.read();
    let (shi_value, shi_caption) =
        tile(view((*got_shifts).as_ref()), |page: &ShiftPage| {
            (page.items.len(), page.next_cursor.is_some())
        });
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("Point of sale home", &holding_slug)}
            section { class: "pos-tiles", aria_label: "Point of sale summary",
                div { class: "pos-tile",
                    span { class: "pos-tile-label", "Sales" }
                    span { class: "pos-tile-value", "{sal_value}" }
                    span { class: "pos-tile-caption", "{sal_caption}" }
                }
                div { class: "pos-tile",
                    span { class: "pos-tile-label", "Shifts" }
                    span { class: "pos-tile-value", "{shi_value}" }
                    span { class: "pos-tile-caption", "{shi_caption}" }
                }
            }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "pos-empty",
            p { class: "pos-empty-title", "{title}" }
            p { class: "pos-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

#[allow(non_snake_case)]
pub fn SaleList(port: Arc<dyn PosPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_sales(None).await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_sale(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (sale_rows(page), None),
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
        div { class: "pos-root",
            style { "{CSS}" }
            {head("Sales", &holding_slug)}
            section { class: "pos-card", aria_label: "Sales",
                h2 { class: "pos-h2", "Sales" }
                if waiting {
                    p { class: "pos-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "pos-empty",
                        p { class: "pos-empty-title", "No sales yet" }
                        p { class: "pos-muted", "New sales will appear here as soon as they arrive." }
                    }
                }
                div { class: "pos-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "pos-row pos-row-active" } else { "pos-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "pos-row-title", "{row.title}" }
                                span { class: "pos-row-sub", "{row.sub}" }
                            }
                            span { class: "pos-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "pos-card", aria_label: "Sale record",
                    h2 { class: "pos-h2", "Sale {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "pos-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(sale)) => sale_detail(sale),
                        View::Ready(None) => not_found("Sale not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn SaleRecord(port: Arc<dyn PosPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_sale(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("Sale", &holding_slug)}
            section { class: "pos-card", aria_label: "Sale record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "pos-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(sale)) => sale_detail(sale),
                    View::Ready(None) => not_found("Sale not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ShiftList(port: Arc<dyn PosPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_shifts().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_shift(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (shift_rows(page), None),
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
        div { class: "pos-root",
            style { "{CSS}" }
            {head("Shifts", &holding_slug)}
            section { class: "pos-card", aria_label: "Shifts",
                h2 { class: "pos-h2", "Shifts" }
                if waiting {
                    p { class: "pos-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "pos-empty",
                        p { class: "pos-empty-title", "No shifts yet" }
                        p { class: "pos-muted", "New shifts will appear here as soon as they arrive." }
                    }
                }
                div { class: "pos-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "pos-row pos-row-active" } else { "pos-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "pos-row-title", "{row.title}" }
                                span { class: "pos-row-sub", "{row.sub}" }
                            }
                            span { class: "pos-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "pos-card", aria_label: "Shift record",
                    h2 { class: "pos-h2", "Shift {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "pos-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(shift)) => shift_detail(shift),
                        View::Ready(None) => not_found("Shift not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ShiftRecord(port: Arc<dyn PosPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_shift(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("Shift", &holding_slug)}
            section { class: "pos-card", aria_label: "Shift record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "pos-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(shift)) => shift_detail(shift),
                    View::Ready(None) => not_found("Shift not found"),
                }
            }
        }
    }
}
