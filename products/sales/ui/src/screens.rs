use std::collections::HashMap;
use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Action, Detail, Doc, DocPage, FulfillReceipt, InvoiceReceipt, Line, Receipt, ReserveAction,
    ReserveReceipt, SalesError, SalesPort, valid_date,
};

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
        SalesError::Forbidden => {
            "You don't have permission to do this in this workspace. Ask an administrator if you need access."
                .to_owned()
        }
        SalesError::NotFound => "That record was not found.".to_owned(),
        SalesError::Conflict(message) => {
            if message.trim().is_empty() {
                "This record changed. Refresh and review again.".to_owned()
            } else {
                message.clone()
            }
        }
        SalesError::Unavailable(message) => message.clone(),
        SalesError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &SalesError) -> bool {
    matches!(
        error,
        SalesError::Unauthorized
            | SalesError::Forbidden
            | SalesError::Conflict(_)
            | SalesError::Unavailable(_)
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

pub fn merge_page(seen: &[Doc], page: &DocPage) -> Vec<Doc> {
    let mut out: Vec<Doc> = Vec::new();
    for doc in &page.items {
        if seen.iter().any(|held| held.id == doc.id) || out.iter().any(|held| held.id == doc.id) {
            continue;
        }
        out.push(doc.clone());
    }
    out
}

pub fn next_tail(fetched_for: &str, page: &DocPage) -> Option<String> {
    match &page.next_cursor {
        Some(cursor) if !cursor.is_empty() && cursor != fetched_for => Some(cursor.clone()),
        _ => None,
    }
}

pub fn next_actions(kind: &str, state: &str) -> Vec<Action> {
    match state {
        "draft" => vec![Action::Submit, Action::Cancel],
        "submitted" => vec![Action::Return, Action::Approve],
        "confirmed" if kind == "quote" => vec![Action::Cancel, Action::Convert],
        "confirmed" => vec![Action::Cancel],
        _ => Vec::new(),
    }
}

pub fn action_text(kind: &str, action: Action) -> &'static str {
    match action {
        Action::Submit => "Submit for review",
        Action::Approve => "Approve",
        Action::Return => "Return to draft",
        Action::Cancel => {
            if kind == "quote" {
                "Cancel quotation"
            } else {
                "Cancel sales order"
            }
        }
        Action::Convert => "Convert to sales order",
    }
}

pub const FILTER_STATUSES: [&str; 7] = [
    "draft",
    "submitted",
    "confirmed",
    "partially_fulfilled",
    "fulfilled",
    "converted",
    "cancelled",
];

pub fn valid_filter_status(status: &str) -> bool {
    status.is_empty() || FILTER_STATUSES.iter().any(|held| *held == status)
}

pub fn filter_search_ok(search: &str) -> bool {
    let search = search.trim();
    search.chars().count() <= 200 && !search.chars().any(char::is_control)
}

pub fn status_text(status: &str) -> String {
    match status {
        "" => "All statuses".to_owned(),
        "draft" => "Draft".to_owned(),
        "submitted" => "Submitted".to_owned(),
        "confirmed" => "Confirmed".to_owned(),
        "partially_fulfilled" => "Partially fulfilled".to_owned(),
        "fulfilled" => "Fulfilled".to_owned(),
        "converted" => "Converted".to_owned(),
        "cancelled" => "Cancelled".to_owned(),
        other => other.to_owned(),
    }
}

pub fn qty_text(milli: i64) -> String {
    let sign = if milli < 0 { "-" } else { "" };
    let abs = milli.unsigned_abs();
    let whole = abs / 1000;
    let frac = abs % 1000;
    if frac == 0 {
        format!("{sign}{whole}")
    } else {
        let text = format!("{frac:03}").trim_end_matches('0').to_owned();
        format!("{sign}{whole}.{text}")
    }
}

pub fn line_row(line: &Line, currency: &str) -> Row {
    let title = if line.description.trim().is_empty() {
        line.sku.clone()
    } else {
        line.description.clone()
    };
    let qty = format!("{} {}", qty_text(line.quantity_milli), line.unit);
    let price = money(line.price_minor, currency);
    let mut sub = join_bits(&[&line.sku, &qty, &price]);
    if line.fulfilled_milli > 0 {
        sub = format!("{sub} · fulfilled {}", qty_text(line.fulfilled_milli));
    }
    Row {
        id: line.id.clone(),
        title,
        sub,
        amount: money(line.subtotal_minor, currency),
    }
}

pub fn counterparty_of(detail: &Detail) -> String {
    detail.doc.counterparty.clone()
}

fn clean_key_id(id: &str) -> String {
    id.bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || b":_.-".contains(&byte) {
                byte as char
            } else {
                '-'
            }
        })
        .collect()
}

fn bounded_key(prefix: &str, id: &str, tail: String) -> String {
    let clean = clean_key_id(id);
    let room = 180usize.saturating_sub(prefix.len() + tail.len() + 1);
    let head: String = clean.chars().take(room.max(1)).collect();
    let key = format!("{prefix}{head}-{tail}");
    if key.len() < 8 {
        format!("{prefix}{key}")
    } else {
        key
    }
}

pub fn transition_key(id: &str, action: Action, version: i64, nonce: &str) -> String {
    bounded_key(
        "sales-",
        id,
        format!("{}-v{}-{}", action.as_str(), version, nonce),
    )
}

pub fn stock_key(id: &str, action: ReserveAction, version: i64, nonce: &str) -> String {
    bounded_key(
        "sales-stock-",
        id,
        format!("{}-v{}-{}", action.as_str(), version, nonce),
    )
}

pub fn fulfill_key(id: &str, version: i64, nonce: &str) -> String {
    bounded_key("sales-fulfill-", id, format!("v{}-{}", version, nonce))
}

pub fn invoice_key(id: &str, version: i64, nonce: &str) -> String {
    bounded_key("sales-invoice-", id, format!("v{}-{}", version, nonce))
}

pub fn invoice_due_ok(date: &str, due_date: &str) -> bool {
    valid_date(date.trim()) && valid_date(due_date.trim()) && due_date.trim() >= date.trim()
}

fn civil_from_days(days_in: i64) -> (i64, i64, i64) {
    let shifted = days_in + 719_468;
    let era = shifted.div_euclid(146_097);
    let doe = shifted - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (if month <= 2 { year + 1 } else { year }, month, day)
}

pub fn today_text(now_ms: i64) -> Option<String> {
    if now_ms < 0 {
        return None;
    }
    let (year, month, day) = civil_from_days(now_ms.div_euclid(86_400_000));
    if !(1970..=9999).contains(&year) {
        return None;
    }
    Some(format!("{year:04}-{month:02}-{day:02}"))
}

pub fn completion_date_ok(order_date: &str, date: &str) -> bool {
    let date = date.trim();
    if !valid_date(date) {
        return false;
    }
    let order_date = order_date.trim();
    order_date.is_empty() || !valid_date(order_date) || date >= order_date
}

pub fn mint_nonce() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(nonce)
    } else {
        None
    }
}

pub fn held_retry(error: &SalesError) -> bool {
    matches!(error, SalesError::Unauthorized | SalesError::Unavailable(_))
}

pub fn same_selection(id: &str, picked: &Option<String>) -> bool {
    picked.as_deref() == Some(id)
}

pub fn remaining_milli(line: &Line) -> i64 {
    line.quantity_milli
        .saturating_sub(line.fulfilled_milli)
        .max(0)
}

pub fn parse_qty_milli(text: &str) -> Option<i64> {
    let text = text.trim();
    let (whole, frac) = match text.split_once('.') {
        Some((whole, frac)) => (whole, frac),
        None => (text, ""),
    };
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || frac.len() > 3
        || !frac.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let whole: i64 = whole.parse().ok()?;
    let frac: i64 = if frac.is_empty() {
        0
    } else {
        format!("{frac:0<3}").parse().ok()?
    };
    let value = whole.checked_mul(1000)?.checked_add(frac)?;
    if value <= 0 { None } else { Some(value) }
}

