use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Action, CnAdapter, CnReceipt, CnReconcileReceipt, CnSettingsReceipt, CuAxDetail, CuAxEvent,
    CuAxRead, CuAxRow, CuCustomer,
    CuDupDetail, CuDupEvent, CuDupRow, CuInput, CuIxRow, CuIxView, CuReceipt, CuView,
    CustomerTimeline, Detail,
    DlAllocationIn, DlLineIn, Doc, DocInput,
    DocLineIn, DocPage,
    DocReceipt, EcCart, EcChannel, EcLine, EcListing, EdView, FuAct, FuChange, FuCreate, FuDetail,
    FuEvent, FuItem,
    FuReceipt, FuView,
    FulfillReceipt, GdConfig, GdDefaultRef, GdIn, GdView, InvoiceReceipt, IsAct, IsBranch,
    IsMasterReceipt, IsProduct, IsProductIn, IsReceipt, IsRecord, IsSeedIn, IsSeedReceipt,
    IsTransitionIn, IsView, IsWarehouse, IsWarehouseIn,
    Line, MAX_SAFE_VERSION, MkcCandidate, MkcDetail, MkcEvent, NT_CHANNELS, NotesView, NtAct, NtChange, NtCreate, NtCustomer,
    NtHistory, NtNote, NtOrder, NtReceipt, PL_LOSS_REASONS, PL_STAGE_FILTERS, PS_CATEGORIES,
    PS_CONTROL_KINDS, PlFilters,
    PlForecast, PlLeadAct, PlLeadChange, PlLeadIn, PlLeadReceipt, PlOppAct, PlOppIn, PlOppReceipt,
    PlQualifyIn, PlRow, PlView, PriceAct, PriceInput, PriceItem, PriceItemIn, PriceList,
    PriceReceipt, PriceWorkspace, PsAccount, PsAccountIn, PsChart, PsChartIn, PsDecide, PsDecideIn,
    PsDefault, PsDefaultsIn, PsPeriod, PsPeriodIn, PsRate, PsRateIn, PsReceipt, PsView, Receipt,
    RepAccess, RepBreak, RepDef, RepFilters, RepMetric, RepOption, RepOutcome, RepValue, RepView,
    ReserveAction, ReserveReceipt, RtAct, RtAllocationIn, RtCompleteReceipt, RtDecideReceipt,
    RtLine, RtLineIn, RtReceipt, RtRequestIn, SalesError, SalesPort, StInvoice, StReceipt,
    StSettleIn, SvcInput, SvcProduct, SvcReceipt, SvcView, TdFilters, TdItem, TdView, TlItem,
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

pub fn visible_rows(failed: bool, page: &DocPage) -> Vec<Row> {
    if failed {
        Vec::new()
    } else {
        doc_rows(page)
    }
}

pub fn doc_more_denied(error: Option<&SalesError>) -> bool {
    matches!(
        error,
        Some(SalesError::Forbidden) | Some(SalesError::Unauthorized)
    )
}

pub fn visible_pick(show: bool, want: &Option<String>) -> Option<String> {
    if show {
        want.clone()
    } else {
        None
    }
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
        "confirmed" => Vec::new(),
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

pub fn dl_key(id: &str, version: i64, nonce: &str) -> String {
    bounded_key("sales-deliver-", id, format!("v{}-{}", version, nonce))
}

pub fn invoice_key(id: &str, version: i64, nonce: &str) -> String {
    bounded_key("sales-invoice-", id, format!("v{}-{}", version, nonce))
}

pub fn cx_key(id: &str, version: i64, nonce: &str) -> String {
    bounded_key("sales-cancel-", id, format!("v{}-{}", version, nonce))
}

pub fn cn_settings_key(version: i64, nonce: &str) -> String {
    bounded_key(
        "sales-notify-settings-",
        "company",
        format!("v{}-{}", version, nonce),
    )
}

pub fn cn_queue_key(id: &str, version: i64, nonce: &str) -> String {
    bounded_key("sales-notify-", id, format!("v{}-{}", version, nonce))
}

pub fn cn_retry_key(id: &str, version: i64, nonce: &str) -> String {
    bounded_key("sales-notify-retry-", id, format!("v{}-{}", version, nonce))
}

pub fn rt_request_key(fulfillment_id: &str, version: i64, nonce: &str) -> String {
    bounded_key(
        "sales-return-request-",
        fulfillment_id,
        format!("v{}-{}", version, nonce),
    )
}

pub fn rt_decide_key(id: &str, act: RtAct, version: i64, nonce: &str) -> String {
    bounded_key(
        "sales-return-decide-",
        id,
        format!("{}-v{}-{}", act.as_str(), version, nonce),
    )
}

pub fn rt_complete_key(id: &str, version: i64, nonce: &str) -> String {
    bounded_key(
        "sales-return-complete-",
        id,
        format!("v{}-{}", version, nonce),
    )
}

pub fn cn_reconcile_key(id: &str, version: i64, nonce: &str) -> String {
    bounded_key(
        "sales-notify-reconcile-",
        id,
        format!("v{}-{}", version, nonce),
    )
}

pub fn cn_adapter_text(adapter: CnAdapter) -> &'static str {
    match adapter {
        CnAdapter::Disabled => "Disabled",
        CnAdapter::Sandbox => "Sandbox · no external email",
        CnAdapter::Resend => "Resend · live external email",
    }
}

pub fn cn_settings_input(
    version_text: &str,
    adapter_text: &str,
) -> Result<(i64, CnAdapter), String> {
    let held = version_text.trim();
    let version = held
        .parse::<i64>()
        .ok()
        .filter(|value| (0..=MAX_SAFE_VERSION).contains(value))
        .ok_or_else(|| {
            "Use the current settings version (0 if notifications were never configured)."
                .to_owned()
        })?;
    let adapter = CnAdapter::parse(adapter_text.trim())
        .ok_or_else(|| "Choose a delivery adapter: disabled, sandbox, or resend.".to_owned())?;
    Ok((version, adapter))
}

fn cn_note_result(note: &str) -> Result<String, String> {
    let held = note.trim().to_owned();
    if (3..=500).contains(&held.chars().count()) {
        Ok(held)
    } else {
        Err("Add a delivery update of 3 to 500 characters.".to_owned())
    }
}

fn cn_done_text(receipt: &CnReceipt) -> String {
    format!(
        "Customer notification {} queued — pending (version {}).",
        receipt.id, receipt.version
    )
}

pub fn cn_retry_input(version_text: &str) -> Result<i64, String> {
    version_text
        .trim()
        .parse::<i64>()
        .ok()
        .filter(|value| (1..=MAX_SAFE_VERSION).contains(value))
        .ok_or_else(|| "Use the current notification version (1 or higher).".to_owned())
}

pub fn cn_reconcile_input(
    version_text: &str,
    attempt_text: &str,
    reason_text: &str,
) -> Result<(i64, String, String), String> {
    let version = cn_retry_input(version_text)?;
    let attempt_id = attempt_text.trim().to_owned();
    if attempt_id.is_empty()
        || attempt_id.chars().count() > 256
        || attempt_id.chars().any(char::is_control)
    {
        return Err("Use the exact provider attempt id from the original send.".to_owned());
    }
    let reason = reason_text.trim().to_owned();
    if !(5..=1000).contains(&reason.chars().count()) {
        return Err("Add a review reason of 5 to 1,000 characters.".to_owned());
    }
    Ok((version, attempt_id, reason))
}

fn cn_retry_done_text(receipt: &CnReceipt) -> String {
    format!(
        "Customer notification {} retried — pending (version {}).",
        receipt.id, receipt.version
    )
}

fn cn_reconcile_done_text(receipt: &CnReconcileReceipt) -> String {
    format!(
        "Customer notification {} reconciled — {} (version {}, reconciliation {}).",
        receipt.id, receipt.status, receipt.version, receipt.reconciliation_id
    )
}

fn cn_settings_done_text(receipt: &CnSettingsReceipt) -> String {
    format!(
        "Notification adapter saved — {} (version {}).",
        cn_adapter_text(receipt.adapter),
        receipt.version
    )
}

pub const RT_CONDITIONS: [&str; 3] = ["unopened", "damaged", "unknown"];

pub fn rt_condition_text(condition: &str) -> String {
    match condition {
        "unopened" => "Unopened".to_owned(),
        "damaged" => "Damaged".to_owned(),
        "unknown" => "Unknown".to_owned(),
        other => other.to_owned(),
    }
}

fn rt_id_ok(value: &str) -> bool {
    let held = value.trim();
    !held.is_empty()
        && held.chars().count() <= 200
        && !held
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace() || matches!(ch, '/' | '\\'))
}

#[allow(clippy::too_many_arguments)]
pub fn rt_request_input(
    fulfillment_id: &str,
    version_text: &str,
    date: &str,
    reason: &str,
    line_id: &str,
    qty_input: &str,
    goods: bool,
    condition: &str,
    condition_note: &str,
    quality_due_date: &str,
    lot_id: &str,
    lot_qty_input: &str,
) -> Result<(String, RtRequestIn), String> {
    let fulfillment_id = fulfillment_id.trim().to_owned();
    if !rt_id_ok(&fulfillment_id) {
        return Err("Enter the invoiced fulfillment ID from the delivery.".to_owned());
    }
    let version = version_text
        .trim()
        .parse::<i64>()
        .ok()
        .filter(|value| (1..=MAX_SAFE_VERSION).contains(value))
        .ok_or_else(|| "Use the current fulfillment version (1 or higher).".to_owned())?;
    let date = date.trim().to_owned();
    if !valid_date(&date) {
        return Err("Use a return date (YYYY-MM-DD).".to_owned());
    }
    let reason = reason.trim().to_owned();
    if !(3..=500).contains(&reason.chars().count()) {
        return Err("Add a return reason of 3 to 500 characters.".to_owned());
    }
    let line_id = line_id.trim().to_owned();
    if !rt_id_ok(&line_id) {
        return Err("Enter the fulfillment line ID being returned.".to_owned());
    }
    let Some(quantity_milli) = parse_qty_milli(qty_input) else {
        return Err("Enter a quantity above zero, with up to three decimal places.".to_owned());
    };
    let condition = condition.trim().to_owned();
    if !RT_CONDITIONS.contains(&condition.as_str()) {
        return Err("Choose the returned item condition.".to_owned());
    }
    let condition_note = condition_note.trim().to_owned();
    if condition_note.chars().count() > 500 {
        return Err("Keep the condition note to 500 characters or fewer.".to_owned());
    }
    let quality_due_date = quality_due_date.trim().to_owned();
    if !quality_due_date.is_empty() && !valid_date(&quality_due_date) {
        return Err("Use a quality review date (YYYY-MM-DD).".to_owned());
    }
    if goods {
        if condition_note.chars().count() < 3 {
            return Err(
                "Describe the returned item condition for Quality review (3 or more characters)."
                    .to_owned(),
            );
        }
        if quality_due_date.is_empty() || quality_due_date < date {
            return Err("Choose a quality review date on or after the return date.".to_owned());
        }
    }
    let lot_id = lot_id.trim();
    let lot_qty_raw = lot_qty_input.trim();
    let allocations = if lot_id.is_empty() && lot_qty_raw.is_empty() {
        Vec::new()
    } else if lot_id.is_empty() || lot_qty_raw.is_empty() {
        return Err(
            "Enter both the lot or serial ID and its quantity, or leave both blank for an untracked product."
                .to_owned(),
        );
    } else {
        if !rt_id_ok(lot_id) {
            return Err("Enter the lot or serial ID from the original fulfillment.".to_owned());
        }
        let Some(lot_quantity) = parse_qty_milli(lot_qty_raw) else {
            return Err(
                "Enter the lot quantity above zero, with up to three decimal places.".to_owned(),
            );
        };
        if lot_quantity != quantity_milli {
            return Err(
                "The lot quantity must equal the returned quantity for this line.".to_owned(),
            );
        }
        vec![RtAllocationIn {
            lot_id: lot_id.to_owned(),
            quantity_milli: lot_quantity,
        }]
    };
    Ok((
        fulfillment_id,
        RtRequestIn {
            expected_version: version,
            date,
            reason,
            lines: vec![RtLineIn {
                line_id,
                quantity_milli,
                allocations,
                condition,
                condition_note,
                quality_due_date,
            }],
        },
    ))
}

fn rt_version_input(version_text: &str) -> Result<i64, String> {
    version_text
        .trim()
        .parse::<i64>()
        .ok()
        .filter(|value| (1..=MAX_SAFE_VERSION).contains(value))
        .ok_or_else(|| "Use the return's current version (1 or higher).".to_owned())
}

pub fn rt_decide_input(version_text: &str, reason: &str) -> Result<(i64, String), String> {
    let version = rt_version_input(version_text)?;
    let reason = reason.trim().to_owned();
    if !(3..=500).contains(&reason.chars().count()) {
        return Err("Add a decision reason of 3 to 500 characters.".to_owned());
    }
    Ok((version, reason))
}

pub fn rt_complete_input(
    version_text: &str,
    gain_text: &str,
    loss_text: &str,
) -> Result<(i64, Option<String>, Option<String>), String> {
    let version = rt_version_input(version_text)?;
    let fx_text = |value: &str| -> Result<Option<String>, String> {
        let held = value.trim();
        if held.is_empty() {
            return Ok(None);
        }
        if held.chars().count() > 180 || held.chars().any(char::is_control) {
            return Err("FX account id is invalid.".to_owned());
        }
        Ok(Some(held.to_owned()))
    };
    Ok((version, fx_text(gain_text)?, fx_text(loss_text)?))
}

pub fn rt_order_input(order_id: &str) -> Result<String, String> {
    let order_id = order_id.trim().to_owned();
    if !rt_id_ok(&order_id) {
        return Err("Enter the sales order ID from the invoiced delivery.".to_owned());
    }
    Ok(order_id)
}

pub fn rt_remaining_milli(line: &RtLine) -> i64 {
    line.quantity_milli
        .saturating_sub(line.returned_milli)
        .max(0)
}

pub fn rt_line_goods(line: &RtLine) -> bool {
    line.item_type != "service"
}

pub fn rt_line_pick(lines: &[RtLine], line_id: &str) -> Option<RtLine> {
    lines
        .iter()
        .find(|line| line.id == line_id && rt_remaining_milli(line) > 0)
        .cloned()
}

pub fn rt_line_row(line: &RtLine) -> Row {
    let title = if line.description.trim().is_empty() {
        line.sku.clone()
    } else {
        line.description.clone()
    };
    Row {
        id: line.id.clone(),
        title,
        sub: format!(
            "{} · {} · returned {} of {}",
            line.sku,
            if rt_line_goods(line) {
                "Goods"
            } else {
                "Service"
            },
            qty_text(line.returned_milli),
            qty_text(line.quantity_milli)
        ),
        amount: qty_text(rt_remaining_milli(line)),
    }
}

fn rt_request_done_text(receipt: &RtReceipt) -> String {
    format!(
        "Customer return {} requested — {} (version {}).",
        receipt.id, receipt.status, receipt.version
    )
}

fn rt_decide_done_text(receipt: &RtDecideReceipt) -> String {
    format!(
        "Customer return {} decided — {} (version {}).",
        receipt.id, receipt.status, receipt.version
    )
}

fn rt_complete_done_text(receipt: &RtCompleteReceipt) -> String {
    format!(
        "Customer return {} completed — {} (version {}). Credited {} · refund {}.",
        receipt.id,
        receipt.status,
        receipt.version,
        money(receipt.credited_minor, ""),
        money(receipt.refund_minor, "")
    )
}

pub fn st_status_text(status: &str) -> String {
    match status {
        "posted" => "Posted".to_owned(),
        "partially_paid" => "Partly paid".to_owned(),
        "paid" => "Paid".to_owned(),
        other => other.to_owned(),
    }
}

pub fn st_can_settle(invoice: &StInvoice) -> bool {
    matches!(invoice.status.as_str(), "posted" | "partially_paid") && invoice.outstanding_minor > 0
}

pub fn st_invoice_row(invoice: &StInvoice) -> Row {
    Row {
        id: invoice.id.clone(),
        title: invoice.number.clone(),
        sub: format!(
            "{} · {}",
            invoice.counterparty,
            st_status_text(&invoice.status)
        ),
        amount: money(invoice.outstanding_minor, &invoice.currency),
    }
}

fn st_opt_id_input(value: &str, label: &str) -> Result<Option<String>, String> {
    let held = value.trim();
    if held.is_empty() {
        return Ok(None);
    }
    if held.chars().count() > 180 || held.chars().any(char::is_control) {
        return Err(format!("{label} is invalid."));
    }
    Ok(Some(held.to_owned()))
}

#[allow(clippy::too_many_arguments)]
pub fn st_settle_input(
    invoice_date: &str,
    outstanding_minor: i64,
    version_text: &str,
    date: &str,
    amount_text: &str,
    reference: &str,
    period_id: &str,
    bank_account_id: &str,
    payment_slip_id: &str,
    attachment_text: &str,
) -> Result<StSettleIn, String> {
    let expected_version = version_text
        .trim()
        .parse::<i64>()
        .ok()
        .filter(|value| (1..=MAX_SAFE_VERSION).contains(value))
        .ok_or_else(|| "Use the invoice's current version (1 or higher).".to_owned())?;
    let date = date.trim().to_owned();
    if !valid_date(&date) {
        return Err("Use a payment date (YYYY-MM-DD).".to_owned());
    }
    if date.as_str() < invoice_date.trim() {
        return Err("Use a payment date on or after the invoice date.".to_owned());
    }
    let Some(amount_minor) = parse_price_minor(amount_text) else {
        return Err("Enter an amount above zero, with up to two decimal places.".to_owned());
    };
    if amount_minor <= 0 {
        return Err("Enter an amount above zero.".to_owned());
    }
    if amount_minor > outstanding_minor {
        return Err(format!(
            "The amount cannot exceed the outstanding balance of {}.",
            money(outstanding_minor, "")
        ));
    }
    let reference = reference.trim().to_owned();
    if !(2..=100).contains(&reference.chars().count()) {
        return Err("Add a payment reference of 2 to 100 characters.".to_owned());
    }
    let period_id = st_opt_id_input(period_id, "Period ID")?;
    let bank_account_id = st_opt_id_input(bank_account_id, "Bank account ID")?;
    let payment_slip_id = st_opt_id_input(payment_slip_id, "Payment slip ID")?;
    let mut attachment_set_ids: Vec<String> = Vec::new();
    for part in attachment_text.split(',') {
        let held = part.trim();
        if held.is_empty() {
            continue;
        }
        if held.chars().count() > 180 || held.chars().any(char::is_control) {
            return Err("Attachment set ID is invalid.".to_owned());
        }
        if attachment_set_ids.iter().any(|seen| seen == held) {
            return Err("Enter each attachment set once.".to_owned());
        }
        attachment_set_ids.push(held.to_owned());
    }
    if attachment_set_ids.len() > 10 {
        return Err("Use up to 10 attachment sets.".to_owned());
    }
    Ok(StSettleIn {
        period_id,
        bank_account_id,
        payment_slip_id,
        attachment_set_ids,
        expected_version,
        date,
        amount_minor,
        reference,
    })
}

pub fn st_key(id: &str, version: i64, nonce: &str) -> String {
    bounded_key(
        "sales-invoice-settle-",
        id,
        format!("v{}-{}", version, nonce),
    )
}

fn st_done_text(receipt: &StReceipt, invoice: &StInvoice) -> String {
    let outstanding = money(receipt.outstanding_minor, &invoice.currency);
    if receipt.payment_id.is_empty() {
        format!(
            "Payment recorded for invoice {} — outstanding {}.",
            invoice.number, outstanding
        )
    } else {
        format!(
            "Payment {} recorded for invoice {} — outstanding {}.",
            receipt.payment_id, invoice.number, outstanding
        )
    }
}

pub fn cx_can_cancel(kind: &str, detail: &Detail) -> bool {
    kind == "sales" && detail.doc.state == "confirmed"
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

pub fn dl_show(kind: &str, detail: &Detail) -> bool {
    kind == "sales"
        && matches!(
            detail.doc.state.as_str(),
            "confirmed" | "partially_fulfilled"
        )
        && detail
            .lines
            .iter()
            .any(|line| line.item_type == "stock" && remaining_milli(line) > 0)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DlForm {
    pub date: String,
    pub reason: Option<String>,
    pub line: DlLineIn,
}

#[allow(clippy::too_many_arguments)]
pub fn dl_form_input(
    order_date: &str,
    date: &str,
    reason: &str,
    qty_input: &str,
    lot_id: &str,
    lot_qty_input: &str,
    unit: &str,
    remaining: i64,
    line_id: &str,
) -> Result<DlForm, String> {
    let date = date.trim().to_owned();
    if !completion_date_ok(order_date, &date) {
        return Err("Use a delivery date (YYYY-MM-DD) on or after the order date.".to_owned());
    }
    let reason_text = reason.trim();
    if reason_text.chars().count() > 1000 {
        return Err("Keep the delivery note to 1,000 characters or fewer.".to_owned());
    }
    let Some(quantity_milli) = parse_qty_milli(qty_input) else {
        return Err("Enter a quantity above zero, with up to three decimal places.".to_owned());
    };
    if quantity_milli > remaining {
        return Err(format!(
            "Only {} {} is unfulfilled on this line.",
            qty_text(remaining),
            unit
        ));
    }
    let lot_id = lot_id.trim();
    let lot_qty_raw = lot_qty_input.trim();
    let allocations = if lot_id.is_empty() && lot_qty_raw.is_empty() {
        Vec::new()
    } else if lot_id.is_empty() || lot_qty_raw.is_empty() {
        return Err(
            "Enter both the lot ID and its quantity, or leave both blank for an untracked product."
                .to_owned(),
        );
    } else {
        if lot_id.len() > 200 {
            return Err("Enter a lot ID of 200 characters or fewer.".to_owned());
        }
        let Some(lot_quantity) = parse_qty_milli(lot_qty_raw) else {
            return Err(
                "Enter the lot quantity above zero, with up to three decimal places.".to_owned(),
            );
        };
        if lot_quantity != quantity_milli {
            return Err(
                "The lot quantity must equal the delivered quantity for this line.".to_owned(),
            );
        }
        vec![DlAllocationIn {
            lot_id: lot_id.to_owned(),
            quantity_milli: lot_quantity,
        }]
    };
    Ok(DlForm {
        date,
        reason: if reason_text.is_empty() {
            None
        } else {
            Some(reason_text.to_owned())
        },
        line: DlLineIn {
            line_id: line_id.to_owned(),
            quantity_milli,
            allocations,
        },
    })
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

pub fn outcome_keeps_attempt<T>(result: &Result<T, SalesError>) -> bool {
    matches!(result, Err(error) if held_retry(error))
}

pub fn outcome_applies<T>(result: &Result<T, SalesError>, same: bool) -> bool {
    same || outcome_keeps_attempt(result)
}

pub fn bad_ack(message: &str) -> SalesError {
    SalesError::Unavailable(message.to_owned())
}

pub fn guard_outcome<T>(
    result: Result<T, SalesError>,
    ok: impl FnOnce(&T) -> bool,
    message: &str,
) -> Result<T, SalesError> {
    match result {
        Ok(receipt) if ok(&receipt) => Ok(receipt),
        Ok(_) => Err(bad_ack(message)),
        Err(error) => Err(error),
    }
}

pub fn same_selection(id: &str, picked: &Option<String>) -> bool {
    picked.as_deref() == Some(id)
}

pub fn current_view<'a, K, T>(
    value: Option<&'a (K, Result<T, SalesError>)>,
    current: &K,
) -> View<'a, T>
where
    K: PartialEq,
{
    match value {
        Some((came, result)) if came == current => view(Some(result)),
        _ => View::Wait,
    }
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

pub fn reason_invalid(required: bool, reason: &str) -> bool {
    !approve_reason_ok(required, reason) || reason.trim().chars().count() > 1000
}

pub use erpx_client::now_ms;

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

#[derive(Clone, Debug, PartialEq, Eq)]
struct DlAttempt {
    id: String,
    version: i64,
    date: String,
    reason: Option<String>,
    lines: Vec<DlLineIn>,
    key: String,
}

fn dl_text(receipt: &FulfillReceipt) -> String {
    format!(
        "Goods delivered — now {} (version {}).",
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

#[derive(Clone, Debug, PartialEq, Eq)]
struct CxAttempt {
    id: String,
    version: i64,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CnAttempt {
    id: String,
    fulfillment_id: String,
    version: i64,
    note: String,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CnSetAttempt {
    version: i64,
    adapter: CnAdapter,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CnRetryAttempt {
    id: String,
    version: i64,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CnReconAttempt {
    id: String,
    version: i64,
    attempt_id: String,
    reason: String,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RtReqAttempt {
    fulfillment_id: String,
    input: RtRequestIn,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RtDecideAttempt {
    id: String,
    act: RtAct,
    version: i64,
    reason: String,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RtCompleteAttempt {
    id: String,
    version: i64,
    fx_gain_account_id: Option<String>,
    fx_loss_account_id: Option<String>,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct StAttempt {
    id: String,
    input: StSettleIn,
    key: String,
}

fn cx_text(receipt: &Receipt) -> String {
    format!(
        "Sales order cancelled — now {} (version {}).",
        receipt.state, receipt.version
    )
}

fn begin_cx_cancel(
    cx_attempt: Signal<Option<CxAttempt>>,
    cx_failed: Signal<Option<SalesError>>,
    notice: Signal<Option<String>>,
    order_id: &str,
    version: i64,
) {
    if cx_attempt.read().is_some() {
        return;
    }
    let Some(nonce) = mint_nonce() else {
        let mut f = cx_failed;
        f.set(Some(SalesError::Unavailable(SECURE_KEY_TEXT.to_owned())));
        return;
    };
    let mut a = cx_attempt;
    a.set(Some(CxAttempt {
        id: order_id.to_owned(),
        version,
        key: cx_key(order_id, version, &nonce),
    }));
    let mut f = cx_failed;
    f.set(None);
    let mut m = notice;
    m.set(None);
}

fn begin_cn_queue(
    note_sig: Signal<String>,
    cn_attempt: Signal<Option<CnAttempt>>,
    cn_failed: Signal<Option<SalesError>>,
    notice: Signal<Option<String>>,
    done: &DoneFul,
) {
    if cn_attempt.read().is_some() {
        return;
    }
    let note = match cn_note_result(&note_sig.read()) {
        Ok(held) => held,
        Err(message) => {
            let mut f = cn_failed;
            f.set(Some(SalesError::Invalid(message)));
            return;
        }
    };
    let Some(nonce) = mint_nonce() else {
        let mut f = cn_failed;
        f.set(Some(SalesError::Unavailable(SECURE_KEY_TEXT.to_owned())));
        return;
    };
    let mut a = cn_attempt;
    a.set(Some(CnAttempt {
        id: done.id.clone(),
        fulfillment_id: done.fulfillment_id.clone(),
        version: NEW_FULFILLMENT_VERSION,
        note,
        key: cn_queue_key(&done.fulfillment_id, NEW_FULFILLMENT_VERSION, &nonce),
    }));
    let mut f = cn_failed;
    f.set(None);
    let mut m = notice;
    m.set(None);
}

fn begin_cn_settings(
    version_sig: Signal<String>,
    adapter_sig: Signal<String>,
    set_attempt: Signal<Option<CnSetAttempt>>,
    set_failed: Signal<Option<SalesError>>,
    notice: Signal<Option<String>>,
) {
    if set_attempt.read().is_some() {
        return;
    }
    let (version, adapter) = match cn_settings_input(&version_sig.read(), &adapter_sig.read()) {
        Ok(held) => held,
        Err(message) => {
            let mut f = set_failed;
            f.set(Some(SalesError::Invalid(message)));
            return;
        }
    };
    let Some(nonce) = mint_nonce() else {
        let mut f = set_failed;
        f.set(Some(SalesError::Unavailable(SECURE_KEY_TEXT.to_owned())));
        return;
    };
    let mut a = set_attempt;
    a.set(Some(CnSetAttempt {
        version,
        adapter,
        key: cn_settings_key(version, &nonce),
    }));
    let mut f = set_failed;
    f.set(None);
    let mut m = notice;
    m.set(None);
}

fn begin_cn_retry(
    version_sig: Signal<String>,
    retry_attempt: Signal<Option<CnRetryAttempt>>,
    retry_failed: Signal<Option<SalesError>>,
    notice: Signal<Option<String>>,
    id: &str,
) {
    if retry_attempt.read().is_some() {
        return;
    }
    let version = match cn_retry_input(&version_sig.read()) {
        Ok(held) => held,
        Err(message) => {
            let mut f = retry_failed;
            f.set(Some(SalesError::Invalid(message)));
            return;
        }
    };
    let Some(nonce) = mint_nonce() else {
        let mut f = retry_failed;
        f.set(Some(SalesError::Unavailable(SECURE_KEY_TEXT.to_owned())));
        return;
    };
    let mut a = retry_attempt;
    a.set(Some(CnRetryAttempt {
        id: id.to_owned(),
        version,
        key: cn_retry_key(id, version, &nonce),
    }));
    let mut f = retry_failed;
    f.set(None);
    let mut m = notice;
    m.set(None);
}

fn begin_cn_reconcile(
    version_sig: Signal<String>,
    attempt_sig: Signal<String>,
    reason_sig: Signal<String>,
    recon_attempt: Signal<Option<CnReconAttempt>>,
    recon_failed: Signal<Option<SalesError>>,
    notice: Signal<Option<String>>,
    id: &str,
) {
    if recon_attempt.read().is_some() {
        return;
    }
    let (version, attempt_id, reason) =
        match cn_reconcile_input(&version_sig.read(), &attempt_sig.read(), &reason_sig.read()) {
            Ok(held) => held,
            Err(message) => {
                let mut f = recon_failed;
                f.set(Some(SalesError::Invalid(message)));
                return;
            }
        };
    let Some(nonce) = mint_nonce() else {
        let mut f = recon_failed;
        f.set(Some(SalesError::Unavailable(SECURE_KEY_TEXT.to_owned())));
        return;
    };
    let mut a = recon_attempt;
    a.set(Some(CnReconAttempt {
        id: id.to_owned(),
        version,
        attempt_id,
        reason,
        key: cn_reconcile_key(id, version, &nonce),
    }));
    let mut f = recon_failed;
    f.set(None);
    let mut m = notice;
    m.set(None);
}

#[allow(clippy::too_many_arguments)]
fn begin_rt_request(
    ful_sig: Signal<String>,
    ver_sig: Signal<String>,
    date_sig: Signal<String>,
    reason_sig: Signal<String>,
    line_sig: Signal<String>,
    qty_sig: Signal<String>,
    goods_sig: Signal<String>,
    cond_sig: Signal<String>,
    note_sig: Signal<String>,
    qual_sig: Signal<String>,
    lot_sig: Signal<String>,
    lot_qty_sig: Signal<String>,
    req_attempt: Signal<Option<RtReqAttempt>>,
    req_failed: Signal<Option<SalesError>>,
    notice: Signal<Option<String>>,
) {
    if req_attempt.read().is_some() {
        return;
    }
    let goods = goods_sig.read().as_str() == "goods";
    let (fulfillment_id, input) = match rt_request_input(
        &ful_sig.read(),
        &ver_sig.read(),
        &date_sig.read(),
        &reason_sig.read(),
        &line_sig.read(),
        &qty_sig.read(),
        goods,
        &cond_sig.read(),
        &note_sig.read(),
        &qual_sig.read(),
        &lot_sig.read(),
        &lot_qty_sig.read(),
    ) {
        Ok(held) => held,
        Err(message) => {
            let mut f = req_failed;
            f.set(Some(SalesError::Invalid(message)));
            return;
        }
    };
    let Some(nonce) = mint_nonce() else {
        let mut f = req_failed;
        f.set(Some(SalesError::Unavailable(SECURE_KEY_TEXT.to_owned())));
        return;
    };
    let mut a = req_attempt;
    a.set(Some(RtReqAttempt {
        key: rt_request_key(&fulfillment_id, input.expected_version, &nonce),
        input,
        fulfillment_id,
    }));
    let mut f = req_failed;
    f.set(None);
    let mut m = notice;
    m.set(None);
}

fn begin_rt_decide(
    act: RtAct,
    id_sig: Signal<String>,
    ver_sig: Signal<String>,
    reason_sig: Signal<String>,
    dec_attempt: Signal<Option<RtDecideAttempt>>,
    dec_failed: Signal<Option<SalesError>>,
    notice: Signal<Option<String>>,
) {
    if dec_attempt.read().is_some() {
        return;
    }
    let id = id_sig.read().trim().to_owned();
    if !rt_id_ok(&id) {
        let mut f = dec_failed;
        f.set(Some(SalesError::Invalid(
            "Enter the customer return ID.".to_owned(),
        )));
        return;
    }
    let (version, reason) = match rt_decide_input(&ver_sig.read(), &reason_sig.read()) {
        Ok(held) => held,
        Err(message) => {
            let mut f = dec_failed;
            f.set(Some(SalesError::Invalid(message)));
            return;
        }
    };
    let Some(nonce) = mint_nonce() else {
        let mut f = dec_failed;
        f.set(Some(SalesError::Unavailable(SECURE_KEY_TEXT.to_owned())));
        return;
    };
    let mut a = dec_attempt;
    a.set(Some(RtDecideAttempt {
        key: rt_decide_key(&id, act, version, &nonce),
        id,
        act,
        version,
        reason,
    }));
    let mut f = dec_failed;
    f.set(None);
    let mut m = notice;
    m.set(None);
}

fn begin_rt_complete(
    id_sig: Signal<String>,
    ver_sig: Signal<String>,
    gain_sig: Signal<String>,
    loss_sig: Signal<String>,
    cmp_attempt: Signal<Option<RtCompleteAttempt>>,
    cmp_failed: Signal<Option<SalesError>>,
    notice: Signal<Option<String>>,
) {
    if cmp_attempt.read().is_some() {
        return;
    }
    let id = id_sig.read().trim().to_owned();
    if !rt_id_ok(&id) {
        let mut f = cmp_failed;
        f.set(Some(SalesError::Invalid(
            "Enter the customer return ID.".to_owned(),
        )));
        return;
    }
    let (version, gain, loss) =
        match rt_complete_input(&ver_sig.read(), &gain_sig.read(), &loss_sig.read()) {
            Ok(held) => held,
            Err(message) => {
                let mut f = cmp_failed;
                f.set(Some(SalesError::Invalid(message)));
                return;
            }
        };
    let Some(nonce) = mint_nonce() else {
        let mut f = cmp_failed;
        f.set(Some(SalesError::Unavailable(SECURE_KEY_TEXT.to_owned())));
        return;
    };
    let mut a = cmp_attempt;
    a.set(Some(RtCompleteAttempt {
        key: rt_complete_key(&id, version, &nonce),
        id,
        version,
        fx_gain_account_id: gain,
        fx_loss_account_id: loss,
    }));
    let mut f = cmp_failed;
    f.set(None);
    let mut m = notice;
    m.set(None);
}

#[allow(clippy::too_many_arguments)]
fn begin_st_settle(
    invoice: &StInvoice,
    ver_sig: Signal<String>,
    date_sig: Signal<String>,
    amount_sig: Signal<String>,
    ref_sig: Signal<String>,
    period_sig: Signal<String>,
    bank_sig: Signal<String>,
    slip_sig: Signal<String>,
    attach_sig: Signal<String>,
    st_attempt: Signal<Option<StAttempt>>,
    st_failed: Signal<Option<SalesError>>,
    notice: Signal<Option<String>>,
) {
    if st_attempt.read().is_some() {
        return;
    }
    let input = match st_settle_input(
        &invoice.invoice_date,
        invoice.outstanding_minor,
        &ver_sig.read(),
        &date_sig.read(),
        &amount_sig.read(),
        &ref_sig.read(),
        &period_sig.read(),
        &bank_sig.read(),
        &slip_sig.read(),
        &attach_sig.read(),
    ) {
        Ok(held) => held,
        Err(message) => {
            let mut f = st_failed;
            f.set(Some(SalesError::Invalid(message)));
            return;
        }
    };
    let Some(nonce) = mint_nonce() else {
        let mut f = st_failed;
        f.set(Some(SalesError::Unavailable(SECURE_KEY_TEXT.to_owned())));
        return;
    };
    let mut a = st_attempt;
    a.set(Some(StAttempt {
        key: st_key(&invoice.id, input.expected_version, &nonce),
        id: invoice.id.clone(),
        input,
    }));
    let mut f = st_failed;
    f.set(None);
    let mut m = notice;
    m.set(None);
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
        key: invoice_key(&done.fulfillment_id, NEW_FULFILLMENT_VERSION, &nonce),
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
    if !(1..=MAX_SAFE_VERSION).contains(&version) {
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
fn begin_delivery(
    qty_map: Signal<HashMap<String, String>>,
    lot_map: Signal<HashMap<String, String>>,
    lot_qty_map: Signal<HashMap<String, String>>,
    reason_sig: Signal<String>,
    date_sig: Signal<String>,
    dl_attempt: Signal<Option<DlAttempt>>,
    dl_failed: Signal<Option<SalesError>>,
    notice: Signal<Option<String>>,
    order_id: &str,
    version: i64,
    order_date: &str,
    line_id: &str,
    unit: &str,
    remaining: i64,
) {
    if dl_attempt.read().is_some() {
        return;
    }
    let fail = |message: String| {
        let mut f = dl_failed;
        f.set(Some(SalesError::Invalid(message)));
    };
    if !(1..=MAX_SAFE_VERSION).contains(&version) {
        fail("Reload the record before delivering goods.".to_owned());
        return;
    }
    let qty_text = qty_map.read().get(line_id).cloned().unwrap_or_default();
    let lot_text = lot_map.read().get(line_id).cloned().unwrap_or_default();
    let lot_qty_text = lot_qty_map.read().get(line_id).cloned().unwrap_or_default();
    let date_text = date_sig.read().trim().to_owned();
    let reason_text = reason_sig.read().trim().to_owned();
    let form = match dl_form_input(
        order_date,
        &date_text,
        &reason_text,
        &qty_text,
        &lot_text,
        &lot_qty_text,
        unit,
        remaining,
        line_id,
    ) {
        Ok(held) => held,
        Err(message) => {
            fail(message);
            return;
        }
    };
    let Some(nonce) = mint_nonce() else {
        let mut f = dl_failed;
        f.set(Some(SalesError::Unavailable(SECURE_KEY_TEXT.to_owned())));
        return;
    };
    let mut a = dl_attempt;
    a.set(Some(DlAttempt {
        id: order_id.to_owned(),
        version,
        date: form.date,
        reason: form.reason,
        lines: vec![form.line],
        key: dl_key(order_id, version, &nonce),
    }));
    let mut f = dl_failed;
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
    if !(1..=MAX_SAFE_VERSION).contains(&version) {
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
    dl_qty: Signal<HashMap<String, String>>,
    dl_lot: Signal<HashMap<String, String>>,
    dl_lot_qty: Signal<HashMap<String, String>>,
    dl_reason: Signal<String>,
    dl_date: Signal<String>,
    dl_attempt: Signal<Option<DlAttempt>>,
    dl_failed: Signal<Option<SalesError>>,
    dl_busy: bool,
    retry_dl: Callback<()>,
    inv_due: Signal<String>,
    inv_attempt: Signal<Option<InvAttempt>>,
    inv_failed: Signal<Option<SalesError>>,
    inv_busy: bool,
    retry_inv: Callback<()>,
    done_ful: Signal<Option<DoneFul>>,
    ed_form: Signal<DocEditorForm>,
    ed_attempt: Signal<Option<DocAttempt>>,
    ed_failed: Signal<Option<SalesError>>,
    ed_notice: Signal<Option<String>>,
    ed_busy: bool,
    retry_ed: Callback<()>,
    cx_attempt: Signal<Option<CxAttempt>>,
    cx_failed: Signal<Option<SalesError>>,
    cx_busy: bool,
    retry_cx: Callback<()>,
    cn_note: Signal<String>,
    cn_attempt: Signal<Option<CnAttempt>>,
    cn_failed: Signal<Option<SalesError>>,
    cn_busy: bool,
    retry_cn: Callback<()>,
    ed_options: Option<&EdView>,
    ed_options_error: Option<&SalesError>,
    retry_ed_options: Callback<()>,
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
    let reason_id = format!("sal-reason-{}", clean_key_id(&doc.id));
    let reason_hint = format!("sal-reason-hint-{}", clean_key_id(&doc.id));
    let reason_label = if needs_reason {
        "Reason (required for approval)"
    } else {
        "Reason (optional)"
    };
    let reason_bad = reason_invalid(needs_reason, &reason_text);
    let reason_by = if needs_reason {
        reason_hint.as_str()
    } else {
        ""
    };
    let held = busy && got_failed.as_ref().is_some_and(held_retry);
    let any_busy = busy || res_busy || ful_busy || dl_busy || inv_busy || cx_busy || cn_busy;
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
    let show_invoice = kind == "sales" && got_done.as_ref().is_some_and(|done| done.id == doc.id);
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
    let cn_note_text = cn_note.read().clone();
    let got_cn_failed = cn_failed.read().clone();
    let cn_held = cn_busy && got_cn_failed.as_ref().is_some_and(held_retry);
    let on_cn_queue = got_done.clone().map(|done| {
        Callback::new(move |_: ()| {
            begin_cn_queue(cn_note, cn_attempt, cn_failed, notice, &done);
        })
    });
    let show_dl = dl_show(kind, detail);
    let dl_qty_values = dl_qty.read().clone();
    let dl_lot_values = dl_lot.read().clone();
    let dl_lot_qty_values = dl_lot_qty.read().clone();
    let dl_reason_text = dl_reason.read().clone();
    let dl_date_text = dl_date.read().clone();
    let got_dl_failed = dl_failed.read().clone();
    let dl_held = dl_busy && got_dl_failed.as_ref().is_some_and(held_retry);
    let dl_rows: Vec<(
        String,
        String,
        String,
        String,
        String,
        String,
        Callback<String>,
        Callback<String>,
        Callback<String>,
        Callback<()>,
    )> = detail
        .lines
        .iter()
        .filter(|line| line.item_type == "stock" && remaining_milli(line) > 0)
        .map(|line| {
            let row = line_row(line, &doc.currency);
            let sub = format!(
                "{} · unfulfilled {} {}",
                row.sub,
                qty_text(remaining_milli(line)),
                line.unit
            );
            let qty_value = dl_qty_values.get(&line.id).cloned().unwrap_or_default();
            let lot_value = dl_lot_values.get(&line.id).cloned().unwrap_or_default();
            let lot_qty_value = dl_lot_qty_values.get(&line.id).cloned().unwrap_or_default();
            let left = remaining_milli(line);
            let on_order = order_id.clone();
            let on_line = line.id.clone();
            let on_unit = line.unit.clone();
            let on_date = order_date_text.clone();
            let qkey = line.id.clone();
            let on_qty = Callback::new(move |value: String| {
                let mut m = dl_qty;
                let mut next = (*m.read()).clone();
                next.insert(qkey.clone(), value);
                m.set(next);
            });
            let lkey = line.id.clone();
            let on_lot = Callback::new(move |value: String| {
                let mut m = dl_lot;
                let mut next = (*m.read()).clone();
                next.insert(lkey.clone(), value);
                m.set(next);
            });
            let lqkey = line.id.clone();
            let on_lot_qty = Callback::new(move |value: String| {
                let mut m = dl_lot_qty;
                let mut next = (*m.read()).clone();
                next.insert(lqkey.clone(), value);
                m.set(next);
            });
            let on_deliver = Callback::new(move |_: ()| {
                begin_delivery(
                    dl_qty, dl_lot, dl_lot_qty, dl_reason, dl_date, dl_attempt, dl_failed, notice,
                    &on_order, version, &on_date, &on_line, &on_unit, left,
                );
            });
            (
                line.id.clone(),
                row.title,
                sub,
                qty_value,
                lot_value,
                lot_qty_value,
                on_qty,
                on_lot,
                on_lot_qty,
                on_deliver,
            )
        })
        .collect();
    let show_cx = cx_can_cancel(kind, detail);
    let got_cx_failed = cx_failed.read().clone();
    let cx_held = cx_busy && got_cx_failed.as_ref().is_some_and(held_retry);
    let cx_order = doc.id.clone();
    let on_cx_cancel = Callback::new(move |_: ()| {
        begin_cx_cancel(cx_attempt, cx_failed, notice, &cx_order, version);
    });
    let got_ed_failed = ed_failed.read().clone();
    let write_denied = write_denied(&[
        &got_failed,
        &got_res_failed,
        &got_ful_failed,
        &got_dl_failed,
        &got_inv_failed,
        &got_cn_failed,
        &got_cx_failed,
        &got_ed_failed,
    ]);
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
                label { class: "sal-label", r#for: "{reason_id}",
                    "{reason_label}"
                    textarea {
                        id: "{reason_id}",
                        class: "sal-input",
                        value: "{reason_text}",
                        rows: "2",
                        placeholder: "Add a reason for this change",
                        aria_label: "Transition reason",
                        aria_invalid: reason_bad,
                        aria_describedby: "{reason_by}",
                        oninput: move |e| {
                            let mut r = reason;
                            r.set(e.value());
                        },
                    }
                }
                if needs_reason {
                    p { class: "sal-hint", id: "{reason_hint}", "Approval requires a discount reason of at least 5 characters." }
                }
                p { class: "sal-hint", "Your permission is checked again when each change is recorded." }
                div { class: "sal-action-row",
                    for (act, aid) in action_ids {
                        button {
                            key: "{act.as_str()}",
                            class: "sal-btn",
                            disabled: any_busy || write_denied || (act == Action::Approve && !approve_ok),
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
        if show_cx {
            section { class: "sal-actions", aria_label: "Cancel confirmed order",
                h3 { class: "sal-h3", "Cancel confirmed order" }
                p { class: "sal-hint", "Cancelling a confirmed sales order uses the current order version (v{version}). A different manager with approval permission must cancel, and the order must have no fulfilments. Your permission is checked again when it is recorded." }
                button {
                    class: "sal-btn",
                    disabled: any_busy || write_denied,
                    aria_label: "Cancel sales order",
                    onclick: move |_| on_cx_cancel.call(()),
                    "Cancel sales order"
                }
                if cx_busy && got_cx_failed.is_none() {
                    p { class: "sal-muted", role: "status", "Working…" }
                }
                if cx_held {
                    p { class: "sal-hint", "{HELD_TEXT}" }
                }
                if let Some(error) = &got_cx_failed {
                    { fail_block(error, retry_cx) }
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
                                    disabled: any_busy || write_denied,
                                    aria_label: "Reserve stock for {title}",
                                    onclick: move |_| on_reserve.call(()),
                                    "Reserve"
                                }
                                button {
                                    class: "sal-btn sal-btn-ghost",
                                    disabled: any_busy || write_denied,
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
        if show_dl {
            section { class: "sal-actions", aria_label: "Deliver goods",
                h3 { class: "sal-h3", "Deliver goods" }
                p { class: "sal-hint", "Delivering stock uses the current order version (v{version}). Each delivery increases the version and the record reloads. For a lot-tracked product enter the lot ID and quantity from the warehouse label; leave both blank for an untracked product. Service lines complete separately below. Your permission is checked again when it is recorded." }
                label { class: "sal-label",
                    "Delivery date"
                    input {
                        class: "sal-input sal-res-qty",
                        value: "{dl_date_text}",
                        r#type: "date",
                        aria_label: "Delivery date",
                        oninput: move |e| {
                            let mut d = dl_date;
                            d.set(e.value());
                        },
                    }
                }
                label { class: "sal-label",
                    "Delivery note (optional)"
                    input {
                        class: "sal-input",
                        value: "{dl_reason_text}",
                        aria_label: "Delivery note",
                        placeholder: "Carrier reference or receiving note",
                        oninput: move |e| {
                            let mut n = dl_reason;
                            n.set(e.value());
                        },
                    }
                }
                if dl_rows.is_empty() {
                    p { class: "sal-muted", "All stock lines are delivered." }
                }
                div { class: "sal-rows",
                    for (row_id, title, sub, qty_value, lot_value, lot_qty_value, on_qty, on_lot, on_lot_qty, on_deliver) in dl_rows {
                        div {
                            key: "{row_id}",
                            class: "sal-line",
                            span {
                                span { class: "sal-row-title", "{title}" }
                                span { class: "sal-row-sub", "{sub}" }
                            }
                            div { class: "sal-res-row",
                                label { class: "sal-res-label", r#for: "sal-dl-qty-{row_id}", "Delivered quantity" }
                                input {
                                    id: "sal-dl-qty-{row_id}",
                                    class: "sal-input sal-res-qty",
                                    value: "{qty_value}",
                                    inputmode: "decimal",
                                    aria_label: "Delivered quantity for {title}",
                                    oninput: move |e| on_qty.call(e.value()),
                                }
                                label { class: "sal-res-label", r#for: "sal-dl-lot-{row_id}", "Lot ID (tracked only)" }
                                input {
                                    id: "sal-dl-lot-{row_id}",
                                    class: "sal-input sal-res-qty",
                                    value: "{lot_value}",
                                    aria_label: "Lot ID for {title}",
                                    oninput: move |e| on_lot.call(e.value()),
                                }
                                label { class: "sal-res-label", r#for: "sal-dl-lotqty-{row_id}", "Lot quantity" }
                                input {
                                    id: "sal-dl-lotqty-{row_id}",
                                    class: "sal-input sal-res-qty",
                                    value: "{lot_qty_value}",
                                    inputmode: "decimal",
                                    aria_label: "Lot quantity for {title}",
                                    oninput: move |e| on_lot_qty.call(e.value()),
                                }
                                button {
                                    class: "sal-btn",
                                    disabled: any_busy || write_denied,
                                    aria_label: "Deliver goods for {title}",
                                    onclick: move |_| on_deliver.call(()),
                                    "Deliver goods"
                                }
                            }
                        }
                    }
                }
                if dl_busy && got_dl_failed.is_none() {
                    p { class: "sal-muted", role: "status", "Working…" }
                }
                if dl_held {
                    p { class: "sal-hint", "{HELD_TEXT}" }
                }
                if let Some(error) = &got_dl_failed {
                    { fail_block(error, retry_dl) }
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
                                    disabled: any_busy || write_denied,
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
                    disabled: any_busy || write_denied,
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
        if show_invoice {
            section { class: "sal-actions", aria_label: "Notify customer",
                h3 { class: "sal-h3", "Notify customer" }
                p { class: "sal-hint", "Queues a delivery update for this completion. The customer must have a verified email with granted consent and a sandbox or live adapter configured; your permission is checked again when it is recorded." }
                label { class: "sal-label",
                    "Delivery update"
                    input {
                        class: "sal-input",
                        value: "{cn_note_text}",
                        aria_label: "Customer notification note",
                        placeholder: "Carrier reference, delivery window, or receiving update",
                        oninput: move |e| {
                            let mut n = cn_note;
                            n.set(e.value());
                        },
                    }
                }
                button {
                    class: "sal-btn",
                    disabled: any_busy || write_denied,
                    aria_label: "Queue customer notification",
                    onclick: move |_| {
                        if let Some(cb) = &on_cn_queue {
                            cb.call(());
                        }
                    },
                    "Queue customer notification"
                }
                if cn_busy && got_cn_failed.is_none() {
                    p { class: "sal-muted", role: "status", "Working…" }
                }
                if cn_held {
                    p { class: "sal-hint", "{HELD_TEXT}" }
                }
                if let Some(error) = &got_cn_failed {
                    { fail_block(error, retry_cn) }
                }
            }
        }
        if doc_can_edit(detail) && !write_denied {
            {doc_edit_elements(
                detail,
                kind,
                ed_form,
                ed_attempt,
                ed_failed,
                ed_notice,
                ed_busy || any_busy,
                retry_ed,
                ed_options,
                ed_options_error,
                retry_ed_options,
            )}
        }
        if let Some(text) = &got_notice {
            p { class: "sal-notice", role: "status", "{text}" }
        }
        if let Some(error) = &got_failed {
            { fail_block(error, retry_send) }
        }
        if write_denied {
            if let Some(error) = &got_ed_failed {
                { fail_block(error, retry_ed) }
            }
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

fn home_tile<T>(value: View<T>, of: impl Fn(&T) -> (String, String)) -> (String, String) {
    match value {
        View::Wait => ("…".to_owned(), "Loading".to_owned()),
        View::Fail(error) => ("!".to_owned(), error_line(error)),
        View::Ready(held) => of(held),
    }
}

pub fn home_tile_retryable<T>(value: &View<T>) -> bool {
    match value {
        View::Fail(error) => retryable(error),
        _ => false,
    }
}

fn home_slug_error(error: &SalesError) -> bool {
    match error {
        SalesError::Invalid(message) => message.trim().starts_with("holding slug"),
        _ => false,
    }
}

fn home_block(error: &SalesError, retry: Callback<()>) -> Element {
    if matches!(error, SalesError::Forbidden | SalesError::Unauthorized) {
        return fail_block(error, retry);
    }
    rsx! {
        div { class: "sal-load-error",
            p { class: "sal-error", role: "alert", "{error_line(error)}" }
            button {
                class: "sal-btn sal-btn-ghost",
                onclick: move |_| retry.call(()),
                "Try again"
            }
        }
    }
}

pub fn home_blocker(errors: &[Option<&SalesError>]) -> Option<SalesError> {
    let held: Vec<&SalesError> = errors.iter().copied().flatten().collect();
    if held
        .iter()
        .any(|error| matches!(**error, SalesError::Unauthorized))
    {
        return Some(SalesError::Unauthorized);
    }
    if held.iter().any(|error| home_slug_error(error)) {
        return Some(SalesError::Invalid(
            "Sales is unavailable in this workspace. Refresh and try again.".to_owned(),
        ));
    }
    let denied = |index: usize| {
        matches!(
            errors.get(index).and_then(|held| *held),
            Some(SalesError::Forbidden | SalesError::NotFound)
        )
    };
    if denied(0) && denied(1) {
        let forbidden = [0, 1].iter().any(|&index| {
            matches!(
                errors.get(index).and_then(|held| *held),
                Some(SalesError::Forbidden)
            )
        });
        if forbidden {
            return Some(SalesError::Forbidden);
        }
        return Some(SalesError::NotFound);
    }
    None
}

pub fn home_today_tile(view: &TdView) -> (String, String) {
    let caption = if view.unavailable.is_empty() {
        "Your open tasks".to_owned()
    } else {
        "Your open tasks · some sources unavailable".to_owned()
    };
    (view.items.len().to_string(), caption)
}

pub fn home_followup_tile(view: &FuView) -> (String, String) {
    let open = view
        .items
        .iter()
        .filter(|item| item.status == "open")
        .count();
    let caption = if view.can_manage {
        "Open follow-ups · team".to_owned()
    } else {
        "Open follow-ups".to_owned()
    };
    (open.to_string(), caption)
}

pub fn home_pricing_tile(workspace: &PriceWorkspace) -> (String, String) {
    let active = workspace
        .lists
        .iter()
        .filter(|list| list.status == "active")
        .count();
    (
        workspace.lists.len().to_string(),
        format!("{active} active"),
    )
}

pub fn home_service_tile(view: &SvcView) -> (String, String) {
    if !view.available {
        return (
            "!".to_owned(),
            view.unavailable_reason
                .clone()
                .unwrap_or_else(|| "Service catalogue unavailable".to_owned()),
        );
    }
    (
        view.products.len().to_string(),
        "Catalogue services".to_owned(),
    )
}

pub fn home_pipeline_tile(view: &PlView) -> (String, String) {
    let opportunities = view
        .items
        .iter()
        .filter(|item| item.stage.is_some())
        .count();
    (
        view.items.len().to_string(),
        format!("{opportunities} opportunities"),
    )
}

#[derive(Clone)]
struct SalPort(Arc<dyn SalesPort>);

impl PartialEq for SalPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub fn scope_key(holding_slug: &str, port: &Arc<dyn SalesPort>) -> String {
    let ptr = Arc::as_ptr(port) as *const () as usize;
    format!("{holding_slug}\u{1f}{ptr:x}")
}

#[allow(non_snake_case)]
pub fn SalesHome(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    let scope = scope_key(&holding_slug, &port);
    rsx! {
        SalesHomeBodyView { key: "{scope}", port: SalPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn SalesHomeBodyView(port: SalPort, holding_slug: String) -> Element {
    sales_home_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn sales_home_body(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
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
    let third = port.clone();
    let today_filters = TdFilters {
        kind: "all".to_owned(),
        owner: "mine".to_owned(),
        status: "open".to_owned(),
        search: String::new(),
        order_id: None,
    };
    let today = use_resource(move || {
        let p = third.clone();
        let filters = today_filters.clone();
        async move { p.sales_today(&filters).await }
    });
    let fourth = port.clone();
    let followups = use_resource(move || {
        let p = fourth.clone();
        async move { p.followup_workspace(None).await }
    });
    let fifth = port.clone();
    let pricing = use_resource(move || {
        let p = fifth.clone();
        async move { p.pricing_workspace().await }
    });
    let sixth = port.clone();
    let services = use_resource(move || {
        let p = sixth.clone();
        async move { p.service_view().await }
    });
    let seventh = port.clone();
    let pipeline_filters = PlFilters {
        search: String::new(),
        stage: None,
        cursor: None,
    };
    let pipeline = use_resource(move || {
        let p = seventh.clone();
        let filters = pipeline_filters.clone();
        async move { p.sales_pipeline(&filters).await }
    });
    let retry_quotes = Callback::new(move |_: ()| {
        let mut r = quotes;
        r.restart();
    });
    let retry_orders = Callback::new(move |_: ()| {
        let mut r = orders;
        r.restart();
    });
    let retry_today = Callback::new(move |_: ()| {
        let mut r = today;
        r.restart();
    });
    let retry_followups = Callback::new(move |_: ()| {
        let mut r = followups;
        r.restart();
    });
    let retry_pricing = Callback::new(move |_: ()| {
        let mut r = pricing;
        r.restart();
    });
    let retry_services = Callback::new(move |_: ()| {
        let mut r = services;
        r.restart();
    });
    let retry_pipeline = Callback::new(move |_: ()| {
        let mut r = pipeline;
        r.restart();
    });
    let retry_all = Callback::new(move |_: ()| {
        let mut r = quotes;
        r.restart();
        let mut r = orders;
        r.restart();
        let mut r = today;
        r.restart();
        let mut r = followups;
        r.restart();
        let mut r = pricing;
        r.restart();
        let mut r = services;
        r.restart();
        let mut r = pipeline;
        r.restart();
    });
    let got_quotes = quotes.read();
    let quo_retry = home_tile_retryable(&view((*got_quotes).as_ref()));
    let (quo_value, quo_caption) = tile(view((*got_quotes).as_ref()), |page: &DocPage| {
        (page.items.len(), page.next_cursor.is_some())
    });
    let got_orders = orders.read();
    let ord_retry = home_tile_retryable(&view((*got_orders).as_ref()));
    let (ord_value, ord_caption) = tile(view((*got_orders).as_ref()), |page: &DocPage| {
        (page.items.len(), page.next_cursor.is_some())
    });
    let got_today = today.read();
    let today_retry = home_tile_retryable(&view((*got_today).as_ref()));
    let (today_value, today_caption) = home_tile(view((*got_today).as_ref()), home_today_tile);
    let got_followups = followups.read();
    let fol_retry = home_tile_retryable(&view((*got_followups).as_ref()));
    let (fol_value, fol_caption) = home_tile(view((*got_followups).as_ref()), home_followup_tile);
    let got_pricing = pricing.read();
    let pri_retry = home_tile_retryable(&view((*got_pricing).as_ref()));
    let (pri_value, pri_caption) = home_tile(view((*got_pricing).as_ref()), home_pricing_tile);
    let got_services = services.read();
    let svc_retry = home_tile_retryable(&view((*got_services).as_ref()));
    let (svc_value, svc_caption) = home_tile(view((*got_services).as_ref()), home_service_tile);
    let got_pipeline = pipeline.read();
    let pl_retry = home_tile_retryable(&view((*got_pipeline).as_ref()));
    let (pl_value, pl_caption) = home_tile(view((*got_pipeline).as_ref()), home_pipeline_tile);
    let blocked = home_blocker(&[
        (*got_quotes).as_ref().and_then(|held| held.as_ref().err()),
        (*got_orders).as_ref().and_then(|held| held.as_ref().err()),
        (*got_today).as_ref().and_then(|held| held.as_ref().err()),
        (*got_followups).as_ref().and_then(|held| held.as_ref().err()),
        (*got_pricing).as_ref().and_then(|held| held.as_ref().err()),
        (*got_services).as_ref().and_then(|held| held.as_ref().err()),
        (*got_pipeline).as_ref().and_then(|held| held.as_ref().err()),
    ]);
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head("Sales home", &holding_slug)}
            if let Some(error) = &blocked {
                {home_block(error, retry_all)}
            }
            if blocked.is_none() {
            section { class: "sal-tiles", aria_label: "Sales summary",
                div { class: "sal-tile",
                    span { class: "sal-tile-label", "Quotations" }
                    span { class: "sal-tile-value", "{quo_value}" }
                    span { class: "sal-tile-caption", "{quo_caption}" }
                    if quo_retry {
                        button {
                            class: "sal-btn sal-btn-ghost",
                            aria_label: "Retry quotations",
                            onclick: move |_| retry_quotes.call(()),
                            "Try again"
                        }
                    }
                }
                div { class: "sal-tile",
                    span { class: "sal-tile-label", "Sales orders" }
                    span { class: "sal-tile-value", "{ord_value}" }
                    span { class: "sal-tile-caption", "{ord_caption}" }
                    if ord_retry {
                        button {
                            class: "sal-btn sal-btn-ghost",
                            aria_label: "Retry sales orders",
                            onclick: move |_| retry_orders.call(()),
                            "Try again"
                        }
                    }
                }
                div { class: "sal-tile",
                    span { class: "sal-tile-label", "Today" }
                    span { class: "sal-tile-value", "{today_value}" }
                    span { class: "sal-tile-caption", "{today_caption}" }
                    if today_retry {
                        button {
                            class: "sal-btn sal-btn-ghost",
                            aria_label: "Retry today",
                            onclick: move |_| retry_today.call(()),
                            "Try again"
                        }
                    }
                }
                div { class: "sal-tile",
                    span { class: "sal-tile-label", "Follow-ups" }
                    span { class: "sal-tile-value", "{fol_value}" }
                    span { class: "sal-tile-caption", "{fol_caption}" }
                    if fol_retry {
                        button {
                            class: "sal-btn sal-btn-ghost",
                            aria_label: "Retry follow-ups",
                            onclick: move |_| retry_followups.call(()),
                            "Try again"
                        }
                    }
                }
                div { class: "sal-tile",
                    span { class: "sal-tile-label", "Pricing" }
                    span { class: "sal-tile-value", "{pri_value}" }
                    span { class: "sal-tile-caption", "{pri_caption}" }
                    if pri_retry {
                        button {
                            class: "sal-btn sal-btn-ghost",
                            aria_label: "Retry pricing",
                            onclick: move |_| retry_pricing.call(()),
                            "Try again"
                        }
                    }
                }
                div { class: "sal-tile",
                    span { class: "sal-tile-label", "Services" }
                    span { class: "sal-tile-value", "{svc_value}" }
                    span { class: "sal-tile-caption", "{svc_caption}" }
                    if svc_retry {
                        button {
                            class: "sal-btn sal-btn-ghost",
                            aria_label: "Retry services",
                            onclick: move |_| retry_services.call(()),
                            "Try again"
                        }
                    }
                }
                div { class: "sal-tile",
                    span { class: "sal-tile-label", "Pipeline" }
                    span { class: "sal-tile-value", "{pl_value}" }
                    span { class: "sal-tile-caption", "{pl_caption}" }
                    if pl_retry {
                        button {
                            class: "sal-btn sal-btn-ghost",
                            aria_label: "Retry pipeline",
                            onclick: move |_| retry_pipeline.call(()),
                            "Try again"
                        }
                    }
                }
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
            let tag = (q.clone(), st.clone());
            let result = if kind == "quote" {
                p.list_quotes_filtered(None, &q, status).await
            } else {
                p.list_orders_filtered(None, &q, status).await
            };
            (tag, result)
        }
    });
    let picked = use_signal(|| None::<String>);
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
                        (q.clone(), st.clone(), c.clone()),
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
        let now_q = applied_q.read().clone();
        let now_st = applied_status.read().clone();
        let page = match current_view((*list.read()).as_ref(), &(now_q, now_st)) {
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
        let Some(Some((came_tag, result))) = outcome else {
            return;
        };
        let want_tag = (
            applied_q.read().clone(),
            applied_status.read().clone(),
            current.clone(),
        );
        if came_tag != want_tag {
            return;
        }
        let mut m = more_for;
        m.set(None);
        match result {
            Ok(page) => {
                let now_q = applied_q.read().clone();
                let now_st = applied_status.read().clone();
                let first_docs = match current_view((*list.read()).as_ref(), &(now_q, now_st)) {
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
            let result = match &want {
                Some(id) if kind == "quote" => p.get_quote_detail(id).await,
                Some(id) => p.get_order_detail(id).await,
                None => Ok(None),
            };
            (want, result)
        }
    });
    let ninth = port.clone();
    let ed_opts = use_resource(move || {
        let p = ninth.clone();
        async move { p.editor_options().await }
    });
    let retry_ed_opts = Callback::new(move |_: ()| {
        let mut r = ed_opts;
        r.restart();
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
    let dl_qty = use_signal(HashMap::<String, String>::new);
    let dl_lot = use_signal(HashMap::<String, String>::new);
    let dl_lot_qty = use_signal(HashMap::<String, String>::new);
    let dl_reason = use_signal(String::new);
    let dl_date = use_signal(|| now_ms().and_then(today_text).unwrap_or_default());
    let dl_attempt = use_signal(|| None::<DlAttempt>);
    let dl_failed = use_signal(|| None::<SalesError>);
    let inv_due = use_signal(String::new);
    let inv_attempt = use_signal(|| None::<InvAttempt>);
    let inv_failed = use_signal(|| None::<SalesError>);
    let done_ful = use_signal(|| None::<DoneFul>);
    let ed_form = use_signal(doc_blank_form);
    let ed_attempt = use_signal(|| None::<DocAttempt>);
    let ed_failed = use_signal(|| None::<SalesError>);
    let ed_notice = use_signal(|| None::<String>);
    let cx_attempt = use_signal(|| None::<CxAttempt>);
    let cx_failed = use_signal(|| None::<SalesError>);
    let cn_note = use_signal(String::new);
    let cn_attempt = use_signal(|| None::<CnAttempt>);
    let cn_failed = use_signal(|| None::<SalesError>);
    let c_form = use_signal(doc_new_form);
    let c_attempt = use_signal(|| None::<DocAttempt>);
    let c_failed = use_signal(|| None::<SalesError>);
    let c_notice = use_signal(|| None::<String>);
    let pick_seen = use_signal(|| None::<String>);
    use_effect(move || {
        let now = picked.read().clone();
        let seen_now = pick_seen.read().clone();
        if now == seen_now {
            return;
        }
        let mut seen = pick_seen;
        seen.set(now);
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
        let mut ff2 = ful_failed;
        ff2.set(None);
        let mut fq = ful_qty;
        fq.set(HashMap::new());
        let mut fnote = ful_note;
        fnote.set(String::new());
        let mut dq = dl_qty;
        dq.set(HashMap::new());
        let mut dlot = dl_lot;
        dlot.set(HashMap::new());
        let mut dlq = dl_lot_qty;
        dlq.set(HashMap::new());
        let mut dr = dl_reason;
        dr.set(String::new());
        let mut ivf = inv_failed;
        ivf.set(None);
        let mut df = done_ful;
        df.set(None);
        let mut idu = inv_due;
        idu.set(String::new());
        let mut cn = cn_note;
        cn.set(String::new());
        let mut ef = ed_failed;
        ef.set(None);
        let mut en = ed_notice;
        en.set(None);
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
        let same = same_selection(&current.id, &picked.read());
        if !outcome_applies(&result, same) {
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
        let same = same_selection(&current.id, &picked.read());
        if !outcome_applies(&result, same) {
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
        let same = same_selection(&current.id, &picked.read());
        if !outcome_applies(&result, same) {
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
    let sixth_dl = port.clone();
    let dlrun = use_resource(move || {
        let p = sixth_dl.clone();
        async move {
            let a = dl_attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.deliver_goods(
                        &a.id,
                        a.version,
                        &a.date,
                        a.reason.as_deref(),
                        &a.lines,
                        &a.key,
                    )
                    .await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = dl_attempt.read().clone() else {
            return;
        };
        let outcome = (*dlrun.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        let same = same_selection(&current.id, &picked.read());
        let keep = outcome_keeps_attempt(&result);
        if !outcome_applies(&result, same) {
            let mut a = dl_attempt;
            a.set(None);
            let mut f = dl_failed;
            f.set(None);
            let mut m = notice;
            m.set(None);
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = dl_attempt;
                a.set(None);
                let mut f = dl_failed;
                f.set(None);
                let mut m = notice;
                m.set(Some(dl_text(&receipt)));
                let mut df = done_ful;
                df.set(Some(DoneFul {
                    id: receipt.id.clone(),
                    fulfillment_id: receipt.fulfillment_id.clone(),
                    date: current.date.clone(),
                }));
                let mut idu = inv_due;
                idu.set(String::new());
                let mut q = dl_qty;
                let mut next = (*q.read()).clone();
                let mut l = dl_lot;
                let mut lnext = (*l.read()).clone();
                let mut lq = dl_lot_qty;
                let mut lqnext = (*lq.read()).clone();
                if let Some(first) = current.lines.first() {
                    next.remove(&first.line_id);
                    lnext.remove(&first.line_id);
                    lqnext.remove(&first.line_id);
                }
                q.set(next);
                l.set(lnext);
                lq.set(lqnext);
                let mut r = dl_reason;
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
                if !keep {
                    let mut a = dl_attempt;
                    a.set(None);
                }
                let mut f = dl_failed;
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
        let result = guard_outcome(
            result,
            |receipt| receipt.id == current.id,
            "malformed invoice receipt",
        );
        let same = same_selection(&current.id, &picked.read());
        if !outcome_applies(&result, same) {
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
                let mut f = inv_failed;
                f.set(Some(bad_ack("malformed invoice receipt")));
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
    let seventh_cn = port.clone();
    let cnrun = use_resource(move || {
        let p = seventh_cn.clone();
        async move {
            let a = cn_attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.queue_notification(&a.fulfillment_id, a.version, &a.note, &a.key)
                        .await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = cn_attempt.read().clone() else {
            return;
        };
        let outcome = (*cnrun.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        let same = same_selection(&current.id, &picked.read());
        let keep = outcome_keeps_attempt(&result);
        if !outcome_applies(&result, same) {
            let mut a = cn_attempt;
            a.set(None);
            let mut f = cn_failed;
            f.set(None);
            let mut m = notice;
            m.set(None);
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = cn_attempt;
                a.set(None);
                let mut f = cn_failed;
                f.set(None);
                let mut m = notice;
                m.set(Some(cn_done_text(&receipt)));
                let mut n = cn_note;
                n.set(String::new());
            }
            Err(error) => {
                if !keep {
                    let mut a = cn_attempt;
                    a.set(None);
                }
                let mut f = cn_failed;
                f.set(Some(error));
            }
        }
    });
    let got = list.read();
    let now_q = applied_q.read().clone();
    let now_st = applied_status.read().clone();
    let first_docs = match current_view((*got).as_ref(), &(now_q.clone(), now_st.clone())) {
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
    let list_view_tag = (now_q, now_st);
    let list_error = match current_view((*got).as_ref(), &list_view_tag) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let more_error = more_failed.read().clone();
    let denied = doc_more_denied(more_error.as_ref());
    let rows = visible_rows(list_error.is_some() || denied, &merged);
    let waiting = matches!(
        current_view((*got).as_ref(), &list_view_tag),
        View::Wait
    );
    let want = picked.read().clone();
    let shown_pick = visible_pick(list_error.is_none() && !waiting && !denied, &want);
    let fifth = port.clone();
    let createrun = use_resource(move || {
        let p = fifth.clone();
        async move {
            let a = c_attempt.read().clone();
            match a {
                Some(a) => Some((a.key.clone(), p.create_document(&a.input, &a.key).await)),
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
                let mut m = c_notice;
                m.set(Some(doc_receipt_text(&receipt)));
                let mut cf = c_form;
                cf.set(doc_new_form());
                let mut e = extra;
                e.set(Vec::new());
                let mut t = tail;
                t.set(None);
                let mut mf = more_for;
                mf.set(None);
                let mut mfe = more_failed;
                mfe.set(None);
                let mut l = list;
                l.restart();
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
    let seventh_cx = port.clone();
    let cxrun = use_resource(move || {
        let p = seventh_cx.clone();
        async move {
            let a = cx_attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.cancel_confirmed_order(&a.id, a.version, &a.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = cx_attempt.read().clone() else {
            return;
        };
        let outcome = (*cxrun.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        let result = guard_outcome(
            result,
            |receipt| receipt.id == current.id && receipt.state == "cancelled",
            "malformed cancellation receipt",
        );
        let same = same_selection(&current.id, &picked.read());
        if !outcome_applies(&result, same) {
            let mut a = cx_attempt;
            a.set(None);
            let mut f = cx_failed;
            f.set(None);
            let mut m = notice;
            m.set(None);
            return;
        }
        match result {
            Ok(receipt) if receipt.id == current.id && receipt.state == "cancelled" => {
                let mut a = cx_attempt;
                a.set(None);
                let mut f = cx_failed;
                f.set(None);
                let mut m = notice;
                m.set(Some(cx_text(&receipt)));
                let mut rec = record;
                rec.restart();
            }
            Ok(_) => {
                let mut f = cx_failed;
                f.set(Some(bad_ack("malformed cancellation receipt")));
            }
            Err(error) => {
                if !held_retry(&error) {
                    let mut a = cx_attempt;
                    a.set(None);
                }
                let mut f = cx_failed;
                f.set(Some(error));
            }
        }
    });
    let sixth = port.clone();
    let edrun = use_resource(move || {
        let p = sixth.clone();
        async move {
            let a = ed_attempt.read().clone();
            match a {
                Some(a) => {
                    let key = a.key.clone();
                    let result = match &a.id {
                        Some(id) => p.update_document(id, &a.input, a.version, &a.key).await,
                        None => Err(SalesError::Unavailable("document id is required".into())),
                    };
                    Some((key, result))
                }
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = ed_attempt.read().clone() else {
            return;
        };
        let outcome = (*edrun.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        let same = picked.read().as_deref() == current.id.as_deref();
        if !outcome_applies(&result, same) {
            let mut a = ed_attempt;
            a.set(None);
            let mut f = ed_failed;
            f.set(None);
            let mut m = ed_notice;
            m.set(None);
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = ed_attempt;
                a.set(None);
                let mut f = ed_failed;
                f.set(None);
                let mut m = ed_notice;
                m.set(Some(doc_receipt_text(&receipt)));
                let mut r = record;
                r.restart();
            }
            Err(error) => {
                if !held_retry(&error) {
                    let mut a = ed_attempt;
                    a.set(None);
                }
                let mut f = ed_failed;
                f.set(Some(error));
            }
        }
    });
    use_effect(move || {
        if ed_attempt.read().is_some() {
            return;
        }
        let picked_now = picked.read().clone();
        let detail = match current_view((*record.read()).as_ref(), &picked_now) {
            View::Ready(Some(detail)) => detail.clone(),
            _ => return,
        };
        let want_source = format!("{}:{}", detail.doc.id, detail.version);
        if ed_form.read().source == want_source {
            return;
        }
        let mut f = ed_form;
        f.set(doc_form_of(&detail));
    });
    let busy = (*attempt.read()).is_some();
    let res_busy = (*res_attempt.read()).is_some();
    let ful_busy = (*ful_attempt.read()).is_some();
    let dl_busy = (*dl_attempt.read()).is_some();
    let inv_busy = (*inv_attempt.read()).is_some();
    let ed_busy = (*ed_attempt.read()).is_some();
    let cx_busy = (*cx_attempt.read()).is_some();
    let cn_busy = (*cn_attempt.read()).is_some();
    let c_busy = (*c_attempt.read()).is_some();
    let cmd_busy = busy
        || res_busy
        || ful_busy
        || dl_busy
        || inv_busy
        || ed_busy
        || cx_busy
        || cn_busy
        || c_busy;
    let more_busy = (*more_for.read()).is_some();
    let got_record = record.read();
    let apply_filter = Callback::new(move |_: ()| {
        if attempt.read().is_some()
            || res_attempt.read().is_some()
            || ful_attempt.read().is_some()
            || dl_attempt.read().is_some()
            || inv_attempt.read().is_some()
            || cx_attempt.read().is_some()
            || cn_attempt.read().is_some()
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
        let mut da2 = dl_attempt;
        da2.set(None);
        let mut dfv = dl_failed;
        dfv.set(None);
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
            let mut m = more_for;
            m.set(Some(cursor));
        }
    });
    let show_more = !waiting && list_error.is_none() && more_error.is_none() && more_cursor.is_some();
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
    let retry_ed = Callback::new(move |_: ()| {
        let mut f = ed_failed;
        f.set(None);
        if ed_attempt.read().is_some() {
            let mut r = edrun;
            r.restart();
        } else {
            let mut r = record;
            r.restart();
        }
    });
    let retry_cx = Callback::new(move |_: ()| {
        let mut f = cx_failed;
        f.set(None);
        if cx_attempt.read().is_some() {
            let mut t = cxrun;
            t.restart();
        } else {
            let mut r = record;
            r.restart();
        }
    });
    let retry_cn = Callback::new(move |_: ()| {
        let mut f = cn_failed;
        f.set(None);
        if cn_attempt.read().is_some() {
            let mut t = cnrun;
            t.restart();
        } else {
            let mut r = record;
            r.restart();
        }
    });
    let retry_dl = Callback::new(move |_: ()| {
        let mut f = dl_failed;
        f.set(None);
        if dl_attempt.read().is_some() {
            let mut t = dlrun;
            t.restart();
        } else {
            let mut r = record;
            r.restart();
        }
    });
    let retry_create = Callback::new(move |_: ()| {
        let mut f = c_failed;
        f.set(None);
        if c_attempt.read().is_some() {
            let mut r = createrun;
            r.restart();
        }
    });
    let on_create_doc = Callback::new(move |_: ()| {
        begin_doc_create(kind, c_form, c_attempt, c_failed, c_notice);
    });
    let c_form_value = c_form.read().clone();
    let c_failed_value = c_failed.read().clone();
    let c_notice_value = c_notice.read().clone();
    let ed_opts_got = (*ed_opts.read()).clone();
    let (ed_view, ed_options_error): (Option<EdView>, Option<SalesError>) = match &ed_opts_got {
        Some(Ok(held)) => (Some(held.clone()), None),
        Some(Err(error)) => (None, Some(error.clone())),
        None => (None, None),
    };
    let show_create = !waiting
        && list_error.is_none()
        && ed_opts_got.is_some()
        && !doc_create_denied(&ed_options_error);
    let (new_title, new_label) = if kind == "quote" {
        ("New quotation", "new quotation")
    } else {
        ("New sales order", "new sales order")
    };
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
                if !waiting && list_error.is_none() && !denied && rows.is_empty() {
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
                            disabled: dl_busy || cn_busy,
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
            if show_create {
                section { class: "sal-card", aria_label: "{new_title}",
                    {doc_editor_section(
                        c_form,
                        &c_form_value,
                        &c_failed_value,
                        &c_notice_value,
                        c_busy,
                        retry_create,
                        on_create_doc,
                        new_title,
                        "Your permission is checked again when it is recorded.",
                        "new",
                        new_label,
                        ed_view.as_ref(),
                        ed_options_error.as_ref(),
                        retry_ed_opts,
                    )}
                }
            }
            if let Some(id) = &shown_pick {
                section { class: "sal-card", aria_label: "{singular} record",
                    h2 { class: "sal-h2", "{singular} {id}" }
                    match current_view((*got_record).as_ref(), &want) {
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
                            dl_qty,
                            dl_lot,
                            dl_lot_qty,
                            dl_reason,
                            dl_date,
                            dl_attempt,
                            dl_failed,
                            dl_busy,
                            retry_dl,
                            inv_due,
                            inv_attempt,
                            inv_failed,
                            inv_busy,
                            retry_inv,
                            done_ful,
                            ed_form,
                            ed_attempt,
                            ed_failed,
                            ed_notice,
                            ed_busy,
                            retry_ed,
                            cx_attempt,
                            cx_failed,
                            cx_busy,
                            retry_cx,
                            cn_note,
                            cn_attempt,
                            cn_failed,
                            cn_busy,
                            retry_cn,
                            ed_view.as_ref(),
                            ed_options_error.as_ref(),
                            retry_ed_opts,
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
            let result = if kind == "quote" {
                p.get_quote_detail(&want).await
            } else {
                p.get_order_detail(&want).await
            };
            (want, result)
        }
    });
    let ed_port = port.clone();
    let ed_opts = use_resource(move || {
        let p = ed_port.clone();
        async move {
            let editable = match (*record.read()).clone() {
                Some((_came, Ok(Some(detail)))) => doc_can_edit(&detail),
                _ => false,
            };
            if editable {
                Some(p.editor_options().await)
            } else {
                None
            }
        }
    });
    let retry_ed_opts = Callback::new(move |_: ()| {
        let mut r = ed_opts;
        r.restart();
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
    let dl_qty = use_signal(HashMap::<String, String>::new);
    let dl_lot = use_signal(HashMap::<String, String>::new);
    let dl_lot_qty = use_signal(HashMap::<String, String>::new);
    let dl_reason = use_signal(String::new);
    let dl_date = use_signal(|| now_ms().and_then(today_text).unwrap_or_default());
    let dl_attempt = use_signal(|| None::<DlAttempt>);
    let dl_failed = use_signal(|| None::<SalesError>);
    let inv_due = use_signal(String::new);
    let inv_attempt = use_signal(|| None::<InvAttempt>);
    let inv_failed = use_signal(|| None::<SalesError>);
    let done_ful = use_signal(|| None::<DoneFul>);
    let ed_form = use_signal(doc_blank_form);
    let ed_attempt = use_signal(|| None::<DocAttempt>);
    let ed_failed = use_signal(|| None::<SalesError>);
    let ed_notice = use_signal(|| None::<String>);
    let cx_attempt = use_signal(|| None::<CxAttempt>);
    let cx_failed = use_signal(|| None::<SalesError>);
    let cn_note = use_signal(String::new);
    let cn_attempt = use_signal(|| None::<CnAttempt>);
    let cn_failed = use_signal(|| None::<SalesError>);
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
    let fifth_dl = port.clone();
    let dlrun = use_resource(move || {
        let p = fifth_dl.clone();
        async move {
            let a = dl_attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.deliver_goods(
                        &a.id,
                        a.version,
                        &a.date,
                        a.reason.as_deref(),
                        &a.lines,
                        &a.key,
                    )
                    .await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = dl_attempt.read().clone() else {
            return;
        };
        let outcome = (*dlrun.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = dl_attempt;
                a.set(None);
                let mut f = dl_failed;
                f.set(None);
                let mut m = notice;
                m.set(Some(dl_text(&receipt)));
                let mut df = done_ful;
                df.set(Some(DoneFul {
                    id: receipt.id.clone(),
                    fulfillment_id: receipt.fulfillment_id.clone(),
                    date: current.date.clone(),
                }));
                let mut idu = inv_due;
                idu.set(String::new());
                let mut q = dl_qty;
                let mut next = (*q.read()).clone();
                let mut l = dl_lot;
                let mut lnext = (*l.read()).clone();
                let mut lq = dl_lot_qty;
                let mut lqnext = (*lq.read()).clone();
                if let Some(first) = current.lines.first() {
                    next.remove(&first.line_id);
                    lnext.remove(&first.line_id);
                    lqnext.remove(&first.line_id);
                }
                q.set(next);
                l.set(lnext);
                lq.set(lqnext);
                let mut r = dl_reason;
                r.set(String::new());
                let mut rec = record;
                rec.restart();
            }
            Err(error) => {
                if !held_retry(&error) {
                    let mut a = dl_attempt;
                    a.set(None);
                }
                let mut f = dl_failed;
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
                let mut f = inv_failed;
                f.set(Some(bad_ack("malformed invoice receipt")));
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
    let seventh_cn = port.clone();
    let cnrun = use_resource(move || {
        let p = seventh_cn.clone();
        async move {
            let a = cn_attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.queue_notification(&a.fulfillment_id, a.version, &a.note, &a.key)
                        .await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = cn_attempt.read().clone() else {
            return;
        };
        let outcome = (*cnrun.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = cn_attempt;
                a.set(None);
                let mut f = cn_failed;
                f.set(None);
                let mut m = notice;
                m.set(Some(cn_done_text(&receipt)));
                let mut n = cn_note;
                n.set(String::new());
            }
            Err(error) => {
                if !held_retry(&error) {
                    let mut a = cn_attempt;
                    a.set(None);
                }
                let mut f = cn_failed;
                f.set(Some(error));
            }
        }
    });
    let sixth_cx = port.clone();
    let cxrun = use_resource(move || {
        let p = sixth_cx.clone();
        async move {
            let a = cx_attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.cancel_confirmed_order(&a.id, a.version, &a.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = cx_attempt.read().clone() else {
            return;
        };
        let outcome = (*cxrun.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        match result {
            Ok(receipt) if receipt.id == current.id && receipt.state == "cancelled" => {
                let mut a = cx_attempt;
                a.set(None);
                let mut f = cx_failed;
                f.set(None);
                let mut m = notice;
                m.set(Some(cx_text(&receipt)));
                let mut rec = record;
                rec.restart();
            }
            Ok(_) => {
                let mut f = cx_failed;
                f.set(Some(bad_ack("malformed cancellation receipt")));
            }
            Err(error) => {
                if !held_retry(&error) {
                    let mut a = cx_attempt;
                    a.set(None);
                }
                let mut f = cx_failed;
                f.set(Some(error));
            }
        }
    });
    let ed_port = port.clone();
    let edrun = use_resource(move || {
        let p = ed_port.clone();
        async move {
            let a = ed_attempt.read().clone();
            match a {
                Some(a) => {
                    let key = a.key.clone();
                    let result = match &a.id {
                        Some(id) => p.update_document(id, &a.input, a.version, &a.key).await,
                        None => Err(SalesError::Unavailable("document id is required".into())),
                    };
                    Some((key, result))
                }
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = ed_attempt.read().clone() else {
            return;
        };
        let outcome = (*edrun.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = ed_attempt;
                a.set(None);
                let mut f = ed_failed;
                f.set(None);
                let mut m = ed_notice;
                m.set(Some(doc_receipt_text(&receipt)));
                let mut r = record;
                r.restart();
            }
            Err(error) => {
                if !held_retry(&error) {
                    let mut a = ed_attempt;
                    a.set(None);
                }
                let mut f = ed_failed;
                f.set(Some(error));
            }
        }
    });
    let ed_want = id.clone();
    use_effect(move || {
        if ed_attempt.read().is_some() {
            return;
        }
        let detail = match current_view((*record.read()).as_ref(), &ed_want) {
            View::Ready(Some(detail)) => detail.clone(),
            _ => return,
        };
        let want_source = format!("{}:{}", detail.doc.id, detail.version);
        if ed_form.read().source == want_source {
            return;
        }
        let mut f = ed_form;
        f.set(doc_form_of(&detail));
    });
    let busy = (*attempt.read()).is_some();
    let res_busy = (*res_attempt.read()).is_some();
    let ful_busy = (*ful_attempt.read()).is_some();
    let dl_busy = (*dl_attempt.read()).is_some();
    let inv_busy = (*inv_attempt.read()).is_some();
    let ed_busy = (*ed_attempt.read()).is_some();
    let cx_busy = (*cx_attempt.read()).is_some();
    let cn_busy = (*cn_attempt.read()).is_some();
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
    let retry_ed = Callback::new(move |_: ()| {
        let mut f = ed_failed;
        f.set(None);
        if ed_attempt.read().is_some() {
            let mut r = edrun;
            r.restart();
        } else {
            let mut r = record;
            r.restart();
        }
    });
    let retry_cx = Callback::new(move |_: ()| {
        let mut f = cx_failed;
        f.set(None);
        if cx_attempt.read().is_some() {
            let mut t = cxrun;
            t.restart();
        } else {
            let mut r = record;
            r.restart();
        }
    });
    let retry_cn = Callback::new(move |_: ()| {
        let mut f = cn_failed;
        f.set(None);
        if cn_attempt.read().is_some() {
            let mut t = cnrun;
            t.restart();
        } else {
            let mut r = record;
            r.restart();
        }
    });
    let retry_dl = Callback::new(move |_: ()| {
        let mut f = dl_failed;
        f.set(None);
        if dl_attempt.read().is_some() {
            let mut t = dlrun;
            t.restart();
        } else {
            let mut r = record;
            r.restart();
        }
    });
    let ed_opts_got = (*ed_opts.read()).clone();
    let (ed_view, ed_options_error): (Option<EdView>, Option<SalesError>) = match &ed_opts_got {
        Some(Some(Ok(held))) => (Some(held.clone()), None),
        Some(Some(Err(error))) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let missing = format!("{singular} not found");
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head(title, &holding_slug)}
            section { class: "sal-card", aria_label: "{singular} record",
                match current_view((*got).as_ref(), &id) {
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
                        dl_qty,
                        dl_lot,
                        dl_lot_qty,
                        dl_reason,
                        dl_date,
                        dl_attempt,
                        dl_failed,
                        dl_busy,
                        retry_dl,
                        inv_due,
                        inv_attempt,
                        inv_failed,
                        inv_busy,
                        retry_inv,
                        done_ful,
                        ed_form,
                        ed_attempt,
                        ed_failed,
                        ed_notice,
                        ed_busy,
                        retry_ed,
                        cx_attempt,
                        cx_failed,
                        cx_busy,
                        retry_cx,
                        cn_note,
                        cn_attempt,
                        cn_failed,
                        cn_busy,
                        retry_cn,
                        ed_view.as_ref(),
                        ed_options_error.as_ref(),
                        retry_ed_opts,
                    ),
                    View::Ready(None) => not_found(&missing),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
#[allow(non_snake_case)]
pub fn QuoteList(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}quote", scope_key(&holding_slug, &port));
    rsx! {
        ListBodyView { key: "{scope}", port: SalPort(port), holding_slug: holding_slug, kind: "quote", title: "Quotations", singular: "Quotation" }
    }
}

#[component]
fn ListBodyView(
    port: SalPort,
    holding_slug: String,
    kind: &'static str,
    title: &'static str,
    singular: &'static str,
) -> Element {
    list_screen(port.0, holding_slug, kind, title, singular)
}

pub const QT_RECORD_SECTIONS: [&str; 1] = ["overview"];

pub fn qt_record_ok(id: &str, section: &str) -> bool {
    !id.is_empty()
        && id.trim() == id
        && id.chars().count() <= 200
        && !id.chars().any(|ch| {
            ch.is_control() || ch.is_whitespace() || matches!(ch, '/' | '\\' | '%')
        })
        && QT_RECORD_SECTIONS.contains(&section)
}

fn qt_denied_card() -> Element {
    rsx! {
        section { class: "sal-card", aria_label: "Quotation record unavailable",
            h2 { class: "sal-h2", "Quotation unavailable" }
            p { class: "sal-muted", role: "alert", "{OD_RECORD_DENIED}" }
        }
    }
}

fn qt_denied(holding_slug: &str) -> Element {
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head("Quotation", holding_slug)}
            {qt_denied_card()}
        }
    }
}

#[allow(non_snake_case)]
pub fn QuoteRecord(port: Arc<dyn SalesPort>, holding_slug: String, id: String) -> Element {
    if !qt_record_ok(&id, "overview") {
        return qt_denied(&holding_slug);
    }
    let scope = format!("{}\u{1f}quote\u{1f}{id}", scope_key(&holding_slug, &port));
    rsx! {
        RecordBodyView { key: "{scope}", port: SalPort(port), holding_slug: holding_slug, id: id, kind: "quote", title: "Quotation", singular: "Quotation" }
    }
}

#[component]
fn RecordBodyView(
    port: SalPort,
    holding_slug: String,
    id: String,
    kind: &'static str,
    title: &'static str,
    singular: &'static str,
) -> Element {
    record_screen(port.0, holding_slug, id, kind, title, singular)
}

#[allow(non_snake_case)]
pub fn OrderList(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}sales", scope_key(&holding_slug, &port));
    rsx! {
        ListBodyView { key: "{scope}", port: SalPort(port), holding_slug: holding_slug, kind: "sales", title: "Sales orders", singular: "Sales order" }
    }
}

#[allow(non_snake_case)]
pub fn OrderRecord(port: Arc<dyn SalesPort>, holding_slug: String, id: String) -> Element {
    let scope = format!("{}\u{1f}sales\u{1f}{id}", scope_key(&holding_slug, &port));
    rsx! {
        RecordBodyView { key: "{scope}", port: SalPort(port), holding_slug: holding_slug, id: id, kind: "sales", title: "Sales order", singular: "Sales order" }
    }
}

pub const OD_RECORD_SECTIONS: [&str; 1] = ["overview"];

pub const OD_RECORD_DENIED: &str = "This record is unavailable in your current work scope.";

pub fn od_record_ok(id: &str, section: &str) -> bool {
    !id.is_empty()
        && id.trim() == id
        && id.chars().count() <= 200
        && !id.chars().any(|ch| {
            ch.is_control() || ch.is_whitespace() || matches!(ch, '/' | '\\' | '%')
        })
        && OD_RECORD_SECTIONS.contains(&section)
}

fn od_denied_card() -> Element {
    rsx! {
        section { class: "sal-card", aria_label: "Sales order record unavailable",
            h2 { class: "sal-h2", "Sales order unavailable" }
            p { class: "sal-muted", role: "alert", "{OD_RECORD_DENIED}" }
        }
    }
}

#[allow(non_snake_case)]
pub fn SalesOrderRecord(
    port: Arc<dyn SalesPort>,
    holding_slug: String,
    id: String,
    record_section: String,
) -> Element {
    if !od_record_ok(&id, &record_section) {
        return rsx! {
            div { class: "sal-root",
                style { "{CSS}" }
                {head("Sales order", &holding_slug)}
                {od_denied_card()}
            }
        };
    }
    OrderRecord(port, holding_slug, id)
}

#[allow(non_snake_case)]
pub fn SalesQuoteRecord(
    port: Arc<dyn SalesPort>,
    holding_slug: String,
    id: String,
    record_section: String,
) -> Element {
    if !qt_record_ok(&id, &record_section) {
        return qt_denied(&holding_slug);
    }
    QuoteRecord(port, holding_slug, id)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocDraftLine {
    pub key: String,
    pub product: String,
    pub quantity: String,
    pub price: String,
    pub tax: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocEditorForm {
    pub source: String,
    pub party: String,
    pub warehouse: String,
    pub order_date: String,
    pub due_date: String,
    pub note: String,
    pub price_list: String,
    pub discount: String,
    pub lines: Vec<DocDraftLine>,
    pub next: i64,
}

fn doc_blank_line(key: &str) -> DocDraftLine {
    DocDraftLine {
        key: key.to_owned(),
        product: String::new(),
        quantity: "1".to_owned(),
        price: "0.00".to_owned(),
        tax: "0".to_owned(),
    }
}

fn doc_blank_form() -> DocEditorForm {
    DocEditorForm {
        source: String::new(),
        party: String::new(),
        warehouse: String::new(),
        order_date: String::new(),
        due_date: String::new(),
        note: String::new(),
        price_list: String::new(),
        discount: String::new(),
        lines: vec![doc_blank_line("row-1")],
        next: 1,
    }
}

pub fn doc_new_form() -> DocEditorForm {
    let today = now_ms().and_then(today_text).unwrap_or_default();
    DocEditorForm {
        source: "new".to_owned(),
        order_date: today.clone(),
        due_date: today,
        ..doc_blank_form()
    }
}

pub fn doc_lines_of(detail: &Detail) -> Vec<DocDraftLine> {
    detail
        .lines
        .iter()
        .map(|line| DocDraftLine {
            key: format!("line-{}", line.id),
            product: line.product_id.clone(),
            quantity: qty_text(line.quantity_milli),
            price: price_text(line.price_minor),
            tax: line.tax_bps.to_string(),
        })
        .collect()
}

pub fn doc_form_of(detail: &Detail) -> DocEditorForm {
    let lines = doc_lines_of(detail);
    DocEditorForm {
        source: format!("{}:{}", detail.doc.id, detail.version),
        party: detail.party_id.clone(),
        warehouse: detail.warehouse_id.clone().unwrap_or_default(),
        order_date: detail.order_date.clone(),
        due_date: detail.due_date.clone(),
        note: detail.note.clone(),
        price_list: detail.price_list_id.clone().unwrap_or_default(),
        discount: detail.discount_reason.clone().unwrap_or_default(),
        next: i64::try_from(lines.len()).unwrap_or(1).max(1),
        lines,
    }
}

pub fn doc_can_edit(detail: &Detail) -> bool {
    detail.doc.state == "draft"
}

pub fn doc_create_denied(error: &Option<SalesError>) -> bool {
    matches!(error, Some(SalesError::Forbidden))
}

pub fn write_denied(errors: &[&Option<SalesError>]) -> bool {
    errors
        .iter()
        .any(|error| matches!(error, Some(SalesError::Forbidden)))
}

fn doc_form_id(value: &str, required: bool, message: &str) -> Result<Option<String>, String> {
    let value = value.trim();
    if value.is_empty() {
        if required {
            return Err(message.to_owned());
        }
        return Ok(None);
    }
    if value.chars().count() > 200
        || value
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '/' || c == '\\')
    {
        return Err(message.to_owned());
    }
    Ok(Some(value.to_owned()))
}

pub fn doc_form_input(kind: &str, form: &DocEditorForm) -> Result<DocInput, String> {
    if !matches!(kind, "quote" | "sales") {
        return Err("Choose a quotation or a sales order.".to_owned());
    }
    let party_id =
        doc_form_id(&form.party, true, "Choose a customer for this document.")?.unwrap_or_default();
    let warehouse_id = doc_form_id(
        &form.warehouse,
        false,
        "Choose a valid warehouse for this document.",
    )?;
    let price_list_id = doc_form_id(
        &form.price_list,
        false,
        "Choose a valid price list for this document.",
    )?;
    let order_date = form.order_date.trim();
    let due_date = form.due_date.trim();
    if !valid_date(order_date) || !valid_date(due_date) {
        return Err("Use order and due dates (YYYY-MM-DD).".to_owned());
    }
    if due_date < order_date {
        return Err("The due date must be on or after the order date.".to_owned());
    }
    let note = form.note.trim();
    if note.chars().count() > 2000 || !reason_note_ok(note) {
        return Err("Keep the note to 2,000 characters.".to_owned());
    }
    let discount_trimmed = form.discount.trim();
    let discount_reason = if discount_trimmed.is_empty() {
        None
    } else if discount_trimmed.chars().count() > 1000 || !reason_note_ok(discount_trimmed) {
        return Err("Keep the discount reason to 1,000 characters.".to_owned());
    } else {
        Some(discount_trimmed.to_owned())
    };
    if form.lines.is_empty() || form.lines.len() > 20 {
        return Err("Add 1 to 20 product lines to this document.".to_owned());
    }
    let mut seen: Vec<String> = Vec::with_capacity(form.lines.len());
    let mut built = Vec::with_capacity(form.lines.len());
    for line in &form.lines {
        let product_id =
            doc_form_id(&line.product, true, "Every line needs a product.")?.unwrap_or_default();
        if seen.iter().any(|held| held == &product_id) {
            return Err("Each product may appear once on a document.".to_owned());
        }
        seen.push(product_id.clone());
        let Some(quantity_milli) = parse_qty_milli(&line.quantity) else {
            return Err("Enter each quantity above zero, with up to three decimals.".to_owned());
        };
        let Some(price_minor) = parse_price_minor(&line.price) else {
            return Err("Enter each price with up to two decimals.".to_owned());
        };
        let Some(tax_bps) = parse_bps(&line.tax) else {
            return Err("Use a tax rate from 0 to 10000 basis points.".to_owned());
        };
        built.push(DocLineIn {
            product_id,
            quantity_milli,
            price_minor,
            tax_bps,
        });
    }
    Ok(DocInput {
        kind: kind.to_owned(),
        party_id,
        warehouse_id,
        order_date: order_date.to_owned(),
        due_date: due_date.to_owned(),
        note: note.to_owned(),
        price_list_id,
        discount_reason,
        lines: built,
    })
}

pub fn doc_create_key(nonce: &str) -> String {
    format!("sales-doc-new-{nonce}")
}

pub fn doc_update_key(id: &str, version: i64, nonce: &str) -> String {
    bounded_key("sal-doc-", id, format!("v{version}-{nonce}"))
}

fn ed_with_current(
    rows: Vec<(String, String)>,
    current: &str,
    optional: bool,
) -> Vec<(String, String)> {
    let current = current.trim();
    if current.is_empty() || rows.iter().any(|(held, _)| held == current) {
        return rows;
    }
    let mut rows = rows;
    let at = if optional && !rows.is_empty() { 1 } else { 0 };
    rows.insert(at, (current.to_owned(), current.to_owned()));
    rows
}

pub fn ed_party_options(view: &EdView, current: &str) -> Vec<(String, String)> {
    let mut rows = vec![(String::new(), "Select customer".to_owned())];
    for party in &view.parties {
        rows.push((party.id.clone(), party.name.clone()));
    }
    ed_with_current(rows, current, true)
}

pub fn ed_warehouse_options(view: &EdView, current: &str) -> Vec<(String, String)> {
    let mut rows = vec![(String::new(), "None".to_owned())];
    for warehouse in &view.warehouses {
        rows.push((warehouse.id.clone(), warehouse.name.clone()));
    }
    ed_with_current(rows, current, true)
}

pub fn ed_price_list_options(
    view: &EdView,
    party_id: &str,
    current: &str,
) -> Vec<(String, String)> {
    let mut rows = vec![(String::new(), "Automatic active price list".to_owned())];
    for list in &view.price_lists {
        let eligible = list
            .customer_id
            .as_deref()
            .is_none_or(|held| held == party_id);
        if eligible {
            rows.push((
                list.id.clone(),
                format!(
                    "{} · {} to {}",
                    list.name, list.valid_from, list.valid_until
                ),
            ));
        }
    }
    ed_with_current(rows, current, true)
}

pub fn ed_product_options(view: &EdView, current: &str) -> Vec<(String, String)> {
    let mut rows = Vec::with_capacity(view.products.len());
    for product in &view.products {
        let label = if product.item_type == "service" {
            format!("{} · {} · Service", product.sku, product.name)
        } else {
            format!("{} · {}", product.sku, product.name)
        };
        rows.push((product.id.clone(), label));
    }
    ed_with_current(rows, current, false)
}

pub fn ed_price_for(
    view: &EdView,
    price_list_id: &str,
    product_id: &str,
) -> Option<(String, String)> {
    if !price_list_id.is_empty() {
        if let Some(item) = view
            .price_items
            .iter()
            .find(|held| held.price_list_id == price_list_id && held.product_id == product_id)
        {
            return Some((price_text(item.price_minor), item.tax_bps.to_string()));
        }
    }
    view.products
        .iter()
        .find(|held| held.id == product_id)
        .map(|held| (price_text(held.price_minor), held.tax_bps.to_string()))
}

pub fn ed_apply_party(form: &mut DocEditorForm, party_id: &str) {
    form.party = party_id.to_owned();
    form.price_list.clear();
}

pub fn ed_apply_price_list(form: &mut DocEditorForm, view: &EdView, price_list_id: &str) {
    form.price_list = price_list_id.to_owned();
    if price_list_id.is_empty() {
        return;
    }
    for line in &mut form.lines {
        if let Some(item) = view
            .price_items
            .iter()
            .find(|held| held.price_list_id == price_list_id && held.product_id == line.product)
        {
            line.price = price_text(item.price_minor);
            line.tax = item.tax_bps.to_string();
        }
    }
}

pub fn ed_apply_product(form: &mut DocEditorForm, view: &EdView, line_key: &str, product_id: &str) {
    let price_list_id = form.price_list.clone();
    for line in &mut form.lines {
        if line.key == line_key {
            line.product = product_id.to_owned();
            if let Some((price, tax)) = ed_price_for(view, &price_list_id, product_id) {
                line.price = price;
                line.tax = tax;
            }
        }
    }
}

pub fn ed_next_product(view: &EdView, form: &DocEditorForm) -> Option<String> {
    view.products
        .iter()
        .find(|held| !form.lines.iter().any(|line| line.product == held.id))
        .map(|held| held.id.clone())
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DocAttempt {
    id: Option<String>,
    version: i64,
    input: DocInput,
    key: String,
}

fn doc_receipt_text(receipt: &DocReceipt) -> String {
    format!(
        "Document saved: {} (version {}).",
        receipt.id, receipt.version
    )
}

#[allow(clippy::too_many_arguments)]
fn doc_begin(
    kind: &str,
    form: &DocEditorForm,
    edit: Option<(&str, i64)>,
    attempt_sig: Signal<Option<DocAttempt>>,
    failed_sig: Signal<Option<SalesError>>,
    notice_sig: Signal<Option<String>>,
) {
    if attempt_sig.read().is_some() {
        return;
    }
    let input = match doc_form_input(kind, form) {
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
    let (id, version, key) = match edit {
        Some((held_id, held_version)) => (
            Some(held_id.to_owned()),
            held_version,
            doc_update_key(held_id, held_version, &nonce),
        ),
        None => (None, 0, doc_create_key(&nonce)),
    };
    let mut a = attempt_sig;
    a.set(Some(DocAttempt {
        id,
        version,
        input,
        key,
    }));
    let mut f = failed_sig;
    f.set(None);
    let mut m = notice_sig;
    m.set(None);
}

#[allow(clippy::too_many_arguments)]
fn begin_doc_create(
    kind: &str,
    form_sig: Signal<DocEditorForm>,
    attempt_sig: Signal<Option<DocAttempt>>,
    failed_sig: Signal<Option<SalesError>>,
    notice_sig: Signal<Option<String>>,
) {
    let form = form_sig.read().clone();
    doc_begin(kind, &form, None, attempt_sig, failed_sig, notice_sig);
}

#[allow(clippy::too_many_arguments)]
fn begin_doc_edit(
    kind: &str,
    id: &str,
    version: i64,
    form_sig: Signal<DocEditorForm>,
    attempt_sig: Signal<Option<DocAttempt>>,
    failed_sig: Signal<Option<SalesError>>,
    notice_sig: Signal<Option<String>>,
) {
    let form = form_sig.read().clone();
    doc_begin(
        kind,
        &form,
        Some((id, version)),
        attempt_sig,
        failed_sig,
        notice_sig,
    );
}

fn doc_lines_editor(
    form_sig: Signal<DocEditorForm>,
    busy: bool,
    label: &str,
    options: Option<EdView>,
) -> Element {
    let form = form_sig.read().clone();
    let row_count = form.lines.len();
    let add_options = options.clone();
    let add = Callback::new(move |_: ()| {
        let mut f = form_sig;
        let mut next_form = (*f.read()).clone();
        next_form.next += 1;
        let key = format!("row-{}", next_form.next);
        next_form.lines.push(doc_blank_line(&key));
        if let Some(view) = &add_options {
            if let Some(product_id) = ed_next_product(view, &next_form) {
                ed_apply_product(&mut next_form, view, &key, &product_id);
            }
        }
        f.set(next_form);
    });
    let edited: Vec<(
        String,
        String,
        String,
        String,
        String,
        Vec<(String, String)>,
        Callback<String>,
        Callback<String>,
        Callback<String>,
        Callback<String>,
        Callback<()>,
    )> = form
        .lines
        .iter()
        .map(|row| {
            let pkey = row.key.clone();
            let product_options = options.clone();
            let on_product = Callback::new(move |value: String| {
                let mut f = form_sig;
                let mut next_form = (*f.read()).clone();
                match &product_options {
                    Some(view) => ed_apply_product(&mut next_form, view, &pkey, &value),
                    None => {
                        if let Some(held) = next_form.lines.iter_mut().find(|held| held.key == pkey)
                        {
                            held.product = value;
                        }
                    }
                }
                f.set(next_form);
            });
            let qkey = row.key.clone();
            let on_quantity = Callback::new(move |value: String| {
                let mut f = form_sig;
                let mut next_form = (*f.read()).clone();
                if let Some(held) = next_form.lines.iter_mut().find(|held| held.key == qkey) {
                    held.quantity = value;
                }
                f.set(next_form);
            });
            let ikey = row.key.clone();
            let on_price = Callback::new(move |value: String| {
                let mut f = form_sig;
                let mut next_form = (*f.read()).clone();
                if let Some(held) = next_form.lines.iter_mut().find(|held| held.key == ikey) {
                    held.price = value;
                }
                f.set(next_form);
            });
            let tkey = row.key.clone();
            let on_tax = Callback::new(move |value: String| {
                let mut f = form_sig;
                let mut next_form = (*f.read()).clone();
                if let Some(held) = next_form.lines.iter_mut().find(|held| held.key == tkey) {
                    held.tax = value;
                }
                f.set(next_form);
            });
            let rkey = row.key.clone();
            let on_remove = Callback::new(move |_: ()| {
                let mut f = form_sig;
                let mut next_form = (*f.read()).clone();
                next_form.lines.retain(|held| held.key != rkey);
                f.set(next_form);
            });
            let product_rows = match &options {
                Some(view) => ed_product_options(view, &row.product),
                None => {
                    if row.product.is_empty() {
                        Vec::new()
                    } else {
                        vec![(row.product.clone(), row.product.clone())]
                    }
                }
            };
            (
                row.key.clone(),
                row.product.clone(),
                row.quantity.clone(),
                row.price.clone(),
                row.tax.clone(),
                product_rows,
                on_product,
                on_quantity,
                on_price,
                on_tax,
                on_remove,
            )
        })
        .collect();
    rsx! {
        div { class: "sal-rows",
            for (row_key, product, quantity, price, tax, product_rows, on_product, on_quantity, on_price, on_tax, on_remove) in edited {
                div {
                    key: "{row_key}",
                    class: "sal-line",
                    div { class: "sal-res-row",
                        label { class: "sal-res-label", r#for: "sal-docp-{label}-{row_key}", "Product" }
                        select {
                            id: "sal-docp-{label}-{row_key}",
                            class: "sal-input",
                            value: "{product}",
                            disabled: busy,
                            aria_label: "Product in {label}",
                            onchange: move |e| on_product.call(e.value()),
                            for (oid, olabel) in product_rows {
                                option { key: "{oid}", value: "{oid}", "{olabel}" }
                            }
                        }
                        label { class: "sal-res-label", r#for: "sal-docq-{label}-{row_key}", "Quantity" }
                        input {
                            id: "sal-docq-{label}-{row_key}",
                            class: "sal-input sal-res-qty",
                            value: "{quantity}",
                            inputmode: "decimal",
                            aria_label: "Quantity in {label}",
                            oninput: move |e| on_quantity.call(e.value()),
                        }
                        label { class: "sal-res-label", r#for: "sal-doci-{label}-{row_key}", "Price" }
                        input {
                            id: "sal-doci-{label}-{row_key}",
                            class: "sal-input sal-res-qty",
                            value: "{price}",
                            inputmode: "decimal",
                            aria_label: "Price in {label}",
                            oninput: move |e| on_price.call(e.value()),
                        }
                        label { class: "sal-res-label", r#for: "sal-doct-{label}-{row_key}", "Tax bps" }
                        input {
                            id: "sal-doct-{label}-{row_key}",
                            class: "sal-input sal-res-qty",
                            value: "{tax}",
                            inputmode: "numeric",
                            aria_label: "Tax basis points in {label}",
                            oninput: move |e| on_tax.call(e.value()),
                        }
                        button {
                            class: "sal-btn sal-btn-ghost",
                            disabled: busy || row_count <= 1,
                            aria_label: "Remove line in {label}",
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
                aria_label: "Add a line in {label}",
                onclick: move |_| add.call(()),
                "Add line"
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn doc_editor_section(
    form_sig: Signal<DocEditorForm>,
    form: &DocEditorForm,
    got_failed: &Option<SalesError>,
    got_notice: &Option<String>,
    busy: bool,
    retry: Callback<()>,
    on_save: Callback<()>,
    title: &str,
    hint: &str,
    prefix: &str,
    label: &str,
    options: Option<&EdView>,
    options_error: Option<&SalesError>,
    retry_options: Callback<()>,
) -> Element {
    let held = busy && got_failed.as_ref().is_some_and(held_retry);
    let pickers_ready = options.is_some() && options_error.is_none();
    let fields_locked = busy
        || !pickers_ready
        || matches!(got_failed, Some(SalesError::Forbidden));
    let party_options = match options {
        Some(view) => ed_party_options(view, &form.party),
        None => ed_with_current(
            vec![(String::new(), "Select customer".to_owned())],
            &form.party,
            true,
        ),
    };
    let warehouse_options = match options {
        Some(view) => ed_warehouse_options(view, &form.warehouse),
        None => ed_with_current(
            vec![(String::new(), "None".to_owned())],
            &form.warehouse,
            true,
        ),
    };
    let price_list_options = match options {
        Some(view) => ed_price_list_options(view, &form.party, &form.price_list),
        None => ed_with_current(
            vec![(String::new(), "Automatic active price list".to_owned())],
            &form.price_list,
            true,
        ),
    };
    let on_party = Callback::new(move |value: String| {
        let mut f = form_sig;
        let mut next_form = (*f.read()).clone();
        ed_apply_party(&mut next_form, &value);
        f.set(next_form);
    });
    let on_warehouse = Callback::new(move |value: String| {
        let mut f = form_sig;
        let mut next_form = (*f.read()).clone();
        next_form.warehouse = value;
        f.set(next_form);
    });
    let on_order_date = Callback::new(move |value: String| {
        let mut f = form_sig;
        let mut next_form = (*f.read()).clone();
        next_form.order_date = value;
        f.set(next_form);
    });
    let on_due_date = Callback::new(move |value: String| {
        let mut f = form_sig;
        let mut next_form = (*f.read()).clone();
        next_form.due_date = value;
        f.set(next_form);
    });
    let on_note = Callback::new(move |value: String| {
        let mut f = form_sig;
        let mut next_form = (*f.read()).clone();
        next_form.note = value;
        f.set(next_form);
    });
    let price_list_view = options.cloned();
    let on_price_list = Callback::new(move |value: String| {
        let mut f = form_sig;
        let mut next_form = (*f.read()).clone();
        match &price_list_view {
            Some(view) => ed_apply_price_list(&mut next_form, view, &value),
            None => next_form.price_list = value,
        }
        f.set(next_form);
    });
    let on_discount = Callback::new(move |value: String| {
        let mut f = form_sig;
        let mut next_form = (*f.read()).clone();
        next_form.discount = value;
        f.set(next_form);
    });
    rsx! {
        section { class: "sal-actions", aria_label: "{title}",
            h3 { class: "sal-h3", "{title}" }
            p { class: "sal-hint", "{hint}" }
            if let Some(text) = got_notice {
                p { class: "sal-notice", role: "status", "{text}" }
            }
            if let Some(error) = options_error {
                {fail_block(error, retry_options)}
            }
            if options.is_none() && options_error.is_none() {
                p { class: "sal-muted", role: "status", "Loading choices…" }
            }
            label { class: "sal-label",
                "Customer"
                select {
                    id: "sal-doc-{prefix}-party",
                    class: "sal-input",
                    value: "{form.party}",
                    disabled: fields_locked,
                    aria_label: "Customer in {label}",
                    onchange: move |e| on_party.call(e.value()),
                    for (oid, olabel) in party_options {
                        option { key: "{oid}", value: "{oid}", "{olabel}" }
                    }
                }
            }
            label { class: "sal-label",
                "Warehouse (optional)"
                select {
                    id: "sal-doc-{prefix}-warehouse",
                    class: "sal-input",
                    value: "{form.warehouse}",
                    disabled: fields_locked,
                    aria_label: "Warehouse in {label}",
                    onchange: move |e| on_warehouse.call(e.value()),
                    for (oid, olabel) in warehouse_options {
                        option { key: "{oid}", value: "{oid}", "{olabel}" }
                    }
                }
            }
            label { class: "sal-label",
                "Order date"
                input {
                    id: "sal-doc-{prefix}-order-date",
                    class: "sal-input",
                    value: "{form.order_date}",
                    r#type: "date",
                    aria_label: "Order date in {label}",
                    oninput: move |e| on_order_date.call(e.value()),
                }
            }
            label { class: "sal-label",
                "Due date"
                input {
                    id: "sal-doc-{prefix}-due-date",
                    class: "sal-input",
                    value: "{form.due_date}",
                    r#type: "date",
                    aria_label: "Due date in {label}",
                    oninput: move |e| on_due_date.call(e.value()),
                }
            }
            label { class: "sal-label",
                "Note"
                input {
                    id: "sal-doc-{prefix}-note",
                    class: "sal-input",
                    value: "{form.note}",
                    aria_label: "Note in {label}",
                    oninput: move |e| on_note.call(e.value()),
                }
            }
            label { class: "sal-label",
                "Price list (optional)"
                select {
                    id: "sal-doc-{prefix}-price-list",
                    class: "sal-input",
                    value: "{form.price_list}",
                    disabled: fields_locked,
                    aria_label: "Price list in {label}",
                    onchange: move |e| on_price_list.call(e.value()),
                    for (oid, olabel) in price_list_options {
                        option { key: "{oid}", value: "{oid}", "{olabel}" }
                    }
                }
            }
            label { class: "sal-label",
                "Discount reason (optional)"
                input {
                    id: "sal-doc-{prefix}-discount",
                    class: "sal-input",
                    value: "{form.discount}",
                    aria_label: "Discount reason in {label}",
                    oninput: move |e| on_discount.call(e.value()),
                }
            }
            {doc_lines_editor(form_sig, fields_locked, label, options.cloned())}
            div { class: "sal-action-row",
                button {
                    class: "sal-btn",
                    disabled: fields_locked,
                    aria_label: "{title}",
                    onclick: move |_| on_save.call(()),
                    "Save draft"
                }
            }
            if busy && got_failed.is_none() {
                p { class: "sal-muted", role: "status", "Working…" }
            }
            if held {
                p { class: "sal-hint", "{HELD_TEXT}" }
                button {
                    class: "sal-btn sal-btn-ghost",
                    aria_label: "Try again to save {label}",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
            if let Some(error) = got_failed {
                if !held {
                    { fail_block(error, retry) }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn doc_edit_elements(
    detail: &Detail,
    kind: &str,
    ed_form: Signal<DocEditorForm>,
    ed_attempt: Signal<Option<DocAttempt>>,
    ed_failed: Signal<Option<SalesError>>,
    ed_notice: Signal<Option<String>>,
    busy: bool,
    retry_ed: Callback<()>,
    options: Option<&EdView>,
    options_error: Option<&SalesError>,
    retry_options: Callback<()>,
) -> Element {
    let form = ed_form.read().clone();
    let got_failed = ed_failed.read().clone();
    let got_notice = ed_notice.read().clone();
    let held_kind = kind.to_owned();
    let held_id = detail.doc.id.clone();
    let version = detail.version;
    let on_save = Callback::new(move |_: ()| {
        begin_doc_edit(
            &held_kind, &held_id, version, ed_form, ed_attempt, ed_failed, ed_notice,
        );
    });
    let (title, label) = if kind == "quote" {
        ("Edit draft quotation", "edit draft quotation")
    } else {
        ("Edit draft sales order", "edit draft sales order")
    };
    let hint = format!(
        "Saving uses the current version (v{version}). If someone changed this draft after you opened it, ERPX keeps their work and asks you to reload. Your permission is checked again when it is recorded."
    );
    doc_editor_section(
        ed_form,
        &form,
        &got_failed,
        &got_notice,
        busy,
        retry_ed,
        on_save,
        title,
        &hint,
        "edit",
        label,
        options,
        options_error,
        retry_options,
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
        if part.is_empty()
            || part.chars().count() > 2
            || !part.bytes().all(|byte| byte.is_ascii_digit())
        {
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
    if let Some(name) = list
        .customer_name
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        return name.to_owned();
    }
    if let Some(id) = list
        .customer_id
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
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
    items.sort_by(|left, right| {
        left.ordinal
            .cmp(&right.ordinal)
            .then(left.id.cmp(&right.id))
    });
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
    price_bounded_key("sales-price-", id, format!("{act}-v{version}-{nonce}"))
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
        || customer
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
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
            || product
                .chars()
                .any(|character| character.is_control() || character.is_whitespace())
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
    if !(1..=MAX_SAFE_VERSION).contains(&version) {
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
    if !(1..=MAX_SAFE_VERSION).contains(&version) {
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
                    begin_decide(
                        d_reason,
                        dec_attempt,
                        dec_failed,
                        notice,
                        &did,
                        version,
                        held,
                    );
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
    let scope = scope_key(&holding_slug, &port);
    rsx! {
        PricingListBodyView { key: "{scope}", port: SalPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn PricingListBodyView(port: SalPort, holding_slug: String) -> Element {
    pricing_list_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn pricing_list_body(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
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
    let hold_draft = use_signal(|| false);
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
        if *hold_draft.read()
            && seen_detail
                .read()
                .as_ref()
                .is_some_and(|seen| &seen.0 == &key.0 && seen.1 != key.1)
        {
            let mut hd = hold_draft;
            hd.set(false);
            let mut seen = seen_detail;
            seen.set(Some(key));
            return;
        }
        if *hold_draft.read() {
            let mut hd = hold_draft;
            hd.set(false);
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
                    p.update_price_list(&a.id, &a.input, a.version, &a.key)
                        .await,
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
                if matches!(error, SalesError::Conflict(_)) {
                    let mut hd = hold_draft;
                    hd.set(true);
                    let mut w = workspace;
                    w.restart();
                }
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
                if matches!(error, SalesError::Conflict(_)) {
                    let mut hd = hold_draft;
                    hd.set(true);
                    let mut w = workspace;
                    w.restart();
                }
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
            c_name, c_curr, c_cust, c_from, c_until, c_bps, c_items, c_attempt, c_failed, notice,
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
    let picked_missing = ready_ws.is_some() && want.is_some() && picked_detail.is_none();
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
    let scope = format!("{}\u{1f}{id}", scope_key(&holding_slug, &port));
    rsx! {
        PricingRecordBodyView { key: "{scope}", port: SalPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn PricingRecordBodyView(port: SalPort, holding_slug: String, id: String) -> Element {
    pricing_record_body(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn pricing_record_body(port: Arc<dyn SalesPort>, holding_slug: String, id: String) -> Element {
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
    let hold_draft = use_signal(|| false);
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
        if *hold_draft.read()
            && seen_detail
                .read()
                .as_ref()
                .is_some_and(|seen| &seen.0 == &key.0 && seen.1 != key.1)
        {
            let mut hd = hold_draft;
            hd.set(false);
            let mut seen = seen_detail;
            seen.set(Some(key));
            return;
        }
        if *hold_draft.read() {
            let mut hd = hold_draft;
            hd.set(false);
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
                    p.update_price_list(&a.id, &a.input, a.version, &a.key)
                        .await,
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
                if matches!(error, SalesError::Conflict(_)) {
                    let mut hd = hold_draft;
                    hd.set(true);
                    let mut w = workspace;
                    w.restart();
                }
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
                if matches!(error, SalesError::Conflict(_)) {
                    let mut hd = hold_draft;
                    hd.set(true);
                    let mut w = workspace;
                    w.restart();
                }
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
        Some(Ok(ws)) => ws
            .lists
            .iter()
            .find(|held| held.id == id)
            .map(|list| (list.clone(), price_items_of(ws, &list.id))),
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

pub fn svc_notice(view: &SvcView) -> Vec<String> {
    let mut out = Vec::new();
    if !view.available {
        out.push(
            if view.unavailable_reason.as_deref() == Some("purchase-required") {
                "Current Sales purchase history access is required.".to_owned()
            } else {
                "Use a current authorized Sales work role.".to_owned()
            },
        );
    }
    if view.unavailable_reason.as_deref() == Some("sales-posting-required") {
        out.push(
            "Prepare and independently review Sales posting before adding services.".to_owned(),
        );
    }
    out
}

pub fn parse_tax_percent(text: &str) -> Option<i64> {
    let value = parse_price_minor(text)?;
    if value <= 10_000 { Some(value) } else { None }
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
    let scope = scope_key(&holding_slug, &port);
    rsx! {
        ServiceCatalogueBodyView { key: "{scope}", port: SalPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn ServiceCatalogueBodyView(port: SalPort, holding_slug: String) -> Element {
    service_catalogue_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn service_catalogue_body(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    let notice = use_signal(|| None::<String>);
    let first = port.clone();
    let view_tag = scope_key(&holding_slug, &port);
    let view = use_resource(move || {
        let p = first.clone();
        let tag = view_tag.clone();
        async move { (tag, p.service_view().await) }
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
    let view_scope = scope_key(&holding_slug, &port);
    let (ready_view, waiting, view_error) = match current_view((*got).as_ref(), &view_scope) {
        View::Ready(held) => (Some(held.clone()), false, None),
        View::Fail(error) => (None, false, Some(error.clone())),
        View::Wait => (None, true, None),
    };
    let rows = ready_view.as_ref().map(svc_rows).unwrap_or_default();
    let can_create = ready_view.as_ref().is_some_and(svc_can_create);
    let gate_notices = ready_view.as_ref().map(svc_notice).unwrap_or_default();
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
                    for text in &gate_notices {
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

pub const CU_STATUSES: [&str; 2] = ["active", "blocked"];

pub const CU_CONSENTS: [&str; 3] = ["unknown", "granted", "revoked"];

pub const CU_RECORD_SECTIONS: [&str; 2] = ["overview", "history"];

pub const CU_RECORD_DENIED: &str = "This record is unavailable in your current work scope.";

pub fn cu_status_text(status: &str) -> String {
    match status {
        "active" => "Active".to_owned(),
        "blocked" => "Blocked".to_owned(),
        other => other.to_owned(),
    }
}

pub fn cu_consent_text(consent: &str) -> String {
    match consent {
        "unknown" => "Unknown".to_owned(),
        "granted" => "Granted".to_owned(),
        "revoked" => "Revoked".to_owned(),
        other => other.to_owned(),
    }
}

pub fn cu_row(customer: &CuCustomer) -> Row {
    Row {
        id: customer.id.clone(),
        title: customer.name.clone(),
        sub: join_bits(&[
            &customer.code,
            &cu_status_text(&customer.status),
            &format!("terms {} days", customer.payment_terms_days),
            &format!(
                "credit {}",
                money(customer.credit_limit_minor, &customer.currency)
            ),
        ]),
        amount: money(customer.credit_limit_minor, &customer.currency),
    }
}

pub fn cu_rows(view: &CuView) -> Vec<Row> {
    view.customers.iter().map(cu_row).collect()
}

pub fn cu_timeline_row(item: &TlItem) -> Row {
    let title = if item.title.trim().is_empty() {
        item.source_id.clone()
    } else {
        item.title.clone()
    };
    Row {
        id: item.id.clone(),
        title,
        sub: join_bits(&[&item.status, &nt_occurred_text(item.at)]),
        amount: String::new(),
    }
}

pub fn cu_timeline_merge(seen: &[TlItem], page: &CustomerTimeline) -> Vec<TlItem> {
    let mut out: Vec<TlItem> = Vec::new();
    for item in &page.items {
        if seen.iter().any(|held| held.id == item.id) || out.iter().any(|held| held.id == item.id)
        {
            continue;
        }
        out.push(item.clone());
    }
    out
}

pub fn cu_timeline_tail(fetched_for: &str, page: &CustomerTimeline) -> Option<String> {
    if !page.has_more {
        return None;
    }
    match &page.next_cursor {
        Some(cursor) if !cursor.is_empty() && cursor != fetched_for => Some(cursor.clone()),
        _ => None,
    }
}

pub fn cu_timeline_scoped(page: &CustomerTimeline, id: &str) -> bool {
    page.customer.id == id
}

pub enum CuRecord<'a> {
    Ready(&'a CuCustomer),
    History(&'a CuCustomer),
    Denied,
}

pub fn cu_record_ok(id: &str, section: &str) -> bool {
    !id.is_empty()
        && id.trim() == id
        && id.chars().count() <= 200
        && !id.chars().any(|ch| {
            ch.is_control() || ch.is_whitespace() || matches!(ch, '/' | '\\' | '%')
        })
        && CU_RECORD_SECTIONS.contains(&section)
}

pub fn cu_record<'a>(view: &'a CuView, id: &str, section: &str) -> CuRecord<'a> {
    if !cu_record_ok(id, section) {
        return CuRecord::Denied;
    }
    match view.customers.iter().find(|held| held.id == id) {
        Some(customer) if section == "history" => CuRecord::History(customer),
        Some(customer) => CuRecord::Ready(customer),
        None => CuRecord::Denied,
    }
}

fn cu_denied_card() -> Element {
    rsx! {
        section { class: "sal-card", aria_label: "Customer record unavailable",
            h2 { class: "sal-h2", "Customer unavailable" }
            p { class: "sal-muted", role: "alert", "{CU_RECORD_DENIED}" }
        }
    }
}

pub const CU_CONTACT_LISTS: [&str; 2] = ["prospects", "contacts"];

pub fn cu_contact_list_ok(list: &str) -> bool {
    CU_CONTACT_LISTS.contains(&list)
}

pub fn cu_contact_initial_list(list: &str) -> String {
    if cu_contact_list_ok(list) {
        list.to_owned()
    } else {
        "prospects".to_owned()
    }
}

pub fn cu_contact_prospect(row: &PlRow) -> bool {
    row.customer_id.is_none()
}

pub fn cu_contact_row(row: &PlRow) -> Row {
    let title = if !row.contact_name.trim().is_empty() {
        row.contact_name.clone()
    } else if !row.title.trim().is_empty() {
        row.title.clone()
    } else {
        row.id.clone()
    };
    let customer = row.customer_name.as_deref().unwrap_or("Prospect");
    let owner = row.owner_name.as_deref().unwrap_or("Owner unavailable");
    Row {
        id: row.id.clone(),
        title,
        sub: join_bits(&[customer, &pl_stage_text(row), owner, pl_next_date(row)]),
        amount: match (row.expected_minor, row.currency.as_deref()) {
            (Some(expected), Some(currency)) => money(expected, currency),
            _ => String::new(),
        },
    }
}

pub fn cu_contact_match(row: &PlRow, query: &str) -> bool {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return true;
    }
    format!(
        "{} {} {}",
        row.contact_name,
        row.customer_name.as_deref().unwrap_or(""),
        row.title
    )
    .to_lowercase()
    .contains(&needle)
}

pub fn cu_contact_rows_for(view: &PlView, list: &str, query: &str) -> Vec<Row> {
    if !cu_contact_list_ok(list) {
        return Vec::new();
    }
    view.items
        .iter()
        .filter(|held| list == "contacts" || cu_contact_prospect(held))
        .filter(|held| cu_contact_match(held, query))
        .map(cu_contact_row)
        .collect()
}

pub fn cu_contact_more_denied(error: Option<&SalesError>) -> bool {
    matches!(
        error,
        Some(SalesError::Forbidden) | Some(SalesError::Unauthorized)
    )
}

pub fn cu_contact_visible_rows(
    ready: Option<&PlView>,
    more_error: Option<&SalesError>,
    list: &str,
    query: &str,
) -> Vec<Row> {
    if cu_contact_more_denied(more_error) {
        return Vec::new();
    }
    match ready {
        Some(held) => cu_contact_rows_for(held, list, query),
        None => Vec::new(),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn cu_form_input(
    code: &str,
    name: &str,
    terms_text: &str,
    credit_text: &str,
    status: &str,
    email: &str,
    consent: &str,
    expected_version: Option<i64>,
) -> Result<CuInput, String> {
    let code = code.trim();
    if !(2..=40).contains(&code.chars().count()) || code.chars().any(char::is_control) {
        return Err("Use a customer code of 2 to 40 characters.".to_owned());
    }
    let name = name.trim();
    if !(2..=160).contains(&name.chars().count()) || name.chars().any(char::is_control) {
        return Err("Use a customer name of 2 to 160 characters.".to_owned());
    }
    let terms_text = terms_text.trim();
    let payment_terms_days = terms_text
        .parse::<i64>()
        .ok()
        .filter(|value| (0..=365).contains(value))
        .ok_or_else(|| "Use payment terms of 0 to 365 days.".to_owned())?;
    let credit_limit_minor = parse_price_minor(credit_text)
        .filter(|value| (0..=MAX_SAFE_VERSION).contains(value))
        .ok_or_else(|| "Enter a credit limit with up to two decimal places.".to_owned())?;
    let status = status.trim();
    if !CU_STATUSES.contains(&status) {
        return Err("Choose a customer status.".to_owned());
    }
    let email = email.trim();
    if email.chars().count() > 320
        || email.chars().any(char::is_control)
        || email.chars().any(char::is_whitespace)
        || (!email.is_empty()
            && !{
                let mut parts = email.split('@');
                let local = parts.next().unwrap_or_default();
                let domain = parts.next().unwrap_or_default();
                parts.next().is_none()
                    && !local.is_empty()
                    && domain.contains('.')
                    && !domain.starts_with('.')
                    && !domain.ends_with('.')
            })
    {
        return Err("Use a valid notification email address.".to_owned());
    }
    let consent = consent.trim();
    if !CU_CONSENTS.contains(&consent) {
        return Err("Choose a notification consent state.".to_owned());
    }
    if expected_version.is_some_and(|value| !(1..=MAX_SAFE_VERSION).contains(&value)) {
        return Err("Refresh the customer before saving.".to_owned());
    }
    Ok(CuInput {
        code: code.to_owned(),
        name: name.to_owned(),
        payment_terms_days,
        credit_limit_minor,
        status: status.to_owned(),
        notification_email: email.to_owned(),
        notification_consent: consent.to_owned(),
        expected_version,
    })
}

pub fn cu_key(id: &str, version: i64, nonce: &str) -> String {
    bounded_key("sales-customer-", id, format!("v{}-{}", version, nonce))
}

fn cu_receipt_text(receipt: &CuReceipt) -> String {
    format!(
        "Customer saved: {} (version {}).",
        receipt.id, receipt.version
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CuAttempt {
    id: Option<String>,
    input: CuInput,
    key: String,
}

#[allow(clippy::too_many_arguments)]
fn begin_cu_save(
    code_sig: Signal<String>,
    name_sig: Signal<String>,
    terms_sig: Signal<String>,
    credit_sig: Signal<String>,
    status_sig: Signal<String>,
    email_sig: Signal<String>,
    consent_sig: Signal<String>,
    edit_sig: Signal<Option<String>>,
    edit_ver_sig: Signal<String>,
    attempt_sig: Signal<Option<CuAttempt>>,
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
    let edit_id = edit_sig.read().clone();
    let expected_version = match &edit_id {
        Some(_) => {
            let held = edit_ver_sig.read();
            let parsed = held
                .trim()
                .parse::<i64>()
                .ok()
                .filter(|value| (1..=MAX_SAFE_VERSION).contains(value));
            match parsed {
                Some(value) => Some(value),
                None => {
                    fail("Refresh the customer before saving.".to_owned());
                    return;
                }
            }
        }
        None => None,
    };
    let input = match cu_form_input(
        &code_sig.read(),
        &name_sig.read(),
        &terms_sig.read(),
        &credit_sig.read(),
        &status_sig.read(),
        &email_sig.read(),
        &consent_sig.read(),
        expected_version,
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
    let key = cu_key(
        edit_id.as_deref().unwrap_or("new"),
        expected_version.unwrap_or(0),
        &nonce,
    );
    let mut a = attempt_sig;
    a.set(Some(CuAttempt {
        id: edit_id,
        input,
        key,
    }));
    let mut f = failed_sig;
    f.set(None);
    let mut m = notice_sig;
    m.set(None);
}

#[allow(non_snake_case)]
pub fn SalesCustomers(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    let scope = scope_key(&holding_slug, &port);
    rsx! {
        SalesCustomersBodyView { key: "{scope}", port: SalPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn SalesCustomersBodyView(port: SalPort, holding_slug: String) -> Element {
    sales_customers_body(port.0, holding_slug, None)
}

#[allow(non_snake_case)]
pub fn SalesCustomerRecord(
    port: Arc<dyn SalesPort>,
    holding_slug: String,
    id: String,
    record_section: String,
) -> Element {
    if !cu_record_ok(&id, &record_section) {
        return rsx! {
            div { class: "sal-root",
                style { "{CSS}" }
                {head("Sales customers", &holding_slug)}
                {cu_denied_card()}
            }
        };
    }
    let scope = scope_key(&holding_slug, &port);
    let key = format!("{scope} {id} {record_section}");
    rsx! {
        SalesCustomerRecordBodyView { key: "{key}", port: SalPort(port), holding_slug: holding_slug, customer_id: id, record_section: record_section }
    }
}

#[component]
fn SalesCustomerRecordBodyView(
    port: SalPort,
    holding_slug: String,
    customer_id: String,
    record_section: String,
) -> Element {
    sales_customers_body(port.0, holding_slug, Some((customer_id, record_section)))
}

pub const CU_DUP_RECORD_SECTIONS: [&str; 1] = ["overview"];

pub const CU_DUP_RECORD_DENIED: &str = "This record is unavailable in your current work scope.";

pub fn cu_dup_record_ok(id: &str, section: &str) -> bool {
    cu_record_ok(id, section) && CU_DUP_RECORD_SECTIONS.contains(&section)
}

pub enum CuDupRecord<'a> {
    Ready(&'a CuDupDetail),
    Denied,
}

pub fn cu_dup_record<'a>(
    detail: Option<&'a CuDupDetail>,
    id: &str,
    section: &str,
) -> CuDupRecord<'a> {
    if !cu_dup_record_ok(id, section) {
        return CuDupRecord::Denied;
    }
    match detail {
        Some(held) if held.row.id == id => CuDupRecord::Ready(held),
        _ => CuDupRecord::Denied,
    }
}

pub fn cu_dup_status_text(status: &str) -> String {
    match status {
        "pending" => "Pending".to_owned(),
        "distinct" => "Distinct".to_owned(),
        "duplicate" => "Duplicate".to_owned(),
        "merged" => "Merged".to_owned(),
        other => other.to_owned(),
    }
}

fn cu_dup_text(value: &str) -> String {
    if value.trim().is_empty() {
        "Not provided".to_owned()
    } else {
        value.to_owned()
    }
}

fn cu_dup_opt_text(value: &Option<String>) -> String {
    value
        .as_deref()
        .map(cu_dup_text)
        .unwrap_or_else(|| "Not provided".to_owned())
}

pub fn cu_dup_compare_rows(row: &CuDupRow) -> Vec<Row> {
    vec![
        Row {
            id: "code".to_owned(),
            title: "Customer code".to_owned(),
            sub: format!(
                "{} · {}",
                cu_dup_text(&row.left_code),
                cu_dup_text(&row.right_code)
            ),
            amount: String::new(),
        },
        Row {
            id: "tax".to_owned(),
            title: "Tax registration".to_owned(),
            sub: format!(
                "{} · {}",
                cu_dup_opt_text(&row.left_tax_registration),
                cu_dup_opt_text(&row.right_tax_registration)
            ),
            amount: String::new(),
        },
        Row {
            id: "status".to_owned(),
            title: "Record status".to_owned(),
            sub: format!(
                "{} · {}",
                cu_status_text(&row.left_status),
                cu_status_text(&row.right_status)
            ),
            amount: String::new(),
        },
    ]
}

pub fn cu_dup_outcome_text(row: &CuDupRow) -> String {
    let mut bits = vec![cu_dup_status_text(&row.status)];
    if let Some(canonical) = &row.canonical_customer_id {
        bits.push(format!("canonical {canonical}"));
    }
    if let Some(held) = &row.left_merged_into_id {
        bits.push(format!("left merged into {held}"));
    }
    if let Some(held) = &row.right_merged_into_id {
        bits.push(format!("right merged into {held}"));
    }
    bits.join(" · ")
}

pub fn cu_dup_history_row(event: &CuDupEvent) -> Row {
    Row {
        id: event.id.clone(),
        title: format!("Version {} · {}", event.version, event.action),
        sub: join_bits(&[&event.reason, &nt_occurred_text(event.created_at)]),
        amount: String::new(),
    }
}

pub fn cu_dup_review_note(row: &CuDupRow) -> &'static str {
    if row.can_review || row.can_reopen || row.can_merge {
        "Review actions are not available in this view yet."
    } else {
        "Review actions are unavailable in your current role."
    }
}

fn cu_dup_denied_card() -> Element {
    rsx! {
        section { class: "sal-card", aria_label: "Customer duplicate review unavailable",
            h2 { class: "sal-h2", "Duplicate review unavailable" }
            p { class: "sal-muted", role: "alert", "{CU_DUP_RECORD_DENIED}" }
        }
    }
}

#[allow(non_snake_case)]
pub fn SalesCustomerDuplicateRecord(
    port: Arc<dyn SalesPort>,
    holding_slug: String,
    id: String,
    record_section: String,
) -> Element {
    if !cu_dup_record_ok(&id, &record_section) {
        return rsx! {
            div { class: "sal-root",
                style { "{CSS}" }
                {head("Duplicate customer review", &holding_slug)}
                {cu_dup_denied_card()}
            }
        };
    }
    let scope = scope_key(&holding_slug, &port);
    let key = format!("{scope} {id} {record_section}");
    rsx! {
        SalesCustomerDuplicateRecordBodyView { key: "{key}", port: SalPort(port), holding_slug: holding_slug, review_id: id, record_section: record_section }
    }
}

#[component]
fn SalesCustomerDuplicateRecordBodyView(
    port: SalPort,
    holding_slug: String,
    review_id: String,
    record_section: String,
) -> Element {
    sales_customer_duplicate_body(port.0, holding_slug, review_id, record_section)
}

fn sales_customer_duplicate_body(
    port: Arc<dyn SalesPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    let first = port.clone();
    let wanted = id.clone();
    let report = use_resource(move || {
        let p = first.clone();
        let review = wanted.clone();
        async move {
            let tag = review.clone();
            let result = p.customer_duplicate_detail(&review).await;
            (tag, result)
        }
    });
    let retry_view = Callback::new(move |_: ()| {
        let mut r = report;
        r.restart();
    });
    let got = report.read();
    let (ready, waiting, view_error) = match current_view((*got).as_ref(), &id) {
        View::Ready(held) => (Some(held.clone()), false, None),
        View::Fail(error) => (None, false, Some(error.clone())),
        View::Wait => (None, true, None),
    };
    let empty: (Option<String>, String, Vec<Row>, String, Vec<Row>, String) =
        (None, String::new(), Vec::new(), String::new(), Vec::new(), String::new());
    let (title, outcome, compare_rows, evidence, history_rows, note) = match &ready {
        Some(detail) => match cu_dup_record(detail.as_ref(), &id, &section) {
            CuDupRecord::Ready(held) => (
                Some(format!("{} / {}", held.row.left_name, held.row.right_name)),
                cu_dup_outcome_text(&held.row),
                cu_dup_compare_rows(&held.row),
                held.row.evidence.clone(),
                held.history.iter().map(cu_dup_history_row).collect(),
                cu_dup_review_note(&held.row).to_owned(),
            ),
            CuDupRecord::Denied => empty,
        },
        None => empty,
    };
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head("Duplicate customer review", &holding_slug)}
            section { class: "sal-card", aria_label: "Customer duplicate review",
                if waiting {
                    p { class: "sal-muted", "Loading…" }
                }
                if let Some(error) = &view_error {
                    { fail_block(error, retry_view) }
                }
                if ready.is_some() && title.is_none() {
                    {cu_dup_denied_card()}
                }
                if let Some(name) = &title {
                    h2 { class: "sal-h2", "{name}" }
                    p { class: "sal-hint", "{outcome}" }
                    if !note.is_empty() {
                        p { class: "sal-hint", "{note}" }
                    }
                    h3 { class: "sal-h3", "Compare customer records" }
                    div { class: "sal-rows",
                        for row in compare_rows.iter() {
                            div {
                                key: "{row.id}",
                                class: "sal-line",
                                span {
                                    span { class: "sal-row-title", "{row.title}" }
                                    span { class: "sal-row-sub", "{row.sub}" }
                                }
                            }
                        }
                    }
                    h3 { class: "sal-h3", "Submitted evidence" }
                    p { class: "sal-muted", "{evidence}" }
                    h3 { class: "sal-h3", "Immutable decision history" }
                    if history_rows.is_empty() {
                        p { class: "sal-muted", "No decision history yet." }
                    }
                    div { class: "sal-rows",
                        for row in history_rows.iter() {
                            div {
                                key: "{row.id}",
                                class: "sal-line",
                                span {
                                    span { class: "sal-row-title", "{row.title}" }
                                    span { class: "sal-row-sub", "{row.sub}" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

pub const CU_AX_RECORD_SECTIONS: [&str; 1] = ["overview"];

pub const CU_AX_RECORD_DENIED: &str = "This record is unavailable in your current work scope.";

pub fn cu_ax_record_ok(id: &str, section: &str) -> bool {
    cu_record_ok(id, section) && CU_AX_RECORD_SECTIONS.contains(&section)
}

pub enum CuAxRecord<'a> {
    Ready(&'a CuAxDetail),
    Denied,
}

pub fn cu_ax_record<'a>(
    detail: Option<&'a CuAxDetail>,
    id: &str,
    section: &str,
) -> CuAxRecord<'a> {
    if !cu_ax_record_ok(id, section) {
        return CuAxRecord::Denied;
    }
    match detail {
        Some(held) if held.row.id == id => CuAxRecord::Ready(held),
        _ => CuAxRecord::Denied,
    }
}

pub fn cu_ax_status_text(status: &str) -> String {
    match status {
        "pending" => "Pending".to_owned(),
        "approved" => "Approved".to_owned(),
        "rejected" => "Rejected".to_owned(),
        "revoked" => "Revoked".to_owned(),
        other => other.to_owned(),
    }
}

pub fn cu_ax_outcome_text(row: &CuAxRow) -> String {
    join_bits(&[
        &cu_ax_status_text(&row.status),
        &row.customer_id,
        &row.email,
        &format!("version {}", row.version),
    ])
}

pub fn cu_ax_history_row(event: &CuAxEvent) -> Row {
    Row {
        id: format!("v{}-{}", event.version, event.action),
        title: format!("Version {} · {}", event.version, event.action),
        sub: join_bits(&[&event.reason, &nt_occurred_text(event.created_at)]),
        amount: String::new(),
    }
}

pub fn cu_ax_read_row(read: &CuAxRead, index: usize) -> Row {
    Row {
        id: format!("{}:{index}", read.read_at),
        title: nt_occurred_text(read.read_at),
        sub: format!(
            "binding version {} · projection {}",
            read.binding_version, read.projection_version
        ),
        amount: String::new(),
    }
}

fn cu_ax_denied_card() -> Element {
    rsx! {
        section { class: "sal-card", aria_label: "Customer access review unavailable",
            h2 { class: "sal-h2", "Customer access unavailable" }
            p { class: "sal-muted", role: "alert", "{CU_AX_RECORD_DENIED}" }
        }
    }
}

#[allow(non_snake_case)]
pub fn SalesCustomerAccessRecord(
    port: Arc<dyn SalesPort>,
    holding_slug: String,
    id: String,
    record_section: String,
) -> Element {
    if !cu_ax_record_ok(&id, &record_section) {
        return rsx! {
            div { class: "sal-root",
                style { "{CSS}" }
                {head("Customer access review", &holding_slug)}
                {cu_ax_denied_card()}
            }
        };
    }
    let scope = scope_key(&holding_slug, &port);
    let key = format!("{scope} {id} {record_section}");
    rsx! {
        SalesCustomerAccessRecordBodyView { key: "{key}", port: SalPort(port), holding_slug: holding_slug, access_id: id, record_section: record_section }
    }
}

#[component]
fn SalesCustomerAccessRecordBodyView(
    port: SalPort,
    holding_slug: String,
    access_id: String,
    record_section: String,
) -> Element {
    sales_customer_access_body(port.0, holding_slug, access_id, record_section)
}

fn sales_customer_access_body(
    port: Arc<dyn SalesPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    let first = port.clone();
    let wanted = id.clone();
    let report = use_resource(move || {
        let p = first.clone();
        let access = wanted.clone();
        async move {
            let tag = access.clone();
            let result = p.customer_access_detail(&access).await;
            (tag, result)
        }
    });
    let retry_view = Callback::new(move |_: ()| {
        let mut r = report;
        r.restart();
    });
    let got = report.read();
    let (ready, waiting, view_error) = match current_view((*got).as_ref(), &id) {
        View::Ready(held) => (Some(held.clone()), false, None),
        View::Fail(error) => (None, false, Some(error.clone())),
        View::Wait => (None, true, None),
    };
    let empty: (Option<String>, String, Vec<Row>, Vec<Row>) =
        (None, String::new(), Vec::new(), Vec::new());
    let (title, outcome, history_rows, read_rows) = match &ready {
        Some(detail) => match cu_ax_record(detail.as_ref(), &id, &section) {
            CuAxRecord::Ready(held) => (
                Some(held.row.number.clone()),
                cu_ax_outcome_text(&held.row),
                held.events.iter().map(cu_ax_history_row).collect(),
                held.reads
                    .iter()
                    .enumerate()
                    .map(|(index, read)| cu_ax_read_row(read, index))
                    .collect(),
            ),
            CuAxRecord::Denied => empty,
        },
        None => empty,
    };
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head("Customer access review", &holding_slug)}
            section { class: "sal-card", aria_label: "Customer access review",
                if waiting {
                    p { class: "sal-muted", "Loading…" }
                }
                if let Some(error) = &view_error {
                    { fail_block(error, retry_view) }
                }
                if ready.is_some() && title.is_none() {
                    {cu_ax_denied_card()}
                }
                if let Some(name) = &title {
                    h2 { class: "sal-h2", "{name}" }
                    p { class: "sal-hint", "{outcome}" }
                    h3 { class: "sal-h3", "Immutable decision history" }
                    if history_rows.is_empty() {
                        p { class: "sal-muted", "No decision history yet." }
                    }
                    div { class: "sal-rows",
                        for row in history_rows.iter() {
                            div {
                                key: "{row.id}",
                                class: "sal-line",
                                span {
                                    span { class: "sal-row-title", "{row.title}" }
                                    span { class: "sal-row-sub", "{row.sub}" }
                                }
                            }
                        }
                    }
                    h3 { class: "sal-h3", "Customer read audit" }
                    if read_rows.is_empty() {
                        p { class: "sal-muted", "No customer reads recorded." }
                    }
                    div { class: "sal-rows",
                        for row in read_rows.iter() {
                            div {
                                key: "{row.id}",
                                class: "sal-line",
                                span {
                                    span { class: "sal-row-title", "{row.title}" }
                                    span { class: "sal-row-sub", "{row.sub}" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

pub const CU_IX_STATUSES: [&str; 4] = ["", "pending", "applied", "rejected"];

pub fn cu_ix_status_text(status: &str) -> String {
    match status {
        "pending" => "Pending".to_owned(),
        "applied" => "Applied".to_owned(),
        "rejected" => "Rejected".to_owned(),
        other => other.to_owned(),
    }
}

pub fn cu_ix_row(row: &CuIxRow) -> Row {
    let title = if !row.customer_name.trim().is_empty() {
        row.customer_name.clone()
    } else if !row.customer_code.trim().is_empty() {
        row.customer_code.clone()
    } else {
        row.id.clone()
    };
    Row {
        id: row.id.clone(),
        title,
        sub: join_bits(&[
            &cu_ix_status_text(&row.status),
            &row.customer_code,
            &row.customer_id,
            &format!("version {}", row.version),
        ]),
        amount: String::new(),
    }
}

pub fn cu_ix_filter_input(status: &str, search: &str) -> Result<(String, String), String> {
    let status = status.trim().to_owned();
    if !CU_IX_STATUSES.contains(&status.as_str()) {
        return Err("Choose a review status: pending, applied, or rejected.".to_owned());
    }
    if !filter_search_ok(search) {
        return Err("Keep the search under 200 characters without control characters.".to_owned());
    }
    Ok((status, search.trim().to_owned()))
}

pub fn cu_ix_visible_rows(view: &CuIxView, status: &str, search: &str) -> Vec<Row> {
    let needle = search.trim().to_lowercase();
    view.rows
        .iter()
        .filter(|row| status.is_empty() || row.status == status)
        .filter(|row| {
            needle.is_empty()
                || format!(
                    "{} {} {}",
                    row.customer_name, row.customer_code, row.customer_id
                )
                .to_lowercase()
                .contains(&needle)
        })
        .map(cu_ix_row)
        .collect()
}

#[allow(non_snake_case)]
pub fn SalesCustomerIdentityReviews(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    let scope = scope_key(&holding_slug, &port);
    rsx! {
        SalesCustomerIdentityReviewsBodyView { key: "{scope}", port: SalPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn SalesCustomerIdentityReviewsBodyView(port: SalPort, holding_slug: String) -> Element {
    sales_customer_identity_reviews_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn sales_customer_identity_reviews_body(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    let s_search = use_signal(String::new);
    let s_status = use_signal(|| "pending".to_owned());
    let applied = use_signal(|| ("pending".to_owned(), String::new()));
    let filter_failed = use_signal(|| None::<String>);
    let first = port.clone();
    let view_resource = use_resource(move || {
        let p = first.clone();
        let filters = applied.read().clone();
        async move {
            let tag = filters.clone();
            (tag, p.customer_identity_workspace().await)
        }
    });
    let retry_view = Callback::new(move |_: ()| {
        let mut v = view_resource;
        v.restart();
    });
    let on_apply = Callback::new(move |_: ()| {
        match cu_ix_filter_input(&s_status.read(), &s_search.read()) {
            Ok(filters) => {
                let mut f = filter_failed;
                f.set(None);
                let mut a = applied;
                a.set(filters);
            }
            Err(message) => {
                let mut f = filter_failed;
                f.set(Some(message));
            }
        }
    });
    let on_pending = Callback::new(move |_: ()| {
        match cu_ix_filter_input("pending", &s_search.read()) {
            Ok(filters) => {
                let mut f = filter_failed;
                f.set(None);
                let mut s = s_status;
                s.set(filters.0.clone());
                let mut a = applied;
                a.set(filters);
            }
            Err(message) => {
                let mut f = filter_failed;
                f.set(Some(message));
            }
        }
    });
    let on_applied = Callback::new(move |_: ()| {
        match cu_ix_filter_input("applied", &s_search.read()) {
            Ok(filters) => {
                let mut f = filter_failed;
                f.set(None);
                let mut s = s_status;
                s.set(filters.0.clone());
                let mut a = applied;
                a.set(filters);
            }
            Err(message) => {
                let mut f = filter_failed;
                f.set(Some(message));
            }
        }
    });
    let on_rejected = Callback::new(move |_: ()| {
        match cu_ix_filter_input("rejected", &s_search.read()) {
            Ok(filters) => {
                let mut f = filter_failed;
                f.set(None);
                let mut s = s_status;
                s.set(filters.0.clone());
                let mut a = applied;
                a.set(filters);
            }
            Err(message) => {
                let mut f = filter_failed;
                f.set(Some(message));
            }
        }
    });
    let on_all = Callback::new(move |_: ()| {
        match cu_ix_filter_input("", &s_search.read()) {
            Ok(filters) => {
                let mut f = filter_failed;
                f.set(None);
                let mut s = s_status;
                s.set(filters.0.clone());
                let mut a = applied;
                a.set(filters);
            }
            Err(message) => {
                let mut f = filter_failed;
                f.set(Some(message));
            }
        }
    });
    let applied_now = applied.read().clone();
    let got = view_resource.read();
    let (ready_view, waiting, view_error) = match current_view((*got).as_ref(), &applied_now) {
        View::Ready(held) => (Some(held.clone()), false, None),
        View::Fail(error) => (None, false, Some(error.clone())),
        View::Wait => (None, true, None),
    };
    let status_text = s_status.read().clone();
    let search_text = s_search.read().clone();
    let filter_text = filter_failed.read().clone();
    let review_rows = ready_view
        .as_ref()
        .map(|held| cu_ix_visible_rows(held, &applied_now.0, &applied_now.1));
    let show_empty = review_rows.as_ref().is_some_and(|rows| rows.is_empty());
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head("Customer identity reviews", &holding_slug)}
            section { class: "sal-card", aria_label: "Customer identity reviews",
                h2 { class: "sal-h2", "Customer identity reviews" }
                p { class: "sal-hint", "Identity changes stay pending until an independent reviewer applies or rejects them. Your permission is checked again when these records are loaded." }
                div { class: "sal-action-row",
                    button {
                        class: if status_text == "pending" { "sal-btn" } else { "sal-btn sal-btn-ghost" },
                        aria_pressed: if status_text == "pending" { "true" } else { "false" },
                        onclick: move |_| on_pending.call(()),
                        "Pending"
                    }
                    button {
                        class: if status_text.is_empty() { "sal-btn" } else { "sal-btn sal-btn-ghost" },
                        aria_pressed: if status_text.is_empty() { "true" } else { "false" },
                        onclick: move |_| on_all.call(()),
                        "All statuses"
                    }
                    button {
                        class: if status_text == "applied" { "sal-btn" } else { "sal-btn sal-btn-ghost" },
                        aria_pressed: if status_text == "applied" { "true" } else { "false" },
                        onclick: move |_| on_applied.call(()),
                        "Applied"
                    }
                    button {
                        class: if status_text == "rejected" { "sal-btn" } else { "sal-btn sal-btn-ghost" },
                        aria_pressed: if status_text == "rejected" { "true" } else { "false" },
                        onclick: move |_| on_rejected.call(()),
                        "Rejected"
                    }
                }
                div { class: "sal-action-row",
                    input {
                        class: "sal-input",
                        r#type: "search",
                        value: "{search_text}",
                        placeholder: "Search review requests",
                        aria_label: "Search review requests",
                        oninput: move |evt| {
                            let mut s = s_search;
                            s.set(evt.value());
                        }
                    }
                    button {
                        class: "sal-btn sal-btn-ghost",
                        onclick: move |_| on_apply.call(()),
                        "Search"
                    }
                }
                if let Some(text) = &filter_text {
                    p { class: "sal-error", role: "alert", "{text}" }
                }
                if waiting {
                    p { class: "sal-muted", "Loading…" }
                }
                if let Some(error) = &view_error {
                    { fail_block(error, retry_view) }
                }
                if show_empty {
                    div { class: "sal-empty",
                        p { class: "sal-empty-title", "No review requests match" }
                        p { class: "sal-muted", "All statuses includes completed requests." }
                    }
                }
                if let Some(rows) = &review_rows {
                    if !rows.is_empty() {
                        div { class: "sal-rows",
                            for row in rows.iter() {
                                div {
                                    key: "{row.id}",
                                    class: "sal-line",
                                    span {
                                        span { class: "sal-row-title", "{row.title}" }
                                        span { class: "sal-row-sub", "{row.sub}" }
                                    }
                                }
                            }
                        }
                        p { class: "sal-muted", "{rows.len()} records loaded" }
                    }
                }
            }
        }
    }
}

pub const CU_IX_RECORD_SECTIONS: [&str; 1] = ["overview"];

pub const CU_IX_RECORD_DENIED: &str = "This record is unavailable in your current work scope.";

pub fn cu_ix_record_ok(id: &str, section: &str) -> bool {
    cu_record_ok(id, section) && CU_IX_RECORD_SECTIONS.contains(&section)
}

pub enum CuIxRecord<'a> {
    Ready(&'a CuIxRow),
    Denied,
}

pub fn cu_ix_record<'a>(view: Option<&'a CuIxView>, id: &str, section: &str) -> CuIxRecord<'a> {
    if !cu_ix_record_ok(id, section) {
        return CuIxRecord::Denied;
    }
    match view {
        Some(held) => match held.rows.iter().find(|row| row.id == id) {
            Some(row) => CuIxRecord::Ready(row),
            None => CuIxRecord::Denied,
        },
        None => CuIxRecord::Denied,
    }
}

pub fn cu_ix_outcome_text(row: &CuIxRow) -> String {
    join_bits(&[
        &cu_ix_status_text(&row.status),
        &row.customer_code,
        &row.customer_id,
        &format!("version {}", row.version),
    ])
}

pub fn cu_ix_review_note(row: &CuIxRow) -> &'static str {
    if row.can_review || row.can_resubmit {
        "Review actions are not available in this view yet."
    } else {
        "Review actions are unavailable in your current role."
    }
}

fn cu_ix_denied_card() -> Element {
    rsx! {
        section { class: "sal-card", aria_label: "Customer identity review unavailable",
            h2 { class: "sal-h2", "Identity review unavailable" }
            p { class: "sal-muted", role: "alert", "{CU_IX_RECORD_DENIED}" }
        }
    }
}

#[allow(non_snake_case)]
pub fn SalesCustomerIdentityReviewRecord(
    port: Arc<dyn SalesPort>,
    holding_slug: String,
    id: String,
    record_section: String,
) -> Element {
    if !cu_ix_record_ok(&id, &record_section) {
        return rsx! {
            div { class: "sal-root",
                style { "{CSS}" }
                {head("Customer identity review", &holding_slug)}
                {cu_ix_denied_card()}
            }
        };
    }
    let scope = scope_key(&holding_slug, &port);
    let key = format!("{scope} {id} {record_section}");
    rsx! {
        SalesCustomerIdentityReviewRecordBodyView { key: "{key}", port: SalPort(port), holding_slug: holding_slug, review_id: id, record_section: record_section }
    }
}

#[component]
fn SalesCustomerIdentityReviewRecordBodyView(
    port: SalPort,
    holding_slug: String,
    review_id: String,
    record_section: String,
) -> Element {
    sales_customer_identity_review_body(port.0, holding_slug, review_id, record_section)
}

fn sales_customer_identity_review_body(
    port: Arc<dyn SalesPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    let first = port.clone();
    let wanted = id.clone();
    let report = use_resource(move || {
        let p = first.clone();
        let review = wanted.clone();
        async move {
            let tag = review.clone();
            let result = p.customer_identity_workspace().await;
            (tag, result)
        }
    });
    let retry_view = Callback::new(move |_: ()| {
        let mut r = report;
        r.restart();
    });
    let got = report.read();
    let (ready, waiting, view_error) = match current_view((*got).as_ref(), &id) {
        View::Ready(held) => (Some(held.clone()), false, None),
        View::Fail(error) => (None, false, Some(error.clone())),
        View::Wait => (None, true, None),
    };
    let empty: (Option<String>, String, String, String) =
        (None, String::new(), String::new(), String::new());
    let (title, outcome, evidence, note) = match &ready {
        Some(held) => match cu_ix_record(Some(held), &id, &section) {
            CuIxRecord::Ready(row) => (
                Some(cu_ix_row(row).title),
                cu_ix_outcome_text(row),
                cu_dup_text(&row.evidence),
                cu_ix_review_note(row).to_owned(),
            ),
            CuIxRecord::Denied => empty,
        },
        None => empty,
    };
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head("Customer identity review", &holding_slug)}
            section { class: "sal-card", aria_label: "Customer identity review",
                if waiting {
                    p { class: "sal-muted", "Loading…" }
                }
                if let Some(error) = &view_error {
                    { fail_block(error, retry_view) }
                }
                if ready.is_some() && title.is_none() {
                    {cu_ix_denied_card()}
                }
                if let Some(name) = &title {
                    h2 { class: "sal-h2", "{name}" }
                    p { class: "sal-hint", "{outcome}" }
                    if !note.is_empty() {
                        p { class: "sal-hint", "{note}" }
                    }
                    h3 { class: "sal-h3", "Submitted evidence" }
                    p { class: "sal-muted", "{evidence}" }
                }
            }
        }
    }
}

pub const MC_RECORD_SECTIONS: [&str; 1] = ["overview"];

pub const MC_RECORD_DENIED: &str = "This record is unavailable in your current work scope.";

pub fn mc_record_ok(id: &str, source: &str, section: &str) -> bool {
    !id.trim().is_empty()
        && id.chars().count() <= 200
        && !id.chars().any(char::is_control)
        && source.chars().count() <= 180
        && !source.chars().any(char::is_control)
        && MC_RECORD_SECTIONS.contains(&section)
}

pub fn mc_source(source: &str) -> &str {
    let held = source.trim();
    if held.is_empty() {
        "Unspecified"
    } else {
        held
    }
}

pub fn mc_source_text(outcome: &RepOutcome) -> &str {
    mc_source(&outcome.source)
}

pub fn mc_campaign<'a>(view: &'a RepView, id: &str) -> Option<&'a RepOption> {
    let wanted = id.trim();
    if let Some(found) = view.campaigns.iter().find(|held| held.id == wanted) {
        return Some(found);
    }
    let mut named = view
        .campaigns
        .iter()
        .filter(|held| held.name.trim() == wanted);
    let Some(first) = named.next() else {
        return None;
    };
    if named.all(|held| held.id == first.id) {
        Some(first)
    } else {
        None
    }
}

pub enum McRecord<'a> {
    Ready(&'a RepOption, Vec<&'a RepOutcome>),
    Denied,
}

pub fn mc_record<'a>(view: &'a RepView, id: &str, source: &str, section: &str) -> McRecord<'a> {
    if !mc_record_ok(id, source, section) || !view.access.marketing {
        return McRecord::Denied;
    }
    match mc_campaign(view, id) {
        Some(campaign) if view.campaign_id.as_deref() == Some(campaign.id.as_str()) => {
            McRecord::Ready(
                campaign,
                view.outcomes
                    .iter()
                    .filter(|held| mc_source_text(held) == mc_source(source))
                    .collect(),
            )
        }
        _ => McRecord::Denied,
    }
}

fn mc_denied_card() -> Element {
    rsx! {
        section { class: "sal-card", aria_label: "Campaign sources record unavailable",
            h2 { class: "sal-h2", "Campaign sources unavailable" }
            p { class: "sal-muted", role: "alert", "{MC_RECORD_DENIED}" }
        }
    }
}

#[allow(non_snake_case)]
pub fn SalesCampaignSourcesRecord(
    port: Arc<dyn SalesPort>,
    holding_slug: String,
    id: String,
    source: String,
    record_section: String,
) -> Element {
    if !mc_record_ok(&id, &source, &record_section) {
        return rsx! {
            div { class: "sal-root",
                style { "{CSS}" }
                {head("Marketing campaign sources", &holding_slug)}
                {mc_denied_card()}
            }
        };
    }
    let scope = scope_key(&holding_slug, &port);
    let key = format!("{scope} {id} {source} {record_section}");
    rsx! {
        SalesCampaignSourcesRecordBodyView { key: "{key}", port: SalPort(port), holding_slug: holding_slug, campaign_id: id, source: source, record_section: record_section }
    }
}

#[component]
fn SalesCampaignSourcesRecordBodyView(
    port: SalPort,
    holding_slug: String,
    campaign_id: String,
    source: String,
    record_section: String,
) -> Element {
    sales_campaign_sources_body(port.0, holding_slug, campaign_id, source, record_section)
}

fn sales_campaign_sources_body(
    port: Arc<dyn SalesPort>,
    holding_slug: String,
    id: String,
    source: String,
    section: String,
) -> Element {
    let first = port.clone();
    let wanted = id.clone();
    let report = use_resource(move || {
        let p = first.clone();
        let campaign = wanted.clone();
        async move {
            let tag = campaign.clone();
            let all_filters = RepFilters {
                from: None,
                to: None,
                branch_id: None,
                property_id: None,
                campaign_id: None,
                owner_id: None,
            };
            let held = p.sales_report(&all_filters).await;
            let result = match held {
                Ok(found_view) => match mc_campaign(&found_view, &campaign) {
                    Some(found) => {
                        let filters = RepFilters {
                            from: None,
                            to: None,
                            branch_id: None,
                            property_id: None,
                            campaign_id: Some(found.id.clone()),
                            owner_id: None,
                        };
                        p.sales_report(&filters).await
                    }
                    None => Ok(found_view),
                },
                Err(error) => Err(error),
            };
            (tag, result)
        }
    });
    let retry_view = Callback::new(move |_: ()| {
        let mut r = report;
        r.restart();
    });
    let got = report.read();
    let (ready_view, waiting, view_error) = match current_view((*got).as_ref(), &id) {
        View::Ready(held) => (Some(held.clone()), false, None),
        View::Fail(error) => (None, false, Some(error.clone())),
        View::Wait => (None, true, None),
    };
    let (campaign_name, source_count, source_rows) = match &ready_view {
        Some(held) => match mc_record(held, &id, &source, &section) {
            McRecord::Ready(campaign, matched) => {
                let name = if campaign.name.trim().is_empty() {
                    id.clone()
                } else {
                    campaign.name.clone()
                };
                let count = matched.len();
                let rows = matched
                    .iter()
                    .map(|held| rep_outcome_row(held))
                    .collect();
                (Some(name), count, rows)
            }
            McRecord::Denied => (None, 0, Vec::new()),
        },
        None => (None, 0, Vec::new()),
    };
    let shown_source = mc_source(&source).to_owned();
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head("Marketing campaign sources", &holding_slug)}
            section { class: "sal-card", aria_label: "Campaign sources record",
                if waiting {
                    p { class: "sal-muted", "Loading…" }
                }
                if let Some(error) = &view_error {
                    { fail_block(error, retry_view) }
                }
                if ready_view.is_some() && campaign_name.is_none() {
                    {mc_denied_card()}
                }
                if let Some(name) = &campaign_name {
                    h2 { class: "sal-h2", "{name}" }
                    p { class: "sal-hint", "Source: {shown_source}" }
                    p { class: "sal-hint", "{source_count} source records" }
                    if source_rows.is_empty() {
                        p { class: "sal-muted", "No source records in this scope." }
                    }
                    div { class: "sal-rows",
                        for row in source_rows.iter() {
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
            }
        }
    }
}

pub const MKC_RECORD_SECTIONS: [&str; 1] = ["overview"];

pub const MKC_RECORD_DENIED: &str = "This record is unavailable in your current work scope.";

pub fn mkc_record_ok(id: &str, section: &str) -> bool {
    !id.is_empty()
        && id.trim() == id
        && id.chars().count() <= 200
        && !id.chars().any(|ch| {
            ch.is_control() || ch.is_whitespace() || matches!(ch, '/' | '\\' | '%')
        })
        && MKC_RECORD_SECTIONS.contains(&section)
}

fn mkc_denied_card() -> Element {
    rsx! {
        section { class: "sal-card", aria_label: "Marketing candidate record unavailable",
            h2 { class: "sal-h2", "Marketing candidate unavailable" }
            p { class: "sal-muted", role: "alert", "{MKC_RECORD_DENIED}" }
        }
    }
}

pub fn mc_landing_campaigns<'a>(view: &'a RepView) -> Option<Vec<&'a RepOption>> {
    if !view.access.marketing {
        return None;
    }
    Some(view.campaigns.iter().collect())
}

pub fn mc_campaign_href(holding_slug: &str, campaign_id: &str) -> Option<String> {
    if holding_slug.is_empty()
        || holding_slug.trim() != holding_slug
        || holding_slug.contains('/')
        || holding_slug.contains('\\')
        || holding_slug.contains('%')
        || holding_slug
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
        || !mkc_record_ok(campaign_id, "overview")
    {
        return None;
    }
    Some(format!(
        "/holdings/{holding_slug}/@record/customers-sales/marketing/records/marketing_campaign_sources/{campaign_id}/overview"
    ))
}

fn mc_denied_landing_card() -> Element {
    rsx! {
        section { class: "sal-card", aria_label: "Marketing unavailable",
            h2 { class: "sal-h2", "Marketing unavailable" }
            p { class: "sal-muted", role: "alert", "{MC_RECORD_DENIED}" }
        }
    }
}

#[allow(non_snake_case)]
pub fn SalesMarketing(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}marketing", scope_key(&holding_slug, &port));
    rsx! {
        SalesMarketingBodyView { key: "{scope}", port: SalPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn SalesMarketingBodyView(port: SalPort, holding_slug: String) -> Element {
    sales_marketing_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn sales_marketing_body(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let report = use_resource(move || {
        let p = first.clone();
        async move {
            let landing_filters = RepFilters {
                from: None,
                to: None,
                branch_id: None,
                property_id: None,
                campaign_id: None,
                owner_id: None,
            };
            p.sales_report(&landing_filters).await
        }
    });
    let retry_view = Callback::new(move |_: ()| {
        let mut r = report;
        r.restart();
    });
    let got = report.read();
    let (ready_view, waiting, view_error) = match view((*got).as_ref()) {
        View::Ready(held) => (Some(held.clone()), false, None),
        View::Fail(error) => (None, false, Some(error.clone())),
        View::Wait => (None, true, None),
    };
    let landing = ready_view.as_ref().and_then(mc_landing_campaigns);
    let denied = ready_view.is_some() && landing.is_none();
    let rows: Vec<(String, String, Option<String>)> = landing
        .as_ref()
        .map(|held| {
            held.iter()
                .map(|campaign| {
                    let title = if campaign.name.trim().is_empty() {
                        campaign.id.clone()
                    } else {
                        campaign.name.clone()
                    };
                    (
                        campaign.id.clone(),
                        title,
                        mc_campaign_href(&holding_slug, &campaign.id),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head("Marketing", &holding_slug)}
            section { class: "sal-card", aria_label: "Marketing",
                h2 { class: "sal-h2", "Marketing" }
                if waiting {
                    p { class: "sal-muted", "Loading…" }
                }
                if let Some(error) = &view_error {
                    { fail_block(error, retry_view) }
                }
                if denied {
                    {mc_denied_landing_card()}
                }
                if let Some(campaigns) = &landing {
                    if campaigns.is_empty() {
                        p { class: "sal-muted", "No campaigns in this scope." }
                    }
                    div { class: "sal-rows",
                        for row in rows.iter() {
                            div {
                                key: "{row.0}",
                                class: "sal-line",
                                span {
                                    span { class: "sal-row-title", "{row.1}" }
                                    span { class: "sal-row-sub", "{row.0}" }
                                }
                                if let Some(href) = row.2.as_ref() {
                                    a { class: "sal-btn sal-btn-ghost", href: "{href}", "Campaign sources" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn mkc_detail_scoped<'a>(want_id: &str, detail: &'a MkcDetail) -> Option<&'a MkcDetail> {
    if mkc_record_ok(want_id, "overview")
        && detail.candidate.id == want_id
        && mkc_record_ok(&detail.candidate.id, "overview")
        && matches!(
            detail.candidate.status.as_str(),
            "pending" | "handed_off" | "rejected"
        )
        && (1..=MAX_SAFE_VERSION).contains(&detail.candidate.version)
    {
        Some(detail)
    } else {
        None
    }
}

pub fn mkc_candidate_row(candidate: &MkcCandidate) -> Row {
    Row {
        id: candidate.id.clone(),
        title: candidate.contact_name.clone(),
        sub: join_bits(&[&candidate.form_name, &candidate.status]),
        amount: format!("v{}", candidate.version),
    }
}

pub fn mkc_history_rows(detail: &MkcDetail) -> Vec<Row> {
    detail
        .history
        .iter()
        .map(|event| Row {
            id: event.id.clone(),
            title: event.event_type.clone(),
            sub: join_bits(&[&event.channel, &event.evidence]),
            amount: format!("v{}", event.version),
        })
        .collect()
}

pub fn mkc_lead_href(holding_slug: &str, lead_id: &str) -> Option<String> {
    if holding_slug.is_empty()
        || holding_slug.trim() != holding_slug
        || holding_slug.contains('/')
        || holding_slug.contains('\\')
        || holding_slug.contains('%')
        || holding_slug
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
        || !mkc_record_ok(lead_id, "overview")
    {
        return None;
    }
    Some(format!(
        "/holdings/{holding_slug}/customers-sales/sales/pipeline/{lead_id}/overview"
    ))
}

#[allow(non_snake_case)]
pub fn SalesMarketingCandidateRecord(
    port: Arc<dyn SalesPort>,
    holding_slug: String,
    id: String,
    record_section: String,
) -> Element {
    if !mkc_record_ok(&id, &record_section) {
        return rsx! {
            div { class: "sal-root",
                style { "{CSS}" }
                {head("Marketing candidate", &holding_slug)}
                {mkc_denied_card()}
            }
        };
    }
    let scope = format!(
        "{}\u{1f}{id}\u{1f}{record_section}",
        scope_key(&holding_slug, &port)
    );
    rsx! {
        SalesMarketingCandidateRecordBodyView { key: "{scope}", port: SalPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn SalesMarketingCandidateRecordBodyView(
    port: SalPort,
    holding_slug: String,
    id: String,
) -> Element {
    mkc_candidate_record_body(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn mkc_candidate_record_body(
    port: Arc<dyn SalesPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let held_id = id.clone();
    let viewrun = use_resource(move || {
        let p = port.clone();
        let wanted = held_id.clone();
        async move { p.marketing_candidate_detail(&wanted).await }
    });
    let retry_view = Callback::new(move |_: ()| {
        let mut v = viewrun;
        v.restart();
    });
    let got = viewrun.read();
    let ready_detail: Option<MkcDetail> = match &*got {
        Some(Ok(Some(detail))) => mkc_detail_scoped(&id, detail).cloned(),
        _ => None,
    };
    let missing = matches!(&*got, Some(Ok(None)))
        || (matches!(&*got, Some(Ok(Some(_)))) && ready_detail.is_none());
    let waiting = got.is_none();
    let view_error = match &*got {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let record_row = ready_detail
        .as_ref()
        .map(|detail| mkc_candidate_row(&detail.candidate));
    let history_rows = ready_detail
        .as_ref()
        .map(mkc_history_rows)
        .unwrap_or_default();
    let lead_href = ready_detail
        .as_ref()
        .and_then(|detail| detail.candidate.crm_lead_id.as_deref())
        .and_then(|lead| mkc_lead_href(&holding_slug, lead));
    let history_empty = ready_detail.is_some() && history_rows.is_empty();
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head("Marketing candidate", &holding_slug)}
            section { class: "sal-card", aria_label: "Marketing candidate",
                h2 { class: "sal-h2", "Marketing candidate" }
                if waiting {
                    p { class: "sal-muted", "Loading…" }
                }
                if let Some(error) = &view_error {
                    { fail_block(error, retry_view) }
                }
                if missing {
                    { not_found("Marketing candidate") }
                }
                if let Some(row) = &record_row {
                    div { class: "sal-line",
                        span {
                            span { class: "sal-row-title", "{row.title}" }
                            span { class: "sal-row-sub", "{row.sub}" }
                        }
                        span { class: "sal-row-amount", "{row.amount}" }
                    }
                }
                if let Some(href) = &lead_href {
                    a { class: "sal-btn sal-btn-ghost", href: "{href}", "Open CRM lead" }
                }
                if ready_detail.is_some() {
                    h3 { class: "sal-h2", "Engagement history" }
                }
                if history_empty {
                    p { class: "sal-muted", "No engagement history." }
                }
                if !history_rows.is_empty() {
                    div { class: "sal-rows",
                        for row in history_rows {
                            div { key: "{row.id}", class: "sal-line",
                                span {
                                    span { class: "sal-row-title", "{row.title}" }
                                    span { class: "sal-row-sub", "{row.sub}" }
                                }
                                span { class: "sal-row-amount", "{row.amount}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn SalesCustomerContacts(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    SalesCustomerContactsList(port, holding_slug, "prospects".to_owned())
}

#[allow(non_snake_case)]
pub fn SalesCustomerContactsList(
    port: Arc<dyn SalesPort>,
    holding_slug: String,
    list: String,
) -> Element {
    let initial = cu_contact_initial_list(&list);
    let scope = scope_key(&holding_slug, &port);
    let key = format!("{scope} {initial}");
    rsx! {
        SalesCustomerContactsBodyView { key: "{key}", port: SalPort(port), holding_slug: holding_slug, initial_list: initial }
    }
}

#[component]
fn SalesCustomerContactsBodyView(
    port: SalPort,
    holding_slug: String,
    initial_list: String,
) -> Element {
    sales_customer_contacts_body(port.0, holding_slug, initial_list)
}

#[allow(non_snake_case)]
fn sales_customer_contacts_body(
    port: Arc<dyn SalesPort>,
    holding_slug: String,
    initial_list: String,
) -> Element {
    let s_search = use_signal(String::new);
    let s_list = use_signal(move || cu_contact_initial_list(&initial_list));
    let applied = use_signal(|| PlFilters {
        search: String::new(),
        stage: None,
        cursor: None,
    });
    let filter_failed = use_signal(|| None::<String>);
    let first = port.clone();
    let view_resource = use_resource(move || {
        let p = first.clone();
        let filters = applied.read().clone();
        async move {
            let tag = filters.clone();
            (tag, p.sales_pipeline(&filters).await)
        }
    });
    let s_extra = use_signal(Vec::<PlRow>::new);
    let s_tail = use_signal(|| None::<String>);
    let s_more_for = use_signal(|| None::<String>);
    let s_more_failed = use_signal(|| None::<SalesError>);
    let second = port.clone();
    let morerun = use_resource(move || {
        let p = second.clone();
        let base = applied.read().clone();
        async move {
            let cur = s_more_for.read().clone();
            match cur {
                Some(c) => {
                    let filters = PlFilters {
                        search: base.search.clone(),
                        stage: base.stage.clone(),
                        cursor: Some(c.clone()),
                    };
                    Some(((base.clone(), c.clone()), p.sales_pipeline(&filters).await))
                }
                None => None,
            }
        }
    });
    use_effect(move || {
        let applied_now = applied.read().clone();
        let page = match current_view((*view_resource.read()).as_ref(), &applied_now) {
            View::Ready(page) => page.clone(),
            _ => return,
        };
        let mut e = s_extra;
        e.set(Vec::new());
        let mut t = s_tail;
        t.set(page.next_cursor.clone().filter(|cursor| !cursor.is_empty()));
        let mut f = s_more_failed;
        f.set(None);
        let mut m = s_more_for;
        m.set(None);
    });
    use_effect(move || {
        let current = s_more_for.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*morerun.read()).clone();
        let Some(Some((came_tag, result))) = outcome else {
            return;
        };
        if came_tag != (applied.read().clone(), current.clone()) {
            return;
        }
        let mut m = s_more_for;
        m.set(None);
        match result {
            Ok(page) => {
                let applied_now = applied.read().clone();
                let first_items =
                    match current_view((*view_resource.read()).as_ref(), &applied_now) {
                        View::Ready(first) => first.items.clone(),
                        _ => Vec::new(),
                    };
                let mut seen = first_items;
                seen.extend(s_extra.read().iter().cloned());
                let fresh = pl_merge(&seen, &page);
                let tail_cursor = pl_next_tail(&current, &page);
                let mut merged_extra = s_extra.read().clone();
                merged_extra.extend(fresh);
                let mut e = s_extra;
                e.set(merged_extra);
                let mut t = s_tail;
                t.set(tail_cursor);
                let mut f = s_more_failed;
                f.set(None);
            }
            Err(error) => {
                let mut f = s_more_failed;
                f.set(Some(error));
            }
        }
    });
    let retry_view = Callback::new(move |_: ()| {
        let mut e = s_extra;
        e.set(Vec::new());
        let mut t = s_tail;
        t.set(None);
        let mut m = s_more_for;
        m.set(None);
        let mut f = s_more_failed;
        f.set(None);
        let mut v = view_resource;
        v.restart();
    });
    let retry_more = Callback::new(move |_: ()| {
        if let Some(cursor) = s_tail.read().clone() {
            let mut m = s_more_for;
            m.set(Some(cursor));
        }
    });
    let on_apply = Callback::new(move |_: ()| {
        match pl_filters_input(&s_search.read(), "") {
            Ok(filters) => {
                let mut f = filter_failed;
                f.set(None);
                let mut a = applied;
                a.set(filters);
            }
            Err(message) => {
                let mut f = filter_failed;
                f.set(Some(message));
            }
        }
    });
    let on_prospects = Callback::new(move |_: ()| {
        let mut l = s_list;
        l.set("prospects".to_owned());
    });
    let on_contacts = Callback::new(move |_: ()| {
        let mut l = s_list;
        l.set("contacts".to_owned());
    });
    let applied_now = applied.read().clone();
    let got = view_resource.read();
    let ready_view = match current_view((*got).as_ref(), &applied_now) {
        View::Ready(page) => Some(page.clone()),
        _ => None,
    };
    let view_error = match current_view((*got).as_ref(), &applied_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let waiting = matches!(
        current_view((*got).as_ref(), &applied_now),
        View::Wait
    );
    let list_text = s_list.read().clone();
    let search_text = s_search.read().clone();
    let filter_text = filter_failed.read().clone();
    let extra_items = s_extra.read().clone();
    let merged_view = ready_view.as_ref().map(|held| {
        let mut merged = held.clone();
        merged.items.extend(extra_items.iter().cloned());
        merged
    });
    let more_cursor = s_tail.read().clone();
    let more_busy = s_more_for.read().is_some();
    let more_error = s_more_failed.read().clone();
    let rows_denied = cu_contact_more_denied(more_error.as_ref());
    let contact_rows =
        cu_contact_visible_rows(merged_view.as_ref(), more_error.as_ref(), &list_text, "");
    let show_more = !waiting && view_error.is_none() && more_error.is_none() && more_cursor.is_some();
    let view_empty = merged_view.as_ref().is_some_and(|held| held.items.is_empty());
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head("Sales customers — contacts", &holding_slug)}
            section { class: "sal-card", aria_label: "Prospects and contacts",
                h2 { class: "sal-h2", "Prospects and contacts" }
                p { class: "sal-hint", "Prospects stay separate until their customer link is reviewed. Your permission is checked again when these records are loaded." }
                div { class: "sal-action-row",
                    button {
                        class: if list_text == "prospects" { "sal-btn" } else { "sal-btn sal-btn-ghost" },
                        aria_pressed: if list_text == "prospects" { "true" } else { "false" },
                        onclick: move |_| on_prospects.call(()),
                        "Prospects"
                    }
                    button {
                        class: if list_text == "contacts" { "sal-btn" } else { "sal-btn sal-btn-ghost" },
                        aria_pressed: if list_text == "contacts" { "true" } else { "false" },
                        onclick: move |_| on_contacts.call(()),
                        "Contacts"
                    }
                }
                div { class: "sal-action-row",
                    input {
                        class: "sal-input",
                        r#type: "search",
                        value: "{search_text}",
                        placeholder: "Search prospects and contacts",
                        aria_label: "Search prospects and contacts",
                        oninput: move |evt| {
                            let mut s = s_search;
                            s.set(evt.value());
                        }
                    }
                    button {
                        class: "sal-btn sal-btn-ghost",
                        onclick: move |_| on_apply.call(()),
                        "Search"
                    }
                }
                if let Some(text) = &filter_text {
                    p { class: "sal-error", role: "alert", "{text}" }
                }
                if waiting {
                    p { class: "sal-muted", "Loading…" }
                }
                if let Some(error) = &view_error {
                    { fail_block(error, retry_view) }
                }
                if let Some(held_view) = &merged_view {
                    if view_empty {
                        div { class: "sal-empty",
                            p { class: "sal-empty-title", "No prospects or contacts yet" }
                            p { class: "sal-muted", "New records will appear here as soon as they arrive." }
                        }
                    } else if contact_rows.is_empty() && !rows_denied {
                        p { class: "sal-muted", "No matching records in this scope." }
                    }
                    div { class: "sal-rows",
                        for row in contact_rows.clone() {
                            p { class: "sal-hint", "{row.title} — {row.sub}" }
                        }
                    }
                    if let Some(error) = &more_error {
                        { fail_block(error, retry_more) }
                    }
                    if show_more {
                        div { class: "sal-more",
                            button {
                                class: "sal-btn sal-btn-ghost",
                                disabled: more_busy,
                                aria_label: "Load more prospects and contacts",
                                onclick: move |_| {
                                    if let Some(cursor) = more_cursor.clone() {
                                        let mut m = s_more_for;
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
                    if !rows_denied {
                        p { class: "sal-muted", "{held_view.items.len()} records loaded" }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
fn sales_customers_body(
    port: Arc<dyn SalesPort>,
    holding_slug: String,
    preselect: Option<(String, String)>,
) -> Element {
    let notice = use_signal(|| None::<String>);
    let first = port.clone();
    let view = use_resource(move || {
        let p = first.clone();
        async move { p.customer_workspace().await }
    });
    let s_code = use_signal(String::new);
    let s_name = use_signal(String::new);
    let s_terms = use_signal(|| "30".to_owned());
    let s_credit = use_signal(|| "0".to_owned());
    let s_status = use_signal(|| "active".to_owned());
    let s_email = use_signal(String::new);
    let s_consent = use_signal(|| "unknown".to_owned());
    let s_edit = use_signal(|| None::<String>);
    let s_edit_ver = use_signal(String::new);
    let s_picked = use_signal(|| None::<String>);
    let s_seeded = use_signal(|| false);
    let s_denied = use_signal(|| false);
    let s_history = use_signal(|| false);
    let s_hist_id = use_signal(|| None::<String>);
    let s_tl_req = use_signal(|| None::<(String, Option<String>)>);
    let s_tl_items = use_signal(Vec::<TlItem>::new);
    let s_tl_tail = use_signal(|| None::<String>);
    let s_tl_failed = use_signal(|| None::<SalesError>);
    let s_attempt = use_signal(|| None::<CuAttempt>);
    let s_failed = use_signal(|| None::<SalesError>);
    let second = port.clone();
    let saverun = use_resource(move || {
        let p = second.clone();
        async move {
            let a = s_attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.save_customer(a.id.as_deref(), &a.input, &a.key).await,
                )),
                None => None,
            }
        }
    });
    let tl_first = port.clone();
    let tlrun = use_resource(move || {
        let p = tl_first.clone();
        async move {
            let req = s_tl_req.read().clone();
            match req {
                Some((id, cursor)) => Some((
                    (id.clone(), cursor.clone()),
                    p.customer_timeline(&id, cursor.as_deref()).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = s_attempt.read().clone() else {
            return;
        };
        let outcome = (*saverun.read()).clone();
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
                m.set(Some(cu_receipt_text(&receipt)));
                let mut cd = s_code;
                cd.set(String::new());
                let mut nm = s_name;
                nm.set(String::new());
                let mut tm = s_terms;
                tm.set("30".to_owned());
                let mut cr = s_credit;
                cr.set("0".to_owned());
                let mut st = s_status;
                st.set("active".to_owned());
                let mut em = s_email;
                em.set(String::new());
                let mut cn = s_consent;
                cn.set("unknown".to_owned());
                let mut ed = s_edit;
                ed.set(None);
                let mut ev = s_edit_ver;
                ev.set(String::new());
                let mut pk = s_picked;
                pk.set(None);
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
    use_effect(move || {
        let want = s_tl_req.read().clone();
        let Some(want) = want else {
            return;
        };
        let outcome = (*tlrun.read()).clone();
        let Some(Some((came, result))) = outcome else {
            return;
        };
        if came != want {
            return;
        }
        let hist_now = s_hist_id.read().clone();
        if hist_now.as_deref() != Some(came.0.as_str()) {
            return;
        }
        let visible = match &*view.read() {
            Some(Ok(held)) => held.customers.iter().any(|held| held.id == came.0),
            _ => false,
        };
        if !visible {
            return;
        }
        let mut r = s_tl_req;
        r.set(None);
        match result {
            Ok(page) => {
                if !cu_timeline_scoped(&page, &came.0) {
                    return;
                }
                let fetched_for = came.1.as_deref().unwrap_or("");
                let fresh = cu_timeline_merge(&s_tl_items.read(), &page);
                let tail_cursor = cu_timeline_tail(fetched_for, &page);
                let mut merged = s_tl_items.read().clone();
                merged.extend(fresh);
                let mut items = s_tl_items;
                items.set(merged);
                let mut t = s_tl_tail;
                t.set(tail_cursor);
                let mut f = s_tl_failed;
                f.set(None);
            }
            Err(error) => {
                let mut f = s_tl_failed;
                f.set(Some(error));
            }
        }
    });
    let seed_target = preselect.clone();
    use_effect(move || {
        let Some((seed_id, seed_section)) = seed_target.clone() else {
            return;
        };
        if *s_seeded.read() {
            return;
        }
        let got = view.read();
        let Some(Ok(held)) = &*got else {
            return;
        };
        match cu_record(held, &seed_id, &seed_section) {
            CuRecord::Ready(customer) => {
                let text = format!(
                    "Editing {} ({}). Saving updates this customer at its current version; use New customer to clear the form instead.",
                    customer.name, customer.code
                );
                let mut pk = s_picked;
                pk.set(Some(text));
                let mut cd = s_code;
                cd.set(customer.code.clone());
                let mut nm = s_name;
                nm.set(customer.name.clone());
                let mut tm = s_terms;
                tm.set(customer.payment_terms_days.to_string());
                let mut cr = s_credit;
                cr.set(price_text(customer.credit_limit_minor));
                let mut st = s_status;
                st.set(customer.status.clone());
                let mut em = s_email;
                em.set(customer.notification_email.clone());
                let mut cn = s_consent;
                cn.set(customer.notification_consent.clone());
                let mut ed = s_edit;
                ed.set(Some(customer.id.clone()));
                let mut ev = s_edit_ver;
                ev.set(customer.version.to_string());
                let mut dn = s_denied;
                dn.set(false);
                let mut hs = s_history;
                hs.set(false);
                let mut hi = s_hist_id;
                hi.set(None);
                let mut rq = s_tl_req;
                rq.set(None);
                let mut ti = s_tl_items;
                ti.set(Vec::new());
                let mut tt = s_tl_tail;
                tt.set(None);
                let mut tf = s_tl_failed;
                tf.set(None);
            }
            CuRecord::History(customer) => {
                let mut dn = s_denied;
                dn.set(false);
                let mut hs = s_history;
                hs.set(true);
                let mut hi = s_hist_id;
                hi.set(Some(customer.id.clone()));
                let mut ti = s_tl_items;
                ti.set(Vec::new());
                let mut tt = s_tl_tail;
                tt.set(None);
                let mut tf = s_tl_failed;
                tf.set(None);
                let mut rq = s_tl_req;
                rq.set(Some((customer.id.clone(), None)));
            }
            CuRecord::Denied => {
                let mut dn = s_denied;
                dn.set(true);
                let mut hs = s_history;
                hs.set(false);
                let mut hi = s_hist_id;
                hi.set(None);
                let mut rq = s_tl_req;
                rq.set(None);
                let mut ti = s_tl_items;
                ti.set(Vec::new());
                let mut tt = s_tl_tail;
                tt.set(None);
                let mut tf = s_tl_failed;
                tf.set(None);
            }
        }
        let mut sd = s_seeded;
        sd.set(true);
    });
    let busy = s_attempt.read().is_some();
    let retry_view = Callback::new(move |_: ()| {
        let mut v = view;
        v.restart();
    });
    let retry_save = Callback::new(move |_: ()| {
        let mut f = s_failed;
        f.set(None);
        if s_attempt.read().is_some() {
            let mut r = saverun;
            r.restart();
        } else {
            let mut v = view;
            v.restart();
        }
    });
    let retry_tl = Callback::new(move |_: ()| {
        if s_tl_req.read().is_some() {
            return;
        }
        let Some(hid) = s_hist_id.read().clone() else {
            return;
        };
        let cursor = s_tl_tail.read().clone();
        let mut f = s_tl_failed;
        f.set(None);
        let mut r = s_tl_req;
        r.set(Some((hid, cursor)));
    });
    let more_tl = Callback::new(move |_: ()| {
        if s_tl_req.read().is_some() {
            return;
        }
        let Some(hid) = s_hist_id.read().clone() else {
            return;
        };
        let Some(cursor) = s_tl_tail.read().clone() else {
            return;
        };
        let mut f = s_tl_failed;
        f.set(None);
        let mut r = s_tl_req;
        r.set(Some((hid, Some(cursor))));
    });
    let on_save = Callback::new(move |_: ()| {
        begin_cu_save(
            s_code, s_name, s_terms, s_credit, s_status, s_email, s_consent, s_edit, s_edit_ver,
            s_attempt, s_failed, notice,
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
    let rows: Vec<(CuCustomer, Callback<()>)> = ready_view
        .as_ref()
        .map(|held| {
            held.customers
                .clone()
                .into_iter()
                .map(|customer| {
                    let shown = customer.clone();
                    let on_pick = Callback::new(move |_: ()| {
                        let text = format!(
                            "Editing {} ({}). Saving updates this customer at its current version; use New customer to clear the form instead.",
                            customer.name, customer.code
                        );
                        let mut pk = s_picked;
                        pk.set(Some(text));
                        let mut dn = s_denied;
                        dn.set(false);
                        let mut hs = s_history;
                        hs.set(false);
                        let mut hi = s_hist_id;
                        hi.set(None);
                        let mut rq = s_tl_req;
                        rq.set(None);
                        let mut ti = s_tl_items;
                        ti.set(Vec::new());
                        let mut tt = s_tl_tail;
                        tt.set(None);
                        let mut tf = s_tl_failed;
                        tf.set(None);
                        let mut sd = s_seeded;
                        sd.set(true);
                        let mut cd = s_code;
                        cd.set(customer.code.clone());
                        let mut nm = s_name;
                        nm.set(customer.name.clone());
                        let mut tm = s_terms;
                        tm.set(customer.payment_terms_days.to_string());
                        let mut cr = s_credit;
                        cr.set(price_text(customer.credit_limit_minor));
                        let mut st = s_status;
                        st.set(customer.status.clone());
                        let mut em = s_email;
                        em.set(customer.notification_email.clone());
                        let mut cn = s_consent;
                        cn.set(customer.notification_consent.clone());
                        let mut ed = s_edit;
                        ed.set(Some(customer.id.clone()));
                        let mut ev = s_edit_ver;
                        ev.set(customer.version.to_string());
                    });
                    (shown, on_pick)
                })
                .collect()
        })
        .unwrap_or_default();
    let on_new = Callback::new(move |_: ()| {
        let mut pk = s_picked;
        pk.set(None);
        let mut dn = s_denied;
        dn.set(false);
        let mut hs = s_history;
        hs.set(false);
        let mut hi = s_hist_id;
        hi.set(None);
        let mut rq = s_tl_req;
        rq.set(None);
        let mut ti = s_tl_items;
        ti.set(Vec::new());
        let mut tt = s_tl_tail;
        tt.set(None);
        let mut tf = s_tl_failed;
        tf.set(None);
        let mut sd = s_seeded;
        sd.set(true);
        let mut cd = s_code;
        cd.set(String::new());
        let mut nm = s_name;
        nm.set(String::new());
        let mut tm = s_terms;
        tm.set("30".to_owned());
        let mut cr = s_credit;
        cr.set("0".to_owned());
        let mut st = s_status;
        st.set("active".to_owned());
        let mut em = s_email;
        em.set(String::new());
        let mut cn = s_consent;
        cn.set("unknown".to_owned());
        let mut ed = s_edit;
        ed.set(None);
        let mut ev = s_edit_ver;
        ev.set(String::new());
    });
    let editing = s_edit.read().is_some();
    let heading_text = if editing {
        "Revise customer"
    } else {
        "Add customer"
    };
    let save_label = if editing {
        "Save customer changes"
    } else {
        "Save new customer"
    };
    let save_text = if editing {
        "Save changes"
    } else {
        "Save customer"
    };
    let picked_text = s_picked.read().clone();
    let denied = *s_denied.read();
    let history = *s_history.read();
    let hist_id_text = s_hist_id.read().clone();
    let tl_items = s_tl_items.read().clone();
    let tl_tail = s_tl_tail.read().clone();
    let tl_failed = s_tl_failed.read().clone();
    let tl_loading = s_tl_req.read().is_some();
    let hist_customer = ready_view.as_ref().and_then(|held| {
        hist_id_text.as_ref().and_then(|hid| {
            held.customers
                .iter()
                .find(|customer| &customer.id == hid)
                .cloned()
        })
    });
    let top_notice = notice.read().clone();
    let got_failed = s_failed.read().clone();
    let held = busy && got_failed.as_ref().is_some_and(held_retry);
    let code_text = s_code.read().clone();
    let name_text = s_name.read().clone();
    let terms_text = s_terms.read().clone();
    let credit_text = s_credit.read().clone();
    let status_text_value = s_status.read().clone();
    let email_text = s_email.read().clone();
    let consent_text = s_consent.read().clone();
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head("Sales customers", &holding_slug)}
            section { class: "sal-card", aria_label: "Sales customers",
                h2 { class: "sal-h2", "Sales customers" }
                p { class: "sal-hint", "A current Sales user who can sell (commerce.sales) can add or change a customer; your permission is checked again when it is recorded. Pick a customer to revise its code, name, payment terms, credit limit, status or notification details at its current version." }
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
                    p { class: "sal-muted", "Document currency: {held_view.currency}" }
                    if held_view.customers.is_empty() {
                        div { class: "sal-empty",
                            p { class: "sal-empty-title", "No customers yet" }
                            p { class: "sal-muted", "New records will appear here as soon as they arrive." }
                        }
                    }
                    div { class: "sal-rows",
                        for (customer, on_pick) in rows.clone() {
                            div { class: "sal-action-row",
                                p { class: "sal-hint", "{cu_row(&customer).title} — {cu_row(&customer).sub} — {cu_row(&customer).amount}" }
                                button {
                                    class: "sal-btn sal-btn-ghost",
                                    disabled: busy,
                                    aria_label: "Revise customer {customer.code}",
                                    onclick: move |_| on_pick.call(()),
                                    "Revise"
                                }
                            }
                        }
                    }
                }
            }
            if denied {
                {cu_denied_card()}
            }
            if history && hist_customer.is_some() {
                section { class: "sal-card", aria_label: "Customer history",
                    h2 { class: "sal-h2", "Customer history" }
                    if let Some(customer) = &hist_customer {
                        p { class: "sal-muted", "{customer.name} — {customer.code}" }
                    }
                    if tl_loading {
                        p { class: "sal-muted", role: "status", "Loading…" }
                    }
                    if tl_items.is_empty() && !tl_loading && tl_failed.is_none() {
                        div { class: "sal-empty",
                            p { class: "sal-empty-title", "No history yet" }
                            p { class: "sal-muted", "No source history visible in this scope." }
                        }
                    }
                    div { class: "sal-rows",
                        for item in tl_items.clone() {
                            p { class: "sal-hint", key: "{item.id}", "{cu_timeline_row(&item).title} — {cu_timeline_row(&item).sub}" }
                        }
                    }
                    if let Some(error) = &tl_failed {
                        { fail_block(error, retry_tl) }
                    }
                    if tl_tail.is_some() && !tl_loading {
                        div { class: "sal-action-row",
                            button {
                                class: "sal-btn sal-btn-ghost",
                                disabled: tl_loading,
                                aria_label: "Load more customer history",
                                onclick: move |_| more_tl.call(()),
                                "Load more history"
                            }
                        }
                    }
                }
            }
            if ready_view.is_some() && !denied && !history {
                section { class: "sal-card", aria_label: "Customer details",
                    h2 { class: "sal-h2", "{heading_text}" }
                    if let Some(text) = &picked_text {
                        p { class: "sal-notice", role: "status", "{text}" }
                    }
                    label { class: "sal-label",
                        "Customer code"
                        input {
                            class: "sal-input",
                            value: "{code_text}",
                            aria_label: "Customer code",
                            oninput: move |e| {
                                let mut s = s_code;
                                s.set(e.value());
                            },
                        }
                    }
                    label { class: "sal-label",
                        "Customer name"
                        input {
                            class: "sal-input",
                            value: "{name_text}",
                            aria_label: "Customer name",
                            oninput: move |e| {
                                let mut s = s_name;
                                s.set(e.value());
                            },
                        }
                    }
                    label { class: "sal-label",
                        "Payment terms (days)"
                        input {
                            class: "sal-input sal-res-qty",
                            value: "{terms_text}",
                            inputmode: "numeric",
                            aria_label: "Customer payment terms in days",
                            oninput: move |e| {
                                let mut s = s_terms;
                                s.set(e.value());
                            },
                        }
                    }
                    label { class: "sal-label",
                        "Credit limit"
                        input {
                            class: "sal-input sal-res-qty",
                            value: "{credit_text}",
                            inputmode: "decimal",
                            aria_label: "Customer credit limit",
                            oninput: move |e| {
                                let mut s = s_credit;
                                s.set(e.value());
                            },
                        }
                    }
                    label { class: "sal-label",
                        "Status"
                        select {
                            class: "sal-input",
                            value: "{status_text_value}",
                            aria_label: "Customer status",
                            onchange: move |e| {
                                let mut s = s_status;
                                s.set(e.value());
                            },
                            for status in CU_STATUSES {
                                option { key: "{status}", value: "{status}", "{cu_status_text(status)}" }
                            }
                        }
                    }
                    label { class: "sal-label",
                        "Notification email"
                        input {
                            class: "sal-input",
                            value: "{email_text}",
                            aria_label: "Customer notification email",
                            oninput: move |e| {
                                let mut s = s_email;
                                s.set(e.value());
                            },
                        }
                    }
                    label { class: "sal-label",
                        "Notification consent"
                        select {
                            class: "sal-input",
                            value: "{consent_text}",
                            aria_label: "Customer notification consent",
                            onchange: move |e| {
                                let mut s = s_consent;
                                s.set(e.value());
                            },
                            for consent in CU_CONSENTS {
                                option { key: "{consent}", value: "{consent}", "{cu_consent_text(consent)}" }
                            }
                        }
                    }
                    div { class: "sal-action-row",
                        button {
                            class: "sal-btn",
                            disabled: busy,
                            aria_label: "{save_label}",
                            onclick: move |_| on_save.call(()),
                            "{save_text}"
                        }
                        button {
                            class: "sal-btn sal-btn-ghost",
                            disabled: busy,
                            aria_label: "New customer",
                            onclick: move |_| on_new.call(()),
                            "New customer"
                        }
                    }
                    if busy && got_failed.is_none() {
                        p { class: "sal-muted", role: "status", "Working…" }
                    }
                    if held {
                        p { class: "sal-hint", "{HELD_TEXT}" }
                    }
                    if let Some(error) = &got_failed {
                        { fail_block(error, retry_save) }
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

pub fn fu_list_can_create(view: &FuView) -> bool {
    view.can_create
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
    let input = match fu_change_input(
        action,
        &owner_sig.read(),
        &due_sig.read(),
        &reason_sig.read(),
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
    let scope = scope_key(&holding_slug, &port);
    rsx! {
        FollowupListBodyView { key: "{scope}", port: SalPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn FollowupListBodyView(port: SalPort, holding_slug: String) -> Element {
    followup_list_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn followup_list_body(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let workspace = use_resource(move || {
        let p = first.clone();
        async move { p.followup_workspace(None).await }
    });
    let retry = Callback::new(move |_: ()| {
        let mut w = workspace;
        w.restart();
    });
    let lc_notice = use_signal(|| None::<String>);
    let lc_open = use_signal(|| false);
    let lc_pick = use_signal(String::new);
    let lc_pick_failed = use_signal(|| None::<String>);
    let lc_linked = use_signal(|| None::<String>);
    let lc_owner = use_signal(String::new);
    let lc_due = use_signal(|| now_ms().and_then(today_text).unwrap_or_default());
    let lc_next = use_signal(String::new);
    let lc_attempt = use_signal(|| None::<FuCreateAttempt>);
    let lc_failed = use_signal(|| None::<SalesError>);
    let fifth = port.clone();
    let sources = use_resource(move || {
        let p = fifth.clone();
        async move {
            if !lc_open.read().clone() {
                return None;
            }
            Some((p.list_quotes(None).await, p.list_orders(None).await))
        }
    });
    let sixth = port.clone();
    let linked_ws = use_resource(move || {
        let p = sixth.clone();
        async move {
            match lc_linked.read().clone() {
                Some(oid) => {
                    Some((oid.clone(), p.followup_workspace(Some(oid.as_str())).await))
                }
                None => None,
            }
        }
    });
    let seventh = port.clone();
    let create_run = use_resource(move || {
        let p = seventh.clone();
        async move {
            let a = lc_attempt.read().clone();
            match a {
                Some(a) => Some((a.key.clone(), p.create_followup(&a.input, &a.key).await)),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = lc_attempt.read().clone() else {
            return;
        };
        let outcome = (*create_run.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = lc_attempt;
                a.set(None);
                let mut f = lc_failed;
                f.set(None);
                let mut m = lc_notice;
                m.set(Some(fu_done_text(&receipt)));
                let mut ow = lc_owner;
                ow.set(String::new());
                let mut nx = lc_next;
                nx.set(String::new());
                let mut w = workspace;
                w.restart();
                let mut l = linked_ws;
                l.restart();
            }
            Err(error) => {
                if !held_retry(&error) {
                    let mut a = lc_attempt;
                    a.set(None);
                }
                let mut f = lc_failed;
                f.set(Some(error));
            }
        }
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
    let list_can_create = ready_view.as_ref().is_some_and(fu_list_can_create);
    let lc_open_on = lc_open.read().clone();
    let got_sources = sources.read();
    let sources_waiting = lc_open_on && got_sources.is_none();
    let src_error: Option<SalesError> = match &*got_sources {
        Some(Some((Err(error), _))) => Some(error.clone()),
        Some(Some((_, Err(error)))) => Some(error.clone()),
        _ => None,
    };
    let source_options: Vec<TdSourceOption> = match &*got_sources {
        Some(Some((Ok(quotes), Ok(orders)))) => td_source_options(quotes, orders),
        _ => Vec::new(),
    };
    let got_linked = linked_ws.read();
    let lc_linked_on = lc_linked.read().clone();
    let lc_ws_current = matches!(&*got_linked, Some(Some((came, _))) if lc_linked_on.as_deref() == Some(came.as_str()));
    let ready_linked: Option<FuView> = match &*got_linked {
        Some(Some((came, Ok(held)))) if lc_linked_on.as_deref() == Some(came.as_str()) => {
            Some(held.clone())
        }
        _ => None,
    };
    let lc_ws_error = match &*got_linked {
        Some(Some((came, Err(error)))) if lc_linked_on.as_deref() == Some(came.as_str()) => {
            Some(error.clone())
        }
        _ => None,
    };
    let lc_ws_waiting = lc_linked_on.is_some() && !lc_ws_current;
    let lc_can_create_now = ready_linked.as_ref().is_some_and(fu_can_create);
    let lc_recipients_text = ready_linked.as_ref().map_or_else(String::new, |held| {
        held.recipients
            .iter()
            .map(|person| format!("{} ({})", person.name, person.id))
            .collect::<Vec<String>>()
            .join(", ")
    });
    let lc_order_id = ready_linked
        .as_ref()
        .and_then(|held| held.order.as_ref().map(|source| source.id.clone()))
        .unwrap_or_default();
    let lc_busy = lc_attempt.read().is_some();
    let lc_cr_failed = lc_failed.read().clone();
    let lc_cr_held = lc_busy && lc_cr_failed.as_ref().is_some_and(held_retry);
    let lc_top_notice = lc_notice.read().clone();
    let lc_pick_text = lc_pick.read().clone();
    let lc_pick_error = lc_pick_failed.read().clone();
    let lc_owner_text = lc_owner.read().clone();
    let lc_due_text = lc_due.read().clone();
    let lc_next_text = lc_next.read().clone();
    let open_create = Callback::new(move |_: ()| {
        let mut o = lc_open;
        o.set(true);
        let mut s = sources;
        s.restart();
    });
    let retry_sources = Callback::new(move |_: ()| {
        let mut s = sources;
        s.restart();
    });
    let retry_linked = Callback::new(move |_: ()| {
        let mut w = linked_ws;
        w.restart();
    });
    let retry_create = Callback::new(move |_: ()| {
        let mut f = lc_failed;
        f.set(None);
        if lc_attempt.read().is_some() {
            let mut r = create_run;
            r.restart();
        } else {
            let mut w = linked_ws;
            w.restart();
        }
    });
    let pick_continue = Callback::new(move |_: ()| {
        let picked = lc_pick.read().clone();
        if !fu_id_text(&picked) {
            let mut f = lc_pick_failed;
            f.set(Some("Choose a quotation or order.".to_owned()));
            return;
        }
        let mut f = lc_pick_failed;
        f.set(None);
        let mut l = lc_linked;
        l.set(Some(picked.trim().to_owned()));
        let mut w = linked_ws;
        w.restart();
    });
    let pick_other = Callback::new(move |_: ()| {
        let mut l = lc_linked;
        l.set(None);
        let mut s = lc_pick;
        s.set(String::new());
        let mut f = lc_pick_failed;
        f.set(None);
        let mut a = lc_attempt;
        a.set(None);
        let mut e = lc_failed;
        e.set(None);
    });
    let on_create = Callback::new(move |_: ()| {
        begin_fu_create(
            &lc_order_id,
            lc_owner,
            lc_due,
            lc_next,
            lc_attempt,
            lc_failed,
            lc_notice,
        );
    });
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
                    if list_can_create && !lc_open_on {
                        p { class: "sal-hint", "You can create a follow-up from a quotation or order." }
                        div { class: "sal-action-row",
                            button {
                                class: "sal-btn sal-btn-ghost",
                                aria_label: "New follow-up",
                                onclick: move |_| open_create.call(()),
                                "New follow-up"
                            }
                        }
                    }
                }
            }
            if ready_view.is_some() && list_can_create && lc_open_on {
                section { class: "sal-card", aria_label: "New follow-up",
                    h2 { class: "sal-h2", "New follow-up" }
                    if let Some(text) = &lc_top_notice {
                        p { class: "sal-notice", role: "status", "{text}" }
                    }
                    if lc_linked_on.is_none() {
                        if sources_waiting {
                            p { class: "sal-muted", "Loading…" }
                        }
                        if let Some(error) = &src_error {
                            { fail_block(error, retry_sources) }
                        }
                        if src_error.is_none() && !sources_waiting {
                            if source_options.is_empty() {
                                p { class: "sal-muted", "No quotations or orders are available to link a follow-up." }
                            } else {
                                label { class: "sal-label",
                                    "Customer quotation or order"
                                    select {
                                        class: "sal-input",
                                        value: "{lc_pick_text}",
                                        aria_label: "Customer quotation or order",
                                        onchange: move |e| {
                                            let mut s = lc_pick;
                                            s.set(e.value());
                                        },
                                        option { value: "", "Choose source" }
                                        for held in source_options.iter() {
                                            option { key: "{held.id}", value: "{held.id}", "{held.label}" }
                                        }
                                    }
                                }
                                div { class: "sal-action-row",
                                    button {
                                        class: "sal-btn",
                                        aria_label: "Continue to follow-up",
                                        onclick: move |_| pick_continue.call(()),
                                        "Continue"
                                    }
                                }
                            }
                            if let Some(message) = &lc_pick_error {
                                p { class: "sal-error", role: "alert", "{message}" }
                            }
                        }
                    }
                    if lc_linked_on.is_some() {
                        if lc_ws_waiting {
                            p { class: "sal-muted", "Loading…" }
                        }
                        if let Some(error) = &lc_ws_error {
                            { fail_block(error, retry_linked) }
                        }
                        if let Some(_) = &ready_linked {
                            if lc_can_create_now {
                                p { class: "sal-hint", "Your permission is checked again when it is recorded." }
                                if !lc_recipients_text.is_empty() {
                                    p { class: "sal-muted", "Eligible owners: {lc_recipients_text}" }
                                }
                                label { class: "sal-label",
                                    "Owner"
                                    input {
                                        class: "sal-input",
                                        value: "{lc_owner_text}",
                                        aria_label: "New follow-up owner",
                                        oninput: move |e| {
                                            let mut s = lc_owner;
                                            s.set(e.value());
                                        },
                                    }
                                }
                                label { class: "sal-label",
                                    "Due date"
                                    input {
                                        class: "sal-input sal-res-qty",
                                        value: "{lc_due_text}",
                                        aria_label: "New follow-up due date",
                                        oninput: move |e| {
                                            let mut s = lc_due;
                                            s.set(e.value());
                                        },
                                    }
                                }
                                label { class: "sal-label",
                                    "Next action"
                                    input {
                                        class: "sal-input",
                                        value: "{lc_next_text}",
                                        aria_label: "New follow-up next action",
                                        oninput: move |e| {
                                            let mut s = lc_next;
                                            s.set(e.value());
                                        },
                                    }
                                }
                                div { class: "sal-action-row",
                                    button {
                                        class: "sal-btn",
                                        disabled: lc_busy,
                                        aria_label: "Create follow-up",
                                        onclick: move |_| on_create.call(()),
                                        "Create follow-up"
                                    }
                                }
                                if lc_busy && lc_cr_failed.is_none() {
                                    p { class: "sal-muted", role: "status", "Working…" }
                                }
                                if lc_cr_held {
                                    p { class: "sal-hint", "{HELD_TEXT}" }
                                }
                                if let Some(error) = &lc_cr_failed {
                                    { fail_block(error, retry_create) }
                                }
                            } else {
                                p { class: "sal-hint", role: "status", "A follow-up cannot be assigned from this quotation or order." }
                            }
                        }
                        if !lc_ws_waiting {
                            div { class: "sal-action-row",
                                button {
                                    class: "sal-btn sal-btn-ghost",
                                    aria_label: "Choose a different source",
                                    onclick: move |_| pick_other.call(()),
                                    "Choose a different source"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn FollowupRecord(port: Arc<dyn SalesPort>, holding_slug: String, id: String) -> Element {
    let scope = format!("{}\u{1f}{id}", scope_key(&holding_slug, &port));
    rsx! {
        FollowupRecordBodyView { key: "{scope}", port: SalPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn FollowupRecordBodyView(port: SalPort, holding_slug: String, id: String) -> Element {
    followup_record_body(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn followup_record_body(port: Arc<dyn SalesPort>, holding_slug: String, id: String) -> Element {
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
                Some(oid) => {
                    Some((oid.clone(), p.followup_workspace(Some(oid.as_str())).await))
                }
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
        Some(Ok(Some(held))) if held.item.id == id => Some(held.clone()),
        _ => None,
    };
    let detail_missing = matches!(&*got, Some(Ok(None)));
    let waiting = got.is_none()
        || (ready_detail.is_none() && matches!(&*got, Some(Ok(Some(_)))));
    let detail_error = match &*got {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let got_ws = wsrun.read();
    let order_on = order_sig.read().clone();
    let ws_current =
        matches!(&*got_ws, Some(Some((came, _))) if order_on.as_deref() == Some(came.as_str()));
    let ready_ws: Option<FuView> = match &*got_ws {
        Some(Some((came, Ok(held)))) if order_on.as_deref() == Some(came.as_str()) => {
            Some(held.clone())
        }
        _ => None,
    };
    let ws_error = match &*got_ws {
        Some(Some((came, Err(error)))) if order_on.as_deref() == Some(came.as_str()) => {
            Some(error.clone())
        }
        _ => None,
    };
    let ws_waiting = !ws_current;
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

pub fn nt_channel_text(channel: &str) -> &'static str {
    match channel {
        "phone" => "Phone",
        "email" => "Email",
        "meeting" => "Meeting",
        "other" => "Other",
        _ => "Other",
    }
}

pub fn nt_status_text(status: &str) -> String {
    match status {
        "active" => "Active".to_owned(),
        "archived" => "Archived".to_owned(),
        other => other.to_owned(),
    }
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn nt_occurred_text(ms: i64) -> String {
    if ms < 0 {
        return String::new();
    }
    let days = ms.div_euclid(86_400_000);
    let rest = ms.rem_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}",
        rest / 3_600_000,
        (rest % 3_600_000) / 60_000
    )
}

pub fn nt_local_text(ms: i64) -> Option<String> {
    if ms < 0 {
        return None;
    }
    let days = ms.div_euclid(86_400_000);
    let rest = ms.rem_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    if !(1970..=9999).contains(&year) {
        return None;
    }
    Some(format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}",
        rest / 3_600_000,
        (rest % 3_600_000) / 60_000
    ))
}

pub fn nt_parse_local_ms(text: &str) -> Option<i64> {
    let held = text.trim();
    let bytes = held.as_bytes();
    if !(16..=19).contains(&bytes.len())
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
    {
        return None;
    }
    if bytes.len() == 19 && bytes[16] != b':' {
        return None;
    }
    if !bytes
        .iter()
        .enumerate()
        .all(|(index, byte)| matches!(index, 4 | 7 | 10 | 13 | 16) || byte.is_ascii_digit())
    {
        return None;
    }
    if !valid_date(&held[0..10]) {
        return None;
    }
    let year: i64 = held[0..4].parse().ok()?;
    let month: i64 = held[5..7].parse().ok()?;
    let day: i64 = held[8..10].parse().ok()?;
    let hour: i64 = held[11..13].parse().ok()?;
    let minute: i64 = held[14..16].parse().ok()?;
    let second: i64 = if bytes.len() == 19 {
        held[17..19].parse().ok()?
    } else {
        0
    };
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let days = days_from_civil(year, month, day);
    days.checked_mul(86_400_000)?
        .checked_add(hour * 3_600_000 + minute * 60_000 + second * 1000)
}

fn nt_text_ok(value: &str) -> Option<String> {
    let held = value.trim();
    if (3..=4000).contains(&held.chars().count()) && !held.chars().any(char::is_control) {
        Some(held.to_owned())
    } else {
        None
    }
}

pub fn nt_create_input(
    order_id: &str,
    expected_version: i64,
    channel: &str,
    occurred: &str,
    body: &str,
    now_ms: i64,
) -> Result<NtCreate, String> {
    if !fu_id_text(order_id) {
        return Err("A linked quotation or order is required.".to_owned());
    }
    if !(1..=MAX_SAFE_VERSION).contains(&expected_version) {
        return Err("Refresh the document before recording a note.".to_owned());
    }
    let channel = channel.trim();
    if !NT_CHANNELS.contains(&channel) {
        return Err("Choose an available contact channel.".to_owned());
    }
    let Some(occurred_at) = nt_parse_local_ms(occurred) else {
        return Err("Use a contact time that already happened.".to_owned());
    };
    if occurred_at < 0 || occurred_at > now_ms.saturating_add(60_000) {
        return Err("Record a contact that already happened.".to_owned());
    }
    let Some(body) = nt_text_ok(body) else {
        return Err("Record a contact summary between 3 and 4000 characters.".to_owned());
    };
    Ok(NtCreate {
        order_id: order_id.trim().to_owned(),
        expected_version,
        channel: channel.to_owned(),
        occurred_at,
        body,
    })
}

pub fn nt_change_input(
    id: &str,
    expected_version: i64,
    action: NtAct,
    body: &str,
    reason: &str,
) -> Result<NtChange, String> {
    if !fu_id_text(id) {
        return Err("Choose an available contact note.".to_owned());
    }
    if !(1..=MAX_SAFE_VERSION).contains(&expected_version) {
        return Err("Refresh the contact note before changing it.".to_owned());
    }
    let Some(body) = nt_text_ok(body) else {
        return Err("Record a summary and reason between 3 and 4000 characters.".to_owned());
    };
    let Some(reason) = nt_text_ok(reason) else {
        return Err("Record a summary and reason between 3 and 4000 characters.".to_owned());
    };
    Ok(NtChange {
        id: id.trim().to_owned(),
        expected_version,
        action,
        body,
        reason,
    })
}

pub fn nt_can_create(view: &NotesView) -> bool {
    view.can_create
}

pub fn nt_can_change(note: &NtNote) -> bool {
    note.can_change && note.status == "active"
}

pub fn nt_note_row(note: &NtNote) -> Row {
    Row {
        id: note.id.clone(),
        title: nt_channel_text(&note.channel).to_owned(),
        sub: join_bits(&[
            &nt_status_text(&note.status),
            &nt_occurred_text(note.occurred_at),
        ]),
        amount: format!("Version {}", note.version),
    }
}

pub fn nt_history_of<'a>(view: &'a NotesView, note_id: &str) -> Vec<&'a NtHistory> {
    view.history
        .iter()
        .filter(|event| event.note_id == note_id)
        .collect()
}

pub fn nt_event_text(event: &NtHistory) -> String {
    format!(
        "v{} {} by {} — {}",
        event.version, event.action, event.actor_id, event.reason
    )
}

pub fn nt_create_key(order_id: &str, version: i64, nonce: &str) -> String {
    bounded_key("sales-note-", order_id, format!("v{}-{}", version, nonce))
}

pub fn nt_change_key(id: &str, action: NtAct, version: i64, nonce: &str) -> String {
    bounded_key(
        "sales-note-",
        id,
        format!("{}-v{}-{}", action.as_str(), version, nonce),
    )
}

fn nt_done_text(receipt: &NtReceipt) -> String {
    format!(
        "Done — contact note is now {} (version {}).",
        receipt.status, receipt.version
    )
}

pub const NT_RECORD_DENIED: &str = "This record is unavailable in your current work scope.";

pub fn nt_record_ok(order_id: &str) -> bool {
    !order_id.is_empty()
        && order_id.trim() == order_id
        && order_id.chars().count() <= 200
        && !order_id.chars().any(|ch| {
            ch.is_control()
                || ch.is_whitespace()
                || matches!(ch, '/' | '\\' | '%' | '?' | '#')
        })
}

pub enum NtRecord<'a> {
    Ready(&'a NotesView),
    Denied,
}

pub fn nt_record<'a>(view: Option<&'a NotesView>, order_id: &str) -> NtRecord<'a> {
    if !nt_record_ok(order_id) {
        return NtRecord::Denied;
    }
    match view {
        Some(held) if held.order.id == order_id => NtRecord::Ready(held),
        _ => NtRecord::Denied,
    }
}

fn nt_denied_card() -> Element {
    rsx! {
        section { class: "sal-card", aria_label: "Document notes unavailable",
            h2 { class: "sal-h2", "Document notes unavailable" }
            p { class: "sal-muted", role: "alert", "{NT_RECORD_DENIED}" }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct NtCreateAttempt {
    input: NtCreate,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct NtChangeAttempt {
    input: NtChange,
    key: String,
}

fn begin_nt_create(
    order_id: &str,
    order_version: i64,
    channel_sig: Signal<String>,
    occurred_sig: Signal<String>,
    body_sig: Signal<String>,
    attempt_sig: Signal<Option<NtCreateAttempt>>,
    failed_sig: Signal<Option<SalesError>>,
    notice_sig: Signal<Option<String>>,
) {
    if attempt_sig.read().is_some() {
        return;
    }
    let input = match nt_create_input(
        order_id,
        order_version,
        &channel_sig.read(),
        &occurred_sig.read(),
        &body_sig.read(),
        now_ms().unwrap_or_default(),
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
    a.set(Some(NtCreateAttempt {
        key: nt_create_key(order_id, order_version, &nonce),
        input,
    }));
    let mut f = failed_sig;
    f.set(None);
    let mut m = notice_sig;
    m.set(None);
}

fn begin_nt_change(
    selected: &Option<NtNote>,
    action_sig: Signal<String>,
    body_sig: Signal<String>,
    reason_sig: Signal<String>,
    attempt_sig: Signal<Option<NtChangeAttempt>>,
    failed_sig: Signal<Option<SalesError>>,
    notice_sig: Signal<Option<String>>,
) {
    if attempt_sig.read().is_some() {
        return;
    }
    let Some(note) = selected else {
        let mut f = failed_sig;
        f.set(Some(SalesError::Invalid(
            "Choose a contact note to correct or archive.".to_owned(),
        )));
        return;
    };
    let action = if action_sig.read().trim() == "archive" {
        NtAct::Archive
    } else {
        NtAct::Correct
    };
    let input = match nt_change_input(
        &note.id,
        note.version,
        action,
        &body_sig.read(),
        &reason_sig.read(),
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
    a.set(Some(NtChangeAttempt {
        key: nt_change_key(&note.id, action, note.version, &nonce),
        input,
    }));
    let mut f = failed_sig;
    f.set(None);
    let mut m = notice_sig;
    m.set(None);
}

#[allow(non_snake_case)]
pub fn DocumentNotes(port: Arc<dyn SalesPort>, holding_slug: String, order_id: String) -> Element {
    if !nt_record_ok(&order_id) {
        return rsx! {
            div { class: "sal-root",
                style { "{CSS}" }
                {head("Document notes", &holding_slug)}
                {nt_denied_card()}
            }
        };
    }
    let scope = format!("{}\u{1f}{order_id}", scope_key(&holding_slug, &port));
    rsx! {
        DocumentNotesBodyView { key: "{scope}", port: SalPort(port), holding_slug: holding_slug, order_id: order_id }
    }
}

#[component]
fn DocumentNotesBodyView(port: SalPort, holding_slug: String, order_id: String) -> Element {
    document_notes_body(port.0, holding_slug, order_id)
}

#[allow(non_snake_case)]
fn document_notes_body(port: Arc<dyn SalesPort>, holding_slug: String, order_id: String) -> Element {
    let notice = use_signal(|| None::<String>);
    let first = port.clone();
    let rid = order_id.clone();
    let viewrun = use_resource(move || {
        let p = first.clone();
        let held = rid.clone();
        async move {
            let tag = held.clone();
            let result = p.order_notes(&held).await;
            (tag, result)
        }
    });
    let c_channel = use_signal(|| "phone".to_owned());
    let c_occurred = use_signal(|| now_ms().and_then(nt_local_text).unwrap_or_default());
    let c_body = use_signal(String::new);
    let c_attempt = use_signal(|| None::<NtCreateAttempt>);
    let c_failed = use_signal(|| None::<SalesError>);
    let second = port.clone();
    let createrun = use_resource(move || {
        let p = second.clone();
        async move {
            let a = c_attempt.read().clone();
            match a {
                Some(a) => Some((a.key.clone(), p.create_note(&a.input, &a.key).await)),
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
                m.set(Some(nt_done_text(&receipt)));
                let mut b = c_body;
                b.set(String::new());
                let mut v = viewrun;
                v.restart();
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
    let sel_note = use_signal(|| None::<String>);
    let ch_action = use_signal(|| "correct".to_owned());
    let ch_body = use_signal(String::new);
    let ch_reason = use_signal(String::new);
    let ch_attempt = use_signal(|| None::<NtChangeAttempt>);
    let ch_failed = use_signal(|| None::<SalesError>);
    let third = port.clone();
    let changerun = use_resource(move || {
        let p = third.clone();
        async move {
            let a = ch_attempt.read().clone();
            match a {
                Some(a) => Some((a.key.clone(), p.change_note(&a.input, &a.key).await)),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = ch_attempt.read().clone() else {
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
                let mut a = ch_attempt;
                a.set(None);
                let mut f = ch_failed;
                f.set(None);
                let mut m = notice;
                m.set(Some(nt_done_text(&receipt)));
                let mut s = sel_note;
                s.set(None);
                let mut r = ch_reason;
                r.set(String::new());
                let mut v = viewrun;
                v.restart();
            }
            Err(error) => {
                if !held_retry(&error) {
                    let mut a = ch_attempt;
                    a.set(None);
                }
                let mut f = ch_failed;
                f.set(Some(error));
            }
        }
    });
    let busy_cr = c_attempt.read().is_some();
    let busy_ch = ch_attempt.read().is_some();
    let retry_view = Callback::new(move |_: ()| {
        let mut v = viewrun;
        v.restart();
    });
    let retry_create = Callback::new(move |_: ()| {
        let mut f = c_failed;
        f.set(None);
        if c_attempt.read().is_some() {
            let mut r = createrun;
            r.restart();
        } else {
            let mut v = viewrun;
            v.restart();
        }
    });
    let retry_change = Callback::new(move |_: ()| {
        let mut f = ch_failed;
        f.set(None);
        if ch_attempt.read().is_some() {
            let mut r = changerun;
            r.restart();
        } else {
            let mut v = viewrun;
            v.restart();
        }
    });
    let got = viewrun.read();
    let (raw_view, waiting, view_error) = match current_view((*got).as_ref(), &order_id) {
        View::Ready(held) => (Some(held.clone()), false, None),
        View::Fail(error) => (None, false, Some(error.clone())),
        View::Wait => (None, true, None),
    };
    let (ready_view, record_denied) = match nt_record(raw_view.as_ref(), &order_id) {
        NtRecord::Ready(held) => (Some(held.clone()), false),
        NtRecord::Denied => (None, raw_view.is_some()),
    };
    let order_version = ready_view.as_ref().map_or(0, |held| held.order.version);
    let order_id = order_id.clone();
    let on_create = Callback::new(move |_: ()| {
        begin_nt_create(
            &order_id,
            order_version,
            c_channel,
            c_occurred,
            c_body,
            c_attempt,
            c_failed,
            notice,
        );
    });
    let selected_note: Option<NtNote> = ready_view.as_ref().and_then(|held| {
        let picked = sel_note.read().clone()?;
        held.notes.iter().find(|note| note.id == picked).cloned()
    });
    let picked_note = selected_note.clone();
    let on_change = Callback::new(move |_: ()| {
        begin_nt_change(
            &picked_note,
            ch_action,
            ch_body,
            ch_reason,
            ch_attempt,
            ch_failed,
            notice,
        );
    });
    let select_note = Callback::new(move |note: NtNote| {
        let mut s = sel_note;
        s.set(Some(note.id.clone()));
        let mut b = ch_body;
        b.set(note.body.clone());
        let mut a = ch_action;
        a.set("correct".to_owned());
        let mut r = ch_reason;
        r.set(String::new());
        let mut f = ch_failed;
        f.set(None);
    });
    let top_notice = notice.read().clone();
    let cr_failed = c_failed.read().clone();
    let cr_held = busy_cr && cr_failed.as_ref().is_some_and(held_retry);
    let ch_failed_now = ch_failed.read().clone();
    let ch_held = busy_ch && ch_failed_now.as_ref().is_some_and(held_retry);
    let channel_text = c_channel.read().clone();
    let occurred_text = c_occurred.read().clone();
    let body_text = c_body.read().clone();
    let action_text_now = ch_action.read().clone();
    let ch_body_text = ch_body.read().clone();
    let ch_reason_text = ch_reason.read().clone();
    let can_create = ready_view.as_ref().is_some_and(nt_can_create);
    let selected_row = selected_note.as_ref().map(nt_note_row);
    let note_cards: Vec<(NtNote, Vec<NtHistory>)> = ready_view
        .as_ref()
        .map(|held| {
            held.notes
                .iter()
                .map(|note| {
                    (
                        note.clone(),
                        nt_history_of(held, &note.id).into_iter().cloned().collect(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head("Document notes", &holding_slug)}
            section { class: "sal-card", aria_label: "Document notes",
                h2 { class: "sal-h2", "Customer contact notes" }
                if let Some(text) = &top_notice {
                    p { class: "sal-notice", role: "status", "{text}" }
                }
                if waiting {
                    p { class: "sal-muted", "Loading…" }
                }
                if let Some(error) = &view_error {
                    { fail_block(error, retry_view) }
                }
                if record_denied {
                    {nt_denied_card()}
                }
                if let Some(held) = &ready_view {
                    p { class: "sal-row-title", "{held.order.party_name} · {held.order.number}" }
                    p { class: "sal-hint", "Internal contact evidence for this document. These notes are not shared with the customer or printed on their documents." }
                    if held.notes.is_empty() {
                        div { class: "sal-empty",
                            p { class: "sal-muted", "No contact notes for this customer or order." }
                        }
                    }
                    div { class: "sal-rows",
                        for (note, events) in note_cards.iter() {
                            div {
                                key: "{note.id}",
                                class: "sal-line",
                                span {
                                    span { class: "sal-row-title", "{nt_channel_text(&note.channel)} · {nt_status_text(&note.status)} · {nt_occurred_text(note.occurred_at)}" }
                                    span { class: "sal-row-sub sal-note-body", "{note.body}" }
                                    for event in events.iter() {
                                        span {
                                            key: "{event.id}",
                                            class: "sal-row-sub",
                                            " {nt_event_text(event)} · {event.body}"
                                        }
                                    }
                                }
                                span { class: "sal-row-amount", "Version {note.version}" }
                            }
                            if nt_can_change(note) {
                                div { class: "sal-action-row",
                                    button {
                                        key: "pick-{note.id}",
                                        class: "sal-btn sal-btn-ghost",
                                        disabled: busy_ch,
                                        aria_label: "Correct or archive note {note.id}",
                                        onclick: {
                                            let picked = note.clone();
                                            move |_| select_note.call(picked.clone())
                                        },
                                        "Correct or archive"
                                    }
                                }
                            }
                        }
                    }
                    if !can_create {
                        p { class: "sal-hint", "Your role can view these notes but cannot record new contact notes." }
                    }
                }
            }
            if can_create {
                section { class: "sal-card", aria_label: "Record contact",
                    h2 { class: "sal-h2", "Record contact" }
                    p { class: "sal-hint", "Your permission is checked again when it is recorded." }
                    label { class: "sal-label",
                        "Channel"
                        select {
                            class: "sal-input",
                            value: "{channel_text}",
                            aria_label: "Contact channel",
                            onchange: move |e| {
                                let mut s = c_channel;
                                s.set(e.value());
                            },
                            for channel in NT_CHANNELS {
                                option { key: "{channel}", value: "{channel}", "{nt_channel_text(channel)}" }
                            }
                        }
                    }
                    label { class: "sal-label",
                        "Contact time"
                        input {
                            class: "sal-input",
                            r#type: "datetime-local",
                            step: "1",
                            value: "{occurred_text}",
                            aria_label: "Contact time",
                            oninput: move |e| {
                                let mut s = c_occurred;
                                s.set(e.value());
                            },
                        }
                    }
                    label { class: "sal-label",
                        "Contact summary"
                        textarea {
                            class: "sal-input",
                            rows: "3",
                            value: "{body_text}",
                            aria_label: "Contact summary",
                            oninput: move |e| {
                                let mut s = c_body;
                                s.set(e.value());
                            },
                        }
                    }
                    div { class: "sal-action-row",
                        button {
                            class: "sal-btn",
                            disabled: busy_cr,
                            aria_label: "Save internal note",
                            onclick: move |_| on_create.call(()),
                            "Save internal note"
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
                }
            }
            if let Some(row) = &selected_row {
                section { class: "sal-card", aria_label: "Correct or archive note",
                    h2 { class: "sal-h2", "Correct or archive" }
                    p { class: "sal-muted", "{row.title} · {row.sub} · {row.amount}" }
                    p { class: "sal-hint", "Your permission is checked again when it is recorded." }
                    label { class: "sal-label",
                        "Action"
                        select {
                            class: "sal-input",
                            value: "{action_text_now}",
                            aria_label: "Note action",
                            onchange: move |e| {
                                let mut s = ch_action;
                                s.set(e.value());
                            },
                            option { value: "correct", "Correct note" }
                            option { value: "archive", "Archive note" }
                        }
                    }
                    label { class: "sal-label",
                        "Corrected summary"
                        textarea {
                            class: "sal-input",
                            rows: "3",
                            value: "{ch_body_text}",
                            aria_label: "Corrected summary",
                            oninput: move |e| {
                                let mut s = ch_body;
                                s.set(e.value());
                            },
                        }
                    }
                    label { class: "sal-label",
                        "Reason"
                        textarea {
                            class: "sal-input",
                            rows: "2",
                            value: "{ch_reason_text}",
                            aria_label: "Change reason",
                            oninput: move |e| {
                                let mut s = ch_reason;
                                s.set(e.value());
                            },
                        }
                    }
                    div { class: "sal-action-row",
                        button {
                            class: "sal-btn",
                            disabled: busy_ch,
                            aria_label: "Save note change",
                            onclick: move |_| on_change.call(()),
                            "Save with history"
                        }
                    }
                    if busy_ch && ch_failed_now.is_none() {
                        p { class: "sal-muted", role: "status", "Working…" }
                    }
                    if ch_held {
                        p { class: "sal-hint", "{HELD_TEXT}" }
                    }
                    if let Some(error) = &ch_failed_now {
                        { fail_block(error, retry_change) }
                    }
                }
            }
        }
    }
}

pub fn rep_count_text(value: i64) -> String {
    if value < 0 {
        format!("-{}", grouped(value.unsigned_abs()))
    } else {
        grouped(value as u64)
    }
}

pub fn rep_value_text(metric: &RepMetric) -> String {
    match metric.value {
        RepValue::None => "—".to_owned(),
        RepValue::Int(value) => {
            if metric.unit == "minor THB" {
                money(value, "THB")
            } else {
                rep_count_text(value)
            }
        }
        RepValue::Float(value) => format!("{:.1}%", value * 100.0),
    }
}

pub fn rep_row(metric: &RepMetric) -> Row {
    Row {
        id: metric.id.clone(),
        title: metric.label.clone(),
        sub: join_bits(&[
            &metric.formula,
            &format!("{} records", metric.drilldown.len()),
        ]),
        amount: rep_value_text(metric),
    }
}

pub fn rep_rows(view: &RepView) -> Vec<Row> {
    view.metrics.iter().map(rep_row).collect()
}

pub fn rep_break_row(item: &RepBreak) -> Row {
    Row {
        id: item.name.clone(),
        title: item.name.clone(),
        sub: format!("{} leads", item.lead_ids.len()),
        amount: rep_count_text(item.count),
    }
}

pub fn rep_outcome_row(outcome: &RepOutcome) -> Row {
    let source = if outcome.available {
        join_bits(&[&outcome.source, &outcome.source_id, &outcome.state])
    } else {
        join_bits(&[&outcome.source, &outcome.state])
    };
    Row {
        id: outcome.lead_id.clone(),
        title: outcome.lead_id.clone(),
        sub: source,
        amount: if outcome.available {
            "Available".to_owned()
        } else {
            "Restricted".to_owned()
        },
    }
}

pub fn rep_access_text(access: &RepAccess) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if access.crm {
        parts.push("CRM");
    }
    if access.marketing {
        parts.push("Marketing");
    }
    if access.hotel {
        parts.push("Hotel");
    }
    if access.sales_revenue {
        parts.push("Sales revenue");
    }
    if access.hotel_revenue {
        parts.push("Hotel revenue");
    }
    if access.costs {
        parts.push("Costs");
    }
    if parts.is_empty() {
        "No report sources are available in this workspace.".to_owned()
    } else {
        format!("Available sources: {}", parts.join(" · "))
    }
}

pub fn rep_access_notices(access: &RepAccess) -> Vec<&'static str> {
    let mut out = Vec::new();
    if !access.hotel {
        out.push("Hotel source history is unavailable under current access.");
    }
    if !access.marketing {
        out.push("Marketing campaign history is unavailable under current access.");
    }
    out
}

pub fn rep_gated(filters: RepFilters, access: Option<&RepAccess>) -> RepFilters {
    let mut filters = filters;
    if let Some(access) = access {
        if !access.hotel {
            filters.property_id = None;
        }
        if !access.marketing {
            filters.campaign_id = None;
        }
        if !access.crm {
            filters.owner_id = None;
        }
    }
    filters
}

pub fn rep_definition<'a>(view: &'a RepView, id: &str) -> Option<&'a RepDef> {
    view.definitions.iter().find(|def| def.id == id)
}

pub fn rep_def_text(view: &RepView, def: &RepDef) -> String {
    join_bits(&[
        &def.formula,
        &format!("Unit: {}", def.unit),
        &format!("Source: {}", def.source),
        &format!("Dates: {}–{}", view.from, view.to),
        "Asia/Bangkok",
    ])
}

pub fn rep_metric_meta(view: &RepView, metric: &RepMetric) -> String {
    join_bits(&[
        &format!("Unit: {}", metric.unit),
        &format!("Source: {}", metric.source),
        &format!("Dates: {}–{}", view.from, view.to),
        "Asia/Bangkok",
    ])
}

pub fn rep_drilldown(ids: &[String]) -> Vec<String> {
    ids.iter().take(100).cloned().collect()
}

pub fn rep_outcome_text(outcome: &RepOutcome) -> String {
    let marker = if outcome.available {
        outcome.source_id.as_str()
    } else {
        "Restricted source"
    };
    let state = format!("Current source state: {}", outcome.state);
    join_bits(&[&outcome.source, marker, &state])
}

fn rep_form_date(value: &str) -> Result<Option<String>, String> {
    let held = value.trim();
    if held.is_empty() {
        Ok(None)
    } else if valid_date(held) {
        Ok(Some(held.to_owned()))
    } else {
        Err("Review the report filters and use valid ISO dates.".to_owned())
    }
}

fn rep_form_id(value: &str) -> Result<Option<String>, String> {
    let held = value.trim();
    if held.is_empty() {
        Ok(None)
    } else if held.chars().count() > 200 || held.chars().any(char::is_control) {
        Err("Review the report filters and use valid branch, property, campaign, or owner selections.".to_owned())
    } else {
        Ok(Some(held.to_owned()))
    }
}

pub fn rep_filters_input(
    from: &str,
    to: &str,
    branch: &str,
    property: &str,
    campaign: &str,
    owner: &str,
) -> Result<RepFilters, String> {
    Ok(RepFilters {
        from: rep_form_date(from)?,
        to: rep_form_date(to)?,
        branch_id: rep_form_id(branch)?,
        property_id: rep_form_id(property)?,
        campaign_id: rep_form_id(campaign)?,
        owner_id: rep_form_id(owner)?,
    })
}

#[allow(non_snake_case)]
pub fn SalesReports(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    let scope = scope_key(&holding_slug, &port);
    rsx! {
        SalesReportsBodyView { key: "{scope}", port: SalPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn SalesReportsBodyView(port: SalPort, holding_slug: String) -> Element {
    sales_reports_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn sales_reports_body(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    let f_from = use_signal(String::new);
    let f_to = use_signal(String::new);
    let f_branch = use_signal(String::new);
    let f_property = use_signal(String::new);
    let f_campaign = use_signal(String::new);
    let f_owner = use_signal(String::new);
    let applied = use_signal(|| RepFilters {
        from: None,
        to: None,
        branch_id: None,
        property_id: None,
        campaign_id: None,
        owner_id: None,
    });
    let filter_failed = use_signal(|| None::<String>);
    let first = port.clone();
    let report = use_resource(move || {
        let p = first.clone();
        let filters = applied.read().clone();
        async move {
            let tag = filters.clone();
            (tag, p.sales_report(&filters).await)
        }
    });
    let retry_report = Callback::new(move |_: ()| {
        let mut r = report;
        r.restart();
    });
    let got = report.read();
    let applied_now = applied.read().clone();
    let (ready_view, waiting, view_error) =
        match current_view((*got).as_ref(), &applied_now) {
            View::Ready(held) => (Some(held.clone()), false, None),
            View::Fail(error) => (None, false, Some(error.clone())),
            View::Wait => (None, true, None),
        };
    let gate_access = ready_view.as_ref().map(|held| held.access.clone());
    let show_property = gate_access.as_ref().map(|held| held.hotel).unwrap_or(true);
    let show_campaign = gate_access.as_ref().map(|held| held.marketing).unwrap_or(true);
    let show_owner = gate_access.as_ref().map(|held| held.crm).unwrap_or(true);
    let gate = gate_access.clone();
    let apply = Callback::new(move |_: ()| {
        match rep_filters_input(
            &f_from.read().clone(),
            &f_to.read().clone(),
            &f_branch.read().clone(),
            &f_property.read().clone(),
            &f_campaign.read().clone(),
            &f_owner.read().clone(),
        ) {
            Ok(filters) => {
                let filters = rep_gated(filters, gate.as_ref());
                let mut a = applied;
                a.set(filters);
                let mut f = filter_failed;
                f.set(None);
            }
            Err(message) => {
                let mut f = filter_failed;
                f.set(Some(message));
            }
        }
    });
    let branches: Vec<RepOption> = ready_view
        .as_ref()
        .map(|held| held.branches.clone())
        .unwrap_or_default();
    let properties: Vec<RepOption> = ready_view
        .as_ref()
        .map(|held| held.properties.clone())
        .unwrap_or_default();
    let campaigns: Vec<RepOption> = ready_view
        .as_ref()
        .map(|held| held.campaigns.clone())
        .unwrap_or_default();
    let owners: Vec<RepOption> = ready_view
        .as_ref()
        .map(|held| held.owners.clone())
        .unwrap_or_default();
    let from_text = f_from.read().clone();
    let to_text = f_to.read().clone();
    let branch_text = f_branch.read().clone();
    let property_text = f_property.read().clone();
    let campaign_text = f_campaign.read().clone();
    let owner_text = f_owner.read().clone();
    let filter_error = filter_failed.read().clone();
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head("Sales reports", &holding_slug)}
            section { class: "sal-card", aria_label: "Report filters",
                h2 { class: "sal-h2", "Sales and CRM report" }
                p { class: "sal-hint", "Holding-scoped report. Leave dates empty for the default period. Only filters your role can use are offered." }
                label { class: "sal-label",
                    "From"
                    input {
                        class: "sal-input",
                        r#type: "date",
                        value: "{from_text}",
                        aria_label: "Report from date",
                        oninput: move |e| {
                            let mut s = f_from;
                            s.set(e.value());
                        },
                    }
                }
                label { class: "sal-label",
                    "To"
                    input {
                        class: "sal-input",
                        r#type: "date",
                        value: "{to_text}",
                        aria_label: "Report to date",
                        oninput: move |e| {
                            let mut s = f_to;
                            s.set(e.value());
                        },
                    }
                }
                label { class: "sal-label",
                    "Branch"
                    select {
                        class: "sal-input",
                        value: "{branch_text}",
                        aria_label: "Report branch",
                        onchange: move |e| {
                            let mut s = f_branch;
                            s.set(e.value());
                        },
                        option { value: "", "All branches" }
                        for option in branches.iter() {
                            option { key: "{option.id}", value: "{option.id}", "{option.name}" }
                        }
                    }
                }
                if show_property {
                    label { class: "sal-label",
                        "Property"
                        select {
                            class: "sal-input",
                            value: "{property_text}",
                            aria_label: "Report property",
                            onchange: move |e| {
                                let mut s = f_property;
                                s.set(e.value());
                            },
                            option { value: "", "All properties" }
                            for option in properties.iter() {
                                option { key: "{option.id}", value: "{option.id}", "{option.name}" }
                            }
                        }
                    }
                }
                if show_campaign {
                    label { class: "sal-label",
                        "Campaign"
                        select {
                            class: "sal-input",
                            value: "{campaign_text}",
                            aria_label: "Report campaign",
                            onchange: move |e| {
                                let mut s = f_campaign;
                                s.set(e.value());
                            },
                            option { value: "", "All campaigns" }
                            for option in campaigns.iter() {
                                option { key: "{option.id}", value: "{option.id}", "{option.name}" }
                            }
                        }
                    }
                }
                if show_owner {
                    label { class: "sal-label",
                        "Owner"
                        select {
                            class: "sal-input",
                            value: "{owner_text}",
                            aria_label: "Report owner",
                            onchange: move |e| {
                                let mut s = f_owner;
                                s.set(e.value());
                            },
                            option { value: "", "All owners" }
                            for option in owners.iter() {
                                option { key: "{option.id}", value: "{option.id}", "{option.name}" }
                            }
                        }
                    }
                }
                div { class: "sal-action-row",
                    button {
                        class: "sal-btn",
                        aria_label: "Apply report filters",
                        onclick: move |_| apply.call(()),
                        "Apply filters"
                    }
                }
                if let Some(message) = &filter_error {
                    p { class: "sal-error", role: "alert", "{message}" }
                }
            }
            section { class: "sal-card", aria_label: "Sales report results",
                if waiting {
                    p { class: "sal-muted", "Loading…" }
                }
                if let Some(error) = &view_error {
                    { fail_block(error, retry_report) }
                }
                if let Some(held) = &ready_view {
                    p { class: "sal-row-title", "{held.from} — {held.to} · Asia/Bangkok" }
                    p { class: "sal-hint", "{rep_access_text(&held.access)}" }
                    for notice in rep_access_notices(&held.access).iter() {
                        p { class: "sal-hint", role: "status", "{notice}" }
                    }
                    if held.metrics.is_empty() {
                        div { class: "sal-empty",
                            p { class: "sal-muted", "No report metrics for these filters." }
                        }
                    }
                    div { class: "sal-rows",
                        for metric in held.metrics.iter() {
                            div {
                                key: "{metric.id}",
                                class: "sal-metric",
                                div { class: "sal-line",
                                    span {
                                        span { class: "sal-row-title", "{metric.label}" }
                                        span { class: "sal-row-sub", "{rep_row(metric).sub}" }
                                        span { class: "sal-row-sub", "{rep_metric_meta(held, metric)}" }
                                    }
                                    span { class: "sal-row-amount", "{rep_value_text(metric)}" }
                                }
                                if !metric.drilldown.is_empty() {
                                    div { class: "sal-rows",
                                        p { class: "sal-hint", "Source records ({metric.drilldown.len()})" }
                                        for id in rep_drilldown(&metric.drilldown).iter() {
                                            div {
                                                key: "drill-{metric.id}-{id}",
                                                class: "sal-row-sub",
                                                "{id}"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    h2 { class: "sal-h2", "Transitions" }
                    if let Some(def) = rep_definition(held, "transitions") {
                        p { class: "sal-hint", "{rep_def_text(held, def)}" }
                    }
                    if held.transitions.is_empty() {
                        p { class: "sal-muted", "No stage changes." }
                    }
                    div { class: "sal-rows",
                        for item in held.transitions.iter() {
                            div {
                                key: "transition-{item.name}",
                                class: "sal-break",
                                div { class: "sal-line",
                                    span {
                                        span { class: "sal-row-title", "{item.name}" }
                                        span { class: "sal-row-sub", "{item.lead_ids.len()} leads" }
                                    }
                                    span { class: "sal-row-amount", "{rep_count_text(item.count)}" }
                                }
                                if !item.lead_ids.is_empty() {
                                    div { class: "sal-rows",
                                        p { class: "sal-hint", "Source records ({item.lead_ids.len()})" }
                                        for id in rep_drilldown(&item.lead_ids).iter() {
                                            div {
                                                key: "transition-{item.name}-{id}",
                                                class: "sal-row-sub",
                                                "{id}"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    h2 { class: "sal-h2", "Loss reasons" }
                    if let Some(def) = rep_definition(held, "lossReasons") {
                        p { class: "sal-hint", "{rep_def_text(held, def)}" }
                    }
                    if held.loss_reasons.is_empty() {
                        p { class: "sal-muted", "No lost opportunities." }
                    }
                    div { class: "sal-rows",
                        for item in held.loss_reasons.iter() {
                            div {
                                key: "loss-{item.name}",
                                class: "sal-break",
                                div { class: "sal-line",
                                    span {
                                        span { class: "sal-row-title", "{item.name}" }
                                        span { class: "sal-row-sub", "{item.lead_ids.len()} leads" }
                                    }
                                    span { class: "sal-row-amount", "{rep_count_text(item.count)}" }
                                }
                                if !item.lead_ids.is_empty() {
                                    div { class: "sal-rows",
                                        p { class: "sal-hint", "Source records ({item.lead_ids.len()})" }
                                        for id in rep_drilldown(&item.lead_ids).iter() {
                                            div {
                                                key: "loss-{item.name}-{id}",
                                                class: "sal-row-sub",
                                                "{id}"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    h2 { class: "sal-h2", "Confirmed Outcomes" }
                    if let Some(def) = rep_definition(held, "outcomes") {
                        p { class: "sal-hint", "{rep_def_text(held, def)}" }
                    }
                    if held.outcomes.is_empty() {
                        p { class: "sal-muted", "No confirmed outcomes." }
                    }
                    div { class: "sal-rows",
                        for outcome in held.outcomes.iter() {
                            div {
                                key: "outcome-{outcome.lead_id}",
                                class: "sal-line",
                                span {
                                    span { class: "sal-row-title", "{outcome.lead_id}" }
                                    span { class: "sal-row-sub", "{rep_outcome_text(outcome)}" }
                                }
                                span { class: "sal-row-amount", "{rep_outcome_row(outcome).amount}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

pub fn td_type_text(kind: &str) -> &'static str {
    match kind {
        "crm_lead" => "CRM lead",
        "crm_activity" => "CRM activity",
        "customer_followup" => "Follow-up",
        "order" => "Sales document",
        _ => "Task",
    }
}

pub fn td_overdue(item: &TdItem, observed_at: i64) -> bool {
    item.due_at.is_some_and(|due| due > 0 && due < observed_at)
}

pub fn td_row(item: &TdItem, observed_at: i64) -> Row {
    let mut bits: Vec<&str> = vec![td_type_text(&item.kind), item.status.as_str()];
    if let Some(next) = &item.next_action {
        bits.push(next);
    }
    if let Some(blocker) = &item.blocker {
        bits.push(blocker);
    }
    if td_overdue(item, observed_at) {
        bits.push("Overdue");
    }
    let due_text = match item.due_at {
        Some(due) if due > 0 => format!("Due {}", nt_occurred_text(due)),
        _ => String::new(),
    };
    bits.push(&due_text);
    Row {
        id: format!("{}:{}", item.kind, item.id),
        title: item.title.clone(),
        sub: join_bits(&bits),
        amount: item
            .responsible_queue
            .clone()
            .unwrap_or_else(|| "Unassigned".to_owned()),
    }
}

pub fn td_rows(view: &TdView) -> Vec<Row> {
    view.items
        .iter()
        .map(|item| td_row(item, view.observed_at))
        .collect()
}

pub fn td_can_create(view: &TdView) -> bool {
    view.can_create_followup
}

pub fn td_filters_input(
    kind: &str,
    owner: &str,
    status: &str,
    search: &str,
) -> Result<TdFilters, String> {
    let kind = kind.trim();
    if !matches!(kind, "all" | "crm" | "followups" | "documents") {
        return Err("Choose an available task type.".to_owned());
    }
    let owner = owner.trim();
    if !matches!(owner, "mine" | "team") {
        return Err("Choose an available work ownership.".to_owned());
    }
    let status = status.trim();
    if !matches!(status, "open" | "all") {
        return Err("Choose an available task status.".to_owned());
    }
    let search = search.trim();
    if search.chars().count() > 200 || search.chars().any(char::is_control) {
        return Err("Review the task search and try again.".to_owned());
    }
    Ok(TdFilters {
        kind: kind.to_owned(),
        owner: owner.to_owned(),
        status: status.to_owned(),
        search: search.to_owned(),
        order_id: None,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TdSourceOption {
    pub id: String,
    pub label: String,
}

pub fn td_source_options(quotes: &DocPage, orders: &DocPage) -> Vec<TdSourceOption> {
    let mut out: Vec<TdSourceOption> = Vec::new();
    for doc in quotes.items.iter().chain(orders.items.iter()) {
        let id = doc.id.trim();
        if id.is_empty() || out.iter().any(|held| held.id == id) {
            continue;
        }
        let label = join_bits(&[&doc.number, &doc.counterparty]);
        out.push(TdSourceOption {
            id: id.to_owned(),
            label: if label.is_empty() {
                id.to_owned()
            } else {
                label
            },
        });
    }
    out
}

#[allow(non_snake_case)]
pub fn SalesToday(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    let scope = scope_key(&holding_slug, &port);
    rsx! {
        SalesTodayBodyView { key: "{scope}", port: SalPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn SalesTodayBodyView(port: SalPort, holding_slug: String) -> Element {
    sales_today_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn sales_today_body(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    let f_kind = use_signal(|| "all".to_owned());
    let f_owner = use_signal(|| "mine".to_owned());
    let f_status = use_signal(|| "open".to_owned());
    let f_search = use_signal(String::new);
    let applied = use_signal(|| TdFilters {
        kind: "all".to_owned(),
        owner: "mine".to_owned(),
        status: "open".to_owned(),
        search: String::new(),
        order_id: None,
    });
    let filter_failed = use_signal(|| None::<String>);
    let first = port.clone();
    let today = use_resource(move || {
        let p = first.clone();
        let filters = applied.read().clone();
        async move {
            let tag = filters.clone();
            (tag, p.sales_today(&filters).await)
        }
    });
    let retry_today = Callback::new(move |_: ()| {
        let mut r = today;
        r.restart();
    });
    let fu_notice = use_signal(|| None::<String>);
    let fu_open = use_signal(|| false);
    let fu_pick = use_signal(String::new);
    let fu_pick_failed = use_signal(|| None::<String>);
    let fu_linked = use_signal(|| None::<String>);
    let fu_owner = use_signal(String::new);
    let fu_due = use_signal(|| now_ms().and_then(today_text).unwrap_or_default());
    let fu_next = use_signal(String::new);
    let fu_attempt = use_signal(|| None::<FuCreateAttempt>);
    let fu_failed = use_signal(|| None::<SalesError>);
    let fifth = port.clone();
    let sources = use_resource(move || {
        let p = fifth.clone();
        async move {
            if !fu_open.read().clone() {
                return None;
            }
            Some((p.list_quotes(None).await, p.list_orders(None).await))
        }
    });
    let sixth = port.clone();
    let linked_ws = use_resource(move || {
        let p = sixth.clone();
        async move {
            match fu_linked.read().clone() {
                Some(oid) => {
                    Some((oid.clone(), p.followup_workspace(Some(oid.as_str())).await))
                }
                None => None,
            }
        }
    });
    let seventh = port.clone();
    let create_run = use_resource(move || {
        let p = seventh.clone();
        async move {
            let a = fu_attempt.read().clone();
            match a {
                Some(a) => Some((a.key.clone(), p.create_followup(&a.input, &a.key).await)),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = fu_attempt.read().clone() else {
            return;
        };
        let outcome = (*create_run.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = fu_attempt;
                a.set(None);
                let mut f = fu_failed;
                f.set(None);
                let mut m = fu_notice;
                m.set(Some(fu_done_text(&receipt)));
                let mut ow = fu_owner;
                ow.set(String::new());
                let mut nx = fu_next;
                nx.set(String::new());
                let mut t = today;
                t.restart();
                let mut w = linked_ws;
                w.restart();
            }
            Err(error) => {
                if !held_retry(&error) {
                    let mut a = fu_attempt;
                    a.set(None);
                }
                let mut f = fu_failed;
                f.set(Some(error));
            }
        }
    });
    let apply = Callback::new(move |_: ()| {
        match td_filters_input(
            &f_kind.read().clone(),
            &f_owner.read().clone(),
            &f_status.read().clone(),
            &f_search.read().clone(),
        ) {
            Ok(filters) => {
                let mut a = applied;
                a.set(filters);
                let mut f = filter_failed;
                f.set(None);
            }
            Err(message) => {
                let mut f = filter_failed;
                f.set(Some(message));
            }
        }
    });
    let got = today.read();
    let applied_now = applied.read().clone();
    let (ready_view, waiting, view_error) =
        match current_view((*got).as_ref(), &applied_now) {
            View::Ready(held) => (Some(held.clone()), false, None),
            View::Fail(error) => (None, false, Some(error.clone())),
            View::Wait => (None, true, None),
        };
    let can_crm = ready_view.as_ref().is_some_and(|held| held.can_read_crm);
    let can_documents = ready_view
        .as_ref()
        .is_some_and(|held| held.can_read_documents);
    let kind_text = f_kind.read().clone();
    let owner_text = f_owner.read().clone();
    let status_text = f_status.read().clone();
    let search_text = f_search.read().clone();
    let filter_error = filter_failed.read().clone();
    let fu_open_on = fu_open.read().clone();
    let got_sources = sources.read();
    let sources_waiting = fu_open_on && got_sources.is_none();
    let src_error: Option<SalesError> = match &*got_sources {
        Some(Some((Err(error), _))) => Some(error.clone()),
        Some(Some((_, Err(error)))) => Some(error.clone()),
        _ => None,
    };
    let source_options: Vec<TdSourceOption> = match &*got_sources {
        Some(Some((Ok(quotes), Ok(orders)))) => td_source_options(quotes, orders),
        _ => Vec::new(),
    };
    let got_fu_ws = linked_ws.read();
    let fu_linked_on = fu_linked.read().clone();
    let fu_ws_current = matches!(&*got_fu_ws, Some(Some((came, _))) if fu_linked_on.as_deref() == Some(came.as_str()));
    let ready_fu_ws: Option<FuView> = match &*got_fu_ws {
        Some(Some((came, Ok(held)))) if fu_linked_on.as_deref() == Some(came.as_str()) => {
            Some(held.clone())
        }
        _ => None,
    };
    let fu_ws_error: Option<SalesError> = match &*got_fu_ws {
        Some(Some((came, Err(error)))) if fu_linked_on.as_deref() == Some(came.as_str()) => {
            Some(error.clone())
        }
        _ => None,
    };
    let fu_ws_waiting = fu_linked_on.is_some() && !fu_ws_current;
    let fu_can_create_now = ready_fu_ws.as_ref().is_some_and(fu_can_create);
    let fu_recipients_text = ready_fu_ws.as_ref().map_or_else(String::new, |held| {
        held.recipients
            .iter()
            .map(|person| format!("{} ({})", person.name, person.id))
            .collect::<Vec<String>>()
            .join(", ")
    });
    let fu_order_id = ready_fu_ws
        .as_ref()
        .and_then(|held| held.order.as_ref().map(|source| source.id.clone()))
        .unwrap_or_default();
    let fu_busy = fu_attempt.read().is_some();
    let fu_cr_failed = fu_failed.read().clone();
    let fu_cr_held = fu_busy && fu_cr_failed.as_ref().is_some_and(held_retry);
    let fu_top_notice = fu_notice.read().clone();
    let fu_pick_text = fu_pick.read().clone();
    let fu_pick_error = fu_pick_failed.read().clone();
    let fu_owner_text = fu_owner.read().clone();
    let fu_due_text = fu_due.read().clone();
    let fu_next_text = fu_next.read().clone();
    let open_create = Callback::new(move |_: ()| {
        let mut o = fu_open;
        o.set(true);
        let mut s = sources;
        s.restart();
    });
    let retry_sources = Callback::new(move |_: ()| {
        let mut s = sources;
        s.restart();
    });
    let retry_fu_ws = Callback::new(move |_: ()| {
        let mut w = linked_ws;
        w.restart();
    });
    let retry_fu_create = Callback::new(move |_: ()| {
        let mut f = fu_failed;
        f.set(None);
        if fu_attempt.read().is_some() {
            let mut r = create_run;
            r.restart();
        } else {
            let mut w = linked_ws;
            w.restart();
        }
    });
    let pick_continue = Callback::new(move |_: ()| {
        let picked = fu_pick.read().clone();
        if !fu_id_text(&picked) {
            let mut f = fu_pick_failed;
            f.set(Some("Choose a quotation or order.".to_owned()));
            return;
        }
        let mut f = fu_pick_failed;
        f.set(None);
        let mut l = fu_linked;
        l.set(Some(picked.trim().to_owned()));
        let mut w = linked_ws;
        w.restart();
    });
    let pick_other = Callback::new(move |_: ()| {
        let mut l = fu_linked;
        l.set(None);
        let mut s = fu_pick;
        s.set(String::new());
        let mut f = fu_pick_failed;
        f.set(None);
        let mut a = fu_attempt;
        a.set(None);
        let mut e = fu_failed;
        e.set(None);
    });
    let on_fu_create = Callback::new(move |_: ()| {
        begin_fu_create(
            &fu_order_id,
            fu_owner,
            fu_due,
            fu_next,
            fu_attempt,
            fu_failed,
            fu_notice,
        );
    });
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head("Sales today", &holding_slug)}
            section { class: "sal-card", aria_label: "Today filters",
                h2 { class: "sal-h2", "Today's sales work" }
                p { class: "sal-hint", "Holding-scoped tasks from CRM, follow-ups, and sales documents. Only task types your role can read are offered." }
                label { class: "sal-label",
                    "Task type"
                    select {
                        class: "sal-input",
                        value: "{kind_text}",
                        aria_label: "Task type",
                        onchange: move |e| {
                            let mut s = f_kind;
                            s.set(e.value());
                        },
                        option { value: "all", "All tasks" }
                        if can_crm {
                            option { value: "crm", "CRM & activities" }
                            option { value: "followups", "Follow-ups" }
                        }
                        if can_documents {
                            option { value: "documents", "Sales documents" }
                        }
                    }
                }
                label { class: "sal-label",
                    "Work ownership"
                    select {
                        class: "sal-input",
                        value: "{owner_text}",
                        aria_label: "Work ownership",
                        onchange: move |e| {
                            let mut s = f_owner;
                            s.set(e.value());
                        },
                        option { value: "mine", "My work" }
                        option { value: "team", "Team" }
                    }
                }
                label { class: "sal-label",
                    "Task status"
                    select {
                        class: "sal-input",
                        value: "{status_text}",
                        aria_label: "Task status",
                        onchange: move |e| {
                            let mut s = f_status;
                            s.set(e.value());
                        },
                        option { value: "open", "Open tasks" }
                        option { value: "all", "All statuses" }
                    }
                }
                label { class: "sal-label",
                    "Search tasks and customers"
                    input {
                        class: "sal-input",
                        r#type: "search",
                        value: "{search_text}",
                        aria_label: "Search tasks",
                        oninput: move |e| {
                            let mut s = f_search;
                            s.set(e.value());
                        },
                    }
                }
                div { class: "sal-action-row",
                    button {
                        class: "sal-btn",
                        aria_label: "Apply today filters",
                        onclick: move |_| apply.call(()),
                        "Apply filters"
                    }
                }
                if let Some(message) = &filter_error {
                    p { class: "sal-error", role: "alert", "{message}" }
                }
            }
            section { class: "sal-card", aria_label: "Today tasks",
                if waiting {
                    p { class: "sal-muted", "Loading…" }
                }
                if let Some(error) = &view_error {
                    { fail_block(error, retry_today) }
                }
                if let Some(held) = &ready_view {
                    if !held.unavailable.is_empty() {
                        p { class: "sal-hint", role: "status", "Unable to load {held.unavailable.join(\", \")}. Refresh to retry; the available tasks remain below." }
                    }
                    if td_can_create(held) && !fu_open_on {
                        p { class: "sal-hint", "You can create a follow-up from a quotation or order." }
                        div { class: "sal-action-row",
                            button {
                                class: "sal-btn sal-btn-ghost",
                                aria_label: "New follow-up",
                                onclick: move |_| open_create.call(()),
                                "New follow-up"
                            }
                        }
                    }
                    if held.items.is_empty() {
                        div { class: "sal-empty",
                            p { class: "sal-empty-title", if held.unavailable.is_empty() { "No tasks in this view" } else { "Some tasks are unavailable" } }
                            p { class: "sal-muted", "Try Team or adjust the filters." }
                        }
                    }
                    div { class: "sal-rows",
                        for row in td_rows(held).iter() {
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
            }
            if let Some(held) = &ready_view {
                if td_can_create(held) && fu_open_on {
                    section { class: "sal-card", aria_label: "New follow-up",
                        h2 { class: "sal-h2", "New follow-up" }
                        if let Some(text) = &fu_top_notice {
                            p { class: "sal-notice", role: "status", "{text}" }
                        }
                        if fu_linked_on.is_none() {
                            if sources_waiting {
                                p { class: "sal-muted", "Loading…" }
                            }
                            if let Some(error) = &src_error {
                                { fail_block(error, retry_sources) }
                            }
                            if src_error.is_none() && !sources_waiting {
                                if source_options.is_empty() {
                                    p { class: "sal-muted", "No quotations or orders are available to link a follow-up." }
                                } else {
                                    label { class: "sal-label",
                                        "Customer quotation or order"
                                        select {
                                            class: "sal-input",
                                            value: "{fu_pick_text}",
                                            aria_label: "Customer quotation or order",
                                            onchange: move |e| {
                                                let mut s = fu_pick;
                                                s.set(e.value());
                                            },
                                            option { value: "", "Choose source" }
                                            for held in source_options.iter() {
                                                option { key: "{held.id}", value: "{held.id}", "{held.label}" }
                                            }
                                        }
                                    }
                                    div { class: "sal-action-row",
                                        button {
                                            class: "sal-btn",
                                            aria_label: "Continue to follow-up",
                                            onclick: move |_| pick_continue.call(()),
                                            "Continue"
                                        }
                                    }
                                }
                                if let Some(message) = &fu_pick_error {
                                    p { class: "sal-error", role: "alert", "{message}" }
                                }
                            }
                        }
                        if fu_linked_on.is_some() {
                            if fu_ws_waiting {
                                p { class: "sal-muted", "Loading…" }
                            }
                            if let Some(error) = &fu_ws_error {
                                { fail_block(error, retry_fu_ws) }
                            }
                            if let Some(_) = &ready_fu_ws {
                                if fu_can_create_now {
                                    p { class: "sal-hint", "Your permission is checked again when it is recorded." }
                                    if !fu_recipients_text.is_empty() {
                                        p { class: "sal-muted", "Eligible owners: {fu_recipients_text}" }
                                    }
                                    label { class: "sal-label",
                                        "Owner"
                                        input {
                                            class: "sal-input",
                                            value: "{fu_owner_text}",
                                            aria_label: "New follow-up owner",
                                            oninput: move |e| {
                                                let mut s = fu_owner;
                                                s.set(e.value());
                                            },
                                        }
                                    }
                                    label { class: "sal-label",
                                        "Due date"
                                        input {
                                            class: "sal-input sal-res-qty",
                                            value: "{fu_due_text}",
                                            aria_label: "New follow-up due date",
                                            oninput: move |e| {
                                                let mut s = fu_due;
                                                s.set(e.value());
                                            },
                                        }
                                    }
                                    label { class: "sal-label",
                                        "Next action"
                                        input {
                                            class: "sal-input",
                                            value: "{fu_next_text}",
                                            aria_label: "New follow-up next action",
                                            oninput: move |e| {
                                                let mut s = fu_next;
                                                s.set(e.value());
                                            },
                                        }
                                    }
                                    div { class: "sal-action-row",
                                        button {
                                            class: "sal-btn",
                                            disabled: fu_busy,
                                            aria_label: "Create follow-up",
                                            onclick: move |_| on_fu_create.call(()),
                                            "Create follow-up"
                                        }
                                    }
                                    if fu_busy && fu_cr_failed.is_none() {
                                        p { class: "sal-muted", role: "status", "Working…" }
                                    }
                                    if fu_cr_held {
                                        p { class: "sal-hint", "{HELD_TEXT}" }
                                    }
                                    if let Some(error) = &fu_cr_failed {
                                        { fail_block(error, retry_fu_create) }
                                    }
                                } else {
                                    p { class: "sal-hint", role: "status", "A follow-up cannot be assigned from this quotation or order." }
                                }
                            }
                            if !fu_ws_waiting {
                                div { class: "sal-action-row",
                                    button {
                                        class: "sal-btn sal-btn-ghost",
                                        aria_label: "Choose a different source",
                                        onclick: move |_| pick_other.call(()),
                                        "Choose a different source"
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

pub fn pl_stage_text(row: &PlRow) -> String {
    match row.stage.as_deref().unwrap_or(row.status.as_str()) {
        "open" => "Lead".to_owned(),
        "qualified" => "Qualified".to_owned(),
        "disqualified" => "Disqualified".to_owned(),
        "discovery" => "Discovery".to_owned(),
        "proposal" => "Proposal".to_owned(),
        "negotiation" => "Negotiation".to_owned(),
        "won" => "Won".to_owned(),
        "lost" => "Lost".to_owned(),
        other => other.to_owned(),
    }
}

pub fn pl_next_date(row: &PlRow) -> &str {
    row.close_date.as_deref().unwrap_or(row.due_date.as_str())
}

pub fn pl_row(row: &PlRow) -> Row {
    let customer = row.customer_name.as_deref().unwrap_or("Prospect");
    let owner = row.owner_name.as_deref().unwrap_or("Owner unavailable");
    let stage = pl_stage_text(row);
    Row {
        id: row.id.clone(),
        title: row.title.clone(),
        sub: join_bits(&[customer, &stage, owner, pl_next_date(row)]),
        amount: match (row.expected_minor, row.currency.as_deref()) {
            (Some(expected), Some(currency)) => money(expected, currency),
            _ => "—".to_owned(),
        },
    }
}

pub fn pl_rows(view: &PlView) -> Vec<Row> {
    view.items.iter().map(pl_row).collect()
}

pub fn pl_forecast_row(total: &PlForecast) -> Row {
    Row {
        id: total.currency.clone(),
        title: format!("{} forecast", total.currency),
        sub: format!(
            "Weighted {} · Won {}",
            money(total.weighted_minor, &total.currency),
            money(total.won_minor, &total.currency)
        ),
        amount: money(total.unweighted_minor, &total.currency),
    }
}

pub fn pl_forecast_rows(view: &PlView) -> Vec<Row> {
    view.forecast.iter().map(pl_forecast_row).collect()
}

pub fn pl_can_create(view: &PlView) -> bool {
    view.can_create && view.purchase.as_ref().map_or(true, |held| held.new_work)
}

pub const PL_RECORD_SECTIONS: [&str; 1] = ["overview"];

pub const PL_RECORD_DENIED: &str = "This record is unavailable in your current work scope.";

pub fn pl_record_ok(id: &str, section: &str) -> bool {
    !id.is_empty()
        && id.trim() == id
        && id.chars().count() <= 200
        && !id.chars().any(|ch| {
            ch.is_control() || ch.is_whitespace() || matches!(ch, '/' | '\\' | '%')
        })
        && PL_RECORD_SECTIONS.contains(&section)
}

pub enum PlRecord<'a> {
    Ready(&'a PlRow),
    Denied,
}

pub fn pl_record<'a>(view: &'a PlView, id: &str, section: &str) -> PlRecord<'a> {
    if !pl_record_ok(id, section) {
        return PlRecord::Denied;
    }
    match view.items.iter().find(|held| held.id == id) {
        Some(row) => PlRecord::Ready(row),
        None => PlRecord::Denied,
    }
}

pub enum PlSeed {
    Ready(PlRow),
    LoadMore(String),
    Pending,
    Denied,
}

pub fn pl_seed(
    view: &PlView,
    id: &str,
    section: &str,
    tail: Option<&str>,
    more_cursor: Option<&str>,
    more_failed: bool,
) -> PlSeed {
    match pl_record(view, id, section) {
        PlRecord::Ready(row) => PlSeed::Ready(row.clone()),
        PlRecord::Denied => {
            if !pl_record_ok(id, section) {
                PlSeed::Denied
            } else if more_failed || more_cursor.is_some() {
                PlSeed::Pending
            } else {
                match tail {
                    Some(cursor) if !cursor.is_empty() => PlSeed::LoadMore(cursor.to_owned()),
                    _ => PlSeed::Denied,
                }
            }
        }
    }
}

pub fn pl_filters_input(search: &str, stage: &str) -> Result<PlFilters, String> {
    let search = search.trim();
    if search.chars().count() > 200 || search.chars().any(char::is_control) {
        return Err("Review the pipeline search and try again.".to_owned());
    }
    let stage = stage.trim();
    if stage.is_empty() {
        return Ok(PlFilters {
            search: search.to_owned(),
            stage: None,
            cursor: None,
        });
    }
    if !PL_STAGE_FILTERS.contains(&stage) {
        return Err("Choose an available pipeline stage.".to_owned());
    }
    Ok(PlFilters {
        search: search.to_owned(),
        stage: Some(stage.to_owned()),
        cursor: None,
    })
}

pub fn pl_merge(seen: &[PlRow], page: &PlView) -> Vec<PlRow> {
    let mut out: Vec<PlRow> = Vec::new();
    for item in &page.items {
        if seen.iter().any(|held| held.id == item.id) || out.iter().any(|held| held.id == item.id) {
            continue;
        }
        out.push(item.clone());
    }
    out
}

pub fn pl_next_tail(fetched_for: &str, page: &PlView) -> Option<String> {
    match &page.next_cursor {
        Some(cursor) if !cursor.is_empty() && cursor != fetched_for => Some(cursor.clone()),
        _ => None,
    }
}

pub fn pl_open_lead(row: &PlRow) -> bool {
    row.stage.is_none() && row.status == "open"
}

pub fn pl_can_reassign(row: &PlRow) -> bool {
    row.status != "disqualified" && row.stage.as_deref() != Some("won")
}

pub fn pl_can_reopen_lead(row: &PlRow) -> bool {
    row.status == "disqualified"
}

pub fn pl_can_move_opp(row: &PlRow) -> bool {
    matches!(
        row.stage.as_deref(),
        Some("discovery" | "proposal" | "negotiation")
    )
}

pub fn pl_can_reopen_opp(row: &PlRow) -> bool {
    row.stage.as_deref() == Some("lost")
}

pub fn pl_act_text(act: PlOppAct) -> &'static str {
    match act {
        PlOppAct::LinkQuote => "Link approved quotation",
        PlOppAct::Negotiate => "Record negotiation",
        PlOppAct::Lose => "Record lost opportunity",
        PlOppAct::Reopen => "Reopen opportunity",
        PlOppAct::Win => "Record won opportunity",
        PlOppAct::WinPms => "Record win from reservation",
    }
}

pub fn pl_loss_text(loss: &str) -> &'static str {
    match loss {
        "price" => "Price",
        "availability" => "Availability",
        "competitor" => "Competitor",
        "timing" => "Timing",
        "no_response" => "No response",
        _ => "Other",
    }
}

fn pl_text_reason_ok(text: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&text.trim().chars().count())
}

fn pl_id_reason_ok(text: &str) -> bool {
    let held = text.trim();
    !held.is_empty() && held.chars().count() <= 200 && !held.chars().any(char::is_control)
}

fn pl_value_ok(text: &str) -> bool {
    let held = text.trim();
    if held.is_empty() || held.chars().count() > 15 {
        return false;
    }
    let mut seen_dot = false;
    let mut int_digits = 0usize;
    let mut frac_digits = 0usize;
    for byte in held.bytes() {
        if byte == b'.' {
            if seen_dot {
                return false;
            }
            seen_dot = true;
        } else if byte.is_ascii_digit() {
            if seen_dot {
                frac_digits += 1;
                if frac_digits > 2 {
                    return false;
                }
            } else {
                int_digits += 1;
                if int_digits > 12 {
                    return false;
                }
            }
        } else {
            return false;
        }
    }
    int_digits >= 1 && (!seen_dot || frac_digits >= 1)
}

fn pl_version_of(text: &str) -> Option<i64> {
    text.trim()
        .parse::<i64>()
        .ok()
        .filter(|value| (1..=MAX_SAFE_VERSION).contains(value))
}

fn pl_opt_id(text: &str) -> Option<String> {
    let held = text.trim();
    if held.is_empty() {
        None
    } else {
        Some(held.to_owned())
    }
}

#[allow(clippy::too_many_arguments)]
pub fn pl_lead_form_input(
    branch: &str,
    title: &str,
    contact_name: &str,
    contact_detail: &str,
    source: &str,
    source_evidence: &str,
    account_id: &str,
    contact_id: &str,
    campaign_id: &str,
    brief: &str,
    due_date: &str,
) -> Result<PlLeadIn, String> {
    if !pl_id_reason_ok(branch) {
        return Err("Add the branch for this lead.".to_owned());
    }
    if !pl_text_reason_ok(title, 3, 160) {
        return Err("Add a lead title of 3 to 160 characters.".to_owned());
    }
    if !pl_text_reason_ok(contact_name, 2, 160) {
        return Err("Add a contact name of 2 to 160 characters.".to_owned());
    }
    if !pl_text_reason_ok(contact_detail, 3, 2000) {
        return Err("Add contact details of 3 to 2,000 characters.".to_owned());
    }
    if !pl_text_reason_ok(source, 3, 2000) {
        return Err("Add a lead source of 3 to 2,000 characters.".to_owned());
    }
    if !pl_text_reason_ok(brief, 3, 2000) {
        return Err("Add customer needs of 3 to 2,000 characters.".to_owned());
    }
    if !valid_date(due_date.trim()) {
        return Err("Add a follow-up due date (YYYY-MM-DD).".to_owned());
    }
    let evidence = pl_opt_id(source_evidence);
    if evidence
        .as_ref()
        .is_some_and(|held| !pl_text_reason_ok(held, 3, 2000))
    {
        return Err("Source evidence must be 3 to 2,000 characters.".to_owned());
    }
    let account = pl_opt_id(account_id);
    let contact = pl_opt_id(contact_id);
    let campaign = pl_opt_id(campaign_id);
    for held in [&account, &contact, &campaign].into_iter().flatten() {
        if !pl_id_reason_ok(held) {
            return Err("Use a valid linked identifier.".to_owned());
        }
    }
    if account.is_none() && contact.is_some() {
        return Err("Choose the account for this contact first.".to_owned());
    }
    Ok(PlLeadIn {
        branch_id: branch.trim().to_owned(),
        title: title.trim().to_owned(),
        contact_name: contact_name.trim().to_owned(),
        contact_detail: contact_detail.trim().to_owned(),
        source: source.trim().to_owned(),
        source_evidence: evidence,
        source_kind: None,
        source_id: None,
        campaign_id: campaign,
        account_id: account,
        contact_id: contact,
        brief: brief.trim().to_owned(),
        due_date: due_date.trim().to_owned(),
    })
}

pub fn pl_qualify_input(
    customer: &str,
    expected_value: &str,
    close_date: &str,
    reason: &str,
) -> Result<PlQualifyIn, String> {
    if !pl_id_reason_ok(customer) {
        return Err("Add the reviewed customer for this lead.".to_owned());
    }
    if !pl_value_ok(expected_value) {
        return Err("Add an expected value with up to two decimal places.".to_owned());
    }
    if !valid_date(close_date.trim()) {
        return Err("Add an expected close date (YYYY-MM-DD).".to_owned());
    }
    if !pl_text_reason_ok(reason, 3, 2000) {
        return Err("Add a qualification reason of 3 to 2,000 characters.".to_owned());
    }
    Ok(PlQualifyIn {
        customer_id: customer.trim().to_owned(),
        expected_value: expected_value.trim().to_owned(),
        close_date: close_date.trim().to_owned(),
        reason: reason.trim().to_owned(),
    })
}

pub fn pl_lead_change_input(
    action: PlLeadAct,
    owner: &str,
    due_date: &str,
    reason: &str,
) -> Result<PlLeadChange, String> {
    if !pl_text_reason_ok(reason, 3, 2000) {
        return Err("Add a reason of 3 to 2,000 characters.".to_owned());
    }
    if action == PlLeadAct::Reassign {
        if !pl_id_reason_ok(owner) {
            return Err("Add the new lead owner.".to_owned());
        }
        if !valid_date(due_date.trim()) {
            return Err("Add a follow-up due date (YYYY-MM-DD).".to_owned());
        }
        return Ok(PlLeadChange {
            action,
            owner_id: Some(owner.trim().to_owned()),
            due_date: Some(due_date.trim().to_owned()),
            reason: reason.trim().to_owned(),
        });
    }
    Ok(PlLeadChange {
        action,
        owner_id: None,
        due_date: None,
        reason: reason.trim().to_owned(),
    })
}

#[allow(clippy::too_many_arguments)]
pub fn pl_opp_input(
    action: PlOppAct,
    quote_id: &str,
    quote_version: &str,
    sales_id: &str,
    sales_version: &str,
    reservation_id: &str,
    property_id: &str,
    loss_reason: &str,
    reason: &str,
) -> Result<PlOppIn, String> {
    if !pl_text_reason_ok(reason, 3, 2000) {
        return Err("Add a reason of 3 to 2,000 characters.".to_owned());
    }
    let mut input = PlOppIn {
        action,
        quote_id: None,
        quote_version: None,
        loss_reason: None,
        sales_id: None,
        sales_version: None,
        reservation_id: None,
        property_id: None,
        reason: reason.trim().to_owned(),
    };
    match action {
        PlOppAct::LinkQuote => {
            if !pl_id_reason_ok(quote_id) {
                return Err("Add the approved quotation id.".to_owned());
            }
            input.quote_id = Some(quote_id.trim().to_owned());
            input.quote_version = Some(
                pl_version_of(quote_version)
                    .ok_or_else(|| "Add the quotation version (1 or higher).".to_owned())?,
            );
        }
        PlOppAct::Win => {
            if !pl_id_reason_ok(sales_id) {
                return Err("Add the confirmed sales order id.".to_owned());
            }
            input.sales_id = Some(sales_id.trim().to_owned());
            input.sales_version = Some(
                pl_version_of(sales_version)
                    .ok_or_else(|| "Add the sales order version (1 or higher).".to_owned())?,
            );
        }
        PlOppAct::WinPms => {
            if !pl_id_reason_ok(reservation_id) || !pl_id_reason_ok(property_id) {
                return Err("Add the confirmed reservation and property.".to_owned());
            }
            input.reservation_id = Some(reservation_id.trim().to_owned());
            input.property_id = Some(property_id.trim().to_owned());
        }
        PlOppAct::Lose => {
            let loss = loss_reason.trim();
            if !PL_LOSS_REASONS.contains(&loss) {
                return Err("Choose a supported loss reason.".to_owned());
            }
            input.loss_reason = Some(loss.to_owned());
        }
        PlOppAct::Negotiate | PlOppAct::Reopen => {}
    }
    Ok(input)
}

pub fn pl_create_key(nonce: &str) -> String {
    bounded_key("sales-lead-", "new", nonce.to_owned())
}

pub fn pl_qualify_key(id: &str, version: i64, nonce: &str) -> String {
    bounded_key("sales-qualify-", id, format!("v{}-{}", version, nonce))
}

pub fn pl_lead_act_key(id: &str, act: PlLeadAct, version: i64, nonce: &str) -> String {
    bounded_key(
        "sales-lead-",
        id,
        format!("{}-v{}-{}", act.as_str(), version, nonce),
    )
}

pub fn pl_opp_act_key(id: &str, act: PlOppAct, version: i64, nonce: &str) -> String {
    bounded_key(
        "sales-opp-",
        id,
        format!("{}-v{}-{}", act.as_str(), version, nonce),
    )
}

pub fn pl_create_done(receipt: &PlLeadReceipt) -> String {
    format!(
        "Lead {} created (version {}). It now appears in the pipeline list.",
        receipt.id, receipt.version
    )
}

pub fn pl_qualify_done(receipt: &PlLeadReceipt) -> String {
    match &receipt.opportunity_id {
        Some(opportunity) => format!(
            "Lead {} qualified — opportunity {} created (version {}).",
            receipt.id, opportunity, receipt.version
        ),
        None => format!(
            "Lead {} qualified (version {}).",
            receipt.id, receipt.version
        ),
    }
}

pub fn pl_lead_done(act: PlLeadAct, receipt: &PlLeadReceipt) -> String {
    let text = match act {
        PlLeadAct::Reassign => "reassigned",
        PlLeadAct::Disqualify => "disqualified",
        PlLeadAct::Reopen => "reopened",
    };
    format!("Lead {} {text} (version {}).", receipt.id, receipt.version)
}

pub fn pl_opp_done(receipt: &PlOppReceipt) -> String {
    format!(
        "Lead {} opportunity updated — {} (version {}, lead version {}).",
        receipt.id, receipt.stage, receipt.version, receipt.lead_version
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum PlAttempt {
    Create {
        key: String,
        input: PlLeadIn,
    },
    Qualify {
        key: String,
        id: String,
        version: i64,
        input: PlQualifyIn,
    },
    Lead {
        key: String,
        id: String,
        version: i64,
        input: PlLeadChange,
    },
    Opp {
        key: String,
        id: String,
        version: i64,
        lead_version: i64,
        input: PlOppIn,
    },
}

impl PlAttempt {
    fn key(&self) -> &str {
        match self {
            PlAttempt::Create { key, .. }
            | PlAttempt::Qualify { key, .. }
            | PlAttempt::Lead { key, .. }
            | PlAttempt::Opp { key, .. } => key,
        }
    }
}

#[allow(non_snake_case)]
pub fn SalesPipeline(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    let scope = scope_key(&holding_slug, &port);
    rsx! {
        SalesPipelineBodyView { key: "{scope}", port: SalPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn SalesPipelineBodyView(port: SalPort, holding_slug: String) -> Element {
    sales_pipeline_body(port.0, holding_slug, None)
}

#[component]
fn SalesPipelineRecordBodyView(
    port: SalPort,
    holding_slug: String,
    record_id: String,
    record_section: String,
) -> Element {
    sales_pipeline_body(port.0, holding_slug, Some((record_id, record_section)))
}

fn pl_denied_card() -> Element {
    rsx! {
        section { class: "sal-card", aria_label: "Lead record unavailable",
            h2 { class: "sal-h2", "Lead unavailable" }
            p { class: "sal-muted", role: "alert", "{PL_RECORD_DENIED}" }
        }
    }
}

#[allow(non_snake_case)]
pub fn SalesPipelineRecord(
    port: Arc<dyn SalesPort>,
    holding_slug: String,
    id: String,
    record_section: String,
) -> Element {
    if !pl_record_ok(&id, &record_section) {
        return rsx! {
            div { class: "sal-root",
                style { "{CSS}" }
                {head("Lead", &holding_slug)}
                {pl_denied_card()}
            }
        };
    }
    let scope = scope_key(&holding_slug, &port);
    let key = format!("{scope} {id} {record_section}");
    rsx! {
        SalesPipelineRecordBodyView { key: "{key}", port: SalPort(port), holding_slug: holding_slug, record_id: id, record_section: record_section }
    }
}

#[cfg(test)]
mod pl_record_tests {
    use super::*;

    fn lead_row(id: &str) -> PlRow {
        PlRow {
            id: id.to_owned(),
            company_id: "co1".to_owned(),
            branch_id: "br1".to_owned(),
            department_id: None,
            title: "Office installation".to_owned(),
            contact_name: "Nid".to_owned(),
            status: "open".to_owned(),
            stage: None,
            opportunity_id: None,
            expected_minor: None,
            currency: None,
            close_date: None,
            due_date: "2026-12-05".to_owned(),
            owner_id: "u1".to_owned(),
            owner_name: None,
            customer_id: None,
            customer_name: None,
            version: 1,
            opportunity_version: None,
            updated_at: 100,
        }
    }

    #[test]
    fn pl_record_ok_accepts_only_bounded_overview_ids() {
        assert!(pl_record_ok("lead-1", "overview"));
        assert_eq!(PL_RECORD_SECTIONS, ["overview"]);
        assert_eq!(
            PL_RECORD_DENIED,
            "This record is unavailable in your current work scope."
        );
        for (id, section) in [
            ("lead-1", "history"),
            ("lead-1", ""),
            ("lead-1", "Overview"),
            ("", "overview"),
            ("  ", "overview"),
            (" lead-1", "overview"),
            ("lead-1 ", "overview"),
            ("a/b", "overview"),
            ("a\\b", "overview"),
            ("a%2Fb", "overview"),
            ("a b", "overview"),
            ("a\u{1}b", "overview"),
        ] {
            assert!(!pl_record_ok(id, section), "{id:?} {section:?}");
        }
        let long_id = "l".repeat(201);
        assert!(!pl_record_ok(&long_id, "overview"));
    }

    #[test]
    fn pl_record_allows_exact_loaded_lead_and_denies_others() {
        let view = PlView {
            items: vec![lead_row("lead-1"), lead_row("lead-2")],
            forecast: Vec::new(),
            can_create: true,
            purchase: None,
            next_cursor: None,
            has_more: false,
        };
        assert!(matches!(
            pl_record(&view, "lead-1", "overview"),
            PlRecord::Ready(row) if row.id == "lead-1"
        ));
        assert!(matches!(pl_record(&view, "lead-9", "overview"), PlRecord::Denied));
        assert!(matches!(pl_record(&view, "lead-1", "history"), PlRecord::Denied));
        assert!(matches!(pl_record(&view, " lead-1", "overview"), PlRecord::Denied));
    }

    #[test]
    fn pl_record_threads_id_to_pipeline_body_and_denies_missing_lead() {
        let source = include_str!("screens.rs");
        assert!(source.contains("pub fn SalesPipelineRecord"));
        assert!(source.contains("aria_label: \"Lead record unavailable\""));
        assert!(source.contains("SalesPipelineRecordBodyView { key: \"{key}\""));
        assert!(source.contains("record_id: id, record_section: record_section"));
        assert!(source.contains(
            "sales_pipeline_body(port.0, holding_slug, Some((record_id, record_section)))"
        ));
        assert!(source.contains("pl_seed("));
        assert!(source.contains("PlSeed::LoadMore(cursor)"));
        assert!(source.contains("PlSeed::Pending"));
        assert!(source.contains("preselect.is_some() && !*pl_seeded.read()"));
        assert!(source.contains("aria_label: \"Lead loading\""));
        assert!(!source.contains(concat!(
            "if tail.read().is_some() || more_for",
            ".read().is_some()"
        )));
        assert!(source.contains("!*tail_ready.read() && extras_now.is_empty()"));
        assert!(source.contains("PlRecord::Denied"));
        assert!(source.contains("{pl_denied_card()}"));
        assert!(!source.contains(concat!("get_lead", "(&id)")));
    }

    fn pl_view(ids: &[&str]) -> PlView {
        PlView {
            items: ids.iter().map(|id| lead_row(id)).collect(),
            forecast: Vec::new(),
            can_create: true,
            purchase: None,
            next_cursor: None,
            has_more: false,
        }
    }

    #[test]
    fn pl_seed_loads_more_until_found_or_exhausted() {
        let first = pl_view(&["lead-1"]);
        assert!(matches!(
            pl_seed(&first, "lead-1", "overview", Some("cur2"), None, false),
            PlSeed::Ready(row) if row.id == "lead-1"
        ));
        assert!(matches!(
            pl_seed(&first, "lead-9", "overview", Some("cur2"), None, false),
            PlSeed::LoadMore(cursor) if cursor == "cur2"
        ));
        let second = pl_view(&["lead-1", "lead-9"]);
        assert!(matches!(
            pl_seed(&second, "lead-2", "overview", Some("cur3"), None, false),
            PlSeed::LoadMore(cursor) if cursor == "cur3"
        ));
        let third = pl_view(&["lead-1", "lead-9", "lead-2"]);
        assert!(matches!(
            pl_seed(&third, "lead-2", "overview", None, None, false),
            PlSeed::Ready(row) if row.id == "lead-2"
        ));
        assert!(matches!(
            pl_seed(&third, "lead-9", "overview", None, None, false),
            PlSeed::Ready(row) if row.id == "lead-9"
        ));
        assert!(matches!(
            pl_seed(&third, "lead-7", "overview", None, None, false),
            PlSeed::Denied
        ));
        assert!(matches!(
            pl_seed(&third, "lead-7", "overview", Some(""), None, false),
            PlSeed::Denied
        ));
    }

    #[test]
    fn pl_seed_stays_pending_while_loading_and_denies_invalid_ids() {
        let first = pl_view(&["lead-1"]);
        assert!(matches!(
            pl_seed(&first, "lead-9", "overview", Some("cur2"), Some("cur2"), false),
            PlSeed::Pending
        ));
        assert!(matches!(
            pl_seed(&first, "lead-9", "overview", Some("cur2"), None, true),
            PlSeed::Pending
        ));
        assert!(matches!(
            pl_seed(&first, "lead-1", "overview", Some("cur2"), None, true),
            PlSeed::Ready(row) if row.id == "lead-1"
        ));
        for (id, section) in [
            ("lead-9", "history"),
            ("a/b", "overview"),
            ("a%2Fb", "overview"),
            (" lead-9", "overview"),
        ] {
            assert!(matches!(
                pl_seed(&first, id, section, Some("cur2"), None, false),
                PlSeed::Denied
            ));
        }
    }
}

#[allow(non_snake_case)]
fn sales_pipeline_body(
    port: Arc<dyn SalesPort>,
    holding_slug: String,
    preselect: Option<(String, String)>,
) -> Element {
    let f_search = use_signal(String::new);
    let f_stage = use_signal(String::new);
    let applied = use_signal(|| PlFilters {
        search: String::new(),
        stage: None,
        cursor: None,
    });
    let filter_failed = use_signal(|| None::<String>);
    let first = port.clone();
    let view_resource = use_resource(move || {
        let p = first.clone();
        let filters = applied.read().clone();
        async move {
            let tag = filters.clone();
            (tag, p.sales_pipeline(&filters).await)
        }
    });
    let extra = use_signal(Vec::<PlRow>::new);
    let tail = use_signal(|| None::<String>);
    let tail_ready = use_signal(|| false);
    let more_for = use_signal(|| None::<String>);
    let more_failed = use_signal(|| None::<SalesError>);
    let second = port.clone();
    let more = use_resource(move || {
        let p = second.clone();
        let base = applied.read().clone();
        async move {
            let cur = more_for.read().clone();
            match cur {
                Some(c) => {
                    let filters = PlFilters {
                        search: base.search.clone(),
                        stage: base.stage.clone(),
                        cursor: Some(c.clone()),
                    };
                    Some(((base.clone(), c.clone()), p.sales_pipeline(&filters).await))
                }
                None => None,
            }
        }
    });
    use_effect(move || {
        let applied_now = applied.read().clone();
        let page = match current_view((*view_resource.read()).as_ref(), &applied_now) {
            View::Ready(page) => page.clone(),
            _ => return,
        };
        let mut e = extra;
        e.set(Vec::new());
        let mut t = tail;
        t.set(page.next_cursor.clone().filter(|cursor| !cursor.is_empty()));
        let mut tr = tail_ready;
        tr.set(true);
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
        let Some(Some((came_tag, result))) = outcome else {
            return;
        };
        if came_tag != (applied.read().clone(), current.clone()) {
            return;
        }
        let mut m = more_for;
        m.set(None);
        match result {
            Ok(page) => {
                let applied_now = applied.read().clone();
                let first_items =
                    match current_view((*view_resource.read()).as_ref(), &applied_now) {
                    View::Ready(first) => first.items.clone(),
                    _ => Vec::new(),
                };
                let mut seen = first_items;
                seen.extend(extra.read().iter().cloned());
                let fresh = pl_merge(&seen, &page);
                let tail_cursor = pl_next_tail(&current, &page);
                let mut merged_extra = extra.read().clone();
                merged_extra.extend(fresh);
                let mut e = extra;
                e.set(merged_extra);
                let mut t = tail;
                t.set(tail_cursor);
                let mut tr = tail_ready;
                tr.set(true);
                let mut f = more_failed;
                f.set(None);
            }
            Err(error) => {
                let mut f = more_failed;
                f.set(Some(error));
            }
        }
    });
    let apply = Callback::new(move |_: ()| {
        match pl_filters_input(&f_search.read().clone(), &f_stage.read().clone()) {
            Ok(filters) => {
                let mut a = applied;
                a.set(filters);
                let mut tr = tail_ready;
                tr.set(false);
                let mut f = filter_failed;
                f.set(None);
            }
            Err(message) => {
                let mut f = filter_failed;
                f.set(Some(message));
            }
        }
    });
    let clear_filter = Callback::new(move |_: ()| {
        let mut s = f_search;
        s.set(String::new());
        let mut st = f_stage;
        st.set(String::new());
        apply.call(());
    });
    let retry_view = Callback::new(move |_: ()| {
        let mut e = extra;
        e.set(Vec::new());
        let mut t = tail;
        t.set(None);
        let mut tr = tail_ready;
        tr.set(false);
        let mut m = more_for;
        m.set(None);
        let mut f = more_failed;
        f.set(None);
        let mut r = view_resource;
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
    let pl_notice = use_signal(|| None::<String>);
    let pl_attempt = use_signal(|| None::<PlAttempt>);
    let pl_c_failed = use_signal(|| None::<SalesError>);
    let pl_a_failed = use_signal(|| None::<SalesError>);
    let c_branch = use_signal(String::new);
    let c_title = use_signal(String::new);
    let c_contact_name = use_signal(String::new);
    let c_contact_detail = use_signal(String::new);
    let c_source = use_signal(String::new);
    let c_evidence = use_signal(String::new);
    let c_account = use_signal(String::new);
    let c_contact = use_signal(String::new);
    let c_campaign = use_signal(String::new);
    let c_brief = use_signal(String::new);
    let c_due = use_signal(String::new);
    let picked_row = use_signal(|| None::<PlRow>);
    let pl_seeded = use_signal(|| false);
    let pl_denied = use_signal(|| false);
    let q_customer = use_signal(String::new);
    let q_value = use_signal(String::new);
    let q_close = use_signal(String::new);
    let q_reason = use_signal(String::new);
    let r_owner = use_signal(String::new);
    let r_due = use_signal(String::new);
    let r_reason = use_signal(String::new);
    let l_reason = use_signal(String::new);
    let o_quote = use_signal(String::new);
    let o_quote_ver = use_signal(String::new);
    let o_sales = use_signal(String::new);
    let o_sales_ver = use_signal(String::new);
    let o_reservation = use_signal(String::new);
    let o_property = use_signal(String::new);
    let o_loss = use_signal(|| "price".to_owned());
    let o_reason = use_signal(String::new);
    let eighth = port.clone();
    let plrun = use_resource(move || {
        let p = eighth.clone();
        async move {
            let a = pl_attempt.read().clone();
            match a {
                Some(PlAttempt::Create { key, input }) => {
                    let text = p
                        .create_lead(&input, &key)
                        .await
                        .map(|receipt| pl_create_done(&receipt));
                    Some((key, text))
                }
                Some(PlAttempt::Qualify {
                    key,
                    id,
                    version,
                    input,
                }) => {
                    let text = p
                        .qualify_lead(&id, version, &input, &key)
                        .await
                        .map(|receipt| pl_qualify_done(&receipt));
                    Some((key, text))
                }
                Some(PlAttempt::Lead {
                    key,
                    id,
                    version,
                    input,
                }) => {
                    let act = input.action;
                    let text = p
                        .change_lead(&id, version, &input, &key)
                        .await
                        .map(|receipt| pl_lead_done(act, &receipt));
                    Some((key, text))
                }
                Some(PlAttempt::Opp {
                    key,
                    id,
                    version,
                    lead_version,
                    input,
                }) => {
                    let text = p
                        .change_opportunity(&id, version, lead_version, &input, &key)
                        .await
                        .map(|receipt| pl_opp_done(&receipt));
                    Some((key, text))
                }
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = pl_attempt.read().clone() else {
            return;
        };
        let outcome = (*plrun.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key() {
            return;
        }
        match result {
            Ok(text) => {
                let mut a = pl_attempt;
                a.set(None);
                let mut cf = pl_c_failed;
                cf.set(None);
                let mut af = pl_a_failed;
                af.set(None);
                let mut m = pl_notice;
                m.set(Some(text));
                let mut v = view_resource;
                v.restart();
            }
            Err(error) => {
                if !held_retry(&error) {
                    let mut a = pl_attempt;
                    a.set(None);
                }
                if matches!(current, PlAttempt::Create { .. }) {
                    let mut f = pl_c_failed;
                    f.set(Some(error));
                } else {
                    let mut g = pl_a_failed;
                    g.set(Some(error));
                }
            }
        }
    });
    let got = view_resource.read();
    let applied_now = applied.read().clone();
    let (ready_view, waiting, view_error) =
        match current_view((*got).as_ref(), &applied_now) {
            View::Ready(held) => (Some(held.clone()), false, None),
            View::Fail(error) => (None, false, Some(error.clone())),
            View::Wait => (None, true, None),
        };
    let extra_items = extra.read().clone();
    let mut all_items: Vec<PlRow> = ready_view
        .as_ref()
        .map(|held| held.items.clone())
        .unwrap_or_default();
    all_items.extend(extra_items.iter().cloned());
    let rows: Vec<Row> = all_items.iter().map(pl_row).collect();
    let forecast_rows: Vec<Row> = ready_view
        .as_ref()
        .map(|held| pl_forecast_rows(held))
        .unwrap_or_default();
    let can_create = ready_view.as_ref().is_some_and(pl_can_create);
    let more_cursor = tail.read().clone();
    let more_busy = more_for.read().is_some();
    let more_error = more_failed.read().clone();
    let show_more = !waiting && view_error.is_none() && more_cursor.is_some();
    let show_end =
        !waiting && view_error.is_none() && !rows.is_empty() && more_cursor.is_none() && !more_busy;
    let search_text = f_search.read().clone();
    let stage_text = f_stage.read().clone();
    let applied_value = applied.read().clone();
    let filter_active = !applied_value.search.is_empty() || applied_value.stage.is_some();
    let filter_error = filter_failed.read().clone();
    let displays: Vec<(PlRow, Row)> = all_items
        .iter()
        .map(|item| (item.clone(), pl_row(item)))
        .collect();
    let can_sales = ready_view.as_ref().is_some_and(|held| held.can_create);
    let picked = picked_row.read().clone();
    let pl_busy = pl_attempt.read().is_some();
    let pl_c_error = pl_c_failed.read().clone();
    let pl_a_error = pl_a_failed.read().clone();
    let pl_notice_text = pl_notice.read().clone();
    let c_branch_text = c_branch.read().clone();
    let c_title_text = c_title.read().clone();
    let c_contact_name_text = c_contact_name.read().clone();
    let c_contact_detail_text = c_contact_detail.read().clone();
    let c_source_text = c_source.read().clone();
    let c_evidence_text = c_evidence.read().clone();
    let c_account_text = c_account.read().clone();
    let c_contact_text = c_contact.read().clone();
    let c_campaign_text = c_campaign.read().clone();
    let c_brief_text = c_brief.read().clone();
    let c_due_text = c_due.read().clone();
    let q_customer_text = q_customer.read().clone();
    let q_value_text = q_value.read().clone();
    let q_close_text = q_close.read().clone();
    let q_reason_text = q_reason.read().clone();
    let r_owner_text = r_owner.read().clone();
    let r_due_text = r_due.read().clone();
    let r_reason_text = r_reason.read().clone();
    let l_reason_text = l_reason.read().clone();
    let o_quote_text = o_quote.read().clone();
    let o_quote_ver_text = o_quote_ver.read().clone();
    let o_sales_text = o_sales.read().clone();
    let o_sales_ver_text = o_sales_ver.read().clone();
    let o_reservation_text = o_reservation.read().clone();
    let o_property_text = o_property.read().clone();
    let o_loss_text = o_loss.read().clone();
    let o_reason_text = o_reason.read().clone();
    let retry_pl_act = Callback::new(move |_: ()| {
        let mut cf = pl_c_failed;
        cf.set(None);
        let mut af = pl_a_failed;
        af.set(None);
        if pl_attempt.read().is_some() {
            let mut r = plrun;
            r.restart();
        }
    });
    let on_create_lead = Callback::new(move |_: ()| {
        if pl_attempt.read().is_some() {
            return;
        }
        let input = match pl_lead_form_input(
            &c_branch.read().clone(),
            &c_title.read().clone(),
            &c_contact_name.read().clone(),
            &c_contact_detail.read().clone(),
            &c_source.read().clone(),
            &c_evidence.read().clone(),
            &c_account.read().clone(),
            &c_contact.read().clone(),
            &c_campaign.read().clone(),
            &c_brief.read().clone(),
            &c_due.read().clone(),
        ) {
            Ok(held) => held,
            Err(message) => {
                let mut f = pl_c_failed;
                f.set(Some(SalesError::Invalid(message)));
                return;
            }
        };
        let Some(nonce) = mint_nonce() else {
            let mut f = pl_c_failed;
            f.set(Some(SalesError::Unavailable(SECURE_KEY_TEXT.to_owned())));
            return;
        };
        let mut a = pl_attempt;
        a.set(Some(PlAttempt::Create {
            key: pl_create_key(&nonce),
            input,
        }));
        let mut f = pl_c_failed;
        f.set(None);
        let mut m = pl_notice;
        m.set(None);
    });
    let pick_row = Callback::new(move |item: PlRow| {
        if pl_attempt.read().is_some() {
            return;
        }
        let current = picked_row.read().clone();
        let mut p = picked_row;
        if current.as_ref().is_some_and(|held| held.id == item.id) {
            p.set(None);
            return;
        }
        let mut qc = q_customer;
        qc.set(item.customer_id.clone().unwrap_or_default());
        let mut ro = r_owner;
        ro.set(item.owner_id.clone());
        let mut rd = r_due;
        rd.set(item.due_date.clone());
        p.set(Some(item));
    });
    let seed_target = preselect.clone();
    use_effect(move || {
        let Some((seed_id, seed_section)) = seed_target.clone() else {
            return;
        };
        if *pl_seeded.read() {
            return;
        }
        let applied_now = applied.read().clone();
        let page = match current_view((*view_resource.read()).as_ref(), &applied_now) {
            View::Ready(page) => page.clone(),
            _ => return,
        };
        let extras_now = extra.read().clone();
        let mut combined = page.clone();
        combined.items.extend(extras_now.iter().cloned());
        let tail_now = tail.read().clone();
        let tail_now = if !*tail_ready.read() && extras_now.is_empty() {
            combined
                .next_cursor
                .clone()
                .filter(|cursor| !cursor.is_empty())
        } else {
            tail_now
        };
        let more_now = more_for.read().clone();
        let failed_now = more_failed.read().is_some();
        match pl_seed(
            &combined,
            &seed_id,
            &seed_section,
            tail_now.as_deref(),
            more_now.as_deref(),
            failed_now,
        ) {
            PlSeed::Ready(row) => {
                let mut qc = q_customer;
                qc.set(row.customer_id.clone().unwrap_or_default());
                let mut ro = r_owner;
                ro.set(row.owner_id.clone());
                let mut rd = r_due;
                rd.set(row.due_date.clone());
                let mut p = picked_row;
                p.set(Some(row));
                let mut dn = pl_denied;
                dn.set(false);
                let mut sd = pl_seeded;
                sd.set(true);
            }
            PlSeed::LoadMore(cursor) => {
                let mut m = more_for;
                m.set(Some(cursor));
            }
            PlSeed::Pending => {}
            PlSeed::Denied => {
                let mut dn = pl_denied;
                dn.set(true);
                let mut sd = pl_seeded;
                sd.set(true);
            }
        }
    });
    let on_qualify = Callback::new(move |_: ()| {
        if pl_attempt.read().is_some() {
            return;
        }
        let Some(row) = picked_row.read().clone() else {
            return;
        };
        let input = match pl_qualify_input(
            &q_customer.read().clone(),
            &q_value.read().clone(),
            &q_close.read().clone(),
            &q_reason.read().clone(),
        ) {
            Ok(held) => held,
            Err(message) => {
                let mut f = pl_a_failed;
                f.set(Some(SalesError::Invalid(message)));
                return;
            }
        };
        let Some(nonce) = mint_nonce() else {
            let mut f = pl_a_failed;
            f.set(Some(SalesError::Unavailable(SECURE_KEY_TEXT.to_owned())));
            return;
        };
        let mut a = pl_attempt;
        a.set(Some(PlAttempt::Qualify {
            key: pl_qualify_key(&row.id, row.version, &nonce),
            id: row.id.clone(),
            version: row.version,
            input,
        }));
        let mut f = pl_a_failed;
        f.set(None);
        let mut m = pl_notice;
        m.set(None);
    });
    let on_lead_act = Callback::new(move |act: PlLeadAct| {
        if pl_attempt.read().is_some() {
            return;
        }
        let Some(row) = picked_row.read().clone() else {
            return;
        };
        let (owner, due, reason) = match act {
            PlLeadAct::Reassign => (
                r_owner.read().clone(),
                r_due.read().clone(),
                r_reason.read().clone(),
            ),
            _ => (String::new(), String::new(), l_reason.read().clone()),
        };
        let input = match pl_lead_change_input(act, &owner, &due, &reason) {
            Ok(held) => held,
            Err(message) => {
                let mut f = pl_a_failed;
                f.set(Some(SalesError::Invalid(message)));
                return;
            }
        };
        let Some(nonce) = mint_nonce() else {
            let mut f = pl_a_failed;
            f.set(Some(SalesError::Unavailable(SECURE_KEY_TEXT.to_owned())));
            return;
        };
        let mut a = pl_attempt;
        a.set(Some(PlAttempt::Lead {
            key: pl_lead_act_key(&row.id, act, row.version, &nonce),
            id: row.id.clone(),
            version: row.version,
            input,
        }));
        let mut f = pl_a_failed;
        f.set(None);
        let mut m = pl_notice;
        m.set(None);
    });
    let on_opp_act = Callback::new(move |act: PlOppAct| {
        if pl_attempt.read().is_some() {
            return;
        }
        let Some(row) = picked_row.read().clone() else {
            return;
        };
        let Some(opp_version) = row.opportunity_version else {
            let mut f = pl_a_failed;
            f.set(Some(SalesError::Invalid(
                "This lead has no opportunity to update yet.".to_owned(),
            )));
            return;
        };
        let input = match pl_opp_input(
            act,
            &o_quote.read().clone(),
            &o_quote_ver.read().clone(),
            &o_sales.read().clone(),
            &o_sales_ver.read().clone(),
            &o_reservation.read().clone(),
            &o_property.read().clone(),
            &o_loss.read().clone(),
            &o_reason.read().clone(),
        ) {
            Ok(held) => held,
            Err(message) => {
                let mut f = pl_a_failed;
                f.set(Some(SalesError::Invalid(message)));
                return;
            }
        };
        let Some(nonce) = mint_nonce() else {
            let mut f = pl_a_failed;
            f.set(Some(SalesError::Unavailable(SECURE_KEY_TEXT.to_owned())));
            return;
        };
        let mut a = pl_attempt;
        a.set(Some(PlAttempt::Opp {
            key: pl_opp_act_key(&row.id, act, opp_version, &nonce),
            id: row.id.clone(),
            version: opp_version,
            lead_version: row.version,
            input,
        }));
        let mut f = pl_a_failed;
        f.set(None);
        let mut m = pl_notice;
        m.set(None);
    });
    if *pl_denied.read() {
        return rsx! {
            div { class: "sal-root",
                style { "{CSS}" }
                {head("Lead", &holding_slug)}
                {pl_denied_card()}
            }
        };
    }
    if preselect.is_some() && !*pl_seeded.read() {
        return rsx! {
            div { class: "sal-root",
                style { "{CSS}" }
                {head("Lead", &holding_slug)}
                section { class: "sal-card", aria_label: "Lead loading",
                    h2 { class: "sal-h2", "Lead details" }
                    if waiting {
                        p { class: "sal-muted", role: "status", "Loading lead…" }
                    }
                    if let Some(error) = &view_error {
                        { fail_block(error, retry_view) }
                    }
                    if let Some(error) = &more_error {
                        { fail_block(error, retry_more) }
                    }
                    if !waiting && view_error.is_none() && more_error.is_none() {
                        p { class: "sal-muted", role: "status", "Loading lead…" }
                    }
                }
            }
        };
    }
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head("Sales pipeline", &holding_slug)}
            section { class: "sal-card", aria_label: "Pipeline filters",
                h2 { class: "sal-h2", "Sales pipeline" }
                p { class: "sal-hint", "Open leads and opportunities for this workspace, newest first. Reading requires a CRM-enabled role; your permission is checked again when the pipeline is loaded." }
                if can_create {
                    p { class: "sal-hint", "Your role can also capture and manage leads here. Choose Manage on a row to qualify it or update its opportunity; your permission is checked again when a change is recorded." }
                }
                if let Some(text) = &pl_notice_text {
                    p { class: "sal-notice", role: "status", "{text}" }
                }
                label { class: "sal-label",
                    "Search opportunities"
                    input {
                        class: "sal-input",
                        value: "{search_text}",
                        placeholder: "Title or contact name",
                        aria_label: "Search pipeline opportunities",
                        oninput: move |e| {
                            let mut s = f_search;
                            s.set(e.value());
                        },
                    }
                }
                label { class: "sal-label",
                    "Pipeline stage"
                    select {
                        class: "sal-input",
                        value: "{stage_text}",
                        aria_label: "Pipeline stage filter",
                        onchange: move |e| {
                            let mut s = f_stage;
                            s.set(e.value());
                        },
                        option { value: "", "All stages" }
                        option { value: "open", "Lead" }
                        option { value: "qualified", "Qualified" }
                        option { value: "disqualified", "Disqualified" }
                        option { value: "discovery", "Discovery" }
                        option { value: "proposal", "Proposal" }
                        option { value: "negotiation", "Negotiation" }
                        option { value: "won", "Won" }
                        option { value: "lost", "Lost" }
                    }
                }
                div { class: "sal-action-row",
                    button {
                        class: "sal-btn",
                        aria_label: "Apply pipeline filters",
                        onclick: move |_| apply.call(()),
                        "Apply filters"
                    }
                    if filter_active {
                        button {
                            class: "sal-btn sal-btn-ghost",
                            aria_label: "Clear pipeline filters",
                            onclick: move |_| clear_filter.call(()),
                            "Clear filters"
                        }
                    }
                }
                if let Some(message) = &filter_error {
                    p { class: "sal-error", role: "alert", "{message}" }
                }
            }
            if can_create {
                section { class: "sal-card", aria_label: "Capture lead",
                    h2 { class: "sal-h2", "Capture lead" }
                    p { class: "sal-hint", "A new lead is assigned to you. Branch, account, contact and campaign ids come from your workspace records; leave the optional links empty for a new prospect." }
                    label { class: "sal-label",
                        "Branch ID"
                        input {
                            class: "sal-input",
                            value: "{c_branch_text}",
                            aria_label: "Lead branch",
                            oninput: move |e| {
                                let mut s = c_branch;
                                s.set(e.value());
                            },
                        }
                    }
                    label { class: "sal-label",
                        "Inquiry title"
                        input {
                            class: "sal-input",
                            value: "{c_title_text}",
                            aria_label: "Lead title",
                            oninput: move |e| {
                                let mut s = c_title;
                                s.set(e.value());
                            },
                        }
                    }
                    label { class: "sal-label",
                        "Contact name"
                        input {
                            class: "sal-input",
                            value: "{c_contact_name_text}",
                            aria_label: "Lead contact name",
                            oninput: move |e| {
                                let mut s = c_contact_name;
                                s.set(e.value());
                            },
                        }
                    }
                    label { class: "sal-label",
                        "Contact details and requested channel"
                        input {
                            class: "sal-input",
                            value: "{c_contact_detail_text}",
                            aria_label: "Lead contact detail",
                            oninput: move |e| {
                                let mut s = c_contact_detail;
                                s.set(e.value());
                            },
                        }
                    }
                    label { class: "sal-label",
                        "Inquiry source"
                        input {
                            class: "sal-input",
                            value: "{c_source_text}",
                            aria_label: "Lead source",
                            oninput: move |e| {
                                let mut s = c_source;
                                s.set(e.value());
                            },
                        }
                    }
                    label { class: "sal-label",
                        "Source evidence (optional)"
                        input {
                            class: "sal-input",
                            value: "{c_evidence_text}",
                            aria_label: "Lead source evidence",
                            oninput: move |e| {
                                let mut s = c_evidence;
                                s.set(e.value());
                            },
                        }
                    }
                    label { class: "sal-label",
                        "Existing account ID (optional)"
                        input {
                            class: "sal-input",
                            value: "{c_account_text}",
                            aria_label: "Lead account ID",
                            oninput: move |e| {
                                let mut s = c_account;
                                s.set(e.value());
                            },
                        }
                    }
                    label { class: "sal-label",
                        "Existing contact ID (optional)"
                        input {
                            class: "sal-input",
                            value: "{c_contact_text}",
                            aria_label: "Lead contact ID",
                            oninput: move |e| {
                                let mut s = c_contact;
                                s.set(e.value());
                            },
                        }
                    }
                    label { class: "sal-label",
                        "Campaign ID (optional)"
                        input {
                            class: "sal-input",
                            value: "{c_campaign_text}",
                            aria_label: "Lead campaign ID",
                            oninput: move |e| {
                                let mut s = c_campaign;
                                s.set(e.value());
                            },
                        }
                    }
                    label { class: "sal-label",
                        "Customer needs and conditions"
                        input {
                            class: "sal-input",
                            value: "{c_brief_text}",
                            aria_label: "Lead brief",
                            oninput: move |e| {
                                let mut s = c_brief;
                                s.set(e.value());
                            },
                        }
                    }
                    label { class: "sal-label",
                        "Follow-up due date"
                        input {
                            class: "sal-input",
                            value: "{c_due_text}",
                            r#type: "date",
                            aria_label: "Lead due date",
                            oninput: move |e| {
                                let mut s = c_due;
                                s.set(e.value());
                            },
                        }
                    }
                    div { class: "sal-action-row",
                        button {
                            class: "sal-btn",
                            disabled: pl_busy,
                            aria_label: "Create lead",
                            onclick: move |_| on_create_lead.call(()),
                            "Create lead assigned to me"
                        }
                    }
                    if pl_busy {
                        p { class: "sal-muted", role: "status", "Working…" }
                    }
                    if let Some(error) = &pl_c_error {
                        { fail_block(error, retry_pl_act) }
                    }
                }
            }
            section { class: "sal-card", aria_label: "Sales pipeline results",
                if waiting {
                    p { class: "sal-muted", "Loading…" }
                }
                if let Some(error) = &view_error {
                    { fail_block(error, retry_view) }
                }
                if ready_view.is_some() {
                    if !forecast_rows.is_empty() {
                        h2 { class: "sal-h2", "Forecast" }
                        div { class: "sal-rows",
                            for row in forecast_rows.iter() {
                                div {
                                    key: "forecast-{row.id}",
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
                    if rows.is_empty() {
                        div { class: "sal-empty",
                            p { class: "sal-empty-title", "No opportunities match" }
                            p { class: "sal-muted", "Adjust your search or stage." }
                        }
                    }
                    div { class: "sal-rows",
                        for (item, row) in displays.into_iter() {
                            div {
                                key: "{row.id}",
                                class: "sal-line",
                                span {
                                    span { class: "sal-row-title", "{row.title}" }
                                    span { class: "sal-row-sub", "{row.sub}" }
                                }
                                span { class: "sal-row-amount", "{row.amount}" }
                                if can_sales {
                                    button {
                                        class: "sal-btn sal-btn-ghost",
                                        disabled: pl_busy,
                                        aria_label: "Manage lead {row.title}",
                                        onclick: move |_| pick_row.call(item.clone()),
                                        "Manage"
                                    }
                                }
                            }
                        }
                    }
                    if let Some(held_row) = &picked {
                        if can_sales {
                            section { class: "sal-actions", aria_label: "Lead actions",
                                h3 { class: "sal-h3", "Lead actions" }
                                p { class: "sal-hint", "Changes use the version shown when this list loaded. If someone changed this lead or opportunity after you opened it, ERPX keeps their work and asks you to reload. Reassignment, reopening and reservation wins need extra permission; it is checked again when the change is recorded." }
                                if pl_open_lead(held_row) {
                                    label { class: "sal-label",
                                        "Reviewed customer ID"
                                        input {
                                            class: "sal-input",
                                            value: "{q_customer_text}",
                                            aria_label: "Qualify customer",
                                            oninput: move |e| {
                                                let mut s = q_customer;
                                                s.set(e.value());
                                            },
                                        }
                                    }
                                    label { class: "sal-label",
                                        "Expected net value"
                                        input {
                                            class: "sal-input",
                                            value: "{q_value_text}",
                                            inputmode: "decimal",
                                            aria_label: "Expected value",
                                            oninput: move |e| {
                                                let mut s = q_value;
                                                s.set(e.value());
                                            },
                                        }
                                    }
                                    label { class: "sal-label",
                                        "Expected close date"
                                        input {
                                            class: "sal-input",
                                            value: "{q_close_text}",
                                            r#type: "date",
                                            aria_label: "Close date",
                                            oninput: move |e| {
                                                let mut s = q_close;
                                                s.set(e.value());
                                            },
                                        }
                                    }
                                    label { class: "sal-label",
                                        "Qualification reason"
                                        input {
                                            class: "sal-input",
                                            value: "{q_reason_text}",
                                            aria_label: "Qualification reason",
                                            oninput: move |e| {
                                                let mut s = q_reason;
                                                s.set(e.value());
                                            },
                                        }
                                    }
                                    div { class: "sal-action-row",
                                        button {
                                            class: "sal-btn",
                                            disabled: pl_busy,
                                            aria_label: "Qualify lead",
                                            onclick: move |_| on_qualify.call(()),
                                            "Qualify and create opportunity"
                                        }
                                    }
                                    label { class: "sal-label",
                                        "Disqualify reason"
                                        input {
                                            class: "sal-input",
                                            value: "{l_reason_text}",
                                            aria_label: "Disqualify reason",
                                            oninput: move |e| {
                                                let mut s = l_reason;
                                                s.set(e.value());
                                            },
                                        }
                                    }
                                    div { class: "sal-action-row",
                                        button {
                                            class: "sal-btn sal-btn-ghost",
                                            disabled: pl_busy,
                                            aria_label: "Disqualify lead",
                                            onclick: move |_| on_lead_act.call(PlLeadAct::Disqualify),
                                            "Disqualify lead"
                                        }
                                    }
                                }
                                if pl_can_reassign(held_row) {
                                    label { class: "sal-label",
                                        "New owner ID"
                                        input {
                                            class: "sal-input",
                                            value: "{r_owner_text}",
                                            aria_label: "New lead owner",
                                            oninput: move |e| {
                                                let mut s = r_owner;
                                                s.set(e.value());
                                            },
                                        }
                                    }
                                    label { class: "sal-label",
                                        "Follow-up due date"
                                        input {
                                            class: "sal-input",
                                            value: "{r_due_text}",
                                            r#type: "date",
                                            aria_label: "Reassign due date",
                                            oninput: move |e| {
                                                let mut s = r_due;
                                                s.set(e.value());
                                            },
                                        }
                                    }
                                    label { class: "sal-label",
                                        "Reassignment reason"
                                        input {
                                            class: "sal-input",
                                            value: "{r_reason_text}",
                                            aria_label: "Reassignment reason",
                                            oninput: move |e| {
                                                let mut s = r_reason;
                                                s.set(e.value());
                                            },
                                        }
                                    }
                                    div { class: "sal-action-row",
                                        button {
                                            class: "sal-btn sal-btn-ghost",
                                            disabled: pl_busy,
                                            aria_label: "Reassign lead",
                                            onclick: move |_| on_lead_act.call(PlLeadAct::Reassign),
                                            "Record reassignment"
                                        }
                                    }
                                }
                                if pl_can_reopen_lead(held_row) {
                                    label { class: "sal-label",
                                        "Reopen reason"
                                        input {
                                            class: "sal-input",
                                            value: "{l_reason_text}",
                                            aria_label: "Reopen lead reason",
                                            oninput: move |e| {
                                                let mut s = l_reason;
                                                s.set(e.value());
                                            },
                                        }
                                    }
                                    div { class: "sal-action-row",
                                        button {
                                            class: "sal-btn",
                                            disabled: pl_busy,
                                            aria_label: "Reopen lead",
                                            onclick: move |_| on_lead_act.call(PlLeadAct::Reopen),
                                            "Reopen with reason"
                                        }
                                    }
                                }
                                if pl_can_move_opp(held_row) {
                                    label { class: "sal-label",
                                        "Approved quotation ID"
                                        input {
                                            class: "sal-input",
                                            value: "{o_quote_text}",
                                            aria_label: "Linked quotation ID",
                                            oninput: move |e| {
                                                let mut s = o_quote;
                                                s.set(e.value());
                                            },
                                        }
                                    }
                                    label { class: "sal-label",
                                        "Quotation version"
                                        input {
                                            class: "sal-input sal-res-qty",
                                            value: "{o_quote_ver_text}",
                                            inputmode: "numeric",
                                            aria_label: "Linked quotation version",
                                            oninput: move |e| {
                                                let mut s = o_quote_ver;
                                                s.set(e.value());
                                            },
                                        }
                                    }
                                    label { class: "sal-label",
                                        "Confirmed sales order ID"
                                        input {
                                            class: "sal-input",
                                            value: "{o_sales_text}",
                                            aria_label: "Winning sales order ID",
                                            oninput: move |e| {
                                                let mut s = o_sales;
                                                s.set(e.value());
                                            },
                                        }
                                    }
                                    label { class: "sal-label",
                                        "Sales order version"
                                        input {
                                            class: "sal-input sal-res-qty",
                                            value: "{o_sales_ver_text}",
                                            inputmode: "numeric",
                                            aria_label: "Winning sales order version",
                                            oninput: move |e| {
                                                let mut s = o_sales_ver;
                                                s.set(e.value());
                                            },
                                        }
                                    }
                                    label { class: "sal-label",
                                        "Confirmed reservation ID"
                                        input {
                                            class: "sal-input",
                                            value: "{o_reservation_text}",
                                            aria_label: "Winning reservation ID",
                                            oninput: move |e| {
                                                let mut s = o_reservation;
                                                s.set(e.value());
                                            },
                                        }
                                    }
                                    label { class: "sal-label",
                                        "Property ID"
                                        input {
                                            class: "sal-input",
                                            value: "{o_property_text}",
                                            aria_label: "Winning property ID",
                                            oninput: move |e| {
                                                let mut s = o_property;
                                                s.set(e.value());
                                            },
                                        }
                                    }
                                    label { class: "sal-label",
                                        "Loss reason"
                                        select {
                                            class: "sal-input",
                                            value: "{o_loss_text}",
                                            aria_label: "Opportunity loss reason",
                                            onchange: move |e| {
                                                let mut s = o_loss;
                                                s.set(e.value());
                                            },
                                            for loss in PL_LOSS_REASONS.iter() {
                                                option { key: "{loss}", value: "{loss}", "{pl_loss_text(loss)}" }
                                            }
                                        }
                                    }
                                    label { class: "sal-label",
                                        "Opportunity reason"
                                        input {
                                            class: "sal-input",
                                            value: "{o_reason_text}",
                                            aria_label: "Opportunity reason",
                                            oninput: move |e| {
                                                let mut s = o_reason;
                                                s.set(e.value());
                                            },
                                        }
                                    }
                                    div { class: "sal-action-row",
                                        button {
                                            class: "sal-btn",
                                            disabled: pl_busy,
                                            aria_label: "{pl_act_text(PlOppAct::LinkQuote)}",
                                            onclick: move |_| on_opp_act.call(PlOppAct::LinkQuote),
                                            "{pl_act_text(PlOppAct::LinkQuote)}"
                                        }
                                        button {
                                            class: "sal-btn sal-btn-ghost",
                                            disabled: pl_busy,
                                            aria_label: "{pl_act_text(PlOppAct::Negotiate)}",
                                            onclick: move |_| on_opp_act.call(PlOppAct::Negotiate),
                                            "{pl_act_text(PlOppAct::Negotiate)}"
                                        }
                                        button {
                                            class: "sal-btn",
                                            disabled: pl_busy,
                                            aria_label: "{pl_act_text(PlOppAct::Win)}",
                                            onclick: move |_| on_opp_act.call(PlOppAct::Win),
                                            "{pl_act_text(PlOppAct::Win)}"
                                        }
                                        button {
                                            class: "sal-btn sal-btn-ghost",
                                            disabled: pl_busy,
                                            aria_label: "{pl_act_text(PlOppAct::Lose)}",
                                            onclick: move |_| on_opp_act.call(PlOppAct::Lose),
                                            "{pl_act_text(PlOppAct::Lose)}"
                                        }
                                        button {
                                            class: "sal-btn sal-btn-ghost",
                                            disabled: pl_busy,
                                            aria_label: "{pl_act_text(PlOppAct::WinPms)}",
                                            onclick: move |_| on_opp_act.call(PlOppAct::WinPms),
                                            "{pl_act_text(PlOppAct::WinPms)}"
                                        }
                                    }
                                }
                                if pl_can_reopen_opp(held_row) {
                                    label { class: "sal-label",
                                        "Opportunity reopen reason"
                                        input {
                                            class: "sal-input",
                                            value: "{o_reason_text}",
                                            aria_label: "Reopen opportunity reason",
                                            oninput: move |e| {
                                                let mut s = o_reason;
                                                s.set(e.value());
                                            },
                                        }
                                    }
                                    div { class: "sal-action-row",
                                        button {
                                            class: "sal-btn",
                                            disabled: pl_busy,
                                            aria_label: "{pl_act_text(PlOppAct::Reopen)}",
                                            onclick: move |_| on_opp_act.call(PlOppAct::Reopen),
                                            "{pl_act_text(PlOppAct::Reopen)}"
                                        }
                                    }
                                }
                                if pl_busy {
                                    p { class: "sal-muted", role: "status", "Working…" }
                                }
                                if let Some(error) = &pl_a_error {
                                    { fail_block(error, retry_pl_act) }
                                }
                            }
                        }
                    }
                    if let Some(error) = &more_error {
                        { fail_block(error, retry_more) }
                    }
                    if show_more {
                        div { class: "sal-more",
                            button {
                                class: "sal-btn sal-btn-ghost",
                                disabled: more_busy,
                                aria_label: "Load more pipeline opportunities",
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
            }
        }
    }
}

pub fn ps_status_text(status: &str) -> String {
    match status {
        "draft" => "Draft".to_owned(),
        "approved" => "Approved".to_owned(),
        "rejected" => "Rejected".to_owned(),
        "superseded" => "Superseded".to_owned(),
        "open" => "Open".to_owned(),
        other => other.to_owned(),
    }
}

pub fn ps_chart_row(chart: &PsChart) -> Row {
    Row {
        id: chart.id.clone(),
        title: chart.name.clone(),
        sub: chart.base_currency.clone(),
        amount: String::new(),
    }
}

pub fn ps_chart_rows(view: &PsView) -> Vec<Row> {
    view.charts.iter().map(ps_chart_row).collect()
}

pub fn ps_account_row(account: &PsAccount) -> Row {
    Row {
        id: account.id.clone(),
        title: format!("{} {}", account.code, account.name),
        sub: join_bits(&[
            &account.chart_id,
            &account.category,
            &account.currency,
            &account.control_kind,
        ]),
        amount: String::new(),
    }
}

pub fn ps_account_rows(view: &PsView) -> Vec<Row> {
    view.accounts.iter().map(ps_account_row).collect()
}

pub fn ps_period_row(period: &PsPeriod) -> Row {
    Row {
        id: period.id.clone(),
        title: period.name.clone(),
        sub: join_bits(&[
            &period.start_date,
            &period.end_date,
            &ps_status_text(&period.state),
        ]),
        amount: format!("Version {}", period.version),
    }
}

pub fn ps_period_rows(view: &PsView) -> Vec<Row> {
    view.periods.iter().map(ps_period_row).collect()
}

pub fn ps_rate_row(rate: &PsRate) -> Row {
    Row {
        id: rate.id.clone(),
        title: rate.currency.clone(),
        sub: join_bits(&[&rate.effective_date, &rate.currency_per_usd]),
        amount: format!("Confirmed {}", rate.confirmed_at),
    }
}

pub fn ps_rate_rows(view: &PsView) -> Vec<Row> {
    view.rates.iter().map(ps_rate_row).collect()
}

pub fn ps_default_row(default: &PsDefault) -> Row {
    let mut sub = join_bits(&[
        &default.currency,
        &ps_status_text(&default.status),
        &default.receivable_account_id,
        &default.revenue_account_id,
    ]);
    if let Some(tax) = &default.tax_account_id {
        sub = format!("{sub} · VAT {tax}");
    }
    Row {
        id: default.id.clone(),
        title: ps_status_text(&default.status),
        sub,
        amount: format!("Version {}", default.version),
    }
}

pub fn ps_default_rows(view: &PsView) -> Vec<Row> {
    view.defaults.iter().map(ps_default_row).collect()
}

pub fn ps_notice(view: &PsView) -> Option<String> {
    match view.unavailable_reason.as_deref() {
        Some("authority-required") => {
            Some("Use a current Company Finance preparer with read and write authority.".to_owned())
        }
        Some("purchase-required") => Some("The Sales posting purchase is required.".to_owned()),
        _ => None,
    }
}

pub fn ps_can_chart(view: &PsView) -> bool {
    view.available && view.can_create_chart && view.context_key.is_some()
}

pub fn ps_can_account(view: &PsView) -> bool {
    view.available && view.can_create_account && view.context_key.is_some()
}

pub fn ps_can_period(view: &PsView) -> bool {
    view.available && view.can_create_period && view.context_key.is_some()
}

pub fn ps_can_rate(view: &PsView) -> bool {
    view.available && view.can_confirm_rate && view.context_key.is_some()
}

pub fn ps_can_defaults(view: &PsView) -> bool {
    view.available && view.can_prepare_defaults && view.context_key.is_some()
}

pub fn ps_default_actions(default: &PsDefault) -> Vec<PsDecide> {
    if default.status != "draft" || !default.can_review {
        return Vec::new();
    }
    let mut actions = Vec::new();
    if default.can_approve {
        actions.push(PsDecide::Approve);
    }
    if default.can_reject {
        actions.push(PsDecide::Reject);
    }
    actions
}

pub fn ps_default_lines(default: &PsDefault) -> Vec<String> {
    let mut lines = Vec::new();
    let reason = default.reason.trim();
    if !reason.is_empty() {
        lines.push(reason.to_owned());
    }
    if let Some(reason) = &default.review_reason {
        if !reason.trim().is_empty() {
            lines.push(reason.clone());
        }
    }
    if default.status == "draft" && !default.can_review {
        lines.push("Awaiting a different current authorized Finance approver.".to_owned());
    }
    if default.status == "approved" && !default.usable {
        lines.push(
            "Current references are unavailable. Prepare a new edition for independent review."
                .to_owned(),
        );
    }
    lines
}

pub fn gd_notice(view: &GdView) -> Option<String> {
    match view.unavailable_reason.as_deref() {
        Some("authority-required") => Some(
            "Use a current Company Finance preparer with read and write authority.".to_owned(),
        ),
        Some("purchase-required") => Some(
            "Sales orders, included Stock and Sales posting purchases are required.".to_owned(),
        ),
        Some("goods-history-requires-review") => Some(
            "Existing Goods history requires owner review. This page cannot reconstruct or rebind its posting accounts.".to_owned(),
        ),
        Some("sales-defaults-required") => Some(
            "Existing Sales history requires current independently approved Sales defaults above. Then reload Goods posting status.".to_owned(),
        ),
        _ => None,
    }
}

pub fn gd_expected_text(view: &GdView) -> Option<String> {
    view.expected_sales_defaults.as_ref()?;
    Some(
        "This request binds the current approved Sales defaults, which continue to control receivables, revenue and Sales VAT. Selecting a Goods VAT account does not override an approved no-VAT default. A tax change requires a new independently reviewed Sales defaults edition."
            .to_owned(),
    )
}

pub fn gd_can_configure(view: &GdView) -> bool {
    view.available && view.can_configure && view.context_key.is_some()
}

pub fn gd_config_rows(config: &GdConfig) -> Vec<Row> {
    let pairs: [(&str, &str); 11] = [
        ("Chart", &config.chart_id),
        ("Currency", &config.currency),
        ("Receivable", &config.receivable_account_id),
        ("Payable", &config.payable_account_id),
        ("Revenue", &config.revenue_account_id),
        ("Inventory", &config.inventory_account_id),
        ("Clearing", &config.clearing_account_id),
        ("COGS", &config.cogs_account_id),
        ("Input tax", &config.input_tax_account_id),
        ("Output tax", &config.output_tax_account_id),
        ("Cash", &config.cash_account_id),
    ];
    pairs
        .into_iter()
        .map(|(label, value)| Row {
            id: label.to_owned(),
            title: label.to_owned(),
            sub: value.to_owned(),
            amount: String::new(),
        })
        .collect()
}

fn ps_ctx_text(ctx: Option<&str>) -> Result<String, String> {
    match ctx {
        Some(held) if held.trim().len() == 64 => Ok(held.trim().to_owned()),
        _ => Err("Refresh Sales posting status before submitting.".to_owned()),
    }
}

pub fn ps_chart_input(
    ctx: Option<&str>,
    name: &str,
    base_currency: &str,
    accounting_basis: &str,
) -> Result<PsChartIn, String> {
    let context_key = ps_ctx_text(ctx)?;
    let name = name.trim();
    if !(1..=160).contains(&name.chars().count()) || name.chars().any(char::is_control) {
        return Err("Use a chart name of 1 to 160 characters.".to_owned());
    }
    let base_currency = base_currency.trim();
    if base_currency.chars().count() != 3 || base_currency.chars().any(char::is_control) {
        return Err("Use a three-letter base currency.".to_owned());
    }
    let basis = accounting_basis.trim();
    if basis.chars().count() > 40 || basis.chars().any(char::is_control) {
        return Err("Use an accounting basis of at most 40 characters.".to_owned());
    }
    Ok(PsChartIn {
        context_key,
        name: name.to_owned(),
        base_currency: base_currency.to_owned(),
        accounting_basis: basis.to_owned(),
    })
}

pub fn ps_account_input(
    ctx: Option<&str>,
    chart_id: &str,
    code: &str,
    name: &str,
    category: &str,
    currency: &str,
    is_control: &str,
    control_kind: &str,
) -> Result<PsAccountIn, String> {
    let context_key = ps_ctx_text(ctx)?;
    let chart_id = chart_id.trim();
    if chart_id.is_empty()
        || chart_id.chars().count() > 200
        || chart_id.chars().any(char::is_control)
    {
        return Err("Use a chart for the account.".to_owned());
    }
    let code = code.trim();
    if !(1..=40).contains(&code.chars().count()) || code.chars().any(char::is_control) {
        return Err("Use an account code of 1 to 40 characters.".to_owned());
    }
    let name = name.trim();
    if !(1..=160).contains(&name.chars().count()) || name.chars().any(char::is_control) {
        return Err("Use an account name of 1 to 160 characters.".to_owned());
    }
    let category = category.trim();
    if !PS_CATEGORIES.contains(&category) {
        return Err("Use a known account category.".to_owned());
    }
    let currency = currency.trim();
    if currency.chars().count() != 3 || currency.chars().any(char::is_control) {
        return Err("Use a three-letter account currency.".to_owned());
    }
    let is_control = match is_control.trim() {
        "true" => true,
        "false" | "" => false,
        _ => return Err("Choose whether this is a control account.".to_owned()),
    };
    let control_kind = control_kind.trim();
    if !PS_CONTROL_KINDS.contains(&control_kind) {
        return Err("Use a known account control kind.".to_owned());
    }
    Ok(PsAccountIn {
        context_key,
        chart_id: chart_id.to_owned(),
        code: code.to_owned(),
        name: name.to_owned(),
        category: category.to_owned(),
        currency: currency.to_owned(),
        is_control,
        control_kind: control_kind.to_owned(),
    })
}

pub fn ps_period_input(
    ctx: Option<&str>,
    name: &str,
    start_date: &str,
    end_date: &str,
) -> Result<PsPeriodIn, String> {
    let context_key = ps_ctx_text(ctx)?;
    let name = name.trim();
    if !(1..=100).contains(&name.chars().count()) || name.chars().any(char::is_control) {
        return Err("Use a period name of 1 to 100 characters.".to_owned());
    }
    if !valid_date(start_date.trim()) || !valid_date(end_date.trim()) {
        return Err("Use valid period start and end dates.".to_owned());
    }
    Ok(PsPeriodIn {
        context_key,
        name: name.to_owned(),
        start_date: start_date.trim().to_owned(),
        end_date: end_date.trim().to_owned(),
    })
}

pub fn ps_rate_input(
    ctx: Option<&str>,
    currency: &str,
    effective_date: &str,
    currency_per_usd: &str,
    note: &str,
) -> Result<PsRateIn, String> {
    let context_key = ps_ctx_text(ctx)?;
    let currency = currency.trim();
    if currency.len() != 3 || !currency.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return Err("Use a current ISO 4217 code.".to_owned());
    }
    if currency == "USD" {
        return Err("USD has a fixed rate of 1.".to_owned());
    }
    if !valid_date(effective_date.trim()) {
        return Err("Enter a positive decimal rate with a valid effective date.".to_owned());
    }
    let quote = currency_per_usd.trim();
    let (whole, fraction) = match quote.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (quote, None),
    };
    let quote_ok = (1..=20).contains(&whole.chars().count())
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && match fraction {
            None => true,
            Some(fraction) => {
                (1..=18).contains(&fraction.chars().count())
                    && fraction.bytes().all(|byte| byte.is_ascii_digit())
            }
        };
    if !quote_ok {
        return Err("Enter a positive decimal rate with a valid effective date.".to_owned());
    }
    let note = note.trim();
    if note.chars().count() > 500 || note.chars().any(char::is_control) {
        return Err("Use a rate note of at most 500 characters.".to_owned());
    }
    Ok(PsRateIn {
        context_key,
        currency: currency.to_owned(),
        effective_date: effective_date.trim().to_owned(),
        currency_per_usd: quote.to_owned(),
        note: note.to_owned(),
    })
}

pub fn ps_defaults_input(
    ctx: Option<&str>,
    chart_id: &str,
    currency: &str,
    receivable_account_id: &str,
    revenue_account_id: &str,
    tax_account_id: &str,
    reason: &str,
) -> Result<PsDefaultsIn, String> {
    let context_key = ps_ctx_text(ctx)?;
    let chart_id = chart_id.trim();
    let receivable = receivable_account_id.trim();
    let revenue = revenue_account_id.trim();
    if chart_id.is_empty() || receivable.is_empty() || revenue.is_empty() {
        return Err("Choose a chart and receivable and revenue accounts.".to_owned());
    }
    let currency = currency.trim();
    if currency.chars().count() != 3 || currency.chars().any(char::is_control) {
        return Err("Use a three-letter currency.".to_owned());
    }
    let tax = tax_account_id.trim();
    let tax_account_id = if tax.is_empty() {
        None
    } else if tax.chars().count() > 200 || tax.chars().any(char::is_control) {
        return Err("Use a VAT account or omit it.".to_owned());
    } else {
        Some(tax.to_owned())
    };
    let reason = reason.trim();
    if !(10..=2000).contains(&reason.chars().count()) || reason.chars().any(char::is_control) {
        return Err("Use a reason of 10 to 2000 characters.".to_owned());
    }
    Ok(PsDefaultsIn {
        context_key,
        chart_id: chart_id.to_owned(),
        currency: currency.to_owned(),
        receivable_account_id: receivable.to_owned(),
        revenue_account_id: revenue.to_owned(),
        tax_account_id,
        reason: reason.to_owned(),
    })
}

pub fn ps_decide_input(
    ctx: Option<&str>,
    expected_version: i64,
    action: PsDecide,
    reason: &str,
) -> Result<PsDecideIn, String> {
    let context_key = ps_ctx_text(ctx)?;
    if !(1..=MAX_SAFE_VERSION).contains(&expected_version) {
        return Err("Refresh the sales defaults before deciding.".to_owned());
    }
    let reason = reason.trim();
    if !(10..=2000).contains(&reason.chars().count()) || reason.chars().any(char::is_control) {
        return Err("Use a reason of 10 to 2000 characters.".to_owned());
    }
    Ok(PsDecideIn {
        context_key,
        expected_version,
        action,
        reason: reason.to_owned(),
    })
}

#[allow(clippy::too_many_arguments)]
pub fn gd_form_input(
    ctx: Option<&str>,
    reason: &str,
    chart_id: &str,
    currency: &str,
    receivable_account_id: &str,
    payable_account_id: &str,
    revenue_account_id: &str,
    inventory_account_id: &str,
    clearing_account_id: &str,
    cogs_account_id: &str,
    input_tax_account_id: &str,
    output_tax_account_id: &str,
    cash_account_id: &str,
    expected_sales_defaults: Option<GdDefaultRef>,
) -> Result<GdIn, String> {
    let context_key = ps_ctx_text(ctx)?;
    let reason = reason.trim();
    if !(3..=1000).contains(&reason.chars().count()) || reason.chars().any(char::is_control) {
        return Err("Use a reason of 3 to 1000 characters.".to_owned());
    }
    let currency = currency.trim();
    if currency.len() != 3 || !currency.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return Err("Use a valid posting setup.".to_owned());
    }
    let fields: [(&str, &str); 10] = [
        ("chart", chart_id),
        ("receivable", receivable_account_id),
        ("payable", payable_account_id),
        ("revenue", revenue_account_id),
        ("inventory", inventory_account_id),
        ("clearing", clearing_account_id),
        ("cogs", cogs_account_id),
        ("input tax", input_tax_account_id),
        ("output tax", output_tax_account_id),
        ("cash", cash_account_id),
    ];
    for (_, value) in fields {
        let held = value.trim();
        if held.is_empty() || held.chars().count() > 180 || held.chars().any(char::is_control) {
            return Err("Use a valid posting setup.".to_owned());
        }
    }
    if let Some(expected) = &expected_sales_defaults {
        if !(1..=MAX_SAFE_VERSION).contains(&expected.version) || expected.id.trim().is_empty() {
            return Err("Use a valid posting setup.".to_owned());
        }
    }
    Ok(GdIn {
        context_key,
        reason: reason.to_owned(),
        chart_id: chart_id.trim().to_owned(),
        currency: currency.to_owned(),
        receivable_account_id: receivable_account_id.trim().to_owned(),
        payable_account_id: payable_account_id.trim().to_owned(),
        revenue_account_id: revenue_account_id.trim().to_owned(),
        inventory_account_id: inventory_account_id.trim().to_owned(),
        clearing_account_id: clearing_account_id.trim().to_owned(),
        cogs_account_id: cogs_account_id.trim().to_owned(),
        input_tax_account_id: input_tax_account_id.trim().to_owned(),
        output_tax_account_id: output_tax_account_id.trim().to_owned(),
        cash_account_id: cash_account_id.trim().to_owned(),
        expected_sales_defaults,
    })
}

pub fn ps_chart_key(nonce: &str) -> String {
    format!("sales-posting-chart-{nonce}")
}

pub fn ps_account_key(nonce: &str) -> String {
    format!("sales-posting-account-{nonce}")
}

pub fn ps_period_key(nonce: &str) -> String {
    format!("sales-posting-period-{nonce}")
}

pub fn ps_rate_key(nonce: &str) -> String {
    format!("sales-posting-rate-{nonce}")
}

pub fn ps_defaults_key(nonce: &str) -> String {
    format!("sales-posting-defaults-{nonce}")
}

pub fn ps_decide_key(id: &str, action: PsDecide, version: i64, nonce: &str) -> String {
    bounded_key(
        "sales-posting-decide-",
        id,
        format!("{}-v{}-{}", action.as_str(), version, nonce),
    )
}

pub fn gd_init_key(nonce: &str) -> String {
    format!("sales-goods-posting-{nonce}")
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum PsAttempt {
    Chart(PsChartIn, String),
    Account(PsAccountIn, String),
    Period(PsPeriodIn, String),
    Rate(PsRateIn, String),
    Defaults(PsDefaultsIn, String),
    Decide(String, PsDecideIn, String),
    Goods(GdIn, String),
}

impl PsAttempt {
    fn key(&self) -> &str {
        match self {
            PsAttempt::Chart(_, key)
            | PsAttempt::Account(_, key)
            | PsAttempt::Period(_, key)
            | PsAttempt::Rate(_, key)
            | PsAttempt::Defaults(_, key)
            | PsAttempt::Decide(_, _, key)
            | PsAttempt::Goods(_, key) => key,
        }
    }

    fn label(&self) -> &'static str {
        match self {
            PsAttempt::Chart(_, _) => "Chart",
            PsAttempt::Account(_, _) => "Account",
            PsAttempt::Period(_, _) => "Period",
            PsAttempt::Rate(_, _) => "Rate confirmation",
            PsAttempt::Defaults(_, _) => "Sales defaults",
            PsAttempt::Decide(_, _, _) => "Sales defaults decision",
            PsAttempt::Goods(_, _) => "Goods posting setup",
        }
    }
}

fn ps_done_text(attempt: &PsAttempt, receipt: &PsReceipt) -> String {
    let mut text = format!("Done — {} saved: {}.", attempt.label(), receipt.id);
    if let Some(status) = &receipt.status {
        text = format!("{text} Now {}.", ps_status_text(status));
    }
    if let Some(version) = receipt.version {
        text = format!("{text} Version {version}.");
    }
    text
}

fn ps_fail(failed_sig: Signal<Option<SalesError>>, error: SalesError) {
    let mut f = failed_sig;
    f.set(Some(error));
}

fn ps_set_attempt(
    failed_sig: Signal<Option<SalesError>>,
    notice_sig: Signal<Option<String>>,
    attempt_sig: Signal<Option<PsAttempt>>,
    attempt: PsAttempt,
) {
    if attempt_sig.read().is_some() {
        return;
    }
    let mut a = attempt_sig;
    a.set(Some(attempt));
    let mut f = failed_sig;
    f.set(None);
    let mut m = notice_sig;
    m.set(None);
}

fn ps_begin_chart(
    ctx: Option<String>,
    name_sig: Signal<String>,
    base_sig: Signal<String>,
    basis_sig: Signal<String>,
    attempt_sig: Signal<Option<PsAttempt>>,
    failed_sig: Signal<Option<SalesError>>,
    notice_sig: Signal<Option<String>>,
) {
    if attempt_sig.read().is_some() {
        return;
    }
    let input = match ps_chart_input(
        ctx.as_deref(),
        &name_sig.read(),
        &base_sig.read(),
        &basis_sig.read(),
    ) {
        Ok(held) => held,
        Err(message) => {
            ps_fail(failed_sig, SalesError::Invalid(message));
            return;
        }
    };
    let Some(nonce) = mint_nonce() else {
        ps_fail(
            failed_sig,
            SalesError::Unavailable(SECURE_KEY_TEXT.to_owned()),
        );
        return;
    };
    ps_set_attempt(
        failed_sig,
        notice_sig,
        attempt_sig,
        PsAttempt::Chart(input, ps_chart_key(&nonce)),
    );
}

fn ps_begin_account(
    ctx: Option<String>,
    chart_sig: Signal<String>,
    code_sig: Signal<String>,
    name_sig: Signal<String>,
    category_sig: Signal<String>,
    currency_sig: Signal<String>,
    control_sig: Signal<String>,
    kind_sig: Signal<String>,
    attempt_sig: Signal<Option<PsAttempt>>,
    failed_sig: Signal<Option<SalesError>>,
    notice_sig: Signal<Option<String>>,
) {
    if attempt_sig.read().is_some() {
        return;
    }
    let input = match ps_account_input(
        ctx.as_deref(),
        &chart_sig.read(),
        &code_sig.read(),
        &name_sig.read(),
        &category_sig.read(),
        &currency_sig.read(),
        &control_sig.read(),
        &kind_sig.read(),
    ) {
        Ok(held) => held,
        Err(message) => {
            ps_fail(failed_sig, SalesError::Invalid(message));
            return;
        }
    };
    let Some(nonce) = mint_nonce() else {
        ps_fail(
            failed_sig,
            SalesError::Unavailable(SECURE_KEY_TEXT.to_owned()),
        );
        return;
    };
    ps_set_attempt(
        failed_sig,
        notice_sig,
        attempt_sig,
        PsAttempt::Account(input, ps_account_key(&nonce)),
    );
}

fn ps_begin_period(
    ctx: Option<String>,
    name_sig: Signal<String>,
    start_sig: Signal<String>,
    end_sig: Signal<String>,
    attempt_sig: Signal<Option<PsAttempt>>,
    failed_sig: Signal<Option<SalesError>>,
    notice_sig: Signal<Option<String>>,
) {
    if attempt_sig.read().is_some() {
        return;
    }
    let input = match ps_period_input(
        ctx.as_deref(),
        &name_sig.read(),
        &start_sig.read(),
        &end_sig.read(),
    ) {
        Ok(held) => held,
        Err(message) => {
            ps_fail(failed_sig, SalesError::Invalid(message));
            return;
        }
    };
    let Some(nonce) = mint_nonce() else {
        ps_fail(
            failed_sig,
            SalesError::Unavailable(SECURE_KEY_TEXT.to_owned()),
        );
        return;
    };
    ps_set_attempt(
        failed_sig,
        notice_sig,
        attempt_sig,
        PsAttempt::Period(input, ps_period_key(&nonce)),
    );
}

fn ps_begin_rate(
    ctx: Option<String>,
    currency_sig: Signal<String>,
    date_sig: Signal<String>,
    quote_sig: Signal<String>,
    note_sig: Signal<String>,
    attempt_sig: Signal<Option<PsAttempt>>,
    failed_sig: Signal<Option<SalesError>>,
    notice_sig: Signal<Option<String>>,
) {
    if attempt_sig.read().is_some() {
        return;
    }
    let input = match ps_rate_input(
        ctx.as_deref(),
        &currency_sig.read(),
        &date_sig.read(),
        &quote_sig.read(),
        &note_sig.read(),
    ) {
        Ok(held) => held,
        Err(message) => {
            ps_fail(failed_sig, SalesError::Invalid(message));
            return;
        }
    };
    let Some(nonce) = mint_nonce() else {
        ps_fail(
            failed_sig,
            SalesError::Unavailable(SECURE_KEY_TEXT.to_owned()),
        );
        return;
    };
    ps_set_attempt(
        failed_sig,
        notice_sig,
        attempt_sig,
        PsAttempt::Rate(input, ps_rate_key(&nonce)),
    );
}

fn ps_begin_defaults(
    ctx: Option<String>,
    chart_sig: Signal<String>,
    currency_sig: Signal<String>,
    receivable_sig: Signal<String>,
    revenue_sig: Signal<String>,
    tax_sig: Signal<String>,
    reason_sig: Signal<String>,
    attempt_sig: Signal<Option<PsAttempt>>,
    failed_sig: Signal<Option<SalesError>>,
    notice_sig: Signal<Option<String>>,
) {
    if attempt_sig.read().is_some() {
        return;
    }
    let input = match ps_defaults_input(
        ctx.as_deref(),
        &chart_sig.read(),
        &currency_sig.read(),
        &receivable_sig.read(),
        &revenue_sig.read(),
        &tax_sig.read(),
        &reason_sig.read(),
    ) {
        Ok(held) => held,
        Err(message) => {
            ps_fail(failed_sig, SalesError::Invalid(message));
            return;
        }
    };
    let Some(nonce) = mint_nonce() else {
        ps_fail(
            failed_sig,
            SalesError::Unavailable(SECURE_KEY_TEXT.to_owned()),
        );
        return;
    };
    ps_set_attempt(
        failed_sig,
        notice_sig,
        attempt_sig,
        PsAttempt::Defaults(input, ps_defaults_key(&nonce)),
    );
}

fn ps_begin_decide(
    ctx: Option<String>,
    id: String,
    version: i64,
    action: PsDecide,
    reason_sig: Signal<String>,
    attempt_sig: Signal<Option<PsAttempt>>,
    failed_sig: Signal<Option<SalesError>>,
    notice_sig: Signal<Option<String>>,
) {
    if attempt_sig.read().is_some() {
        return;
    }
    let input = match ps_decide_input(ctx.as_deref(), version, action, &reason_sig.read()) {
        Ok(held) => held,
        Err(message) => {
            ps_fail(failed_sig, SalesError::Invalid(message));
            return;
        }
    };
    let Some(nonce) = mint_nonce() else {
        ps_fail(
            failed_sig,
            SalesError::Unavailable(SECURE_KEY_TEXT.to_owned()),
        );
        return;
    };
    let key = ps_decide_key(&id, action, version, &nonce);
    ps_set_attempt(
        failed_sig,
        notice_sig,
        attempt_sig,
        PsAttempt::Decide(id, input, key),
    );
}

#[allow(clippy::too_many_arguments)]
fn ps_begin_goods(
    ctx: Option<String>,
    expected: Option<GdDefaultRef>,
    reason_sig: Signal<String>,
    chart_sig: Signal<String>,
    currency_sig: Signal<String>,
    receivable_sig: Signal<String>,
    payable_sig: Signal<String>,
    revenue_sig: Signal<String>,
    inventory_sig: Signal<String>,
    clearing_sig: Signal<String>,
    cogs_sig: Signal<String>,
    input_tax_sig: Signal<String>,
    output_tax_sig: Signal<String>,
    cash_sig: Signal<String>,
    attempt_sig: Signal<Option<PsAttempt>>,
    failed_sig: Signal<Option<SalesError>>,
    notice_sig: Signal<Option<String>>,
) {
    if attempt_sig.read().is_some() {
        return;
    }
    let input = match gd_form_input(
        ctx.as_deref(),
        &reason_sig.read(),
        &chart_sig.read(),
        &currency_sig.read(),
        &receivable_sig.read(),
        &payable_sig.read(),
        &revenue_sig.read(),
        &inventory_sig.read(),
        &clearing_sig.read(),
        &cogs_sig.read(),
        &input_tax_sig.read(),
        &output_tax_sig.read(),
        &cash_sig.read(),
        expected,
    ) {
        Ok(held) => held,
        Err(message) => {
            ps_fail(failed_sig, SalesError::Invalid(message));
            return;
        }
    };
    let Some(nonce) = mint_nonce() else {
        ps_fail(
            failed_sig,
            SalesError::Unavailable(SECURE_KEY_TEXT.to_owned()),
        );
        return;
    };
    ps_set_attempt(
        failed_sig,
        notice_sig,
        attempt_sig,
        PsAttempt::Goods(input, gd_init_key(&nonce)),
    );
}

fn ps_text_field(label: &str, aria: &str, sig: Signal<String>) -> Element {
    let value = sig.read().clone();
    rsx! {
        label { class: "sal-label",
            "{label}"
            input {
                class: "sal-input",
                value: "{value}",
                aria_label: "{aria}",
                oninput: move |e| {
                    let mut s = sig;
                    s.set(e.value());
                },
            }
        }
    }
}

fn ps_rows_view(title: &str, rows: &[Row], empty: &str) -> Element {
    if rows.is_empty() {
        return rsx! {
            h3 { class: "sal-h3", "{title}" }
            p { class: "sal-muted", "{empty}" }
        };
    }
    rsx! {
        h3 { class: "sal-h3", "{title}" }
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
}

fn ps_default_block(item: &PsDefault, picked: Signal<Option<String>>) -> Element {
    let id = item.id.clone();
    let row = ps_default_row(item);
    let lines = ps_default_lines(item);
    rsx! {
        div {
            key: "default-{item.id}",
            button {
                class: "sal-row",
                disabled: ps_default_actions(item).is_empty(),
                aria_label: "Review sales defaults {item.id}",
                onclick: move |_| {
                    let mut s = picked;
                    s.set(Some(id.clone()));
                },
                span {
                    span { class: "sal-row-title", "{ps_status_text(&item.status)}" }
                    span { class: "sal-row-sub", "{row.sub}" }
                }
                span { class: "sal-row-amount", "{row.amount}" }
            }
            for (index, line) in lines.iter().enumerate() {
                p {
                    key: "default-note-{item.id}-{index}",
                    class: "sal-hint",
                    "{line}"
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PostingSettings(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    let scope = scope_key(&holding_slug, &port);
    rsx! {
        PostingSettingsBodyView { key: "{scope}", port: SalPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn PostingSettingsBodyView(port: SalPort, holding_slug: String) -> Element {
    posting_settings_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn posting_settings_body(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    let notice = use_signal(|| None::<String>);
    let first = port.clone();
    let psrun = use_resource(move || {
        let p = first.clone();
        async move { p.posting_view().await }
    });
    let second = port.clone();
    let gdrun = use_resource(move || {
        let p = second.clone();
        async move { p.goods_posting_view().await }
    });
    let attempt = use_signal(|| None::<PsAttempt>);
    let failed = use_signal(|| None::<SalesError>);
    let third = port.clone();
    let cmdrun = use_resource(move || {
        let p = third.clone();
        async move {
            let a = attempt.read().clone();
            match a {
                Some(a) => {
                    let key = a.key().to_owned();
                    let result = match &a {
                        PsAttempt::Chart(input, key) => p.create_ps_chart(input, key).await,
                        PsAttempt::Account(input, key) => p.create_ps_account(input, key).await,
                        PsAttempt::Period(input, key) => p.create_ps_period(input, key).await,
                        PsAttempt::Rate(input, key) => p.confirm_ps_rate(input, key).await,
                        PsAttempt::Defaults(input, key) => p.prepare_ps_defaults(input, key).await,
                        PsAttempt::Decide(id, input, key) => {
                            p.decide_ps_default(id, input, key).await
                        }
                        PsAttempt::Goods(input, key) => p.init_goods_posting(input, key).await,
                    };
                    Some((key, a, result))
                }
                None => None,
            }
        }
    });
    let c_name = use_signal(String::new);
    let c_base = use_signal(|| "THB".to_owned());
    let c_basis = use_signal(|| "IFRS".to_owned());
    let a_chart = use_signal(String::new);
    let a_code = use_signal(String::new);
    let a_name = use_signal(String::new);
    let a_category = use_signal(|| "asset".to_owned());
    let a_currency = use_signal(|| "THB".to_owned());
    let a_control = use_signal(|| "false".to_owned());
    let a_kind = use_signal(|| "none".to_owned());
    let p_name = use_signal(String::new);
    let p_start = use_signal(|| today_text(now_ms().unwrap_or_default()).unwrap_or_default());
    let p_end = use_signal(|| today_text(now_ms().unwrap_or_default()).unwrap_or_default());
    let r_currency = use_signal(|| "THB".to_owned());
    let r_date = use_signal(|| today_text(now_ms().unwrap_or_default()).unwrap_or_default());
    let r_quote = use_signal(String::new);
    let r_note = use_signal(String::new);
    let d_chart = use_signal(String::new);
    let d_currency = use_signal(|| "THB".to_owned());
    let d_recv = use_signal(String::new);
    let d_rev = use_signal(String::new);
    let d_tax = use_signal(String::new);
    let d_reason = use_signal(String::new);
    let x_reason = use_signal(String::new);
    let x_picked = use_signal(|| None::<String>);
    let g_reason = use_signal(String::new);
    let g_chart = use_signal(String::new);
    let g_currency = use_signal(|| "THB".to_owned());
    let g_recv = use_signal(String::new);
    let g_pay = use_signal(String::new);
    let g_rev = use_signal(String::new);
    let g_inv = use_signal(String::new);
    let g_clear = use_signal(String::new);
    let g_cogs = use_signal(String::new);
    let g_intax = use_signal(String::new);
    let g_outtax = use_signal(String::new);
    let g_cash = use_signal(String::new);
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let outcome = (*cmdrun.read()).clone();
        let Some(Some((came_key, _came, result))) = outcome else {
            return;
        };
        if came_key != current.key() {
            return;
        }
        match result {
            Ok(receipt) => {
                let text = ps_done_text(&current, &receipt);
                match &current {
                    PsAttempt::Chart(_, _) => {
                        let mut s = c_name;
                        s.set(String::new());
                    }
                    PsAttempt::Account(_, _) => {
                        let mut s = a_code;
                        s.set(String::new());
                        let mut s = a_name;
                        s.set(String::new());
                    }
                    PsAttempt::Period(_, _) => {
                        let mut s = p_name;
                        s.set(String::new());
                    }
                    PsAttempt::Rate(_, _) => {
                        let mut s = r_quote;
                        s.set(String::new());
                        let mut s = r_note;
                        s.set(String::new());
                    }
                    PsAttempt::Defaults(_, _) => {
                        let mut s = d_reason;
                        s.set(String::new());
                    }
                    PsAttempt::Decide(_, _, _) => {
                        let mut s = x_reason;
                        s.set(String::new());
                        let mut s = x_picked;
                        s.set(None);
                    }
                    PsAttempt::Goods(_, _) => {
                        let mut s = g_reason;
                        s.set(String::new());
                    }
                }
                let mut a = attempt;
                a.set(None);
                let mut f = failed;
                f.set(None);
                let mut m = notice;
                m.set(Some(text));
                let mut v = psrun;
                v.restart();
                let mut v = gdrun;
                v.restart();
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
    let got_ps = psrun.read();
    let ready_ps = match &*got_ps {
        Some(Ok(held)) => Some(held.clone()),
        _ => None,
    };
    let ps_waiting = got_ps.is_none();
    let ps_error = match &*got_ps {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    drop(got_ps);
    let got_gd = gdrun.read();
    let ready_gd = match &*got_gd {
        Some(Ok(held)) => Some(held.clone()),
        _ => None,
    };
    let gd_waiting = got_gd.is_none();
    let gd_error = match &*got_gd {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    drop(got_gd);
    let ps_ctx = ready_ps.as_ref().and_then(|held| held.context_key.clone());
    let gd_ctx = ready_gd.as_ref().and_then(|held| held.context_key.clone());
    let gd_expected = ready_gd
        .as_ref()
        .and_then(|held| held.expected_sales_defaults.clone());
    let busy = attempt.read().is_some();
    let retry_ps = Callback::new(move |_: ()| {
        let mut v = psrun;
        v.restart();
    });
    let retry_gd = Callback::new(move |_: ()| {
        let mut v = gdrun;
        v.restart();
    });
    let retry_cmd = Callback::new(move |_: ()| {
        let mut f = failed;
        f.set(None);
        if attempt.read().is_some() {
            let mut r = cmdrun;
            r.restart();
        } else {
            let mut v = psrun;
            v.restart();
            let mut v = gdrun;
            v.restart();
        }
    });
    let ctx_chart = ps_ctx.clone();
    let on_chart = Callback::new(move |_: ()| {
        ps_begin_chart(
            ctx_chart.clone(),
            c_name,
            c_base,
            c_basis,
            attempt,
            failed,
            notice,
        );
    });
    let ctx_account = ps_ctx.clone();
    let on_account = Callback::new(move |_: ()| {
        ps_begin_account(
            ctx_account.clone(),
            a_chart,
            a_code,
            a_name,
            a_category,
            a_currency,
            a_control,
            a_kind,
            attempt,
            failed,
            notice,
        );
    });
    let ctx_period = ps_ctx.clone();
    let on_period = Callback::new(move |_: ()| {
        ps_begin_period(
            ctx_period.clone(),
            p_name,
            p_start,
            p_end,
            attempt,
            failed,
            notice,
        );
    });
    let ctx_rate = ps_ctx.clone();
    let on_rate = Callback::new(move |_: ()| {
        ps_begin_rate(
            ctx_rate.clone(),
            r_currency,
            r_date,
            r_quote,
            r_note,
            attempt,
            failed,
            notice,
        );
    });
    let ctx_defaults = ps_ctx.clone();
    let on_defaults = Callback::new(move |_: ()| {
        ps_begin_defaults(
            ctx_defaults.clone(),
            d_chart,
            d_currency,
            d_recv,
            d_rev,
            d_tax,
            d_reason,
            attempt,
            failed,
            notice,
        );
    });
    let decide_view = ready_ps.clone();
    let ctx_decide = ps_ctx.clone();
    let on_approve = Callback::new(move |_: ()| {
        let Some(view) = &decide_view else {
            return;
        };
        let Some(picked) = x_picked.read().clone() else {
            return;
        };
        let Some(item) = view.defaults.iter().find(|held| held.id == picked) else {
            return;
        };
        ps_begin_decide(
            ctx_decide.clone(),
            item.id.clone(),
            item.version,
            PsDecide::Approve,
            x_reason,
            attempt,
            failed,
            notice,
        );
    });
    let decide_view_reject = ready_ps.clone();
    let ctx_decide_reject = ps_ctx.clone();
    let on_reject = Callback::new(move |_: ()| {
        let Some(view) = &decide_view_reject else {
            return;
        };
        let Some(picked) = x_picked.read().clone() else {
            return;
        };
        let Some(item) = view.defaults.iter().find(|held| held.id == picked) else {
            return;
        };
        ps_begin_decide(
            ctx_decide_reject.clone(),
            item.id.clone(),
            item.version,
            PsDecide::Reject,
            x_reason,
            attempt,
            failed,
            notice,
        );
    });
    let ctx_goods = gd_ctx.clone();
    let expected_goods = gd_expected.clone();
    let on_goods = Callback::new(move |_: ()| {
        ps_begin_goods(
            ctx_goods.clone(),
            expected_goods.clone(),
            g_reason,
            g_chart,
            g_currency,
            g_recv,
            g_pay,
            g_rev,
            g_inv,
            g_clear,
            g_cogs,
            g_intax,
            g_outtax,
            g_cash,
            attempt,
            failed,
            notice,
        );
    });
    let top_notice = notice.read().clone();
    let got_failed = failed.read().clone();
    let held = busy && got_failed.as_ref().is_some_and(held_retry);
    let ps_gate = ready_ps.as_ref().and_then(ps_notice);
    let gd_gate = ready_gd.as_ref().and_then(gd_notice);
    let gd_bind = ready_gd.as_ref().and_then(gd_expected_text);
    let reload_gd = Callback::new(move |_: ()| {
        let mut v = gdrun;
        v.restart();
    });
    let can_chart = ready_ps.as_ref().is_some_and(ps_can_chart);
    let can_account = ready_ps.as_ref().is_some_and(ps_can_account);
    let can_period = ready_ps.as_ref().is_some_and(ps_can_period);
    let can_rate = ready_ps.as_ref().is_some_and(ps_can_rate);
    let can_defaults = ready_ps.as_ref().is_some_and(ps_can_defaults);
    let can_goods = ready_gd.as_ref().is_some_and(gd_can_configure);
    let chart_rows = ready_ps.as_ref().map(ps_chart_rows).unwrap_or_default();
    let account_rows = ready_ps.as_ref().map(ps_account_rows).unwrap_or_default();
    let period_rows = ready_ps.as_ref().map(ps_period_rows).unwrap_or_default();
    let rate_rows = ready_ps.as_ref().map(ps_rate_rows).unwrap_or_default();
    let default_rows = ready_ps.as_ref().map(ps_default_rows).unwrap_or_default();
    let reviewable: Vec<PsDefault> = ready_ps
        .as_ref()
        .map(|held| {
            held.defaults
                .iter()
                .filter(|item| !ps_default_actions(item).is_empty())
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let picked_text = x_picked.read().clone();
    let picked_item = ready_ps.as_ref().and_then(|held| {
        picked_text
            .as_ref()
            .and_then(|picked| held.defaults.iter().find(|item| &item.id == picked))
            .cloned()
    });
    let can_approve = picked_item.as_ref().is_some_and(|item| item.can_approve);
    let can_reject = picked_item.as_ref().is_some_and(|item| item.can_reject);
    let preparer_hint = ready_ps.as_ref().is_some_and(|held| {
        held.available
            && !held.can_create_chart
            && !held.can_create_account
            && !held.can_create_period
            && !held.can_confirm_rate
            && !held.can_prepare_defaults
            && held.unavailable_reason.is_none()
    });
    let gd_configured = ready_gd
        .as_ref()
        .and_then(|held| held.configuration.clone());
    let gd_rows = gd_configured
        .as_ref()
        .map(gd_config_rows)
        .unwrap_or_default();
    let a_category_text = a_category.read().clone();
    let a_control_text = a_control.read().clone();
    let a_kind_text = a_kind.read().clone();
    let x_reason_text = x_reason.read().clone();
    let d_reason_text = d_reason.read().clone();
    let g_reason_text = g_reason.read().clone();
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head("Sales posting settings", &holding_slug)}
            section { class: "sal-card", aria_label: "Service Sales posting",
                h2 { class: "sal-h2", "Service Sales posting" }
                p { class: "sal-muted", "Prepare charts, accounts, periods, exchange rates and sales posting defaults here. A different authorized person must approve or reject prepared defaults before documents can use them." }
                if let Some(text) = &top_notice {
                    p { class: "sal-notice", role: "status", "{text}" }
                }
                if busy && got_failed.is_none() {
                    p { class: "sal-muted", role: "status", "Working…" }
                }
                if held {
                    p { class: "sal-hint", "{HELD_TEXT}" }
                }
                if let Some(error) = &got_failed {
                    { fail_block(error, retry_cmd) }
                }
                if ps_waiting {
                    p { class: "sal-muted", "Loading…" }
                }
                if let Some(error) = &ps_error {
                    { fail_block(error, retry_ps) }
                }
                if let Some(held_view) = &ready_ps {
                    if let Some(text) = &ps_gate {
                        p { class: "sal-hint", "{text}" }
                    }
                    if held_view.available {
                        { ps_rows_view("Charts", &chart_rows, "No charts yet.") }
                        { ps_rows_view("Accounts", &account_rows, "No accounts yet.") }
                        { ps_rows_view("Periods", &period_rows, "No periods yet.") }
                        { ps_rows_view("Rates", &rate_rows, "No rates yet.") }
                        h3 { class: "sal-h3", "Sales defaults" }
                        if default_rows.is_empty() {
                            p { class: "sal-muted", "No sales defaults yet." }
                        }
                        div { class: "sal-rows",
                            for item in held_view.defaults.iter() {
                                { ps_default_block(item, x_picked) }
                            }
                        }
                        if !reviewable.is_empty() {
                            if let Some(item) = &picked_item {
                                p { class: "sal-muted", "Reviewing {item.id} · {item.reason}" }
                            }
                            label { class: "sal-label",
                                "Review reason"
                                textarea {
                                    class: "sal-input",
                                    rows: "2",
                                    value: "{x_reason_text}",
                                    aria_label: "Sales defaults review reason",
                                    oninput: move |e| {
                                        let mut s = x_reason;
                                        s.set(e.value());
                                    },
                                }
                            }
                            div { class: "sal-action-row",
                                button {
                                    class: "sal-btn",
                                    disabled: busy || !can_approve,
                                    aria_label: "Approve sales defaults",
                                    onclick: move |_| on_approve.call(()),
                                    "Approve defaults"
                                }
                                button {
                                    class: "sal-btn sal-btn-ghost",
                                    disabled: busy || !can_reject,
                                    aria_label: "Reject sales defaults",
                                    onclick: move |_| on_reject.call(()),
                                    "Reject defaults"
                                }
                            }
                        }
                    }
                    if preparer_hint {
                        p { class: "sal-hint", "An authorized Company Finance preparer can prepare posting references here. Contact your Company administrator for posting setup access." }
                    }
                }
            }
            if can_chart {
                section { class: "sal-card", aria_label: "New chart",
                    h2 { class: "sal-h2", "Add chart" }
                    p { class: "sal-hint", "Your permission is checked again when it is recorded." }
                    { ps_text_field("Chart name", "New chart name", c_name) }
                    { ps_text_field("Base currency", "New chart base currency", c_base) }
                    { ps_text_field("Accounting basis", "New chart accounting basis", c_basis) }
                    div { class: "sal-action-row",
                        button {
                            class: "sal-btn",
                            disabled: busy,
                            aria_label: "Save chart",
                            onclick: move |_| on_chart.call(()),
                            "Save chart"
                        }
                    }
                }
            }
            if can_account {
                section { class: "sal-card", aria_label: "New account",
                    h2 { class: "sal-h2", "Add account" }
                    p { class: "sal-hint", "Your permission is checked again when it is recorded." }
                    { ps_text_field("Chart ID", "New account chart", a_chart) }
                    { ps_text_field("Account code", "New account code", a_code) }
                    { ps_text_field("Account name", "New account name", a_name) }
                    label { class: "sal-label",
                        "Category"
                        select {
                            class: "sal-input",
                            value: "{a_category_text}",
                            aria_label: "New account category",
                            onchange: move |e| {
                                let mut s = a_category;
                                s.set(e.value());
                            },
                            for category in PS_CATEGORIES {
                                option { key: "{category}", value: "{category}", "{category}" }
                            }
                        }
                    }
                    { ps_text_field("Account currency", "New account currency", a_currency) }
                    label { class: "sal-label",
                        "Control account"
                        select {
                            class: "sal-input",
                            value: "{a_control_text}",
                            aria_label: "New account control flag",
                            onchange: move |e| {
                                let mut s = a_control;
                                s.set(e.value());
                            },
                            option { value: "false", "Not a control account" }
                            option { value: "true", "Control account" }
                        }
                    }
                    label { class: "sal-label",
                        "Control kind"
                        select {
                            class: "sal-input",
                            value: "{a_kind_text}",
                            aria_label: "New account control kind",
                            onchange: move |e| {
                                let mut s = a_kind;
                                s.set(e.value());
                            },
                            for kind in PS_CONTROL_KINDS {
                                option { key: "{kind}", value: "{kind}", "{kind}" }
                            }
                        }
                    }
                    div { class: "sal-action-row",
                        button {
                            class: "sal-btn",
                            disabled: busy,
                            aria_label: "Save account",
                            onclick: move |_| on_account.call(()),
                            "Save account"
                        }
                    }
                }
            }
            if can_period {
                section { class: "sal-card", aria_label: "New period",
                    h2 { class: "sal-h2", "Add period" }
                    p { class: "sal-hint", "Your permission is checked again when it is recorded." }
                    { ps_text_field("Period name", "New period name", p_name) }
                    { ps_text_field("Start date", "New period start date", p_start) }
                    { ps_text_field("End date", "New period end date", p_end) }
                    div { class: "sal-action-row",
                        button {
                            class: "sal-btn",
                            disabled: busy,
                            aria_label: "Save period",
                            onclick: move |_| on_period.call(()),
                            "Save period"
                        }
                    }
                }
            }
            if can_rate {
                section { class: "sal-card", aria_label: "Confirm rate",
                    h2 { class: "sal-h2", "Confirm exchange rate" }
                    p { class: "sal-hint", "Your permission is checked again when it is recorded." }
                    { ps_text_field("Currency", "New rate currency", r_currency) }
                    { ps_text_field("Effective date", "New rate effective date", r_date) }
                    { ps_text_field("Currency per USD", "New rate currency per USD", r_quote) }
                    { ps_text_field("Rate note", "New rate note", r_note) }
                    div { class: "sal-action-row",
                        button {
                            class: "sal-btn",
                            disabled: busy,
                            aria_label: "Confirm rate",
                            onclick: move |_| on_rate.call(()),
                            "Confirm rate"
                        }
                    }
                }
            }
            if can_defaults {
                section { class: "sal-card", aria_label: "Prepare sales defaults",
                    h2 { class: "sal-h2", "Prepare sales defaults" }
                    p { class: "sal-hint", "Your permission is checked again when it is recorded. Another authorized person must approve these defaults." }
                    { ps_text_field("Chart ID", "Sales defaults chart", d_chart) }
                    { ps_text_field("Currency", "Sales defaults currency", d_currency) }
                    { ps_text_field("Receivable account ID", "Sales defaults receivable account", d_recv) }
                    { ps_text_field("Revenue account ID", "Sales defaults revenue account", d_rev) }
                    { ps_text_field("Output VAT account ID", "Sales defaults VAT account", d_tax) }
                    label { class: "sal-label",
                        "Reason"
                        textarea {
                            class: "sal-input",
                            rows: "2",
                            value: "{d_reason_text}",
                            aria_label: "Sales defaults reason",
                            oninput: move |e| {
                                let mut s = d_reason;
                                s.set(e.value());
                            },
                        }
                    }
                    div { class: "sal-action-row",
                        button {
                            class: "sal-btn",
                            disabled: busy,
                            aria_label: "Prepare sales defaults",
                            onclick: move |_| on_defaults.call(()),
                            "Prepare defaults"
                        }
                    }
                }
            }
            section { class: "sal-card", aria_label: "Goods Sales posting",
                h2 { class: "sal-h2", "Goods Sales posting" }
                p { class: "sal-muted", "Initial Goods posting setup only. Choose actual accounts for all posting roles; the saved mapping is read-only." }
                if gd_waiting {
                    p { class: "sal-muted", "Loading…" }
                }
                if let Some(error) = &gd_error {
                    { fail_block(error, retry_gd) }
                }
                if let Some(held_view) = &ready_gd {
                    if let Some(text) = &gd_gate {
                        p { class: "sal-hint", "{text}" }
                    }
                    if let Some(text) = &gd_bind {
                        p { class: "sal-hint", "{text}" }
                    }
                    div { class: "sal-action-row",
                        button {
                            class: "sal-btn sal-btn-ghost",
                            disabled: busy,
                            aria_label: "Reload Goods status and keep draft",
                            onclick: move |_| reload_gd.call(()),
                            "Reload Goods status and keep draft"
                        }
                    }
                    if held_view.configured == Some(true) {
                        p { class: "sal-muted", "Goods posting is configured. The mapping below is read-only." }
                        div { class: "sal-rows",
                            for row in gd_rows {
                                div {
                                    key: "goods-{row.id}",
                                    class: "sal-line",
                                    span {
                                        span { class: "sal-row-title", "{row.title}" }
                                        span { class: "sal-row-sub", "{row.sub}" }
                                    }
                                }
                            }
                        }
                    }
                    if can_goods {
                        { ps_text_field("Chart ID", "Goods posting chart", g_chart) }
                        { ps_text_field("Currency", "Goods posting currency", g_currency) }
                        { ps_text_field("Receivable account ID", "Goods posting receivable account", g_recv) }
                        { ps_text_field("Payable account ID", "Goods posting payable account", g_pay) }
                        { ps_text_field("Revenue account ID", "Goods posting revenue account", g_rev) }
                        { ps_text_field("Inventory account ID", "Goods posting inventory account", g_inv) }
                        { ps_text_field("Clearing account ID", "Goods posting clearing account", g_clear) }
                        { ps_text_field("COGS account ID", "Goods posting COGS account", g_cogs) }
                        { ps_text_field("Input tax account ID", "Goods posting input tax account", g_intax) }
                        { ps_text_field("Output tax account ID", "Goods posting output tax account", g_outtax) }
                        { ps_text_field("Cash account ID", "Goods posting cash account", g_cash) }
                        label { class: "sal-label",
                            "Reason"
                            textarea {
                                class: "sal-input",
                                rows: "2",
                                value: "{g_reason_text}",
                                aria_label: "Goods posting reason",
                                oninput: move |e| {
                                    let mut s = g_reason;
                                    s.set(e.value());
                                },
                            }
                        }
                        div { class: "sal-action-row",
                            button {
                                class: "sal-btn",
                                disabled: busy,
                                aria_label: "Save goods posting setup",
                                onclick: move |_| on_goods.call(()),
                                "Save goods posting setup"
                            }
                        }
                    }
                    if held_view.available && held_view.configured == Some(false) && !can_goods && gd_gate.is_none() {
                        p { class: "sal-hint", "Goods posting cannot be set up from your current role. An authorized Company Finance preparer can complete the initial setup." }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn NotificationSettings(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    let scope = scope_key(&holding_slug, &port);
    rsx! {
        NotificationSettingsBodyView { key: "{scope}", port: SalPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn NotificationSettingsBodyView(port: SalPort, holding_slug: String) -> Element {
    notification_settings_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn notification_settings_body(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    let notice = use_signal(|| None::<String>);
    let s_version = use_signal(|| "0".to_owned());
    let s_adapter = use_signal(|| "disabled".to_owned());
    let s_attempt = use_signal(|| None::<CnSetAttempt>);
    let s_failed = use_signal(|| None::<SalesError>);
    let first = port.clone();
    let setrun = use_resource(move || {
        let p = first.clone();
        async move {
            let a = s_attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.update_notification_settings(a.version, a.adapter, &a.key)
                        .await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = s_attempt.read().clone() else {
            return;
        };
        let outcome = (*setrun.read()).clone();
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
                m.set(Some(cn_settings_done_text(&receipt)));
                let mut v = s_version;
                v.set(receipt.version.to_string());
                let mut ad = s_adapter;
                ad.set(receipt.adapter.as_str().to_owned());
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
    let failed = s_failed.read().clone();
    let held = busy && failed.as_ref().is_some_and(held_retry);
    let version_text = s_version.read().clone();
    let adapter_text = s_adapter.read().clone();
    let top_notice = notice.read().clone();
    let on_save = Callback::new(move |_: ()| {
        begin_cn_settings(s_version, s_adapter, s_attempt, s_failed, notice);
    });
    let retry_set = Callback::new(move |_: ()| {
        let mut f = s_failed;
        f.set(None);
        if s_attempt.read().is_some() {
            let mut t = setrun;
            t.restart();
        }
    });
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head("Customer delivery notifications", &holding_slug)}
            section { class: "sal-card", aria_label: "Customer delivery notifications",
                h2 { class: "sal-h2", "Customer delivery notifications" }
                p { class: "sal-hint", "Disabled sends nothing. Sandbox records a simulated delivery for training. Resend uses the configured live email provider. Only a current Sales approver can save this; your permission is checked again when it is recorded. Use settings version 0 if notifications were never configured; after a save the new version is shown here." }
                if let Some(text) = &top_notice {
                    p { class: "sal-notice", role: "status", "{text}" }
                }
                label { class: "sal-label",
                    "Delivery adapter"
                    select {
                        class: "sal-input",
                        value: "{adapter_text}",
                        aria_label: "Notification delivery adapter",
                        onchange: move |e| {
                            let mut a = s_adapter;
                            a.set(e.value());
                        },
                        option { value: "disabled", "{cn_adapter_text(CnAdapter::Disabled)}" }
                        option { value: "sandbox", "{cn_adapter_text(CnAdapter::Sandbox)}" }
                        option { value: "resend", "{cn_adapter_text(CnAdapter::Resend)}" }
                    }
                }
                label { class: "sal-label",
                    "Current settings version"
                    input {
                        class: "sal-input sal-res-qty",
                        value: "{version_text}",
                        inputmode: "numeric",
                        aria_label: "Current notification settings version",
                        oninput: move |e| {
                            let mut v = s_version;
                            v.set(e.value());
                        },
                    }
                }
                div { class: "sal-action-row",
                    button {
                        class: "sal-btn",
                        disabled: busy,
                        aria_label: "Save notification adapter",
                        onclick: move |_| on_save.call(()),
                        "Save notification adapter"
                    }
                }
                if busy && failed.is_none() {
                    p { class: "sal-muted", role: "status", "Working…" }
                }
                if held {
                    p { class: "sal-hint", "{HELD_TEXT}" }
                }
                if let Some(error) = &failed {
                    { fail_block(error, retry_set) }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn NotificationRecord(port: Arc<dyn SalesPort>, holding_slug: String, id: String) -> Element {
    let scope = format!("{}\u{1f}{id}", scope_key(&holding_slug, &port));
    rsx! {
        NotificationRecordBodyView { key: "{scope}", port: SalPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn NotificationRecordBodyView(port: SalPort, holding_slug: String, id: String) -> Element {
    notification_record_body(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn notification_record_body(port: Arc<dyn SalesPort>, holding_slug: String, id: String) -> Element {
    let r_notice = use_signal(|| None::<String>);
    let x_notice = use_signal(|| None::<String>);
    let r_version = use_signal(|| "1".to_owned());
    let x_version = use_signal(|| "1".to_owned());
    let x_attempt_id = use_signal(String::new);
    let x_reason = use_signal(String::new);
    let r_attempt = use_signal(|| None::<CnRetryAttempt>);
    let r_failed = use_signal(|| None::<SalesError>);
    let x_attempt = use_signal(|| None::<CnReconAttempt>);
    let x_failed = use_signal(|| None::<SalesError>);
    let first = port.clone();
    let rrun = use_resource(move || {
        let p = first.clone();
        async move {
            let a = r_attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.retry_notification(&a.id, a.version, &a.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = r_attempt.read().clone() else {
            return;
        };
        let outcome = (*rrun.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = r_attempt;
                a.set(None);
                let mut f = r_failed;
                f.set(None);
                let mut m = r_notice;
                m.set(Some(cn_retry_done_text(&receipt)));
                let mut v = r_version;
                v.set(receipt.version.to_string());
            }
            Err(error) => {
                if !held_retry(&error) {
                    let mut a = r_attempt;
                    a.set(None);
                }
                let mut f = r_failed;
                f.set(Some(error));
            }
        }
    });
    let second = port.clone();
    let xrun = use_resource(move || {
        let p = second.clone();
        async move {
            let a = x_attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.reconcile_notification(&a.id, a.version, &a.attempt_id, &a.reason, &a.key)
                        .await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = x_attempt.read().clone() else {
            return;
        };
        let outcome = (*xrun.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = x_attempt;
                a.set(None);
                let mut f = x_failed;
                f.set(None);
                let mut m = x_notice;
                m.set(Some(cn_reconcile_done_text(&receipt)));
                let mut v = x_version;
                v.set(receipt.version.to_string());
                let mut t = x_attempt_id;
                t.set(String::new());
                let mut s = x_reason;
                s.set(String::new());
            }
            Err(error) => {
                if !held_retry(&error) {
                    let mut a = x_attempt;
                    a.set(None);
                }
                let mut f = x_failed;
                f.set(Some(error));
            }
        }
    });
    let r_busy = r_attempt.read().is_some();
    let x_busy = x_attempt.read().is_some();
    let any_busy = r_busy || x_busy;
    let r_err = r_failed.read().clone();
    let x_err = x_failed.read().clone();
    let r_held = r_busy && r_err.as_ref().is_some_and(held_retry);
    let x_held = x_busy && x_err.as_ref().is_some_and(held_retry);
    let r_version_text = r_version.read().clone();
    let x_version_text = x_version.read().clone();
    let x_attempt_text = x_attempt_id.read().clone();
    let x_reason_text = x_reason.read().clone();
    let r_top = r_notice.read().clone();
    let x_top = x_notice.read().clone();
    let retry_id = id.clone();
    let on_retry = Callback::new(move |_: ()| {
        begin_cn_retry(r_version, r_attempt, r_failed, r_notice, &retry_id);
    });
    let recon_id = id.clone();
    let on_recon = Callback::new(move |_: ()| {
        begin_cn_reconcile(
            x_version,
            x_attempt_id,
            x_reason,
            x_attempt,
            x_failed,
            x_notice,
            &recon_id,
        );
    });
    let retry_retry = Callback::new(move |_: ()| {
        let mut f = r_failed;
        f.set(None);
        if r_attempt.read().is_some() {
            let mut t = rrun;
            t.restart();
        }
    });
    let retry_recon = Callback::new(move |_: ()| {
        let mut f = x_failed;
        f.set(None);
        if x_attempt.read().is_some() {
            let mut t = xrun;
            t.restart();
        }
    });
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head("Customer notification", &holding_slug)}
            section { class: "sal-card", aria_label: "Retry customer notification",
                h2 { class: "sal-h2", "Customer notification {id}" }
                p { class: "sal-hint", "Only a failed customer notification can be retried. A current Sales user who can send customer notices can retry it; your permission is checked again when it is recorded. Use the notification's current version; after a retry the new version is shown here." }
                if let Some(text) = &r_top {
                    p { class: "sal-notice", role: "status", "{text}" }
                }
                label { class: "sal-label",
                    "Current notification version"
                    input {
                        class: "sal-input sal-res-qty",
                        value: "{r_version_text}",
                        inputmode: "numeric",
                        aria_label: "Current customer notification version for retry",
                        oninput: move |e| {
                            let mut v = r_version;
                            v.set(e.value());
                        },
                    }
                }
                div { class: "sal-action-row",
                    button {
                        class: "sal-btn",
                        disabled: any_busy,
                        aria_label: "Retry customer notification",
                        onclick: move |_| on_retry.call(()),
                        "Retry customer notification"
                    }
                }
                if r_busy && r_err.is_none() {
                    p { class: "sal-muted", role: "status", "Working…" }
                }
                if r_held {
                    p { class: "sal-hint", "{HELD_TEXT}" }
                }
                if let Some(error) = &r_err {
                    { fail_block(error, retry_retry) }
                }
            }
            section { class: "sal-card", aria_label: "Reconcile customer notification",
                h2 { class: "sal-h2", "Reconcile uncertain attempt" }
                p { class: "sal-hint", "Only a different current Sales approver than the user who queued or authorized the original attempt can reconcile it, after checking the actual provider message. Use the exact provider attempt id and the notification's current version; the recorded outcome is sent or cancelled." }
                if let Some(text) = &x_top {
                    p { class: "sal-notice", role: "status", "{text}" }
                }
                label { class: "sal-label",
                    "Current notification version"
                    input {
                        class: "sal-input sal-res-qty",
                        value: "{x_version_text}",
                        inputmode: "numeric",
                        aria_label: "Current customer notification version for reconciliation",
                        oninput: move |e| {
                            let mut v = x_version;
                            v.set(e.value());
                        },
                    }
                }
                label { class: "sal-label",
                    "Provider attempt id"
                    input {
                        class: "sal-input",
                        value: "{x_attempt_text}",
                        aria_label: "Provider attempt id",
                        placeholder: "Exact attempt id from the original send",
                        oninput: move |e| {
                            let mut t = x_attempt_id;
                            t.set(e.value());
                        },
                    }
                }
                label { class: "sal-label",
                    "Review reason"
                    input {
                        class: "sal-input",
                        value: "{x_reason_text}",
                        aria_label: "Reconciliation review reason",
                        placeholder: "What the provider record confirms",
                        oninput: move |e| {
                            let mut s = x_reason;
                            s.set(e.value());
                        },
                    }
                }
                div { class: "sal-action-row",
                    button {
                        class: "sal-btn",
                        disabled: any_busy,
                        aria_label: "Reconcile customer notification",
                        onclick: move |_| on_recon.call(()),
                        "Reconcile customer notification"
                    }
                }
                if x_busy && x_err.is_none() {
                    p { class: "sal-muted", role: "status", "Working…" }
                }
                if x_held {
                    p { class: "sal-hint", "{HELD_TEXT}" }
                }
                if let Some(error) = &x_err {
                    { fail_block(error, retry_recon) }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn SalesReturns(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    let scope = scope_key(&holding_slug, &port);
    rsx! {
        SalesReturnsBodyView { key: "{scope}", port: SalPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn SalesReturnsBodyView(port: SalPort, holding_slug: String) -> Element {
    sales_returns_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn sales_returns_body(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    let q_notice = use_signal(|| None::<String>);
    let q_ful = use_signal(String::new);
    let q_ver = use_signal(|| "1".to_owned());
    let q_date = use_signal(|| now_ms().and_then(today_text).unwrap_or_default());
    let q_reason = use_signal(String::new);
    let q_line = use_signal(String::new);
    let q_qty = use_signal(String::new);
    let q_goods = use_signal(|| "goods".to_owned());
    let q_cond = use_signal(|| "unknown".to_owned());
    let q_note = use_signal(String::new);
    let q_qual = use_signal(String::new);
    let q_lot = use_signal(String::new);
    let q_lot_qty = use_signal(String::new);
    let q_attempt = use_signal(|| None::<RtReqAttempt>);
    let q_failed = use_signal(|| None::<SalesError>);
    let d_notice = use_signal(|| None::<String>);
    let d_id = use_signal(String::new);
    let d_ver = use_signal(|| "1".to_owned());
    let d_reason = use_signal(String::new);
    let d_attempt = use_signal(|| None::<RtDecideAttempt>);
    let d_failed = use_signal(|| None::<SalesError>);
    let c_notice = use_signal(|| None::<String>);
    let c_id = use_signal(String::new);
    let c_ver = use_signal(|| "1".to_owned());
    let c_gain = use_signal(String::new);
    let c_loss = use_signal(String::new);
    let c_attempt = use_signal(|| None::<RtCompleteAttempt>);
    let c_failed = use_signal(|| None::<SalesError>);
    let rl_order = use_signal(String::new);
    let rl_req = use_signal(|| None::<String>);
    let rl_pending = use_signal(|| false);
    let rl_failed = use_signal(|| None::<SalesError>);
    let rl_lines = use_signal(|| None::<Vec<RtLine>>);
    let rl_picked = use_signal(|| None::<String>);
    let first = port.clone();
    let qrun = use_resource(move || {
        let p = first.clone();
        async move {
            let a = q_attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.request_return(&a.fulfillment_id, &a.input, &a.key).await,
                )),
                None => None,
            }
        }
    });
    let second = port.clone();
    let drun = use_resource(move || {
        let p = second.clone();
        async move {
            let a = d_attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.decide_return(&a.id, a.act, a.version, &a.reason, &a.key)
                        .await,
                )),
                None => None,
            }
        }
    });
    let third = port.clone();
    let crun = use_resource(move || {
        let p = third.clone();
        async move {
            let a = c_attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.complete_return(
                        &a.id,
                        a.version,
                        a.fx_gain_account_id.as_deref(),
                        a.fx_loss_account_id.as_deref(),
                        &a.key,
                    )
                    .await,
                )),
                None => None,
            }
        }
    });
    let fourth = port.clone();
    let rlrun = use_resource(move || {
        let p = fourth.clone();
        async move {
            match rl_req.read().clone() {
                Some(order_id) => Some((order_id.clone(), p.return_lines(&order_id).await)),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(want) = rl_req.read().clone() else {
            return;
        };
        let outcome = (*rlrun.read()).clone();
        let Some(Some((came_id, result))) = outcome else {
            return;
        };
        if came_id != want {
            return;
        }
        match result {
            Ok(lines) => {
                let mut held = rl_lines;
                held.set(Some(lines));
                let mut e = rl_failed;
                e.set(None);
                let mut pending = rl_pending;
                pending.set(false);
            }
            Err(error) => {
                let mut e = rl_failed;
                e.set(Some(error));
                let mut pending = rl_pending;
                pending.set(false);
            }
        }
    });
    use_effect(move || {
        let Some(current) = q_attempt.read().clone() else {
            return;
        };
        let outcome = (*qrun.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = q_attempt;
                a.set(None);
                let mut f = q_failed;
                f.set(None);
                let mut m = q_notice;
                m.set(Some(rt_request_done_text(&receipt)));
                let mut di = d_id;
                di.set(receipt.id.clone());
                let mut dv = d_ver;
                dv.set(receipt.version.to_string());
                let mut ci = c_id;
                ci.set(receipt.id.clone());
                let mut cv = c_ver;
                cv.set(receipt.version.to_string());
                if rl_req.read().is_some() {
                    let mut t = rlrun;
                    t.restart();
                }
            }
            Err(error) => {
                if !held_retry(&error) {
                    let mut a = q_attempt;
                    a.set(None);
                }
                let mut f = q_failed;
                f.set(Some(error));
            }
        }
    });
    use_effect(move || {
        let Some(current) = d_attempt.read().clone() else {
            return;
        };
        let outcome = (*drun.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = d_attempt;
                a.set(None);
                let mut f = d_failed;
                f.set(None);
                let mut m = d_notice;
                m.set(Some(rt_decide_done_text(&receipt)));
                let mut ci = c_id;
                ci.set(receipt.id.clone());
                let mut cv = c_ver;
                cv.set(receipt.version.to_string());
            }
            Err(error) => {
                if !held_retry(&error) {
                    let mut a = d_attempt;
                    a.set(None);
                }
                let mut f = d_failed;
                f.set(Some(error));
            }
        }
    });
    use_effect(move || {
        let Some(current) = c_attempt.read().clone() else {
            return;
        };
        let outcome = (*crun.read()).clone();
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
                let mut m = c_notice;
                m.set(Some(rt_complete_done_text(&receipt)));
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
    let q_busy = q_attempt.read().is_some();
    let d_busy = d_attempt.read().is_some();
    let c_busy = c_attempt.read().is_some();
    let any_busy = q_busy || d_busy || c_busy;
    let q_err = q_failed.read().clone();
    let d_err = d_failed.read().clone();
    let c_err = c_failed.read().clone();
    let q_held = q_busy && q_err.as_ref().is_some_and(held_retry);
    let d_held = d_busy && d_err.as_ref().is_some_and(held_retry);
    let c_held = c_busy && c_err.as_ref().is_some_and(held_retry);
    let q_top = q_notice.read().clone();
    let d_top = d_notice.read().clone();
    let c_top = c_notice.read().clone();
    let q_ful_text = q_ful.read().clone();
    let q_ver_text = q_ver.read().clone();
    let q_date_text = q_date.read().clone();
    let q_reason_text = q_reason.read().clone();
    let q_line_text = q_line.read().clone();
    let q_qty_text = q_qty.read().clone();
    let q_goods_text = q_goods.read().clone();
    let q_cond_text = q_cond.read().clone();
    let q_note_text = q_note.read().clone();
    let q_qual_text = q_qual.read().clone();
    let q_lot_text = q_lot.read().clone();
    let q_lot_qty_text = q_lot_qty.read().clone();
    let d_id_text = d_id.read().clone();
    let d_ver_text = d_ver.read().clone();
    let d_reason_text = d_reason.read().clone();
    let c_id_text = c_id.read().clone();
    let c_ver_text = c_ver.read().clone();
    let c_gain_text = c_gain.read().clone();
    let c_loss_text = c_loss.read().clone();
    let rl_loading = *rl_pending.read();
    let rl_err = rl_failed.read().clone();
    let rl_order_text = rl_order.read().clone();
    let rl_held_lines = rl_lines.read().clone();
    let rl_picked_text = rl_picked.read().clone();
    let on_request = Callback::new(move |_: ()| {
        begin_rt_request(
            q_ful, q_ver, q_date, q_reason, q_line, q_qty, q_goods, q_cond, q_note, q_qual, q_lot,
            q_lot_qty, q_attempt, q_failed, q_notice,
        );
    });
    let on_approve = Callback::new(move |_: ()| {
        begin_rt_decide(
            RtAct::Approve,
            d_id,
            d_ver,
            d_reason,
            d_attempt,
            d_failed,
            d_notice,
        );
    });
    let on_reject = Callback::new(move |_: ()| {
        begin_rt_decide(
            RtAct::Reject,
            d_id,
            d_ver,
            d_reason,
            d_attempt,
            d_failed,
            d_notice,
        );
    });
    let on_complete = Callback::new(move |_: ()| {
        begin_rt_complete(c_id, c_ver, c_gain, c_loss, c_attempt, c_failed, c_notice);
    });
    let retry_q = Callback::new(move |_: ()| {
        let mut f = q_failed;
        f.set(None);
        if q_attempt.read().is_some() {
            let mut t = qrun;
            t.restart();
        }
    });
    let retry_d = Callback::new(move |_: ()| {
        let mut f = d_failed;
        f.set(None);
        if d_attempt.read().is_some() {
            let mut t = drun;
            t.restart();
        }
    });
    let retry_c = Callback::new(move |_: ()| {
        let mut f = c_failed;
        f.set(None);
        if c_attempt.read().is_some() {
            let mut t = crun;
            t.restart();
        }
    });
    let on_load_rl = Callback::new(move |_: ()| match rt_order_input(&rl_order.read()) {
        Ok(order_id) => {
            let mut held = rl_lines;
            held.set(None);
            let mut picked = rl_picked;
            picked.set(None);
            let mut e = rl_failed;
            e.set(None);
            let mut pending = rl_pending;
            pending.set(true);
            let mut req = rl_req;
            req.set(Some(order_id));
            let mut t = rlrun;
            t.restart();
        }
        Err(message) => {
            let mut e = rl_failed;
            e.set(Some(SalesError::Invalid(message)));
        }
    });
    let retry_rl = Callback::new(move |_: ()| {
        let mut e = rl_failed;
        e.set(None);
        if rl_req.read().is_some() {
            let mut pending = rl_pending;
            pending.set(true);
            let mut t = rlrun;
            t.restart();
        }
    });
    let rl_rows: Vec<(RtLine, Callback<()>)> = rl_held_lines
        .clone()
        .map(|lines| {
            lines
                .into_iter()
                .map(|line| {
                    let shown = line.clone();
                    let on_pick = Callback::new(move |_: ()| {
                        let notice = format!(
                            "Line {} from fulfillment {} — quantity set to the remaining {}. Enter the current fulfillment version, date and reason, then request the return.",
                            line.sku,
                            line.fulfillment_id,
                            qty_text(rt_remaining_milli(&line))
                        );
                        let mut picked = rl_picked;
                        picked.set(Some(notice));
                        let mut f = q_ful;
                        f.set(line.fulfillment_id.clone());
                        let mut l = q_line;
                        l.set(line.id.clone());
                        let mut q = q_qty;
                        q.set(qty_text(rt_remaining_milli(&line)));
                        let mut g = q_goods;
                        g.set(
                            if rt_line_goods(&line) {
                                "goods"
                            } else {
                                "service"
                            }
                            .to_owned(),
                        );
                    });
                    (shown, on_pick)
                })
                .collect()
        })
        .unwrap_or_default();
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head("Customer returns", &holding_slug)}
            section { class: "sal-card", aria_label: "Request customer return",
                h2 { class: "sal-h2", "Request a customer return" }
                p { class: "sal-hint", "Load the fulfilled lines for a sales order to fill the fulfillment, line, kind and remaining quantity below, or enter them by hand. Use the fulfillment ID and line ID from the invoiced delivery, with its current version. The related invoice must be posted before a return can be requested. A current Sales user who can sell can request the return; your permission is checked again when it is recorded. For tracked goods enter the lot or serial from the original fulfillment — its quantity must equal the returned quantity. Goods also need a condition note and a Quality review date on or after the return date." }
                label { class: "sal-label",
                    "Sales order ID"
                    input {
                        class: "sal-input",
                        value: "{rl_order_text}",
                        aria_label: "Sales order ID for fulfilled lines",
                        oninput: move |e| {
                            let mut s = rl_order;
                            s.set(e.value());
                        },
                    }
                }
                div { class: "sal-action-row",
                    button {
                        class: "sal-btn sal-btn-ghost",
                        disabled: rl_loading || any_busy,
                        aria_label: "Load fulfilled lines",
                        onclick: move |_| on_load_rl.call(()),
                        "Load fulfilled lines"
                    }
                }
                if rl_loading {
                    p { class: "sal-muted", role: "status", "Working…" }
                }
                if !rl_loading {
                    if let Some(error) = &rl_err {
                        { fail_block(error, retry_rl) }
                    }
                }
                if let Some(text) = &rl_picked_text {
                    p { class: "sal-notice", role: "status", "{text}" }
                }
                if let Some(lines) = &rl_held_lines {
                    if lines.is_empty() {
                        p { class: "sal-hint", "No fulfilled lines were found for this order in this company. Return entry below stays available for a delivery recorded elsewhere." }
                    }
                    for (line, on_pick) in rl_rows.clone() {
                        div { class: "sal-action-row",
                            p { class: "sal-hint", "{rt_line_row(&line).title} — {rt_line_row(&line).sub} — remaining {rt_line_row(&line).amount}" }
                            if rt_remaining_milli(&line) > 0 {
                                button {
                                    class: "sal-btn sal-btn-ghost",
                                    disabled: any_busy,
                                    aria_label: "Use fulfilled line {line.sku}",
                                    onclick: move |_| on_pick.call(()),
                                    "Use this line"
                                }
                            }
                            if rt_remaining_milli(&line) == 0 {
                                p { class: "sal-muted", "Fully returned" }
                            }
                        }
                    }
                }
                if let Some(text) = &q_top {
                    p { class: "sal-notice", role: "status", "{text}" }
                }
                label { class: "sal-label",
                    "Invoiced fulfillment ID"
                    input {
                        class: "sal-input",
                        value: "{q_ful_text}",
                        aria_label: "Invoiced fulfillment ID",
                        oninput: move |e| {
                            let mut s = q_ful;
                            s.set(e.value());
                        },
                    }
                }
                label { class: "sal-label",
                    "Current fulfillment version"
                    input {
                        class: "sal-input sal-res-qty",
                        value: "{q_ver_text}",
                        inputmode: "numeric",
                        aria_label: "Current fulfillment version",
                        oninput: move |e| {
                            let mut s = q_ver;
                            s.set(e.value());
                        },
                    }
                }
                label { class: "sal-label",
                    "Return date"
                    input {
                        class: "sal-input",
                        value: "{q_date_text}",
                        aria_label: "Return date",
                        placeholder: "YYYY-MM-DD",
                        oninput: move |e| {
                            let mut s = q_date;
                            s.set(e.value());
                        },
                    }
                }
                label { class: "sal-label",
                    "Return reason"
                    input {
                        class: "sal-input",
                        value: "{q_reason_text}",
                        aria_label: "Return reason",
                        oninput: move |e| {
                            let mut s = q_reason;
                            s.set(e.value());
                        },
                    }
                }
                label { class: "sal-label",
                    "Fulfillment line ID"
                    input {
                        class: "sal-input",
                        value: "{q_line_text}",
                        aria_label: "Fulfillment line ID",
                        oninput: move |e| {
                            let mut s = q_line;
                            s.set(e.value());
                        },
                    }
                }
                label { class: "sal-label",
                    "Quantity to return"
                    input {
                        class: "sal-input",
                        value: "{q_qty_text}",
                        aria_label: "Quantity to return",
                        oninput: move |e| {
                            let mut s = q_qty;
                            s.set(e.value());
                        },
                    }
                }
                label { class: "sal-label",
                    "Returned item kind"
                    select {
                        class: "sal-input",
                        value: "{q_goods_text}",
                        aria_label: "Returned item kind",
                        onchange: move |e| {
                            let mut s = q_goods;
                            s.set(e.value());
                        },
                        option { value: "goods", "Goods — Quality review required" }
                        option { value: "service", "Service" }
                    }
                }
                label { class: "sal-label",
                    "Item condition"
                    select {
                        class: "sal-input",
                        value: "{q_cond_text}",
                        aria_label: "Returned item condition",
                        onchange: move |e| {
                            let mut s = q_cond;
                            s.set(e.value());
                        },
                        for condition in RT_CONDITIONS {
                            option { key: "{condition}", value: "{condition}", "{rt_condition_text(condition)}" }
                        }
                    }
                }
                label { class: "sal-label",
                    "Condition note"
                    input {
                        class: "sal-input",
                        value: "{q_note_text}",
                        aria_label: "Returned item condition note",
                        oninput: move |e| {
                            let mut s = q_note;
                            s.set(e.value());
                        },
                    }
                }
                label { class: "sal-label",
                    "Quality review date"
                    input {
                        class: "sal-input",
                        value: "{q_qual_text}",
                        aria_label: "Quality review date",
                        placeholder: "YYYY-MM-DD",
                        oninput: move |e| {
                            let mut s = q_qual;
                            s.set(e.value());
                        },
                    }
                }
                label { class: "sal-label",
                    "Lot or serial ID (optional)"
                    input {
                        class: "sal-input",
                        value: "{q_lot_text}",
                        aria_label: "Returned lot or serial ID",
                        oninput: move |e| {
                            let mut s = q_lot;
                            s.set(e.value());
                        },
                    }
                }
                label { class: "sal-label",
                    "Lot quantity (optional)"
                    input {
                        class: "sal-input",
                        value: "{q_lot_qty_text}",
                        aria_label: "Returned lot quantity",
                        oninput: move |e| {
                            let mut s = q_lot_qty;
                            s.set(e.value());
                        },
                    }
                }
                div { class: "sal-action-row",
                    button {
                        class: "sal-btn",
                        disabled: any_busy,
                        aria_label: "Request customer return",
                        onclick: move |_| on_request.call(()),
                        "Request return"
                    }
                }
                if q_busy && q_err.is_none() {
                    p { class: "sal-muted", role: "status", "Working…" }
                }
                if q_held {
                    p { class: "sal-hint", "{HELD_TEXT}" }
                }
                if let Some(error) = &q_err {
                    { fail_block(error, retry_q) }
                }
            }
            section { class: "sal-card", aria_label: "Decide customer return",
                h2 { class: "sal-h2", "Decide a customer return" }
                p { class: "sal-hint", "Only a different current Sales approver than the person who requested the return can approve or reject it. Approving posts the stock and credit journals for this return. Use the return's current version; after a decision the new version is shown here and copied to Complete." }
                if let Some(text) = &d_top {
                    p { class: "sal-notice", role: "status", "{text}" }
                }
                label { class: "sal-label",
                    "Customer return ID"
                    input {
                        class: "sal-input",
                        value: "{d_id_text}",
                        aria_label: "Customer return ID for decision",
                        oninput: move |e| {
                            let mut s = d_id;
                            s.set(e.value());
                        },
                    }
                }
                label { class: "sal-label",
                    "Current return version"
                    input {
                        class: "sal-input sal-res-qty",
                        value: "{d_ver_text}",
                        inputmode: "numeric",
                        aria_label: "Current customer return version for decision",
                        oninput: move |e| {
                            let mut s = d_ver;
                            s.set(e.value());
                        },
                    }
                }
                label { class: "sal-label",
                    "Decision reason"
                    input {
                        class: "sal-input",
                        value: "{d_reason_text}",
                        aria_label: "Customer return decision reason",
                        oninput: move |e| {
                            let mut s = d_reason;
                            s.set(e.value());
                        },
                    }
                }
                div { class: "sal-action-row",
                    button {
                        class: "sal-btn",
                        disabled: any_busy,
                        aria_label: "Approve customer return",
                        onclick: move |_| on_approve.call(()),
                        "Approve return"
                    }
                    button {
                        class: "sal-btn sal-btn-ghost",
                        disabled: any_busy,
                        aria_label: "Reject customer return",
                        onclick: move |_| on_reject.call(()),
                        "Reject return"
                    }
                }
                if d_busy && d_err.is_none() {
                    p { class: "sal-muted", role: "status", "Working…" }
                }
                if d_held {
                    p { class: "sal-hint", "{HELD_TEXT}" }
                }
                if let Some(error) = &d_err {
                    { fail_block(error, retry_d) }
                }
            }
            section { class: "sal-card", aria_label: "Complete customer return",
                h2 { class: "sal-h2", "Complete a customer return" }
                p { class: "sal-hint", "Only a different finance approver than the person who requested the return can complete it and post the credit note. Enter FX gain or loss accounts only when completion reports an exchange difference. Use the return's current version." }
                if let Some(text) = &c_top {
                    p { class: "sal-notice", role: "status", "{text}" }
                }
                label { class: "sal-label",
                    "Customer return ID"
                    input {
                        class: "sal-input",
                        value: "{c_id_text}",
                        aria_label: "Customer return ID for completion",
                        oninput: move |e| {
                            let mut s = c_id;
                            s.set(e.value());
                        },
                    }
                }
                label { class: "sal-label",
                    "Current return version"
                    input {
                        class: "sal-input sal-res-qty",
                        value: "{c_ver_text}",
                        inputmode: "numeric",
                        aria_label: "Current customer return version for completion",
                        oninput: move |e| {
                            let mut s = c_ver;
                            s.set(e.value());
                        },
                    }
                }
                label { class: "sal-label",
                    "FX gain account ID (optional)"
                    input {
                        class: "sal-input",
                        value: "{c_gain_text}",
                        aria_label: "FX gain account ID",
                        oninput: move |e| {
                            let mut s = c_gain;
                            s.set(e.value());
                        },
                    }
                }
                label { class: "sal-label",
                    "FX loss account ID (optional)"
                    input {
                        class: "sal-input",
                        value: "{c_loss_text}",
                        aria_label: "FX loss account ID",
                        oninput: move |e| {
                            let mut s = c_loss;
                            s.set(e.value());
                        },
                    }
                }
                div { class: "sal-action-row",
                    button {
                        class: "sal-btn",
                        disabled: any_busy,
                        aria_label: "Complete customer return",
                        onclick: move |_| on_complete.call(()),
                        "Complete return"
                    }
                }
                if c_busy && c_err.is_none() {
                    p { class: "sal-muted", role: "status", "Working…" }
                }
                if c_held {
                    p { class: "sal-hint", "{HELD_TEXT}" }
                }
                if let Some(error) = &c_err {
                    { fail_block(error, retry_c) }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn InvoiceSettlement(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    let scope = scope_key(&holding_slug, &port);
    rsx! {
        InvoiceSettlementBodyView { key: "{scope}", port: SalPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn InvoiceSettlementBodyView(port: SalPort, holding_slug: String) -> Element {
    invoice_settlement_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn invoice_settlement_body(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    let load_text = use_signal(String::new);
    let load_req = use_signal(|| None::<String>);
    let load_pending = use_signal(|| false);
    let load_missing = use_signal(|| false);
    let load_failed = use_signal(|| None::<SalesError>);
    let facts = use_signal(|| None::<StInvoice>);
    let s_notice = use_signal(|| None::<String>);
    let s_ver = use_signal(String::new);
    let first = port.clone();
    let loadrun = use_resource(move || {
        let p = first.clone();
        async move {
            match load_req.read().clone() {
                Some(id) => Some((id.clone(), p.invoice_facts(&id).await)),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(want) = load_req.read().clone() else {
            return;
        };
        let outcome = (*loadrun.read()).clone();
        let Some(Some((came_id, result))) = outcome else {
            return;
        };
        if came_id != want {
            return;
        }
        match result {
            Ok(Some(held)) => {
                let version = held.version.to_string();
                let mut f = facts;
                f.set(Some(held));
                let mut v = s_ver;
                v.set(version);
                let mut m = load_missing;
                m.set(false);
                let mut e = load_failed;
                e.set(None);
                let mut pending = load_pending;
                pending.set(false);
            }
            Ok(None) => {
                let mut f = facts;
                f.set(None);
                let mut m = load_missing;
                m.set(true);
                let mut e = load_failed;
                e.set(None);
                let mut pending = load_pending;
                pending.set(false);
            }
            Err(error) => {
                let mut e = load_failed;
                e.set(Some(error));
                let mut pending = load_pending;
                pending.set(false);
            }
        }
    });
    let s_date = use_signal(|| now_ms().and_then(today_text).unwrap_or_default());
    let s_amount = use_signal(String::new);
    let s_ref = use_signal(String::new);
    let s_period = use_signal(String::new);
    let s_bank = use_signal(String::new);
    let s_slip = use_signal(String::new);
    let s_attach = use_signal(String::new);
    let s_attempt = use_signal(|| None::<StAttempt>);
    let s_failed = use_signal(|| None::<SalesError>);
    let second = port.clone();
    let stlerun = use_resource(move || {
        let p = second.clone();
        async move {
            let a = s_attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.settle_invoice(&a.id, &a.input, &a.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = s_attempt.read().clone() else {
            return;
        };
        let outcome = (*stlerun.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        match result {
            Ok(receipt) => {
                let text = match facts.read().clone() {
                    Some(inv) => st_done_text(&receipt, &inv),
                    None => "Payment recorded.".to_owned(),
                };
                let mut a = s_attempt;
                a.set(None);
                let mut f = s_failed;
                f.set(None);
                let mut m = s_notice;
                m.set(Some(text));
                let mut amt = s_amount;
                amt.set(String::new());
                let mut r = s_ref;
                r.set(String::new());
                let mut t = loadrun;
                t.restart();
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
    let on_load = Callback::new(move |_: ()| {
        let id = load_text.read().trim().to_owned();
        if !rt_id_ok(&id) {
            let mut e = load_failed;
            e.set(Some(SalesError::Invalid(
                "Enter the invoice ID.".to_owned(),
            )));
            return;
        }
        let mut f = facts;
        f.set(None);
        let mut miss = load_missing;
        miss.set(false);
        let mut e = load_failed;
        e.set(None);
        let mut pending = load_pending;
        pending.set(true);
        let mut req = load_req;
        req.set(Some(id));
        let mut t = loadrun;
        t.restart();
    });
    let retry_load = Callback::new(move |_: ()| {
        let mut e = load_failed;
        e.set(None);
        if load_req.read().is_some() {
            let mut pending = load_pending;
            pending.set(true);
            let mut t = loadrun;
            t.restart();
        }
    });
    let on_settle = Callback::new(move |_: ()| {
        let Some(inv) = facts.read().clone() else {
            let mut f = s_failed;
            f.set(Some(SalesError::Invalid(
                "Load the invoice first.".to_owned(),
            )));
            return;
        };
        begin_st_settle(
            &inv, s_ver, s_date, s_amount, s_ref, s_period, s_bank, s_slip, s_attach, s_attempt,
            s_failed, s_notice,
        );
    });
    let retry_st = Callback::new(move |_: ()| {
        let mut f = s_failed;
        f.set(None);
        if s_attempt.read().is_some() {
            let mut t = stlerun;
            t.restart();
        }
    });
    let loading = *load_pending.read();
    let missing = *load_missing.read();
    let failed_load = load_failed.read().clone();
    let inv = facts.read().clone();
    let can_settle = inv.as_ref().is_some_and(st_can_settle);
    let load_id_text = load_text.read().clone();
    let s_busy = s_attempt.read().is_some();
    let s_err = s_failed.read().clone();
    let s_held = s_busy && s_err.as_ref().is_some_and(held_retry);
    let s_top = s_notice.read().clone();
    let s_ver_text = s_ver.read().clone();
    let s_date_text = s_date.read().clone();
    let s_amount_text = s_amount.read().clone();
    let s_ref_text = s_ref.read().clone();
    let s_period_text = s_period.read().clone();
    let s_bank_text = s_bank.read().clone();
    let s_slip_text = s_slip.read().clone();
    let s_attach_text = s_attach.read().clone();
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head("Invoice settlement", &holding_slug)}
            section { class: "sal-card", aria_label: "Record invoice payment",
                h2 { class: "sal-h2", "Record a payment on an invoice" }
                p { class: "sal-hint", "Loading an invoice needs finance read permission. Recording a payment needs finance write permission; both are checked again when the invoice is read and when the payment is recorded. Only a posted or partly paid invoice with an outstanding balance can receive a payment, for no more than that balance, on or after the invoice date." }
                label { class: "sal-label",
                    "Invoice ID"
                    input {
                        class: "sal-input",
                        value: "{load_id_text}",
                        aria_label: "Invoice ID",
                        oninput: move |e| {
                            let mut s = load_text;
                            s.set(e.value());
                        },
                    }
                }
                div { class: "sal-action-row",
                    button {
                        class: "sal-btn",
                        disabled: loading || s_busy,
                        aria_label: "Load invoice",
                        onclick: move |_| on_load.call(()),
                        "Load invoice"
                    }
                }
                if loading {
                    p { class: "sal-muted", role: "status", "Working…" }
                }
                if !loading {
                    if let Some(error) = &failed_load {
                        { fail_block(error, retry_load) }
                    }
                }
                if missing {
                    p { class: "sal-hint", "Invoice not found in this company." }
                }
                if let Some(text) = &s_top {
                    p { class: "sal-notice", role: "status", "{text}" }
                }
                if let Some(held) = &inv {
                    { st_facts_lines(held) }
                    if can_settle {
                        label { class: "sal-label",
                            "Current invoice version"
                            input {
                                class: "sal-input sal-res-qty",
                                value: "{s_ver_text}",
                                inputmode: "numeric",
                                aria_label: "Current invoice version",
                                oninput: move |e| {
                                    let mut s = s_ver;
                                    s.set(e.value());
                                },
                            }
                        }
                        label { class: "sal-label",
                            "Payment date"
                            input {
                                class: "sal-input",
                                value: "{s_date_text}",
                                aria_label: "Payment date",
                                placeholder: "YYYY-MM-DD",
                                oninput: move |e| {
                                    let mut s = s_date;
                                    s.set(e.value());
                                },
                            }
                        }
                        label { class: "sal-label",
                            "Amount received"
                            input {
                                class: "sal-input",
                                value: "{s_amount_text}",
                                aria_label: "Amount received",
                                placeholder: "0.00",
                                oninput: move |e| {
                                    let mut s = s_amount;
                                    s.set(e.value());
                                },
                            }
                        }
                        label { class: "sal-label",
                            "Payment reference"
                            input {
                                class: "sal-input",
                                value: "{s_ref_text}",
                                aria_label: "Payment reference",
                                oninput: move |e| {
                                    let mut s = s_ref;
                                    s.set(e.value());
                                },
                            }
                        }
                        label { class: "sal-label",
                            "Period ID (optional)"
                            input {
                                class: "sal-input",
                                value: "{s_period_text}",
                                aria_label: "Period ID",
                                oninput: move |e| {
                                    let mut s = s_period;
                                    s.set(e.value());
                                },
                            }
                        }
                        label { class: "sal-label",
                            "Bank account ID (optional)"
                            input {
                                class: "sal-input",
                                value: "{s_bank_text}",
                                aria_label: "Bank account ID",
                                oninput: move |e| {
                                    let mut s = s_bank;
                                    s.set(e.value());
                                },
                            }
                        }
                        label { class: "sal-label",
                            "Payment slip ID (optional)"
                            input {
                                class: "sal-input",
                                value: "{s_slip_text}",
                                aria_label: "Payment slip ID",
                                oninput: move |e| {
                                    let mut s = s_slip;
                                    s.set(e.value());
                                },
                            }
                        }
                        label { class: "sal-label",
                            "Attachment set IDs (optional, comma-separated)"
                            input {
                                class: "sal-input",
                                value: "{s_attach_text}",
                                aria_label: "Attachment set IDs",
                                oninput: move |e| {
                                    let mut s = s_attach;
                                    s.set(e.value());
                                },
                            }
                        }
                        div { class: "sal-action-row",
                            button {
                                class: "sal-btn",
                                disabled: loading || s_busy,
                                aria_label: "Record payment on invoice",
                                onclick: move |_| on_settle.call(()),
                                "Record payment"
                            }
                        }
                        if s_busy && s_err.is_none() {
                            p { class: "sal-muted", role: "status", "Working…" }
                        }
                        if s_held {
                            p { class: "sal-hint", "{HELD_TEXT}" }
                        }
                        if let Some(error) = &s_err {
                            { fail_block(error, retry_st) }
                        }
                    }
                    if !can_settle && held.status == "paid" {
                        p { class: "sal-hint", "This invoice is paid in full." }
                    }
                    if !can_settle && held.status != "paid" {
                        p { class: "sal-hint", "Only a posted or partly paid invoice with an outstanding balance can receive a payment." }
                    }
                }
            }
        }
    }
}

fn st_facts_lines(invoice: &StInvoice) -> Element {
    let row = st_invoice_row(invoice);
    rsx! {
        p { class: "sal-hint", "{row.title} · {row.sub}" }
        p { class: "sal-hint", "Invoice date {invoice.invoice_date} · Version {invoice.version} · Total {money(invoice.total_minor, &invoice.currency)} · Outstanding {row.amount}" }
    }
}

pub fn is_status_text(status: &str) -> String {
    match status {
        "draft" => "Draft".to_owned(),
        "submitted" => "Submitted".to_owned(),
        "approved" => "Approved".to_owned(),
        "rejected" => "Rejected".to_owned(),
        "cancelled" => "Cancelled".to_owned(),
        "posted" => "Posted".to_owned(),
        other => other.to_owned(),
    }
}

pub fn is_act_text(act: IsAct) -> &'static str {
    match act {
        IsAct::Submit => "Submit count",
        IsAct::Approve => "Approve count",
        IsAct::Post => "Post count",
        IsAct::Reject => "Reject count",
        IsAct::Cancel => "Cancel count",
    }
}

pub fn is_notice(view: &IsView) -> Option<String> {
    match view.unavailable_reason.as_deref() {
        Some("stock-authority-required") => {
            Some("Use a current Stock preparer with read authority.".to_owned())
        }
        Some("goods-posting-required") => {
            Some("Configure Sales Goods posting first, then reload this page.".to_owned())
        }
        Some("selection-required") => Some(
            "Choose a warehouse, product and count date, then reload the selection.".to_owned(),
        ),
        Some("selection-unavailable") => Some(
            "Choose an active stock item and warehouse in the selected Stock scope.".to_owned(),
        ),
        Some("prior-stock-history") => {
            Some("Existing stock cannot be initialized again.".to_owned())
        }
        Some("variance-account-required") => {
            Some("The variance account 5400 must be available before counting.".to_owned())
        }
        Some("period-required") => {
            Some("An open posting period must cover the count date.".to_owned())
        }
        _ => None,
    }
}

pub fn is_can_seed(view: &IsView) -> bool {
    view.available && view.can_prepare && view.context_key.is_some()
}

pub fn is_can_create_warehouse(view: &IsView) -> bool {
    view.available && view.can_create_warehouse && !view.branches.is_empty()
}

pub fn is_can_create_product(view: &IsView) -> bool {
    view.available && view.can_create_product
}

fn is_opt_text(value: &Option<String>) -> String {
    value.clone().unwrap_or_default()
}

pub fn is_warehouse_row(item: &IsWarehouse) -> Row {
    let title = is_opt_text(&item.name);
    Row {
        id: item.id.clone().unwrap_or_else(|| title.clone()),
        title,
        sub: is_opt_text(&item.branch_id),
        amount: String::new(),
    }
}

pub fn is_product_row(item: &IsProduct) -> Row {
    let title = is_opt_text(&item.name);
    Row {
        id: item.id.clone().unwrap_or_else(|| title.clone()),
        title,
        sub: join_bits(&[
            &is_opt_text(&item.sku),
            &is_opt_text(&item.unit),
            &is_opt_text(&item.tracking_mode),
        ]),
        amount: String::new(),
    }
}

pub fn is_branch_row(item: &IsBranch) -> Row {
    let title = is_opt_text(&item.name);
    Row {
        id: item.id.clone().unwrap_or_else(|| title.clone()),
        title,
        sub: String::new(),
        amount: String::new(),
    }
}

pub fn is_record_row(record: &IsRecord) -> Row {
    Row {
        id: record.id.clone(),
        title: record.number.clone(),
        sub: join_bits(&[
            &record.warehouse_name,
            &record.product_name,
            &is_status_text(&record.status),
        ]),
        amount: record.counted_value.clone(),
    }
}

pub fn is_lot_rows(record: &IsRecord) -> Vec<Row> {
    record
        .lots
        .iter()
        .enumerate()
        .map(|(index, lot)| {
            let title = lot
                .lot_code
                .clone()
                .filter(|held| !held.is_empty())
                .or_else(|| lot.serial_number.clone())
                .unwrap_or_else(|| format!("Lot {}", index + 1));
            Row {
                id: title.clone(),
                title,
                sub: join_bits(&[
                    &is_opt_text(&lot.manufactured_date),
                    &is_opt_text(&lot.expiry_date),
                    &lot.counted_quantity,
                ]),
                amount: is_opt_text(&lot.unit_cost),
            }
        })
        .collect()
}

pub fn is_decision_rows(record: &IsRecord) -> Vec<Row> {
    record
        .decisions
        .iter()
        .map(|decision| Row {
            id: format!("{}:{}", decision.action, decision.created_at),
            title: decision.action.clone(),
            sub: join_bits(&[&decision.actor_name, &is_opt_text(&decision.reason)]),
            amount: String::new(),
        })
        .collect()
}

pub fn is_actions(record: &IsRecord) -> Vec<IsAct> {
    let mut actions = Vec::new();
    if record.can_submit {
        actions.push(IsAct::Submit);
    }
    if record.can_approve {
        actions.push(IsAct::Approve);
    }
    if record.can_post {
        actions.push(IsAct::Post);
    }
    if record.can_reject {
        actions.push(IsAct::Reject);
    }
    if record.can_cancel {
        actions.push(IsAct::Cancel);
    }
    actions
}

pub fn is_record_id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.trim() == id
        && id.encode_utf16().count() <= 200
        && id != "."
        && id != ".."
        && !id.chars().any(|ch| {
            ch.is_control() || ch.is_whitespace() || matches!(ch, '/' | '\\')
        })
}

pub fn is_scoped_record<'a>(view: &'a IsView, want_id: &str) -> Option<&'a IsRecord> {
    if !view.available || !is_record_id_ok(want_id) {
        return None;
    }
    view.record.as_ref().filter(|held| held.id == want_id)
}

pub fn is_decimal_ok(text: &str, digits: usize) -> bool {
    let held = text.trim();
    let (whole, fraction) = match held.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (held, None),
    };
    !whole.is_empty()
        && whole.chars().count() <= 12
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && fraction.is_none_or(|part| {
            !part.is_empty()
                && part.chars().count() <= digits
                && part.bytes().all(|byte| byte.is_ascii_digit())
        })
}

fn is_id_field(value: &str) -> Result<String, String> {
    let held = value.trim();
    if held.is_empty()
        || held.chars().count() > 200
        || held.chars().any(|ch| ch.is_control() || ch.is_whitespace())
        || held.contains('/')
        || held.contains('\\')
    {
        return Err("Use a valid initial stock selection.".to_owned());
    }
    Ok(held.to_owned())
}

pub fn is_selection_input(
    warehouse_id: &str,
    product_id: &str,
    count_date: &str,
) -> Result<(String, String, String), String> {
    let warehouse = is_id_field(warehouse_id)?;
    let product = is_id_field(product_id)?;
    let date = count_date.trim();
    if !valid_date(date) {
        return Err("Use a valid count date.".to_owned());
    }
    Ok((warehouse, product, date.to_owned()))
}

pub fn is_warehouse_options(view: &IsView, current: &str) -> Vec<(String, String)> {
    let mut rows = vec![(String::new(), "Select warehouse".to_owned())];
    for warehouse in &view.warehouses {
        let Some(id) = warehouse
            .id
            .as_deref()
            .map(str::trim)
            .filter(|held| !held.is_empty())
        else {
            continue;
        };
        if rows.iter().any(|(held, _)| held == id) {
            continue;
        }
        let branch = warehouse.branch_id.as_deref().and_then(|branch_id| {
            view.branches
                .iter()
                .find(|held| held.id.as_deref() == Some(branch_id))
                .and_then(|held| held.name.as_deref())
        });
        let label = join_bits(&[
            warehouse.name.as_deref().unwrap_or(id),
            branch.unwrap_or_default(),
        ]);
        rows.push((id.to_owned(), label));
    }
    ed_with_current(rows, current, true)
}

pub fn is_product_options(view: &IsView, current: &str) -> Vec<(String, String)> {
    let mut rows = vec![(String::new(), "Select stock item".to_owned())];
    for product in &view.products {
        let Some(id) = product
            .id
            .as_deref()
            .map(str::trim)
            .filter(|held| !held.is_empty())
        else {
            continue;
        };
        if rows.iter().any(|(held, _)| held == id) {
            continue;
        }
        let label = join_bits(&[
            product.sku.as_deref().unwrap_or_default(),
            product.name.as_deref().unwrap_or(id),
            product.unit.as_deref().unwrap_or_default(),
        ]);
        rows.push((id.to_owned(), label));
    }
    ed_with_current(rows, current, true)
}

pub fn is_branch_options(view: &IsView, current: &str) -> Vec<(String, String)> {
    let mut rows = vec![(String::new(), "Select branch".to_owned())];
    for branch in &view.branches {
        let Some(id) = branch
            .id
            .as_deref()
            .map(str::trim)
            .filter(|held| !held.is_empty())
        else {
            continue;
        };
        if rows.iter().any(|(held, _)| held == id) {
            continue;
        }
        rows.push((id.to_owned(), branch.name.as_deref().unwrap_or(id).to_owned()));
    }
    ed_with_current(rows, current, true)
}

fn is_master_text(value: &str, min: usize, max: usize, message: &str) -> Result<String, String> {
    let held = value.trim();
    if (min..=max).contains(&held.chars().count()) && !held.chars().any(char::is_control) {
        Ok(held.to_owned())
    } else {
        Err(message.to_owned())
    }
}

pub fn is_warehouse_create_input(
    code: &str,
    name: &str,
    branch_id: &str,
) -> Result<IsWarehouseIn, String> {
    let code = is_master_text(code, 2, 40, "Use a warehouse code of 2 to 40 characters.")?;
    let name = is_master_text(name, 2, 160, "Use a warehouse name of 2 to 160 characters.")?;
    let branch_id = branch_id.trim().to_owned();
    if !rt_id_ok(&branch_id) {
        return Err("Choose an active branch in this company.".to_owned());
    }
    Ok(IsWarehouseIn {
        code,
        name,
        branch_id,
    })
}

pub fn is_product_create_input(
    sku: &str,
    name: &str,
    unit: &str,
    price: &str,
    tracking_mode: &str,
    tax_bps: &str,
) -> Result<IsProductIn, String> {
    let sku = is_master_text(sku, 2, 40, "Use a stock item code of 2 to 40 characters.")?;
    let name = is_master_text(name, 2, 160, "Use a stock item name of 2 to 160 characters.")?;
    let unit = is_master_text(unit, 1, 30, "Use a stock item unit of 1 to 30 characters.")?;
    let tracking_mode = tracking_mode.trim().to_owned();
    if !matches!(tracking_mode.as_str(), "none" | "lot" | "serial") {
        return Err("Choose a stock item tracking mode.".to_owned());
    }
    let price_message = "Enter a stock item price with up to two decimals.";
    if !is_decimal_ok(price, 2) {
        return Err(price_message.to_owned());
    }
    let price_minor = parse_price_minor(price)
        .filter(|held| (0..=MAX_SAFE_VERSION).contains(held))
        .ok_or_else(|| price_message.to_owned())?;
    let tax_bps = parse_bps(tax_bps).ok_or_else(|| {
        "Use a stock item tax rate of 0 to 10000 basis points.".to_owned()
    })?;
    Ok(IsProductIn {
        sku,
        name,
        unit,
        tracking_mode,
        price_minor,
        tax_bps,
    })
}

pub fn is_warehouse_key(nonce: &str) -> String {
    format!("sales-initial-warehouse-{nonce}")
}

pub fn is_product_key(nonce: &str) -> String {
    format!("sales-initial-product-{nonce}")
}

pub fn is_form_input(
    ctx: Option<&str>,
    warehouse_id: &str,
    product_id: &str,
    count_date: &str,
    reason: &str,
    counted_quantity: &str,
    unit_cost: &str,
) -> Result<IsSeedIn, String> {
    let context_key = ps_ctx_text(ctx)?;
    let (warehouse, product, date) = is_selection_input(warehouse_id, product_id, count_date)?;
    let reason = reason.trim();
    if !(5..=2000).contains(&reason.chars().count()) || reason.chars().any(char::is_control) {
        return Err("Use a reason of 5 to 2000 characters.".to_owned());
    }
    if !is_decimal_ok(counted_quantity, 3) {
        return Err("Enter a counted quantity with up to three decimals.".to_owned());
    }
    let cost = unit_cost.trim();
    let unit_cost = if cost.is_empty() {
        None
    } else if is_decimal_ok(cost, 2) {
        Some(cost.to_owned())
    } else {
        return Err("Enter a unit cost with up to two decimals.".to_owned());
    };
    Ok(IsSeedIn {
        context_key,
        warehouse_id: warehouse,
        product_id: product,
        count_date: date,
        reason: reason.to_owned(),
        counted_quantity: counted_quantity.trim().to_owned(),
        unit_cost,
    })
}

pub fn is_transition_input(
    act: IsAct,
    expected_version: i64,
    reason: &str,
) -> Result<IsTransitionIn, String> {
    if !(1..=MAX_SAFE_VERSION).contains(&expected_version) {
        return Err("Refresh the stock count before continuing.".to_owned());
    }
    let held = reason.trim();
    if held.is_empty() {
        if act != IsAct::Submit {
            return Err("Use a reason of 3 to 2000 characters.".to_owned());
        }
        return Ok(IsTransitionIn {
            expected_version,
            reason: None,
        });
    }
    if !(3..=2000).contains(&held.chars().count()) || held.chars().any(char::is_control) {
        return Err("Use a reason of 3 to 2000 characters.".to_owned());
    }
    Ok(IsTransitionIn {
        expected_version,
        reason: Some(held.to_owned()),
    })
}

pub fn is_seed_key(nonce: &str) -> String {
    format!("sales-initial-stock-{nonce}")
}

pub fn is_action_key(id: &str, act: IsAct, version: i64, nonce: &str) -> String {
    bounded_key(
        "sales-initial-stock-",
        id,
        format!("{}-v{}-{}", act.as_str(), version, nonce),
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct IsSeedAttempt {
    input: IsSeedIn,
    key: String,
}

fn is_seed_receipt_text(receipt: &IsSeedReceipt) -> String {
    format!("Initial count captured: {}.", receipt.count_id)
}

fn is_receipt_text(receipt: &IsReceipt) -> String {
    format!("Count {}: {}.", is_status_text(&receipt.status), receipt.id)
}

fn begin_is_seed(
    ctx: Option<String>,
    warehouse_sig: Signal<String>,
    product_sig: Signal<String>,
    date_sig: Signal<String>,
    reason_sig: Signal<String>,
    qty_sig: Signal<String>,
    cost_sig: Signal<String>,
    attempt_sig: Signal<Option<IsSeedAttempt>>,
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
    let input = match is_form_input(
        ctx.as_deref(),
        &warehouse_sig.read(),
        &product_sig.read(),
        &date_sig.read(),
        &reason_sig.read(),
        &qty_sig.read(),
        &cost_sig.read(),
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
    a.set(Some(IsSeedAttempt {
        input,
        key: is_seed_key(&nonce),
    }));
    let mut f = failed_sig;
    f.set(None);
    let mut m = notice_sig;
    m.set(None);
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct IsActAttempt {
    act: IsAct,
    input: IsTransitionIn,
    key: String,
}

fn begin_is_action(
    act: IsAct,
    id: String,
    version: i64,
    reason_sig: Signal<String>,
    attempt_sig: Signal<Option<IsActAttempt>>,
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
    let input = match is_transition_input(act, version, &reason_sig.read()) {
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
    a.set(Some(IsActAttempt {
        act,
        input,
        key: is_action_key(&id, act, version, &nonce),
    }));
    let mut f = failed_sig;
    f.set(None);
    let mut m = notice_sig;
    m.set(None);
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct IsWhAttempt {
    input: IsWarehouseIn,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct IsProdAttempt {
    input: IsProductIn,
    key: String,
}

fn is_master_done_text(kind: &str, receipt: &IsMasterReceipt) -> String {
    format!("{kind} created: {}.", receipt.id)
}

fn begin_is_warehouse(
    allowed: bool,
    code_sig: Signal<String>,
    name_sig: Signal<String>,
    branch_sig: Signal<String>,
    attempt_sig: Signal<Option<IsWhAttempt>>,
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
    if !allowed {
        fail("Current Stock preparation authority is required.".to_owned());
        return;
    }
    let input = match is_warehouse_create_input(
        &code_sig.read(),
        &name_sig.read(),
        &branch_sig.read(),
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
    a.set(Some(IsWhAttempt {
        input,
        key: is_warehouse_key(&nonce),
    }));
    let mut f = failed_sig;
    f.set(None);
    let mut m = notice_sig;
    m.set(None);
}

fn begin_is_product(
    allowed: bool,
    sku_sig: Signal<String>,
    name_sig: Signal<String>,
    unit_sig: Signal<String>,
    price_sig: Signal<String>,
    tracking_sig: Signal<String>,
    tax_sig: Signal<String>,
    attempt_sig: Signal<Option<IsProdAttempt>>,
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
    if !allowed {
        fail("Current Stock preparation authority is required.".to_owned());
        return;
    }
    let input = match is_product_create_input(
        &sku_sig.read(),
        &name_sig.read(),
        &unit_sig.read(),
        &price_sig.read(),
        &tracking_sig.read(),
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
    a.set(Some(IsProdAttempt {
        input,
        key: is_product_key(&nonce),
    }));
    let mut f = failed_sig;
    f.set(None);
    let mut m = notice_sig;
    m.set(None);
}

#[allow(non_snake_case)]
pub fn InitialStockSettings(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    let scope = scope_key(&holding_slug, &port);
    rsx! {
        InitialStockSettingsBodyView { key: "{scope}", port: SalPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn InitialStockSettingsBodyView(port: SalPort, holding_slug: String) -> Element {
    initial_stock_settings_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn initial_stock_settings_body(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    let notice = use_signal(|| None::<String>);
    let sel = use_signal(|| None::<(String, String, String)>);
    let s_wh = use_signal(String::new);
    let s_prod = use_signal(String::new);
    let s_date = use_signal(|| today_text(now_ms().unwrap_or_default()).unwrap_or_default());
    let s_reason = use_signal(String::new);
    let s_qty = use_signal(String::new);
    let s_cost = use_signal(String::new);
    let sel_failed = use_signal(|| None::<SalesError>);
    let attempt = use_signal(|| None::<IsSeedAttempt>);
    let failed = use_signal(|| None::<SalesError>);
    let s_wh_code = use_signal(String::new);
    let s_wh_name = use_signal(String::new);
    let s_wh_branch = use_signal(String::new);
    let wh_attempt = use_signal(|| None::<IsWhAttempt>);
    let wh_failed = use_signal(|| None::<SalesError>);
    let s_prod_sku = use_signal(String::new);
    let s_prod_name = use_signal(String::new);
    let s_prod_unit = use_signal(String::new);
    let s_prod_price = use_signal(String::new);
    let s_prod_tracking = use_signal(String::new);
    let s_prod_tax = use_signal(String::new);
    let prod_attempt = use_signal(|| None::<IsProdAttempt>);
    let prod_failed = use_signal(|| None::<SalesError>);
    let first = port.clone();
    let viewrun = use_resource(move || {
        let p = first.clone();
        async move {
            let picked = sel.read().clone();
            let tag = picked.clone();
            let result = match picked {
                Some((warehouse, product, date)) => {
                    p.initial_view(Some(&warehouse), Some(&product), Some(&date))
                        .await
                }
                None => p.initial_view(None, None, None).await,
            };
            (tag, result)
        }
    });
    let second = port.clone();
    let seedrun = use_resource(move || {
        let p = second.clone();
        async move {
            let a = attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.capture_initial_seed(&a.input, &a.key).await,
                )),
                None => None,
            }
        }
    });
    let third = port.clone();
    let whrun = use_resource(move || {
        let p = third.clone();
        async move {
            let a = wh_attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.create_initial_warehouse(&a.input, &a.key).await,
                )),
                None => None,
            }
        }
    });
    let fourth = port.clone();
    let prodrun = use_resource(move || {
        let p = fourth.clone();
        async move {
            let a = prod_attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.create_initial_product(&a.input, &a.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let outcome = (*seedrun.read()).clone();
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
                let mut f = failed;
                f.set(None);
                let mut m = notice;
                m.set(Some(is_seed_receipt_text(&receipt)));
                let mut r = s_reason;
                r.set(String::new());
                let mut q = s_qty;
                q.set(String::new());
                let mut c = s_cost;
                c.set(String::new());
                let mut v = viewrun;
                v.restart();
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
    use_effect(move || {
        let Some(current) = wh_attempt.read().clone() else {
            return;
        };
        let outcome = (*whrun.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = wh_attempt;
                a.set(None);
                let mut f = wh_failed;
                f.set(None);
                let mut m = notice;
                m.set(Some(is_master_done_text("Warehouse", &receipt)));
                let mut c = s_wh_code;
                c.set(String::new());
                let mut n = s_wh_name;
                n.set(String::new());
                let mut b = s_wh_branch;
                b.set(String::new());
                let mut v = viewrun;
                v.restart();
            }
            Err(error) => {
                if !held_retry(&error) {
                    let mut a = wh_attempt;
                    a.set(None);
                }
                let mut f = wh_failed;
                f.set(Some(error));
            }
        }
    });
    use_effect(move || {
        let Some(current) = prod_attempt.read().clone() else {
            return;
        };
        let outcome = (*prodrun.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = prod_attempt;
                a.set(None);
                let mut f = prod_failed;
                f.set(None);
                let mut m = notice;
                m.set(Some(is_master_done_text("Stock item", &receipt)));
                let mut s = s_prod_sku;
                s.set(String::new());
                let mut n = s_prod_name;
                n.set(String::new());
                let mut u = s_prod_unit;
                u.set(String::new());
                let mut p = s_prod_price;
                p.set(String::new());
                let mut t = s_prod_tracking;
                t.set(String::new());
                let mut x = s_prod_tax;
                x.set(String::new());
                let mut v = viewrun;
                v.restart();
            }
            Err(error) => {
                if !held_retry(&error) {
                    let mut a = prod_attempt;
                    a.set(None);
                }
                let mut f = prod_failed;
                f.set(Some(error));
            }
        }
    });
    use_effect(move || {
        let got = viewrun.read();
        let sel_now = sel.read().clone();
        let Some((came_sel, Ok(held))) = &*got else {
            return;
        };
        if *came_sel != sel_now {
            return;
        }
        if s_wh.read().is_empty() {
            if let Some(id) = &held.selection.warehouse_id {
                let mut s = s_wh;
                s.set(id.clone());
            }
        }
        if s_prod.read().is_empty() {
            if let Some(id) = &held.selection.product_id {
                let mut s = s_prod;
                s.set(id.clone());
            }
        }
        if s_date.read().is_empty() {
            if let Some(date) = &held.selection.count_date {
                let mut s = s_date;
                s.set(date.clone());
            }
        }
    });
    let busy = attempt.read().is_some();
    let retry_view = Callback::new(move |_: ()| {
        let mut v = viewrun;
        v.restart();
    });
    let retry_seed = Callback::new(move |_: ()| {
        let mut f = failed;
        f.set(None);
        if attempt.read().is_some() {
            let mut r = seedrun;
            r.restart();
        } else {
            let mut v = viewrun;
            v.restart();
        }
    });
    let retry_wh = Callback::new(move |_: ()| {
        let mut f = wh_failed;
        f.set(None);
        if wh_attempt.read().is_some() {
            let mut r = whrun;
            r.restart();
        } else {
            let mut v = viewrun;
            v.restart();
        }
    });
    let retry_prod = Callback::new(move |_: ()| {
        let mut f = prod_failed;
        f.set(None);
        if prod_attempt.read().is_some() {
            let mut r = prodrun;
            r.restart();
        } else {
            let mut v = viewrun;
            v.restart();
        }
    });
    let on_load = Callback::new(move |_: ()| {
        match is_selection_input(&s_wh.read(), &s_prod.read(), &s_date.read()) {
            Ok(picked) => {
                let mut f = sel_failed;
                f.set(None);
                let mut s = sel;
                s.set(Some(picked));
                let mut v = viewrun;
                v.restart();
            }
            Err(message) => {
                let mut f = sel_failed;
                f.set(Some(SalesError::Invalid(message)));
            }
        }
    });
    let got = viewrun.read();
    let sel_now = sel.read().clone();
    let (ready_view, waiting, view_error) =
        match current_view((*got).as_ref(), &sel_now) {
            View::Ready(held) => (Some(held.clone()), false, None),
            View::Fail(error) => (None, false, Some(error.clone())),
            View::Wait => (None, true, None),
        };
    let can_seed = ready_view.as_ref().is_some_and(is_can_seed);
    let seed_ctx = ready_view
        .as_ref()
        .and_then(|held| held.context_key.clone());
    let on_seed = Callback::new(move |_: ()| {
        begin_is_seed(
            seed_ctx.clone(),
            s_wh,
            s_prod,
            s_date,
            s_reason,
            s_qty,
            s_cost,
            attempt,
            failed,
            notice,
        );
    });
    let can_create_wh = ready_view.as_ref().is_some_and(is_can_create_warehouse);
    let can_create_prod = ready_view.as_ref().is_some_and(is_can_create_product);
    let wh_busy = wh_attempt.read().is_some();
    let prod_busy = prod_attempt.read().is_some();
    let any_busy = busy || wh_busy || prod_busy;
    let on_wh = Callback::new(move |_: ()| {
        begin_is_warehouse(
            can_create_wh,
            s_wh_code,
            s_wh_name,
            s_wh_branch,
            wh_attempt,
            wh_failed,
            notice,
        );
    });
    let on_prod = Callback::new(move |_: ()| {
        begin_is_product(
            can_create_prod,
            s_prod_sku,
            s_prod_name,
            s_prod_unit,
            s_prod_price,
            s_prod_tracking,
            s_prod_tax,
            prod_attempt,
            prod_failed,
            notice,
        );
    });
    let top_notice = notice.read().clone();
    let got_failed = failed.read().clone();
    let got_sel_failed = sel_failed.read().clone();
    let held = busy && got_failed.as_ref().is_some_and(held_retry);
    let got_wh_failed = wh_failed.read().clone();
    let wh_held = wh_busy && got_wh_failed.as_ref().is_some_and(held_retry);
    let got_prod_failed = prod_failed.read().clone();
    let prod_held = prod_busy && got_prod_failed.as_ref().is_some_and(held_retry);
    let wh_code_text = s_wh_code.read().clone();
    let wh_name_text = s_wh_name.read().clone();
    let wh_branch_text = s_wh_branch.read().clone();
    let branch_options = ready_view
        .as_ref()
        .map(|held| is_branch_options(held, &wh_branch_text))
        .unwrap_or_default();
    let prod_sku_text = s_prod_sku.read().clone();
    let prod_name_text = s_prod_name.read().clone();
    let prod_unit_text = s_prod_unit.read().clone();
    let prod_price_text = s_prod_price.read().clone();
    let prod_tracking_text = s_prod_tracking.read().clone();
    let prod_tax_text = s_prod_tax.read().clone();
    let wh_rows = ready_view
        .as_ref()
        .map(|held| {
            held.warehouses
                .iter()
                .map(is_warehouse_row)
                .collect::<Vec<Row>>()
        })
        .unwrap_or_default();
    let prod_rows = ready_view
        .as_ref()
        .map(|held| {
            held.products
                .iter()
                .map(is_product_row)
                .collect::<Vec<Row>>()
        })
        .unwrap_or_default();
    let branch_rows = ready_view
        .as_ref()
        .map(|held| {
            held.branches
                .iter()
                .map(is_branch_row)
                .collect::<Vec<Row>>()
        })
        .unwrap_or_default();
    let gate_notice = ready_view.as_ref().and_then(is_notice);
    let readiness_text = ready_view
        .as_ref()
        .map(|held| {
            let word = |ready: bool| if ready { "Ready" } else { "Not ready" };
            format!(
                "Goods posting: {} · Variance account: {} · Posting period: {}",
                word(held.goods_configured),
                word(held.variance_account_available),
                word(held.posting_period_available)
            )
        })
        .unwrap_or_default();
    let wh_text = s_wh.read().clone();
    let prod_text = s_prod.read().clone();
    let wh_options = ready_view
        .as_ref()
        .map(|held| is_warehouse_options(held, &wh_text))
        .unwrap_or_default();
    let prod_options = ready_view
        .as_ref()
        .map(|held| is_product_options(held, &prod_text))
        .unwrap_or_default();
    let date_text = s_date.read().clone();
    let reason_text = s_reason.read().clone();
    let qty_text = s_qty.read().clone();
    let cost_text = s_cost.read().clone();
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head("Initial stock settings", &holding_slug)}
            section { class: "sal-card", aria_label: "Initial stock settings",
                h2 { class: "sal-h2", "Initial stock settings" }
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
                    p { class: "sal-muted", "{readiness_text}" }
                    if held_view.available {
                        if !wh_rows.is_empty() {
                            p { class: "sal-hint", "Warehouses" }
                            div { class: "sal-rows",
                                for row in wh_rows {
                                    div { key: "{row.id}", class: "sal-line",
                                        span {
                                            span { class: "sal-row-title", "{row.title}" }
                                            span { class: "sal-row-sub", "{row.sub}" }
                                        }
                                        span { class: "sal-row-amount", "{row.amount}" }
                                    }
                                }
                            }
                        }
                        if !prod_rows.is_empty() {
                            p { class: "sal-hint", "Stock items" }
                            div { class: "sal-rows",
                                for row in prod_rows {
                                    div { key: "{row.id}", class: "sal-line",
                                        span {
                                            span { class: "sal-row-title", "{row.title}" }
                                            span { class: "sal-row-sub", "{row.sub}" }
                                        }
                                        span { class: "sal-row-amount", "{row.amount}" }
                                    }
                                }
                            }
                        }
                        if !branch_rows.is_empty() {
                            p { class: "sal-hint", "Branches" }
                            div { class: "sal-rows",
                                for row in branch_rows {
                                    div { key: "{row.id}", class: "sal-line",
                                        span {
                                            span { class: "sal-row-title", "{row.title}" }
                                            span { class: "sal-row-sub", "{row.sub}" }
                                        }
                                        span { class: "sal-row-amount", "{row.amount}" }
                                    }
                                }
                            }
                        }
                    }
                }
                label { class: "sal-label",
                    "Warehouse"
                    if wh_options.len() > 1 {
                        select {
                            class: "sal-input",
                            value: "{wh_text}",
                            disabled: busy,
                            aria_label: "Initial stock warehouse ID",
                            onchange: move |e| {
                                let mut s = s_wh;
                                s.set(e.value());
                            },
                            for (oid, olabel) in wh_options.clone() {
                                option { key: "{oid}", value: "{oid}", "{olabel}" }
                            }
                        }
                    }
                    if wh_options.len() <= 1 {
                        input {
                            class: "sal-input",
                            value: "{wh_text}",
                            aria_label: "Initial stock warehouse ID",
                            oninput: move |e| {
                                let mut s = s_wh;
                                s.set(e.value());
                            },
                        }
                    }
                }
                label { class: "sal-label",
                    "Stock item"
                    if prod_options.len() > 1 {
                        select {
                            class: "sal-input",
                            value: "{prod_text}",
                            disabled: busy,
                            aria_label: "Initial stock item ID",
                            onchange: move |e| {
                                let mut s = s_prod;
                                s.set(e.value());
                            },
                            for (oid, olabel) in prod_options.clone() {
                                option { key: "{oid}", value: "{oid}", "{olabel}" }
                            }
                        }
                    }
                    if prod_options.len() <= 1 {
                        input {
                            class: "sal-input",
                            value: "{prod_text}",
                            aria_label: "Initial stock item ID",
                            oninput: move |e| {
                                let mut s = s_prod;
                                s.set(e.value());
                            },
                        }
                    }
                }
                label { class: "sal-label",
                    "Count date"
                    input {
                        class: "sal-input sal-res-qty",
                        value: "{date_text}",
                        aria_label: "Initial stock count date",
                        oninput: move |e| {
                            let mut s = s_date;
                            s.set(e.value());
                        },
                    }
                }
                div { class: "sal-action-row",
                    button {
                        class: "sal-btn",
                        aria_label: "Load initial stock selection",
                        onclick: move |_| on_load.call(()),
                        "Load selection"
                    }
                }
                if let Some(error) = &got_sel_failed {
                    { fail_block(error, retry_view) }
                }
            }
            if can_create_wh {
                section { class: "sal-card", aria_label: "Create warehouse",
                    h2 { class: "sal-h2", "Create warehouse" }
                    p { class: "sal-hint", "Your permission is checked again when it is saved." }
                    label { class: "sal-label",
                        "Warehouse code"
                        input {
                            class: "sal-input",
                            value: "{wh_code_text}",
                            disabled: any_busy,
                            aria_label: "Initial warehouse code",
                            oninput: move |e| {
                                let mut s = s_wh_code;
                                s.set(e.value());
                            },
                        }
                    }
                    label { class: "sal-label",
                        "Warehouse name"
                        input {
                            class: "sal-input",
                            value: "{wh_name_text}",
                            disabled: any_busy,
                            aria_label: "Initial warehouse name",
                            oninput: move |e| {
                                let mut s = s_wh_name;
                                s.set(e.value());
                            },
                        }
                    }
                    label { class: "sal-label",
                        "Branch"
                        if branch_options.len() > 1 {
                            select {
                                class: "sal-input",
                                value: "{wh_branch_text}",
                                disabled: any_busy,
                                aria_label: "Initial warehouse branch ID",
                                onchange: move |e| {
                                    let mut s = s_wh_branch;
                                    s.set(e.value());
                                },
                                for (oid, olabel) in branch_options.clone() {
                                    option { key: "{oid}", value: "{oid}", "{olabel}" }
                                }
                            }
                        }
                        if branch_options.len() <= 1 {
                            input {
                                class: "sal-input",
                                value: "{wh_branch_text}",
                                disabled: any_busy,
                                aria_label: "Initial warehouse branch ID",
                                oninput: move |e| {
                                    let mut s = s_wh_branch;
                                    s.set(e.value());
                                },
                            }
                        }
                    }
                    div { class: "sal-action-row",
                        button {
                            class: "sal-btn",
                            disabled: any_busy,
                            aria_label: "Create warehouse",
                            onclick: move |_| on_wh.call(()),
                            "Create warehouse"
                        }
                    }
                    if wh_busy && got_wh_failed.is_none() {
                        p { class: "sal-muted", role: "status", "Working…" }
                    }
                    if wh_held {
                        p { class: "sal-hint", "{HELD_TEXT}" }
                    }
                    if let Some(error) = &got_wh_failed {
                        { fail_block(error, retry_wh) }
                    }
                }
            }
            if can_create_prod {
                section { class: "sal-card", aria_label: "Create stock item",
                    h2 { class: "sal-h2", "Create stock item" }
                    p { class: "sal-hint", "Your permission is checked again when it is saved." }
                    label { class: "sal-label",
                        "SKU"
                        input {
                            class: "sal-input",
                            value: "{prod_sku_text}",
                            disabled: any_busy,
                            aria_label: "Initial stock item SKU",
                            oninput: move |e| {
                                let mut s = s_prod_sku;
                                s.set(e.value());
                            },
                        }
                    }
                    label { class: "sal-label",
                        "Stock item name"
                        input {
                            class: "sal-input",
                            value: "{prod_name_text}",
                            disabled: any_busy,
                            aria_label: "Initial stock item name",
                            oninput: move |e| {
                                let mut s = s_prod_name;
                                s.set(e.value());
                            },
                        }
                    }
                    label { class: "sal-label",
                        "Unit"
                        input {
                            class: "sal-input",
                            value: "{prod_unit_text}",
                            disabled: any_busy,
                            aria_label: "Initial stock item unit",
                            oninput: move |e| {
                                let mut s = s_prod_unit;
                                s.set(e.value());
                            },
                        }
                    }
                    label { class: "sal-label",
                        "Catalogue sale price"
                        input {
                            class: "sal-input sal-res-qty",
                            value: "{prod_price_text}",
                            inputmode: "decimal",
                            disabled: any_busy,
                            aria_label: "Initial stock item price",
                            oninput: move |e| {
                                let mut s = s_prod_price;
                                s.set(e.value());
                            },
                        }
                    }
                    label { class: "sal-label",
                        "Tracking"
                        select {
                            class: "sal-input",
                            value: "{prod_tracking_text}",
                            disabled: any_busy,
                            aria_label: "Initial stock item tracking mode",
                            onchange: move |e| {
                                let mut s = s_prod_tracking;
                                s.set(e.value());
                            },
                            option { value: "", "Choose tracking" }
                            option { value: "none", "No lot/serial tracking" }
                            option { value: "lot", "Lot" }
                            option { value: "serial", "Serial" }
                        }
                    }
                    label { class: "sal-label",
                        "Sales tax (basis points)"
                        input {
                            class: "sal-input sal-res-qty",
                            value: "{prod_tax_text}",
                            inputmode: "numeric",
                            disabled: any_busy,
                            aria_label: "Initial stock item tax basis points",
                            oninput: move |e| {
                                let mut s = s_prod_tax;
                                s.set(e.value());
                            },
                        }
                    }
                    div { class: "sal-action-row",
                        button {
                            class: "sal-btn",
                            disabled: any_busy,
                            aria_label: "Create stock item",
                            onclick: move |_| on_prod.call(()),
                            "Create stock item"
                        }
                    }
                    if prod_busy && got_prod_failed.is_none() {
                        p { class: "sal-muted", role: "status", "Working…" }
                    }
                    if prod_held {
                        p { class: "sal-hint", "{HELD_TEXT}" }
                    }
                    if let Some(error) = &got_prod_failed {
                        { fail_block(error, retry_prod) }
                    }
                }
            }
            if can_seed {
                section { class: "sal-card", aria_label: "Capture initial count",
                    h2 { class: "sal-h2", "Capture initial count" }
                    p { class: "sal-hint", "Your permission is checked again when it is recorded." }
                    label { class: "sal-label",
                        "Counted quantity"
                        input {
                            class: "sal-input sal-res-qty",
                            value: "{qty_text}",
                            inputmode: "decimal",
                            aria_label: "Initial counted quantity",
                            oninput: move |e| {
                                let mut s = s_qty;
                                s.set(e.value());
                            },
                        }
                    }
                    label { class: "sal-label",
                        "Unit cost"
                        input {
                            class: "sal-input sal-res-qty",
                            value: "{cost_text}",
                            inputmode: "decimal",
                            aria_label: "Initial unit cost",
                            oninput: move |e| {
                                let mut s = s_cost;
                                s.set(e.value());
                            },
                        }
                    }
                    label { class: "sal-label",
                        "Reason"
                        textarea {
                            class: "sal-input",
                            rows: "2",
                            value: "{reason_text}",
                            aria_label: "Initial count reason",
                            oninput: move |e| {
                                let mut s = s_reason;
                                s.set(e.value());
                            },
                        }
                    }
                    div { class: "sal-action-row",
                        button {
                            class: "sal-btn",
                            disabled: any_busy,
                            aria_label: "Capture initial count",
                            onclick: move |_| on_seed.call(()),
                            "Capture initial count"
                        }
                    }
                    if busy && got_failed.is_none() {
                        p { class: "sal-muted", role: "status", "Working…" }
                    }
                    if held {
                        p { class: "sal-hint", "{HELD_TEXT}" }
                    }
                    if let Some(error) = &got_failed {
                        { fail_block(error, retry_seed) }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn InitialStockRecord(port: Arc<dyn SalesPort>, holding_slug: String, id: String) -> Element {
    if !is_record_id_ok(&id) {
        return rsx! {
            div { class: "sal-root",
                style { "{CSS}" }
                {head("Initial stock count", &holding_slug)}
                section { class: "sal-card", aria_label: "Initial stock count",
                    h2 { class: "sal-h2", "Initial stock count" }
                    { not_found("Initial stock count") }
                }
            }
        };
    }
    let scope = format!("{}\u{1f}{id}", scope_key(&holding_slug, &port));
    rsx! {
        InitialStockRecordBodyView { key: "{scope}", port: SalPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn InitialStockRecordBodyView(port: SalPort, holding_slug: String, id: String) -> Element {
    initial_stock_record_body(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn initial_stock_record_body(port: Arc<dyn SalesPort>, holding_slug: String, id: String) -> Element {
    let notice = use_signal(|| None::<String>);
    let s_reason = use_signal(String::new);
    let attempt = use_signal(|| None::<IsActAttempt>);
    let failed = use_signal(|| None::<SalesError>);
    let first = port.clone();
    let held_id = id.clone();
    let viewrun = use_resource(move || {
        let p = first.clone();
        let wanted = held_id.clone();
        async move { p.initial_record(&wanted).await }
    });
    let second = port.clone();
    let held_id2 = id.clone();
    let cmdrun = use_resource(move || {
        let p = second.clone();
        let wanted = held_id2.clone();
        async move {
            let a = attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.transition_initial(&wanted, a.act, &a.input, &a.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let outcome = (*cmdrun.read()).clone();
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
                let mut f = failed;
                f.set(None);
                let mut m = notice;
                m.set(Some(is_receipt_text(&receipt)));
                let mut r = s_reason;
                r.set(String::new());
                let mut v = viewrun;
                v.restart();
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
    let busy = attempt.read().is_some();
    let retry_view = Callback::new(move |_: ()| {
        let mut v = viewrun;
        v.restart();
    });
    let retry_cmd = Callback::new(move |_: ()| {
        let mut f = failed;
        f.set(None);
        if attempt.read().is_some() {
            let mut r = cmdrun;
            r.restart();
        } else {
            let mut v = viewrun;
            v.restart();
        }
    });
    let got = viewrun.read();
    let ready_view = match &*got {
        Some(Ok(Some(held))) => Some(held.clone()),
        _ => None,
    };
    let scoped_record = ready_view
        .as_ref()
        .and_then(|held| is_scoped_record(held, &id))
        .cloned();
    let gate_notice = ready_view.as_ref().and_then(|held| {
        if held.available {
            None
        } else {
            Some(
                is_notice(held).unwrap_or_else(|| {
                    "This initial stock count is not available in your current Stock scope."
                        .to_owned()
                }),
            )
        }
    });
    let currency_text = ready_view
        .as_ref()
        .and_then(|held| held.currency.clone())
        .unwrap_or_default();
    let missing = matches!(&*got, Some(Ok(None)))
        || (ready_view.as_ref().is_some_and(|held| held.available) && scoped_record.is_none());
    let waiting = got.is_none();
    let view_error = match &*got {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let record = scoped_record;
    let qty_line = record
        .as_ref()
        .map(|held| {
            let value = if currency_text.is_empty() {
                held.counted_value.clone()
            } else {
                format!("{currency_text} {}", held.counted_value)
            };
            format!(
                "Counted {} {} · Value {} · Version {}",
                held.counted_quantity, held.unit, value, held.version
            )
        })
        .unwrap_or_default();
    let evidence_line = record
        .as_ref()
        .map(|held| join_bits(&[&held.sku, &held.count_date, &held.reason]))
        .unwrap_or_default();
    let journal_text = record.as_ref().and_then(|held| held.journal_id.clone());
    let actions = record.as_ref().map(is_actions).unwrap_or_default();
    let action_targets: Vec<(IsAct, String, i64)> = actions
        .iter()
        .map(|act| {
            let held = record.as_ref().expect("record");
            (*act, held.id.clone(), held.version)
        })
        .collect();
    let record_row = record.as_ref().map(is_record_row);
    let lot_rows = record.as_ref().map(is_lot_rows).unwrap_or_default();
    let decision_rows = record.as_ref().map(is_decision_rows).unwrap_or_default();
    let top_notice = notice.read().clone();
    let got_failed = failed.read().clone();
    let held = busy && got_failed.as_ref().is_some_and(held_retry);
    let reason_text = s_reason.read().clone();
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head("Initial stock count", &holding_slug)}
            section { class: "sal-card", aria_label: "Initial stock count",
                h2 { class: "sal-h2", "Initial stock count" }
                if let Some(text) = &top_notice {
                    p { class: "sal-notice", role: "status", "{text}" }
                }
                if waiting {
                    p { class: "sal-muted", "Loading…" }
                }
                if let Some(error) = &view_error {
                    { fail_block(error, retry_view) }
                }
                if let Some(text) = &gate_notice {
                    p { class: "sal-hint", "{text}" }
                }
                if missing {
                    { not_found("Initial stock count") }
                }
                if let Some(row) = &record_row {
                    div { class: "sal-line",
                        span {
                            span { class: "sal-row-title", "{row.title}" }
                            span { class: "sal-row-sub", "{row.sub}" }
                        }
                        span { class: "sal-row-amount", "{row.amount}" }
                    }
                }
                if let Some(held_record) = &record {
                    p { class: "sal-muted", "{qty_line}" }
                    if !evidence_line.is_empty() {
                        p { class: "sal-muted", "{evidence_line}" }
                    }
                    if let Some(cost) = &held_record.unit_cost {
                        p { class: "sal-muted", "Unit cost: {cost}" }
                    }
                    if let Some(journal) = &journal_text {
                        p { class: "sal-muted", "Posted journal: {journal}" }
                    }
                    if !lot_rows.is_empty() {
                        p { class: "sal-hint", "Lots" }
                        div { class: "sal-rows",
                            for row in lot_rows {
                                div { key: "{row.id}", class: "sal-line",
                                    span {
                                        span { class: "sal-row-title", "{row.title}" }
                                        span { class: "sal-row-sub", "{row.sub}" }
                                    }
                                    span { class: "sal-row-amount", "{row.amount}" }
                                }
                            }
                        }
                    }
                    if !decision_rows.is_empty() {
                        p { class: "sal-hint", "Decisions" }
                        div { class: "sal-rows",
                            for row in decision_rows {
                                div { key: "{row.id}", class: "sal-line",
                                    span {
                                        span { class: "sal-row-title", "{row.title}" }
                                        span { class: "sal-row-sub", "{row.sub}" }
                                    }
                                    span { class: "sal-row-amount", "{row.amount}" }
                                }
                            }
                        }
                    }
                    if !actions.is_empty() {
                        label { class: "sal-label",
                            "Reason"
                            textarea {
                                class: "sal-input",
                                rows: "2",
                                value: "{reason_text}",
                                aria_label: "Initial count decision reason",
                                oninput: move |e| {
                                    let mut s = s_reason;
                                    s.set(e.value());
                                },
                            }
                        }
                        div { class: "sal-action-row",
                            for (act, aid, aver) in action_targets {
                                button {
                                    key: "{act.as_str()}",
                                    class: "sal-btn",
                                    disabled: busy,
                                    aria_label: "{is_act_text(act)}",
                                    onclick: move |_| {
                                        begin_is_action(
                                            act,
                                            aid.clone(),
                                            aver,
                                            s_reason,
                                            attempt,
                                            failed,
                                            notice,
                                        );
                                    },
                                    "{is_act_text(act)}"
                                }
                            }
                        }
                        if busy && got_failed.is_none() {
                            p { class: "sal-muted", role: "status", "Working…" }
                        }
                        if held {
                            p { class: "sal-hint", "{HELD_TEXT}" }
                        }
                        if let Some(error) = &got_failed {
                            { fail_block(error, retry_cmd) }
                        }
                    }
                    div { class: "sal-action-row",
                        button {
                            class: "sal-btn sal-btn-ghost",
                            disabled: busy,
                            aria_label: "Reload initial stock count",
                            onclick: move |_| retry_view.call(()),
                            "Reload count"
                        }
                    }
                }
            }
        }
    }
}

pub fn ec_line_subtotal(line: &EcLine) -> i64 {
    line.price_minor.saturating_mul(line.quantity_milli) / 1000
}

pub fn ec_cart_total(cart: &EcCart) -> i64 {
    cart.lines
        .iter()
        .fold(0i64, |held, line| held.saturating_add(ec_line_subtotal(line)))
}

pub fn ec_cart_record_ok(id: &str) -> bool {
    !id.is_empty()
        && id.trim() == id
        && id.encode_utf16().count() <= 200
        && id != "."
        && id != ".."
        && !id.chars().any(|ch| {
            ch.is_control() || ch.is_whitespace() || matches!(ch, '/' | '\\')
        })
}

pub fn ec_cart_id_pick(text: &str) -> Result<String, String> {
    let held = text.trim().to_owned();
    if ec_cart_record_ok(&held) {
        Ok(held)
    } else {
        Err("Enter the exact ecommerce cart id.".to_owned())
    }
}

pub fn ec_cart_scoped<'a>(
    want_id: &str,
    want_company: Option<&str>,
    cart: &'a EcCart,
) -> Option<&'a EcCart> {
    if !ec_cart_record_ok(want_id)
        || cart.id != want_id
        || !ec_cart_record_ok(&cart.company_id)
    {
        return None;
    }
    if let Some(company) = want_company
        .map(str::trim)
        .filter(|held| !held.is_empty())
    {
        if cart.company_id != company {
            return None;
        }
    }
    if !matches!(cart.status.as_str(), "open" | "checked_out" | "abandoned")
        || !(1..=MAX_SAFE_VERSION).contains(&cart.version)
        || cart.currency.chars().count() != 3
        || !cart.currency.bytes().all(|byte| byte.is_ascii_uppercase())
        || !ec_cart_record_ok(&cart.branch_id)
        || !ec_cart_record_ok(&cart.channel_id)
        || !ec_cart_record_ok(&cart.party_id)
        || !ec_cart_record_ok(&cart.warehouse_id)
        || cart
            .department_id
            .as_deref()
            .is_some_and(|held| !ec_cart_record_ok(held))
        || cart.lines.len() > 10_000
    {
        return None;
    }
    let mut ids = HashSet::new();
    let mut listings = HashSet::new();
    let mut previous: Option<i64> = None;
    for line in &cart.lines {
        if !ec_cart_record_ok(&line.id)
            || !ec_cart_record_ok(&line.listing_id)
            || !ec_cart_record_ok(&line.product_id)
            || !(1..=MAX_SAFE_VERSION).contains(&line.listing_version)
            || !(1..=MAX_SAFE_VERSION).contains(&line.quantity_milli)
            || !(0..=MAX_SAFE_VERSION).contains(&line.price_minor)
            || !(0..=MAX_SAFE_VERSION).contains(&line.ordinal)
            || !ids.insert(line.id.as_str())
            || !listings.insert(line.listing_id.as_str())
            || previous.is_some_and(|held| line.ordinal <= held)
        {
            return None;
        }
        previous = Some(line.ordinal);
    }
    Some(cart)
}

pub fn ec_cart_row(cart: &EcCart) -> Row {
    Row {
        id: cart.id.clone(),
        title: cart.id.clone(),
        sub: join_bits(&[&cart.status, &cart.currency]),
        amount: money(ec_cart_total(cart), &cart.currency),
    }
}

pub fn ec_cart_line_rows(cart: &EcCart) -> Vec<Row> {
    cart.lines
        .iter()
        .map(|line| Row {
            id: line.id.clone(),
            title: line.product_id.clone(),
            sub: join_bits(&[
                &qty_text(line.quantity_milli),
                &money(line.price_minor, &cart.currency),
            ]),
            amount: money(ec_line_subtotal(line), &cart.currency),
        })
        .collect()
}

#[allow(non_snake_case)]
pub fn EcommerceCartRecord(port: Arc<dyn SalesPort>, holding_slug: String, id: String) -> Element {
    if !ec_cart_record_ok(&id) {
        return rsx! {
            div { class: "sal-root",
                style { "{CSS}" }
                {head("Ecommerce cart", &holding_slug)}
                section { class: "sal-card", aria_label: "Ecommerce cart",
                    h2 { class: "sal-h2", "Ecommerce cart" }
                    { not_found("Ecommerce cart") }
                }
            }
        };
    }
    let scope = format!("{}\u{1f}{id}", scope_key(&holding_slug, &port));
    rsx! {
        EcommerceCartRecordBodyView { key: "{scope}", port: SalPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn EcommerceCartRecordBodyView(port: SalPort, holding_slug: String, id: String) -> Element {
    ec_cart_record_body(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn ec_cart_record_body(port: Arc<dyn SalesPort>, holding_slug: String, id: String) -> Element {
    let held_id = id.clone();
    let viewrun = use_resource(move || {
        let p = port.clone();
        let wanted = held_id.clone();
        async move { p.ecommerce_cart(&wanted, None).await }
    });
    let retry_view = Callback::new(move |_: ()| {
        let mut v = viewrun;
        v.restart();
    });
    let got = viewrun.read();
    let ready_cart: Option<EcCart> = match &*got {
        Some(Ok(Some(cart))) => ec_cart_scoped(&id, None, cart).cloned(),
        _ => None,
    };
    let missing = matches!(&*got, Some(Ok(None)))
        || (matches!(&*got, Some(Ok(Some(_)))) && ready_cart.is_none());
    let waiting = got.is_none();
    let view_error = match &*got {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let record_row = ready_cart.as_ref().map(ec_cart_row);
    let line_rows = ready_cart.as_ref().map(ec_cart_line_rows).unwrap_or_default();
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head("Ecommerce cart", &holding_slug)}
            section { class: "sal-card", aria_label: "Ecommerce cart",
                h2 { class: "sal-h2", "Ecommerce cart" }
                if waiting {
                    p { class: "sal-muted", "Loading…" }
                }
                if let Some(error) = &view_error {
                    { fail_block(error, retry_view) }
                }
                if missing {
                    { not_found("Ecommerce cart") }
                }
                if let Some(row) = &record_row {
                    div { class: "sal-line",
                        span {
                            span { class: "sal-row-title", "{row.title}" }
                            span { class: "sal-row-sub", "{row.sub}" }
                        }
                        span { class: "sal-row-amount", "{row.amount}" }
                    }
                }
                if !line_rows.is_empty() {
                    div { class: "sal-rows",
                        for row in line_rows {
                            div { key: "{row.id}", class: "sal-line",
                                span {
                                    span { class: "sal-row-title", "{row.title}" }
                                    span { class: "sal-row-sub", "{row.sub}" }
                                }
                                span { class: "sal-row-amount", "{row.amount}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn EcommerceList(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}ecommerce", scope_key(&holding_slug, &port));
    rsx! {
        EcommerceListBodyView { key: "{scope}", port: SalPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn EcommerceListBodyView(port: SalPort, holding_slug: String) -> Element {
    ecommerce_list_body(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn ecommerce_list_body(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    let cart_text = use_signal(String::new);
    let pick_error = use_signal(|| None::<String>);
    let opened = use_signal(Vec::<String>::new);
    let picked = use_signal(|| None::<String>);
    let first = port.clone();
    let detailrun = use_resource(move || {
        let p = first.clone();
        async move {
            match picked.read().clone() {
                Some(cid) => Some((cid.clone(), p.ecommerce_cart(&cid, None).await)),
                None => None,
            }
        }
    });
    let retry_detail = Callback::new(move |_: ()| {
        let mut d = detailrun;
        d.restart();
    });
    let open_cart = Callback::new(move |_: ()| {
        match ec_cart_id_pick(&cart_text.read()) {
            Ok(cid) => {
                let mut e = pick_error;
                e.set(None);
                let mut list = opened;
                let has = list.read().contains(&cid);
                if !has {
                    list.write().push(cid.clone());
                }
                let mut pk = picked;
                pk.set(Some(cid));
                let mut d = detailrun;
                d.restart();
            }
            Err(message) => {
                let mut e = pick_error;
                e.set(Some(message));
            }
        }
    });
    let got = detailrun.read();
    let picked_now = picked.read().clone();
    let ready_cart: Option<EcCart> = match (&*got, &picked_now) {
        (Some(Some((came, Ok(Some(cart))))), Some(want)) if came == want => {
            ec_cart_scoped(want, None, cart).cloned()
        }
        _ => None,
    };
    let missing = match (&*got, &picked_now) {
        (Some(Some((came, Ok(None)))), Some(want)) => came == want,
        (Some(Some((came, Ok(Some(_))))), Some(want)) => came == want && ready_cart.is_none(),
        _ => false,
    };
    let view_error = match (&*got, &picked_now) {
        (Some(Some((came, Err(error)))), Some(want)) if came == want => Some(error.clone()),
        _ => None,
    };
    let waiting = picked_now.is_some() && ready_cart.is_none() && !missing && view_error.is_none();
    let record_row = ready_cart.as_ref().map(ec_cart_row);
    let line_rows = ready_cart.as_ref().map(ec_cart_line_rows).unwrap_or_default();
    let opened_now = opened.read().clone();
    let pick_message = pick_error.read().clone();
    let cart_text_now = cart_text.read().clone();
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head("Ecommerce carts", &holding_slug)}
            section { class: "sal-card", aria_label: "Ecommerce carts",
                h2 { class: "sal-h2", "Ecommerce carts" }
                label { class: "sal-label",
                    "Cart id"
                    input {
                        class: "sal-input",
                        value: "{cart_text_now}",
                        aria_label: "Ecommerce cart id",
                        oninput: move |e| {
                            let mut ct = cart_text;
                            ct.set(e.value());
                        },
                    }
                }
                div { class: "sal-action-row",
                    button {
                        class: "sal-btn",
                        onclick: move |_| open_cart.call(()),
                        "Open cart"
                    }
                }
                if let Some(message) = &pick_message {
                    p { class: "sal-error", role: "alert", "{message}" }
                }
                if opened_now.is_empty() {
                    div { class: "sal-empty",
                        p { class: "sal-empty-title", "No carts opened yet" }
                        p { class: "sal-muted", "Enter a cart id above to open it here." }
                    }
                }
                div { class: "sal-rows",
                    for cid in opened_now.clone() {
                        button {
                            key: "{cid}",
                            class: if picked_now.as_ref() == Some(&cid) { "sal-row sal-row-active" } else { "sal-row" },
                            aria_pressed: if picked_now.as_ref() == Some(&cid) { "true" } else { "false" },
                            onclick: move |_| {
                                let mut pk = picked;
                                pk.set(Some(cid.clone()));
                                let mut d = detailrun;
                                d.restart();
                            },
                            span {
                                span { class: "sal-row-title", "{cid}" }
                                span { class: "sal-row-sub", "Ecommerce cart" }
                            }
                        }
                    }
                }
                if waiting {
                    p { class: "sal-muted", "Loading…" }
                }
                if let Some(error) = &view_error {
                    { fail_block(error, retry_detail) }
                }
                if missing {
                    { not_found("Ecommerce cart") }
                }
                if let Some(row) = &record_row {
                    div { class: "sal-line",
                        span {
                            span { class: "sal-row-title", "{row.title}" }
                            span { class: "sal-row-sub", "{row.sub}" }
                        }
                        span { class: "sal-row-amount", "{row.amount}" }
                    }
                }
                if !line_rows.is_empty() {
                    div { class: "sal-rows",
                        for row in line_rows {
                            div { key: "{row.id}", class: "sal-line",
                                span {
                                    span { class: "sal-row-title", "{row.title}" }
                                    span { class: "sal-row-sub", "{row.sub}" }
                                }
                                span { class: "sal-row-amount", "{row.amount}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

pub fn ec_listing_scoped<'a>(
    want_id: &str,
    want_company: Option<&str>,
    listing: &'a EcListing,
) -> Option<&'a EcListing> {
    if want_id.trim().is_empty() || listing.id != want_id || listing.company_id.trim().is_empty() {
        return None;
    }
    if let Some(company) = want_company
        .map(str::trim)
        .filter(|held| !held.is_empty())
    {
        if listing.company_id != company {
            return None;
        }
    }
    Some(listing)
}

pub fn ec_listing_row(listing: &EcListing) -> Row {
    let title = if listing.title.trim().is_empty() {
        listing.product_name.clone()
    } else {
        listing.title.clone()
    };
    Row {
        id: listing.id.clone(),
        title,
        sub: join_bits(&[&listing.status, &listing.channel_name]),
        amount: money(listing.price_minor, &listing.currency),
    }
}

pub fn ec_listing_status_text(status: &str) -> String {
    match status {
        "draft" => "Draft".to_owned(),
        "published" => "Published".to_owned(),
        "rejected" => "Rejected".to_owned(),
        "retired" => "Retired".to_owned(),
        other => other.to_owned(),
    }
}

pub fn ec_listing_detail_rows(listing: &EcListing) -> Vec<Row> {
    let mut rows = Vec::new();
    if !listing.product_name.trim().is_empty() || !listing.product_id.trim().is_empty() {
        let title = if listing.product_name.trim().is_empty() {
            listing.product_id.clone()
        } else {
            listing.product_name.clone()
        };
        rows.push(Row {
            id: format!("{}-product", listing.id),
            title,
            sub: listing.product_id.clone(),
            amount: String::new(),
        });
    }
    if !listing.channel_name.trim().is_empty() || !listing.channel_id.trim().is_empty() {
        let title = if listing.channel_name.trim().is_empty() {
            listing.channel_id.clone()
        } else {
            listing.channel_name.clone()
        };
        rows.push(Row {
            id: format!("{}-channel", listing.id),
            title,
            sub: listing.channel_id.clone(),
            amount: String::new(),
        });
    }
    rows.push(Row {
        id: format!("{}-status", listing.id),
        title: ec_listing_status_text(&listing.status),
        sub: format!("version {}", listing.version),
        amount: money(listing.price_minor, &listing.currency),
    });
    rows
}

#[allow(non_snake_case)]
pub fn EcommerceListingRecord(port: Arc<dyn SalesPort>, holding_slug: String, id: String) -> Element {
    let scope = format!("{}\u{1f}{id}", scope_key(&holding_slug, &port));
    rsx! {
        EcommerceListingRecordBodyView { key: "{scope}", port: SalPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn EcommerceListingRecordBodyView(port: SalPort, holding_slug: String, id: String) -> Element {
    ecommerce_listing_record_body(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn ecommerce_listing_record_body(port: Arc<dyn SalesPort>, holding_slug: String, id: String) -> Element {
    let held_id = id.clone();
    let viewrun = use_resource(move || {
        let p = port.clone();
        let wanted = held_id.clone();
        async move { p.ecommerce_listing(&wanted).await }
    });
    let retry_view = Callback::new(move |_: ()| {
        let mut v = viewrun;
        v.restart();
    });
    let got = viewrun.read();
    let ready_listing: Option<EcListing> = match &*got {
        Some(Ok(Some(listing))) => ec_listing_scoped(&id, None, listing).cloned(),
        _ => None,
    };
    let missing = matches!(&*got, Some(Ok(None)))
        || (matches!(&*got, Some(Ok(Some(_)))) && ready_listing.is_none());
    let waiting = got.is_none();
    let view_error = match &*got {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let record_row = ready_listing.as_ref().map(ec_listing_row);
    let detail_rows = ready_listing
        .as_ref()
        .map(ec_listing_detail_rows)
        .unwrap_or_default();
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head("Ecommerce listing", &holding_slug)}
            section { class: "sal-card", aria_label: "Ecommerce listing",
                h2 { class: "sal-h2", "Ecommerce listing" }
                if waiting {
                    p { class: "sal-muted", "Loading…" }
                }
                if let Some(error) = &view_error {
                    { fail_block(error, retry_view) }
                }
                if missing {
                    { not_found("Ecommerce listing") }
                }
                if let Some(row) = &record_row {
                    div { class: "sal-line",
                        span {
                            span { class: "sal-row-title", "{row.title}" }
                            span { class: "sal-row-sub", "{row.sub}" }
                        }
                        span { class: "sal-row-amount", "{row.amount}" }
                    }
                }
                if !detail_rows.is_empty() {
                    div { class: "sal-rows",
                        for row in detail_rows {
                            div { key: "{row.id}", class: "sal-line",
                                span {
                                    span { class: "sal-row-title", "{row.title}" }
                                    span { class: "sal-row-sub", "{row.sub}" }
                                }
                                span { class: "sal-row-amount", "{row.amount}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

pub fn ec_channel_record_ok(id: &str) -> bool {
    !id.is_empty()
        && id.chars().count() <= 200
        && !id.contains('/')
        && !id.contains('\\')
        && !id.chars()
            .any(|character| character.is_control() || character.is_whitespace())
}

pub fn ec_channel_scoped<'a>(
    want_id: &str,
    want_company: Option<&str>,
    channel: &'a EcChannel,
) -> Option<&'a EcChannel> {
    if !ec_channel_record_ok(want_id)
        || channel.id != want_id
        || !ec_channel_record_ok(&channel.company_id)
    {
        return None;
    }
    if let Some(company) = want_company
        .map(str::trim)
        .filter(|held| !held.is_empty())
    {
        if channel.company_id != company {
            return None;
        }
    }
    if channel.name.is_empty()
        || channel.name.chars().count() > 2048
        || channel.name.chars().any(char::is_control)
        || !matches!(channel.channel_type.as_str(), "web" | "marketplace" | "social")
        || channel.configuration_json.is_empty()
        || channel.configuration_json.chars().count() > 64 * 1024
        || channel.configuration_json.chars().any(char::is_control)
        || !matches!(channel.status.as_str(), "draft" | "active" | "rejected" | "retired")
        || !ec_channel_record_ok(&channel.created_by)
        || channel
            .reviewed_by
            .as_deref()
            .is_some_and(|held| !ec_channel_record_ok(held))
        || !(1..=MAX_SAFE_VERSION).contains(&channel.version)
        || !(0..=MAX_SAFE_VERSION).contains(&channel.created_at)
        || !(0..=MAX_SAFE_VERSION).contains(&channel.updated_at)
        || channel.updated_at < channel.created_at
    {
        return None;
    }
    Some(channel)
}

pub fn ec_channel_row(channel: &EcChannel) -> Row {
    let title = if channel.name.trim().is_empty() {
        channel.id.clone()
    } else {
        channel.name.clone()
    };
    Row {
        id: channel.id.clone(),
        title,
        sub: join_bits(&[&channel.status, &channel.channel_type]),
        amount: String::new(),
    }
}

pub fn ec_channel_status_text(status: &str) -> String {
    match status {
        "draft" => "Draft".to_owned(),
        "active" => "Active".to_owned(),
        "rejected" => "Rejected".to_owned(),
        "retired" => "Retired".to_owned(),
        other => other.to_owned(),
    }
}

pub fn ec_channel_detail_rows(channel: &EcChannel) -> Vec<Row> {
    vec![
        Row {
            id: format!("{}-status", channel.id),
            title: ec_channel_status_text(&channel.status),
            sub: format!("version {}", channel.version),
            amount: String::new(),
        },
        Row {
            id: format!("{}-type", channel.id),
            title: channel.channel_type.clone(),
            sub: channel.name.clone(),
            amount: String::new(),
        },
    ]
}

#[allow(non_snake_case)]
pub fn EcommerceChannelRecord(port: Arc<dyn SalesPort>, holding_slug: String, id: String) -> Element {
    if !ec_channel_record_ok(&id) {
        return rsx! {
            div { class: "sal-root",
                style { "{CSS}" }
                {head("Ecommerce channel", &holding_slug)}
                section { class: "sal-card", aria_label: "Ecommerce channel",
                    h2 { class: "sal-h2", "Ecommerce channel" }
                    { not_found("Ecommerce channel") }
                }
            }
        };
    }
    let scope = format!("{}\u{1f}{id}", scope_key(&holding_slug, &port));
    rsx! {
        EcommerceChannelRecordBodyView { key: "{scope}", port: SalPort(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn EcommerceChannelRecordBodyView(port: SalPort, holding_slug: String, id: String) -> Element {
    ec_channel_record_body(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn ec_channel_record_body(port: Arc<dyn SalesPort>, holding_slug: String, id: String) -> Element {
    let held_id = id.clone();
    let viewrun = use_resource(move || {
        let p = port.clone();
        let wanted = held_id.clone();
        async move { p.ecommerce_channel(&wanted).await }
    });
    let retry_view = Callback::new(move |_: ()| {
        let mut v = viewrun;
        v.restart();
    });
    let got = viewrun.read();
    let ready_channel: Option<EcChannel> = match &*got {
        Some(Ok(Some(channel))) => ec_channel_scoped(&id, None, channel).cloned(),
        _ => None,
    };
    let missing = matches!(&*got, Some(Ok(None)))
        || (matches!(&*got, Some(Ok(Some(_)))) && ready_channel.is_none());
    let waiting = got.is_none();
    let view_error = match &*got {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let record_row = ready_channel.as_ref().map(ec_channel_row);
    let detail_rows = ready_channel
        .as_ref()
        .map(ec_channel_detail_rows)
        .unwrap_or_default();
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head("Ecommerce channel", &holding_slug)}
            section { class: "sal-card", aria_label: "Ecommerce channel",
                h2 { class: "sal-h2", "Ecommerce channel" }
                if waiting {
                    p { class: "sal-muted", "Loading…" }
                }
                if let Some(error) = &view_error {
                    { fail_block(error, retry_view) }
                }
                if missing {
                    { not_found("Ecommerce channel") }
                }
                if let Some(row) = &record_row {
                    div { class: "sal-line",
                        span {
                            span { class: "sal-row-title", "{row.title}" }
                            span { class: "sal-row-sub", "{row.sub}" }
                        }
                        span { class: "sal-row-amount", "{row.amount}" }
                    }
                }
                if !detail_rows.is_empty() {
                    div { class: "sal-rows",
                        for row in detail_rows {
                            div { key: "{row.id}", class: "sal-line",
                                span {
                                    span { class: "sal-row-title", "{row.title}" }
                                    span { class: "sal-row-sub", "{row.sub}" }
                                }
                                span { class: "sal-row-amount", "{row.amount}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod scope_tests {
    use super::*;
    use crate::port::Fut;

    struct ScopeStub;

    impl SalesPort for ScopeStub {
        fn list_quotes<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, DocPage> {
            Box::pin(async move {
                Ok(DocPage {
                    items: Vec::new(),
                    next_cursor: None,
                })
            })
        }

        fn get_quote<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Doc>> {
            Box::pin(async move { Ok(None) })
        }

        fn list_orders<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, DocPage> {
            Box::pin(async move {
                Ok(DocPage {
                    items: Vec::new(),
                    next_cursor: None,
                })
            })
        }

        fn get_order<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Doc>> {
            Box::pin(async move { Ok(None) })
        }
    }

    #[test]
    fn scope_key_tracks_port_instance_and_slug() {
        let first: std::sync::Arc<dyn SalesPort> = std::sync::Arc::new(ScopeStub);
        let same = first.clone();
        let switched: std::sync::Arc<dyn SalesPort> = std::sync::Arc::new(ScopeStub);
        assert_eq!(scope_key("acme", &first), scope_key("acme", &same));
        assert_ne!(scope_key("acme", &first), scope_key("acme", &switched));
        assert_ne!(scope_key("acme", &first), scope_key("north", &first));
    }

    #[test]
    fn every_screen_entry_is_keyed_by_scope() {
        let source = include_str!("screens.rs");
        let keyed = source
            .lines()
            .filter(|line| line.contains("BodyView { key:") && !line.contains("contains("))
            .count();
        assert_eq!(keyed, 35);
    }
}

#[cfg(test)]
mod cn_tests {
    use super::*;

    #[test]
    fn cn_settings_input_builds_and_rejects() {
        assert_eq!(
            cn_settings_input("0", "disabled"),
            Ok((0, CnAdapter::Disabled))
        );
        assert_eq!(
            cn_settings_input(" 3 ", "sandbox"),
            Ok((3, CnAdapter::Sandbox))
        );
        assert_eq!(
            cn_settings_input("12", "resend"),
            Ok((12, CnAdapter::Resend))
        );
        for (version, adapter) in [
            ("-1", "sandbox"),
            ("x", "sandbox"),
            ("", "sandbox"),
            ("1.5", "sandbox"),
            ("99999999999999999999", "sandbox"),
            ("0", "pigeon"),
            ("0", ""),
        ] {
            assert!(
                cn_settings_input(version, adapter).is_err(),
                "must reject version={version:?} adapter={adapter:?}"
            );
        }
    }

    #[test]
    fn cn_keys_are_bounded_and_scoped() {
        let nonce = "abcdef0123456789abcdef0123456789";
        let queue = cn_queue_key("ful1", 1, nonce);
        assert!(queue.starts_with("sales-notify-"), "{queue}");
        assert!(queue.contains(nonce), "{queue}");
        assert!(queue.len() <= 200, "{queue}");
        let retry = cn_retry_key("ful1", 1, nonce);
        assert_ne!(queue, retry);
        let reconcile = cn_reconcile_key("ful1", 1, nonce);
        assert_ne!(queue, reconcile);
        assert_ne!(retry, reconcile);
        let settings = cn_settings_key(0, nonce);
        assert!(settings.starts_with("sales-notify-settings-"), "{settings}");
        assert_ne!(cn_settings_key(0, nonce), cn_settings_key(1, nonce));
        let long_id = "x".repeat(400);
        let bounded = cn_queue_key(&long_id, 9, nonce);
        assert!(bounded.len() <= 200, "{}", bounded.len());
        assert!(bounded.contains(nonce), "{bounded}");
        let messy = cn_queue_key("a/b c", 1, nonce);
        assert!(!messy.contains(['/', ' ']), "{messy}");
    }

    #[test]
    fn cn_adapter_text_covers_every_adapter() {
        let texts = [
            cn_adapter_text(CnAdapter::Disabled),
            cn_adapter_text(CnAdapter::Sandbox),
            cn_adapter_text(CnAdapter::Resend),
        ];
        assert!(texts.iter().all(|held| !held.is_empty()));
        assert_ne!(texts[0], texts[1]);
        assert_ne!(texts[1], texts[2]);
    }

    #[test]
    fn cn_texts_match_port_validation() {
        let receipt = CnReceipt {
            id: "ntf1".to_owned(),
            order_id: "o1".to_owned(),
            status: "pending".to_owned(),
            version: 1,
        };
        assert!(cn_done_text(&receipt).contains("pending"));
        let saved = CnSettingsReceipt {
            company_id: "co1".to_owned(),
            adapter: CnAdapter::Sandbox,
            version: 2,
        };
        let text = cn_settings_done_text(&saved);
        assert!(text.contains("version 2"), "{text}");
        assert_eq!(
            cn_note_result("  Delivery at noon  "),
            Ok("Delivery at noon".to_owned())
        );
        assert!(cn_note_result("ab").is_err());
        assert!(cn_note_result(&"é".repeat(501)).is_err());
        assert!(cn_note_result(&"é".repeat(500)).is_ok());
    }

    #[test]
    fn cn_retry_and_reconcile_inputs_build_and_reject() {
        assert_eq!(cn_retry_input("1"), Ok(1));
        assert_eq!(cn_retry_input(" 7 "), Ok(7));
        for version in ["0", "-1", "x", "", "1.5", "99999999999999999999"] {
            assert!(
                cn_retry_input(version).is_err(),
                "must reject version={version:?}"
            );
        }
        assert_eq!(
            cn_reconcile_input("2", " att-9 ", "Provider confirms the send"),
            Ok((
                2,
                "att-9".to_owned(),
                "Provider confirms the send".to_owned()
            ))
        );
        for (version, attempt, reason) in [
            ("0", "att-9", "Provider confirms the send"),
            ("2", "", "Provider confirms the send"),
            ("2", "   ", "Provider confirms the send"),
            ("2", "att-9", "thin"),
            ("2", "att-9", ""),
        ] {
            assert!(
                cn_reconcile_input(version, attempt, reason).is_err(),
                "must reject version={version:?} attempt={attempt:?} reason={reason:?}"
            );
        }
        let long_attempt = "a".repeat(257);
        assert!(cn_reconcile_input("2", &long_attempt, "Provider confirms the send").is_err());
        let long_reason = "é".repeat(1001);
        assert!(cn_reconcile_input("2", "att-9", &long_reason).is_err());
        assert!(cn_reconcile_input("2", "att-9", &"é".repeat(1000)).is_ok());
    }

    #[test]
    fn cn_retry_and_reconcile_texts_report_receipts() {
        let retried = CnReceipt {
            id: "ntf1".to_owned(),
            order_id: "o1".to_owned(),
            status: "pending".to_owned(),
            version: 3,
        };
        let text = cn_retry_done_text(&retried);
        assert!(text.contains("ntf1"), "{text}");
        assert!(text.contains("pending"), "{text}");
        assert!(text.contains("version 3"), "{text}");
        let settled = CnReconcileReceipt {
            id: "ntf1".to_owned(),
            order_id: "o1".to_owned(),
            status: "cancelled".to_owned(),
            version: 4,
            reconciliation_id: "rec7".to_owned(),
        };
        let text = cn_reconcile_done_text(&settled);
        assert!(text.contains("ntf1"), "{text}");
        assert!(text.contains("cancelled"), "{text}");
        assert!(text.contains("version 4"), "{text}");
        assert!(text.contains("rec7"), "{text}");
        let queued = cn_done_text(&CnReceipt {
            id: "ntf9".to_owned(),
            order_id: "o1".to_owned(),
            status: "pending".to_owned(),
            version: 1,
        });
        assert!(queued.contains("ntf9"), "{queued}");
    }

    #[test]
    fn version_parsers_use_max_safe_bound() {
        assert_eq!(MAX_SAFE_VERSION, 9_007_199_254_740_991);
        assert_eq!(
            cn_settings_input("9007199254740991", "sandbox"),
            Ok((MAX_SAFE_VERSION, CnAdapter::Sandbox))
        );
        assert!(cn_settings_input("9007199254740992", "sandbox").is_err());
        assert_eq!(cn_retry_input("9007199254740991"), Ok(MAX_SAFE_VERSION));
        assert!(cn_retry_input("9007199254740992").is_err());
    }

    #[test]
    fn list_failure_hides_paged_rows_and_detail_pick() {
        let doc = |id: &str| Doc {
            id: id.to_owned(),
            number: id.to_owned(),
            counterparty: String::new(),
            total_minor: 0,
            currency: String::new(),
            state: String::new(),
        };
        let page = DocPage {
            items: vec![doc("q1"), doc("q2")],
            next_cursor: None,
        };
        assert!(visible_rows(true, &page).is_empty());
        assert_eq!(visible_rows(false, &page).len(), 2);
        assert!(visible_rows(
            doc_more_denied(Some(&SalesError::Forbidden)),
            &page
        )
        .is_empty());
        assert!(visible_rows(
            doc_more_denied(Some(&SalesError::Unauthorized)),
            &page
        )
        .is_empty());
        assert_eq!(
            visible_rows(
                doc_more_denied(Some(&SalesError::Unavailable("down".to_owned()))),
                &page
            )
            .len(),
            2
        );
        assert!(!doc_more_denied(None));
        let want = Some("q1".to_owned());
        assert_eq!(visible_pick(true, &want), Some("q1".to_owned()));
        assert_eq!(visible_pick(false, &want), None);
        let none: Option<String> = None;
        assert_eq!(visible_pick(true, &none), None);
        let source = include_str!("screens.rs");
        assert!(source.contains("visible_rows(list_error.is_some() || denied, &merged)"));
        assert!(
            source.contains("visible_pick(list_error.is_none() && !waiting && !denied, &want)")
        );
        assert!(source.contains("if let Some(id) = &shown_pick {"));
        assert!(source.contains(
            "let show_more = !waiting && list_error.is_none() && more_error.is_none() && more_cursor.is_some();"
        ));
        assert!(source.contains(
            "if let Some(cursor) = tail.read().clone() {\n            let mut m = more_for;"
        ));
        assert!(source.contains(
            "if let Some(cursor) = more_cursor.clone() {\n                                    let mut m = more_for;"
        ));
    }

    #[test]
    fn td_source_options_dedupe_and_label() {
        let doc = |id: &str, number: &str, counterparty: &str| Doc {
            id: id.to_owned(),
            number: number.to_owned(),
            counterparty: counterparty.to_owned(),
            total_minor: 0,
            currency: "THB".to_owned(),
            state: "draft".to_owned(),
        };
        let quotes = DocPage {
            items: vec![
                doc("q1", "N-1", "Party A"),
                doc("dup", "N-2", "Party B"),
                doc(" ", "N-3", "Blank id"),
            ],
            next_cursor: None,
        };
        let orders = DocPage {
            items: vec![doc("dup", "N-9", "Duplicate"), doc("o2", "", "")],
            next_cursor: None,
        };
        let options = td_source_options(&quotes, &orders);
        assert_eq!(
            options,
            vec![
                TdSourceOption {
                    id: "q1".to_owned(),
                    label: "N-1 · Party A".to_owned(),
                },
                TdSourceOption {
                    id: "dup".to_owned(),
                    label: "N-2 · Party B".to_owned(),
                },
                TdSourceOption {
                    id: "o2".to_owned(),
                    label: "o2".to_owned(),
                },
            ]
        );
        assert!(
            td_source_options(
                &DocPage {
                    items: Vec::new(),
                    next_cursor: None,
                },
                &DocPage {
                    items: Vec::new(),
                    next_cursor: None,
                },
            )
            .is_empty()
        );
    }

    #[test]
    fn td_linked_create_gate_matches_fu_view() {
        let source = crate::port::FuSource {
            id: "o1".to_owned(),
            kind: "sales".to_owned(),
            number: "ORD-1".to_owned(),
            party_name: "Party A".to_owned(),
            state: "confirmed".to_owned(),
        };
        let view = |order: Option<crate::port::FuSource>, can_create: bool| FuView {
            order,
            items: Vec::new(),
            recipients: Vec::new(),
            can_create,
            can_manage: false,
            user_id: "u1".to_owned(),
        };
        assert!(fu_can_create(&view(Some(source.clone()), true)));
        assert!(!fu_can_create(&view(Some(source.clone()), false)));
        assert!(!fu_can_create(&view(None, true)));
        let denied = TdView {
            items: Vec::new(),
            unavailable: Vec::new(),
            observed_at: 0,
            can_create_followup: false,
            can_read_crm: true,
            can_read_documents: true,
        };
        assert!(!td_can_create(&denied));
    }
}

#[cfg(test)]
mod home_tests {
    use super::*;

    fn td_item(id: &str) -> TdItem {
        TdItem {
            id: id.to_owned(),
            kind: "order".to_owned(),
            title: "Task".to_owned(),
            detail: String::new(),
            href: String::new(),
            status: "open".to_owned(),
            queue: "sales".to_owned(),
            responsible_queue: None,
            next_action: None,
            due_at: None,
            blocker: None,
            updated_at: 0,
            relationships: Vec::new(),
        }
    }

    fn fu_item(id: &str, status: &str) -> FuItem {
        FuItem {
            id: id.to_owned(),
            order_id: "o1".to_owned(),
            order_number: "ORD-1".to_owned(),
            customer_name: "Party".to_owned(),
            owner_id: "u1".to_owned(),
            owner_name: "Owner".to_owned(),
            owner_eligible: true,
            due_date: "2026-01-10".to_owned(),
            next_action: "Call".to_owned(),
            status: status.to_owned(),
            version: 1,
        }
    }

    fn price_list(id: &str, status: &str) -> PriceList {
        PriceList {
            id: id.to_owned(),
            company_id: "c1".to_owned(),
            name: "List".to_owned(),
            currency: "THB".to_owned(),
            customer_id: None,
            customer_name: None,
            valid_from: "2026-01-01".to_owned(),
            valid_until: "2026-12-31".to_owned(),
            max_bps: 1000,
            status: status.to_owned(),
            version: 1,
            created_by: "u1".to_owned(),
            approved_by: None,
            approval_reason: None,
            activated_at: None,
        }
    }

    fn svc_product(id: &str) -> SvcProduct {
        SvcProduct {
            id: id.to_owned(),
            sku: "SVC1".to_owned(),
            name: "Service".to_owned(),
            unit: "job".to_owned(),
            price_minor: 1000,
            tax_bps: 700,
            status: "active".to_owned(),
            version: 1,
        }
    }

    #[test]
    fn home_today_tile_counts_items_and_flags_partial_sources() {
        let full = TdView {
            items: vec![td_item("t1"), td_item("t2")],
            unavailable: Vec::new(),
            observed_at: 0,
            can_create_followup: false,
            can_read_crm: true,
            can_read_documents: true,
        };
        assert_eq!(
            home_today_tile(&full),
            ("2".to_owned(), "Your open tasks".to_owned())
        );
        let partial = TdView {
            unavailable: vec!["crm".to_owned()],
            ..full.clone()
        };
        assert_eq!(
            home_today_tile(&partial),
            (
                "2".to_owned(),
                "Your open tasks · some sources unavailable".to_owned()
            )
        );
    }

    #[test]
    fn td_row_shows_due_date_and_overdue_only_when_due() {
        let mut due = td_item("t1");
        due.due_at = Some(1_767_225_600_000);
        let row = td_row(&due, 1_767_225_600_000);
        assert!(row.sub.contains("Due 2026-01-01 00:00"), "{}", row.sub);
        assert!(!row.sub.contains("Overdue"), "{}", row.sub);
        let overdue = td_row(&due, 1_767_225_600_001);
        assert!(overdue.sub.contains("Overdue"), "{}", overdue.sub);
        let mut undated = td_item("t2");
        undated.due_at = Some(0);
        let row = td_row(&undated, 1_767_225_600_001);
        assert!(!row.sub.contains("Due"), "{}", row.sub);
        assert!(!row.sub.contains("1970"), "{}", row.sub);
    }

    #[test]
    fn home_followup_tile_counts_open_only() {
        let view = FuView {
            order: None,
            items: vec![
                fu_item("f1", "open"),
                fu_item("f2", "completed"),
                fu_item("f3", "open"),
            ],
            recipients: Vec::new(),
            can_create: false,
            can_manage: false,
            user_id: "u1".to_owned(),
        };
        assert_eq!(
            home_followup_tile(&view),
            ("2".to_owned(), "Open follow-ups".to_owned())
        );
        let team = FuView {
            can_manage: true,
            ..view
        };
        assert_eq!(
            home_followup_tile(&team),
            ("2".to_owned(), "Open follow-ups · team".to_owned())
        );
    }

    #[test]
    fn fu_list_create_gate_allows_and_denies() {
        let mut view = FuView {
            order: None,
            items: Vec::new(),
            recipients: Vec::new(),
            can_create: true,
            can_manage: false,
            user_id: "u1".to_owned(),
        };
        assert!(fu_list_can_create(&view));
        view.can_create = false;
        assert!(!fu_list_can_create(&view));
    }

    #[test]
    fn home_pricing_tile_counts_lists_and_active() {
        let workspace = PriceWorkspace {
            lists: vec![
                price_list("p1", "draft"),
                price_list("p2", "active"),
                price_list("p3", "active"),
            ],
            items: Vec::new(),
        };
        assert_eq!(
            home_pricing_tile(&workspace),
            ("3".to_owned(), "2 active".to_owned())
        );
    }

    #[test]
    fn home_service_tile_available_and_unavailable() {
        let ready = SvcView {
            company_id: "c1".to_owned(),
            available: true,
            context_key: None,
            currency: Some("THB".to_owned()),
            can_create: false,
            products: vec![svc_product("s1")],
            unavailable_reason: None,
        };
        assert_eq!(
            home_service_tile(&ready),
            ("1".to_owned(), "Catalogue services".to_owned())
        );
        let gated = SvcView {
            available: false,
            unavailable_reason: Some("Posting setup is not ready.".to_owned()),
            ..ready.clone()
        };
        assert_eq!(
            home_service_tile(&gated),
            ("!".to_owned(), "Posting setup is not ready.".to_owned())
        );
        let silent = SvcView {
            unavailable_reason: None,
            ..gated
        };
        assert_eq!(
            home_service_tile(&silent),
            ("!".to_owned(), "Service catalogue unavailable".to_owned())
        );
    }

    #[test]
    fn svc_denied_state_notices_and_blocks_create() {
        let denied = SvcView {
            company_id: "c1".to_owned(),
            available: false,
            context_key: None,
            currency: None,
            can_create: false,
            products: vec![svc_product("s1")],
            unavailable_reason: Some("authority-required".to_owned()),
        };
        assert_eq!(
            svc_notice(&denied),
            vec!["Use a current authorized Sales work role.".to_owned()]
        );
        assert!(!svc_can_create(&denied));
        let purchase = SvcView {
            unavailable_reason: Some("purchase-required".to_owned()),
            ..denied.clone()
        };
        assert_eq!(
            svc_notice(&purchase),
            vec!["Current Sales purchase history access is required.".to_owned()]
        );
        let silent = SvcView {
            unavailable_reason: None,
            ..denied.clone()
        };
        assert_eq!(
            svc_notice(&silent),
            vec!["Use a current authorized Sales work role.".to_owned()]
        );
        let posting_denied = SvcView {
            unavailable_reason: Some("sales-posting-required".to_owned()),
            ..denied.clone()
        };
        assert_eq!(
            svc_notice(&posting_denied),
            vec![
                "Use a current authorized Sales work role.".to_owned(),
                "Prepare and independently review Sales posting before adding services."
                    .to_owned(),
            ]
        );
        let posting = SvcView {
            available: true,
            context_key: Some("ctx".to_owned()),
            unavailable_reason: Some("sales-posting-required".to_owned()),
            ..denied.clone()
        };
        assert_eq!(
            svc_notice(&posting),
            vec!["Prepare and independently review Sales posting before adding services."
                .to_owned()]
        );
        assert!(!svc_can_create(&posting));
        let ready = SvcView {
            available: true,
            context_key: Some("ctx".to_owned()),
            currency: Some("THB".to_owned()),
            can_create: true,
            unavailable_reason: None,
            ..denied
        };
        assert!(svc_notice(&ready).is_empty());
        assert!(svc_can_create(&ready));
    }

    #[test]
    fn home_tile_retryable_only_for_recoverable_failures() {
        assert!(home_tile_retryable(&View::Fail::<DocPage>(&SalesError::Unauthorized)));
        assert!(home_tile_retryable(&View::Fail::<DocPage>(&SalesError::Forbidden)));
        assert!(home_tile_retryable(&View::Fail::<DocPage>(&SalesError::Conflict(
            String::new()
        ))));
        assert!(home_tile_retryable(&View::Fail::<DocPage>(&SalesError::Unavailable(
            "down".to_owned()
        ))));
        assert!(!home_tile_retryable(&View::Fail::<DocPage>(&SalesError::NotFound)));
        assert!(!home_tile_retryable(&View::Fail::<DocPage>(&SalesError::Invalid(
            "bad".to_owned()
        ))));
        let ready = DocPage {
            items: Vec::new(),
            next_cursor: None,
        };
        assert!(!home_tile_retryable(&View::Ready(&ready)));
        assert!(!home_tile_retryable(&View::Wait::<DocPage>));
        let source = include_str!("screens.rs");
        assert!(source.contains("home_tile_retryable(&view((*got_quotes).as_ref()))"));
        assert!(source.contains("home_tile_retryable(&view((*got_pipeline).as_ref()))"));
        assert!(source.contains("retry_quotes.call(())"));
        assert!(source.contains("retry_pipeline.call(())"));
        assert!(source.contains("aria_label: \"Retry quotations\""));
        assert!(source.contains("aria_label: \"Retry pipeline\""));
    }

    #[test]
    fn home_blocker_denied_shows_no_workspace_data() {
        let ready: Option<&SalesError> = None;
        let forbidden = SalesError::Forbidden;
        let unauthorized = SalesError::Unauthorized;
        let not_found = SalesError::NotFound;
        let unavailable = SalesError::Unavailable("down".to_owned());
        assert_eq!(home_blocker(&[ready, Some(&forbidden)]), None);
        assert_eq!(home_blocker(&[ready, Some(&not_found)]), None);
        assert_eq!(home_blocker(&[Some(&forbidden), ready]), None);
        assert_eq!(
            home_blocker(&[Some(&forbidden), Some(&forbidden)]),
            Some(SalesError::Forbidden)
        );
        assert_eq!(
            home_blocker(&[Some(&not_found), Some(&not_found)]),
            Some(SalesError::NotFound)
        );
        assert_eq!(
            home_blocker(&[Some(&forbidden), Some(&not_found)]),
            Some(SalesError::Forbidden)
        );
        assert_eq!(
            home_blocker(&[Some(&not_found), Some(&forbidden)]),
            Some(SalesError::Forbidden)
        );
        assert_eq!(
            home_blocker(&[ready, Some(&unauthorized)]),
            Some(SalesError::Unauthorized)
        );
        assert_eq!(
            home_blocker(&[Some(&forbidden), Some(&unauthorized)]),
            Some(SalesError::Unauthorized)
        );
        assert_eq!(
            home_blocker(&[Some(&unauthorized), Some(&forbidden)]),
            Some(SalesError::Unauthorized)
        );
        assert_eq!(home_blocker(&[ready, Some(&unavailable)]), None);
        assert_eq!(home_blocker(&[]), None);
        assert_eq!(home_blocker(&[ready, ready]), None);
        assert!(
            error_line(&SalesError::Forbidden).contains("permission"),
            "{}",
            error_line(&SalesError::Forbidden)
        );
        assert!(error_line(&SalesError::Unauthorized).contains("Sign-in required"));
        let source = include_str!("screens.rs");
        assert!(source.contains("let blocked = home_blocker(&["));
        assert!(source.contains("home_block(error, retry_all)"));
        assert!(source.contains("if blocked.is_none() {"));
    }

    #[test]
    fn home_blocker_slug_invalid_is_one_generic_blocker() {
        let required = SalesError::Invalid("holding slug is required".to_owned());
        let invalid_slug = SalesError::Invalid("holding slug is invalid".to_owned());
        let other = SalesError::Invalid("bad".to_owned());
        let unauthorized = SalesError::Unauthorized;
        let blocked = home_blocker(&[Some(&required); 7]);
        assert!(matches!(blocked, Some(SalesError::Invalid(_))));
        let text = error_line(blocked.as_ref().expect("slug blocker"));
        assert!(!text.contains("holding slug"), "{text}");
        assert!(matches!(
            home_blocker(&[Some(&invalid_slug)]),
            Some(SalesError::Invalid(_))
        ));
        assert_eq!(
            home_blocker(&[Some(&required), Some(&unauthorized)]),
            Some(SalesError::Unauthorized)
        );
        assert_eq!(home_blocker(&[Some(&other)]), None);
        assert!(home_slug_error(&required));
        assert!(!home_slug_error(&other));
        let source = include_str!("screens.rs");
        assert!(source.contains("fn home_block("));
        assert!(source.contains("home_slug_error(error)"));
    }
}

#[cfg(test)]
mod pipeline_tests {
    use super::*;
    use crate::port::PlPurchase;

    fn sample_row(id: &str, status: &str, stage: Option<&str>) -> PlRow {
        let opportunity = stage.is_some();
        PlRow {
            id: id.to_owned(),
            company_id: "co1".to_owned(),
            branch_id: "br1".to_owned(),
            department_id: None,
            title: "Office installation".to_owned(),
            contact_name: "Nid".to_owned(),
            status: status.to_owned(),
            stage: stage.map(str::to_owned),
            opportunity_id: opportunity.then(|| "opp1".to_owned()),
            expected_minor: opportunity.then_some(150_000),
            currency: opportunity.then(|| "THB".to_owned()),
            close_date: opportunity.then(|| "2026-12-20".to_owned()),
            due_date: "2026-12-05".to_owned(),
            owner_id: "u1".to_owned(),
            owner_name: Some("Nid".to_owned()),
            customer_id: opportunity.then(|| "cust1".to_owned()),
            customer_name: opportunity.then(|| "Northstar".to_owned()),
            version: 1,
            opportunity_version: opportunity.then_some(1),
            updated_at: 100,
        }
    }

    fn pl_view(items: Vec<PlRow>, can_create: bool, purchase: Option<PlPurchase>) -> PlView {
        PlView {
            items,
            forecast: Vec::new(),
            can_create,
            purchase,
            next_cursor: None,
            has_more: false,
        }
    }

    #[test]
    fn pl_stage_text_covers_statuses_and_stages() {
        assert_eq!(pl_stage_text(&sample_row("a", "open", None)), "Lead");
        assert_eq!(
            pl_stage_text(&sample_row("a", "qualified", Some("discovery"))),
            "Discovery"
        );
        assert_eq!(
            pl_stage_text(&sample_row("a", "qualified", Some("won"))),
            "Won"
        );
        assert_eq!(
            pl_stage_text(&sample_row("a", "disqualified", None)),
            "Disqualified"
        );
    }

    #[test]
    fn pl_rows_label_customer_owner_date_and_value() {
        let lead = PlRow {
            owner_name: None,
            ..sample_row("lead-1", "open", None)
        };
        let row = pl_row(&lead);
        assert!(row.sub.contains("Prospect"), "{}", row.sub);
        assert!(row.sub.contains("Lead"), "{}", row.sub);
        assert!(row.sub.contains("Owner unavailable"), "{}", row.sub);
        assert!(row.sub.contains("2026-12-05"), "{}", row.sub);
        assert_eq!(row.amount, "—");
        let opp = sample_row("lead-2", "qualified", Some("proposal"));
        let row = pl_row(&opp);
        assert!(row.sub.contains("Northstar"), "{}", row.sub);
        assert!(row.sub.contains("Proposal"), "{}", row.sub);
        assert!(row.sub.contains("2026-12-20"), "{}", row.sub);
        assert_eq!(row.amount, "1,500.00 THB");
    }

    #[test]
    fn pl_forecast_rows_show_all_three_totals() {
        let mut view = pl_view(Vec::new(), false, None);
        view.forecast = vec![PlForecast {
            currency: "THB".to_owned(),
            unweighted_minor: 150_000,
            weighted_minor: 75_000,
            won_minor: 0,
        }];
        let rows = pl_forecast_rows(&view);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "THB forecast");
        assert!(
            rows[0].sub.contains("Weighted 750.00 THB"),
            "{}",
            rows[0].sub
        );
        assert!(rows[0].sub.contains("Won 0.00 THB"), "{}", rows[0].sub);
        assert_eq!(rows[0].amount, "1,500.00 THB");
    }

    #[test]
    fn pl_can_create_matches_server_purchase_gate() {
        let purchase = |new_work: bool| {
            Some(PlPurchase {
                new_work,
                settle_existing: false,
                history: true,
                revision: "r1".to_owned(),
            })
        };
        assert!(pl_can_create(&pl_view(Vec::new(), true, purchase(true))));
        assert!(pl_can_create(&pl_view(Vec::new(), true, None)));
        assert!(!pl_can_create(&pl_view(Vec::new(), true, purchase(false))));
        assert!(!pl_can_create(&pl_view(Vec::new(), false, purchase(true))));
    }

    #[test]
    fn pl_filters_input_trims_and_rejects() {
        assert_eq!(
            pl_filters_input("  office ", " won "),
            Ok(PlFilters {
                search: "office".to_owned(),
                stage: Some("won".to_owned()),
                cursor: None,
            })
        );
        assert_eq!(
            pl_filters_input("", "").expect("empty stage"),
            PlFilters {
                search: String::new(),
                stage: None,
                cursor: None,
            }
        );
        assert!(pl_filters_input("", "closed").is_err());
        assert!(pl_filters_input(&"x".repeat(201), "").is_err());
        assert!(pl_filters_input("a\tb", "").is_err());
    }

    #[test]
    fn pl_merge_dedupes_and_tail_advances() {
        let first = sample_row("lead-1", "open", None);
        let second = sample_row("lead-2", "qualified", Some("discovery"));
        let seen = vec![first.clone()];
        let mut page = pl_view(vec![first, second.clone()], false, None);
        page.next_cursor = Some("cur2".to_owned());
        page.has_more = true;
        let fresh = pl_merge(&seen, &page);
        assert_eq!(fresh, vec![second]);
        assert_eq!(pl_next_tail("cur1", &page).as_deref(), Some("cur2"));
        assert_eq!(pl_next_tail("cur2", &page), None);
        let mut done = pl_view(Vec::new(), false, None);
        done.next_cursor = Some("cur2".to_owned());
        assert_eq!(pl_next_tail("cur2", &done), None);
    }

    #[test]
    fn home_pipeline_tile_counts_rows_and_opportunities() {
        let view = pl_view(
            vec![
                sample_row("lead-1", "open", None),
                sample_row("lead-2", "qualified", Some("negotiation")),
            ],
            false,
            None,
        );
        assert_eq!(
            home_pipeline_tile(&view),
            ("2".to_owned(), "1 opportunities".to_owned())
        );
    }
}

#[cfg(test)]
mod ed_screen_tests {
    use super::*;
    use crate::port::{EdParty, EdPriceItem, EdPriceList, EdProduct, EdWarehouse};

    fn ed_view() -> EdView {
        EdView {
            currency: "THB".to_owned(),
            parties: vec![
                EdParty {
                    id: "cust-1".to_owned(),
                    name: "Customer One".to_owned(),
                    kind: "customer".to_owned(),
                    status: "active".to_owned(),
                    currency: "THB".to_owned(),
                },
                EdParty {
                    id: "cust-2".to_owned(),
                    name: "Northstar".to_owned(),
                    kind: "customer".to_owned(),
                    status: "active".to_owned(),
                    currency: "THB".to_owned(),
                },
            ],
            products: vec![
                EdProduct {
                    id: "prod-1".to_owned(),
                    sku: "SKU-1".to_owned(),
                    name: "Widget".to_owned(),
                    status: "active".to_owned(),
                    item_type: "stock".to_owned(),
                    price_minor: 12_000,
                    tax_bps: 1000,
                },
                EdProduct {
                    id: "prod-2".to_owned(),
                    sku: "SVC-1".to_owned(),
                    name: "Install".to_owned(),
                    status: "active".to_owned(),
                    item_type: "service".to_owned(),
                    price_minor: 5_000,
                    tax_bps: 700,
                },
            ],
            warehouses: vec![EdWarehouse {
                id: "wh-1".to_owned(),
                name: "Main warehouse".to_owned(),
                status: "active".to_owned(),
            }],
            price_lists: vec![
                EdPriceList {
                    id: "list-1".to_owned(),
                    name: "Trade".to_owned(),
                    customer_id: None,
                    valid_from: "2026-01-01".to_owned(),
                    valid_until: "2026-12-31".to_owned(),
                },
                EdPriceList {
                    id: "list-2".to_owned(),
                    name: "Customer special".to_owned(),
                    customer_id: Some("cust-1".to_owned()),
                    valid_from: "2026-01-01".to_owned(),
                    valid_until: "2026-06-30".to_owned(),
                },
            ],
            price_items: vec![EdPriceItem {
                price_list_id: "list-1".to_owned(),
                product_id: "prod-1".to_owned(),
                price_minor: 9_000,
                tax_bps: 700,
            }],
        }
    }

    #[test]
    fn ed_option_rows_label_and_merge_current() {
        let view = ed_view();
        let parties = ed_party_options(&view, "cust-9");
        assert_eq!(parties[0].0, "");
        assert_eq!(parties[1], ("cust-9".to_owned(), "cust-9".to_owned()));
        assert_eq!(parties[2], ("cust-1".to_owned(), "Customer One".to_owned()));
        let warehouses = ed_warehouse_options(&view, "");
        assert_eq!(warehouses[0].0, "");
        assert_eq!(warehouses[1].1, "Main warehouse");
        let products = ed_product_options(&view, "prod-9");
        assert_eq!(products[0], ("prod-9".to_owned(), "prod-9".to_owned()));
        assert_eq!(products[1].1, "SKU-1 · Widget");
        assert_eq!(products[2].1, "SVC-1 · Install · Service");
        let lists = ed_price_list_options(&view, "cust-2", "");
        assert_eq!(lists.len(), 2);
        assert_eq!(lists[1].0, "list-1");
        assert!(lists[1].1.contains("2026-12-31"));
        let own = ed_price_list_options(&view, "cust-1", "");
        assert_eq!(own.len(), 3);
        assert_eq!(own[2].0, "list-2");
    }

    #[test]
    fn ed_price_for_prefers_approved_list_item() {
        let view = ed_view();
        assert_eq!(
            ed_price_for(&view, "list-1", "prod-1"),
            Some(("90.00".to_owned(), "700".to_owned()))
        );
        assert_eq!(
            ed_price_for(&view, "", "prod-1"),
            Some(("120.00".to_owned(), "1000".to_owned()))
        );
        assert_eq!(
            ed_price_for(&view, "list-1", "prod-2"),
            Some(("50.00".to_owned(), "700".to_owned()))
        );
        assert_eq!(ed_price_for(&view, "", "prod-9"), None);
    }

    #[test]
    fn ed_apply_flow_matches_legacy_editor() {
        let view = ed_view();
        let mut form = doc_new_form();
        form.party = "cust-1".to_owned();
        form.price_list = "list-1".to_owned();
        form.lines[0].product = "prod-1".to_owned();
        ed_apply_party(&mut form, "cust-2");
        assert_eq!(form.party, "cust-2");
        assert_eq!(form.price_list, "");
        ed_apply_price_list(&mut form, &view, "list-1");
        assert_eq!(form.lines[0].price, "90.00");
        assert_eq!(form.lines[0].tax, "700");
        ed_apply_price_list(&mut form, &view, "");
        assert_eq!(form.lines[0].price, "90.00");
        let line_key = form.lines[0].key.clone();
        ed_apply_product(&mut form, &view, &line_key, "prod-2");
        assert_eq!(form.lines[0].product, "prod-2");
        assert_eq!(form.lines[0].price, "50.00");
        assert_eq!(form.lines[0].tax, "700");
        assert_eq!(ed_next_product(&view, &form).as_deref(), Some("prod-1"));
        let input = doc_form_input("sales", &form).expect("form builds");
        assert_eq!(input.party_id, "cust-2");
        assert_eq!(input.lines[0].product_id, "prod-2");
        assert_eq!(input.lines[0].price_minor, 5_000);
    }
}

#[cfg(test)]
mod is_picker_tests {
    use super::*;
    use crate::port::{IsBranch, IsSelection, IsWarehouse};

    fn view() -> IsView {
        IsView {
            company_id: "co1".to_owned(),
            available: true,
            currency: Some("THB".to_owned()),
            document_currency: Some("THB".to_owned()),
            context_key: None,
            unavailable_reason: Some("selection-required".to_owned()),
            can_prepare: false,
            can_create_warehouse: false,
            can_create_product: false,
            selection: IsSelection {
                warehouse_id: Some("wh-1".to_owned()),
                product_id: Some("prod-1".to_owned()),
                count_date: Some("2026-01-15".to_owned()),
            },
            goods_configured: true,
            variance_account_available: true,
            posting_period_available: true,
            warehouses: vec![
                IsWarehouse {
                    id: Some("wh-1".to_owned()),
                    name: Some("Main warehouse".to_owned()),
                    branch_id: Some("br-1".to_owned()),
                },
                IsWarehouse {
                    id: None,
                    name: Some("Nameless branch store".to_owned()),
                    branch_id: None,
                },
                IsWarehouse {
                    id: Some("wh-2".to_owned()),
                    name: None,
                    branch_id: None,
                },
            ],
            branches: vec![IsBranch {
                id: Some("br-1".to_owned()),
                name: Some("Bangkok".to_owned()),
            }],
            products: vec![
                IsProduct {
                    id: Some("prod-1".to_owned()),
                    sku: Some("SKU-1".to_owned()),
                    name: Some("Widget".to_owned()),
                    unit: Some("each".to_owned()),
                    tracking_mode: Some("none".to_owned()),
                },
                IsProduct {
                    id: Some("  ".to_owned()),
                    sku: Some("SKU-X".to_owned()),
                    name: Some("Blank id".to_owned()),
                    unit: None,
                    tracking_mode: None,
                },
                IsProduct {
                    id: Some("prod-2".to_owned()),
                    sku: None,
                    name: None,
                    unit: None,
                    tracking_mode: None,
                },
            ],
            record: None,
        }
    }

    #[test]
    fn is_picker_options_label_choices_and_skip_id_less() {
        let held = view();
        let warehouses = is_warehouse_options(&held, "wh-1");
        assert_eq!(
            warehouses,
            vec![
                (String::new(), "Select warehouse".to_owned()),
                ("wh-1".to_owned(), "Main warehouse · Bangkok".to_owned()),
                ("wh-2".to_owned(), "wh-2".to_owned()),
            ]
        );
        let products = is_product_options(&held, "prod-1");
        assert_eq!(
            products,
            vec![
                (String::new(), "Select stock item".to_owned()),
                ("prod-1".to_owned(), "SKU-1 · Widget · each".to_owned()),
                ("prod-2".to_owned(), "prod-2".to_owned()),
            ]
        );
    }

    #[test]
    fn is_picker_options_merge_current_after_placeholder() {
        let held = view();
        let warehouses = is_warehouse_options(&held, "wh-9");
        assert_eq!(warehouses[0].0, "");
        assert_eq!(warehouses[1], ("wh-9".to_owned(), "wh-9".to_owned()));
        assert_eq!(warehouses[2].0, "wh-1");
        let products = is_product_options(&held, "prod-9");
        assert_eq!(products[1], ("prod-9".to_owned(), "prod-9".to_owned()));
        assert_eq!(products[2].0, "prod-1");
        let empty = is_product_options(&held, "");
        assert_eq!(empty.len(), 3);
        assert_eq!(empty[0].0, "");
    }

    #[test]
    fn is_picker_options_empty_view_keeps_placeholder_only() {
        let mut held = view();
        held.warehouses.clear();
        held.products.clear();
        assert_eq!(
            is_warehouse_options(&held, ""),
            vec![(String::new(), "Select warehouse".to_owned())]
        );
        assert_eq!(
            is_product_options(&held, "prod-1"),
            vec![
                (String::new(), "Select stock item".to_owned()),
                ("prod-1".to_owned(), "prod-1".to_owned()),
            ]
        );
    }

    #[test]
    fn is_master_create_gates_match_legacy_flags() {
        let mut held = view();
        assert!(!is_can_create_warehouse(&held));
        assert!(!is_can_create_product(&held));
        held.can_create_warehouse = true;
        held.can_create_product = true;
        assert!(is_can_create_warehouse(&held));
        assert!(is_can_create_product(&held));
        held.branches.clear();
        assert!(!is_can_create_warehouse(&held));
        held.available = false;
        assert!(!is_can_create_product(&held));
    }

    #[test]
    fn is_master_create_inputs_trim_and_validate() {
        let warehouse =
            is_warehouse_create_input(" WH1 ", " Main Warehouse ", " br-1 ").expect("warehouse");
        assert_eq!(warehouse.code, "WH1");
        assert_eq!(warehouse.name, "Main Warehouse");
        assert_eq!(warehouse.branch_id, "br-1");
        assert!(is_warehouse_create_input("W", "Main Warehouse", "br-1").is_err());
        assert!(is_warehouse_create_input("WH1", "M", "br-1").is_err());
        assert!(is_warehouse_create_input("WH1", "Main Warehouse", " ").is_err());
        assert!(is_warehouse_create_input("WH1", "Main Warehouse", "br/1").is_err());
        let product =
            is_product_create_input(" AB-1 ", " Widget ", " each ", "12.5", "lot", "700")
                .expect("product");
        assert_eq!(product.sku, "AB-1");
        assert_eq!(product.price_minor, 1250);
        assert_eq!(product.tax_bps, 700);
        assert_eq!(product.tracking_mode, "lot");
        assert!(is_product_create_input("A", "Widget", "each", "1", "lot", "0").is_err());
        assert!(is_product_create_input("AB-1", "Widget", "", "1", "lot", "0").is_err());
        assert!(is_product_create_input("AB-1", "Widget", "each", "1.234", "lot", "0").is_err());
        assert!(is_product_create_input("AB-1", "Widget", "each", "1", "batch", "0").is_err());
        assert!(is_product_create_input("AB-1", "Widget", "each", "1", "lot", "10001").is_err());
        assert!(is_product_create_input("AB-1", "Widget", "each", "1", "lot", "-1").is_err());
    }

    #[test]
    fn is_master_branch_options_skip_id_less_and_merge_current() {
        let mut held = view();
        held.branches.push(IsBranch {
            id: None,
            name: Some("Nameless".to_owned()),
        });
        held.branches.push(IsBranch {
            id: Some("br-1".to_owned()),
            name: Some("Duplicate".to_owned()),
        });
        let options = is_branch_options(&held, "br-9");
        assert_eq!(
            options,
            vec![
                (String::new(), "Select branch".to_owned()),
                ("br-9".to_owned(), "br-9".to_owned()),
                ("br-1".to_owned(), "Bangkok".to_owned()),
            ]
        );
        assert_eq!(is_branch_options(&held, "")[1].0, "br-1");
    }

    #[test]
    fn is_master_create_keys_are_pinned() {
        assert_eq!(
            is_warehouse_key("nonce1"),
            "sales-initial-warehouse-nonce1"
        );
        assert_eq!(is_product_key("nonce1"), "sales-initial-product-nonce1");
    }

    fn record() -> IsRecord {
        IsRecord {
            id: "count-1".to_owned(),
            number: "IC-1".to_owned(),
            status: "draft".to_owned(),
            version: 1,
            count_date: "2026-01-15".to_owned(),
            reason: "Opening count".to_owned(),
            warehouse_id: "wh-1".to_owned(),
            warehouse_name: "Main warehouse".to_owned(),
            product_id: "prod-1".to_owned(),
            sku: "SKU-1".to_owned(),
            product_name: "Widget".to_owned(),
            unit: "each".to_owned(),
            tracking_mode: "none".to_owned(),
            counted_quantity: "10".to_owned(),
            counted_value: "100.00".to_owned(),
            unit_cost: Some("10.00".to_owned()),
            journal_id: Some("journal-1".to_owned()),
            can_submit: true,
            can_approve: false,
            can_post: false,
            can_reject: false,
            can_cancel: true,
            lots: Vec::new(),
            decisions: Vec::new(),
        }
    }

    #[test]
    fn is_record_detail_scope_allows_only_available_matching_record() {
        let mut held = view();
        held.record = Some(record());
        assert!(is_scoped_record(&held, "count-1").is_some());
        assert!(is_scoped_record(&held, "count-2").is_none());
        held.available = false;
        assert!(is_scoped_record(&held, "count-1").is_none());
    }

    #[test]
    fn is_record_id_rejects_malformed_route_ids() {
        assert!(is_record_id_ok("count-1"));
        for bad in ["", " count-1 ", "count/1", "count\\1", "..", ".", "count 1"] {
            assert!(!is_record_id_ok(bad), "{bad:?}");
        }
        assert!(!is_record_id_ok(&"x".repeat(201)));
    }

    #[test]
    fn is_master_create_inputs_disabled_while_busy() {
        let source = include_str!("screens.rs");
        for label in [
            "Initial warehouse code",
            "Initial warehouse name",
            "Initial warehouse branch ID",
            "Initial stock item SKU",
            "Initial stock item name",
            "Initial stock item unit",
            "Initial stock item price",
            "Initial stock item tax basis points",
        ] {
            let needle = format!("aria_label: \"{label}\"");
            let mut found = source.match_indices(&needle);
            let first = found.next().expect(label);
            for (at, _) in std::iter::once(first).chain(found) {
                let before = &source[..at];
                let prev = before.rfind("aria_label:").unwrap_or(0);
                assert!(
                    before[prev..].contains("disabled: any_busy,"),
                    "{label} must be disabled while busy"
                );
            }
        }
    }
}

#[cfg(test)]
mod dl_screen_tests {
    use super::*;
    use crate::port::{DlAllocationIn, DlLineIn};

    fn line(item_type: &str, quantity_milli: i64, fulfilled_milli: i64) -> Line {
        Line {
            id: "line-1".to_owned(),
            product_id: "prod-1".to_owned(),
            tax_bps: 700,
            sku: "SKU-1".to_owned(),
            description: "Widget".to_owned(),
            quantity_milli,
            fulfilled_milli,
            price_minor: 1000,
            subtotal_minor: 1000,
            tax_minor: 70,
            ordinal: 0,
            item_type: item_type.to_owned(),
            unit: "each".to_owned(),
        }
    }

    fn detail(state: &str, lines: Vec<Line>) -> Detail {
        Detail {
            doc: Doc {
                id: "o1".to_owned(),
                number: "ORD-9001".to_owned(),
                counterparty: "Northstar".to_owned(),
                total_minor: 1070,
                currency: "THB".to_owned(),
                state: state.to_owned(),
            },
            party_id: "party-1".to_owned(),
            warehouse_id: Some("wh-1".to_owned()),
            price_list_id: None,
            discount_reason: None,
            version: 2,
            order_date: "2026-11-01".to_owned(),
            due_date: "2026-12-15".to_owned(),
            note: String::new(),
            subtotal_minor: 1000,
            tax_minor: 70,
            discount_approval_required: false,
            lines,
        }
    }

    #[test]
    fn dl_show_gates_kind_state_and_stock() {
        let stock_open = detail("confirmed", vec![line("stock", 2000, 500)]);
        assert!(dl_show("sales", &stock_open));
        assert!(!dl_show("quote", &stock_open));
        assert!(dl_show(
            "sales",
            &detail("partially_fulfilled", vec![line("stock", 2000, 500)])
        ));
        assert!(!dl_show(
            "sales",
            &detail("draft", vec![line("stock", 2000, 0)])
        ));
        assert!(!dl_show(
            "sales",
            &detail("confirmed", vec![line("service", 2000, 0)])
        ));
        assert!(!dl_show(
            "sales",
            &detail("confirmed", vec![line("stock", 2000, 2000)])
        ));
        assert!(!dl_show(
            "sales",
            &detail("fulfilled", vec![line("stock", 2000, 0)])
        ));
    }

    #[test]
    fn dl_form_input_untracked_and_tracked() {
        let untracked = dl_form_input(
            "2026-11-01",
            "2026-12-01",
            "  Van left at noon  ",
            "2",
            "",
            "",
            "each",
            3000,
            "line-1",
        )
        .expect("untracked delivery");
        assert_eq!(untracked.date, "2026-12-01");
        assert_eq!(untracked.reason, Some("Van left at noon".to_owned()));
        assert_eq!(untracked.line.quantity_milli, 2000);
        assert!(untracked.line.allocations.is_empty());

        let tracked = dl_form_input(
            "2026-11-01",
            "2026-12-01",
            "   ",
            "1.5",
            "  lot-1  ",
            "1.5",
            "each",
            3000,
            "line-1",
        )
        .expect("tracked delivery");
        assert_eq!(tracked.reason, None);
        assert_eq!(
            tracked.line.allocations,
            vec![DlAllocationIn {
                lot_id: "lot-1".to_owned(),
                quantity_milli: 1500,
            }]
        );
        assert_eq!(tracked.line.line_id, "line-1");
        assert_eq!(
            tracked.line,
            DlLineIn {
                line_id: "line-1".to_owned(),
                quantity_milli: 1500,
                allocations: tracked.line.allocations.clone(),
            }
        );
    }

    #[test]
    fn dl_form_input_rejects_invalid_rows() {
        let cases: Vec<(&str, &str, &str, &str, &str, &str)> = vec![
            ("2026-10-31", "", "", "1", "", ""),
            ("not-a-date", "", "", "1", "", ""),
            ("2026-12-01", "", "", "0", "", ""),
            ("2026-12-01", "", "", "abc", "", ""),
            ("2026-12-01", "", "", "4", "", ""),
            ("2026-12-01", "", "", "1", "lot-1", ""),
            ("2026-12-01", "", "", "1", "", "1"),
            ("2026-12-01", "", "", "2", "lot-1", "1"),
            ("2026-12-01", "", "", "1", "lot-1", "x"),
        ];
        for (date, reason, _unused, qty, lot, lot_qty) in cases {
            let err = dl_form_input(
                "2026-11-01",
                date,
                reason,
                qty,
                lot,
                lot_qty,
                "each",
                3000,
                "line-1",
            )
            .expect_err("invalid delivery row must fail");
            assert!(!err.trim().is_empty());
        }
        let long_reason = "x".repeat(1001);
        assert!(
            dl_form_input(
                "2026-11-01",
                "2026-12-01",
                &long_reason,
                "1",
                "",
                "",
                "each",
                3000,
                "line-1",
            )
            .is_err()
        );
    }

    #[test]
    fn dl_key_is_bounded_and_version_bound() {
        assert_eq!(dl_key("o1", 2, "abc123"), "sales-deliver-o1-v2-abc123");
        let long_id = "o".repeat(400);
        let key = dl_key(&long_id, 2, "abc123");
        assert!(key.starts_with("sales-deliver-"));
        assert!(key.len() <= 200, "key too long: {}", key.len());
        assert_ne!(dl_key("o1", 2, "abc123"), dl_key("o1", 3, "abc123"));
    }
}

#[cfg(test)]
mod pl_write_screen_tests {
    use super::*;

    fn row(status: &str, stage: Option<&str>) -> PlRow {
        PlRow {
            id: "lead-1".to_owned(),
            company_id: "co-1".to_owned(),
            branch_id: "branch-1".to_owned(),
            department_id: None,
            title: "Office installation".to_owned(),
            contact_name: "Synthetic contact".to_owned(),
            status: status.to_owned(),
            stage: stage.map(str::to_owned),
            opportunity_id: stage.map(|_| "opp-1".to_owned()),
            expected_minor: None,
            currency: None,
            close_date: None,
            due_date: "2026-11-20".to_owned(),
            owner_id: "user-1".to_owned(),
            owner_name: Some("Owner One".to_owned()),
            customer_id: Some("customer-1".to_owned()),
            customer_name: Some("Customer".to_owned()),
            version: 2,
            opportunity_version: stage.map(|_| 4),
            updated_at: 1_700_000_000_000,
        }
    }

    #[test]
    fn pl_lead_form_builds_and_rejects() {
        let built = pl_lead_form_input(
            " branch-1 ",
            "Office installation",
            "Synthetic contact",
            "contact@example.test",
            "referral",
            "",
            "",
            "",
            "",
            "Install office",
            "2026-11-20",
        )
        .expect("valid lead form");
        assert_eq!(built.branch_id, "branch-1");
        assert_eq!(built.account_id, None);
        assert_eq!(built.contact_id, None);
        assert_eq!(built.source_evidence, None);
        assert_eq!(built.source_kind, None);
        for (title, contact, account, contact_id) in [
            ("ab", "Synthetic contact", "", ""),
            ("Office installation", "x", "", ""),
            ("Office installation", "Synthetic contact", "", "contact-1"),
        ] {
            assert!(
                pl_lead_form_input(
                    "branch-1",
                    title,
                    contact,
                    "contact@example.test",
                    "referral",
                    "",
                    account,
                    contact_id,
                    "",
                    "Install office",
                    "2026-11-20",
                )
                .is_err(),
                "must reject title={title:?} contact={contact:?} account={account:?} contact_id={contact_id:?}"
            );
        }
        assert!(
            pl_lead_form_input(
                "branch-1",
                "Office installation",
                "Synthetic contact",
                "contact@example.test",
                "referral",
                "ok",
                "",
                "",
                "",
                "Install office",
                "2026-11-20",
            )
            .is_err()
        );
        assert!(
            pl_lead_form_input(
                "branch-1",
                "Office installation",
                "Synthetic contact",
                "contact@example.test",
                "referral",
                "",
                "",
                "",
                "",
                "Install office",
                "2026-02-30",
            )
            .is_err()
        );
        let linked = pl_lead_form_input(
            "branch-1",
            "Office installation",
            "Synthetic contact",
            "contact@example.test",
            "referral",
            "Partner introduction",
            "account-9",
            "contact-9",
            "campaign-3",
            "Install office",
            "2026-11-20",
        )
        .expect("linked lead form");
        assert_eq!(linked.account_id.as_deref(), Some("account-9"));
        assert_eq!(linked.contact_id.as_deref(), Some("contact-9"));
        assert_eq!(linked.campaign_id.as_deref(), Some("campaign-3"));
        assert_eq!(
            linked.source_evidence.as_deref(),
            Some("Partner introduction")
        );
    }

    #[test]
    fn pl_qualify_and_lead_change_inputs_validate() {
        let built = pl_qualify_input("customer-1", "1000.00", "2026-11-30", "Reviewed customer")
            .expect("valid qualify");
        assert_eq!(built.expected_value, "1000.00");
        for value in [
            "",
            "1.005",
            ".5",
            "1000.",
            "12a",
            "-5",
            "1234567890123",
            "1,000.00",
        ] {
            assert!(
                pl_qualify_input("customer-1", value, "2026-11-30", "Reviewed customer").is_err(),
                "must reject value {value:?}"
            );
        }
        assert!(pl_qualify_input("customer-1", "1000", "2026-11-30", "Reviewed customer").is_ok());
        assert!(pl_qualify_input("customer-1", "1000", "2026-11-30", "no").is_err());
        assert!(pl_qualify_input("", "1000", "2026-11-30", "Reviewed customer").is_err());
        let reassign = pl_lead_change_input(
            PlLeadAct::Reassign,
            "user-2",
            "2026-12-01",
            "Owner on leave",
        )
        .expect("valid reassign");
        assert_eq!(reassign.owner_id.as_deref(), Some("user-2"));
        assert_eq!(reassign.due_date.as_deref(), Some("2026-12-01"));
        assert!(
            pl_lead_change_input(PlLeadAct::Reassign, "", "2026-12-01", "Owner on leave").is_err()
        );
        assert!(
            pl_lead_change_input(
                PlLeadAct::Reassign,
                "user-2",
                "2026-13-01",
                "Owner on leave"
            )
            .is_err()
        );
        let disqualify =
            pl_lead_change_input(PlLeadAct::Disqualify, "", "", "Not a fit").expect("disqualify");
        assert_eq!(disqualify.owner_id, None);
        assert!(pl_lead_change_input(PlLeadAct::Reopen, "", "", "ab").is_err());
    }

    #[test]
    fn pl_opp_input_validates_per_action() {
        let link = pl_opp_input(
            PlOppAct::LinkQuote,
            "quote-1",
            "3",
            "",
            "",
            "",
            "",
            "price",
            "Quotation approved",
        )
        .expect("valid link");
        assert_eq!(link.quote_version, Some(3));
        assert_eq!(link.loss_reason, None);
        assert!(
            pl_opp_input(
                PlOppAct::LinkQuote,
                "quote-1",
                "0",
                "",
                "",
                "",
                "",
                "price",
                "Quotation approved",
            )
            .is_err()
        );
        assert!(
            pl_opp_input(
                PlOppAct::Win,
                "",
                "",
                "",
                "2",
                "",
                "",
                "price",
                "Order confirmed",
            )
            .is_err()
        );
        let win_pms = pl_opp_input(
            PlOppAct::WinPms,
            "",
            "",
            "",
            "",
            "reservation-1",
            "property-1",
            "price",
            "Stay confirmed",
        )
        .expect("valid win-pms");
        assert_eq!(win_pms.reservation_id.as_deref(), Some("reservation-1"));
        assert!(
            pl_opp_input(
                PlOppAct::WinPms,
                "",
                "",
                "",
                "",
                "reservation-1",
                "",
                "price",
                "Stay confirmed",
            )
            .is_err()
        );
        let lose = pl_opp_input(
            PlOppAct::Lose,
            "",
            "",
            "",
            "",
            "",
            "",
            "competitor",
            "Budget cut",
        )
        .expect("valid lose");
        assert_eq!(lose.loss_reason.as_deref(), Some("competitor"));
        assert!(
            pl_opp_input(
                PlOppAct::Lose,
                "",
                "",
                "",
                "",
                "",
                "",
                "weather",
                "Budget cut",
            )
            .is_err()
        );
        assert!(pl_opp_input(PlOppAct::Negotiate, "", "", "", "", "", "", "", "In talks",).is_ok());
        assert!(pl_opp_input(PlOppAct::Reopen, "", "", "", "", "", "", "", "no",).is_err());
    }

    #[test]
    fn pl_gates_follow_row_state() {
        let open = row("open", None);
        assert!(pl_open_lead(&open));
        assert!(pl_can_reassign(&open));
        assert!(!pl_can_reopen_lead(&open));
        assert!(!pl_can_move_opp(&open));
        assert!(!pl_can_reopen_opp(&open));
        let discovery = row("qualified", Some("discovery"));
        assert!(!pl_open_lead(&discovery));
        assert!(pl_can_move_opp(&discovery));
        assert!(pl_can_reassign(&discovery));
        let negotiation = row("qualified", Some("negotiation"));
        assert!(pl_can_move_opp(&negotiation));
        let won = row("qualified", Some("won"));
        assert!(!pl_can_reassign(&won));
        assert!(!pl_can_move_opp(&won));
        assert!(!pl_can_reopen_opp(&won));
        let lost = row("qualified", Some("lost"));
        assert!(pl_can_reopen_opp(&lost));
        assert!(!pl_can_move_opp(&lost));
        assert!(pl_can_reassign(&lost));
        let disqualified = row("disqualified", None);
        assert!(pl_can_reopen_lead(&disqualified));
        assert!(!pl_can_reassign(&disqualified));
        assert!(!pl_open_lead(&disqualified));
    }

    #[test]
    fn pl_write_keys_are_bounded_and_scoped() {
        let nonce = "abcdef0123456789abcdef0123456789";
        let create = pl_create_key(nonce);
        assert!(create.starts_with("sales-lead-new-"), "{create}");
        assert!(create.len() <= 180, "{create}");
        let qualify = pl_qualify_key("lead-1", 2, nonce);
        assert!(qualify.starts_with("sales-qualify-lead-1-"), "{qualify}");
        assert_ne!(qualify, pl_qualify_key("lead-1", 3, nonce));
        let reassign = pl_lead_act_key("lead-1", PlLeadAct::Reassign, 2, nonce);
        assert_ne!(
            reassign,
            pl_lead_act_key("lead-1", PlLeadAct::Disqualify, 2, nonce)
        );
        let link = pl_opp_act_key("lead-1", PlOppAct::LinkQuote, 4, nonce);
        assert!(link.starts_with("sales-opp-lead-1-"), "{link}");
        assert_ne!(link, pl_opp_act_key("lead-1", PlOppAct::Win, 4, nonce));
        assert_ne!(create, qualify);
        let long_id = "l".repeat(400);
        assert!(pl_qualify_key(&long_id, 2, nonce).len() <= 180);
        assert!(pl_opp_act_key(&long_id, PlOppAct::WinPms, 2, nonce).len() <= 180);
    }

    #[test]
    fn pl_done_texts_name_receipts() {
        let created = PlLeadReceipt {
            id: "lead-9".to_owned(),
            version: 1,
            opportunity_id: None,
        };
        assert!(pl_create_done(&created).contains("lead-9"));
        let qualified = PlLeadReceipt {
            opportunity_id: Some("opp-9".to_owned()),
            ..created.clone()
        };
        let qualified_text = pl_qualify_done(&qualified);
        assert!(qualified_text.contains("opp-9"), "{qualified_text}");
        assert!(pl_lead_done(PlLeadAct::Disqualify, &created).contains("disqualified"));
        let opp = PlOppReceipt {
            id: "lead-9".to_owned(),
            version: 5,
            lead_version: 3,
            stage: "proposal".to_owned(),
        };
        assert!(pl_opp_done(&opp).contains("proposal"));
        assert_eq!(pl_act_text(PlOppAct::WinPms), "Record win from reservation");
        assert_eq!(pl_loss_text("no_response"), "No response");
    }
}

#[cfg(test)]
mod held_outcome_tests {
    use super::*;

    #[test]
    fn held_deliver_retries_with_original_key_after_selection_change() {
        let nonce = "abcdef0123456789abcdef0123456789";
        let attempt = DlAttempt {
            id: "o1".to_owned(),
            version: 2,
            date: "2026-12-01".to_owned(),
            reason: None,
            lines: vec![DlLineIn {
                line_id: "line-1".to_owned(),
                quantity_milli: 1000,
                allocations: Vec::new(),
            }],
            key: dl_key("o1", 2, nonce),
        };
        let held: Result<(), SalesError> =
            Err(SalesError::Unavailable("outcome unknown".to_owned()));
        assert!(outcome_applies(&held, false));
        assert!(outcome_keeps_attempt(&held));
        assert_eq!(attempt.key, dl_key("o1", 2, nonce));
        let note = CnAttempt {
            id: "o1".to_owned(),
            fulfillment_id: "ful-1".to_owned(),
            version: 1,
            note: "Arriving at noon".to_owned(),
            key: cn_queue_key("ful-1", 1, nonce),
        };
        assert!(outcome_applies(&held, false));
        assert!(outcome_keeps_attempt(&held));
        assert_eq!(note.key, cn_queue_key("ful-1", 1, nonce));
        let definitive: Result<(), SalesError> =
            Err(SalesError::Invalid("no longer valid".to_owned()));
        assert!(!outcome_keeps_attempt(&definitive));
        assert!(!outcome_applies(&definitive, false));
        assert!(outcome_applies(&definitive, true));
        let denied: Result<(), SalesError> = Err(SalesError::Forbidden);
        assert!(!outcome_keeps_attempt(&denied));
        assert!(!outcome_applies(&denied, false));
        let unauth: Result<(), SalesError> = Err(SalesError::Unauthorized);
        assert!(outcome_keeps_attempt(&unauth));
        assert!(outcome_applies(&unauth, false));
        let done: Result<(), SalesError> = Ok(());
        assert!(!outcome_keeps_attempt(&done));
        assert!(outcome_applies(&done, true));
        assert!(!outcome_applies(&done, false));
    }

    #[test]
    fn held_list_attempts_keep_key_after_selection_change() {
        let nonce = "abcdef0123456789abcdef0123456789";
        let trans = Attempt {
            id: "o1".to_owned(),
            action: Action::Submit,
            version: 2,
            reason: None,
            key: transition_key("o1", Action::Submit, 2, nonce),
        };
        assert_eq!(trans.key, transition_key("o1", Action::Submit, 2, nonce));
        let res = ResAttempt {
            id: "o1".to_owned(),
            action: ReserveAction::Reserve,
            version: 2,
            line_id: "line-1".to_owned(),
            qty_milli: 1000,
            expires_at: None,
            reason: "Held for pickup".to_owned(),
            key: stock_key("o1", ReserveAction::Reserve, 2, nonce),
        };
        assert_eq!(
            res.key,
            stock_key("o1", ReserveAction::Reserve, 2, nonce)
        );
        let ful = FulAttempt {
            id: "o1".to_owned(),
            version: 2,
            date: "2026-12-01".to_owned(),
            note: "Installed on site".to_owned(),
            lines: vec![("line-1".to_owned(), 1000)],
            key: fulfill_key("o1", 2, nonce),
        };
        assert_eq!(ful.key, fulfill_key("o1", 2, nonce));
        let inv = InvAttempt {
            id: "o1".to_owned(),
            fulfillment_id: "ful-1".to_owned(),
            version: 1,
            date: "2026-12-01".to_owned(),
            due_date: "2026-12-15".to_owned(),
            key: invoice_key("ful-1", 1, nonce),
        };
        assert_eq!(inv.key, invoice_key("ful-1", 1, nonce));
        let cx = CxAttempt {
            id: "o1".to_owned(),
            version: 3,
            key: cx_key("o1", 3, nonce),
        };
        assert_eq!(cx.key, cx_key("o1", 3, nonce));
        let held: Result<(), SalesError> =
            Err(SalesError::Unavailable("outcome unknown".to_owned()));
        assert!(outcome_applies(&held, false));
        assert!(outcome_keeps_attempt(&held));
        let definitive: Result<(), SalesError> =
            Err(SalesError::Conflict("version moved".to_owned()));
        assert!(!outcome_keeps_attempt(&definitive));
        assert!(!outcome_applies(&definitive, false));
        assert!(outcome_applies(&definitive, true));
    }

    #[test]
    fn current_view_rejects_stale_data_and_error_until_selection_matches() {
        let wanted = Some("b".to_owned());
        let stale_ok: Option<(Option<String>, Result<i64, SalesError>)> =
            Some((Some("a".to_owned()), Ok(7)));
        assert!(matches!(
            current_view(stale_ok.as_ref(), &wanted),
            View::Wait
        ));
        let stale_err: Option<(Option<String>, Result<i64, SalesError>)> = Some((
            Some("a".to_owned()),
            Err(SalesError::Unavailable("prior scope".to_owned())),
        ));
        assert!(matches!(
            current_view(stale_err.as_ref(), &wanted),
            View::Wait
        ));
        let fresh_ok: Option<(Option<String>, Result<i64, SalesError>)> =
            Some((Some("b".to_owned()), Ok(9)));
        match current_view(fresh_ok.as_ref(), &wanted) {
            View::Ready(value) => assert_eq!(*value, 9),
            _ => panic!("matching data must be ready"),
        }
        let fresh_err: Option<(Option<String>, Result<i64, SalesError>)> =
            Some((Some("b".to_owned()), Err(SalesError::Forbidden)));
        match current_view(fresh_err.as_ref(), &wanted) {
            View::Fail(SalesError::Forbidden) => {}
            _ => panic!("matching error must fail"),
        }
        let pending: Option<(Option<String>, Result<i64, SalesError>)> = None;
        assert!(matches!(
            current_view(pending.as_ref(), &wanted),
            View::Wait
        ));
        let cleared: Option<(Option<String>, Result<i64, SalesError>)> =
            Some((None, Ok(1)));
        match current_view(cleared.as_ref(), &None::<String>) {
            View::Ready(value) => assert_eq!(*value, 1),
            _ => panic!("cleared selection must accept its own fetch"),
        }
    }

    #[test]
    fn bad_ack_keeps_invoice_and_cancel_attempts_for_replay() {
        let nonce = "abcdef0123456789abcdef0123456789";
        let inv = InvAttempt {
            id: "o1".to_owned(),
            fulfillment_id: "ful-1".to_owned(),
            version: 1,
            date: "2026-12-01".to_owned(),
            due_date: "2026-12-15".to_owned(),
            key: invoice_key("ful-1", 1, nonce),
        };
        let cx = CxAttempt {
            id: "o1".to_owned(),
            version: 3,
            key: cx_key("o1", 3, nonce),
        };
        for message in ["malformed invoice receipt", "malformed cancellation receipt"] {
            let err = bad_ack(message);
            assert!(held_retry(&err));
            assert!(retryable(&err));
            let held: Result<(), SalesError> = Err(err);
            assert!(outcome_keeps_attempt(&held));
            assert!(outcome_applies(&held, false));
        }
        assert_eq!(inv.key, invoice_key("ful-1", 1, nonce));
        assert_eq!(cx.key, cx_key("o1", 3, nonce));
        let inv_msg = "malformed invoice receipt";
        let cx_msg = "malformed cancellation receipt";
        let inv_receipt = InvoiceReceipt {
            id: "o1".to_owned(),
            invoice_id: "inv-1".to_owned(),
        };
        let good_inv = guard_outcome(
            Ok(inv_receipt.clone()),
            |receipt| receipt.id == inv.id,
            inv_msg,
        );
        assert_eq!(good_inv, Ok(inv_receipt));
        assert!(!outcome_keeps_attempt(&good_inv));
        assert!(!outcome_applies(&good_inv, false));
        assert!(outcome_applies(&good_inv, true));
        let bad_inv = guard_outcome(
            Ok(InvoiceReceipt {
                id: "other".to_owned(),
                invoice_id: "inv-1".to_owned(),
            }),
            |receipt| receipt.id == inv.id,
            inv_msg,
        );
        assert_eq!(bad_inv, Err(bad_ack(inv_msg)));
        assert!(outcome_keeps_attempt(&bad_inv));
        assert!(outcome_applies(&bad_inv, false));
        let cx_receipt = Receipt {
            id: "o1".to_owned(),
            state: "cancelled".to_owned(),
            version: 4,
            sales_id: None,
        };
        let good_cx = guard_outcome(
            Ok(cx_receipt.clone()),
            |receipt| receipt.id == cx.id && receipt.state == "cancelled",
            cx_msg,
        );
        assert_eq!(good_cx, Ok(cx_receipt));
        assert!(!outcome_applies(&good_cx, false));
        for bad_cx in [
            Receipt {
                id: "other".to_owned(),
                state: "cancelled".to_owned(),
                version: 4,
                sales_id: None,
            },
            Receipt {
                id: "o1".to_owned(),
                state: "confirmed".to_owned(),
                version: 4,
                sales_id: None,
            },
        ] {
            let guarded = guard_outcome(
                Ok(bad_cx),
                |receipt| receipt.id == cx.id && receipt.state == "cancelled",
                cx_msg,
            );
            assert_eq!(guarded, Err(bad_ack(cx_msg)));
            assert!(outcome_keeps_attempt(&guarded));
            assert!(outcome_applies(&guarded, false));
        }
        let definitive: Result<InvoiceReceipt, SalesError> =
            Err(SalesError::Invalid("no longer valid".to_owned()));
        let passed = guard_outcome(
            definitive.clone(),
            |receipt| receipt.id == inv.id,
            inv_msg,
        );
        assert_eq!(passed, definitive);
        assert!(!outcome_keeps_attempt(&passed));
        assert!(!outcome_applies(&passed, false));
        let source = include_str!("screens.rs");
        assert_eq!(source.matches("bad_ack(\"malformed invoice receipt\")").count(), 2);
        assert_eq!(
            source.matches("bad_ack(\"malformed cancellation receipt\")").count(),
            2
        );
    }
}

#[cfg(test)]
mod rt_screen_tests {
    use super::*;

    fn goods_input() -> (String, RtRequestIn) {
        rt_request_input(
            "ful-1",
            "2",
            "2026-12-01",
            "Customer refused the goods",
            "fline-1",
            "1.5",
            true,
            "damaged",
            "Crushed corner on arrival",
            "2026-12-05",
            "lot-1",
            "1.5",
        )
        .expect("valid goods return")
    }

    #[test]
    fn rt_request_input_builds_goods_with_lot() {
        let (fulfillment_id, input) = goods_input();
        assert_eq!(fulfillment_id, "ful-1");
        assert_eq!(input.expected_version, 2);
        assert_eq!(input.date, "2026-12-01");
        assert_eq!(input.lines.len(), 1);
        assert_eq!(input.lines[0].quantity_milli, 1500);
        assert_eq!(input.lines[0].allocations.len(), 1);
        assert_eq!(input.lines[0].allocations[0].lot_id, "lot-1");
        assert_eq!(input.lines[0].condition, "damaged");
    }

    #[test]
    fn rt_request_input_guards_quality_and_lot() {
        let short_note = rt_request_input(
            "ful-1",
            "2",
            "2026-12-01",
            "Customer refused the goods",
            "fline-1",
            "1",
            true,
            "unknown",
            "ok",
            "2026-12-05",
            "",
            "",
        );
        assert!(short_note.is_err(), "goods need a condition note");
        let early_quality = rt_request_input(
            "ful-1",
            "2",
            "2026-12-01",
            "Customer refused the goods",
            "fline-1",
            "1",
            true,
            "unknown",
            "Sealed and dry",
            "2026-11-30",
            "",
            "",
        );
        assert!(
            early_quality.is_err(),
            "quality date must follow return date"
        );
        let service = rt_request_input(
            "ful-1",
            "2",
            "2026-12-01",
            "Service was not delivered",
            "fline-1",
            "1",
            false,
            "unknown",
            "",
            "",
            "",
            "",
        );
        assert!(service.is_ok(), "service returns need no quality evidence");
        let lot_mismatch = rt_request_input(
            "ful-1",
            "2",
            "2026-12-01",
            "Customer refused the goods",
            "fline-1",
            "1.5",
            true,
            "damaged",
            "Crushed corner on arrival",
            "2026-12-05",
            "lot-1",
            "1",
        );
        assert!(
            lot_mismatch.is_err(),
            "lot quantity must equal return quantity"
        );
        let one_sided_lot = rt_request_input(
            "ful-1",
            "2",
            "2026-12-01",
            "Customer refused the goods",
            "fline-1",
            "1",
            true,
            "damaged",
            "Crushed corner on arrival",
            "2026-12-05",
            "lot-1",
            "",
        );
        assert!(one_sided_lot.is_err(), "lot id and quantity come together");
        let bad_version = rt_request_input(
            "ful-1",
            "0",
            "2026-12-01",
            "Customer refused the goods",
            "fline-1",
            "1",
            false,
            "unknown",
            "",
            "",
            "",
            "",
        );
        assert!(bad_version.is_err());
        let bad_qty = rt_request_input(
            "ful-1",
            "2",
            "2026-12-01",
            "Customer refused the goods",
            "fline-1",
            "0",
            false,
            "unknown",
            "",
            "",
            "",
            "",
        );
        assert!(bad_qty.is_err());
    }

    #[test]
    fn rt_decide_and_complete_inputs_validate() {
        let (version, reason) = rt_decide_input("1", "Goods checked in").expect("decide");
        assert_eq!(version, 1);
        assert_eq!(reason, "Goods checked in");
        assert!(rt_decide_input("1", "no").is_err());
        assert!(rt_decide_input("0", "Goods checked in").is_err());
        let (version, gain, loss) = rt_complete_input("2", " fx-gain-1 ", "").expect("complete");
        assert_eq!(version, 2);
        assert_eq!(gain.as_deref(), Some("fx-gain-1"));
        assert_eq!(loss, None);
        assert!(rt_complete_input("2", &"x".repeat(181), "").is_err());
    }

    #[test]
    fn rt_keys_conditions_and_done_texts() {
        let nonce = "abcdef0123456789abcdef0123456789";
        let request_key = rt_request_key("ful-1", 2, nonce);
        assert!(
            request_key.starts_with("sales-return-request-ful-1"),
            "{request_key}"
        );
        assert!(request_key.len() <= 180, "{request_key}");
        let approve_key = rt_decide_key("return-1", RtAct::Approve, 1, nonce);
        assert!(approve_key.contains("approve"), "{approve_key}");
        assert_ne!(
            approve_key,
            rt_decide_key("return-1", RtAct::Reject, 1, nonce)
        );
        assert!(rt_complete_key("return-1", 2, nonce).starts_with("sales-return-complete-"));
        assert_eq!(rt_condition_text("unopened"), "Unopened");
        assert_eq!(rt_condition_text("damaged"), "Damaged");
        assert_eq!(rt_condition_text("unknown"), "Unknown");
        let requested = rt_request_done_text(&RtReceipt {
            id: "return-1".to_owned(),
            order_id: "order-1".to_owned(),
            status: "requested".to_owned(),
            version: 1,
        });
        assert!(requested.contains("return-1"), "{requested}");
        assert!(requested.contains("requested"), "{requested}");
        let decided = rt_decide_done_text(&RtDecideReceipt {
            id: "return-1".to_owned(),
            status: "approved".to_owned(),
            version: 2,
            credit_journal_id: Some("credit-1".to_owned()),
        });
        assert!(decided.contains("approved"), "{decided}");
        let completed = rt_complete_done_text(&RtCompleteReceipt {
            id: "return-1".to_owned(),
            order_id: "order-1".to_owned(),
            status: "posted".to_owned(),
            version: 3,
            credited_minor: 1000,
            refund_minor: 250,
            refund_id: Some("refund-return-1".to_owned()),
        });
        assert!(completed.contains("posted"), "{completed}");
        assert!(completed.contains("10.00"), "{completed}");
        assert!(completed.contains("2.50"), "{completed}");
    }
}

#[cfg(test)]
mod st_tests {
    use super::*;

    fn invoice(status: &str, outstanding_minor: i64) -> StInvoice {
        StInvoice {
            id: "inv-1".to_owned(),
            number: "INV-1".to_owned(),
            counterparty: "Globex".to_owned(),
            currency: "THB".to_owned(),
            status: status.to_owned(),
            version: 3,
            invoice_date: "2026-12-01".to_owned(),
            outstanding_minor,
            total_minor: 10_000,
        }
    }

    #[test]
    fn settle_input_builds_and_trims() {
        assert_eq!(
            st_settle_input(
                "2026-12-01",
                2550,
                " 2 ",
                "2026-12-02",
                "25.50",
                " PAY-1 ",
                " ",
                " bank-1 ",
                "",
                " set-1, set-2 ,",
            ),
            Ok(StSettleIn {
                period_id: None,
                bank_account_id: Some("bank-1".to_owned()),
                payment_slip_id: None,
                attachment_set_ids: vec!["set-1".to_owned(), "set-2".to_owned()],
                expected_version: 2,
                date: "2026-12-02".to_owned(),
                amount_minor: 2550,
                reference: "PAY-1".to_owned(),
            })
        );
        assert_eq!(
            st_settle_input(
                "2026-12-01",
                2550,
                "2",
                "2026-12-01",
                "1",
                "AB",
                "",
                "",
                "",
                "",
            )
            .map(|held| held.amount_minor),
            Ok(100)
        );
    }

    #[test]
    fn settle_input_rejects_out_of_contract_values() {
        let base = |version: &str,
                    date: &str,
                    amount: &str,
                    reference: &str,
                    period: &str,
                    attach: &str| {
            st_settle_input(
                "2026-12-01",
                2550,
                version,
                date,
                amount,
                reference,
                period,
                "",
                "",
                attach,
            )
        };
        assert!(base("0", "2026-12-02", "1.00", "PAY-1", "", "").is_err());
        assert!(base("x", "2026-12-02", "1.00", "PAY-1", "", "").is_err());
        assert!(base("2", "2026-11-30", "1.00", "PAY-1", "", "").is_err());
        assert!(base("2", "2026-02-31", "1.00", "PAY-1", "", "").is_err());
        assert!(base("2", "2026-12-02", "0", "PAY-1", "", "").is_err());
        assert!(base("2", "2026-12-02", "0.001", "PAY-1", "", "").is_err());
        assert!(base("2", "2026-12-02", "abc", "PAY-1", "", "").is_err());
        assert_eq!(
            base("2", "2026-12-02", "25.51", "PAY-1", "", ""),
            Err("The amount cannot exceed the outstanding balance of 25.50.".to_owned())
        );
        assert!(base("2", "2026-12-02", "1.00", "x", "", "").is_err());
        assert!(base("2", "2026-12-02", "1.00", &"é".repeat(101), "", "").is_err());
        assert!(base("2", "2026-12-02", "1.00", "PAY-1", &"p".repeat(181), "").is_err());
        assert!(base("2", "2026-12-02", "1.00", "PAY-1", "", "set-1,set-1").is_err());
        assert!(base("2", "2026-12-02", "1.00", "PAY-1", "", "bad\u{1}id").is_err());
        let many = (0..11)
            .map(|index| format!("set-{index}"))
            .collect::<Vec<_>>()
            .join(",");
        assert!(base("2", "2026-12-02", "1.00", "PAY-1", "", &many).is_err());
    }

    #[test]
    fn settle_reference_counts_unicode_scalars() {
        assert!(
            st_settle_input(
                "2026-12-01",
                2550,
                "2",
                "2026-12-02",
                "1.00",
                &"é".repeat(100),
                "",
                "",
                "",
                "",
            )
            .is_ok()
        );
    }

    #[test]
    fn can_settle_matches_the_server_guard() {
        assert!(st_can_settle(&invoice("posted", 1)));
        assert!(st_can_settle(&invoice("partially_paid", 2550)));
        assert!(!st_can_settle(&invoice("paid", 0)));
        assert!(!st_can_settle(&invoice("posted", 0)));
        assert!(!st_can_settle(&invoice("draft", 2550)));
        assert!(!st_can_settle(&invoice("voided", 2550)));
    }

    #[test]
    fn settle_texts_and_key_are_stable() {
        assert_eq!(st_status_text("posted"), "Posted");
        assert_eq!(st_status_text("partially_paid"), "Partly paid");
        assert_eq!(st_status_text("paid"), "Paid");
        assert_eq!(st_status_text("custom"), "custom");
        let row = st_invoice_row(&invoice("partially_paid", 2550));
        assert_eq!(row.id, "inv-1");
        assert_eq!(row.title, "INV-1");
        assert_eq!(row.sub, "Globex · Partly paid");
        assert_eq!(row.amount, "25.50 THB");
        let key = st_key("inv-1", 2, "abcdef0123456789");
        assert!(key.starts_with("sales-invoice-settle-inv-1-v2-"), "{key}");
        assert!(key.chars().count() <= 100, "{key}");
        let done = st_done_text(
            &StReceipt {
                id: "order-1".to_owned(),
                payment_id: "payment-1".to_owned(),
                outstanding_minor: 0,
            },
            &invoice("posted", 2550),
        );
        assert!(done.contains("payment-1"), "{done}");
        assert!(done.contains("INV-1"), "{done}");
        assert!(done.contains("0.00 THB"), "{done}");
        let replayed = st_done_text(
            &StReceipt {
                id: "inv-1".to_owned(),
                payment_id: String::new(),
                outstanding_minor: 2550,
            },
            &invoice("posted", 2550),
        );
        assert!(
            replayed.contains("Payment recorded for invoice INV-1"),
            "{replayed}"
        );
        assert!(replayed.contains("25.50 THB"), "{replayed}");
    }
}

#[cfg(test)]
mod rt_lines_screen_tests {
    use super::*;

    fn line(item_type: &str, quantity_milli: i64, returned_milli: i64) -> RtLine {
        RtLine {
            id: "fline-1".to_owned(),
            fulfillment_id: "ful-1".to_owned(),
            order_line_id: "oline-1".to_owned(),
            quantity_milli,
            value_minor: 2550,
            subtotal_minor: 2400,
            tax_minor: 150,
            product_id: "prod-1".to_owned(),
            item_type: item_type.to_owned(),
            description: "Widget".to_owned(),
            sku: "SKU-1".to_owned(),
            returned_milli,
        }
    }

    #[test]
    fn rt_order_input_trims_and_rejects() {
        assert_eq!(rt_order_input(" order-1 ").expect("order"), "order-1");
        for bad in ["", " ", "bad id", "bad/id", "bad\\id"] {
            assert!(
                rt_order_input(bad).is_err(),
                "order {bad:?} must be rejected"
            );
        }
        assert!(rt_order_input(&"o".repeat(201)).is_err());
    }

    #[test]
    fn rt_remaining_and_goods_classify_lines() {
        assert_eq!(rt_remaining_milli(&line("stock", 2000, 500)), 1500);
        assert_eq!(rt_remaining_milli(&line("stock", 2000, 2000)), 0);
        assert_eq!(rt_remaining_milli(&line("service", 1000, 1500)), 0);
        assert!(rt_line_goods(&line("stock", 1, 0)));
        assert!(rt_line_goods(&line("goods", 1, 0)));
        assert!(!rt_line_goods(&line("service", 1, 0)));
    }

    #[test]
    fn rt_line_pick_and_row_skip_fully_returned() {
        let stock = line("stock", 2000, 500);
        let mut done = line("service", 1000, 1000);
        done.id = "fline-2".to_owned();
        let lines = vec![stock.clone(), done.clone()];
        let picked = rt_line_pick(&lines, "fline-1").expect("pickable");
        assert_eq!(picked.fulfillment_id, "ful-1");
        assert_eq!(rt_remaining_milli(&picked), 1500);
        assert!(rt_line_pick(&lines, "fline-2").is_none());
        assert!(rt_line_pick(&lines, "missing").is_none());
        let row = rt_line_row(&stock);
        assert_eq!(row.id, "fline-1");
        assert_eq!(row.title, "Widget");
        assert!(row.sub.contains("SKU-1"), "{}", row.sub);
        assert!(row.sub.contains("Goods"), "{}", row.sub);
        assert!(row.sub.contains("returned 0.5 of 2"), "{}", row.sub);
        assert_eq!(row.amount, "1.5");
        let done_row = rt_line_row(&done);
        assert_eq!(done_row.amount, "0");
        assert!(done_row.sub.contains("Service"), "{}", done_row.sub);
    }

    #[test]
    fn rt_pick_builds_request_inputs() {
        let goods = line("stock", 2000, 500);
        let picked = rt_line_pick(&[goods], "fline-1").expect("pickable");
        let (fulfillment_id, input) = rt_request_input(
            &picked.fulfillment_id,
            "2",
            "2026-12-01",
            "Customer refused the goods",
            &picked.id,
            &qty_text(rt_remaining_milli(&picked)),
            rt_line_goods(&picked),
            "damaged",
            "Crushed corner on arrival",
            "2026-12-05",
            "",
            "",
        )
        .expect("goods request");
        assert_eq!(fulfillment_id, "ful-1");
        assert_eq!(input.lines[0].line_id, "fline-1");
        assert_eq!(input.lines[0].quantity_milli, 1500);
        let service = line("service", 1000, 250);
        let picked = rt_line_pick(&[service], "fline-1").expect("pickable");
        let (_, input) = rt_request_input(
            &picked.fulfillment_id,
            "3",
            "2026-12-01",
            "Installation was not delivered",
            &picked.id,
            &qty_text(rt_remaining_milli(&picked)),
            rt_line_goods(&picked),
            "unknown",
            "",
            "",
            "",
            "",
        )
        .expect("service request");
        assert_eq!(input.lines[0].quantity_milli, 750);
    }
}

#[cfg(test)]
mod cu_screen_tests {
    use super::*;

    fn customer() -> CuCustomer {
        CuCustomer {
            id: "party-1".to_owned(),
            code: "CUS-1".to_owned(),
            name: "Buyer One".to_owned(),
            currency: "THB".to_owned(),
            status: "active".to_owned(),
            version: 3,
            payment_terms_days: 45,
            credit_limit_minor: 250000,
            notification_email: "buyer@example.test".to_owned(),
            notification_consent: "granted".to_owned(),
        }
    }

    #[test]
    fn cu_form_input_builds_create_and_revise() {
        let created = cu_form_input(
            " CUS-9 ",
            "New Buyer",
            "30",
            "1000.50",
            "active",
            "new@example.test",
            "unknown",
            None,
        )
        .expect("create");
        assert_eq!(created.code, "CUS-9");
        assert_eq!(created.credit_limit_minor, 100050);
        assert_eq!(created.expected_version, None);
        let revised = cu_form_input(
            "CUS-1",
            "Buyer One",
            "45",
            "2500",
            "blocked",
            "",
            "revoked",
            Some(3),
        )
        .expect("revise");
        assert_eq!(revised.credit_limit_minor, 250000);
        assert_eq!(revised.expected_version, Some(3));
        assert_eq!(revised.status, "blocked");
    }

    #[test]
    fn cu_form_input_rejects_bad_fields() {
        let base = ("CUS-9", "New Buyer", "30", "10.00", "active", "", "unknown");
        let bad_code = cu_form_input("C", base.1, base.2, base.3, base.4, base.5, base.6, None);
        let bad_name = cu_form_input(base.0, "X", base.2, base.3, base.4, base.5, base.6, None);
        let bad_terms = cu_form_input(base.0, base.1, "366", base.3, base.4, base.5, base.6, None);
        let bad_terms_text =
            cu_form_input(base.0, base.1, "soon", base.3, base.4, base.5, base.6, None);
        let bad_credit = cu_form_input(
            base.0, base.1, base.2, "10.005", base.4, base.5, base.6, None,
        );
        let bad_credit_negative =
            cu_form_input(base.0, base.1, base.2, "-1", base.4, base.5, base.6, None);
        let bad_status =
            cu_form_input(base.0, base.1, base.2, base.3, "gone", base.5, base.6, None);
        let bad_email = cu_form_input(base.0, base.1, base.2, base.3, base.4, "nope", base.6, None);
        let bad_email_domain =
            cu_form_input(base.0, base.1, base.2, base.3, base.4, "a@b", base.6, None);
        let bad_consent =
            cu_form_input(base.0, base.1, base.2, base.3, base.4, base.5, "yes", None);
        let bad_version = cu_form_input(
            base.0,
            base.1,
            base.2,
            base.3,
            base.4,
            base.5,
            base.6,
            Some(0),
        );
        for result in [
            bad_code,
            bad_name,
            bad_terms,
            bad_terms_text,
            bad_credit,
            bad_credit_negative,
            bad_status,
            bad_email,
            bad_email_domain,
            bad_consent,
            bad_version,
        ] {
            assert!(result.is_err());
        }
    }

    #[test]
    fn cu_helpers_format_rows_and_keys() {
        let view = CuView {
            currency: "THB".to_owned(),
            customers: vec![customer()],
        };
        let rows = cu_rows(&view);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "Buyer One");
        assert!(rows[0].sub.contains("CUS-1"));
        assert!(rows[0].sub.contains("Active"));
        assert!(rows[0].sub.contains("45 days"));
        assert_eq!(rows[0].amount, "2,500.00 THB");
        assert_eq!(cu_status_text("blocked"), "Blocked");
        assert_eq!(cu_status_text("other"), "other");
        assert_eq!(cu_consent_text("granted"), "Granted");
        assert_eq!(cu_consent_text("revoked"), "Revoked");
        let key = cu_key("party-1", 3, "nonce1");
        assert!(key.starts_with("sales-customer-party-1-v3-nonce1"), "{key}");
        assert!(key.len() <= 180);
        let long = cu_key(&"p".repeat(500), 3, "nonce1");
        assert!(long.len() <= 180, "{}", long.len());
        assert_ne!(cu_key("new", 0, "nonce1"), cu_key("party-1", 3, "nonce1"));
        let receipt = CuReceipt {
            id: "party-1".to_owned(),
            version: 4,
        };
        assert_eq!(
            cu_receipt_text(&receipt),
            "Customer saved: party-1 (version 4)."
        );
    }

    #[test]
    fn cu_record_overview_selects_customer() {
        let view = CuView {
            currency: "THB".to_owned(),
            customers: vec![customer()],
        };
        assert!(cu_record_ok("party-1", "overview"));
        match cu_record(&view, "party-1", "overview") {
            CuRecord::Ready(found) => {
                assert_eq!(found.id, "party-1");
                assert_eq!(found.code, "CUS-1");
                assert_eq!(found.version, 3);
            }
            CuRecord::History(_) => panic!("overview must select party-1 for revise"),
            CuRecord::Denied => panic!("overview must select party-1"),
        }
    }

    #[test]
    fn cu_record_history_selects_timeline_without_revise() {
        let view = CuView {
            currency: "THB".to_owned(),
            customers: vec![customer()],
        };
        assert!(cu_record_ok("party-1", "history"));
        match cu_record(&view, "party-1", "history") {
            CuRecord::History(found) => {
                assert_eq!(found.id, "party-1");
                assert_eq!(found.code, "CUS-1");
                assert_eq!(found.version, 3);
            }
            CuRecord::Ready(_) => panic!("history must never select the revise customer"),
            CuRecord::Denied => {
                panic!("history for a known customer must select the timeline")
            }
        }
        assert!(matches!(
            cu_record(&view, "party-9", "history"),
            CuRecord::Denied
        ));
    }

    fn tl_item(id: &str) -> TlItem {
        TlItem {
            id: id.to_owned(),
            source_id: "order-1".to_owned(),
            source_type: "order".to_owned(),
            title: "Order confirmed".to_owned(),
            status: "confirmed".to_owned(),
            version: 2,
            at: 0,
            href: "/orders/order-1".to_owned(),
        }
    }

    fn tl_page(
        items: Vec<TlItem>,
        has_more: bool,
        next_cursor: Option<&str>,
    ) -> CustomerTimeline {
        CustomerTimeline {
            customer: crate::port::TlCustomer {
                id: "party-1".to_owned(),
                name: "Buyer One".to_owned(),
                code: "CUS-1".to_owned(),
            },
            items,
            has_more,
            coverage: vec!["sales".to_owned()],
            limitations: "bounded".to_owned(),
            next_cursor: next_cursor.map(|cursor| cursor.to_owned()),
        }
    }

    #[test]
    fn cu_timeline_merge_dedupes_and_tail_advances() {
        let first = tl_item("order:order-1");
        let second = tl_item("order:order-2");
        let seen = vec![first.clone()];
        let page = tl_page(vec![first, second.clone()], true, Some("cur2"));
        assert_eq!(cu_timeline_merge(&seen, &page), vec![second]);
        assert_eq!(cu_timeline_tail("cur1", &page).as_deref(), Some("cur2"));
        assert_eq!(cu_timeline_tail("cur2", &page), None);
        let blank = tl_page(Vec::new(), true, Some(""));
        assert_eq!(cu_timeline_tail("cur1", &blank), None);
        let done = tl_page(vec![tl_item("order:order-3")], false, None);
        assert_eq!(cu_timeline_tail("cur1", &done), None);
    }

    #[test]
    fn cu_timeline_row_and_scope() {
        let item = tl_item("order:order-1");
        let row = cu_timeline_row(&item);
        assert_eq!(row.id, "order:order-1");
        assert_eq!(row.title, "Order confirmed");
        assert!(row.sub.contains("confirmed"), "{}", row.sub);
        assert!(row.sub.contains("1970-01-01"), "{}", row.sub);
        let page = tl_page(vec![item], false, None);
        assert!(cu_timeline_scoped(&page, "party-1"));
        assert!(!cu_timeline_scoped(&page, "party-9"));
    }

    #[test]
    fn cu_record_denies_out_of_scope_and_bad_links() {
        let view = CuView {
            currency: "THB".to_owned(),
            customers: vec![customer()],
        };
        assert!(cu_record_ok("party-9", "overview"));
        assert!(matches!(
            cu_record(&view, "party-9", "overview"),
            CuRecord::Denied
        ));
        for (id, section) in [
            ("party-1", "bogus"),
            ("party-1", "Overview"),
            ("party-1", ""),
            ("", "overview"),
            (" party-1", "overview"),
            ("party-1 ", "overview"),
            ("a/b", "overview"),
            ("a\\b", "overview"),
            ("a%2Fb", "overview"),
            ("a b", "overview"),
        ] {
            assert!(!cu_record_ok(id, section), "{id:?} {section:?}");
            assert!(
                matches!(cu_record(&view, id, section), CuRecord::Denied),
                "{id:?} {section:?}"
            );
        }
        let long = "p".repeat(201);
        assert!(matches!(
            cu_record(&view, &long, "overview"),
            CuRecord::Denied
        ));
        assert_eq!(
            CU_RECORD_DENIED,
            "This record is unavailable in your current work scope."
        );
        assert_eq!(CU_RECORD_SECTIONS, ["overview", "history"]);
    }

    fn cu_dup_row() -> CuDupRow {
        CuDupRow {
            id: "dup-1".to_owned(),
            company_id: "co1".to_owned(),
            left_customer_id: "party-1".to_owned(),
            right_customer_id: "party-2".to_owned(),
            left_name: "Buyer One".to_owned(),
            right_name: "Buyer Two".to_owned(),
            left_code: "CUS-1".to_owned(),
            right_code: String::new(),
            left_tax_registration: Some("tax-1".to_owned()),
            right_tax_registration: None,
            left_status: "active".to_owned(),
            right_status: "blocked".to_owned(),
            left_merged_into_id: None,
            right_merged_into_id: None,
            status: "pending".to_owned(),
            canonical_customer_id: None,
            evidence: "same phone and tax id".to_owned(),
            created_by: "user-1".to_owned(),
            reviewed_by: None,
            version: 2,
            created_at: 0,
            updated_at: 0,
            actor_eligible: false,
            can_review: false,
            can_reopen: false,
            can_merge: false,
        }
    }

    fn cu_dup_detail() -> CuDupDetail {
        CuDupDetail {
            row: cu_dup_row(),
            history: vec![CuDupEvent {
                id: "evt-1".to_owned(),
                version: 1,
                action: "created".to_owned(),
                actor_id: "user-1".to_owned(),
                reason: "possible duplicate".to_owned(),
                canonical_customer_id: None,
                created_at: 0,
            }],
        }
    }

    #[test]
    fn cu_dup_record_overview_selects_detail() {
        let detail = cu_dup_detail();
        assert!(cu_dup_record_ok("dup-1", "overview"));
        match cu_dup_record(Some(&detail), "dup-1", "overview") {
            CuDupRecord::Ready(found) => {
                assert_eq!(found.row.left_name, "Buyer One");
                assert_eq!(found.row.right_name, "Buyer Two");
                assert_eq!(found.row.evidence, "same phone and tax id");
            }
            CuDupRecord::Denied => panic!("overview must select dup-1"),
        }
        assert_eq!(cu_dup_outcome_text(&detail.row), "Pending");
        let rows = cu_dup_compare_rows(&detail.row);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].sub, "CUS-1 · Not provided");
        assert_eq!(rows[1].sub, "tax-1 · Not provided");
        assert!(rows[2].sub.contains("Active"), "{}", rows[2].sub);
        assert!(rows[2].sub.contains("Blocked"), "{}", rows[2].sub);
        let history = cu_dup_history_row(&detail.history[0]);
        assert_eq!(history.title, "Version 1 · created");
        assert!(history.sub.contains("possible duplicate"), "{}", history.sub);
        assert!(history.sub.contains("1970-01-01"), "{}", history.sub);
        assert!(!cu_dup_review_note(&detail.row).is_empty());
    }

    #[test]
    fn cu_dup_record_denies_bad_section_scope_and_missing() {
        let detail = cu_dup_detail();
        assert!(matches!(
            cu_dup_record(None, "dup-1", "overview"),
            CuDupRecord::Denied
        ));
        assert!(matches!(
            cu_dup_record(Some(&detail), "dup-9", "overview"),
            CuDupRecord::Denied
        ));
        for (id, section) in [
            ("dup-1", "history"),
            ("dup-1", "Overview"),
            ("dup-1", ""),
            ("dup-1", "bogus"),
            ("", "overview"),
            (" dup-1", "overview"),
            ("dup-1 ", "overview"),
            ("a/b", "overview"),
            ("a\\b", "overview"),
            ("a%2Fb", "overview"),
            ("a b", "overview"),
        ] {
            assert!(!cu_dup_record_ok(id, section), "{id:?} {section:?}");
            assert!(
                matches!(cu_dup_record(Some(&detail), id, section), CuDupRecord::Denied),
                "{id:?} {section:?}"
            );
        }
        let long = "d".repeat(201);
        assert!(!cu_dup_record_ok(&long, "overview"));
        assert_eq!(
            CU_DUP_RECORD_DENIED,
            "This record is unavailable in your current work scope."
        );
        assert_eq!(CU_DUP_RECORD_SECTIONS, ["overview"]);
    }

    #[test]
    fn cu_dup_outcome_and_note_follow_eligibility() {
        let mut row = cu_dup_row();
        row.status = "duplicate".to_owned();
        row.canonical_customer_id = Some("party-1".to_owned());
        row.actor_eligible = true;
        row.can_review = true;
        assert_eq!(cu_dup_outcome_text(&row), "Duplicate · canonical party-1");
        assert_eq!(
            cu_dup_review_note(&row),
            "Review actions are not available in this view yet."
        );
        row.can_review = false;
        assert_eq!(
            cu_dup_review_note(&row),
            "Review actions are unavailable in your current role."
        );
        row.can_merge = true;
        assert_eq!(
            cu_dup_review_note(&row),
            "Review actions are not available in this view yet."
        );
        row.can_merge = false;
        row.can_reopen = true;
        assert_eq!(
            cu_dup_review_note(&row),
            "Review actions are not available in this view yet."
        );
        row.can_reopen = false;
        row.actor_eligible = false;
        assert_eq!(
            cu_dup_review_note(&row),
            "Review actions are unavailable in your current role."
        );
        row.can_review = true;
        assert_eq!(
            cu_dup_review_note(&row),
            "Review actions are not available in this view yet."
        );
        row.status = "merged".to_owned();
        row.left_merged_into_id = Some("party-1".to_owned());
        assert_eq!(
            cu_dup_outcome_text(&row),
            "Merged · canonical party-1 · left merged into party-1"
        );
        assert_eq!(cu_dup_status_text("distinct"), "Distinct");
        assert_eq!(cu_dup_status_text("other"), "other");
    }

    fn cu_ax_row() -> CuAxRow {
        CuAxRow {
            id: "ax-1".to_owned(),
            number: "CAB-1".to_owned(),
            status: "approved".to_owned(),
            customer_id: "party-1".to_owned(),
            email: "buyer@example.com".to_owned(),
            version: 3,
        }
    }

    fn cu_ax_detail() -> CuAxDetail {
        CuAxDetail {
            row: cu_ax_row(),
            events: vec![CuAxEvent {
                version: 2,
                action: "approved".to_owned(),
                actor_id: "user-1".to_owned(),
                reason: "verified".to_owned(),
                created_at: 0,
            }],
            reads: vec![CuAxRead {
                binding_version: 2,
                user_id: "user-2".to_owned(),
                read_at: 0,
                projection_version: "p1".to_owned(),
            }],
        }
    }

    #[test]
    fn cu_ax_record_overview_selects_detail() {
        let detail = cu_ax_detail();
        assert!(cu_ax_record_ok("ax-1", "overview"));
        match cu_ax_record(Some(&detail), "ax-1", "overview") {
            CuAxRecord::Ready(found) => {
                assert_eq!(found.row.number, "CAB-1");
                assert_eq!(found.row.email, "buyer@example.com");
                assert_eq!(found.events.len(), 1);
                assert_eq!(found.reads.len(), 1);
            }
            CuAxRecord::Denied => panic!("overview must select ax-1"),
        }
        assert_eq!(
            cu_ax_outcome_text(&detail.row),
            "Approved · party-1 · buyer@example.com · version 3"
        );
        let history = cu_ax_history_row(&detail.events[0]);
        assert_eq!(history.title, "Version 2 · approved");
        assert!(history.sub.contains("verified"), "{}", history.sub);
        assert!(history.sub.contains("1970-01-01"), "{}", history.sub);
        let read = cu_ax_read_row(&detail.reads[0], 0);
        assert!(read.title.contains("1970-01-01"), "{}", read.title);
        assert!(read.sub.contains("binding version 2"), "{}", read.sub);
        assert!(read.sub.contains("projection p1"), "{}", read.sub);
    }

    #[test]
    fn cu_ax_record_denies_bad_section_scope_and_missing() {
        let detail = cu_ax_detail();
        assert!(matches!(
            cu_ax_record(None, "ax-1", "overview"),
            CuAxRecord::Denied
        ));
        assert!(matches!(
            cu_ax_record(Some(&detail), "ax-9", "overview"),
            CuAxRecord::Denied
        ));
        for (id, section) in [
            ("ax-1", "history"),
            ("ax-1", "Overview"),
            ("ax-1", ""),
            ("ax-1", "bogus"),
            ("", "overview"),
            (" ax-1", "overview"),
            ("ax-1 ", "overview"),
            ("a/b", "overview"),
            ("a\\b", "overview"),
            ("a%2Fb", "overview"),
            ("a b", "overview"),
        ] {
            assert!(!cu_ax_record_ok(id, section), "{id:?} {section:?}");
            assert!(
                matches!(cu_ax_record(Some(&detail), id, section), CuAxRecord::Denied),
                "{id:?} {section:?}"
            );
        }
        let long = "a".repeat(201);
        assert!(!cu_ax_record_ok(&long, "overview"));
        assert_eq!(
            CU_AX_RECORD_DENIED,
            "This record is unavailable in your current work scope."
        );
        assert_eq!(CU_AX_RECORD_SECTIONS, ["overview"]);
    }

    #[test]
    fn cu_ax_status_text_follows_binding_states() {
        assert_eq!(cu_ax_status_text("pending"), "Pending");
        assert_eq!(cu_ax_status_text("approved"), "Approved");
        assert_eq!(cu_ax_status_text("rejected"), "Rejected");
        assert_eq!(cu_ax_status_text("revoked"), "Revoked");
        assert_eq!(cu_ax_status_text("other"), "other");
    }

    fn cu_ix_row(id: &str, name: &str, status: &str) -> CuIxRow {
        CuIxRow {
            id: id.to_owned(),
            customer_id: "party-1".to_owned(),
            customer_name: name.to_owned(),
            customer_code: "C-100".to_owned(),
            status: status.to_owned(),
            evidence: "invoice".to_owned(),
            version: 2,
            created_at: 0,
            updated_at: 0,
            can_review: status == "pending",
            can_resubmit: status == "rejected",
        }
    }

    fn cu_ix_view() -> CuIxView {
        CuIxView {
            rows: vec![
                cu_ix_row("ix-1", "Ada Trading", "pending"),
                cu_ix_row("ix-2", "Beta Co", "applied"),
                cu_ix_row("ix-3", "Ada Beta", "rejected"),
            ],
            can_create: true,
        }
    }

    #[test]
    fn cu_ix_visible_rows_defaults_to_pending_and_searches() {
        let view = cu_ix_view();
        let pending = cu_ix_visible_rows(&view, "pending", "");
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].title, "Ada Trading");
        assert_eq!(pending[0].sub, "Pending · C-100 · party-1 · version 2");
        let all = cu_ix_visible_rows(&view, "", "");
        assert_eq!(all.len(), 3);
        let searched = cu_ix_visible_rows(&view, "", "ada");
        assert_eq!(searched.len(), 2);
        let by_code = cu_ix_visible_rows(&view, "applied", "c-100");
        assert_eq!(by_code.len(), 1);
        assert_eq!(by_code[0].id, "ix-2");
        assert!(cu_ix_visible_rows(&view, "pending", "missing").is_empty());
        let mut unnamed = cu_ix_row("ix-9", "", "pending");
        unnamed.customer_code = String::new();
        assert_eq!(super::cu_ix_row(&unnamed).title, "ix-9");
        assert_eq!(cu_ix_status_text("applied"), "Applied");
        assert_eq!(cu_ix_status_text("other"), "other");
        assert_eq!(CU_IX_STATUSES, ["", "pending", "applied", "rejected"]);
    }

    #[test]
    fn cu_ix_filter_input_rejects_unknown_status_and_bad_search() {
        assert_eq!(
            cu_ix_filter_input("pending", " ada "),
            Ok(("pending".to_owned(), "ada".to_owned()))
        );
        assert!(cu_ix_filter_input("", "").is_ok());
        assert!(cu_ix_filter_input("approved", "").is_err());
        assert!(cu_ix_filter_input("Pending", "").is_err());
        assert!(cu_ix_filter_input("pending", &"a".repeat(201)).is_err());
        assert!(cu_ix_filter_input("pending", "a\u{1}b").is_err());
    }

    #[test]
    fn cu_ix_status_targets_validate() {
        for status in ["pending", "", "applied", "rejected"] {
            assert_eq!(
                cu_ix_filter_input(status, " ada "),
                Ok((status.to_owned(), "ada".to_owned()))
            );
            assert!(cu_ix_filter_input(status, &"a".repeat(201)).is_err());
            assert!(cu_ix_filter_input(status, "a\u{1}b").is_err());
        }
    }

    #[test]
    fn cu_ix_record_overview_selects_workspace_row() {
        let view = cu_ix_view();
        assert!(cu_ix_record_ok("ix-1", "overview"));
        match cu_ix_record(Some(&view), "ix-1", "overview") {
            CuIxRecord::Ready(found) => {
                assert_eq!(found.customer_name, "Ada Trading");
                assert_eq!(found.evidence, "invoice");
                assert_eq!(
                    cu_ix_outcome_text(found),
                    "Pending · C-100 · party-1 · version 2"
                );
                assert_eq!(
                    cu_ix_review_note(found),
                    "Review actions are not available in this view yet."
                );
            }
            CuIxRecord::Denied => panic!("overview must select ix-1"),
        }
        match cu_ix_record(Some(&view), "ix-3", "overview") {
            CuIxRecord::Ready(found) => assert_eq!(
                cu_ix_review_note(found),
                "Review actions are not available in this view yet."
            ),
            CuIxRecord::Denied => panic!("overview must select ix-3"),
        }
        let mut applied = cu_ix_row("ix-2", "Beta Co", "applied");
        applied.can_review = false;
        applied.can_resubmit = false;
        assert_eq!(
            cu_ix_review_note(&applied),
            "Review actions are unavailable in your current role."
        );
    }

    #[test]
    fn cu_ix_record_denies_bad_section_absent_and_scope() {
        let view = cu_ix_view();
        assert!(matches!(
            cu_ix_record(None, "ix-1", "overview"),
            CuIxRecord::Denied
        ));
        assert!(matches!(
            cu_ix_record(Some(&view), "ix-9", "overview"),
            CuIxRecord::Denied
        ));
        for (id, section) in [
            ("ix-1", "history"),
            ("ix-1", "Overview"),
            ("ix-1", ""),
            ("ix-1", "bogus"),
            ("", "overview"),
            (" ix-1", "overview"),
            ("ix-1 ", "overview"),
            ("a/b", "overview"),
            ("a\\b", "overview"),
            ("a%2Fb", "overview"),
            ("a b", "overview"),
        ] {
            assert!(!cu_ix_record_ok(id, section), "{id:?} {section:?}");
            assert!(
                matches!(cu_ix_record(Some(&view), id, section), CuIxRecord::Denied),
                "{id:?} {section:?}"
            );
        }
        let long = "i".repeat(201);
        assert!(!cu_ix_record_ok(&long, "overview"));
        assert_eq!(
            CU_IX_RECORD_DENIED,
            "This record is unavailable in your current work scope."
        );
        assert_eq!(CU_IX_RECORD_SECTIONS, ["overview"]);
    }

    fn contact_pipeline_row(id: &str, linked: bool) -> PlRow {
        PlRow {
            id: id.to_owned(),
            company_id: "co1".to_owned(),
            branch_id: "br1".to_owned(),
            department_id: None,
            title: "Office installation".to_owned(),
            contact_name: "Nid".to_owned(),
            status: "open".to_owned(),
            stage: None,
            opportunity_id: None,
            expected_minor: None,
            currency: None,
            close_date: None,
            due_date: "2026-12-05".to_owned(),
            owner_id: "u1".to_owned(),
            owner_name: Some("Nid".to_owned()),
            customer_id: linked.then(|| "party-1".to_owned()),
            customer_name: linked.then(|| "Buyer One".to_owned()),
            version: 1,
            opportunity_version: None,
            updated_at: 100,
        }
    }

    fn contact_pipeline_view(items: Vec<PlRow>) -> PlView {
        PlView {
            items,
            forecast: Vec::new(),
            can_create: false,
            purchase: None,
            next_cursor: None,
            has_more: false,
        }
    }

    #[test]
    fn cu_contact_rows_split_prospects_from_contacts() {
        let prospect = contact_pipeline_row("lead-1", false);
        let linked = contact_pipeline_row("lead-2", true);
        assert!(cu_contact_prospect(&prospect));
        assert!(!cu_contact_prospect(&linked));
        let view = contact_pipeline_view(vec![prospect, linked]);
        let prospects = cu_contact_rows_for(&view, "prospects", "");
        assert_eq!(prospects.len(), 1);
        assert_eq!(prospects[0].id, "lead-1");
        assert!(prospects[0].sub.contains("Prospect"), "{}", prospects[0].sub);
        let contacts = cu_contact_rows_for(&view, "contacts", "");
        assert_eq!(contacts.len(), 2);
        assert!(contacts[1].sub.contains("Buyer One"), "{}", contacts[1].sub);
        assert!(cu_contact_rows_for(&view, "bogus", "").is_empty());
        assert!(!cu_contact_list_ok("bogus"));
        assert_eq!(CU_CONTACT_LISTS, ["prospects", "contacts"]);
    }

    #[test]
    fn cu_contact_row_falls_back_without_contact_name() {
        let mut row = contact_pipeline_row("lead-9", false);
        row.contact_name = "  ".to_owned();
        assert_eq!(cu_contact_row(&row).title, "Office installation");
        row.title = String::new();
        assert_eq!(cu_contact_row(&row).title, "lead-9");
        let valued = cu_contact_row(&contact_pipeline_row("lead-3", true));
        assert_eq!(valued.amount, "");
        assert!(valued.sub.contains("2026-12-05"), "{valued:?}");
    }

    #[test]
    fn cu_contact_match_searches_contact_customer_and_title() {
        let row = contact_pipeline_row("lead-1", true);
        assert!(cu_contact_match(&row, ""));
        assert!(cu_contact_match(&row, "  "));
        assert!(cu_contact_match(&row, "nid"));
        assert!(cu_contact_match(&row, "BUYER"));
        assert!(cu_contact_match(&row, "office"));
        assert!(!cu_contact_match(&row, "missing"));
        let view = contact_pipeline_view(vec![row]);
        assert_eq!(cu_contact_rows_for(&view, "contacts", "buyer").len(), 1);
        assert!(cu_contact_rows_for(&view, "contacts", "missing").is_empty());
        assert!(cu_contact_rows_for(&view, "prospects", "buyer").is_empty());
    }

    #[test]
    fn cu_contact_screen_uses_pipeline_api() {
        let source = include_str!("screens.rs");
        assert!(source.contains("pub fn SalesCustomerContacts"));
        assert!(source.contains("p.sales_pipeline(&filters).await"));
        assert!(source.contains("cu_contact_rows_for"));
        assert!(source.contains("fail_block(error, retry_view)"));
        assert!(source.contains("No matching records in this scope."));
    }

    #[test]
    fn cu_contact_initial_list_defaults_to_prospects() {
        assert_eq!(cu_contact_initial_list("contacts"), "contacts");
        assert_eq!(cu_contact_initial_list("prospects"), "prospects");
        assert_eq!(cu_contact_initial_list(""), "prospects");
        assert_eq!(cu_contact_initial_list("bogus"), "prospects");
        assert_eq!(cu_contact_initial_list("Contacts"), "prospects");
    }

    #[test]
    fn cu_contact_list_entry_threads_initial_tab() {
        let source = include_str!("screens.rs");
        assert!(source.contains("pub fn SalesCustomerContactsList"));
        assert!(source.contains(
            "SalesCustomerContactsList(port, holding_slug, \"prospects\".to_owned())"
        ));
        assert!(source.contains("initial_list: initial"));
        assert!(source.contains(
            "sales_customer_contacts_body(port.0, holding_slug, initial_list)"
        ));
        assert!(source.contains("use_signal(move || cu_contact_initial_list(&initial_list))"));
    }

    #[test]
    fn cu_contact_screen_denied_hides_prospects() {
        let denied: Result<PlView, SalesError> = Err(SalesError::Forbidden);
        match view(Some(&denied)) {
            View::Fail(error) => {
                assert_eq!(*error, SalesError::Forbidden);
                assert!(error_line(error).contains("permission"), "{}", error_line(error));
            }
            _ => panic!("denied prospects load must fail closed"),
        }
        let source = include_str!("screens.rs");
        assert!(source.contains("fail_block(error, retry_view)"));
        assert!(source.contains("aria_label: \"Load more prospects and contacts\""));
        assert!(source.contains("cu_contact_visible_rows(merged_view.as_ref()"));
    }

    #[test]
    fn cu_contact_visible_rows_hide_all_on_denied_more() {
        let ready = contact_pipeline_view(vec![
            contact_pipeline_row("lead-1", false),
            contact_pipeline_row("lead-2", true),
        ]);
        assert_eq!(
            cu_contact_visible_rows(Some(&ready), None, "contacts", "").len(),
            2
        );
        assert!(cu_contact_visible_rows(
            Some(&ready),
            Some(&SalesError::Forbidden),
            "contacts",
            ""
        )
        .is_empty());
        assert!(cu_contact_visible_rows(
            Some(&ready),
            Some(&SalesError::Unauthorized),
            "prospects",
            ""
        )
        .is_empty());
        assert!(cu_contact_visible_rows(None, None, "contacts", "").is_empty());
        assert!(!cu_contact_more_denied(None));
        assert!(!cu_contact_more_denied(Some(&SalesError::Unavailable(
            "down".to_owned()
        ))));
        assert_eq!(
            cu_contact_visible_rows(
                Some(&ready),
                Some(&SalesError::Unavailable("down".to_owned())),
                "prospects",
                ""
            )
            .len(),
            1
        );
        let source = include_str!("screens.rs");
        assert!(source.contains(
            "let show_more = !waiting && view_error.is_none() && more_error.is_none() && more_cursor.is_some();"
        ));
        assert!(source.contains(
            "if let Some(cursor) = s_tail.read().clone() {\n            let mut m = s_more_for;"
        ));
        assert!(source.contains(
            "if let Some(cursor) = more_cursor.clone() {\n                                        let mut m = s_more_for;"
        ));
    }

    #[test]
    fn cu_contact_rows_merge_loaded_pages() {
        let first = contact_pipeline_view(vec![contact_pipeline_row("lead-1", false)]);
        let second = contact_pipeline_view(vec![
            contact_pipeline_row("lead-1", false),
            contact_pipeline_row("lead-2", false),
            contact_pipeline_row("lead-3", true),
        ]);
        let fresh = pl_merge(&first.items, &second);
        assert_eq!(fresh.len(), 2);
        let mut merged = first.clone();
        merged.items.extend(fresh);
        let prospects = cu_contact_rows_for(&merged, "prospects", "");
        assert_eq!(prospects.len(), 2);
        assert_eq!(prospects[0].id, "lead-1");
        assert_eq!(prospects[1].id, "lead-2");
        let mut tail_page = contact_pipeline_view(Vec::new());
        tail_page.next_cursor = Some("cur2".to_owned());
        assert_eq!(pl_next_tail("cur1", &tail_page).as_deref(), Some("cur2"));
        assert_eq!(pl_next_tail("cur2", &tail_page), None);
    }
}

#[cfg(test)]
mod ps_screen_tests {
    use super::*;

    fn ps_default(status: &str, can_review: bool, can_approve: bool, can_reject: bool) -> PsDefault {
        PsDefault {
            id: "default-1".to_owned(),
            chart_id: "chart-1".to_owned(),
            currency: "THB".to_owned(),
            receivable_account_id: "acc-rec".to_owned(),
            revenue_account_id: "acc-rev".to_owned(),
            tax_account_id: None,
            status: status.to_owned(),
            version: 2,
            reason: "Prepared for review".to_owned(),
            review_reason: None,
            can_review,
            can_approve,
            can_reject,
            usable: true,
        }
    }

    #[test]
    fn ps_default_actions_require_draft_and_can_review() {
        assert_eq!(
            ps_default_actions(&ps_default("draft", true, true, false)),
            vec![PsDecide::Approve]
        );
        assert_eq!(
            ps_default_actions(&ps_default("draft", true, true, true)),
            vec![PsDecide::Approve, PsDecide::Reject]
        );
        assert_eq!(
            ps_default_actions(&ps_default("draft", true, false, true)),
            vec![PsDecide::Reject]
        );
        assert!(ps_default_actions(&ps_default("draft", false, true, true)).is_empty());
        assert!(ps_default_actions(&ps_default("approved", true, true, true)).is_empty());
        assert!(ps_default_actions(&ps_default("rejected", true, true, true)).is_empty());
    }

    #[test]
    fn ps_default_lines_surface_reason_review_reason_and_unusable_notice() {
        let mut awaiting = ps_default("draft", false, false, false);
        assert_eq!(
            ps_default_lines(&awaiting),
            vec![
                "Prepared for review".to_owned(),
                "Awaiting a different current authorized Finance approver.".to_owned(),
            ]
        );
        awaiting.review_reason = Some("Needs a confirmed rate".to_owned());
        assert_eq!(
            ps_default_lines(&awaiting),
            vec![
                "Prepared for review".to_owned(),
                "Needs a confirmed rate".to_owned(),
                "Awaiting a different current authorized Finance approver.".to_owned(),
            ]
        );
        let mut unusable = ps_default("approved", false, false, false);
        unusable.usable = false;
        assert_eq!(
            ps_default_lines(&unusable),
            vec![
                "Prepared for review".to_owned(),
                "Current references are unavailable. Prepare a new edition for independent review."
                    .to_owned(),
            ]
        );
        assert_eq!(
            ps_default_lines(&ps_default("draft", true, true, true)),
            vec!["Prepared for review".to_owned()]
        );
        assert_eq!(
            ps_default_lines(&ps_default("approved", false, false, false)),
            vec!["Prepared for review".to_owned()]
        );
        let mut blank = ps_default("draft", true, true, true);
        blank.reason = "  ".to_owned();
        assert!(ps_default_lines(&blank).is_empty());
    }

    #[test]
    fn ps_default_notes_grouped_with_row_and_goods_reload_keeps_draft() {
        let source = include_str!("screens.rs");
        let grouped = ["ps_default_block(item", ", x_picked)"].concat();
        assert!(source.contains(&grouped));
        let detached = ["ps_default_lines(item)", ".iter().enumerate()"].concat();
        assert!(!source.contains(&detached));
        let reload = ["Reload Goods status", " and keep draft"].concat();
        assert!(source.contains(&reload));
        let stale = ["\"Reload goods status\""].concat();
        assert!(!source.contains(&stale));
    }

    #[test]
    fn gd_expected_text_only_when_defaults_bound() {
        let view = GdView {
            company_id: "co1".to_owned(),
            available: true,
            configured: Some(false),
            version: Some(0),
            can_configure: true,
            context_key: Some("ctx".to_owned()),
            configuration: None,
            charts: Vec::new(),
            accounts: Vec::new(),
            expected_sales_defaults: None,
            requires_approved_defaults: false,
            unavailable_reason: None,
        };
        assert_eq!(gd_expected_text(&view), None);
        let bound = GdView {
            expected_sales_defaults: Some(GdDefaultRef {
                id: "def-1".to_owned(),
                version: 2,
            }),
            ..view
        };
        let text = gd_expected_text(&bound).expect("bound defaults notice");
        assert!(text.contains("binds the current approved Sales defaults"));
        assert!(text.contains("does not override an approved no-VAT default"));
    }
}

#[cfg(test)]
mod reason_invalid_tests {
    use super::*;

    #[test]
    fn reason_invalid_marks_optional_overlong() {
        assert!(!reason_invalid(false, ""));
        assert!(!reason_invalid(false, "abcd"));
        assert!(!reason_invalid(false, &"a".repeat(1000)));
        assert!(reason_invalid(false, &"a".repeat(1001)));
        assert!(reason_invalid(false, &format!("  {}  ", "a".repeat(1001))));
        assert!(!reason_invalid(false, &format!("  {}  ", "a".repeat(1000))));
        assert!(reason_invalid(false, &"😀".repeat(1001)));
        assert!(!reason_invalid(false, &"😀".repeat(1000)));
        assert!(reason_invalid(true, "abcd"));
        assert!(!reason_invalid(true, "abcde"));
        assert!(reason_invalid(true, &"a".repeat(1001)));
        assert!(approve_reason_ok(false, &"a".repeat(1001)));
        let source = include_str!("screens.rs");
        assert!(source.contains("let reason_bad = reason_invalid(needs_reason, &reason_text);"));
        assert!(source.contains("aria_invalid: reason_bad,"));
    }
}

#[cfg(test)]
mod ec_cart_screen_tests {
    use super::*;

    fn ec_cart() -> EcCart {
        EcCart {
            id: "cart-1".to_owned(),
            company_id: "co1".to_owned(),
            branch_id: "br1".to_owned(),
            department_id: None,
            channel_id: "ch1".to_owned(),
            party_id: "pa1".to_owned(),
            warehouse_id: "wh1".to_owned(),
            currency: "THB".to_owned(),
            status: "open".to_owned(),
            version: 2,
            lines: vec![EcLine {
                id: "line-1".to_owned(),
                listing_id: "list-1".to_owned(),
                listing_version: 1,
                product_id: "prod-1".to_owned(),
                quantity_milli: 2000,
                price_minor: 7500,
                ordinal: 1,
            }],
        }
    }

    #[test]
    fn ec_cart_scoped_accepts_exact_id_and_company() {
        let cart = ec_cart();
        assert!(ec_cart_scoped("cart-1", Some("co1"), &cart).is_some());
        assert!(ec_cart_scoped("cart-1", None, &cart).is_some());
        assert!(ec_cart_scoped("cart-1", Some(""), &cart).is_some());
    }

    #[test]
    fn ec_cart_scoped_rejects_stale_detail() {
        let cart = ec_cart();
        assert!(ec_cart_scoped("cart-2", Some("co1"), &cart).is_none());
        assert!(ec_cart_scoped("", Some("co1"), &cart).is_none());
    }

    #[test]
    fn ec_cart_scoped_rejects_other_company_detail() {
        let cart = ec_cart();
        assert!(ec_cart_scoped("cart-1", Some("co2"), &cart).is_none());
        let mut unscoped = ec_cart();
        unscoped.company_id = String::new();
        assert!(ec_cart_scoped("cart-1", None, &unscoped).is_none());
    }

    #[test]
    fn ec_cart_rows_show_scoped_cart_and_lines() {
        let cart = ec_cart();
        let row = ec_cart_row(&cart);
        assert_eq!(row.id, "cart-1");
        assert_eq!(row.amount, "150.00 THB");
        let lines = ec_cart_line_rows(&cart);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].title, "prod-1");
        assert_eq!(lines[0].amount, "150.00 THB");
        assert_eq!(ec_cart_total(&cart), 15000);
    }

    #[test]
    fn ec_cart_id_pick_accepts_exact_id_only() {
        assert_eq!(ec_cart_id_pick(" cart-1 "), Ok("cart-1".to_owned()));
        for held in ["", " ", ".", "..", "bad/id", "has space", "line\nbreak"] {
            assert!(ec_cart_id_pick(held).is_err(), "must reject {held:?}");
        }
    }

    #[test]
    fn ec_cart_record_ok_rejects_inexact_ids() {
        assert!(ec_cart_record_ok("cart-1"));
        for held in ["", " cart-1", "cart-1 ", ".", "..", "bad/id", "bad\\id"] {
            assert!(!ec_cart_record_ok(held), "must reject {held:?}");
        }
    }

    #[test]
    fn ec_cart_scoped_rejects_malformed_detail() {
        let base = ec_cart();
        let mut dup_line = base.clone();
        dup_line.lines.push(base.lines[0].clone());
        let mut unsorted = base.clone();
        let mut extra = base.lines[0].clone();
        extra.id = "line-2".to_owned();
        extra.listing_id = "list-2".to_owned();
        extra.ordinal = 0;
        unsorted.lines.push(extra);
        let cases: Vec<EcCart> = vec![
            { let mut c = base.clone(); c.status = "draft".to_owned(); c },
            { let mut c = base.clone(); c.version = 0; c },
            { let mut c = base.clone(); c.currency = "thb".to_owned(); c },
            { let mut c = base.clone(); c.branch_id = String::new(); c },
            { let mut c = base.clone(); c.department_id = Some("bad/id".to_owned()); c },
            { let mut c = base.clone(); c.lines[0].quantity_milli = 0; c },
            { let mut c = base.clone(); c.lines[0].price_minor = -1; c },
            { let mut c = base.clone(); c.lines[0].listing_version = 0; c },
            { let mut c = base.clone(); c.lines[0].id = ".".to_owned(); c },
            dup_line,
            unsorted,
        ];
        for held in &cases {
            assert!(
                ec_cart_scoped("cart-1", None, held).is_none(),
                "must reject {held:?}"
            );
        }
    }

    #[test]
    fn ec_screens_use_port_cart_api() {
        let source = include_str!("screens.rs");
        assert!(source.contains("pub fn EcommerceList"));
        assert!(source.contains("pub fn EcommerceCartRecord"));
        assert!(source.contains("p.ecommerce_cart(&cid, None).await"));
        assert!(source.contains("p.ecommerce_cart(&wanted, None).await"));
        assert!(source.contains("ec_cart_scoped(&id, None, cart)"));
        assert!(source.contains("ec_cart_scoped(want, None, cart)"));
        assert!(!source.contains(concat!(
            "ecommerce cart detail is not ",
            "available from this source"
        )));
        assert!(!source.contains(concat!("EcCart", "Line")));
        assert!(!source.contains(concat!("struct Ec", "Cart {")));
        assert!(source.contains(concat!("if !ec_cart_", "record_ok(&id)")));
        assert!(source.contains(concat!("not_found(\"Ecommerce ", "cart\")")));
        assert!(source.contains(concat!("fail_block(error, ", "retry_view)")));
        assert!(source.contains(concat!("\"No ", "permission\"")));
    }

    fn ec_listing() -> EcListing {
        EcListing {
            id: "lst-1".to_owned(),
            company_id: "co1".to_owned(),
            channel_id: "chan-1".to_owned(),
            product_id: "prod-1".to_owned(),
            title: "Tea".to_owned(),
            currency: "THB".to_owned(),
            price_minor: 2500,
            status: "published".to_owned(),
            product_name: "Green Tea".to_owned(),
            channel_name: "Web".to_owned(),
            version: 3,
        }
    }

    #[test]
    fn ec_listing_scoped_accepts_selected_listing() {
        let listing = ec_listing();
        assert!(ec_listing_scoped("lst-1", Some("co1"), &listing).is_some());
        assert!(ec_listing_scoped("lst-1", None, &listing).is_some());
        assert!(ec_listing_scoped("lst-1", Some(""), &listing).is_some());
    }

    #[test]
    fn ec_listing_scoped_rejects_absent_listing() {
        let listing = ec_listing();
        assert!(ec_listing_scoped("lst-2", Some("co1"), &listing).is_none());
        assert!(ec_listing_scoped("", Some("co1"), &listing).is_none());
    }

    #[test]
    fn ec_listing_scoped_rejects_stale_other_company() {
        let listing = ec_listing();
        assert!(ec_listing_scoped("lst-1", Some("co2"), &listing).is_none());
        let mut unscoped = ec_listing();
        unscoped.company_id = String::new();
        assert!(ec_listing_scoped("lst-1", None, &unscoped).is_none());
    }

    #[test]
    fn ec_listing_row_shows_scoped_listing() {
        let row = ec_listing_row(&ec_listing());
        assert_eq!(row.id, "lst-1");
        assert_eq!(row.title, "Tea");
        assert_eq!(row.sub, "published · Web");
        assert_eq!(row.amount, "25.00 THB");
    }

    #[test]
    fn ec_listing_status_text_covers_statuses() {
        assert_eq!(ec_listing_status_text("draft"), "Draft");
        assert_eq!(ec_listing_status_text("published"), "Published");
        assert_eq!(ec_listing_status_text("rejected"), "Rejected");
        assert_eq!(ec_listing_status_text("retired"), "Retired");
        assert_eq!(ec_listing_status_text("other"), "other");
    }

    #[test]
    fn ec_listing_detail_rows_show_product_channel_status() {
        let rows = ec_listing_detail_rows(&ec_listing());
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].id, "lst-1-product");
        assert_eq!(rows[0].title, "Green Tea");
        assert_eq!(rows[0].sub, "prod-1");
        assert_eq!(rows[1].id, "lst-1-channel");
        assert_eq!(rows[1].title, "Web");
        assert_eq!(rows[1].sub, "chan-1");
        assert_eq!(rows[2].id, "lst-1-status");
        assert_eq!(rows[2].title, "Published");
        assert_eq!(rows[2].sub, "version 3");
        assert_eq!(rows[2].amount, "25.00 THB");
    }

    #[test]
    fn ec_listing_detail_rows_fall_back_to_ids_and_skip_blank() {
        let mut listing = ec_listing();
        listing.product_name = String::new();
        listing.channel_name = String::new();
        listing.channel_id = String::new();
        listing.status = "draft".to_owned();
        let rows = ec_listing_detail_rows(&listing);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].title, "prod-1");
        assert_eq!(rows[1].title, "Draft");
    }

    #[test]
    fn ec_listing_screen_uses_listing_detail_api() {
        let source = include_str!("screens.rs");
        assert!(source.contains("pub fn EcommerceListingRecord"));
        assert!(source.contains("p.ecommerce_listing(&wanted).await"));
        assert!(source.contains("ec_listing_scoped(&id, None, listing)"));
        assert!(source.contains("ec_listing_detail_rows"));
        assert!(source.contains("not_found(\"Ecommerce listing\")"));
        assert!(source.contains("fail_block(error, retry_view)"));
        assert!(!source.contains(&format!(
            "p.ecommerce_workspace_{}().await",
            "carts"
        )));
    }

    fn ec_channel() -> EcChannel {
        EcChannel {
            id: "chan-1".to_owned(),
            company_id: "co1".to_owned(),
            name: "Web".to_owned(),
            channel_type: "web".to_owned(),
            configuration_json: "{}".to_owned(),
            status: "active".to_owned(),
            created_by: "user-1".to_owned(),
            reviewed_by: None,
            version: 2,
            created_at: 10,
            updated_at: 20,
        }
    }

    #[test]
    fn ec_channel_scoped_accepts_selected_channel() {
        let channel = ec_channel();
        assert!(ec_channel_scoped("chan-1", Some("co1"), &channel).is_some());
        assert!(ec_channel_scoped("chan-1", None, &channel).is_some());
        assert!(ec_channel_scoped("chan-1", Some(""), &channel).is_some());
    }

    #[test]
    fn ec_channel_scoped_rejects_absent_channel() {
        let channel = ec_channel();
        assert!(ec_channel_scoped("chan-2", Some("co1"), &channel).is_none());
        assert!(ec_channel_scoped("", Some("co1"), &channel).is_none());
        assert!(ec_channel_scoped("bad/id", Some("co1"), &channel).is_none());
    }

    #[test]
    fn ec_channel_scoped_rejects_stale_other_company() {
        let channel = ec_channel();
        assert!(ec_channel_scoped("chan-1", Some("co2"), &channel).is_none());
        let mut unscoped = ec_channel();
        unscoped.company_id = String::new();
        assert!(ec_channel_scoped("chan-1", None, &unscoped).is_none());
    }

    #[test]
    fn ec_channel_scoped_rejects_malformed_channel() {
        let base = ec_channel();
        let cases: Vec<EcChannel> = vec![
            { let mut c = base.clone(); c.name = String::new(); c },
            { let mut c = base.clone(); c.name = "bad\u{1}name".to_owned(); c },
            { let mut c = base.clone(); c.channel_type = "store".to_owned(); c },
            { let mut c = base.clone(); c.configuration_json = String::new(); c },
            { let mut c = base.clone(); c.status = "published".to_owned(); c },
            { let mut c = base.clone(); c.created_by = "bad/id".to_owned(); c },
            { let mut c = base.clone(); c.reviewed_by = Some("bad/id".to_owned()); c },
            { let mut c = base.clone(); c.version = 0; c },
            { let mut c = base.clone(); c.created_at = -1; c },
            { let mut c = base.clone(); c.updated_at = 9; c },
        ];
        for held in &cases {
            assert!(
                ec_channel_scoped("chan-1", None, held).is_none(),
                "must reject {held:?}"
            );
        }
    }

    #[test]
    fn ec_channel_row_and_detail_rows_show_scoped_channel() {
        let channel = ec_channel();
        let row = ec_channel_row(&channel);
        assert_eq!(row.id, "chan-1");
        assert_eq!(row.title, "Web");
        assert_eq!(row.sub, "active · web");
        assert_eq!(ec_channel_status_text("draft"), "Draft");
        assert_eq!(ec_channel_status_text("active"), "Active");
        assert_eq!(ec_channel_status_text("rejected"), "Rejected");
        assert_eq!(ec_channel_status_text("retired"), "Retired");
        assert_eq!(ec_channel_status_text("other"), "other");
        let rows = ec_channel_detail_rows(&channel);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, "chan-1-status");
        assert_eq!(rows[0].title, "Active");
        assert_eq!(rows[0].sub, "version 2");
        assert_eq!(rows[1].id, "chan-1-type");
        assert_eq!(rows[1].title, "web");
        assert_eq!(rows[1].sub, "Web");
    }

    #[test]
    fn ec_channel_screen_uses_channel_detail_api() {
        let source = include_str!("screens.rs");
        assert!(source.contains("pub fn EcommerceChannelRecord"));
        assert!(source.contains("p.ecommerce_channel(&wanted).await"));
        assert!(source.contains("ec_channel_scoped(&id, None, channel)"));
        assert!(source.contains("ec_channel_detail_rows"));
        assert!(source.contains("not_found(\"Ecommerce channel\")"));
        assert!(source.contains("fail_block(error, retry_view)"));
        assert!(ec_channel_record_ok("chan-1"));
        for held in ["", "bad/id", "bad\\id", "has space"] {
            assert!(!ec_channel_record_ok(held), "must reject {held:?}");
        }
    }
}

#[cfg(test)]
mod doc_create_gate_tests {
    use super::*;

    #[test]
    fn doc_create_denied_only_when_editor_options_forbidden() {
        assert!(doc_create_denied(&Some(SalesError::Forbidden)));
        assert!(!doc_create_denied(&None));
        assert!(!doc_create_denied(&Some(SalesError::Unauthorized)));
        assert!(!doc_create_denied(&Some(SalesError::Unavailable(
            "down".to_owned()
        ))));
        let source = include_str!("screens.rs");
        assert!(source.contains("!doc_create_denied(&ed_options_error)"));
        assert!(source.contains("ed_opts_got.is_some()"));
    }

    #[test]
    fn write_denied_locks_stale_mutations_only_on_forbidden() {
        let forbidden = Some(SalesError::Forbidden);
        let none: Option<SalesError> = None;
        let unauthorized = Some(SalesError::Unauthorized);
        let conflict = Some(SalesError::Conflict("changed".to_owned()));
        let unavailable = Some(SalesError::Unavailable("down".to_owned()));
        assert!(write_denied(&[&none, &forbidden]));
        assert!(!write_denied(&[&none, &unauthorized]));
        assert!(!write_denied(&[&conflict]));
        assert!(!write_denied(&[&unavailable]));
        assert!(!write_denied(&[]));
        let source = include_str!("screens.rs");
        assert!(source.contains(concat!(
            "disabled: any_busy || write_denied || (act == Action::Approve",
            " && !approve_ok)"
        )));
        assert_eq!(
            source
                .matches(concat!("disabled: any_busy || write_denied", ","))
                .count(),
            7
        );
        assert!(source.contains(concat!(
            "if doc_can_edit(detail) && !write",
            "_denied {"
        )));
        assert!(source.contains(concat!(
            "matches!(got_failed, Some(SalesError::",
            "Forbidden))"
        )));
    }
}

#[cfg(test)]
mod mc_record_tests {
    use super::*;

    fn rep_view(marketing: bool) -> RepView {
        RepView {
            from: "2026-01-01".to_owned(),
            to: "2026-01-31".to_owned(),
            branch_id: None,
            property_id: None,
            campaign_id: Some("camp-1".to_owned()),
            owner_id: None,
            access: RepAccess {
                crm: true,
                marketing,
                hotel: false,
                sales_revenue: true,
                hotel_revenue: false,
                costs: false,
                revision: "r1".to_owned(),
            },
            metrics: Vec::new(),
            definitions: Vec::new(),
            transitions: Vec::new(),
            loss_reasons: Vec::new(),
            outcomes: vec![
                RepOutcome {
                    lead_id: "lead-1".to_owned(),
                    source: "form".to_owned(),
                    source_id: "cand-1".to_owned(),
                    state: "won".to_owned(),
                    available: true,
                },
                RepOutcome {
                    lead_id: "lead-2".to_owned(),
                    source: "ad".to_owned(),
                    source_id: "cand-2".to_owned(),
                    state: "open".to_owned(),
                    available: false,
                },
                RepOutcome {
                    lead_id: "lead-3".to_owned(),
                    source: " ".to_owned(),
                    source_id: "cand-3".to_owned(),
                    state: "open".to_owned(),
                    available: false,
                },
            ],
            branches: Vec::new(),
            properties: Vec::new(),
            campaigns: vec![RepOption {
                id: "camp-1".to_owned(),
                name: "Spring launch".to_owned(),
            }],
            owners: Vec::new(),
        }
    }

    #[test]
    fn mc_record_selects_campaign_sources_by_source() {
        let view = rep_view(true);
        assert!(mc_record_ok("camp-1", "form", "overview"));
        match mc_record(&view, "camp-1", "form", "overview") {
            McRecord::Ready(campaign, rows) => {
                assert_eq!(campaign.name, "Spring launch");
                assert_eq!(rows.len(), 1);
                assert_eq!(rows[0].lead_id, "lead-1");
            }
            McRecord::Denied => panic!("authorised campaign source record must load"),
        }
        match mc_record(&view, "camp-1", "Unspecified", "overview") {
            McRecord::Ready(_, rows) => assert_eq!(rows.len(), 1),
            McRecord::Denied => panic!("blank source must fall back to Unspecified"),
        }
        match mc_record(&view, "Spring launch", "form", "overview") {
            McRecord::Ready(campaign, rows) => {
                assert_eq!(campaign.id, "camp-1");
                assert_eq!(rows.len(), 1);
                assert_eq!(rows[0].lead_id, "lead-1");
            }
            McRecord::Denied => panic!("campaign name must resolve to its option"),
        }
        match mc_record(&view, " Spring launch ", "form", "overview") {
            McRecord::Ready(_, rows) => assert_eq!(rows.len(), 1),
            McRecord::Denied => panic!("trimmed campaign name must resolve"),
        }
        match mc_record(&view, "Spring launch", "", "overview") {
            McRecord::Ready(_, rows) => {
                assert_eq!(rows.len(), 1);
                assert_eq!(rows[0].lead_id, "lead-3");
            }
            McRecord::Denied => panic!("blank source must normalise to Unspecified"),
        }
        assert_eq!(mc_source(""), "Unspecified");
        assert_eq!(mc_source("  "), "Unspecified");
        assert_eq!(mc_source(" form "), "form");
        assert_eq!(MC_RECORD_SECTIONS, ["overview"]);
        assert_eq!(
            MC_RECORD_DENIED,
            "This record is unavailable in your current work scope."
        );
    }

    #[test]
    fn mc_record_denies_without_marketing_access_or_scope() {
        let denied_view = rep_view(false);
        assert!(matches!(
            mc_record(&denied_view, "camp-1", "form", "overview"),
            McRecord::Denied
        ));
        let view = rep_view(true);
        assert!(matches!(
            mc_record(&view, "camp-9", "form", "overview"),
            McRecord::Denied
        ));
        for (id, source, section) in [
            ("camp-1", "form", "history"),
            ("camp-1", "form", ""),
            ("", "form", "overview"),
            ("  ", "form", "overview"),
            ("a\u{1}b", "form", "overview"),
        ] {
            assert!(!mc_record_ok(id, source, section), "{id:?} {section:?}");
            assert!(
                matches!(mc_record(&view, id, source, section), McRecord::Denied),
                "{id:?} {section:?}"
            );
        }
        let long_source = "s".repeat(181);
        assert!(!mc_record_ok("camp-1", &long_source, "overview"));
        assert!(matches!(
            mc_record(&view, "camp-1", &long_source, "overview"),
            McRecord::Denied
        ));
        let long_id = "c".repeat(201);
        assert!(!mc_record_ok(&long_id, "form", "overview"));
        assert!(matches!(
            mc_record(&view, "a b", "form", "overview"),
            McRecord::Denied
        ));
        let mut stale_view = rep_view(true);
        stale_view.campaign_id = Some("camp-other".to_owned());
        assert!(matches!(
            mc_record(&stale_view, "Spring launch", "form", "overview"),
            McRecord::Denied
        ));
        let mut unfiltered_view = rep_view(true);
        unfiltered_view.campaign_id = None;
        assert!(matches!(
            mc_record(&unfiltered_view, "Spring launch", "form", "overview"),
            McRecord::Denied
        ));
        let source = include_str!("screens.rs");
        assert!(source.contains("pub fn SalesCampaignSourcesRecord"));
        assert!(source.contains("p.sales_report(&filters).await"));
        assert!(source.contains("current_view((*got).as_ref(), &id)"));
        assert!(!source.contains(&format!(".take({})", 30)));
        assert!(source.contains("aria_label: \"Campaign sources record unavailable\""));
        assert!(source.contains("fail_block(error, retry_view)"));
    }

    #[test]
    fn mc_campaign_prefers_id_and_denies_duplicate_names() {
        let mut dup = rep_view(true);
        dup.campaigns.push(RepOption {
            id: "camp-2".to_owned(),
            name: "Spring launch".to_owned(),
        });
        assert!(mc_campaign(&dup, "Spring launch").is_none());
        assert!(matches!(
            mc_record(&dup, "Spring launch", "form", "overview"),
            McRecord::Denied
        ));
        dup.campaign_id = Some("camp-2".to_owned());
        match mc_record(&dup, "camp-2", "form", "overview") {
            McRecord::Ready(campaign, rows) => {
                assert_eq!(campaign.id, "camp-2");
                assert_eq!(rows.len(), 1);
            }
            McRecord::Denied => panic!("exact id must resolve under duplicate names"),
        }
        let mut clash = rep_view(true);
        clash.campaigns[0].name = "camp-2".to_owned();
        clash.campaigns.push(RepOption {
            id: "camp-2".to_owned(),
            name: "Other launch".to_owned(),
        });
        clash.campaign_id = Some("camp-2".to_owned());
        assert_eq!(
            mc_campaign(&clash, "camp-2").map(|held| held.id.as_str()),
            Some("camp-2")
        );
        match mc_record(&clash, "camp-2", "form", "overview") {
            McRecord::Ready(campaign, rows) => {
                assert_eq!(campaign.id, "camp-2");
                assert_eq!(rows.len(), 1);
                assert_eq!(rows[0].lead_id, "lead-1");
            }
            McRecord::Denied => panic!("exact id must win over another campaign's name"),
        }
        let mut same = rep_view(true);
        same.campaigns.push(RepOption {
            id: "camp-1".to_owned(),
            name: "Spring launch".to_owned(),
        });
        match mc_record(&same, "Spring launch", "form", "overview") {
            McRecord::Ready(campaign, _) => assert_eq!(campaign.id, "camp-1"),
            McRecord::Denied => panic!("one distinct id under a name must still resolve"),
        }
    }
}

#[cfg(test)]
mod rep_record_tests {
    use super::*;

    fn rep_access_full() -> RepAccess {
        RepAccess {
            crm: true,
            marketing: true,
            hotel: true,
            sales_revenue: true,
            hotel_revenue: true,
            costs: true,
            revision: "r1".to_owned(),
        }
    }

    fn rep_view_full() -> RepView {
        RepView {
            from: "2026-01-01".to_owned(),
            to: "2026-01-31".to_owned(),
            branch_id: None,
            property_id: None,
            campaign_id: None,
            owner_id: None,
            access: rep_access_full(),
            metrics: vec![RepMetric {
                id: "received".to_owned(),
                label: "Leads received".to_owned(),
                value: RepValue::Int(2),
                unit: "count".to_owned(),
                formula: "Distinct leads".to_owned(),
                source: "crm_leads".to_owned(),
                drilldown: vec!["l1".to_owned(), "l2".to_owned()],
            }],
            definitions: vec![
                RepDef {
                    id: "transitions".to_owned(),
                    unit: "count".to_owned(),
                    formula: "Stage change events".to_owned(),
                    source: "crm_case_events".to_owned(),
                },
                RepDef {
                    id: "lossReasons".to_owned(),
                    unit: "count".to_owned(),
                    formula: "Loss events".to_owned(),
                    source: "crm_case_events".to_owned(),
                },
                RepDef {
                    id: "outcomes".to_owned(),
                    unit: "record".to_owned(),
                    formula: "Cohort wins".to_owned(),
                    source: "crm_opportunities".to_owned(),
                },
            ],
            transitions: Vec::new(),
            loss_reasons: Vec::new(),
            outcomes: Vec::new(),
            branches: Vec::new(),
            properties: Vec::new(),
            campaigns: Vec::new(),
            owners: Vec::new(),
        }
    }

    #[test]
    fn rep_notices_and_gating_follow_access() {
        let mut access = rep_access_full();
        assert!(rep_access_notices(&access).is_empty());
        access.hotel = false;
        access.marketing = false;
        assert_eq!(
            rep_access_notices(&access),
            vec![
                "Hotel source history is unavailable under current access.",
                "Marketing campaign history is unavailable under current access.",
            ]
        );
        let filters = RepFilters {
            from: None,
            to: None,
            branch_id: Some("br1".to_owned()),
            property_id: Some("p1".to_owned()),
            campaign_id: Some("c1".to_owned()),
            owner_id: Some("u1".to_owned()),
        };
        let gated = rep_gated(filters.clone(), Some(&access));
        assert_eq!(gated.branch_id.as_deref(), Some("br1"));
        assert_eq!(gated.property_id, None);
        assert_eq!(gated.campaign_id, None);
        assert_eq!(gated.owner_id.as_deref(), Some("u1"));
        assert_eq!(rep_gated(filters, None), RepFilters {
            from: None,
            to: None,
            branch_id: Some("br1".to_owned()),
            property_id: Some("p1".to_owned()),
            campaign_id: Some("c1".to_owned()),
            owner_id: Some("u1".to_owned()),
        });
    }

    #[test]
    fn rep_outcome_text_never_leaks_restricted_source() {
        let available = RepOutcome {
            lead_id: "l1".to_owned(),
            source: "sales".to_owned(),
            source_id: "o1".to_owned(),
            state: "confirmed".to_owned(),
            available: true,
        };
        assert_eq!(
            rep_outcome_text(&available),
            "sales · o1 · Current source state: confirmed"
        );
        let restricted = RepOutcome {
            lead_id: "l2".to_owned(),
            source: "sales".to_owned(),
            source_id: "secret-1".to_owned(),
            state: "confirmed".to_owned(),
            available: false,
        };
        let text = rep_outcome_text(&restricted);
        assert_eq!(text, "sales · Restricted source · Current source state: confirmed");
        assert!(!text.contains("secret-1"), "restricted text: {text}");
    }

    #[test]
    fn rep_drilldown_caps_and_definitions_resolve_by_id() {
        let ids: Vec<String> = (0..105).map(|index| format!("l{index}")).collect();
        let drilled = rep_drilldown(&ids);
        assert_eq!(drilled.len(), 100);
        assert_eq!(drilled[0], "l0");
        assert_eq!(drilled[99], "l99");
        let view = rep_view_full();
        for id in ["transitions", "lossReasons", "outcomes"] {
            assert!(rep_definition(&view, id).is_some(), "{id}");
        }
        assert!(rep_definition(&view, "missing").is_none());
        let def = rep_definition(&view, "lossReasons").expect("loss definition");
        let text = rep_def_text(&view, def);
        assert!(text.contains("Loss events"), "{text}");
        assert!(text.contains("Unit: count"), "{text}");
        assert!(text.contains("Source: crm_case_events"), "{text}");
        assert!(text.contains("2026-01-01–2026-01-31"), "{text}");
        assert!(text.contains("Asia/Bangkok"), "{text}");
        let meta = rep_metric_meta(&view, &view.metrics[0]);
        assert!(meta.contains("Unit: count"), "{meta}");
        assert!(meta.contains("Source: crm_leads"), "{meta}");
        assert!(meta.contains("Asia/Bangkok"), "{meta}");
        let source = include_str!("screens.rs");
        assert!(source.contains("rep_access_notices(&held.access)"));
        assert!(source.contains("rep_definition(held, \"transitions\")"));
        assert!(source.contains("rep_definition(held, \"lossReasons\")"));
        assert!(source.contains("rep_definition(held, \"outcomes\")"));
        assert!(source.contains("rep_gated(filters, gate.as_ref())"));
        assert!(source.contains("\"No stage changes.\""));
        assert!(source.contains("\"No lost opportunities.\""));
        assert!(source.contains("\"No confirmed outcomes.\""));
        assert!(source.contains("if show_property {"));
        assert!(source.contains("if show_campaign {"));
        assert!(source.contains("if show_owner {"));
    }
}

#[cfg(test)]
mod mkc_record_tests {
    use super::*;

    #[test]
    fn mkc_record_ok_accepts_only_bounded_overview_ids() {
        assert!(mkc_record_ok("cand-1", "overview"));
        assert_eq!(MKC_RECORD_SECTIONS, ["overview"]);
        assert_eq!(
            MKC_RECORD_DENIED,
            "This record is unavailable in your current work scope."
        );
        for (id, section) in [
            ("cand-1", "history"),
            ("cand-1", ""),
            ("cand-1", "Overview"),
            ("", "overview"),
            ("  ", "overview"),
            (" cand-1", "overview"),
            ("cand-1 ", "overview"),
            ("a/b", "overview"),
            ("a\\b", "overview"),
            ("a%2Fb", "overview"),
            ("a b", "overview"),
            ("a\u{1}b", "overview"),
        ] {
            assert!(!mkc_record_ok(id, section), "{id:?} {section:?}");
        }
        let long_id = "c".repeat(201);
        assert!(!mkc_record_ok(&long_id, "overview"));
    }

    #[test]
    fn mkc_record_never_reuses_sales_report_outcomes() {
        let source = include_str!("screens.rs");
        assert!(source.contains("pub fn SalesMarketingCandidateRecord"));
        assert!(source.contains("aria_label: \"Marketing candidate record unavailable\""));
        assert!(!source.contains(concat!("sales_marketing", "_candidate_body")));
        assert!(!source.contains(concat!("mkc_record", "(held")));
        assert!(!source.contains(concat!("MkcRecord", "::Ready")));
    }

    fn mkc_detail(id: &str) -> MkcDetail {
        MkcDetail {
            candidate: MkcCandidate {
                id: id.to_owned(),
                contact_name: "Ada Example".to_owned(),
                contact_detail: "ada.example.test".to_owned(),
                form_name: "Spring launch".to_owned(),
                status: "pending".to_owned(),
                crm_lead_id: Some("lead-1".to_owned()),
                version: 3,
            },
            history: vec![MkcEvent {
                id: "evt-1".to_owned(),
                version: 2,
                event_type: "called".to_owned(),
                channel: "phone".to_owned(),
                evidence: "caller confirmed interest".to_owned(),
            }],
        }
    }

    #[test]
    fn mkc_detail_scoped_accepts_exact_candidate_only() {
        let detail = mkc_detail("cand-1");
        assert!(mkc_detail_scoped("cand-1", &detail).is_some());
        assert!(mkc_detail_scoped("cand-9", &detail).is_none());
        let mut stale = mkc_detail("cand-1");
        stale.candidate.status = "unknown".to_owned();
        assert!(mkc_detail_scoped("cand-1", &stale).is_none());
    }

    #[test]
    fn mkc_rows_show_candidate_and_history_without_contact_detail() {
        let detail = mkc_detail("cand-1");
        let row = mkc_candidate_row(&detail.candidate);
        assert_eq!(row.title, "Ada Example");
        assert_eq!(row.sub, "Spring launch · pending");
        assert_eq!(row.amount, "v3");
        let rows = mkc_history_rows(&detail);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "called");
        assert_eq!(rows[0].sub, "phone · caller confirmed interest");
        assert_eq!(rows[0].amount, "v2");
        assert!(!rows[0].title.contains("ada.example.test"));
        assert!(!rows[0].sub.contains("ada.example.test"));
        assert_eq!(
            mkc_lead_href("acme", "lead-1").as_deref(),
            Some("/holdings/acme/customers-sales/sales/pipeline/lead-1/overview")
        );
        assert_eq!(mkc_lead_href("acme", "bad/id"), None);
        let source = include_str!("screens.rs");
        assert!(source.contains("marketing_candidate_detail(&wanted)"));
        assert!(source.contains("fn mkc_candidate_record_body"));
    }
}

#[cfg(test)]
mod od_record_tests {
    use super::*;

    #[test]
    fn od_record_ok_accepts_only_bounded_overview_ids() {
        assert!(od_record_ok("order-1", "overview"));
        assert_eq!(OD_RECORD_SECTIONS, ["overview"]);
        assert_eq!(
            OD_RECORD_DENIED,
            "This record is unavailable in your current work scope."
        );
        for (id, section) in [
            ("order-1", "history"),
            ("order-1", ""),
            ("order-1", "Overview"),
            ("", "overview"),
            ("  ", "overview"),
            (" order-1", "overview"),
            ("order-1 ", "overview"),
            ("a/b", "overview"),
            ("a\\b", "overview"),
            ("a%2Fb", "overview"),
            ("a b", "overview"),
            ("a\u{1}b", "overview"),
        ] {
            assert!(!od_record_ok(id, section), "{id:?} {section:?}");
        }
        let long_id = "o".repeat(201);
        assert!(!od_record_ok(&long_id, "overview"));
    }

    #[test]
    fn od_record_delegates_overview_to_shared_order_record() {
        let source = include_str!("screens.rs");
        assert!(source.contains("pub fn SalesOrderRecord"));
        assert!(source.contains("aria_label: \"Sales order record unavailable\""));
        assert!(source.contains("OrderRecord(port, holding_slug, id)"));
        assert!(!source.contains(concat!("get_order", "_detail(&id)")));
    }
}

#[cfg(test)]
mod qt_record_tests {
    use super::*;

    #[test]
    fn qt_record_ok_accepts_only_bounded_overview_ids() {
        assert!(qt_record_ok("quote-1", "overview"));
        assert_eq!(QT_RECORD_SECTIONS, ["overview"]);
        for (id, section) in [
            ("quote-1", "history"),
            ("quote-1", ""),
            ("quote-1", "Overview"),
            ("", "overview"),
            ("  ", "overview"),
            (" quote-1", "overview"),
            ("quote-1 ", "overview"),
            ("a/b", "overview"),
            ("a\\b", "overview"),
            ("a%2Fb", "overview"),
            ("a b", "overview"),
            ("a\u{1}b", "overview"),
        ] {
            assert!(!qt_record_ok(id, section), "{id:?} {section:?}");
        }
        let long_id = "q".repeat(201);
        assert!(!qt_record_ok(&long_id, "overview"));
    }

    #[test]
    fn qt_record_delegates_overview_to_shared_quote_record() {
        let source = include_str!("screens.rs");
        assert!(source.contains("pub fn SalesQuoteRecord"));
        assert!(source.contains("aria_label: \"Quotation record unavailable\""));
        assert!(source.contains("QuoteRecord(port, holding_slug, id)"));
        assert!(!source.contains(concat!("get_quote", "_detail(&id)")));
    }
}

pub const WORK_ROLE_CHANGED_TEXT: &str =
    "Your access or selected role changed. Review the current choices and choose again.";
pub const WORK_ROLE_NONE_TEXT: &str =
    "No current role and package can open this page. Return to Apps to choose a workspace.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkRoleOption {
    pub assignment_id: String,
    pub assignment_version: i64,
    pub label: String,
    pub purchase_purpose: String,
    pub source_record: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkRoleChoices {
    pub company_id: String,
    pub company_name: String,
    pub revision: i64,
    pub selected_id: Option<String>,
    pub target: Option<String>,
    pub options: Vec<WorkRoleOption>,
}

pub enum WorkRoleView<'a> {
    Denied,
    Wait,
    SignIn,
    Empty,
    Fail(&'a SalesError),
    Redirect(String),
    Ready(&'a WorkRoleChoices),
}

fn work_role_id_ok(value: &str) -> bool {
    !value.trim().is_empty() && value.chars().count() <= 128
}

pub fn work_role_access_label(
    purpose: &str,
    source_record: bool,
    th: bool,
) -> Option<&'static str> {
    if source_record {
        return Some(if th {
            "เฉพาะงานที่ได้รับสิทธิ์"
        } else {
            "Authorized work"
        });
    }
    match purpose {
        "new-work" => None,
        "history" => Some(if th {
            "ประวัติเท่านั้น"
        } else {
            "History only"
        }),
        _ => Some(if th {
            "งานเดิมและประวัติ"
        } else {
            "Existing work and history"
        }),
    }
}

pub fn work_role_visible(choices: &WorkRoleChoices, company_id: &str) -> Vec<WorkRoleOption> {
    if !work_role_id_ok(company_id)
        || choices.company_id != company_id
        || !(0..=MAX_SAFE_VERSION).contains(&choices.revision)
    {
        return Vec::new();
    }
    choices
        .options
        .iter()
        .filter(|option| {
            work_role_id_ok(&option.assignment_id)
                && (1..=MAX_SAFE_VERSION).contains(&option.assignment_version)
                && !option.label.trim().is_empty()
        })
        .cloned()
        .collect()
}

pub fn work_role_launch_path(company_id: &str, target: &str) -> String {
    format!(
        "/launch?companyId={}&next={}",
        erpx_client::wire::escape(company_id),
        erpx_client::wire::escape(target)
    )
}

pub fn work_role_choose_path(company_id: &str, target: &str, access_changed: bool) -> String {
    let base = format!(
        "/choose-work-role?companyId={}&next={}",
        erpx_client::wire::escape(company_id),
        erpx_client::wire::escape(target)
    );
    if access_changed {
        format!("{base}&notice=access-changed")
    } else {
        base
    }
}

pub fn work_role_sign_in_path(company_id: &str, target: &str) -> String {
    format!(
        "/sso/start?next={}",
        erpx_client::wire::escape(&work_role_launch_path(company_id, target))
    )
}

pub fn work_role_launch_action(holding_routing: bool, audience: &str) -> String {
    if holding_routing && !audience.trim().is_empty() {
        format!("/launch?app={}", erpx_client::wire::escape(audience.trim()))
    } else {
        "/launch".to_owned()
    }
}

pub fn work_role_view<'a>(
    valid_input: bool,
    notice_access_changed: bool,
    company_id: &str,
    target: &str,
    result: Option<&'a Result<WorkRoleChoices, SalesError>>,
) -> WorkRoleView<'a> {
    if !valid_input {
        return WorkRoleView::Denied;
    }
    match result {
        None => WorkRoleView::Wait,
        Some(Err(SalesError::Unauthorized)) => WorkRoleView::SignIn,
        Some(Err(SalesError::Forbidden | SalesError::NotFound)) => WorkRoleView::Empty,
        Some(Err(error)) => WorkRoleView::Fail(error),
        Some(Ok(choices)) => {
            let live = choices
                .target
                .as_deref()
                .is_some_and(|value| !value.is_empty());
            if work_role_visible(choices, company_id).is_empty() {
                WorkRoleView::Empty
            } else if live && !notice_access_changed {
                WorkRoleView::Redirect(work_role_launch_path(company_id, target))
            } else {
                WorkRoleView::Ready(choices)
            }
        }
    }
}

#[allow(non_snake_case)]
#[allow(clippy::too_many_arguments)]
pub fn ChooseWorkRole(
    valid_input: bool,
    notice_access_changed: bool,
    holding_routing: bool,
    audience: String,
    company_id: String,
    target: String,
    apps_href: String,
    product_label: String,
    th: bool,
    choices: Option<Result<WorkRoleChoices, SalesError>>,
) -> Element {
    let view = work_role_view(
        valid_input,
        notice_access_changed,
        &company_id,
        &target,
        choices.as_ref(),
    );
    let heading = if th {
        "เลือกบทบาททำงาน"
    } else {
        "Choose a work role"
    };
    let instruction = if th {
        "เลือกบทบาทที่จะใช้ในพื้นที่ทำงานนี้"
    } else {
        "Choose the role to use in this workspace."
    };
    let changed_text = if th {
        "สิทธิ์หรือบทบาทเปลี่ยนไป โปรดตรวจรายการล่าสุดและเลือกอีกครั้ง"
    } else {
        WORK_ROLE_CHANGED_TEXT
    };
    let none_text = if th {
        "ไม่มีบทบาทและแพ็กเกจที่พร้อมใช้สำหรับหน้านี้ โปรดกลับไปเลือกพื้นที่ทำงาน"
    } else {
        WORK_ROLE_NONE_TEXT
    };
    let submit_text = if th { "ใช้บทบาทนี้" } else { "Use this role" };
    let sign_in_text = if th { "เข้าสู่ระบบ" } else { "Sign in" };
    let sign_in_path = work_role_sign_in_path(&company_id, &target);
    let is_sign_in = matches!(view, WorkRoleView::SignIn);
    let is_empty = matches!(view, WorkRoleView::Empty);
    let launch_action = work_role_launch_action(holding_routing, &audience);
    let (state_text, redirect_now, choices_now) = match view {
        WorkRoleView::Denied => (Some(error_line(&SalesError::NotFound)), None, None),
        WorkRoleView::Wait => (Some("Loading…".to_owned()), None, None),
        WorkRoleView::SignIn => (Some(SIGN_IN_TEXT.to_owned()), None, None),
        WorkRoleView::Empty => (Some(none_text.to_owned()), None, None),
        WorkRoleView::Fail(error) => (Some(error_line(error)), None, None),
        WorkRoleView::Redirect(path) => (None, Some(path), None),
        WorkRoleView::Ready(choices) => (None, None, Some(choices.clone())),
    };
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head(heading, &audience)}
            if let Some(text) = &state_text {
                p { class: "sal-muted", role: "alert", "{text}" }
            }
            if is_sign_in {
                a { class: "sal-btn sal-btn-ghost", href: "{sign_in_path}", "{sign_in_text}" }
            }
            if is_empty && !apps_href.is_empty() {
                a { class: "sal-btn sal-btn-ghost", href: "{apps_href}", "Apps" }
            }
            if let Some(choices_now) = &choices_now {
                p { class: "sal-muted", "{choices_now.company_name} · {product_label}" }
                p { class: "sal-muted", "{instruction}" }
                if notice_access_changed {
                    p { class: "sal-muted", role: "alert", "{changed_text}" }
                }
                for option in work_role_visible(choices_now, &company_id) {
                    form {
                        key: "{option.assignment_id}",
                        class: "sal-card",
                        method: "post",
                        action: "{launch_action}",
                        strong { "{option.label}" }
                        if let Some(detail) = work_role_access_label(&option.purchase_purpose, option.source_record, th) {
                            span { class: "sal-muted", " {detail}" }
                        }
                        input { type: "hidden", name: "companyId", value: "{company_id}" }
                        input { type: "hidden", name: "next", value: "{target}" }
                        input { type: "hidden", name: "assignmentId", value: "{option.assignment_id}" }
                        input { type: "hidden", name: "assignmentVersion", value: "{option.assignment_version}" }
                        input { type: "hidden", name: "revision", value: "{choices_now.revision}" }
                        div {
                            button { class: "sal-btn", type: "submit", "{submit_text}" }
                        }
                    }
                }
            }
            if let Some(path) = &redirect_now {
                meta { http_equiv: "refresh", content: "0;url={path}" }
                a { class: "sal-btn", href: "{path}", "Continue" }
            }
        }
    }
}

#[cfg(test)]
mod work_role_tests {
    use super::*;

    fn option(id: &str, version: i64, label: &str) -> WorkRoleOption {
        WorkRoleOption {
            assignment_id: id.to_owned(),
            assignment_version: version,
            label: label.to_owned(),
            purchase_purpose: "history".to_owned(),
            source_record: false,
        }
    }

    fn choices(company_id: &str, target: Option<String>) -> WorkRoleChoices {
        WorkRoleChoices {
            company_id: company_id.to_owned(),
            company_name: "Acme Co".to_owned(),
            revision: 7,
            selected_id: None,
            target,
            options: vec![
                option("asg-1", 3, "Holding owner"),
                option("asg-2", 1, " "),
                option("asg-3", 0, "Stale"),
                option("", 1, "Blank id"),
            ],
        }
    }

    #[test]
    fn work_role_denied_states_grant_no_surface() {
        let ready = Ok(choices("co1", None));
        assert!(matches!(
            work_role_view(false, false, "co1", "/holdings/acme/sales", Some(&ready)),
            WorkRoleView::Denied
        ));
        for error in [SalesError::Forbidden, SalesError::NotFound] {
            let denied = Err(error);
            assert!(matches!(
                work_role_view(true, false, "co1", "/holdings/acme/sales", Some(&denied)),
                WorkRoleView::Empty
            ));
        }
        let signed_out = Err(SalesError::Unauthorized);
        assert!(matches!(
            work_role_view(true, false, "co1", "/holdings/acme/sales", Some(&signed_out)),
            WorkRoleView::SignIn
        ));
        let foreign = Ok(choices("co-other", None));
        assert!(matches!(
            work_role_view(true, false, "co1", "/holdings/acme/sales", Some(&foreign)),
            WorkRoleView::Empty
        ));
        assert!(matches!(
            work_role_view(true, false, "co1", "/holdings/acme/sales", None),
            WorkRoleView::Wait
        ));
        let down = Err(SalesError::Unavailable("lookup down".to_owned()));
        assert!(matches!(
            work_role_view(true, false, "co1", "/holdings/acme/sales", Some(&down)),
            WorkRoleView::Fail(_)
        ));
    }

    #[test]
    fn work_role_visible_filters_stale_options_and_foreign_company() {
        let owned = choices("co1", None);
        let visible = work_role_visible(&owned, "co1");
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].assignment_id, "asg-1");
        assert!(work_role_visible(&owned, "co-other").is_empty());
        assert!(work_role_visible(&owned, "").is_empty());
    }

    #[test]
    fn work_role_caps_revision_and_assignment_version_at_shared_limit() {
        let mut over_revision = choices("co1", Some("/holdings/acme/sales".to_owned()));
        over_revision.revision = MAX_SAFE_VERSION + 1;
        assert!(work_role_visible(&over_revision, "co1").is_empty());
        let over_revision = Ok(over_revision);
        assert!(matches!(
            work_role_view(true, false, "co1", "/holdings/acme/sales", Some(&over_revision)),
            WorkRoleView::Empty
        ));
        let mut at_revision = choices("co1", None);
        at_revision.revision = MAX_SAFE_VERSION;
        assert_eq!(work_role_visible(&at_revision, "co1").len(), 1);
        let mut versions = choices("co1", None);
        versions.options = vec![
            option("asg-max", MAX_SAFE_VERSION, "At limit"),
            option("asg-over", MAX_SAFE_VERSION + 1, "Over limit"),
        ];
        let visible = work_role_visible(&versions, "co1");
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].assignment_id, "asg-max");
    }

    #[test]
    fn work_role_live_target_redirects_unless_access_changed() {
        let live = Ok(choices("co1", Some("/holdings/acme/sales".to_owned())));
        match work_role_view(true, false, "co1", "/holdings/acme/sales", Some(&live)) {
            WorkRoleView::Redirect(path) => {
                assert_eq!(path, "/launch?companyId=co1&next=%2Fholdings%2Facme%2Fsales")
            }
            _ => panic!("expected redirect"),
        }
        assert!(matches!(
            work_role_view(true, true, "co1", "/holdings/acme/sales", Some(&live)),
            WorkRoleView::Ready(_)
        ));
        let foreign_live = Ok(choices("co-other", Some("/holdings/acme/sales".to_owned())));
        assert!(matches!(
            work_role_view(true, false, "co1", "/holdings/acme/sales", Some(&foreign_live)),
            WorkRoleView::Empty
        ));
        let mut stale = choices("co1", Some("/holdings/acme/sales".to_owned()));
        stale.revision = -1;
        let stale_live = Ok(stale);
        assert!(matches!(
            work_role_view(true, false, "co1", "/holdings/acme/sales", Some(&stale_live)),
            WorkRoleView::Empty
        ));
        let unchosen = Ok(choices("co1", None));
        assert!(matches!(
            work_role_view(true, false, "co1", "/holdings/acme/sales", Some(&unchosen)),
            WorkRoleView::Ready(_)
        ));
    }

    #[test]
    fn work_role_paths_and_access_labels_follow_owner_contract() {
        assert_eq!(
            work_role_sign_in_path("co1", "/holdings/acme/sales"),
            "/sso/start?next=%2Flaunch%3FcompanyId%3Dco1%26next%3D%252Fholdings%252Facme%252Fsales"
        );
        assert_eq!(work_role_launch_action(true, "sales"), "/launch?app=sales");
        assert_eq!(work_role_launch_action(false, "sales"), "/launch");
        assert_eq!(work_role_launch_action(true, " "), "/launch");
        assert_eq!(
            work_role_choose_path("co1", "/holdings/acme/sales", true),
            "/choose-work-role?companyId=co1&next=%2Fholdings%2Facme%2Fsales&notice=access-changed"
        );
        assert_eq!(
            work_role_choose_path("co1", "/holdings/acme/sales", false),
            "/choose-work-role?companyId=co1&next=%2Fholdings%2Facme%2Fsales"
        );
        assert_eq!(work_role_access_label("new-work", false, false), None);
        assert_eq!(
            work_role_access_label("history", false, false),
            Some("History only")
        );
        assert_eq!(
            work_role_access_label("settle-existing", false, false),
            Some("Existing work and history")
        );
        assert_eq!(
            work_role_access_label("new-work", true, false),
            Some("Authorized work")
        );
        assert_eq!(
            work_role_access_label("history", false, true),
            Some("ประวัติเท่านั้น")
        );
        assert_eq!(
            WORK_ROLE_NONE_TEXT,
            "No current role and package can open this page. Return to Apps to choose a workspace."
        );
        assert_eq!(
            WORK_ROLE_CHANGED_TEXT,
            "Your access or selected role changed. Review the current choices and choose again."
        );
    }
}

#[cfg(test)]
mod nt_record_tests {
    use super::*;

    fn view(order_id: &str) -> NotesView {
        NotesView {
            customer: NtCustomer {
                id: "p1".to_owned(),
                name: "Northstar Co".to_owned(),
                code: "C-1".to_owned(),
                version: 4,
            },
            order: NtOrder {
                id: order_id.to_owned(),
                party_id: "p1".to_owned(),
                party_name: "Northstar".to_owned(),
                number: "SO-1".to_owned(),
                version: 3,
            },
            notes: Vec::new(),
            history: Vec::new(),
            can_create: true,
        }
    }

    #[test]
    fn nt_record_ok_rejects_malformed_ids() {
        assert!(nt_record_ok("o1"));
        assert!(!nt_record_ok(""));
        assert!(!nt_record_ok(" o1"));
        assert!(!nt_record_ok("o1 "));
        assert!(!nt_record_ok("o 1"));
        assert!(!nt_record_ok("o/1"));
        assert!(!nt_record_ok("o\\1"));
        assert!(!nt_record_ok("o%31"));
        assert!(!nt_record_ok("o?x=1"));
        assert!(!nt_record_ok("o#frag"));
        assert!(!nt_record_ok(&"o".repeat(201)));
        assert!(nt_record_ok(&"o".repeat(200)));
    }

    #[test]
    fn nt_record_allows_only_matching_order() {
        let held = view("o1");
        assert!(matches!(nt_record(Some(&held), "o1"), NtRecord::Ready(_)));
        assert!(matches!(nt_record(Some(&held), "o2"), NtRecord::Denied));
        assert!(matches!(nt_record(Some(&held), ""), NtRecord::Denied));
        assert!(matches!(nt_record(None, "o1"), NtRecord::Denied));
        let foreign = view("o2");
        assert!(matches!(
            nt_record(Some(&foreign), "o1"),
            NtRecord::Denied
        ));
    }
}

#[cfg(test)]
mod mc_landing_tests {
    use super::*;

    fn rep_view(marketing: bool) -> RepView {
        RepView {
            from: "2026-01-01".to_owned(),
            to: "2026-01-31".to_owned(),
            branch_id: None,
            property_id: None,
            campaign_id: Some("camp-1".to_owned()),
            owner_id: None,
            access: RepAccess {
                crm: true,
                marketing,
                hotel: false,
                sales_revenue: true,
                hotel_revenue: false,
                costs: false,
                revision: "r1".to_owned(),
            },
            metrics: Vec::new(),
            definitions: Vec::new(),
            transitions: Vec::new(),
            loss_reasons: Vec::new(),
            outcomes: vec![
                RepOutcome {
                    lead_id: "lead-1".to_owned(),
                    source: "form".to_owned(),
                    source_id: "cand-1".to_owned(),
                    state: "won".to_owned(),
                    available: true,
                },
                RepOutcome {
                    lead_id: "lead-2".to_owned(),
                    source: "ad".to_owned(),
                    source_id: "cand-2".to_owned(),
                    state: "open".to_owned(),
                    available: false,
                },
                RepOutcome {
                    lead_id: "lead-3".to_owned(),
                    source: " ".to_owned(),
                    source_id: "cand-3".to_owned(),
                    state: "open".to_owned(),
                    available: false,
                },
            ],
            branches: Vec::new(),
            properties: Vec::new(),
            campaigns: vec![RepOption {
                id: "camp-1".to_owned(),
                name: "Spring launch".to_owned(),
            }],
            owners: Vec::new(),
        }
    }

    #[test]
    fn mc_landing_lists_authorized_campaigns_and_denies_without_marketing() {
        let view = rep_view(true);
        let campaigns = mc_landing_campaigns(&view).expect("authorised landing campaigns");
        assert_eq!(campaigns.len(), 1);
        assert_eq!(campaigns[0].id, "camp-1");
        assert_eq!(campaigns[0].name, "Spring launch");
        assert_eq!(
            mc_campaign_href("acme", "camp-1").as_deref(),
            Some("/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview")
        );
        assert_eq!(mc_landing_campaigns(&rep_view(false)), None);
        let mut empty = rep_view(true);
        empty.campaigns.clear();
        assert_eq!(mc_landing_campaigns(&empty), Some(Vec::new()));
        for (slug, id) in [
            ("", "camp-1"),
            ("a/b", "camp-1"),
            ("a b", "camp-1"),
            ("acme", ""),
            ("acme", "a/b"),
            ("acme", "a b"),
            ("acme", "camp%2D1"),
        ] {
            assert_eq!(mc_campaign_href(slug, id), None, "{slug:?} {id:?}");
        }
        assert_eq!(mc_campaign_href("acme", &"c".repeat(201)), None);
        let source = include_str!("screens.rs");
        assert!(source.contains("pub fn SalesMarketing(port: Arc<dyn SalesPort>, holding_slug: String)"));
        assert!(source.contains("p.sales_report(&landing_filters).await"));
        assert!(source.contains("mc_landing_campaigns"));
        assert!(source.contains("mc_campaign_href(&holding_slug, &campaign.id)"));
    }
}
