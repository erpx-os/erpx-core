use std::sync::Arc;

use dioxus::prelude::*;

use serde_json::Value as JsonValue;

use crate::port::{
    CashMovement, CatalogEdit, CatalogItem, DayClose, DayClosePage, DayReport, KitchenItem,
    KitchenPage, Line, OpsPage, Pay, PosError, PosPort, Refund, Sale, SalePage, SeatTable,
    ServicePolicy, SettingsPage, SettingsRegister, Shift, ShiftPage, Ticket,
};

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
        PosError::Forbidden => "You don't have permission to do this in this workspace. Ask an administrator if you need access.".to_owned(),
        PosError::NotFound => "That record was not found.".to_owned(),
        PosError::Conflict(message) => message.clone(),
        PosError::Unavailable(message) => message.clone(),
        PosError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &PosError) -> bool {
    matches!(
        error,
        PosError::Unauthorized | PosError::Forbidden | PosError::Unavailable(_)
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

pub fn lookup_ready(query: &str) -> bool {
    let query = query.trim();
    !query.is_empty() && query.chars().count() <= 100
}

pub fn lookup_sale_id(page: &SalePage, query: &str) -> Option<String> {
    let query = query.trim();
    if query.is_empty() {
        return None;
    }
    page.items
        .iter()
        .find(|sale| sale.id == query || sale.number.eq_ignore_ascii_case(query))
        .map(|sale| sale.id.clone())
}

pub fn history_sales(page: &SalePage) -> Vec<Sale> {
    page.items
        .iter()
        .filter(|sale| sale.state == "completed")
        .cloned()
        .collect()
}

pub fn history_rows(page: &SalePage) -> Vec<Row> {
    history_sales(page).iter().map(sale_row).collect()
}

pub fn history_sale_id(page: &SalePage, query: &str) -> Option<String> {
    let query = query.trim();
    if query.is_empty() {
        return None;
    }
    let sales = history_sales(page);
    sales
        .iter()
        .find(|sale| sale.id == query || sale.number.eq_ignore_ascii_case(query))
        .map(|sale| sale.id.clone())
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

fn net_minor(pay: &Pay) -> Option<i64> {
    pay.amount_minor
        .checked_sub(pay.refunded_minor)
        .filter(|net| *net >= 0)
}

fn paid_minor(ticket: &Ticket) -> Option<i64> {
    ticket
        .payments
        .iter()
        .filter(|pay| pay.state == "succeeded")
        .try_fold(0i64, |total, pay| total.checked_add(net_minor(pay)?))
}

pub fn due_minor(ticket: &Ticket) -> Option<i64> {
    let reserved: i64 = ticket
        .payments
        .iter()
        .filter(|pay| {
            matches!(
                pay.state.as_str(),
                "requested" | "pending" | "succeeded" | "exception"
            )
        })
        .try_fold(0i64, |total, pay| total.checked_add(net_minor(pay)?))?;
    ticket
        .sale
        .total_minor
        .checked_sub(reserved)
        .filter(|due| *due >= 0)
}

pub fn returnable_milli(line: &Line) -> i64 {
    (line.quantity_milli - line.returned_milli).max(0)
}

pub fn valid_return_lines(
    ticket: &Ticket,
    selected: &[(String, i64, bool)],
) -> Vec<(String, i64, bool)> {
    let mut out = Vec::new();
    for (id, quantity, restock) in selected {
        if *quantity < 1 {
            continue;
        }
        let Some(line) = ticket.lines.iter().find(|line| line.id == *id) else {
            continue;
        };
        if *quantity <= returnable_milli(line) && !out.iter().any(|(seen, _, _)| seen == id) {
            out.push((id.clone(), *quantity, *restock));
        }
    }
    out
}

pub fn return_reason_ok(reason: &str) -> bool {
    (3..=1000).contains(&reason.trim().chars().count())
}

pub fn line_editable(ticket: &Ticket, line: &Line) -> bool {
    ticket.can_sell
        && ticket.version >= 1
        && matches!(ticket.sale.state.as_str(), "open" | "held")
        && line.fulfillment_state == "draft"
}

pub fn line_removable(ticket: &Ticket, line_id: &str) -> bool {
    ticket.can_sell
        && ticket.version >= 1
        && matches!(ticket.sale.state.as_str(), "open" | "held")
        && ticket.payments.is_empty()
        && ticket.lines.iter().any(|line| {
            line.id == line_id
                && matches!(line.fulfillment_state.as_str(), "draft" | "cancelled")
        })
}

pub fn add_product_ok(product: &str) -> bool {
    let product = product.trim();
    !product.is_empty() && product.chars().count() <= 200
}

pub fn add_line_ready(ticket: &Ticket, product: &str, quantity_milli: i64, dirty: bool) -> bool {
    ticket.can_sell
        && ticket.version >= 1
        && matches!(ticket.sale.state.as_str(), "open" | "held")
        && add_product_ok(product)
        && (1..=999_999_999).contains(&quantity_milli)
        && !dirty
}

pub type AddAct = (String, i64, i64, i64, String, Vec<String>);

pub fn add_landed(ticket: &Ticket, held: &AddAct) -> bool {
    ticket.version > held.3 && ticket.lines.iter().any(|line| !held.5.contains(&line.id))
}

pub type HoldAct = (bool, i64);

fn pay_started(ticket: &Ticket) -> bool {
    ticket.payments.iter().any(|pay| {
        matches!(
            pay.state.as_str(),
            "requested" | "pending" | "exception" | "succeeded"
        )
    })
}

pub fn holdable(ticket: &Ticket) -> bool {
    ticket.can_sell
        && ticket.version >= 1
        && ticket.sale.state == "open"
        && !pay_started(ticket)
}

pub fn resumable(ticket: &Ticket) -> bool {
    ticket.can_sell
        && ticket.version >= 1
        && ticket.sale.state == "held"
        && !pay_started(ticket)
}

pub fn hold_done_text(hold: bool) -> &'static str {
    if hold {
        "Sale held."
    } else {
        "Sale resumed."
    }
}

pub fn hold_landed(ticket: &Ticket, held: &HoldAct) -> bool {
    let target = if held.0 { "held" } else { "open" };
    ticket.version > held.1 && ticket.sale.state == target
}

pub fn cancellable(ticket: &Ticket) -> bool {
    ticket.can_sell
        && ticket.version >= 1
        && matches!(ticket.sale.state.as_str(), "open" | "held")
        && !pay_started(ticket)
        && ticket.lines.iter().all(|line| {
            matches!(
                line.fulfillment_state.as_str(),
                "draft" | "queued" | "cancelled"
            )
        })
}

pub fn cancel_landed(ticket: &Ticket, held_version: i64) -> bool {
    ticket.version > held_version && ticket.sale.state == "cancelled"
}

pub fn cancel_done_text() -> &'static str {
    "Sale cancelled."
}

pub fn guests_editable(ticket: &Ticket, guests: Option<i64>) -> bool {
    ticket.can_sell
        && ticket.version >= 1
        && matches!(ticket.sale.state.as_str(), "open" | "held")
        && !pay_started(ticket)
        && guests.is_some_and(|count| (1..=100).contains(&count))
}

pub fn table_moveable(ticket: &Ticket) -> bool {
    ticket.can_sell
        && ticket.version >= 1
        && matches!(ticket.sale.state.as_str(), "open" | "held")
}

pub fn seat_at<'a>(tables: &'a [SeatTable], sale_id: &str) -> Option<&'a SeatTable> {
    tables
        .iter()
        .find(|table| table.occupied_sale.as_deref() == Some(sale_id))
}

pub fn seat_options<'a>(
    tables: &'a [SeatTable],
    register_id: Option<&str>,
) -> Vec<&'a SeatTable> {
    tables
        .iter()
        .filter(|table| {
            table.occupied_sale.is_none()
                && register_id.is_none_or(|register| table.register_id == register)
        })
        .collect()
}

pub fn seat_free(tables: &[SeatTable], register_id: &str, table_id: &str) -> bool {
    tables.iter().any(|table| {
        table.id == table_id
            && table.register_id == register_id
            && table.occupied_sale.is_none()
    })
}

pub fn seat_ready(
    page: &ShiftPage,
    shift_id: &str,
    guests: &str,
    currency: &str,
    tables: &[SeatTable],
    table_id: &str,
) -> bool {
    page.can_sell
        && guests_from_text(guests).is_some()
        && sale_currency_ok(currency)
        && page.items.iter().any(|shift| {
            shift.id == shift_id
                && shift.state == "open"
                && seat_free(tables, &shift.register_id, table_id)
        })
}

pub type GuestsAct = (i64, i64);
pub type SeatMoveAct = (String, i64);

pub fn guests_landed(ticket: &Ticket, held: &GuestsAct) -> bool {
    ticket.version > held.1 && matches!(ticket.sale.state.as_str(), "open" | "held")
}

pub fn move_landed(ticket: &Ticket, tables: &[SeatTable], held: &SeatMoveAct) -> bool {
    ticket.version > held.1
        && seat_at(tables, &ticket.sale.id).is_some_and(|table| table.id == held.0)
}

pub fn seat_sub(table: &SeatTable) -> String {
    let mut bits = Vec::new();
    if !table.register_name.trim().is_empty() {
        bits.push(table.register_name.clone());
    }
    if table.seats > 0 {
        bits.push(format!("Seats {}", table.seats));
    }
    match &table.occupied_sale {
        None => bits.push("Available".to_owned()),
        Some(_) => {
            if table.occupied_number.trim().is_empty() {
                bits.push("Occupied".to_owned());
            } else {
                bits.push(format!("Occupied · {}", table.occupied_number));
            }
        }
    }
    bits.join(" · ")
}

pub fn uncertain(error: &PosError) -> bool {
    matches!(error, PosError::Unavailable(_))
}

pub fn conflict(error: &PosError) -> bool {
    matches!(error, PosError::Conflict(_))
}

pub type QtyAct = (String, i64, i64, i64);
pub type PayAct = (i64, i64, i64);

pub fn qty_landed(ticket: &Ticket, held: &QtyAct) -> bool {
    ticket.version > held.3
        && ticket.lines.iter().any(|line| {
            line.id == held.0 && line.quantity_milli == held.1 && line.discount_minor == held.2
        })
}

pub fn pay_landed(ticket: &Ticket, held: &PayAct) -> bool {
    let Some(target) = held.2.checked_add(held.1) else {
        return false;
    };
    ticket.version > held.0
        && paid_minor(ticket).is_some_and(|paid| paid >= target)
}

pub fn done_landed(ticket: &Ticket, held_version: i64) -> bool {
    ticket.sale.state == "completed" && ticket.version >= held_version
}

pub fn rm_landed(ticket: &Ticket, held: &(String, i64)) -> bool {
    ticket.version > held.1 && !ticket.lines.iter().any(|line| line.id == held.0)
}

pub type RetAct = (i64, String, Vec<(String, i64, bool)>, Option<String>, String);

pub fn ret_uncertain(error: &PosError) -> bool {
    matches!(error, PosError::Unavailable(_))
}

pub fn same_ret_intent(
    held: &RetAct,
    version: i64,
    reason: &str,
    lines: &[(String, i64, bool)],
    shift: &Option<String>,
) -> bool {
    held.0 == version && held.1 == reason && held.2 == lines && held.3 == *shift
}

pub fn ret_request_resolved(ticket: &Ticket, held: &RetAct) -> bool {
    held.2.iter().any(|(id, quantity, _)| {
        ticket
            .lines
            .iter()
            .find(|line| line.id == *id)
            .map(|line| returnable_milli(line) < *quantity)
            .unwrap_or(true)
    })
}

pub fn refund_open(state: &str) -> bool {
    matches!(state, "requested" | "approved" | "processing" | "exception")
}

pub fn open_refund(ticket: &Ticket) -> Option<&Refund> {
    ticket
        .refunds
        .iter()
        .find(|refund| refund_open(&refund.state))
}

pub fn refund_state_label(state: &str) -> String {
    match state {
        "requested" => "Awaiting independent review".to_owned(),
        "approved" => "Approved · awaiting payout".to_owned(),
        "processing" => "Refund processing".to_owned(),
        "completed" | "succeeded" => "Refund completed".to_owned(),
        "rejected" => "Request rejected".to_owned(),
        "failed" => "Refund failed".to_owned(),
        "exception" => "Needs attention".to_owned(),
        "" => "Unknown status".to_owned(),
        other => other.chars().take(40).collect(),
    }
}

fn same_ret_lines(left: &[(String, i64, bool)], right: &[(String, i64, bool)]) -> bool {
    left.len() == right.len()
        && left.iter().all(|line| right.contains(line))
        && right.iter().all(|line| left.contains(line))
}

pub fn ret_reconciled(ticket: &Ticket, held: &RetAct) -> bool {
    ticket.refunds_known
        && ticket.refunds.iter().any(|refund| {
            refund.sale_id == ticket.sale.id && same_ret_lines(&held.2, &refund.lines)
        })
}

pub fn refund_reviewable(ticket: &Ticket, refund: &Refund) -> bool {
    ticket.can_approve
        && ticket.refunds_known
        && refund.state == "requested"
        && refund.version >= 1
}

pub type RevAct = (bool, String, i64, String);

pub fn refund_review_done_text(approve: bool) -> &'static str {
    if approve {
        "Refund approved."
    } else {
        "Refund rejected."
    }
}

pub fn refund_review_landed(ticket: &Ticket, held: &RevAct) -> bool {
    if !ticket.refunds_known {
        return false;
    }
    let Some(refund) = ticket.refunds.iter().find(|refund| refund.id == held.1) else {
        return false;
    };
    let expected = if held.0 {
        matches!(
            refund.state.as_str(),
            "approved" | "processing" | "completed" | "succeeded"
        )
    } else {
        refund.state == "rejected"
    };
    refund.version > held.2 && expected
}

pub fn day_text(millis: i64) -> String {
    if millis <= 0 {
        return String::new();
    }
    let days = millis.div_euclid(86_400_000);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    format!("{year:04}-{month:02}-{day:02}")
}

pub fn timeline(ticket: &Ticket) -> Vec<(String, String)> {
    let mut out = Vec::new();
    out.push((
        "Sale".to_owned(),
        join_bits(&[
            &ticket.sale.number,
            &ticket.sale.business_date,
            &ticket.sale.state,
        ]),
    ));
    for pay in &ticket.payments {
        out.push((
            "Payment".to_owned(),
            join_bits(&[
                &pay.method,
                &money(pay.amount_minor, &ticket.sale.currency),
                &pay.state,
            ]),
        ));
    }
    let mut refunds: Vec<&Refund> = ticket.refunds.iter().collect();
    refunds.sort_by_key(|refund| refund.created_at);
    for refund in refunds {
        let currency = if refund.currency.trim().is_empty() {
            &ticket.sale.currency
        } else {
            &refund.currency
        };
        out.push((
            format!("Return · {}", refund_state_label(&refund.state)),
            join_bits(&[
                &day_text(refund.created_at),
                &money(refund.amount_minor, currency),
                &refund.reason,
            ]),
        ));
    }
    if !ticket.refunds_known {
        out.push((
            "Returns".to_owned(),
            "Return status could not be checked from the server.".to_owned(),
        ));
    }
    out
}

pub fn kitchen_state_label(state: &str) -> String {
    match state {
        "draft" => "Not sent".to_owned(),
        "queued" => "Kitchen pending".to_owned(),
        "preparing" => "In progress".to_owned(),
        "ready" => "Ready to serve".to_owned(),
        "delivered" => "Delivered".to_owned(),
        "cancelled" => "Cancelled".to_owned(),
        "" => "Unknown status".to_owned(),
        other => other.chars().take(40).collect(),
    }
}

pub fn kitchen_action(state: &str) -> Option<(&'static str, &'static str)> {
    match state {
        "draft" => Some(("Send to kitchen", "queued")),
        "queued" => Some(("Start · consume ingredients", "preparing")),
        "preparing" => Some(("Ready to serve", "ready")),
        "ready" => Some(("Delivered", "delivered")),
        _ => None,
    }
}

pub fn kitchen_done_text(target: &str) -> &'static str {
    match target {
        "queued" => "Item sent to the kitchen.",
        "preparing" => "Preparation started.",
        "ready" => "Item ready to serve.",
        "delivered" => "Item delivered.",
        "cancelled" => "Item cancelled.",
        _ => "Kitchen item updated.",
    }
}

pub fn kitchen_can_act(page: &KitchenPage, item: &KitchenItem) -> bool {
    if item.version < 1 {
        return false;
    }
    match item.state.as_str() {
        "draft" | "ready" => page.can_sell,
        "queued" | "preparing" => page.can_kitchen,
        _ => false,
    }
}

pub fn kitchen_can_cancel(page: &KitchenPage, item: &KitchenItem) -> bool {
    page.can_kitchen
        && page.can_approve
        && item.version >= 1
        && matches!(
            item.state.as_str(),
            "draft" | "queued" | "preparing" | "ready" | "delivered"
        )
}

pub fn kitchen_reason_ok(reason: &str) -> bool {
    (3..=500).contains(&reason.trim().chars().count())
}

pub fn kitchen_stations(page: &KitchenPage) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in &page.items {
        let station = item.station.trim();
        if !station.is_empty() && !out.iter().any(|seen| seen == station) {
            out.push(station.to_owned());
        }
    }
    out
}

pub fn kitchen_items(page: &KitchenPage, station: Option<&str>) -> Vec<KitchenItem> {
    page.items
        .iter()
        .filter(|item| match station {
            Some(want) => item.station.trim() == want,
            None => true,
        })
        .cloned()
        .collect()
}

pub type KitchenAct = (String, i64, String);

pub fn kitchen_adv_landed(page: &KitchenPage, held: &KitchenAct) -> bool {
    match page.items.iter().find(|item| item.id == held.0) {
        None => true,
        Some(item) => item.version > held.1,
    }
}

pub fn kitchen_cancel_landed(page: &KitchenPage, held: &(String, i64)) -> bool {
    match page.items.iter().find(|item| item.id == held.0) {
        None => true,
        Some(item) => item.version > held.1,
    }
}

pub fn minor_from_text(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let (negative, rest) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    if rest.is_empty() {
        return None;
    }
    let (whole, frac) = match rest.split_once('.') {
        Some((whole, frac)) => (whole, Some(frac)),
        None => (rest, None),
    };
    if whole.is_empty() || !whole.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let frac_minor = match frac {
        None => 0,
        Some(frac) if frac.is_empty() => 0,
        Some(frac) if frac.len() <= 2 && frac.bytes().all(|byte| byte.is_ascii_digit()) => {
            let value: i64 = frac.parse().ok()?;
            if frac.len() == 1 {
                value * 10
            } else {
                value
            }
        }
        Some(_) => return None,
    };
    let whole_minor: i64 = whole.parse().ok()?;
    let total = whole_minor.checked_mul(100)?.checked_add(frac_minor)?;
    if total > 99_999_999_999 {
        return None;
    }
    Some(if negative { -total } else { total })
}

pub fn cash_count_ok(minor: Option<i64>) -> bool {
    minor.is_some_and(|value| (0..=99_999_999_999).contains(&value))
}

pub fn cash_amount_ok(minor: Option<i64>) -> bool {
    minor.is_some_and(|value| value != 0 && (-99_999_999_999..=99_999_999_999).contains(&value))
}

pub fn shift_reason_ok(reason: &str) -> bool {
    (3..=1000).contains(&reason.trim().chars().count())
}

pub fn shift_can_open(page: &ShiftPage) -> bool {
    page.can_sell
}

pub fn shift_can_close(page: &ShiftPage, shift: &Shift) -> bool {
    page.can_sell && shift.version >= 1 && shift.state == "open"
}

pub fn shift_can_move(page: &ShiftPage, shift: &Shift) -> bool {
    page.can_sell && shift.version >= 1 && shift.state == "open"
}

pub fn shift_can_review(page: &ShiftPage, shift: &Shift) -> bool {
    page.can_approve && shift.version >= 1 && shift.state == "closed"
}

pub fn movement_can_approve(page: &ShiftPage, shift: &Shift, movement: &CashMovement) -> bool {
    page.can_approve && shift.state == "open" && !movement.approved
}

pub fn shift_movements(page: &ShiftPage, shift_id: &str) -> Vec<CashMovement> {
    page.movements
        .iter()
        .filter(|movement| movement.shift_id == shift_id)
        .cloned()
        .collect()
}

pub type ShiftAct = (String, i64);

pub fn shift_act_landed(page: &ShiftPage, held: &ShiftAct) -> bool {
    match page.items.iter().find(|shift| shift.id == held.0) {
        None => true,
        Some(shift) => shift.version > held.1,
    }
}

pub fn open_landed(page: &ShiftPage, shift_id: &str) -> bool {
    page.items.iter().any(|shift| shift.id == shift_id)
}

pub fn movement_landed(page: &ShiftPage, movement_id: &str) -> bool {
    page.movements
        .iter()
        .any(|movement| movement.id == movement_id)
}

pub fn movement_approved(page: &ShiftPage, movement_id: &str) -> bool {
    page.movements
        .iter()
        .find(|movement| movement.id == movement_id)
        .map(|movement| movement.approved)
        .unwrap_or(false)
}

pub fn open_recorded(page: &ShiftPage, register_id: &str, opening_minor: i64) -> bool {
    page.items.iter().any(|shift| {
        shift.register_id == register_id
            && shift.opening_minor == opening_minor
            && shift.state == "open"
    })
}

pub type MoveAct = (String, i64, i64, String);

pub fn movement_recorded(page: &ShiftPage, held: &MoveAct) -> bool {
    page.movements.iter().any(|movement| {
        movement.shift_id == held.0
            && movement.amount_minor == held.2
            && movement.reason == held.3.trim()
    })
}

pub fn shift_done_text(operation: &str) -> &'static str {
    match operation {
        "open" => "Cash session opened.",
        "close" => "Cash session closed.",
        "review" => "Variance reviewed.",
        "move" => "Cash movement requested.",
        "approve" => "Cash movement approved.",
        _ => "Shift updated.",
    }
}

pub fn open_shifts(page: &ShiftPage) -> Vec<Shift> {
    page.items
        .iter()
        .filter(|shift| shift.state == "open")
        .cloned()
        .collect()
}

pub fn day_branch_ok(branch: &str) -> bool {
    let branch = branch.trim();
    (1..=200).contains(&branch.chars().count())
        && branch.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
        })
}

pub fn day_date_ok(date: &str) -> bool {
    let date = date.trim();
    let bytes = date.as_bytes();
    if date.chars().count() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !bytes
        .iter()
        .enumerate()
        .all(|(index, byte)| matches!(index, 4 | 7) || byte.is_ascii_digit())
    {
        return false;
    }
    let number = |slice: &[u8]| {
        slice
            .iter()
            .fold(0_u32, |total, byte| total * 10 + u32::from(byte - b'0'))
    };
    let year = number(&bytes[0..4]);
    let month = number(&bytes[5..7]);
    let day = number(&bytes[8..10]);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let max = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    day > 0 && day <= max
}

pub fn day_load_ready(branch: &str, date: &str) -> bool {
    day_branch_ok(branch) && day_date_ok(date)
}

pub fn day_close_for<'a>(
    page: &'a DayClosePage,
    branch: &str,
    date: &str,
) -> Option<&'a DayClose> {
    let branch = branch.trim();
    let date = date.trim();
    page.items
        .iter()
        .find(|close| close.branch_id == branch && close.business_date == date)
}

pub fn day_recent_closes(page: &DayClosePage) -> Vec<DayClose> {
    page.items.iter().take(10).cloned().collect()
}

pub fn day_can_prepare(report: &DayReport, close: Option<&DayClose>) -> bool {
    report.can_prepare && report.blockers.is_empty() && close.is_none()
}

pub fn day_can_confirm(report: &DayReport, close: &DayClose) -> bool {
    report.can_confirm && close.state == "prepared" && close.version >= 1
}

pub fn day_state_label(state: &str) -> String {
    match state {
        "prepared" => "Prepared · awaiting finance confirmation".to_owned(),
        "confirmed" => "Confirmed".to_owned(),
        "" => "Unknown status".to_owned(),
        other => other.chars().take(40).collect(),
    }
}

pub type DayPrepAct = (String, String);

pub type DayConfAct = (String, i64);

pub fn day_prep_landed(page: &DayClosePage, held: &DayPrepAct) -> bool {
    day_close_for(page, &held.0, &held.1).is_some()
}

pub fn day_conf_landed(page: &DayClosePage, held: &DayConfAct) -> bool {
    match page.items.iter().find(|close| close.id == held.0) {
        None => false,
        Some(close) => close.state == "confirmed" && close.version > held.1,
    }
}

pub fn day_done_text(prepare: bool) -> &'static str {
    if prepare {
        "Day close prepared."
    } else {
        "Day close confirmed."
    }
}

pub fn settings_register_pick<'a>(
    page: &'a SettingsPage,
    id: &str,
) -> Option<&'a SettingsRegister> {
    page.registers.iter().find(|register| register.id == id)
}

pub fn settings_item_pick<'a>(page: &'a SettingsPage, id: &str) -> Option<&'a CatalogItem> {
    page.items.iter().find(|item| item.id == id)
}

pub fn settings_mode_ok(mode: &str) -> bool {
    matches!(mode, "retail" | "restaurant")
}

pub fn settings_register_ready(page: &SettingsPage, warehouse: &str, name: &str, mode: &str) -> bool {
    page.can_configure
        && !warehouse.is_empty()
        && warehouse.chars().count() <= 200
        && (1..=100).contains(&name.trim().chars().count())
        && settings_mode_ok(mode)
}

pub fn catalog_kind_ok(kind: &str) -> bool {
    matches!(kind, "stock" | "recipe" | "service")
}

pub fn seats_from_text(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let seats: i64 = text.parse().ok()?;
    (1..=100).contains(&seats).then_some(seats)
}

