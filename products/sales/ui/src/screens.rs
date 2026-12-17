use std::collections::HashMap;
use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Action, Detail, Doc, DocPage, FuAct, FuChange, FuCreate, FuDetail, FuEvent, FuItem,
    FuReceipt, FuView, FulfillReceipt, InvoiceReceipt, Line, PriceAct, PriceInput, PriceItem,
    PriceItemIn, PriceList, PriceReceipt, PriceWorkspace, Receipt, ReserveAction,
    ReserveReceipt, SalesError, SalesPort, SvcInput, SvcProduct, SvcReceipt, SvcView,
    valid_date,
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

pub const PRICE_STATUSES: [&str; 4] = ["draft", "active", "superseded", "cancelled"];

pub fn price_status_ok(status: &str) -> bool {
    status.is_empty() || PRICE_STATUSES.iter().any(|held| *held == status)
}

pub fn price_status_text(status: &str) -> String {
    match status {
        "" => "All statuses".to_owned(),
        "draft" => "Draft".to_owned(),
        "active" => "Active".to_owned(),
        "superseded" => "Superseded".to_owned(),
        "cancelled" => "Cancelled".to_owned(),
        other => other.to_owned(),
    }
}

pub fn bps_text(bps: i64) -> String {
    let sign = if bps < 0 { "-" } else { "" };
    let abs = bps.unsigned_abs();
    format!("{sign}{}.{:02}%", abs / 100, abs % 100)
}

pub fn price_text(minor: i64) -> String {
    let sign = if minor < 0 { "-" } else { "" };
    let abs = minor.unsigned_abs();
    format!("{sign}{}.{:02}", abs / 100, abs % 100)
}

pub fn parse_price_minor(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > 32 {
        return None;
    }
    let (whole, frac) = match text.split_once('.') {
        Some((whole, frac)) => (whole, Some(frac)),
        None => (text, None),
    };
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || text.split('.').count() > 2
    {
        return None;
    }
    if let Some(part) = frac {
        if part.is_empty() || part.chars().count() > 2 || !part.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
    }
    let whole: i64 = whole.parse().ok()?;
    let cents: i64 = match frac {
        None => 0,
        Some(part) if part.chars().count() == 1 => {
            let digit: i64 = part.parse().ok()?;
            digit * 10
        }
        Some(part) => part.parse().ok()?,
    };
    whole.checked_mul(100)?.checked_add(cents)
}

pub fn parse_bps(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let value: i64 = text.parse().ok()?;
    if (0..=10_000).contains(&value) {
        Some(value)
    } else {
        None
    }
}

fn reason_note_ok(value: &str) -> bool {
    !value
        .chars()
        .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
}

pub fn price_reason_ok(reason: &str) -> bool {
    (5..=1000).contains(&reason.trim().chars().count()) && reason_note_ok(reason.trim())
}

pub fn price_customer_text(list: &PriceList) -> String {
    if let Some(name) = list.customer_name.as_deref().filter(|value| !value.trim().is_empty()) {
        return name.to_owned();
    }
    if let Some(id) = list.customer_id.as_deref().filter(|value| !value.trim().is_empty()) {
        return id.to_owned();
    }
    "All customers".to_owned()
}

pub fn price_row(list: &PriceList) -> Row {
    Row {
        id: list.id.clone(),
        title: list.name.clone(),
        sub: join_bits(&[
            &list.status,
            &price_customer_text(list),
            &format!("{} to {}", list.valid_from, list.valid_until),
        ]),
        amount: format!("{} · max {}", list.currency, bps_text(list.max_bps)),
    }
}

pub fn price_rows(lists: &[PriceList]) -> Vec<Row> {
    lists.iter().map(price_row).collect()
}

pub fn price_filter(lists: &[PriceList], search: &str, status: &str) -> Vec<PriceList> {
    let needle = search.trim().to_lowercase();
    lists
        .iter()
        .filter(|list| {
            (status.is_empty() || list.status == status)
                && (needle.is_empty()
                    || list.name.to_lowercase().contains(&needle)
                    || price_customer_text(list).to_lowercase().contains(&needle))
        })
        .cloned()
        .collect()
}

pub fn price_items_of(ws: &PriceWorkspace, id: &str) -> Vec<PriceItem> {
    let mut items: Vec<PriceItem> = ws
        .items
        .iter()
        .filter(|item| item.price_list_id == id)
        .cloned()
        .collect();
    items.sort_by(|left, right| left.ordinal.cmp(&right.ordinal).then(left.id.cmp(&right.id)));
    items
}

pub fn price_item_row(item: &PriceItem, currency: &str) -> Row {
    let title = if !item.product_name.trim().is_empty() {
        item.product_name.clone()
    } else if !item.sku.trim().is_empty() {
        item.sku.clone()
    } else {
        item.product_id.clone()
    };
    let head = join_bits(&[&item.sku, &item.product_id]);
    let sub = if head.is_empty() {
        format!("tax {} bps", item.tax_bps)
    } else {
        format!("{head} · tax {} bps", item.tax_bps)
    };
    Row {
        id: item.id.clone(),
        title,
        sub,
        amount: money(item.price_minor, currency),
    }
}

pub fn price_actions(status: &str) -> Vec<PriceAct> {
    match status {
        "draft" => vec![PriceAct::Activate, PriceAct::Cancel],
        _ => Vec::new(),
    }
}

pub fn price_act_text(act: PriceAct) -> &'static str {
    match act {
        PriceAct::Activate => "Activate price list",
        PriceAct::Cancel => "Cancel price list",
    }
}

fn price_bounded_key(prefix: &str, id: &str, tail: String) -> String {
    let clean = clean_key_id(id);
    let room = 100usize.saturating_sub(prefix.len() + tail.len() + 1);
    let head: String = clean.chars().take(room.max(1)).collect();
    format!("{prefix}{head}-{tail}")
}

pub fn price_key(id: &str, act: &str, version: i64, nonce: &str) -> String {
    price_bounded_key(
        "sales-price-",
        id,
        format!("{act}-v{version}-{nonce}"),
    )
}

