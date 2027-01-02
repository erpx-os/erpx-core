use std::collections::HashMap;
use std::sync::Arc;

use dioxus::prelude::*;

use serde_json::Value as JsonValue;

use crate::port::{
    BankTxn, BootstrapSetup, CashMovement, CatalogEdit, CatalogItem, CustomerAddress, CustomerCreate, CustomerHit, DayClose, DayClosePage, DayReport, FlowPerson,
    FlowView, InitialPage, InitialRecord, KitchenItem, KitchenPage, Line, OpsPage, PackageNotice,
    PairCommandStatus, PairReceiptOutcome, PairStatus, Pay, PendingPage, PendingTransfer,
    PosError, PosPort,
    ProviderConnectionPage, ProviderJob, PushSettings, ReceiptPay, ReceiptSnapshot, Refund, RoomChargeReview, RoomChargeSubmit,
    RoomChargeSubmitReply, Sale, SalePage, SeatTable, ServicePolicy, SettlementPage, SettlementRow,
    SettingsPage, SettingsRegister, SettingsSave, Shift, ShiftPage, ShiftTender, StartupPage,
    Ticket,
    SETTINGS_ACCOUNT_KEYS, SHIFT_DENOMINATIONS, customer_email_ok,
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

pub fn scoped_view<'a, T>(
    value: Option<&'a (String, Result<T, PosError>)>,
    scope: &str,
) -> View<'a, T> {
    match value {
        Some((tag, result)) if tag == scope => view(Some(result)),
        _ => View::Wait,
    }
}

pub fn ctx_scope(holding_slug: &str, port: usize, id: &str) -> String {
    format!("{holding_slug}\u{1f}{port:x}\u{1f}{id}")
}

fn scoped_key(holding_slug: &str, stamp: &str, id: &str) -> String {
    format!("{holding_slug}\u{1f}{stamp}\u{1f}{id}")
}

pub fn port_scope(holding_slug: &str, port: &Arc<dyn PosPort>, id: &str) -> String {
    let stamp = port.scope_stamp();
    if stamp.is_empty() {
        return ctx_scope(holding_slug, Arc::as_ptr(port) as *const () as usize, id);
    }
    scoped_key(holding_slug, &stamp, id)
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
            shift_cash_expected(shift),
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

pub fn lookup_pending(acted: Option<&str>, waiting: bool) -> bool {
    acted.is_some() && waiting
}

pub fn lookup_current(text: &str, acted: Option<&str>) -> bool {
    acted.is_some_and(|held| held == text.trim())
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

pub fn outstanding_minor(ticket: &Ticket) -> Option<i64> {
    ticket
        .sale
        .total_minor
        .checked_sub(paid_minor(ticket)?)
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

pub fn add_discount_minor(text: &str) -> Option<i64> {
    if text.trim().is_empty() {
        return Some(0);
    }
    minor_from_text(text).filter(|value| discount_amount_ok(Some(*value)))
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

pub type DiscountAct = (i64, i64);
pub type DiscountApproveAct = (i64, String);

pub fn discount_amount_ok(amount_minor: Option<i64>) -> bool {
    amount_minor.is_some_and(|value| (0..=99_999_999_999).contains(&value))
}

pub fn discount_reason_ok(reason: &str) -> bool {
    (3..=1000).contains(&reason.trim().chars().count())
}

pub fn discount_ready(ticket: &Ticket, amount_minor: Option<i64>) -> bool {
    ticket.can_sell
        && ticket.version >= 1
        && matches!(ticket.sale.state.as_str(), "open" | "held")
        && discount_amount_ok(amount_minor)
}

pub fn discount_approve_ready(ticket: &Ticket, reason: &str) -> bool {
    ticket.can_approve
        && ticket.version >= 1
        && matches!(
            ticket.sale.state.as_str(),
            "open" | "held" | "payment_pending"
        )
        && discount_reason_ok(reason)
}

pub fn discount_landed(ticket: &Ticket, held: &DiscountAct) -> bool {
    ticket.version > held.1 && matches!(ticket.sale.state.as_str(), "open" | "held")
}

pub fn discount_approve_landed(ticket: &Ticket, held: &DiscountApproveAct) -> bool {
    ticket.version > held.0
        && matches!(
            ticket.sale.state.as_str(),
            "open" | "held" | "payment_pending"
        )
}

pub fn discount_done_text() -> &'static str {
    "Bill discount saved."
}

pub fn discount_approve_done_text() -> &'static str {
    "Discount approved."
}

pub type SplitAct = (String, i64, i64, i64);
pub type MergeAct = (String, i64);
pub type CustAct = (Option<String>, i64);

pub fn split_line_ready(ticket: &Ticket, line: &Line, quantity_milli: i64) -> bool {
    ticket.can_sell
        && ticket.version >= 1
        && matches!(ticket.sale.state.as_str(), "open" | "held")
        && !pay_started(ticket)
        && line.fulfillment_state != "cancelled"
        && (1..=999_999_999).contains(&quantity_milli)
        && quantity_milli <= line.quantity_milli
}

pub fn split_landed(ticket: &Ticket, held: &SplitAct) -> bool {
    if ticket.version <= held.3 {
        return false;
    }
    match ticket.lines.iter().find(|line| line.id == held.0) {
        None => held.1 == held.2,
        Some(line) => held.2
            .checked_sub(held.1)
            .is_some_and(|left| left > 0 && line.quantity_milli == left),
    }
}

pub fn split_done_text() -> &'static str {
    "Bill split into a new sale."
}

pub fn merge_ready(ticket: &Ticket, target: Option<&str>) -> bool {
    ticket.can_sell
        && ticket.version >= 1
        && matches!(ticket.sale.state.as_str(), "open" | "held")
        && !pay_started(ticket)
        && target.is_some_and(|target| !target.is_empty() && target != ticket.sale.id)
}

pub fn merge_candidates<'a>(sales: &'a [Sale], current_id: &str) -> Vec<&'a Sale> {
    sales
        .iter()
        .filter(|sale| {
            sale.id != current_id && matches!(sale.state.as_str(), "open" | "held")
        })
        .collect()
}

pub fn merge_landed(ticket: &Ticket, held: &MergeAct) -> bool {
    ticket.version > held.1 && matches!(ticket.sale.state.as_str(), "open" | "held")
}

pub fn merge_done_text() -> &'static str {
    "Bills merged."
}

pub fn party_ok(party: &str) -> bool {
    let party = party.trim();
    !party.is_empty() && party.chars().count() <= 128
}

pub fn customer_ready(ticket: &Ticket, party: Option<&str>) -> bool {
    ticket.can_sell
        && ticket.version >= 1
        && matches!(ticket.sale.state.as_str(), "open" | "held")
        && party.is_none_or(party_ok)
}

pub fn customer_landed(ticket: &Ticket, held: &CustAct) -> bool {
    ticket.version > held.1 && matches!(ticket.sale.state.as_str(), "open" | "held")
}

pub fn customer_done_text() -> &'static str {
    "Customer updated."
}

pub fn customer_create_input(
    name: &str,
    phone: &str,
    email: &str,
    line1: &str,
    city: &str,
    postal_code: &str,
) -> Option<CustomerCreate> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 200 {
        return None;
    }
    let phone = phone.trim();
    if phone.chars().count() > 50 {
        return None;
    }
    if !email.is_empty() && !customer_email_ok(email) {
        return None;
    }
    let line1 = line1.trim();
    let city = city.trim();
    let postal_code = postal_code.trim();
    if line1.chars().count() > 200 || city.chars().count() > 100 || postal_code.chars().count() > 30 {
        return None;
    }
    let address = if line1.is_empty() && city.is_empty() && postal_code.is_empty() {
        None
    } else {
        Some(CustomerAddress {
            line1: line1.to_owned(),
            city: city.to_owned(),
            postal_code: postal_code.to_owned(),
        })
    };
    Some(CustomerCreate {
        name: name.to_owned(),
        phone: phone.to_owned(),
        email: email.to_owned(),
        address,
    })
}

pub fn customer_create_ready(ticket: &Ticket, input: Option<&CustomerCreate>) -> bool {
    customer_ready(ticket, None) && input.is_some()
}

pub fn customer_query_ready(query: &str) -> bool {
    let query = query.trim();
    !query.is_empty() && query.chars().count() <= 100
}

pub fn customer_hit_pickable(hit: &CustomerHit) -> bool {
    party_ok(&hit.id)
}

pub fn customer_sub(hit: &CustomerHit) -> String {
    let mut bits = Vec::new();
    if let Some(phone) = &hit.phone {
        if !phone.trim().is_empty() {
            bits.push(phone.clone());
        }
    }
    if let Some(email) = &hit.email {
        if !email.trim().is_empty() {
            bits.push(email.clone());
        }
    }
    bits.join(" · ")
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

pub fn revoked(error: &PosError) -> bool {
    matches!(error, PosError::Forbidden | PosError::Unauthorized)
}

pub fn refresh_only(error: &PosError) -> bool {
    revoked(error) || conflict(error)
}

pub fn ticket_shown(shift_error: Option<&PosError>, list_error: Option<&PosError>) -> bool {
    !shift_error.is_some_and(revoked) && !list_error.is_some_and(revoked)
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

pub fn pay_success_current(done: bool, held: Option<&PayAct>, ticket: Option<&Ticket>) -> bool {
    if !done {
        return false;
    }
    let Some(held) = held else {
        return false;
    };
    match ticket {
        Some(ticket) if ticket.version > held.0 => pay_landed(ticket, held),
        _ => true,
    }
}

pub fn payment_outcome_unknown(cash_uncertain: bool, tender_uncertain: bool) -> bool {
    cash_uncertain || tender_uncertain
}

pub fn payment_reconcile_text() -> &'static str {
    "The connection broke before an answer arrived. Refresh this ticket and check the Receipt timeline manually: if this payment landed, do not take it again; if it did not, retry this same payment once. Do not record a second payment or start a new sale until the outcome is known."
}

pub fn tender_method_ok(method: &str) -> bool {
    matches!(method, "transfer" | "edc" | "stripe_card" | "stripe_promptpay")
}

pub fn tender_email_ok(email: &str) -> bool {
    let text = email.trim();
    text.len() >= 3 && text.contains('@')
}

pub fn tender_ready(
    ticket: &Ticket,
    method: &str,
    amount_minor: i64,
    reference: &str,
    payer_email: &str,
) -> bool {
    tender_method_ok(method)
        && ticket.can_sell
        && ticket.version >= 1
        && matches!(
            ticket.sale.state.as_str(),
            "open" | "held" | "payment_pending"
        )
        && amount_minor > 0
        && due_minor(ticket) == Some(amount_minor)
        && !ticket
            .payments
            .iter()
            .any(|pay| pay.state == "requested" || pay.state == "pending")
        && match method {
            "transfer" | "edc" => reference.trim().chars().count() >= 2,
            "stripe_promptpay" => tender_email_ok(payer_email),
            _ => true,
        }
}

pub type TenderAct = (i64, String, i64, i64, String, String);

pub fn tender_landed(ticket: &Ticket, held: &TenderAct) -> bool {
    ticket.version > held.0
        && held.2 > 0
        && due_minor(ticket) == Some(0)
        && ticket.payments.iter().any(|pay| {
            pay.method == held.1
                && pay.amount_minor == held.2
                && matches!(
                    pay.state.as_str(),
                    "requested" | "pending" | "succeeded"
                )
        })
}

pub type PayRetryAct = (String, i64, Option<String>, String, i64, String, i64);
pub type PayCancelAct = (String, i64, String, i64, String, i64);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PayIdentity {
    pub payment_id: String,
    pub payment_version: i64,
    pub provider_id: String,
    pub payer_email: String,
}

pub fn pay_identity(pay: &Pay) -> Option<PayIdentity> {
    if pay.id.is_empty() || pay.version < 1 {
        return None;
    }
    Some(PayIdentity {
        payment_id: pay.id.clone(),
        payment_version: pay.version,
        provider_id: String::new(),
        payer_email: pay.payer_email.clone(),
    })
}

pub fn pay_action_eligible(pay: &Pay) -> bool {
    matches!(pay.method.as_str(), "stripe_card" | "stripe_promptpay")
        && matches!(pay.state.as_str(), "requested" | "pending" | "exception")
}

pub fn pay_cancel_ready(
    ticket: &Ticket,
    pay: &Pay,
    payment_id: &str,
    payment_version: i64,
) -> bool {
    ticket.can_sell
        && !pay.provider_confirmed
        && pay_action_eligible(pay)
        && !payment_id.is_empty()
        && payment_version >= 1
        && matches!(
            ticket.sale.state.as_str(),
            "open" | "held" | "payment_pending"
        )
}

pub fn pay_retry_ready(
    ticket: &Ticket,
    pay: &Pay,
    payment_id: &str,
    payment_version: i64,
    provider_id: &str,
    stored_email: &str,
    new_email: &str,
) -> bool {
    ticket.can_sell
        && pay.method == "stripe_promptpay"
        && matches!(pay.state.as_str(), "requested" | "exception")
        && !payment_id.is_empty()
        && payment_version >= 1
        && provider_id.trim().is_empty()
        && matches!(
            ticket.sale.state.as_str(),
            "open" | "held" | "payment_pending"
        )
        && (!stored_email.trim().is_empty() || provider_email_ok(new_email))
}

pub fn pay_retry_done_text() -> &'static str {
    "Payment retry queued."
}

pub fn pay_cancel_done_text() -> &'static str {
    "Payment cancelled."
}

pub fn pay_state_label(pay: &Pay) -> &str {
    if pay.provider_confirmed && pay.state != "succeeded" {
        "Stripe payment confirmed · accounting pending"
    } else {
        &pay.state
    }
}

pub fn pay_checkout_ready(pay: &Pay) -> bool {
    !pay.provider_confirmed
        && pay.checkout_url.starts_with("https://checkout.stripe.com/")
        && matches!(pay.state.as_str(), "requested" | "pending" | "exception")
}

pub fn pay_qr_ready(pay: &Pay) -> bool {
    !pay.provider_confirmed && !pay.qr_data.is_empty() && pay.state == "pending"
}

pub fn pay_refresh_ready(ticket: &Ticket, pay: &Pay) -> bool {
    (ticket.can_sell || ticket.can_read)
        && pay_action_eligible(pay)
        && matches!(
            ticket.sale.state.as_str(),
            "open" | "held" | "payment_pending"
        )
}

pub fn provider_posting_pending(ticket: &Ticket) -> bool {
    ticket.sale.state != "completed"
        && ticket
            .payments
            .iter()
            .any(|pay| pay.provider_confirmed)
}

pub fn provider_posting_pending_text() -> &'static str {
    "Stripe confirmed payment. The manager or Finance must resolve the accounting exception and recover this bill without charging again."
}

pub fn pay_cancel_label(pay: &Pay) -> &'static str {
    if pay.provider_confirmed {
        "Check accounting result"
    } else {
        "Check result / cancel wait"
    }
}

pub fn pay_retry_landed(ticket: &Ticket, held: &PayRetryAct) -> bool {
    ticket.version > held.6
        && ticket.payments.iter().any(|pay| {
            pay.method == held.3 && pay.amount_minor == held.4 && pay.state != held.5
        })
}

pub fn pay_cancel_landed(ticket: &Ticket, held: &PayCancelAct) -> bool {
    ticket.version > held.5
        && !ticket.payments.iter().any(|pay| {
            pay.method == held.2 && pay.amount_minor == held.3 && pay.state == held.4
        })
}

pub type TransferCancelAct = (String, i64, i64, i64);

pub fn transfer_cancel_target<'a>(
    page: &'a PendingPage,
    ticket: &Ticket,
    pay: &Pay,
) -> Option<&'a PendingTransfer> {
    if pay.method != "transfer" || pay.state != "pending" {
        return None;
    }
    let mut found = page.items.iter().filter(|item| {
        item.sale_id == ticket.sale.id && item.amount_minor == pay.amount_minor
    });
    let first = found.next()?;
    if found.next().is_some() || first.id.is_empty() || first.version < 1 {
        return None;
    }
    Some(first)
}

pub fn transfer_cancel_ready(ticket: &Ticket, target: Option<&PendingTransfer>) -> bool {
    ticket.can_sell
        && target.is_some_and(|item| !item.id.is_empty() && item.version >= 1)
        && matches!(
            ticket.sale.state.as_str(),
            "open" | "held" | "payment_pending"
        )
}

pub fn transfer_cancel_done_text() -> &'static str {
    "Transfer cancelled."
}

pub fn transfer_cancel_landed(
    ticket: &Ticket,
    page: &PendingPage,
    held: &TransferCancelAct,
) -> bool {
    ticket.version > held.3
        && !page.items.iter().any(|item| item.id == held.0)
        && !ticket.payments.iter().any(|pay| {
            pay.method == "transfer" && pay.state == "pending" && pay.amount_minor == held.2
        })
}

pub fn done_landed(ticket: &Ticket, held_version: i64) -> bool {
    ticket.sale.state == "completed" && ticket.version >= held_version
}

pub fn rm_landed(ticket: &Ticket, held: &(String, i64)) -> bool {
    ticket.version > held.1 && !ticket.lines.iter().any(|line| line.id == held.0)
}

pub type RetAct = (i64, String, Vec<(String, i64, bool)>, Option<String>, String, i64);

pub fn ret_uncertain(error: &PosError) -> bool {
    matches!(error, PosError::Unavailable(_))
}

pub fn same_ret_intent(
    held: &RetAct,
    version: i64,
    reason: &str,
    lines: &[(String, i64, bool)],
    shift: &Option<String>,
    amount_minor: i64,
) -> bool {
    held.0 == version
        && held.1 == reason
        && held.2 == lines
        && held.3 == *shift
        && held.5 == amount_minor
}

pub fn advance_refund_minor(text: &str) -> Option<i64> {
    minor_from_text(text).filter(|amount| *amount > 0)
}

pub fn advance_refund_ready(ticket: &Ticket, amount_minor: Option<i64>) -> bool {
    ticket.sale.state == "payment_pending"
        && paid_minor(ticket).is_some_and(|paid| {
            paid > 0 && amount_minor.is_some_and(|amount| amount >= 1 && amount <= paid)
        })
}

pub fn ret_request_resolved(ticket: &Ticket, held: &RetAct) -> bool {
    if held.5 > 0 {
        return ticket.refunds_known
            && ticket.refunds.iter().any(|refund| {
                refund.sale_id == ticket.sale.id
                    && refund_open(&refund.state)
                    && refund.lines.is_empty()
                    && refund.amount_minor == held.5
            });
    }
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
    if held.5 > 0 {
        return ticket.refunds_known
            && ticket.refunds.iter().any(|refund| {
                refund.sale_id == ticket.sale.id
                    && refund_open(&refund.state)
                    && refund.lines.is_empty()
                    && refund.amount_minor == held.5
            });
    }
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

pub fn shift_cash_expected(shift: &Shift) -> i64 {
    shift
        .expected_minor
        .or(shift.cash_expected_minor)
        .unwrap_or(shift.opening_minor)
}

pub fn shift_variance_preview(shift: &Shift, counted_minor: i64) -> i64 {
    counted_minor.saturating_sub(shift_cash_expected(shift))
}

pub fn shift_discrepancy_label(variance_minor_value: i64) -> &'static str {
    if variance_minor_value > 0 {
        "Over"
    } else if variance_minor_value < 0 {
        "Short"
    } else {
        "Balanced"
    }
}

pub fn tender_net_minor(tender: &ShiftTender) -> i64 {
    tender.received_minor.saturating_sub(tender.returned_minor)
}

pub fn denomination_counts(texts: &[String]) -> Option<Vec<(i64, i64)>> {
    if texts.len() != SHIFT_DENOMINATIONS.len() {
        return None;
    }
    let mut counts = Vec::new();
    for (denomination, text) in SHIFT_DENOMINATIONS.iter().zip(texts.iter()) {
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        let quantity: i64 = text.parse().ok()?;
        if !(0..=100_000).contains(&quantity) {
            return None;
        }
        if quantity > 0 {
            counts.push((*denomination, quantity));
        }
    }
    Some(counts)
}

pub fn denomination_total(counts: &[(i64, i64)]) -> Option<i64> {
    counts.iter().try_fold(0i64, |total, (denomination, quantity)| {
        total.checked_add(denomination.checked_mul(*quantity)?)
    })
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

pub const SETTINGS_ACCOUNT_ROLES: [(&str, &str); 18] = [
    ("chartId", "Chart"),
    ("cash", "Cash"),
    ("bank", "Bank"),
    ("edc", "Card clearing"),
    ("stripe", "Stripe clearing"),
    ("receivable", "Receivable"),
    ("revenue", "Revenue"),
    ("outputTax", "Output tax"),
    ("inventory", "Inventory"),
    ("cogs", "Cost of sales"),
    ("advance", "Customer advances"),
    ("wip", "Work in progress"),
    ("waste", "Waste"),
    ("refund", "Refunds"),
    ("fees", "Fees"),
    ("cashDifference", "Cash variance"),
    ("cashTransfer", "Cash transfers"),
    ("disputes", "Disputes pending"),
];

pub type SetupAct = SettingsSave;

pub fn settings_setup_ready(
    currency: &str,
    discount_bps: &str,
    accounts: &[(String, String)],
) -> bool {
    let currency = currency.trim();
    let discount = discount_bps.trim();
    if currency.chars().count() != 3
        || !currency.bytes().all(|byte| byte.is_ascii_uppercase())
        || discount.is_empty()
        || !discount.bytes().all(|byte| byte.is_ascii_digit())
    {
        return false;
    }
    let Ok(bps) = discount.parse::<i64>() else {
        return false;
    };
    if !(0..=10000).contains(&bps) {
        return false;
    }
    SETTINGS_ACCOUNT_KEYS.iter().all(|key| {
        accounts
            .iter()
            .find(|(name, _)| name == key)
            .is_some_and(|(_, value)| {
                let value = value.trim();
                !value.is_empty() && value.chars().count() <= 200
            })
    })
}

pub fn settings_landed(page: &SettingsPage, held: &SetupAct) -> bool {
    page.settings_version > held.expected_version
        && page.currency == held.currency.trim()
        && page.timezone == held.timezone.trim()
}

pub fn setup_form_shown(ready: bool, error: Option<&PosError>) -> bool {
    !ready
        && matches!(
            error,
            Some(PosError::Invalid(_)) | Some(PosError::Forbidden)
        )
}

pub fn setup_save_ready(page: Option<&SettingsPage>, ops: Option<&OpsPage>) -> bool {
    !matches!(page, Some(page) if !page.can_accounting)
        && !matches!(ops, Some(ops) if !ops.can_accounting)
}

pub fn settings_view_texts(page: &SettingsPage) -> Vec<&'static str> {
    let mut texts = Vec::new();
    if !page.can_configure {
        texts.push("Your role cannot change sales points, menu items, operations settings or menu schedules.");
    }
    if !page.can_accounting {
        texts.push("Your role cannot change POS settings or the service policy.");
    }
    texts
}

pub fn settings_done_text(kind: &str) -> &'static str {
    match kind {
        "settings" => "POS settings saved.",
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
        View::Fail(_) => ("!".to_owned(), String::new()),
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
    if refresh_only(error) {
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
    let expected = money(shift_cash_expected(shift), "");
    let variance = shift
        .variance_minor
        .map(|value| (money(value, ""), shift_discrepancy_label(value)));
    rsx! {
        dl { class: "pos-fields",
            div { class: "pos-field", dt { "Register" } dd { "{shift.register_name}" } }
            div { class: "pos-field", dt { "Business date" } dd { "{shift.business_date}" } }
            div { class: "pos-field", dt { "State" } dd { "{shift.state}" } }
            div { class: "pos-field", dt { "Opening" } dd { "{money(shift.opening_minor, \"\")}" } }
            div { class: "pos-field", dt { "Counted" } dd { "{counted}" } }
            div { class: "pos-field", dt { "Expected" } dd { "{expected}" } }
            div { class: "pos-field", dt { "Variance" }
                dd {
                    if let Some((amount, label)) = &variance {
                        span { "{amount}" }
                        " · "
                        span { "{label}" }
                    }
                    if variance.is_none() {
                        "—"
                    }
                }
            }
            for tender in shift.tender_totals.clone() {
                div { class: "pos-field", key: "received-{tender.method}", dt { "Received · {tender.method}" } dd { "{money(tender.received_minor, \"\")}" } }
                div { class: "pos-field", key: "returned-{tender.method}", dt { "Returned · {tender.method}" } dd { "{money(tender.returned_minor, \"\")}" } }
                div { class: "pos-field", key: "net-{tender.method}", dt { "Net · {tender.method}" } dd { "{money(tender_net_minor(&tender), \"\")}" } }
            }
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

pub fn home_pages(
    sales: Option<&SalePage>,
    shifts: Option<&ShiftPage>,
    kitchen: Option<&KitchenPage>,
) -> Vec<(&'static str, &'static str)> {
    let mut out = Vec::new();
    if shifts.is_some_and(|page| page.can_sell) {
        out.push(("sale", "Sale"));
    }
    if kitchen.is_some_and(|page| page.can_kitchen) {
        out.push(("kitchen", "Kitchen"));
    }
    if shifts.is_some_and(|page| page.can_sell) {
        out.push(("shifts", "Cash shifts"));
    }
    if sales.is_some() {
        out.push(("history", "History"));
    }
    out
}

pub fn home_first_page(
    sales: Option<&SalePage>,
    shifts: Option<&ShiftPage>,
    kitchen: Option<&KitchenPage>,
) -> Option<&'static str> {
    home_pages(sales, shifts, kitchen)
        .first()
        .map(|(_, title)| *title)
}

fn home_failure<T>(value: Option<&Result<T, PosError>>) -> Option<PosError> {
    match view(value) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    }
}

pub fn home_failures<T, U, V>(
    sales: Option<&Result<T, PosError>>,
    shifts: Option<&Result<U, PosError>>,
    kitchen: Option<&Result<V, PosError>>,
) -> (Option<PosError>, Option<PosError>, Option<PosError>) {
    (
        home_failure(sales),
        home_failure(shifts),
        home_failure(kitchen),
    )
}

fn shown_home_failures(
    sales: &Option<PosError>,
    shifts: &Option<PosError>,
    kitchen: &Option<PosError>,
) -> (Option<PosError>, Option<PosError>, Option<PosError>) {
    (
        sales.clone(),
        shifts.clone().filter(|error| sales.as_ref() != Some(error)),
        kitchen.clone().filter(|error| {
            sales.as_ref() != Some(error) && shifts.as_ref() != Some(error)
        }),
    )
}

pub fn home_denied(
    sales: &Option<PosError>,
    shifts: &Option<PosError>,
    kitchen: &Option<PosError>,
) -> bool {
    [sales, shifts, kitchen]
        .into_iter()
        .flatten()
        .any(|error| matches!(error, PosError::Unauthorized))
}

#[allow(non_snake_case)]
pub fn PosHome(port: Arc<dyn PosPort>, holding_slug: String) -> Element {
    let scope = port_scope(&holding_slug, &port, "");
    rsx! {
        for (port, holding_slug) in [(port, holding_slug)] {
            PosHomeBodyView { key: "{scope}", port: TicketPort(port), holding_slug: holding_slug }
        }
    }
}

#[component]
fn PosHomeBodyView(port: TicketPort, holding_slug: String) -> Element {
    PosHomeBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn PosHomeBody(port: Arc<dyn PosPort>, holding_slug: String) -> Element {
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
    let third = port.clone();
    let kitchen = use_resource(move || {
        let p = third.clone();
        async move { p.list_kitchen().await }
    });
    let got_sales = sales.read();
    let got_shifts = shifts.read();
    let got_kitchen = kitchen.read();
    let (sales_error, shifts_error, kitchen_error) = home_failures(
        (*got_sales).as_ref(),
        (*got_shifts).as_ref(),
        (*got_kitchen).as_ref(),
    );
    let denied = home_denied(&sales_error, &shifts_error, &kitchen_error);
    let (sal_value, sal_caption) = if denied {
        ("!".to_owned(), String::new())
    } else {
        tile(view((*got_sales).as_ref()), |page: &SalePage| {
            (page.items.len(), page.next_cursor.is_some())
        })
    };
    let (shi_value, shi_caption) = if denied {
        ("!".to_owned(), String::new())
    } else {
        tile(view((*got_shifts).as_ref()), |page: &ShiftPage| {
            (page.items.len(), page.next_cursor.is_some())
        })
    };
    let sales_page = match view((*got_sales).as_ref()) {
        View::Ready(page) => Some(page.clone()),
        _ => None,
    };
    let shifts_page = match view((*got_shifts).as_ref()) {
        View::Ready(page) => Some(page.clone()),
        _ => None,
    };
    let kitchen_page = match view((*got_kitchen).as_ref()) {
        View::Ready(page) => Some(page.clone()),
        _ => None,
    };
    let pages = if denied {
        Vec::new()
    } else {
        home_pages(
            sales_page.as_ref(),
            shifts_page.as_ref(),
            kitchen_page.as_ref(),
        )
    };
    let first_page = if denied {
        String::new()
    } else {
        home_first_page(
            sales_page.as_ref(),
            shifts_page.as_ref(),
            kitchen_page.as_ref(),
        )
        .unwrap_or_default()
        .to_owned()
    };
    let waiting = (*got_sales).is_none() || (*got_shifts).is_none() || (*got_kitchen).is_none();
    let all_ready = sales_page.is_some() && shifts_page.is_some() && kitchen_page.is_some();
    let retry_sales = Callback::new(move |_: ()| {
        let mut r = sales;
        r.restart();
    });
    let retry_shifts = Callback::new(move |_: ()| {
        let mut r = shifts;
        r.restart();
    });
    let retry_kitchen = Callback::new(move |_: ()| {
        let mut r = kitchen;
        r.restart();
    });
    let group_sales = {
        let retry_sales = retry_sales.clone();
        let retry_shifts = retry_shifts.clone();
        let retry_kitchen = retry_kitchen.clone();
        let same_shifts = sales_error.is_some() && sales_error == shifts_error;
        let same_kitchen = sales_error.is_some() && sales_error == kitchen_error;
        Callback::new(move |_: ()| {
            retry_sales.call(());
            if same_shifts {
                retry_shifts.call(());
            }
            if same_kitchen {
                retry_kitchen.call(());
            }
        })
    };
    let group_shifts = {
        let retry_shifts = retry_shifts.clone();
        let retry_kitchen = retry_kitchen.clone();
        let same_kitchen = shifts_error.is_some() && shifts_error == kitchen_error;
        Callback::new(move |_: ()| {
            retry_shifts.call(());
            if same_kitchen {
                retry_kitchen.call(());
            }
        })
    };
    let (_, shown_shifts, shown_kitchen) =
        shown_home_failures(&sales_error, &shifts_error, &kitchen_error);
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
            section { class: "pos-card", aria_label: "Work pages",
                h2 { class: "pos-h2", "Work pages" }
                p { class: "pos-muted", "Choose work available to your current role." }
                if let Some(error) = &sales_error {
                    {fail_block(error, group_sales)}
                }
                if let Some(error) = &shown_shifts {
                    {fail_block(error, group_shifts)}
                }
                if let Some(error) = &shown_kitchen {
                    {fail_block(error, retry_kitchen)}
                }
                if waiting {
                    p { class: "pos-muted", role: "status", "Loading…" }
                }
                if !pages.is_empty() {
                    nav { aria_label: "Front pages", class: "pos-rows",
                        for (id, title) in pages.clone() {
                            div { key: "{id}",
                                span { class: "pos-row-title", "{title}" }
                            }
                        }
                    }
                    p { class: "pos-muted", "Starts on {first_page}." }
                }
                if all_ready && pages.is_empty() {
                    p { class: "pos-muted", role: "status", "No daily pages are available in your current role." }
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
fn CashTicketView(port: TicketPort, id: String, front: Option<bool>) -> Element {
    CashTicketBody(port.0, id, front.unwrap_or_default())
}

#[allow(non_snake_case)]
pub fn CashTicket(port: Arc<dyn PosPort>, id: String) -> Element {
    let scope = port_scope("", &port, &id);
    rsx! {
        for (port, id) in [(port, id)] {
            CashTicketView { key: "{scope}", port: TicketPort(port), id: id }
        }
    }
}

#[allow(non_snake_case)]
fn CashTicketBody(port: Arc<dyn PosPort>, id: String, front: bool) -> Element {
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
    let mut tender_act = use_signal(|| None::<(i64, String, i64, i64, String, String)>);
    let eighth = port.clone();
    let tender_id = id.clone();
    let tender_pay = use_resource(move || {
        let p = eighth.clone();
        let tender_id = tender_id.clone();
        async move {
            match tender_act.read().clone() {
                Some((version, method, amount, _paid_before, reference, payer_email)) => {
                    p.record_payment(&tender_id, version, &method, amount, &reference, &payer_email)
                        .await?;
                    Ok(Some(()))
                }
                None => Ok(None),
            }
        }
    });
    let mut tender_method = use_signal(|| "transfer".to_owned());
    let mut tender_reference = use_signal(String::new);
    let mut tender_email = use_signal(String::new);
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
    let mut ret_act = use_signal(|| None::<RetAct>);
    let fifth = port.clone();
    let ret_id = id.clone();
    let ret = use_resource(move || {
        let p = fifth.clone();
        let ret_id = ret_id.clone();
        async move {
            match ret_act.read().clone() {
                Some((version, reason, lines, payout_shift, nonce, amount_minor)) => {
                    if amount_minor > 0 {
                        p.request_advance_refund(
                            &ret_id,
                            version,
                            &reason,
                            amount_minor,
                            payout_shift.as_deref(),
                            &nonce,
                        )
                        .await?;
                    } else {
                        p.request_return(
                            &ret_id,
                            version,
                            &reason,
                            &lines,
                            payout_shift.as_deref(),
                            &nonce,
                        )
                        .await?;
                    }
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
    let pendings_port = port.clone();
    let pendings = use_resource(move || {
        let p = pendings_port.clone();
        async move { p.list_pending_transfers().await }
    });
    let mut transfer_act = use_signal(|| None::<TransferCancelAct>);
    let transfer_port = port.clone();
    let transfer_done = use_resource(move || {
        let p = transfer_port.clone();
        async move {
            match transfer_act.read().clone() {
                Some((payment, version, _, _)) => {
                    p.cancel_transfer(&payment, version).await?;
                    Ok(Some(()))
                }
                None => Ok(None),
            }
        }
    });
    let mut transfer_ask = use_signal(|| None::<String>);
    let mut discount_act = use_signal(|| None::<(i64, i64)>);
    let mut discount_text = use_signal(|| String::new());
    let fourteenth = port.clone();
    let discount_id = id.clone();
    let discount_done = use_resource(move || {
        let p = fourteenth.clone();
        let discount_id = discount_id.clone();
        async move {
            match discount_act.read().clone() {
                Some((amount, version)) => {
                    p.discount_sale(&discount_id, version, amount).await?;
                    Ok(Some(()))
                }
                None => Ok(None),
            }
        }
    });
    let mut approve_act = use_signal(|| None::<(i64, String)>);
    let mut approve_text = use_signal(|| String::new());
    let fifteenth = port.clone();
    let approve_id = id.clone();
    let approve_done = use_resource(move || {
        let p = fifteenth.clone();
        let approve_id = approve_id.clone();
        async move {
            match approve_act.read().clone() {
                Some((version, reason)) => {
                    p.approve_sale_discount(&approve_id, version, &reason)
                        .await?;
                    Ok(Some(()))
                }
                None => Ok(None),
            }
        }
    });
    let mut split_act = use_signal(|| None::<SplitAct>);
    let split_port = port.clone();
    let split_id = id.clone();
    let split_done = use_resource(move || {
        let p = split_port.clone();
        let split_id = split_id.clone();
        async move {
            match split_act.read().clone() {
                Some((line, quantity, _before, version)) => {
                    let created =
                        p.split_sale_line(&split_id, version, &line, quantity)
                            .await?;
                    Ok(Some(created))
                }
                None => Ok(None),
            }
        }
    });
    let mut merge_act = use_signal(|| None::<MergeAct>);
    let merge_port = port.clone();
    let merge_id = id.clone();
    let merge_done = use_resource(move || {
        let p = merge_port.clone();
        let merge_id = merge_id.clone();
        async move {
            match merge_act.read().clone() {
                Some((target, version)) => {
                    let found = p.get_ticket(&target).await?;
                    let target_ticket = found.ok_or(PosError::NotFound)?;
                    p.merge_sale(&merge_id, version, &target, target_ticket.version)
                        .await?;
                    Ok(Some(()))
                }
                None => Ok(None),
            }
        }
    });
    let mut merge_pick = use_signal(|| None::<String>);
    let mut merge_ask = use_signal(|| None::<String>);
    let bills_port = port.clone();
    let bills = use_resource(move || {
        let p = bills_port.clone();
        async move {
            let mut items = Vec::new();
            let mut cursor: Option<String> = None;
            for _ in 0..10 {
                let page = p.list_sales(cursor.as_deref()).await?;
                let next = page.next_cursor.clone();
                items.extend(page.items);
                match next {
                    Some(value) if !value.is_empty() => cursor = Some(value),
                    _ => break,
                }
            }
            Ok(items)
        }
    });
    let mut cust_act = use_signal(|| None::<CustAct>);
    let cust_port = port.clone();
    let cust_id = id.clone();
    let cust_done = use_resource(move || {
        let p = cust_port.clone();
        let cust_id = cust_id.clone();
        async move {
            match cust_act.read().clone() {
                Some((party, version)) => {
                    p.set_sale_customer(&cust_id, version, party.as_deref())
                        .await?;
                    Ok(Some(()))
                }
                None => Ok(None),
            }
        }
    });
    let mut cust_text = use_signal(|| String::new());
    let mut cust_query = use_signal(|| String::new());
    let mut cust_search_act = use_signal(|| None::<String>);
    let cust_search_port = port.clone();
    let cust_search = use_resource(move || {
        let p = cust_search_port.clone();
        async move {
            match cust_search_act.read().clone() {
                Some(query) => Ok(Some(p.search_customers(&query).await?)),
                None => Ok(None),
            }
        }
    });
    let mut cust_name = use_signal(String::new);
    let mut cust_phone = use_signal(String::new);
    let mut cust_email = use_signal(String::new);
    let mut cust_line1 = use_signal(String::new);
    let mut cust_city = use_signal(String::new);
    let mut cust_postal = use_signal(String::new);
    let mut cust_create_act = use_signal(|| None::<CustomerCreate>);
    let cust_create_port = port.clone();
    let cust_create_done = use_resource(move || {
        let p = cust_create_port.clone();
        async move {
            match cust_create_act.read().clone() {
                Some(input) => Ok(Some(p.create_customer(&input).await?)),
                None => Ok(None),
            }
        }
    });
    let mut pay_retry_act = use_signal(|| None::<PayRetryAct>);
    let pay_retry_port = port.clone();
    let pay_retry = use_resource(move || {
        let p = pay_retry_port.clone();
        async move {
            match pay_retry_act.read().clone() {
                Some((payment, version, email, _, _, _, _)) => {
                    p.retry_payment(&payment, version, email.as_deref()).await?;
                    Ok(Some(()))
                }
                None => Ok(None),
            }
        }
    });
    let mut pay_cancel_act = use_signal(|| None::<PayCancelAct>);
    let pay_cancel_port = port.clone();
    let pay_cancel = use_resource(move || {
        let p = pay_cancel_port.clone();
        async move {
            match pay_cancel_act.read().clone() {
                Some((payment, version, _, _, _, _)) => {
                    p.cancel_payment(&payment, version).await?;
                    Ok(Some(()))
                }
                None => Ok(None),
            }
        }
    });
    let mut pay_retry_email = use_signal(String::new);
    let mut pay_cancel_ask = use_signal(|| None::<String>);
    let mut split_pick = use_signal(|| None::<String>);
    let mut split_qty = use_signal(|| 1000_i64);
    let mut add_product = use_signal(|| String::new());
    let mut add_note = use_signal(|| String::new());
    let mut add_qty = use_signal(|| 1000_i64);
    let mut add_discount = use_signal(|| String::new());
    let mut add_msg = use_signal(|| None::<String>);
    let mut ret_advance = use_signal(String::new);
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
        View::Ready(Some(found)) if front_desk_ticket_ok(found, &id) => Some(found.clone()),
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
    let pay_held_now = pay_act.read().clone();
    let paid_now = pay_success_current(
        matches!(view((*got_pay).as_ref()), View::Ready(Some(()))),
        pay_held_now.as_ref(),
        ready.as_ref(),
    );
    let pay_error = match view((*got_pay).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let got_tender_pay = tender_pay.read();
    let tender_held_now = tender_act.read().clone();
    let tender_held_pay = tender_held_now.as_ref().map(|held| (held.0, held.2, held.3));
    let tender_paid_now = pay_success_current(
        matches!(view((*got_tender_pay).as_ref()), View::Ready(Some(()))),
        tender_held_pay.as_ref(),
        ready.as_ref(),
    );
    let tender_error = match view((*got_tender_pay).as_ref()) {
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
    let tender_uncertain_now =
        tender_act.read().is_some() && tender_error.as_ref().is_some_and(uncertain);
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
    let got_pendings = pendings.read();
    let pendings_page: Option<PendingPage> = match view((*got_pendings).as_ref()) {
        View::Ready(page) => Some(page.clone()),
        _ => None,
    };
    let got_transfer = transfer_done.read();
    let transfer_now = matches!(view((*got_transfer).as_ref()), View::Ready(Some(())));
    let transfer_error = match view((*got_transfer).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let transfer_uncertain_now =
        transfer_act.read().is_some() && transfer_error.as_ref().is_some_and(uncertain);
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
    let got_discount = discount_done.read();
    let discount_now = matches!(view((*got_discount).as_ref()), View::Ready(Some(())));
    let discount_error = match view((*got_discount).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let discount_uncertain_now =
        discount_act.read().is_some() && discount_error.as_ref().is_some_and(uncertain);
    let got_approve = approve_done.read();
    let approved_now = matches!(view((*got_approve).as_ref()), View::Ready(Some(())));
    let approve_error = match view((*got_approve).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let approve_uncertain_now =
        approve_act.read().is_some() && approve_error.as_ref().is_some_and(uncertain);
    let got_split = split_done.read();
    let split_created = match view((*got_split).as_ref()) {
        View::Ready(Some(created)) => Some(created.clone()),
        _ => None,
    };
    let split_now = split_created.is_some();
    let split_error = match view((*got_split).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let split_uncertain_now =
        split_act.read().is_some() && split_error.as_ref().is_some_and(uncertain);
    let got_merge = merge_done.read();
    let merge_now = matches!(view((*got_merge).as_ref()), View::Ready(Some(())));
    let merge_error = match view((*got_merge).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let merge_uncertain_now =
        merge_act.read().is_some() && merge_error.as_ref().is_some_and(uncertain);
    let got_cust = cust_done.read();
    let cust_now = matches!(view((*got_cust).as_ref()), View::Ready(Some(())));
    let cust_error = match view((*got_cust).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let cust_uncertain_now =
        cust_act.read().is_some() && cust_error.as_ref().is_some_and(uncertain);
    let got_cust_search = cust_search.read();
    let cust_search_error = match view((*got_cust_search).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let cust_hits: Vec<CustomerHit> = match view((*got_cust_search).as_ref()) {
        View::Ready(Some(hits)) => hits.clone(),
        _ => Vec::new(),
    };
    let cust_search_searched =
        cust_search_act.read().is_some() && matches!(view((*got_cust_search).as_ref()), View::Ready(Some(_)));
    let cust_search_busy = cust_search_act.read().is_some() && (*got_cust_search).is_none();
    let got_cust_create = cust_create_done.read();
    let cust_create_now = matches!(view((*got_cust_create).as_ref()), View::Ready(Some(_)));
    let cust_create_error = match view((*got_cust_create).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let cust_create_uncertain_now =
        cust_create_act.read().is_some() && cust_create_error.as_ref().is_some_and(uncertain);
    let got_pay_retry = pay_retry.read();
    let pay_retry_now = matches!(view((*got_pay_retry).as_ref()), View::Ready(Some(())));
    let pay_retry_error = match view((*got_pay_retry).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let pay_retry_uncertain_now =
        pay_retry_act.read().is_some() && pay_retry_error.as_ref().is_some_and(uncertain);
    let got_pay_cancel = pay_cancel.read();
    let pay_cancel_now = matches!(view((*got_pay_cancel).as_ref()), View::Ready(Some(())));
    let pay_cancel_error = match view((*got_pay_cancel).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let pay_cancel_uncertain_now =
        pay_cancel_act.read().is_some() && pay_cancel_error.as_ref().is_some_and(uncertain);
    let pay_retry_draft = pay_retry_email.read().clone();
    let cust_query_value = cust_query.read().clone();
    let cust_name_value = cust_name.read().clone();
    let cust_phone_value = cust_phone.read().clone();
    let cust_email_value = cust_email.read().clone();
    let cust_line1_value = cust_line1.read().clone();
    let cust_city_value = cust_city.read().clone();
    let cust_postal_value = cust_postal.read().clone();
    let got_bills = bills.read();
    let bills_known = matches!(view((*got_bills).as_ref()), View::Ready(_));
    let bill_rows: Vec<Sale> = match view((*got_bills).as_ref()) {
        View::Ready(rows) => rows.clone(),
        _ => Vec::new(),
    };
    let checkout_locked = payment_outcome_unknown(pay_uncertain_now, tender_uncertain_now)
        || done_uncertain_now
        || hold_uncertain_now
        || add_uncertain_now
        || cancel_uncertain_now
        || guests_uncertain_now
        || move_uncertain_now
        || discount_uncertain_now
        || approve_uncertain_now
        || split_uncertain_now
        || merge_uncertain_now
        || cust_uncertain_now
        || cust_create_uncertain_now
        || pay_retry_uncertain_now
        || pay_cancel_uncertain_now
        || transfer_uncertain_now;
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
    let outstanding_opt = ready.as_ref().and_then(outstanding_minor);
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
    let advance_sale = ready
        .as_ref()
        .map(|found| found.sale.state == "payment_pending")
        .unwrap_or(false);
    let ret_advance_value = ret_advance.read().clone();
    let ret_advance_minor = advance_refund_minor(&ret_advance_value);
    let ret_advance_ok = ready
        .as_ref()
        .map(|found| advance_refund_ready(found, ret_advance_minor))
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
                && paid_opt.is_some_and(|value| value > 0)
                && reason_ok
                && payout_ok
                && !return_blocked
                && !ret_uncertain_now
                && ((completed_sale && !picked.is_empty())
                    || (advance_sale && ret_advance_ok))
        })
        .unwrap_or(false);
    let ret_amount_minor = if advance_sale {
        ret_advance_minor.unwrap_or(0)
    } else {
        0
    };
    let any_returnable = ready
        .as_ref()
        .map(|found| found.lines.iter().any(|line| returnable_milli(line) > 0))
        .unwrap_or(false);
    let add_product_value = add_product.read().clone();
    let add_note_value = add_note.read().clone();
    let add_qty_value = *add_qty.read();
    let add_discount_value = add_discount.read().clone();
    let add_discount_amount = add_discount_minor(&add_discount_value);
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
                && add_discount_amount.is_some()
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
    let discount_text_value = discount_text.read().clone();
    let discount_amount = minor_from_text(&discount_text_value);
    let can_discount = ready
        .as_ref()
        .map(|found| {
            discount_ready(found, discount_amount)
                && !dirty
                && !discount_uncertain_now
                && !approve_uncertain_now
        })
        .unwrap_or(false);
    let approve_text_value = approve_text.read().clone();
    let can_discount_approve = ready
        .as_ref()
        .map(|found| {
            discount_approve_ready(found, &approve_text_value)
                && !dirty
                && !approve_uncertain_now
                && !discount_uncertain_now
        })
        .unwrap_or(false);
    let split_pick_value = split_pick.read().clone();
    let split_line = ready.as_ref().and_then(|found| {
        split_pick_value
            .as_ref()
            .and_then(|line_id| found.lines.iter().find(|line| line.id == *line_id).cloned())
    });
    let split_qty_value = *split_qty.read();
    let split_qty_now = split_line
        .as_ref()
        .map(|line| split_qty_value.min(line.quantity_milli))
        .unwrap_or(split_qty_value);
    let split_line_qty = split_line
        .as_ref()
        .map(|line| line.quantity_milli)
        .unwrap_or(0);
    let can_split = ready
        .as_ref()
        .map(|found| {
            split_line.as_ref().is_some_and(|line| {
                split_line_ready(found, line, split_qty_now)
            }) && !dirty
                && !split_uncertain_now
                && !merge_uncertain_now
                && !cust_uncertain_now
        })
        .unwrap_or(false);
    let merge_pick_value = merge_pick.read().clone();
    let merge_options: Vec<Sale> = ready
        .as_ref()
        .map(|found| {
            merge_candidates(&bill_rows, &found.sale.id)
                .into_iter()
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let can_merge = ready
        .as_ref()
        .map(|found| {
            merge_ready(found, merge_pick_value.as_deref())
                && !dirty
                && !merge_uncertain_now
                && !split_uncertain_now
                && !cust_uncertain_now
        })
        .unwrap_or(false);
    let cust_text_value = cust_text.read().clone();
    let can_customer = ready
        .as_ref()
        .map(|found| {
            customer_ready(found, Some(cust_text_value.trim()))
                && party_ok(&cust_text_value)
                && !dirty
                && !cust_uncertain_now
                && !split_uncertain_now
                && !merge_uncertain_now
        })
        .unwrap_or(false);
    let can_cust_clear = ready
        .as_ref()
        .map(|found| {
            customer_ready(found, None)
                && !dirty
                && !cust_uncertain_now
                && !split_uncertain_now
                && !merge_uncertain_now
        })
        .unwrap_or(false);
    let cust_new_input = customer_create_input(
        &cust_name_value,
        &cust_phone_value,
        &cust_email_value,
        &cust_line1_value,
        &cust_city_value,
        &cust_postal_value,
    );
    let can_cust_create = ready
        .as_ref()
        .map(|found| {
            customer_create_ready(found, cust_new_input.as_ref())
                && !dirty
                && !cust_uncertain_now
                && !cust_create_uncertain_now
                && !split_uncertain_now
                && !merge_uncertain_now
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
        .filter(|found| found.sale.state == "completed")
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
    let pay_rows: Vec<(Pay, Option<PayIdentity>)> = ready
        .as_ref()
        .map(|found| {
            found
                .payments
                .iter()
                .filter(|pay| {
                    pay_action_eligible(pay)
                        || (pay.method == "transfer" && pay.state == "pending")
                })
                .map(|pay| (pay.clone(), pay_identity(pay)))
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
    } else if pay_retry_now {
        pay_retry_done_text()
    } else if pay_cancel_now {
        pay_cancel_done_text()
    } else if transfer_now {
        transfer_cancel_done_text()
    } else if reviewed_now {
        refund_review_done_text(rev_approve_now)
    } else if ret_confirmed_now {
        "Return requested."
    } else if added_now {
        "Line added."
    } else if guests_now {
        "Guests updated."
    } else if discount_now {
        discount_done_text()
    } else if approved_now {
        discount_approve_done_text()
    } else if split_now {
        split_done_text()
    } else if merge_now {
        merge_done_text()
    } else if cust_now {
        customer_done_text()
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
        || (tender_act.read().is_some() && tender_pay.pending())
        || (rm_act.read().is_some() && (*got_rm).is_none())
        || (hold_act.read().is_some() && (*got_hold).is_none())
        || (rev_act.read().is_some() && (*got_rev).is_none())
        || (add_act.read().is_some() && (*got_add).is_none())
        || (cancel_act.read().is_some() && (*got_cancel).is_none())
        || (guests_act.read().is_some() && (*got_guests).is_none())
        || (move_act.read().is_some() && (*got_move).is_none())
        || (discount_act.read().is_some() && (*got_discount).is_none())
        || (approve_act.read().is_some() && (*got_approve).is_none())
        || (split_act.read().is_some() && (*got_split).is_none())
        || (merge_act.read().is_some() && (*got_merge).is_none())
        || (cust_act.read().is_some() && (*got_cust).is_none())
        || (cust_create_act.read().is_some() && (*got_cust_create).is_none())
        || (pay_retry_act.read().is_some() && (*got_pay_retry).is_none())
        || (pay_cancel_act.read().is_some() && (*got_pay_cancel).is_none())
        || (transfer_act.read().is_some() && (*got_transfer).is_none())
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
    let retry_tender = Callback::new(move |_: ()| {
        let mut r = tender_pay;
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
    let retry_discount = Callback::new(move |_: ()| {
        let mut r = discount_done;
        r.restart();
    });
    let retry_discount_approve = Callback::new(move |_: ()| {
        let mut r = approve_done;
        r.restart();
    });
    let retry_split = Callback::new(move |_: ()| {
        let mut r = split_done;
        r.restart();
    });
    let retry_merge = Callback::new(move |_: ()| {
        let mut r = merge_done;
        r.restart();
    });
    let retry_cust = Callback::new(move |_: ()| {
        let mut r = cust_done;
        r.restart();
    });
    let retry_cust_search = Callback::new(move |_: ()| {
        let mut r = cust_search;
        r.restart();
    });
    let retry_cust_create = Callback::new(move |_: ()| {
        let mut r = cust_create_done;
        r.restart();
    });
    let retry_pay_retry = Callback::new(move |_: ()| {
        let mut r = pay_retry;
        r.restart();
    });
    let retry_pay_cancel = Callback::new(move |_: ()| {
        let mut r = pay_cancel;
        r.restart();
    });
    let retry_transfer = Callback::new(move |_: ()| {
        let mut r = transfer_done;
        r.restart();
    });
    let refresh_payments = Callback::new(move |_: ()| {
        let mut r = ticket;
        r.restart();
        let mut r = pendings;
        r.restart();
    });
    let reload_line = saved_line.clone();
    let rm_line = removed_line.clone();
    let ret_keep = ret_locked;
    let qty_keep = qty_uncertain_now;
    let done_keep = done_uncertain_now;
    let pay_keep = pay_uncertain_now;
    let tender_keep = tender_uncertain_now;
    let rm_keep = rm_uncertain_now;
    let hold_keep = hold_uncertain_now;
    let rev_keep = rev_uncertain_now;
    let add_keep = add_uncertain_now;
    let cancel_keep = cancel_uncertain_now;
    let guests_keep = guests_uncertain_now;
    let move_keep = move_uncertain_now;
    let discount_keep = discount_uncertain_now;
    let approve_keep = approve_uncertain_now;
    let split_keep = split_uncertain_now;
    let merge_keep = merge_uncertain_now;
    let cust_keep = cust_uncertain_now;
    let cust_create_keep = cust_create_uncertain_now;
    let pay_retry_keep = pay_retry_uncertain_now;
    let pay_cancel_keep = pay_cancel_uncertain_now;
    let transfer_keep = transfer_uncertain_now;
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
        if !tender_keep {
            tender_act.set(None);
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
            add_discount.set(String::new());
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
        if !discount_keep {
            discount_act.set(None);
            discount_text.set(String::new());
        }
        if !approve_keep {
            approve_act.set(None);
            approve_text.set(String::new());
        }
        if !split_keep {
            split_act.set(None);
            split_pick.set(None);
            split_qty.set(1000);
        }
        if !merge_keep {
            merge_act.set(None);
            merge_pick.set(None);
            merge_ask.set(None);
        }
        if !cust_keep {
            cust_act.set(None);
            cust_text.set(String::new());
            cust_search_act.set(None);
            cust_query.set(String::new());
        }
        if !cust_create_keep {
            cust_create_act.set(None);
            cust_name.set(String::new());
            cust_phone.set(String::new());
            cust_email.set(String::new());
            cust_line1.set(String::new());
            cust_city.set(String::new());
            cust_postal.set(String::new());
        }
        if !pay_retry_keep {
            pay_retry_act.set(None);
            pay_retry_email.set(String::new());
        }
        if !pay_cancel_keep {
            pay_cancel_act.set(None);
        }
        if !transfer_keep {
            transfer_act.set(None);
        }
        transfer_ask.set(None);
        pay_cancel_ask.set(None);
        cancel_ask.set(false);
        rev_ask.set(None);
        rev_target.set(None);
        rev_reason.set(String::new());
        recovered.set(None);
        rm_ask.set(None);
        if !ret_keep {
            ret_act.set(None);
            ret_advance.set(String::new());
            ret_sel.set(Vec::new());
            ret_reason.set(String::new());
            ret_shift.set(None);
            ret_note.set(None);
        }
        let mut r = ticket;
        r.restart();
        let mut r = seats;
        r.restart();
        let mut r = bills;
        r.restart();
        let mut r = pendings;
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
            ret_advance.set(String::new());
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
        let tender_held = tender_act.read().clone();
        if let Some(held) = tender_held {
            if tender_landed(&fresh, &held) {
                tender_act.set(None);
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
                add_discount.set(String::new());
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
        let held = discount_act.read().clone();
        if let Some(held) = held {
            if discount_landed(&fresh, &held) {
                discount_act.set(None);
                discount_text.set(String::new());
                recovered.set(Some(discount_done_text()));
            }
        }
        let held = approve_act.read().clone();
        if let Some(held) = held {
            if discount_approve_landed(&fresh, &held) {
                approve_act.set(None);
                approve_text.set(String::new());
                recovered.set(Some(discount_approve_done_text()));
            }
        }
        let held = split_act.read().clone();
        if let Some(held) = held {
            if split_landed(&fresh, &held) {
                split_act.set(None);
                split_pick.set(None);
                split_qty.set(1000);
                recovered.set(Some(split_done_text()));
            }
        }
        let held = merge_act.read().clone();
        if let Some(held) = held {
            if merge_landed(&fresh, &held) {
                merge_act.set(None);
                merge_pick.set(None);
                merge_ask.set(None);
                recovered.set(Some(merge_done_text()));
            }
        }
        let held = cust_act.read().clone();
        if let Some(held) = held {
            if customer_landed(&fresh, &held) {
                cust_act.set(None);
                cust_text.set(String::new());
                cust_search_act.set(None);
                cust_query.set(String::new());
                recovered.set(Some(customer_done_text()));
            }
        }
        let held = pay_retry_act.read().clone();
        if let Some(held) = held {
            if pay_retry_landed(&fresh, &held) {
                pay_retry_act.set(None);
                pay_retry_email.set(String::new());
                recovered.set(Some(pay_retry_done_text()));
            }
        }
        let held = pay_cancel_act.read().clone();
        if let Some(held) = held {
            if pay_cancel_landed(&fresh, &held) {
                pay_cancel_act.set(None);
                pay_cancel_ask.set(None);
                recovered.set(Some(pay_cancel_done_text()));
            }
        }
        let held = transfer_act.read().clone();
        if let Some(held) = held {
            if let Some(Ok(page)) = (*pendings.read()).as_ref() {
                if transfer_cancel_landed(&fresh, page, &held) {
                    transfer_act.set(None);
                    transfer_ask.set(None);
                    recovered.set(Some(transfer_cancel_done_text()));
                }
            }
        }
    });
    use_effect(move || {
        let fresh = match (*ticket.read()).as_ref() {
            Some(Ok(Some(found))) => found.clone(),
            _ => return,
        };
        if cust_create_act.read().is_none() {
            return;
        }
        let created = match (*cust_create_done.read()).as_ref() {
            Some(Ok(Some(created))) => created.clone(),
            _ => return,
        };
        cust_create_act.set(None);
        cust_name.set(String::new());
        cust_phone.set(String::new());
        cust_email.set(String::new());
        cust_line1.set(String::new());
        cust_city.set(String::new());
        cust_postal.set(String::new());
        cust_text.set(created.clone());
        recovered.set(None);
        if customer_ready(&fresh, Some(&created)) {
            cust_act.set(Some((Some(created), fresh.version)));
        }
    });
    rsx! {
        section { class: "pos-card", aria_label: if !front || ready.is_some() { "Cashier ticket" } else { "Sale" },
            if !front || ready.is_some() {
                h2 { class: "pos-h2", "Cashier ticket" }
            }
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
                        "Refresh receipt timeline"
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
                        span { "Line discount" }
                        input {
                            class: "pos-input",
                            type: "text",
                            value: "{add_discount_value}",
                            placeholder: "0.00",
                            aria_label: "Line discount",
                            disabled: !found.can_sell || busy || add_uncertain_now,
                            oninput: move |evt| {
                                add_discount.set(evt.value());
                                add_msg.set(None);
                            },
                        }
                    }
                    if !add_discount_value.trim().is_empty() && add_discount_amount.is_none() {
                        p { class: "pos-muted", "Enter an amount with at most two decimal places." }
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
                            let Some(discount) = add_discount_minor(&add_discount.read()) else {
                                return;
                            };
                            add_act.set(Some((product, add_qty_value, discount, version, note, add_before.clone())));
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
                section { class: "pos-ready", aria_label: "Bill discount",
                    h3 { class: "pos-h3", "Bill discount" }
                    if !found.can_sell {
                        p { class: "pos-muted", "Your role cannot change the bill discount on this ticket." }
                    }
                    if dirty {
                        p { class: "pos-muted", "Save the quantity change first." }
                    }
                    div { class: "pos-field",
                        span { "Bill discount" }
                        input {
                            class: "pos-input",
                            type: "text",
                            value: "{discount_text_value}",
                            placeholder: "0.00",
                            aria_label: "Bill discount",
                            disabled: !found.can_sell || busy || discount_uncertain_now || approve_uncertain_now,
                            oninput: move |evt| {
                                discount_text.set(evt.value());
                                recovered.set(None);
                            },
                        }
                    }
                    if !discount_text_value.trim().is_empty() && discount_amount.is_none() {
                        p { class: "pos-muted", "Enter an amount with at most two decimal places." }
                    }
                    if let Some(error) = &discount_error {
                        {fail_block(error, retry_or_refresh(error, retry_discount, refresh_ticket.clone()))}
                    }
                    if discount_uncertain_now {
                        p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same bill discount once — it will not apply it twice. Refresh the status to check whether it landed; the bill discount stays locked until the outcome is known." }
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            onclick: move |_| refresh_ticket.call(()),
                            "Refresh status"
                        }
                    }
                    if can_discount && !discount_now && !discount_uncertain_now {
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            disabled: busy,
                            aria_label: "Apply bill discount",
                            onclick: move |_| {
                                let Some(amount) = minor_from_text(&discount_text.read()) else {
                                    return;
                                };
                                recovered.set(None);
                                discount_act.set(Some((amount, version)));
                            },
                            "Apply discount"
                        }
                    }
                    if !found.can_approve {
                        p { class: "pos-muted", "Your role cannot approve a bill discount on this ticket. An approver with approval permission checks it here." }
                    }
                    if found.can_approve {
                        p { class: "pos-muted", "Approve discount — a different person from the cashier who set it. The server checks the discount is waiting for approval." }
                        div { class: "pos-field",
                            span { "Approval reason" }
                            input {
                                class: "pos-input",
                                type: "text",
                                value: "{approve_text_value}",
                                placeholder: "Why approve this discount?",
                                aria_label: "Discount approval reason",
                                disabled: busy || approve_uncertain_now || discount_uncertain_now,
                                oninput: move |evt| {
                                    approve_text.set(evt.value());
                                    recovered.set(None);
                                },
                            }
                        }
                        if !approve_text_value.trim().is_empty() && !discount_reason_ok(&approve_text_value) {
                            p { class: "pos-muted", "Enter a reason between 3 and 1000 characters." }
                        }
                        if let Some(error) = &approve_error {
                            {fail_block(error, retry_or_refresh(error, retry_discount_approve, refresh_ticket.clone()))}
                        }
                        if approve_uncertain_now {
                            p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same approval once — it will not approve it twice. Refresh the status to check whether it landed; the approval stays locked until the outcome is known." }
                            button {
                                class: "pos-btn pos-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh_ticket.call(()),
                                "Refresh status"
                            }
                        }
                        if can_discount_approve && !approved_now && !approve_uncertain_now {
                            button {
                                class: "pos-btn",
                                type: "button",
                                disabled: busy,
                                aria_label: "Approve bill discount",
                                onclick: move |_| {
                                    let reason = approve_text.read().trim().to_owned();
                                    recovered.set(None);
                                    approve_act.set(Some((version, reason)));
                                },
                                "Approve discount"
                            }
                        }
                    }
                }
                section { class: "pos-ready", aria_label: "Customer",
                    h3 { class: "pos-h3", "Customer" }
                    if !found.can_sell {
                        p { class: "pos-muted", "Your role cannot change the customer on this ticket." }
                    }
                    if dirty {
                        p { class: "pos-muted", "Save the quantity change first." }
                    }
                    div { class: "pos-field",
                        span { "Customer reference" }
                        input {
                            class: "pos-input",
                            type: "text",
                            value: "{cust_text_value}",
                            placeholder: "Customer id",
                            aria_label: "Customer reference",
                            disabled: !found.can_sell || busy || cust_uncertain_now || split_uncertain_now || merge_uncertain_now,
                            oninput: move |evt| {
                                cust_text.set(evt.value());
                                recovered.set(None);
                            },
                        }
                    }
                    div { class: "pos-lookup",
                        input {
                            class: "pos-input",
                            type: "text",
                            value: "{cust_query_value}",
                            placeholder: "Search name, phone or email",
                            aria_label: "Search customers",
                            disabled: !found.can_sell || busy || cust_uncertain_now,
                            oninput: move |evt| {
                                cust_query.set(evt.value());
                                recovered.set(None);
                            },
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    let query = cust_query.read().trim().to_owned();
                                    if !cust_search_busy && customer_query_ready(&query) {
                                        cust_search_act.set(Some(query));
                                    }
                                }
                            },
                        }
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            disabled: !found.can_sell || busy || cust_search_busy || !customer_query_ready(&cust_query_value),
                            aria_label: "Search customers",
                            onclick: move |_| {
                                let query = cust_query.read().trim().to_owned();
                                if customer_query_ready(&query) {
                                    cust_search_act.set(Some(query));
                                }
                            },
                            "Search customers"
                        }
                    }
                    if let Some(error) = &cust_search_error {
                        {fail_block(error, retry_cust_search)}
                    }
                    if cust_search_searched && cust_hits.is_empty() {
                        p { class: "pos-muted", "No active customers matched. Check the name, phone or email and try again." }
                    }
                    p { class: "pos-row-title", "New customer" }
                    div { class: "pos-field",
                        span { "Name" }
                        input {
                            class: "pos-input",
                            type: "text",
                            value: "{cust_name_value}",
                            placeholder: "Customer name",
                            aria_label: "New customer name",
                            disabled: !found.can_sell || busy || cust_uncertain_now || cust_create_uncertain_now,
                            oninput: move |evt| {
                                cust_name.set(evt.value());
                                recovered.set(None);
                            },
                        }
                    }
                    div { class: "pos-field",
                        span { "Phone" }
                        input {
                            class: "pos-input",
                            type: "text",
                            value: "{cust_phone_value}",
                            placeholder: "Phone",
                            aria_label: "New customer phone",
                            disabled: !found.can_sell || busy || cust_uncertain_now || cust_create_uncertain_now,
                            oninput: move |evt| {
                                cust_phone.set(evt.value());
                                recovered.set(None);
                            },
                        }
                    }
                    div { class: "pos-field",
                        span { "Email" }
                        input {
                            class: "pos-input",
                            type: "text",
                            value: "{cust_email_value}",
                            placeholder: "Email",
                            aria_label: "New customer email",
                            disabled: !found.can_sell || busy || cust_uncertain_now || cust_create_uncertain_now,
                            oninput: move |evt| {
                                cust_email.set(evt.value());
                                recovered.set(None);
                            },
                        }
                    }
                    div { class: "pos-field",
                        span { "Address" }
                        input {
                            class: "pos-input",
                            type: "text",
                            value: "{cust_line1_value}",
                            placeholder: "Address line",
                            aria_label: "New customer address",
                            disabled: !found.can_sell || busy || cust_uncertain_now || cust_create_uncertain_now,
                            oninput: move |evt| {
                                cust_line1.set(evt.value());
                                recovered.set(None);
                            },
                        }
                    }
                    div { class: "pos-field",
                        span { "City" }
                        input {
                            class: "pos-input",
                            type: "text",
                            value: "{cust_city_value}",
                            placeholder: "City",
                            aria_label: "New customer city",
                            disabled: !found.can_sell || busy || cust_uncertain_now || cust_create_uncertain_now,
                            oninput: move |evt| {
                                cust_city.set(evt.value());
                                recovered.set(None);
                            },
                        }
                    }
                    div { class: "pos-field",
                        span { "Postal code" }
                        input {
                            class: "pos-input",
                            type: "text",
                            value: "{cust_postal_value}",
                            placeholder: "Postal code",
                            aria_label: "New customer postal code",
                            disabled: !found.can_sell || busy || cust_uncertain_now || cust_create_uncertain_now,
                            oninput: move |evt| {
                                cust_postal.set(evt.value());
                                recovered.set(None);
                            },
                        }
                    }
                    if let Some(error) = &cust_create_error {
                        {fail_block(error, retry_or_refresh(error, retry_cust_create, refresh_ticket.clone()))}
                    }
                    if cust_create_uncertain_now {
                        p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same customer creation once — it will not create it twice. Refresh the status, or search the name again, to check whether it landed; the new customer stays locked until the outcome is known." }
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            onclick: move |_| refresh_ticket.call(()),
                            "Refresh status"
                        }
                    }
                    if can_cust_create && !cust_create_now && !cust_create_uncertain_now {
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            disabled: busy,
                            aria_label: "Create customer and add to this bill",
                            onclick: move |_| {
                                if let Some(input) = customer_create_input(
                                    &cust_name.read(),
                                    &cust_phone.read(),
                                    &cust_email.read(),
                                    &cust_line1.read(),
                                    &cust_city.read(),
                                    &cust_postal.read(),
                                ) {
                                    recovered.set(None);
                                    cust_create_act.set(Some(input));
                                }
                            },
                            "Create customer"
                        }
                    }
                    div { class: "pos-rows",
                        for hit in cust_hits.clone() {
                            button {
                                key: "cust-{hit.id}",
                                class: if cust_text_value.trim() == hit.id { "pos-row pos-row-active" } else { "pos-row" },
                                aria_pressed: if cust_text_value.trim() == hit.id { "true" } else { "false" },
                                disabled: !found.can_sell || busy || cust_uncertain_now || !customer_hit_pickable(&hit),
                                onclick: move |_| {
                                    recovered.set(None);
                                    cust_search_act.set(None);
                                    cust_query.set(String::new());
                                    cust_text.set(hit.id.clone());
                                },
                                span {
                                    span { class: "pos-row-title",
                                        if hit.name.is_empty() {
                                            "{hit.id}"
                                        } else {
                                            "{hit.name}"
                                        }
                                    }
                                    span { class: "pos-row-sub", "{customer_sub(&hit)}" }
                                }
                            }
                        }
                    }
                    if !cust_text_value.trim().is_empty() && !party_ok(&cust_text_value) {
                        p { class: "pos-muted", "Enter a customer reference up to 128 characters. The server checks the customer exists." }
                    }
                    if let Some(error) = &cust_error {
                        {fail_block(error, retry_or_refresh(error, retry_cust, refresh_ticket.clone()))}
                    }
                    if cust_uncertain_now {
                        p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same customer change once — it will not apply it twice. Refresh the status to check whether it landed; the customer stays locked until the outcome is known." }
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            onclick: move |_| refresh_ticket.call(()),
                            "Refresh status"
                        }
                    }
                    if can_customer && !cust_now && !cust_uncertain_now {
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            disabled: busy,
                            aria_label: "Save customer on this bill",
                            onclick: move |_| {
                                let party = cust_text.read().trim().to_owned();
                                recovered.set(None);
                                cust_act.set(Some((Some(party), version)));
                            },
                            "Save customer"
                        }
                    }
                    if can_cust_clear && !cust_now && !cust_uncertain_now {
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            disabled: busy,
                            aria_label: "Clear customer on this bill",
                            onclick: move |_| {
                                recovered.set(None);
                                cust_act.set(Some((None, version)));
                            },
                            "Clear customer"
                        }
                    }
                }
                section { class: "pos-ready", aria_label: "Split and merge bills",
                    h3 { class: "pos-h3", "Split & merge bills" }
                    if !found.can_sell {
                        p { class: "pos-muted", "Your role cannot split or merge bills on this ticket." }
                    }
                    if dirty {
                        p { class: "pos-muted", "Save the quantity change first." }
                    }
                    p { class: "pos-row-title", "Split a line into a new bill" }
                    if found.lines.is_empty() {
                        p { class: "pos-muted", "No lines to split yet." }
                    } else {
                        div { class: "pos-rows",
                            for line in found.lines.clone() {
                                button {
                                    key: "split-line-{line.id}",
                                    class: if split_pick_value.as_ref() == Some(&line.id) { "pos-row pos-row-active" } else { "pos-row" },
                                    aria_pressed: if split_pick_value.as_ref() == Some(&line.id) { "true" } else { "false" },
                                    disabled: !found.can_sell || busy || dirty || split_uncertain_now || merge_uncertain_now || cust_uncertain_now || line.fulfillment_state == "cancelled",
                                    onclick: move |_| {
                                        recovered.set(None);
                                        split_qty.set(line.quantity_milli);
                                        split_pick.set(Some(line.id.clone()));
                                    },
                                    span {
                                        span { class: "pos-row-title",
                                            if line.name.is_empty() {
                                                "{line.id}"
                                            } else {
                                                "{line.name}"
                                            }
                                        }
                                        span { class: "pos-row-sub", "{qty_text(line.quantity_milli)} × {money(line.price_minor, &found.sale.currency)}" }
                                    }
                                }
                            }
                        }
                    }
                    if let Some(line) = &split_line {
                        div { class: "pos-field",
                            span { "Quantity to split" }
                            div { class: "pos-stepper", role: "group", aria_label: "Quantity to split",
                                button {
                                    class: "pos-step",
                                    type: "button",
                                    aria_label: "Decrease split quantity",
                                    disabled: !found.can_sell || busy || split_uncertain_now || merge_uncertain_now || cust_uncertain_now || split_qty_now <= 1000,
                                    onclick: move |_| split_qty.set((split_qty_now - 1000).max(1000)),
                                    "−"
                                }
                                span { class: "pos-qty", aria_live: "polite", "{qty_text(split_qty_now)}" }
                                button {
                                    class: "pos-step",
                                    type: "button",
                                    aria_label: "Increase split quantity",
                                    disabled: !found.can_sell || busy || split_uncertain_now || merge_uncertain_now || cust_uncertain_now || split_qty_now >= split_line_qty,
                                    onclick: move |_| split_qty.set((split_qty_now + 1000).min(split_line_qty)),
                                    "+"
                                }
                            }
                        }
                        if split_qty_now == line.quantity_milli {
                            p { class: "pos-muted", "The whole line moves to the new bill." }
                        }
                    }
                    if let Some(error) = &split_error {
                        {fail_block(error, retry_or_refresh(error, retry_split, refresh_ticket.clone()))}
                    }
                    if split_uncertain_now {
                        p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same split once — it will not split the bill twice. Refresh the status to check whether it landed; splitting stays locked until the outcome is known." }
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            onclick: move |_| refresh_ticket.call(()),
                            "Refresh status"
                        }
                    }
                    if let Some(created) = &split_created {
                        p { class: "pos-muted", "New bill {created}" }
                    }
                    if can_split && !split_now && !split_uncertain_now {
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            disabled: busy,
                            aria_label: "Split the picked line into a new bill",
                            onclick: move |_| {
                                let Some(line) = split_line.clone() else {
                                    return;
                                };
                                recovered.set(None);
                                split_act.set(Some((line.id.clone(), split_qty_now, line.quantity_milli, version)));
                            },
                            "Split line"
                        }
                    }
                    p { class: "pos-row-title", "Merge another bill into this one" }
                    p { class: "pos-muted", "Bills merge only when they share the same sales point, cash session and customer. The server checks before merging, and the other bill closes into this one." }
                    if !bills_known {
                        p { class: "pos-muted", "Loading bills…" }
                    } else if merge_options.is_empty() {
                        p { class: "pos-muted", "No other open bills to merge." }
                    } else {
                        div { class: "pos-rows",
                            for row in merge_options.clone() {
                                button {
                                    key: "merge-bill-{row.id}",
                                    class: if merge_pick_value.as_ref() == Some(&row.id) { "pos-row pos-row-active" } else { "pos-row" },
                                    aria_pressed: if merge_pick_value.as_ref() == Some(&row.id) { "true" } else { "false" },
                                    disabled: !found.can_sell || busy || dirty || merge_uncertain_now || split_uncertain_now || cust_uncertain_now,
                                    onclick: move |_| {
                                        recovered.set(None);
                                        merge_ask.set(None);
                                        merge_pick.set(Some(row.id.clone()));
                                    },
                                    span {
                                        span { class: "pos-row-title", "{row.number}" }
                                        span { class: "pos-row-sub", "{join_bits(&[&row.business_date, &row.state])} · {money(row.total_minor, &row.currency)}" }
                                    }
                                }
                            }
                        }
                    }
                    if let Some(error) = &merge_error {
                        {fail_block(error, retry_or_refresh(error, retry_merge, refresh_ticket.clone()))}
                    }
                    if merge_uncertain_now {
                        p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same merge once — it will not merge the bills twice. Refresh the status to check whether it landed; merging stays locked until the outcome is known." }
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            onclick: move |_| refresh_ticket.call(()),
                            "Refresh status"
                        }
                    }
                    if can_merge && !merge_now && !merge_uncertain_now {
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            disabled: busy,
                            aria_label: "Merge the picked bill into this sale",
                            onclick: move |_| {
                                let Some(target) = merge_pick.read().clone() else {
                                    return;
                                };
                                if merge_ask.read().as_ref() == Some(&target) {
                                    recovered.set(None);
                                    merge_act.set(Some((target, version)));
                                } else {
                                    merge_ask.set(Some(target));
                                }
                            },
                            if merge_ask.read().as_ref().is_some() && merge_ask.read().clone() == merge_pick_value { "Confirm merge into this bill" } else { "Merge bills" }
                        }
                    }
                }
                section { class: "pos-ready", aria_label: "Checkout readiness",
                    h3 { class: "pos-h3", "Checkout" }
                    p { class: "pos-muted", "Paid {money(paid, &found.sale.currency)} of {money(found.sale.total_minor, &found.sale.currency)}" }
                    if let Some(outstanding) = outstanding_opt {
                        p { class: "pos-muted", "Amount due {money(outstanding, &found.sale.currency)}" }
                    }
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
                    if let Some(error) = &pay_retry_error {
                        {fail_block(error, retry_or_refresh(error, retry_pay_retry, refresh_ticket.clone()))}
                    }
                    if pay_retry_uncertain_now {
                        p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same payment retry once — it will not queue it twice. Refresh the status to check whether it landed; payment actions stay locked until the outcome is known." }
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            onclick: move |_| refresh_ticket.call(()),
                            "Refresh status"
                        }
                    }
                    if let Some(error) = &pay_cancel_error {
                        {fail_block(error, retry_or_refresh(error, retry_pay_cancel, refresh_ticket.clone()))}
                    }
                    if pay_cancel_uncertain_now {
                        p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same payment cancellation once — it will not cancel it twice. Refresh the status to check whether it landed; payment actions stay locked until the outcome is known." }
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
                    if saved_line.is_some() || completed_now || paid_now || tender_paid_now || ret_confirmed_now || reviewed_now || removed_now || added_now || guests_now || move_now || discount_now || approved_now || split_now || merge_now || cust_now || held_now || resumed_now || cancel_now || pay_retry_now || pay_cancel_now || transfer_now || recovered.read().is_some() {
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
                    if can_pay && !paid_now && !done_uncertain_now && !payment_outcome_unknown(pay_uncertain_now, tender_uncertain_now) {
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            disabled: busy,
                            onclick: move |_| { recovered.set(None); pay_act.set(Some((version, due, paid))); },
                            "Record cash payment {money(due, &found.sale.currency)}"
                        }
                    }
                    if tender_uncertain_now {
                        if let Some(error) = &tender_error {
                            {fail_block(error, retry_or_refresh(error, retry_tender.clone(), refresh_ticket.clone()))}
                        }
                        p { class: "pos-muted", "{payment_reconcile_text()}" }
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            onclick: move |_| refresh_ticket.call(()),
                            "Refresh status"
                        }
                    }
                    if can_pay && !paid_now && !tender_paid_now && !pay_uncertain_now && !tender_uncertain_now && !done_uncertain_now {
                        p { class: "pos-muted", "Other payment methods. The server enables only configured tenders for this bill." }
                        div { class: "pos-fields",
                            for method in ["transfer", "edc", "stripe_card", "stripe_promptpay"] {
                                button {
                                    class: if tender_method.read().clone() == method { "pos-btn" } else { "pos-btn pos-btn-ghost" },
                                    type: "button",
                                    aria_pressed: if tender_method.read().clone() == method { "true" } else { "false" },
                                    disabled: busy,
                                    onclick: move |_| tender_method.set(method.to_owned()),
                                    "{receipt_method_label(method)}"
                                }
                            }
                        }
                        if matches!(tender_method.read().clone().as_str(), "transfer" | "edc") {
                            div { class: "pos-field",
                                span { "Payment reference" }
                                input {
                                    class: "pos-input",
                                    type: "text",
                                    aria_label: "Payment reference",
                                    value: "{tender_reference.read().clone()}",
                                    disabled: busy,
                                    oninput: move |evt| tender_reference.set(evt.value()),
                                }
                            }
                        }
                        if tender_method.read().clone() == "stripe_promptpay" {
                            div { class: "pos-field",
                                span { "Payer email for PromptPay" }
                                input {
                                    class: "pos-input",
                                    type: "text",
                                    aria_label: "Payer email for PromptPay",
                                    value: "{tender_email.read().clone()}",
                                    disabled: busy,
                                    oninput: move |evt| tender_email.set(evt.value()),
                                }
                            }
                        }
                        if let Some(error) = &tender_error {
                            {fail_block(error, retry_or_refresh(error, retry_tender, refresh_ticket.clone()))}
                        }
                        {
                            let tender_now = tender_method.read().clone();
                            let reference_now = tender_reference.read().clone();
                            let email_now = tender_email.read().clone();
                            rsx! {
                                button {
                                    class: "pos-btn pos-btn-ghost",
                                    type: "button",
                                    disabled: busy || !tender_ready(found, &tender_now, due, &reference_now, &email_now),
                                    onclick: move |_| {
                                        if busy || tender_pay.pending() || (tender_act.peek().is_some() && tender_error.is_none()) {
                                            return;
                                        }
                                        recovered.set(None);
                                        tender_act.set(Some((version, tender_now.clone(), due, paid, reference_now.clone(), email_now.clone())));
                                    },
                                    "Record {receipt_method_label(&tender_now)} payment {money(due, &found.sale.currency)}"
                                }
                            }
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
                        disabled: busy || done_uncertain_now || payment_outcome_unknown(pay_uncertain_now, tender_uncertain_now) || !issues.is_empty(),
                        onclick: move |_| { recovered.set(None); done_act.set(Some(version)) },
                        if found.sale.state == "completed" { "Completed" } else { "Complete sale" }
                    }
                }
                if !pay_rows.is_empty() {
                    section { class: "pos-ready", aria_label: "Existing payments",
                        h3 { class: "pos-h3", "Existing payments" }
                        if provider_posting_pending(found) {
                            p { class: "pos-muted", role: "status", "{provider_posting_pending_text()}" }
                        }
                        if !found.can_sell {
                            p { class: "pos-muted", "Your role cannot retry or cancel an existing payment." }
                        }
                        if dirty {
                            p { class: "pos-muted", "Save the quantity change first." }
                        }
                        if let Some(error) = &transfer_error {
                            {fail_block(error, retry_or_refresh(error, retry_transfer, refresh_payments.clone()))}
                        }
                        if transfer_uncertain_now {
                            p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same transfer cancellation once — it will not cancel it twice. Refresh the status to check whether it landed; payment actions stay locked until the outcome is known." }
                            button {
                                class: "pos-btn pos-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh_payments.call(()),
                                "Refresh status"
                            }
                        }
                        for (index, (pay, identity)) in pay_rows.clone().into_iter().enumerate() {
                            div { class: "pos-line", key: "{index}-{pay.method}-{pay.amount_minor}-{pay.state}",
                                div { class: "pos-line-main",
                                    span { class: "pos-row-title", "{receipt_method_label(&pay.method)}" }
                                    span { class: "pos-row-sub", "{money(pay.amount_minor, &found.sale.currency)} · {pay_state_label(&pay)}" }
                                }
                                if pay_checkout_ready(&pay) {
                                    a { class: "pos-btn pos-btn-ghost", href: "{pay.checkout_url}", target: "_blank", rel: "noreferrer", "Open Stripe checkout" }
                                }
                                if pay_qr_ready(&pay) {
                                    p { class: "pos-muted", "PromptPay QR payload: {pay.qr_data}" }
                                }
                                if pay_refresh_ready(found, &pay) {
                                    button {
                                        class: "pos-btn pos-btn-ghost",
                                        type: "button",
                                        disabled: busy || dirty,
                                        aria_label: "Refresh payment status from the server",
                                        onclick: move |_| refresh_ticket.call(()),
                                        "Refresh payment status"
                                    }
                                }
                                if let Some(identity) = &identity {
                                    if pay.method == "stripe_promptpay" && matches!(pay.state.as_str(), "requested" | "exception") {
                                        if identity.payer_email.trim().is_empty() {
                                            div { class: "pos-field",
                                                span { "Payer email for PromptPay" }
                                                input {
                                                    class: "pos-input",
                                                    type: "text",
                                                    aria_label: "Payer email for PromptPay",
                                                    value: "{pay_retry_draft}",
                                                    disabled: busy || pay_retry_uncertain_now,
                                                    oninput: move |evt| pay_retry_email.set(evt.value()),
                                                }
                                            }
                                            p { class: "pos-muted", "QR not created: enter the payer email and retry this payment." }
                                        }
                                        {
                                            let payment_id = identity.payment_id.clone();
                                            let payment_version = identity.payment_version;
                                            let stored_email = identity.payer_email.clone();
                                            let provider_id = identity.provider_id.clone();
                                            let method_now = pay.method.clone();
                                            let state_now = pay.state.clone();
                                            let amount_now = pay.amount_minor;
                                            let draft_now = pay_retry_draft.clone();
                                            let ready_retry = pay_retry_ready(found, &pay, &payment_id, payment_version, &provider_id, &stored_email, &draft_now);
                                            rsx! {
                                                button {
                                                    class: "pos-btn pos-btn-ghost",
                                                    type: "button",
                                                    disabled: busy || dirty || pay_retry_uncertain_now || !ready_retry,
                                                    onclick: move |_| {
                                                        recovered.set(None);
                                                        let email = if stored_email.trim().is_empty() {
                                                            Some(draft_now.trim().to_owned())
                                                        } else {
                                                            None
                                                        };
                                                        pay_retry_act.set(Some((payment_id.clone(), payment_version, email, method_now.clone(), amount_now, state_now.clone(), version)));
                                                    },
                                                    "Retry existing PromptPay QR"
                                                }
                                            }
                                        }
                                    }
                                    {
                                        let payment_id = identity.payment_id.clone();
                                        let payment_version = identity.payment_version;
                                        let method_now = pay.method.clone();
                                        let state_now = pay.state.clone();
                                        let amount_now = pay.amount_minor;
                                        let ready_cancel = pay_cancel_ready(found, &pay, &payment_id, payment_version);
                                        let asking = pay_cancel_ask.read().as_ref() == Some(&payment_id);
                                        let confirm_id = payment_id.clone();
                                        let ask_id = payment_id.clone();
                                        rsx! {
                                            if asking {
                                                p { class: "pos-muted", "Cancel this payment wait? This cannot be undone." }
                                                button {
                                                    class: "pos-btn",
                                                    type: "button",
                                                    disabled: busy || dirty || pay_cancel_uncertain_now || !ready_cancel,
                                                    aria_label: "Confirm cancelling this payment",
                                                    onclick: move |_| {
                                                        recovered.set(None);
                                                        pay_cancel_act.set(Some((confirm_id.clone(), payment_version, method_now.clone(), amount_now, state_now.clone(), version)));
                                                    },
                                                    "Confirm cancel payment"
                                                }
                                                button {
                                                    class: "pos-btn pos-btn-ghost",
                                                    type: "button",
                                                    disabled: busy,
                                                    onclick: move |_| pay_cancel_ask.set(None),
                                                    "Keep payment"
                                                }
                                            } else {
                                                button {
                                                    class: "pos-btn pos-btn-ghost",
                                                    type: "button",
                                                    disabled: busy || dirty || pay_cancel_uncertain_now || !ready_cancel,
                                                    aria_label: "Check result or cancel this payment",
                                                    onclick: move |_| pay_cancel_ask.set(Some(ask_id.clone())),
                                                    {pay_cancel_label(&pay)}
                                                }
                                            }
                                        }
                                    }
                                }
                                if identity.is_none() && pay_action_eligible(&pay) {
                                    span { class: "pos-row-sub", "This payment cannot be retried or cancelled here yet." }
                                }
                                if pay.method == "transfer" && pay.state == "pending" {
                                    {
                                        let target = pendings_page.as_ref().and_then(|page| transfer_cancel_target(page, found, &pay));
                                        let ready_transfer = transfer_cancel_ready(found, target);
                                        let payment_id = target.map(|item| item.id.clone()).unwrap_or_default();
                                        let payment_version = target.map(|item| item.version).unwrap_or(0);
                                        let amount_now = pay.amount_minor;
                                        let asking = !payment_id.is_empty() && transfer_ask.read().as_ref() == Some(&payment_id);
                                        let show_hint = pendings_page.is_some() && target.is_none();
                                        let confirm_id = payment_id.clone();
                                        let ask_id = payment_id.clone();
                                        rsx! {
                                            if asking {
                                                p { class: "pos-muted", "Cancel this unverified transfer reference? This cannot be undone." }
                                                button {
                                                    class: "pos-btn",
                                                    type: "button",
                                                    disabled: busy || dirty || transfer_uncertain_now || !ready_transfer,
                                                    aria_label: "Confirm cancelling this transfer",
                                                    onclick: move |_| {
                                                        recovered.set(None);
                                                        transfer_act.set(Some((confirm_id.clone(), payment_version, amount_now, version)));
                                                    },
                                                    "Confirm cancel transfer"
                                                }
                                                button {
                                                    class: "pos-btn pos-btn-ghost",
                                                    type: "button",
                                                    disabled: busy,
                                                    onclick: move |_| transfer_ask.set(None),
                                                    "Keep transfer"
                                                }
                                            }
                                            if !asking && !payment_id.is_empty() {
                                                button {
                                                    class: "pos-btn pos-btn-ghost",
                                                    type: "button",
                                                    disabled: busy || dirty || transfer_uncertain_now || !ready_transfer,
                                                    aria_label: "Cancel unverified transfer reference",
                                                    onclick: move |_| transfer_ask.set(Some(ask_id.clone())),
                                                    "Cancel unverified reference"
                                                }
                                            }
                                            if show_hint {
                                                span { class: "pos-row-sub", "This transfer reference cannot be matched yet." }
                                            }
                                        }
                                    }
                                }
                            }
                        }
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
                if room_charge_ticket_ready(found) {
                    {RoomChargeSubmitPanelWithSummary(port.clone(), String::new(), Some(found.clone()))}
                }
                if completed_sale || advance_sale {
                    section { class: "pos-ready", aria_label: "Returns",
                        h3 { class: "pos-h3", "Returns" }
                        if advance_sale && !completed_sale {
                            p { class: "pos-muted", "This bill is not completed yet, so the refund returns part of the advance already paid. Enter the amount to return. A reviewer checks the request before any money is paid back." }
                        } else {
                            p { class: "pos-muted", "Choose the items coming back. A reviewer checks the request before any money is paid back." }
                        }
                        if !found.can_sell {
                            p { class: "pos-muted", "Your role cannot request returns on this sale." }
                        }
                        if completed_sale && !any_returnable {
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
                        if advance_sale && !completed_sale {
                            div { class: "pos-field",
                                span { "Advance refund amount" }
                                input {
                                    class: "pos-input",
                                    type: "text",
                                    value: "{ret_advance_value}",
                                    placeholder: "0.00",
                                    aria_label: "Advance refund amount",
                                    disabled: !ret_editable || busy,
                                    oninput: move |evt| {
                                        ret_advance.set(evt.value());
                                        ret_note.set(None);
                                    },
                                }
                            }
                            if !ret_advance_value.trim().is_empty() && !ret_advance_ok {
                                p { class: "pos-muted", "Enter an advance amount up to what has already been paid on this bill." }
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
                                    let ret_lines = if ret_amount_minor > 0 {
                                        Vec::new()
                                    } else {
                                        picked.clone()
                                    };
                                    let held_now = ret_act.read().clone();
                                    if let Some(held) = held_now {
                                        if ret_uncertain_now
                                            || same_ret_intent(
                                                &held,
                                                version,
                                                &ret_reason_text,
                                                &ret_lines,
                                                &payout_shifted,
                                                ret_amount_minor,
                                            )
                                        {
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
                                        ret_lines,
                                        payout_shifted.clone(),
                                        nonce,
                                        ret_amount_minor,
                                    )));
                                },
                                if ret_amount_minor > 0 { "Request advance refund" } else { "Request return" }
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
    let scope = port_scope(&holding_slug, &port, "");
    rsx! {
        for (port, holding_slug) in [(port, holding_slug)] {
            SaleListBodyView { key: "{scope}", port: TicketPort(port), holding_slug: holding_slug }
        }
    }
}

#[component]
fn SaleListBodyView(port: TicketPort, holding_slug: String) -> Element {
    SaleListBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn SaleListBody(port: Arc<dyn PosPort>, holding_slug: String) -> Element {
    let scope_now = port_scope(&holding_slug, &port, "");
    let mut held = use_signal(|| (port.clone(), scope_now.clone()));
    let list = use_resource(move || {
        async move {
            let p = held.read().clone().0;
            p.list_sales(None).await
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut lookup_text = use_signal(|| String::new());
    let mut lookup_act = use_signal(|| None::<String>);
    let lookup = use_resource(move || {
        async move {
            let query_now = lookup_act.read().clone();
            let p = held.read().clone().0;
            match query_now {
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
    let shifts = use_resource(move || {
        async move {
            let p = held.read().clone().0;
            p.list_shifts().await
        }
    });
    let mut create_act =
        use_signal(|| None::<(String, i64, String, Option<String>, String, Option<String>)>);
    let created = use_resource(move || {
        async move {
            let act_now = create_act.read().clone();
            let p = held.read().clone().0;
            match act_now {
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
    let seats = use_resource(move || {
        async move {
            let p = held.read().clone().0;
            p.list_tables().await
        }
    });
    let mut create_shift = use_signal(|| None::<String>);
    let mut create_guests = use_signal(|| "1".to_owned());
    let mut create_mode = use_signal(|| "retail".to_owned());
    let mut create_currency = use_signal(|| String::new());
    let mut create_table = use_signal(|| None::<String>);
    let mut create_msg = use_signal(|| None::<String>);
    let mut create_notice = use_signal(|| false);
    let held_now = held.read().clone();
    if held_now.1 != scope_now || !Arc::ptr_eq(&held_now.0, &port) {
        held.set((port.clone(), scope_now.clone()));
        picked.set(None);
        lookup_act.set(None);
        create_act.set(None);
        create_msg.set(None);
        create_table.set(None);
        create_shift.set(None);
        create_notice.set(false);
    }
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
    let lookup_value = lookup_text.read().clone();
    let lookup_act_value = lookup_act.read().clone();
    let lookup_busy = lookup_pending(lookup_act_value.as_deref(), lookup.pending());
    let lookup_live = lookup_current(&lookup_value, lookup_act_value.as_deref());
    let lookup_found = match view((*got_lookup).as_ref()) {
        View::Ready(Some(id)) if lookup_live => Some(id.clone()),
        _ => None,
    };
    let lookup_missing =
        lookup_live && matches!(view((*got_lookup).as_ref()), View::Ready(None));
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
    let ticket_shown_now = ticket_shown(shifts_error.as_ref(), list_error.as_ref());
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
    let create_busy = create_held && created.pending();
    let create_locked = create_locked(create_held, create_error.as_ref(), created_now);
    let create_notice_now = *create_notice.read();
    let want = picked.read().clone().or(lookup_found).or(created_id);
    let ticket_scope = port_scope("", &port, want.as_deref().unwrap_or(""));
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
            create_notice.set(false);
        }
        let mut r = list;
        r.restart();
        let mut r = shifts;
        r.restart();
    });
    let retry_shifts_safe = if shifts_error.as_ref().is_some_and(revoked) {
        reload_sales.clone()
    } else {
        retry_shifts
    };
    let retry_list_safe = if list_error.as_ref().is_some_and(revoked) {
        reload_sales.clone()
    } else {
        retry_list
    };
    let retry_created_safe = match &create_error {
        Some(error) => retry_or_refresh(error, retry_created, reload_sales.clone()),
        None => retry_created,
    };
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
            create_notice.set(true);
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
                    {fail_block(error, retry_shifts_safe)}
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
                    {fail_block(error, retry_created_safe)}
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
                if created_now || create_notice_now {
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
                                || created.pending()
                                || (held.0 == shift_id
                                    && held.1 == guests
                                    && held.2 == mode
                                    && held.3 == currency
                                    && held.5 == table)
                            {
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
                        create_notice.set(false);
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
                        disabled: lookup_busy,
                        oninput: move |evt| lookup_text.set(evt.value()),
                        onkeydown: move |event| {
                            if event.key() == Key::Named(NamedKey::Enter) {
                                let query = lookup_text.read().trim().to_owned();
                                if !lookup_busy && lookup_ready(&query) {
                                    picked.set(None);
                                    lookup_act.set(Some(query));
                                }
                            }
                        },
                    }
                    button {
                        class: "pos-btn pos-btn-ghost",
                        type: "button",
                        disabled: lookup_busy || !lookup_ready(&lookup_value),
                        onclick: move |_| {
                            let query = lookup_text.read().trim().to_owned();
                            if !lookup_busy && lookup_ready(&query) {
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
                    {fail_block(error, retry_list_safe)}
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
            if ticket_shown_now {
                if let Some(id) = &want {
                    div { key: "{ticket_scope}",
                        CashTicketView { port: TicketPort(port.clone()), id: id.clone() }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn SaleRecord(port: Arc<dyn PosPort>, holding_slug: String, id: String) -> Element {
    sale_record(port, holding_slug, id, false)
}

fn sale_record(port: Arc<dyn PosPort>, holding_slug: String, id: String, front: bool) -> Element {
    let scope = port_scope(&holding_slug, &port, &id);
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("Sale", &holding_slug)}
            for (port, id) in [(port, id)] {
                CashTicketView { key: "{scope}", port: TicketPort(port), id: id, front: Some(front) }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ShiftList(port: Arc<dyn PosPort>, holding_slug: String) -> Element {
    let scope = port_scope(&holding_slug, &port, "");
    rsx! { ShiftListBodyView { key: "{scope}", port: TicketPort(port), holding_slug: holding_slug } }
}

#[component]
fn ShiftListBodyView(port: TicketPort, holding_slug: String) -> Element {
    ShiftListBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn ShiftListBody(port: Arc<dyn PosPort>, holding_slug: String) -> Element {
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
    let mut close_act = use_signal(|| None::<(ShiftAct, i64, Vec<(i64, i64)>)>);
    let third = port.clone();
    let closed = use_resource(move || {
        let p = third.clone();
        async move {
            match close_act.read().clone() {
                Some(((id, version), counted, denominations)) => {
                    p.close_shift(&id, version, counted, &denominations).await?;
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
    let mut denom_on = use_signal(|| false);
    let mut denom_texts = use_signal(|| vec![String::new(); SHIFT_DENOMINATIONS.len()]);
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
    let by_denomination = denom_on.read().clone();
    let denom_values = denom_texts.read().clone();
    let denom_counts = if by_denomination {
        denomination_counts(&denom_values)
    } else {
        None
    };
    let counted_minor = if by_denomination {
        denom_counts
            .as_ref()
            .and_then(|counts| denomination_total(counts))
    } else {
        minor_from_text(&counted_value)
    };
    let close_denominations = denom_counts.clone().unwrap_or_default();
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
    let close_held_id = close_act.read().clone().map(|(held, _, _)| held.0);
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
        if matches!((*closed.read()).as_ref(), Some(Ok(Some(()))))
            && close_act.read().is_some()
        {
            close_act.set(None);
            counted_text.set(String::new());
            denom_texts.set(vec![String::new(); SHIFT_DENOMINATIONS.len()]);
            recovered.set(Some(shift_done_text("close").to_owned()));
            let mut r = list;
            r.restart();
        }
        let fresh = match (*list.read()).as_ref() {
            Some(Ok(page)) => page.clone(),
            _ => return,
        };
        let close_held = (*close_act.read()).clone();
        if let Some((held, _counted, _denominations)) = close_held {
            if shift_act_landed(&fresh, &held) {
                close_act.set(None);
                counted_text.set(String::new());
                denom_texts.set(vec![String::new(); SHIFT_DENOMINATIONS.len()]);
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
                            p { class: "pos-muted", "Expected cash {money(shift_cash_expected(shift), \"\")}" }
                            if let Some(counted) = counted_minor {
                                p { class: "pos-muted", "Variance {money(shift_variance_preview(shift, counted), \"\")} · {shift_discrepancy_label(shift_variance_preview(shift, counted))}" }
                            }
                            div { class: "pos-field",
                                span { "Counted cash" }
                                label { class: "pos-check",
                                    input {
                                        r#type: "checkbox",
                                        checked: by_denomination,
                                        disabled: busy_any || close_uncertain_now,
                                        aria_label: "Count by denomination",
                                        onclick: move |_| {
                                            let now = *denom_on.read();
                                            denom_on.set(!now);
                                        },
                                    }
                                    "Count by denomination"
                                }
                            }
                            if by_denomination {
                                div { class: "pos-rows",
                                    for (index, denomination) in SHIFT_DENOMINATIONS.iter().enumerate() {
                                        div { class: "pos-field", key: "denom-{denomination}",
                                            span { "{money(*denomination, \"\")}" }
                                            input {
                                                class: "pos-input",
                                                type: "text",
                                                value: "{denom_values[index]}",
                                                placeholder: "0",
                                                aria_label: "Count {money(*denomination, \"\")}",
                                                disabled: busy_any || close_uncertain_now,
                                                oninput: move |evt| {
                                                    let mut texts = denom_texts.read().clone();
                                                    texts[index] = evt.value();
                                                    denom_texts.set(texts);
                                                },
                                            }
                                        }
                                    }
                                }
                                if counted_minor.is_some() {
                                    p { class: "pos-muted", "Counted total {money(counted_minor.unwrap_or(0), \"\")}" }
                                }
                                if denom_counts.is_none() {
                                    p { class: "pos-muted", "Review the denomination counts." }
                                }
                            }
                            if !by_denomination {
                                div { class: "pos-field",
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
                            }
                            button {
                                class: "pos-btn",
                                type: "button",
                                disabled: !can_close_now || busy_any || close_uncertain_now,
                                aria_label: "Close cash session {id}",
                                onclick: move |_| {
                                    if let (Some(shift_id), Some(counted)) = (close_shift_id.clone(), counted_minor) {
                                        recovered.set(None);
                                        close_act.set(Some((
                                            (shift_id, selected_version),
                                            counted,
                                            close_denominations.clone(),
                                        )));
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
    let scope = port_scope(&holding_slug, &port, &id);
    rsx! {
        for (port, holding_slug, id) in [(port, holding_slug, id)] {
            ShiftRecordBodyView { key: "{scope}", port: TicketPort(port), holding_slug: holding_slug, id: id }
        }
    }
}

#[component]
fn ShiftRecordBodyView(port: TicketPort, holding_slug: String, id: String) -> Element {
    ShiftRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn ShiftRecordBody(port: Arc<dyn PosPort>, holding_slug: String, id: String) -> Element {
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
                    View::Ready(Some(shift)) if front_desk_shift_ok(shift, &id) => shift_detail(shift),
                    View::Ready(Some(_)) => not_found("Shift not found"),
                    View::Ready(None) => not_found("Shift not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn KitchenList(port: Arc<dyn PosPort>, holding_slug: String) -> Element {
    let scope = port_scope(&holding_slug, &port, "");
    rsx! { KitchenListBodyView { key: "{scope}", port: TicketPort(port), holding_slug: holding_slug } }
}

#[component]
fn KitchenListBodyView(port: TicketPort, holding_slug: String) -> Element {
    KitchenListBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn KitchenListBody(port: Arc<dyn PosPort>, holding_slug: String) -> Element {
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
    let scope = port_scope(&holding_slug, &port, "");
    rsx! {
        for (port, holding_slug) in [(port, holding_slug)] {
            HistoryListBodyView { key: "{scope}", port: TicketPort(port), holding_slug: holding_slug }
        }
    }
}

#[component]
fn HistoryListBodyView(port: TicketPort, holding_slug: String) -> Element {
    HistoryListBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn HistoryListBody(port: Arc<dyn PosPort>, holding_slug: String) -> Element {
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
            let query_now = lookup_act.read().clone();
            match query_now {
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
    let lookup_value = lookup_text.read().clone();
    let lookup_act_value = lookup_act.read().clone();
    let lookup_busy = lookup_pending(lookup_act_value.as_deref(), lookup.pending());
    let lookup_live = lookup_current(&lookup_value, lookup_act_value.as_deref());
    let lookup_found = match view((*got_lookup).as_ref()) {
        View::Ready(Some(id)) if lookup_live => Some(id.clone()),
        _ => None,
    };
    let lookup_missing =
        lookup_live && matches!(view((*got_lookup).as_ref()), View::Ready(None));
    let want = picked.read().clone().or(lookup_found);
    let ticket_scope = port_scope("", &port, want.as_deref().unwrap_or(""));
    let ticket_shown_now = ticket_shown(None, list_error.as_ref());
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
                        disabled: lookup_busy,
                        oninput: move |evt| lookup_text.set(evt.value()),
                        onkeydown: move |event| {
                            if event.key() == Key::Named(NamedKey::Enter) {
                                let query = lookup_text.read().trim().to_owned();
                                if !lookup_busy && lookup_ready(&query) {
                                    picked.set(None);
                                    lookup_act.set(Some(query));
                                }
                            }
                        },
                    }
                    button {
                        class: "pos-btn pos-btn-ghost",
                        type: "button",
                        disabled: lookup_busy || !lookup_ready(&lookup_value),
                        onclick: move |_| {
                            let query = lookup_text.read().trim().to_owned();
                            if !lookup_busy && lookup_ready(&query) {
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
            if ticket_shown_now {
                if let Some(id) = &want {
                    div { key: "{ticket_scope}",
                        CashTicketView { port: TicketPort(port.clone()), id: id.clone() }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn DayCloseList(port: Arc<dyn PosPort>, holding_slug: String) -> Element {
    let scope = port_scope(&holding_slug, &port, "");
    rsx! { DayCloseListBodyView { key: "{scope}", port: TicketPort(port), holding_slug: holding_slug } }
}

#[component]
fn DayCloseListBodyView(port: TicketPort, holding_slug: String) -> Element {
    DayCloseListBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn DayCloseListBody(port: Arc<dyn PosPort>, holding_slug: String) -> Element {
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
    let scope = port_scope(&holding_slug, &port, "");
    rsx! { SettingsListBodyView { key: "{scope}", port: TicketPort(port), holding_slug: holding_slug } }
}

#[component]
fn SettingsListBodyView(port: TicketPort, holding_slug: String) -> Element {
    SettingsListBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn SettingsListBody(port: Arc<dyn PosPort>, holding_slug: String) -> Element {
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
    let mut setup_act = use_signal(|| None::<SetupAct>);
    let ninth = port.clone();
    let setup_save = use_resource(move || {
        let p = ninth.clone();
        async move {
            match setup_act.read().clone() {
                Some(save) => p.save_settings(&save).await.map(Some),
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
    let mut setup_currency = use_signal(String::new);
    let mut setup_timezone = use_signal(|| "Asia/Bangkok".to_owned());
    let mut setup_discount = use_signal(String::new);
    let mut setup_enabled = use_signal(|| true);
    let mut setup_accounts = use_signal(|| {
        SETTINGS_ACCOUNT_KEYS
            .iter()
            .map(|key| (key.to_string(), String::new()))
            .collect::<Vec<(String, String)>>()
    });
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
    let got_setup = setup_save.read();
    let setup_error = match view((*got_setup).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let setup_done = matches!(view((*got_setup).as_ref()), View::Ready(Some(_)));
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
    let setup_uncertain_now =
        setup_act.read().is_some() && setup_error.as_ref().is_some_and(uncertain);
    let busy = (reg_act.read().is_some() && (*got_reg).is_none())
        || (cat_act.read().is_some() && (*got_cat).is_none())
        || (table_act.read().is_some() && (*got_table).is_none())
        || (ops_act.read().is_some() && (*got_ops_save).is_none())
        || (sched_act.read().is_some() && (*got_sched).is_none())
        || (pol_act.read().is_some() && (*got_pol).is_none())
        || (setup_act.read().is_some() && (*got_setup).is_none());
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
    let setup_currency_value = setup_currency.read().clone();
    let setup_timezone_value = setup_timezone.read().clone();
    let setup_discount_value = setup_discount.read().clone();
    let setup_enabled_value = *setup_enabled.read();
    let setup_accounts_value = setup_accounts.read().clone();
    let setup_ready_now = settings_setup_ready(
        &setup_currency_value,
        &setup_discount_value,
        &setup_accounts_value,
    );
    let setup_form_now = setup_form_shown(page_ready.is_some(), page_error.as_ref());
    let setup_blocked_now = !setup_save_ready(page_ready.as_ref(), ops_ready_page.as_ref());
    let ops_version_now = ops_ready_page.as_ref().map(|page| page.version).unwrap_or(0);
    let can_configure = page_ready.as_ref().map(|page| page.can_configure).unwrap_or(false);
    let registers_empty = page_ready.as_ref().map(|page| page.registers.is_empty()).unwrap_or(false);
    let items_empty = page_ready.as_ref().map(|page| page.items.is_empty()).unwrap_or(false);
    let recovered_text = recovered.read().clone();
    let done_text = if setup_done {
        settings_done_text("settings").to_owned()
    } else if reg_done {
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
    let show_done = setup_done
        || reg_done
        || cat_done
        || table_done
        || ops_done
        || sched_done
        || pol_done
        || recovered_text.is_some();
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
    let retry_setup = Callback::new(move |_: ()| {
        let mut r = setup_save;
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
        if !setup_uncertain_now {
            setup_act.set(None);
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
        let held = (*setup_act.read()).clone();
        if let Some(held) = held {
            if settings_landed(&fresh, &held) {
                setup_act.set(None);
                recovered.set(Some(settings_done_text("settings").to_owned()));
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
                if setup_form_now {
                    p { class: "pos-muted", "POS is not configured for this company yet. Save the company POS settings to unlock sales points and selling." }
                    div { class: "pos-lookup",
                        input {
                            class: "pos-input",
                            type: "text",
                            value: "{setup_currency_value}",
                            placeholder: "Currency (THB)",
                            aria_label: "Currency",
                            disabled: busy,
                            oninput: move |evt| setup_currency.set(evt.value()),
                        }
                        input {
                            class: "pos-input",
                            type: "text",
                            value: "{setup_timezone_value}",
                            placeholder: "Timezone",
                            aria_label: "Timezone",
                            disabled: busy,
                            oninput: move |evt| setup_timezone.set(evt.value()),
                        }
                        input {
                            class: "pos-input",
                            type: "text",
                            value: "{setup_discount_value}",
                            placeholder: "Cashier discount limit (bps)",
                            aria_label: "Cashier discount limit in basis points",
                            disabled: busy,
                            oninput: move |evt| setup_discount.set(evt.value()),
                        }
                    }
                    label { class: "pos-check",
                        input {
                            r#type: "checkbox",
                            checked: setup_enabled_value,
                            disabled: busy,
                            onclick: move |_| {
                                let now = *setup_enabled.read();
                                setup_enabled.set(!now);
                            },
                        }
                        span { class: "pos-muted", "Enabled" }
                    }
                    for (role_key, role_label) in SETTINGS_ACCOUNT_ROLES {
                        div { class: "pos-lookup", key: "setup-{role_key}",
                            span { class: "pos-muted", "{role_label}" }
                            input {
                                class: "pos-input",
                                type: "text",
                                value: "{setup_accounts_value.iter().find(|(name, _)| name == role_key).map(|(_, value)| value.as_str()).unwrap_or_default()}",
                                placeholder: "Account reference",
                                aria_label: "{role_label} account",
                                disabled: busy,
                                oninput: move |evt| {
                                    let role_key = role_key.to_owned();
                                    let mut rows = setup_accounts.read().clone();
                                    if let Some(row) = rows.iter_mut().find(|(name, _)| *name == role_key) {
                                        row.1 = evt.value();
                                    }
                                    setup_accounts.set(rows);
                                },
                            }
                        }
                    }
                    button {
                        class: "pos-btn",
                        type: "button",
                        disabled: !setup_ready_now || busy || setup_uncertain_now || setup_blocked_now,
                        onclick: move |_| {
                            recovered.set(None);
                            let bps = setup_discount.read().trim().parse::<i64>().unwrap_or(0);
                            setup_act.set(Some(SettingsSave {
                                enabled: *setup_enabled.read(),
                                currency: setup_currency.read().trim().to_owned(),
                                timezone: setup_timezone.read().trim().to_owned(),
                                cashier_discount_bps: bps,
                                accounts: setup_accounts.read().iter().map(|(name, value)| (name.clone(), value.trim().to_owned())).collect(),
                                expected_version: 0,
                            }));
                        },
                        "Save POS settings"
                    }
                    if setup_blocked_now {
                        p { class: "pos-muted", "Your role cannot change POS settings." }
                    }
                    if let Some(error) = &setup_error {
                        {fail_block(error, retry_setup)}
                    }
                    if setup_uncertain_now {
                        p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same settings save once — it will not save the settings twice. Refresh the settings to check whether they landed; saving stays locked until the outcome is known." }
                    }
                    if setup_done || setup_uncertain_now {
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            onclick: move |_| refresh.call(()),
                            "Refresh settings"
                        }
                    }
                }
                if let Some(page) = &page_ready {
                    p { class: "pos-muted", "{page.currency} · {page.timezone} · settings version {page.settings_version}" }
                    for (index, text) in settings_view_texts(page).into_iter().enumerate() {
                        p { class: "pos-muted", key: "settings-view-{index}", "{text}" }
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

pub fn set_field(fields: &mut Vec<(String, String)>, key: &str, value: &str) {
    if let Some((_, current)) = fields.iter_mut().find(|(name, _)| name == key) {
        *current = value.to_owned();
    } else {
        fields.push((key.to_owned(), value.to_owned()));
    }
}

pub fn field_of(fields: &[(String, String)], key: &str) -> String {
    fields
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.clone())
        .unwrap_or_default()
}

fn trimmed_len_ok(value: &str, min: usize, max: usize) -> bool {
    let count = value.trim().chars().count();
    count >= min && count <= max
}

fn currency_ok(value: &str) -> Option<String> {
    let upper = value.trim().to_uppercase();
    if upper.chars().count() == 3 && upper.bytes().all(|byte| byte.is_ascii_uppercase()) {
        Some(upper)
    } else {
        None
    }
}

pub fn startup_kind_ok(kind: &str) -> bool {
    matches!(kind, "charts" | "accounts" | "periods" | "rates" | "mapping" | "warehouses" | "products")
}

pub fn startup_allowed(page: &StartupPage, kind: &str) -> bool {
    let pre = &page.prerequisites;
    let map = &page.mapping;
    let work = &page.workspace;
    match kind {
        "charts" => pre.available && pre.can_create_chart,
        "accounts" => pre.available && pre.can_create_account && !pre.charts.is_empty(),
        "periods" => pre.available && pre.can_create_period,
        "rates" => pre.available && pre.can_confirm_rate,
        "mapping" => {
            map.available
                && map.can_configure
                && map.configuration.is_none()
                && !map.unsupported_existing_mapping
                && !map.accounts.is_empty()
        }
        "warehouses" => work.available && work.can_create_warehouse && !work.branches.is_empty(),
        "products" => work.available && work.can_create_product,
        _ => false,
    }
}

pub fn startup_kinds(page: &StartupPage) -> Vec<&'static str> {
    ["charts", "accounts", "periods", "rates", "mapping", "warehouses", "products"]
        .into_iter()
        .filter(|kind| startup_allowed(page, kind))
        .collect()
}

pub fn startup_kind_label(kind: &str) -> &'static str {
    match kind {
        "charts" => "Create a chart",
        "accounts" => "Add an actual account",
        "periods" => "Create an open period",
        "rates" => "Confirm a manual rate",
        "mapping" => "Choose nine POS posting accounts",
        "warehouses" => "Create an actual warehouse",
        "products" => "Create an actual product or service",
        _ => "POS startup",
    }
}

pub const MAPPING_ROLES: [(&str, &str, &str, &str); 9] = [
    ("receivableAccountId", "asset", "receivable", "Receivables"),
    ("payableAccountId", "liability", "payable", "Payables"),
    ("revenueAccountId", "revenue", "none", "Revenue"),
    ("inventoryAccountId", "asset", "none", "Inventory"),
    ("clearingAccountId", "liability", "none", "Receipt clearing"),
    ("cogsAccountId", "expense", "none", "Cost of goods sold"),
    ("inputTaxAccountId", "asset", "none", "Input tax"),
    ("outputTaxAccountId", "liability", "none", "Output tax"),
    ("cashAccountId", "asset", "bank", "Bank"),
];

fn amount_text_ok(value: &str) -> bool {
    let text = value.trim();
    let (whole, frac) = match text.split_once('.') {
        Some((whole, frac)) => (whole, Some(frac)),
        None => (text, None),
    };
    !whole.is_empty()
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && frac.is_none_or(|frac| (1..=2).contains(&frac.chars().count()) && frac.bytes().all(|byte| byte.is_ascii_digit()))
}

fn rate_quote_ok(value: &str) -> bool {
    let text = value.trim();
    let (whole, frac) = match text.split_once('.') {
        Some((whole, frac)) => (whole, Some(frac)),
        None => (text, None),
    };
    (1..=20).contains(&whole.chars().count())
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && frac.is_none_or(|frac| (1..=18).contains(&frac.chars().count()) && frac.bytes().all(|byte| byte.is_ascii_digit()))
}

pub fn startup_body(page: &StartupPage, kind: &str, fields: &[(String, String)]) -> Result<JsonValue, String> {
    let get = |key: &str| field_of(fields, key);
    let pre = &page.prerequisites;
    let map = &page.mapping;
    let envelope = |context: &Option<String>| -> Result<JsonValue, String> {
        let key = context.clone().ok_or_else(|| "Review the current startup references first.".to_owned())?;
        Ok(serde_json::json!({"expectedVersion": 0, "contextKey": key}))
    };
    match kind {
        "charts" => {
            if !trimmed_len_ok(&get("name"), 1, 160) {
                return Err("Enter a chart name.".to_owned());
            }
            let currency = currency_ok(&get("baseCurrency")).ok_or_else(|| "Enter a three-letter base currency.".to_owned())?;
            if get("accountingBasis").trim().chars().count() > 40 {
                return Err("Keep the accounting basis within 40 characters.".to_owned());
            }
            let mut body = envelope(&pre.context_key)?;
            body["input"] = serde_json::json!({"name": get("name").trim(), "baseCurrency": currency, "accountingBasis": get("accountingBasis")});
            Ok(body)
        }
        "accounts" => {
            let chart_id = get("chartId");
            if !pre.charts.iter().any(|chart| chart.id == chart_id) {
                return Err("Choose an actual chart.".to_owned());
            }
            if !trimmed_len_ok(&get("code"), 1, 40) || !trimmed_len_ok(&get("name"), 1, 160) {
                return Err("Enter an account code and name.".to_owned());
            }
            let category = get("category");
            if !["asset", "liability", "equity", "revenue", "expense", "other_income", "other_expense"].contains(&category.as_str()) {
                return Err("Choose an account category.".to_owned());
            }
            let control = get("controlKind");
            if !["none", "receivable", "payable", "bank"].contains(&control.as_str()) {
                return Err("Choose a control role.".to_owned());
            }
            let currency = currency_ok(&get("currency")).ok_or_else(|| "Enter a three-letter account currency.".to_owned())?;
            let mut body = envelope(&pre.context_key)?;
            body["input"] = serde_json::json!({"chartId": chart_id, "code": get("code").trim(), "name": get("name").trim(), "category": category, "currency": currency, "controlKind": control, "isControl": control != "none"});
            Ok(body)
        }
        "periods" => {
            if !trimmed_len_ok(&get("name"), 1, 100) {
                return Err("Enter a period name.".to_owned());
            }
            let start = get("startDate");
            let end = get("endDate");
            if !day_date_ok(&start) || !day_date_ok(&end) || start.trim() > end.trim() {
                return Err("Use a valid period range.".to_owned());
            }
            let mut body = envelope(&pre.context_key)?;
            body["input"] = serde_json::json!({"name": get("name").trim(), "startDate": start.trim(), "endDate": end.trim()});
            Ok(body)
        }
        "rates" => {
            let currency = currency_ok(&get("currency")).ok_or_else(|| "Enter a three-letter currency.".to_owned())?;
            if currency == "USD" {
                return Err("USD has a fixed rate of 1.".to_owned());
            }
            if !day_date_ok(&get("effectiveDate")) {
                return Err("Use a valid effective date.".to_owned());
            }
            if !rate_quote_ok(&get("currencyPerUsd")) {
                return Err("Enter a positive rate per USD.".to_owned());
            }
            if get("note").trim().chars().count() > 500 {
                return Err("Keep the note within 500 characters.".to_owned());
            }
            let mut body = envelope(&pre.context_key)?;
            body["input"] = serde_json::json!({"currency": currency, "effectiveDate": get("effectiveDate").trim(), "currencyPerUsd": get("currencyPerUsd").trim(), "note": get("note").trim()});
            Ok(body)
        }
        "mapping" => {
            let chart_id = get("chartId");
            let chart = map.charts.iter().find(|chart| chart.id == chart_id).ok_or_else(|| "Choose an actual chart.".to_owned())?;
            let currency = currency_ok(&get("currency")).ok_or_else(|| "Enter a three-letter document currency.".to_owned())?;
            if currency != chart.base_currency {
                return Err("Document currency must match the chart base currency.".to_owned());
            }
            if !trimmed_len_ok(&get("reason"), 3, 1000) {
                return Err("Enter a reviewed reason of 3 to 1000 characters.".to_owned());
            }
            let mut body = envelope(&map.context_key)?;
            body["chartId"] = JsonValue::String(chart_id.clone());
            body["currency"] = JsonValue::String(currency.clone());
            body["reason"] = JsonValue::String(get("reason").trim().to_owned());
            body["expectedSalesDefaults"] = match &map.expected_sales_defaults {
                Some((id, version)) => serde_json::json!({"id": id, "version": version}),
                None => JsonValue::Null,
            };
            for (field, category, control, _) in MAPPING_ROLES {
                let account_id = get(field);
                let found = map.accounts.iter().any(|account| {
                    account.id == account_id && account.chart_id == chart_id && account.category == category && account.control_kind == control && account.currency == currency
                });
                if !found {
                    return Err(format!("Choose the actual {field} account."));
                }
                body[field] = JsonValue::String(account_id);
            }
            Ok(body)
        }
        "warehouses" => {
            let branch = get("branchId");
            if !page.workspace.branches.iter().any(|(id, _)| *id == branch) {
                return Err("Choose an actual branch.".to_owned());
            }
            if !trimmed_len_ok(&get("code"), 2, 40) || !trimmed_len_ok(&get("name"), 2, 160) {
                return Err("Enter a warehouse code and name.".to_owned());
            }
            Ok(serde_json::json!({"code": get("code").trim(), "name": get("name").trim(), "branchId": branch, "status": "active"}))
        }
        "products" => {
            if !trimmed_len_ok(&get("sku"), 2, 40) || !trimmed_len_ok(&get("name"), 2, 160) {
                return Err("Enter a product code and name.".to_owned());
            }
            let item_type = get("itemType");
            let tracking = get("trackingMode");
            if !["stock", "service"].contains(&item_type.as_str()) || !["none", "lot", "serial"].contains(&tracking.as_str()) {
                return Err("Choose the actual product type and tracking method.".to_owned());
            }
            if item_type == "service" && tracking != "none" {
                return Err("Services cannot use lot or serial tracking.".to_owned());
            }
            if !amount_text_ok(&get("price")) {
                return Err("Enter a positive price with at most two decimal places.".to_owned());
            }
            let tax_text = get("taxBps");
            let tax_ok = !tax_text.trim().is_empty()
                && tax_text.trim().bytes().all(|byte| byte.is_ascii_digit())
                && tax_text.trim().parse::<i64>().is_ok_and(|value| value <= 10000);
            if !tax_ok {
                return Err("Enter tax basis points from 0 to 10000.".to_owned());
            }
            Ok(serde_json::json!({"sku": get("sku").trim(), "name": get("name").trim(), "unit": get("unit").trim(), "itemType": item_type, "trackingMode": tracking, "price": get("price").trim(), "taxBps": tax_text.trim().parse::<i64>().unwrap_or(0), "status": "active"}))
        }
        _ => Err("Choose a startup reference to create.".to_owned()),
    }
}

pub fn startup_text_fields(kind: &str) -> Vec<(&'static str, &'static str)> {
    match kind {
        "charts" => vec![("name", "Chart name"), ("baseCurrency", "Base currency"), ("accountingBasis", "Accounting basis")],
        "accounts" => vec![("code", "Account code"), ("name", "Account name"), ("currency", "Account currency")],
        "periods" => vec![("name", "Period name"), ("startDate", "Start date"), ("endDate", "End date")],
        "rates" => vec![("currency", "Currency other than USD"), ("effectiveDate", "Effective date"), ("currencyPerUsd", "Currency per 1 USD"), ("note", "Note")],
        "mapping" => vec![("currency", "Document currency"), ("reason", "Reviewed reason")],
        "warehouses" => vec![("code", "Warehouse code"), ("name", "Warehouse name")],
        "products" => vec![("sku", "Product / service SKU"), ("name", "Product / service name"), ("unit", "Unit"), ("price", "Selling price"), ("taxBps", "Tax basis points (0 to 10000)")],
        _ => Vec::new(),
    }
}

pub fn bootstrap_setup(
    page: &StartupPage,
    register_id: Option<&str>,
    warehouse_id: Option<&str>,
    bank_account_id: Option<&str>,
    mode: &str,
    register_name: Option<&str>,
) -> Result<BootstrapSetup, String> {
    let work = &page.workspace;
    if !work.available || !work.can_bootstrap {
        return Err("POS setup is not available for this account yet.".to_owned());
    }
    if !matches!(mode, "retail" | "restaurant") {
        return Err("Review the retail setup choices.".to_owned());
    }
    let active_registers: Vec<&(String, String, bool, String)> =
        work.registers.iter().filter(|row| row.2 && row.3 == mode).collect();
    let effective_register = match register_id {
        Some(chosen) => {
            if !active_registers.iter().any(|row| row.0 == chosen) {
                return Err("Choose an active retail register in this Company".to_owned());
            }
            Some(chosen.to_owned())
        }
        None if active_registers.len() == 1 => Some(active_registers[0].0.clone()),
        None => None,
    };
    let chosen_warehouse = if effective_register.is_some() {
        None
    } else {
        if active_registers.len() > 1 {
            return Err("Choose which active retail register will use the new POS settings".to_owned());
        }
        let active_warehouses: Vec<_> =
            work.warehouses.iter().filter(|row| row.status == "active").collect();
        if active_warehouses.is_empty() {
            return Err("Add an active warehouse in Commerce before setting up POS".to_owned());
        }
        match warehouse_id {
            Some(chosen) => {
                if !active_warehouses.iter().any(|row| row.id == chosen) {
                    return Err("Choose an active warehouse in this Company".to_owned());
                }
                Some(chosen.to_owned())
            }
            None if active_warehouses.len() == 1 => Some(active_warehouses[0].id.clone()),
            None => {
                return Err("Choose the warehouse this retail register will use".to_owned());
            }
        }
    };
    let chosen_bank = match bank_account_id {
        Some(chosen) => {
            if !work.bank_accounts.iter().any(|(id, _)| id == chosen) {
                return Err("Choose an active bank account in the Commerce chart and currency".to_owned());
            }
            Some(chosen.to_owned())
        }
        None if work.bank_accounts.len() == 1 => Some(work.bank_accounts[0].0.clone()),
        None if work.bank_accounts.is_empty() => None,
        None => {
            return Err("Choose which bank account POS transfers will use".to_owned());
        }
    };
    let chosen_name = match register_name {
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() || trimmed.chars().count() > 200 {
                return Err("Review the retail setup choices.".to_owned());
            }
            Some(trimmed.to_owned())
        }
        None => None,
    };
    Ok(BootstrapSetup {
        register_id: effective_register,
        warehouse_id: chosen_warehouse,
        bank_account_id: chosen_bank,
        mode: mode.to_owned(),
        register_name: chosen_name,
    })
}

pub fn bootstrap_ready(
    page: &StartupPage,
    register_id: Option<&str>,
    warehouse_id: Option<&str>,
    bank_account_id: Option<&str>,
    mode: &str,
    register_name: Option<&str>,
) -> bool {
    bootstrap_setup(page, register_id, warehouse_id, bank_account_id, mode, register_name).is_ok()
}

pub fn bootstrap_summary(page: &StartupPage, setup: &BootstrapSetup) -> Vec<String> {
    let work = &page.workspace;
    let register = match &setup.register_id {
        Some(id) => {
            let name = work
                .registers
                .iter()
                .find(|row| row.0 == *id)
                .map_or_else(|| id.clone(), |row| row.1.clone());
            format!("Register: {name} (existing)")
        }
        None => match &setup.register_name {
            Some(name) => format!("Register: new {name}"),
            None => "Register: new register".to_owned(),
        },
    };
    let warehouse = match &setup.warehouse_id {
        Some(id) => match work.warehouses.iter().find(|row| row.id == *id) {
            Some(row) => format!("Warehouse: {} · {}", row.name, row.code),
            None => format!("Warehouse: {id}"),
        },
        None => "Warehouse: none (existing register)".to_owned(),
    };
    let bank = match &setup.bank_account_id {
        Some(id) => {
            let label = work
                .bank_accounts
                .iter()
                .find(|(seen, _)| seen == id)
                .map_or_else(|| id.clone(), |(_, label)| label.clone());
            format!("Bank account: {label}")
        }
        None => "Bank account: none".to_owned(),
    };
    vec![format!("Mode: {}", setup.mode), register, warehouse, bank]
}

#[allow(non_snake_case)]
pub fn PosStartup(port: Arc<dyn PosPort>, holding_slug: String) -> Element {
    let scope = port_scope(&holding_slug, &port, "");
    rsx! { PosStartupBodyView { key: "{scope}", port: TicketPort(port), holding_slug: holding_slug } }
}

#[component]
fn PosStartupBodyView(port: TicketPort, holding_slug: String) -> Element {
    PosStartupBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn PosStartupBody(port: Arc<dyn PosPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let startup = use_resource(move || {
        let p = first.clone();
        async move { p.get_startup().await }
    });
    let mut kind_pick = use_signal(|| None::<String>);
    let mut fields = use_signal(Vec::<(String, String)>::new);
    let mut local_error = use_signal(|| None::<String>);
    let mut act = use_signal(|| None::<(String, JsonValue)>);
    let second = port.clone();
    let created = use_resource(move || {
        let p = second.clone();
        async move {
            match act.read().clone() {
                Some((kind, body)) => p.create_startup(&kind, &body).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let mut boot_act = use_signal(|| None::<BootstrapSetup>);
    let mut boot_register = use_signal(|| None::<String>);
    let mut boot_warehouse = use_signal(|| None::<String>);
    let mut boot_bank = use_signal(|| None::<String>);
    let mut boot_mode = use_signal(|| "retail".to_owned());
    let mut boot_name = use_signal(String::new);
    let mut boot_local_error = use_signal(|| None::<String>);
    let boot_port = port.clone();
    let booted = use_resource(move || {
        let p = boot_port.clone();
        async move {
            match boot_act.read().clone() {
                Some(setup) => p.bootstrap_settings(&setup).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let got = startup.read();
    let (page_ready, page_error, page_waiting) = match view((*got).as_ref()) {
        View::Ready(page) => (Some(page.clone()), None, false),
        View::Fail(error) => (None, Some(error.clone()), false),
        View::Wait => (None, None, true),
    };
    let got_created = created.read();
    let created_error = match view((*got_created).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let created_id = match view((*got_created).as_ref()) {
        View::Ready(found) => (*found).clone(),
        _ => None,
    };
    let got_boot = booted.read();
    let boot_error = match view((*got_boot).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let boot_id = match view((*got_boot).as_ref()) {
        View::Ready(found) => (*found).clone(),
        _ => None,
    };
    let boot_uncertain_now = boot_act.read().is_some() && boot_error.as_ref().is_some_and(uncertain);
    let busy = (act.read().is_some() && created.pending())
        || (boot_act.read().is_some() && booted.pending());
    let uncertain_now = act.read().is_some() && created_error.as_ref().is_some_and(uncertain);
    let kind_now = kind_pick.read().clone().unwrap_or_default();
    let submit_kind = kind_now.clone();
    let fields_now = fields.read().clone();
    let kinds = page_ready.as_ref().map(|page| startup_kinds(page)).unwrap_or_default();
    let retry_startup = Callback::new(move |_: ()| {
        let mut r = startup;
        r.restart();
    });
    let retry_created = Callback::new(move |_: ()| {
        let mut r = created;
        r.restart();
    });
    let retry_boot = Callback::new(move |_: ()| {
        let mut r = booted;
        r.restart();
    });
    let boot_register_now = boot_register.read().clone();
    let boot_warehouse_now = boot_warehouse.read().clone();
    let boot_bank_now = boot_bank.read().clone();
    let boot_mode_now = boot_mode.read().clone();
    let boot_name_now = boot_name.read().clone();
    let boot_local_now = boot_local_error.read().clone();
    let boot_setup_now = page_ready.as_ref().and_then(|page| {
        let name = boot_name_now.trim();
        bootstrap_setup(
            page,
            boot_register_now.as_deref(),
            boot_warehouse_now.as_deref(),
            boot_bank_now.as_deref(),
            &boot_mode_now,
            (!name.is_empty()).then_some(name),
        )
        .ok()
    });
    let boot_active_registers = page_ready
        .as_ref()
        .map(|page| {
            page.workspace
                .registers
                .iter()
                .filter(|row| row.2 && row.3 == boot_mode_now)
                .count()
        })
        .unwrap_or(0);
    let boot_show_warehouse = boot_register_now.is_none() && boot_active_registers != 1;
    let boot_register_rows: Vec<(String, String)> = page_ready
        .as_ref()
        .map(|page| {
            page.workspace
                .registers
                .iter()
                .filter(|row| row.2 && row.3 == boot_mode_now)
                .map(|row| (row.0.clone(), row.1.clone()))
                .collect()
        })
        .unwrap_or_default();
    let boot_warehouse_rows: Vec<crate::port::StartupWarehouse> = page_ready
        .as_ref()
        .map(|page| {
            page.workspace
                .warehouses
                .iter()
                .filter(|row| row.status == "active")
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let reload = Callback::new(move |_: ()| {
        if !uncertain_now {
            act.set(None);
            fields.set(Vec::new());
            local_error.set(None);
        }
        if !boot_uncertain_now {
            boot_act.set(None);
            boot_local_error.set(None);
        }
        let mut r = startup;
        r.restart();
    });
    let retry_boot_safe = match &boot_error {
        Some(error) => retry_or_refresh(error, retry_boot, reload.clone()),
        None => retry_boot,
    };
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("POS startup", &holding_slug)}
            if page_waiting {
                p { class: "pos-muted", "Loading startup…" }
            }
            if let Some(error) = &page_error {
                {fail_block(error, retry_startup)}
            }
            if let Some(page) = &page_ready {
                p { class: "pos-muted", "Create missing actual references, then choose all nine posting accounts deliberately. No stock or approval is supplied automatically." }
                if !page.prerequisites.available && !page.prerequisites.unavailable_reason.is_empty() {
                    p { class: "pos-muted", "Posting references need current Company Finance authority and the POS purchase ({page.prerequisites.unavailable_reason})." }
                }
                if page.mapping.unsupported_existing_mapping {
                    p { class: "pos-muted", "The existing mapping is incompatible with POS and needs owner review. This screen cannot rebind it." }
                }
                if page.mapping.unavailable_reason == "history-requires-review" {
                    p { class: "pos-muted", "Existing history requires owner review before the initial mapping." }
                }
                if page.mapping.unavailable_reason == "sales-defaults-required" {
                    p { class: "pos-muted", "Existing sales history needs independently approved sales defaults first." }
                }
                section { class: "pos-rows", aria_label: "Startup steps",
                    for kind in kinds.clone() {
                        button {
                            class: "pos-btn",
                            type: "button",
                            disabled: busy || uncertain_now,
                            onclick: move |_| {
                                kind_pick.set(Some(kind.to_owned()));
                                fields.set(Vec::new());
                                local_error.set(None);
                            },
                            "{startup_kind_label(kind)}"
                        }
                    }
                }
                if let Some(configuration) = &page.mapping.configuration {
                    section { class: "pos-card", aria_label: "Saved mapping",
                        h3 { class: "pos-h3", "Saved mapping · read-only" }
                        for (key, value) in configuration.clone() {
                            p { class: "pos-line", "{key}: {value}" }
                        }
                    }
                }
                section { class: "pos-card", aria_label: "Reviewed periods and rates",
                    h3 { class: "pos-h3", "Reviewed periods and rates" }
                    for period in page.prerequisites.periods.clone() {
                        p { class: "pos-line", "{period.name} · {period.start_date} — {period.end_date} · {period.state}" }
                    }
                    for rate in page.prerequisites.rates.clone() {
                        p { class: "pos-line", "{rate.currency} · 1 USD = {rate.currency_per_usd} · {rate.effective_date}" }
                    }
                }
                section { class: "pos-card", aria_label: "Warehouses and products",
                    h3 { class: "pos-h3", "Continue original POS workflow" }
                    p { class: "pos-muted",
                        if page.workspace.can_bootstrap { "After accounts and a warehouse exist, set up POS below and have a different approver review accounting before a shift opens." } else { "After accounts and a warehouse exist, prepare POS in Settings and have a different approver review accounting before a shift opens." }
                    }
                    p { class: "pos-muted",
                        if page.workspace.accounting_approved { "POS accounting approved" } else if page.workspace.accounting_prepared { "Awaiting a different POS accounting approver" } else { "POS accounting not prepared yet" }
                    }
                    for warehouse in page.workspace.warehouses.clone() {
                        p { class: "pos-line", "{warehouse.name} · {warehouse.code}" }
                    }
                    for product in page.workspace.products.clone() {
                        p { class: "pos-line", "{product.name} · {product.sku} · {product.item_type}" }
                    }
                }
                if page.workspace.can_bootstrap || boot_uncertain_now {
                    section { class: "pos-card", aria_label: "POS setup",
                        h3 { class: "pos-h3", "Set up POS" }
                        p { class: "pos-muted", "Prepare POS from the actual Commerce accounts, warehouse and bank. A different approver must review accounting before a shift opens." }
                        p { class: "pos-muted", "Business mode" }
                        div { class: "pos-fields",
                            for mode in ["retail", "restaurant"] {
                                button {
                                    class: "pos-btn",
                                    type: "button",
                                    disabled: busy || boot_uncertain_now,
                                    aria_pressed: if boot_mode_now.as_str() == mode { "true" } else { "false" },
                                    onclick: move |_| {
                                        boot_mode.set(mode.to_owned());
                                        boot_register.set(None);
                                        boot_warehouse.set(None);
                                        boot_bank.set(None);
                                        boot_name.set(String::new());
                                        boot_local_error.set(None);
                                        if !boot_uncertain_now {
                                            boot_act.set(None);
                                        }
                                    },
                                    "{mode}"
                                    if boot_mode_now.as_str() == mode {
                                        " ✓"
                                    }
                                }
                            }
                        }
                        if boot_active_registers > 1 {
                            p { class: "pos-muted", "Sales point" }
                            div { class: "pos-fields",
                                for register in boot_register_rows.clone() {
                                    button {
                                        class: "pos-btn",
                                        type: "button",
                                        disabled: busy || boot_uncertain_now,
                                        aria_pressed: if boot_register_now.as_deref() == Some(register.0.as_str()) { "true" } else { "false" },
                                        onclick: move |_| {
                                            boot_register.set(Some(register.0.clone()));
                                            boot_local_error.set(None);
                                            if !boot_uncertain_now {
                                                boot_act.set(None);
                                            }
                                        },
                                        "{register.1}"
                                        if boot_register_now.as_deref() == Some(register.0.as_str()) {
                                            " ✓"
                                        }
                                    }
                                }
                            }
                        }
                        if boot_show_warehouse {
                            p { class: "pos-muted", "Warehouse" }
                            div { class: "pos-fields",
                                for warehouse in boot_warehouse_rows.clone() {
                                    button {
                                        class: "pos-btn",
                                        type: "button",
                                        disabled: busy || boot_uncertain_now,
                                        aria_pressed: if boot_warehouse_now.as_deref() == Some(warehouse.id.as_str()) { "true" } else { "false" },
                                        onclick: move |_| {
                                            boot_warehouse.set(Some(warehouse.id.clone()));
                                            boot_local_error.set(None);
                                            if !boot_uncertain_now {
                                                boot_act.set(None);
                                            }
                                        },
                                        "{warehouse.name} · {warehouse.code}"
                                        if boot_warehouse_now.as_deref() == Some(warehouse.id.as_str()) {
                                            " ✓"
                                        }
                                    }
                                }
                            }
                        }
                        if page.workspace.bank_accounts.len() > 1 {
                            p { class: "pos-muted", "Bank account" }
                            div { class: "pos-fields",
                                for bank in page.workspace.bank_accounts.clone() {
                                    button {
                                        class: "pos-btn",
                                        type: "button",
                                        disabled: busy || boot_uncertain_now,
                                        aria_pressed: if boot_bank_now.as_deref() == Some(bank.0.as_str()) { "true" } else { "false" },
                                        onclick: move |_| {
                                            boot_bank.set(Some(bank.0.clone()));
                                            boot_local_error.set(None);
                                            if !boot_uncertain_now {
                                                boot_act.set(None);
                                            }
                                        },
                                        "{bank.1}"
                                        if boot_bank_now.as_deref() == Some(bank.0.as_str()) {
                                            " ✓"
                                        }
                                    }
                                }
                            }
                        }
                        div { class: "pos-field",
                            span { "New register name" }
                            input {
                                class: "pos-input",
                                type: "text",
                                aria_label: "New register name",
                                value: "{boot_name_now}",
                                disabled: busy || boot_uncertain_now,
                                oninput: move |evt| {
                                    boot_name.set(evt.value());
                                    boot_local_error.set(None);
                                    if !boot_uncertain_now {
                                        boot_act.set(None);
                                    }
                                },
                            }
                        }
                        if let Some(message) = &boot_local_now {
                            p { class: "pos-error", role: "alert", "{message}" }
                        }
                        if let Some(error) = &boot_error {
                            {fail_block(error, retry_boot_safe)}
                        }
                        if boot_uncertain_now {
                            p { class: "pos-muted", "The connection broke before an answer arrived. Retry sends this same POS setup request once." }
                        }
                        if let Some(setup) = &boot_setup_now {
                            section { class: "pos-card", aria_label: "POS setup choices",
                                h3 { class: "pos-h3", "POS setup choices" }
                                for line in bootstrap_summary(page, setup) {
                                    p { class: "pos-line", "{line}" }
                                }
                                p { class: "pos-muted", "Check these choices before setting up POS. Set up POS creates the settings, accounts and register." }
                            }
                        }
                        {
                            let submit_page = page.clone();
                            let submit_register = boot_register_now.clone();
                            let submit_warehouse = boot_warehouse_now.clone();
                            let submit_bank = boot_bank_now.clone();
                            let submit_mode = boot_mode_now.clone();
                            let submit_name = boot_name_now.clone();
                            rsx! {
                                button {
                                    class: "pos-btn",
                                    type: "button",
                                    disabled: busy || boot_uncertain_now || boot_setup_now.is_none() || boot_id.is_some(),
                                    onclick: move |_| {
                                        let name = submit_name.trim();
                                        match bootstrap_setup(
                                            &submit_page,
                                            submit_register.as_deref(),
                                            submit_warehouse.as_deref(),
                                            submit_bank.as_deref(),
                                            &submit_mode,
                                            (!name.is_empty()).then_some(name),
                                        ) {
                                            Ok(setup) => {
                                                boot_local_error.set(None);
                                                boot_act.set(Some(setup));
                                            }
                                            Err(message) => boot_local_error.set(Some(message)),
                                        }
                                    },
                                    "Set up POS"
                                }
                            }
                        }
                        if let Some(id) = &boot_id {
                            p { class: "pos-done", role: "status", "POS is set up with register {id}. Reload status, then have a different approver review accounting before opening a shift." }
                        }
                    }
                }
                if !kind_now.is_empty() {
                    section { class: "pos-card", aria_label: "Startup form",
                        h3 { class: "pos-h3", "{startup_kind_label(&kind_now)}" }
                        if kind_now == "accounts" || kind_now == "mapping" {
                            p { class: "pos-muted", "Actual chart" }
                            div { class: "pos-fields",
                                for chart in (if kind_now == "mapping" { page.mapping.charts.clone() } else { page.prerequisites.charts.clone() }) {
                                    button {
                                        class: "pos-btn",
                                        type: "button",
                                        disabled: busy || uncertain_now,
                                        onclick: move |_| {
                                            let mut next = fields.read().clone();
                                            set_field(&mut next, "chartId", &chart.id.clone());
                                            for (field, _, _, _) in MAPPING_ROLES {
                                                set_field(&mut next, field, "");
                                            }
                                            fields.set(next);
                                        },
                                        "{chart.name} · {chart.base_currency}"
                                    }
                                }
                            }
                        }
                        if kind_now == "accounts" {
                            p { class: "pos-muted", "Account category" }
                            div { class: "pos-fields",
                                for category in ["asset", "liability", "equity", "revenue", "expense", "other_income", "other_expense"] {
                                    button {
                                        class: "pos-btn",
                                        type: "button",
                                        disabled: busy || uncertain_now,
                                        onclick: move |_| {
                                            let mut next = fields.read().clone();
                                            set_field(&mut next, "category", category);
                                            fields.set(next);
                                        },
                                        "{category}"
                                    }
                                }
                            }
                            p { class: "pos-muted", "Control role" }
                            div { class: "pos-fields",
                                for control in ["none", "receivable", "payable", "bank"] {
                                    button {
                                        class: "pos-btn",
                                        type: "button",
                                        disabled: busy || uncertain_now,
                                        onclick: move |_| {
                                            let mut next = fields.read().clone();
                                            set_field(&mut next, "controlKind", control);
                                            fields.set(next);
                                        },
                                        "{control}"
                                    }
                                }
                            }
                        }
                        if kind_now == "mapping" {
                            for (field, category, control, label) in MAPPING_ROLES {
                                p { class: "pos-muted", "{label}" }
                                div { class: "pos-fields",
                                    for account in page.mapping.accounts.iter().filter(|account| {
                                        account.chart_id == field_of(&fields_now, "chartId")
                                            && account.category == category
                                            && account.control_kind == control
                                            && account.currency == field_of(&fields_now, "currency").trim().to_uppercase()
                                    }).cloned().collect::<Vec<_>>() {
                                        button {
                                            class: "pos-btn",
                                            type: "button",
                                            disabled: busy || uncertain_now,
                                            onclick: move |_| {
                                                let mut next = fields.read().clone();
                                                set_field(&mut next, field, &account.id.clone());
                                                fields.set(next);
                                            },
                                            "{account.code} · {account.name}"
                                        }
                                    }
                                }
                            }
                        }
                        if kind_now == "warehouses" {
                            p { class: "pos-muted", "Actual branch" }
                            div { class: "pos-fields",
                                for (branch_id, branch_name) in page.workspace.branches.clone() {
                                    button {
                                        class: "pos-btn",
                                        type: "button",
                                        disabled: busy || uncertain_now,
                                        onclick: move |_| {
                                            let mut next = fields.read().clone();
                                            set_field(&mut next, "branchId", &branch_id.clone());
                                            fields.set(next);
                                        },
                                        "{branch_name}"
                                    }
                                }
                            }
                        }
                        if kind_now == "products" {
                            p { class: "pos-muted", "Item type" }
                            div { class: "pos-fields",
                                for item_type in ["service", "stock"] {
                                    button {
                                        class: "pos-btn",
                                        type: "button",
                                        disabled: busy || uncertain_now,
                                        onclick: move |_| {
                                            let mut next = fields.read().clone();
                                            set_field(&mut next, "itemType", item_type);
                                            set_field(&mut next, "trackingMode", "");
                                            fields.set(next);
                                        },
                                        "{item_type}"
                                    }
                                }
                            }
                            p { class: "pos-muted", "Tracking" }
                            div { class: "pos-fields",
                                for tracking in ["none", "lot", "serial"] {
                                    button {
                                        class: "pos-btn",
                                        type: "button",
                                        disabled: busy || uncertain_now || (field_of(&fields_now, "itemType") == "service" && tracking != "none"),
                                        onclick: move |_| {
                                            let mut next = fields.read().clone();
                                            set_field(&mut next, "trackingMode", tracking);
                                            fields.set(next);
                                        },
                                        "{tracking}"
                                    }
                                }
                            }
                        }
                        for (key, label) in startup_text_fields(&kind_now) {
                            div { class: "pos-field",
                                span { "{label}" }
                                input {
                                    class: "pos-input",
                                    type: "text",
                                    aria_label: "{label}",
                                    value: "{field_of(&fields_now, key)}",
                                    disabled: busy || uncertain_now,
                                    oninput: move |evt| {
                                        let mut next = fields.read().clone();
                                        set_field(&mut next, key, &evt.value());
                                        fields.set(next);
                                        local_error.set(None);
                                    },
                                }
                            }
                        }
                        if let Some(message) = local_error.read().clone() {
                            p { class: "pos-error", role: "alert", "{message}" }
                        }
                        if let Some(error) = &created_error {
                            {fail_block(error, retry_created)}
                        }
                        if uncertain_now {
                            p { class: "pos-muted", "The connection broke before an answer arrived. Retry sends this same startup request once." }
                        }
                        {
                            let submit_page = page.clone();
                            rsx! {
                                button {
                                    class: "pos-btn",
                                    type: "button",
                                    disabled: busy || uncertain_now,
                                    onclick: move |_| {
                                        match startup_body(&submit_page, &submit_kind, &fields.read().clone()) {
                                            Ok(body) => {
                                                local_error.set(None);
                                                act.set(Some((submit_kind.clone(), body)));
                                            }
                                            Err(message) => local_error.set(Some(message)),
                                        }
                                    },
                                    "Save reviewed prerequisite"
                                }
                            }
                        }
                    }
                }
                if let Some(id) = &created_id {
                    p { class: "pos-done", role: "status", "Saved {id}. Reload status to review the current references." }
                }
                button {
                    class: "pos-btn pos-btn-ghost",
                    type: "button",
                    disabled: busy || uncertain_now || boot_uncertain_now,
                    onclick: move |_| reload.call(()),
                    "Reload status"
                }
            }
        }
    }
}

pub fn initial_decimal_ok(value: &str, max_frac: usize) -> bool {
    let text = value.trim();
    let (whole, frac) = match text.split_once('.') {
        Some((whole, frac)) => (whole, Some(frac)),
        None => (text, None),
    };
    (1..=12).contains(&whole.chars().count())
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && frac.is_none_or(|frac| {
            !frac.is_empty() && frac.chars().count() <= max_frac && frac.bytes().all(|byte| byte.is_ascii_digit())
        })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InitLot {
    pub lot_code: String,
    pub serial_number: String,
    pub manufactured_date: String,
    pub expiry_date: String,
    pub counted_quantity: String,
    pub unit_cost: String,
}

pub fn initial_selection_ready(page: &InitialPage, warehouse: &str, product: &str, date: &str) -> bool {
    page.available
        && !page.sel_warehouse.is_empty()
        && page.sel_warehouse == warehouse
        && page.sel_product == product
        && page.sel_date == date
        && day_date_ok(date)
}

pub fn initial_create_body(
    page: &InitialPage,
    reason: &str,
    quantity: &str,
    unit_cost: &str,
    lot: Option<&InitLot>,
) -> Result<JsonValue, String> {
    let context = page.context_key.clone().ok_or_else(|| "Review the actual count sources first.".to_owned())?;
    if !page.can_prepare || page.record.is_some() {
        return Err("This count cannot be prepared now.".to_owned());
    }
    if page.sel_warehouse.is_empty() || page.sel_product.is_empty() || !day_date_ok(&page.sel_date) {
        return Err("Choose a warehouse, stock item and count date, then review sources.".to_owned());
    }
    if !trimmed_len_ok(reason, 5, 2000) {
        return Err("Enter count evidence and reason of 5 to 2000 characters.".to_owned());
    }
    let product = page.products.iter().find(|item| item.id == page.sel_product).ok_or_else(|| "Choose an actual stock item.".to_owned())?;
    let tracked = product.tracking_mode != "none";
    let line = if tracked {
        let lot = lot.ok_or_else(|| "Enter the actual lot or serial count.".to_owned())?;
        if !initial_decimal_ok(&lot.counted_quantity, 3) {
            return Err("Enter the actual counted quantity.".to_owned());
        }
        if lot.unit_cost.trim().is_empty() || !initial_decimal_ok(&lot.unit_cost, 2) {
            return Err("Enter the verified unit cost.".to_owned());
        }
        if product.tracking_mode == "serial" && lot.serial_number.trim().is_empty() {
            return Err("Enter the actual serial number.".to_owned());
        }
        if product.tracking_mode != "serial" && lot.lot_code.trim().is_empty() {
            return Err("Enter the actual lot code.".to_owned());
        }
        for date in [&lot.manufactured_date, &lot.expiry_date] {
            if !date.trim().is_empty() && !day_date_ok(date) {
                return Err("Use valid lot dates.".to_owned());
            }
        }
        let mut alloc = serde_json::json!({"countedQuantity": lot.counted_quantity.trim(), "unitCost": lot.unit_cost.trim(), "manufacturedDate": lot.manufactured_date.trim(), "expiryDate": lot.expiry_date.trim()});
        if product.tracking_mode == "lot" {
            alloc["lotCode"] = JsonValue::String(lot.lot_code.trim().to_owned());
        } else {
            alloc["serialNumber"] = JsonValue::String(lot.serial_number.trim().to_owned());
        }
        serde_json::json!({"productId": page.sel_product, "countedQuantity": lot.counted_quantity.trim(), "allocations": [alloc]})
    } else {
        if !initial_decimal_ok(quantity, 3) {
            return Err("Enter the actual counted quantity.".to_owned());
        }
        if !initial_decimal_ok(unit_cost, 2) {
            return Err("Enter the verified unit cost.".to_owned());
        }
        serde_json::json!({"productId": page.sel_product, "countedQuantity": quantity.trim(), "unitCost": unit_cost.trim(), "allocations": []})
    };
    Ok(serde_json::json!({
        "expectedVersion": 0,
        "contextKey": context,
        "input": {"warehouseId": page.sel_warehouse, "countDate": page.sel_date, "reason": reason.trim(), "lines": [line]}
    }))
}

pub fn initial_actions(record: &InitialRecord) -> Vec<&'static str> {
    let mut out = Vec::new();
    if record.can_submit { out.push("submit"); }
    if record.can_approve { out.push("approve"); }
    if record.can_post { out.push("post"); }
    if record.can_reject { out.push("reject"); }
    if record.can_cancel { out.push("cancel"); }
    out
}

pub fn initial_decision_ready(record: &InitialRecord, action: &str, reason: &str) -> bool {
    let allowed = match action {
        "submit" => record.can_submit,
        "approve" => record.can_approve,
        "post" => record.can_post,
        "reject" => record.can_reject,
        "cancel" => record.can_cancel,
        _ => return false,
    };
    allowed && (action == "submit" || trimmed_len_ok(reason, 3, 2000))
}

pub fn initial_action_label(action: &str) -> &'static str {
    match action {
        "submit" => "Submit for independent review",
        "approve" => "Approve count",
        "post" => "Review Debit/Credit and post",
        "reject" => "Reject for correction",
        "cancel" => "Cancel unposted count",
        _ => "Count decision",
    }
}

pub fn initial_done_text(action: &str) -> &'static str {
    match action {
        "submit" => "Count submitted for independent review. Reload the count to review the current step.",
        "approve" => "Count approved. Reload the count before posting.",
        "post" => "Count posted. Reload the count to review the current posting.",
        "reject" => "Count rejected for correction. Reload the count to review its current state.",
        "cancel" => "Count cancelled. Reload to confirm its current state.",
        _ => "Count saved. Reload to review the current state.",
    }
}

fn initial_record_card(record: &InitialRecord) -> Element {
    rsx! {
        section { class: "pos-card", aria_label: "Initial stock count",
            h3 { class: "pos-h3", "{record.number} · {record.status}" }
            p { class: "pos-line", "{record.warehouse_name} · {record.sku} · {record.product_name}" }
            p { class: "pos-line", "{record.counted_quantity} {record.unit} · {record.counted_value}" }
            p { class: "pos-line", "{record.count_date} · {record.reason}" }
            for lot in record.lots.clone() {
                p { class: "pos-line", "{lot_code_or_serial(&lot)}" }
            }
            if !record.journal_id.is_empty() {
                p { class: "pos-muted", "Posted journal {record.journal_id}" }
            }
            for (action, reason, actor) in record.decisions.clone() {
                p { class: "pos-line", "{action} · {actor} · {reason}" }
            }
        }
    }
}

fn lot_code_or_serial(lot: &crate::port::InitialLot) -> String {
    if !lot.lot_code.is_empty() {
        format!("{} · {} · {}", lot.lot_code, lot.counted_quantity, lot.unit_cost)
    } else {
        format!("{} · {} · {}", lot.serial_number, lot.counted_quantity, lot.unit_cost)
    }
}

#[allow(non_snake_case)]
pub fn InitialStockList(port: Arc<dyn PosPort>, holding_slug: String) -> Element {
    let scope = port_scope(&holding_slug, &port, "");
    rsx! { InitialStockListBodyView { key: "{scope}", port: TicketPort(port), holding_slug: holding_slug } }
}

#[component]
fn InitialStockListBodyView(port: TicketPort, holding_slug: String) -> Element {
    InitialStockListBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn InitialStockListBody(port: Arc<dyn PosPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let mut review_act = use_signal(|| None::<(String, String, String)>);
    let page_resource = use_resource(move || {
        let p = first.clone();
        async move {
            match review_act.read().clone() {
                Some((warehouse, product, date)) => {
                    p.get_initial_stock(Some(&warehouse), Some(&product), Some(&date)).await
                }
                None => p.get_initial_stock(None, None, None).await,
            }
        }
    });
    let mut pick_warehouse = use_signal(String::new);
    let mut pick_product = use_signal(String::new);
    let mut pick_date = use_signal(String::new);
    let mut reason_text = use_signal(String::new);
    let mut qty_text = use_signal(String::new);
    let mut cost_text = use_signal(String::new);
    let mut lot_code = use_signal(String::new);
    let mut serial_text = use_signal(String::new);
    let mut lot_qty = use_signal(String::new);
    let mut lot_cost = use_signal(String::new);
    let mut local_error = use_signal(|| None::<String>);
    let mut act = use_signal(|| None::<JsonValue>);
    let second = port.clone();
    let created = use_resource(move || {
        let p = second.clone();
        async move {
            match act.read().clone() {
                Some(body) => p.create_initial_stock(&body).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let got = page_resource.read();
    let (page_ready, page_error, page_waiting) = match view((*got).as_ref()) {
        View::Ready(page) => (Some(page.clone()), None, false),
        View::Fail(error) => (None, Some(error.clone()), false),
        View::Wait => (None, None, true),
    };
    let got_created = created.read();
    let created_error = match view((*got_created).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let created_id = match view((*got_created).as_ref()) {
        View::Ready(found) => (*found).clone(),
        _ => None,
    };
    let busy = review_act.read().is_some() && page_resource.pending()
        || act.read().is_some() && created.pending();
    let uncertain_now = act.read().is_some() && created_error.as_ref().is_some_and(uncertain);
    let warehouse_now = pick_warehouse.read().clone();
    let product_now = pick_product.read().clone();
    let date_now = pick_date.read().clone();
    let review_warehouse = warehouse_now.clone();
    let review_product = product_now.clone();
    let review_date = date_now.clone();
    let retry_page = Callback::new(move |_: ()| {
        let mut r = page_resource;
        r.restart();
    });
    let retry_created = Callback::new(move |_: ()| {
        let mut r = created;
        r.restart();
    });
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("Initial stock count", &holding_slug)}
            if page_waiting {
                p { class: "pos-muted", "Loading initial stock…" }
            }
            if let Some(error) = &page_error {
                {fail_block(error, retry_page)}
            }
            if let Some(page) = &page_ready {
                p { class: "pos-muted", "Record actual counted quantities and verified costs. An independent stock reviewer approves and posts the variance. This is not a purchase receipt." }
                if !page.available && !page.unavailable_reason.is_empty() {
                    p { class: "pos-muted", "Initial counts need POS, stock and POS posting purchases in this scope ({page.unavailable_reason})." }
                }
                if let Some(record) = &page.record {
                    {initial_record_card(record)}
                }
                if page.record.is_none() {
                    section { class: "pos-card", aria_label: "Review count sources",
                        h3 { class: "pos-h3", "Review actual sources" }
                        if page.warehouses.is_empty() {
                            p { class: "pos-muted", "No eligible warehouse exists. Prepare a real branch warehouse in POS startup." }
                        }
                        p { class: "pos-muted", "Actual warehouse" }
                        div { class: "pos-fields",
                            for warehouse in page.warehouses.clone() {
                                button {
                                    class: "pos-btn",
                                    type: "button",
                                    disabled: busy || uncertain_now,
                                    onclick: move |_| pick_warehouse.set(warehouse.id.clone()),
                                    "{warehouse.name}"
                                }
                            }
                        }
                        p { class: "pos-muted", "Stock item" }
                        div { class: "pos-fields",
                            for product in page.products.clone() {
                                button {
                                    class: "pos-btn",
                                    type: "button",
                                    disabled: busy || uncertain_now,
                                    onclick: move |_| pick_product.set(product.id.clone()),
                                    "{product.sku} · {product.name}"
                                }
                            }
                        }
                        div { class: "pos-field",
                            span { "Count date" }
                            input {
                                class: "pos-input",
                                type: "text",
                                aria_label: "Count date",
                                value: "{date_now}",
                                disabled: busy || uncertain_now,
                                oninput: move |evt| pick_date.set(evt.value()),
                            }
                        }
                        button {
                            class: "pos-btn",
                            type: "button",
                            disabled: busy || uncertain_now || warehouse_now.is_empty() || product_now.is_empty() || !day_date_ok(&date_now),
                            onclick: move |_| {
                                review_act.set(Some((review_warehouse.clone(), review_product.clone(), review_date.clone())));
                                let mut r = page_resource;
                                r.restart();
                            },
                            "Review warehouse, item, accounts and period"
                        }
                        p { class: "pos-muted",
                            if page.readiness_posting { "POS posting configured" } else { "POS posting not ready" }
                        }
                        if initial_selection_ready(page, &warehouse_now, &product_now, &date_now) || (page.sel_warehouse == warehouse_now && page.sel_product == product_now && page.sel_date == date_now && !page.sel_warehouse.is_empty()) {
                            div { class: "pos-fields",
                                div { class: "pos-field",
                                    span { "Count evidence and reason" }
                                    input {
                                        class: "pos-input",
                                        type: "text",
                                        aria_label: "Count reason",
                                        value: "{reason_text.read().clone()}",
                                        disabled: busy || uncertain_now || !page.can_prepare,
                                        oninput: move |evt| reason_text.set(evt.value()),
                                    }
                                }
                                {
                                    let tracked_mode = page.products.iter().find(|item| item.id == page.sel_product).map(|item| item.tracking_mode.clone()).unwrap_or_default();
                                    if tracked_mode == "lot" || tracked_mode == "serial" {
                                        let is_serial = tracked_mode == "serial";
                                        rsx! {
                                            div { class: "pos-field",
                                                span { if is_serial { "Serial number" } else { "Lot code" } }
                                                input {
                                                    class: "pos-input",
                                                    type: "text",
                                                    aria_label: "Lot or serial",
                                                    value: if is_serial { "{serial_text.read().clone()}" } else { "{lot_code.read().clone()}" },
                                                    disabled: busy || uncertain_now || !page.can_prepare,
                                                    oninput: move |evt| {
                                                        if is_serial { serial_text.set(evt.value()); } else { lot_code.set(evt.value()); }
                                                    },
                                                }
                                            }
                                            div { class: "pos-field",
                                                span { "Actual counted quantity" }
                                                input {
                                                    class: "pos-input",
                                                    type: "text",
                                                    aria_label: "Lot quantity",
                                                    value: "{lot_qty.read().clone()}",
                                                    disabled: busy || uncertain_now || !page.can_prepare,
                                                    oninput: move |evt| lot_qty.set(evt.value()),
                                                }
                                            }
                                            div { class: "pos-field",
                                                span { "Verified unit cost" }
                                                input {
                                                    class: "pos-input",
                                                    type: "text",
                                                    aria_label: "Lot unit cost",
                                                    value: "{lot_cost.read().clone()}",
                                                    disabled: busy || uncertain_now || !page.can_prepare,
                                                    oninput: move |evt| lot_cost.set(evt.value()),
                                                }
                                            }
                                        }
                                    } else {
                                        rsx! {
                                            div { class: "pos-field",
                                                span { "Actual counted quantity" }
                                                input {
                                                    class: "pos-input",
                                                    type: "text",
                                                    aria_label: "Counted quantity",
                                                    value: "{qty_text.read().clone()}",
                                                    disabled: busy || uncertain_now || !page.can_prepare,
                                                    oninput: move |evt| qty_text.set(evt.value()),
                                                }
                                            }
                                            div { class: "pos-field",
                                                span { "Verified unit cost" }
                                                input {
                                                    class: "pos-input",
                                                    type: "text",
                                                    aria_label: "Unit cost",
                                                    value: "{cost_text.read().clone()}",
                                                    disabled: busy || uncertain_now || !page.can_prepare,
                                                    oninput: move |evt| cost_text.set(evt.value()),
                                                }
                                            }
                                        }
                                    }
                                }
                                if let Some(message) = local_error.read().clone() {
                                    p { class: "pos-error", role: "alert", "{message}" }
                                }
                                if let Some(error) = &created_error {
                                    {fail_block(error, retry_created)}
                                }
                                {
                                    let create_page = page.clone();
                                    rsx! {
                                button {
                                    class: "pos-btn",
                                    type: "button",
                                    disabled: busy || uncertain_now || !page.can_prepare,
                                    onclick: move |_| {
                                        let page = &create_page;
                                        let tracked_mode = page.products.iter().find(|item| item.id == page.sel_product).map(|item| item.tracking_mode.clone()).unwrap_or_default();
                                        let lot = InitLot {
                                            lot_code: lot_code.read().clone(),
                                            serial_number: serial_text.read().clone(),
                                            manufactured_date: String::new(),
                                            expiry_date: String::new(),
                                            counted_quantity: lot_qty.read().clone(),
                                            unit_cost: lot_cost.read().clone(),
                                        };
                                        let result = if tracked_mode == "lot" || tracked_mode == "serial" {
                                            initial_create_body(page, &reason_text.read().clone(), "", "", Some(&lot))
                                        } else {
                                            initial_create_body(page, &reason_text.read().clone(), &qty_text.read().clone(), &cost_text.read().clone(), None)
                                        };
                                        match result {
                                            Ok(body) => {
                                                local_error.set(None);
                                                act.set(Some(body));
                                            }
                                            Err(message) => local_error.set(Some(message)),
                                        }
                                    },
                                    "Record counted quantity and verified cost"
                                }
                                    }
                                }
                            }
                        }
                    }
                }
                if let Some(id) = &created_id {
                    p { class: "pos-done", role: "status", "Saved count {id}. Open it by its id in the record screen to review or post it." }
                }
            }
        }
    }
}

pub fn flow_step_options(flow: &FlowView) -> Vec<String> {
    flow.steps
        .iter()
        .filter(|step| step.status != "recorded" && !step.candidates.is_empty())
        .map(|step| step.key.clone())
        .collect()
}

pub fn flow_candidates<'a>(flow: &'a FlowView, step_key: &str) -> Vec<&'a FlowPerson> {
    flow.steps
        .iter()
        .find(|step| step.key == step_key)
        .map(|step| step.candidates.iter().collect())
        .unwrap_or_default()
}

pub fn flow_assign_ready(flow: &FlowView, step_key: &str, user_id: &str, reason: &str) -> bool {
    flow.can_manage
        && flow_step_options(flow).iter().any(|key| key == step_key)
        && flow_candidates(flow, step_key).iter().any(|person| person.user_id == user_id)
        && trimmed_len_ok(reason, 3, 2000)
}

pub fn flow_primary_label(step: &crate::port::FlowStep) -> &str {
    if step.primary_name.is_empty() { "Unassigned" } else { &step.primary_name }
}

pub fn flow_done_text() -> &'static str {
    "Responsibility assigned for this count only. Reload the count to review the current workflow."
}

#[allow(non_snake_case)]
pub fn InitialStockRecord(port: Arc<dyn PosPort>, holding_slug: String, id: String) -> Element {
    let scope = port_scope(&holding_slug, &port, &id);
    rsx! {
        for (port, holding_slug, id) in [(port, holding_slug, id)] {
            InitialStockRecordBodyView { key: "{scope}", port: TicketPort(port), holding_slug: holding_slug, id: id }
        }
    }
}

#[component]
fn InitialStockRecordBodyView(port: TicketPort, holding_slug: String, id: String) -> Element {
    InitialStockRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn InitialStockRecordBody(port: Arc<dyn PosPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let page_resource = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_initial_record(&want).await }
    });
    let mut action_pick = use_signal(|| None::<String>);
    let mut reason_text = use_signal(String::new);
    let mut attachments_text = use_signal(String::new);
    let mut local_error = use_signal(|| None::<String>);
    let mut flow_step_pick = use_signal(|| None::<String>);
    let mut flow_user_pick = use_signal(|| None::<String>);
    let mut flow_reason = use_signal(String::new);
    let mut flow_act = use_signal(|| None::<(String, String, i64, i64, String)>);
    let mut act = use_signal(|| None::<(String, String, Vec<String>, i64)>);
    let second = port.clone();
    let decided_id = id.clone();
    let decided = use_resource(move || {
        let p = second.clone();
        let decided_id = decided_id.clone();
        async move {
            match act.read().clone() {
                Some((action, reason, attachments, version)) => {
                    p.transition_initial_stock(&decided_id, &action, version, &reason, &attachments).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let flow_port = port.clone();
    let flow_id = id.clone();
    let flow_resource = use_resource(move || {
        let p = flow_port.clone();
        let flow_id = flow_id.clone();
        async move { p.get_initial_flow(&flow_id).await }
    });
    let assign_port = port.clone();
    let assign_id = id.clone();
    let assigned = use_resource(move || {
        let p = assign_port.clone();
        let assign_id = assign_id.clone();
        async move {
            match flow_act.read().clone() {
                Some((step, user, expected_version, record_version, reason)) => {
                    p.assign_initial_flow(&assign_id, &step, &user, expected_version, record_version, &reason).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let got = page_resource.read();
    let (page_ready, page_error, page_waiting) = match view((*got).as_ref()) {
        View::Ready(page) => {
            let mut page = page.clone();
            if page.record.is_some() && !front_desk_initial_ok(&page, &id) {
                page.record = None;
            }
            (Some(page), None, false)
        }
        View::Fail(error) => (None, Some(error.clone()), false),
        View::Wait => (None, None, true),
    };
    let got_decided = decided.read();
    let decided_error = match view((*got_decided).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let decided_done = matches!(view((*got_decided).as_ref()), View::Ready(Some(())));
    let got_flow = flow_resource.read();
    let (flow_ready, flow_error) = match view((*got_flow).as_ref()) {
        View::Ready(found) => ((*found).clone(), None),
        View::Fail(error) => (None, Some(error.clone())),
        View::Wait => (None, None),
    };
    let got_assigned = assigned.read();
    let assigned_error = match view((*got_assigned).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let assigned_done = matches!(view((*got_assigned).as_ref()), View::Ready(Some(())));
    let busy = act.read().is_some() && (*got_decided).is_none()
        || flow_act.read().is_some() && (*got_assigned).is_none();
    let uncertain_now = act.read().is_some() && decided_error.as_ref().is_some_and(uncertain)
        || flow_act.read().is_some() && assigned_error.as_ref().is_some_and(uncertain);
    let action_now = action_pick.read().clone().unwrap_or_default();
    let flow_step_now = flow_step_pick.read().clone().unwrap_or_default();
    let flow_user_now = flow_user_pick.read().clone().unwrap_or_default();
    let retry_page = Callback::new(move |_: ()| {
        let mut r = page_resource;
        r.restart();
    });
    let retry_decided = Callback::new(move |_: ()| {
        let mut r = decided;
        r.restart();
    });
    let retry_flow = Callback::new(move |_: ()| {
        let mut r = flow_resource;
        r.restart();
    });
    let retry_assigned = Callback::new(move |_: ()| {
        let mut r = assigned;
        r.restart();
    });
    let reload = Callback::new(move |_: ()| {
        if !uncertain_now {
            act.set(None);
            flow_act.set(None);
            local_error.set(None);
        }
        let mut r = page_resource;
        r.restart();
        let mut r = flow_resource;
        r.restart();
    });
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("Initial stock count", &holding_slug)}
            if page_waiting {
                p { class: "pos-muted", "Loading count…" }
            }
            if let Some(error) = &page_error {
                {fail_block(error, retry_page)}
            }
            if let Some(page) = &page_ready {
                if page.record.is_none() {
                    p { class: "pos-muted", "This count is not available in the current workspace." }
                }
                if let Some(record) = &page.record {
                    {initial_record_card(record)}
                        p { class: "pos-muted", "Current-period variance only: debit Inventory and credit variance expense 5400. Review verified costs before posting." }
                        section { class: "pos-card", aria_label: "Count decision",
                            h3 { class: "pos-h3", "Submit, review or post this count" }
                            div { class: "pos-fields",
                                for action in initial_actions(record) {
                                    button {
                                        class: "pos-btn",
                                        type: "button",
                                        disabled: busy || uncertain_now,
                                        onclick: move |_| action_pick.set(Some(action.to_owned())),
                                        "{initial_action_label(action)}"
                                    }
                                }
                            }
                            if !action_now.is_empty() {
                                div { class: "pos-field",
                                    span { "Reviewed reason" }
                                    input {
                                        class: "pos-input",
                                        type: "text",
                                        aria_label: "Decision reason",
                                        value: "{reason_text.read().clone()}",
                                        disabled: busy || uncertain_now,
                                        oninput: move |evt| reason_text.set(evt.value()),
                                    }
                                }
                                if action_now == "submit" {
                                    div { class: "pos-field",
                                        span { "Evidence attachment set ids (comma separated, optional in this screen)" }
                                        input {
                                            class: "pos-input",
                                            type: "text",
                                            aria_label: "Attachment set ids",
                                            value: "{attachments_text.read().clone()}",
                                            disabled: busy || uncertain_now,
                                            oninput: move |evt| attachments_text.set(evt.value()),
                                        }
                                    }
                                }
                                if let Some(message) = local_error.read().clone() {
                                    p { class: "pos-error", role: "alert", "{message}" }
                                }
                                if let Some(error) = &decided_error {
                                    {fail_block(error, retry_decided)}
                                }
                                {
                                    let ready_record = record.clone();
                                    let ready_action = action_now.clone();
                                    rsx! {
                                        button {
                                            class: "pos-btn",
                                            type: "button",
                                            disabled: busy || uncertain_now || !initial_decision_ready(record, &action_now, &reason_text.read().clone()),
                                            onclick: move |_| {
                                                let attachments = attachments_text.read().split(',').map(|part| part.trim().to_owned()).filter(|part| !part.is_empty()).collect::<Vec<_>>();
                                                if !initial_decision_ready(&ready_record, &ready_action, &reason_text.read().clone()) {
                                                    local_error.set(Some("Enter a reviewed reason, or choose an available decision.".to_owned()));
                                                } else {
                                                    local_error.set(None);
                                                    act.set(Some((ready_action.clone(), reason_text.read().clone(), attachments, ready_record.version)));
                                                }
                                            },
                                            "{initial_action_label(&action_now)}"
                                        }
                                    }
                                }
                            }
                            if decided_done {
                                p { class: "pos-done", role: "status", "{initial_done_text(&action_now)}" }
                            }
                            button {
                                class: "pos-btn pos-btn-ghost",
                                type: "button",
                                disabled: busy || uncertain_now,
                                onclick: move |_| reload.call(()),
                                "Reload current count"
                            }
                        }
                        section { class: "pos-card", aria_label: "Count workflow",
                            h3 { class: "pos-h3", "Original workflow responsibility" }
                            if let Some(error) = &flow_error {
                                {fail_block(error, retry_flow)}
                            }
                            if let Some(flow) = &flow_ready {
                                for step in flow.steps.clone() {
                                    p { class: "pos-line", "{step.action} · {flow_primary_label(&step)} · {step.blocker}" }
                                }
                                if flow.can_manage {
                                    p { class: "pos-muted", "This count only. It does not change defaults for other counts." }
                                    div { class: "pos-fields",
                                        for step_key in flow_step_options(flow) {
                                            button {
                                                class: "pos-btn",
                                                type: "button",
                                                disabled: busy || uncertain_now,
                                                onclick: move |_| {
                                                    flow_step_pick.set(Some(step_key.clone()));
                                                    flow_user_pick.set(None);
                                                },
                                                "{step_key}"
                                            }
                                        }
                                    }
                                    if !flow_step_now.is_empty() {
                                        div { class: "pos-fields",
                                            for person in flow_candidates(flow, &flow_step_now).into_iter().cloned().collect::<Vec<_>>() {
                                                button {
                                                    class: "pos-btn",
                                                    type: "button",
                                                    disabled: busy || uncertain_now,
                                                    onclick: move |_| flow_user_pick.set(Some(person.user_id.clone())),
                                                    "{person.name} · {person.team_name}"
                                                }
                                            }
                                        }
                                        div { class: "pos-field",
                                            span { "Assignment reason" }
                                            input {
                                                class: "pos-input",
                                                type: "text",
                                                aria_label: "Assignment reason",
                                                value: "{flow_reason.read().clone()}",
                                                disabled: busy || uncertain_now,
                                                oninput: move |evt| flow_reason.set(evt.value()),
                                            }
                                        }
                                        {
                                            let assign_flow = flow.clone();
                                            let assign_step = flow_step_now.clone();
                                            let assign_user = flow_user_now.clone();
                                            rsx! {
                                                button {
                                                    class: "pos-btn",
                                                    type: "button",
                                                    disabled: busy || uncertain_now || !flow_assign_ready(flow, &flow_step_now, &flow_user_now, &flow_reason.read().clone()),
                                                    onclick: move |_| {
                                                        let reason = flow_reason.read().clone();
                                                        if flow_assign_ready(&assign_flow, &assign_step, &assign_user, &reason) {
                                                            flow_act.set(Some((assign_step.clone(), assign_user.clone(), assign_flow.version, assign_flow.record_version, reason)));
                                                        }
                                                    },
                                                    "Assign this count only"
                                                }
                                            }
                                        }
                                    }
                                }
                                if let Some(error) = &assigned_error {
                                    {fail_block(error, retry_assigned)}
                                }
                                if assigned_done {
                                    p { class: "pos-done", role: "status", "{flow_done_text()}" }
                                }
                            }
                        }
                }
            }
        }
    }
}

pub fn room_reason_ok(reason: &str) -> bool {
    trimmed_len_ok(reason, 3, 1000)
}

pub fn room_operation(row: &RoomChargeReview, approve: bool) -> Option<&'static str> {
    let allowed = if approve { row.can_approve } else { row.can_act };
    if !allowed {
        return None;
    }
    Some(match (row.stage.as_str(), approve) {
        ("pos", true) => "room_charge_reversal.approve_pos",
        ("pos", false) => "room_charge_reversal.reject_pos",
        ("pms", true) => "room_charge_reversal.approve_pms",
        ("pms", false) => "room_charge_reversal.reject_pms",
        _ => return None,
    })
}

pub fn room_rows_state(
    value: Option<&Result<Vec<RoomChargeReview>, PosError>>,
) -> (Option<Vec<RoomChargeReview>>, Option<PosError>, bool) {
    match view(value) {
        View::Ready(rows) => (Some(rows.clone()), None, false),
        View::Fail(error) => (None, Some(error.clone()), false),
        View::Wait => (None, None, true),
    }
}

pub fn room_reason_text(reasons: &HashMap<String, String>, id: &str) -> String {
    reasons.get(id).cloned().unwrap_or_default()
}

pub fn room_input_ready(row: &RoomChargeReview) -> bool {
    room_operation(row, true).is_some() || room_operation(row, false).is_some()
}

pub fn room_decision_ready(row: &RoomChargeReview, approve: bool, reason: &str, locked: bool) -> bool {
    !locked && room_operation(row, approve).is_some() && room_reason_ok(reason)
}

pub fn room_done_text(operation: &str) -> &'static str {
    match operation {
        "room_charge_reversal.approve_pos" => "POS review approved. Reload the queue for the PMS stage.",
        "room_charge_reversal.approve_pms" => "Room charge reversed. Reload the queue to confirm it left the list.",
        _ => "Review saved. Reload the queue to confirm its current state.",
    }
}

#[allow(non_snake_case)]
pub fn RoomChargeReviews(port: Arc<dyn PosPort>, holding_slug: String) -> Element {
    let scope = port_scope(&holding_slug, &port, "");
    rsx! { RoomChargeReviewsBodyView { key: "{scope}", port: TicketPort(port), holding_slug: holding_slug } }
}

#[component]
fn RoomChargeReviewsBodyView(port: TicketPort, holding_slug: String) -> Element {
    RoomChargeReviewsBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn RoomChargeReviewsBody(port: Arc<dyn PosPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let rows_resource = use_resource(move || {
        let p = first.clone();
        async move { p.list_room_charge_reviews(None).await }
    });
    let mut reasons = use_signal(HashMap::<String, String>::new);
    let mut local_error = use_signal(|| None::<String>);
    let mut act = use_signal(|| None::<(String, String, i64, String)>);
    let second = port.clone();
    let reviewed = use_resource(move || {
        let p = second.clone();
        async move {
            match act.read().clone() {
                Some((operation, id, version, reason)) => {
                    p.review_room_charge(&operation, &id, version, &reason).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let got = rows_resource.read();
    let (rows_ready, rows_error, rows_waiting) = room_rows_state((*got).as_ref());
    let got_reviewed = reviewed.read();
    let reviewed_error = match view((*got_reviewed).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let reviewed_done = matches!(view((*got_reviewed).as_ref()), View::Ready(Some(())));
    let busy = act.read().is_some() && (*got_reviewed).is_none();
    let uncertain_now = act.read().is_some() && reviewed_error.as_ref().is_some_and(uncertain);
    let act_now = act.read().clone().unwrap_or_default();
    let retry_rows = Callback::new(move |_: ()| {
        let mut r = rows_resource;
        r.restart();
    });
    let retry_reviewed = Callback::new(move |_: ()| {
        let mut r = reviewed;
        r.restart();
    });
    let reload = Callback::new(move |_: ()| {
        if !uncertain_now {
            act.set(None);
            reasons.set(HashMap::new());
            local_error.set(None);
        }
        let mut r = rows_resource;
        r.restart();
    });
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("Room-charge reversals", &holding_slug)}
            p { class: "pos-muted", "Independent POS then PMS review of room-charge reversals. Your role and the source version gate every action." }
            if rows_waiting {
                p { class: "pos-muted", "Loading room-charge reviews…" }
            }
            if let Some(error) = &rows_error {
                {fail_block(error, retry_rows)}
            }
            if let Some(rows) = &rows_ready {
                if rows.is_empty() {
                    p { class: "pos-muted", "No room-charge reversals are waiting for review." }
                }
                for row in rows.clone() {
                    section { class: "pos-card", aria_label: "Room-charge reversal",
                        h3 { class: "pos-h3", "{row.number} · {row.stage} · {money(row.amount_minor, \"\")}" }
                        p { class: "pos-line", "{row.state} · {row.reason}" }
                        if !row.sale_id.is_empty() {
                            p { class: "pos-muted", "Linked sale {row.sale_id}" }
                        }
                        if !row.requested_by.is_empty() {
                            p { class: "pos-muted", "Requested by {row.requested_by}" }
                        }
                        if !row.source_current {
                            p { class: "pos-muted", "The source sale changed since this request. Reload the queue before deciding." }
                        }
                        if !row.reason_disabled.is_empty() {
                            p { class: "pos-muted", "{row.reason_disabled}" }
                        } else {
                            p { class: "pos-muted", "Ready for review" }
                        }
                        {
                            let row_id_in = row.id.clone();
                            let row_id_a = row.id.clone();
                            let row_id_r = row.id.clone();
                            let row_version = row.version;
                            let reason_now = room_reason_text(&reasons.read(), &row.id);
                            let reason_a = reason_now.clone();
                            let reason_r = reason_now.clone();
                            let locked = busy || uncertain_now;
                            let input_ready = room_input_ready(&row);
                            let approve_ready = room_decision_ready(&row, true, &reason_a, locked);
                            let reject_ready = room_decision_ready(&row, false, &reason_r, locked);
                            let approve_op = room_operation(&row, true).map(str::to_owned);
                            let reject_op = room_operation(&row, false).map(str::to_owned);
                            rsx! {
                                div { class: "pos-field",
                                    span { "Review reason" }
                                    input {
                                        class: "pos-input",
                                        type: "text",
                                        aria_label: "Review reason",
                                        value: "{reason_now}",
                                        disabled: locked || !input_ready,
                                        oninput: move |evt| {
                                            let mut next = reasons.read().clone();
                                            next.insert(row_id_in.clone(), evt.value());
                                            reasons.set(next);
                                        },
                                    }
                                }
                                button {
                                    class: "pos-btn",
                                    type: "button",
                                    disabled: !approve_ready,
                                    onclick: move |_| {
                                        match &approve_op {
                                            Some(operation) => {
                                                local_error.set(None);
                                                act.set(Some((operation.clone(), row_id_a.clone(), row_version, reason_a.clone())));
                                            }
                                            None => local_error.set(Some("This review is not available for your role or stage.".to_owned())),
                                        }
                                    },
                                    "Approve reversal"
                                }
                                button {
                                    class: "pos-btn pos-btn-ghost",
                                    type: "button",
                                    disabled: !reject_ready,
                                    onclick: move |_| {
                                        match &reject_op {
                                            Some(operation) => {
                                                local_error.set(None);
                                                act.set(Some((operation.clone(), row_id_r.clone(), row_version, reason_r.clone())));
                                            }
                                            None => local_error.set(Some("This review is not available for your role or stage.".to_owned())),
                                        }
                                    },
                                    "Reject reversal"
                                }
                            }
                        }
                    }
                }
                if let Some(message) = local_error.read().clone() {
                    p { class: "pos-error", role: "alert", "{message}" }
                }
                if let Some(error) = &reviewed_error {
                    {fail_block(error, retry_reviewed)}
                }
                if uncertain_now {
                    p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same decision once — it will not record the review twice. Reviews stay locked until the outcome is known." }
                }
                if reviewed_done {
                    p { class: "pos-done", role: "status", "{room_done_text(&act_now.0)}" }
                }
                button {
                    class: "pos-btn pos-btn-ghost",
                    type: "button",
                    disabled: busy || uncertain_now,
                    onclick: move |_| reload.call(()),
                    "Reload queue"
                }
            }
        }
    }
}

pub fn room_submit_text_ok(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 200
        && value.chars().count() <= 200
        && !value.chars().any(char::is_control)
        && !value.chars().any(char::is_whitespace)
}

pub fn room_submit_request(
    command_id: &str,
    pair_id: &str,
    amount_text: &str,
    property_id: &str,
    stay_id: &str,
    account_id: &str,
) -> Option<RoomChargeSubmit> {
    let amount_minor = minor_from_text(amount_text).filter(|amount| *amount > 0)?;
    let fields = [command_id, pair_id, property_id, stay_id, account_id];
    if !fields.iter().all(|value| room_submit_text_ok(value)) {
        return None;
    }
    Some(RoomChargeSubmit {
        command_id: command_id.to_owned(),
        pair_id: pair_id.to_owned(),
        amount_minor,
        property_id: property_id.to_owned(),
        stay_id: stay_id.to_owned(),
        account_id: account_id.to_owned(),
    })
}

pub fn room_status_matches_cmd(status: &PairStatus, pair_id: &str, command_id: &str) -> bool {
    status.pair_id == pair_id && status.command_id == command_id
}

pub fn room_status_matches(status: &PairStatus, request: &RoomChargeSubmit) -> bool {
    room_status_matches_cmd(status, &request.pair_id, &request.command_id)
}

pub fn room_charge_operation_id(sale_id: &str, request: &RoomChargeSubmit) -> String {
    let amount = request.amount_minor.to_string();
    let parts = [
        sale_id,
        request.command_id.as_str(),
        request.pair_id.as_str(),
        amount.as_str(),
        request.property_id.as_str(),
        request.stay_id.as_str(),
        request.account_id.as_str(),
    ];
    let joined = parts.join("\u{1f}");
    let mut hash = 0xcbf29ce4_84222325u64;
    for byte in joined.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("pos-room-charge-op-{hash:016x}")
}

pub fn room_charge_sale_id(summary: Option<&Ticket>) -> Option<String> {
    summary.and_then(|ticket| {
        if room_submit_text_ok(&ticket.sale.id) {
            Some(ticket.sale.id.clone())
        } else {
            None
        }
    })
}

pub fn room_charge_pinned_operation(
    pinned: Option<&(RoomChargeSubmit, String)>,
    sale_id: Option<&str>,
    request: &RoomChargeSubmit,
) -> Option<String> {
    match pinned {
        Some((sent, operation)) if sent == request => {
            if room_submit_text_ok(operation) {
                Some(operation.clone())
            } else {
                None
            }
        }
        _ => sale_id
            .filter(|sale_id| room_submit_text_ok(sale_id))
            .map(|sale_id| room_charge_operation_id(sale_id, request)),
    }
}

pub fn room_status_command(
    request: &RoomChargeSubmit,
    reply: Option<&RoomChargeSubmitReply>,
) -> String {
    match reply {
        Some(found) if !found.command_id.is_empty() => found.command_id.clone(),
        _ => request.command_id.clone(),
    }
}

pub fn room_status_consistent(status: &PairStatus) -> bool {
    status.terminal() == status.receipt.is_some()
        && status
            .receipt
            .as_ref()
            .is_none_or(|receipt| receipt.outcome.status() == status.status)
}

pub fn room_charge_unknown(
    request: &RoomChargeSubmit,
    submit_error: Option<&PosError>,
    status: Option<&PairStatus>,
) -> bool {
    submit_error.is_some_and(uncertain)
        && !status.is_some_and(|status| {
            room_status_matches(status, request) && room_status_consistent(status)
        })
}

pub fn room_submit_can_send(busy: bool, unknown: bool, waiting: bool, done: bool, ready: bool) -> bool {
    ready && !busy && !unknown && !waiting && !done
}

pub fn room_submit_can_check(busy: bool, done: bool, pair_id: &str, command_id: &str) -> bool {
    !busy && !done && room_submit_text_ok(pair_id) && room_submit_text_ok(command_id)
}

fn room_reply_open(found: &RoomChargeSubmitReply) -> bool {
    found.held.is_some()
        || found.status == PairCommandStatus::AwaitingOutcome
        || (found.terminal() && !found.inbox_sync.is_synced())
}

fn room_status_open(found: &PairStatus) -> bool {
    found.held.is_some()
        || found.status == PairCommandStatus::AwaitingOutcome
        || (found.terminal() && !found.inbox_sync.is_synced())
}

fn room_followed<'a>(
    reply: Option<&'a RoomChargeSubmitReply>,
    status: Option<&'a PairStatus>,
) -> Option<&'a PairStatus> {
    status.filter(|found| reply.is_none_or(|seen| seen.command_id == found.command_id))
}

pub fn room_charge_unresolved(
    reply: Option<&RoomChargeSubmitReply>,
    status: Option<&PairStatus>,
) -> bool {
    if let Some(found) = room_followed(reply, status) {
        return room_status_open(found);
    }
    reply.is_some_and(room_reply_open)
}

pub fn room_charge_waiting(
    reply: Option<&RoomChargeSubmitReply>,
    status: Option<&PairStatus>,
) -> bool {
    if let Some(found) = room_followed(reply, status) {
        return found.status == PairCommandStatus::AwaitingOutcome;
    }
    reply.is_some_and(|found| found.status == PairCommandStatus::AwaitingOutcome)
}

pub fn room_charge_done(
    reply: Option<&RoomChargeSubmitReply>,
    status: Option<&PairStatus>,
) -> bool {
    if let Some(found) = room_followed(reply, status) {
        return found.terminal();
    }
    reply.is_some_and(|found| found.terminal())
}

pub fn room_charge_held(
    reply: Option<&RoomChargeSubmitReply>,
    status: Option<&PairStatus>,
) -> bool {
    if let Some(found) = room_followed(reply, status) {
        return found.held.is_some();
    }
    reply.is_some_and(|found| found.held.is_some())
}

pub fn room_charge_sync_pending(
    reply: Option<&RoomChargeSubmitReply>,
    status: Option<&PairStatus>,
) -> bool {
    if let Some(found) = room_followed(reply, status) {
        return found.terminal() && !found.inbox_sync.is_synced();
    }
    reply.is_some_and(|found| found.terminal() && !found.inbox_sync.is_synced())
}

pub fn room_submit_can_start_new(busy: bool, unknown: bool, unresolved: bool) -> bool {
    !busy && !unknown && !unresolved
}

pub fn room_charge_allowed(summary: Option<&Ticket>) -> bool {
    summary.is_some_and(|ticket| ticket.room_charge_enabled)
}

pub fn room_charge_ticket_ready(ticket: &Ticket) -> bool {
    ticket.room_charge_enabled
        && ticket.can_sell
        && ticket.version >= 1
        && matches!(ticket.sale.state.as_str(), "open" | "held")
        && !ticket.lines.is_empty()
}

pub fn room_receipt_outcome(outcome: PairReceiptOutcome) -> &'static str {
    match outcome {
        PairReceiptOutcome::Confirmed => "confirmed",
        PairReceiptOutcome::Denied => "denied",
        PairReceiptOutcome::Partial => "partial",
        PairReceiptOutcome::Conflicted => "conflicted",
    }
}

pub fn room_reply_line(reply: &RoomChargeSubmitReply) -> String {
    let mut line = format!("Status {} · payload {}", reply.status.as_str(), reply.payload_hash);
    if let Some(held) = &reply.held {
        line.push_str(&format!(" · held {held}"));
    }
    line.push_str(&format!(" · inbox {}", reply.inbox_sync.outcome.as_str()));
    if !reply.inbox_sync.is_synced() {
        line.push_str(&format!(" · {}", reply.inbox_sync.code));
    }
    if let Some(receipt) = &reply.receipt {
        line.push_str(&format!(
            " · receipt {} · recorded {}",
            room_receipt_outcome(receipt.outcome),
            receipt.recorded_at
        ));
        if let Some(reason) = &receipt.reason {
            line.push_str(&format!(" · {reason}"));
        }
    }
    line
}

pub fn room_status_line(status: &PairStatus) -> String {
    let mut line = format!("Status {} · payload {}", status.status.as_str(), status.payload_hash);
    if let Some(held) = &status.held {
        line.push_str(&format!(" · held {held}"));
    }
    line.push_str(&format!(" · inbox {}", status.inbox_sync.outcome.as_str()));
    if !status.inbox_sync.is_synced() {
        line.push_str(&format!(" · {}", status.inbox_sync.code));
    }
    if let Some(receipt) = &status.receipt {
        line.push_str(&format!(
            " · receipt {} · recorded {}",
            room_receipt_outcome(receipt.outcome),
            receipt.recorded_at
        ));
        if let Some(reason) = &receipt.reason {
            line.push_str(&format!(" · {reason}"));
        }
    }
    line
}

pub fn room_submit_done_text(status: PairCommandStatus) -> Option<&'static str> {
    match status {
        PairCommandStatus::Confirmed => Some("Room charge confirmed by the property system."),
        PairCommandStatus::Denied => Some("The property system denied this room charge."),
        PairCommandStatus::Partial => {
            Some("Only part of this room charge was recorded. Ask a supervisor before posting anything else.")
        }
        PairCommandStatus::Conflicted => {
            Some("This room charge conflicts with the property record. Ask a supervisor before posting anything else.")
        }
        PairCommandStatus::NotYetSent | PairCommandStatus::AwaitingOutcome => None,
    }
}

const ROOM_HELD_TEXT: &str = "This room charge is held. Do not treat it as posted. Check the pair status before posting anything else.";
const ROOM_SYNC_TEXT: &str = "The property system outcome is recorded, but the local record is still syncing. Do not submit this charge again; check the pair status.";

pub fn room_reply_done_text(reply: &RoomChargeSubmitReply) -> Option<&'static str> {
    if reply.held.is_some() {
        None
    } else if reply.status == PairCommandStatus::Confirmed && !reply.inbox_sync.is_synced() {
        None
    } else {
        room_submit_done_text(reply.status)
    }
}

pub fn room_reply_held_text(reply: &RoomChargeSubmitReply) -> Option<&'static str> {
    if reply.held.is_some() {
        Some(ROOM_HELD_TEXT)
    } else {
        None
    }
}

pub fn room_reply_sync_text(reply: &RoomChargeSubmitReply) -> Option<&'static str> {
    if reply.held.is_none() && reply.terminal() && !reply.inbox_sync.is_synced() {
        Some(ROOM_SYNC_TEXT)
    } else {
        None
    }
}

pub fn room_status_done_text(status: &PairStatus) -> Option<&'static str> {
    if status.held.is_some() {
        None
    } else if status.status == PairCommandStatus::Confirmed && !status.inbox_sync.is_synced() {
        None
    } else {
        room_submit_done_text(status.status)
    }
}

pub fn room_status_held_text(status: &PairStatus) -> Option<&'static str> {
    if status.held.is_some() {
        Some(ROOM_HELD_TEXT)
    } else {
        None
    }
}

pub fn room_status_sync_text(status: &PairStatus) -> Option<&'static str> {
    if status.held.is_none() && status.terminal() && !status.inbox_sync.is_synced() {
        Some(ROOM_SYNC_TEXT)
    } else {
        None
    }
}

pub fn room_charge_done_text(
    reply: Option<&RoomChargeSubmitReply>,
    status: Option<&PairStatus>,
) -> Option<&'static str> {
    if let Some(found) = room_followed(reply, status) {
        return room_status_done_text(found);
    }
    reply.and_then(room_reply_done_text)
}

pub fn room_charge_held_text(
    reply: Option<&RoomChargeSubmitReply>,
    status: Option<&PairStatus>,
) -> Option<&'static str> {
    if let Some(found) = room_followed(reply, status) {
        return room_status_held_text(found);
    }
    reply.and_then(room_reply_held_text)
}

pub fn room_charge_sync_text(
    reply: Option<&RoomChargeSubmitReply>,
    status: Option<&PairStatus>,
) -> Option<&'static str> {
    if let Some(found) = room_followed(reply, status) {
        return room_status_sync_text(found);
    }
    reply.and_then(room_reply_sync_text)
}

#[allow(non_snake_case)]
pub fn RoomChargeSubmitPanel(port: Arc<dyn PosPort>, holding_slug: String) -> Element {
    RoomChargeSubmitPanelWithSummary(port, holding_slug, None)
}

#[allow(non_snake_case)]
pub fn RoomChargeSubmitPanelWithSummary(
    port: Arc<dyn PosPort>,
    holding_slug: String,
    summary: Option<Ticket>,
) -> Element {
    let scope_id = summary
        .as_ref()
        .map(|ticket| ticket.sale.id.clone())
        .unwrap_or_default();
    let scope = port_scope(&holding_slug, &port, &scope_id);
    rsx! { RoomChargeSubmitPanelBodyView { key: "{scope}", port: TicketPort(port), holding_slug: holding_slug, summary: summary } }
}

#[component]
fn RoomChargeSubmitPanelBodyView(
    port: TicketPort,
    holding_slug: String,
    summary: Option<Ticket>,
) -> Element {
    RoomChargeSubmitPanelBody(port.0, holding_slug, summary)
}

#[allow(non_snake_case)]
fn RoomChargeSubmitPanelBody(
    port: Arc<dyn PosPort>,
    holding_slug: String,
    summary: Option<Ticket>,
) -> Element {
    let mut command_text = use_signal(String::new);
    let mut pair_text = use_signal(String::new);
    let mut amount_text = use_signal(String::new);
    let mut property_text = use_signal(String::new);
    let mut stay_text = use_signal(String::new);
    let mut account_text = use_signal(String::new);
    let mut sent = use_signal(|| None::<RoomChargeSubmit>);
    let mut send_act = use_signal(|| None::<(RoomChargeSubmit, String)>);
    let mut check_act = use_signal(|| None::<(String, String)>);
    let first = port.clone();
    let submitted = use_resource(move || {
        let p = first.clone();
        async move {
            match send_act.read().clone() {
                Some((request, operation)) => {
                    p.submit_room_charge_with_operation(&request, Some(&operation))
                        .await
                        .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let second = port.clone();
    let checked = use_resource(move || {
        let p = second.clone();
        async move {
            match check_act.read().clone() {
                Some((pair_id, command_id)) => p.pair_status(&pair_id, &command_id).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let allowed_now = room_charge_allowed(summary.as_ref());
    if !allowed_now {
        return rsx! {
            div { class: "pos-root",
                style { "{CSS}" }
                {head("Charge a room", &holding_slug)}
                p { class: "pos-muted", "Room charges are not available for this workspace." }
            }
        };
    }
    let sent_now = sent.read().clone();
    let got_sent = submitted.read();
    let (reply_ready, send_error) = match view((*got_sent).as_ref()) {
        View::Ready(reply) => (reply.clone(), None),
        View::Fail(error) => (None, Some(error.clone())),
        View::Wait => (None, None),
    };
    let got_check = checked.read();
    let (status_ready, check_error) = match view((*got_check).as_ref()) {
        View::Ready(status) => (status.clone(), None),
        View::Fail(error) => (None, Some(error.clone())),
        View::Wait => (None, None),
    };
    let reply = reply_ready;
    let status = status_ready;
    let (check_pair, check_command) = match &sent_now {
        Some(request) => (
            request.pair_id.clone(),
            room_status_command(request, reply.as_ref()),
        ),
        None => (String::new(), String::new()),
    };
    let followed_status = match (&sent_now, &status) {
        (Some(request), Some(found))
            if room_status_matches_cmd(found, &request.pair_id, &check_command)
                && room_status_consistent(found) =>
        {
            status.clone()
        }
        _ => None,
    };
    let unknown_now = sent_now.as_ref().is_some_and(|request| {
        room_charge_unknown(request, send_error.as_ref(), status.as_ref())
    });
    let waiting_now = room_charge_waiting(reply.as_ref(), followed_status.as_ref());
    let done_now = room_charge_done(reply.as_ref(), followed_status.as_ref());
    let held_now = room_charge_held(reply.as_ref(), followed_status.as_ref());
    let sync_pending_now = room_charge_sync_pending(reply.as_ref(), followed_status.as_ref());
    let settled_now = done_now && !held_now && !sync_pending_now;
    let halted_now = done_now || waiting_now || held_now || sync_pending_now;
    let unresolved_now = room_charge_unresolved(reply.as_ref(), followed_status.as_ref());
    let read_only = sent_now.is_some();
    let send_busy = send_act.read().is_some() && (*got_sent).is_none();
    let check_busy = check_act.read().is_some() && (*got_check).is_none();
    let busy = send_busy || check_busy;
    let inputs_off = busy || unknown_now || read_only;
    let fields_off = inputs_off || followed_status.is_some();
    let form_request = room_submit_request(
        &command_text.read().clone(),
        &pair_text.read().clone(),
        &amount_text.read().clone(),
        &property_text.read().clone(),
        &stay_text.read().clone(),
        &account_text.read().clone(),
    );
    let can_send_now = allowed_now
        && room_submit_can_send(busy, unknown_now, waiting_now, halted_now, form_request.is_some());
    let pending_now = sent_now.is_some();
    let can_check_now = allowed_now
        && pending_now
        && room_submit_can_check(busy, settled_now, &check_pair, &check_command);
    let can_start_new_now =
        allowed_now && room_submit_can_start_new(busy, unknown_now, unresolved_now);
    let retry_check = Callback::new(move |_: ()| {
        if !allowed_now {
            return;
        }
        let reply_now = match view((*submitted.read()).as_ref()) {
            View::Ready(Some(found)) => Some(found.clone()),
            _ => None,
        };
        let pending_ok = match (sent.read().clone(), check_act.read().clone()) {
            (Some(request), Some((pair_id, command_id))) => {
                request.pair_id == pair_id
                    && room_status_command(&request, reply_now.as_ref()) == command_id
            }
            _ => false,
        };
        if !pending_ok {
            return;
        }
        let mut r = checked;
        r.restart();
    });
    let sale_op_id = room_charge_sale_id(summary.as_ref());
    let send_charge = Callback::new(move |_: ()| {
        if !allowed_now || busy || unknown_now || halted_now {
            return;
        }
        let already_sent = (*sent.read()).clone();
        match already_sent {
            Some(sent_request) => {
                let pinned = send_act.read().clone();
                let pin_matches = pinned
                    .as_ref()
                    .is_some_and(|(pinned_request, _)| pinned_request == &sent_request);
                if pin_matches && (*submitted.read()).is_some() {
                    let mut r = submitted;
                    r.restart();
                }
            }
            None => {
                let request = room_submit_request(
                    &command_text.read().clone(),
                    &pair_text.read().clone(),
                    &amount_text.read().clone(),
                    &property_text.read().clone(),
                    &stay_text.read().clone(),
                    &account_text.read().clone(),
                );
                if let Some(request) = request {
                    let pinned = send_act.read().clone();
                    let operation = room_charge_pinned_operation(
                        pinned.as_ref(),
                        sale_op_id.as_deref(),
                        &request,
                    );
                    if let Some(operation) = operation {
                        sent.set(Some(request.clone()));
                        send_act.set(Some((request, operation)));
                    }
                }
            }
        }
    });
    let check_status = Callback::new(move |_: ()| {
        if !allowed_now || busy || settled_now {
            return;
        }
        let Some(request) = sent.read().clone() else {
            return;
        };
        let reply_now = match view((*submitted.read()).as_ref()) {
            View::Ready(Some(found)) => Some(found.clone()),
            _ => None,
        };
        let command_id = room_status_command(&request, reply_now.as_ref());
        let pair_id = request.pair_id;
        if !room_submit_text_ok(&pair_id) || !room_submit_text_ok(&command_id) {
            return;
        }
        if check_act.read().clone() == Some((pair_id.clone(), command_id.clone())) {
            let mut r = checked;
            r.restart();
        } else {
            check_act.set(Some((pair_id, command_id)));
        }
    });
    let start_new = Callback::new(move |_: ()| {
        if !allowed_now || busy || unknown_now || unresolved_now {
            return;
        }
        send_act.set(None);
        check_act.set(None);
        sent.set(None);
        command_text.set(String::new());
        pair_text.set(String::new());
        amount_text.set(String::new());
        property_text.set(String::new());
        stay_text.set(String::new());
        account_text.set(String::new());
    });
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("Charge a room", &holding_slug)}
            p { class: "pos-muted", "Post this charge to the paired property system once. If the result is unknown, check the pair status before sending again." }
            section { class: "pos-card", aria_label: "Room charge",
                h3 { class: "pos-h3", "Room charge" }
                div { class: "pos-field",
                    span { "Command identifier" }
                    input {
                        class: "pos-input",
                        type: "text",
                        aria_label: "Command identifier",
                        value: "{command_text.read().clone()}",
                        disabled: fields_off,
                        oninput: move |evt| command_text.set(evt.value()),
                    }
                }
                div { class: "pos-field",
                    span { "Pair identifier" }
                    input {
                        class: "pos-input",
                        type: "text",
                        aria_label: "Pair identifier",
                        value: "{pair_text.read().clone()}",
                        disabled: fields_off,
                        oninput: move |evt| pair_text.set(evt.value()),
                    }
                }
                div { class: "pos-field",
                    span { "Amount" }
                    input {
                        class: "pos-input",
                        type: "text",
                        aria_label: "Amount",
                        value: "{amount_text.read().clone()}",
                        disabled: fields_off,
                        oninput: move |evt| amount_text.set(evt.value()),
                    }
                }
                div { class: "pos-field",
                    span { "Property identifier" }
                    input {
                        class: "pos-input",
                        type: "text",
                        aria_label: "Property identifier",
                        value: "{property_text.read().clone()}",
                        disabled: fields_off,
                        oninput: move |evt| property_text.set(evt.value()),
                    }
                }
                div { class: "pos-field",
                    span { "Stay identifier" }
                    input {
                        class: "pos-input",
                        type: "text",
                        aria_label: "Stay identifier",
                        value: "{stay_text.read().clone()}",
                        disabled: fields_off,
                        oninput: move |evt| stay_text.set(evt.value()),
                    }
                }
                div { class: "pos-field",
                    span { "Account identifier" }
                    input {
                        class: "pos-input",
                        type: "text",
                        aria_label: "Account identifier",
                        value: "{account_text.read().clone()}",
                        disabled: fields_off,
                        oninput: move |evt| account_text.set(evt.value()),
                    }
                }
                if sent_now.is_none() && form_request.is_none() {
                    p { class: "pos-muted", "Enter every identifier and an amount above zero." }
                }
                if read_only && !unknown_now && !halted_now {
                    p { class: "pos-muted", "Details are locked for this attempt." }
                }
                button {
                    class: "pos-btn",
                    type: "button",
                    disabled: !can_send_now,
                    onclick: move |_| send_charge.call(()),
                    "Submit room charge"
                }
                button {
                    class: "pos-btn pos-btn-ghost",
                    type: "button",
                    disabled: !can_check_now,
                    onclick: move |_| check_status.call(()),
                    "Check pair status"
                }
                if (read_only || followed_status.is_some()) && can_start_new_now {
                    button {
                        class: "pos-btn pos-btn-ghost",
                        type: "button",
                        onclick: move |_| start_new.call(()),
                        "New room charge"
                    }
                }
                if let Some(error) = &send_error {
                    p { class: "pos-error", role: "alert", "{error_line(error)}" }
                    if uncertain(error) {
                        p { class: "pos-muted", "Outcome unknown. Keep these identifiers and check the pair status before sending again." }
                        if let Some(request) = &sent_now {
                            p { class: "pos-line", "Pair {request.pair_id} · Command {request.command_id} · {money(request.amount_minor, \"\")} · Property {request.property_id} · Stay {request.stay_id} · Account {request.account_id}" }
                        }
                    }
                }
                if let Some(found) = &reply {
                    if followed_status.is_none() {
                        p { class: "pos-done", role: "status", "{room_reply_line(found)}" }
                    }
                }
                if waiting_now {
                    p { class: "pos-muted", "Not confirmed yet. Check the pair status to follow this charge." }
                }
                if let Some(found) = &followed_status {
                    p { class: "pos-done", role: "status", "{room_status_line(found)}" }
                    if found.status == PairCommandStatus::NotYetSent
                        && found.held.is_none()
                        && sent_now.is_some()
                    {
                        p { class: "pos-muted", "The property system has not received this charge. Submit the same details once more, or start a new room charge." }
                    }
                }
                if let Some(text) = room_charge_done_text(reply.as_ref(), followed_status.as_ref()) {
                    p { class: "pos-done", role: "status", "{text}" }
                }
                if let Some(text) = room_charge_held_text(reply.as_ref(), followed_status.as_ref()) {
                    p { class: "pos-error", role: "alert", "{text}" }
                }
                if let Some(text) = room_charge_sync_text(reply.as_ref(), followed_status.as_ref()) {
                    p { class: "pos-muted", role: "status", "{text}" }
                }
                if let Some(error) = &check_error {
                    {fail_block(error, retry_check)}
                }
            }
        }
    }
}

pub fn provider_reason_ok(reason: &str) -> bool {
    trimmed_len_ok(reason, 3, 1000)
}

pub fn provider_date_ok(date: &str) -> bool {
    day_date_ok(date.trim())
}

pub fn provider_email_ok(email: &str) -> bool {
    let email = email.trim();
    email.chars().count() <= 254
        && !email.bytes().any(|byte| byte <= 0x20)
        && email.matches('@').count() == 1
        && email.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty()
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
        })
}

pub fn provider_kind_is_refund(kind: &str) -> bool {
    matches!(kind, "refund" | "stripe_native_refund" | "stripe_native_check_refund")
}

pub fn provider_kind_is_checkout(kind: &str) -> bool {
    matches!(
        kind,
        "checkout"
            | "stripe_native_checkout"
            | "stripe_native_promptpay"
            | "stripe_native_check_payment"
            | "stripe_native_cancel"
    )
}

pub fn provider_ref_ok(kind: &str, provider_id: &str) -> bool {
    let provider_id = provider_id.trim();
    let prefixes: &[&str] = if provider_kind_is_refund(kind) {
        &["re_", "pyr_"]
    } else if provider_kind_is_checkout(kind) {
        &["cs_"]
    } else {
        &[]
    };
    prefixes.iter().any(|prefix| {
        provider_id
            .strip_prefix(prefix)
            .is_some_and(|tail| {
                !tail.is_empty()
                    && tail
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
            })
    })
}

pub fn exception_jobs(page: &ProviderConnectionPage) -> Vec<ProviderJob> {
    page.jobs
        .iter()
        .filter(|job| job.state == "exception")
        .cloned()
        .collect()
}

pub fn connect_ready(page: &ProviderConnectionPage) -> bool {
    page.branch_id.is_none() && page.can_configure_provider
}

pub fn provider_setup_pending(page: &ProviderConnectionPage) -> bool {
    page.jobs.iter().any(|job| {
        matches!(
            job.kind.as_str(),
            "stripe_native_connect" | "stripe_native_refresh"
        ) && matches!(job.state.as_str(), "pending" | "running")
    })
}

pub fn provider_setup_unknown(page: &ProviderConnectionPage) -> bool {
    !provider_setup_pending(page) && page.jobs.len() >= 50
}

pub fn provider_onboarding_ok(url: &str) -> bool {
    url.chars().count() <= 4096
        && url.starts_with("https://connect.stripe.com/")
        && !url.bytes().any(|byte| byte <= 0x20 || byte >= 0x7f || byte == b'\\')
}

pub fn provider_provision_ready(page: &ProviderConnectionPage) -> bool {
    connect_ready(page) && !provider_setup_pending(page)
}

pub fn attach_ready(
    page: &ProviderConnectionPage,
    job: &ProviderJob,
    provider_id: &str,
    email: &str,
    date: &str,
    reason: &str,
) -> bool {
    page.branch_id.is_none()
        && page.can_finance_approve
        && job.state == "exception"
        && email.trim().is_empty()
        && provider_ref_ok(&job.kind, provider_id)
        && provider_date_ok(date)
        && provider_reason_ok(reason)
}

pub fn retry_ready(
    page: &ProviderConnectionPage,
    job: &ProviderJob,
    date: &str,
    reason: &str,
    email: &str,
) -> bool {
    if page.branch_id.is_some() || job.state != "exception" {
        return false;
    }
    if !provider_date_ok(date) || !provider_reason_ok(reason) {
        return false;
    }
    let base = if provider_kind_is_refund(&job.kind) {
        page.can_approve
    } else {
        page.can_finance_approve
    };
    if !base {
        return false;
    }
    let email = email.trim();
    if email.is_empty() {
        return true;
    }
    page.can_finance_approve
        && provider_kind_is_refund(&job.kind)
        && job.last_error == "POS_PROVIDER_REFUND_EMAIL_RESTRICTED"
        && provider_email_ok(email)
        && job.refund_version.is_some_and(|version| version >= 1)
}

pub fn settlement_refresh_ready(page: &SettlementPage, date: &str, reason: &str) -> bool {
    page.branch_id.is_none()
        && page.can_finance_approve
        && page.connection_version.is_some_and(|version| version >= 1)
        && provider_date_ok(date)
        && provider_reason_ok(reason)
}

pub fn settlement_map_ready(
    page: &SettlementPage,
    row: &SettlementRow,
    journal_id: &str,
    reason: &str,
) -> bool {
    let journal_id = journal_id.trim();
    page.branch_id.is_none()
        && page.can_finance_approve
        && row.state == "unmapped"
        && row.version >= 1
        && !journal_id.is_empty()
        && journal_id.chars().count() <= 200
        && provider_reason_ok(reason)
}

pub fn settlement_bank_options<'a>(
    page: &'a SettlementPage,
    row: &SettlementRow,
) -> Vec<&'a BankTxn> {
    page.bank_rows
        .iter()
        .filter(|bank| bank.amount_minor == row.amount_minor && bank.currency == row.currency)
        .collect()
}

pub fn settlement_match_ready(
    page: &SettlementPage,
    row: &SettlementRow,
    bank: &BankTxn,
    reason: &str,
) -> bool {
    page.branch_id.is_none()
        && page.can_finance_approve
        && row.kind == "payout"
        && row.state == "paid"
        && row.bank_transaction_id.is_none()
        && row.journal_id.is_some()
        && row.version >= 1
        && bank.amount_minor == row.amount_minor
        && bank.currency == row.currency
        && bank.version >= 1
        && provider_reason_ok(reason)
}

pub fn provider_mode_label(livemode: bool) -> &'static str {
    if livemode { "live" } else { "test" }
}

pub fn provider_onoff(enabled: bool) -> &'static str {
    if enabled { "on" } else { "off" }
}

pub fn provider_done_text(operation: &str) -> &'static str {
    match operation {
        "connection.create" | "connection.refresh" => {
            "Provider job queued. Reload to confirm the connection state."
        }
        "exception.attach_provider" => {
            "Provider reference attached. Reload to confirm the job cleared."
        }
        "exception.retry" => "Exception job re-queued. Reload to confirm its state.",
        "settlement.refresh" => "Settlement refresh queued. Reload to confirm new rows.",
        "settlement.map_external" => "Settlement mapped to the posted journal. Reload to confirm.",
        "settlement.match" => "Payout matched to bank evidence. Reload to confirm.",
        _ => "Provider action saved. Reload to confirm.",
    }
}

pub fn provider_write_uncertain(held: bool, error: Option<&PosError>) -> bool {
    held && error.is_some_and(uncertain)
}

#[allow(non_snake_case)]
pub fn ProviderPayments(port: Arc<dyn PosPort>, holding_slug: String) -> Element {
    let scope = port_scope(&holding_slug, &port, "");
    rsx! { ProviderPaymentsBodyView { key: "{scope}", port: TicketPort(port), holding_slug: holding_slug } }
}

#[component]
fn ProviderPaymentsBodyView(port: TicketPort, holding_slug: String) -> Element {
    ProviderPaymentsBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn ProviderPaymentsBody(port: Arc<dyn PosPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let conn_resource = use_resource(move || {
        let p = first.clone();
        async move { p.get_provider_connection().await }
    });
    let second = port.clone();
    let settle_resource = use_resource(move || {
        let p = second.clone();
        async move { p.get_settlements().await }
    });
    let mut exc_date = use_signal(String::new);
    let mut exc_reason = use_signal(String::new);
    let mut exc_provider = use_signal(String::new);
    let mut exc_email = use_signal(String::new);
    let mut settle_date = use_signal(String::new);
    let mut settle_reason = use_signal(String::new);
    let mut settle_journal = use_signal(String::new);
    let mut settle_bank = use_signal(|| None::<String>);
    let mut connect_act = use_signal(|| None::<(bool, bool)>);
    let mut attach_act = use_signal(|| None::<(String, String, String, String)>);
    let mut retry_act = use_signal(|| None::<(String, String, String, Option<String>, Option<i64>)>);
    let mut refresh_act = use_signal(|| None::<(i64, String, String)>);
    let mut map_act = use_signal(|| None::<(String, i64, String, String)>);
    let mut match_act = use_signal(|| None::<(String, i64, String, i64, String)>);
    let p1 = port.clone();
    let connected = use_resource(move || {
        let p = p1.clone();
        async move {
            match connect_act.read().clone() {
                Some((livemode, refresh)) => {
                    p.connect_provider(livemode, refresh).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let p2 = port.clone();
    let attached = use_resource(move || {
        let p = p2.clone();
        async move {
            match attach_act.read().clone() {
                Some((id, provider, date, reason)) => p
                    .attach_exception_provider(&id, &provider, &date, &reason)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let p3 = port.clone();
    let retried = use_resource(move || {
        let p = p3.clone();
        async move {
            match retry_act.read().clone() {
                Some((id, date, reason, email, version)) => p
                    .retry_exception(&id, &date, &reason, email.as_deref(), version)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let p4 = port.clone();
    let refreshed = use_resource(move || {
        let p = p4.clone();
        async move {
            match refresh_act.read().clone() {
                Some((version, date, reason)) => {
                    p.refresh_settlements(version, &date, &reason).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let p5 = port.clone();
    let mapped = use_resource(move || {
        let p = p5.clone();
        async move {
            match map_act.read().clone() {
                Some((id, version, journal, reason)) => {
                    p.map_settlement(&id, version, &journal, &reason).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let p6 = port.clone();
    let matched = use_resource(move || {
        let p = p6.clone();
        async move {
            match match_act.read().clone() {
                Some((id, version, bank, bank_version, reason)) => p
                    .match_settlement(&id, version, &bank, bank_version, &reason)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let got_conn = conn_resource.read();
    let (conn_ready, conn_error, conn_waiting) = match view((*got_conn).as_ref()) {
        View::Ready(page) => (Some(page.clone()), None, false),
        View::Fail(error) => (None, Some(error.clone()), false),
        View::Wait => (None, None, true),
    };
    let got_settle = settle_resource.read();
    let (settle_ready, settle_error, settle_waiting) = match view((*got_settle).as_ref()) {
        View::Ready(page) => (Some(page.clone()), None, false),
        View::Fail(error) => (None, Some(error.clone()), false),
        View::Wait => (None, None, true),
    };
    let connected_error = match view((*connected.read()).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let attached_error = match view((*attached.read()).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let retried_error = match view((*retried.read()).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let refreshed_error = match view((*refreshed.read()).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let mapped_error = match view((*mapped.read()).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let matched_error = match view((*matched.read()).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let busy = connect_act.read().is_some() && connected.read().is_none()
        || attach_act.read().is_some() && attached.read().is_none()
        || retry_act.read().is_some() && retried.read().is_none()
        || refresh_act.read().is_some() && refreshed.read().is_none()
        || map_act.read().is_some() && mapped.read().is_none()
        || match_act.read().is_some() && matched.read().is_none();
    let connect_uncertain_now =
        provider_write_uncertain(connect_act.read().is_some(), connected_error.as_ref());
    let attach_uncertain_now =
        provider_write_uncertain(attach_act.read().is_some(), attached_error.as_ref());
    let retry_uncertain_now =
        provider_write_uncertain(retry_act.read().is_some(), retried_error.as_ref());
    let refresh_uncertain_now =
        provider_write_uncertain(refresh_act.read().is_some(), refreshed_error.as_ref());
    let map_uncertain_now =
        provider_write_uncertain(map_act.read().is_some(), mapped_error.as_ref());
    let match_uncertain_now =
        provider_write_uncertain(match_act.read().is_some(), matched_error.as_ref());
    let uncertain_now = connect_uncertain_now
        || attach_uncertain_now
        || retry_uncertain_now
        || refresh_uncertain_now
        || map_uncertain_now
        || match_uncertain_now;
    let connect_done =
        matches!(view((*connected.read()).as_ref()), View::Ready(Some(_)));
    let attach_done = matches!(view((*attached.read()).as_ref()), View::Ready(Some(())));
    let retry_done = matches!(view((*retried.read()).as_ref()), View::Ready(Some(())));
    let refresh_done =
        matches!(view((*refreshed.read()).as_ref()), View::Ready(Some(_)));
    let map_done = matches!(view((*mapped.read()).as_ref()), View::Ready(Some(())));
    let match_done = matches!(view((*matched.read()).as_ref()), View::Ready(Some(())));
    let retry_conn = Callback::new(move |_: ()| {
        let mut r = conn_resource;
        r.restart();
    });
    let retry_settle = Callback::new(move |_: ()| {
        let mut r = settle_resource;
        r.restart();
    });
    let retry_connected = Callback::new(move |_: ()| {
        let mut r = connected;
        r.restart();
    });
    let retry_attached = Callback::new(move |_: ()| {
        let mut r = attached;
        r.restart();
    });
    let retry_retried = Callback::new(move |_: ()| {
        let mut r = retried;
        r.restart();
    });
    let retry_refreshed = Callback::new(move |_: ()| {
        let mut r = refreshed;
        r.restart();
    });
    let retry_mapped = Callback::new(move |_: ()| {
        let mut r = mapped;
        r.restart();
    });
    let retry_matched = Callback::new(move |_: ()| {
        let mut r = matched;
        r.restart();
    });
    let reload = Callback::new(move |_: ()| {
        if !connect_uncertain_now {
            connect_act.set(None);
        }
        if !attach_uncertain_now {
            attach_act.set(None);
        }
        if !retry_uncertain_now {
            retry_act.set(None);
        }
        if !refresh_uncertain_now {
            refresh_act.set(None);
        }
        if !map_uncertain_now {
            map_act.set(None);
        }
        if !match_uncertain_now {
            match_act.set(None);
        }
        let mut r = conn_resource;
        r.restart();
        let mut s = settle_resource;
        s.restart();
    });
    let exc_date_now = exc_date.read().clone();
    let exc_reason_now = exc_reason.read().clone();
    let exc_provider_now = exc_provider.read().clone();
    let exc_email_now = exc_email.read().clone();
    let settle_date_now = settle_date.read().clone();
    let settle_reason_now = settle_reason.read().clone();
    let settle_journal_now = settle_journal.read().clone();
    let settle_bank_now = settle_bank.read().clone().unwrap_or_default();
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("Provider payments", &holding_slug)}
            p { class: "pos-muted", "Stripe connection, provider exceptions, and settlement reconciliation for this company. Every action is gated by the role the server requires." }
            h2 { class: "pos-h2", "Connection" }
            if conn_waiting {
                p { class: "pos-muted", "Loading provider connection…" }
            }
            if let Some(error) = &conn_error {
                {fail_block(error, retry_conn)}
            }
            if let Some(page) = &conn_ready {
                if let Some(conn) = &page.connection {
                    section { class: "pos-card", aria_label: "Provider connection",
                        p { class: "pos-line", "Account {conn.account_id} · {conn.state} · {provider_mode_label(conn.livemode)}" }
                        p { class: "pos-muted", "Charges {provider_onoff(conn.charges_enabled)} · Payouts {provider_onoff(conn.payouts_enabled)} · Card {provider_onoff(conn.card_enabled)} · PromptPay {provider_onoff(conn.promptpay_enabled)}" }
                        p { class: "pos-muted", "Native Stripe card, PromptPay, and refund actions need this account verified through the native provider. Refreshing re-checks this connected account with Stripe, queues a new onboarding link when Stripe requires one, and never creates a second account. Reload after the provider job finishes to confirm the state." }
                        if provider_setup_pending(page) {
                            p { class: "pos-muted", role: "status", "Provider setup is already in progress. Reload to confirm its state." }
                        }
                        if provider_setup_unknown(page) {
                            p { class: "pos-muted", role: "status", "Recent provider jobs shown are full. Setup may already be in progress beyond this list; the server confirms before creating another job. Reload to confirm its state." }
                        }
                        if provider_onboarding_ok(&conn.onboarding_url) {
                            a { class: "pos-btn pos-btn-ghost", href: "{conn.onboarding_url}", target: "_blank", rel: "noreferrer", "Continue Stripe onboarding" }
                        }
                        {
                            let live = conn.livemode;
                            let pending = provider_setup_pending(page);
                            rsx! {
                                button {
                                    class: "pos-btn",
                                    type: "button",
                                    disabled: busy || uncertain_now || !provider_provision_ready(page),
                                    onclick: move |_| connect_act.set(Some((live, true))),
                                    if pending { "Provider setup in progress" } else { "Refresh provider connection" }
                                }
                            }
                        }
                    }
                } else {
                    p { class: "pos-muted", "No provider is connected for this company." }
                    if provider_setup_pending(page) {
                        p { class: "pos-muted", role: "status", "Provider setup is already in progress. Reload to confirm its state." }
                    }
                    if provider_setup_unknown(page) {
                        p { class: "pos-muted", role: "status", "Recent provider jobs shown are full. Setup may already be in progress beyond this list; the server confirms before creating another job. Reload to confirm its state." }
                    }
                    div { class: "pos-fields",
                        button {
                            class: "pos-btn",
                            type: "button",
                            disabled: busy || uncertain_now || !provider_provision_ready(page),
                            onclick: move |_| connect_act.set(Some((false, false))),
                            "Connect test account"
                        }
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            disabled: busy || uncertain_now || !provider_provision_ready(page),
                            onclick: move |_| connect_act.set(Some((true, false))),
                            "Connect live account"
                        }
                    }
                }
                if page.branch_id.is_some() {
                    p { class: "pos-muted", "Provider actions need company scope. Switch from this branch workspace to the company workspace." }
                }
                h2 { class: "pos-h2", "Items requiring review" }
                if exception_jobs(page).is_empty() {
                    p { class: "pos-muted", "No provider exceptions." }
                }
                div { class: "pos-field",
                    span { "Accounting date" }
                    input {
                        class: "pos-input",
                        type: "text",
                        aria_label: "Accounting date",
                        placeholder: "YYYY-MM-DD",
                        value: "{exc_date_now}",
                        disabled: busy || uncertain_now,
                        oninput: move |evt| exc_date.set(evt.value()),
                    }
                }
                div { class: "pos-field",
                    span { "Correction reason" }
                    input {
                        class: "pos-input",
                        type: "text",
                        aria_label: "Correction reason",
                        value: "{exc_reason_now}",
                        disabled: busy || uncertain_now,
                        oninput: move |evt| exc_reason.set(evt.value()),
                    }
                }
                for job in exception_jobs(page) {
                    section { class: "pos-card", aria_label: "Provider exception",
                        p { class: "pos-line", "{job.kind} · {job.state}" }
                        if !job.last_error.is_empty() {
                            p { class: "pos-muted", "{job.last_error}" }
                        }
                        if job.last_error == "POS_PROVIDER_REFUND_EMAIL_RESTRICTED" {
                            p { class: "pos-muted", "Stripe cannot send PromptPay refund instructions. Verify the merchant email or finish the account application in Stripe, then retry the original refund with a customer-supplied email Stripe permits." }
                        }
                        if provider_kind_is_refund(&job.kind) || provider_kind_is_checkout(&job.kind) {
                            div { class: "pos-field",
                                span { "Detected Stripe ID" }
                                input {
                                    class: "pos-input",
                                    type: "text",
                                    aria_label: "Detected Stripe ID",
                                    value: "{exc_provider_now}",
                                    disabled: busy || uncertain_now,
                                    oninput: move |evt| exc_provider.set(evt.value()),
                                }
                            }
                        }
                        if provider_kind_is_refund(&job.kind) && job.last_error == "POS_PROVIDER_REFUND_EMAIL_RESTRICTED" {
                            div { class: "pos-field",
                                span { "Refund instructions email" }
                                input {
                                    class: "pos-input",
                                    type: "text",
                                    aria_label: "Refund instructions email",
                                    value: "{exc_email_now}",
                                    disabled: busy || uncertain_now,
                                    oninput: move |evt| exc_email.set(evt.value()),
                                }
                            }
                        }
                        {
                            let job_id_a = job.id.clone();
                            let job_id_r = job.id.clone();
                            let job_refund_version = job.refund_version;
                            let attach_ok = attach_ready(page, &job, &exc_provider_now, &exc_email_now, &exc_date_now, &exc_reason_now);
                            let retry_ok = retry_ready(page, &job, &exc_date_now, &exc_reason_now, &exc_email_now);
                            let show_attach = provider_kind_is_refund(&job.kind) || provider_kind_is_checkout(&job.kind);
                            rsx! {
                                if show_attach {
                                    button {
                                        class: "pos-btn",
                                        type: "button",
                                        disabled: busy || uncertain_now || !attach_ok,
                                        onclick: move |_| attach_act.set(Some((job_id_a.clone(), exc_provider.read().clone(), exc_date.read().clone(), exc_reason.read().clone()))),
                                        "Attach provider reference"
                                    }
                                }
                                button {
                                    class: "pos-btn pos-btn-ghost",
                                    type: "button",
                                    disabled: busy || uncertain_now || !retry_ok,
                                    onclick: move |_| {
                                        let email = exc_email.read().trim().to_owned();
                                        retry_act.set(Some((
                                            job_id_r.clone(),
                                            exc_date.read().clone(),
                                            exc_reason.read().clone(),
                                            if email.is_empty() { None } else { Some(email) },
                                            job_refund_version,
                                        )));
                                    },
                                    "Retry job"
                                }
                            }
                        }
                    }
                }
            }
            h2 { class: "pos-h2", "Settlements" }
            if settle_waiting {
                p { class: "pos-muted", "Loading settlements…" }
            }
            if let Some(error) = &settle_error {
                {fail_block(error, retry_settle)}
            }
            if let Some(page) = &settle_ready {
                div { class: "pos-field",
                    span { "Fee accounting date" }
                    input {
                        class: "pos-input",
                        type: "text",
                        aria_label: "Fee accounting date",
                        placeholder: "YYYY-MM-DD",
                        value: "{settle_date_now}",
                        disabled: busy || uncertain_now,
                        oninput: move |evt| settle_date.set(evt.value()),
                    }
                }
                div { class: "pos-field",
                    span { "Reconciliation reason" }
                    input {
                        class: "pos-input",
                        type: "text",
                        aria_label: "Reconciliation reason",
                        value: "{settle_reason_now}",
                        disabled: busy || uncertain_now,
                        oninput: move |evt| settle_reason.set(evt.value()),
                    }
                }
                {
                    let refresh_version = page.connection_version.unwrap_or(0);
                    let refresh_ok = settlement_refresh_ready(page, &settle_date_now, &settle_reason_now);
                    rsx! {
                        button {
                            class: "pos-btn",
                            type: "button",
                            disabled: busy || uncertain_now || !refresh_ok,
                            onclick: move |_| refresh_act.set(Some((refresh_version, settle_date.read().clone(), settle_reason.read().clone()))),
                            "Refresh verified Stripe fees"
                        }
                    }
                }
                if page.settlements.is_empty() {
                    p { class: "pos-muted", "No settlements recorded." }
                }
                for row in page.settlements.clone() {
                    section { class: "pos-card", aria_label: "Settlement",
                        p { class: "pos-line", "{row.kind} · {row.provider_id} · {row.state}" }
                        p { class: "pos-muted", "{money(row.amount_minor, &row.currency)} · Fees {money(row.fee_minor, &row.currency)}" }
                        if let Some(journal) = &row.journal_id {
                            p { class: "pos-muted", "Journal {journal}" }
                        }
                        if let Some(bank) = &row.bank_transaction_id {
                            p { class: "pos-muted", "Bank transaction {bank}" }
                        }
                        if row.kind == "payout" && row.state == "unmapped" {
                            p { class: "pos-muted", "Stripe verified this manual payout. Match an independently posted Finance journal, then reconcile the bank statement." }
                        }
                        if row.state == "unmapped" {
                            div { class: "pos-field",
                                span { "Posted external journal" }
                                input {
                                    class: "pos-input",
                                    type: "text",
                                    aria_label: "Posted external journal",
                                    value: "{settle_journal_now}",
                                    disabled: busy || uncertain_now,
                                    oninput: move |evt| settle_journal.set(evt.value()),
                                }
                            }
                            {
                                let row_id = row.id.clone();
                                let row_version = row.version;
                                let map_ok = settlement_map_ready(page, &row, &settle_journal_now, &settle_reason_now);
                                rsx! {
                                    button {
                                        class: "pos-btn",
                                        type: "button",
                                        disabled: busy || uncertain_now || !map_ok,
                                        onclick: move |_| map_act.set(Some((row_id.clone(), row_version, settle_journal.read().clone(), settle_reason.read().clone()))),
                                        "Match external amount"
                                    }
                                }
                            }
                        }
                        if row.kind == "payout" && row.state == "paid" && row.bank_transaction_id.is_none() {
                            p { class: "pos-muted", "Bank transactions with this amount and currency" }
                            div { class: "pos-fields",
                                for bank in settlement_bank_options(page, &row).into_iter().cloned().collect::<Vec<_>>() {
                                    button {
                                        class: "pos-btn",
                                        type: "button",
                                        disabled: busy || uncertain_now,
                                        onclick: move |_| settle_bank.set(Some(bank.id.clone())),
                                        "{bank.transaction_date} · {bank.description} · {money(bank.amount_minor, &bank.currency)}"
                                    }
                                }
                            }
                            if settlement_bank_options(page, &row).is_empty() {
                                p { class: "pos-muted", "No unmatched bank transaction with this amount and currency. Import the bank statement in Finance first." }
                            }
                            {
                                let row_id = row.id.clone();
                                let row_version = row.version;
                                let picked = page.bank_rows.iter().find(|bank| bank.id == settle_bank_now).cloned();
                                let match_ok = picked.as_ref().is_some_and(|bank| settlement_match_ready(page, &row, bank, &settle_reason_now));
                                rsx! {
                                    button {
                                        class: "pos-btn",
                                        type: "button",
                                        disabled: busy || uncertain_now || !match_ok,
                                        onclick: move |_| {
                                            if let Some(bank) = &picked {
                                                match_act.set(Some((row_id.clone(), row_version, bank.id.clone(), bank.version, settle_reason.read().clone())));
                                            }
                                        },
                                        "Confirm bank match"
                                    }
                                }
                            }
                        }
                    }
                }
                if page.branch_id.is_some() {
                    p { class: "pos-muted", "Settlement actions need company scope. Switch from this branch workspace to the company workspace." }
                }
            }
            if let Some(error) = &connected_error {
                {fail_block(error, retry_or_refresh(error, retry_connected, reload.clone()))}
            }
            if connect_uncertain_now {
                p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same provider connection request once — it will not connect twice." }
            }
            if let Some(error) = &attached_error {
                {fail_block(error, retry_or_refresh(error, retry_attached, reload.clone()))}
            }
            if attach_uncertain_now {
                p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same provider reference once — it will not attach twice." }
            }
            if let Some(error) = &retried_error {
                {fail_block(error, retry_or_refresh(error, retry_retried, reload.clone()))}
            }
            if retry_uncertain_now {
                p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same job retry once — it will not queue the job twice." }
            }
            if let Some(error) = &refreshed_error {
                {fail_block(error, retry_or_refresh(error, retry_refreshed, reload.clone()))}
            }
            if refresh_uncertain_now {
                p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same settlement refresh once — it will not refresh twice." }
            }
            if let Some(error) = &mapped_error {
                {fail_block(error, retry_or_refresh(error, retry_mapped, reload.clone()))}
            }
            if map_uncertain_now {
                p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same settlement mapping once — it will not map twice." }
            }
            if let Some(error) = &matched_error {
                {fail_block(error, retry_or_refresh(error, retry_matched, reload.clone()))}
            }
            if match_uncertain_now {
                p { class: "pos-muted", "The connection broke before an answer arrived. Try again sends this same bank match once — it will not match twice." }
            }
            if connect_done {
                p { class: "pos-done", role: "status", "{provider_done_text(\"connection.create\")}" }
            }
            if attach_done {
                p { class: "pos-done", role: "status", "{provider_done_text(\"exception.attach_provider\")}" }
            }
            if retry_done {
                p { class: "pos-done", role: "status", "{provider_done_text(\"exception.retry\")}" }
            }
            if refresh_done {
                p { class: "pos-done", role: "status", "{provider_done_text(\"settlement.refresh\")}" }
            }
            if map_done {
                p { class: "pos-done", role: "status", "{provider_done_text(\"settlement.map_external\")}" }
            }
            if match_done {
                p { class: "pos-done", role: "status", "{provider_done_text(\"settlement.match\")}" }
            }
            button {
                class: "pos-btn pos-btn-ghost",
                type: "button",
                disabled: busy,
                onclick: move |_| reload.call(()),
                "Reload provider data"
            }
        }
    }
}

pub fn receipt_method_label(method: &str) -> &'static str {
    match method {
        "cash" => "Cash",
        "transfer" => "Bank transfer",
        "edc" => "External EDC",
        "stripe_card" => "Card · Stripe",
        "stripe_promptpay" => "PromptPay · Stripe",
        _ => "Payment",
    }
}

pub fn receipt_line_summary(line: &crate::port::ReceiptLine) -> String {
    option_summary(&line.modifiers_json)
}

pub fn receipt_change(pay: &ReceiptPay) -> Option<i64> {
    pay.tendered_minor.and_then(|tendered| tendered.checked_sub(pay.amount_minor))
}

pub fn pos_receipt_denied(error: &PosError) -> bool {
    revoked(error)
}

async fn load_pos_receipt(
    port: &dyn PosPort,
    sale_id: &str,
    section: &str,
) -> Result<Option<ReceiptSnapshot>, PosError> {
    if sale_id.is_empty() || !pos_report_section_ok(section) {
        return Ok(None);
    }
    let found = port.get_receipt(sale_id).await?;
    Ok(found.filter(|snapshot| snapshot.sale_id == sale_id))
}

#[allow(non_snake_case)]
pub fn ReceiptRecord(port: Arc<dyn PosPort>, holding_slug: String, sale_id: String) -> Element {
    receipt_record(port, holding_slug, sale_id, "overview".to_owned())
}

#[allow(non_snake_case)]
fn receipt_record(
    port: Arc<dyn PosPort>,
    holding_slug: String,
    sale_id: String,
    section: String,
) -> Element {
    let scope_id = format!("{sale_id}\u{1f}{section}");
    let scope = port_scope(&holding_slug, &port, &scope_id);
    rsx! { ReceiptRecordBodyView { key: "{scope}", port: TicketPort(port), holding_slug: holding_slug, sale_id: sale_id, section: section } }
}

#[component]
fn ReceiptRecordBodyView(
    port: TicketPort,
    holding_slug: String,
    sale_id: String,
    section: String,
) -> Element {
    ReceiptRecordBody(port.0, holding_slug, sale_id, section)
}

#[allow(non_snake_case)]
fn ReceiptRecordBody(
    port: Arc<dyn PosPort>,
    holding_slug: String,
    sale_id: String,
    section: String,
) -> Element {
    if !pos_report_section_ok(&section) {
        return rsx! {
            div { class: "pos-root",
                style { "{CSS}" }
                {head("Receipt", &holding_slug)}
                {not_found("Receipt section")}
            }
        };
    }
    let scope_now = port_scope(&holding_slug, &port, &format!("{sale_id}\u{1f}{section}"));
    let mut held = use_signal(|| (port.clone(), scope_now.clone()));
    let held_now = held.read().clone();
    if held_now.1 != scope_now || !Arc::ptr_eq(&held_now.0, &port) {
        held.set((port.clone(), scope_now.clone()));
    }
    let want = sale_id.clone();
    let sec = section.clone();
    let receipt = use_resource(move || {
        let want = want.clone();
        let sec = sec.clone();
        async move {
            let (p, tag) = held.read().clone();
            let out = load_pos_receipt(&*p, &want, &sec).await;
            (tag, out)
        }
    });
    let got = receipt.read();
    let (ready, error, waiting) = match scoped_view((*got).as_ref(), &scope_now) {
        View::Ready(found) => ((*found).clone(), None, false),
        View::Fail(error) => (None, Some(error.clone()), false),
        View::Wait => (None, None, true),
    };
    let retry = Callback::new(move |_: ()| {
        let mut r = receipt;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = receipt;
        r.restart();
    });
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("Receipt", &holding_slug)}
            if waiting {
                p { class: "pos-muted", "Loading receipt…" }
            } else if let Some(error) = &error {
                {fail_block(error, retry_or_refresh(error, retry, refresh))}
            } else if ready.is_none() {
                {not_found("Receipt")}
            }
            if let Some(snapshot) = &ready {
                article { class: "pos-card", aria_label: "Receipt",
                        h3 { class: "pos-h3", "Receipt" }
                        if !snapshot.company_name.is_empty() {
                            p { class: "pos-line", "{snapshot.company_name}" }
                        }
                        p { class: "pos-line", "{snapshot.register_name} · {snapshot.number} · {snapshot.business_date}" }
                        if !snapshot.customer_name.is_empty() {
                            p { class: "pos-line", "Customer: {snapshot.customer_name}" }
                        }
                        if !snapshot.customer_phone.is_empty() {
                            p { class: "pos-line", "{snapshot.customer_phone}" }
                        }
                        if !snapshot.customer_email.is_empty() {
                            p { class: "pos-line", "{snapshot.customer_email}" }
                        }
                        if !snapshot.customer_address.is_empty() {
                            p { class: "pos-line", "{snapshot.customer_address}" }
                        }
                        for line in snapshot.lines.clone() {
                            p { class: "pos-line", "{line.name} × {qty_text(line.quantity_milli)} · {money(line.subtotal_minor.saturating_add(line.tax_minor), &snapshot.currency)}" }
                            if !receipt_line_summary(&line).is_empty() {
                                p { class: "pos-line", "{receipt_line_summary(&line)}" }
                            }
                            if !line.note.is_empty() {
                                p { class: "pos-line", "{line.note}" }
                            }
                        }
                        p { class: "pos-line", "Discount · {money(snapshot.discount_minor, &snapshot.currency)}" }
                        p { class: "pos-line", "Subtotal · {money(snapshot.subtotal_minor, &snapshot.currency)}" }
                        p { class: "pos-line", "Tax · {money(snapshot.tax_minor, &snapshot.currency)}" }
                        p { class: "pos-line", "Total · {money(snapshot.total_minor, &snapshot.currency)}" }
                        for pay in snapshot.payments.clone() {
                            p { class: "pos-line", "{receipt_method_label(&pay.method)} · {money(pay.amount_minor, &snapshot.currency)}" }
                            if pay.method == "cash" {
                                if let Some(change) = receipt_change(&pay) {
                                    p { class: "pos-line", "Tendered · {money(pay.tendered_minor.unwrap_or(0), &snapshot.currency)} · Change · {money(change, &snapshot.currency)}" }
                                }
                            }
                        }
                        if snapshot.room_charge {
                            p { class: "pos-muted", "Charged to hotel guest account · Pay at checkout" }
                        }
                        p { class: "pos-muted", "This document is not a tax invoice" }
                }
            }
        }
    }
}

pub fn pending_verify_ready(page: &PendingPage, evidence_id: &str) -> bool {
    page.can_verify && page.evidence.iter().any(|row| row.id == evidence_id)
}

#[allow(non_snake_case)]
pub fn PendingTransfers(port: Arc<dyn PosPort>, holding_slug: String) -> Element {
    let scope = port_scope(&holding_slug, &port, "");
    rsx! { PendingTransfersBodyView { key: "{scope}", port: TicketPort(port), holding_slug: holding_slug } }
}

#[component]
fn PendingTransfersBodyView(port: TicketPort, holding_slug: String) -> Element {
    PendingTransfersBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn PendingTransfersBody(port: Arc<dyn PosPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let pending = use_resource(move || {
        let p = first.clone();
        async move { p.list_pending_transfers().await }
    });
    let mut evidence_pick = use_signal(|| None::<String>);
    let mut verify_act = use_signal(|| None::<(String, i64, String, i64)>);
    let mut cancel_act = use_signal(|| None::<(String, i64)>);
    let second = port.clone();
    let verified = use_resource(move || {
        let p = second.clone();
        async move {
            match verify_act.read().clone() {
                Some((payment, version, bank, bank_version)) => {
                    p.verify_transfer(&payment, version, &bank, bank_version).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let third = port.clone();
    let cancelled = use_resource(move || {
        let p = third.clone();
        async move {
            match cancel_act.read().clone() {
                Some((payment, version)) => p.cancel_transfer(&payment, version).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let got = pending.read();
    let (page_ready, page_error, page_waiting) = match view((*got).as_ref()) {
        View::Ready(page) => (Some(page.clone()), None, false),
        View::Fail(error) => (None, Some(error.clone()), false),
        View::Wait => (None, None, true),
    };
    let got_verified = verified.read();
    let verified_error = match view((*got_verified).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let verified_done = matches!(view((*got_verified).as_ref()), View::Ready(Some(())));
    let got_cancelled = cancelled.read();
    let cancelled_error = match view((*got_cancelled).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let cancelled_done = matches!(view((*got_cancelled).as_ref()), View::Ready(Some(())));
    let busy = verify_act.read().is_some() && (*got_verified).is_none()
        || cancel_act.read().is_some() && (*got_cancelled).is_none();
    let uncertain_now = (verify_act.read().is_some() && verified_error.as_ref().is_some_and(uncertain))
        || (cancel_act.read().is_some() && cancelled_error.as_ref().is_some_and(uncertain));
    let evidence_now = evidence_pick.read().clone().unwrap_or_default();
    let retry_pending = Callback::new(move |_: ()| {
        let mut r = pending;
        r.restart();
    });
    let retry_verified = Callback::new(move |_: ()| {
        let mut r = verified;
        r.restart();
    });
    let retry_cancelled = Callback::new(move |_: ()| {
        let mut r = cancelled;
        r.restart();
    });
    let reload = Callback::new(move |_: ()| {
        if !uncertain_now {
            verify_act.set(None);
            cancel_act.set(None);
        }
        let mut r = pending;
        r.restart();
    });
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("Pending transfers", &holding_slug)}
            p { class: "pos-muted", "Bank transfers awaiting verification. A bill is not settled until Finance matches imported bank evidence." }
            if page_waiting {
                p { class: "pos-muted", "Loading pending transfers…" }
            }
            if let Some(error) = &page_error {
                {fail_block(error, retry_pending)}
            }
            if let Some(page) = &page_ready {
                if page.items.is_empty() {
                    p { class: "pos-muted", "No pending transfers." }
                }
                for item in page.items.clone() {
                    section { class: "pos-card", aria_label: "Pending transfer",
                        p { class: "pos-line", "Reference {item.reference} · {money(item.amount_minor, \"\")}" }
                        if page.can_verify {
                            p { class: "pos-muted", "Imported bank evidence" }
                            div { class: "pos-fields",
                                for bank in page.evidence.clone() {
                                    button {
                                        class: "pos-btn",
                                        type: "button",
                                        disabled: busy || uncertain_now,
                                        onclick: move |_| evidence_pick.set(Some(bank.id.clone())),
                                        "{bank.transaction_date} · {bank.external_id} · {money(bank.amount_minor, \"\")}"
                                    }
                                }
                            }
                            if page.evidence.is_empty() {
                                p { class: "pos-muted", "No matching imported bank row. Import the bank statement in Finance first." }
                            }
                            {
                                let verify_id = item.id.clone();
                                let item_version = item.version;
                                let verify_ready = pending_verify_ready(page, &evidence_now);
                                let found_bank = page.evidence.iter().find(|row| row.id == evidence_now).cloned();
                                rsx! {
                                    button {
                                        class: "pos-btn",
                                        type: "button",
                                        disabled: busy || uncertain_now || !verify_ready,
                                        onclick: move |_| {
                                            if let Some(bank) = &found_bank {
                                                verify_act.set(Some((verify_id.clone(), item_version, bank.id.clone(), bank.version)));
                                            }
                                        },
                                        "Verify transfer"
                                    }
                                }
                            }
                        }
                        if page.can_cancel {
                            button {
                                class: "pos-btn pos-btn-ghost",
                                type: "button",
                                disabled: busy || uncertain_now,
                                onclick: move |_| cancel_act.set(Some((item.id.clone(), item.version))),
                                "Cancel unverified reference"
                            }
                        }
                    }
                }
                if let Some(error) = &verified_error {
                    {fail_block(error, retry_verified)}
                }
                if let Some(error) = &cancelled_error {
                    {fail_block(error, retry_cancelled)}
                }
                if verified_done {
                    p { class: "pos-done", role: "status", "Transfer verified. Reload to confirm the bill settled." }
                }
                if cancelled_done {
                    p { class: "pos-done", role: "status", "Transfer reference cancelled. Reload to confirm." }
                }
                button {
                    class: "pos-btn pos-btn-ghost",
                    type: "button",
                    disabled: busy || uncertain_now,
                    onclick: move |_| reload.call(()),
                    "Reload transfers"
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadinessItem {
    pub label: String,
    pub ready: bool,
    pub owner: String,
    pub detail: String,
}

pub fn readiness_items(setup: Option<bool>, active_register: Option<bool>, open_shift: Option<bool>, products: Option<usize>) -> Vec<ReadinessItem> {
    let mut out = Vec::new();
    if let Some(enabled) = setup {
        out.push(ReadinessItem {
            label: "Accounting and sales setup".to_owned(),
            ready: enabled,
            owner: "POS administrator / Finance".to_owned(),
            detail: if enabled { "Configuration enabled" } else { "Complete setup and enable sales" }.to_owned(),
        });
    }
    if let Some(active) = active_register {
        out.push(ReadinessItem {
            label: "Active register".to_owned(),
            ready: active,
            owner: "POS administrator".to_owned(),
            detail: if active { "Ready" } else { "Activate a register in Settings" }.to_owned(),
        });
    }
    if let Some(open) = open_shift {
        out.push(ReadinessItem {
            label: "Open cash session".to_owned(),
            ready: open,
            owner: "Cashier".to_owned(),
            detail: if open { "Ready to sell" } else { "Open a session before the first sale" }.to_owned(),
        });
    }
    if let Some(count) = products {
        out.push(ReadinessItem {
            label: "Products in Commerce".to_owned(),
            ready: count > 0,
            owner: "Commerce".to_owned(),
            detail: if count > 0 { format!("{count} active products available") } else { "Add at least one product before the first sale".to_owned() },
        });
    }
    out
}

pub fn readiness_mark(item: &ReadinessItem) -> &'static str {
    if item.ready { "✓" } else { "○" }
}

#[allow(non_snake_case)]
pub fn PosReadiness(port: Arc<dyn PosPort>, holding_slug: String) -> Element {
    let scope = port_scope(&holding_slug, &port, "");
    rsx! { PosReadinessBodyView { key: "{scope}", port: TicketPort(port), holding_slug: holding_slug } }
}

#[component]
fn PosReadinessBodyView(port: TicketPort, holding_slug: String) -> Element {
    PosReadinessBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn PosReadinessBody(port: Arc<dyn PosPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let ops = use_resource(move || {
        let p = first.clone();
        async move { p.get_ops().await }
    });
    let second = port.clone();
    let settings = use_resource(move || {
        let p = second.clone();
        async move { p.get_settings().await }
    });
    let third = port.clone();
    let shifts = use_resource(move || {
        let p = third.clone();
        async move { p.list_shifts().await }
    });
    let got_ops = ops.read();
    let setup = match view((*got_ops).as_ref()) {
        View::Ready(page) => Some(page.enabled),
        _ => None,
    };
    let ops_error = match view((*got_ops).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let got_settings = settings.read();
    let active_register = match view((*got_settings).as_ref()) {
        View::Ready(page) => Some(page.registers.iter().any(|row| row.active)),
        _ => None,
    };
    let products = match view((*got_settings).as_ref()) {
        View::Ready(page) => Some(page.items.iter().filter(|row| row.enabled).count()),
        _ => None,
    };
    let settings_error = match view((*got_settings).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let got_shifts = shifts.read();
    let open_shift = match view((*got_shifts).as_ref()) {
        View::Ready(page) => Some(page.items.iter().any(|row| row.state == "open")),
        _ => None,
    };
    let shifts_error = match view((*got_shifts).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let items = readiness_items(setup, active_register, open_shift, products);
    let missing = items.iter().filter(|item| !item.ready).count();
    let blocked = ops_error.is_some() || settings_error.is_some() || shifts_error.is_some();
    let retry_ops = Callback::new(move |_: ()| {
        let mut r = ops;
        r.restart();
    });
    let retry_settings = Callback::new(move |_: ()| {
        let mut r = settings;
        r.restart();
    });
    let retry_shifts = Callback::new(move |_: ()| {
        let mut r = shifts;
        r.restart();
    });
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("Ready to sell", &holding_slug)}
            if items.is_empty() {
                p { class: "pos-muted", "Loading readiness…" }
            }
            if let Some(error) = &ops_error {
                {fail_block(error, retry_ops)}
            }
            if let Some(error) = &settings_error {
                {fail_block(error, retry_settings)}
            }
            if let Some(error) = &shifts_error {
                {fail_block(error, retry_shifts)}
            }
            section { class: "pos-card", aria_label: "Ready to sell",
                if missing == 0 && !items.is_empty() && !blocked {
                    h3 { class: "pos-h3", "Ready" }
                }
                if missing > 0 {
                    h3 { class: "pos-h3", "{missing} to prepare" }
                }
                for item in items {
                    p { class: "pos-line", "{readiness_mark(&item)} {item.label} · {item.owner} · {item.detail}" }
                }
            }
        }
    }
}

pub fn package_notice_text(notice: Option<&PackageNotice>) -> Option<&'static str> {
    match notice {
        None => None,
        Some(access) if access.new_work => None,
        Some(access) if access.settle_existing => {
            Some("New sales are unavailable. You can finish existing payments, refunds and closing with your current authority.")
        }
        Some(_) => Some("Saved history is available. The current package does not permit transactions."),
    }
}

#[allow(non_snake_case)]
pub fn PosPackageNotice(port: Arc<dyn PosPort>, holding_slug: String) -> Element {
    let scope = port_scope(&holding_slug, &port, "");
    rsx! { PosPackageNoticeBodyView { key: "{scope}", port: TicketPort(port), holding_slug: holding_slug } }
}

#[component]
fn PosPackageNoticeBodyView(port: TicketPort, holding_slug: String) -> Element {
    PosPackageNoticeBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn PosPackageNoticeBody(port: Arc<dyn PosPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let package = use_resource(move || {
        let p = first.clone();
        async move { p.get_package().await }
    });
    let got = package.read();
    let text = match view((*got).as_ref()) {
        View::Ready(found) => package_notice_text(found.as_ref()),
        _ => None,
    };
    rsx! {
        if let Some(message) = text {
            div { class: "pos-root",
                style { "{CSS}" }
                section { class: "pos-card", aria_label: "Package access",
                    p { class: "pos-muted", "{message}" }
                }
            }
        } else {
            div { aria_label: "Package access {holding_slug}" }
        }
    }
}

pub fn pos_report_section_ok(section: &str) -> bool {
    section.is_empty() || section == "overview"
}

pub fn pos_report_close(page: &DayClosePage, id: &str) -> Option<DayClose> {
    if id.is_empty() {
        return None;
    }
    page.items.iter().find(|row| row.id == id).cloned()
}

pub fn pos_report_matches(close: &DayClose, report: &DayReport) -> bool {
    close.company_id == report.company_id
        && close.branch_id == report.branch_id
        && close.business_date == report.business_date
}

pub fn pos_report_denied(error: &PosError) -> bool {
    revoked(error)
}

async fn load_pos_report(
    port: &dyn PosPort,
    id: &str,
    section: &str,
) -> Result<Option<(DayClose, Option<DayReport>)>, PosError> {
    if !pos_report_section_ok(section) || id.is_empty() {
        return Ok(None);
    }
    let closes = port.list_day_closes().await?;
    match pos_report_close(&closes, id) {
        Some(close) => {
            let report = port.get_day_report(&close.branch_id, &close.business_date).await?;
            match report {
                Some(report) if pos_report_matches(&close, &report) => {
                    Ok(Some((close, Some(report))))
                }
                Some(_) => Ok(None),
                None => Ok(Some((close, None))),
            }
        }
        None => {
            if closes.items.len() >= 90 {
                Err(PosError::Unavailable(
                    "day close beyond the newest 90 closes".to_owned(),
                ))
            } else {
                Ok(None)
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn DayReportRecord(port: Arc<dyn PosPort>, holding_slug: String, id: String, section: String) -> Element {
    let scope_id = format!("{id}\u{1f}{section}");
    let scope = port_scope(&holding_slug, &port, &scope_id);
    rsx! { DayReportRecordBodyView { key: "{scope}", port: TicketPort(port), holding_slug: holding_slug, id: id, section: section } }
}

#[component]
fn DayReportRecordBodyView(port: TicketPort, holding_slug: String, id: String, section: String) -> Element {
    DayReportRecordBody(port.0, holding_slug, id, section)
}

#[allow(non_snake_case)]
fn DayReportRecordBody(port: Arc<dyn PosPort>, holding_slug: String, id: String, section: String) -> Element {
    if !pos_report_section_ok(&section) {
        return rsx! {
            div { class: "pos-root",
                style { "{CSS}" }
                {head("POS report", &holding_slug)}
                {not_found("POS report section")}
            }
        };
    }
    let scope_now = port_scope(&holding_slug, &port, &format!("{id}\u{1f}{section}"));
    let mut held = use_signal(|| (port.clone(), scope_now.clone()));
    let held_now = held.read().clone();
    if held_now.1 != scope_now || !Arc::ptr_eq(&held_now.0, &port) {
        held.set((port.clone(), scope_now.clone()));
    }
    let want = id.clone();
    let sec = section.clone();
    let record = use_resource(move || {
        let want = want.clone();
        let sec = sec.clone();
        async move {
            let (p, tag) = held.read().clone();
            let out = load_pos_report(&*p, &want, &sec).await;
            (tag, out)
        }
    });
    let got = record.read();
    let (ready, error, waiting) = match scoped_view((*got).as_ref(), &scope_now) {
        View::Ready(found) => ((*found).clone(), None, false),
        View::Fail(error) => (None, Some(error.clone()), false),
        View::Wait => (None, None, true),
    };
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("POS report", &holding_slug)}
            if waiting {
                p { class: "pos-muted", "Loading POS report…" }
            } else if let Some(error) = &error {
                {fail_block(error, retry_or_refresh(error, retry, refresh))}
            } else if ready.is_none() {
                {not_found("POS report")}
            } else if let Some((close, report)) = &ready {
                {day_close_detail(close)}
                if let Some(report) = report {
                    {day_report_detail(report)}
                }
            }
        }
    }
}

pub fn front_desk_ticket_ok(ticket: &Ticket, id: &str) -> bool {
    !id.is_empty() && ticket.sale.id == id && (ticket.can_sell || ticket.can_read)
}

pub fn front_desk_shift_ok(shift: &Shift, id: &str) -> bool {
    !id.is_empty() && shift.id == id
}

pub fn front_desk_initial_ok(page: &InitialPage, id: &str) -> bool {
    !id.is_empty()
        && page
            .record
            .as_ref()
            .is_some_and(|record| record.id == id)
}

pub fn front_desk_kind_ok(kind: &str) -> bool {
    matches!(
        kind,
        "pos_sale" | "pos_shift" | "pos_receipt" | "pos_day_report" | "pos_initial_stock"
    )
}

pub fn front_desk_section_ok(section: &str) -> bool {
    pos_report_section_ok(section)
}

pub fn front_desk_record_ok(kind: &str, section: &str) -> bool {
    front_desk_kind_ok(kind) && front_desk_section_ok(section)
}

#[allow(non_snake_case)]
pub fn FrontDeskRecord(
    port: Arc<dyn PosPort>,
    holding_slug: String,
    record_kind: String,
    id: String,
    record_section: String,
) -> Element {
    if !front_desk_record_ok(&record_kind, &record_section) {
        return rsx! {
            div { class: "pos-root",
                style { "{CSS}" }
                {head("Front-desk record", &holding_slug)}
                section { class: "pos-card", aria_label: "Front-desk record",
                    {not_found("Front-desk record")}
                }
            }
        };
    }
    match record_kind.as_str() {
        "pos_sale" => sale_record(port, holding_slug, id, true),
        "pos_shift" => ShiftRecord(port, holding_slug, id),
        "pos_receipt" => receipt_record(port, holding_slug, id, record_section),
        "pos_day_report" => DayReportRecord(port, holding_slug, id, record_section),
        _ => InitialStockRecord(port, holding_slug, id),
    }
}

pub fn front_desk_app_ok(app: &str) -> bool {
    app == "pms"
}

pub fn pos_front_desk_denied(_app: &str) -> bool {
    true
}

#[allow(non_snake_case)]
pub fn FrontDesk(_port: Arc<dyn PosPort>, holding_slug: String) -> Element {
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("Front desk", &holding_slug)}
            section { class: "pos-card", aria_label: "Front desk",
                {not_found("Front desk")}
            }
        }
    }
}

pub fn reservation_app_ok(app: &str) -> bool {
    app == "pms"
}

pub fn pos_reservation_denied(_app: &str) -> bool {
    true
}

#[allow(non_snake_case)]
pub fn Reservations(_port: Arc<dyn PosPort>, holding_slug: String) -> Element {
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("Reservations", &holding_slug)}
            section { class: "pos-card", aria_label: "Reservations",
                {not_found("Reservations")}
            }
        }
    }
}

pub fn reservation_record_ok(app: &str, kind: &str, section: &str) -> bool {
    reservation_app_ok(app)
        && matches!(
            kind,
            "pms_record" | "pms_entry" | "pms_hotel_sources" | "pms_hotel_record"
        )
        && section == "overview"
}

#[allow(non_snake_case)]
pub fn ReservationRecord(
    _port: Arc<dyn PosPort>,
    holding_slug: String,
    _record_kind: String,
    _id: String,
    _record_section: String,
) -> Element {
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("Reservation", &holding_slug)}
            section { class: "pos-card", aria_label: "Reservation record",
                {not_found("Reservation")}
            }
        }
    }
}

pub fn guest_account_app_ok(app: &str) -> bool {
    app == "pms"
}

pub fn pos_guest_account_denied(_app: &str) -> bool {
    true
}

#[allow(non_snake_case)]
pub fn GuestAccounts(_port: Arc<dyn PosPort>, holding_slug: String) -> Element {
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("Guest accounts", &holding_slug)}
            section { class: "pos-card", aria_label: "Guest accounts",
                {not_found("Guest accounts")}
            }
        }
    }
}

pub fn guest_account_record_ok(app: &str, kind: &str, section: &str) -> bool {
    guest_account_app_ok(app)
        && matches!(
            kind,
            "pms_record" | "pms_entry" | "pms_hotel_sources" | "pms_hotel_record"
        )
        && section == "overview"
}

#[allow(non_snake_case)]
pub fn GuestAccountRecord(
    _port: Arc<dyn PosPort>,
    holding_slug: String,
    _record_kind: String,
    _id: String,
    _record_section: String,
) -> Element {
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("Guest account", &holding_slug)}
            section { class: "pos-card", aria_label: "Guest account record",
                {not_found("Guest account")}
            }
        }
    }
}

pub fn housekeeping_record_app_ok(app: &str) -> bool {
    app == "pms"
}

pub fn housekeeping_record_ok(app: &str, kind: &str, section: &str) -> bool {
    housekeeping_record_app_ok(app)
        && matches!(
            kind,
            "pms_record" | "pms_entry" | "pms_hotel_sources" | "pms_hotel_record"
        )
        && section == "overview"
}

pub fn pos_housekeeping_record_denied(_app: &str) -> bool {
    true
}

#[allow(non_snake_case)]
pub fn HousekeepingRecord(
    _port: Arc<dyn PosPort>,
    holding_slug: String,
    _record_kind: String,
    _id: String,
    _record_section: String,
) -> Element {
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("Housekeeping", &holding_slug)}
            section { class: "pos-card", aria_label: "Housekeeping record",
                {not_found("Housekeeping record")}
            }
        }
    }
}

pub fn rooms_record_app_ok(app: &str) -> bool {
    app == "pms"
}

pub fn rooms_record_ok(app: &str, kind: &str, section: &str) -> bool {
    rooms_record_app_ok(app)
        && matches!(
            kind,
            "pms_record" | "pms_entry" | "pms_hotel_sources" | "pms_hotel_record"
        )
        && section == "overview"
}

pub fn pos_rooms_record_denied(_app: &str) -> bool {
    true
}

#[allow(non_snake_case)]
pub fn Rooms(_port: Arc<dyn PosPort>, holding_slug: String) -> Element {
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("Rooms", &holding_slug)}
            section { class: "pos-card", aria_label: "Rooms",
                {not_found("Rooms")}
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn RoomsRecord(
    _port: Arc<dyn PosPort>,
    holding_slug: String,
    _record_kind: String,
    _id: String,
    _record_section: String,
) -> Element {
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("Room", &holding_slug)}
            section { class: "pos-card", aria_label: "Room record",
                {not_found("Room")}
            }
        }
    }
}

pub fn night_audit_record_app_ok(app: &str) -> bool {
    app == "pms"
}

pub fn night_audit_record_ok(app: &str, kind: &str, section: &str) -> bool {
    night_audit_record_app_ok(app)
        && matches!(
            kind,
            "pms_record" | "pms_entry" | "pms_hotel_sources" | "pms_hotel_record"
        )
        && section == "overview"
}

pub fn pos_night_audit_record_denied(_app: &str) -> bool {
    true
}

#[allow(non_snake_case)]
pub fn NightAuditRecord(
    _port: Arc<dyn PosPort>,
    holding_slug: String,
    _record_kind: String,
    _id: String,
    _record_section: String,
) -> Element {
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("Night audit record", &holding_slug)}
            section { class: "pos-card", aria_label: "Night audit record",
                {not_found("Night audit record")}
            }
        }
    }
}

pub fn notification_app_ok(app: &str) -> bool {
    matches!(app, "pos" | "pms")
}

pub fn pos_notification_denied(app: &str) -> bool {
    !notification_app_ok(app)
}

fn on_off(value: bool) -> &'static str {
    if value { "on" } else { "off" }
}

fn quiet_text(minute: i64) -> String {
    let minute = minute.rem_euclid(1440);
    format!("{:02}:{:02}", minute / 60, minute % 60)
}

pub fn notification_lines(settings: &PushSettings) -> Vec<String> {
    if !settings.available {
        return vec!["Push is not configured for this workspace".to_owned()];
    }
    let mut lines = vec![format!("Devices: {}", settings.device_count)];
    match &settings.preferences {
        None => lines.push("Preferences are unavailable".to_owned()),
        Some(preferences) => {
            lines.push(format!(
                "Push notifications: {}",
                on_off(preferences.enabled)
            ));
            lines.push(format!("Work messages: {}", on_off(preferences.work_enabled)));
            lines.push(format!("Mentions: {}", on_off(preferences.mention_enabled)));
            lines.push(format!("System: {}", on_off(preferences.system_enabled)));
            lines.push(format!("Calendar: {}", on_off(preferences.calendar_enabled)));
            lines.push(format!("Notices: {}", on_off(preferences.notice_enabled)));
            match (
                preferences.quiet_start_minute,
                preferences.quiet_end_minute,
            ) {
                (Some(start), Some(end)) => lines
                    .push(format!("Quiet hours: {}-{}", quiet_text(start), quiet_text(end))),
                (Some(start), None) => {
                    lines.push(format!("Quiet hours start: {}", quiet_text(start)))
                }
                (None, Some(end)) => {
                    lines.push(format!("Quiet hours end: {}", quiet_text(end)))
                }
                (None, None) => {}
            }
        }
    }
    lines
}

#[allow(non_snake_case)]
pub fn Notifications(port: Arc<dyn PosPort>, holding_slug: String, app: String) -> Element {
    if pos_notification_denied(&app) {
        return rsx! {
            div { class: "pos-root",
                style { "{CSS}" }
                {head("Notifications", &holding_slug)}
                section { class: "pos-card", aria_label: "Notifications",
                    {not_found("Notifications")}
                }
            }
        };
    }
    let scope = port_scope(&holding_slug, &port, "");
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("Notifications", &holding_slug)}
            div { key: "{scope}",
                NotificationsBodyView { port: TicketPort(port) }
            }
        }
    }
}

#[component]
fn NotificationsBodyView(port: TicketPort) -> Element {
    NotificationsBody(port.0)
}

#[allow(non_snake_case)]
fn NotificationsBody(port: Arc<dyn PosPort>) -> Element {
    let first = port.clone();
    let settings = use_resource(move || {
        let p = first.clone();
        async move { p.get_push_settings().await }
    });
    let got = settings.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = settings;
        r.restart();
    });
    let retry2 = retry.clone();
    rsx! {
        section { class: "pos-card", aria_label: "Notifications",
            match view((*got).as_ref()) {
                View::Wait => rsx! { p { class: "pos-muted", "Loading…" } },
                View::Fail(error) => fail_block(error, retry),
                View::Ready(settings) => rsx! {
                    for line in notification_lines(settings) {
                        p { class: "pos-muted", "{line}" }
                    }
                    if settings.available && settings.preferences.is_none() {
                        button {
                            class: "pos-btn pos-btn-ghost",
                            onclick: move |_| retry2.call(()),
                            "Try again"
                        }
                    }
                },
            }
        }
    }
}

pub fn today_record_app_ok(app: &str) -> bool {
    app == "pms"
}

pub fn today_record_ok(app: &str, kind: &str, section: &str) -> bool {
    today_record_app_ok(app)
        && matches!(
            kind,
            "pms_record" | "pms_entry" | "pms_hotel_sources" | "pms_hotel_record"
        )
        && section == "overview"
}

pub fn pos_today_record_denied(_app: &str) -> bool {
    true
}

#[allow(non_snake_case)]
pub fn TodayRecord(
    _port: Arc<dyn PosPort>,
    holding_slug: String,
    _record_kind: String,
    _id: String,
    _record_section: String,
) -> Element {
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("Today record", &holding_slug)}
            section { class: "pos-card", aria_label: "Today record",
                {not_found("Today record")}
            }
        }
    }
}

pub fn cashier_app_ok(app: &str) -> bool {
    app == "pms"
}

pub fn pos_cashier_denied(_app: &str) -> bool {
    true
}

#[allow(non_snake_case)]
pub fn Cashier(_port: Arc<dyn PosPort>, holding_slug: String) -> Element {
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("Cashier", &holding_slug)}
            section { class: "pos-card", aria_label: "Cashier",
                {not_found("Cashier")}
            }
        }
    }
}

pub fn front_login_app_ok(app: &str) -> bool {
    app == "pos"
}

pub fn pos_front_login_denied(app: &str) -> bool {
    !front_login_app_ok(app)
}

pub fn front_login_next(value: Option<&str>) -> String {
    let Some(value) = value else {
        return "/".to_owned();
    };
    if value.is_empty()
        || !value.starts_with('/')
        || value.starts_with("//")
        || value.contains('\\')
        || value.contains(['\r', '\n'])
    {
        return "/".to_owned();
    }
    let no_hash = value.split('#').next().unwrap_or(value);
    let (path, query) = match no_hash.split_once('?') {
        Some((head, tail)) => (head, Some(tail)),
        None => (no_hash, None),
    };
    let join = |base: &str| match query {
        Some(tail) if !tail.is_empty() => format!("{base}?{tail}"),
        _ => base.to_owned(),
    };
    if matches!(
        path,
        "/" | "/login" | "/forgot-password" | "/verify-email" | "/reset-password"
    ) {
        return join(path);
    }
    let mut segs: Vec<String> = Vec::new();
    for seg in path.split('/').filter(|seg| !seg.is_empty()) {
        let low = seg.replace("%2e", ".").replace("%2E", ".");
        match low.as_str() {
            "." => {}
            ".." => {
                segs.pop();
            }
            _ => segs.push(seg.to_owned()),
        }
    }
    if segs.len() < 2
        || matches!(
            segs[0].as_str(),
            "holdings" | "platform" | "api" | "front" | "front-access"
        )
        || segs.iter().any(|seg| {
            seg.is_empty()
                || !seg
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
        })
    {
        return "/".to_owned();
    }
    let mut out = format!("/{}", segs.join("/"));
    if path.ends_with('/') {
        out.push('/');
    }
    join(&out)
}

pub fn front_login_expired(reason: Option<&str>) -> bool {
    reason.is_some_and(|value| !value.is_empty())
}

#[allow(non_snake_case)]
pub fn FrontAccessLogin(
    _port: Arc<dyn PosPort>,
    app: String,
    next: Option<String>,
    reason: Option<String>,
) -> Element {
    if pos_front_login_denied(&app) {
        return rsx! {
            div { class: "pos-root",
                style { "{CSS}" }
                {head("Staff sign in", &app)}
                section { class: "pos-card", aria_label: "Staff sign in",
                    {not_found("Staff sign in")}
                }
            }
        };
    }
    let safe_next = front_login_next(next.as_deref());
    let expired = front_login_expired(reason.as_deref());
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("Staff sign in", &app)}
            section { class: "pos-card", aria_label: "Staff sign in",
                p { class: "pos-eyebrow", "POINT OF SALE" }
                p { class: "pos-muted", "Ready for the next sale today? Sign in with your staff account to pick up work at a location you are authorized to use." }
                if expired {
                    p { class: "pos-muted", role: "status", "Your session has expired. Please sign in again." }
                }
                p { class: "pos-muted", "Staff sign-in is handled by the shared front-access handler." }
                div { class: "pos-actions",
                    a { class: "pos-btn pos-btn-primary", href: "{safe_next}", "Continue" }
                    a { class: "pos-btn pos-btn-ghost", href: "/forgot-password", "Forgot password?" }
                }
            }
        }
    }
}

pub fn front_reset_link_ok(token: Option<&str>, error: Option<&str>) -> bool {
    token.is_some_and(|value| !value.trim().is_empty())
        && error.is_none_or(|value| value.is_empty())
}

#[allow(non_snake_case)]
pub fn FrontAccessResetPassword(
    _port: Arc<dyn PosPort>,
    app: String,
    token: Option<String>,
    error: Option<String>,
) -> Element {
    if pos_front_login_denied(&app) {
        return rsx! {
            div { class: "pos-root",
                style { "{CSS}" }
                {head("Set a new password", &app)}
                section { class: "pos-card", aria_label: "Set a new password",
                    {not_found("Set a new password")}
                }
            }
        };
    }
    if !front_reset_link_ok(token.as_deref(), error.as_deref()) {
        return rsx! {
            div { class: "pos-root",
                style { "{CSS}" }
                {head("Set a new password", &app)}
                section { class: "pos-card", aria_label: "Set a new password",
                    p { class: "pos-eyebrow", "POINT OF SALE" }
                    p { class: "pos-muted", role: "alert",
                        "Reset link unavailable. This link is invalid, expired, or has been replaced by a newer request."
                    }
                    div { class: "pos-actions",
                        a { class: "pos-btn pos-btn-ghost", href: "/forgot-password", "Request a new reset link" }
                        a { class: "pos-btn pos-btn-ghost", href: "/login", "Sign in" }
                    }
                }
            }
        };
    }
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("Set a new password", &app)}
            section { class: "pos-card", aria_label: "Set a new password",
                p { class: "pos-eyebrow", "POINT OF SALE" }
                p { class: "pos-muted", "Set a new password for your staff account, then sign in." }
                p { class: "pos-muted", "Staff password reset is handled by the shared front-access handler." }
                div { class: "pos-actions",
                    a { class: "pos-btn pos-btn-primary", href: "/login", "Sign in" }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn FrontAccessVerifyEmail(
    _port: Arc<dyn PosPort>,
    app: String,
) -> Element {
    if pos_front_login_denied(&app) {
        return rsx! {
            div { class: "pos-root",
                style { "{CSS}" }
                {head("Verify your email", &app)}
                section { class: "pos-card", aria_label: "Verify your email",
                    {not_found("Verify your email")}
                }
            }
        };
    }
    rsx! {
        div { class: "pos-root",
            style { "{CSS}" }
            {head("Verify your email", &app)}
            section { class: "pos-card", aria_label: "Verify your email",
                p { class: "pos-eyebrow", "POINT OF SALE" }
                p { class: "pos-muted", "Verify your email for your staff account, then sign in." }
                p { class: "pos-muted", "Email verification is handled by the shared front-access handler." }
                div { class: "pos-actions",
                    a { class: "pos-btn pos-btn-primary", href: "/login", "Sign in" }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::PairStatusReceipt;

    #[test]
    fn ctx_scope_changes_on_switch() {
        let base = ctx_scope("acme", 0x1000, "sale-1");
        assert_eq!(base, ctx_scope("acme", 0x1000, "sale-1"));
        assert_ne!(base, ctx_scope("northstar", 0x1000, "sale-1"));
        assert_ne!(base, ctx_scope("acme", 0x2000, "sale-1"));
        assert_ne!(base, ctx_scope("acme", 0x1000, "sale-2"));
    }

    #[test]
    fn port_scope_keeps_same_actor_and_rejects_prior_actor() {
        let stamp = "acme\u{1f}co1\u{1f}asg1\u{1f}u1";
        let base = scoped_key("acme", stamp, "sale-1");
        assert_eq!(base, scoped_key("acme", stamp, "sale-1"));
        assert_ne!(base, scoped_key("acme", "acme\u{1f}co2\u{1f}asg1\u{1f}u1", "sale-1"));
        assert_ne!(base, scoped_key("acme", "acme\u{1f}co1\u{1f}asg1\u{1f}u2", "sale-1"));
        assert_ne!(base, scoped_key("acme", stamp, "sale-2"));
        assert_ne!(base, scoped_key("northstar", stamp, "sale-1"));
    }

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
            id: String::new(),
            version: 0,
            payer_email: String::new(),
            checkout_url: String::new(),
            qr_data: String::new(),
            provider_confirmed: false,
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
            can_read: true,
            can_approve: true,
            refunds,
            refunds_known,
            room_charge_enabled: false,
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
    fn revoked_terminal_hides_sale_and_refreshes_without_retry() {
        assert!(revoked(&PosError::Forbidden));
        assert!(revoked(&PosError::Unauthorized));
        assert!(!revoked(&PosError::Unavailable("connection lost".to_owned())));
        assert!(!revoked(&PosError::Conflict("Reload this ticket.".to_owned())));
        assert!(!revoked(&PosError::Invalid("bad request".to_owned())));
        assert!(!revoked(&PosError::NotFound));
        assert!(refresh_only(&PosError::Forbidden));
        assert!(refresh_only(&PosError::Unauthorized));
        assert!(refresh_only(&PosError::Conflict("Reload this ticket.".to_owned())));
        assert!(!refresh_only(&PosError::Unavailable("connection lost".to_owned())));
        assert!(!refresh_only(&PosError::Invalid("bad request".to_owned())));
        assert!(!ticket_shown(Some(&PosError::Forbidden), None));
        assert!(!ticket_shown(Some(&PosError::Unauthorized), None));
        assert!(ticket_shown(Some(&PosError::Unavailable("connection lost".to_owned())), None));
        assert!(ticket_shown(Some(&PosError::Conflict("Reload this ticket.".to_owned())), None));
        assert!(ticket_shown(None, None));
        assert!(!ticket_shown(None, Some(&PosError::Forbidden)));
        assert!(!ticket_shown(None, Some(&PosError::Unauthorized)));
        assert!(ticket_shown(None, Some(&PosError::Unavailable("connection lost".to_owned()))));
        assert!(ticket_shown(None, Some(&PosError::Conflict("Reload this ticket.".to_owned()))));
        assert!(!ticket_shown(
            Some(&PosError::Unavailable("connection lost".to_owned())),
            Some(&PosError::Forbidden)
        ));
        assert!(ticket_shown(
            Some(&PosError::Unavailable("connection lost".to_owned())),
            Some(&PosError::Unavailable("connection lost".to_owned()))
        ));
    }

    #[test]
    fn lookup_pending_and_current_block_duplicate_and_stale() {
        assert!(lookup_pending(Some("R-1"), true));
        assert!(!lookup_pending(Some("R-1"), false));
        assert!(!lookup_pending(None, true));
        assert!(!lookup_pending(None, false));
        assert!(lookup_current("R-1", Some("R-1")));
        assert!(lookup_current("  R-1  ", Some("R-1")));
        assert!(!lookup_current("R-2", Some("R-1")));
        assert!(!lookup_current("R-1", None));
        assert!(!lookup_current("", Some("R-1")));
    }

    #[test]
    fn advance_refund_reconciled_requires_open_matching_refund() {
        let held: RetAct = (
            2,
            "Customer cancelled".to_owned(),
            Vec::new(),
            None,
            "nonce-adv-1".to_owned(),
            7500,
        );
        let mut prior = refund("completed", 3);
        prior.lines = Vec::new();
        prior.amount_minor = 7500;
        let mut t = ticket(10000, Vec::new(), vec![prior], true);
        assert!(!ret_reconciled(&t, &held));
        t.refunds[0].state = "rejected".to_owned();
        assert!(!ret_reconciled(&t, &held));
        t.refunds[0].state = "failed".to_owned();
        assert!(!ret_reconciled(&t, &held));
        t.refunds[0].state = "requested".to_owned();
        assert!(ret_reconciled(&t, &held));
        t.refunds[0].amount_minor = 1000;
        assert!(!ret_reconciled(&t, &held));
        t.refunds[0].amount_minor = 7500;
        t.refunds_known = false;
        assert!(!ret_reconciled(&t, &held));
    }

    #[test]
    fn advance_refund_request_resolved_requires_open_matching_refund() {
        let held: RetAct = (
            2,
            "Customer cancelled".to_owned(),
            Vec::new(),
            None,
            "nonce-adv-1".to_owned(),
            7500,
        );
        let mut prior = refund("completed", 3);
        prior.lines = Vec::new();
        prior.amount_minor = 7500;
        let mut t = ticket(10000, Vec::new(), vec![prior], true);
        assert!(!ret_request_resolved(&t, &held));
        assert_eq!(ret_request_resolved(&t, &held), ret_reconciled(&t, &held));
        t.refunds[0].state = "rejected".to_owned();
        assert!(!ret_request_resolved(&t, &held));
        t.refunds[0].state = "succeeded".to_owned();
        assert!(!ret_request_resolved(&t, &held));
        t.refunds[0].state = "failed".to_owned();
        assert!(!ret_request_resolved(&t, &held));
        for state in ["requested", "approved", "processing", "exception"] {
            t.refunds[0].state = state.to_owned();
            assert!(ret_request_resolved(&t, &held), "open {state} must resolve");
            assert_eq!(ret_request_resolved(&t, &held), ret_reconciled(&t, &held));
        }
        t.refunds[0].state = "requested".to_owned();
        t.refunds[0].sale_id = "sale-2".to_owned();
        assert!(!ret_request_resolved(&t, &held));
        t.refunds[0].sale_id = "sale-1".to_owned();
        t.refunds[0].amount_minor = 1000;
        assert!(!ret_request_resolved(&t, &held));
        t.refunds[0].amount_minor = 7500;
        t.refunds[0].lines = vec![("line-1".to_owned(), 1000, true)];
        assert!(!ret_request_resolved(&t, &held));
        t.refunds[0].lines = Vec::new();
        t.refunds_known = false;
        assert!(!ret_request_resolved(&t, &held));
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
    fn pay_success_current_rejects_stale_in_flight_completion() {
        let held = (3, 10000, 0);
        let mut settled = ticket(10000, vec![pay(10000, 0)], Vec::new(), true);
        assert!(pay_success_current(true, Some(&held), Some(&settled)));
        settled.version = 3;
        settled.payments = Vec::new();
        assert!(pay_success_current(true, Some(&held), Some(&settled)));
        settled.version = 5;
        assert!(!pay_success_current(true, Some(&held), Some(&settled)));
        assert!(!pay_success_current(true, None, Some(&settled)));
        assert!(!pay_success_current(false, Some(&held), Some(&settled)));
        assert!(!pay_success_current(true, Some(&(3, i64::MAX, 1)), Some(&settled)));
    }

    #[test]
    fn tender_timeout_stays_locked_until_manual_reconciliation() {
        assert!(payment_outcome_unknown(true, false));
        assert!(payment_outcome_unknown(false, true));
        assert!(payment_outcome_unknown(true, true));
        assert!(!payment_outcome_unknown(false, false));
        let text = payment_reconcile_text();
        assert!(text.contains("Refresh this ticket"));
        assert!(text.contains("Receipt timeline"));
        assert!(!text.contains("Existing payments"));
        assert!(text.contains("second payment"));
        assert!(text.contains("new sale"));
    }

    #[test]
    fn tender_ready_matches_server_rules() {
        let open = ticket(10000, Vec::new(), Vec::new(), true);
        assert!(tender_ready(&open, "transfer", 10000, "REF-1", ""));
        assert!(!tender_ready(&open, "transfer", 10000, " x ", ""));
        assert!(!tender_ready(&open, "edc", 10000, "", ""));
        assert!(tender_ready(&open, "stripe_card", 10000, "", ""));
        assert!(!tender_ready(&open, "stripe_promptpay", 10000, "", "payer"));
        assert!(tender_ready(&open, "stripe_promptpay", 10000, "", "payer@example.com"));
        assert!(!tender_ready(&open, "cash", 10000, "", ""));
        assert!(!tender_ready(&open, "transfer", 9999, "REF-1", ""));
        assert!(!tender_ready(&open, "transfer", 0, "REF-1", ""));
        let mut denied = ticket(10000, Vec::new(), Vec::new(), true);
        denied.can_sell = false;
        assert!(!tender_ready(&denied, "transfer", 10000, "REF-1", ""));
        let mut completed = ticket(10000, Vec::new(), Vec::new(), true);
        completed.sale.state = "completed".to_owned();
        assert!(!tender_ready(&completed, "transfer", 10000, "REF-1", ""));
        let mut pending = ticket(10000, Vec::new(), Vec::new(), true);
        pending.payments = vec![Pay {
            state: "pending".to_owned(),
            method: "transfer".to_owned(),
            amount_minor: 10000,
            refunded_minor: 0,
            id: String::new(),
            version: 0,
            payer_email: String::new(),
            checkout_url: String::new(),
            qr_data: String::new(),
            provider_confirmed: false,
        }];
        assert!(!tender_ready(&pending, "transfer", 10000, "REF-1", ""));
    }

    #[test]
    fn tender_landed_clears_pending_and_requested_on_refresh() {
        fn tender_pay(method: &str, state: &str, amount_minor: i64) -> Pay {
            Pay {
                state: state.to_owned(),
                method: method.to_owned(),
                amount_minor,
                refunded_minor: 0,
                id: String::new(),
                version: 0,
                payer_email: String::new(),
                checkout_url: String::new(),
                qr_data: String::new(),
                provider_confirmed: false,
            }
        }
        let held: TenderAct = (3, "transfer".to_owned(), 10000, 0, "REF-1".to_owned(), String::new());
        let pending = ticket(10000, vec![tender_pay("transfer", "pending", 10000)], Vec::new(), true);
        assert!(tender_landed(&pending, &held));
        let requested = ticket(10000, vec![tender_pay("stripe_promptpay", "requested", 10000)], Vec::new(), true);
        let promptpay_held: TenderAct = (3, "stripe_promptpay".to_owned(), 10000, 0, String::new(), "payer@example.com".to_owned());
        assert!(tender_landed(&requested, &promptpay_held));
        let succeeded = ticket(10000, vec![tender_pay("edc", "succeeded", 10000)], Vec::new(), true);
        let edc_held: TenderAct = (3, "edc".to_owned(), 10000, 0, "REF-1".to_owned(), String::new());
        assert!(tender_landed(&succeeded, &edc_held));
        let mut same_version = pending.clone();
        same_version.version = 3;
        assert!(!tender_landed(&same_version, &held));
        let cash_only = ticket(10000, vec![pay(10000, 0)], Vec::new(), true);
        assert!(!tender_landed(&cash_only, &held));
        let partial = ticket(10000, vec![tender_pay("transfer", "pending", 4000)], Vec::new(), true);
        assert!(!tender_landed(&partial, &held));
        let cancelled = ticket(10000, vec![tender_pay("transfer", "cancelled", 10000)], Vec::new(), true);
        assert!(!tender_landed(&cancelled, &held));
        let exception = ticket(10000, vec![tender_pay("transfer", "exception", 10000)], Vec::new(), true);
        assert!(!tender_landed(&exception, &held));
        assert!(!tender_landed(&ticket(10000, Vec::new(), Vec::new(), true), &held));
    }

    #[test]
    fn pay_retry_and_cancel_gates_and_landed() {
        fn stripe(method: &str, state: &str) -> Pay {
            Pay {
                state: state.to_owned(),
                method: method.to_owned(),
                amount_minor: 10000,
                refunded_minor: 0,
                id: String::new(),
                version: 0,
                payer_email: String::new(),
                checkout_url: String::new(),
                qr_data: String::new(),
                provider_confirmed: false,
            }
        }
        let open = ticket(10000, Vec::new(), Vec::new(), true);
        let card_pending = stripe("stripe_card", "pending");
        assert!(pay_action_eligible(&card_pending));
        assert!(pay_cancel_ready(&open, &card_pending, "pay-1", 2));
        assert!(!pay_cancel_ready(&open, &card_pending, "", 2));
        assert!(!pay_cancel_ready(&open, &card_pending, "pay-1", 0));
        assert!(!pay_cancel_ready(&open, &stripe("cash", "pending"), "pay-1", 2));
        assert!(!pay_cancel_ready(&open, &stripe("transfer", "pending"), "pay-1", 2));
        assert!(!pay_cancel_ready(&open, &stripe("stripe_card", "succeeded"), "pay-1", 2));
        assert!(!pay_cancel_ready(&open, &stripe("stripe_card", "cancelled"), "pay-1", 2));
        let mut denied = ticket(10000, Vec::new(), Vec::new(), true);
        denied.can_sell = false;
        assert!(!pay_cancel_ready(&denied, &card_pending, "pay-1", 2));
        assert!(!pay_retry_ready(&denied, &stripe("stripe_promptpay", "requested"), "pay-1", 2, "", "", "payer@example.com"));
        let mut completed = ticket(10000, Vec::new(), Vec::new(), true);
        completed.sale.state = "completed".to_owned();
        assert!(!pay_cancel_ready(&completed, &card_pending, "pay-1", 2));
        let promptpay_requested = stripe("stripe_promptpay", "requested");
        assert!(pay_retry_ready(&open, &promptpay_requested, "pay-1", 2, "", "", "payer@example.com"));
        assert!(!pay_retry_ready(&open, &promptpay_requested, "pay-1", 2, "", "", "payer@shop"));
        assert!(!pay_retry_ready(&open, &promptpay_requested, "pay-1", 2, "", "", ""));
        assert!(pay_retry_ready(&open, &promptpay_requested, "pay-1", 2, "", "stored@example.com", ""));
        assert!(pay_retry_ready(&open, &promptpay_requested, "pay-1", 2, "", "stored@example.com", "ignored"));
        assert!(!pay_retry_ready(&open, &promptpay_requested, "pay-1", 2, "cs_1", "", "payer@example.com"));
        assert!(!pay_retry_ready(&open, &stripe("stripe_card", "requested"), "pay-1", 2, "", "", "payer@example.com"));
        assert!(!pay_retry_ready(&open, &stripe("stripe_promptpay", "pending"), "pay-1", 2, "", "", "payer@example.com"));
        assert!(pay_retry_ready(&open, &stripe("stripe_promptpay", "exception"), "pay-1", 2, "", "", "payer@example.com"));
        let cancel_held: PayCancelAct = ("pay-1".to_owned(), 2, "stripe_card".to_owned(), 10000, "pending".to_owned(), 5);
        let same_version = ticket(10000, vec![stripe("stripe_card", "cancelled")], Vec::new(), true);
        assert!(!pay_cancel_landed(&same_version, &cancel_held));
        let mut cancelled = ticket(10000, vec![stripe("stripe_card", "cancelled")], Vec::new(), true);
        cancelled.version = 6;
        assert!(pay_cancel_landed(&cancelled, &cancel_held));
        let mut still_pending = ticket(10000, vec![stripe("stripe_card", "pending")], Vec::new(), true);
        still_pending.version = 6;
        assert!(!pay_cancel_landed(&still_pending, &cancel_held));
        let mut gone = ticket(10000, Vec::new(), Vec::new(), true);
        gone.version = 6;
        assert!(pay_cancel_landed(&gone, &cancel_held));
        let retry_held: PayRetryAct = ("pay-1".to_owned(), 2, None, "stripe_promptpay".to_owned(), 10000, "requested".to_owned(), 5);
        let mut queued = ticket(10000, vec![stripe("stripe_promptpay", "pending")], Vec::new(), true);
        queued.version = 6;
        assert!(pay_retry_landed(&queued, &retry_held));
        let mut unmoved = ticket(10000, vec![stripe("stripe_promptpay", "requested")], Vec::new(), true);
        unmoved.version = 6;
        assert!(!pay_retry_landed(&unmoved, &retry_held));
        assert!(!pay_retry_landed(&ticket(10000, vec![stripe("stripe_promptpay", "pending")], Vec::new(), true), &retry_held));
        assert!(conflict(&PosError::Conflict("stale".to_owned())));
        assert!(refresh_only(&PosError::Conflict("stale".to_owned())));
        assert!(refresh_only(&PosError::Forbidden));
        assert!(!refresh_only(&PosError::Unavailable("lost".to_owned())));
    }

    #[test]
    fn pay_identity_supplies_stored_retry_cancel_identity() {
        fn stripe(method: &str, state: &str) -> Pay {
            Pay {
                state: state.to_owned(),
                method: method.to_owned(),
                amount_minor: 10000,
                refunded_minor: 0,
                id: "pay-1".to_owned(),
                version: 2,
                payer_email: "payer@example.test".to_owned(),
                checkout_url: String::new(),
                qr_data: String::new(),
                provider_confirmed: false,
            }
        }
        let open = ticket(10000, Vec::new(), Vec::new(), true);
        let card = stripe("stripe_card", "pending");
        let promptpay = stripe("stripe_promptpay", "requested");
        assert!(pay_action_eligible(&card));
        let identity = pay_identity(&card).expect("stored payment identity");
        assert_eq!(identity.payment_id, "pay-1");
        assert_eq!(identity.payment_version, 2);
        assert_eq!(identity.provider_id, "");
        assert_eq!(identity.payer_email, "payer@example.test");
        assert!(pay_cancel_ready(&open, &card, &identity.payment_id, identity.payment_version));
        assert!(pay_retry_ready(&open, &promptpay, &identity.payment_id, identity.payment_version, &identity.provider_id, &identity.payer_email, ""));
        let mut blank = card.clone();
        blank.id = String::new();
        assert!(pay_identity(&blank).is_none());
        let mut unversioned = card;
        unversioned.version = 0;
        assert!(pay_identity(&unversioned).is_none());
    }

    #[test]
    fn pay_refresh_ready_and_posting_pending_follow_provider_confirmation() {
        fn stripe(state: &str, confirmed: bool) -> Pay {
            Pay {
                state: state.to_owned(),
                method: "stripe_promptpay".to_owned(),
                amount_minor: 10000,
                refunded_minor: 0,
                id: "pay-1".to_owned(),
                version: 2,
                payer_email: "payer@example.test".to_owned(),
                checkout_url: String::new(),
                qr_data: String::new(),
                provider_confirmed: confirmed,
            }
        }
        let pending = stripe("pending", false);
        let waiting = ticket(10000, vec![pending.clone()], Vec::new(), true);
        assert!(pay_refresh_ready(&waiting, &pending));
        assert!(!provider_posting_pending(&waiting));
        assert_eq!(outstanding_minor(&waiting), Some(10000));
        let confirmed = stripe("pending", true);
        let posting = ticket(10000, vec![confirmed.clone()], Vec::new(), true);
        assert!(pay_refresh_ready(&posting, &confirmed));
        assert!(provider_posting_pending(&posting));
        assert_eq!(due_minor(&posting), Some(0));
        assert_eq!(outstanding_minor(&posting), Some(10000));
        let succeeded = stripe("succeeded", true);
        assert!(!pay_refresh_ready(&posting, &succeeded));
        let settled = ticket(10000, vec![succeeded.clone()], Vec::new(), true);
        assert_eq!(outstanding_minor(&settled), Some(0));
        let mut over_refunded = succeeded.clone();
        over_refunded.refunded_minor = 10001;
        let malformed = ticket(10000, vec![over_refunded], Vec::new(), true);
        assert_eq!(outstanding_minor(&malformed), None);
        let cash = pay(10000, 0);
        assert!(!pay_refresh_ready(&posting, &cash));
        let mut completed = posting.clone();
        completed.sale.state = "completed".to_owned();
        assert!(!provider_posting_pending(&completed));
        assert!(!pay_refresh_ready(&completed, &confirmed));
        let mut read_only = posting.clone();
        read_only.can_sell = false;
        assert!(pay_refresh_ready(&read_only, &confirmed));
        let mut denied = posting.clone();
        denied.can_sell = false;
        denied.can_read = false;
        assert!(!pay_refresh_ready(&denied, &confirmed));
    }

    #[test]
    fn pay_provider_presentation_gates_link_qr_and_confirmed_state() {
        fn stripe(method: &str, state: &str) -> Pay {
            Pay {
                state: state.to_owned(),
                method: method.to_owned(),
                amount_minor: 10000,
                refunded_minor: 0,
                id: "pay-1".to_owned(),
                version: 2,
                payer_email: "payer@example.test".to_owned(),
                checkout_url: "https://checkout.stripe.com/c/pay/cs_test_123".to_owned(),
                qr_data: "qr-data-test-123".to_owned(),
                provider_confirmed: false,
            }
        }
        let pending = stripe("stripe_promptpay", "pending");
        assert!(pay_checkout_ready(&pending));
        assert!(pay_qr_ready(&pending));
        assert_eq!(pay_state_label(&pending), "pending");
        assert_eq!(pay_cancel_label(&pending), "Check result / cancel wait");
        let requested = stripe("stripe_card", "requested");
        assert!(pay_checkout_ready(&requested));
        assert!(!pay_qr_ready(&requested));
        let mut confirmed = pending.clone();
        confirmed.provider_confirmed = true;
        assert!(!pay_checkout_ready(&confirmed));
        assert!(!pay_qr_ready(&confirmed));
        assert_eq!(
            pay_state_label(&confirmed),
            "Stripe payment confirmed · accounting pending"
        );
        assert_eq!(pay_cancel_label(&confirmed), "Check accounting result");
        let open = ticket(10000, Vec::new(), Vec::new(), true);
        assert!(pay_cancel_ready(&open, &pending, "pay-1", 2));
        assert!(!pay_cancel_ready(&open, &confirmed, "pay-1", 2));
        let mut succeeded = confirmed.clone();
        succeeded.state = "succeeded".to_owned();
        assert_eq!(pay_state_label(&succeeded), "succeeded");
        let mut evil = pending.clone();
        evil.checkout_url = "http://checkout.stripe.com/c/pay/cs_test_123".to_owned();
        assert!(!pay_checkout_ready(&evil));
        evil.checkout_url = "javascript:alert(1)".to_owned();
        assert!(!pay_checkout_ready(&evil));
        let mut blank = pending.clone();
        blank.qr_data = String::new();
        assert!(!pay_qr_ready(&blank));
    }

    #[test]
    fn transfer_cancel_target_and_landed() {
        fn transfer_pay(state: &str, amount_minor: i64) -> Pay {
            Pay {
                state: state.to_owned(),
                method: "transfer".to_owned(),
                amount_minor,
                refunded_minor: 0,
                id: String::new(),
                version: 0,
                payer_email: String::new(),
                checkout_url: String::new(),
                qr_data: String::new(),
                provider_confirmed: false,
            }
        }
        fn item(id: &str, sale_id: &str, amount_minor: i64, version: i64) -> PendingTransfer {
            PendingTransfer {
                id: id.to_owned(),
                reference: "REF-1".to_owned(),
                amount_minor,
                sale_id: sale_id.to_owned(),
                version,
            }
        }
        fn page(items: Vec<PendingTransfer>) -> PendingPage {
            PendingPage {
                items,
                evidence: Vec::new(),
                can_verify: false,
                can_cancel: true,
            }
        }
        let open = ticket(10000, Vec::new(), Vec::new(), true);
        let pay = transfer_pay("pending", 10000);
        let one = page(vec![item("pay-9", "sale-1", 10000, 3)]);
        let target = transfer_cancel_target(&one, &open, &pay);
        assert_eq!(target.map(|found| found.id.as_str()), Some("pay-9"));
        assert_eq!(target.map(|found| found.version), Some(3));
        assert!(transfer_cancel_ready(&open, target));
        let ambiguous = page(vec![
            item("pay-9", "sale-1", 10000, 3),
            item("pay-10", "sale-1", 10000, 1),
        ]);
        assert!(transfer_cancel_target(&ambiguous, &open, &pay).is_none());
        assert!(!transfer_cancel_ready(&open, transfer_cancel_target(&ambiguous, &open, &pay)));
        assert!(transfer_cancel_target(&page(vec![item("pay-9", "sale-2", 10000, 3)]), &open, &pay).is_none());
        assert!(transfer_cancel_target(&page(vec![item("pay-9", "sale-1", 9000, 3)]), &open, &pay).is_none());
        assert!(transfer_cancel_target(&one, &open, &transfer_pay("succeeded", 10000)).is_none());
        let mut cash_pay = transfer_pay("pending", 10000);
        cash_pay.method = "cash".to_owned();
        assert!(transfer_cancel_target(&one, &open, &cash_pay).is_none());
        assert!(transfer_cancel_target(&page(vec![item("", "sale-1", 10000, 3)]), &open, &pay).is_none());
        assert!(transfer_cancel_target(&page(vec![item("pay-9", "sale-1", 10000, 0)]), &open, &pay).is_none());
        let mut denied = ticket(10000, Vec::new(), Vec::new(), true);
        denied.can_sell = false;
        assert!(!transfer_cancel_ready(&denied, target));
        let mut completed = ticket(10000, Vec::new(), Vec::new(), true);
        completed.sale.state = "completed".to_owned();
        assert!(!transfer_cancel_ready(&completed, target));
        let held: TransferCancelAct = ("pay-9".to_owned(), 3, 10000, 5);
        let mut landed_ticket = ticket(10000, vec![transfer_pay("cancelled", 10000)], Vec::new(), true);
        landed_ticket.version = 6;
        assert!(transfer_cancel_landed(&landed_ticket, &page(Vec::new()), &held));
        assert!(!transfer_cancel_landed(&landed_ticket, &one, &held));
        let mut still_pending = ticket(10000, vec![transfer_pay("pending", 10000)], Vec::new(), true);
        still_pending.version = 6;
        assert!(!transfer_cancel_landed(&still_pending, &page(Vec::new()), &held));
        let same_version = ticket(10000, vec![transfer_pay("cancelled", 10000)], Vec::new(), true);
        assert!(!transfer_cancel_landed(&same_version, &page(Vec::new()), &held));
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
            note: String::new(),
            modifiers: Vec::new(),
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
    fn shift_reconciliation_helpers_follow_authoritative_totals() {
        let tender = ShiftTender {
            method: "cash".to_owned(),
            received_minor: 40_000,
            returned_minor: 5_000,
        };
        assert_eq!(tender_net_minor(&tender), 35_000);
        let mut shift = Shift {
            id: "sh-1".to_owned(),
            register_id: "reg-a".to_owned(),
            register_name: "Bar".to_owned(),
            business_date: "2026-12-18".to_owned(),
            state: "open".to_owned(),
            opening_minor: 10_000,
            counted_minor: None,
            expected_minor: None,
            variance_minor: None,
            cash_expected_minor: Some(45_000),
            tender_totals: vec![tender],
            version: 2,
        };
        assert_eq!(shift_cash_expected(&shift), 45_000);
        assert_eq!(shift_variance_preview(&shift, 44_000), -1_000);
        assert_eq!(shift_discrepancy_label(-1_000), "Short");
        assert_eq!(shift_discrepancy_label(1), "Over");
        assert_eq!(shift_discrepancy_label(0), "Balanced");
        shift.expected_minor = Some(46_000);
        assert_eq!(shift_cash_expected(&shift), 46_000);
        assert_eq!(shift_variance_preview(&shift, 46_000), 0);
        shift.expected_minor = None;
        shift.cash_expected_minor = None;
        assert_eq!(shift_cash_expected(&shift), 10_000);
    }

    #[test]
    fn denomination_counts_follow_server_count_rules() {
        let texts: Vec<String> = ["", "", "", "1", "2", "", "1", "2", "", "", ""]
            .iter()
            .map(|text| text.to_string())
            .collect();
        let counts = denomination_counts(&texts).expect("counts parse");
        assert_eq!(counts, vec![(5_000, 1), (2_000, 2), (500, 1), (200, 2)]);
        assert_eq!(denomination_total(&counts), Some(9_900));
        let blank: Vec<String> = vec![String::new(); SHIFT_DENOMINATIONS.len()];
        assert_eq!(denomination_counts(&blank), Some(Vec::new()));
        assert_eq!(denomination_total(&[]), Some(0));
        let mut over = texts.clone();
        over[0] = "100001".to_owned();
        assert_eq!(denomination_counts(&over), None);
        let mut negative = texts.clone();
        negative[0] = "-1".to_owned();
        assert_eq!(denomination_counts(&negative), None);
        let mut fractional = texts.clone();
        fractional[0] = "1.5".to_owned();
        assert_eq!(denomination_counts(&fractional), None);
        assert_eq!(denomination_counts(&texts[..10]), None);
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
            tender_totals: Vec::new(),
            cash_expected_minor: None,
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

    #[test]
    fn discount_gates_match_server_states() {
        let open = ticket(10000, Vec::new(), Vec::new(), true);
        assert!(discount_ready(&open, Some(0)));
        assert!(discount_ready(&open, Some(500)));
        assert!(discount_ready(&open, Some(99_999_999_999)));
        assert!(!discount_ready(&open, None));
        assert!(!discount_ready(&open, Some(-1)));
        assert!(!discount_ready(&open, Some(100_000_000_000)));
        assert!(discount_amount_ok(Some(0)));
        assert!(!discount_amount_ok(None));
        assert!(!discount_amount_ok(Some(-500)));
        let mut held = ticket(10000, Vec::new(), Vec::new(), true);
        held.sale.state = "held".to_owned();
        assert!(discount_ready(&held, Some(1)));
        let mut pending = ticket(10000, Vec::new(), Vec::new(), true);
        pending.sale.state = "payment_pending".to_owned();
        assert!(!discount_ready(&pending, Some(1)));
        let mut completed = ticket(10000, Vec::new(), Vec::new(), true);
        completed.sale.state = "completed".to_owned();
        assert!(!discount_ready(&completed, Some(1)));
        let mut denied = ticket(10000, Vec::new(), Vec::new(), true);
        denied.can_sell = false;
        assert!(!discount_ready(&denied, Some(1)));
        let mut stale = ticket(10000, Vec::new(), Vec::new(), true);
        stale.version = 0;
        assert!(!discount_ready(&stale, Some(1)));
        assert!(discount_reason_ok("Checked with the manager"));
        assert!(!discount_reason_ok(" x "));
        assert!(!discount_reason_ok(&"a".repeat(1001)));
    }

    #[test]
    fn add_line_discount_defaults_to_zero_and_gates() {
        assert_eq!(add_discount_minor(""), Some(0));
        assert_eq!(add_discount_minor("  "), Some(0));
        assert_eq!(add_discount_minor("0"), Some(0));
        assert_eq!(add_discount_minor("0.00"), Some(0));
        assert_eq!(add_discount_minor("12.5"), Some(1250));
        assert_eq!(add_discount_minor("12.50"), Some(1250));
        assert_eq!(add_discount_minor("999999999.99"), Some(99_999_999_999));
        assert_eq!(add_discount_minor("-1"), None);
        assert_eq!(add_discount_minor("12.345"), None);
        assert_eq!(add_discount_minor("1000000000.00"), None);
        assert_eq!(add_discount_minor("abc"), None);
        let open = ticket(10000, Vec::new(), Vec::new(), true);
        assert!(add_line_ready(&open, "prod-1", 1000, false));
        assert!(add_discount_minor("5.00").is_some());
        let mut denied = ticket(10000, Vec::new(), Vec::new(), true);
        denied.can_sell = false;
        assert!(!add_line_ready(&denied, "prod-1", 1000, false));
        let mut completed = ticket(10000, Vec::new(), Vec::new(), true);
        completed.sale.state = "completed".to_owned();
        assert!(!add_line_ready(&completed, "prod-1", 1000, false));
        let mut stale = ticket(10000, Vec::new(), Vec::new(), true);
        stale.version = 0;
        assert!(!add_line_ready(&stale, "prod-1", 1000, false));
        assert!(!add_line_ready(&open, "", 1000, false));
        assert!(!add_line_ready(&open, "prod-1", 0, false));
        assert!(!add_line_ready(&open, "prod-1", 1000, true));
    }

    #[test]
    fn discount_approve_gates_and_landed() {
        let open = ticket(10000, Vec::new(), Vec::new(), true);
        assert!(discount_approve_ready(&open, "Manager reviewed"));
        assert!(!discount_approve_ready(&open, "x"));
        let mut held = ticket(10000, Vec::new(), Vec::new(), true);
        held.sale.state = "held".to_owned();
        assert!(discount_approve_ready(&held, "Manager reviewed"));
        let mut pending = ticket(10000, Vec::new(), Vec::new(), true);
        pending.sale.state = "payment_pending".to_owned();
        assert!(discount_approve_ready(&pending, "Manager reviewed"));
        let mut completed = ticket(10000, Vec::new(), Vec::new(), true);
        completed.sale.state = "completed".to_owned();
        assert!(!discount_approve_ready(&completed, "Manager reviewed"));
        let mut denied = ticket(10000, Vec::new(), Vec::new(), true);
        denied.can_approve = false;
        assert!(!discount_approve_ready(&denied, "Manager reviewed"));
        let mut stale = ticket(10000, Vec::new(), Vec::new(), true);
        stale.version = 0;
        assert!(!discount_approve_ready(&stale, "Manager reviewed"));
        let fresh = ticket(10000, Vec::new(), Vec::new(), true);
        assert!(discount_landed(&fresh, &(500, 4)));
        assert!(!discount_landed(&fresh, &(500, 5)));
        let mut done = ticket(10000, Vec::new(), Vec::new(), true);
        done.sale.state = "completed".to_owned();
        done.version = 9;
        assert!(!discount_landed(&done, &(500, 5)));
        assert!(discount_approve_landed(
            &fresh,
            &(4, "Manager reviewed".to_owned())
        ));
        assert!(!discount_approve_landed(
            &fresh,
            &(5, "Manager reviewed".to_owned())
        ));
        assert!(!discount_approve_landed(
            &done,
            &(5, "Manager reviewed".to_owned())
        ));
        assert_eq!(discount_done_text(), "Bill discount saved.");
        assert_eq!(discount_approve_done_text(), "Discount approved.");
    }

    fn bill_line(id: &str, quantity_milli: i64, state: &str) -> Line {
        Line {
            id: id.to_owned(),
            fulfillment_state: state.to_owned(),
            name: "Rice".to_owned(),
            quantity_milli,
            returned_milli: 0,
            price_minor: 10000,
            discount_minor: 0,
            subtotal_minor: 10000,
            note: String::new(),
            modifiers: Vec::new(),
        }
    }

    #[test]
    fn split_gates_match_server_states() {
        let line = bill_line("line-1", 3000, "draft");
        let mut open = ticket(10000, Vec::new(), Vec::new(), true);
        open.lines = vec![line.clone()];
        assert!(split_line_ready(&open, &line, 1));
        assert!(split_line_ready(&open, &line, 1000));
        assert!(split_line_ready(&open, &line, 3000));
        assert!(!split_line_ready(&open, &line, 0));
        assert!(!split_line_ready(&open, &line, 3001));
        assert!(!split_line_ready(&open, &line, 1_000_000_000));
        let cancelled = bill_line("line-1", 3000, "cancelled");
        assert!(!split_line_ready(&open, &cancelled, 1000));
        let mut held = open.clone();
        held.sale.state = "held".to_owned();
        assert!(split_line_ready(&held, &line, 1000));
        let mut paid = open.clone();
        paid.payments = vec![pay(1000, 0)];
        assert!(!split_line_ready(&paid, &line, 1000));
        let mut pending = open.clone();
        pending.payments = vec![Pay {
            state: "pending".to_owned(),
            method: "transfer".to_owned(),
            amount_minor: 1000,
            refunded_minor: 0,
            id: String::new(),
            version: 0,
            payer_email: String::new(),
            checkout_url: String::new(),
            qr_data: String::new(),
            provider_confirmed: false,
        }];
        assert!(!split_line_ready(&pending, &line, 1000));
        let mut completed = open.clone();
        completed.sale.state = "completed".to_owned();
        assert!(!split_line_ready(&completed, &line, 1000));
        let mut denied = open.clone();
        denied.can_sell = false;
        assert!(!split_line_ready(&denied, &line, 1000));
        let mut stale = open;
        stale.version = 0;
        assert!(!split_line_ready(&stale, &line, 1000));
    }

    #[test]
    fn split_landed_requires_reduced_or_moved_line() {
        let held: SplitAct = ("line-1".to_owned(), 1000, 3000, 4);
        let mut shrunk = ticket(10000, Vec::new(), Vec::new(), true);
        shrunk.version = 5;
        shrunk.lines = vec![bill_line("line-1", 2000, "draft")];
        assert!(split_landed(&shrunk, &held));
        let mut same = ticket(10000, Vec::new(), Vec::new(), true);
        same.version = 5;
        same.lines = vec![bill_line("line-1", 3000, "draft")];
        assert!(!split_landed(&same, &held));
        let mut stale = shrunk.clone();
        stale.version = 4;
        assert!(!split_landed(&stale, &held));
        let whole: SplitAct = ("line-1".to_owned(), 3000, 3000, 4);
        let mut moved = ticket(10000, Vec::new(), Vec::new(), true);
        moved.version = 5;
        assert!(split_landed(&moved, &whole));
        assert!(!split_landed(&moved, &held));
        assert_eq!(split_done_text(), "Bill split into a new sale.");
    }

    #[test]
    fn merge_gates_candidates_and_landed() {
        let open = ticket(10000, Vec::new(), Vec::new(), true);
        assert!(merge_ready(&open, Some("sale-2")));
        assert!(!merge_ready(&open, Some("sale-1")));
        assert!(!merge_ready(&open, Some("")));
        assert!(!merge_ready(&open, None));
        let mut held = open.clone();
        held.sale.state = "held".to_owned();
        assert!(merge_ready(&held, Some("sale-2")));
        let mut paid = open.clone();
        paid.payments = vec![pay(1000, 0)];
        assert!(!merge_ready(&paid, Some("sale-2")));
        let mut denied = open.clone();
        denied.can_sell = false;
        assert!(!merge_ready(&denied, Some("sale-2")));
        let mut stale = open.clone();
        stale.version = 0;
        assert!(!merge_ready(&stale, Some("sale-2")));
        let sales = vec![
            Sale { id: "sale-1".to_owned(), state: "open".to_owned(), ..sale(100) },
            Sale { id: "sale-2".to_owned(), state: "held".to_owned(), ..sale(200) },
            Sale { id: "sale-3".to_owned(), state: "completed".to_owned(), ..sale(300) },
            Sale { id: "sale-4".to_owned(), state: "cancelled".to_owned(), ..sale(400) },
        ];
        let ids: Vec<&str> = merge_candidates(&sales, "sale-1")
            .iter()
            .map(|row| row.id.as_str())
            .collect();
        assert_eq!(ids, vec!["sale-2"]);
        assert!(merge_landed(&open, &("sale-2".to_owned(), 4)));
        assert!(!merge_landed(&open, &("sale-2".to_owned(), 5)));
        let mut completed = open;
        completed.sale.state = "completed".to_owned();
        completed.version = 9;
        assert!(!merge_landed(&completed, &("sale-2".to_owned(), 4)));
        assert_eq!(merge_done_text(), "Bills merged.");
    }

    #[test]
    fn customer_gates_and_landed() {
        let open = ticket(10000, Vec::new(), Vec::new(), true);
        assert!(customer_ready(&open, Some("party-9")));
        assert!(customer_ready(&open, None));
        assert!(!customer_ready(&open, Some("")));
        assert!(!customer_ready(&open, Some("   ")));
        assert!(customer_ready(&open, Some(&"a".repeat(128))));
        assert!(!customer_ready(&open, Some(&"a".repeat(129))));
        assert!(party_ok(" party-9 "));
        assert!(!party_ok(""));
        let mut held = open.clone();
        held.sale.state = "held".to_owned();
        assert!(customer_ready(&held, Some("party-9")));
        let mut paid = open.clone();
        paid.payments = vec![pay(10000, 0)];
        assert!(customer_ready(&paid, Some("party-9")));
        let mut completed = open.clone();
        completed.sale.state = "completed".to_owned();
        assert!(!customer_ready(&completed, Some("party-9")));
        assert!(!customer_ready(&completed, None));
        let mut denied = open.clone();
        denied.can_sell = false;
        assert!(!customer_ready(&denied, None));
        let mut stale = open;
        stale.version = 0;
        assert!(!customer_ready(&stale, None));
        let fresh = ticket(10000, Vec::new(), Vec::new(), true);
        assert!(customer_landed(&fresh, &(Some("party-9".to_owned()), 4)));
        assert!(customer_landed(&fresh, &(None, 4)));
        assert!(!customer_landed(&fresh, &(None, 5)));
        assert_eq!(customer_done_text(), "Customer updated.");
    }

    #[test]
    fn customer_create_helpers_match_server_bounds() {
        let input = customer_create_input(
            " Nida ",
            " 081-111 ",
            "nida@example.test",
            " 12/1 Rd ",
            " Bangkok ",
            " 10200 ",
        )
        .expect("valid customer input");
        assert_eq!(input.name, "Nida");
        assert_eq!(input.phone, "081-111");
        assert_eq!(input.email, "nida@example.test");
        let address = input.address.as_ref().expect("address present");
        assert_eq!(address.line1, "12/1 Rd");
        assert_eq!(address.city, "Bangkok");
        assert_eq!(address.postal_code, "10200");
        let bare = customer_create_input("Nida", "", "", "  ", "", " ").expect("bare input");
        assert_eq!(bare.phone, "");
        assert_eq!(bare.email, "");
        assert_eq!(bare.address, None);
        let partial = customer_create_input("Nida", "", "", "12/1 Rd", "", "").expect("partial address");
        let partial_address = partial.address.as_ref().expect("partial address present");
        assert_eq!(partial_address.city, "");
        assert_eq!(partial_address.postal_code, "");
        assert!(customer_create_input("", "", "", "", "", "").is_none());
        assert!(customer_create_input("   ", "", "", "", "", "").is_none());
        assert!(customer_create_input(&"a".repeat(200), "", "", "", "", "").is_some());
        assert!(customer_create_input(&"a".repeat(201), "", "", "", "", "").is_none());
        assert!(customer_create_input("Nida", &"a".repeat(50), "", "", "", "").is_some());
        assert!(customer_create_input("Nida", &"a".repeat(51), "", "", "", "").is_none());
        assert!(customer_create_input("Nida", "", "nida@example", "", "", "").is_none());
        assert!(customer_create_input("Nida", "", "nida@.example.test", "", "", "").is_none());
        assert!(customer_create_input("Nida", "", "nida@example.test.", "", "", "").is_none());
        assert!(customer_create_input("Nida", "", "@example.test", "", "", "").is_none());
        assert!(customer_create_input("Nida", "", "nida@@example.test", "", "", "").is_none());
        assert!(customer_create_input("Nida", "", " nida@example.test", "", "", "").is_none());
        assert!(customer_create_input("Nida", "", "nida@example.test ", "", "", "").is_none());
        assert!(customer_create_input("Nida", "", "", &"a".repeat(200), "", "").is_some());
        assert!(customer_create_input("Nida", "", "", &"a".repeat(201), "", "").is_none());
        assert!(customer_create_input("Nida", "", "", "", &"a".repeat(100), "").is_some());
        assert!(customer_create_input("Nida", "", "", "", &"a".repeat(101), "").is_none());
        assert!(customer_create_input("Nida", "", "", "", "", &"a".repeat(30)).is_some());
        assert!(customer_create_input("Nida", "", "", "", "", &"a".repeat(31)).is_none());
        let open = ticket(10000, Vec::new(), Vec::new(), true);
        assert!(customer_create_ready(&open, Some(&input)));
        assert!(!customer_create_ready(&open, None));
        let mut held = open.clone();
        held.sale.state = "held".to_owned();
        assert!(customer_create_ready(&held, Some(&input)));
        let mut completed = open.clone();
        completed.sale.state = "completed".to_owned();
        assert!(!customer_create_ready(&completed, Some(&input)));
        let mut denied = open.clone();
        denied.can_sell = false;
        assert!(!customer_create_ready(&denied, Some(&input)));
        let mut stale = open;
        stale.version = 0;
        assert!(!customer_create_ready(&stale, Some(&input)));
    }

    #[test]
    fn customer_search_helpers_match_server_bounds() {
        assert!(customer_query_ready("nida"));
        assert!(customer_query_ready("  nida  "));
        assert!(!customer_query_ready(""));
        assert!(!customer_query_ready("   "));
        assert!(customer_query_ready(&"a".repeat(100)));
        assert!(!customer_query_ready(&"a".repeat(101)));
        let hit = CustomerHit {
            id: "party-9".to_owned(),
            name: "Nida".to_owned(),
            phone: Some("081-111".to_owned()),
            email: Some("nida@example.test".to_owned()),
            version: 2,
        };
        assert!(customer_hit_pickable(&hit));
        assert!(!customer_hit_pickable(&CustomerHit {
            id: "a".repeat(129),
            ..hit.clone()
        }));
        assert!(!customer_hit_pickable(&CustomerHit {
            id: String::new(),
            ..hit.clone()
        }));
        assert_eq!(customer_sub(&hit), "081-111 · nida@example.test");
        assert_eq!(
            customer_sub(&CustomerHit {
                phone: None,
                email: None,
                ..hit.clone()
            }),
            ""
        );
        assert_eq!(
            customer_sub(&CustomerHit {
                phone: Some("  ".to_owned()),
                email: None,
                ..hit
            }),
            ""
        );
    }

    fn startup_page() -> StartupPage {
        let key = "a".repeat(64);
        let account = |id: &str, category: &str, control: &str| crate::port::StartupAccount {
            id: id.to_owned(),
            chart_id: "chart-1".to_owned(),
            code: id.to_owned(),
            name: id.to_owned(),
            category: category.to_owned(),
            currency: "THB".to_owned(),
            control_kind: control.to_owned(),
        };
        StartupPage {
            prerequisites: crate::port::StartupPrereq {
                company_id: "co-1".to_owned(),
                available: true,
                configured: Some(false),
                context_key: Some(key.clone()),
                can_create_chart: true,
                can_create_account: true,
                can_create_period: true,
                can_confirm_rate: false,
                unsupported_existing_mapping: false,
                unavailable_reason: String::new(),
                charts: vec![crate::port::StartupChart { id: "chart-1".to_owned(), name: "Main".to_owned(), base_currency: "THB".to_owned() }],
                accounts: vec![account("acc-1", "asset", "bank")],
                periods: Vec::new(),
                rates: Vec::new(),
            },
            mapping: crate::port::StartupMapping {
                company_id: "co-1".to_owned(),
                available: true,
                configured: Some(false),
                version: Some(0),
                can_configure: true,
                context_key: Some(key.clone()),
                configuration: None,
                charts: vec![crate::port::StartupChart { id: "chart-1".to_owned(), name: "Main".to_owned(), base_currency: "THB".to_owned() }],
                accounts: vec![
                    account("a-recv", "asset", "receivable"),
                    account("a-pay", "liability", "payable"),
                    account("a-rev", "revenue", "none"),
                    account("a-inv", "asset", "none"),
                    account("a-clr", "liability", "none"),
                    account("a-cogs", "expense", "none"),
                    account("a-itx", "asset", "none"),
                    account("a-otx", "liability", "none"),
                    account("a-cash", "asset", "bank"),
                ],
                expected_sales_defaults: None,
                requires_approved_defaults: false,
                unsupported_existing_mapping: false,
                unavailable_reason: String::new(),
            },
            workspace: crate::port::StartupWorkspace {
                company_id: "co-1".to_owned(),
                available: true,
                context_key: Some(key),
                document_currency: Some("THB".to_owned()),
                can_create_warehouse: true,
                can_create_product: true,
                can_prepare_initial_stock: false,
                can_bootstrap: false,
                can_configure_catalogue: false,
                can_approve_accounting: false,
                accounting_prepared: false,
                accounting_approved: false,
                unavailable_reason: String::new(),
                bank_accounts: Vec::new(),
                branches: vec![("br-1".to_owned(), "HQ".to_owned())],
                warehouses: Vec::new(),
                products: Vec::new(),
                registers: Vec::new(),
            },
        }
    }

    #[test]
    fn startup_bodies_validate_per_kind() {
        let page = startup_page();
        let mut fields = Vec::new();
        set_field(&mut fields, "name", "Main");
        set_field(&mut fields, "baseCurrency", "thb");
        set_field(&mut fields, "accountingBasis", "IFRS");
        let body = startup_body(&page, "charts", &fields).expect("chart body");
        assert_eq!(body["input"]["baseCurrency"], "THB");
        assert_eq!(body["expectedVersion"], 0);
        assert!(startup_body(&page, "charts", &[]).is_err());
        let mut map_fields = Vec::new();
        set_field(&mut map_fields, "chartId", "chart-1");
        set_field(&mut map_fields, "currency", "THB");
        set_field(&mut map_fields, "reason", "Reviewed opening setup");
        for (field, value) in [
            ("receivableAccountId", "a-recv"),
            ("payableAccountId", "a-pay"),
            ("revenueAccountId", "a-rev"),
            ("inventoryAccountId", "a-inv"),
            ("clearingAccountId", "a-clr"),
            ("cogsAccountId", "a-cogs"),
            ("inputTaxAccountId", "a-itx"),
            ("outputTaxAccountId", "a-otx"),
            ("cashAccountId", "a-cash"),
        ] {
            set_field(&mut map_fields, field, value);
        }
        let body = startup_body(&page, "mapping", &map_fields).expect("mapping body");
        assert_eq!(body["receivableAccountId"], "a-recv");
        assert!(body["expectedSalesDefaults"].is_null());
        set_field(&mut map_fields, "cashAccountId", "a-recv");
        assert!(startup_body(&page, "mapping", &map_fields).is_err());
        assert!(startup_allowed(&page, "charts"));
        assert!(!startup_allowed(&page, "rates"));
        assert!(startup_kinds(&page).contains(&"mapping"));
    }

    #[test]
    fn bootstrap_setup_requires_authorized_actor_and_actual_choices() {
        let warehouse = |id: &str| crate::port::StartupWarehouse {
            id: id.to_owned(),
            branch_id: "br-1".to_owned(),
            code: id.to_owned(),
            name: id.to_owned(),
            status: "active".to_owned(),
        };
        let mut page = startup_page();
        page.workspace.warehouses = vec![warehouse("wh-1")];
        assert!(!bootstrap_ready(&page, None, None, None, "retail", None));
        assert!(bootstrap_setup(&page, None, None, None, "retail", None).is_err());
        page.workspace.can_bootstrap = true;
        let setup = bootstrap_setup(&page, None, None, None, "retail", None).expect("fresh setup");
        assert_eq!(setup.register_id, None);
        assert_eq!(setup.warehouse_id.as_deref(), Some("wh-1"));
        assert_eq!(setup.bank_account_id, None);
        assert_eq!(setup.mode, "retail");
        page.workspace.warehouses.push(warehouse("wh-2"));
        assert!(bootstrap_setup(&page, None, None, None, "retail", None).is_err());
        let setup = bootstrap_setup(&page, None, Some("wh-2"), None, "restaurant", Some("  Corner store ")).expect("picked warehouse");
        assert_eq!(setup.warehouse_id.as_deref(), Some("wh-2"));
        assert_eq!(setup.register_name.as_deref(), Some("Corner store"));
        assert!(bootstrap_setup(&page, None, Some("wh-9"), None, "retail", None).is_err());
        page.workspace.bank_accounts = vec![
            ("bank-1".to_owned(), "Main bank".to_owned()),
            ("bank-2".to_owned(), "Second bank".to_owned()),
        ];
        assert!(bootstrap_setup(&page, None, Some("wh-2"), None, "retail", None).is_err());
        let setup = bootstrap_setup(&page, None, Some("wh-2"), Some("bank-2"), "retail", None).expect("picked bank");
        assert_eq!(setup.bank_account_id.as_deref(), Some("bank-2"));
        page.workspace.registers =
            vec![("reg-1".to_owned(), "Front".to_owned(), true, "retail".to_owned())];
        let setup = bootstrap_setup(&page, None, None, Some("bank-2"), "retail", None).expect("sole register reused");
        assert_eq!(setup.register_id.as_deref(), Some("reg-1"));
        assert_eq!(setup.warehouse_id, None);
        assert!(bootstrap_setup(&page, Some("reg-1"), None, Some("bank-2"), "restaurant", None).is_err());
        let setup = bootstrap_setup(&page, None, Some("wh-2"), Some("bank-2"), "restaurant", None).expect("other mode creates register");
        assert_eq!(setup.register_id, None);
        assert_eq!(setup.mode, "restaurant");
        page.workspace.registers.push((
            "reg-2".to_owned(),
            "Back".to_owned(),
            true,
            "retail".to_owned(),
        ));
        assert!(bootstrap_setup(&page, None, None, Some("bank-2"), "retail", None).is_err());
        let setup = bootstrap_setup(&page, Some("reg-2"), None, Some("bank-2"), "retail", None).expect("picked register");
        assert_eq!(setup.register_id.as_deref(), Some("reg-2"));
        assert_eq!(setup.warehouse_id, None);
        assert!(bootstrap_setup(&page, Some("reg-9"), None, Some("bank-2"), "retail", None).is_err());
        assert!(bootstrap_setup(&page, Some("reg-2"), None, Some("bank-2"), "kiosk", None).is_err());
        assert!(bootstrap_setup(&page, Some("reg-2"), None, Some("bank-2"), "retail", Some("   ")).is_err());
        page.workspace.available = false;
        assert!(!bootstrap_ready(&page, Some("reg-2"), None, Some("bank-2"), "retail", None));
    }

    #[test]
    fn bootstrap_summary_shows_resolved_choices() {
        let warehouse = |id: &str, name: &str| crate::port::StartupWarehouse {
            id: id.to_owned(),
            branch_id: "br-1".to_owned(),
            code: id.to_owned(),
            name: name.to_owned(),
            status: "active".to_owned(),
        };
        let mut page = startup_page();
        page.workspace.can_bootstrap = true;
        page.workspace.warehouses = vec![warehouse("wh-1", "Store")];
        page.workspace.bank_accounts = vec![("bank-1".to_owned(), "Main bank".to_owned())];
        let setup = bootstrap_setup(&page, None, None, None, "retail", None).expect("sole setup");
        let lines = bootstrap_summary(&page, &setup);
        assert!(lines.iter().any(|line| line == "Mode: retail"));
        assert!(lines.iter().any(|line| line == "Register: new register"));
        assert!(lines.iter().any(|line| line == "Warehouse: Store · wh-1"));
        assert!(lines.iter().any(|line| line == "Bank account: Main bank"));
        let setup = bootstrap_setup(&page, None, None, None, "restaurant", Some("  Corner store ")).expect("named setup");
        let lines = bootstrap_summary(&page, &setup);
        assert!(lines.iter().any(|line| line == "Mode: restaurant"));
        assert!(lines.iter().any(|line| line == "Register: new Corner store"));
        assert!(lines.iter().any(|line| line == "Warehouse: Store · wh-1"));
        page.workspace.registers =
            vec![("reg-1".to_owned(), "Front".to_owned(), true, "retail".to_owned())];
        let setup = bootstrap_setup(&page, None, None, None, "retail", None).expect("reuse setup");
        let lines = bootstrap_summary(&page, &setup);
        assert!(lines.iter().any(|line| line == "Register: Front (existing)"));
        assert!(lines.iter().any(|line| line == "Warehouse: none (existing register)"));
        assert!(lines.iter().any(|line| line == "Bank account: Main bank"));
    }

    #[test]
    fn initial_create_and_decision_helpers() {
        let mut page = InitialPage {
            company_id: "co-1".to_owned(),
            available: true,
            currency: "THB".to_owned(),
            context_key: Some("b".repeat(64)),
            unavailable_reason: String::new(),
            can_prepare: true,
            sel_warehouse: "wh-1".to_owned(),
            sel_product: "pr-1".to_owned(),
            sel_date: "2026-12-18".to_owned(),
            readiness_posting: true,
            readiness_variance: true,
            readiness_period: true,
            warehouses: Vec::new(),
            branches: Vec::new(),
            products: vec![crate::port::InitialProduct { id: "pr-1".to_owned(), sku: "SKU-1".to_owned(), name: "Rice".to_owned(), unit: "kg".to_owned(), tracking_mode: "none".to_owned() }],
            record: None,
        };
        let body = initial_create_body(&page, "Opening physical count", "10.5", "50.25", None).expect("create body");
        assert_eq!(body["input"]["lines"][0]["countedQuantity"], "10.5");
        assert_eq!(body["input"]["lines"][0]["allocations"], JsonValue::Array(Vec::new()));
        assert!(initial_create_body(&page, "bad", "10", "50", None).is_err());
        assert!(initial_create_body(&page, "Opening physical count", "10.1234", "50", None).is_err());
        assert!(initial_selection_ready(&page, "wh-1", "pr-1", "2026-12-18"));
        assert!(!initial_selection_ready(&page, "wh-1", "pr-1", "2026-12-19"));
        page.products[0].tracking_mode = "lot".to_owned();
        let lot = InitLot { lot_code: "LOT-1".to_owned(), serial_number: String::new(), manufactured_date: String::new(), expiry_date: String::new(), counted_quantity: "3".to_owned(), unit_cost: "50".to_owned() };
        let body = initial_create_body(&page, "Opening physical count", "", "", Some(&lot)).expect("lot body");
        assert_eq!(body["input"]["lines"][0]["allocations"][0]["lotCode"], "LOT-1");
        assert!(initial_create_body(&page, "Opening physical count", "", "", None).is_err());
        let record = InitialRecord {
            id: "cnt-1".to_owned(),
            number: "CNT-1".to_owned(),
            status: "draft".to_owned(),
            version: 1,
            count_date: "2026-12-18".to_owned(),
            reason: "Opening".to_owned(),
            warehouse_name: "Store".to_owned(),
            sku: "SKU-1".to_owned(),
            product_name: "Rice".to_owned(),
            unit: "kg".to_owned(),
            tracking_mode: "none".to_owned(),
            counted_quantity: "10".to_owned(),
            counted_value: "500".to_owned(),
            unit_cost: "50".to_owned(),
            journal_id: String::new(),
            can_submit: true,
            can_approve: false,
            can_post: false,
            can_reject: false,
            can_cancel: true,
            lots: Vec::new(),
            decisions: Vec::new(),
        };
        assert_eq!(initial_actions(&record), vec!["submit", "cancel"]);
        assert!(initial_decision_ready(&record, "submit", ""));
        assert!(!initial_decision_ready(&record, "approve", "Reviewed"));
        assert!(initial_decision_ready(&record, "cancel", "No longer needed"));
        assert!(!initial_decision_ready(&record, "cancel", "x"));
    }

    #[test]
    fn room_receipt_readiness_and_package_helpers() {
        let row = RoomChargeReview {
            id: "rr-1".to_owned(),
            number: "POS_1".to_owned(),
            state: "requested".to_owned(),
            stage: "pos".to_owned(),
            version: 1,
            sale_id: "sale-1".to_owned(),
            property_id: "prop-1".to_owned(),
            branch_id: "br-1".to_owned(),
            amount_minor: 5000,
            reason: "Wrong charge".to_owned(),
            requested_by: "user-1".to_owned(),
            can_act: true,
            can_approve: true,
            source_current: true,
            reason_disabled: String::new(),
        };
        assert_eq!(room_operation(&row, true), Some("room_charge_reversal.approve_pos"));
        assert_eq!(room_operation(&row, false), Some("room_charge_reversal.reject_pos"));
        let denied = RoomChargeReview { can_approve: false, ..row.clone() };
        assert_eq!(room_operation(&denied, true), None);
        assert_eq!(room_operation(&denied, false), Some("room_charge_reversal.reject_pos"));
        assert!(room_reason_ok("Checked the folio"));
        assert!(!room_reason_ok("x"));
        let pay = ReceiptPay { method: "cash".to_owned(), amount_minor: 10700, tendered_minor: Some(10000) };
        assert_eq!(receipt_change(&pay), Some(-700));
        assert_eq!(receipt_method_label("stripe_promptpay"), "PromptPay · Stripe");
        let items = readiness_items(Some(true), Some(false), None, Some(0));
        assert_eq!(items.len(), 3);
        assert!(items[0].ready && !items[1].ready && !items[2].ready);
        assert_eq!(readiness_mark(&items[0]), "✓");
        assert_eq!(package_notice_text(Some(&PackageNotice { new_work: true, settle_existing: false })), None);
        assert!(package_notice_text(Some(&PackageNotice { new_work: false, settle_existing: true })).is_some());
        assert!(package_notice_text(None).is_none());
        assert!(pos_report_section_ok("overview"));
        assert!(pos_report_section_ok(""));
        assert!(!pos_report_section_ok("details"));
        let pending = PendingPage {
            items: Vec::new(),
            evidence: vec![crate::port::BankEvidence { id: "bank-1".to_owned(), transaction_date: "2026-12-18".to_owned(), external_id: "EXT-1".to_owned(), amount_minor: 7000, version: 1 }],
            can_verify: true,
            can_cancel: false,
        };
        let _ = crate::port::PendingTransfer { id: "pay-1".to_owned(), reference: "REF-1".to_owned(), amount_minor: 7000, sale_id: "sale-1".to_owned(), version: 2 };
        assert!(pending_verify_ready(&pending, "bank-1"));
        assert!(!pending_verify_ready(&pending, "bank-9"));
    }

    #[test]
    fn room_rows_denied_load_shows_no_rows() {
        let denied: Option<Result<Vec<RoomChargeReview>, PosError>> =
            Some(Err(PosError::Forbidden));
        let (rows, error, waiting) = room_rows_state(denied.as_ref());
        assert!(rows.is_none());
        assert_eq!(error, Some(PosError::Forbidden));
        assert!(!waiting);
        let signed_out: Option<Result<Vec<RoomChargeReview>, PosError>> =
            Some(Err(PosError::Unauthorized));
        let (rows, error, waiting) = room_rows_state(signed_out.as_ref());
        assert!(rows.is_none());
        assert_eq!(error, Some(PosError::Unauthorized));
        assert!(!waiting);
        let lost: Option<Result<Vec<RoomChargeReview>, PosError>> =
            Some(Err(PosError::Unavailable("connection lost".to_owned())));
        let (rows, error, waiting) = room_rows_state(lost.as_ref());
        assert!(rows.is_none());
        assert_eq!(
            error,
            Some(PosError::Unavailable("connection lost".to_owned()))
        );
        assert!(!waiting);
        let ready: Option<Result<Vec<RoomChargeReview>, PosError>> = Some(Ok(vec![
            RoomChargeReview {
                id: "rr-1".to_owned(),
                number: "POS_1".to_owned(),
                state: "requested".to_owned(),
                stage: "pos".to_owned(),
                version: 1,
                sale_id: "sale-1".to_owned(),
                property_id: "prop-1".to_owned(),
                branch_id: "br-1".to_owned(),
                amount_minor: 5000,
                reason: "Wrong charge".to_owned(),
                requested_by: "user-1".to_owned(),
                can_act: true,
                can_approve: true,
                source_current: true,
                reason_disabled: String::new(),
            },
        ]));
        let (rows, error, waiting) = room_rows_state(ready.as_ref());
        assert_eq!(rows.as_ref().map(Vec::len), Some(1));
        assert!(error.is_none());
        assert!(!waiting);
        let (rows, error, waiting) = room_rows_state(None);
        assert!(rows.is_none() && error.is_none() && waiting);
    }

    #[test]
    fn room_reasons_are_per_row_and_gate_decisions() {
        let row = RoomChargeReview {
            id: "rr-1".to_owned(),
            number: "POS_1".to_owned(),
            state: "requested".to_owned(),
            stage: "pos".to_owned(),
            version: 1,
            sale_id: "sale-1".to_owned(),
            property_id: "prop-1".to_owned(),
            branch_id: "br-1".to_owned(),
            amount_minor: 5000,
            reason: "Wrong charge".to_owned(),
            requested_by: "user-1".to_owned(),
            can_act: true,
            can_approve: true,
            source_current: true,
            reason_disabled: String::new(),
        };
        let other = RoomChargeReview { id: "rr-2".to_owned(), ..row.clone() };
        let mut reasons = HashMap::new();
        reasons.insert("rr-1".to_owned(), "Checked the folio".to_owned());
        assert_eq!(room_reason_text(&reasons, "rr-1"), "Checked the folio");
        assert_eq!(room_reason_text(&reasons, "rr-2"), "");
        assert!(room_decision_ready(&row, true, &room_reason_text(&reasons, "rr-1"), false));
        assert!(!room_decision_ready(&other, true, &room_reason_text(&reasons, "rr-2"), false));
        assert!(!room_decision_ready(&row, true, "Checked the folio", true));
        assert!(!room_decision_ready(&row, true, "x", false));
        let denied = RoomChargeReview { can_act: false, can_approve: false, ..row.clone() };
        assert!(!room_input_ready(&denied));
        assert!(!room_decision_ready(&denied, true, "Checked the folio", false));
        assert!(!room_decision_ready(&denied, false, "Checked the folio", false));
        let reject_only = RoomChargeReview { can_approve: false, ..row.clone() };
        assert!(room_input_ready(&reject_only));
        assert!(!room_decision_ready(&reject_only, true, "Checked the folio", false));
        assert!(room_decision_ready(&reject_only, false, "Checked the folio", false));
    }

    fn run<T>(future: impl std::future::Future<Output = T>) -> T {
        let mut future = Box::pin(future);
        let waker = std::task::Waker::noop();
        let mut cx = std::task::Context::from_waker(&waker);
        loop {
            match std::future::Future::poll(future.as_mut(), &mut cx) {
                std::task::Poll::Ready(value) => return value,
                std::task::Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    struct ReportFake {
        calls: std::sync::Arc<std::sync::Mutex<i64>>,
        closes: Vec<DayClose>,
        report: Option<DayReport>,
        receipt_denied: bool,
        receipt_sale: Option<String>,
    }

    impl PosPort for ReportFake {
        fn list_sales<'a>(&'a self, _cursor: Option<&'a str>) -> crate::port::Fut<'a, SalePage> {
            Box::pin(async move {
                Ok(SalePage { items: Vec::new(), next_cursor: None })
            })
        }
        fn get_sale<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Sale>> {
            Box::pin(async move { Ok(None) })
        }
        fn list_shifts<'a>(&'a self) -> crate::port::Fut<'a, ShiftPage> {
            Box::pin(async move {
                Ok(ShiftPage {
                    items: Vec::new(),
                    next_cursor: None,
                    registers: Vec::new(),
                    movements: Vec::new(),
                    can_sell: false,
                    can_approve: false,
                })
            })
        }
        fn get_shift<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Shift>> {
            Box::pin(async move { Ok(None) })
        }
        fn list_day_closes<'a>(&'a self) -> crate::port::Fut<'a, DayClosePage> {
            *self.calls.lock().expect("calls lock") += 1;
            let items = self.closes.clone();
            Box::pin(async move {
                Ok(DayClosePage { items, next_cursor: None })
            })
        }
        fn get_day_report<'a>(
            &'a self,
            _branch: &'a str,
            _date: &'a str,
        ) -> crate::port::Fut<'a, Option<DayReport>> {
            *self.calls.lock().expect("calls lock") += 1;
            let report = self.report.clone();
            Box::pin(async move { Ok(report) })
        }
        fn get_receipt<'a>(&'a self, sale: &'a str) -> crate::port::Fut<'a, Option<ReceiptSnapshot>> {
            *self.calls.lock().expect("calls lock") += 1;
            let denied = self.receipt_denied;
            let echoed = self.receipt_sale.clone();
            let sale = sale.to_owned();
            Box::pin(async move {
                if denied {
                    return Err(PosError::Forbidden);
                }
                Ok(Some(ReceiptSnapshot {
                    sale_id: echoed.unwrap_or_else(|| sale.clone()),
                    number: "R-1".to_owned(),
                    currency: "THB".to_owned(),
                    business_date: "2026-12-17".to_owned(),
                    company_name: String::new(),
                    register_name: String::new(),
                    customer_name: String::new(),
                    customer_phone: String::new(),
                    customer_email: String::new(),
                    customer_address: String::new(),
                    lines: Vec::new(),
                    payments: Vec::new(),
                    discount_minor: 0,
                    subtotal_minor: 0,
                    tax_minor: 0,
                    total_minor: 0,
                    room_charge: false,
                }))
            })
        }
    }

    #[test]
    fn pos_report_selection_scope_and_denial() {
        let close = |id: &str, company_id: &str, branch_id: &str, business_date: &str| DayClose {
            id: id.to_owned(),
            company_id: company_id.to_owned(),
            branch_id: branch_id.to_owned(),
            business_date: business_date.to_owned(),
            currency: "THB".to_owned(),
            state: "prepared".to_owned(),
            prepared_by: "preparer".to_owned(),
            confirmed_by: None,
            version: 1,
        };
        let page = DayClosePage {
            items: vec![
                close("", "co1", "bkk", "2026-12-17"),
                close("dc1", "co1", "bkk", "2026-12-17"),
                close("dc2", "co2", "bkk", "2026-12-17"),
            ],
            next_cursor: None,
        };
        assert_eq!(pos_report_close(&page, "dc1").map(|row| row.id), Some("dc1".to_owned()));
        assert_eq!(pos_report_close(&page, "dc2").map(|row| row.company_id), Some("co2".to_owned()));
        assert!(pos_report_close(&page, "").is_none());
        assert!(pos_report_close(&page, "DC1").is_none());
        assert!(pos_report_close(&page, "dc9").is_none());
        let report = DayReport {
            company_id: "co1".to_owned(),
            branch_id: "bkk".to_owned(),
            business_date: "2026-12-17".to_owned(),
            currency: "THB".to_owned(),
            totals: crate::port::DayTotals {
                bills: 1,
                gross_minor: 100,
                discount_minor: 0,
                sales_minor: 100,
                tax_minor: 0,
                refund_minor: 0,
                refund_tax_minor: 0,
                net_minor: 100,
                net_tax_minor: 0,
                cost_minor: 0,
                waste_minor: 0,
                cash_variance_minor: 0,
                room_charge_minor: 0,
                received: Vec::new(),
                returned: Vec::new(),
            },
            blockers: Vec::new(),
            digest: "digest".to_owned(),
            can_prepare: false,
            can_confirm: false,
        };
        let picked = close("dc1", "co1", "bkk", "2026-12-17");
        assert!(pos_report_matches(&picked, &report));
        let other_company = DayReport { company_id: "co2".to_owned(), ..report.clone() };
        let other_branch = DayReport { branch_id: "cnx".to_owned(), ..report.clone() };
        let other_date = DayReport { business_date: "2026-12-18".to_owned(), ..report };
        assert!(!pos_report_matches(&picked, &other_company));
        assert!(!pos_report_matches(&picked, &other_branch));
        assert!(!pos_report_matches(&picked, &other_date));
        assert!(pos_report_denied(&PosError::Forbidden));
        assert!(pos_report_denied(&PosError::Unauthorized));
        assert!(!pos_report_denied(&PosError::NotFound));
        assert!(!pos_report_denied(&PosError::Unavailable("connection lost".to_owned())));
        assert!(!pos_report_denied(&PosError::Conflict("Reload this report.".to_owned())));
        assert!(!pos_report_denied(&PosError::Invalid("bad request".to_owned())));
    }

    #[test]
    fn pos_report_invalid_section_makes_zero_port_calls() {
        let calls = std::sync::Arc::new(std::sync::Mutex::new(0i64));
        let port = ReportFake {
            calls: calls.clone(),
            receipt_denied: false,
            receipt_sale: None,
            report: None,
            closes: vec![DayClose {
                id: "dc1".to_owned(),
                company_id: "co1".to_owned(),
                branch_id: "bkk".to_owned(),
                business_date: "2026-12-17".to_owned(),
                currency: "THB".to_owned(),
                state: "prepared".to_owned(),
                prepared_by: "preparer".to_owned(),
                confirmed_by: None,
                version: 1,
            }],
        };
        let bad = run(load_pos_report(&port, "dc1", "details")).expect("invalid section load");
        assert!(bad.is_none());
        assert_eq!(*calls.lock().expect("calls lock"), 0);
        let _ = run(load_pos_report(&port, "dc1", "overview")).expect("overview load");
        assert_eq!(*calls.lock().expect("calls lock"), 2);
    }

    #[test]
    fn pos_report_load_shows_close_without_report_and_rejects_mismatch() {
        let calls = std::sync::Arc::new(std::sync::Mutex::new(0i64));
        let close = DayClose {
            id: "dc1".to_owned(),
            company_id: "co1".to_owned(),
            branch_id: "bkk".to_owned(),
            business_date: "2026-12-17".to_owned(),
            currency: "THB".to_owned(),
            state: "prepared".to_owned(),
            prepared_by: "preparer".to_owned(),
            confirmed_by: None,
            version: 1,
        };
        let report = DayReport {
            company_id: "co1".to_owned(),
            branch_id: "bkk".to_owned(),
            business_date: "2026-12-17".to_owned(),
            currency: "THB".to_owned(),
            totals: crate::port::DayTotals {
                bills: 1,
                gross_minor: 100,
                discount_minor: 0,
                sales_minor: 100,
                tax_minor: 0,
                refund_minor: 0,
                refund_tax_minor: 0,
                net_minor: 100,
                net_tax_minor: 0,
                cost_minor: 0,
                waste_minor: 0,
                cash_variance_minor: 0,
                room_charge_minor: 0,
                received: Vec::new(),
                returned: Vec::new(),
            },
            blockers: Vec::new(),
            digest: "digest".to_owned(),
            can_prepare: false,
            can_confirm: false,
        };
        let missing = ReportFake {
            calls: calls.clone(),
            closes: vec![close.clone()],
            report: None,
            receipt_denied: false,
            receipt_sale: None,
        };
        let got = run(load_pos_report(&missing, "dc1", "overview")).expect("close-only load");
        assert_eq!(got.as_ref().map(|(row, _)| row.id.as_str()), Some("dc1"));
        assert!(got.is_some_and(|(_, found)| found.is_none()));
        let matched = ReportFake {
            calls: calls.clone(),
            closes: vec![close.clone()],
            report: Some(report.clone()),
            receipt_denied: false,
            receipt_sale: None,
        };
        let got = run(load_pos_report(&matched, "dc1", "overview")).expect("matched load");
        assert_eq!(
            got.as_ref().and_then(|(_, found)| found.as_ref()).map(|found| found.digest.as_str()),
            Some("digest")
        );
        let foreign = ReportFake {
            calls,
            closes: vec![close],
            report: Some(DayReport { company_id: "co2".to_owned(), ..report }),
            receipt_denied: false,
            receipt_sale: None,
        };
        let got = run(load_pos_report(&foreign, "dc1", "overview")).expect("foreign load");
        assert!(got.is_none());
    }

    #[test]
    fn pos_report_saturated_miss_is_unavailable_not_not_found() {
        let row = |n: i64| DayClose {
            id: format!("dc{n}"),
            company_id: "co1".to_owned(),
            branch_id: "bkk".to_owned(),
            business_date: "2026-12-17".to_owned(),
            currency: "THB".to_owned(),
            state: "prepared".to_owned(),
            prepared_by: "preparer".to_owned(),
            confirmed_by: None,
            version: 1,
        };
        let short = ReportFake {
            calls: std::sync::Arc::new(std::sync::Mutex::new(0i64)),
            closes: (0..89).map(row).collect(),
            report: None,
            receipt_denied: false,
            receipt_sale: None,
        };
        let got = run(load_pos_report(&short, "dc999", "overview")).expect("short miss load");
        assert!(got.is_none());
        let saturated = ReportFake {
            calls: std::sync::Arc::new(std::sync::Mutex::new(0i64)),
            closes: (0..90).map(row).collect(),
            report: None,
            receipt_denied: false,
            receipt_sale: None,
        };
        let failed = run(load_pos_report(&saturated, "dc999", "overview"))
            .expect_err("saturated miss must not render not-found");
        assert!(matches!(failed, PosError::Unavailable(_)));
        let calls_before = *saturated.calls.lock().expect("calls lock");
        let empty = run(load_pos_report(&saturated, "", "overview")).expect("empty id load");
        assert!(empty.is_none());
        assert_eq!(*saturated.calls.lock().expect("calls lock"), calls_before);
    }

    #[test]
    fn pos_receipt_invalid_section_and_denial_never_load() {
        assert!(pos_receipt_denied(&PosError::Forbidden));
        assert!(pos_receipt_denied(&PosError::Unauthorized));
        assert!(!pos_receipt_denied(&PosError::NotFound));
        assert!(!pos_receipt_denied(&PosError::Unavailable("connection lost".to_owned())));
        assert!(!pos_receipt_denied(&PosError::Conflict("Reload this receipt.".to_owned())));
        assert!(!pos_receipt_denied(&PosError::Invalid("bad request".to_owned())));
        let calls = std::sync::Arc::new(std::sync::Mutex::new(0i64));
        let port = ReportFake {
            calls: calls.clone(),
            closes: Vec::new(),
            report: None,
            receipt_denied: false,
            receipt_sale: None,
        };
        let bad = run(load_pos_receipt(&port, "sale-1", "details")).expect("invalid section load");
        assert!(bad.is_none());
        assert_eq!(*calls.lock().expect("calls lock"), 0);
        let missing = run(load_pos_receipt(&port, "", "overview")).expect("empty id load");
        assert!(missing.is_none());
        assert_eq!(*calls.lock().expect("calls lock"), 0);
        let got = run(load_pos_receipt(&port, "sale-1", "overview")).expect("overview load");
        assert_eq!(got.map(|snapshot| snapshot.sale_id), Some("sale-1".to_owned()));
        assert_eq!(*calls.lock().expect("calls lock"), 1);
        let alias = run(load_pos_receipt(&port, "sale-1", "")).expect("alias empty-section load");
        assert_eq!(alias.map(|snapshot| snapshot.sale_id), Some("sale-1".to_owned()));
        assert_eq!(*calls.lock().expect("calls lock"), 2);
        let denied_port = ReportFake {
            calls: calls.clone(),
            closes: Vec::new(),
            report: None,
            receipt_denied: true,
            receipt_sale: None,
        };
        let denied = run(load_pos_receipt(&denied_port, "sale-1", "overview"));
        assert_eq!(denied, Err(PosError::Forbidden));
        let foreign_port = ReportFake {
            calls: calls.clone(),
            closes: Vec::new(),
            report: None,
            receipt_denied: false,
            receipt_sale: Some("sale-2".to_owned()),
        };
        let foreign = run(load_pos_receipt(&foreign_port, "sale-1", "overview")).expect("foreign load");
        assert!(foreign.is_none());
    }

    #[test]
    fn room_charge_submit_helpers_gate_send_check_and_recovery() {
        assert!(room_submit_text_ok("pair-1"));
        assert!(!room_submit_text_ok(""));
        assert!(!room_submit_text_ok("pair 1"));
        assert!(!room_submit_text_ok(&"x".repeat(201)));
        let request =
            room_submit_request("cmd-1", "pair-1", "12.50", "prop-1", "stay-1", "acct-1").expect("request");
        assert_eq!(request.amount_minor, 1250);
        assert_eq!(request.command_id, "cmd-1");
        assert!(room_submit_request("cmd-1", "pair-1", "0", "prop-1", "stay-1", "acct-1").is_none());
        assert!(room_submit_request("cmd-1", "pair-1", "-5", "prop-1", "stay-1", "acct-1").is_none());
        assert!(room_submit_request("cmd 1", "pair-1", "12.50", "prop-1", "stay-1", "acct-1").is_none());
        assert!(room_submit_request("cmd-1", "pair-1", "12.50", "prop-1", "stay-1", "").is_none());
        let make_status = |command_id: &str, pair_id: &str, state: PairCommandStatus| PairStatus {
            command_id: command_id.to_owned(),
            pair_id: pair_id.to_owned(),
            company_id: "co-1".to_owned(),
            branch_id: None,
            holding_id: "hold-1".to_owned(),
            user_id: "user-1".to_owned(),
            status: state,
            payload_hash: "hash-1".to_owned(),
            checked_at: 7,
            held: None,
            inbox_sync: crate::port::PairInboxSync::not_attempted(command_id),
            receipt: None,
        };
        let mut confirmed = make_status("cmd-1", "pair-1", PairCommandStatus::Confirmed);
        confirmed.receipt = Some(PairStatusReceipt {
            outcome: PairReceiptOutcome::Confirmed,
            reason: None,
            recorded_at: 7,
            checked_at: 7,
        });
        let bare_terminal = make_status("cmd-1", "pair-1", PairCommandStatus::Confirmed);
        let unknown = PosError::Unavailable("Room-charge outcome unknown".to_owned());
        assert!(room_status_matches(&confirmed, &request));
        assert!(room_charge_unknown(&request, Some(&unknown), None));
        assert!(!room_charge_unknown(&request, Some(&unknown), Some(&confirmed)));
        assert!(room_charge_unknown(
            &request,
            Some(&unknown),
            Some(&bare_terminal)
        ));
        assert!(!room_status_consistent(&bare_terminal));
        assert!(room_status_consistent(&confirmed));
        let other = make_status("cmd-9", "pair-1", PairCommandStatus::Confirmed);
        assert!(room_charge_unknown(&request, Some(&unknown), Some(&other)));
        assert!(!room_charge_unknown(
            &request,
            Some(&PosError::Invalid("bad".to_owned())),
            None
        ));
        assert!(room_submit_can_send(false, false, false, false, true));
        assert!(!room_submit_can_send(false, true, false, false, true));
        assert!(!room_submit_can_send(false, false, true, false, true));
        assert!(!room_submit_can_send(false, false, false, true, true));
        assert!(!room_submit_can_send(true, false, false, false, true));
        assert!(!room_submit_can_send(false, false, false, false, false));
        assert!(room_submit_can_check(false, false, "pair-1", "cmd-1"));
        assert!(!room_submit_can_check(false, false, "pair-1", ""));
        assert!(!room_submit_can_check(false, true, "pair-1", "cmd-1"));
        assert!(!room_submit_can_check(true, false, "pair-1", "cmd-1"));
        let reply = RoomChargeSubmitReply {
            command_id: "cmd-1".to_owned(),
            status: PairCommandStatus::AwaitingOutcome,
            payload_hash: "hash-1".to_owned(),
            held: None,
            inbox_sync: crate::port::PairInboxSync::not_attempted("cmd-1"),
            receipt: None,
        };
        assert!(room_reply_line(&reply).contains("awaiting_outcome"));
        assert_eq!(room_reply_done_text(&reply), None);
        assert_eq!(room_reply_held_text(&reply), None);
        assert_eq!(room_reply_sync_text(&reply), None);
        let held_reply = RoomChargeSubmitReply {
            command_id: "cmd-1".to_owned(),
            status: PairCommandStatus::Confirmed,
            payload_hash: "hash-1".to_owned(),
            held: Some("PAIR_APP_GRANT_REVOKED".to_owned()),
            inbox_sync: crate::port::PairInboxSync::synced("cmd-1", true),
            receipt: Some(crate::port::RoomChargeReceipt {
                command_id: "cmd-1".to_owned(),
                pair_id: "pair-1".to_owned(),
                package_id: "pos".to_owned(),
                kind: "charge_to_room".to_owned(),
                payload_hash: "hash-1".to_owned(),
                outcome: PairReceiptOutcome::Confirmed,
                reason: None,
                recorded_at: 7,
                checked_at: 7,
            }),
        };
        assert!(room_reply_line(&held_reply).contains("held PAIR_APP_GRANT_REVOKED"));
        assert_eq!(room_reply_done_text(&held_reply), None);
        assert_eq!(
            room_reply_held_text(&held_reply),
            Some("This room charge is held. Do not treat it as posted. Check the pair status before posting anything else.")
        );
        let plain_reply = RoomChargeSubmitReply {
            held: None,
            ..held_reply.clone()
        };
        assert_eq!(
            room_reply_done_text(&plain_reply),
            Some("Room charge confirmed by the property system.")
        );
        assert_eq!(room_reply_held_text(&plain_reply), None);
        assert_eq!(room_reply_sync_text(&plain_reply), None);
        let pending_reply = RoomChargeSubmitReply {
            inbox_sync: crate::port::PairInboxSync {
                outcome: crate::port::PairSyncOutcome::Failed,
                code: "PAIR_OUTCOME_CASE_CONFLICT".to_owned(),
                case_opened: false,
                command_id: "cmd-1".to_owned(),
            },
            ..plain_reply.clone()
        };
        assert!(pending_reply.terminal());
        assert!(!pending_reply.fully_confirmed());
        assert_eq!(room_reply_done_text(&pending_reply), None);
        assert_eq!(room_reply_held_text(&pending_reply), None);
        assert_eq!(
            room_reply_sync_text(&pending_reply),
            Some("The property system outcome is recorded, but the local record is still syncing. Do not submit this charge again; check the pair status.")
        );
        assert!(room_reply_line(&pending_reply).contains("inbox failed"));
        assert!(room_reply_line(&pending_reply).contains("PAIR_OUTCOME_CASE_CONFLICT"));
        assert_eq!(room_status_done_text(&confirmed), None);
        assert_eq!(
            room_status_sync_text(&confirmed),
            Some("The property system outcome is recorded, but the local record is still syncing. Do not submit this charge again; check the pair status.")
        );
        assert_eq!(room_status_held_text(&confirmed), None);
        confirmed.inbox_sync = crate::port::PairInboxSync::synced("cmd-1", false);
        assert!(confirmed.fully_confirmed());
        assert_eq!(
            room_status_done_text(&confirmed),
            Some("Room charge confirmed by the property system.")
        );
        assert_eq!(room_status_sync_text(&confirmed), None);
        let mut held_status = confirmed.clone();
        held_status.held = Some("FIELD_SHARING_POLICY_EXPIRED".to_owned());
        assert!(!held_status.fully_confirmed());
        assert_eq!(room_status_done_text(&held_status), None);
        assert_eq!(
            room_status_held_text(&held_status),
            Some("This room charge is held. Do not treat it as posted. Check the pair status before posting anything else.")
        );
        assert_eq!(room_status_sync_text(&held_status), None);
        assert!(room_status_line(&held_status).contains("held FIELD_SHARING_POLICY_EXPIRED"));
        assert!(room_status_line(&confirmed).contains("confirmed"));
        assert!(room_status_line(&confirmed).contains("hash-1"));
        assert_eq!(
            room_submit_done_text(PairCommandStatus::Confirmed),
            Some("Room charge confirmed by the property system.")
        );
        assert_eq!(room_submit_done_text(PairCommandStatus::AwaitingOutcome), None);
        assert_eq!(room_submit_done_text(PairCommandStatus::NotYetSent), None);
        assert!(room_charge_unresolved(Some(&reply), None));
        assert!(room_charge_unresolved(Some(&held_reply), None));
        assert!(room_charge_unresolved(Some(&pending_reply), None));
        assert!(!room_charge_unresolved(Some(&plain_reply), None));
        assert!(!room_charge_unresolved(None, None));
        assert!(room_charge_unresolved(None, Some(&held_status)));
        assert!(!room_charge_unresolved(None, Some(&confirmed)));
        let mut conflicted = confirmed.clone();
        conflicted.status = PairCommandStatus::Conflicted;
        conflicted.receipt = Some(PairStatusReceipt {
            outcome: PairReceiptOutcome::Conflicted,
            reason: None,
            recorded_at: 7,
            checked_at: 7,
        });
        assert!(!room_charge_unresolved(None, Some(&conflicted)));
        assert!(room_submit_can_start_new(
            false,
            false,
            room_charge_unresolved(None, Some(&conflicted))
        ));
        let mut conflicted_pending = conflicted.clone();
        conflicted_pending.inbox_sync = crate::port::PairInboxSync::not_attempted("cmd-1");
        assert!(room_charge_unresolved(None, Some(&conflicted_pending)));
        let mut denied = make_status("cmd-1", "pair-1", PairCommandStatus::Denied);
        denied.inbox_sync = crate::port::PairInboxSync::synced("cmd-1", false);
        denied.receipt = Some(PairStatusReceipt {
            outcome: PairReceiptOutcome::Denied,
            reason: None,
            recorded_at: 7,
            checked_at: 7,
        });
        assert!(!room_charge_unresolved(None, Some(&denied)));
        let not_sent = make_status("cmd-1", "pair-1", PairCommandStatus::NotYetSent);
        assert!(!room_charge_unresolved(None, Some(&not_sent)));
        let awaiting = make_status("cmd-1", "pair-1", PairCommandStatus::AwaitingOutcome);
        assert!(room_charge_unresolved(None, Some(&awaiting)));
        assert!(room_submit_can_start_new(false, false, false));
        assert!(!room_submit_can_start_new(true, false, false));
        assert!(!room_submit_can_start_new(false, true, false));
        assert!(!room_submit_can_start_new(false, false, true));
        assert!(!room_charge_unresolved(Some(&reply), Some(&confirmed)));
        assert!(!room_charge_waiting(Some(&reply), Some(&confirmed)));
        assert!(room_charge_done(Some(&reply), Some(&confirmed)));
        assert!(!room_charge_held(Some(&reply), Some(&confirmed)));
        assert!(!room_charge_sync_pending(Some(&reply), Some(&confirmed)));
        assert!(!room_charge_unresolved(Some(&held_reply), Some(&confirmed)));
        assert!(!room_charge_held(Some(&held_reply), Some(&confirmed)));
        assert!(!room_charge_unresolved(Some(&pending_reply), Some(&confirmed)));
        assert!(!room_charge_sync_pending(
            Some(&pending_reply),
            Some(&confirmed)
        ));
        assert!(room_charge_unresolved(Some(&plain_reply), Some(&held_status)));
        assert!(room_charge_held(Some(&plain_reply), Some(&held_status)));
        assert!(room_charge_waiting(Some(&reply), None));
        assert!(room_charge_unresolved(Some(&reply), Some(&awaiting)));
        let mut other_confirmed = make_status("cmd-9", "pair-1", PairCommandStatus::Confirmed);
        other_confirmed.inbox_sync = crate::port::PairInboxSync::synced("cmd-9", false);
        other_confirmed.receipt = Some(PairStatusReceipt {
            outcome: PairReceiptOutcome::Confirmed,
            reason: None,
            recorded_at: 7,
            checked_at: 7,
        });
        assert!(room_charge_unresolved(Some(&reply), Some(&other_confirmed)));
        assert!(room_charge_waiting(Some(&reply), Some(&other_confirmed)));
        assert!(!room_charge_done(Some(&reply), Some(&other_confirmed)));
        assert_eq!(
            room_charge_done_text(Some(&reply), Some(&confirmed)),
            Some("Room charge confirmed by the property system.")
        );
        assert_eq!(room_charge_held_text(Some(&reply), Some(&confirmed)), None);
        assert_eq!(room_charge_sync_text(Some(&reply), Some(&confirmed)), None);
        assert_eq!(
            room_charge_done_text(Some(&held_reply), Some(&confirmed)),
            Some("Room charge confirmed by the property system.")
        );
        assert_eq!(
            room_charge_held_text(Some(&held_reply), Some(&confirmed)),
            None
        );
        assert_eq!(
            room_charge_done_text(Some(&pending_reply), Some(&confirmed)),
            Some("Room charge confirmed by the property system.")
        );
        assert_eq!(
            room_charge_sync_text(Some(&pending_reply), Some(&confirmed)),
            None
        );
        assert_eq!(
            room_charge_done_text(Some(&plain_reply), Some(&held_status)),
            None
        );
        assert_eq!(
            room_charge_held_text(Some(&plain_reply), Some(&held_status)),
            Some("This room charge is held. Do not treat it as posted. Check the pair status before posting anything else.")
        );
        assert_eq!(
            room_charge_done_text(Some(&reply), Some(&other_confirmed)),
            None
        );
        assert_eq!(
            room_charge_done_text(Some(&plain_reply), None),
            Some("Room charge confirmed by the property system.")
        );
        assert_eq!(
            room_charge_held_text(Some(&held_reply), None),
            Some("This room charge is held. Do not treat it as posted. Check the pair status before posting anything else.")
        );
        assert_eq!(
            room_charge_sync_text(Some(&pending_reply), None),
            Some("The property system outcome is recorded, but the local record is still syncing. Do not submit this charge again; check the pair status.")
        );
        assert_eq!(
            room_charge_done_text(None, Some(&confirmed)),
            Some("Room charge confirmed by the property system.")
        );
        assert_eq!(room_charge_done_text(None, None), None);
        assert_eq!(room_charge_held_text(None, None), None);
        assert_eq!(room_charge_sync_text(None, None), None);
    }

    #[test]
    fn room_charge_operation_id_stable_per_charge_and_reply_drives_status() {
        let request =
            room_submit_request("cmd-1", "pair-1", "12.50", "prop-1", "stay-1", "acct-1").expect("request");
        let operation = room_charge_operation_id("sale-1", &request);
        assert!(room_submit_text_ok(&operation));
        assert_eq!(operation, room_charge_operation_id("sale-1", &request));
        let other_amount =
            room_submit_request("cmd-1", "pair-1", "7.50", "prop-1", "stay-1", "acct-1").expect("request");
        assert_ne!(operation, room_charge_operation_id("sale-1", &other_amount));
        let other_account =
            room_submit_request("cmd-1", "pair-1", "12.50", "prop-1", "stay-1", "acct-2").expect("request");
        assert_ne!(operation, room_charge_operation_id("sale-1", &other_account));
        let other_command =
            room_submit_request("cmd-2", "pair-1", "12.50", "prop-1", "stay-1", "acct-1").expect("request");
        assert_ne!(operation, room_charge_operation_id("sale-1", &other_command));
        assert_ne!(operation, room_charge_operation_id("sale-2", &request));
        let canonical = format!("pos-room-charge-{}", "a".repeat(64));
        let reply = RoomChargeSubmitReply {
            command_id: canonical.clone(),
            status: PairCommandStatus::AwaitingOutcome,
            payload_hash: "hash-1".to_owned(),
            held: None,
            inbox_sync: crate::port::PairInboxSync::not_attempted(&canonical),
            receipt: None,
        };
        assert_eq!(room_status_command(&request, Some(&reply)), canonical);
        assert_eq!(room_status_command(&request, None), "cmd-1");
        let status = PairStatus {
            command_id: canonical.clone(),
            pair_id: "pair-1".to_owned(),
            company_id: "co-1".to_owned(),
            branch_id: None,
            holding_id: "hold-1".to_owned(),
            user_id: "user-1".to_owned(),
            status: PairCommandStatus::AwaitingOutcome,
            payload_hash: "hash-1".to_owned(),
            checked_at: 7,
            held: None,
            inbox_sync: crate::port::PairInboxSync::not_attempted(&canonical),
            receipt: None,
        };
        assert!(room_status_matches_cmd(&status, "pair-1", &canonical));
        assert!(!room_status_matches(&status, &request));
        assert!(room_charge_waiting(Some(&reply), Some(&status)));
    }

    #[test]
    fn room_charge_operation_pinned_across_async_transitions() {
        let mut enabled = ticket(1000, Vec::new(), Vec::new(), true);
        enabled.room_charge_enabled = true;
        assert_eq!(
            room_charge_sale_id(Some(&enabled)).as_deref(),
            Some("sale-1")
        );
        assert_eq!(room_charge_sale_id(None), None);
        let mut blank = enabled.clone();
        blank.sale.id = String::new();
        assert_eq!(room_charge_sale_id(Some(&blank)), None);
        let request =
            room_submit_request("cmd-1", "pair-1", "12.50", "prop-1", "stay-1", "acct-1").expect("request");
        let pinned = (request.clone(), room_charge_operation_id("sale-1", &request));
        assert_eq!(
            room_charge_pinned_operation(Some(&pinned), Some("sale-2"), &request),
            Some(pinned.1.clone())
        );
        assert_eq!(
            room_charge_pinned_operation(Some(&pinned), None, &request),
            Some(pinned.1.clone())
        );
        let other =
            room_submit_request("cmd-2", "pair-1", "12.50", "prop-1", "stay-1", "acct-1").expect("request");
        assert_eq!(
            room_charge_pinned_operation(Some(&pinned), Some("sale-2"), &other),
            Some(room_charge_operation_id("sale-2", &other))
        );
        assert_eq!(
            room_charge_pinned_operation(Some(&pinned), None, &other),
            None
        );
        assert_eq!(room_charge_pinned_operation(None, None, &request), None);
        assert_eq!(
            room_charge_pinned_operation(None, Some("sale-1"), &request),
            Some(pinned.1.clone())
        );
        let corrupt = (request.clone(), String::new());
        assert_eq!(
            room_charge_pinned_operation(Some(&corrupt), Some("sale-1"), &request),
            None
        );
    }

    #[test]
    fn room_charge_sale_and_pin_reject_malformed_ids() {
        let request =
            room_submit_request("cmd-1", "pair-1", "12.50", "prop-1", "stay-1", "acct-1").expect("request");
        let base = ticket(1000, Vec::new(), Vec::new(), true);
        for bad in [" sale-1", "sale-1 ", "sa le-1", "sale-\u{1}", "sale-\n1", " \t "] {
            let mut t = base.clone();
            t.sale.id = bad.to_owned();
            assert_eq!(room_charge_sale_id(Some(&t)), None);
            assert_eq!(room_charge_pinned_operation(None, Some(bad), &request), None);
        }
        let mut t = base.clone();
        t.sale.id = "a".repeat(201);
        assert_eq!(room_charge_sale_id(Some(&t)), None);
        assert_eq!(
            room_charge_pinned_operation(None, Some(&"a".repeat(201)), &request),
            None
        );
        let mut t = base.clone();
        t.sale.id = "a".repeat(200);
        assert_eq!(room_charge_sale_id(Some(&t)).as_deref(), Some(t.sale.id.as_str()));
        let pin = (request.clone(), room_charge_operation_id("sale-1", &request));
        assert!(room_submit_text_ok(&pin.1));
        assert_eq!(
            room_charge_pinned_operation(Some(&pin), Some("sa le-1"), &request),
            Some(pin.1.clone())
        );
        assert_eq!(
            room_charge_pinned_operation(Some(&pin), None, &request),
            Some(pin.1.clone())
        );
        for bad_pin in [" op-1", "op 1", "op-\u{1}", "op-\n1"] {
            let corrupt = (request.clone(), bad_pin.to_owned());
            assert_eq!(
                room_charge_pinned_operation(Some(&corrupt), Some("sale-1"), &request),
                None
            );
        }
        let corrupt = (request.clone(), "a".repeat(201));
        assert_eq!(
            room_charge_pinned_operation(Some(&corrupt), Some("sale-1"), &request),
            None
        );
    }

    #[test]
    fn room_charge_allowed_requires_trusted_enabled_summary() {
        let mut enabled = ticket(1000, Vec::new(), Vec::new(), true);
        enabled.room_charge_enabled = true;
        assert!(room_charge_allowed(Some(&enabled)));
        let disabled = ticket(1000, Vec::new(), Vec::new(), true);
        assert!(!disabled.room_charge_enabled);
        assert!(!room_charge_allowed(Some(&disabled)));
        assert!(!room_charge_allowed(None));
        let pending = RoomChargeSubmit {
            command_id: "cmd-1".to_owned(),
            pair_id: "pair-1".to_owned(),
            amount_minor: 1250,
            property_id: "prop-1".to_owned(),
            stay_id: "stay-1".to_owned(),
            account_id: "acct-1".to_owned(),
        };
        for allowed in [room_charge_allowed(Some(&disabled)), room_charge_allowed(None)] {
            assert!(!allowed);
            assert!(!(allowed && room_submit_can_send(false, false, false, false, true)));
            assert!(!(allowed
                && Some(&pending)
                    .is_some_and(|request| request.pair_id == "pair-1" && request.command_id == "cmd-1")
                && room_submit_can_check(false, false, "pair-1", "cmd-1")));
            assert!(!(allowed && room_submit_can_start_new(false, false, false)));
        }
        let allowed = room_charge_allowed(Some(&enabled));
        assert!(allowed && room_submit_can_send(false, false, false, false, true));
        assert!(allowed
            && Some(&pending)
                .is_some_and(|request| request.pair_id == "pair-1" && request.command_id == "cmd-1")
            && room_submit_can_check(false, false, "pair-1", "cmd-1"));
        assert!(!(allowed
            && None::<&RoomChargeSubmit>
                .is_some_and(|request| request.pair_id == "pair-1" && request.command_id == "cmd-1")
            && room_submit_can_check(false, false, "pair-1", "cmd-1")));
        assert!(allowed && room_submit_can_start_new(false, false, false));
    }

    #[test]
    fn room_charge_ticket_ready_requires_enabled_editable_ticket_with_lines() {
        let mut ready = ticket(1000, Vec::new(), Vec::new(), true);
        ready.room_charge_enabled = true;
        ready.lines = vec![Line {
            id: "line-1".to_owned(),
            fulfillment_state: "draft".to_owned(),
            name: "Rice".to_owned(),
            quantity_milli: 1000,
            returned_milli: 0,
            price_minor: 1000,
            discount_minor: 0,
            subtotal_minor: 1000,
            note: String::new(),
            modifiers: Vec::new(),
        }];
        assert!(room_charge_ticket_ready(&ready));
        let mut no_lines = ready.clone();
        no_lines.lines.clear();
        assert!(!room_charge_ticket_ready(&no_lines));
        let mut disabled = ready.clone();
        disabled.room_charge_enabled = false;
        assert!(!room_charge_ticket_ready(&disabled));
        let mut cannot_sell = ready.clone();
        cannot_sell.can_sell = false;
        assert!(!room_charge_ticket_ready(&cannot_sell));
        let mut completed = ready.clone();
        completed.sale.state = "completed".to_owned();
        assert!(!room_charge_ticket_ready(&completed));
        let mut unversioned = ready.clone();
        unversioned.version = 0;
        assert!(!room_charge_ticket_ready(&unversioned));
    }

    #[test]
    fn flow_assign_helpers_gate_steps_candidates_and_reason() {
        let flow = FlowView {
            record_id: "cnt-1".to_owned(),
            record_version: 2,
            version: 3,
            state: "open".to_owned(),
            can_manage: true,
            steps: vec![
                crate::port::FlowStep {
                    key: "submit".to_owned(),
                    action: "Submit count".to_owned(),
                    status: "current".to_owned(),
                    primary_name: String::new(),
                    blocker: String::new(),
                    candidates: vec![FlowPerson { user_id: "user-9".to_owned(), name: "Mali".to_owned(), team_name: "Stock".to_owned() }],
                },
                crate::port::FlowStep {
                    key: "approve".to_owned(),
                    action: "Approve count".to_owned(),
                    status: "recorded".to_owned(),
                    primary_name: "Somsri".to_owned(),
                    blocker: String::new(),
                    candidates: Vec::new(),
                },
            ],
        };
        assert_eq!(flow_step_options(&flow), vec!["submit".to_owned()]);
        assert_eq!(flow_candidates(&flow, "submit").len(), 1);
        assert_eq!(flow_primary_label(&flow.steps[0]), "Unassigned");
        assert_eq!(flow_primary_label(&flow.steps[1]), "Somsri");
        assert!(flow_assign_ready(&flow, "submit", "user-9", "Mali owns submission"));
        assert!(!flow_assign_ready(&flow, "submit", "user-8", "Mali owns submission"));
        assert!(!flow_assign_ready(&flow, "approve", "user-9", "Mali owns submission"));
        assert!(!flow_assign_ready(&flow, "submit", "user-9", "x"));
        let denied = FlowView { can_manage: false, ..flow.clone() };
        assert!(!flow_assign_ready(&denied, "submit", "user-9", "Mali owns submission"));
    }

    #[test]
    fn provider_helpers_match_server_authorization() {
        let mut page = ProviderConnectionPage {
            company_id: "co1".to_owned(),
            branch_id: None,
            connection: None,
            jobs: Vec::new(),
            can_configure_provider: true,
            can_finance_approve: true,
            can_approve: true,
        };
        let refund_job = ProviderJob {
            id: "job-1".to_owned(),
            kind: "refund".to_owned(),
            record_id: "rf-1".to_owned(),
            state: "exception".to_owned(),
            last_error: "POS_PROVIDER_REFUND_EMAIL_RESTRICTED".to_owned(),
            refund_version: Some(2),
        };
        let checkout_job = ProviderJob {
            kind: "stripe_native_promptpay".to_owned(),
            last_error: "provider down".to_owned(),
            refund_version: None,
            ..refund_job.clone()
        };
        page.jobs = vec![refund_job.clone(), checkout_job.clone()];
        assert_eq!(exception_jobs(&page).len(), 2);
        assert!(connect_ready(&page));
        assert!(provider_ref_ok("refund", "re_123"));
        assert!(provider_ref_ok("refund", "pyr_123"));
        assert!(!provider_ref_ok("refund", "cs_123"));
        assert!(provider_ref_ok("stripe_native_checkout", "cs_123"));
        assert!(!provider_ref_ok("stripe_native_connect", "cs_123"));
        assert!(attach_ready(&page, &refund_job, "re_123", "", "2026-12-18", "Stripe confirmed refund"));
        assert!(!attach_ready(&page, &refund_job, "re_123", "payer@example.com", "2026-12-18", "Stripe confirmed refund"));
        assert!(!attach_ready(&page, &refund_job, "cs_123", "", "2026-12-18", "Stripe confirmed refund"));
        assert!(attach_ready(&page, &checkout_job, "cs_123", "", "2026-12-18", "Stripe confirmed once"));
        assert!(retry_ready(&page, &refund_job, "2026-12-18", "Retry original refund", ""));
        let no_approve = ProviderConnectionPage { can_approve: false, ..page.clone() };
        assert!(!retry_ready(&no_approve, &refund_job, "2026-12-18", "Retry original refund", ""));
        assert!(retry_ready(&no_approve, &checkout_job, "2026-12-18", "Retry provider check", ""));
        assert!(retry_ready(&page, &refund_job, "2026-12-18", "Retry original refund", "payer@example.com"));
        let no_finance = ProviderConnectionPage { can_finance_approve: false, ..page.clone() };
        assert!(!retry_ready(&no_finance, &refund_job, "2026-12-18", "Retry original refund", "payer@example.com"));
        assert!(!retry_ready(&page, &refund_job, "2026-12-18", "Retry original refund", "payer@shop"));
        let branch_page = ProviderConnectionPage { branch_id: Some("bkk".to_owned()), ..page.clone() };
        assert!(!connect_ready(&branch_page));
        assert!(!attach_ready(&branch_page, &refund_job, "re_123", "", "2026-12-18", "Stripe confirmed refund"));
        assert!(!retry_ready(&branch_page, &refund_job, "2026-12-18", "Retry original refund", ""));
        assert!(provider_date_ok("2026-12-18"));
        assert!(!provider_date_ok("2026-02-30"));
        assert!(provider_email_ok("payer@example.com"));
        assert!(!provider_email_ok("payer@example"));
        assert!(!provider_email_ok("payer@@example.com"));
        assert_eq!(provider_done_text("settlement.match"), "Payout matched to bank evidence. Reload to confirm.");
        assert!(!provider_setup_pending(&page));
        assert!(provider_provision_ready(&page));
        let mut setup_job = refund_job.clone();
        setup_job.kind = "stripe_native_refresh".to_owned();
        setup_job.state = "running".to_owned();
        let pending_page = ProviderConnectionPage { jobs: vec![setup_job.clone()], ..page.clone() };
        assert!(provider_setup_pending(&pending_page));
        assert!(!provider_provision_ready(&pending_page));
        assert!(connect_ready(&pending_page));
        setup_job.state = "completed".to_owned();
        let done_page = ProviderConnectionPage { jobs: vec![setup_job], ..page.clone() };
        assert!(!provider_setup_pending(&done_page));
        assert!(provider_provision_ready(&done_page));
        assert!(provider_onboarding_ok("https://connect.stripe.com/onboard/abc"));
        assert!(!provider_onboarding_ok("http://connect.stripe.com/onboard/abc"));
        assert!(!provider_onboarding_ok("https://connect.example.test/onboard"));
        assert!(!provider_onboarding_ok("https://connect.stripe.com.evil.test/onboard"));
        assert!(!provider_onboarding_ok("https://connect.stripe.com/onboard abc"));
        assert!(!provider_onboarding_ok(""));
        assert!(!provider_setup_unknown(&page));
        let short_page = ProviderConnectionPage { jobs: vec![refund_job.clone(); 49], ..page.clone() };
        assert!(!provider_setup_pending(&short_page));
        assert!(!provider_setup_unknown(&short_page));
        assert!(provider_provision_ready(&short_page));
        let full_page = ProviderConnectionPage { jobs: vec![refund_job.clone(); 50], ..page.clone() };
        assert!(!provider_setup_pending(&full_page));
        assert!(provider_setup_unknown(&full_page));
        assert!(provider_provision_ready(&full_page));
        let mut full_jobs = vec![refund_job.clone(); 49];
        let mut pending_job = refund_job.clone();
        pending_job.kind = "stripe_native_connect".to_owned();
        pending_job.state = "pending".to_owned();
        full_jobs.push(pending_job);
        let full_pending_page = ProviderConnectionPage { jobs: full_jobs, ..page.clone() };
        assert!(provider_setup_pending(&full_pending_page));
        assert!(!provider_setup_unknown(&full_pending_page));
        assert!(!provider_provision_ready(&full_pending_page));
    }

    #[test]
    fn settlement_helpers_match_server_rules() {
        let bank = BankTxn {
            id: "bank-1".to_owned(),
            transaction_date: "2026-12-18".to_owned(),
            description: "Stripe payout".to_owned(),
            amount_minor: 5000,
            currency: "THB".to_owned(),
            version: 4,
        };
        let other_bank = BankTxn { id: "bank-2".to_owned(), amount_minor: 900, ..bank.clone() };
        let payout = SettlementRow {
            id: "st-1".to_owned(),
            kind: "payout".to_owned(),
            provider_id: "po_1".to_owned(),
            amount_minor: 5000,
            fee_minor: 0,
            currency: "THB".to_owned(),
            state: "paid".to_owned(),
            journal_id: Some("j-1".to_owned()),
            bank_transaction_id: None,
            version: 2,
        };
        let unmapped = SettlementRow { state: "unmapped".to_owned(), journal_id: None, ..payout.clone() };
        let page = SettlementPage {
            company_id: "co1".to_owned(),
            branch_id: None,
            connection_version: Some(3),
            settlements: vec![payout.clone(), unmapped.clone()],
            bank_rows: vec![bank.clone(), other_bank],
            can_finance_approve: true,
        };
        assert!(settlement_refresh_ready(&page, "2026-12-18", "Refresh verified fees"));
        assert!(!settlement_refresh_ready(&page, "2026-12-18", "x"));
        let no_conn = SettlementPage { connection_version: None, ..page.clone() };
        assert!(!settlement_refresh_ready(&no_conn, "2026-12-18", "Refresh verified fees"));
        assert!(settlement_map_ready(&page, &unmapped, "j-9", "Posted external journal"));
        assert!(!settlement_map_ready(&page, &payout, "j-9", "Posted external journal"));
        assert!(!settlement_map_ready(&page, &unmapped, "", "Posted external journal"));
        let options = settlement_bank_options(&page, &payout);
        assert_eq!(options.len(), 1);
        assert_eq!(options[0].id, "bank-1");
        assert!(settlement_match_ready(&page, &payout, &bank, "Payout reached bank"));
        let wrong_amount = BankTxn { amount_minor: 900, ..bank.clone() };
        assert!(!settlement_match_ready(&page, &payout, &wrong_amount, "Payout reached bank"));
        let matched = SettlementRow { bank_transaction_id: Some("bank-1".to_owned()), ..payout.clone() };
        assert!(!settlement_match_ready(&page, &matched, &bank, "Payout reached bank"));
        let denied = SettlementPage { can_finance_approve: false, ..page.clone() };
        assert!(!settlement_match_ready(&denied, &payout, &bank, "Payout reached bank"));
        let branch_page = SettlementPage { branch_id: Some("bkk".to_owned()), ..page.clone() };
        assert!(!settlement_refresh_ready(&branch_page, "2026-12-18", "Refresh verified fees"));
    }

    #[test]
    fn front_desk_record_gate_matches_legacy_not_found() {
        for kind in ["pos_sale", "pos_shift", "pos_receipt", "pos_day_report", "pos_initial_stock"] {
            assert!(front_desk_kind_ok(kind));
            assert!(front_desk_record_ok(kind, "overview"));
            assert!(front_desk_record_ok(kind, ""));
        }
        for kind in [
            "",
            "sale",
            "pms_record",
            "pms_entry",
            "pms_hotel_sources",
            "pms_hotel_record",
            "pos_sales",
            "POS_SALE",
        ] {
            assert!(!front_desk_kind_ok(kind));
            assert!(!front_desk_record_ok(kind, "overview"));
        }
        assert!(front_desk_section_ok("overview"));
        assert!(front_desk_section_ok(""));
        assert!(!front_desk_section_ok("details"));
        assert!(!front_desk_record_ok("pos_sale", "details"));
        assert!(!front_desk_record_ok("pos_sale", "Overview"));
    }

    #[test]
    fn front_desk_records_reject_foreign_identities() {
        let ticket = Ticket {
            sale: Sale {
                id: "sale-1".to_owned(),
                number: "S-1".to_owned(),
                state: "open".to_owned(),
                total_minor: 1000,
                currency: "THB".to_owned(),
                business_date: "2026-12-18".to_owned(),
            },
            lines: Vec::new(),
            payments: Vec::new(),
            shifts: Vec::new(),
            version: 1,
            can_sell: true,
            can_read: true,
            can_approve: false,
            room_charge_enabled: false,
            refunds: Vec::new(),
            refunds_known: true,
        };
        assert!(front_desk_ticket_ok(&ticket, "sale-1"));
        assert!(!front_desk_ticket_ok(&ticket, "sale-2"));
        assert!(!front_desk_ticket_ok(&ticket, ""));
        let read_only = Ticket { can_sell: false, ..ticket.clone() };
        assert!(front_desk_ticket_ok(&read_only, "sale-1"));
        let neither = Ticket { can_read: false, ..read_only.clone() };
        assert!(!front_desk_ticket_ok(&neither, "sale-1"));
        let shift = Shift {
            id: "sh-1".to_owned(),
            register_id: "reg-1".to_owned(),
            register_name: "Front".to_owned(),
            business_date: "2026-12-18".to_owned(),
            state: "open".to_owned(),
            opening_minor: 0,
            counted_minor: None,
            expected_minor: None,
            variance_minor: None,
            tender_totals: Vec::new(),
            cash_expected_minor: None,
            version: 1,
        };
        assert!(front_desk_shift_ok(&shift, "sh-1"));
        assert!(!front_desk_shift_ok(&shift, "sh-2"));
        assert!(!front_desk_shift_ok(&shift, ""));
        let record = InitialRecord {
            id: "cnt-1".to_owned(),
            number: "CNT-1".to_owned(),
            status: "draft".to_owned(),
            version: 1,
            count_date: "2026-12-18".to_owned(),
            reason: "Opening".to_owned(),
            warehouse_name: "Store".to_owned(),
            sku: "SKU-1".to_owned(),
            product_name: "Rice".to_owned(),
            unit: "kg".to_owned(),
            tracking_mode: "none".to_owned(),
            counted_quantity: "10".to_owned(),
            counted_value: "500".to_owned(),
            unit_cost: "50".to_owned(),
            journal_id: String::new(),
            can_submit: true,
            can_approve: false,
            can_post: false,
            can_reject: false,
            can_cancel: true,
            lots: Vec::new(),
            decisions: Vec::new(),
        };
        let page = InitialPage {
            company_id: "co-1".to_owned(),
            available: true,
            currency: "THB".to_owned(),
            context_key: None,
            unavailable_reason: String::new(),
            can_prepare: true,
            sel_warehouse: "wh-1".to_owned(),
            sel_product: "pr-1".to_owned(),
            sel_date: "2026-12-18".to_owned(),
            readiness_posting: true,
            readiness_variance: true,
            readiness_period: true,
            warehouses: Vec::new(),
            branches: Vec::new(),
            products: Vec::new(),
            record: Some(record),
        };
        assert!(front_desk_initial_ok(&page, "cnt-1"));
        assert!(!front_desk_initial_ok(&page, "cnt-2"));
        assert!(!front_desk_initial_ok(&page, ""));
        let empty = InitialPage { record: None, ..page };
        assert!(!front_desk_initial_ok(&empty, "cnt-1"));
    }

    #[test]
    fn pos_reservations_stay_denied_and_pms_owned() {
        assert!(reservation_app_ok("pms"));
        for app in ["pos", "", "PMS", "pms ", "erp", "reservations"] {
            assert!(!reservation_app_ok(app));
            assert!(pos_reservation_denied(app));
        }
        assert!(pos_reservation_denied("pms"));
    }

    #[test]
    fn pos_reservation_record_stays_denied_and_pms_owned() {
        for kind in [
            "pms_record",
            "pms_entry",
            "pms_hotel_sources",
            "pms_hotel_record",
        ] {
            assert!(reservation_record_ok("pms", kind, "overview"));
            assert!(!reservation_record_ok("pms", kind, ""));
            assert!(!reservation_record_ok("pms", kind, "history"));
            assert!(!front_desk_record_ok(kind, "overview"));
            for app in ["pos", "", "PMS", "pms ", "erp", "reservations"] {
                assert!(!reservation_record_ok(app, kind, "overview"));
            }
        }
        for kind in ["", "pos_sale", "reservation", "PMS_RECORD", " pms_record"] {
            assert!(!reservation_record_ok("pms", kind, "overview"));
        }
        assert!(!reservation_record_ok("pms", "pms_record", "Overview"));
        assert!(!reservation_record_ok("pms", "pms_record", " overview"));
        assert!(!reservation_record_ok("pms", "pms_record", "overview "));
        assert!(pos_reservation_denied("pms"));
    }

    #[test]
    fn pos_housekeeping_record_stays_denied_and_pms_owned() {
        assert!(housekeeping_record_app_ok("pms"));
        for app in ["pos", "", "PMS", "pms ", "erp", "housekeeping"] {
            assert!(!housekeeping_record_app_ok(app));
            assert!(pos_housekeeping_record_denied(app));
        }
        assert!(pos_housekeeping_record_denied("pms"));
        for kind in [
            "pms_record",
            "pms_entry",
            "pms_hotel_sources",
            "pms_hotel_record",
        ] {
            assert!(housekeeping_record_ok("pms", kind, "overview"));
            assert!(!housekeeping_record_ok("pms", kind, ""));
            assert!(!housekeeping_record_ok("pms", kind, "history"));
            assert!(!front_desk_record_ok(kind, "overview"));
            for app in ["pos", "", "PMS", "pms ", "erp", "housekeeping"] {
                assert!(!housekeeping_record_ok(app, kind, "overview"));
                assert!(!housekeeping_record_ok(app, kind, ""));
            }
        }
        for kind in ["", "pos_sale", "housekeeping", "PMS_RECORD", " pms_record"] {
            assert!(!housekeeping_record_ok("pms", kind, "overview"));
        }
        assert!(!housekeeping_record_ok("pms", "pms_record", "Overview"));
        assert!(!housekeeping_record_ok("pms", "pms_record", " overview"));
        assert!(!housekeeping_record_ok("pms", "pms_record", "overview "));
    }

    #[test]
    fn pos_front_desk_stays_denied_and_pms_owned() {
        assert!(front_desk_app_ok("pms"));
        for app in ["pos", "", "PMS", "pms ", "erp", "front-desk"] {
            assert!(!front_desk_app_ok(app));
            assert!(pos_front_desk_denied(app));
        }
        assert!(pos_front_desk_denied("pms"));
    }

    #[test]
    fn pos_guest_account_record_stays_denied_and_pms_owned() {
        assert!(guest_account_app_ok("pms"));
        for app in ["pos", "", "PMS", "pms ", "erp", "guest-accounts"] {
            assert!(!guest_account_app_ok(app));
            assert!(pos_guest_account_denied(app));
        }
        assert!(pos_guest_account_denied("pms"));
        for kind in [
            "pms_record",
            "pms_entry",
            "pms_hotel_sources",
            "pms_hotel_record",
        ] {
            assert!(guest_account_record_ok("pms", kind, "overview"));
            assert!(!guest_account_record_ok("pms", kind, ""));
            assert!(!guest_account_record_ok("pms", kind, "history"));
            assert!(!guest_account_record_ok("pms", kind, "entries"));
            assert!(!front_desk_record_ok(kind, "overview"));
            for app in ["pos", "", "PMS", "pms ", "erp", "guest-accounts"] {
                assert!(!guest_account_record_ok(app, kind, "overview"));
                assert!(!guest_account_record_ok(app, kind, ""));
            }
        }
        for kind in ["", "pos_sale", "invoice", "PMS_RECORD", " pms_record"] {
            assert!(!guest_account_record_ok("pms", kind, "overview"));
            assert!(!guest_account_record_ok("pms", kind, ""));
        }
        assert!(!guest_account_record_ok("pms", "pms_record", "Overview"));
        assert!(!guest_account_record_ok("pms", "pms_record", " overview"));
        assert!(!guest_account_record_ok("pms", "pms_record", "overview "));
    }

    #[test]
    fn pos_rooms_record_stays_denied_and_pms_owned() {
        assert!(rooms_record_app_ok("pms"));
        for app in ["pos", "", "PMS", "pms ", "erp", "rooms"] {
            assert!(!rooms_record_app_ok(app));
            assert!(pos_rooms_record_denied(app));
        }
        assert!(pos_rooms_record_denied("pms"));
        for kind in [
            "pms_record",
            "pms_entry",
            "pms_hotel_sources",
            "pms_hotel_record",
        ] {
            assert!(rooms_record_ok("pms", kind, "overview"));
            assert!(!rooms_record_ok("pms", kind, ""));
            assert!(!rooms_record_ok("pms", kind, "history"));
            assert!(!front_desk_record_ok(kind, "overview"));
            for app in ["pos", "", "PMS", "pms ", "erp", "rooms"] {
                assert!(!rooms_record_ok(app, kind, "overview"));
                assert!(!rooms_record_ok(app, kind, ""));
            }
        }
        for kind in ["", "pos_sale", "invoice", "PMS_RECORD", " pms_record"] {
            assert!(!rooms_record_ok("pms", kind, "overview"));
            assert!(!rooms_record_ok("pms", kind, ""));
        }
        assert!(!rooms_record_ok("pms", "pms_record", "Overview"));
        assert!(!rooms_record_ok("pms", "pms_record", " overview"));
        assert!(!rooms_record_ok("pms", "pms_record", "overview "));
    }

    #[test]
    fn pos_night_audit_record_stays_denied_and_pms_owned() {
        assert!(night_audit_record_app_ok("pms"));
        for app in ["pos", "", "PMS", "pms ", "erp", "night-audit"] {
            assert!(!night_audit_record_app_ok(app));
            assert!(pos_night_audit_record_denied(app));
        }
        assert!(pos_night_audit_record_denied("pms"));
        for kind in [
            "pms_record",
            "pms_entry",
            "pms_hotel_sources",
            "pms_hotel_record",
        ] {
            assert!(night_audit_record_ok("pms", kind, "overview"));
            assert!(!night_audit_record_ok("pms", kind, ""));
            assert!(!night_audit_record_ok("pms", kind, "history"));
            assert!(!front_desk_record_ok(kind, "overview"));
            for app in ["pos", "", "PMS", "pms ", "erp", "night-audit"] {
                assert!(!night_audit_record_ok(app, kind, "overview"));
                assert!(!night_audit_record_ok(app, kind, ""));
            }
        }
        for kind in ["", "pos_sale", "invoice", "PMS_RECORD", " pms_record"] {
            assert!(!night_audit_record_ok("pms", kind, "overview"));
            assert!(!night_audit_record_ok("pms", kind, ""));
        }
        assert!(!night_audit_record_ok("pms", "pms_record", "Overview"));
        assert!(!night_audit_record_ok("pms", "pms_record", " overview"));
        assert!(!night_audit_record_ok("pms", "pms_record", "overview "));
    }

    #[test]
    fn pos_today_record_stays_denied_and_pms_owned() {
        assert!(today_record_app_ok("pms"));
        for app in ["pos", "", "PMS", "pms ", "erp", "today"] {
            assert!(!today_record_app_ok(app));
            assert!(pos_today_record_denied(app));
        }
        assert!(pos_today_record_denied("pms"));
        for kind in [
            "pms_record",
            "pms_entry",
            "pms_hotel_sources",
            "pms_hotel_record",
        ] {
            assert!(today_record_ok("pms", kind, "overview"));
            assert!(!today_record_ok("pms", kind, ""));
            assert!(!today_record_ok("pms", kind, "history"));
            assert!(!front_desk_record_ok(kind, "overview"));
            for app in ["pos", "", "PMS", "pms ", "erp", "today"] {
                assert!(!today_record_ok(app, kind, "overview"));
                assert!(!today_record_ok(app, kind, ""));
            }
        }
        for kind in ["", "pos_sale", "invoice", "PMS_RECORD", " pms_record"] {
            assert!(!today_record_ok("pms", kind, "overview"));
            assert!(!today_record_ok("pms", kind, ""));
        }
        assert!(!today_record_ok("pms", "pms_record", "Overview"));
        assert!(!today_record_ok("pms", "pms_record", " overview"));
        assert!(!today_record_ok("pms", "pms_record", "overview "));
    }

    #[test]
    fn pos_cashier_stays_denied_and_pms_owned() {
        assert!(cashier_app_ok("pms"));
        for app in ["pos", "", "PMS", "pms ", "erp", "cashier"] {
            assert!(!cashier_app_ok(app));
            assert!(pos_cashier_denied(app));
        }
        assert!(pos_cashier_denied("pms"));
    }

    #[test]
    fn front_login_allows_pos_host_and_safe_front_return() {
        assert!(front_login_app_ok("pos"));
        assert!(!pos_front_login_denied("pos"));
        for (given, want) in [
            (Some("/"), "/"),
            (Some("/login"), "/login"),
            (Some("/forgot-password"), "/forgot-password"),
            (Some("/verify-email"), "/verify-email"),
            (Some("/reset-password"), "/reset-password"),
            (Some("/acme/north"), "/acme/north"),
            (
                Some("/acme/north/branches/main/"),
                "/acme/north/branches/main/",
            ),
            (Some("/acme/north/../pos"), "/acme/pos"),
            (Some("/acme/north?tab=sales"), "/acme/north?tab=sales"),
            (Some("/acme/north?tab=sales#top"), "/acme/north?tab=sales"),
        ] {
            assert_eq!(front_login_next(given), want, "{given:?}");
        }
    }

    #[test]
    fn front_login_denies_other_hosts_and_unsafe_return() {
        for app in ["pms", "", "POS", "pos ", "erp"] {
            assert!(!front_login_app_ok(app));
            assert!(pos_front_login_denied(app));
        }
        for given in [
            None,
            Some(""),
            Some("https://evil.example/acme/north"),
            Some("//evil.example/acme/north"),
            Some("/holdings/acme/pos"),
            Some("/platform/admin/users"),
            Some("/api/v1/front-access/quick-access"),
            Some("/front/acme/north/pos"),
            Some("/front-access/login"),
            Some("/acme"),
            Some("/acme/%2e%2e/north"),
            Some("/acme/north\\pos"),
            Some("/acme/north\rpos"),
            Some("/acme/north pos"),
            Some("/acme/north%20pos"),
        ] {
            assert_eq!(front_login_next(given), "/", "{given:?}");
        }
        assert_eq!(front_login_next(Some("/acme/../north")), "/");
    }

    #[test]
    fn front_login_recovers_expired_reason_without_blocking() {
        assert!(front_login_expired(Some("expired")));
        assert!(!front_login_expired(Some("")));
        assert!(!front_login_expired(None));
        assert_eq!(front_login_next(Some("//evil.example")), "/");
    }

    #[test]
    fn front_reset_link_ok_needs_token_without_error() {
        assert!(front_reset_link_ok(Some("tok"), None));
        assert!(front_reset_link_ok(Some("tok"), Some("")));
        assert!(!front_reset_link_ok(None, None));
        assert!(!front_reset_link_ok(Some(""), None));
        assert!(!front_reset_link_ok(Some("  "), None));
        assert!(!front_reset_link_ok(Some("tok"), Some("expired")));
        assert!(!front_reset_link_ok(None, Some("expired")));
    }

    #[test]
    fn home_pages_match_legacy_front_actions_and_role_gates() {
        let sales = SalePage { items: Vec::new(), next_cursor: None };
        let shifts = |can_sell: bool| ShiftPage {
            items: Vec::new(),
            next_cursor: None,
            registers: Vec::new(),
            movements: Vec::new(),
            can_sell,
            can_approve: false,
        };
        let kitchen = |can_kitchen: bool| KitchenPage {
            items: Vec::new(),
            can_sell: false,
            can_kitchen,
            can_approve: false,
        };
        let sell = shifts(true);
        let kitchen_only = kitchen(true);
        let denied = shifts(false);
        let no_kitchen = kitchen(false);
        assert_eq!(
            home_pages(Some(&sales), Some(&sell), Some(&kitchen_only)),
            [
                ("sale", "Sale"),
                ("kitchen", "Kitchen"),
                ("shifts", "Cash shifts"),
                ("history", "History")
            ]
        );
        assert_eq!(
            home_first_page(Some(&sales), Some(&sell), Some(&kitchen_only)),
            Some("Sale")
        );
        assert_eq!(
            home_pages(Some(&sales), Some(&sell), Some(&no_kitchen)),
            [("sale", "Sale"), ("shifts", "Cash shifts"), ("history", "History")]
        );
        assert_eq!(
            home_pages(None, Some(&denied), Some(&kitchen_only)),
            [("kitchen", "Kitchen")]
        );
        assert_eq!(
            home_first_page(None, Some(&denied), Some(&kitchen_only)),
            Some("Kitchen")
        );
        assert!(home_pages(None, Some(&denied), Some(&no_kitchen)).is_empty());
        assert_eq!(home_first_page(None, Some(&denied), Some(&no_kitchen)), None);
        assert!(home_pages(None, None, None).is_empty());
    }

    #[test]
    fn home_failures_surface_each_failed_read_without_hiding_pending() {
        let pending: Option<Result<SalePage, PosError>> = None;
        let shifts: Option<Result<ShiftPage, PosError>> = Some(Ok(ShiftPage {
            items: Vec::new(),
            next_cursor: None,
            registers: Vec::new(),
            movements: Vec::new(),
            can_sell: true,
            can_approve: false,
        }));
        let kitchen: Option<Result<KitchenPage, PosError>> = Some(Err(PosError::Forbidden));
        let (sales_error, shifts_error, kitchen_error) =
            home_failures(pending.as_ref(), shifts.as_ref(), kitchen.as_ref());
        assert_eq!(sales_error, None);
        assert_eq!(shifts_error, None);
        assert_eq!(kitchen_error, Some(PosError::Forbidden));
        let sales: Option<Result<SalePage, PosError>> = Some(Err(PosError::Unauthorized));
        let shifts: Option<Result<ShiftPage, PosError>> =
            Some(Err(PosError::Unauthorized));
        let kitchen: Option<Result<KitchenPage, PosError>> =
            Some(Err(PosError::Unavailable("connection lost".to_owned())));
        let (sales_error, shifts_error, kitchen_error) =
            home_failures(sales.as_ref(), shifts.as_ref(), kitchen.as_ref());
        assert_eq!(sales_error, Some(PosError::Unauthorized));
        assert_eq!(shifts_error, Some(PosError::Unauthorized));
        assert_eq!(
            kitchen_error,
            Some(PosError::Unavailable("connection lost".to_owned()))
        );
    }

    #[test]
    fn home_tile_caption_stays_blank_on_failure() {
        let error = PosError::Forbidden;
        let (value, caption) = tile(View::Fail(&error), |page: &SalePage| {
            (page.items.len(), page.next_cursor.is_some())
        });
        assert_eq!(value, "!");
        assert_eq!(caption, "");
        let (value, caption) = tile(View::Wait, |page: &SalePage| {
            (page.items.len(), page.next_cursor.is_some())
        });
        assert_eq!(value, "…");
        assert_eq!(caption, "Loading");
    }

    #[test]
    fn shown_home_failures_collapses_identical_errors_only() {
        let forbidden = Some(PosError::Forbidden);
        let (sales, shifts, kitchen) = shown_home_failures(&forbidden, &forbidden, &forbidden);
        assert_eq!(sales, Some(PosError::Forbidden));
        assert_eq!(shifts, None);
        assert_eq!(kitchen, None);
        let lost = Some(PosError::Unavailable("connection lost".to_owned()));
        let (sales, shifts, kitchen) = shown_home_failures(&forbidden, &lost, &forbidden);
        assert_eq!(sales, Some(PosError::Forbidden));
        assert_eq!(shifts, Some(PosError::Unavailable("connection lost".to_owned())));
        assert_eq!(kitchen, None);
        let (sales, shifts, kitchen) = shown_home_failures(&None, &lost, &lost);
        assert_eq!(sales, None);
        assert_eq!(shifts, Some(PosError::Unavailable("connection lost".to_owned())));
        assert_eq!(kitchen, None);
    }

    #[test]
    fn home_unauthorized_revokes_but_tab_forbidden_keeps_ready_pages() {
        let unauthorized = Some(PosError::Unauthorized);
        let forbidden = Some(PosError::Forbidden);
        let lost = Some(PosError::Unavailable("connection lost".to_owned()));
        assert!(home_denied(&unauthorized, &None, &None));
        assert!(home_denied(&None, &unauthorized, &None));
        assert!(home_denied(&None, &None, &unauthorized));
        assert!(home_denied(&lost, &unauthorized, &None));
        assert!(!home_denied(&None, &forbidden, &None));
        assert!(!home_denied(&forbidden, &forbidden, &forbidden));
        assert!(!home_denied(&lost, &forbidden, &None));
        assert!(!home_denied(&None, &None, &None));
        assert!(!home_denied(&lost, &None, &None));
        assert!(!home_denied(&Some(PosError::NotFound), &None, &None));
        assert!(!home_denied(
            &Some(PosError::Conflict("Reload this sale.".to_owned())),
            &None,
            &None
        ));
        assert!(!home_denied(
            &Some(PosError::Invalid("bad request".to_owned())),
            &None,
            &None
        ));
    }

    #[test]
    fn pos_notifications_allow_pos_and_pms_only() {
        for app in ["pos", "pms"] {
            assert!(notification_app_ok(app));
            assert!(!pos_notification_denied(app));
        }
        for app in ["", "POS", "PMS", "pos ", " pms", "erp", "notifications"] {
            assert!(!notification_app_ok(app));
            assert!(pos_notification_denied(app));
        }
    }

    #[test]
    fn notification_lines_report_devices_preferences_and_quiet_hours() {
        let bare = PushSettings {
            available: false,
            public_key: None,
            preferences: None,
            device_count: 0,
        };
        assert_eq!(
            notification_lines(&bare),
            ["Push is not configured for this workspace"]
        );
        let settings = PushSettings {
            available: true,
            public_key: Some("key".to_owned()),
            preferences: Some(crate::port::PushPreferences {
                enabled: true,
                work_enabled: false,
                mention_enabled: true,
                system_enabled: false,
                calendar_enabled: true,
                notice_enabled: false,
                quiet_start_minute: Some(1320),
                quiet_end_minute: Some(420),
            }),
            device_count: 2,
        };
        assert_eq!(
            notification_lines(&settings),
            [
                "Devices: 2",
                "Push notifications: on",
                "Work messages: off",
                "Mentions: on",
                "System: off",
                "Calendar: on",
                "Notices: off",
                "Quiet hours: 22:00-07:00",
            ]
        );
        let mut pending = settings.clone();
        pending.preferences = None;
        assert_eq!(
            notification_lines(&pending),
            ["Devices: 2", "Preferences are unavailable"]
        );
        let mut inconsistent = settings;
        inconsistent.available = false;
        assert_eq!(
            notification_lines(&inconsistent),
            ["Push is not configured for this workspace"]
        );
        assert_eq!(quiet_text(0), "00:00");
        assert_eq!(quiet_text(1439), "23:59");
    }

    #[test]
    fn provider_write_uncertain_keeps_held_act_only_for_ambiguous_outcome() {
        let lost =
            PosError::Unavailable("outcome unknown; retry with the same idempotency key".to_owned());
        assert!(provider_write_uncertain(true, Some(&lost)));
        assert!(!provider_write_uncertain(false, Some(&lost)));
        assert!(!provider_write_uncertain(true, None));
        assert!(!refresh_only(&lost));
        for definitive in [
            PosError::Conflict("version moved".to_owned()),
            PosError::Invalid("bad reference".to_owned()),
            PosError::NotFound,
            PosError::Forbidden,
            PosError::Unauthorized,
        ] {
            assert!(!provider_write_uncertain(true, Some(&definitive)));
        }
        assert!(refresh_only(&PosError::Conflict("version moved".to_owned())));
        assert!(refresh_only(&PosError::Forbidden));
        assert!(refresh_only(&PosError::Unauthorized));
    }

}