pub fn catalog_recipe_ok(kind: &str, recipe_json: &str) -> bool {
    let Ok(recipe) = serde_json::from_str::<JsonValue>(recipe_json) else {
        return false;
    };
    let Some(parts) = recipe.as_array() else {
        return false;
    };
    if parts.len() > 50 || (parts.is_empty() && kind == "recipe") {
        return false;
    }
    parts.iter().all(|part| {
        part.is_object()
            && part
                .get("productId")
                .and_then(JsonValue::as_str)
                .is_some_and(|id| !id.is_empty() && id.chars().count() <= 200)
            && part
                .get("quantityMilli")
                .and_then(JsonValue::as_i64)
                .is_some_and(|qty| (1..=999_999_999).contains(&qty))
    })
}

pub fn catalog_modifiers_ok(modifiers_json: &str) -> bool {
    let Ok(modifiers) = serde_json::from_str::<JsonValue>(modifiers_json) else {
        return false;
    };
    match &modifiers {
        JsonValue::Array(choices) => choices.len() <= 30,
        JsonValue::Object(_) => {
            modifiers.get("version").and_then(JsonValue::as_i64) == Some(2)
                && modifiers
                    .get("groups")
                    .and_then(JsonValue::as_array)
                    .is_some_and(|groups| groups.len() <= 30)
        }
        _ => false,
    }
}

pub fn catalog_ready(
    page: &SettingsPage,
    kind: &str,
    station: &str,
    category: &str,
    barcode: &str,
    recipe_json: &str,
    modifiers_json: &str,
) -> bool {
    page.can_configure
        && catalog_kind_ok(kind)
        && (1..=100).contains(&station.chars().count())
        && category.chars().count() <= 100
        && barcode.trim().chars().count() <= 100
        && catalog_recipe_ok(kind, recipe_json)
        && catalog_modifiers_ok(modifiers_json)
}

pub fn table_ready(page: &SettingsPage, register_id: &str, name: &str, seats_text: &str) -> bool {
    page.can_configure
        && page
            .registers
            .iter()
            .any(|register| register.id == register_id)
        && (1..=40).contains(&name.trim().chars().count())
        && seats_from_text(seats_text).is_some()
}

pub fn bps_from_text(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let value: i64 = text.parse().ok()?;
    (0..=10000).contains(&value).then_some(value)
}

pub fn ops_ready(page: &OpsPage, discount_text: &str) -> bool {
    page.can_configure && page.version >= 1 && bps_from_text(discount_text).is_some()
}

pub fn schedules_ok(text: &str) -> bool {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > 32768 {
        return false;
    }
    let Ok(parsed) = serde_json::from_str::<JsonValue>(text) else {
        return false;
    };
    let Some(profiles) = parsed.as_object() else {
        return false;
    };
    if profiles.len() > 20 {
        return false;
    }
    profiles.iter().all(|(id, rule)| {
        let id_ok = !id.is_empty()
            && id.chars().count() <= 80
            && id.bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'));
        let Some(fields) = rule.as_object() else {
            return false;
        };
        let keys_ok = fields.keys().all(|key| {
            matches!(
                key.as_str(),
                "availableFromLocal"
                    | "availableUntilLocal"
                    | "daysOfWeek"
                    | "demoDefault"
                    | "provenance"
                    | "disabled"
            )
        });
        let time_ok = |key: &str| {
            fields.get(key).is_none_or(|value| {
                value.as_str().is_some_and(|time| {
                    let bytes = time.as_bytes();
                    time.chars().count() == 5
                        && bytes[2] == b':'
                        && [bytes[0], bytes[1], bytes[3], bytes[4]]
                            .iter()
                            .all(u8::is_ascii_digit)
                        && (bytes[0] - b'0') * 10 + (bytes[1] - b'0') <= 23
                        && (bytes[3] - b'0') * 10 + (bytes[4] - b'0') <= 59
                })
            })
        };
        let days_ok = fields.get("daysOfWeek").is_none_or(|value| {
            value.as_array().is_some_and(|days| {
                let mut seen: Vec<&str> = Vec::new();
                !days.is_empty()
                    && days.len() <= 7
                    && days.iter().all(|day| {
                        let day = day.as_str().unwrap_or_default();
                        let valid =
                            matches!(day, "mon" | "tue" | "wed" | "thu" | "fri" | "sat" | "sun")
                                && !seen.contains(&day);
                        if valid {
                            seen.push(day);
                        }
                        valid
                    })
            })
        });
        let flags_ok = ["demoDefault", "disabled"]
            .iter()
            .all(|key| fields.get(*key).is_none_or(|value| value.as_bool().is_some()));
        let note_ok = fields.get("provenance").is_none_or(|value| {
            value.as_str().is_some_and(|note| {
                (1..=500).contains(&note.trim().chars().count())
                    && !note.chars().any(char::is_control)
            })
        });
        let demo_ok = fields.get("demoDefault").and_then(JsonValue::as_bool) != Some(true)
            || fields.contains_key("provenance");
        id_ok && keys_ok && time_ok("availableFromLocal") && time_ok("availableUntilLocal")
            && days_ok && flags_ok && note_ok && demo_ok
    })
}

pub fn schedules_ready(page: &OpsPage, text: &str) -> bool {
    page.can_configure && page.version >= 1 && schedules_ok(text)
}

pub fn policy_ready(
    page: &OpsPage,
    enabled: bool,
    rate_text: &str,
    guests_text: &str,
    tax_text: &str,
    sub_price_text: &str,
    revenue: &str,
    provenance: &str,
) -> bool {
    let revenue = revenue.trim();
    page.can_accounting
        && page.version >= 1
        && bps_from_text(rate_text).is_some()
        && guests_from_text(guests_text).is_some()
        && bps_from_text(tax_text).is_some()
        && minor_from_text(sub_price_text)
            .is_some_and(|amount| (0..=9007199254740991).contains(&amount))
        && (1..=500).contains(&provenance.trim().chars().count())
        && !provenance.chars().any(char::is_control)
        && (!enabled
            || ((1..=200).contains(&revenue.chars().count())
                && !revenue.chars().any(char::is_control)))
}

fn normalize_json(value: &JsonValue) -> String {
    match value {
        JsonValue::Object(fields) => {
            let mut keys: Vec<&String> = fields.keys().collect();
            keys.sort();
            let parts: Vec<String> = keys
                .iter()
                .map(|key| {
                    format!(
                        "{}:{}",
                        JsonValue::String((*key).clone()),
                        normalize_json(&fields[*key])
                    )
                })
                .collect();
            format!("{{{}}}", parts.join(","))
        }
        JsonValue::Array(items) => {
            let parts: Vec<String> = items.iter().map(normalize_json).collect();
            format!("[{}]", parts.join(","))
        }
        other => other.to_string(),
    }
}

pub fn same_profiles(left: &str, right: &str) -> bool {
    let (Ok(left), Ok(right)) = (
        serde_json::from_str::<JsonValue>(left),
        serde_json::from_str::<JsonValue>(right),
    ) else {
        return false;
    };
    normalize_json(&left) == normalize_json(&right)
}

pub type OpsAct = (bool, i64, i64);

pub type SchedAct = (String, i64);

pub type PolAct = (ServicePolicy, i64);

pub fn ops_landed(page: &OpsPage, held: &OpsAct) -> bool {
    page.version > held.2 && page.enabled == held.0 && page.cashier_discount_bps == held.1
}

pub fn schedules_landed(page: &OpsPage, held: &SchedAct) -> bool {
    page.version > held.1 && same_profiles(&page.schedules_json, &held.0)
}

pub fn policy_landed(page: &OpsPage, held: &PolAct) -> bool {
    if page.version <= held.1 {
        return false;
    }
    let Ok(mut current) = serde_json::from_str::<JsonValue>(&page.policy_json) else {
        return false;
    };
    let Some(fields) = current.as_object_mut() else {
        return false;
    };
    fields.remove("demoDefault");
    if !fields.contains_key("revenueAccountId") {
        let policy = &held.0;
        let mut want = serde_json::json!({
            "version": 1,
            "enabled": policy.enabled,
            "rateBps": policy.rate_bps,
            "minimumGuests": policy.minimum_guests,
            "base": policy.base,
            "rounding": policy.rounding,
            "dineInOnly": policy.dine_in_only,
            "taxBps": policy.tax_bps,
            "taxInclusive": policy.tax_inclusive,
            "substitutionsEnabled": policy.substitutions_enabled,
            "substitutionPriceMinor": policy.substitution_price_minor,
            "provenance": policy.provenance.trim()
        });
        want.as_object_mut()
            .expect("policy object")
            .remove("demoDefault");
        return normalize_json(&current) == normalize_json(&want);
    }
    fields.remove("demoDefault");
    let policy = &held.0;
    let want = serde_json::json!({
        "version": 1,
        "enabled": policy.enabled,
        "rateBps": policy.rate_bps,
        "minimumGuests": policy.minimum_guests,
        "base": policy.base,
        "rounding": policy.rounding,
        "dineInOnly": policy.dine_in_only,
        "taxBps": policy.tax_bps,
        "taxInclusive": policy.tax_inclusive,
        "revenueAccountId": policy.revenue_account_id,
        "substitutionsEnabled": policy.substitutions_enabled,
        "substitutionPriceMinor": policy.substitution_price_minor,
        "provenance": policy.provenance.trim()
    });
    normalize_json(&current) == normalize_json(&want)
}

pub type RegAct = (Option<String>, String, String, String, bool, i64);

pub type CatAct = CatalogEdit;

pub type TableAct = (String, String, i64);

pub fn register_landed(page: &SettingsPage, held: &RegAct) -> bool {
    match &held.0 {
        Some(id) => page
            .registers
            .iter()
            .any(|register| register.id == *id && register.version > held.5),
        None => page
            .registers
            .iter()
            .any(|register| register.name == held.2 && register.mode == held.3),
    }
}

pub fn catalog_landed(page: &SettingsPage, held: &CatAct) -> bool {
    page.items.iter().any(|item| {
        item.id == held.product_id && item.catalog_version > held.expected_version
    })
}

pub fn settings_done_text(kind: &str) -> &'static str {
    match kind {
        "register" => "Sales point saved.",
        "catalog" => "Menu item saved.",
        "table" => "Table added.",
        "ops" => "Operations settings saved.",
        "schedules" => "Menu schedules saved.",
        "policy" => "Service policy saved.",
        _ => "Settings updated.",
    }
}

pub fn guests_from_text(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let guests: i64 = text.parse().ok()?;
    (1..=100).contains(&guests).then_some(guests)
}

pub fn sale_mode_ok(mode: &str) -> bool {
    matches!(mode, "retail" | "dine_in" | "takeaway")
}

pub fn sale_mode_label(mode: &str) -> &'static str {
    match mode {
        "retail" => "Retail",
        "dine_in" => "Dine in",
        "takeaway" => "Takeaway",
        _ => "Sale",
    }
}

pub fn sale_currency_ok(text: &str) -> bool {
    let text = text.trim();
    text.is_empty()
        || (text.chars().count() == 3 && text.bytes().all(|byte| byte.is_ascii_uppercase()))
}

pub fn create_sale_ready(
    page: &ShiftPage,
    shift_id: &str,
    guests: &str,
    mode: &str,
    currency: &str,
) -> bool {
    page.can_sell
        && sale_mode_ok(mode)
        && guests_from_text(guests).is_some()
        && sale_currency_ok(currency)
        && page
            .items
            .iter()
            .any(|shift| shift.id == shift_id && shift.state == "open")
}

pub type CreateAct = (String, i64, String, Option<String>, String);

pub fn same_create_intent(
    held: &CreateAct,
    shift: &str,
    guests: i64,
    mode: &str,
    currency: &Option<String>,
) -> bool {
    held.0 == shift && held.1 == guests && held.2 == mode && held.3 == *currency
}

pub fn create_locked(held: bool, error: Option<&PosError>, created: bool) -> bool {
    (held && error.is_some_and(uncertain)) || created
}

fn valid_option_label(text: &str) -> bool {
    !text.is_empty()
        && text.chars().count() <= 200
        && text
            .chars()
            .all(|ch| !matches!(ch, '\u{0}'..='\u{1f}' | '\u{7f}'))
}