pub fn approve_reason_ok(required: bool, reason: &str) -> bool {
    !required || (5..=1000).contains(&reason.trim().chars().count())
}

pub fn now_ms() -> Option<i64> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|span| i64::try_from(span.as_millis()).ok())
}

pub fn reserve_expiry(from_ms: i64) -> Option<i64> {
    from_ms.checked_add(30 * 86_400_000)
}

fn receipt_text(receipt: &Receipt) -> String {
    let mut text = format!(
        "Done — now {} (version {}).",
        receipt.state, receipt.version
    );
    if let Some(sales_id) = &receipt.sales_id {
        text.push_str(&format!(" New sales order {sales_id}."));
    }
    text
}

const SECURE_KEY_TEXT: &str = "Secure request key is unavailable. Reload the page, then try again.";
const HELD_TEXT: &str = "The server outcome is unknown. Try again resends the same request with the same key, so it cannot create a duplicate.";

#[derive(Clone, Debug, PartialEq, Eq)]
struct Attempt {
    id: String,
    action: Action,
    version: i64,
    reason: Option<String>,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ResAttempt {
    id: String,
    action: ReserveAction,
    version: i64,
    line_id: String,
    qty_milli: i64,
    expires_at: Option<i64>,
    reason: String,
    key: String,
}

fn reserve_text(action: ReserveAction, receipt: &ReserveReceipt) -> String {
    let verb = match action {
        ReserveAction::Reserve => "Stock reserved",
        ReserveAction::Release => "Reservation released",
    };
    format!("{verb} — order version {}.", receipt.version)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FulAttempt {
    id: String,
    version: i64,
    date: String,
    note: String,
    lines: Vec<(String, i64)>,
    key: String,
}

fn fulfill_text(receipt: &FulfillReceipt) -> String {
    format!(
        "Service completed — now {} (version {}).",
        receipt.state, receipt.version
    )
}

const NEW_FULFILLMENT_VERSION: i64 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
struct DoneFul {
    id: String,
    fulfillment_id: String,
    date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct InvAttempt {
    id: String,
    fulfillment_id: String,
    version: i64,
    date: String,
    due_date: String,
    key: String,
}

fn invoice_text(receipt: &InvoiceReceipt) -> String {
    format!("Invoice created — invoice {}.", receipt.invoice_id)
}

fn begin_invoice(
    due_sig: Signal<String>,
    inv_attempt: Signal<Option<InvAttempt>>,
    inv_failed: Signal<Option<SalesError>>,
    notice: Signal<Option<String>>,
    done: &DoneFul,
    detail_due: &str,
) {
    if inv_attempt.read().is_some() {
        return;
    }
    let fail = |message: String| {
        let mut f = inv_failed;
        f.set(Some(SalesError::Invalid(message)));
    };
    let entered = due_sig.read().trim().to_owned();
    let due_date = if entered.is_empty() {
        if valid_date(detail_due) && detail_due >= done.date.as_str() {
            detail_due.to_owned()
        } else {
            done.date.clone()
        }
    } else {
        entered
    };
    if !invoice_due_ok(&done.date, &due_date) {
        fail("Use an invoice due date (YYYY-MM-DD) on or after the invoice date.".to_owned());
        return;
    }
    let Some(nonce) = mint_nonce() else {
        let mut f = inv_failed;
        f.set(Some(SalesError::Unavailable(SECURE_KEY_TEXT.to_owned())));
        return;
    };
    let mut a = inv_attempt;
    a.set(Some(InvAttempt {
        id: done.id.clone(),
        fulfillment_id: done.fulfillment_id.clone(),
        version: NEW_FULFILLMENT_VERSION,
        date: done.date.clone(),
        due_date,
        key: invoice_key(
            &done.fulfillment_id,
            NEW_FULFILLMENT_VERSION,
            &nonce,
        ),
    }));
    let mut f = inv_failed;
    f.set(None);
    let mut m = notice;
    m.set(None);
}

#[allow(clippy::too_many_arguments)]
fn begin_completion(
    qty_map: Signal<HashMap<String, String>>,
    note_sig: Signal<String>,
    date_sig: Signal<String>,
    ful_attempt: Signal<Option<FulAttempt>>,
    ful_failed: Signal<Option<SalesError>>,
    notice: Signal<Option<String>>,
    order_id: &str,
    version: i64,
    order_date: &str,
    line_id: &str,
    unit: &str,
    remaining: i64,
) {
    if ful_attempt.read().is_some() {
        return;
    }
    let fail = |message: String| {
        let mut f = ful_failed;
        f.set(Some(SalesError::Invalid(message)));
    };
    if version < 1 {
        fail("Reload the record before completing service.".to_owned());
        return;
    }
    let text = qty_map.read().get(line_id).cloned().unwrap_or_default();
    let Some(qty_milli) = parse_qty_milli(&text) else {
        fail("Enter a quantity above zero, with up to three decimal places.".to_owned());
        return;
    };
    if qty_milli > remaining {
        fail(format!(
            "Only {} {} is unfulfilled on this line.",
            qty_text(remaining),
            unit
        ));
        return;
    }
    let date_text = date_sig.read().trim().to_owned();
    if !completion_date_ok(order_date, &date_text) {
        fail("Use a completion date (YYYY-MM-DD) on or after the order date.".to_owned());
        return;
    }
    let note_text = note_sig.read().trim().to_owned();
    if !(3..=1000).contains(&note_text.chars().count()) {
        fail(
            "Describe the service completed and who confirmed it (3 to 1,000 characters)."
                .to_owned(),
        );
        return;
    }
    let Some(nonce) = mint_nonce() else {
        let mut f = ful_failed;
        f.set(Some(SalesError::Unavailable(SECURE_KEY_TEXT.to_owned())));
        return;
    };
    let mut a = ful_attempt;
    a.set(Some(FulAttempt {
        id: order_id.to_owned(),
        version,
        date: date_text,
        note: note_text,
        lines: vec![(line_id.to_owned(), qty_milli)],
        key: fulfill_key(order_id, version, &nonce),
    }));
    let mut f = ful_failed;
    f.set(None);
    let mut m = notice;
    m.set(None);
}

#[allow(clippy::too_many_arguments)]
fn begin_reservation(
    qty_map: Signal<HashMap<String, String>>,
    res_reason: Signal<String>,
    res_attempt: Signal<Option<ResAttempt>>,
    res_failed: Signal<Option<SalesError>>,
    notice: Signal<Option<String>>,
    order_id: &str,
    version: i64,
    line_id: &str,
    unit: &str,
    remaining: i64,
    action: ReserveAction,
) {
    if res_attempt.read().is_some() {
        return;
    }
    let fail = |message: String| {
        let mut f = res_failed;
        f.set(Some(SalesError::Invalid(message)));
    };
    if version < 1 {
        fail("Reload the record before reserving stock.".to_owned());
        return;
    }
    let text = qty_map.read().get(line_id).cloned().unwrap_or_default();
    let Some(qty_milli) = parse_qty_milli(&text) else {
        fail("Enter a quantity above zero, with up to three decimal places.".to_owned());
        return;
    };
    if action == ReserveAction::Reserve && qty_milli > remaining {
        fail(format!(
            "Only {} {} is unfulfilled on this line.",
            qty_text(remaining),
            unit
        ));
        return;
    }
    let reason_text = res_reason.read().trim().to_owned();
    if !(3..=500).contains(&reason_text.chars().count()) {
        fail("Add a reservation reason of 3 to 500 characters.".to_owned());
        return;
    }
    let expires_at = match action {
        ReserveAction::Reserve => {
            let Some(value) = now_ms().and_then(reserve_expiry) else {
                let mut f = res_failed;
                f.set(Some(SalesError::Unavailable(
                    "Clock is unavailable. Reload the page, then try again.".to_owned(),
                )));
                return;
            };
            Some(value)
        }
        ReserveAction::Release => None,
    };
    let Some(nonce) = mint_nonce() else {
        let mut f = res_failed;
        f.set(Some(SalesError::Unavailable(SECURE_KEY_TEXT.to_owned())));
        return;
    };
    let mut a = res_attempt;
    a.set(Some(ResAttempt {
        id: order_id.to_owned(),
        action,
        version,
        line_id: line_id.to_owned(),
        qty_milli,
        expires_at,
        key: stock_key(order_id, action, version, &nonce),
        reason: reason_text,
    }));
    let mut f = res_failed;
    f.set(None);
    let mut m = notice;
    m.set(None);
}

fn tile<T>(value: View<T>, of: impl Fn(&T) -> (usize, bool)) -> (String, String) {
    match value {
        View::Wait => ("…".to_owned(), "Loading".to_owned()),
        View::Fail(error) => ("!".to_owned(), error_line(error)),
        View::Ready(page) => {
            let (count, more) = of(page);
            let caption = if more { "More available" } else { "All shown" };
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
    if *error == SalesError::Forbidden {
        rsx! {
            div { class: "sal-signin", role: "alert",
                p { class: "sal-signin-title", "No permission" }
                p { class: "sal-muted", "{error_line(error)}" }
                button {
                    class: "sal-btn sal-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else if *error == SalesError::Unauthorized {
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

#[allow(clippy::too_many_arguments)]
fn detail_elements(
    detail: &Detail,
    kind: &str,
    reason: Signal<String>,
    attempt: Signal<Option<Attempt>>,
    notice: Signal<Option<String>>,
    failed: Signal<Option<SalesError>>,
    busy: bool,
    retry_send: Callback<()>,
    res_qty: Signal<HashMap<String, String>>,
    res_reason: Signal<String>,
    res_attempt: Signal<Option<ResAttempt>>,
    res_failed: Signal<Option<SalesError>>,
    res_busy: bool,
    retry_res: Callback<()>,
    ful_qty: Signal<HashMap<String, String>>,
    ful_note: Signal<String>,
    ful_date: Signal<String>,
    ful_attempt: Signal<Option<FulAttempt>>,
    ful_failed: Signal<Option<SalesError>>,
    ful_busy: bool,
    retry_ful: Callback<()>,
    inv_due: Signal<String>,
    inv_attempt: Signal<Option<InvAttempt>>,
    inv_failed: Signal<Option<SalesError>>,
    inv_busy: bool,
    retry_inv: Callback<()>,
    done_ful: Signal<Option<DoneFul>>,
) -> Element {
    let doc = &detail.doc;
    let actions = next_actions(kind, &doc.state);
    let needs_reason = detail.discount_approval_required && actions.contains(&Action::Approve);
    let has_actions = !actions.is_empty();
    let action_ids: Vec<(Action, String)> =
        actions.iter().map(|act| (*act, doc.id.clone())).collect();
    let lines: Vec<Row> = detail
        .lines
        .iter()
        .map(|line| line_row(line, &doc.currency))
        .collect();
    let version = detail.version;
    let subtotal = detail.subtotal_minor;
    let tax = detail.tax_minor;
    let got_notice = notice.read().clone();
    let got_failed = failed.read().clone();
    let reason_text = reason.read().clone();
    let approve_ok = approve_reason_ok(needs_reason, &reason_text);
    let discount_required = detail.discount_approval_required;
    let held = busy && got_failed.as_ref().is_some_and(held_retry);
    let any_busy = busy || res_busy || ful_busy || inv_busy;
    let show_stock =
        kind == "sales" && matches!(doc.state.as_str(), "confirmed" | "partially_fulfilled");
    let qty_values = res_qty.read().clone();
    let res_reason_text = res_reason.read().clone();
    let got_res_failed = res_failed.read().clone();
    let res_held = res_busy && got_res_failed.as_ref().is_some_and(held_retry);
    let order_id = doc.id.clone();
    let stock_rows: Vec<(String, String, String, String, Callback<()>, Callback<()>)> = detail
        .lines
        .iter()
        .filter(|line| line.item_type == "stock")
        .map(|line| {
            let row = line_row(line, &doc.currency);
            let sub = format!(
                "{} · unfulfilled {} {}",
                row.sub,
                qty_text(remaining_milli(line)),
                line.unit
            );
            let qty_value = qty_values.get(&line.id).cloned().unwrap_or_default();
            let left = remaining_milli(line);
            let on_order = order_id.clone();
            let on_line = line.id.clone();
            let on_unit = line.unit.clone();
            let on_reserve = Callback::new(move |_: ()| {
                begin_reservation(
                    res_qty,
                    res_reason,
                    res_attempt,
                    res_failed,
                    notice,
                    &on_order,
                    version,
                    &on_line,
                    &on_unit,
                    left,
                    ReserveAction::Reserve,
                );
            });
            let rel_order = order_id.clone();
            let rel_line = line.id.clone();
            let rel_unit = line.unit.clone();
            let on_release = Callback::new(move |_: ()| {
                begin_reservation(
                    res_qty,
                    res_reason,
                    res_attempt,
                    res_failed,
                    notice,
                    &rel_order,
                    version,
                    &rel_line,
                    &rel_unit,
                    left,
                    ReserveAction::Release,
                );
            });
            (
                line.id.clone(),
                row.title,
                sub,
                qty_value,
                on_reserve,
                on_release,
            )
        })
        .collect();
    let show_service = kind == "sales"
        && matches!(doc.state.as_str(), "confirmed" | "partially_fulfilled")
        && detail.lines.iter().any(|line| line.item_type == "service");
    let ful_qty_values = ful_qty.read().clone();
    let ful_note_text = ful_note.read().clone();
    let ful_date_text = ful_date.read().clone();
    let got_ful_failed = ful_failed.read().clone();
    let ful_held = ful_busy && got_ful_failed.as_ref().is_some_and(held_retry);
    let order_date_text = detail.order_date.clone();
    let service_rows: Vec<(String, String, String, String, Callback<()>)> = detail
        .lines
        .iter()
        .filter(|line| line.item_type == "service" && remaining_milli(line) > 0)
        .map(|line| {
            let row = line_row(line, &doc.currency);
            let sub = format!(
                "{} · unfulfilled {} {}",
                row.sub,
                qty_text(remaining_milli(line)),
                line.unit
            );
            let qty_value = ful_qty_values.get(&line.id).cloned().unwrap_or_default();
            let left = remaining_milli(line);
            let on_order = order_id.clone();
            let on_line = line.id.clone();
            let on_unit = line.unit.clone();
            let on_date = order_date_text.clone();
            let on_complete = Callback::new(move |_: ()| {
                begin_completion(
                    ful_qty,
                    ful_note,
                    ful_date,
                    ful_attempt,
                    ful_failed,
                    notice,
                    &on_order,
                    version,
                    &on_date,
                    &on_line,
                    &on_unit,
                    left,
                );
            });
            (line.id.clone(), row.title, sub, qty_value, on_complete)
        })
        .collect();
    let got_done = done_ful.read().clone();
    let show_invoice =
        kind == "sales" && got_done.as_ref().is_some_and(|done| done.id == doc.id);
    let inv_due_text = inv_due.read().clone();
    let got_inv_failed = inv_failed.read().clone();
    let inv_held = inv_busy && got_inv_failed.as_ref().is_some_and(held_retry);
    let detail_due_text = detail.due_date.clone();
    let inv_date_text = got_done
        .as_ref()
        .map(|done| done.date.clone())
        .unwrap_or_default();
    let on_invoice = got_done.clone().map(|done| {
        Callback::new(move |_: ()| {
            begin_invoice(
                inv_due,
                inv_attempt,
                inv_failed,
                notice,
                &done,
                &detail_due_text,
            );
        })
    });
    rsx! {
        dl { class: "sal-fields",
            div { class: "sal-field", dt { "Number" } dd { "{doc.number}" } }
            div { class: "sal-field", dt { "Counterparty" } dd { "{counterparty_of(detail)}" } }
            div { class: "sal-field", dt { "State" } dd { "{doc.state}" } }
            div { class: "sal-field", dt { "Version" } dd { "{version}" } }
            if !detail.order_date.is_empty() {
                div { class: "sal-field", dt { "Order date" } dd { "{detail.order_date}" } }
            }
            if !detail.due_date.is_empty() {
                div { class: "sal-field", dt { "Due date" } dd { "{detail.due_date}" } }
            }
            if !detail.note.is_empty() {
                div { class: "sal-field", dt { "Note" } dd { "{detail.note}" } }
            }
            div { class: "sal-field", dt { "Subtotal" } dd { "{money(subtotal, &doc.currency)}" } }
            div { class: "sal-field", dt { "Tax" } dd { "{money(tax, &doc.currency)}" } }
            div { class: "sal-field", dt { "Total" } dd { "{money(doc.total_minor, &doc.currency)}" } }
        }
        section { class: "sal-lines", aria_label: "Order lines",
            h3 { class: "sal-h3", "Lines" }
            div { class: "sal-rows",
                for row in lines {
                    div {
                        key: "{row.id}",
                        class: "sal-line",
                        span {
                            span { class: "sal-row-title", "{row.title}" }
                            span { class: "sal-row-sub", "{row.sub}" }
                        }
                        span { class: "sal-row-amount", "{row.amount}" }
                    }
                }
            }
        }
        if has_actions {
            section { class: "sal-actions", aria_label: "Status workflow",
                h3 { class: "sal-h3", "Status workflow" }
                label { class: "sal-label",
                    "Reason (optional)"
                    textarea {
                        class: "sal-input",
                        value: "{reason_text}",
                        rows: "2",
                        placeholder: "Add a reason for this change",
                        aria_label: "Transition reason",
                        oninput: move |e| {
                            let mut r = reason;
                            r.set(e.value());
                        },
                    }
                }
                if needs_reason {
                    p { class: "sal-hint", "Approval requires a discount reason of at least 5 characters." }
                }
                p { class: "sal-hint", "Your permission is checked again when each change is recorded." }
                div { class: "sal-action-row",
                    for (act, aid) in action_ids {
                        button {
                            key: "{act.as_str()}",
                            class: "sal-btn",
                            disabled: any_busy || (act == Action::Approve && !approve_ok),
                            aria_label: "{action_text(kind, act)}",
                            onclick: move |_| {
                                if attempt.read().is_some() {
                                    return;
                                }
                                let text = reason.read().trim().to_owned();
                                if text.chars().count() > 1000 {
                                    let mut f = failed;
                                    f.set(Some(SalesError::Invalid(
                                        "Keep the reason to 1,000 characters or fewer.".to_owned(),
                                    )));
                                    return;
                                }
                                if act == Action::Approve
                                    && !approve_reason_ok(discount_required, &text)
                                {
                                    let mut f = failed;
                                    f.set(Some(SalesError::Invalid(
                                        "Approval requires a discount reason of at least 5 characters.".to_owned(),
                                    )));
                                    return;
                                }
                                let Some(nonce) = mint_nonce() else {
                                    let mut f = failed;
                                    f.set(Some(SalesError::Unavailable(
                                        SECURE_KEY_TEXT.to_owned(),
                                    )));
                                    return;
                                };
                                let mut a = attempt;
                                a.set(Some(Attempt {
                                    id: aid.clone(),
                                    action: act,
                                    version,
                                    reason: if text.is_empty() { None } else { Some(text) },
                                    key: transition_key(&aid, act, version, &nonce),
                                }));
                                let mut m = notice;
                                m.set(None);
                                let mut f = failed;
                                f.set(None);
                            },
                            "{action_text(kind, act)}"
                        }
                    }
                }
                if busy && got_failed.is_none() {
                    p { class: "sal-muted", role: "status", "Working…" }
                }
                if held {
                    p { class: "sal-hint", "{HELD_TEXT}" }
                }
            }
        }
        if show_stock {
            section { class: "sal-actions", aria_label: "Stock reservation",
                h3 { class: "sal-h3", "Stock reservation" }
                p { class: "sal-hint", "Reserve or release uses the current order version (v{version}). Each change increases the version and the record reloads. Reservations are held for 30 days. Your permission is checked again when it is recorded." }
                label { class: "sal-label",
                    "Reservation reason"
                    textarea {
                        class: "sal-input",
                        value: "{res_reason_text}",
                        rows: "2",
                        placeholder: "Add a reason of 3 to 500 characters",
                        aria_label: "Reservation reason",
                        oninput: move |e| {
                            let mut r = res_reason;
                            r.set(e.value());
                        },
                    }
                }
                if stock_rows.is_empty() {
                    p { class: "sal-muted", "Service lines do not reserve inventory." }
                }
                div { class: "sal-rows",
                    for (row_id, title, sub, qty_value, on_reserve, on_release) in stock_rows {
                        div {
                            key: "{row_id}",
                            class: "sal-line",
                            span {
                                span { class: "sal-row-title", "{title}" }
                                span { class: "sal-row-sub", "{sub}" }
                            }
                            div { class: "sal-res-row",
                                label { class: "sal-res-label", r#for: "sal-res-qty-{row_id}", "Quantity" }
                                input {
                                    id: "sal-res-qty-{row_id}",
                                    class: "sal-input sal-res-qty",
                                    value: "{qty_value}",
                                    inputmode: "decimal",
                                    aria_label: "Quantity for {title}",
                                    oninput: move |e| {
                                        let mut m = res_qty;
                                        let mut next = (*m.read()).clone();
                                        next.insert(row_id.clone(), e.value());
                                        m.set(next);
                                    },
                                }
                                button {
                                    class: "sal-btn",
                                    disabled: any_busy,
                                    aria_label: "Reserve stock for {title}",
                                    onclick: move |_| on_reserve.call(()),
                                    "Reserve"
                                }
                                button {
                                    class: "sal-btn sal-btn-ghost",
                                    disabled: any_busy,
                                    aria_label: "Release stock for {title}",
                                    onclick: move |_| on_release.call(()),
                                    "Release"
                                }
                            }
                        }
                    }
                }
                if res_busy && got_res_failed.is_none() {
                    p { class: "sal-muted", role: "status", "Working…" }
                }
                if res_held {
                    p { class: "sal-hint", "{HELD_TEXT}" }
                }
                if let Some(error) = &got_res_failed {
                    { fail_block(error, retry_res) }
                }
            }
        }
        if show_service {
            section { class: "sal-actions", aria_label: "Complete service",
                h3 { class: "sal-h3", "Complete service" }
                p { class: "sal-hint", "Completing a service line uses the current order version (v{version}). Each completion increases the version and the record reloads. Your permission is checked again when it is recorded." }
                label { class: "sal-label",
                    "Completion date"
                    input {
                        class: "sal-input sal-res-qty",
                        value: "{ful_date_text}",
                        r#type: "date",
                        aria_label: "Completion date",
                        oninput: move |e| {
                            let mut d = ful_date;
                            d.set(e.value());
                        },
                    }
                }
                label { class: "sal-label",
                    "Evidence (who confirmed the completed service)"
                    textarea {
                        class: "sal-input",
                        value: "{ful_note_text}",
                        rows: "2",
                        placeholder: "Describe the service completed and who confirmed it",
                        aria_label: "Completion evidence",
                        oninput: move |e| {
                            let mut n = ful_note;
                            n.set(e.value());
                        },
                    }
                }
                if service_rows.is_empty() {
                    p { class: "sal-muted", "All service lines are complete." }
                }
                div { class: "sal-rows",
                    for (row_id, title, sub, qty_value, on_complete) in service_rows {
                        div {
                            key: "{row_id}",
                            class: "sal-line",
                            span {
                                span { class: "sal-row-title", "{title}" }
                                span { class: "sal-row-sub", "{sub}" }
                            }
                            div { class: "sal-res-row",
                                label { class: "sal-res-label", r#for: "sal-ful-qty-{row_id}", "Completed quantity" }
                                input {
                                    id: "sal-ful-qty-{row_id}",
                                    class: "sal-input sal-res-qty",
                                    value: "{qty_value}",
                                    inputmode: "decimal",
                                    aria_label: "Completed quantity for {title}",
                                    oninput: move |e| {
                                        let mut m = ful_qty;
                                        let mut next = (*m.read()).clone();
                                        next.insert(row_id.clone(), e.value());
                                        m.set(next);
                                    },
                                }
                                button {
                                    class: "sal-btn",
                                    disabled: any_busy,
                                    aria_label: "Complete service for {title}",
                                    onclick: move |_| on_complete.call(()),
                                    "Complete service"
                                }
                            }
                        }
                    }
                }
                if ful_busy && got_ful_failed.is_none() {
                    p { class: "sal-muted", role: "status", "Working…" }
                }
                if ful_held {
                    p { class: "sal-hint", "{HELD_TEXT}" }
                }
                if let Some(error) = &got_ful_failed {
                    { fail_block(error, retry_ful) }
                }
            }
        }
        if show_invoice {
            section { class: "sal-actions", aria_label: "Invoice completion",
                h3 { class: "sal-h3", "Invoice this completion" }
                p { class: "sal-hint", "Creates a receivable invoice for the service completion on {inv_date_text}. Leave the due date empty to use the order due date when it falls on or after the invoice date. Your permission is checked again when it is recorded." }
                label { class: "sal-label",
                    "Invoice due date"
                    input {
                        class: "sal-input sal-res-qty",
                        value: "{inv_due_text}",
                        r#type: "date",
                        aria_label: "Invoice due date",
                        oninput: move |e| {
                            let mut d = inv_due;
                            d.set(e.value());
                        },
                    }
                }
                button {
                    class: "sal-btn",
                    disabled: any_busy,
                    aria_label: "Create invoice for this completion",
                    onclick: move |_| {
                        if let Some(cb) = &on_invoice {
                            cb.call(());
                        }
                    },
                    "Create invoice"
                }
                if inv_busy && got_inv_failed.is_none() {
                    p { class: "sal-muted", role: "status", "Working…" }
                }
                if inv_held {
                    p { class: "sal-hint", "{HELD_TEXT}" }
                }
                if let Some(error) = &got_inv_failed {
                    { fail_block(error, retry_inv) }
                }
            }
        }
        if let Some(text) = &got_notice {
            p { class: "sal-notice", role: "status", "{text}" }
        }
        if let Some(error) = &got_failed {
            { fail_block(error, retry_send) }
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
    let search_draft = use_signal(String::new);
    let status_draft = use_signal(String::new);
    let applied_q = use_signal(String::new);
    let applied_status = use_signal(String::new);
    let filter_failed = use_signal(|| None::<SalesError>);
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        let q = applied_q.read().clone();
        let st = applied_status.read().clone();
        async move {
            let status = if st.is_empty() {
                None
            } else {
                Some(st.as_str())
            };
            if kind == "quote" {
                p.list_quotes_filtered(None, &q, status).await
            } else {
                p.list_orders_filtered(None, &q, status).await
            }
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let extra = use_signal(Vec::<Doc>::new);
    let tail = use_signal(|| None::<String>);
    let more_for = use_signal(|| None::<String>);
    let more_failed = use_signal(|| None::<SalesError>);
    let fourth = port.clone();
    let more = use_resource(move || {
        let p = fourth.clone();
        let q = applied_q.read().clone();
        let st = applied_status.read().clone();
        async move {
            let cur = more_for.read().clone();
            match cur {
                Some(c) => {
                    let status = if st.is_empty() {
                        None
                    } else {
                        Some(st.as_str())
                    };
                    Some((
                        c.clone(),
                        if kind == "quote" {
                            p.list_quotes_filtered(Some(&c), &q, status).await
                        } else {
                            p.list_orders_filtered(Some(&c), &q, status).await
                        },
                    ))
                }
                None => None,
            }
        }
    });
    use_effect(move || {
        let page = match view((*list.read()).as_ref()) {
            View::Ready(page) => page.clone(),
            _ => return,
        };
        let mut e = extra;
        e.set(Vec::new());
        let mut t = tail;
        t.set(page.next_cursor.clone().filter(|cursor| !cursor.is_empty()));
        let mut f = more_failed;
        f.set(None);
        let mut m = more_for;
        m.set(None);
    });
    use_effect(move || {
        let current = more_for.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*more.read()).clone();
        let Some(Some((came_cursor, result))) = outcome else {
            return;
        };
        if came_cursor != current {
            return;
        }
        let mut m = more_for;
        m.set(None);
        match result {
            Ok(page) => {
                let first_docs = match view((*list.read()).as_ref()) {
                    View::Ready(first) => first.items.clone(),
                    _ => Vec::new(),
                };
                let mut seen = first_docs;
                seen.extend(extra.read().iter().cloned());
                let fresh = merge_page(&seen, &page);
                let tail_cursor = next_tail(&current, &page);
                let mut merged_extra = extra.read().clone();
                merged_extra.extend(fresh);
                let mut e = extra;
                e.set(merged_extra);
                let mut t = tail;
                t.set(tail_cursor);
                let mut f = more_failed;
                f.set(None);
            }
            Err(error) => {
                let mut f = more_failed;
                f.set(Some(error));
            }
        }
    });
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) if kind == "quote" => p.get_quote_detail(&id).await,
                Some(id) => p.get_order_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    let attempt = use_signal(|| None::<Attempt>);
    let reason = use_signal(String::new);
    let notice = use_signal(|| None::<String>);
    let failed = use_signal(|| None::<SalesError>);
    let res_qty = use_signal(HashMap::<String, String>::new);
    let res_reason = use_signal(String::new);
    let res_attempt = use_signal(|| None::<ResAttempt>);
    let res_failed = use_signal(|| None::<SalesError>);
    let ful_qty = use_signal(HashMap::<String, String>::new);
    let ful_note = use_signal(String::new);
    let ful_date = use_signal(|| now_ms().and_then(today_text).unwrap_or_default());
    let ful_attempt = use_signal(|| None::<FulAttempt>);
    let ful_failed = use_signal(|| None::<SalesError>);
    let inv_due = use_signal(String::new);
    let inv_attempt = use_signal(|| None::<InvAttempt>);
    let inv_failed = use_signal(|| None::<SalesError>);
    let done_ful = use_signal(|| None::<DoneFul>);
    let pick_seen = use_signal(|| None::<String>);
    use_effect(move || {
        let now = picked.read().clone();
        let seen_now = pick_seen.read().clone();
        if now == seen_now {
            return;
        }
        let mut seen = pick_seen;
        seen.set(now);
        let mut a = attempt;
        a.set(None);
        let mut ra = res_attempt;
        ra.set(None);
        let mut f = failed;
        f.set(None);
        let mut rf = res_failed;
        rf.set(None);
        let mut m = notice;
        m.set(None);
        let mut r = reason;
        r.set(String::new());
        let mut q = res_qty;
        q.set(HashMap::new());
        let mut rr = res_reason;
        rr.set(String::new());
        let mut fa = ful_attempt;
        fa.set(None);
        let mut ff2 = ful_failed;
        ff2.set(None);
        let mut fq = ful_qty;
        fq.set(HashMap::new());
        let mut fnote = ful_note;
        fnote.set(String::new());
        let mut ia = inv_attempt;
        ia.set(None);
        let mut ivf = inv_failed;
        ivf.set(None);
        let mut df = done_ful;
        df.set(None);
        let mut idu = inv_due;
        idu.set(String::new());
    });
    let third = port.clone();
    let trans = use_resource(move || {
        let p = third.clone();
        async move {
            let a = attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.transition(&a.id, a.action, a.version, a.reason.as_deref(), &a.key)
                        .await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*trans.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        if !same_selection(&current.id, &picked.read()) {
            let mut a = attempt;
            a.set(None);
            let mut f = failed;
            f.set(None);
            let mut m = notice;
            m.set(None);
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = attempt;
                a.set(None);
                let mut m = notice;
                m.set(Some(receipt_text(&receipt)));
                let mut r = reason;
                r.set(String::new());
                let mut e = extra;
                e.set(Vec::new());
                let mut t = tail;
                t.set(None);
                let mut mf = more_for;
                mf.set(None);
                let mut ff = more_failed;
                ff.set(None);
                let mut rec = record;
                rec.restart();
                let mut lst = list;
                lst.restart();
            }
            Err(error) => {
                if !held_retry(&error) {
                    let mut a = attempt;
                    a.set(None);
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    let fourth_res = port.clone();
    let restrans = use_resource(move || {
        let p = fourth_res.clone();
        async move {
            let a = res_attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.change_reservation(
                        &a.id,
                        a.action,
                        a.version,
                        &a.line_id,
                        a.qty_milli,
                        a.expires_at,
                        &a.reason,
                        &a.key,
                    )
                    .await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = res_attempt.read().clone() else {
            return;
        };
        let outcome = (*restrans.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        if !same_selection(&current.id, &picked.read()) {
            let mut a = res_attempt;
            a.set(None);
            let mut f = res_failed;
            f.set(None);
            let mut m = notice;
            m.set(None);
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = res_attempt;
                a.set(None);
                let mut f = res_failed;
                f.set(None);
                let mut m = notice;
                m.set(Some(reserve_text(current.action, &receipt)));
                let mut q = res_qty;
                let mut next = (*q.read()).clone();
                next.remove(&current.line_id);
                q.set(next);
                let mut r = res_reason;
                r.set(String::new());
                let mut e = extra;
                e.set(Vec::new());
                let mut t = tail;
                t.set(None);
                let mut mf = more_for;
                mf.set(None);
                let mut ff = more_failed;
                ff.set(None);
                let mut rec = record;
                rec.restart();
                let mut lst = list;
                lst.restart();
            }
            Err(error) => {
                if !held_retry(&error) {
                    let mut a = res_attempt;
                    a.set(None);
                }
                let mut f = res_failed;
                f.set(Some(error));
            }
        }
    });
    let fifth_ful = port.clone();
    let fulrun = use_resource(move || {
        let p = fifth_ful.clone();
        async move {
            let a = ful_attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.complete_service(&a.id, a.version, &a.date, &a.note, &a.lines, &a.key)
                        .await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = ful_attempt.read().clone() else {
            return;
        };
        let outcome = (*fulrun.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        if !same_selection(&current.id, &picked.read()) {
            let mut a = ful_attempt;
            a.set(None);
            let mut f = ful_failed;
            f.set(None);
            let mut m = notice;
            m.set(None);
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = ful_attempt;
                a.set(None);
                let mut f = ful_failed;
                f.set(None);
                let mut m = notice;
                m.set(Some(fulfill_text(&receipt)));
                let mut df = done_ful;
                df.set(Some(DoneFul {
                    id: receipt.id.clone(),
                    fulfillment_id: receipt.fulfillment_id.clone(),
                    date: current.date.clone(),
                }));
                let mut idu = inv_due;
                idu.set(String::new());
                let mut q = ful_qty;
                let mut next = (*q.read()).clone();
                if let Some((done_line, _)) = current.lines.first() {
                    next.remove(done_line);
                }
                q.set(next);
                let mut n = ful_note;
                n.set(String::new());
                let mut e = extra;
                e.set(Vec::new());
                let mut t = tail;
                t.set(None);
                let mut mf = more_for;
                mf.set(None);
                let mut ff = more_failed;
                ff.set(None);
                let mut rec = record;
                rec.restart();
                let mut lst = list;
                lst.restart();
            }
            Err(error) => {
                if !held_retry(&error) {
                    let mut a = ful_attempt;
                    a.set(None);
                }
                let mut f = ful_failed;
                f.set(Some(error));
            }
        }
    });
    let sixth_inv = port.clone();
    let invrun = use_resource(move || {
        let p = sixth_inv.clone();
        async move {
            let a = inv_attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.invoice_fulfillment(
                        &a.fulfillment_id,
                        a.version,
                        &a.date,
                        &a.due_date,
                        &a.key,
                    )
                    .await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = inv_attempt.read().clone() else {
            return;
        };
        let outcome = (*invrun.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        if !same_selection(&current.id, &picked.read()) {
            let mut a = inv_attempt;
            a.set(None);
            let mut f = inv_failed;
            f.set(None);
            let mut m = notice;
            m.set(None);
            return;
        }
        match result {
            Ok(receipt) if receipt.id == current.id => {
                let mut a = inv_attempt;
                a.set(None);
                let mut f = inv_failed;
                f.set(None);
                let mut m = notice;
                m.set(Some(invoice_text(&receipt)));
                let mut df = done_ful;
                let clear_done = df
                    .read()
                    .as_ref()
                    .is_some_and(|done| done.fulfillment_id == current.fulfillment_id);
                if clear_done {
                    df.set(None);
                }
                let mut e = extra;
                e.set(Vec::new());
                let mut t = tail;
                t.set(None);
                let mut mf = more_for;
                mf.set(None);
                let mut ff = more_failed;
                ff.set(None);
                let mut rec = record;
                rec.restart();
                let mut lst = list;
                lst.restart();
            }
            Ok(_) => {
                let mut a = inv_attempt;
                a.set(None);
                let mut f = inv_failed;
                f.set(Some(SalesError::Unavailable(
                    "malformed invoice receipt".to_owned(),
                )));
            }
            Err(error) => {
                if !held_retry(&error) {
                    let mut a = inv_attempt;
                    a.set(None);
                }
                let mut f = inv_failed;
                f.set(Some(error));
            }
        }
    });
    let got = list.read();
    let first_docs = match view((*got).as_ref()) {
        View::Ready(page) => page.items.clone(),
        View::Fail(_) | View::Wait => Vec::new(),
    };
    let paged_docs = extra.read().clone();
    let mut all_docs = first_docs;
    all_docs.extend(paged_docs.iter().cloned());
    let more_cursor = tail.read().clone();
    let merged = DocPage {
        items: all_docs,
        next_cursor: more_cursor.clone(),
    };
    let rows = doc_rows(&merged);
    let list_error = match view((*got).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let busy = (*attempt.read()).is_some();
    let res_busy = (*res_attempt.read()).is_some();
    let ful_busy = (*ful_attempt.read()).is_some();
    let inv_busy = (*inv_attempt.read()).is_some();
    let cmd_busy = busy || res_busy || ful_busy || inv_busy;
    let more_busy = (*more_for.read()).is_some();
    let more_error = more_failed.read().clone();
    let got_record = record.read();
    let apply_filter = Callback::new(move |_: ()| {
        if attempt.read().is_some()
            || res_attempt.read().is_some()
            || ful_attempt.read().is_some()
            || inv_attempt.read().is_some()
        {
            return;
        }
        let q = search_draft.read().trim().to_owned();
        let st = status_draft.read().trim().to_owned();
        if !filter_search_ok(&q) {
            let mut f = filter_failed;
            f.set(Some(SalesError::Invalid(
                "Search must be 200 characters or fewer without control characters.".to_owned(),
            )));
            return;
        }
        if !valid_filter_status(&st) {
            let mut f = filter_failed;
            f.set(Some(SalesError::Invalid(
                "Choose an available sales document status.".to_owned(),
            )));
            return;
        }
        let mut f = filter_failed;
        f.set(None);
        let mut aq = applied_q;
        aq.set(q);
        let mut asig = applied_status;
        asig.set(st);
        let mut pk = picked;
        pk.set(None);
        let mut a = attempt;
        a.set(None);
        let mut ra = res_attempt;
        ra.set(None);
        let mut ff = failed;
        ff.set(None);
        let mut rf = res_failed;
        rf.set(None);
        let mut fa = ful_attempt;
        fa.set(None);
        let mut fvf = ful_failed;
        fvf.set(None);
        let mut ia = inv_attempt;
        ia.set(None);
        let mut ivf = inv_failed;
        ivf.set(None);
        let mut df = done_ful;
        df.set(None);
        let mut m = notice;
        m.set(None);
        let mut e = extra;
        e.set(Vec::new());
        let mut t = tail;
        t.set(None);
        let mut mf = more_for;
        mf.set(None);
        let mut me = more_failed;
        me.set(None);
    });
    let clear_filter = Callback::new(move |_: ()| {
        let mut sd = search_draft;
        sd.set(String::new());
        let mut std = status_draft;
        std.set(String::new());
        apply_filter.call(());
    });
    let retry_list = Callback::new(move |_: ()| {
        let mut e = extra;
        e.set(Vec::new());
        let mut t = tail;
        t.set(None);
        let mut m = more_for;
        m.set(None);
        let mut f = more_failed;
        f.set(None);
        let mut r = list;
        r.restart();
    });
    let retry_more = Callback::new(move |_: ()| {
        if let Some(cursor) = tail.read().clone() {
            let mut f = more_failed;
            f.set(None);
            let mut m = more_for;
            m.set(Some(cursor));
        }
    });
    let show_more = !waiting && list_error.is_none() && more_cursor.is_some();
    let show_end = !waiting
        && list_error.is_none()
        && !paged_docs.is_empty()
        && more_cursor.is_none()
        && !more_busy;
    let more_label = format!("Load more {}", title.to_lowercase());
    let search_text = search_draft.read().clone();
    let status_value = status_draft.read().clone();
    let applied_q_text = applied_q.read().clone();
    let applied_status_text = applied_status.read().clone();
    let filter_error = filter_failed.read().clone();
    let filter_active = !applied_q_text.is_empty() || !applied_status_text.is_empty();
    let filter_summary = if applied_q_text.is_empty() {
        format!("Filtered · {}", status_text(&applied_status_text))
    } else {
        format!(
            "Filtered by '{}' · {}",
            applied_q_text,
            status_text(&applied_status_text)
        )
    };
    let retry_record = Callback::new(move |_: ()| {
        let mut f = failed;
        f.set(None);
        let mut r = record;
        r.restart();
    });
    let retry_send = Callback::new(move |_: ()| {
        let mut f = failed;
        f.set(None);
        if attempt.read().is_some() {
            let mut t = trans;
            t.restart();
        } else {
            let mut r = record;
            r.restart();
        }
    });
    let retry_res = Callback::new(move |_: ()| {
        let mut f = res_failed;
        f.set(None);
        if res_attempt.read().is_some() {
            let mut t = restrans;
            t.restart();
        } else {
            let mut r = record;
            r.restart();
        }
    });
    let retry_ful = Callback::new(move |_: ()| {
        let mut f = ful_failed;
        f.set(None);
        if ful_attempt.read().is_some() {
            let mut t = fulrun;
            t.restart();
        } else {
            let mut r = record;
            r.restart();
        }
    });
    let retry_inv = Callback::new(move |_: ()| {
        let mut f = inv_failed;
        f.set(None);
        if inv_attempt.read().is_some() {
            let mut t = invrun;
            t.restart();
        } else {
            let mut r = record;
            r.restart();
        }
    });
    let empty = format!("No {} yet", title.to_lowercase());
    let empty_title = if filter_active {
        "No matching records".to_owned()
    } else {
        empty.clone()
    };
    let empty_hint = if filter_active {
        "No records match this search. Clear the filter to see all records."
    } else {
        "New records will appear here as soon as they arrive."
    };
    let missing = format!("{singular} not found");
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head(title, &holding_slug)}
            section { class: "sal-card", aria_label: "{title}",
                h2 { class: "sal-h2", "{title}" }
                div { class: "sal-filter",
                    label { class: "sal-label", r#for: "sal-search-{kind}",
                        "Search"
                        input {
                            id: "sal-search-{kind}",
                            class: "sal-input",
                            value: "{search_text}",
                            placeholder: "Number, counterparty or status",
                            aria_label: "Search {title}",
                            oninput: move |e| {
                                let mut s = search_draft;
                                s.set(e.value());
                            },
                        }
                    }
                    label { class: "sal-label", r#for: "sal-status-{kind}",
                        "Status"
                        select {
                            id: "sal-status-{kind}",
                            class: "sal-input",
                            value: "{status_value}",
                            aria_label: "Status filter for {title}",
                            onchange: move |e| {
                                let mut s = status_draft;
                                s.set(e.value());
                            },
                            option { value: "", "All statuses" }
                            for st in FILTER_STATUSES {
                                option { key: "{st}", value: "{st}", "{status_text(st)}" }
                            }
                        }
                    }
                    div { class: "sal-filter-row",
                        button {
                            class: "sal-btn",
                            disabled: cmd_busy,
                            aria_label: "Apply search and status filter",
                            onclick: move |_| apply_filter.call(()),
                            "Apply filter"
                        }
                        if filter_active {
                            button {
                                class: "sal-btn sal-btn-ghost",
                                disabled: cmd_busy,
                                aria_label: "Clear search and status filter",
                                onclick: move |_| clear_filter.call(()),
                                "Clear filter"
                            }
                        }
                    }
                    if filter_active {
                        p { class: "sal-hint", role: "status", "{filter_summary}" }
                    }
                    if let Some(error) = &filter_error {
                        p { class: "sal-error", role: "alert", "{error_line(error)}" }
                    }
                }
                if waiting {
                    p { class: "sal-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "sal-empty",
                        p { class: "sal-empty-title", "{empty_title}" }
                        p { class: "sal-muted", "{empty_hint}" }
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
                if let Some(error) = &more_error {
                    {fail_block(error, retry_more)}
                }
                if show_more {
                    div { class: "sal-more",
                        button {
                            class: "sal-btn sal-btn-ghost",
                            disabled: more_busy,
                            aria_label: "{more_label}",
                            onclick: move |_| {
                                if let Some(cursor) = more_cursor.clone() {
                                    let mut f = more_failed;
                                    f.set(None);
                                    let mut m = more_for;
                                    m.set(Some(cursor));
                                }
                            },
                            "Load more"
                        }
                    }
                }
                if more_busy {
                    p { class: "sal-muted", role: "status", "Loading more…" }
                }
                if show_end {
                    p { class: "sal-muted", "End of list." }
                }
            }
            if let Some(id) = &want {
                section { class: "sal-card", aria_label: "{singular} record",
                    h2 { class: "sal-h2", "{singular} {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "sal-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => detail_elements(
                            detail,
                            kind,
                            reason,
                            attempt,
                            notice,
                            failed,
                            busy,
                            retry_send,
                            res_qty,
                            res_reason,
                            res_attempt,
                            res_failed,
                            res_busy,
                            retry_res,
                            ful_qty,
                            ful_note,
                            ful_date,
                            ful_attempt,
                            ful_failed,
                            ful_busy,
                            retry_ful,
                            inv_due,
                            inv_attempt,
                            inv_failed,
                            inv_busy,
                            retry_inv,
                            done_ful,
                        ),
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
            if kind == "quote" {
                p.get_quote_detail(&want).await
            } else {
                p.get_order_detail(&want).await
            }
        }
    });
    let attempt = use_signal(|| None::<Attempt>);
    let reason = use_signal(String::new);
    let notice = use_signal(|| None::<String>);
    let failed = use_signal(|| None::<SalesError>);
    let res_qty = use_signal(HashMap::<String, String>::new);
    let res_reason = use_signal(String::new);
    let res_attempt = use_signal(|| None::<ResAttempt>);
    let res_failed = use_signal(|| None::<SalesError>);
    let ful_qty = use_signal(HashMap::<String, String>::new);
    let ful_note = use_signal(String::new);
    let ful_date = use_signal(|| now_ms().and_then(today_text).unwrap_or_default());
    let ful_attempt = use_signal(|| None::<FulAttempt>);
    let ful_failed = use_signal(|| None::<SalesError>);
    let inv_due = use_signal(String::new);
    let inv_attempt = use_signal(|| None::<InvAttempt>);
    let inv_failed = use_signal(|| None::<SalesError>);
    let done_ful = use_signal(|| None::<DoneFul>);
    let second = port.clone();
    let trans = use_resource(move || {
        let p = second.clone();
        async move {
            let a = attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.transition(&a.id, a.action, a.version, a.reason.as_deref(), &a.key)
                        .await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*trans.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = attempt;
                a.set(None);
                let mut m = notice;
                m.set(Some(receipt_text(&receipt)));
                let mut r = reason;
                r.set(String::new());
                let mut rec = record;
                rec.restart();
            }
            Err(error) => {
                if !held_retry(&error) {
                    let mut a = attempt;
                    a.set(None);
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    let third_res = port.clone();
    let restrans = use_resource(move || {
        let p = third_res.clone();
        async move {
            let a = res_attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.change_reservation(
                        &a.id,
                        a.action,
                        a.version,
                        &a.line_id,
                        a.qty_milli,
                        a.expires_at,
                        &a.reason,
                        &a.key,
                    )
                    .await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = res_attempt.read().clone() else {
            return;
        };
        let outcome = (*restrans.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = res_attempt;
                a.set(None);
                let mut f = res_failed;
                f.set(None);
                let mut m = notice;
                m.set(Some(reserve_text(current.action, &receipt)));
                let mut q = res_qty;
                let mut next = (*q.read()).clone();
                next.remove(&current.line_id);
                q.set(next);
                let mut r = res_reason;
                r.set(String::new());
                let mut rec = record;
                rec.restart();
            }
            Err(error) => {
                if !held_retry(&error) {
                    let mut a = res_attempt;
                    a.set(None);
                }
                let mut f = res_failed;
                f.set(Some(error));
            }
        }
    });
    let fourth_ful = port.clone();
    let fulrun = use_resource(move || {
        let p = fourth_ful.clone();
        async move {
            let a = ful_attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.complete_service(&a.id, a.version, &a.date, &a.note, &a.lines, &a.key)
                        .await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = ful_attempt.read().clone() else {
            return;
        };
        let outcome = (*fulrun.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = ful_attempt;
                a.set(None);
                let mut f = ful_failed;
                f.set(None);
                let mut m = notice;
                m.set(Some(fulfill_text(&receipt)));
                let mut df = done_ful;
                df.set(Some(DoneFul {
                    id: receipt.id.clone(),
                    fulfillment_id: receipt.fulfillment_id.clone(),
                    date: current.date.clone(),
                }));
                let mut idu = inv_due;
                idu.set(String::new());
                let mut q = ful_qty;
                let mut next = (*q.read()).clone();
                if let Some((done_line, _)) = current.lines.first() {
                    next.remove(done_line);
                }
                q.set(next);
                let mut n = ful_note;
                n.set(String::new());
                let mut rec = record;
                rec.restart();
            }
            Err(error) => {
                if !held_retry(&error) {
                    let mut a = ful_attempt;
                    a.set(None);
                }
                let mut f = ful_failed;
                f.set(Some(error));
            }
        }
    });
    let fifth_inv = port.clone();
    let invrun = use_resource(move || {
        let p = fifth_inv.clone();
        async move {
            let a = inv_attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.invoice_fulfillment(
                        &a.fulfillment_id,
                        a.version,
                        &a.date,
                        &a.due_date,
                        &a.key,
                    )
                    .await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = inv_attempt.read().clone() else {
            return;
        };
        let outcome = (*invrun.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        match result {
            Ok(receipt) if receipt.id == current.id => {
                let mut a = inv_attempt;
                a.set(None);
                let mut f = inv_failed;
                f.set(None);
                let mut m = notice;
                m.set(Some(invoice_text(&receipt)));
                let mut df = done_ful;
                let clear_done = df
                    .read()
                    .as_ref()
                    .is_some_and(|done| done.fulfillment_id == current.fulfillment_id);
                if clear_done {
                    df.set(None);
                }
                let mut rec = record;
                rec.restart();
            }
            Ok(_) => {
                let mut a = inv_attempt;
                a.set(None);
                let mut f = inv_failed;
                f.set(Some(SalesError::Unavailable(
                    "malformed invoice receipt".to_owned(),
                )));
            }
            Err(error) => {
                if !held_retry(&error) {
                    let mut a = inv_attempt;
                    a.set(None);
                }
                let mut f = inv_failed;
                f.set(Some(error));
            }
        }
    });
    let busy = (*attempt.read()).is_some();
    let res_busy = (*res_attempt.read()).is_some();
    let ful_busy = (*ful_attempt.read()).is_some();
    let inv_busy = (*inv_attempt.read()).is_some();
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut f = failed;
        f.set(None);
        let mut r = record;
        r.restart();
    });
    let retry_send = Callback::new(move |_: ()| {
        let mut f = failed;
        f.set(None);
        if attempt.read().is_some() {
            let mut t = trans;
            t.restart();
        } else {
            let mut r = record;
            r.restart();
        }
    });
    let retry_res = Callback::new(move |_: ()| {
        let mut f = res_failed;
        f.set(None);
        if res_attempt.read().is_some() {
            let mut t = restrans;
            t.restart();
        } else {
            let mut r = record;
            r.restart();
        }
    });
    let retry_ful = Callback::new(move |_: ()| {
        let mut f = ful_failed;
        f.set(None);
        if ful_attempt.read().is_some() {
            let mut t = fulrun;
            t.restart();
        } else {
            let mut r = record;
            r.restart();
        }
    });
    let retry_inv = Callback::new(move |_: ()| {
        let mut f = inv_failed;
        f.set(None);
        if inv_attempt.read().is_some() {
            let mut t = invrun;
            t.restart();
        } else {
            let mut r = record;
            r.restart();
        }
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
                    View::Ready(Some(detail)) => detail_elements(
                        detail,
                        kind,
                        reason,
                        attempt,
                        notice,
                        failed,
                        busy,
                        retry_send,
                        res_qty,
                        res_reason,
                        res_attempt,
                        res_failed,
                        res_busy,
                        retry_res,
                        ful_qty,
                        ful_note,
                        ful_date,
                        ful_attempt,
                        ful_failed,
                        ful_busy,
                        retry_ful,
                        inv_due,
                        inv_attempt,
                        inv_failed,
                        inv_busy,
                        retry_inv,
                        done_ful,
                    ),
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
    record_screen(
        port,
        holding_slug,
        id,
        "sales",
        "Sales order",
        "Sales order",
    )
}
