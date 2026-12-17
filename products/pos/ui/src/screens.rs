use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{Line, PosError, PosPort, Sale, SalePage, Shift, ShiftPage, Ticket};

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

pub fn qty_text(milli: i64) -> String {
    let sign = if milli < 0 { "-" } else { "" };
    let abs = milli.unsigned_abs();
    let whole = abs / 1000;
    let frac = abs % 1000;
    if frac == 0 {
        return format!("{sign}{whole}");
    }
    let mut text = format!("{:03}", frac);
    while text.ends_with('0') {
        text.pop();
    }
    format!("{sign}{whole}.{text}")
}

fn paid_minor(ticket: &Ticket) -> i64 {
    ticket
        .payments
        .iter()
        .filter(|pay| pay.state == "succeeded")
        .map(|pay| pay.amount_minor)
        .sum()
}

pub fn due_minor(ticket: &Ticket) -> i64 {
    let reserved: i64 = ticket
        .payments
        .iter()
        .filter(|pay| {
            matches!(
                pay.state.as_str(),
                "requested" | "pending" | "succeeded" | "exception"
            )
        })
        .map(|pay| pay.amount_minor)
        .sum();
    (ticket.sale.total_minor - reserved).max(0)
}

pub fn blockers(ticket: &Ticket, dirty: bool) -> Vec<&'static str> {
    let mut out = Vec::new();
    if ticket.version < 1 {
        out.push("Ticket details are incomplete — refresh the ticket.");
    }
    if !ticket.can_sell {
        out.push("Your role cannot change this ticket or complete the sale.");
    }
    match ticket.sale.state.as_str() {
        "open" | "held" | "payment_pending" => {}
        "completed" => out.push("This sale is already completed."),
        _ => out.push("This sale cannot be checked out in its current state."),
    }
    if ticket.lines.is_empty() {
        out.push("Add at least one item before checkout.");
    }
    if ticket
        .lines
        .iter()
        .any(|line| !(1..=999_999_999).contains(&line.quantity_milli))
    {
        out.push("A line quantity needs review.");
    }
    if dirty {
        out.push("Save the quantity change first.");
    }
    if ticket
        .payments
        .iter()
        .any(|pay| pay.state == "requested" || pay.state == "pending")
    {
        out.push("Wait for the payment result before checkout.");
    }
    if paid_minor(ticket) != ticket.sale.total_minor {
        out.push("Payment is incomplete.");
    }
    out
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

#[derive(Clone)]
struct TicketPort(Arc<dyn PosPort>);

impl PartialEq for TicketPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
fn CashTicketView(port: TicketPort, id: String) -> Element {
    CashTicket(port.0, id)
}