pub fn option_summary(raw: &str) -> String {
    let Ok(serde_json::Value::Array(parts)) = serde_json::from_str::<serde_json::Value>(raw)
    else {
        return String::new();
    };
    if parts.len() > 3000 {
        return String::new();
    }
    let mut out: Vec<String> = Vec::new();
    for part in &parts {
        let valid_id = part
            .get("id")
            .and_then(serde_json::Value::as_str)
            .is_some_and(valid_option_label);
        let name = part.get("name").and_then(serde_json::Value::as_str);
        let price_ok = part
            .get("priceMinor")
            .and_then(serde_json::Value::as_i64)
            .is_some_and(|value| (0..=9_007_199_254_740_991).contains(&value));
        let Some(name) = name.filter(|name| valid_option_label(name)) else {
            return String::new();
        };
        if !valid_id || !price_ok {
            return String::new();
        }
        let group = part
            .get("groupName")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        if !group.is_empty() && !valid_option_label(group) {
            return String::new();
        }
        let quantity = match part.get("quantity") {
            None => 1,
            Some(value) => match value.as_i64() {
                Some(quantity) if (1..=99).contains(&quantity) => quantity,
                _ => return String::new(),
            },
        };
        let mut text = if group.is_empty() {
            name.to_owned()
        } else {
            format!("{group}: {name}")
        };
        if quantity > 1 {
            text.push_str(&format!(" × {quantity}"));
        }
        out.push(text);
    }
    out.join(", ")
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
    if paid_minor(ticket) != Some(ticket.sale.total_minor) {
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

fn retry_or_refresh(
    error: &PosError,
    retry: Callback<()>,
    refresh: Callback<()>,
) -> Callback<()> {
    if conflict(error) {
        refresh
    } else {
        retry
    }
}

fn fail_block(error: &PosError, retry: Callback<()>) -> Element {
    if *error == PosError::Forbidden {
        rsx! {
            div { class: "pos-signin", role: "alert",
                p { class: "pos-signin-title", "No permission" }
                p { class: "pos-muted", "{error_line(error)}" }
                button {
                    class: "pos-btn pos-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else if *error == PosError::Unauthorized {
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
    } else if conflict(error) {
        rsx! {
            div { class: "pos-load-error",
                p { class: "pos-error", role: "alert", "{error_line(error)}" }
                button {
                    class: "pos-btn pos-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Refresh status"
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
    let counted = shift
        .counted_minor
        .map(|value| money(value, ""))
        .unwrap_or_else(|| "—".to_owned());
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
            div { class: "pos-field", dt { "Counted" } dd { "{counted}" } }
            div { class: "pos-field", dt { "Expected" } dd { "{expected}" } }
            div { class: "pos-field", dt { "Variance" } dd { "{variance}" } }
        }
    }
}

fn day_report_detail(report: &DayReport) -> Element {
    let currency = &report.currency;
    let totals = &report.totals;
    rsx! {
        dl { class: "pos-fields",
            div { class: "pos-field", dt { "Branch" } dd { "{report.branch_id}" } }
            div { class: "pos-field", dt { "Business date" } dd { "{report.business_date}" } }
            div { class: "pos-field", dt { "Currency" } dd { "{report.currency}" } }
            div { class: "pos-field", dt { "Bills" } dd { "{totals.bills}" } }
            div { class: "pos-field", dt { "Gross" } dd { "{money(totals.gross_minor, currency)}" } }
            div { class: "pos-field", dt { "Discount" } dd { "{money(totals.discount_minor, currency)}" } }
            div { class: "pos-field", dt { "Sales" } dd { "{money(totals.sales_minor, currency)}" } }
            div { class: "pos-field", dt { "Tax" } dd { "{money(totals.tax_minor, currency)}" } }
            div { class: "pos-field", dt { "Refunds" } dd { "{money(totals.refund_minor, currency)}" } }
            div { class: "pos-field", dt { "Net" } dd { "{money(totals.net_minor, currency)}" } }
            div { class: "pos-field", dt { "Net tax" } dd { "{money(totals.net_tax_minor, currency)}" } }
            div { class: "pos-field", dt { "Cost" } dd { "{money(totals.cost_minor, currency)}" } }
            div { class: "pos-field", dt { "Waste" } dd { "{money(totals.waste_minor, currency)}" } }
            div { class: "pos-field", dt { "Cash variance" } dd { "{money(totals.cash_variance_minor, currency)}" } }
            div { class: "pos-field", dt { "Room charges" } dd { "{money(totals.room_charge_minor, currency)}" } }
            for (method, minor) in totals.received.clone() {
                div { class: "pos-field", key: "received-{method}", dt { "Received · {method}" } dd { "{money(minor, currency)}" } }
            }
            for (method, minor) in totals.returned.clone() {
                div { class: "pos-field", key: "returned-{method}", dt { "Returned · {method}" } dd { "{money(minor, currency)}" } }
            }
            div { class: "pos-field", dt { "Report digest" } dd { "{report.digest}" } }
        }
    }
}

fn day_close_detail(close: &DayClose) -> Element {
    let confirmed = close
        .confirmed_by
        .clone()
        .filter(|who| !who.trim().is_empty())
        .unwrap_or_else(|| "—".to_owned());
    rsx! {
        dl { class: "pos-fields",
            div { class: "pos-field", dt { "Branch" } dd { "{close.branch_id}" } }
            div { class: "pos-field", dt { "Business date" } dd { "{close.business_date}" } }
            div { class: "pos-field", dt { "State" } dd { "{day_state_label(&close.state)}" } }
            div { class: "pos-field", dt { "Version" } dd { "{close.version}" } }
            div { class: "pos-field", dt { "Prepared by" } dd { "{close.prepared_by}" } }
            div { class: "pos-field", dt { "Confirmed by" } dd { "{confirmed}" } }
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
        async move { p.get_ticket(&want).await }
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
    let mut pay_act = use_signal(|| None::<(i64, i64, i64)>);
    let fourth = port.clone();
    let pay_id = id.clone();
    let pay = use_resource(move || {
        let p = fourth.clone();
        let pay_id = pay_id.clone();
        async move {
            match pay_act.read().clone() {
                Some((version, amount, _paid_before)) => {
                    p.record_cash_payment(&pay_id, version, amount)
                        .await?;
                    Ok(Some(()))
                }
                None => Ok(None),
            }
        }
    });
    let mut rm_act = use_signal(|| None::<(String, i64)>);
    let sixth = port.clone();
    let rm_id = id.clone();
    let rm = use_resource(move || {
        let p = sixth.clone();
        let rm_id = rm_id.clone();
        async move {
            match rm_act.read().clone() {
                Some((line, version)) => {
                    p.remove_line(&rm_id, version, &line).await?;
                    Ok(Some(line))
                }
                None => Ok(None),
            }
        }
    });
    let mut hold_act = use_signal(|| None::<(bool, i64)>);
    let seventh = port.clone();
    let hold_id = id.clone();
    let hold = use_resource(move || {
        let p = seventh.clone();
        let hold_id = hold_id.clone();
        async move {
            match hold_act.read().clone() {
                Some((true, version)) => {
                    p.hold_sale(&hold_id, version).await?;
                    Ok(Some(true))
                }
                Some((false, version)) => {
                    p.resume_sale(&hold_id, version).await?;
                    Ok(Some(false))
                }
                None => Ok(None),
            }
        }
    });
    let mut rm_ask = use_signal(|| None::<String>);
    let mut ret_act =
        use_signal(|| None::<(i64, String, Vec<(String, i64, bool)>, Option<String>, String)>);
    let fifth = port.clone();
    let ret_id = id.clone();
    let ret = use_resource(move || {
        let p = fifth.clone();
        let ret_id = ret_id.clone();
        async move {
            match ret_act.read().clone() {
                Some((version, reason, lines, payout_shift, nonce)) => {
                    p.request_return(
                        &ret_id,
                        version,
                        &reason,
                        &lines,
                        payout_shift.as_deref(),
                        &nonce,
                    )
                    .await?;
                    Ok(Some(()))
                }
                None => Ok(None),
            }
        }
    });
    let mut rev_act = use_signal(|| None::<(bool, String, i64, String)>);
    let eighth = port.clone();
    let rev = use_resource(move || {
        let p = eighth.clone();
        async move {
            match rev_act.read().clone() {
                Some((true, refund, version, reason)) => {
                    p.approve_refund(&refund, version, &reason).await?;
                    Ok(Some(true))
                }
                Some((false, refund, version, reason)) => {
                    p.reject_refund(&refund, version, &reason).await?;
                    Ok(Some(false))
                }
                None => Ok(None),
            }
        }
    });
    let mut rev_ask = use_signal(|| None::<String>);
    let mut rev_target = use_signal(|| None::<(String, i64)>);
    let mut rev_reason = use_signal(|| String::new());
    let mut add_act = use_signal(|| None::<(String, i64, i64, i64, String, Vec<String>)>);
    let ninth = port.clone();
    let add_id = id.clone();
    let added = use_resource(move || {
        let p = ninth.clone();
        let add_id = add_id.clone();
        async move {
            match add_act.read().clone() {
                Some((product, quantity, discount, version, note, _before)) => {
                    p.add_line(&add_id, version, &product, quantity, discount, &note)
                        .await?;
                    Ok(Some(()))
                }
                None => Ok(None),
            }
        }
    });
    let mut cancel_act = use_signal(|| None::<i64>);
    let mut cancel_ask = use_signal(|| false);
    let tenth = port.clone();
    let cancel_id = id.clone();
    let cancelled = use_resource(move || {
        let p = tenth.clone();
        let cancel_id = cancel_id.clone();
        async move {
            match cancel_act.read().clone() {
                Some(version) => {
                    p.cancel_sale(&cancel_id, version).await?;
                    Ok(Some(()))
                }
                None => Ok(None),
            }
        }
    });
    let mut guests_act = use_signal(|| None::<(i64, i64)>);
    let mut guests_text = use_signal(|| String::new());
    let eleventh = port.clone();
    let guests_id = id.clone();
    let guests_done = use_resource(move || {
        let p = eleventh.clone();
        let guests_id = guests_id.clone();
        async move {
            match guests_act.read().clone() {
                Some((guests, version)) => {
                    p.set_sale_guests(&guests_id, version, guests).await?;
                    Ok(Some(()))
                }
                None => Ok(None),
            }
        }
    });
    let mut move_act = use_signal(|| None::<(String, i64)>);
    let mut move_pick = use_signal(|| None::<String>);
    let twelfth = port.clone();
    let move_id = id.clone();
    let table_done = use_resource(move || {
        let p = twelfth.clone();
        let move_id = move_id.clone();
        async move {
            match move_act.read().clone() {
                Some((table, version)) => {
                    p.move_sale_table(&move_id, version, &table).await?;
                    Ok(Some(()))
                }
                None => Ok(None),
            }
        }
    });
    let thirteenth = port.clone();
    let seats = use_resource(move || {
        let p = thirteenth.clone();
        async move { p.list_tables().await }
    });
    let mut add_product = use_signal(|| String::new());
    let mut add_note = use_signal(|| String::new());
    let mut add_qty = use_signal(|| 1000_i64);
    let mut add_msg = use_signal(|| None::<String>);
    let mut ret_sel = use_signal(|| Vec::<(String, i64, bool)>::new());
    let mut ret_reason = use_signal(|| String::new());
    let mut ret_shift = use_signal(|| None::<String>);
    let mut ret_note = use_signal(|| None::<String>);
    let mut pending = use_signal(|| Vec::<(String, i64)>::new());
    let mut recovered = use_signal(|| None::<&'static str>);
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
    let got_rm = rm.read();
    let removed_line = match view((*got_rm).as_ref()) {
        View::Ready(Some(line)) => Some(line.clone()),
        _ => None,
    };
    let removed_now = removed_line.is_some();
    let rm_error = match view((*got_rm).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let got_hold = hold.read();
    let hold_held = hold_act.read().clone();
    let held_now = matches!(view((*got_hold).as_ref()), View::Ready(Some(true)))
        && matches!(hold_held, Some((true, _)));
    let resumed_now = matches!(view((*got_hold).as_ref()), View::Ready(Some(false)))
        && matches!(hold_held, Some((false, _)));
    let hold_error = match view((*got_hold).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let got_ret = ret.read();
    let returned_now = matches!(view((*got_ret).as_ref()), View::Ready(Some(())));
    let ret_error = match view((*got_ret).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let ret_uncertain_now =
        ret_act.read().is_some() && ret_error.as_ref().is_some_and(ret_uncertain);
    let ret_locked = ret_uncertain_now || returned_now;
    let ret_confirmed_now = returned_now
        && ready.as_ref().is_some_and(|found| {
            ret_act
                .read()
                .as_ref()
                .is_some_and(|held| ret_reconciled(found, held))
        });
    let got_rev = rev.read();
    let reviewed_now = matches!(view((*got_rev).as_ref()), View::Ready(Some(_)));
    let rev_approve_now = reviewed_now
        && matches!(rev_act.read().clone(), Some((true, _, _, _)));
    let rev_error = match view((*got_rev).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let rev_uncertain_now =
        rev_act.read().is_some() && rev_error.as_ref().is_some_and(uncertain);
    let qty_uncertain_now =
        qty_act.read().is_some() && save_error.as_ref().is_some_and(uncertain);
    let pay_uncertain_now =
        pay_act.read().is_some() && pay_error.as_ref().is_some_and(uncertain);
    let done_uncertain_now =
        done_act.read().is_some() && done_error.as_ref().is_some_and(uncertain);
    let rm_uncertain_now =
        rm_act.read().is_some() && rm_error.as_ref().is_some_and(uncertain);
    let hold_uncertain_now =
        hold_act.read().is_some() && hold_error.as_ref().is_some_and(uncertain);
    let got_add = added.read();
    let added_now = matches!(view((*got_add).as_ref()), View::Ready(Some(())));
    let add_error = match view((*got_add).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let add_uncertain_now =
        add_act.read().is_some() && add_error.as_ref().is_some_and(uncertain);
    let got_cancel = cancelled.read();
    let cancel_now = matches!(view((*got_cancel).as_ref()), View::Ready(Some(())));
    let cancel_error = match view((*got_cancel).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let cancel_uncertain_now =
        cancel_act.read().is_some() && cancel_error.as_ref().is_some_and(uncertain);
    let got_seats = seats.read();
    let seats_known = matches!(view((*got_seats).as_ref()), View::Ready(_));
    let seat_rows: Vec<SeatTable> = match view((*got_seats).as_ref()) {
        View::Ready(rows) => rows.clone(),
        _ => Vec::new(),
    };
    let got_guests = guests_done.read();
    let guests_now = matches!(view((*got_guests).as_ref()), View::Ready(Some(())));
    let guests_error = match view((*got_guests).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let guests_uncertain_now =
        guests_act.read().is_some() && guests_error.as_ref().is_some_and(uncertain);
    let got_move = table_done.read();
    let move_now = matches!(view((*got_move).as_ref()), View::Ready(Some(())));
    let move_error = match view((*got_move).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let move_uncertain_now =
        move_act.read().is_some() && move_error.as_ref().is_some_and(uncertain);
    let checkout_locked = pay_uncertain_now
        || done_uncertain_now
        || hold_uncertain_now
        || add_uncertain_now
        || cancel_uncertain_now
        || guests_uncertain_now
        || move_uncertain_now;
    let qty_locked = qty_uncertain_now || rm_uncertain_now || checkout_locked;
    let rows: Vec<(Line, i64, bool, String, String, String, String, String)> = ready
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
                    let rm_id = line.id.clone();
                    (
                        line.clone(),
                        cur,
                        cur != line.quantity_milli,
                        label,
                        dec_id,
                        inc_id,
                        save_id,
                        rm_id,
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
    let paid_opt = ready.as_ref().and_then(paid_minor);
    let paid = paid_opt.unwrap_or(0);
    let version = ready.as_ref().map(|found| found.version).unwrap_or(0);
    let due_opt = ready.as_ref().and_then(due_minor);
    let due = due_opt.unwrap_or(0);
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
                && due_opt.is_some_and(|value| value > 0)
                && !found
                    .payments
                    .iter()
                    .any(|pay| pay.state == "requested" || pay.state == "pending")
        })
        .unwrap_or(false);
    let can_hold = ready
        .as_ref()
        .map(|found| holdable(found) && !dirty)
        .unwrap_or(false);
    let can_resume = ready
        .as_ref()
        .map(|found| resumable(found) && !dirty)
        .unwrap_or(false);
    let can_cancel = ready
        .as_ref()
        .map(|found| cancellable(found) && !dirty)
        .unwrap_or(false);
    let cancel_pay_started = ready.as_ref().is_some_and(|found| pay_started(found));
    let cancel_kitchen_active = ready.as_ref().is_some_and(|found| {
        found.lines.iter().any(|line| {
            !matches!(
                line.fulfillment_state.as_str(),
                "draft" | "queued" | "cancelled"
            )
        })
    });
    let completed_sale = ready
        .as_ref()
        .map(|found| found.sale.state == "completed")
        .unwrap_or(false);
    let cash_payout = ready
        .as_ref()
        .map(|found| {
            found
                .payments
                .iter()
                .any(|pay| pay.state == "succeeded" && pay.method == "cash")
        })
        .unwrap_or(false);
    let open_shifts: Vec<Shift> = ready
        .as_ref()
        .map(|found| {
            found
                .shifts
                .iter()
                .filter(|shift| shift.state == "open")
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let picked = ready
        .as_ref()
        .map(|found| valid_return_lines(found, &ret_sel.read()))
        .unwrap_or_default();
    let ret_reason_value = ret_reason.read().clone();
    let ret_reason_text = ret_reason_value.trim().to_owned();
    let reason_ok = return_reason_ok(&ret_reason_text);
    let payout_shifted = ret_shift.read().clone();
    let payout_ok = !cash_payout || payout_shifted.is_some();
    let ret_editable = ready
        .as_ref()
        .map(|found| found.can_sell && !ret_locked)
        .unwrap_or(false);
    let pending_refund = ready.as_ref().and_then(open_refund).cloned();
    let refunds_known = ready.as_ref().map(|found| found.refunds_known).unwrap_or(false);
    let return_blocked = pending_refund.is_some() || !refunds_known;
    let pending_refund_text = pending_refund.as_ref().map(|refund| {
        let currency = ready
            .as_ref()
            .map(|found| found.sale.currency.clone())
            .unwrap_or_default();
        let shown = if refund.currency.trim().is_empty() {
            &currency
        } else {
            &refund.currency
        };
        format!(
            "{} · {}",
            money(refund.amount_minor, shown),
            refund_state_label(&refund.state)
        )
    });
    let review_refund = ready.as_ref().and_then(|found| {
        found
            .refunds
            .iter()
            .find(|refund| refund_reviewable(found, refund))
            .cloned()
    });
    let review_panel = review_refund.as_ref().map(|refund| {
        (refund.id.clone(), refund.id.clone(), refund.version)
    });
    let review_requested = pending_refund
        .as_ref()
        .is_some_and(|refund| refund.state == "requested");
    let rev_reason_value = rev_reason.read().clone();
    let rev_reason_text = rev_reason_value.trim().to_owned();
    let rev_reason_ok = return_reason_ok(&rev_reason_text);
    let can_return = ready
        .as_ref()
        .map(|found| {
            found.can_sell
                && found.version >= 1
                && completed_sale
                && paid_opt.is_some_and(|value| value > 0)
                && !picked.is_empty()
                && reason_ok
                && payout_ok
                && !return_blocked
                && !ret_uncertain_now
        })
        .unwrap_or(false);
    let any_returnable = ready
        .as_ref()
        .map(|found| found.lines.iter().any(|line| returnable_milli(line) > 0))
        .unwrap_or(false);
    let add_product_value = add_product.read().clone();
    let add_note_value = add_note.read().clone();
    let add_qty_value = *add_qty.read();
    let add_note_ok = add_note_value.chars().count() <= 500;
    let add_before: Vec<String> = ready
        .as_ref()
        .map(|found| found.lines.iter().map(|line| line.id.clone()).collect())
        .unwrap_or_default();
    let can_add = ready
        .as_ref()
        .map(|found| {
            add_line_ready(found, &add_product_value, add_qty_value, dirty)
                && add_note_ok
                && !add_uncertain_now
        })
        .unwrap_or(false);
    let guests_text_value = guests_text.read().clone();
    let guests_count = guests_from_text(&guests_text_value);
    let can_guests = ready
        .as_ref()
        .map(|found| {
            guests_editable(found, guests_count) && !dirty && !guests_uncertain_now
        })
        .unwrap_or(false);
    let move_pick_value = move_pick.read().clone();
    let can_move = ready
        .as_ref()
        .map(|found| {
            table_moveable(found)
                && move_pick_value.is_some()
                && !dirty
                && !move_uncertain_now
        })
        .unwrap_or(false);
    let current_seat = ready
        .as_ref()
        .and_then(|found| seat_at(&seat_rows, &found.sale.id).cloned());
    let move_options: Vec<SeatTable> = seat_options(&seat_rows, None)
        .into_iter()
        .filter(|table| current_seat.as_ref().is_none_or(|seat| seat.id != table.id))
        .cloned()
        .collect();
    let ret_rows: Vec<(Line, i64, bool, String, String, String, String, i64)> = ready
        .as_ref()
        .map(|found| {
            found
                .lines
                .iter()
                .map(|line| {
                    let (qty, restock) = ret_sel
                        .read()
                        .iter()
                        .find(|(line_id, _, _)| line_id == &line.id)
                        .map(|(_, qty, restock)| (*qty, *restock))
                        .unwrap_or((0, false));
                    let label = if line.name.is_empty() {
                        line.id.clone()
                    } else {
                        line.name.clone()
                    };
                    let dec_id = line.id.clone();
                    let inc_id = line.id.clone();
                    let restock_id = line.id.clone();
                    let ret_max = returnable_milli(line);
                    (line.clone(), qty, restock, label, dec_id, inc_id, restock_id, ret_max)
                })
                .collect()
        })
        .unwrap_or_default();
    let done_text = if completed_now {
        "Sale completed."
    } else if held_now {
        "Sale held."
    } else if resumed_now {
        "Sale resumed."
    } else if cancel_now {
        cancel_done_text()
    } else if paid_now {
        "Payment recorded."
    } else if reviewed_now {
        refund_review_done_text(rev_approve_now)
    } else if ret_confirmed_now {
        "Return requested."
    } else if added_now {
        "Line added."
    } else if guests_now {
        "Guests updated."
    } else if move_now {
        "Table moved."
    } else if removed_now {
        "Line removed."
    } else if let Some(text) = recovered.read().clone() {
        text
    } else {
        "Quantity saved."
    };
    let busy = (qty_act.read().is_some() && (*got_save).is_none())
        || (done_act.read().is_some() && (*got_done).is_none())
        || (pay_act.read().is_some() && (*got_pay).is_none())
        || (rm_act.read().is_some() && (*got_rm).is_none())
        || (hold_act.read().is_some() && (*got_hold).is_none())
        || (rev_act.read().is_some() && (*got_rev).is_none())
        || (add_act.read().is_some() && (*got_add).is_none())
        || (cancel_act.read().is_some() && (*got_cancel).is_none())
        || (guests_act.read().is_some() && (*got_guests).is_none())
        || (move_act.read().is_some() && (*got_move).is_none())
        || (ret_act.read().is_some() && (*got_ret).is_none());
    let retry_ticket = Callback::new(move |_: ()| {
        let mut r = ticket;
        r.restart();
    });
    let refresh_ticket = Callback::new(move |_: ()| {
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
    let retry_rm = Callback::new(move |_: ()| {
        let mut r = rm;
        r.restart();
    });
    let retry_ret = Callback::new(move |_: ()| {
        let mut r = ret;
        r.restart();
    });
    let retry_hold = Callback::new(move |_: ()| {
        let mut r = hold;
        r.restart();
    });
    let retry_rev = Callback::new(move |_: ()| {
        let mut r = rev;
        r.restart();
    });
    let retry_add = Callback::new(move |_: ()| {
        let mut r = added;
        r.restart();
    });
    let retry_cancel = Callback::new(move |_: ()| {
        let mut r = cancelled;
        r.restart();
    });
    let retry_guests = Callback::new(move |_: ()| {
        let mut r = guests_done;
        r.restart();
    });
    let retry_move = Callback::new(move |_: ()| {
        let mut r = table_done;
        r.restart();
    });
    let reload_line = saved_line.clone();
    let rm_line = removed_line.clone();
    let ret_keep = ret_locked;
    let qty_keep = qty_uncertain_now;
    let done_keep = done_uncertain_now;
    let pay_keep = pay_uncertain_now;
    let rm_keep = rm_uncertain_now;
    let hold_keep = hold_uncertain_now;
    let rev_keep = rev_uncertain_now;
    let add_keep = add_uncertain_now;
    let cancel_keep = cancel_uncertain_now;
    let guests_keep = guests_uncertain_now;
    let move_keep = move_uncertain_now;
    let reload = Callback::new(move |_: ()| {
        if let Some(line) = reload_line.clone() {
            pending.write().retain(|(line_id, _)| line_id != &line);
        }
        if let Some(line) = rm_line.clone() {
            pending.write().retain(|(line_id, _)| line_id != &line);
        }
        if !qty_keep {
            qty_act.set(None);
        }
        if !done_keep {
            done_act.set(None);
        }
        if !pay_keep {
            pay_act.set(None);
        }
        if !rm_keep {
            rm_act.set(None);
        }
        if !hold_keep {
            hold_act.set(None);
        }
        if !rev_keep {
            rev_act.set(None);
        }
        if !add_keep {
            add_act.set(None);
            add_product.set(String::new());
            add_note.set(String::new());
            add_qty.set(1000);
            add_msg.set(None);
        }
        if !cancel_keep {
            cancel_act.set(None);
        }
        if !guests_keep {
            guests_act.set(None);
            guests_text.set(String::new());
        }
        if !move_keep {
            move_act.set(None);
            move_pick.set(None);
        }
        cancel_ask.set(false);
        rev_ask.set(None);
        rev_target.set(None);
        rev_reason.set(String::new());
        recovered.set(None);
        rm_ask.set(None);
        if !ret_keep {
            ret_act.set(None);
            ret_sel.set(Vec::new());
            ret_reason.set(String::new());
            ret_shift.set(None);
            ret_note.set(None);
        }
        let mut r = ticket;
        r.restart();
        let mut r = seats;
        r.restart();
    });
    use_effect(move || {
        let Some(held) = ret_act.read().clone() else {
            return;
        };
        let fresh = match (*ticket.read()).as_ref() {
            Some(Ok(Some(found))) => found.clone(),
            _ => return,
        };
        let landed = ret_reconciled(&fresh, &held);
        let settled = matches!((*ret.read()).as_ref(), Some(Ok(Some(()))))
            && ret_request_resolved(&fresh, &held);
        if landed {
            recovered.set(Some("Return requested."));
        }
        if landed || settled {
            ret_act.set(None);
            ret_sel.set(Vec::new());
            ret_reason.set(String::new());
            ret_shift.set(None);
            ret_note.set(None);
        }
    });
    use_effect(move || {
        let fresh = match (*ticket.read()).as_ref() {
            Some(Ok(Some(found))) => found.clone(),
            _ => return,
        };
        let held = qty_act.read().clone();
        if let Some(held) = held {
            if qty_landed(&fresh, &held) {
                pending.write().retain(|(line_id, _)| line_id != &held.0);
                qty_act.set(None);
                recovered.set(Some("Quantity saved."));
            }
        }
        let held = pay_act.read().clone();
        if let Some(held) = held {
            if pay_landed(&fresh, &held) {
                pay_act.set(None);
                recovered.set(Some("Payment recorded."));
            }
        }
        let version = done_act.read().clone();
        if let Some(version) = version {
            if done_landed(&fresh, version) {
                done_act.set(None);
                recovered.set(Some("Sale completed."));
            }
        }
        let held = rm_act.read().clone();
        if let Some(held) = held {
            if rm_landed(&fresh, &held) {
                pending.write().retain(|(line_id, _)| line_id != &held.0);
                rm_act.set(None);
                recovered.set(Some("Line removed."));
            }
        }
        let held = hold_act.read().clone();
        if let Some(held) = held {
            if hold_landed(&fresh, &held) {
                hold_act.set(None);
                recovered.set(Some(hold_done_text(held.0)));
            }
        }
        let held = rev_act.read().clone();
        if let Some(held) = held {
            if refund_review_landed(&fresh, &held) {
                rev_act.set(None);
                rev_ask.set(None);
                rev_target.set(None);
                rev_reason.set(String::new());
                recovered.set(Some(refund_review_done_text(held.0)));
            }
        }
        let held = add_act.read().clone();
        if let Some(held) = held {
            if add_landed(&fresh, &held) {
                add_act.set(None);
                add_product.set(String::new());
                add_note.set(String::new());
                add_qty.set(1000);
                add_msg.set(None);
                recovered.set(Some("Line added."));
            }
        }
        let held = cancel_act.read().clone();
        if let Some(held) = held {
            if cancel_landed(&fresh, held) {
                cancel_act.set(None);
                cancel_ask.set(false);
                recovered.set(Some(cancel_done_text()));
            }
        }
        let held = guests_act.read().clone();
        if let Some(held) = held {
            if guests_landed(&fresh, &held) {
                guests_act.set(None);
                guests_text.set(String::new());
                recovered.set(Some("Guests updated."));
            }
        }
        let held = move_act.read().clone();
        if let Some(held) = held {
            let rows = match (*seats.read()).as_ref() {
                Some(Ok(rows)) => rows.clone(),
                _ => Vec::new(),
            };
            if move_landed(&fresh, &rows, &held) {
                move_act.set(None);
                move_pick.set(None);
                recovered.set(Some("Table moved."));
            }
        }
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
                section { class: "pos-ready", aria_label: "Receipt timeline",
                    h3 { class: "pos-h3", "Receipt timeline" }
                    ol { class: "pos-timeline",
                        for (index, (title, sub)) in timeline(found).into_iter().enumerate() {
                            li { key: "{index}",
                                span { class: "pos-row-title", "{title}" }
                                span { class: "pos-row-sub", "{sub}" }
                            }
                        }
                        if ret_uncertain_now {
                            li {
                                span { class: "pos-row-title", "Return request sent" }
                                span { class: "pos-row-sub", "Waiting for the server answer — the return items stay locked." }
                            }
                        }
                    }
                    button {
                        class: "pos-btn pos-btn-ghost",
                        type: "button",
                        disabled: waiting,
                        onclick: move |_| refresh_ticket.call(()),
                        "Refresh status"
                    }
                }
                h3 { class: "pos-h3", "Sale lines" }
                if found.lines.is_empty() {
                    div { class: "pos-empty",
                        p { class: "pos-empty-title", "No lines yet" }
                        p { class: "pos-muted", "Items added to this sale will appear here." }
                    }
                }
                div { class: "pos-lines",
                    for (line, cur, changed, label, dec_id, inc_id, save_id, rm_id) in rows.clone() {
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
                                    disabled: !line_editable(found, &line) || busy || qty_locked || cur <= 1000,
                                    onclick: move |_| {
                                        rm_ask.set(None);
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
                                    disabled: !line_editable(found, &line) || busy || qty_locked || cur >= 999_999_999,
                                    onclick: move |_| {
                                        rm_ask.set(None);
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
                                    disabled: !line_editable(found, &line) || busy || qty_locked,
                                    onclick: move |_| {
                                        rm_ask.set(None);
                                        recovered.set(None);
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
                            if line_removable(found, &line.id) && !dirty {
                                button {
                                    class: "pos-btn pos-btn-ghost pos-save",
                                    type: "button",
                                    disabled: busy || rm_uncertain_now || checkout_locked,
                                    aria_label: "Remove {label} from this sale",
                                    onclick: move |_| {
                                        if rm_ask.read().as_ref() == Some(&rm_id) {
                                            rm_ask.set(None);
                                            recovered.set(None);
                                            rm_act.set(Some((rm_id.clone(), version)));
                                        } else {
                                            rm_ask.set(Some(rm_id.clone()));
                                        }
                                    },
                                    if rm_ask.read().as_ref() == Some(&line.id) { "Confirm remove" } else { "Remove line" }
                                }
                                if rm_ask.read().as_ref() == Some(&line.id) {
                                    span { class: "pos-row-sub", { if line.discount_minor > 0 { "This removes the line, its discount, and updates the total." } else { "This removes the line and updates the total." } } }
                                }
                            }
                        }
                    }
                }
                section { class: "pos-ready", aria_label: "Add item",
                    h3 { class: "pos-h3", "Add item" }
                    if !found.can_sell {
                        p { class: "pos-muted", "Your role cannot add items to this sale." }
                    }
                    div { class: "pos-field",
                        span { "Product" }
                        input {
                            class: "pos-input",
                            type: "text",
                            value: "{add_product_value}",
                            placeholder: "Product id",
                            aria_label: "Product id",
                            disabled: !found.can_sell || busy || add_uncertain_now,
                            oninput: move |evt| {
                                add_product.set(evt.value());
                                add_msg.set(None);
                            },
                        }
                    }
                    if !add_product_ok(&add_product_value) {
                        p { class: "pos-muted", "Enter the product id for the item to add." }
                    }
                    div { class: "pos-field",
                        span { "Quantity" }
                        div { class: "pos-stepper", role: "group", aria_label: "Quantity to add",
                            button {
                                class: "pos-step",
                                type: "button",
                                aria_label: "Decrease quantity to add",
                                disabled: !found.can_sell || busy || add_uncertain_now || add_qty_value <= 1000,
                                onclick: move |_| add_qty.set((add_qty_value - 1000).max(1000)),
                                "−"
                            }
                            span { class: "pos-qty", aria_live: "polite", "{qty_text(add_qty_value)}" }
                            button {
                                class: "pos-step",
                                type: "button",
                                aria_label: "Increase quantity to add",
                                disabled: !found.can_sell || busy || add_uncertain_now || add_qty_value >= 999_999_999,
                                onclick: move |_| add_qty.set((add_qty_value + 1000).min(999_999_999)),
                                "+"
                            }
                        }
                    }
                    div { class: "pos-field",
                        span { "Note" }
                        input {
                            class: "pos-input",
                            type: "text",
                            value: "{add_note_value}",
                            placeholder: "Note (optional)",
                            aria_label: "Line note",
                            disabled: !found.can_sell || busy || add_uncertain_now,
                            oninput: move |evt| add_note.set(evt.value()),
                        }
                    }
                    if !add_note_ok {
                        p { class: "pos-muted", "Keep the note to 500 characters or fewer." }
                    }
                    if dirty {
                        p { class: "pos-muted", "Save the quantity change first." }
                    }
                    if let Some(error) = &add_error {
                        {fail_block(error, retry_or_refresh(error, retry_add, refresh_ticket.clone()))}
                    }
                    if add_uncertain_now {
                        p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same line once — it will not add it twice. Refresh the status to check whether it landed; adding stays locked until the outcome is known." }
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            onclick: move |_| refresh_ticket.call(()),
                            "Refresh status"
                        }
                    }
                    if let Some(msg) = add_msg.read().clone() {
                        p { class: "pos-error", role: "alert", "{msg}" }
                    }
                    button {
                        class: "pos-btn pos-btn-ghost",
                        type: "button",
                        disabled: !can_add || busy,
                        onclick: move |_| {
                            recovered.set(None);
                            add_msg.set(None);
                            let product = add_product.read().trim().to_owned();
                            let note = add_note.read().clone();
                            add_act.set(Some((product, add_qty_value, 0, version, note, add_before.clone())));
                        },
                        "Add line"
                    }
                }
                section { class: "pos-ready", aria_label: "Table and guests",
                    h3 { class: "pos-h3", "Table & guests" }
                    if !found.can_sell {
                        p { class: "pos-muted", "Your role cannot change the table or guest count on this ticket." }
                    }
                    if cancel_pay_started {
                        p { class: "pos-muted", "Guest count is locked after payment starts." }
                    }
                    if dirty {
                        p { class: "pos-muted", "Save the quantity change first." }
                    }
                    div { class: "pos-field",
                        span { "Guests on this bill" }
                        input {
                            class: "pos-input",
                            type: "text",
                            value: "{guests_text_value}",
                            aria_label: "Guests on this bill",
                            disabled: !found.can_sell || busy || guests_uncertain_now || move_uncertain_now,
                            oninput: move |evt| {
                                guests_text.set(evt.value());
                                recovered.set(None);
                            },
                        }
                    }
                    if !guests_text_value.trim().is_empty() && guests_count.is_none() {
                        p { class: "pos-muted", "Choose between 1 and 100 guests." }
                    }
                    if let Some(error) = &guests_error {
                        {fail_block(error, retry_or_refresh(error, retry_guests, refresh_ticket.clone()))}
                    }
                    if guests_uncertain_now {
                        p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same guest count once — it will not apply it twice. Refresh the status to check whether it landed; the guest count stays locked until the outcome is known." }
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            onclick: move |_| refresh_ticket.call(()),
                            "Refresh status"
                        }
                    }
                    if can_guests && !guests_now && !guests_uncertain_now {
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            disabled: busy,
                            aria_label: "Save guest count",
                            onclick: move |_| {
                                let Some(count) = guests_from_text(&guests_text.read()) else {
                                    return;
                                };
                                recovered.set(None);
                                guests_act.set(Some((count, version)));
                            },
                            "Save guests"
                        }
                    }
                    if seats_known {
                        if let Some(seat) = &current_seat {
                            p { class: "pos-muted", "Current table {seat.name}" }
                        }
                        if move_options.is_empty() {
                            p { class: "pos-muted", "No free tables right now." }
                        } else {
                            div { class: "pos-rows",
                                for seat in move_options.clone() {
                                    button {
                                        key: "move-seat-{seat.id}",
                                        class: if move_pick_value.as_ref() == Some(&seat.id) { "pos-row pos-row-active" } else { "pos-row" },
                                        aria_pressed: if move_pick_value.as_ref() == Some(&seat.id) { "true" } else { "false" },
                                        disabled: !table_moveable(found) || busy || move_uncertain_now || guests_uncertain_now,
                                        onclick: move |_| {
                                            recovered.set(None);
                                            move_pick.set(Some(seat.id.clone()));
                                        },
                                        span {
                                            span { class: "pos-row-title", "{seat.name}" }
                                            span { class: "pos-row-sub", "{seat_sub(&seat)}" }
                                        }
                                    }
                                }
                            }
                        }
                        if let Some(error) = &move_error {
                            {fail_block(error, retry_or_refresh(error, retry_move, refresh_ticket.clone()))}
                        }
                        if move_uncertain_now {
                            p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same table move once — it will not move the sale twice. Refresh the status to check whether it landed; the table stays locked until the outcome is known." }
                            button {
                                class: "pos-btn pos-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh_ticket.call(()),
                                "Refresh status"
                            }
                        }
                        if can_move && !move_now && !move_uncertain_now {
                            button {
                                class: "pos-btn pos-btn-ghost",
                                type: "button",
                                disabled: busy,
                                aria_label: "Move this sale to the picked table",
                                onclick: move |_| {
                                    let Some(table) = move_pick.read().clone() else {
                                        return;
                                    };
                                    recovered.set(None);
                                    move_act.set(Some((table, version)));
                                },
                                "Move table"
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
                        p { class: "pos-muted", "Your role cannot save quantities, hold or resume, cancel, or complete sales on this ticket." }
                    }
                    if let Some(error) = &save_error {
                        {fail_block(error, retry_or_refresh(error, retry_save, refresh_ticket.clone()))}
                    }
                    if qty_uncertain_now {
                        p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same quantity change once — it will not apply it twice. Refresh the status to check whether it landed; quantity stays locked until the outcome is known." }
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            onclick: move |_| refresh_ticket.call(()),
                            "Refresh status"
                        }
                    }
                    if let Some(error) = &done_error {
                        {fail_block(error, retry_or_refresh(error, retry_done, refresh_ticket.clone()))}
                    }
                    if done_uncertain_now {
                        p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same completion once — it will not complete the sale twice. Refresh the status to check whether it landed; checkout stays locked until the outcome is known." }
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            onclick: move |_| refresh_ticket.call(()),
                            "Refresh status"
                        }
                    }
                    if let Some(error) = &pay_error {
                        {fail_block(error, retry_or_refresh(error, retry_pay, refresh_ticket.clone()))}
                    }
                    if pay_uncertain_now {
                        p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same payment once — it will not take the money twice. Refresh the status to check whether it landed; checkout stays locked until the outcome is known." }
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            onclick: move |_| refresh_ticket.call(()),
                            "Refresh status"
                        }
                    }
                    if let Some(error) = &rm_error {
                        {fail_block(error, retry_or_refresh(error, retry_rm, refresh_ticket.clone()))}
                    }
                    if rm_uncertain_now {
                        p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same line removal once — it will not remove it twice. Refresh the status to check whether it landed; removal stays locked until the outcome is known." }
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            onclick: move |_| refresh_ticket.call(()),
                            "Refresh status"
                        }
                    }
                    if let Some(error) = &ret_error {
                        {fail_block(error, retry_or_refresh(error, retry_ret, refresh_ticket.clone()))}
                    }
                    if let Some(error) = &hold_error {
                        {fail_block(error, retry_or_refresh(error, retry_hold, refresh_ticket.clone()))}
                    }
                    if hold_uncertain_now {
                        p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same hold or resume once — it will not apply it twice. Refresh the status to check whether it landed; checkout stays locked until the outcome is known." }
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            onclick: move |_| refresh_ticket.call(()),
                            "Refresh status"
                        }
                    }
                    if saved_line.is_some() || completed_now || paid_now || ret_confirmed_now || reviewed_now || removed_now || added_now || guests_now || move_now || held_now || resumed_now || cancel_now || recovered.read().is_some() {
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
                    if can_pay && !paid_now && !pay_uncertain_now && !done_uncertain_now {
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            disabled: busy,
                            onclick: move |_| { recovered.set(None); pay_act.set(Some((version, due, paid))); },
                            "Record cash payment {money(due, &found.sale.currency)}"
                        }
                    }
                    if can_hold && !held_now && !hold_uncertain_now {
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            disabled: busy,
                            aria_label: "Hold this sale",
                            onclick: move |_| { recovered.set(None); hold_act.set(Some((true, version))); },
                            "Hold sale"
                        }
                    }
                    if can_resume && !resumed_now && !hold_uncertain_now {
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            disabled: busy,
                            aria_label: "Resume this sale",
                            onclick: move |_| { recovered.set(None); hold_act.set(Some((false, version))); },
                            "Resume sale"
                        }
                    }
                    button {
                        class: "pos-btn",
                        type: "button",
                        disabled: busy || done_uncertain_now || !issues.is_empty(),
                        onclick: move |_| { recovered.set(None); done_act.set(Some(version)) },
                        if found.sale.state == "completed" { "Completed" } else { "Complete sale" }
                    }
                }
                section { class: "pos-ready", aria_label: "Cancel sale",
                    h3 { class: "pos-h3", "Cancel sale" }
                    p { class: "pos-muted", "Cancelling closes this bill without payment. Items still waiting in the kitchen are cancelled with it." }
                    if !found.can_sell {
                        p { class: "pos-muted", "Your role cannot cancel this sale." }
                    }
                    if cancel_pay_started {
                        p { class: "pos-muted", "This bill already has a payment, so it cannot be cancelled." }
                    }
                    if cancel_kitchen_active {
                        p { class: "pos-muted", "Items already being prepared must be cancelled in the kitchen first." }
                    }
                    if dirty {
                        p { class: "pos-muted", "Save the quantity change first." }
                    }
                    if let Some(error) = &cancel_error {
                        {fail_block(error, retry_or_refresh(error, retry_cancel, refresh_ticket.clone()))}
                    }
                    if cancel_uncertain_now {
                        p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same cancellation once — it will not cancel the sale twice. Refresh the status to check whether it landed; cancelling stays locked until the outcome is known." }
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            onclick: move |_| refresh_ticket.call(()),
                            "Refresh status"
                        }
                    }
                    if can_cancel && !cancel_now && !cancel_uncertain_now {
                        if cancel_ask.read().clone() {
                            p { class: "pos-muted", "Cancel this bill? This cannot be undone." }
                            button {
                                class: "pos-btn",
                                type: "button",
                                disabled: busy,
                                aria_label: "Confirm cancelling this sale",
                                onclick: move |_| { recovered.set(None); cancel_act.set(Some(version)); },
                                "Confirm cancel sale"
                            }
                            button {
                                class: "pos-btn pos-btn-ghost",
                                type: "button",
                                disabled: busy,
                                onclick: move |_| cancel_ask.set(false),
                                "Keep sale"
                            }
                        } else {
                            button {
                                class: "pos-btn pos-btn-ghost",
                                type: "button",
                                disabled: busy,
                                aria_label: "Cancel this sale",
                                onclick: move |_| cancel_ask.set(true),
                                "Cancel sale"
                            }
                        }
                    }
                }
                if completed_sale {
                    section { class: "pos-ready", aria_label: "Returns",
                        h3 { class: "pos-h3", "Returns" }
                        p { class: "pos-muted", "Choose the items coming back. A reviewer checks the request before any money is paid back." }
                        if !found.can_sell {
                            p { class: "pos-muted", "Your role cannot request returns on this sale." }
                        }
                        if !any_returnable {
                            p { class: "pos-muted", "Every item on this receipt has already come back." }
                        }
                        if ret_uncertain_now {
                            p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same return request once — it will not create a duplicate. Reload the ticket to check its status; the items stay locked until the outcome is known." }
                            button {
                                class: "pos-btn pos-btn-ghost",
                                type: "button",
                                onclick: move |_| reload.call(()),
                                "Reload ticket"
                            }
                        }
                        if returned_now {
                            p { class: "pos-muted", "This return request is waiting for review. Reload the ticket after the review to request another return." }
                        }
                        if let Some(text) = &pending_refund_text {
                            p { class: "pos-muted", role: "status", "A return is already being reviewed for this receipt: {text}. Refresh the status after the review before requesting another return." }
                            button {
                                class: "pos-btn pos-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh_ticket.call(()),
                                "Refresh status"
                            }
                        }
                        if !refunds_known {
                            p { class: "pos-muted", "Return status could not be checked from the server, so a new return request stays blocked until the ticket refresh confirms it." }
                        }
                        if let Some((toggle_id, ask_id, panel_version)) = review_panel.clone() {
                            p { class: "pos-muted", role: "status", "This return needs an independent review before any money is paid back. The person who requested it cannot approve or reject it." }
                            button {
                                class: "pos-btn pos-btn-ghost",
                                type: "button",
                                disabled: busy || rev_uncertain_now,
                                aria_label: "Review this return",
                                onclick: move |_| {
                                    if rev_ask.read().as_ref() == Some(&toggle_id) {
                                        rev_ask.set(None);
                                        rev_target.set(None);
                                    } else {
                                        rev_ask.set(Some(toggle_id.clone()));
                                        rev_target.set(Some((toggle_id.clone(), panel_version)));
                                        rev_reason.set(String::new());
                                    }
                                },
                                if rev_ask.read().as_ref() == Some(&ask_id) { "Close review" } else { "Review return" }
                            }
                            if rev_ask.read().as_ref() == Some(&ask_id) {
                                div { class: "pos-field",
                                    span { "Review reason" }
                                    input {
                                        class: "pos-input",
                                        type: "text",
                                        value: "{rev_reason_value}",
                                        placeholder: "Why approve or reject this return?",
                                        aria_label: "Return review reason",
                                        disabled: busy || rev_uncertain_now,
                                        oninput: move |evt| rev_reason.set(evt.value()),
                                    }
                                }
                                if !rev_reason_ok {
                                    p { class: "pos-muted", "Enter a reason between 3 and 1000 characters." }
                                }
                                button {
                                    class: "pos-btn",
                                    type: "button",
                                    disabled: !rev_reason_ok || busy || rev_uncertain_now,
                                    aria_label: "Approve this return",
                                    onclick: move |_| {
                                        recovered.set(None);
                                        if let Some((refund_id, refund_version)) = rev_target.read().clone() {
                                            let reason = rev_reason.read().trim().to_owned();
                                            rev_act.set(Some((true, refund_id, refund_version, reason)));
                                        }
                                    },
                                    "Approve refund"
                                }
                                button {
                                    class: "pos-btn pos-btn-ghost",
                                    type: "button",
                                    disabled: !rev_reason_ok || busy || rev_uncertain_now,
                                    aria_label: "Reject this return",
                                    onclick: move |_| {
                                        recovered.set(None);
                                        if let Some((refund_id, refund_version)) = rev_target.read().clone() {
                                            let reason = rev_reason.read().trim().to_owned();
                                            rev_act.set(Some((false, refund_id, refund_version, reason)));
                                        }
                                    },
                                    "Reject refund"
                                }
                            }
                        }
                        if review_refund.is_none() && review_requested && !found.can_approve && refunds_known {
                            p { class: "pos-muted", "Your role cannot approve or reject this return. A reviewer with approval permission checks it on this ticket." }
                        }
                        if let Some(error) = &rev_error {
                            {fail_block(error, retry_or_refresh(error, retry_rev, refresh_ticket.clone()))}
                        }
                        if rev_uncertain_now {
                            p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same review once — it will not approve or reject it twice. Refresh the status to check whether it landed; the review stays locked until the outcome is known." }
                            button {
                                class: "pos-btn pos-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh_ticket.call(()),
                                "Refresh status"
                            }
                        }
                        div { class: "pos-lines",
                            for (line, cur, restock, label, dec_id, inc_id, restock_id, ret_max) in ret_rows.clone() {
                                if ret_max > 0 || cur > 0 {
                                    div { class: "pos-line", key: "return-{line.id}",
                                        div { class: "pos-line-main",
                                            span { class: "pos-row-title", "{label}" }
                                            span { class: "pos-row-sub", "{qty_text(line.quantity_milli)} sold · {qty_text(ret_max)} can return" }
                                        }
                                        div { class: "pos-stepper", role: "group", aria_label: "Return quantity for {label}",
                                            button {
                                                class: "pos-step",
                                                type: "button",
                                                aria_label: "Return one fewer {label}",
                                                disabled: !ret_editable || busy || cur <= 0,
                                                onclick: move |_| {
                                                    let next = (cur - 1000).max(0);
                                                    let mut v = ret_sel.write();
                                                    match v.iter_mut().find(|(line_id, _, _)| line_id == &dec_id) {
                                                        Some((_, qty, _)) => *qty = next,
                                                        None => v.push((dec_id.clone(), next, false)),
                                                    }
                                                    ret_note.set(None);
                                                },
                                                "−"
                                            }
                                            span { class: "pos-qty", aria_live: "polite", "{qty_text(cur)}" }
                                            button {
                                                class: "pos-step",
                                                type: "button",
                                                aria_label: "Return one more {label}",
                                                disabled: !ret_editable || busy || cur >= ret_max,
                                                onclick: move |_| {
                                                    let next = (cur + 1000).min(ret_max);
                                                    let mut v = ret_sel.write();
                                                    match v.iter_mut().find(|(line_id, _, _)| line_id == &inc_id) {
                                                        Some((_, qty, _)) => *qty = next,
                                                        None => v.push((inc_id.clone(), next, false)),
                                                    }
                                                    ret_note.set(None);
                                                },
                                                "+"
                                            }
                                        }
                                        if cur > 0 {
                                            button {
                                                class: if restock { "pos-btn" } else { "pos-btn pos-btn-ghost" },
                                                type: "button",
                                                aria_pressed: if restock { "true" } else { "false" },
                                                disabled: !ret_editable || busy,
                                                onclick: move |_| {
                                                    let mut v = ret_sel.write();
                                                    match v.iter_mut().find(|(line_id, _, _)| line_id == &restock_id) {
                                                        Some((_, _, flag)) => *flag = !*flag,
                                                        None => v.push((restock_id.clone(), 0, true)),
                                                    }
                                                    ret_note.set(None);
                                                },
                                                if restock { "Restocking" } else { "Restock item" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        div { class: "pos-field",
                            span { "Reason" }
                            input {
                                class: "pos-input",
                                type: "text",
                                value: "{ret_reason_value}",
                                placeholder: "Why is this coming back?",
                                aria_label: "Return reason",
                                disabled: !ret_editable || busy,
                                oninput: move |evt| {
                                    ret_reason.set(evt.value());
                                    ret_note.set(None);
                                },
                            }
                        }
                        if !reason_ok {
                            p { class: "pos-muted", "Enter a reason between 3 and 1000 characters." }
                        }
                        if cash_payout {
                            h3 { class: "pos-h3", "Cash payout session" }
                            if open_shifts.is_empty() {
                                p { class: "pos-muted", "Open a cash session before requesting this return." }
                            } else {
                                p { class: "pos-muted", "Choose the open cash session that will pay this refund." }
                                div { class: "pos-rows",
                                    for shift in open_shifts.clone() {
                                        button {
                                            key: "payout-{shift.id}",
                                            class: if payout_shifted.as_ref() == Some(&shift.id) { "pos-row pos-row-active" } else { "pos-row" },
                                            aria_pressed: if payout_shifted.as_ref() == Some(&shift.id) { "true" } else { "false" },
                                            disabled: !ret_editable || busy,
                                            onclick: move |_| {
                                                ret_shift.set(Some(shift.id.clone()));
                                                ret_note.set(None);
                                            },
                                            span {
                                                span { class: "pos-row-title", "{shift_row(&shift).title}" }
                                                span { class: "pos-row-sub", "{shift_row(&shift).sub}" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        if let Some(note) = ret_note.read().clone() {
                            p { class: "pos-error", role: "alert", "{note}" }
                        }
                        if !ret_locked {
                            button {
                                class: "pos-btn pos-btn-ghost",
                                type: "button",
                                disabled: !can_return || busy,
                                onclick: move |_| {
                                    if return_blocked {
                                        ret_note.set(Some(
                                            "This receipt already has a return being reviewed, or its return status has not been confirmed. Refresh the status before requesting another return.".to_owned(),
                                        ));
                                        return;
                                    }
                                    let held_now = ret_act.read().clone();
                                    if let Some(held) = held_now {
                                        if ret_uncertain_now
                                            || same_ret_intent(
                                                &held,
                                                version,
                                                &ret_reason_text,
                                                &picked,
                                                &payout_shifted,
                                            )
                                        {
                                            ret_act.set(Some(held));
                                            return;
                                        }
                                    }
                                    let nonce = match erpx_client::new_intent_nonce() {
                                        Some(nonce) => nonce,
                                        None => {
                                            ret_note.set(Some(
                                                "Could not start the return reference. Try again.".to_owned(),
                                            ));
                                            return;
                                        }
                                    };
                                    ret_note.set(None);
                                    ret_act.set(Some((
                                        version,
                                        ret_reason_text.clone(),
                                        picked.clone(),
                                        payout_shifted.clone(),
                                        nonce,
                                    )));
                                },
                                "Request return"
                            }
                        }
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
    let mut lookup_text = use_signal(|| String::new());
    let mut lookup_act = use_signal(|| None::<String>);
    let second = port.clone();
    let lookup = use_resource(move || {
        let p = second.clone();
        async move {
            match lookup_act.read().clone() {
                Some(query) => {
                    let by_id = match p.get_sale(&query).await {
                        Ok(Some(sale)) => Some(sale.id),
                        Ok(None) => None,
                        Err(PosError::Invalid(_)) => None,
                        Err(error) => return Err(error),
                    };
                    if by_id.is_some() {
                        return Ok(by_id);
                    }
                    let page = p.search_sales(&query).await?;
                    Ok(lookup_sale_id(&page, &query))
                }
                None => Ok(None),
            }
        }
    });
    let third = port.clone();
    let shifts = use_resource(move || {
        let p = third.clone();
        async move { p.list_shifts().await }
    });
    let mut create_act =
        use_signal(|| None::<(String, i64, String, Option<String>, String, Option<String>)>);
    let fourth = port.clone();
    let created = use_resource(move || {
        let p = fourth.clone();
        async move {
            match create_act.read().clone() {
                Some((shift, guests, mode, currency, nonce, table)) => {
                    let id = match &table {
                        Some(seat) => {
                            p.create_sale_seated(&shift, seat, guests, currency.as_deref(), &nonce)
                                .await?
                        }
                        None => {
                            p.create_sale(&shift, guests, &mode, currency.as_deref(), &nonce)
                                .await?
                        }
                    };
                    Ok(Some(id))
                }
                None => Ok(None),
            }
        }
    });
    let fifth = port.clone();
    let seats = use_resource(move || {
        let p = fifth.clone();
        async move { p.list_tables().await }
    });
    let mut create_shift = use_signal(|| None::<String>);
    let mut create_guests = use_signal(|| "1".to_owned());
    let mut create_mode = use_signal(|| "retail".to_owned());
    let mut create_currency = use_signal(|| String::new());
    let mut create_table = use_signal(|| None::<String>);
    let mut create_msg = use_signal(|| None::<String>);
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (sale_rows(page), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let got_lookup = lookup.read();
    let lookup_error = match view((*got_lookup).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let lookup_found = match view((*got_lookup).as_ref()) {
        View::Ready(Some(id)) => Some(id.clone()),
        _ => None,
    };
    let lookup_missing =
        matches!(view((*got_lookup).as_ref()), View::Ready(None)) && lookup_act.read().is_some();
    let lookup_value = lookup_text.read().clone();
    let got_shifts = shifts.read();
    let shifts_page = match view((*got_shifts).as_ref()) {
        View::Ready(page) => Some(page.clone()),
        _ => None,
    };
    let shifts_error = match view((*got_shifts).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let shifts_waiting = (*got_shifts).is_none();
    let open = shifts_page.as_ref().map(open_shifts).unwrap_or_default();
    let create_shift_value = create_shift.read().clone();
    let create_guests_value = create_guests.read().clone();
    let create_mode_value = create_mode.read().clone();
    let create_currency_value = create_currency.read().clone();
    let create_guests_count = guests_from_text(&create_guests_value);
    let create_role_ok = shifts_page.as_ref().map(|page| page.can_sell).unwrap_or(false);
    let got_seats = seats.read();
    let seat_rows: Vec<SeatTable> = match view((*got_seats).as_ref()) {
        View::Ready(rows) => rows.clone(),
        _ => Vec::new(),
    };
    let create_table_value = create_table.read().clone();
    let chosen_register = create_shift_value.as_deref().and_then(|id| {
        open.iter()
            .find(|shift| shift.id == id)
            .map(|shift| shift.register_id.clone())
    });
    let seat_opts: Vec<SeatTable> = seat_options(&seat_rows, chosen_register.as_deref())
        .into_iter()
        .cloned()
        .collect();
    let can_create_plain = shifts_page
        .as_ref()
        .map(|page| {
            create_sale_ready(
                page,
                create_shift_value.as_deref().unwrap_or_default(),
                &create_guests_value,
                &create_mode_value,
                &create_currency_value,
            )
        })
        .unwrap_or(false);
    let can_create_seated = match (&shifts_page, &create_shift_value, &create_table_value) {
        (Some(page), Some(shift_id), Some(table_id)) => seat_ready(
            page,
            shift_id,
            &create_guests_value,
            &create_currency_value,
            &seat_rows,
            table_id,
        ),
        _ => false,
    };
    let can_create = can_create_plain || can_create_seated;
    let got_created = created.read();
    let created_id = match view((*got_created).as_ref()) {
        View::Ready(Some(id)) => Some(id.clone()),
        _ => None,
    };
    let created_now = created_id.is_some();
    let create_error = match view((*got_created).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let create_held = create_act.read().is_some();
    let create_uncertain_now =
        create_held && create_error.as_ref().is_some_and(uncertain);
    let create_busy = create_held && (*got_created).is_none();
    let create_locked = create_locked(create_held, create_error.as_ref(), created_now);
    let want = picked.read().clone().or(lookup_found).or(created_id);
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_lookup = Callback::new(move |_: ()| {
        let mut r = lookup;
        r.restart();
    });
    let retry_shifts = Callback::new(move |_: ()| {
        let mut r = shifts;
        r.restart();
    });
    let retry_created = Callback::new(move |_: ()| {
        let mut r = created;
        r.restart();
    });
    let reload_sales = Callback::new(move |_: ()| {
        if !create_uncertain_now {
            create_act.set(None);
            create_msg.set(None);
            create_table.set(None);
        }
        let mut r = list;
        r.restart();
        let mut r = shifts;
        r.restart();
    });
    use_effect(move || {
        let rows = match (*seats.read()).as_ref() {
            Some(Ok(rows)) => rows.clone(),
            _ => return,
        };
        let pick = create_table.read().clone();
        if let Some(table_id) = pick {
            if !rows
                .iter()
                .any(|table| table.id == table_id && table.occupied_sale.is_none())
            {
                create_table.set(None);
            }
        }
    });
    use_effect(move || {
        if matches!((*created.read()).as_ref(), Some(Ok(Some(_))))
            && create_act.read().is_some()
        {
            create_act.set(None);
            let mut r = list;
            r.restart();
        }
    });
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("Sales", &holding_slug)}
            section { class: "pos-card", aria_label: "New sale",
                h2 { class: "pos-h2", "New sale" }
                if shifts_waiting {
                    p { class: "pos-muted", "Loading…" }
                }
                if let Some(error) = &shifts_error {
                    {fail_block(error, retry_shifts)}
                }
                if let Some(page) = &shifts_page {
                    if !page.can_sell {
                        p { class: "pos-muted", "Your role cannot create sales in this workspace." }
                    }
                    if open.is_empty() {
                        p { class: "pos-muted", "Open a cash session before creating a sale." }
                    } else {
                        p { class: "pos-muted", "Choose the open cash session for this sale." }
                        div { class: "pos-rows",
                            for shift in open.clone() {
                                button {
                                    key: "create-shift-{shift.id}",
                                    class: if create_shift_value.as_ref() == Some(&shift.id) { "pos-row pos-row-active" } else { "pos-row" },
                                    aria_pressed: if create_shift_value.as_ref() == Some(&shift.id) { "true" } else { "false" },
                                    disabled: !page.can_sell || create_locked || create_busy,
                                    onclick: move |_| {
                                        create_shift.set(Some(shift.id.clone()));
                                        create_table.set(None);
                                        create_msg.set(None);
                                    },
                                    span {
                                        span { class: "pos-row-title", "{shift_row(&shift).title}" }
                                        span { class: "pos-row-sub", "{shift_row(&shift).sub}" }
                                    }
                                }
                            }
                        }
                    }
                }
                div { class: "pos-field",
                    span { "Guests" }
                    input {
                        class: "pos-input",
                        type: "text",
                        value: "{create_guests_value}",
                        aria_label: "Guests",
                        disabled: !create_role_ok || create_locked || create_busy,
                        oninput: move |evt| {
                            create_guests.set(evt.value());
                            create_msg.set(None);
                        },
                    }
                }
                if create_guests_count.is_none() {
                    p { class: "pos-muted", "Choose between 1 and 100 guests." }
                }
                div { class: "pos-field",
                    span { "Mode" }
                    div { class: "pos-stepper", role: "group", aria_label: "Sale mode",
                        button {
                            class: if create_mode_value == "retail" { "pos-btn" } else { "pos-btn pos-btn-ghost" },
                            type: "button",
                            aria_pressed: if create_mode_value == "retail" { "true" } else { "false" },
                            disabled: !create_role_ok || create_locked || create_busy,
                            onclick: move |_| {
                                create_mode.set("retail".to_owned());
                                create_msg.set(None);
                            },
                            "Retail"
                        }
                        button {
                            class: if create_mode_value == "dine_in" { "pos-btn" } else { "pos-btn pos-btn-ghost" },
                            type: "button",
                            aria_pressed: if create_mode_value == "dine_in" { "true" } else { "false" },
                            disabled: !create_role_ok || create_locked || create_busy,
                            onclick: move |_| {
                                create_mode.set("dine_in".to_owned());
                                create_msg.set(None);
                            },
                            "Dine in"
                        }
                        button {
                            class: if create_mode_value == "takeaway" { "pos-btn" } else { "pos-btn pos-btn-ghost" },
                            type: "button",
                            aria_pressed: if create_mode_value == "takeaway" { "true" } else { "false" },
                            disabled: !create_role_ok || create_locked || create_busy,
                            onclick: move |_| {
                                create_mode.set("takeaway".to_owned());
                                create_msg.set(None);
                            },
                            "Takeaway"
                        }
                    }
                }
                if !seat_opts.is_empty() {
                    div { class: "pos-field",
                        span { "Table" }
                        p { class: "pos-muted", "Start this sale at a free table. Seated sales are dine-in." }
                        div { class: "pos-rows",
                            button {
                                key: "create-nosseat",
                                class: if create_table_value.is_none() { "pos-row pos-row-active" } else { "pos-row" },
                                aria_pressed: if create_table_value.is_none() { "true" } else { "false" },
                                disabled: !create_role_ok || create_locked || create_busy,
                                onclick: move |_| {
                                    create_table.set(None);
                                    create_msg.set(None);
                                },
                                span {
                                    span { class: "pos-row-title", "No table" }
                                    span { class: "pos-row-sub", "Counter or takeaway" }
                                }
                            }
                            for seat in seat_opts.clone() {
                                button {
                                    key: "create-seat-{seat.id}",
                                    class: if create_table_value.as_ref() == Some(&seat.id) { "pos-row pos-row-active" } else { "pos-row" },
                                    aria_pressed: if create_table_value.as_ref() == Some(&seat.id) { "true" } else { "false" },
                                    disabled: !create_role_ok || create_locked || create_busy,
                                    onclick: move |_| {
                                        create_table.set(Some(seat.id.clone()));
                                        create_msg.set(None);
                                    },
                                    span {
                                        span { class: "pos-row-title", "{seat.name}" }
                                        span { class: "pos-row-sub", "{seat_sub(&seat)}" }
                                    }
                                }
                            }
                        }
                    }
                }
                div { class: "pos-field",
                    span { "Currency" }
                    input {
                        class: "pos-input",
                        type: "text",
                        value: "{create_currency_value}",
                        placeholder: "Optional, e.g. THB",
                        aria_label: "Currency",
                        disabled: !create_role_ok || create_locked || create_busy,
                        oninput: move |evt| {
                            create_currency.set(evt.value());
                            create_msg.set(None);
                        },
                    }
                }
                if !sale_currency_ok(&create_currency_value) {
                    p { class: "pos-muted", "Use a three-letter currency code, or leave it blank." }
                }
                if let Some(msg) = create_msg.read().clone() {
                    p { class: "pos-error", role: "alert", "{msg}" }
                }
                if let Some(error) = &create_error {
                    {fail_block(error, retry_created)}
                }
                if create_uncertain_now {
                    p { class: "pos-muted", "The connection broke before an answer arrived. Try again creates this sale once — it will not create it twice. Reload the sales to check; creating stays locked until the outcome is known." }
                    button {
                        class: "pos-btn pos-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_sales.call(()),
                        "Reload sales"
                    }
                }
                if created_now {
                    div { class: "pos-done", role: "status",
                        p { class: "pos-muted", "Sale created." }
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            onclick: move |_| reload_sales.call(()),
                            "Reload sales"
                        }
                    }
                }
                button {
                    class: "pos-btn",
                    type: "button",
                    disabled: !can_create || create_busy || create_locked,
                    onclick: move |_| {
                        let Some(shift_id) = create_shift.read().clone() else {
                            return;
                        };
                        let Some(guests) = guests_from_text(&create_guests.read()) else {
                            return;
                        };
                        let table = create_table.read().clone();
                        let mode = if table.is_some() {
                            "dine_in".to_owned()
                        } else {
                            create_mode.read().clone()
                        };
                        let currency_text = create_currency.read().trim().to_owned();
                        let currency = if currency_text.is_empty() {
                            None
                        } else {
                            Some(currency_text)
                        };
                        let held_act = create_act.read().clone();
                        if let Some(held) = held_act {
                            if create_uncertain_now
                                || (held.0 == shift_id
                                    && held.1 == guests
                                    && held.2 == mode
                                    && held.3 == currency
                                    && held.5 == table)
                            {
                                create_act.set(Some(held));
                                return;
                            }
                        }
                        let nonce = match erpx_client::new_intent_nonce() {
                            Some(nonce) => nonce,
                            None => {
                                create_msg.set(Some(
                                    "Could not start the sale reference. Try again.".to_owned(),
                                ));
                                return;
                            }
                        };
                        picked.set(None);
                        lookup_act.set(None);
                        create_msg.set(None);
                        create_act.set(Some((shift_id, guests, mode, currency, nonce, table)));
                    },
                    "Create sale"
                }
            }
            section { class: "pos-card", aria_label: "Sales",
                h2 { class: "pos-h2", "Sales" }
                div { class: "pos-lookup",
                    input {
                        class: "pos-input",
                        type: "text",
                        value: "{lookup_value}",
                        placeholder: "Receipt number",
                        aria_label: "Receipt number",
                        oninput: move |evt| lookup_text.set(evt.value()),
                        onkeydown: move |event| {
                            if event.key() == Key::Named(NamedKey::Enter) {
                                let query = lookup_text.read().trim().to_owned();
                                if lookup_ready(&query) {
                                    picked.set(None);
                                    lookup_act.set(Some(query));
                                }
                            }
                        },
                    }
                    button {
                        class: "pos-btn pos-btn-ghost",
                        type: "button",
                        disabled: !lookup_ready(&lookup_value),
                        onclick: move |_| {
                            let query = lookup_text.read().trim().to_owned();
                            if lookup_ready(&query) {
                                picked.set(None);
                                lookup_act.set(Some(query));
                            }
                        },
                        "Look up receipt"
                    }
                }
                if let Some(error) = &lookup_error {
                    {fail_block(error, retry_lookup)}
                }
                if lookup_missing {
                    p { class: "pos-muted", "No sale matched that receipt. Check the number and try again." }
                }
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
                            onclick: move |_| {
                                picked.set(Some(row.id.clone()));
                                lookup_act.set(None);
                            },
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
                div { key: "{id}",
                    CashTicketView { port: TicketPort(port.clone()), id: id.clone() }
                }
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
            div { key: "{id}",
                CashTicketView { port: TicketPort(port), id: id.clone() }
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
    let mut open_act = use_signal(|| None::<(String, i64)>);
    let second = port.clone();
    let opened = use_resource(move || {
        let p = second.clone();
        async move {
            match open_act.read().clone() {
                Some((register, opening)) => {
                    let id = p.open_shift(&register, opening).await?;
                    Ok(Some(id))
                }
                None => Ok(None),
            }
        }
    });
    let mut close_act = use_signal(|| None::<(ShiftAct, i64)>);
    let third = port.clone();
    let closed = use_resource(move || {
        let p = third.clone();
        async move {
            match close_act.read().clone() {
                Some(((id, version), counted)) => {
                    p.close_shift(&id, version, counted).await?;
                    Ok(Some(()))
                }
                None => Ok(None),
            }
        }
    });
    let mut review_act = use_signal(|| None::<(ShiftAct, String)>);
    let fourth = port.clone();
    let reviewed = use_resource(move || {
        let p = fourth.clone();
        async move {
            match review_act.read().clone() {
                Some(((id, version), reason)) => {
                    p.review_shift(&id, version, &reason).await?;
                    Ok(Some(()))
                }
                None => Ok(None),
            }
        }
    });
    let mut move_act = use_signal(|| None::<MoveAct>);
    let fifth = port.clone();
    let moved = use_resource(move || {
        let p = fifth.clone();
        async move {
            match move_act.read().clone() {
                Some((shift, version, amount, reason)) => {
                    let id = p.create_cash_movement(&shift, version, amount, &reason).await?;
                    Ok(Some(id))
                }
                None => Ok(None),
            }
        }
    });
    let mut approve_act = use_signal(|| None::<(String, i64, String)>);
    let sixth = port.clone();
    let approved = use_resource(move || {
        let p = sixth.clone();
        async move {
            match approve_act.read().clone() {
                Some((shift, version, movement)) => {
                    p.approve_cash_movement(&shift, version, &movement).await?;
                    Ok(Some(()))
                }
                None => Ok(None),
            }
        }
    });
    let mut counted_text = use_signal(String::new);
    let mut register_pick = use_signal(|| None::<String>);
    let mut opening_text = use_signal(|| "0".to_owned());
    let mut move_amount_text = use_signal(String::new);
    let mut move_reason_text = use_signal(String::new);
    let mut review_reason_text = use_signal(String::new);
    let mut recovered = use_signal(|| None::<String>);
    let got = list.read();
    let (rows, list_error, page_ready) = match view((*got).as_ref()) {
        View::Ready(page) => (shift_rows(page), None, Some(page.clone())),
        View::Fail(error) => (Vec::new(), Some(error.clone()), None),
        View::Wait => (Vec::new(), None, None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let got_opened = opened.read();
    let open_error = match view((*got_opened).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let open_done_id = match view((*got_opened).as_ref()) {
        View::Ready(Some(id)) => Some(id.clone()),
        _ => None,
    };
    let open_uncertain_now =
        open_act.read().is_some() && open_error.as_ref().is_some_and(uncertain);
    let got_closed = closed.read();
    let close_error = match view((*got_closed).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let close_done = matches!(view((*got_closed).as_ref()), View::Ready(Some(())));
    let close_uncertain_now =
        close_act.read().is_some() && close_error.as_ref().is_some_and(uncertain);
    let got_reviewed = reviewed.read();
    let review_error = match view((*got_reviewed).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let review_done = matches!(view((*got_reviewed).as_ref()), View::Ready(Some(())));
    let review_uncertain_now =
        review_act.read().is_some() && review_error.as_ref().is_some_and(uncertain);
    let got_moved = moved.read();
    let move_error = match view((*got_moved).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let move_done_id = match view((*got_moved).as_ref()) {
        View::Ready(Some(id)) => Some(id.clone()),
        _ => None,
    };
    let move_uncertain_now =
        move_act.read().is_some() && move_error.as_ref().is_some_and(uncertain);
    let got_approved = approved.read();
    let approve_error = match view((*got_approved).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let approve_done = matches!(view((*got_approved).as_ref()), View::Ready(Some(())));
    let approve_uncertain_now =
        approve_act.read().is_some() && approve_error.as_ref().is_some_and(uncertain);
    let busy_any = (open_act.read().is_some() && (*got_opened).is_none())
        || (close_act.read().is_some() && (*got_closed).is_none())
        || (review_act.read().is_some() && (*got_reviewed).is_none())
        || (move_act.read().is_some() && (*got_moved).is_none())
        || (approve_act.read().is_some() && (*got_approved).is_none());
    let active_registers: Vec<(String, String)> = page_ready
        .as_ref()
        .map(|page| {
            page.registers
                .iter()
                .filter(|register| register.active)
                .map(|register| (register.id.clone(), register.name.clone()))
                .collect()
        })
        .unwrap_or_default();
    let picked_register = register_pick.read().clone();
    let effective_register = active_registers
        .iter()
        .find(|(id, _)| picked_register.as_ref() == Some(id))
        .map(|(id, _)| id.clone())
        .or_else(|| active_registers.first().map(|(id, _)| id.clone()));
    let opening_value = opening_text.read().clone();
    let opening_minor = minor_from_text(&opening_value);
    let can_open_now = page_ready
        .as_ref()
        .map(shift_can_open)
        .unwrap_or(false)
        && effective_register.is_some()
        && cash_count_ok(opening_minor);
    let selected = page_ready.as_ref().and_then(|page| {
        want.as_ref()
            .and_then(|id| page.items.iter().find(|shift| shift.id == *id).cloned())
    });
    let selected_movements = page_ready.as_ref().and_then(|page| {
        selected
            .as_ref()
            .map(|shift| shift_movements(page, &shift.id))
    });
    let counted_value = counted_text.read().clone();
    let counted_minor = minor_from_text(&counted_value);
    let can_close_now = page_ready.as_ref().zip(selected.as_ref()).is_some_and(|(page, shift)| {
        shift_can_close(page, shift) && cash_count_ok(counted_minor)
    });
    let move_amount_value = move_amount_text.read().clone();
    let move_amount_minor = minor_from_text(&move_amount_value);
    let move_reason_value = move_reason_text.read().clone();
    let can_move_now = page_ready.as_ref().zip(selected.as_ref()).is_some_and(|(page, shift)| {
        shift_can_move(page, shift)
            && cash_amount_ok(move_amount_minor)
            && shift_reason_ok(&move_reason_value)
    });
    let review_reason_value = review_reason_text.read().clone();
    let can_review_now = page_ready.as_ref().zip(selected.as_ref()).is_some_and(|(page, shift)| {
        shift_can_review(page, shift) && shift_reason_ok(&review_reason_value)
    });
    let view_only = page_ready
        .as_ref()
        .map(|page| !page.can_sell && !page.can_approve)
        .unwrap_or(false);
    let recovered_text = recovered.read().clone();
    let done_text = if approve_done {
        shift_done_text("approve").to_owned()
    } else if move_done_id.is_some() {
        shift_done_text("move").to_owned()
    } else if review_done {
        shift_done_text("review").to_owned()
    } else if close_done {
        shift_done_text("close").to_owned()
    } else if open_done_id.is_some() {
        shift_done_text("open").to_owned()
    } else {
        recovered_text.clone().unwrap_or_default()
    };
    let show_done = approve_done
        || move_done_id.is_some()
        || review_done
        || close_done
        || open_done_id.is_some()
        || recovered_text.is_some();
    let movements_view: Vec<(CashMovement, bool, String)> = page_ready
        .as_ref()
        .zip(selected.as_ref())
        .zip(selected_movements.as_ref())
        .map(|((page, shift), movements)| {
            movements
                .iter()
                .map(|movement| {
                    (
                        movement.clone(),
                        movement_can_approve(page, shift, movement),
                        shift.id.clone(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let selected_id = selected.as_ref().map(|shift| shift.id.clone());
    let close_shift_id = selected_id.clone();
    let move_shift_id = selected_id.clone();
    let review_shift_id = selected_id.clone();
    let selected_version = selected.as_ref().map(|shift| shift.version).unwrap_or(0);
    let close_held_id = close_act.read().clone().map(|(held, _)| held.0);
    let review_held_id = review_act.read().clone().map(|(held, _)| held.0);
    let move_held_id = move_act.read().clone().map(|held| held.0);
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_open = Callback::new(move |_: ()| {
        let mut r = opened;
        r.restart();
    });
    let retry_close = Callback::new(move |_: ()| {
        let mut r = closed;
        r.restart();
    });
    let retry_review = Callback::new(move |_: ()| {
        let mut r = reviewed;
        r.restart();
    });
    let retry_move = Callback::new(move |_: ()| {
        let mut r = moved;
        r.restart();
    });
    let retry_approve = Callback::new(move |_: ()| {
        let mut r = approved;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        if !open_uncertain_now {
            open_act.set(None);
        }
        if !close_uncertain_now {
            close_act.set(None);
        }
        if !review_uncertain_now {
            review_act.set(None);
        }
        if !move_uncertain_now {
            move_act.set(None);
        }
        if !approve_uncertain_now {
            approve_act.set(None);
        }
        recovered.set(None);
        let mut r = list;
        r.restart();
    });
    use_effect(move || {
        let fresh = match (*list.read()).as_ref() {
            Some(Ok(page)) => page.clone(),
            _ => return,
        };
        let close_held = (*close_act.read()).clone();
        if let Some((held, _counted)) = close_held {
            if shift_act_landed(&fresh, &held) {
                close_act.set(None);
                counted_text.set(String::new());
                recovered.set(Some(shift_done_text("close").to_owned()));
            }
        }
        let review_held = (*review_act.read()).clone();
        if let Some(((id, version), _)) = review_held {
            if shift_act_landed(&fresh, &(id, version)) {
                review_act.set(None);
                review_reason_text.set(String::new());
                recovered.set(Some(shift_done_text("review").to_owned()));
            }
        }
        let approve_held = (*approve_act.read()).clone();
        if let Some((_, _, movement)) = approve_held {
            if movement_approved(&fresh, &movement) {
                approve_act.set(None);
                recovered.set(Some(shift_done_text("approve").to_owned()));
            }
        }
        let move_held = (*move_act.read()).clone();
        if let Some(held) = move_held {
            if movement_recorded(&fresh, &held) {
                move_act.set(None);
                move_amount_text.set(String::new());
                move_reason_text.set(String::new());
                recovered.set(Some(shift_done_text("move").to_owned()));
            }
        }
        let open_held = (*open_act.read()).clone();
        if let Some((register, opening)) = open_held {
            if open_recorded(&fresh, &register, opening) {
                open_act.set(None);
                recovered.set(Some(shift_done_text("open").to_owned()));
            }
        }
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
                if page_ready.is_some() {
                    button {
                        class: "pos-btn pos-btn-ghost",
                        type: "button",
                        disabled: waiting,
                        onclick: move |_| refresh.call(()),
                        "Refresh shifts"
                    }
                }
                if view_only {
                    p { class: "pos-muted", "Your role can view cash sessions but cannot change them." }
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
            if page_ready.is_some() {
                section { class: "pos-card", aria_label: "Open cash session",
                    h2 { class: "pos-h2", "Open cash session" }
                    if active_registers.is_empty() {
                        p { class: "pos-muted", "No active register is available. Ask an administrator to configure a register." }
                    } else {
                        div { class: "pos-rows", role: "group", aria_label: "Register",
                            for (register_id, register_name) in active_registers.clone() {
                                button {
                                    key: "register-{register_id}",
                                    class: if effective_register.as_ref() == Some(&register_id) { "pos-row pos-row-active" } else { "pos-row" },
                                    aria_pressed: if effective_register.as_ref() == Some(&register_id) { "true" } else { "false" },
                                    disabled: busy_any || open_uncertain_now,
                                    onclick: move |_| register_pick.set(Some(register_id.clone())),
                                    span {
                                        span { class: "pos-row-title", "{register_name}" }
                                    }
                                }
                            }
                        }
                        div { class: "pos-field",
                            span { "Opening float" }
                            input {
                                class: "pos-input",
                                type: "text",
                                value: "{opening_value}",
                                placeholder: "0.00",
                                aria_label: "Opening float",
                                disabled: busy_any || open_uncertain_now,
                                oninput: move |evt| opening_text.set(evt.value()),
                            }
                        }
                        if opening_minor.is_none() {
                            p { class: "pos-muted", "Enter an amount with at most two decimal places." }
                        }
                        button {
                            class: "pos-btn",
                            type: "button",
                            disabled: !can_open_now || busy_any || open_uncertain_now,
                            onclick: move |_| {
                                if let Some(register) = effective_register.clone() {
                                    if let Some(opening) = opening_minor {
                                        recovered.set(None);
                                        open_act.set(Some((register, opening)));
                                    }
                                }
                            },
                            "Open cash session"
                        }
                    }
                    if let Some(error) = &open_error {
                        {fail_block(error, retry_open)}
                    }
                    if open_uncertain_now {
                        p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same opening once — it will not open a second session. Refresh the shifts to check whether it landed; opening stays locked until the outcome is known." }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "pos-card", aria_label: "Shift record",
                    h2 { class: "pos-h2", "Shift {id}" }
                    if waiting && selected.is_none() {
                        p { class: "pos-muted", "Loading…" }
                    }
                    if !waiting && selected.is_none() {
                        {not_found("Shift not found")}
                    }
                    if let Some(shift) = &selected {
                        {shift_detail(shift)}
                    }
                    if let Some(shift) = &selected {
                        if shift_can_close(page_ready.as_ref().unwrap(), shift) {
                            div { class: "pos-field",
                                span { "Counted cash" }
                                input {
                                    class: "pos-input",
                                    type: "text",
                                    value: "{counted_value}",
                                    placeholder: "0.00",
                                    aria_label: "Counted cash",
                                    disabled: busy_any || close_uncertain_now,
                                    oninput: move |evt| counted_text.set(evt.value()),
                                }
                            }
                            if counted_minor.is_none() && !counted_value.trim().is_empty() {
                                p { class: "pos-muted", "Enter an amount with at most two decimal places." }
                            }
                            button {
                                class: "pos-btn",
                                type: "button",
                                disabled: !can_close_now || busy_any || close_uncertain_now,
                                aria_label: "Close cash session {id}",
                                onclick: move |_| {
                                    if let (Some(shift_id), Some(counted)) = (close_shift_id.clone(), counted_minor) {
                                        recovered.set(None);
                                        close_act.set(Some(((shift_id, selected_version), counted)));
                                    }
                                },
                                "Close cash session"
                            }
                        }
                        if shift_can_move(page_ready.as_ref().unwrap(), shift) {
                            h3 { class: "pos-h3", "Cash drawer movement" }
                            div { class: "pos-field",
                                span { "Amount (+in / −out)" }
                                input {
                                    class: "pos-input",
                                    type: "text",
                                    value: "{move_amount_value}",
                                    placeholder: "0.00",
                                    aria_label: "Cash movement amount",
                                    disabled: busy_any || move_uncertain_now,
                                    oninput: move |evt| move_amount_text.set(evt.value()),
                                }
                            }
                            div { class: "pos-field",
                                span { "Reason" }
                                input {
                                    class: "pos-input",
                                    type: "text",
                                    value: "{move_reason_value}",
                                    placeholder: "Why is cash moving?",
                                    aria_label: "Cash movement reason",
                                    disabled: busy_any || move_uncertain_now,
                                    oninput: move |evt| move_reason_text.set(evt.value()),
                                }
                            }
                            if !shift_reason_ok(&move_reason_value) {
                                p { class: "pos-muted", "Enter a reason between 3 and 1000 characters." }
                            }
                            button {
                                class: "pos-btn pos-btn-ghost",
                                type: "button",
                                disabled: !can_move_now || busy_any || move_uncertain_now,
                                aria_label: "Request cash movement approval for {id}",
                                onclick: move |_| {
                                    if let (Some(shift_id), Some(amount)) = (move_shift_id.clone(), move_amount_minor) {
                                        recovered.set(None);
                                        move_act.set(Some((shift_id, selected_version, amount, move_reason_value.trim().to_owned())));
                                    }
                                },
                                "Request approval"
                            }
                        }
                        if !movements_view.is_empty() {
                            h3 { class: "pos-h3", "Cash movements" }
                            div { class: "pos-lines",
                                for (movement, can_approve, row_shift_id) in movements_view.clone() {
                                    article { class: "pos-line", key: "{movement.id}",
                                        div { class: "pos-line-main",
                                            span { class: "pos-row-title", "{money(movement.amount_minor, \"\")}" }
                                            span { class: "pos-row-sub", "{movement.reason}" }
                                            if movement.approved {
                                                span { class: "pos-row-sub", "Approved" }
                                            }
                                        }
                                        if can_approve {
                                            button {
                                                class: "pos-btn pos-btn-ghost",
                                                type: "button",
                                                disabled: busy_any || approve_uncertain_now,
                                                aria_label: "Approve cash movement {money(movement.amount_minor, \"\")}",
                                                onclick: move |_| {
                                                    recovered.set(None);
                                                    approve_act.set(Some((row_shift_id.clone(), selected_version, movement.id.clone())));
                                                },
                                                "Approve"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        if shift_can_review(page_ready.as_ref().unwrap(), shift) {
                            h3 { class: "pos-h3", "Cash variance review" }
                            div { class: "pos-field",
                                span { "Review result" }
                                input {
                                    class: "pos-input",
                                    type: "text",
                                    value: "{review_reason_value}",
                                    placeholder: "What did the count show?",
                                    aria_label: "Review result",
                                    disabled: busy_any || review_uncertain_now,
                                    oninput: move |evt| review_reason_text.set(evt.value()),
                                }
                            }
                            if !shift_reason_ok(&review_reason_value) {
                                p { class: "pos-muted", "Enter a reason between 3 and 1000 characters." }
                            }
                            button {
                                class: "pos-btn",
                                type: "button",
                                disabled: !can_review_now || busy_any || review_uncertain_now,
                                aria_label: "Review cash variance for {id}",
                                onclick: move |_| {
                                    if let Some(shift_id) = review_shift_id.clone() {
                                        recovered.set(None);
                                        review_act.set(Some(((shift_id, selected_version), review_reason_value.trim().to_owned())));
                                    }
                                },
                                "Review and record variance"
                            }
                        }
                    }
                    if let Some(error) = &close_error {
                        if close_held_id.as_ref() == Some(id) || close_held_id.is_none() {
                            {fail_block(error, retry_close)}
                        }
                    }
                    if close_uncertain_now && close_held_id.as_ref() == Some(id) {
                        p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same closing once — it will not close the session twice. Refresh the shifts to check whether it landed; this session stays locked until the outcome is known." }
                    }
                    if let Some(error) = &review_error {
                        if review_held_id.as_ref() == Some(id) || review_held_id.is_none() {
                            {fail_block(error, retry_review)}
                        }
                    }
                    if review_uncertain_now && review_held_id.as_ref() == Some(id) {
                        p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same review once — it will not record the variance twice. Refresh the shifts to check whether it landed; this session stays locked until the outcome is known." }
                    }
                    if let Some(error) = &move_error {
                        if move_held_id.as_ref() == Some(id) || move_held_id.is_none() {
                            {fail_block(error, retry_move)}
                        }
                    }
                    if move_uncertain_now && move_held_id.as_ref() == Some(id) {
                        p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same cash request once — it will not request the movement twice. Refresh the shifts to check whether it landed; this session stays locked until the outcome is known." }
                    }
                    if let Some(error) = &approve_error {
                        {fail_block(error, retry_approve)}
                    }
                    if approve_uncertain_now {
                        p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same approval once — it will not approve the movement twice. Refresh the shifts to check whether it landed; approvals stay locked until the outcome is known." }
                    }
                    if show_done {
                        div { class: "pos-done", role: "status",
                            p { class: "pos-muted", "{done_text}" }
                            button {
                                class: "pos-btn pos-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh shifts"
                            }
                        }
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
        async move { p.get_shift(&want).await }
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

#[allow(non_snake_case)]
pub fn KitchenList(port: Arc<dyn PosPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_kitchen().await }
    });
    let mut adv_act = use_signal(|| None::<KitchenAct>);
    let second = port.clone();
    let adv = use_resource(move || {
        let p = second.clone();
        async move {
            match adv_act.read().clone() {
                Some((id, version, state)) => {
                    p.transition_kitchen(&id, version, &state).await?;
                    Ok(Some(state))
                }
                None => Ok(None),
            }
        }
    });
    let mut cancel_act = use_signal(|| None::<(String, i64, String)>);
    let third = port.clone();
    let cancel = use_resource(move || {
        let p = third.clone();
        async move {
            match cancel_act.read().clone() {
                Some((id, version, reason)) => {
                    p.cancel_kitchen(&id, version, &reason).await?;
                    Ok(Some(()))
                }
                None => Ok(None),
            }
        }
    });
    let mut station = use_signal(|| None::<String>);
    let mut cancel_ask = use_signal(|| None::<String>);
    let mut cancel_reason = use_signal(|| String::new());
    let mut recovered = use_signal(|| None::<String>);
    let got = list.read();
    let (page_ready, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (Some(page.clone()), None),
        View::Fail(error) => (None, Some(error.clone())),
        View::Wait => (None, None),
    };
    let waiting = (*got).is_none();
    let got_adv = adv.read();
    let adv_error = match view((*got_adv).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let adv_done = matches!(view((*got_adv).as_ref()), View::Ready(Some(_)));
    let got_cancel = cancel.read();
    let cancel_error = match view((*got_cancel).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let cancel_done = matches!(view((*got_cancel).as_ref()), View::Ready(Some(())));
    let adv_uncertain_now =
        adv_act.read().is_some() && adv_error.as_ref().is_some_and(uncertain);
    let cancel_uncertain_now =
        cancel_act.read().is_some() && cancel_error.as_ref().is_some_and(uncertain);
    let busy = (adv_act.read().is_some() && (*got_adv).is_none())
        || (cancel_act.read().is_some() && (*got_cancel).is_none());
    let adv_held_id = adv_act.read().clone().map(|held| held.0);
    let cancel_held_id = cancel_act.read().clone().map(|held| held.0);
    let picked_station = station.read().clone();
    let stations = page_ready
        .as_ref()
        .map(kitchen_stations)
        .unwrap_or_default();
    let view_only = page_ready
        .as_ref()
        .map(|page| !page.can_kitchen && !page.can_sell)
        .unwrap_or(false);
    let page_empty = page_ready
        .as_ref()
        .map(|page| page.items.is_empty())
        .unwrap_or(false);
    type KitchenRow = (
        KitchenItem,
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        i64,
        String,
        bool,
        bool,
        bool,
        bool,
    );
    let rows: Vec<KitchenRow> = page_ready
        .as_ref()
        .map(|page| {
            kitchen_items(page, picked_station.as_deref())
                .iter()
                .map(|item| {
                    let label = if item.product_name.trim().is_empty() {
                        item.id.clone()
                    } else {
                        item.product_name.clone()
                    };
                    let adv_locked = adv_uncertain_now
                        && adv_held_id.as_deref() == Some(item.id.as_str());
                    let cancel_locked = cancel_uncertain_now
                        && cancel_held_id.as_deref() == Some(item.id.as_str());
                    (
                        item.clone(),
                        label,
                        join_bits(&[&item.station, &item.sale_numbers, &item.business_date]),
                        option_summary(&item.modifiers_json),
                        kitchen_state_label(&item.state),
                        item.id.clone(),
                        item.id.clone(),
                        item.id.clone(),
                        item.version,
                        item.state.clone(),
                        kitchen_can_act(page, item),
                        kitchen_can_cancel(page, item),
                        adv_locked,
                        cancel_locked,
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let reason_value = cancel_reason.read().clone();
    let reason_ok = kitchen_reason_ok(&reason_value);
    let recovered_text = recovered.read().clone();
    let adv_target = adv_act
        .read()
        .clone()
        .map(|held| kitchen_action(&held.2).map(|(_, target)| target).unwrap_or(""))
        .unwrap_or("");
    let done_text = if cancel_done {
        kitchen_done_text("cancelled").to_owned()
    } else if adv_done {
        kitchen_done_text(adv_target).to_owned()
    } else {
        recovered_text.clone().unwrap_or_default()
    };
    let show_done = adv_done || cancel_done || recovered_text.is_some();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_adv = Callback::new(move |_: ()| {
        let mut r = adv;
        r.restart();
    });
    let retry_cancel = Callback::new(move |_: ()| {
        let mut r = cancel;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        if !adv_uncertain_now {
            adv_act.set(None);
        }
        if !cancel_uncertain_now {
            cancel_act.set(None);
        }
        recovered.set(None);
        let mut r = list;
        r.restart();
    });
    use_effect(move || {
        let fresh = match (*list.read()).as_ref() {
            Some(Ok(page)) => page.clone(),
            _ => return,
        };
        let held = (*adv_act.read()).clone();
        if let Some(held) = held {
            if kitchen_adv_landed(&fresh, &held) {
                let target = kitchen_action(&held.2)
                    .map(|(_, target)| target)
                    .unwrap_or("");
                adv_act.set(None);
                recovered.set(Some(kitchen_done_text(target).to_owned()));
            }
        }
        let held = (*cancel_act.read()).clone();
        if let Some(held) = held {
            if kitchen_cancel_landed(&fresh, &(held.0.clone(), held.1)) {
                cancel_act.set(None);
                cancel_ask.set(None);
                cancel_reason.set(String::new());
                recovered.set(Some(kitchen_done_text("cancelled").to_owned()));
            }
        }
    });
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("Kitchen", &holding_slug)}
            section { class: "pos-card", aria_label: "Kitchen queue",
                h2 { class: "pos-h2", "Kitchen queue" }
                if waiting {
                    p { class: "pos-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if page_ready.is_some() {
                    button {
                        class: "pos-btn pos-btn-ghost",
                        type: "button",
                        disabled: waiting,
                        onclick: move |_| refresh.call(()),
                        "Refresh queue"
                    }
                    div { class: "pos-rows", role: "group", aria_label: "Kitchen station",
                        button {
                            class: if picked_station.is_none() { "pos-row pos-row-active" } else { "pos-row" },
                            aria_pressed: if picked_station.is_none() { "true" } else { "false" },
                            onclick: move |_| station.set(None),
                            span {
                                span { class: "pos-row-title", "All stations" }
                            }
                        }
                        for station_name in stations.clone() {
                            button {
                                key: "{station_name}",
                                class: if picked_station.as_ref() == Some(&station_name) { "pos-row pos-row-active" } else { "pos-row" },
                                aria_pressed: if picked_station.as_ref() == Some(&station_name) { "true" } else { "false" },
                                onclick: move |_| station.set(Some(station_name.clone())),
                                span {
                                    span { class: "pos-row-title", "{station_name}" }
                                }
                            }
                        }
                    }
                }
                if view_only {
                    p { class: "pos-muted", "Your role can view the queue but cannot update kitchen items." }
                }
                if page_ready.is_some() && rows.is_empty() && page_empty {
                    div { class: "pos-empty",
                        p { class: "pos-empty-title", "No kitchen items pending" }
                        p { class: "pos-muted", "New kitchen work will appear here as soon as it arrives." }
                    }
                }
                if page_ready.is_some() && rows.is_empty() && !page_empty {
                    div { class: "pos-empty",
                        p { class: "pos-empty-title", "No items at this station" }
                        p { class: "pos-muted", "Choose another station, or show all stations." }
                    }
                }
                div { class: "pos-lines",
                    for (item, label, sub, summary, state_text, adv_id, ask_id, confirm_id, adv_version, adv_state, can_act, can_cancel, adv_locked, cancel_locked) in rows.clone() {
                        article { class: "pos-line", key: "{item.id}",
                            div { class: "pos-line-main",
                                span { class: "pos-row-title", "{label} × {qty_text(item.quantity_milli)}" }
                                span { class: "pos-row-sub", "{sub}" }
                                span { class: "pos-row-sub", "{state_text}" }
                                if !item.note.is_empty() {
                                    p { class: "pos-note", "{item.note}" }
                                }
                                if !summary.is_empty() {
                                    p { class: "pos-row-sub", "{summary}" }
                                }
                            }
                            if let Some((action_label, _target)) = kitchen_action(&item.state) {
                                if can_act {
                                    button {
                                        class: "pos-btn pos-btn-ghost",
                                        type: "button",
                                        disabled: busy || adv_locked || cancel_uncertain_now,
                                        aria_label: "{action_label} for {label}",
                                        onclick: move |_| {
                                            recovered.set(None);
                                            adv_act.set(Some((adv_id.clone(), adv_version, adv_state.clone())));
                                        },
                                        "{action_label}"
                                    }
                                }
                            }
                            if can_cancel {
                                button {
                                    class: "pos-btn pos-btn-ghost",
                                    type: "button",
                                    disabled: busy || cancel_locked || adv_uncertain_now,
                                    aria_label: "Cancel {label} and record waste",
                                    onclick: move |_| {
                                        if cancel_ask.read().as_ref() == Some(&ask_id) {
                                            cancel_ask.set(None);
                                        } else {
                                            cancel_ask.set(Some(ask_id.clone()));
                                            cancel_reason.set(String::new());
                                        }
                                    },
                                    if cancel_ask.read().as_ref() == Some(&item.id) { "Close cancellation" } else { "Cancel / record waste" }
                                }
                                if cancel_ask.read().as_ref() == Some(&item.id) {
                                    div { class: "pos-line-main",
                                        input {
                                            class: "pos-input",
                                            type: "text",
                                            value: "{reason_value}",
                                            placeholder: "Cancellation reason",
                                            aria_label: "Cancellation reason for {label}",
                                            disabled: busy || cancel_locked,
                                            oninput: move |evt| cancel_reason.set(evt.value()),
                                        }
                                        if !reason_ok {
                                            p { class: "pos-muted", "Enter a reason between 3 and 500 characters." }
                                        }
                                        button {
                                            class: "pos-btn pos-btn-ghost",
                                            type: "button",
                                            disabled: !reason_ok || busy || cancel_locked,
                                            onclick: move |_| {
                                                recovered.set(None);
                                                cancel_act.set(Some((confirm_id.clone(), adv_version, cancel_reason.read().trim().to_owned())));
                                            },
                                            "Confirm cancellation"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if let Some(error) = &adv_error {
                    {fail_block(error, retry_adv)}
                }
                if adv_uncertain_now {
                    p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same kitchen update once — it will not apply it twice. Refresh the queue to check whether it landed; this item stays locked until the outcome is known." }
                    button {
                        class: "pos-btn pos-btn-ghost",
                        type: "button",
                        onclick: move |_| refresh.call(()),
                        "Refresh queue"
                    }
                }
                if let Some(error) = &cancel_error {
                    {fail_block(error, retry_cancel)}
                }
                if cancel_uncertain_now {
                    p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same cancellation once — it will not cancel the item twice. Refresh the queue to check whether it landed; this item stays locked until the outcome is known." }
                    button {
                        class: "pos-btn pos-btn-ghost",
                        type: "button",
                        onclick: move |_| refresh.call(()),
                        "Refresh queue"
                    }
                }
                if show_done {
                    div { class: "pos-done", role: "status",
                        p { class: "pos-muted", "{done_text}" }
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            onclick: move |_| refresh.call(()),
                            "Refresh queue"
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn HistoryList(port: Arc<dyn PosPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_sales(None).await }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut lookup_text = use_signal(|| String::new());
    let mut lookup_act = use_signal(|| None::<String>);
    let second = port.clone();
    let lookup = use_resource(move || {
        let p = second.clone();
        async move {
            match lookup_act.read().clone() {
                Some(query) => {
                    let by_id = match p.get_sale(&query).await {
                        Ok(Some(sale)) if sale.state == "completed" => Some(sale.id),
                        Ok(_) => None,
                        Err(PosError::Invalid(_)) => None,
                        Err(error) => return Err(error),
                    };
                    if by_id.is_some() {
                        return Ok(by_id);
                    }
                    let page = p.search_sales(&query).await?;
                    Ok(history_sale_id(&page, &query))
                }
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (history_rows(page), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let got_lookup = lookup.read();
    let lookup_error = match view((*got_lookup).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let lookup_found = match view((*got_lookup).as_ref()) {
        View::Ready(Some(id)) => Some(id.clone()),
        _ => None,
    };
    let lookup_missing =
        matches!(view((*got_lookup).as_ref()), View::Ready(None)) && lookup_act.read().is_some();
    let lookup_value = lookup_text.read().clone();
    let want = picked.read().clone().or(lookup_found);
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_lookup = Callback::new(move |_: ()| {
        let mut r = lookup;
        r.restart();
    });
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("History", &holding_slug)}
            section { class: "pos-card", aria_label: "Sales history",
                h2 { class: "pos-h2", "Completed sales" }
                div { class: "pos-lookup",
                    input {
                        class: "pos-input",
                        type: "text",
                        value: "{lookup_value}",
                        placeholder: "Receipt number",
                        aria_label: "Receipt number",
                        oninput: move |evt| lookup_text.set(evt.value()),
                        onkeydown: move |event| {
                            if event.key() == Key::Named(NamedKey::Enter) {
                                let query = lookup_text.read().trim().to_owned();
                                if lookup_ready(&query) {
                                    picked.set(None);
                                    lookup_act.set(Some(query));
                                }
                            }
                        },
                    }
                    button {
                        class: "pos-btn pos-btn-ghost",
                        type: "button",
                        disabled: !lookup_ready(&lookup_value),
                        onclick: move |_| {
                            let query = lookup_text.read().trim().to_owned();
                            if lookup_ready(&query) {
                                picked.set(None);
                                lookup_act.set(Some(query));
                            }
                        },
                        "Look up receipt"
                    }
                }
                if let Some(error) = &lookup_error {
                    {fail_block(error, retry_lookup)}
                }
                if lookup_missing {
                    p { class: "pos-muted", "No completed sale matched that receipt. Check the number and try again." }
                }
                if waiting {
                    p { class: "pos-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "pos-empty",
                        p { class: "pos-empty-title", "No completed sales yet" }
                        p { class: "pos-muted", "Completed receipts will appear here as soon as they arrive." }
                    }
                }
                div { class: "pos-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "pos-row pos-row-active" } else { "pos-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| {
                                picked.set(Some(row.id.clone()));
                                lookup_act.set(None);
                            },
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
                div { key: "{id}",
                    CashTicketView { port: TicketPort(port.clone()), id: id.clone() }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn DayCloseList(port: Arc<dyn PosPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let closes = use_resource(move || {
        let p = first.clone();
        async move { p.list_day_closes().await }
    });
    let mut load_act = use_signal(|| None::<(String, String)>);
    let second = port.clone();
    let report = use_resource(move || {
        let p = second.clone();
        async move {
            match load_act.read().clone() {
                Some((branch, date)) => p.get_day_report(&branch, &date).await,
                None => Ok(None),
            }
        }
    });
    let mut prep_act = use_signal(|| None::<DayPrepAct>);
    let third = port.clone();
    let prep = use_resource(move || {
        let p = third.clone();
        async move {
            match prep_act.read().clone() {
                Some((branch, date)) => p.prepare_day(&branch, &date).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let mut conf_act = use_signal(|| None::<DayConfAct>);
    let fourth = port.clone();
    let conf = use_resource(move || {
        let p = fourth.clone();
        async move {
            match conf_act.read().clone() {
                Some((id, version)) => p.confirm_day(&id, version).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let mut branch_text = use_signal(String::new);
    let mut date_text = use_signal(String::new);
    let mut recovered = use_signal(|| None::<String>);
    let got_closes = closes.read();
    let (closes_ready, closes_error, closes_waiting) = match view((*got_closes).as_ref()) {
        View::Ready(page) => (Some(page.clone()), None, false),
        View::Fail(error) => (None, Some(error.clone()), false),
        View::Wait => (None, None, true),
    };
    let got_report = report.read();
    let (report_ready, report_error) = match view((*got_report).as_ref()) {
        View::Ready(found) => ((*found).clone(), None),
        View::Fail(error) => (None, Some(error.clone())),
        View::Wait => (None, None),
    };
    let report_waiting = load_act.read().is_some() && (*got_report).is_none();
    let got_prep = prep.read();
    let prep_error = match view((*got_prep).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let prep_done = matches!(view((*got_prep).as_ref()), View::Ready(Some(_)));
    let got_conf = conf.read();
    let conf_error = match view((*got_conf).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let conf_done = matches!(view((*got_conf).as_ref()), View::Ready(Some(())));
    let prep_uncertain_now =
        prep_act.read().is_some() && prep_error.as_ref().is_some_and(uncertain);
    let conf_uncertain_now =
        conf_act.read().is_some() && conf_error.as_ref().is_some_and(uncertain);
    let busy = (prep_act.read().is_some() && (*got_prep).is_none())
        || (conf_act.read().is_some() && (*got_conf).is_none());
    let branch_value = branch_text.read().clone();
    let date_value = date_text.read().clone();
    let load_ok = day_load_ready(&branch_value, &date_value);
    let branch_bad = !branch_value.trim().is_empty() && !day_branch_ok(&branch_value);
    let date_bad = !date_value.trim().is_empty() && !day_date_ok(&date_value);
    let picked_close = match (&report_ready, &closes_ready) {
        (Some(report), Some(page)) => {
            day_close_for(page, &report.branch_id, &report.business_date).cloned()
        }
        _ => None,
    };
    let closes_known = closes_ready.is_some();
    let has_report = report_ready.is_some();
    let can_prepare = report_ready.as_ref().is_some_and(|report| {
        closes_known && day_can_prepare(report, picked_close.as_ref())
    });
    let can_confirm = match (&report_ready, &picked_close) {
        (Some(report), Some(close)) => day_can_confirm(report, close),
        _ => false,
    };
    let close_none = has_report && closes_known && picked_close.is_none();
    let close_prepared = picked_close
        .as_ref()
        .is_some_and(|close| close.state == "prepared");
    let close_confirmed = picked_close
        .as_ref()
        .is_some_and(|close| close.state == "confirmed");
    let prep_hint = match &report_ready {
        Some(report) if !report.blockers.is_empty() => {
            "Resolve the report blockers, then prepare the day close."
        }
        Some(report) if !report.can_prepare => "Your role cannot prepare the day close.",
        _ => "Preparing captures this report. A finance reviewer other than the preparer then confirms it.",
    };
    let blocker_rows = report_ready
        .as_ref()
        .map(|report| {
            report
                .blockers
                .iter()
                .enumerate()
                .map(|(index, blocker)| (format!("{index}-{}", blocker.code), blocker.clone()))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let recent = closes_ready
        .as_ref()
        .map(day_recent_closes)
        .unwrap_or_default();
    let closes_empty = closes_ready
        .as_ref()
        .map(|page| page.items.is_empty())
        .unwrap_or(false);
    let show_recent = !has_report && closes_ready.is_some();
    let show_refresh = has_report && closes_known;
    let view_only = report_ready
        .as_ref()
        .map(|report| !report.can_prepare && !report.can_confirm)
        .unwrap_or(false);
    let recovered_text = recovered.read().clone();
    let done_text = if conf_done {
        day_done_text(false).to_owned()
    } else if prep_done {
        day_done_text(true).to_owned()
    } else {
        recovered_text.clone().unwrap_or_default()
    };
    let show_done = prep_done || conf_done || recovered_text.is_some();
    let confirm_id = picked_close
        .as_ref()
        .map(|close| close.id.clone())
        .unwrap_or_default();
    let confirm_version = picked_close
        .as_ref()
        .map(|close| close.version)
        .unwrap_or(0);
    let prep_branch = report_ready
        .as_ref()
        .map(|report| report.branch_id.clone())
        .unwrap_or_default();
    let prep_date = report_ready
        .as_ref()
        .map(|report| report.business_date.clone())
        .unwrap_or_default();
    let retry_closes = Callback::new(move |_: ()| {
        let mut r = closes;
        r.restart();
    });
    let retry_report = Callback::new(move |_: ()| {
        let mut r = report;
        r.restart();
    });
    let retry_prep = Callback::new(move |_: ()| {
        let mut r = prep;
        r.restart();
    });
    let retry_conf = Callback::new(move |_: ()| {
        let mut r = conf;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        if !prep_uncertain_now {
            prep_act.set(None);
        }
        if !conf_uncertain_now {
            conf_act.set(None);
        }
        recovered.set(None);
        let mut r = closes;
        r.restart();
        let mut r = report;
        r.restart();
    });
    use_effect(move || {
        let fresh = match (*closes.read()).as_ref() {
            Some(Ok(page)) => page.clone(),
            _ => return,
        };
        let held = (*prep_act.read()).clone();
        if let Some(held) = held {
            if day_prep_landed(&fresh, &held) {
                prep_act.set(None);
                recovered.set(Some(day_done_text(true).to_owned()));
            }
        }
        let held = (*conf_act.read()).clone();
        if let Some(held) = held {
            if day_conf_landed(&fresh, &held) {
                conf_act.set(None);
                recovered.set(Some(day_done_text(false).to_owned()));
            }
        }
    });
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("Day close", &holding_slug)}
            section { class: "pos-card", aria_label: "Day report",
                h2 { class: "pos-h2", "Day report" }
                div { class: "pos-lookup",
                    input {
                        class: "pos-input",
                        type: "text",
                        value: "{branch_value}",
                        placeholder: "Branch reference",
                        aria_label: "Branch reference",
                        disabled: busy || report_waiting,
                        oninput: move |evt| branch_text.set(evt.value()),
                    }
                    input {
                        class: "pos-input",
                        type: "text",
                        value: "{date_value}",
                        placeholder: "Business date (YYYY-MM-DD)",
                        aria_label: "Business date",
                        disabled: busy || report_waiting,
                        oninput: move |evt| date_text.set(evt.value()),
                    }
                    button {
                        class: "pos-btn pos-btn-ghost",
                        type: "button",
                        disabled: !load_ok || busy || report_waiting,
                        onclick: move |_| {
                            recovered.set(None);
                            prep_act.set(None);
                            conf_act.set(None);
                            load_act.set(Some((
                                branch_text.read().trim().to_owned(),
                                date_text.read().trim().to_owned(),
                            )));
                        },
                        "Load day report"
                    }
                }
                if branch_bad {
                    p { class: "pos-muted", "Enter a branch reference using letters, digits, -, _, . or :." }
                }
                if date_bad {
                    p { class: "pos-muted", "Enter the business date as YYYY-MM-DD." }
                }
                if report_waiting {
                    p { class: "pos-muted", "Loading…" }
                }
                if let Some(error) = &report_error {
                    {fail_block(error, retry_report)}
                }
                if load_act.read().is_some() && !report_waiting && report_error.is_none() && report_ready.is_none() {
                    div { class: "pos-empty",
                        p { class: "pos-empty-title", "No day report for this branch and date" }
                        p { class: "pos-muted", "Check the branch reference, or the branch is outside this workspace." }
                    }
                }
                if let Some(report) = &report_ready {
                    {day_report_detail(report)}
                    if !report.blockers.is_empty() {
                        h3 { class: "pos-h3", "Blockers" }
                        div { class: "pos-lines",
                            for (blocker_key, blocker) in blocker_rows.clone() {
                                article { class: "pos-line", key: "{blocker_key}",
                                    div { class: "pos-line-main",
                                        span { class: "pos-row-title", "{blocker.message}" }
                                        span { class: "pos-row-sub", "{blocker.code}" }
                                    }
                                }
                            }
                        }
                    }
                }
                if view_only {
                    p { class: "pos-muted", "Your role can view the day report but cannot prepare or confirm the day close." }
                }
            }
            section { class: "pos-card", aria_label: "Day close",
                h2 { class: "pos-h2", "Day close" }
                if closes_waiting {
                    p { class: "pos-muted", "Loading…" }
                }
                if let Some(error) = &closes_error {
                    {fail_block(error, retry_closes)}
                }
                if close_none {
                    div { class: "pos-empty",
                        p { class: "pos-empty-title", "No day close prepared yet" }
                        p { class: "pos-muted", "{prep_hint}" }
                    }
                    if can_prepare {
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            disabled: busy || prep_uncertain_now || conf_uncertain_now,
                            aria_label: "Prepare day close for {prep_date}",
                            onclick: move |_| {
                                recovered.set(None);
                                prep_act.set(Some((prep_branch.clone(), prep_date.clone())));
                            },
                            "Prepare day close"
                        }
                    }
                }
                if let Some(close) = &picked_close {
                    {day_close_detail(close)}
                    if close_prepared {
                        if can_confirm {
                            button {
                                class: "pos-btn pos-btn-ghost",
                                type: "button",
                                disabled: busy || conf_uncertain_now || prep_uncertain_now,
                                aria_label: "Confirm day close for {close.business_date}",
                                onclick: move |_| {
                                    recovered.set(None);
                                    conf_act.set(Some((confirm_id.clone(), confirm_version)));
                                },
                                "Confirm day close"
                            }
                        } else {
                            p { class: "pos-muted", "A finance reviewer other than the preparer must confirm this day close." }
                        }
                    }
                    if close_confirmed {
                        p { class: "pos-muted", "This day is closed and confirmed." }
                    }
                }
                if show_recent {
                    if closes_empty {
                        div { class: "pos-empty",
                            p { class: "pos-empty-title", "No day closes yet" }
                            p { class: "pos-muted", "Load a day report, then prepare the day close." }
                        }
                    }
                    div { class: "pos-lines",
                        for close in recent.clone() {
                            article { class: "pos-line", key: "{close.id}",
                                div { class: "pos-line-main",
                                    span { class: "pos-row-title", "{close.business_date} · {close.branch_id}" }
                                    span { class: "pos-row-sub", "{day_state_label(&close.state)} · by {close.prepared_by}" }
                                }
                            }
                        }
                    }
                }
                if let Some(error) = &prep_error {
                    {fail_block(error, retry_prep)}
                }
                if prep_uncertain_now {
                    p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same preparation once — it will not prepare the day twice. Refresh the day closes to check whether it landed; preparation stays locked until the outcome is known." }
                    button {
                        class: "pos-btn pos-btn-ghost",
                        type: "button",
                        onclick: move |_| refresh.call(()),
                        "Refresh day closes"
                    }
                }
                if let Some(error) = &conf_error {
                    {fail_block(error, retry_conf)}
                }
                if conf_uncertain_now {
                    p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same confirmation once — it will not confirm the day twice. Refresh the day closes to check whether it landed; confirmation stays locked until the outcome is known." }
                    button {
                        class: "pos-btn pos-btn-ghost",
                        type: "button",
                        onclick: move |_| refresh.call(()),
                        "Refresh day closes"
                    }
                }
                if show_done {
                    div { class: "pos-done", role: "status",
                        p { class: "pos-muted", "{done_text}" }
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            onclick: move |_| refresh.call(()),
                            "Refresh day"
                        }
                    }
                }
                if show_refresh {
                    button {
                        class: "pos-btn pos-btn-ghost",
                        type: "button",
                        disabled: busy,
                        onclick: move |_| refresh.call(()),
                        "Refresh day"
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn SettingsList(port: Arc<dyn PosPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let settings = use_resource(move || {
        let p = first.clone();
        async move { p.get_settings().await }
    });
    let mut reg_act = use_signal(|| None::<RegAct>);
    let second = port.clone();
    let reg_save = use_resource(move || {
        let p = second.clone();
        async move {
            match reg_act.read().clone() {
                Some((id, warehouse, name, mode, active, version)) => p
                    .save_register(id.as_deref(), &warehouse, &name, &mode, active, version)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let mut cat_act = use_signal(|| None::<CatAct>);
    let third = port.clone();
    let cat_save = use_resource(move || {
        let p = third.clone();
        async move {
            match cat_act.read().clone() {
                Some(edit) => p.save_catalog(&edit).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let mut table_act = use_signal(|| None::<TableAct>);
    let fourth = port.clone();
    let table_save = use_resource(move || {
        let p = fourth.clone();
        async move {
            match table_act.read().clone() {
                Some((register, name, seats)) => {
                    p.create_table(&register, &name, seats).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let fifth = port.clone();
    let ops = use_resource(move || {
        let p = fifth.clone();
        async move { p.get_ops().await }
    });
    let mut ops_act = use_signal(|| None::<OpsAct>);
    let sixth = port.clone();
    let ops_save = use_resource(move || {
        let p = sixth.clone();
        async move {
            match ops_act.read().clone() {
                Some((enabled, bps, version)) => {
                    p.save_ops(enabled, bps, version).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let mut sched_act = use_signal(|| None::<SchedAct>);
    let seventh = port.clone();
    let sched_save = use_resource(move || {
        let p = seventh.clone();
        async move {
            match sched_act.read().clone() {
                Some((text, version)) => p.save_schedules(&text, version).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let mut pol_act = use_signal(|| None::<PolAct>);
    let eighth = port.clone();
    let pol_save = use_resource(move || {
        let p = eighth.clone();
        async move {
            match pol_act.read().clone() {
                Some((policy, version)) => p.save_policy(&policy, version).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let mut ops_enabled = use_signal(|| false);
    let mut ops_discount = use_signal(String::new);
    let mut sched_text = use_signal(String::new);
    let mut pol_enabled = use_signal(|| false);
    let mut pol_rate = use_signal(String::new);
    let mut pol_guests = use_signal(String::new);
    let mut pol_base = use_signal(|| "net_items_excluding_tax".to_owned());
    let mut pol_rounding = use_signal(|| "half_up".to_owned());
    let mut pol_dine = use_signal(|| true);
    let mut pol_tax = use_signal(String::new);
    let mut pol_tax_inc = use_signal(|| false);
    let mut pol_revenue = use_signal(String::new);
    let mut pol_subs = use_signal(|| false);
    let mut pol_sub_price = use_signal(String::new);
    let mut pol_provenance = use_signal(String::new);
    let mut reg_pick = use_signal(|| None::<String>);
    let mut reg_warehouse = use_signal(String::new);
    let mut reg_name = use_signal(String::new);
    let mut reg_mode = use_signal(|| "retail".to_owned());
    let mut reg_active = use_signal(|| true);
    let mut cat_pick = use_signal(|| None::<String>);
    let mut cat_kind = use_signal(|| "stock".to_owned());
    let mut cat_station = use_signal(String::new);
    let mut cat_category = use_signal(String::new);
    let mut cat_barcode = use_signal(String::new);
    let mut cat_tax = use_signal(|| false);
    let mut cat_enabled = use_signal(|| true);
    let mut cat_recipe = use_signal(|| "[]".to_owned());
    let mut cat_modifiers = use_signal(|| "[]".to_owned());
    let mut cat_registers = use_signal(Vec::<String>::new);
    let mut table_pick = use_signal(|| None::<String>);
    let mut table_name = use_signal(String::new);
    let mut table_seats = use_signal(String::new);
    let mut recovered = use_signal(|| None::<String>);
    let got_settings = settings.read();
    let (page_ready, page_error, page_waiting) = match view((*got_settings).as_ref()) {
        View::Ready(page) => (Some(page.clone()), None, false),
        View::Fail(error) => (None, Some(error.clone()), false),
        View::Wait => (None, None, true),
    };
    let got_reg = reg_save.read();
    let reg_error = match view((*got_reg).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let reg_done = matches!(view((*got_reg).as_ref()), View::Ready(Some(_)));
    let got_cat = cat_save.read();
    let cat_error = match view((*got_cat).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let cat_done = matches!(view((*got_cat).as_ref()), View::Ready(Some(_)));
    let got_table = table_save.read();
    let table_error = match view((*got_table).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let table_done = matches!(view((*got_table).as_ref()), View::Ready(Some(_)));
    let got_ops = ops.read();
    let (ops_ready_page, ops_page_error, ops_page_waiting) = match view((*got_ops).as_ref()) {
        View::Ready(page) => (Some(page.clone()), None, false),
        View::Fail(error) => (None, Some(error.clone()), false),
        View::Wait => (None, None, true),
    };
    let got_ops_save = ops_save.read();
    let ops_error = match view((*got_ops_save).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let ops_done = matches!(view((*got_ops_save).as_ref()), View::Ready(Some(_)));
    let got_sched = sched_save.read();
    let sched_error = match view((*got_sched).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let sched_done = matches!(view((*got_sched).as_ref()), View::Ready(Some(_)));
    let got_pol = pol_save.read();
    let pol_error = match view((*got_pol).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let pol_done = matches!(view((*got_pol).as_ref()), View::Ready(Some(_)));
    let reg_uncertain_now =
        reg_act.read().is_some() && reg_error.as_ref().is_some_and(uncertain);
    let cat_uncertain_now =
        cat_act.read().is_some() && cat_error.as_ref().is_some_and(uncertain);
    let table_uncertain_now =
        table_act.read().is_some() && table_error.as_ref().is_some_and(uncertain);
    let ops_uncertain_now =
        ops_act.read().is_some() && ops_error.as_ref().is_some_and(uncertain);
    let sched_uncertain_now =
        sched_act.read().is_some() && sched_error.as_ref().is_some_and(uncertain);
    let pol_uncertain_now =
        pol_act.read().is_some() && pol_error.as_ref().is_some_and(uncertain);
    let busy = (reg_act.read().is_some() && (*got_reg).is_none())
        || (cat_act.read().is_some() && (*got_cat).is_none())
        || (table_act.read().is_some() && (*got_table).is_none())
        || (ops_act.read().is_some() && (*got_ops_save).is_none())
        || (sched_act.read().is_some() && (*got_sched).is_none())
        || (pol_act.read().is_some() && (*got_pol).is_none());
    let reg_warehouse_value = reg_warehouse.read().clone();
    let reg_name_value = reg_name.read().clone();
    let reg_mode_value = reg_mode.read().clone();
    let reg_active_value = *reg_active.read();
    let reg_pick_value = reg_pick.read().clone();
    let cat_kind_value = cat_kind.read().clone();
    let cat_station_value = cat_station.read().clone();
    let cat_category_value = cat_category.read().clone();
    let cat_barcode_value = cat_barcode.read().clone();
    let cat_tax_value = *cat_tax.read();
    let cat_enabled_value = *cat_enabled.read();
    let cat_recipe_value = cat_recipe.read().clone();
    let cat_modifiers_value = cat_modifiers.read().clone();
    let cat_registers_value = cat_registers.read().clone();
    let cat_pick_value = cat_pick.read().clone();
    let table_pick_value = table_pick.read().clone();
    let table_name_value = table_name.read().clone();
    let table_seats_value = table_seats.read().clone();
    let reg_ready_now = page_ready.as_ref().is_some_and(|page| {
        settings_register_ready(page, &reg_warehouse_value, &reg_name_value, &reg_mode_value)
    });
    let picked_register = match (&page_ready, &reg_pick_value) {
        (Some(page), Some(id)) => settings_register_pick(page, id).cloned(),
        _ => None,
    };
    let reg_version_now = picked_register.as_ref().map(|register| register.version).unwrap_or(0);
    let picked_item = match (&page_ready, &cat_pick_value) {
        (Some(page), Some(id)) => settings_item_pick(page, id).cloned(),
        _ => None,
    };
    let cat_version_now = picked_item.as_ref().map(|item| item.catalog_version).unwrap_or(0);
    let cat_ready_now = picked_item.is_some()
        && page_ready.as_ref().is_some_and(|page| {
            catalog_ready(
                page,
                &cat_kind_value,
                &cat_station_value,
                &cat_category_value,
                &cat_barcode_value,
                &cat_recipe_value,
                &cat_modifiers_value,
            )
        });
    let table_ready_now = page_ready.as_ref().is_some_and(|page| {
        table_ready(
            page,
            table_pick_value.as_deref().unwrap_or_default(),
            &table_name_value,
            &table_seats_value,
        )
    });
    let ops_enabled_value = *ops_enabled.read();
    let ops_discount_value = ops_discount.read().clone();
    let sched_text_value = sched_text.read().clone();
    let ops_ready_now =
        ops_ready_page.as_ref().is_some_and(|page| ops_ready(page, &ops_discount_value));
    let sched_ready_now = ops_ready_page
        .as_ref()
        .is_some_and(|page| schedules_ready(page, &sched_text_value));
    let pol_enabled_value = *pol_enabled.read();
    let pol_rate_value = pol_rate.read().clone();
    let pol_guests_value = pol_guests.read().clone();
    let pol_base_value = pol_base.read().clone();
    let pol_rounding_value = pol_rounding.read().clone();
    let pol_dine_value = *pol_dine.read();
    let pol_tax_value = pol_tax.read().clone();
    let pol_tax_inc_value = *pol_tax_inc.read();
    let pol_revenue_value = pol_revenue.read().clone();
    let pol_subs_value = *pol_subs.read();
    let pol_sub_price_value = pol_sub_price.read().clone();
    let pol_provenance_value = pol_provenance.read().clone();
    let pol_ready_now = ops_ready_page.as_ref().is_some_and(|page| {
        policy_ready(
            page,
            pol_enabled_value,
            &pol_rate_value,
            &pol_guests_value,
            &pol_tax_value,
            &pol_sub_price_value,
            &pol_revenue_value,
            &pol_provenance_value,
        )
    });
    let ops_version_now = ops_ready_page.as_ref().map(|page| page.version).unwrap_or(0);
    let can_configure = page_ready.as_ref().map(|page| page.can_configure).unwrap_or(false);
    let registers_empty = page_ready.as_ref().map(|page| page.registers.is_empty()).unwrap_or(false);
    let items_empty = page_ready.as_ref().map(|page| page.items.is_empty()).unwrap_or(false);
    let recovered_text = recovered.read().clone();
    let done_text = if reg_done {
        settings_done_text("register").to_owned()
    } else if cat_done {
        settings_done_text("catalog").to_owned()
    } else if table_done {
        settings_done_text("table").to_owned()
    } else if ops_done {
        settings_done_text("ops").to_owned()
    } else if sched_done {
        settings_done_text("schedules").to_owned()
    } else if pol_done {
        settings_done_text("policy").to_owned()
    } else {
        recovered_text.clone().unwrap_or_default()
    };
    let show_done =
        reg_done || cat_done || table_done || ops_done || sched_done || pol_done || recovered_text.is_some();
    let register_rows: Vec<(String, String, String, String, String, String, bool, i64)> =
        page_ready
            .as_ref()
            .map(|page| {
                page.registers
                    .iter()
                    .map(|register| {
                        (
                            register.id.clone(),
                            register.name.clone(),
                            format!(
                                "{} · {} · {}",
                                register.mode,
                                register.warehouse_name,
                                if register.active { "Active" } else { "Inactive" }
                            ),
                            register.warehouse_id.clone(),
                            register.name.clone(),
                            register.mode.clone(),
                            register.active,
                            register.version,
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
    let item_rows: Vec<(
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        bool,
        bool,
        String,
        String,
        Vec<String>,
    )> = page_ready
        .as_ref()
        .map(|page| {
            page.items
                .iter()
                .map(|item| {
                    (
                        item.id.clone(),
                        item.name.clone(),
                        format!(
                            "{} · {} · {} · menu version {}",
                            item.kind,
                            item.station,
                            if item.enabled { "Enabled" } else { "Disabled" },
                            item.catalog_version
                        ),
                        item.kind.clone(),
                        item.station.clone(),
                        item.category.clone(),
                        item.barcode.clone().unwrap_or_default(),
                        item.tax_inclusive,
                        item.enabled,
                        item.recipe_json.clone(),
                        item.modifiers_json.clone(),
                        item.register_ids.clone(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let register_checks: Vec<(String, String, bool)> = page_ready
        .as_ref()
        .map(|page| {
            page.registers
                .iter()
                .map(|register| {
                    (
                        register.id.clone(),
                        register.name.clone(),
                        cat_registers_value.contains(&register.id),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let retry_settings = Callback::new(move |_: ()| {
        let mut r = settings;
        r.restart();
    });
    let retry_reg = Callback::new(move |_: ()| {
        let mut r = reg_save;
        r.restart();
    });
    let retry_cat = Callback::new(move |_: ()| {
        let mut r = cat_save;
        r.restart();
    });
    let retry_table = Callback::new(move |_: ()| {
        let mut r = table_save;
        r.restart();
    });
    let retry_ops_page = Callback::new(move |_: ()| {
        let mut r = ops;
        r.restart();
    });
    let retry_ops = Callback::new(move |_: ()| {
        let mut r = ops_save;
        r.restart();
    });
    let retry_sched = Callback::new(move |_: ()| {
        let mut r = sched_save;
        r.restart();
    });
    let retry_pol = Callback::new(move |_: ()| {
        let mut r = pol_save;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        if !reg_uncertain_now {
            reg_act.set(None);
        }
        if !cat_uncertain_now {
            cat_act.set(None);
        }
        if !table_uncertain_now {
            table_act.set(None);
        }
        if !ops_uncertain_now {
            ops_act.set(None);
        }
        if !sched_uncertain_now {
            sched_act.set(None);
        }
        if !pol_uncertain_now {
            pol_act.set(None);
        }
        recovered.set(None);
        let mut r = settings;
        r.restart();
        let mut o = ops;
        o.restart();
    });
    use_effect(move || {
        let fresh = match (*settings.read()).as_ref() {
            Some(Ok(page)) => page.clone(),
            _ => return,
        };
        let held = (*reg_act.read()).clone();
        if let Some(held) = held {
            if register_landed(&fresh, &held) {
                reg_act.set(None);
                recovered.set(Some(settings_done_text("register").to_owned()));
            }
        }
        let held = (*cat_act.read()).clone();
        if let Some(held) = held {
            if catalog_landed(&fresh, &held) {
                cat_act.set(None);
                recovered.set(Some(settings_done_text("catalog").to_owned()));
            }
        }
    });
    use_effect(move || {
        let fresh = match (*ops.read()).as_ref() {
            Some(Ok(page)) => page.clone(),
            _ => return,
        };
        let held = (*ops_act.read()).clone();
        if let Some(held) = held {
            if ops_landed(&fresh, &held) {
                ops_act.set(None);
                recovered.set(Some(settings_done_text("ops").to_owned()));
            }
        }
        let held = (*sched_act.read()).clone();
        if let Some(held) = held {
            if schedules_landed(&fresh, &held) {
                sched_act.set(None);
                recovered.set(Some(settings_done_text("schedules").to_owned()));
            }
        }
        let held = (*pol_act.read()).clone();
        if let Some(held) = held {
            if policy_landed(&fresh, &held) {
                pol_act.set(None);
                recovered.set(Some(settings_done_text("policy").to_owned()));
            }
        }
    });
    let ops_current = ops_ready_page.as_ref().map(|page| {
        format!(
            "Currently {} · cashier discount limit {} bps · settings version {}",
            if page.enabled { "enabled" } else { "disabled" },
            page.cashier_discount_bps,
            page.version
        )
    });
    let reg_save_label = if reg_pick_value.is_some() {
        "Save sales point"
    } else {
        "Add sales point"
    };
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("POS settings", &holding_slug)}
            if show_done {
                div { class: "pos-done", role: "status",
                    p { class: "pos-muted", "{done_text}" }
                }
            }
            section { class: "pos-card", aria_label: "POS settings",
                h2 { class: "pos-h2", "POS settings" }
                if page_waiting {
                    p { class: "pos-muted", "Loading…" }
                }
                if let Some(error) = &page_error {
                    {fail_block(error, retry_settings)}
                }
                if let Some(page) = &page_ready {
                    p { class: "pos-muted", "{page.currency} · {page.timezone} · settings version {page.settings_version}" }
                    if !page.can_configure {
                        p { class: "pos-muted", "Your role can view these settings but cannot change them." }
                    }
                    button {
                        class: "pos-btn pos-btn-ghost",
                        type: "button",
                        disabled: busy,
                        onclick: move |_| refresh.call(()),
                        "Refresh settings"
                    }
                }
            }
            section { class: "pos-card", aria_label: "Sales points",
                h2 { class: "pos-h2", "Sales points" }
                if page_ready.is_some() && registers_empty {
                    div { class: "pos-empty",
                        p { class: "pos-empty-title", "No sales points yet" }
                        p { class: "pos-muted", "Add the first sales point below." }
                    }
                }
                div { class: "pos-lines",
                    for (row_id, row_title, row_sub, row_warehouse, row_name, row_mode, row_active, _row_version) in register_rows.clone() {
                        article { class: "pos-line", key: "register-{row_id}",
                            div { class: "pos-line-main",
                                span { class: "pos-row-title", "{row_title}" }
                                span { class: "pos-row-sub", "{row_sub}" }
                            }
                            button {
                                class: "pos-btn pos-btn-ghost",
                                type: "button",
                                disabled: busy,
                                aria_label: "Edit sales point {row_title}",
                                onclick: move |_| {
                                    recovered.set(None);
                                    reg_pick.set(Some(row_id.clone()));
                                    reg_warehouse.set(row_warehouse.clone());
                                    reg_name.set(row_name.clone());
                                    reg_mode.set(row_mode.clone());
                                    reg_active.set(row_active);
                                },
                                "Edit"
                            }
                        }
                    }
                }
                h3 { class: "pos-h3", "{reg_save_label}" }
                div { class: "pos-lookup",
                    input {
                        class: "pos-input",
                        type: "text",
                        value: "{reg_warehouse_value}",
                        placeholder: "Warehouse reference",
                        aria_label: "Warehouse reference",
                        disabled: busy,
                        oninput: move |evt| reg_warehouse.set(evt.value()),
                    }
                    input {
                        class: "pos-input",
                        type: "text",
                        value: "{reg_name_value}",
                        placeholder: "Sales point name",
                        aria_label: "Sales point name",
                        disabled: busy,
                        oninput: move |evt| reg_name.set(evt.value()),
                    }
                }
                div { class: "pos-lookup",
                    button {
                        class: "pos-btn pos-btn-ghost",
                        type: "button",
                        disabled: busy,
                        onclick: move |_| reg_mode.set("retail".to_owned()),
                        "Retail"
                    }
                    button {
                        class: "pos-btn pos-btn-ghost",
                        type: "button",
                        disabled: busy,
                        onclick: move |_| reg_mode.set("restaurant".to_owned()),
                        "Restaurant"
                    }
                    span { class: "pos-muted", "Mode: {reg_mode_value}" }
                }
                label { class: "pos-check",
                    input {
                        r#type: "checkbox",
                        checked: reg_active_value,
                        disabled: busy,
                        onclick: move |_| {
                            let now = *reg_active.read();
                            reg_active.set(!now);
                        },
                    }
                    span { class: "pos-muted", "Active" }
                }
                div { class: "pos-lookup",
                    button {
                        class: "pos-btn pos-btn-ghost",
                        type: "button",
                        disabled: busy || reg_uncertain_now,
                        onclick: move |_| {
                            recovered.set(None);
                            reg_pick.set(None);
                            reg_warehouse.set(String::new());
                            reg_name.set(String::new());
                            reg_mode.set("retail".to_owned());
                            reg_active.set(true);
                        },
                        "New sales point"
                    }
                    button {
                        class: "pos-btn",
                        type: "button",
                        disabled: !reg_ready_now || busy || reg_uncertain_now,
                        onclick: move |_| {
                            recovered.set(None);
                            reg_act.set(Some((
                                reg_pick.read().clone(),
                                reg_warehouse.read().clone(),
                                reg_name.read().trim().to_owned(),
                                reg_mode.read().clone(),
                                *reg_active.read(),
                                reg_version_now,
                            )));
                        },
                        "{reg_save_label}"
                    }
                }
                if !can_configure && page_ready.is_some() {
                    p { class: "pos-muted", "Your role cannot change sales points." }
                }
                if let Some(error) = &reg_error {
                    {fail_block(error, retry_reg)}
                }
                if reg_uncertain_now {
                    p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same sales point save once — it will not save the sales point twice. Refresh the settings to check whether it landed; saving stays locked until the outcome is known." }
                    button {
                        class: "pos-btn pos-btn-ghost",
                        type: "button",
                        onclick: move |_| refresh.call(()),
                        "Refresh settings"
                    }
                }
            }
            section { class: "pos-card", aria_label: "Menu catalogue",
                h2 { class: "pos-h2", "Menu catalogue" }
                if page_ready.is_some() && items_empty {
                    div { class: "pos-empty",
                        p { class: "pos-empty-title", "No menu items yet" }
                        p { class: "pos-muted", "Products come from the Company catalogue; pick one here to set its menu kind, station and registers." }
                    }
                }
                div { class: "pos-lines",
                    for (row_id, row_title, row_sub, row_kind, row_station, row_category, row_barcode, row_tax, row_enabled, row_recipe, row_modifiers, row_registers) in item_rows.clone() {
                        article { class: "pos-line", key: "item-{row_id}",
                            div { class: "pos-line-main",
                                span { class: "pos-row-title", "{row_title}" }
                                span { class: "pos-row-sub", "{row_sub}" }
                            }
                            button {
                                class: "pos-btn pos-btn-ghost",
                                type: "button",
                                disabled: busy,
                                aria_label: "Edit menu item {row_title}",
                                onclick: move |_| {
                                    recovered.set(None);
                                    cat_pick.set(Some(row_id.clone()));
                                    cat_kind.set(row_kind.clone());
                                    cat_station.set(row_station.clone());
                                    cat_category.set(row_category.clone());
                                    cat_barcode.set(row_barcode.clone());
                                    cat_tax.set(row_tax);
                                    cat_enabled.set(row_enabled);
                                    cat_recipe.set(row_recipe.clone());
                                    cat_modifiers.set(row_modifiers.clone());
                                    cat_registers.set(row_registers.clone());
                                },
                                "Edit"
                            }
                        }
                    }
                }
                if let Some(item) = &picked_item {
                    p { class: "pos-muted", "Editing {item.name} · menu version {item.catalog_version}" }
                } else {
                    p { class: "pos-muted", "Pick a menu item to edit its kind, station and registers." }
                }
                div { class: "pos-lookup",
                    input {
                        class: "pos-input",
                        type: "text",
                        value: "{cat_kind_value}",
                        placeholder: "Kind (stock, recipe or service)",
                        aria_label: "Menu kind",
                        disabled: busy,
                        oninput: move |evt| cat_kind.set(evt.value()),
                    }
                    input {
                        class: "pos-input",
                        type: "text",
                        value: "{cat_station_value}",
                        placeholder: "Station",
                        aria_label: "Station",
                        disabled: busy,
                        oninput: move |evt| cat_station.set(evt.value()),
                    }
                }
                div { class: "pos-lookup",
                    input {
                        class: "pos-input",
                        type: "text",
                        value: "{cat_category_value}",
                        placeholder: "Category",
                        aria_label: "Category",
                        disabled: busy,
                        oninput: move |evt| cat_category.set(evt.value()),
                    }
                    input {
                        class: "pos-input",
                        type: "text",
                        value: "{cat_barcode_value}",
                        placeholder: "Barcode",
                        aria_label: "Barcode",
                        disabled: busy,
                        oninput: move |evt| cat_barcode.set(evt.value()),
                    }
                }
                label { class: "pos-check",
                    input {
                        r#type: "checkbox",
                        checked: cat_tax_value,
                        disabled: busy,
                        onclick: move |_| {
                            let now = *cat_tax.read();
                            cat_tax.set(!now);
                        },
                    }
                    span { class: "pos-muted", "Tax included in price" }
                }
                label { class: "pos-check",
                    input {
                        r#type: "checkbox",
                        checked: cat_enabled_value,
                        disabled: busy,
                        onclick: move |_| {
                            let now = *cat_enabled.read();
                            cat_enabled.set(!now);
                        },
                    }
                    span { class: "pos-muted", "Enabled for sale" }
                }
                textarea {
                    class: "pos-input",
                    value: "{cat_recipe_value}",
                    placeholder: "Recipe ingredients as JSON",
                    aria_label: "Recipe ingredients as JSON",
                    disabled: busy,
                    oninput: move |evt| cat_recipe.set(evt.value()),
                }
                textarea {
                    class: "pos-input",
                    value: "{cat_modifiers_value}",
                    placeholder: "Modifiers as JSON",
                    aria_label: "Modifiers as JSON",
                    disabled: busy,
                    oninput: move |evt| cat_modifiers.set(evt.value()),
                }
                div { class: "pos-lines",
                    for (check_id, check_name, check_on) in register_checks.clone() {
                        label { class: "pos-line", key: "check-{check_id}",
                            input {
                                r#type: "checkbox",
                                checked: check_on,
                                disabled: busy,
                                aria_label: "Available at {check_name}",
                                onclick: move |_| {
                                    let mut now = cat_registers.read().clone();
                                    if now.contains(&check_id) {
                                        now.retain(|id| id != &check_id);
                                    } else {
                                        now.push(check_id.clone());
                                    }
                                    cat_registers.set(now);
                                },
                            }
                            span { class: "pos-row-title", "{check_name}" }
                        }
                    }
                }
                button {
                    class: "pos-btn",
                    type: "button",
                    disabled: !cat_ready_now || busy || cat_uncertain_now,
                    onclick: move |_| {
                        recovered.set(None);
                        cat_act.set(Some(CatalogEdit {
                            product_id: cat_pick.read().clone().unwrap_or_default(),
                            expected_version: cat_version_now,
                            kind: cat_kind.read().clone(),
                            station: cat_station.read().clone(),
                            category: cat_category.read().clone(),
                            barcode: cat_barcode.read().clone(),
                            tax_inclusive: *cat_tax.read(),
                            enabled: *cat_enabled.read(),
                            register_ids: Some(cat_registers.read().clone()),
                            recipe_json: cat_recipe.read().clone(),
                            modifiers_json: cat_modifiers.read().clone(),
                        }));
                    },
                    "Save menu item"
                }
                if !can_configure && page_ready.is_some() {
                    p { class: "pos-muted", "Your role cannot change the menu catalogue." }
                }
                if let Some(error) = &cat_error {
                    {fail_block(error, retry_cat)}
                }
                if cat_uncertain_now {
                    p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same menu item save once — it will not save the menu item twice. Refresh the settings to check whether it landed; saving stays locked until the outcome is known." }
                    button {
                        class: "pos-btn pos-btn-ghost",
                        type: "button",
                        onclick: move |_| refresh.call(()),
                        "Refresh settings"
                    }
                }
            }
            section { class: "pos-card", aria_label: "Tables",
                h2 { class: "pos-h2", "Tables" }
                if registers_empty {
                    p { class: "pos-muted", "Add a sales point first, then add its tables here." }
                } else {
                    div { class: "pos-rows", role: "group", aria_label: "Tables sales point",
                        for (row_id, row_title, _row_sub, _row_warehouse, _row_name, _row_mode, _row_active, _row_version) in register_rows.clone() {
                            button {
                                key: "table-register-{row_id}",
                                class: if table_pick_value.as_ref() == Some(&row_id) { "pos-row pos-row-active" } else { "pos-row" },
                                aria_pressed: if table_pick_value.as_ref() == Some(&row_id) { "true" } else { "false" },
                                disabled: busy,
                                aria_label: "Tables for {row_title}",
                                onclick: move |_| table_pick.set(Some(row_id.clone())),
                                span {
                                    span { class: "pos-row-title", "{row_title}" }
                                }
                            }
                        }
                    }
                }
                div { class: "pos-lookup",
                    input {
                        class: "pos-input",
                        type: "text",
                        value: "{table_name_value}",
                        placeholder: "Table name",
                        aria_label: "Table name",
                        disabled: busy,
                        oninput: move |evt| table_name.set(evt.value()),
                    }
                    input {
                        class: "pos-input",
                        type: "text",
                        value: "{table_seats_value}",
                        placeholder: "Seats",
                        aria_label: "Seats",
                        disabled: busy,
                        oninput: move |evt| table_seats.set(evt.value()),
                    }
                    button {
                        class: "pos-btn",
                        type: "button",
                        disabled: !table_ready_now || busy || table_uncertain_now,
                        onclick: move |_| {
                            recovered.set(None);
                            table_act.set(Some((
                                table_pick.read().clone().unwrap_or_default(),
                                table_name.read().trim().to_owned(),
                                seats_from_text(&table_seats.read()).unwrap_or(0),
                            )));
                        },
                        "Add table"
                    }
                }
                if !can_configure && page_ready.is_some() {
                    p { class: "pos-muted", "Your role cannot add tables." }
                }
                if let Some(error) = &table_error {
                    {fail_block(error, retry_table)}
                }
                if table_uncertain_now {
                    p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same table once — it will not add the table twice." }
                    button {
                        class: "pos-btn pos-btn-ghost",
                        type: "button",
                        onclick: move |_| refresh.call(()),
                        "Refresh settings"
                    }
                }
            }
            section { class: "pos-card", aria_label: "Operations settings",
                h2 { class: "pos-h2", "Operations settings" }
                if ops_page_waiting {
                    p { class: "pos-muted", "Loading…" }
                }
                if let Some(error) = &ops_page_error {
                    {fail_block(error, retry_ops_page)}
                }
                if let Some(current) = &ops_current {
                    p { class: "pos-muted", "{current}" }
                }
                label { class: "pos-check",
                    input {
                        r#type: "checkbox",
                        checked: ops_enabled_value,
                        disabled: busy || ops_ready_page.is_none(),
                        onclick: move |_| {
                            let now = *ops_enabled.read();
                            ops_enabled.set(!now);
                        },
                    }
                    span { class: "pos-muted", "POS enabled" }
                }
                div { class: "pos-lookup",
                    input {
                        class: "pos-input",
                        type: "text",
                        value: "{ops_discount_value}",
                        placeholder: "Cashier discount limit (bps)",
                        aria_label: "Cashier discount limit in basis points",
                        disabled: busy || ops_ready_page.is_none(),
                        oninput: move |evt| ops_discount.set(evt.value()),
                    }
                    button {
                        class: "pos-btn",
                        type: "button",
                        disabled: !ops_ready_now || busy || ops_uncertain_now,
                        onclick: move |_| {
                            recovered.set(None);
                            ops_act.set(Some((
                                *ops_enabled.read(),
                                bps_from_text(&ops_discount.read()).unwrap_or(0),
                                ops_version_now,
                            )));
                        },
                        "Save operations settings"
                    }
                }
                if let Some(page) = &ops_ready_page {
                    if !page.can_configure {
                        p { class: "pos-muted", "Your role cannot change operations settings." }
                    }
                }
                if let Some(error) = &ops_error {
                    {fail_block(error, retry_ops)}
                }
                if ops_uncertain_now {
                    p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same operations save once — it will not save it twice. Refresh the settings to check whether it landed; saving stays locked until the outcome is known." }
                    button {
                        class: "pos-btn pos-btn-ghost",
                        type: "button",
                        onclick: move |_| refresh.call(()),
                        "Refresh settings"
                    }
                }
            }
            section { class: "pos-card", aria_label: "Menu schedules",
                h2 { class: "pos-h2", "Menu schedules" }
                if let Some(page) = &ops_ready_page {
                    p { class: "pos-muted", "Current schedules: {page.schedules_json}" }
                }
                textarea {
                    class: "pos-input",
                    value: "{sched_text_value}",
                    placeholder: "Schedule profiles as JSON",
                    aria_label: "Schedule profiles as JSON",
                    disabled: busy || ops_ready_page.is_none(),
                    oninput: move |evt| sched_text.set(evt.value()),
                }
                button {
                    class: "pos-btn",
                    type: "button",
                    disabled: !sched_ready_now || busy || sched_uncertain_now,
                    onclick: move |_| {
                        recovered.set(None);
                        sched_act.set(Some((sched_text.read().trim().to_owned(), ops_version_now)));
                    },
                    "Save menu schedules"
                }
                if let Some(page) = &ops_ready_page {
                    if !page.can_configure {
                        p { class: "pos-muted", "Your role cannot change menu schedules." }
                    }
                }
                if let Some(error) = &sched_error {
                    {fail_block(error, retry_sched)}
                }
                if sched_uncertain_now {
                    p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same schedules save once — it will not save it twice. Refresh the settings to check whether it landed; saving stays locked until the outcome is known." }
                    button {
                        class: "pos-btn pos-btn-ghost",
                        type: "button",
                        onclick: move |_| refresh.call(()),
                        "Refresh settings"
                    }
                }
            }
            section { class: "pos-card", aria_label: "Service policy",
                h2 { class: "pos-h2", "Service policy" }
                if let Some(page) = &ops_ready_page {
                    p { class: "pos-muted", "Current policy: {page.policy_json}" }
                }
                label { class: "pos-check",
                    input {
                        r#type: "checkbox",
                        checked: pol_enabled_value,
                        disabled: busy || ops_ready_page.is_none(),
                        onclick: move |_| {
                            let now = *pol_enabled.read();
                            pol_enabled.set(!now);
                        },
                    }
                    span { class: "pos-muted", "Service charge enabled" }
                }
                div { class: "pos-lookup",
                    input {
                        class: "pos-input",
                        type: "text",
                        value: "{pol_rate_value}",
                        placeholder: "Rate (bps)",
                        aria_label: "Service charge rate in basis points",
                        disabled: busy || ops_ready_page.is_none(),
                        oninput: move |evt| pol_rate.set(evt.value()),
                    }
                    input {
                        class: "pos-input",
                        type: "text",
                        value: "{pol_guests_value}",
                        placeholder: "Minimum guests",
                        aria_label: "Minimum guests",
                        disabled: busy || ops_ready_page.is_none(),
                        oninput: move |evt| pol_guests.set(evt.value()),
                    }
                }
                div { class: "pos-lookup",
                    button {
                        class: "pos-btn pos-btn-ghost",
                        type: "button",
                        disabled: busy || ops_ready_page.is_none(),
                        onclick: move |_| pol_base.set("net_items_excluding_tax".to_owned()),
                        "Excluding tax"
                    }
                    button {
                        class: "pos-btn pos-btn-ghost",
                        type: "button",
                        disabled: busy || ops_ready_page.is_none(),
                        onclick: move |_| pol_base.set("net_items_including_tax".to_owned()),
                        "Including tax"
                    }
                    span { class: "pos-muted", "Base: {pol_base_value}" }
                }
                div { class: "pos-lookup",
                    button {
                        class: "pos-btn pos-btn-ghost",
                        type: "button",
                        disabled: busy || ops_ready_page.is_none(),
                        onclick: move |_| pol_rounding.set("half_up".to_owned()),
                        "Round half up"
                    }
                    button {
                        class: "pos-btn pos-btn-ghost",
                        type: "button",
                        disabled: busy || ops_ready_page.is_none(),
                        onclick: move |_| pol_rounding.set("down".to_owned()),
                        "Round down"
                    }
                    span { class: "pos-muted", "Rounding: {pol_rounding_value}" }
                }
                label { class: "pos-check",
                    input {
                        r#type: "checkbox",
                        checked: pol_dine_value,
                        disabled: busy || ops_ready_page.is_none(),
                        onclick: move |_| {
                            let now = *pol_dine.read();
                            pol_dine.set(!now);
                        },
                    }
                    span { class: "pos-muted", "Dine-in only" }
                }
                div { class: "pos-lookup",
                    input {
                        class: "pos-input",
                        type: "text",
                        value: "{pol_tax_value}",
                        placeholder: "Tax (bps)",
                        aria_label: "Service charge tax in basis points",
                        disabled: busy || ops_ready_page.is_none(),
                        oninput: move |evt| pol_tax.set(evt.value()),
                    }
                    input {
                        class: "pos-input",
                        type: "text",
                        value: "{pol_revenue_value}",
                        placeholder: "Revenue account reference",
                        aria_label: "Revenue account reference",
                        disabled: busy || ops_ready_page.is_none(),
                        oninput: move |evt| pol_revenue.set(evt.value()),
                    }
                }
                label { class: "pos-check",
                    input {
                        r#type: "checkbox",
                        checked: pol_tax_inc_value,
                        disabled: busy || ops_ready_page.is_none(),
                        onclick: move |_| {
                            let now = *pol_tax_inc.read();
                            pol_tax_inc.set(!now);
                        },
                    }
                    span { class: "pos-muted", "Tax included" }
                }
                label { class: "pos-check",
                    input {
                        r#type: "checkbox",
                        checked: pol_subs_value,
                        disabled: busy || ops_ready_page.is_none(),
                        onclick: move |_| {
                            let now = *pol_subs.read();
                            pol_subs.set(!now);
                        },
                    }
                    span { class: "pos-muted", "Substitutions enabled" }
                }
                div { class: "pos-lookup",
                    input {
                        class: "pos-input",
                        type: "text",
                        value: "{pol_sub_price_value}",
                        placeholder: "Substitution price",
                        aria_label: "Substitution price",
                        disabled: busy || ops_ready_page.is_none(),
                        oninput: move |evt| pol_sub_price.set(evt.value()),
                    }
                    input {
                        class: "pos-input",
                        type: "text",
                        value: "{pol_provenance_value}",
                        placeholder: "Policy source note",
                        aria_label: "Policy source note",
                        disabled: busy || ops_ready_page.is_none(),
                        oninput: move |evt| pol_provenance.set(evt.value()),
                    }
                }
                button {
                    class: "pos-btn",
                    type: "button",
                    disabled: !pol_ready_now || busy || pol_uncertain_now,
                    onclick: move |_| {
                        recovered.set(None);
                        let revenue = pol_revenue.read().trim().to_owned();
                        pol_act.set(Some((
                            ServicePolicy {
                                enabled: *pol_enabled.read(),
                                rate_bps: bps_from_text(&pol_rate.read()).unwrap_or(0),
                                minimum_guests: guests_from_text(&pol_guests.read()).unwrap_or(0),
                                base: pol_base.read().clone(),
                                rounding: pol_rounding.read().clone(),
                                dine_in_only: *pol_dine.read(),
                                tax_bps: bps_from_text(&pol_tax.read()).unwrap_or(0),
                                tax_inclusive: *pol_tax_inc.read(),
                                revenue_account_id: if revenue.is_empty() { None } else { Some(revenue) },
                                substitutions_enabled: *pol_subs.read(),
                                substitution_price_minor: minor_from_text(&pol_sub_price.read()).unwrap_or(0),
                                provenance: pol_provenance.read().trim().to_owned(),
                            },
                            ops_version_now,
                        )));
                    },
                    "Save service policy"
                }
                if let Some(page) = &ops_ready_page {
                    if !page.can_accounting {
                        p { class: "pos-muted", "Your role cannot change the service policy." }
                    }
                }
                if let Some(error) = &pol_error {
                    {fail_block(error, retry_pol)}
                }
                if pol_uncertain_now {
                    p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same service policy save once — it will not save it twice. Refresh the settings to check whether it landed; saving stays locked until the outcome is known." }
                    button {
                        class: "pos-btn pos-btn-ghost",
                        type: "button",
                        onclick: move |_| refresh.call(()),
                        "Refresh settings"
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sale(total_minor: i64) -> Sale {
        Sale {
            id: "sale-1".to_owned(),
            number: "N-1".to_owned(),
            state: "open".to_owned(),
            total_minor,
            currency: "THB".to_owned(),
            business_date: "2026-12-16".to_owned(),
        }
    }

    fn pay(amount_minor: i64, refunded_minor: i64) -> Pay {
        Pay {
            state: "succeeded".to_owned(),
            method: "cash".to_owned(),
            amount_minor,
            refunded_minor,
        }
    }

    fn ticket(
        total_minor: i64,
        payments: Vec<Pay>,
        refunds: Vec<Refund>,
        refunds_known: bool,
    ) -> Ticket {
        Ticket {
            sale: sale(total_minor),
            lines: Vec::new(),
            payments,
            shifts: Vec::new(),
            version: 5,
            can_sell: true,
            can_approve: true,
            refunds,
            refunds_known,
        }
    }

    fn refund(state: &str, version: i64) -> Refund {
        Refund {
            id: "r-1".to_owned(),
            sale_id: "sale-1".to_owned(),
            state: state.to_owned(),
            amount_minor: 1000,
            currency: "THB".to_owned(),
            reason: "Cold food".to_owned(),
            created_at: 1766000000000,
            version,
            lines: vec![("line-1".to_owned(), 1000, true)],
        }
    }

    #[test]
    fn conflict_is_definite_not_uncertain_or_retryable() {
        let moved = PosError::Conflict("Reload this ticket.".to_owned());
        assert!(conflict(&moved));
        assert!(!uncertain(&moved));
        assert!(!retryable(&moved));
        assert_eq!(error_line(&moved), "Reload this ticket.");
        let lost = PosError::Unavailable("connection lost".to_owned());
        assert!(uncertain(&lost));
        assert!(retryable(&lost));
        assert!(!conflict(&lost));
    }

    #[test]
    fn refund_review_landed_fails_closed() {
        let approve_held: RevAct = (true, "r-1".to_owned(), 1, "checked".to_owned());
        let reject_held: RevAct = (false, "r-1".to_owned(), 1, "no".to_owned());
        let unknown = ticket(10000, Vec::new(), vec![refund("approved", 2)], false);
        assert!(!refund_review_landed(&unknown, &approve_held));
        let missing = ticket(10000, Vec::new(), Vec::new(), true);
        assert!(!refund_review_landed(&missing, &approve_held));
        assert!(!refund_review_landed(&missing, &reject_held));
        for state in ["requested", "rejected", "exception", "failed", ""] {
            let held_ticket = ticket(10000, Vec::new(), vec![refund(state, 2)], true);
            assert!(
                !refund_review_landed(&held_ticket, &approve_held),
                "approve held must not land on {state}"
            );
        }
        let same_version = ticket(10000, Vec::new(), vec![refund("approved", 1)], true);
        assert!(!refund_review_landed(&same_version, &approve_held));
        for state in ["approved", "processing", "completed", "succeeded"] {
            let landed = ticket(10000, Vec::new(), vec![refund(state, 2)], true);
            assert!(
                refund_review_landed(&landed, &approve_held),
                "approve held must land on {state}"
            );
        }
        let rejected = ticket(10000, Vec::new(), vec![refund("rejected", 2)], true);
        assert!(refund_review_landed(&rejected, &reject_held));
        assert!(!refund_review_landed(&rejected, &approve_held));
        let approved = ticket(10000, Vec::new(), vec![refund("approved", 2)], true);
        assert!(!refund_review_landed(&approved, &reject_held));
        let reject_same_version = ticket(10000, Vec::new(), vec![refund("rejected", 1)], true);
        assert!(!refund_review_landed(&reject_same_version, &reject_held));
        let other_id = ticket(
            10000,
            Vec::new(),
            vec![Refund {
                id: "r-2".to_owned(),
                ..refund("approved", 2)
            }],
            true,
        );
        assert!(!refund_review_landed(&other_id, &approve_held));
    }

    #[test]
    fn due_minor_signals_malformed_money() {
        let partial = ticket(10000, vec![pay(10000, 2500)], Vec::new(), true);
        assert_eq!(due_minor(&partial), Some(2500));
        assert_eq!(paid_minor(&partial), Some(7500));
        let unpaid = ticket(10000, Vec::new(), Vec::new(), true);
        assert_eq!(due_minor(&unpaid), Some(10000));
        let over_refunded = ticket(10000, vec![pay(10000, 15000)], Vec::new(), true);
        assert_eq!(due_minor(&over_refunded), None);
        assert_eq!(paid_minor(&over_refunded), None);
        let overflow = ticket(
            10000,
            vec![pay(i64::MAX, 0), pay(i64::MAX, 0)],
            Vec::new(),
            true,
        );
        assert_eq!(due_minor(&overflow), None);
        assert_eq!(paid_minor(&overflow), None);
        let over_reserved = ticket(10000, vec![pay(20000, 0)], Vec::new(), true);
        assert_eq!(due_minor(&over_reserved), None);
        assert_eq!(paid_minor(&over_reserved), Some(20000));
    }

    #[test]
    fn pay_landed_uses_checked_targets() {
        let settled = ticket(10000, vec![pay(10000, 0)], Vec::new(), true);
        assert!(pay_landed(&settled, &(3, 10000, 0)));
        assert!(!pay_landed(&settled, &(5, 10000, 0)));
        assert!(!pay_landed(&settled, &(3, i64::MAX, 1)));
        let malformed = ticket(10000, vec![pay(10000, 15000)], Vec::new(), true);
        assert!(!pay_landed(&malformed, &(3, 10000, 0)));
    }

    #[test]
    fn blockers_flag_malformed_payment_money() {
        let mut found = ticket(10000, vec![pay(10000, 15000)], Vec::new(), true);
        found.lines = vec![Line {
            id: "line-1".to_owned(),
            fulfillment_state: "draft".to_owned(),
            name: "Rice".to_owned(),
            quantity_milli: 1000,
            returned_milli: 0,
            price_minor: 10000,
            discount_minor: 0,
            subtotal_minor: 10000,
        }];
        assert!(blockers(&found, false).contains(&"Payment is incomplete."));
    }

    fn seat(id: &str, register_id: &str, occupied_sale: Option<&str>) -> SeatTable {
        SeatTable {
            id: id.to_owned(),
            name: id.to_owned(),
            register_id: register_id.to_owned(),
            register_name: "Bar".to_owned(),
            seats: 4,
            occupied_sale: occupied_sale.map(str::to_owned),
            occupied_number: if occupied_sale.is_some() {
                "POS-9".to_owned()
            } else {
                String::new()
            },
        }
    }

    #[test]
    fn guests_and_table_gates_match_server_states() {
        let open = ticket(10000, Vec::new(), Vec::new(), true);
        assert!(guests_editable(&open, Some(2)));
        assert!(table_moveable(&open));
        assert!(!guests_editable(&open, None));
        assert!(!guests_editable(&open, Some(0)));
        assert!(!guests_editable(&open, Some(101)));
        let mut held = ticket(10000, Vec::new(), Vec::new(), true);
        held.sale.state = "held".to_owned();
        assert!(guests_editable(&held, Some(3)));
        assert!(table_moveable(&held));
        let mut completed = ticket(10000, Vec::new(), Vec::new(), true);
        completed.sale.state = "completed".to_owned();
        assert!(!guests_editable(&completed, Some(2)));
        assert!(!table_moveable(&completed));
        let paid = ticket(10000, vec![pay(10000, 0)], Vec::new(), true);
        assert!(!guests_editable(&paid, Some(2)));
        assert!(table_moveable(&paid));
        let mut denied = ticket(10000, Vec::new(), Vec::new(), true);
        denied.can_sell = false;
        assert!(!guests_editable(&denied, Some(2)));
        assert!(!table_moveable(&denied));
        let mut stale = ticket(10000, Vec::new(), Vec::new(), true);
        stale.version = 0;
        assert!(!guests_editable(&stale, Some(2)));
        assert!(!table_moveable(&stale));
    }

    #[test]
    fn seat_helpers_filter_occupied_and_register() {
        let tables = vec![
            seat("t-1", "reg-a", None),
            seat("t-2", "reg-a", Some("sale-9")),
            seat("t-3", "reg-b", None),
        ];
        let all: Vec<&str> = seat_options(&tables, None)
            .iter()
            .map(|table| table.id.as_str())
            .collect();
        assert_eq!(all, vec!["t-1", "t-3"]);
        let reg_a: Vec<&str> = seat_options(&tables, Some("reg-a"))
            .iter()
            .map(|table| table.id.as_str())
            .collect();
        assert_eq!(reg_a, vec!["t-1"]);
        assert_eq!(
            seat_at(&tables, "sale-9").map(|table| table.id.as_str()),
            Some("t-2")
        );
        assert!(seat_at(&tables, "sale-1").is_none());
        assert!(seat_free(&tables, "reg-a", "t-1"));
        assert!(!seat_free(&tables, "reg-a", "t-2"));
        assert!(!seat_free(&tables, "reg-b", "t-1"));
        assert_eq!(seat_sub(&tables[0]), "Bar · Seats 4 · Available");
        assert_eq!(seat_sub(&tables[1]), "Bar · Seats 4 · Occupied · POS-9");
    }

    #[test]
    fn seat_ready_requires_open_shift_at_register() {
        let shift = Shift {
            id: "sh-1".to_owned(),
            register_id: "reg-a".to_owned(),
            register_name: "Bar".to_owned(),
            business_date: "2026-12-18".to_owned(),
            state: "open".to_owned(),
            opening_minor: 0,
            counted_minor: None,
            expected_minor: None,
            variance_minor: None,
            version: 1,
        };
        let page = ShiftPage {
            items: vec![shift],
            next_cursor: None,
            registers: Vec::new(),
            movements: Vec::new(),
            can_sell: true,
            can_approve: false,
        };
        let tables = vec![
            seat("t-1", "reg-a", None),
            seat("t-2", "reg-a", Some("sale-9")),
        ];
        assert!(seat_ready(&page, "sh-1", "2", "", &tables, "t-1"));
        assert!(!seat_ready(&page, "sh-1", "2", "", &tables, "t-2"));
        assert!(!seat_ready(&page, "sh-1", "0", "", &tables, "t-1"));
        assert!(!seat_ready(&page, "sh-1", "2", "thb", &tables, "t-1"));
        assert!(!seat_ready(&page, "sh-9", "2", "", &tables, "t-1"));
        let mut closed = page.clone();
        closed.items[0].state = "closed".to_owned();
        assert!(!seat_ready(&closed, "sh-1", "2", "", &tables, "t-1"));
        let mut denied = page;
        denied.can_sell = false;
        assert!(!seat_ready(&denied, "sh-1", "2", "", &tables, "t-1"));
    }

    #[test]
    fn guests_and_move_landed_require_version_bump() {
        let fresh = ticket(10000, Vec::new(), Vec::new(), true);
        assert!(guests_landed(&fresh, &(4, 4)));
        assert!(!guests_landed(&fresh, &(4, 5)));
        let mut completed = ticket(10000, Vec::new(), Vec::new(), true);
        completed.sale.state = "completed".to_owned();
        completed.version = 9;
        assert!(!guests_landed(&completed, &(4, 5)));
        let tables = vec![seat("t-2", "reg-a", Some("sale-1"))];
        assert!(move_landed(&fresh, &tables, &("t-2".to_owned(), 4)));
        assert!(!move_landed(&fresh, &tables, &("t-1".to_owned(), 4)));
        assert!(!move_landed(&fresh, &tables, &("t-2".to_owned(), 5)));
        assert!(!move_landed(&fresh, &[], &("t-2".to_owned(), 4)));
    }
}