pub fn price_create_key(nonce: &str) -> String {
    format!("sales-price-new-{nonce}")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftItem {
    pub key: String,
    pub product: String,
    pub price: String,
    pub tax: String,
}

pub fn draft_items_of(items: &[PriceItem]) -> Vec<DraftItem> {
    items
        .iter()
        .map(|item| DraftItem {
            key: format!("item-{}", item.id),
            product: item.product_id.clone(),
            price: price_text(item.price_minor),
            tax: item.tax_bps.to_string(),
        })
        .collect()
}

pub fn price_form_input(
    name: &str,
    currency: &str,
    customer: &str,
    valid_from: &str,
    valid_until: &str,
    bps: &str,
    items: &[DraftItem],
) -> Result<PriceInput, String> {
    let name = name.trim();
    if !(3..=160).contains(&name.chars().count()) || name.chars().any(char::is_control) {
        return Err("Use a price-list name of 3 to 160 characters.".to_owned());
    }
    let currency = currency.trim().to_ascii_uppercase();
    if currency.chars().count() != 3 || !currency.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return Err("Use a three-letter currency.".to_owned());
    }
    let customer = customer.trim();
    let customer_id = if customer.is_empty() {
        None
    } else if customer.chars().count() > 200
        || customer.chars().any(|character| character.is_control() || character.is_whitespace())
    {
        return Err("Choose an active customer in this currency.".to_owned());
    } else {
        Some(customer.to_owned())
    };
    let from = valid_from.trim();
    let until = valid_until.trim();
    if !valid_date(from) || !valid_date(until) {
        return Err("Use valid-from and valid-until dates (YYYY-MM-DD).".to_owned());
    }
    if until < from {
        return Err("The end date must be on or after the start date.".to_owned());
    }
    let Some(max_bps) = parse_bps(bps) else {
        return Err("Use a discount limit from 0 to 10000 basis points.".to_owned());
    };
    if items.is_empty() || items.len() > 500 {
        return Err("Add 1 to 500 products to this price list.".to_owned());
    }
    let mut seen: Vec<String> = Vec::with_capacity(items.len());
    let mut built = Vec::with_capacity(items.len());
    for item in items {
        let product = item.product.trim();
        if product.is_empty()
            || product.chars().count() > 200
            || product.chars().any(|character| character.is_control() || character.is_whitespace())
        {
            return Err("Every price-list product must be active.".to_owned());
        }
        if seen.iter().any(|held| held == product) {
            return Err("Each product may appear once.".to_owned());
        }
        seen.push(product.to_owned());
        let Some(price_minor) = parse_price_minor(&item.price) else {
            return Err("Enter each price with up to two decimals.".to_owned());
        };
        let Some(tax_bps) = parse_bps(&item.tax) else {
            return Err("Use a tax rate from 0 to 10000 basis points.".to_owned());
        };
        built.push(PriceItemIn {
            product_id: product.to_owned(),
            price_minor,
            tax_bps,
        });
    }
    Ok(PriceInput {
        name: name.to_owned(),
        currency,
        customer_id,
        valid_from: from.to_owned(),
        valid_until: until.to_owned(),
        max_bps,
        items: built,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CreateAttempt {
    input: PriceInput,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct UpdateAttempt {
    id: String,
    version: i64,
    input: PriceInput,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DecideAttempt {
    id: String,
    version: i64,
    act: PriceAct,
    reason: String,
    key: String,
}

fn price_receipt_text(receipt: &PriceReceipt) -> String {
    format!(
        "Done — now {} (version {}).",
        receipt.status, receipt.version
    )
}

#[allow(clippy::too_many_arguments)]
fn begin_create(
    name_sig: Signal<String>,
    curr_sig: Signal<String>,
    cust_sig: Signal<String>,
    from_sig: Signal<String>,
    until_sig: Signal<String>,
    bps_sig: Signal<String>,
    items_sig: Signal<Vec<DraftItem>>,
    attempt_sig: Signal<Option<CreateAttempt>>,
    failed_sig: Signal<Option<SalesError>>,
    notice_sig: Signal<Option<String>>,
) {
    if attempt_sig.read().is_some() {
        return;
    }
    let fail = |message: String| {
        let mut f = failed_sig;
        f.set(Some(SalesError::Invalid(message)));
    };
    let input = match price_form_input(
        &name_sig.read(),
        &curr_sig.read(),
        &cust_sig.read(),
        &from_sig.read(),
        &until_sig.read(),
        &bps_sig.read(),
        &items_sig.read(),
    ) {
        Ok(held) => held,
        Err(message) => {
            fail(message);
            return;
        }
    };
    let Some(nonce) = mint_nonce() else {
        let mut f = failed_sig;
        f.set(Some(SalesError::Unavailable(SECURE_KEY_TEXT.to_owned())));
        return;
    };
    let mut a = attempt_sig;
    a.set(Some(CreateAttempt {
        input,
        key: price_create_key(&nonce),
    }));
    let mut f = failed_sig;
    f.set(None);
    let mut m = notice_sig;
    m.set(None);
}

#[allow(clippy::too_many_arguments)]
fn begin_update(
    name_sig: Signal<String>,
    cust_sig: Signal<String>,
    from_sig: Signal<String>,
    until_sig: Signal<String>,
    bps_sig: Signal<String>,
    items_sig: Signal<Vec<DraftItem>>,
    attempt_sig: Signal<Option<UpdateAttempt>>,
    failed_sig: Signal<Option<SalesError>>,
    notice_sig: Signal<Option<String>>,
    id: &str,
    version: i64,
    currency: &str,
) {
    if attempt_sig.read().is_some() {
        return;
    }
    let fail = |message: String| {
        let mut f = failed_sig;
        f.set(Some(SalesError::Invalid(message)));
    };
    if version < 1 {
        fail("Reload the record before saving this draft.".to_owned());
        return;
    }
    let input = match price_form_input(
        &name_sig.read(),
        currency,
        &cust_sig.read(),
        &from_sig.read(),
        &until_sig.read(),
        &bps_sig.read(),
        &items_sig.read(),
    ) {
        Ok(held) => held,
        Err(message) => {
            fail(message);
            return;
        }
    };
    let Some(nonce) = mint_nonce() else {
        let mut f = failed_sig;
        f.set(Some(SalesError::Unavailable(SECURE_KEY_TEXT.to_owned())));
        return;
    };
    let mut a = attempt_sig;
    a.set(Some(UpdateAttempt {
        id: id.to_owned(),
        version,
        input,
        key: price_key(id, "edit", version, &nonce),
    }));
    let mut f = failed_sig;
    f.set(None);
    let mut m = notice_sig;
    m.set(None);
}

#[allow(clippy::too_many_arguments)]
fn begin_decide(
    reason_sig: Signal<String>,
    attempt_sig: Signal<Option<DecideAttempt>>,
    failed_sig: Signal<Option<SalesError>>,
    notice_sig: Signal<Option<String>>,
    id: &str,
    version: i64,
    act: PriceAct,
) {
    if attempt_sig.read().is_some() {
        return;
    }
    let fail = |message: String| {
        let mut f = failed_sig;
        f.set(Some(SalesError::Invalid(message)));
    };
    if version < 1 {
        fail("Reload the record before deciding this draft.".to_owned());
        return;
    }
    let reason = reason_sig.read().trim().to_owned();
    if !price_reason_ok(&reason) {
        fail("Add a decision reason of 5 to 1,000 characters.".to_owned());
        return;
    }
    let Some(nonce) = mint_nonce() else {
        let mut f = failed_sig;
        f.set(Some(SalesError::Unavailable(SECURE_KEY_TEXT.to_owned())));
        return;
    };
    let mut a = attempt_sig;
    a.set(Some(DecideAttempt {
        id: id.to_owned(),
        version,
        act,
        reason,
        key: price_key(id, act.as_str(), version, &nonce),
    }));
    let mut f = failed_sig;
    f.set(None);
    let mut m = notice_sig;
    m.set(None);
}

fn draft_editor(
    items_sig: Signal<Vec<DraftItem>>,
    next_sig: Signal<i64>,
    busy: bool,
    label: &str,
) -> Element {
    let rows = items_sig.read().clone();
    let row_count = rows.len();
    let add = Callback::new(move |_: ()| {
        let mut n = next_sig;
        let value = *n.read() + 1;
        n.set(value);
        let mut m = items_sig;
        let mut next = (*m.read()).clone();
        next.push(DraftItem {
            key: format!("row-{value}"),
            product: String::new(),
            price: "0.00".to_owned(),
            tax: "0".to_owned(),
        });
        m.set(next);
    });
    let edited: Vec<(
        String,
        String,
        String,
        String,
        Callback<String>,
        Callback<String>,
        Callback<String>,
        Callback<()>,
    )> = rows
        .iter()
        .map(|row| {
            let pkey = row.key.clone();
            let on_product = Callback::new(move |value: String| {
                let mut m = items_sig;
                let mut next = (*m.read()).clone();
                if let Some(held) = next.iter_mut().find(|held| held.key == pkey) {
                    held.product = value;
                }
                m.set(next);
            });
            let ikey = row.key.clone();
            let on_price = Callback::new(move |value: String| {
                let mut m = items_sig;
                let mut next = (*m.read()).clone();
                if let Some(held) = next.iter_mut().find(|held| held.key == ikey) {
                    held.price = value;
                }
                m.set(next);
            });
            let tkey = row.key.clone();
            let on_tax = Callback::new(move |value: String| {
                let mut m = items_sig;
                let mut next = (*m.read()).clone();
                if let Some(held) = next.iter_mut().find(|held| held.key == tkey) {
                    held.tax = value;
                }
                m.set(next);
            });
            let rkey = row.key.clone();
            let on_remove = Callback::new(move |_: ()| {
                let mut m = items_sig;
                let mut next = (*m.read()).clone();
                next.retain(|held| held.key != rkey);
                m.set(next);
            });
            (
                row.key.clone(),
                row.product.clone(),
                row.price.clone(),
                row.tax.clone(),
                on_product,
                on_price,
                on_tax,
                on_remove,
            )
        })
        .collect();
    rsx! {
        div { class: "sal-rows",
            for (row_key, product, price, tax, on_product, on_price, on_tax, on_remove) in edited {
                div {
                    key: "{row_key}",
                    class: "sal-line",
                    div { class: "sal-res-row",
                        label { class: "sal-res-label", r#for: "sal-pr-{label}-{row_key}", "Product" }
                        input {
                            id: "sal-pr-{label}-{row_key}",
                            class: "sal-input",
                            value: "{product}",
                            placeholder: "Active product ID",
                            aria_label: "Product ID in {label}",
                            oninput: move |e| on_product.call(e.value()),
                        }
                        label { class: "sal-res-label", r#for: "sal-pri-{label}-{row_key}", "Price" }
                        input {
                            id: "sal-pri-{label}-{row_key}",
                            class: "sal-input sal-res-qty",
                            value: "{price}",
                            inputmode: "decimal",
                            aria_label: "Price in {label}",
                            oninput: move |e| on_price.call(e.value()),
                        }
                        label { class: "sal-res-label", r#for: "sal-ptax-{label}-{row_key}", "Tax bps" }
                        input {
                            id: "sal-ptax-{label}-{row_key}",
                            class: "sal-input sal-res-qty",
                            value: "{tax}",
                            inputmode: "numeric",
                            aria_label: "Tax basis points in {label}",
                            oninput: move |e| on_tax.call(e.value()),
                        }
                        button {
                            class: "sal-btn sal-btn-ghost",
                            disabled: busy || row_count <= 1,
                            aria_label: "Remove product in {label}",
                            onclick: move |_| on_remove.call(()),
                            "Remove"
                        }
                    }
                }
            }
        }
        div { class: "sal-action-row",
            button {
                class: "sal-btn sal-btn-ghost",
                disabled: busy,
                aria_label: "Add a product in {label}",
                onclick: move |_| add.call(()),
                "Add product"
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn price_detail(
    list: &PriceList,
    items: &[PriceItem],
    e_name: Signal<String>,
    e_cust: Signal<String>,
    e_from: Signal<String>,
    e_until: Signal<String>,
    e_bps: Signal<String>,
    e_items: Signal<Vec<DraftItem>>,
    e_next: Signal<i64>,
    upd_attempt: Signal<Option<UpdateAttempt>>,
    upd_failed: Signal<Option<SalesError>>,
    upd_busy: bool,
    retry_upd: Callback<()>,
    d_reason: Signal<String>,
    dec_attempt: Signal<Option<DecideAttempt>>,
    dec_failed: Signal<Option<SalesError>>,
    dec_busy: bool,
    retry_dec: Callback<()>,
    notice: Signal<Option<String>>,
    any_busy: bool,
) -> Element {
    let draft = list.status == "draft";
    let actions = price_actions(&list.status);
    let version = list.version;
    let id = list.id.clone();
    let currency = list.currency.clone();
    let name_text = e_name.read().clone();
    let cust_text = e_cust.read().clone();
    let from_text = e_from.read().clone();
    let until_text = e_until.read().clone();
    let bps_value = e_bps.read().clone();
    let reason_text = d_reason.read().clone();
    let got_notice = notice.read().clone();
    let got_upd_failed = upd_failed.read().clone();
    let got_dec_failed = dec_failed.read().clone();
    let upd_held = upd_busy && got_upd_failed.as_ref().is_some_and(held_retry);
    let dec_held = dec_busy && got_dec_failed.as_ref().is_some_and(held_retry);
    let item_rows: Vec<Row> = items
        .iter()
        .map(|item| price_item_row(item, &currency))
        .collect();
    let save_id = id.clone();
    let save_currency = currency.clone();
    let on_save = Callback::new(move |_: ()| {
        begin_update(
            e_name,
            e_cust,
            e_from,
            e_until,
            e_bps,
            e_items,
            upd_attempt,
            upd_failed,
            notice,
            &save_id,
            version,
            &save_currency,
        );
    });
    let dec_callbacks: Vec<(PriceAct, Callback<()>)> = actions
        .iter()
        .map(|act| {
            let held = *act;
            let did = id.clone();
            (
                held,
                Callback::new(move |_: ()| {
                    begin_decide(d_reason, dec_attempt, dec_failed, notice, &did, version, held);
                }),
            )
        })
        .collect();
    rsx! {
        dl { class: "sal-fields",
            div { class: "sal-field", dt { "Name" } dd { "{list.name}" } }
            div { class: "sal-field", dt { "Status" } dd { "{list.status}" } }
            div { class: "sal-field", dt { "Version" } dd { "{version}" } }
            div { class: "sal-field", dt { "Currency" } dd { "{currency}" } }
            div { class: "sal-field", dt { "Customer" } dd { "{price_customer_text(list)}" } }
            div { class: "sal-field", dt { "Valid from" } dd { "{list.valid_from}" } }
            div { class: "sal-field", dt { "Valid until" } dd { "{list.valid_until}" } }
            div { class: "sal-field", dt { "Discount limit" } dd { "{bps_text(list.max_bps)} ({list.max_bps} bps)" } }
            div { class: "sal-field", dt { "Created by" } dd { "{list.created_by}" } }
            if let Some(held) = &list.approved_by {
                div { class: "sal-field", dt { "Approved by" } dd { "{held}" } }
            }
            if let Some(held) = &list.approval_reason {
                div { class: "sal-field", dt { "Approval reason" } dd { "{held}" } }
            }
            if let Some(held) = list.activated_at {
                div { class: "sal-field", dt { "Activated at" } dd { "{held}" } }
            }
        }
        section { class: "sal-lines", aria_label: "Price-list items",
            h3 { class: "sal-h3", "Items" }
            if item_rows.is_empty() {
                p { class: "sal-muted", "No items." }
            }
            div { class: "sal-rows",
                for row in item_rows {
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
        if draft {
            section { class: "sal-actions", aria_label: "Edit draft price list",
                h3 { class: "sal-h3", "Edit draft price list" }
                p { class: "sal-hint", "Saving uses the current version (v{version}). If someone changed this draft after you opened it, ERPX keeps their work and asks you to reload. Your permission is checked again when it is recorded." }
                label { class: "sal-label",
                    "Name"
                    input {
                        class: "sal-input",
                        value: "{name_text}",
                        aria_label: "Price-list name",
                        oninput: move |e| {
                            let mut s = e_name;
                            s.set(e.value());
                        },
                    }
                }
                label { class: "sal-label",
                    "Customer ID (empty for all customers)"
                    input {
                        class: "sal-input",
                        value: "{cust_text}",
                        aria_label: "Price-list customer ID",
                        oninput: move |e| {
                            let mut s = e_cust;
                            s.set(e.value());
                        },
                    }
                }
                label { class: "sal-label",
                    "Valid from"
                    input {
                        class: "sal-input sal-res-qty",
                        value: "{from_text}",
                        r#type: "date",
                        aria_label: "Price-list valid from",
                        oninput: move |e| {
                            let mut s = e_from;
                            s.set(e.value());
                        },
                    }
                }
                label { class: "sal-label",
                    "Valid until"
                    input {
                        class: "sal-input sal-res-qty",
                        value: "{until_text}",
                        r#type: "date",
                        aria_label: "Price-list valid until",
                        oninput: move |e| {
                            let mut s = e_until;
                            s.set(e.value());
                        },
                    }
                }
                label { class: "sal-label",
                    "Discount limit (basis points, 0 to 10000)"
                    input {
                        class: "sal-input sal-res-qty",
                        value: "{bps_value}",
                        inputmode: "numeric",
                        aria_label: "Price-list discount limit in basis points",
                        oninput: move |e| {
                            let mut s = e_bps;
                            s.set(e.value());
                        },
                    }
                }
                p { class: "sal-hint", "Currency {currency} is set by the Company and cannot change here." }
                {draft_editor(e_items, e_next, any_busy, "draft editor")}
                div { class: "sal-action-row",
                    button {
                        class: "sal-btn",
                        disabled: any_busy,
                        aria_label: "Save draft price list",
                        onclick: move |_| on_save.call(()),
                        "Save draft"
                    }
                }
                if upd_busy && got_upd_failed.is_none() {
                    p { class: "sal-muted", role: "status", "Working…" }
                }
                if upd_held {
                    p { class: "sal-hint", "{HELD_TEXT}" }
                }
                if let Some(error) = &got_upd_failed {
                    { fail_block(error, retry_upd) }
                }
            }
            section { class: "sal-actions", aria_label: "Price-list decision",
                h3 { class: "sal-h3", "Activate or cancel" }
                p { class: "sal-hint", "Activation needs a Company sales manager other than the preparer. Your permission is checked again when the decision is recorded." }
                label { class: "sal-label",
                    "Reason (5 to 1,000 characters)"
                    textarea {
                        class: "sal-input",
                        value: "{reason_text}",
                        rows: "2",
                        placeholder: "Add a reason for this decision",
                        aria_label: "Price-list decision reason",
                        oninput: move |e| {
                            let mut s = d_reason;
                            s.set(e.value());
                        },
                    }
                }
                div { class: "sal-action-row",
                    for (act, cb) in dec_callbacks {
                        button {
                            key: "{act.as_str()}",
                            class: "sal-btn",
                            disabled: any_busy || !price_reason_ok(&reason_text),
                            aria_label: "{price_act_text(act)}",
                            onclick: move |_| cb.call(()),
                            "{price_act_text(act)}"
                        }
                    }
                }
                if dec_busy && got_dec_failed.is_none() {
                    p { class: "sal-muted", role: "status", "Working…" }
                }
                if dec_held {
                    p { class: "sal-hint", "{HELD_TEXT}" }
                }
                if let Some(error) = &got_dec_failed {
                    { fail_block(error, retry_dec) }
                }
            }
        }
        if let Some(text) = &got_notice {
            p { class: "sal-notice", role: "status", "{text}" }
        }
    }
}

#[allow(non_snake_case)]
pub fn PricingList(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    let search = use_signal(String::new);
    let status = use_signal(String::new);
    let picked = use_signal(|| None::<String>);
    let notice = use_signal(|| None::<String>);
    let first = port.clone();
    let workspace = use_resource(move || {
        let p = first.clone();
        async move { p.pricing_workspace().await }
    });
    let c_name = use_signal(String::new);
    let c_curr = use_signal(String::new);
    let c_cust = use_signal(String::new);
    let c_from = use_signal(|| now_ms().and_then(today_text).unwrap_or_default());
    let c_until = use_signal(|| now_ms().and_then(today_text).unwrap_or_default());
    let c_bps = use_signal(|| "0".to_owned());
    let c_items = use_signal(|| {
        vec![DraftItem {
            key: "row-0".to_owned(),
            product: String::new(),
            price: "0.00".to_owned(),
            tax: "0".to_owned(),
        }]
    });
    let c_next = use_signal(|| 0i64);
    let c_attempt = use_signal(|| None::<CreateAttempt>);
    let c_failed = use_signal(|| None::<SalesError>);
    let second = port.clone();
    let createrun = use_resource(move || {
        let p = second.clone();
        async move {
            let a = c_attempt.read().clone();
            match a {
                Some(a) => Some((a.key.clone(), p.create_price_list(&a.input, &a.key).await)),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = c_attempt.read().clone() else {
            return;
        };
        let outcome = (*createrun.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = c_attempt;
                a.set(None);
                let mut f = c_failed;
                f.set(None);
                let mut m = notice;
                m.set(Some(price_receipt_text(&receipt)));
                let mut pk = picked;
                pk.set(Some(receipt.id.clone()));
                let mut nm = c_name;
                nm.set(String::new());
                let mut cu = c_curr;
                cu.set(String::new());
                let mut ct = c_cust;
                ct.set(String::new());
                let today = now_ms().and_then(today_text).unwrap_or_default();
                let mut cf = c_from;
                cf.set(today.clone());
                let mut cu2 = c_until;
                cu2.set(today);
                let mut bp = c_bps;
                bp.set("0".to_owned());
                let mut it = c_items;
                it.set(vec![DraftItem {
                    key: "row-0".to_owned(),
                    product: String::new(),
                    price: "0.00".to_owned(),
                    tax: "0".to_owned(),
                }]);
                let mut nx = c_next;
                nx.set(0);
                let mut w = workspace;
                w.restart();
            }
            Err(error) => {
                if !held_retry(&error) {
                    let mut a = c_attempt;
                    a.set(None);
                }
                let mut f = c_failed;
                f.set(Some(error));
            }
        }
    });
    let e_name = use_signal(String::new);
    let e_cust = use_signal(String::new);
    let e_from = use_signal(String::new);
    let e_until = use_signal(String::new);
    let e_bps = use_signal(String::new);
    let e_items = use_signal(Vec::<DraftItem>::new);
    let e_next = use_signal(|| 0i64);
    let upd_attempt = use_signal(|| None::<UpdateAttempt>);
    let upd_failed = use_signal(|| None::<SalesError>);
    let d_reason = use_signal(String::new);
    let dec_attempt = use_signal(|| None::<DecideAttempt>);
    let dec_failed = use_signal(|| None::<SalesError>);
    let seen_detail = use_signal(|| None::<(String, i64)>);
    use_effect(move || {
        let want = picked.read().clone();
        let outcome = (*workspace.read()).clone();
        let Some(Ok(ws)) = outcome else {
            return;
        };
        let Some(want_id) = want else {
            if seen_detail.read().is_some() {
                let mut seen = seen_detail;
                seen.set(None);
                let mut ua = upd_attempt;
                ua.set(None);
                let mut da = dec_attempt;
                da.set(None);
                let mut uf = upd_failed;
                uf.set(None);
                let mut df = dec_failed;
                df.set(None);
            }
            return;
        };
        let Some(list) = ws.lists.iter().find(|held| held.id == want_id).cloned() else {
            return;
        };
        let key = (list.id.clone(), list.version);
        if seen_detail.read().as_ref() == Some(&key) {
            return;
        }
        let mut seen = seen_detail;
        seen.set(Some(key));
        let items = price_items_of(&ws, &list.id);
        let count = i64::try_from(items.len()).unwrap_or(0);
        let mut nm = e_name;
        nm.set(list.name.clone());
        let mut ct = e_cust;
        ct.set(list.customer_id.clone().unwrap_or_default());
        let mut vf = e_from;
        vf.set(list.valid_from.clone());
        let mut vu = e_until;
        vu.set(list.valid_until.clone());
        let mut bp = e_bps;
        bp.set(list.max_bps.to_string());
        let mut it = e_items;
        it.set(draft_items_of(&items));
        let mut nx = e_next;
        nx.set(count);
        let mut ua = upd_attempt;
        ua.set(None);
        let mut da = dec_attempt;
        da.set(None);
        let mut uf = upd_failed;
        uf.set(None);
        let mut df = dec_failed;
        df.set(None);
        let mut rs = d_reason;
        rs.set(String::new());
    });
    let third = port.clone();
    let updrun = use_resource(move || {
        let p = third.clone();
        async move {
            let a = upd_attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.update_price_list(&a.id, &a.input, a.version, &a.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = upd_attempt.read().clone() else {
            return;
        };
        let outcome = (*updrun.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = upd_attempt;
                a.set(None);
                let mut f = upd_failed;
                f.set(None);
                let mut m = notice;
                m.set(Some(price_receipt_text(&receipt)));
                let mut sd = seen_detail;
                sd.set(None);
                let mut w = workspace;
                w.restart();
            }
            Err(error) => {
                if !held_retry(&error) {
                    let mut a = upd_attempt;
                    a.set(None);
                }
                let mut f = upd_failed;
                f.set(Some(error));
            }
        }
    });
    let fourth = port.clone();
    let decrun = use_resource(move || {
        let p = fourth.clone();
        async move {
            let a = dec_attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.decide_price_list(&a.id, a.act, a.version, &a.reason, &a.key)
                        .await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = dec_attempt.read().clone() else {
            return;
        };
        let outcome = (*decrun.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = dec_attempt;
                a.set(None);
                let mut f = dec_failed;
                f.set(None);
                let mut m = notice;
                m.set(Some(price_receipt_text(&receipt)));
                let mut rs = d_reason;
                rs.set(String::new());
                let mut sd = seen_detail;
                sd.set(None);
                let mut w = workspace;
                w.restart();
            }
            Err(error) => {
                if !held_retry(&error) {
                    let mut a = dec_attempt;
                    a.set(None);
                }
                let mut f = dec_failed;
                f.set(Some(error));
            }
        }
    });
    let c_busy = c_attempt.read().is_some();
    let upd_busy = upd_attempt.read().is_some();
    let dec_busy = dec_attempt.read().is_some();
    let any_busy = c_busy || upd_busy || dec_busy;
    let retry_ws = Callback::new(move |_: ()| {
        let mut w = workspace;
        w.restart();
    });
    let retry_create = Callback::new(move |_: ()| {
        let mut f = c_failed;
        f.set(None);
        if c_attempt.read().is_some() {
            let mut r = createrun;
            r.restart();
        } else {
            let mut w = workspace;
            w.restart();
        }
    });
    let retry_upd = Callback::new(move |_: ()| {
        let mut f = upd_failed;
        f.set(None);
        if upd_attempt.read().is_some() {
            let mut r = updrun;
            r.restart();
        } else {
            let mut w = workspace;
            w.restart();
        }
    });
    let retry_dec = Callback::new(move |_: ()| {
        let mut f = dec_failed;
        f.set(None);
        if dec_attempt.read().is_some() {
            let mut r = decrun;
            r.restart();
        } else {
            let mut w = workspace;
            w.restart();
        }
    });
    let on_create = Callback::new(move |_: ()| {
        begin_create(
            c_name, c_curr, c_cust, c_from, c_until, c_bps, c_items, c_attempt, c_failed,
            notice,
        );
    });
    let clear_filter = Callback::new(move |_: ()| {
        let mut s = search;
        s.set(String::new());
        let mut t = status;
        t.set(String::new());
    });
    let got = workspace.read();
    let ready_ws = match &*got {
        Some(Ok(ws)) => Some(ws.clone()),
        _ => None,
    };
    let waiting = got.is_none();
    let ws_error = match &*got {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let search_text = search.read().clone();
    let status_text_value = status.read().clone();
    let filtered: Vec<PriceList> = ready_ws
        .as_ref()
        .map(|ws| price_filter(&ws.lists, &search_text, &status_text_value))
        .unwrap_or_default();
    let rows = price_rows(&filtered);
    let want = picked.read().clone();
    let picked_detail: Option<(PriceList, Vec<PriceItem>)> = ready_ws.as_ref().and_then(|ws| {
        let id = want.as_deref()?;
        let list = ws.lists.iter().find(|held| held.id == id)?.clone();
        Some((list.clone(), price_items_of(ws, &list.id)))
    });
    let picked_missing =
        ready_ws.is_some() && want.is_some() && picked_detail.is_none();
    let filter_active = !search_text.trim().is_empty() || !status_text_value.is_empty();
    let got_c_failed = c_failed.read().clone();
    let c_held = c_busy && got_c_failed.as_ref().is_some_and(held_retry);
    let top_notice = if want.is_none() {
        notice.read().clone()
    } else {
        None
    };
    let c_name_text = c_name.read().clone();
    let c_curr_text = c_curr.read().clone();
    let c_cust_text = c_cust.read().clone();
    let c_from_text = c_from.read().clone();
    let c_until_text = c_until.read().clone();
    let c_bps_text = c_bps.read().clone();
    let missing = "Price list not found".to_owned();
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head("Pricing", &holding_slug)}
            section { class: "sal-card", aria_label: "Price lists",
                h2 { class: "sal-h2", "Price lists" }
                div { class: "sal-filter",
                    label { class: "sal-label", r#for: "sal-price-search",
                        "Search"
                        input {
                            id: "sal-price-search",
                            class: "sal-input",
                            value: "{search_text}",
                            placeholder: "Name or customer",
                            aria_label: "Search price lists",
                            oninput: move |e| {
                                let mut s = search;
                                s.set(e.value());
                            },
                        }
                    }
                    label { class: "sal-label", r#for: "sal-price-status",
                        "Status"
                        select {
                            id: "sal-price-status",
                            class: "sal-input",
                            value: "{status_text_value}",
                            aria_label: "Status filter for price lists",
                            onchange: move |e| {
                                let mut s = status;
                                s.set(e.value());
                            },
                            option { value: "", "All statuses" }
                            for st in PRICE_STATUSES {
                                option { key: "{st}", value: "{st}", "{price_status_text(st)}" }
                            }
                        }
                    }
                    if filter_active {
                        div { class: "sal-filter-row",
                            button {
                                class: "sal-btn sal-btn-ghost",
                                disabled: any_busy,
                                aria_label: "Clear price-list filter",
                                onclick: move |_| clear_filter.call(()),
                                "Clear filter"
                            }
                        }
                    }
                }
                if waiting {
                    p { class: "sal-muted", "Loading…" }
                }
                if let Some(error) = &ws_error {
                    { fail_block(error, retry_ws) }
                }
                if !waiting && ws_error.is_none() && rows.is_empty() {
                    div { class: "sal-empty",
                        p { class: "sal-empty-title", if ready_ws.as_ref().is_some_and(|ws| ws.lists.is_empty()) { "No price lists yet" } else { "No matching records" } }
                        p { class: "sal-muted", if filter_active { "No records match this search. Clear the filter to see all records." } else { "New records will appear here as soon as they arrive." } }
                    }
                }
                div { class: "sal-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "sal-row sal-row-active" } else { "sal-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| {
                                let mut pk = picked;
                                pk.set(Some(row.id.clone()));
                            },
                            span {
                                span { class: "sal-row-title", "{row.title}" }
                                span { class: "sal-row-sub", "{row.sub}" }
                            }
                            span { class: "sal-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some((list, items)) = &picked_detail {
                section { class: "sal-card", aria_label: "Price list record",
                    h2 { class: "sal-h2", "Price list {list.id}" }
                    {price_detail(
                        list,
                        items,
                        e_name,
                        e_cust,
                        e_from,
                        e_until,
                        e_bps,
                        e_items,
                        e_next,
                        upd_attempt,
                        upd_failed,
                        upd_busy,
                        retry_upd,
                        d_reason,
                        dec_attempt,
                        dec_failed,
                        dec_busy,
                        retry_dec,
                        notice,
                        any_busy,
                    )}
                }
            }
            if picked_missing {
                section { class: "sal-card", aria_label: "Price list record",
                    {not_found(&missing)}
                }
            }
            section { class: "sal-card", aria_label: "New price list",
                h2 { class: "sal-h2", "New price list" }
                p { class: "sal-hint", "Price lists are Company-scoped. Use a Company sales assignment with pricing permission. Your permission is checked again when it is recorded." }
                if let Some(text) = &top_notice {
                    p { class: "sal-notice", role: "status", "{text}" }
                }
                label { class: "sal-label",
                    "Name"
                    input {
                        class: "sal-input",
                        value: "{c_name_text}",
                        aria_label: "New price-list name",
                        oninput: move |e| {
                            let mut s = c_name;
                            s.set(e.value());
                        },
                    }
                }
                label { class: "sal-label",
                    "Currency"
                    input {
                        class: "sal-input sal-res-qty",
                        value: "{c_curr_text}",
                        placeholder: "Company currency, for example THB",
                        aria_label: "New price-list currency",
                        oninput: move |e| {
                            let mut s = c_curr;
                            s.set(e.value());
                        },
                    }
                }
                label { class: "sal-label",
                    "Customer ID (empty for all customers)"
                    input {
                        class: "sal-input",
                        value: "{c_cust_text}",
                        aria_label: "New price-list customer ID",
                        oninput: move |e| {
                            let mut s = c_cust;
                            s.set(e.value());
                        },
                    }
                }
                label { class: "sal-label",
                    "Valid from"
                    input {
                        class: "sal-input sal-res-qty",
                        value: "{c_from_text}",
                        r#type: "date",
                        aria_label: "New price-list valid from",
                        oninput: move |e| {
                            let mut s = c_from;
                            s.set(e.value());
                        },
                    }
                }
                label { class: "sal-label",
                    "Valid until"
                    input {
                        class: "sal-input sal-res-qty",
                        value: "{c_until_text}",
                        r#type: "date",
                        aria_label: "New price-list valid until",
                        oninput: move |e| {
                            let mut s = c_until;
                            s.set(e.value());
                        },
                    }
                }
                label { class: "sal-label",
                    "Discount limit (basis points, 0 to 10000)"
                    input {
                        class: "sal-input sal-res-qty",
                        value: "{c_bps_text}",
                        inputmode: "numeric",
                        aria_label: "New price-list discount limit in basis points",
                        oninput: move |e| {
                            let mut s = c_bps;
                            s.set(e.value());
                        },
                    }
                }
                {draft_editor(c_items, c_next, any_busy, "new price list")}
                div { class: "sal-action-row",
                    button {
                        class: "sal-btn",
                        disabled: any_busy,
                        aria_label: "Create price list",
                        onclick: move |_| on_create.call(()),
                        "Create draft"
                    }
                }
                if c_busy && got_c_failed.is_none() {
                    p { class: "sal-muted", role: "status", "Working…" }
                }
                if c_held {
                    p { class: "sal-hint", "{HELD_TEXT}" }
                }
                if let Some(error) = &got_c_failed {
                    { fail_block(error, retry_create) }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PricingRecord(port: Arc<dyn SalesPort>, holding_slug: String, id: String) -> Element {
    let want = id.clone();
    let first = port.clone();
    let workspace = use_resource(move || {
        let p = first.clone();
        async move { p.pricing_workspace().await }
    });
    let notice = use_signal(|| None::<String>);
    let e_name = use_signal(String::new);
    let e_cust = use_signal(String::new);
    let e_from = use_signal(String::new);
    let e_until = use_signal(String::new);
    let e_bps = use_signal(String::new);
    let e_items = use_signal(Vec::<DraftItem>::new);
    let e_next = use_signal(|| 0i64);
    let upd_attempt = use_signal(|| None::<UpdateAttempt>);
    let upd_failed = use_signal(|| None::<SalesError>);
    let d_reason = use_signal(String::new);
    let dec_attempt = use_signal(|| None::<DecideAttempt>);
    let dec_failed = use_signal(|| None::<SalesError>);
    let seen_detail = use_signal(|| None::<(String, i64)>);
    use_effect(move || {
        let outcome = (*workspace.read()).clone();
        let Some(Ok(ws)) = outcome else {
            return;
        };
        let Some(list) = ws.lists.iter().find(|held| held.id == want).cloned() else {
            return;
        };
        let key = (list.id.clone(), list.version);
        if seen_detail.read().as_ref() == Some(&key) {
            return;
        }
        let mut seen = seen_detail;
        seen.set(Some(key));
        let items = price_items_of(&ws, &list.id);
        let count = i64::try_from(items.len()).unwrap_or(0);
        let mut nm = e_name;
        nm.set(list.name.clone());
        let mut ct = e_cust;
        ct.set(list.customer_id.clone().unwrap_or_default());
        let mut vf = e_from;
        vf.set(list.valid_from.clone());
        let mut vu = e_until;
        vu.set(list.valid_until.clone());
        let mut bp = e_bps;
        bp.set(list.max_bps.to_string());
        let mut it = e_items;
        it.set(draft_items_of(&items));
        let mut nx = e_next;
        nx.set(count);
        let mut ua = upd_attempt;
        ua.set(None);
        let mut da = dec_attempt;
        da.set(None);
        let mut uf = upd_failed;
        uf.set(None);
        let mut df = dec_failed;
        df.set(None);
        let mut rs = d_reason;
        rs.set(String::new());
    });
    let second = port.clone();
    let updrun = use_resource(move || {
        let p = second.clone();
        async move {
            let a = upd_attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.update_price_list(&a.id, &a.input, a.version, &a.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = upd_attempt.read().clone() else {
            return;
        };
        let outcome = (*updrun.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = upd_attempt;
                a.set(None);
                let mut f = upd_failed;
                f.set(None);
                let mut m = notice;
                m.set(Some(price_receipt_text(&receipt)));
                let mut sd = seen_detail;
                sd.set(None);
                let mut w = workspace;
                w.restart();
            }
            Err(error) => {
                if !held_retry(&error) {
                    let mut a = upd_attempt;
                    a.set(None);
                }
                let mut f = upd_failed;
                f.set(Some(error));
            }
        }
    });
    let third = port.clone();
    let decrun = use_resource(move || {
        let p = third.clone();
        async move {
            let a = dec_attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.decide_price_list(&a.id, a.act, a.version, &a.reason, &a.key)
                        .await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = dec_attempt.read().clone() else {
            return;
        };
        let outcome = (*decrun.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = dec_attempt;
                a.set(None);
                let mut f = dec_failed;
                f.set(None);
                let mut m = notice;
                m.set(Some(price_receipt_text(&receipt)));
                let mut rs = d_reason;
                rs.set(String::new());
                let mut sd = seen_detail;
                sd.set(None);
                let mut w = workspace;
                w.restart();
            }
            Err(error) => {
                if !held_retry(&error) {
                    let mut a = dec_attempt;
                    a.set(None);
                }
                let mut f = dec_failed;
                f.set(Some(error));
            }
        }
    });
    let upd_busy = upd_attempt.read().is_some();
    let dec_busy = dec_attempt.read().is_some();
    let any_busy = upd_busy || dec_busy;
    let retry_ws = Callback::new(move |_: ()| {
        let mut w = workspace;
        w.restart();
    });
    let retry_upd = Callback::new(move |_: ()| {
        let mut f = upd_failed;
        f.set(None);
        if upd_attempt.read().is_some() {
            let mut r = updrun;
            r.restart();
        } else {
            let mut w = workspace;
            w.restart();
        }
    });
    let retry_dec = Callback::new(move |_: ()| {
        let mut f = dec_failed;
        f.set(None);
        if dec_attempt.read().is_some() {
            let mut r = decrun;
            r.restart();
        } else {
            let mut w = workspace;
            w.restart();
        }
    });
    let got = workspace.read();
    let detail_found: Option<(PriceList, Vec<PriceItem>)> = match &*got {
        Some(Ok(ws)) => ws.lists.iter().find(|held| held.id == id).map(|list| {
            (list.clone(), price_items_of(ws, &list.id))
        }),
        _ => None,
    };
    let missing = "Price list not found".to_owned();
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head("Price list", &holding_slug)}
            section { class: "sal-card", aria_label: "Price list record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "sal-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_ws),
                    View::Ready(_) => {
                        if let Some((list, items)) = &detail_found {
                            price_detail(
                                list,
                                items,
                                e_name,
                                e_cust,
                                e_from,
                                e_until,
                                e_bps,
                                e_items,
                                e_next,
                                upd_attempt,
                                upd_failed,
                                upd_busy,
                                retry_upd,
                                d_reason,
                                dec_attempt,
                                dec_failed,
                                dec_busy,
                                retry_dec,
                                notice,
                        any_busy,
                            )
                        } else {
                            not_found(&missing)
                        }
                    }
                }
            }
        }
    }
}

pub fn svc_status_text(status: &str) -> String {
    match status {
        "active" => "Active".to_owned(),
        "archived" => "Archived".to_owned(),
        other => other.to_owned(),
    }
}

pub fn svc_row(product: &SvcProduct, currency: &str) -> Row {
    Row {
        id: product.id.clone(),
        title: product.name.clone(),
        sub: join_bits(&[
            &product.sku,
            &product.unit,
            &svc_status_text(&product.status),
        ]),
        amount: money(product.price_minor, currency),
    }
}

pub fn svc_rows(view: &SvcView) -> Vec<Row> {
    let currency = view.currency.as_deref().unwrap_or("");
    view.products
        .iter()
        .map(|product| svc_row(product, currency))
        .collect()
}

pub fn svc_can_create(view: &SvcView) -> bool {
    view.available && view.can_create
}

pub fn svc_notice(view: &SvcView) -> Option<String> {
    match view.unavailable_reason.as_deref() {
        Some("authority-required") => {
            Some("Use a current authorized Sales work role.".to_owned())
        }
        Some("purchase-required") => {
            Some("Current Sales purchase history access is required.".to_owned())
        }
        Some("sales-posting-required") => Some(
            "Prepare and independently review Sales posting before adding services.".to_owned(),
        ),
        _ => None,
    }
}

pub fn parse_tax_percent(text: &str) -> Option<i64> {
    let value = parse_price_minor(text)?;
    if value <= 10_000 {
        Some(value)
    } else {
        None
    }
}

pub fn svc_form_input(
    sku: &str,
    name: &str,
    unit: &str,
    price: &str,
    tax_percent: &str,
) -> Result<SvcInput, String> {
    let sku = sku.trim();
    if !(2..=40).contains(&sku.chars().count()) || sku.chars().any(char::is_control) {
        return Err("Use a service code of 2 to 40 characters.".to_owned());
    }
    let name = name.trim();
    if !(2..=160).contains(&name.chars().count()) || name.chars().any(char::is_control) {
        return Err("Use a service name of 2 to 160 characters.".to_owned());
    }
    let unit = unit.trim();
    let unit = if unit.is_empty() { "each" } else { unit };
    if !(1..=30).contains(&unit.chars().count()) || unit.chars().any(char::is_control) {
        return Err("Use a unit of 1 to 30 characters.".to_owned());
    }
    let Some(price_minor) = parse_price_minor(price) else {
        return Err("Enter a unit price with up to two decimals.".to_owned());
    };
    let Some(tax_bps) = parse_tax_percent(tax_percent) else {
        return Err("Use a tax percentage with up to two decimals, at most 100%.".to_owned());
    };
    Ok(SvcInput {
        sku: sku.to_owned(),
        name: name.to_owned(),
        unit: unit.to_owned(),
        price_minor,
        tax_bps,
    })
}

pub fn svc_create_key(nonce: &str) -> String {
    format!("sales-svc-new-{nonce}")
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SvcAttempt {
    input: SvcInput,
    key: String,
}

fn svc_receipt_text(receipt: &SvcReceipt) -> String {
    format!("Service item saved: {}.", receipt.id)
}

fn begin_svc_create(
    sku_sig: Signal<String>,
    name_sig: Signal<String>,
    unit_sig: Signal<String>,
    price_sig: Signal<String>,
    tax_sig: Signal<String>,
    attempt_sig: Signal<Option<SvcAttempt>>,
    failed_sig: Signal<Option<SalesError>>,
    notice_sig: Signal<Option<String>>,
) {
    if attempt_sig.read().is_some() {
        return;
    }
    let fail = |message: String| {
        let mut f = failed_sig;
        f.set(Some(SalesError::Invalid(message)));
    };
    let input = match svc_form_input(
        &sku_sig.read(),
        &name_sig.read(),
        &unit_sig.read(),
        &price_sig.read(),
        &tax_sig.read(),
    ) {
        Ok(held) => held,
        Err(message) => {
            fail(message);
            return;
        }
    };
    let Some(nonce) = mint_nonce() else {
        let mut f = failed_sig;
        f.set(Some(SalesError::Unavailable(SECURE_KEY_TEXT.to_owned())));
        return;
    };
    let mut a = attempt_sig;
    a.set(Some(SvcAttempt {
        input,
        key: svc_create_key(&nonce),
    }));
    let mut f = failed_sig;
    f.set(None);
    let mut m = notice_sig;
    m.set(None);
}

#[allow(non_snake_case)]
pub fn ServiceCatalogue(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    let notice = use_signal(|| None::<String>);
    let first = port.clone();
    let view = use_resource(move || {
        let p = first.clone();
        async move { p.service_view().await }
    });
    let s_sku = use_signal(String::new);
    let s_name = use_signal(String::new);
    let s_unit = use_signal(|| "each".to_owned());
    let s_price = use_signal(String::new);
    let s_tax = use_signal(|| "0".to_owned());
    let s_attempt = use_signal(|| None::<SvcAttempt>);
    let s_failed = use_signal(|| None::<SalesError>);
    let second = port.clone();
    let createrun = use_resource(move || {
        let p = second.clone();
        async move {
            let a = s_attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.create_service_product(&a.input, &a.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = s_attempt.read().clone() else {
            return;
        };
        let outcome = (*createrun.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = s_attempt;
                a.set(None);
                let mut f = s_failed;
                f.set(None);
                let mut m = notice;
                m.set(Some(svc_receipt_text(&receipt)));
                let mut sk = s_sku;
                sk.set(String::new());
                let mut nm = s_name;
                nm.set(String::new());
                let mut un = s_unit;
                un.set("each".to_owned());
                let mut pr = s_price;
                pr.set(String::new());
                let mut tx = s_tax;
                tx.set("0".to_owned());
                let mut v = view;
                v.restart();
            }
            Err(error) => {
                if !held_retry(&error) {
                    let mut a = s_attempt;
                    a.set(None);
                }
                let mut f = s_failed;
                f.set(Some(error));
            }
        }
    });
    let busy = s_attempt.read().is_some();
    let retry_view = Callback::new(move |_: ()| {
        let mut v = view;
        v.restart();
    });
    let retry_create = Callback::new(move |_: ()| {
        let mut f = s_failed;
        f.set(None);
        if s_attempt.read().is_some() {
            let mut r = createrun;
            r.restart();
        } else {
            let mut v = view;
            v.restart();
        }
    });
    let on_create = Callback::new(move |_: ()| {
        begin_svc_create(
            s_sku, s_name, s_unit, s_price, s_tax, s_attempt, s_failed, notice,
        );
    });
    let got = view.read();
    let ready_view = match &*got {
        Some(Ok(held)) => Some(held.clone()),
        _ => None,
    };
    let waiting = got.is_none();
    let view_error = match &*got {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let rows = ready_view.as_ref().map(svc_rows).unwrap_or_default();
    let can_create = ready_view.as_ref().is_some_and(svc_can_create);
    let gate_notice = ready_view.as_ref().and_then(svc_notice);
    let currency_text = ready_view
        .as_ref()
        .and_then(|held| held.currency.clone())
        .unwrap_or_else(|| "Not ready".to_owned());
    let preparer_hint = ready_view.as_ref().is_some_and(|held| {
        held.available && !held.can_create && held.unavailable_reason.is_none()
    });
    let top_notice = notice.read().clone();
    let got_failed = s_failed.read().clone();
    let held = busy && got_failed.as_ref().is_some_and(held_retry);
    let sku_text = s_sku.read().clone();
    let name_text = s_name.read().clone();
    let unit_text = s_unit.read().clone();
    let price_text_value = s_price.read().clone();
    let tax_text = s_tax.read().clone();
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head("Sales service catalogue", &holding_slug)}
            section { class: "sal-card", aria_label: "Sales service catalogue",
                h2 { class: "sal-h2", "Sales service catalogue" }
                if let Some(text) = &top_notice {
                    p { class: "sal-notice", role: "status", "{text}" }
                }
                if waiting {
                    p { class: "sal-muted", "Loading…" }
                }
                if let Some(error) = &view_error {
                    { fail_block(error, retry_view) }
                }
                if let Some(held_view) = &ready_view {
                    if let Some(text) = &gate_notice {
                        p { class: "sal-hint", "{text}" }
                    }
                    if held_view.available {
                        p { class: "sal-muted", "Document currency: {currency_text}" }
                        if rows.is_empty() {
                            div { class: "sal-empty",
                                p { class: "sal-empty-title", "No service items yet" }
                                p { class: "sal-muted", "New records will appear here as soon as they arrive." }
                            }
                        }
                        div { class: "sal-rows",
                            for row in rows {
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
                    if preparer_hint {
                        p { class: "sal-hint", "An authorized product preparer can add services. Contact your Company administrator for a new service item." }
                    }
                }
            }
            if can_create {
                section { class: "sal-card", aria_label: "New service item",
                    h2 { class: "sal-h2", "Add service item" }
                    p { class: "sal-hint", "Your permission is checked again when it is recorded." }
                    label { class: "sal-label",
                        "Service code"
                        input {
                            class: "sal-input",
                            value: "{sku_text}",
                            aria_label: "New service code",
                            oninput: move |e| {
                                let mut s = s_sku;
                                s.set(e.value());
                            },
                        }
                    }
                    label { class: "sal-label",
                        "Service name"
                        input {
                            class: "sal-input",
                            value: "{name_text}",
                            aria_label: "New service name",
                            oninput: move |e| {
                                let mut s = s_name;
                                s.set(e.value());
                            },
                        }
                    }
                    label { class: "sal-label",
                        "Unit"
                        input {
                            class: "sal-input sal-res-qty",
                            value: "{unit_text}",
                            aria_label: "New service unit",
                            oninput: move |e| {
                                let mut s = s_unit;
                                s.set(e.value());
                            },
                        }
                    }
                    label { class: "sal-label",
                        "Unit price"
                        input {
                            class: "sal-input sal-res-qty",
                            value: "{price_text_value}",
                            inputmode: "decimal",
                            aria_label: "New service unit price",
                            oninput: move |e| {
                                let mut s = s_price;
                                s.set(e.value());
                            },
                        }
                    }
                    label { class: "sal-label",
                        "Tax (%)"
                        input {
                            class: "sal-input sal-res-qty",
                            value: "{tax_text}",
                            inputmode: "decimal",
                            aria_label: "New service tax percent",
                            oninput: move |e| {
                                let mut s = s_tax;
                                s.set(e.value());
                            },
                        }
                    }
                    div { class: "sal-action-row",
                        button {
                            class: "sal-btn",
                            disabled: busy,
                            aria_label: "Save service item",
                            onclick: move |_| on_create.call(()),
                            "Save service item"
                        }
                    }
                    if busy && got_failed.is_none() {
                        p { class: "sal-muted", role: "status", "Working…" }
                    }
                    if held {
                        p { class: "sal-hint", "{HELD_TEXT}" }
                    }
                    if let Some(error) = &got_failed {
                        { fail_block(error, retry_create) }
                    }
                }
            }
        }
    }
}

pub fn fu_status_text(status: &str) -> String {
    match status {
        "open" => "Open".to_owned(),
        "completed" => "Completed".to_owned(),
        "cancelled" => "Cancelled".to_owned(),
        other => other.to_owned(),
    }
}

pub fn fu_row(item: &FuItem) -> Row {
    let title = if item.order_number.trim().is_empty() {
        item.customer_name.clone()
    } else {
        item.order_number.clone()
    };
    let owner = if item.owner_name.trim().is_empty() {
        item.owner_id.clone()
    } else {
        item.owner_name.clone()
    };
    Row {
        id: item.id.clone(),
        title,
        sub: join_bits(&[
            &item.customer_name,
            &owner,
            &item.next_action,
            &fu_status_text(&item.status),
        ]),
        amount: format!("Due {}", item.due_date),
    }
}

pub fn fu_rows(items: &[FuItem]) -> Vec<Row> {
    items.iter().map(fu_row).collect()
}

pub fn fu_can_create(view: &FuView) -> bool {
    view.can_create && view.order.is_some()
}

pub fn fu_actions(item: &FuItem, user_id: &str, can_manage: bool) -> Vec<FuAct> {
    if item.status != "open" {
        return Vec::new();
    }
    let mut out = Vec::new();
    if item.owner_id == user_id && item.owner_eligible {
        out.push(FuAct::Complete);
    }
    if can_manage {
        out.push(FuAct::Reassign);
        out.push(FuAct::Cancel);
    }
    out
}

fn fu_id_text(value: &str) -> bool {
    let held = value.trim();
    !held.is_empty()
        && held.chars().count() <= 200
        && !held
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '/' | '\\' | '?' | '#'))
}

pub fn fu_form_input(
    order_id: &str,
    owner_id: &str,
    due_date: &str,
    next_action: &str,
) -> Result<FuCreate, String> {
    if !fu_id_text(order_id) {
        return Err("A linked quotation or order is required.".to_owned());
    }
    if !fu_id_text(owner_id) {
        return Err("Choose an eligible owner.".to_owned());
    }
    let due_date = due_date.trim();
    if !valid_date(due_date) {
        return Err("Use a due date (YYYY-MM-DD).".to_owned());
    }
    let next_action = next_action.trim();
    if !(3..=2000).contains(&next_action.chars().count()) {
        return Err("Describe the next action (3 to 2,000 characters).".to_owned());
    }
    Ok(FuCreate {
        order_id: order_id.trim().to_owned(),
        owner_id: owner_id.trim().to_owned(),
        due_date: due_date.to_owned(),
        next_action: next_action.to_owned(),
    })
}

pub fn fu_change_input(
    action: FuAct,
    owner_id: &str,
    due_date: &str,
    reason: &str,
) -> Result<FuChange, String> {
    let reason = reason.trim();
    if !(3..=2000).contains(&reason.chars().count()) {
        return Err("Add a reason of 3 to 2,000 characters.".to_owned());
    }
    match action {
        FuAct::Reassign => {
            if !fu_id_text(owner_id) {
                return Err("Choose an eligible owner.".to_owned());
            }
            let due_date = due_date.trim();
            if !valid_date(due_date) {
                return Err("Use a due date (YYYY-MM-DD).".to_owned());
            }
            Ok(FuChange {
                action,
                owner_id: Some(owner_id.trim().to_owned()),
                due_date: Some(due_date.to_owned()),
                reason: reason.to_owned(),
            })
        }
        _ => Ok(FuChange {
            action,
            owner_id: None,
            due_date: None,
            reason: reason.to_owned(),
        }),
    }
}

pub fn fu_create_key(order_id: &str, nonce: &str) -> String {
    bounded_key("sales-fu-new-", order_id, nonce.to_owned())
}

pub fn fu_change_key(id: &str, action: FuAct, version: i64, nonce: &str) -> String {
    bounded_key(
        "sales-fu-",
        id,
        format!("{}-v{}-{}", action.as_str(), version, nonce),
    )
}

pub fn fu_event_text(event: &FuEvent) -> String {
    format!(
        "v{} {} — {} (due {})",
        event.version, event.action, event.reason, event.due_date
    )
}

fn fu_done_text(receipt: &FuReceipt) -> String {
    format!(
        "Done — follow-up is now {} (version {}).",
        receipt.status, receipt.version
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FuCreateAttempt {
    input: FuCreate,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FuChangeAttempt {
    id: String,
    version: i64,
    input: FuChange,
    key: String,
}

fn begin_fu_create(
    order_id: &str,
    owner_sig: Signal<String>,
    due_sig: Signal<String>,
    next_sig: Signal<String>,
    attempt_sig: Signal<Option<FuCreateAttempt>>,
    failed_sig: Signal<Option<SalesError>>,
    notice_sig: Signal<Option<String>>,
) {
    if attempt_sig.read().is_some() {
        return;
    }
    let input = match fu_form_input(
        order_id,
        &owner_sig.read(),
        &due_sig.read(),
        &next_sig.read(),
    ) {
        Ok(held) => held,
        Err(message) => {
            let mut f = failed_sig;
            f.set(Some(SalesError::Invalid(message)));
            return;
        }
    };
    let Some(nonce) = mint_nonce() else {
        let mut f = failed_sig;
        f.set(Some(SalesError::Unavailable(SECURE_KEY_TEXT.to_owned())));
        return;
    };
    let mut a = attempt_sig;
    a.set(Some(FuCreateAttempt {
        key: fu_create_key(order_id, &nonce),
        input,
    }));
    let mut f = failed_sig;
    f.set(None);
    let mut m = notice_sig;
    m.set(None);
}

fn begin_fu_change(
    action: FuAct,
    id: &str,
    version: i64,
    reason_sig: Signal<String>,
    owner_sig: Signal<String>,
    due_sig: Signal<String>,
    attempt_sig: Signal<Option<FuChangeAttempt>>,
    failed_sig: Signal<Option<SalesError>>,
    notice_sig: Signal<Option<String>>,
) {
    if attempt_sig.read().is_some() {
        return;
    }
    let input = match fu_change_input(action, &owner_sig.read(), &due_sig.read(), &reason_sig.read())
    {
        Ok(held) => held,
        Err(message) => {
            let mut f = failed_sig;
            f.set(Some(SalesError::Invalid(message)));
            return;
        }
    };
    let Some(nonce) = mint_nonce() else {
        let mut f = failed_sig;
        f.set(Some(SalesError::Unavailable(SECURE_KEY_TEXT.to_owned())));
        return;
    };
    let mut a = attempt_sig;
    a.set(Some(FuChangeAttempt {
        id: id.to_owned(),
        version,
        key: fu_change_key(id, action, version, &nonce),
        input,
    }));
    let mut f = failed_sig;
    f.set(None);
    let mut m = notice_sig;
    m.set(None);
}

#[allow(non_snake_case)]
pub fn FollowupList(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let workspace = use_resource(move || {
        let p = first.clone();
        async move { p.followup_workspace(None).await }
    });
    let retry = Callback::new(move |_: ()| {
        let mut w = workspace;
        w.restart();
    });
    let got = workspace.read();
    let ready_view = match &*got {
        Some(Ok(held)) => Some(held.clone()),
        _ => None,
    };
    let waiting = got.is_none();
    let view_error = match &*got {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let rows = ready_view
        .as_ref()
        .map(|held| fu_rows(&held.items))
        .unwrap_or_default();
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head("Customer follow-ups", &holding_slug)}
            section { class: "sal-card", aria_label: "Customer follow-ups",
                h2 { class: "sal-h2", "Customer follow-ups" }
                if waiting {
                    p { class: "sal-muted", "Loading…" }
                }
                if let Some(error) = &view_error {
                    { fail_block(error, retry) }
                }
                if let Some(held_view) = &ready_view {
                    if rows.is_empty() {
                        div { class: "sal-empty",
                            p { class: "sal-empty-title", "No follow-ups yet" }
                            p { class: "sal-muted", "New records will appear here as soon as they arrive." }
                        }
                    }
                    div { class: "sal-rows",
                        for row in rows {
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
                    if held_view.can_manage {
                        p { class: "sal-hint", "As a sales manager you may reassign or cancel an open follow-up with a reason. Only its assigned owner completes it." }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn FollowupRecord(port: Arc<dyn SalesPort>, holding_slug: String, id: String) -> Element {
    let notice = use_signal(|| None::<String>);
    let first = port.clone();
    let rid = id.clone();
    let detailrun = use_resource(move || {
        let p = first.clone();
        let held = rid.clone();
        async move { p.followup_detail(&held).await }
    });
    let order_sig = use_signal(|| None::<String>);
    let second = port.clone();
    let wsrun = use_resource(move || {
        let p = second.clone();
        async move {
            match order_sig.read().clone() {
                Some(oid) => Some(p.followup_workspace(Some(oid.as_str())).await),
                None => None,
            }
        }
    });
    use_effect(move || {
        let got = detailrun.read();
        if let Some(Ok(Some(held))) = &*got {
            if order_sig.read().is_none() {
                let mut o = order_sig;
                o.set(Some(held.item.order_id.clone()));
                let mut w = wsrun;
                w.restart();
            }
        }
    });
    let s_reason = use_signal(String::new);
    let s_re_owner = use_signal(String::new);
    let s_re_due = use_signal(|| now_ms().and_then(today_text).unwrap_or_default());
    let s_ch_attempt = use_signal(|| None::<FuChangeAttempt>);
    let s_ch_failed = use_signal(|| None::<SalesError>);
    let third = port.clone();
    let changerun = use_resource(move || {
        let p = third.clone();
        async move {
            let a = s_ch_attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.change_followup(&a.id, a.version, &a.input, &a.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = s_ch_attempt.read().clone() else {
            return;
        };
        let outcome = (*changerun.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = s_ch_attempt;
                a.set(None);
                let mut f = s_ch_failed;
                f.set(None);
                let mut m = notice;
                m.set(Some(fu_done_text(&receipt)));
                let mut r = s_reason;
                r.set(String::new());
                let mut d = detailrun;
                d.restart();
            }
            Err(error) => {
                if !held_retry(&error) {
                    let mut a = s_ch_attempt;
                    a.set(None);
                }
                let mut f = s_ch_failed;
                f.set(Some(error));
            }
        }
    });
    let s_c_owner = use_signal(String::new);
    let s_c_due = use_signal(|| now_ms().and_then(today_text).unwrap_or_default());
    let s_c_next = use_signal(String::new);
    let s_cr_attempt = use_signal(|| None::<FuCreateAttempt>);
    let s_cr_failed = use_signal(|| None::<SalesError>);
    let fourth = port.clone();
    let createrun = use_resource(move || {
        let p = fourth.clone();
        async move {
            let a = s_cr_attempt.read().clone();
            match a {
                Some(a) => Some((a.key.clone(), p.create_followup(&a.input, &a.key).await)),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = s_cr_attempt.read().clone() else {
            return;
        };
        let outcome = (*createrun.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = s_cr_attempt;
                a.set(None);
                let mut f = s_cr_failed;
                f.set(None);
                let mut m = notice;
                m.set(Some(fu_done_text(&receipt)));
                let mut ow = s_c_owner;
                ow.set(String::new());
                let mut nx = s_c_next;
                nx.set(String::new());
                let mut w = wsrun;
                w.restart();
                let mut d = detailrun;
                d.restart();
            }
            Err(error) => {
                if !held_retry(&error) {
                    let mut a = s_cr_attempt;
                    a.set(None);
                }
                let mut f = s_cr_failed;
                f.set(Some(error));
            }
        }
    });
    let busy_ch = s_ch_attempt.read().is_some();
    let busy_cr = s_cr_attempt.read().is_some();
    let retry_detail = Callback::new(move |_: ()| {
        let mut d = detailrun;
        d.restart();
    });
    let retry_ws = Callback::new(move |_: ()| {
        let mut w = wsrun;
        w.restart();
    });
    let retry_change = Callback::new(move |_: ()| {
        let mut f = s_ch_failed;
        f.set(None);
        if s_ch_attempt.read().is_some() {
            let mut r = changerun;
            r.restart();
        } else {
            let mut d = detailrun;
            d.restart();
        }
    });
    let retry_create = Callback::new(move |_: ()| {
        let mut f = s_cr_failed;
        f.set(None);
        if s_cr_attempt.read().is_some() {
            let mut r = createrun;
            r.restart();
        } else {
            let mut w = wsrun;
            w.restart();
        }
    });
    let got = detailrun.read();
    let ready_detail: Option<FuDetail> = match &*got {
        Some(Ok(Some(held))) => Some(held.clone()),
        _ => None,
    };
    let detail_missing = matches!(&*got, Some(Ok(None)));
    let waiting = got.is_none();
    let detail_error = match &*got {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let got_ws = wsrun.read();
    let ready_ws: Option<FuView> = match &*got_ws {
        Some(Some(Ok(held))) => Some(held.clone()),
        _ => None,
    };
    let ws_error = match &*got_ws {
        Some(Some(Err(error))) => Some(error.clone()),
        _ => None,
    };
    let ws_waiting = got_ws.is_none() || matches!(&*got_ws, Some(None));
    let detail_version = ready_detail.as_ref().map_or(1, |held| held.item.version);
    let detail_id = id.clone();
    let on_complete = Callback::new(move |_: ()| {
        begin_fu_change(
            FuAct::Complete,
            &detail_id,
            detail_version,
            s_reason,
            s_re_owner,
            s_re_due,
            s_ch_attempt,
            s_ch_failed,
            notice,
        );
    });
    let detail_id = id.clone();
    let on_cancel = Callback::new(move |_: ()| {
        begin_fu_change(
            FuAct::Cancel,
            &detail_id,
            detail_version,
            s_reason,
            s_re_owner,
            s_re_due,
            s_ch_attempt,
            s_ch_failed,
            notice,
        );
    });
    let detail_id = id.clone();
    let on_reassign = Callback::new(move |_: ()| {
        begin_fu_change(
            FuAct::Reassign,
            &detail_id,
            detail_version,
            s_reason,
            s_re_owner,
            s_re_due,
            s_ch_attempt,
            s_ch_failed,
            notice,
        );
    });
    let create_order = ready_ws
        .as_ref()
        .and_then(|held| held.order.as_ref().map(|source| source.id.clone()))
        .unwrap_or_default();
    let on_create = Callback::new(move |_: ()| {
        begin_fu_create(
            &create_order,
            s_c_owner,
            s_c_due,
            s_c_next,
            s_cr_attempt,
            s_cr_failed,
            notice,
        );
    });
    let top_notice = notice.read().clone();
    let ch_failed = s_ch_failed.read().clone();
    let ch_held = busy_ch && ch_failed.as_ref().is_some_and(held_retry);
    let cr_failed = s_cr_failed.read().clone();
    let cr_held = busy_cr && cr_failed.as_ref().is_some_and(held_retry);
    let reason_text = s_reason.read().clone();
    let re_owner_text = s_re_owner.read().clone();
    let re_due_text = s_re_due.read().clone();
    let c_owner_text = s_c_owner.read().clone();
    let c_due_text = s_c_due.read().clone();
    let c_next_text = s_c_next.read().clone();
    let can_create_fu = ready_ws.as_ref().is_some_and(fu_can_create);
    let recipients_text = ready_detail.as_ref().map_or_else(String::new, |held| {
        held.recipients
            .iter()
            .map(|person| format!("{} ({})", person.name, person.id))
            .collect::<Vec<String>>()
            .join(", ")
    });
    let ws_recipients_text = ready_ws.as_ref().map_or_else(String::new, |held| {
        held.recipients
            .iter()
            .map(|person| format!("{} ({})", person.name, person.id))
            .collect::<Vec<String>>()
            .join(", ")
    });
    let detail_row = ready_detail.as_ref().map(|held| fu_row(&held.item));
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head("Customer follow-up", &holding_slug)}
            section { class: "sal-card", aria_label: "Customer follow-up",
                h2 { class: "sal-h2", "Customer follow-up" }
                if let Some(text) = &top_notice {
                    p { class: "sal-notice", role: "status", "{text}" }
                }
                if waiting {
                    p { class: "sal-muted", "Loading…" }
                }
                if let Some(error) = &detail_error {
                    { fail_block(error, retry_detail) }
                }
                if detail_missing {
                    { not_found("Follow-up not found") }
                }
                if let Some(held) = &ready_detail {
                    if let Some(row) = &detail_row {
                        p { class: "sal-row-title", "{row.title}" }
                        p { class: "sal-muted", "{row.sub}" }
                        p { class: "sal-muted", "{row.amount} · version {held.item.version}" }
                        div { class: "sal-rows",
                            for event in held.history.iter() {
                                p {
                                    key: "{event.id}",
                                    class: "sal-muted",
                                    "{fu_event_text(event)}"
                                }
                            }
                        }
                    }
                    if held.can_complete || held.can_manage {
                        p { class: "sal-hint", "Add a reason, then choose an action. Your permission is checked again when it is recorded." }
                        if !recipients_text.is_empty() {
                            p { class: "sal-muted", "Eligible owners: {recipients_text}" }
                        }
                        label { class: "sal-label",
                            "Reason"
                            input {
                                class: "sal-input",
                                value: "{reason_text}",
                                aria_label: "Follow-up reason",
                                oninput: move |e| {
                                    let mut s = s_reason;
                                    s.set(e.value());
                                },
                            }
                        }
                        div { class: "sal-action-row",
                            if held.can_complete {
                                button {
                                    class: "sal-btn",
                                    disabled: busy_ch,
                                    aria_label: "Complete follow-up",
                                    onclick: move |_| on_complete.call(()),
                                    "Complete follow-up"
                                }
                            }
                            if held.can_manage {
                                button {
                                    class: "sal-btn sal-btn-ghost",
                                    disabled: busy_ch,
                                    aria_label: "Cancel follow-up",
                                    onclick: move |_| on_cancel.call(()),
                                    "Cancel follow-up"
                                }
                            }
                        }
                        if held.can_manage {
                            label { class: "sal-label",
                                "New owner"
                                input {
                                    class: "sal-input",
                                    value: "{re_owner_text}",
                                    aria_label: "New follow-up owner",
                                    oninput: move |e| {
                                        let mut s = s_re_owner;
                                        s.set(e.value());
                                    },
                                }
                            }
                            label { class: "sal-label",
                                "New due date"
                                input {
                                    class: "sal-input sal-res-qty",
                                    value: "{re_due_text}",
                                    aria_label: "New follow-up due date",
                                    oninput: move |e| {
                                        let mut s = s_re_due;
                                        s.set(e.value());
                                    },
                                }
                            }
                            div { class: "sal-action-row",
                                button {
                                    class: "sal-btn sal-btn-ghost",
                                    disabled: busy_ch,
                                    aria_label: "Reassign follow-up",
                                    onclick: move |_| on_reassign.call(()),
                                    "Reassign follow-up"
                                }
                            }
                        }
                        if busy_ch && ch_failed.is_none() {
                            p { class: "sal-muted", role: "status", "Working…" }
                        }
                        if ch_held {
                            p { class: "sal-hint", "{HELD_TEXT}" }
                        }
                        if let Some(error) = &ch_failed {
                            { fail_block(error, retry_change) }
                        }
                    }
                }
            }
            if ready_detail.is_some() {
                section { class: "sal-card", aria_label: "New follow-up for this document",
                    h2 { class: "sal-h2", "New follow-up for this document" }
                    if ws_waiting {
                        p { class: "sal-muted", "Loading…" }
                    }
                    if let Some(error) = &ws_error {
                        { fail_block(error, retry_ws) }
                    }
                    if let Some(_) = &ready_ws {
                        if can_create_fu {
                            p { class: "sal-hint", "Your permission is checked again when it is recorded." }
                            if !ws_recipients_text.is_empty() {
                                p { class: "sal-muted", "Eligible owners: {ws_recipients_text}" }
                            }
                            label { class: "sal-label",
                                "Owner"
                                input {
                                    class: "sal-input",
                                    value: "{c_owner_text}",
                                    aria_label: "New follow-up owner",
                                    oninput: move |e| {
                                        let mut s = s_c_owner;
                                        s.set(e.value());
                                    },
                                }
                            }
                            label { class: "sal-label",
                                "Due date"
                                input {
                                    class: "sal-input sal-res-qty",
                                    value: "{c_due_text}",
                                    aria_label: "New follow-up due date",
                                    oninput: move |e| {
                                        let mut s = s_c_due;
                                        s.set(e.value());
                                    },
                                }
                            }
                            label { class: "sal-label",
                                "Next action"
                                input {
                                    class: "sal-input",
                                    value: "{c_next_text}",
                                    aria_label: "New follow-up next action",
                                    oninput: move |e| {
                                        let mut s = s_c_next;
                                        s.set(e.value());
                                    },
                                }
                            }
                            div { class: "sal-action-row",
                                button {
                                    class: "sal-btn",
                                    disabled: busy_cr,
                                    aria_label: "Create follow-up",
                                    onclick: move |_| on_create.call(()),
                                    "Create follow-up"
                                }
                            }
                            if busy_cr && cr_failed.is_none() {
                                p { class: "sal-muted", role: "status", "Working…" }
                            }
                            if cr_held {
                                p { class: "sal-hint", "{HELD_TEXT}" }
                            }
                            if let Some(error) = &cr_failed {
                                { fail_block(error, retry_create) }
                            }
                        } else {
                            p { class: "sal-hint", "Your role cannot create follow-ups for this document." }
                        }
                    }
                }
            }
        }
    }
}