#[allow(non_snake_case)]
pub fn CashTicket(port: Arc<dyn PosPort>, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let ticket = use_resource(move || {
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
    let mut qty_act = use_signal(|| None::<(String, i64, i64, i64)>);
    let second = port.clone();
    let sale_id = id.clone();
    let save = use_resource(move || {
        let p = second.clone();
        let sale_id = sale_id.clone();
        async move {
            match qty_act.read().clone() {
                Some((line, quantity, discount, version)) => {
                    p.set_line_qty(&sale_id, version, &line, quantity, discount)
                        .await?;
                    Ok(Some(line))
                }
                None => Ok(None),
            }
        }
    });
    let mut done_act = use_signal(|| None::<i64>);
    let third = port.clone();
    let done_id = id.clone();
    let done = use_resource(move || {
        let p = third.clone();
        let done_id = done_id.clone();
        async move {
            match done_act.read().clone() {
                Some(version) => {
                    p.complete_sale(&done_id, version).await?;
                    Ok(Some(()))
                }
                None => Ok(None),
            }
        }
    });
    let mut pay_act = use_signal(|| None::<(i64, i64)>);
    let fourth = port.clone();
    let pay_id = id.clone();
    let pay = use_resource(move || {
        let p = fourth.clone();
        let pay_id = pay_id.clone();
        async move {
            match pay_act.read().clone() {
                Some((version, amount)) => {
                    p.record_cash_payment(&pay_id, version, amount)
                        .await?;
                    Ok(Some(()))
                }
                None => Ok(None),
            }
        }
    });
    let mut pending = use_signal(|| Vec::<(String, i64)>::new());
    let got = ticket.read();
    let ticket_error = match view((*got).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let ready = match view((*got).as_ref()) {
        View::Ready(Some(found)) => Some(found.clone()),
        _ => None,
    };
    let waiting = (*got).is_none();
    let got_save = save.read();
    let saved_line = match view((*got_save).as_ref()) {
        View::Ready(Some(line)) => Some(line.clone()),
        _ => None,
    };
    let save_error = match view((*got_save).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let got_done = done.read();
    let completed_now = matches!(view((*got_done).as_ref()), View::Ready(Some(())));
    let done_error = match view((*got_done).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let got_pay = pay.read();
    let paid_now = matches!(view((*got_pay).as_ref()), View::Ready(Some(())));
    let pay_error = match view((*got_pay).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let rows: Vec<(Line, i64, bool, String, String, String, String)> = ready
        .as_ref()
        .map(|found| {
            found
                .lines
                .iter()
                .map(|line| {
                    let cur = pending
                        .read()
                        .iter()
                        .find(|(line_id, _)| line_id == &line.id)
                        .map(|(_, qty)| *qty)
                        .unwrap_or(line.quantity_milli);
                    let label = if line.name.is_empty() {
                        line.id.clone()
                    } else {
                        line.name.clone()
                    };
                    let dec_id = line.id.clone();
                    let inc_id = line.id.clone();
                    let save_id = line.id.clone();
                    (
                        line.clone(),
                        cur,
                        cur != line.quantity_milli,
                        label,
                        dec_id,
                        inc_id,
                        save_id,
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let dirty = rows.iter().any(|(_, _, changed, ..)| *changed);
    let issues = ready
        .as_ref()
        .map(|found| blockers(found, dirty))
        .unwrap_or_default();
    let can_edit = ready
        .as_ref()
        .map(|found| found.can_sell && found.version >= 1)
        .unwrap_or(false);
    let paid = ready.as_ref().map(|found| paid_minor(found)).unwrap_or(0);
    let version = ready.as_ref().map(|found| found.version).unwrap_or(0);
    let due = ready.as_ref().map(due_minor).unwrap_or(0);
    let can_pay = ready
        .as_ref()
        .map(|found| {
            found.can_sell
                && found.version >= 1
                && matches!(
                    found.sale.state.as_str(),
                    "open" | "held" | "payment_pending"
                )
                && !dirty
                && due > 0
                && !found
                    .payments
                    .iter()
                    .any(|pay| pay.state == "requested" || pay.state == "pending")
        })
        .unwrap_or(false);
    let done_text = if completed_now {
        "Sale completed."
    } else if paid_now {
        "Payment recorded."
    } else {
        "Quantity saved."
    };
    let busy = (qty_act.read().is_some() && (*got_save).is_none())
        || (done_act.read().is_some() && (*got_done).is_none())
        || (pay_act.read().is_some() && (*got_pay).is_none());
    let retry_ticket = Callback::new(move |_: ()| {
        let mut r = ticket;
        r.restart();
    });
    let retry_save = Callback::new(move |_: ()| {
        let mut r = save;
        r.restart();
    });
    let retry_done = Callback::new(move |_: ()| {
        let mut r = done;
        r.restart();
    });
    let retry_pay = Callback::new(move |_: ()| {
        let mut r = pay;
        r.restart();
    });
    let reload_line = saved_line.clone();
    let reload = Callback::new(move |_: ()| {
        if let Some(line) = reload_line.clone() {
            pending.write().retain(|(line_id, _)| line_id != &line);
        }
        qty_act.set(None);
        done_act.set(None);
        pay_act.set(None);
        let mut r = ticket;
        r.restart();
    });
    rsx! {
        section { class: "pos-card", aria_label: "Cashier ticket",
            h2 { class: "pos-h2", "Cashier ticket" }
            if waiting {
                p { class: "pos-muted", "Loading…" }
            }
            if let Some(error) = &ticket_error {
                {fail_block(error, retry_ticket)}
            }
            if !waiting && ticket_error.is_none() && ready.is_none() {
                {not_found("Sale not found")}
            }
            if let Some(found) = &ready {
                {sale_detail(&found.sale)}
                h3 { class: "pos-h3", "Sale lines" }
                if found.lines.is_empty() {
                    div { class: "pos-empty",
                        p { class: "pos-empty-title", "No lines yet" }
                        p { class: "pos-muted", "Items added to this sale will appear here." }
                    }
                }
                div { class: "pos-lines",
                    for (line, cur, changed, label, dec_id, inc_id, save_id) in rows.clone() {
                        div { class: "pos-line", key: "{line.id}",
                            div { class: "pos-line-main",
                                span { class: "pos-row-title", "{label}" }
                                span { class: "pos-row-sub", "{qty_text(line.quantity_milli)} × {money(line.price_minor, &found.sale.currency)}" }
                            }
                            div { class: "pos-stepper", role: "group", aria_label: "Quantity for {label}",
                                button {
                                    class: "pos-step",
                                    type: "button",
                                    aria_label: "Decrease quantity for {label}",
                                    disabled: !can_edit || busy || cur <= 1000,
                                    onclick: move |_| {
                                        let next = (cur - 1000).max(1000);
                                        let mut v = pending.write();
                                        match v.iter_mut().find(|(line_id, _)| line_id == &dec_id) {
                                            Some((_, qty)) => *qty = next,
                                            None => v.push((dec_id.clone(), next)),
                                        }
                                    },
                                    "−"
                                }
                                span { class: "pos-qty", aria_live: "polite", "{qty_text(cur)}" }
                                button {
                                    class: "pos-step",
                                    type: "button",
                                    aria_label: "Increase quantity for {label}",
                                    disabled: !can_edit || busy || cur >= 999_999_999,
                                    onclick: move |_| {
                                        let next = (cur + 1000).min(999_999_999);
                                        let mut v = pending.write();
                                        match v.iter_mut().find(|(line_id, _)| line_id == &inc_id) {
                                            Some((_, qty)) => *qty = next,
                                            None => v.push((inc_id.clone(), next)),
                                        }
                                    },
                                    "+"
                                }
                            }
                            span { class: "pos-line-total", "{money(line.subtotal_minor, &found.sale.currency)}" }
                            if changed {
                                button {
                                    class: "pos-btn pos-btn-ghost pos-save",
                                    type: "button",
                                    disabled: !can_edit || busy,
                                    onclick: move |_| {
                                        qty_act.set(Some((
                                            save_id.clone(),
                                            cur,
                                            line.discount_minor,
                                            version,
                                        )));
                                    },
                                    "Save quantity"
                                }
                            }
                        }
                    }
                }
                section { class: "pos-ready", aria_label: "Checkout readiness",
                    h3 { class: "pos-h3", "Checkout" }
                    p { class: "pos-muted", "Paid {money(paid, &found.sale.currency)} of {money(found.sale.total_minor, &found.sale.currency)}" }
                    if issues.is_empty() {
                        p { class: "pos-ready-ok", role: "status", "Ready to complete this sale." }
                    } else {
                        ul { class: "pos-blockers",
                            for issue in issues.clone() {
                                li { "{issue}" }
                            }
                        }
                    }
                    if !found.can_sell {
                        p { class: "pos-muted", "Your role cannot save quantities or complete sales on this ticket." }
                    }
                    if let Some(error) = &save_error {
                        {fail_block(error, retry_save)}
                    }
                    if let Some(error) = &done_error {
                        {fail_block(error, retry_done)}
                    }
                    if let Some(error) = &pay_error {
                        {fail_block(error, retry_pay)}
                    }
                    if saved_line.is_some() || completed_now || paid_now {
                        div { class: "pos-done", role: "status",
                            p { class: "pos-muted", "{done_text}" }
                            button {
                                class: "pos-btn pos-btn-ghost",
                                type: "button",
                                onclick: move |_| reload.call(()),
                                "Reload ticket"
                            }
                        }
                    }
                    if can_pay && !paid_now {
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            disabled: busy,
                            onclick: move |_| pay_act.set(Some((version, due))),
                            "Record cash payment {money(due, &found.sale.currency)}"
                        }
                    }
                    button {
                        class: "pos-btn",
                        type: "button",
                        disabled: busy || !issues.is_empty(),
                        onclick: move |_| done_act.set(Some(version)),
                        if found.sale.state == "completed" { "Completed" } else { "Complete sale" }
                    }
                }
            }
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
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (sale_rows(page), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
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
                CashTicketView { port: TicketPort(port.clone()), id: id.clone() }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn SaleRecord(port: Arc<dyn PosPort>, holding_slug: String, id: String) -> Element {
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("Sale", &holding_slug)}
            CashTicketView { port: TicketPort(port), id }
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
