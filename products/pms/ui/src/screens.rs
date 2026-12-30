use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    ACCOUNT_KEYS, ACCOUNT_STATUSES, AccountFilter, BankEvidence, CashierPage, ChannelReport,
    ChargeCorrection,
    ChargeCorrectionPage, CounterRefund, Credit, CreditPage, Document, DocumentSummary, Entry, Folio,
    FrontDeskRecord,
    Guest, GuestAccount, GuestAccountDetail, GuestAccountPage, GuestFilter, GuestOption, GuestPage,
    HousekeepingPage, ITEM_KINDS, InventoryFilter, InventoryPage, Item, LOST_RELEASE_STATES,
    LostItem, MaintenanceBlock, Movement, Night, NightAuditPage, PAYMENT_METHODS, PartyOption,
    PacePoint, PushSettings,
    PmsError, PmsPort, RATE_MARKETS, REFUND_POCKETS, Refund, RoomTypeOption, TRANSFER_KINDS,
    TransferPage, TransferRequest,
    PropertySettings, PropertySummary, RangeReport, RateOption, ReportEntriesFilter, ReportEntry,
    ReportFilter,
    Reservation, ReservationDetail, ReservationFilter, ReservationGuestInput,
    ReservationLineInput, ReservationPage, ROOM_STATUSES, Room, RoomFilter, RoomPage,
    BookingEmail, BookingReadiness, BookingRoomContent, BookingSettings,
    SERVICE_STATES, SectionAction, SectionIntent, ServiceRequest, SettingsPage, Shift,
    StaffOption, STAY_STATUSES, Stay, StayAction, StayFilter, StayIntent, StayPage, Task,
    TodayView, can_accounting_approve, can_accounting_prepare, can_approve, can_assign_room, can_audit,
    can_adjustment, can_apply_deposit, can_audit_write, can_block, can_booking_fees_approve, can_booking_fees_prepare,
    can_booking_retry_email, can_booking_save,
    can_cancel, can_cashier, can_charge_add, can_check_in, can_checkout, can_change_guest, can_document_view,
    can_change_dates, can_upgrade,
    can_correction_request, can_correction_review, pos_sourced,
    can_configure, can_credit_apply, can_credit_decide, can_credit_request,
    can_edit_request,
    can_financial,
    can_frontdesk, can_guest_save, can_guests_view, can_housekeeping, can_inspect, can_item_save,
    can_lost_release, can_lost_save, can_maintenance, can_maintenance_close, can_minibar_charge,
    can_move_room, can_night_resume, can_no_show, can_online_accounting_approve, can_payment,
    can_online_accounting_prepare, can_ota_settle, can_property_create, can_property_enable, can_property_save,
    can_rate_calendar, can_rate_save,
    can_refund_decide, can_refund_pay, can_refund_request, can_reservation_cancel,
    can_transfer_cancel, can_transfer_request, can_transfer_verify,
    can_reservation_no_show, can_reservations,
    can_room_dnd,
    can_room_observe, can_room_save, can_room_type_save, can_route_guest_account,
    can_service_request, can_shift_close, can_shift_review, can_stock_move, can_task_assign,
    can_account_close, can_account_create, can_account_merge, can_account_rename,
    can_entry_transfer, can_task_complete, can_task_inspect, can_task_start, has_perm, nights_between,
    ImportAction, ImportBatch, ImportIntent, ImportReport, can_import_approve,
    can_import_prepare, validate_import_definition,
    page_no, parse_day, parse_minor,
    parse_signed_minor, prev_cursor, valid_email_ui, MAX_CASH_MOVE_MINOR,
};

const CSS: &str = include_str!("pms.css");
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
    Fail(&'a PmsError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, PmsError>>) -> View<'a, T> {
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

pub fn error_line(error: &PmsError) -> String {
    match error {
        PmsError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        PmsError::Forbidden => "Access denied — Your role cannot do this.".to_owned(),
        PmsError::NotFound => "That record was not found.".to_owned(),
        PmsError::Conflict(message) => message.clone(),
        PmsError::Unavailable(message) => message.clone(),
        PmsError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &PmsError) -> bool {
    matches!(
        error,
        PmsError::Unauthorized | PmsError::Unavailable(_)
    )
}

pub fn room_row(room: &Room) -> Row {
    Row {
        id: room.id.clone(),
        title: room.number.clone(),
        sub: join_bits(&[&room.building, &room.floor, &room.cleanliness]),
        amount: String::new(),
    }
}

pub fn stay_row(stay: &Stay) -> Row {
    Row {
        id: stay.id.clone(),
        title: join_bits(&[&stay.arrival, &stay.departure]),
        sub: join_bits(&[&stay.state, &stay.room_id]),
        amount: money(stay.total_minor, &stay.currency),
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

pub fn room_rows(page: &RoomPage) -> Vec<Row> {
    page.items.iter().map(room_row).collect()
}

pub fn stay_rows(page: &StayPage) -> Vec<Row> {
    page.items.iter().map(stay_row).collect()
}

pub fn can_view_stays(page: &StayPage) -> bool {
    page.items
        .iter()
        .any(|stay| can_frontdesk(&stay.permissions))
}

pub fn find_room<'a>(page: &'a RoomPage, id: &str) -> Option<&'a Room> {
    page.items.iter().find(|room| room.id == id)
}

pub fn find_stay<'a>(page: &'a StayPage, id: &str) -> Option<&'a Stay> {
    page.items.iter().find(|stay| stay.id == id)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Show(String),
    Missing(String),
}

pub fn pick_room(page: &RoomPage, id: &str) -> Pick {
    match find_room(page, id) {
        Some(room) => Pick::Show(room.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn pick_stay(page: &StayPage, id: &str) -> Pick {
    match find_stay(page, id) {
        Some(stay) => Pick::Show(stay.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn room_label(rooms: &[Room], id: &str) -> String {
    if id.trim().is_empty() {
        return "No room".to_owned();
    }
    rooms
        .iter()
        .find(|room| room.id == id)
        .map(|room| room.number.clone())
        .unwrap_or_else(|| id.to_owned())
}

pub fn guest_name_of_id(guests: &[GuestOption], id: &str) -> String {
    guests
        .iter()
        .find(|guest| guest.id == id)
        .map(|guest| guest.name.clone())
        .unwrap_or_else(|| id.to_owned())
}

pub fn staff_label(staff: &[StaffOption], id: &str) -> String {
    if id.trim().is_empty() {
        return "Unassigned".to_owned();
    }
    staff
        .iter()
        .find(|member| member.id == id)
        .map(|member| member.name.clone())
        .unwrap_or_else(|| id.to_owned())
}

pub fn task_kind_label(kind: &str) -> &str {
    match kind {
        "arrival" => "Before arrival",
        "stayover" => "During stay",
        "departure" => "After check-out",
        "maintenance" => "Maintenance",
        "discrepancy" => "Status mismatch",
        other => other,
    }
}

pub fn task_state_label(state: &str) -> &str {
    match state {
        "pending" => "Pending",
        "working" => "In progress",
        "clean" => "Needs inspection",
        "done" => "Inspected",
        "superseded" => "Replaced by newer work",
        other => other,
    }
}

pub fn night_state_label(state: &str) -> &str {
    match state {
        "pending" => "Closing day",
        "blocked" => "Needs correction",
        "completed" => "Completed",
        other => other,
    }
}

pub fn reservation_state_label(state: &str) -> &str {
    match state {
        "confirmed" => "Confirmed",
        "payment_pending" => "Awaiting online payment",
        "cancelled" => "Cancelled",
        "no_show" => "No-show",
        "completed" => "Completed",
        other => other,
    }
}

pub fn account_state_label(state: &str) -> &str {
    match state {
        "open" => "Open",
        "credit" => "Credit receivable",
        "closed" => "Closed",
        other => other,
    }
}

pub fn task_row(task: &Task, rooms: &[Room]) -> Row {
    Row {
        id: task.id.clone(),
        title: format!("Room {} · {}", room_label(rooms, &task.room_id), task_kind_label(&task.kind)),
        sub: join_bits(&[
            &task.date,
            task_state_label(&task.state),
            &task.assignee_id,
        ]),
        amount: if task.priority == "urgent" {
            "Urgent".to_owned()
        } else {
            task_state_label(&task.state).to_owned()
        },
    }
}

pub fn task_rows(page: &HousekeepingPage) -> Vec<Row> {
    page.items
        .iter()
        .map(|task| task_row(task, &page.rooms))
        .collect()
}

pub fn filter_tasks(tasks: &[Task], state: &str, assignee_id: &str) -> Vec<Task> {
    tasks
        .iter()
        .filter(|task| state.is_empty() || task.state == state)
        .filter(|task| assignee_id.is_empty() || task.assignee_id == assignee_id)
        .cloned()
        .collect()
}

pub fn active_maintenance(blocks: &[MaintenanceBlock]) -> Vec<MaintenanceBlock> {
    blocks
        .iter()
        .filter(|block| can_maintenance_close(&block.kind, &block.state))
        .cloned()
        .collect()
}

pub fn group_blocks(blocks: &[MaintenanceBlock]) -> Vec<MaintenanceBlock> {
    blocks
        .iter()
        .filter(|block| block.kind == "group" && block.state == "active")
        .cloned()
        .collect()
}

pub fn block_row(block: &MaintenanceBlock) -> Row {
    Row {
        id: block.id.clone(),
        title: if block.name.trim().is_empty() {
            block.id.clone()
        } else {
            block.name.clone()
        },
        sub: join_bits(&[&block.from, &block.to, &block.release_date, &block.state]),
        amount: if block.quantity > 0 {
            format!("{} rooms", block.quantity)
        } else {
            String::new()
        },
    }
}

pub fn find_task<'a>(page: &'a HousekeepingPage, id: &str) -> Option<&'a Task> {
    page.items.iter().find(|task| task.id == id)
}

pub fn pick_task(page: &HousekeepingPage, id: &str) -> Pick {
    match find_task(page, id) {
        Some(task) => Pick::Show(task.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn can_view_housekeeping(page: &HousekeepingPage) -> bool {
    can_housekeeping(&page.permissions) || can_inspect(&page.permissions)
}

pub fn night_row(night: &Night) -> Row {
    Row {
        id: night.id.clone(),
        title: night.date.clone(),
        sub: night_state_label(&night.state).to_owned(),
        amount: String::new(),
    }
}

pub fn night_rows(page: &NightAuditPage) -> Vec<Row> {
    page.items.iter().map(night_row).collect()
}

pub fn find_night<'a>(page: &'a NightAuditPage, id: &str) -> Option<&'a Night> {
    page.items.iter().find(|night| night.id == id)
}

pub fn pick_night(page: &NightAuditPage, id: &str) -> Pick {
    match find_night(page, id) {
        Some(night) => Pick::Show(night.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn shift_state_label(state: &str) -> &str {
    match state {
        "open" => "Open",
        "closed" => "Closed",
        "reviewed" => "Reviewed",
        other => other,
    }
}

pub fn shift_row(shift: &Shift, staff: &[StaffOption], currency: &str) -> Row {
    Row {
        id: shift.id.clone(),
        title: if shift.name.trim().is_empty() {
            shift.id.clone()
        } else {
            shift.name.clone()
        },
        sub: join_bits(&[
            &shift.date,
            shift_state_label(&shift.state),
            &staff_label(staff, &shift.user_id),
        ]),
        amount: money(shift.cash_minor, currency),
    }
}

pub fn shift_rows(page: &CashierPage) -> Vec<Row> {
    page.items
        .iter()
        .map(|shift| shift_row(shift, &page.staff, &page.currency))
        .collect()
}

pub fn find_shift<'a>(page: &'a CashierPage, id: &str) -> Option<&'a Shift> {
    page.items.iter().find(|shift| shift.id == id)
}

pub fn pick_shift(page: &CashierPage, id: &str) -> Pick {
    match find_shift(page, id) {
        Some(shift) => Pick::Show(shift.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn own_open_shift(page: &CashierPage) -> bool {
    !page.user_id.is_empty()
        && page
            .items
            .iter()
            .any(|shift| shift.user_id == page.user_id && shift.state == "open")
}

pub fn own_open_shifts(page: &CashierPage) -> Vec<Shift> {
    page.items
        .iter()
        .filter(|shift| {
            !page.user_id.is_empty()
                && shift.user_id == page.user_id
                && shift.state == "open"
                && shift.date == page.business_date
        })
        .cloned()
        .collect()
}

pub fn credit_state_label(state: &str) -> &str {
    match state {
        "requested" => "Requested",
        "approved" => "Approved",
        "rejected" => "Rejected",
        other => other,
    }
}

pub fn party_label(parties: &[PartyOption], id: &str) -> String {
    parties
        .iter()
        .find(|party| party.id == id)
        .map(|party| party.name.clone())
        .unwrap_or_else(|| id.to_owned())
}

pub fn credit_row(credit: &Credit, parties: &[PartyOption], currency: &str) -> Row {
    Row {
        id: credit.id.clone(),
        title: party_label(parties, &credit.party_id),
        sub: join_bits(&[
            credit_state_label(&credit.state),
            &format!("{} days", credit.terms),
            &credit.requested_by,
        ]),
        amount: money(credit.limit_minor, currency),
    }
}

pub fn credit_rows(page: &CreditPage) -> Vec<Row> {
    page.items
        .iter()
        .map(|credit| credit_row(credit, &page.parties, &page.currency))
        .collect()
}

pub fn requested_credits(page: &CreditPage) -> Vec<Credit> {
    page.items
        .iter()
        .filter(|credit| credit.state == "requested")
        .cloned()
        .collect()
}

pub fn approved_credits(page: &CreditPage) -> Vec<Credit> {
    page.items
        .iter()
        .filter(|credit| credit.state == "approved")
        .cloned()
        .collect()
}

pub fn refund_state_label(state: &str) -> &str {
    match state {
        "requested" => "Requested",
        "approved" => "Approved",
        "rejected" => "Rejected",
        "paid" => "Paid",
        other => other,
    }
}

pub fn refund_row(refund: &Refund, currency: &str) -> Row {
    Row {
        id: refund.id.clone(),
        title: format!("{} refund", refund.pocket),
        sub: join_bits(&[
            refund_state_label(&refund.state),
            &refund.reason,
            &refund.requested_by,
        ]),
        amount: money(refund.amount_minor, currency),
    }
}

pub fn booking_email_row(email: &BookingEmail) -> Row {
    Row {
        id: email.id.clone(),
        title: if email.reservation_id.trim().is_empty() {
            email.id.clone()
        } else {
            email.reservation_id.clone()
        },
        sub: join_bits(&[
            &email.state,
            &format!("{} attempt(s)", email.attempts),
            &email.last_error,
        ]),
        amount: String::new(),
    }
}

pub fn failed_booking_emails(emails: &[BookingEmail]) -> Vec<BookingEmail> {
    emails
        .iter()
        .filter(|email| email.state == "failed")
        .cloned()
        .collect()
}

pub fn refunds_for_account(refunds: &[Refund], account_id: &str) -> Vec<Refund> {
    refunds
        .iter()
        .filter(|refund| refund.guest_account_id == account_id)
        .cloned()
        .collect()
}

pub fn find_refund<'a>(refunds: &'a [Refund], id: &str) -> Option<&'a Refund> {
    refunds.iter().find(|refund| refund.id == id)
}

pub fn picked_refund<'a>(want: &str, refund: Option<&'a Refund>) -> Option<&'a Refund> {
    refund.filter(|refund| !want.is_empty() && refund.id == want)
}

pub fn refund_record_section_ok(section: &str) -> bool {
    section.is_empty() || section == "overview"
}

pub fn picked_counter_refund(want: &str, counter: Option<CounterRefund>) -> Option<CounterRefund> {
    counter.filter(|counter| !want.is_empty() && counter.id == want)
}

pub fn counter_refund_amount(counter: &CounterRefund) -> i64 {
    counter.refund_amount_minor.unwrap_or(counter.amount_minor)
}

pub fn counter_refund_reason(counter: &CounterRefund) -> &str {
    match counter.refund_reason.as_deref() {
        Some(reason) if !reason.trim().is_empty() => reason,
        _ => "—",
    }
}

pub fn is_counter_refund_miss(error: &PmsError) -> bool {
    match error {
        PmsError::Invalid(_) => true,
        PmsError::Unavailable(message) => {
            message.contains("counter refund") || message == "missing id in PMS response"
        }
        _ => false,
    }
}

pub fn refund_record_counter_fallback(
    want: &str,
    list_error: Option<PmsError>,
    counter: Result<Option<CounterRefund>, PmsError>,
) -> Result<Option<CounterRefund>, PmsError> {
    match counter {
        Ok(found) => match picked_counter_refund(want, found) {
            Some(counter) => Ok(Some(counter)),
            None => match list_error {
                Some(error) => Err(error),
                None => Ok(None),
            },
        },
        Err(error) if is_counter_refund_miss(&error) => match list_error {
            Some(error) => Err(error),
            None => Ok(None),
        },
        Err(error) => {
            if list_error.is_none() && matches!(error, PmsError::NotFound) {
                Ok(None)
            } else if matches!(
                list_error,
                Some(PmsError::Forbidden | PmsError::Unauthorized)
            ) && !matches!(error, PmsError::Forbidden | PmsError::Unauthorized)
            {
                Err(list_error.expect("list auth error"))
            } else {
                Err(error)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefundAction {
    Decide,
    Pay,
    None,
}

pub fn refund_record_action(state: &str) -> RefundAction {
    match state {
        "requested" => RefundAction::Decide,
        "approved" => RefundAction::Pay,
        _ => RefundAction::None,
    }
}

pub fn transfer_state_label(state: &str) -> &str {
    match state {
        "pending" => "Pending verification",
        "verified" => "Verified",
        "cancelled" => "Cancelled",
        other => other,
    }
}

pub fn pending_transfers(page: &TransferPage) -> Vec<TransferRequest> {
    page.items
        .iter()
        .filter(|transfer| transfer.state == "pending")
        .cloned()
        .collect()
}

pub fn transfers_for_account(
    transfers: &[TransferRequest],
    account_id: &str,
) -> Vec<TransferRequest> {
    transfers
        .iter()
        .filter(|transfer| transfer.guest_account_id == account_id)
        .cloned()
        .collect()
}

pub fn transfer_row(transfer: &TransferRequest) -> Row {
    let kind = if transfer.kind == "deposit" {
        "deposit transfer"
    } else {
        "bank transfer"
    };
    Row {
        id: transfer.id.clone(),
        title: kind.to_owned(),
        sub: join_bits(&[
            transfer_state_label(&transfer.state),
            &transfer.reference,
            &transfer.business_date,
            &transfer.recorded_by,
        ]),
        amount: money(transfer.amount_minor, &transfer.currency),
    }
}

pub fn matching_evidence<'a>(
    transfer: &TransferRequest,
    evidence: &'a [BankEvidence],
) -> Vec<&'a BankEvidence> {
    evidence
        .iter()
        .filter(|row| {
            row.amount_minor == transfer.amount_minor
                && row.external_id == transfer.reference
                && row.currency == transfer.currency
                && row.transaction_date == transfer.business_date
        })
        .collect()
}

pub fn transfer_request_terms(
    amount: &str,
    reference: &str,
    shift_id: &str,
    kind: &str,
) -> Result<(i64, String, String), String> {
    let Some(amount_minor) = parse_minor(amount).filter(|amount| *amount > 0) else {
        return Err("Enter a transfer amount above zero, like 250 or 250.50.".to_owned());
    };
    if !TRANSFER_KINDS.contains(&kind) {
        return Err("Choose whether this transfer pays the bill or a deposit.".to_owned());
    }
    if shift_id.trim().is_empty() {
        return Err("Choose your open cashier shift.".to_owned());
    }
    let reference = reference.trim().to_owned();
    if reference.chars().count() < 2 || reference.chars().count() > 150 {
        return Err("Enter the bank reference (2 to 150 characters).".to_owned());
    }
    Ok((amount_minor, reference, kind.to_owned()))
}

pub fn ota_settle_terms(
    account: &GuestAccount,
    gross: &str,
    commission: &str,
    fees: &str,
    reference: &str,
    shift_id: &str,
) -> Result<(i64, i64, i64, String), String> {
    let Some(gross_minor) = parse_minor(gross).filter(|amount| *amount > 0) else {
        return Err(
            "Enter the receivable settled above zero, like 1250 or 1250.50.".to_owned(),
        );
    };
    let Some(due_minor) = account.due_minor.filter(|due| *due > 0) else {
        return Err("Reload this guest account before settling it.".to_owned());
    };
    if gross_minor > due_minor {
        return Err(
            "That settles more than the amount due on this guest account.".to_owned(),
        );
    }
    let kept = |value: &str, label: &str| -> Result<i64, String> {
        if value.trim().is_empty() {
            return Ok(0);
        }
        parse_minor(value).ok_or_else(|| {
            format!("Enter {label} as zero or more, like 0 or 12.50.")
        })
    };
    let commission_minor = kept(commission, "the commission")?;
    let fees_minor = kept(fees, "the fees")?;
    if commission_minor
        .checked_add(fees_minor)
        .is_none_or(|kept| kept >= gross_minor)
    {
        return Err(
            "Commission and fees must be less than the receivable settled, so the bank still receives part of it."
                .to_owned(),
        );
    }
    if shift_id.trim().is_empty() {
        return Err("Choose your open cashier shift.".to_owned());
    }
    let reference = reference.trim().to_owned();
    if reference.is_empty() || reference.chars().count() > 2000 {
        return Err(
            "Enter the OTA or company remittance reference (up to 2000 characters)."
                .to_owned(),
        );
    }
    Ok((gross_minor, commission_minor, fees_minor, reference))
}

fn payment_method_label(method: &str) -> &'static str {
    match method {
        "transfer" => "Bank transfer",
        "edc" => "EDC",
        _ => "Cash",
    }
}

fn payment_terms(
    amount: &str,
    method: &str,
    reference: &str,
    shift_id: &str,
) -> Result<(i64, String), String> {
    let Some(amount_minor) = parse_minor(amount).filter(|amount| *amount > 0) else {
        return Err("Enter a payment amount above zero, like 250 or 250.50.".to_owned());
    };
    if !PAYMENT_METHODS.contains(&method) {
        return Err("Choose how the guest paid.".to_owned());
    }
    if shift_id.trim().is_empty() {
        return Err("Choose your open cashier shift.".to_owned());
    }
    let reference = reference.trim().to_owned();
    if method != "cash" && reference.is_empty() {
        return Err("Enter the transfer or EDC reference.".to_owned());
    }
    if reference.chars().count() > 2000 {
        return Err("Reference is too long (up to 2000 characters).".to_owned());
    }
    Ok((amount_minor, reference))
}

pub fn can_open_shift(page: &CashierPage) -> bool {
    can_cashier(&page.permissions) && !page.user_id.is_empty() && !own_open_shift(page)
}

pub fn can_view_shifts(page: &CashierPage) -> bool {
    can_cashier(&page.permissions) || can_approve(&page.permissions) || can_audit(&page.permissions)
}

fn minor_plain(minor: i64) -> String {
    let sign = if minor < 0 { "-" } else { "" };
    let abs = minor.unsigned_abs();
    format!("{sign}{}.{:02}", abs / 100, abs % 100)
}

pub fn can_view_night_audit(page: &NightAuditPage) -> bool {
    can_audit(&page.permissions)
}

pub fn can_start_night(page: &NightAuditPage) -> bool {
    page.property_state == "open"
        && !page.business_date.is_empty()
        && !page
            .items
            .iter()
            .any(|night| night.date == page.business_date)
}

pub fn night_controls_ready(page: &NightAuditPage) -> bool {
    page.day_controls.as_ref().is_some_and(|controls| {
        controls.business_date == page.business_date && controls.blockers.is_empty()
    })
}

pub fn can_resume_night(page: &NightAuditPage, night: &Night) -> bool {
    can_night_resume(&night.state)
        && night.date == page.business_date
        && page.property_state == "closing"
}

pub fn night_scope_key(holding_slug: &str, port: &Arc<dyn PmsPort>) -> String {
    let ptr = Arc::as_ptr(port) as *const () as usize;
    format!("{holding_slug}\u{1f}{ptr:x}")
}

pub fn picked_night<'a>(want: &str, night: Option<&'a Night>) -> Option<&'a Night> {
    night.filter(|night| night.id == want)
}

pub fn record_fresh(want: &str, fetched: Option<&str>) -> bool {
    !want.is_empty() && fetched == Some(want)
}

pub fn picked_record<'a>(
    want: &str,
    fetched: Option<&str>,
    value: &'a Result<Option<Night>, PmsError>,
) -> Option<&'a Night> {
    if !record_fresh(want, fetched) {
        return None;
    }
    match value {
        Ok(Some(night)) => picked_night(want, Some(night)),
        _ => None,
    }
}

pub fn fresh_record<'a, T>(
    want: Option<&str>,
    got: Option<&'a (Option<String>, Result<Option<T>, PmsError>)>,
) -> Option<&'a Result<Option<T>, PmsError>> {
    match (want, got) {
        (Some(want_id), Some((fetched, value))) if record_fresh(want_id, fetched.as_deref()) => {
            Some(value)
        }
        _ => None,
    }
}

pub fn stamped<'a, T>(
    stamp_now: &str,
    got: Option<&'a (Option<String>, Result<T, PmsError>)>,
) -> Option<&'a Result<T, PmsError>> {
    match got {
        Some((Some(stamp), value)) if stamp == stamp_now => Some(value),
        _ => None,
    }
}

pub fn route_account_options(accounts: &[GuestAccount], stay: &Stay) -> Vec<GuestAccount> {
    if stay.reservation_id.trim().is_empty() {
        return Vec::new();
    }
    accounts
        .iter()
        .filter(|account| account.reservation_id == stay.reservation_id)
        .filter(|account| can_charge_add(&account.state))
        .cloned()
        .collect()
}

pub fn route_account_label(account: &GuestAccount) -> String {
    let name = if account.name.trim().is_empty() {
        account.id.as_str()
    } else {
        account.name.as_str()
    };
    format!("{name} · {}", account_state_label(&account.state))
}

pub fn stay_type_id(rooms: &[Room], stay: &Stay) -> Option<String> {
    rooms
        .iter()
        .find(|room| room.id == stay.room_id)
        .map(|room| room.type_id.clone())
        .filter(|type_id| !type_id.trim().is_empty())
}

pub fn upgrade_room_options(rooms: &[Room], stay: &Stay) -> Vec<Room> {
    let current_type = stay_type_id(rooms, stay);
    rooms
        .iter()
        .filter(|room| {
            room.active && room.id != stay.room_id && room.cleanliness == "inspected"
        })
        .filter(|room| current_type.as_deref().is_none_or(|kind| room.type_id != kind))
        .cloned()
        .collect()
}

pub fn change_dates_terms(
    stay: &Stay,
    business_date: &str,
    arrival: &str,
    departure: &str,
    rate_id: &str,
    reason: &str,
) -> Result<(String, String, String, String), String> {
    if !can_change_dates(&stay.state) {
        return Err("This stay is closed, so its dates cannot change.".to_owned());
    }
    let arrival = arrival.trim();
    let departure = departure.trim();
    let (Some(arrival_days), Some(departure_days)) =
        (parse_day(arrival), parse_day(departure))
    else {
        return Err("Choose valid arrival and departure dates.".to_owned());
    };
    let Some(business_days) = parse_day(business_date.trim()) else {
        return Err(
            "Reload this stay before changing its dates — the current business date is missing."
                .to_owned(),
        );
    };
    if departure_days <= arrival_days || departure_days - arrival_days > 730 {
        return Err("Departure must be after arrival, within 730 nights.".to_owned());
    }
    if stay.state == "in_house" {
        if arrival != stay.arrival {
            return Err(
                "Arrival cannot change while the guest is in house — change the departure date only."
                    .to_owned(),
            );
        }
        if departure_days <= business_days {
            return Err("Use check-out for a departure today.".to_owned());
        }
    } else if arrival_days < business_days {
        return Err("Arrival cannot be before the current business date.".to_owned());
    }
    let rate_id = rate_id.trim();
    if rate_id.is_empty() || rate_id.chars().count() > 128 || rate_id.chars().any(char::is_control) {
        return Err("Choose a rate plan for these dates.".to_owned());
    }
    let reason = reason.trim();
    if reason.is_empty() || reason.chars().count() > 2000 {
        return Err(
            "Give a reason for changing these dates (up to 2000 characters).".to_owned(),
        );
    }
    Ok((
        arrival.to_owned(),
        departure.to_owned(),
        rate_id.to_owned(),
        reason.to_owned(),
    ))
}

pub fn upgrade_terms(
    stay: &Stay,
    business_date: &str,
    room_id: &str,
    rate_id: &str,
    reason: &str,
) -> Result<(String, String, String), String> {
    if !can_upgrade(&stay.state) {
        return Err("Only an in-house stay can be upgraded.".to_owned());
    }
    let (Some(business_days), Some(departure_days)) = (
        parse_day(business_date.trim()),
        parse_day(stay.departure.trim()),
    ) else {
        return Err("Reload this stay before upgrading — its dates are missing.".to_owned());
    };
    if departure_days <= business_days {
        return Err(
            "Use check-out for a departure today — an upgrade needs a future night."
                .to_owned(),
        );
    }
    let room_id = room_id.trim();
    if room_id.is_empty() || room_id.chars().count() > 200 || room_id.chars().any(char::is_control)
    {
        return Err("Choose a room to upgrade to.".to_owned());
    }
    if room_id == stay.room_id {
        return Err(
            "Choose a different room — use Move room within the same room type.".to_owned(),
        );
    }
    let rate_id = rate_id.trim();
    if rate_id.is_empty() || rate_id.chars().count() > 128 || rate_id.chars().any(char::is_control) {
        return Err("Choose a rate plan for the new room.".to_owned());
    }
    let reason = reason.trim();
    if reason.is_empty() || reason.chars().count() > 2000 {
        return Err("Give a reason for upgrading this stay (up to 2000 characters).".to_owned());
    }
    Ok((room_id.to_owned(), rate_id.to_owned(), reason.to_owned()))
}

pub fn linked_stays<'a>(reservation_id: &str, stays: &'a [Stay]) -> Vec<&'a Stay> {
    stays
        .iter()
        .filter(|stay| stay.reservation_id == reservation_id)
        .collect()
}

pub fn reservation_row(reservation: &Reservation, stays: &[Stay], rooms: &[Room]) -> Row {
    let linked: Vec<String> = linked_stays(&reservation.id, stays)
        .iter()
        .map(|stay| {
            format!(
                "{} → {} · {}",
                stay.arrival,
                stay.departure,
                room_label(rooms, &stay.room_id)
            )
        })
        .collect();
    Row {
        id: reservation.id.clone(),
        title: reservation.number.clone(),
        sub: join_bits(&[
            &reservation.guest_name,
            reservation_state_label(&reservation.state),
            &reservation.source,
        ]),
        amount: linked.join(" · "),
    }
}

pub fn reservation_rows(page: &ReservationPage) -> Vec<Row> {
    page.items
        .iter()
        .map(|reservation| reservation_row(reservation, &page.stays, &[]))
        .collect()
}

pub fn find_reservation<'a>(page: &'a ReservationPage, id: &str) -> Option<&'a Reservation> {
    page.items.iter().find(|item| item.id == id)
}

pub fn pick_reservation(page: &ReservationPage, id: &str) -> Pick {
    match find_reservation(page, id) {
        Some(item) => Pick::Show(item.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn can_view_reservations(page: &ReservationPage) -> bool {
    can_reservations(&page.permissions)
}

pub fn can_view_guest_accounts(page: &GuestAccountPage) -> bool {
    can_cashier(&page.permissions)
        || can_frontdesk(&page.permissions)
        || can_approve(&page.permissions)
}

pub fn can_view_reservation_detail(detail: &ReservationDetail) -> bool {
    can_reservations(&detail.permissions)
}

pub fn account_row(account: &GuestAccount, guest_name: &str) -> Row {
    Row {
        id: account.id.clone(),
        title: if guest_name.is_empty() {
            account.name.clone()
        } else {
            format!("{guest_name} · {}", account.name)
        },
        sub: account_state_label(&account.state).to_owned(),
        amount: match account.due_minor {
            Some(due) => money(due, &account.currency),
            None => String::new(),
        },
    }
}

pub fn account_rows(page: &crate::port::GuestAccountPage, guests: &[GuestOption]) -> Vec<Row> {
    page.items
        .iter()
        .map(|account| account_row(account, &guest_name_of_id(guests, &account.guest_id)))
        .collect()
}

pub fn find_account<'a>(
    page: &'a crate::port::GuestAccountPage,
    id: &str,
) -> Option<&'a GuestAccount> {
    page.items.iter().find(|account| account.id == id)
}

pub fn pick_account(page: &crate::port::GuestAccountPage, id: &str) -> Pick {
    match find_account(page, id) {
        Some(account) => Pick::Show(account.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn guest_row(guest: &Guest) -> Row {
    let open = guest.requests.iter().filter(|item| item.state == "open").count();
    Row {
        id: guest.id.clone(),
        title: guest.name.clone(),
        sub: join_bits(&[&guest.nationality, &guest.phone, &guest.preferred_language]),
        amount: if open == 1 {
            "1 open request".to_owned()
        } else if open > 1 {
            format!("{open} open requests")
        } else {
            String::new()
        },
    }
}

pub fn guest_rows(page: &GuestPage) -> Vec<Row> {
    page.items.iter().map(guest_row).collect()
}

pub fn find_guest<'a>(page: &'a GuestPage, id: &str) -> Option<&'a Guest> {
    page.items.iter().find(|guest| guest.id == id)
}

pub fn pick_guest(page: &GuestPage, id: &str) -> Pick {
    match find_guest(page, id) {
        Some(guest) => Pick::Show(guest.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn item_kind_label(kind: &str) -> &str {
    match kind {
        "minibar" => "Minibar",
        "supply" => "Supply",
        "linen" => "Linen",
        other => other,
    }
}

pub fn movement_label(kind: &str) -> &str {
    match kind {
        "minibar.charge" => "Minibar charge",
        "supply.consume" => "Supply used",
        "linen.receive" => "Linen received",
        "linen.issue" => "Linen issued",
        "linen.return" => "Linen returned",
        "linen.wash" => "Linen to laundry",
        "linen.clean" => "Linen cleaned",
        "linen.loss" => "Linen lost",
        other => other,
    }
}

pub fn movement_stock_hint(kind: &str) -> &str {
    match kind {
        "linen.receive" => "Adds clean linen. No warehouse stock is deducted on receipt.",
        "linen.issue" => "Already-charged clean linen is used first, including legacy and recycled units. Only the excess above that deducts warehouse stock once, from fresh units.",
        "linen.return" | "linen.wash" | "linen.clean" | "linen.loss" => "Does not deduct warehouse stock.",
        _ => "",
    }
}

pub fn lost_state_label(state: &str) -> &str {
    match state {
        "stored" => "Stored",
        "returned" => "Returned",
        "disposed" => "Disposed",
        other => other,
    }
}

pub fn item_counts_line(item: &Item) -> String {
    format!(
        "Clean {} · Issued {} · Laundry {} · Lost {}",
        item.clean, item.issued, item.laundry, item.lost_count
    )
}

pub fn item_row(item: &Item, currency: &str) -> Row {
    Row {
        id: item.id.clone(),
        title: item.name.clone(),
        sub: join_bits(&[item_kind_label(&item.kind), &item_counts_line(item)]),
        amount: money(item.price_minor, currency),
    }
}

pub fn item_rows(page: &InventoryPage) -> Vec<Row> {
    page.items
        .iter()
        .map(|item| item_row(item, &page.currency))
        .collect()
}

pub fn find_item<'a>(page: &'a InventoryPage, id: &str) -> Option<&'a Item> {
    page.items.iter().find(|item| item.id == id)
}

pub fn pick_item(page: &InventoryPage, id: &str) -> Pick {
    match find_item(page, id) {
        Some(item) => Pick::Show(item.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn pinned_item(want: &str, item: Item) -> Result<Item, PmsError> {
    if !want.is_empty() && item.id == want {
        Ok(item)
    } else {
        Err(PmsError::Unavailable(
            "mismatched item id in PMS response".to_owned(),
        ))
    }
}

pub fn movement_row(movement: &Movement, rooms: &[Room]) -> Row {
    Row {
        id: movement.id.clone(),
        title: movement_label(&movement.kind).to_owned(),
        sub: join_bits(&[
            &movement.date,
            &room_label(rooms, &movement.room_id),
            &movement.reason,
        ]),
        amount: format!("× {}", movement.quantity),
    }
}

pub fn lost_row(lost: &LostItem, rooms: &[Room]) -> Row {
    Row {
        id: lost.id.clone(),
        title: lost.description.clone(),
        sub: join_bits(&[
            &lost.found_date,
            &room_label(rooms, &lost.room_id),
            &lost.location,
            lost_state_label(&lost.state),
        ]),
        amount: String::new(),
    }
}

pub fn lost_rows(page: &InventoryPage) -> Vec<Row> {
    page.lost_items
        .iter()
        .map(|lost| lost_row(lost, &page.rooms))
        .collect()
}

pub fn occupancy_line(fraction: f64) -> String {
    if fraction.is_finite() {
        format!("{:.1}%", fraction * 100.0)
    } else {
        "0.0%".to_owned()
    }
}

pub fn report_day_row(day: &crate::port::ReportDay, currency: &str) -> Row {
    Row {
        id: day.date.clone(),
        title: day.date.clone(),
        sub: format!("Sold {} of {}", day.sold, day.capacity),
        amount: money(day.room_revenue, currency),
    }
}

pub fn channel_row(channel: &ChannelReport, currency: &str) -> Row {
    Row {
        id: channel.source.clone(),
        title: channel.source.clone(),
        sub: format!(
            "{} reservations · {} nights",
            channel.reservations, channel.room_nights
        ),
        amount: money(channel.quoted_total, currency),
    }
}

pub fn report_entry_row(entry: &ReportEntry) -> Row {
    Row {
        id: entry.id.clone(),
        title: if entry.description.trim().is_empty() {
            entry.kind.clone()
        } else {
            entry.description.clone()
        },
        sub: join_bits(&[&entry.date, &entry.kind, &entry.reference]),
        amount: money(entry.total_minor, ""),
    }
}

pub fn pace_line(point: &PacePoint) -> String {
    if !point.covered {
        return format!(
            "Unknown before {}",
            point.coverage_since.as_deref().unwrap_or("history start")
        );
    }
    format!(
        "{} reservations · {} nights · {}",
        point.reservations,
        point.room_nights,
        money(point.quoted_total, "")
    )
}

pub fn report_csv(report: &RangeReport) -> String {
    let currency = report.currency.trim();
    let note = if currency.is_empty() {
        "Amounts in minor units".to_owned()
    } else {
        format!("Amounts in {currency} minor units")
    };
    let mut lines = vec![
        note,
        "date,capacity,sold,roomRevenue,netRevenue,tax,refunds,cancellations,noShows".to_owned(),
    ];
    for day in &report.days {
        lines.push(format!(
            "{},{},{},{},{},{},{},{},{}",
            day.date,
            day.capacity,
            day.sold,
            day.room_revenue,
            day.net_revenue,
            day.tax,
            day.refunds,
            day.cancellations,
            day.no_shows
        ));
    }
    lines.join("\r\n")
}

pub fn pace_csv(report: &RangeReport) -> String {
    let mut lines =
        vec!["Observation,Covered,Reservations,Room nights,Quoted total (minor units)".to_owned()];
    for point in [&report.pace.previous, &report.pace.current]
        .into_iter()
        .flatten()
    {
        if point.covered {
            lines.push(format!(
                "{},{},{},{},{}",
                point.as_of,
                point.covered,
                point.reservations,
                point.room_nights,
                point.quoted_total
            ));
        } else {
            lines.push(format!("{},{},,,", point.as_of, point.covered));
        }
    }
    lines.join("\r\n")
}

pub fn report_csv_href(report: &RangeReport) -> String {
    format!(
        "data:text/csv;charset=utf-8,{}",
        erpx_client::wire::escape(&format!("\u{feff}{}", report_csv(report)))
    )
}

pub fn pace_csv_href(report: &RangeReport) -> String {
    format!(
        "data:text/csv;charset=utf-8,{}",
        erpx_client::wire::escape(&format!("\u{feff}{}", pace_csv(report)))
    )
}

fn csv_part(value: &str) -> String {
    let part: String = value
        .chars()
        .map(|ch| {
            if ch == '/' || ch == '\\' || ch.is_control() {
                '-'
            } else {
                ch
            }
        })
        .collect();
    let part = part.trim().trim_matches('.');
    if part.is_empty() {
        "range".to_owned()
    } else {
        part.to_owned()
    }
}

pub fn report_csv_filename(report: &RangeReport) -> String {
    format!(
        "pms-{}-{}.csv",
        csv_part(&report.from),
        csv_part(&report.to)
    )
}

pub fn pace_csv_filename(report: &RangeReport) -> String {
    format!(
        "pms-pace-{}-{}.csv",
        csv_part(&report.from),
        csv_part(&report.to)
    )
}

#[cfg(test)]
mod report_csv_tests {
    use super::*;
    use crate::port::{
        FinanceBalances, NightSummary, PacePickup, ReportBalances, ReportFlow, ReportPace,
        ReportTotals,
    };

    fn fixture_report() -> RangeReport {
        RangeReport {
            property_id: "prop1".to_owned(),
            property_name: "Hotel One".to_owned(),
            branch_id: "br1".to_owned(),
            property_state: "open".to_owned(),
            business_date: "2026-01-02".to_owned(),
            property_business_date: "2026-01-02".to_owned(),
            currency: "THB".to_owned(),
            from: "2026-01-01".to_owned(),
            to: "2026-01-02".to_owned(),
            days: vec![
                crate::port::ReportDay {
                    date: "2026-01-01".to_owned(),
                    capacity: 10,
                    sold: 5,
                    room_revenue: 500_000,
                    net_revenue: 540_000,
                    tax: 37_800,
                    refunds: 0,
                    cancellations: 1,
                    no_shows: 0,
                },
                crate::port::ReportDay {
                    date: "2026-01-02".to_owned(),
                    capacity: 10,
                    sold: 8,
                    room_revenue: 800_000,
                    net_revenue: 860_000,
                    tax: 60_200,
                    refunds: 12_000,
                    cancellations: 0,
                    no_shows: 1,
                },
            ],
            totals: ReportTotals {
                capacity: 20,
                sold: 13,
                room_revenue: 1_300_000,
                net_revenue: 1_400_000,
                tax: 98_000,
                refunds: 12_000,
                cancellations: 1,
                no_shows: 1,
                occupancy: 0.65,
                adr: 100_000,
                revpar: 65_000,
            },
            flow: ReportFlow {
                arrivals: 3,
                departures: 2,
                in_house: 7,
            },
            balances: ReportBalances {
                source: "pms_guest_accounts".to_owned(),
                due: 250_000,
                advance: 40_000,
                deposit: 30_000,
                total_accounts: 9,
                open_accounts: 4,
                credit_accounts: 1,
                accounts_with_due: 2,
            },
            finance_balances: FinanceBalances {
                receivable: 250_000,
                advance: -40_000,
                deposit: -30_000,
                refund_payable: -12_000,
                unallocated: 0,
            },
            night_audit: NightSummary {
                business_date: "2026-01-02".to_owned(),
                night_state: None,
                job_state: Some("completed".to_owned()),
                ready: true,
                blockers: Vec::new(),
            },
            as_of: "2026-01-03T00:00:00Z".to_owned(),
            pace: ReportPace {
                current: Some(PacePoint {
                    as_of: "2026-01-03T00:00:00Z".to_owned(),
                    coverage_since: None,
                    covered: true,
                    reservations: 12,
                    room_nights: 30,
                    quoted_total: 3_000_000,
                }),
                previous: Some(PacePoint {
                    as_of: "2025-12-27T00:00:00Z".to_owned(),
                    coverage_since: Some("2025-12-01T00:00:00Z".to_owned()),
                    covered: false,
                    reservations: 10,
                    room_nights: 25,
                    quoted_total: 2_400_000,
                }),
                net_pickup: Some(PacePickup {
                    reservations: 2,
                    room_nights: 5,
                    quoted_total: 600_000,
                }),
            },
            channels: Vec::new(),
        }
    }

    #[test]
    fn daily_csv_matches_next_text() {
        assert_eq!(
            report_csv(&fixture_report()),
            "Amounts in THB minor units\r\ndate,capacity,sold,roomRevenue,netRevenue,tax,refunds,cancellations,noShows\r\n2026-01-01,10,5,500000,540000,37800,0,1,0\r\n2026-01-02,10,8,800000,860000,60200,12000,0,1"
        );
    }

    #[test]
    fn pace_csv_keeps_uncovered_row_empty() {
        assert_eq!(
            pace_csv(&fixture_report()),
            "Observation,Covered,Reservations,Room nights,Quoted total (minor units)\r\n2025-12-27T00:00:00Z,false,,,\r\n2026-01-03T00:00:00Z,true,12,30,3000000"
        );
        let mut empty = fixture_report();
        empty.pace = ReportPace {
            current: None,
            previous: None,
            net_pickup: None,
        };
        assert_eq!(
            pace_csv(&empty),
            "Observation,Covered,Reservations,Room nights,Quoted total (minor units)"
        );
    }

    #[test]
    fn csv_href_and_filename_match_next_download() {
        let report = fixture_report();
        let href = report_csv_href(&report);
        assert!(
            href.starts_with("data:text/csv;charset=utf-8,%EF%BB%BFAmounts%20in%20THB"),
            "{href}"
        );
        assert!(href.contains("%0D%0A"), "{href}");
        assert!(href.contains("2026-01-01%2C10%2C5%2C500000"), "{href}");
        assert!(!href.contains('\r'), "{href}");
        let pace_href = pace_csv_href(&report);
        assert!(
            pace_href.contains("2025-12-27T00%3A00%3A00Z%2Cfalse%2C%2C%2C"),
            "{pace_href}"
        );
        assert_eq!(
            report_csv_filename(&report),
            "pms-2026-01-01-2026-01-02.csv"
        );
        assert_eq!(
            pace_csv_filename(&report),
            "pms-pace-2026-01-01-2026-01-02.csv"
        );
    }
}

pub fn open_requests(guest: &Guest) -> Vec<ServiceRequest> {
    guest
        .requests
        .iter()
        .filter(|item| can_edit_request(&item.state))
        .cloned()
        .collect()
}

pub fn request_state_label(state: &str) -> &str {
    match state {
        "open" => "Open",
        "completed" => "Done",
        "cancelled" => "Cancelled",
        other => other,
    }
}

pub fn account_due_line(account: &GuestAccount) -> String {
    let (Some(due), Some(advance), Some(deposit)) =
        (account.due_minor, account.advance_minor, account.deposit_minor)
    else {
        return "Amounts are hidden for your role. A cashier or reports role can see the balance."
            .to_owned();
    };
    if due > 0 {
        return format!(
            "Balance due {} — settle it before check-out.",
            money(due, &account.currency)
        );
    }
    let mut held = Vec::new();
    if advance > 0 {
        held.push(format!("advance {}", money(advance, &account.currency)));
    }
    if deposit > 0 {
        held.push(format!("deposit {}", money(deposit, &account.currency)));
    }
    if held.is_empty() {
        "No amount is due on this guest account.".to_owned()
    } else {
        format!(
            "No amount is due, but {} remains to refund or allocate.",
            held.join(" and ")
        )
    }
}

pub fn transferable_entries(entries: &[Entry]) -> Vec<Entry> {
    let referenced: Vec<&str> = entries
        .iter()
        .map(|entry| entry.original_id.as_str())
        .filter(|original| !original.is_empty())
        .collect();
    entries
        .iter()
        .filter(|entry| entry.kind == "charge" || entry.kind == "transfer")
        .filter(|entry| entry.total_minor > 0)
        .filter(|entry| entry.method != "opening")
        .filter(|entry| !referenced.contains(&entry.id.as_str()))
        .cloned()
        .collect()
}

pub fn correction_state_label(state: &str) -> &str {
    match state {
        "pending" => "Awaiting independent review",
        "approved" => "Approved",
        "rejected" => "Returned",
        other => other,
    }
}

pub fn pending_corrections(page: &ChargeCorrectionPage) -> Vec<ChargeCorrection> {
    page.items
        .iter()
        .filter(|correction| correction.status == "pending")
        .cloned()
        .collect()
}

pub fn correctable_entries(entries: &[Entry], corrections: &[ChargeCorrection]) -> Vec<Entry> {
    let reversed: Vec<&str> = entries
        .iter()
        .map(|entry| entry.original_id.as_str())
        .filter(|original| !original.is_empty())
        .collect();
    entries
        .iter()
        .filter(|entry| entry.kind == "charge" || entry.kind == "transfer")
        .filter(|entry| entry.total_minor > 0)
        .filter(|entry| entry.method != "opening")
        .filter(|entry| !pos_sourced(entry))
        .filter(|entry| !reversed.contains(&entry.id.as_str()))
        .filter(|entry| {
            !corrections
                .iter()
                .any(|correction| correction.entry_id == entry.id && correction.status == "pending")
        })
        .cloned()
        .collect()
}

pub fn reversible_entries(entries: &[Entry]) -> Vec<Entry> {
    let reversed: Vec<&str> = entries
        .iter()
        .map(|entry| entry.original_id.as_str())
        .filter(|original| !original.is_empty())
        .collect();
    entries
        .iter()
        .filter(|entry| entry.kind == "charge" || entry.kind == "transfer")
        .filter(|entry| entry.total_minor > 0)
        .filter(|entry| entry.method != "opening")
        .filter(|entry| !reversed.contains(&entry.id.as_str()))
        .cloned()
        .collect()
}

pub fn reversal_components(entry: &Entry) -> (i64, i64, i64, i64) {
    (
        -entry.net_minor,
        -entry.service_minor,
        -entry.tax_minor,
        -entry.total_minor,
    )
}

pub fn correction_row(correction: &ChargeCorrection) -> Row {
    Row {
        id: correction.id.clone(),
        title: if correction.entry_description.trim().is_empty() {
            correction.entry_id.clone()
        } else {
            correction.entry_description.clone()
        },
        sub: join_bits(&[
            correction_state_label(&correction.status),
            &correction.reason,
            &correction.requested_by,
        ]),
        amount: money(correction.entry_total_minor, &correction.currency),
    }
}

pub fn import_state_label(state: &str) -> &str {
    match state {
        "preview" => "Preview",
        "approved" => "Approved",
        "applied" => "Applied",
        _ => "Unknown",
    }
}

pub fn import_counts_line(report: &ImportReport) -> String {
    format!(
        "Room types: {} · Rooms: {} · Rates: {} · Guests: {} · Reservations: {}",
        report.counts.room_types,
        report.counts.rooms,
        report.counts.rates,
        report.counts.guests,
        report.counts.reservations
    )
}

pub fn import_totals_line(report: &ImportReport) -> String {
    format!(
        "Opening due {0} · advance {1} · deposit {2} · prepaid tax {3}",
        money(report.totals.due, "THB"),
        money(report.totals.advance, "THB"),
        money(report.totals.deposit, "THB"),
        money(report.totals.advance_tax, "THB")
    )
}

fn import_short_id(id: &str) -> String {
    let chars: Vec<char> = id.chars().collect();
    let start = chars.len().saturating_sub(8);
    chars[start..].iter().collect()
}

pub fn batch_row(batch: &ImportBatch) -> Row {
    Row {
        id: batch.id.clone(),
        title: format!(
            "{} · {}",
            import_short_id(&batch.id),
            import_state_label(&batch.state)
        ),
        sub: import_counts_line(&batch.report),
        amount: money(batch.report.totals.due, "THB"),
    }
}

pub fn can_approve_batch(batch: &ImportBatch, permissions: &[String], user_id: &str) -> bool {
    can_import_approve(permissions)
        && batch.state == "preview"
        && batch.report.can_approve
        && !user_id.is_empty()
        && batch.created_by != user_id
}

pub fn can_apply_batch(batch: &ImportBatch, permissions: &[String]) -> bool {
    can_import_prepare(permissions) && batch.state == "approved"
}

pub fn import_template(property_id: &str, expected_version: i64, business_date: &str) -> String {
    let value = serde_json::json!({
        "propertyId": property_id,
        "expectedVersion": expected_version,
        "cutoverDate": business_date,
        "currency": "THB",
        "source": "legacy-cutover",
        "roomTypes": [],
        "rooms": [],
        "rates": [],
        "guests": [],
        "reservations": [],
    });
    serde_json::to_string_pretty(&value).unwrap_or_default()
}

pub fn next_import_intent(
    prev: Option<ImportIntent>,
    action: ImportAction,
    uncertain: bool,
) -> Option<ImportIntent> {
    if let Some(prev) = prev {
        if prev.action.operation() == action.operation() {
            if prev.action == action {
                return Some(prev);
            }
            if uncertain {
                return None;
            }
        }
    }
    let key = mint()?;
    Some(ImportIntent { action, key })
}

pub fn import_terms_changed(
    prev: Option<&ImportIntent>,
    action: &ImportAction,
    uncertain: bool,
) -> bool {
    uncertain && prev.is_some_and(|prev| prev.action != *action)
}

fn held_import_line(action: &ImportAction) -> String {
    match action {
        ImportAction::Preview { .. } => "the original import preview".to_owned(),
        ImportAction::Approve { id, .. } => format!("the original approval of import batch {id}"),
        ImportAction::Apply { id, .. } => format!("the original application of import batch {id}"),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TodayCounts {
    pub guests_in_house: usize,
    pub arriving_today: usize,
    pub departing_today: usize,
    pub arrivals_queue: usize,
    pub departures_queue: usize,
    pub open_tasks: usize,
    pub balances_due: Option<usize>,
}

pub fn today_counts(view: &TodayView) -> TodayCounts {
    let today = view.business_date.as_str();
    let financial = can_financial(&view.permissions);
    TodayCounts {
        guests_in_house: view
            .stays
            .iter()
            .filter(|stay| stay.state == "in_house")
            .count(),
        arriving_today: view
            .stays
            .iter()
            .filter(|stay| stay.state == "reserved" && stay.arrival == today)
            .count(),
        departing_today: view
            .stays
            .iter()
            .filter(|stay| stay.state == "in_house" && stay.departure == today)
            .count(),
        arrivals_queue: view
            .stays
            .iter()
            .filter(|stay| stay.state == "reserved" && stay.arrival.as_str() <= today)
            .count(),
        departures_queue: view
            .stays
            .iter()
            .filter(|stay| stay.state == "in_house" && stay.departure.as_str() <= today)
            .count(),
        open_tasks: view
            .tasks
            .iter()
            .filter(|task| !matches!(task.state.as_str(), "done" | "superseded"))
            .count(),
        balances_due: if financial {
            Some(
                view.accounts
                    .iter()
                    .filter(|account| {
                        account.state != "closed" && account.due_minor.unwrap_or(0) > 0
                    })
                    .count(),
            )
        } else {
            None
        },
    }
}

pub fn today_stays(view: &TodayView) -> Vec<Stay> {
    let today = view.business_date.as_str();
    view.stays
        .iter()
        .filter(|stay| {
            (stay.state == "reserved" && stay.arrival == today)
                || (stay.state == "in_house" && stay.departure == today)
        })
        .cloned()
        .collect()
}

pub fn next_section_intent(
    prev: Option<SectionIntent>,
    target_id: &str,
    action: SectionAction,
    uncertain: bool,
) -> Option<SectionIntent> {
    if let Some(prev) = prev {
        if prev.target_id == target_id && prev.action.operation() == action.operation() {
            if prev.action == action {
                return Some(prev);
            }
            if uncertain {
                return None;
            }
        }
    }
    let key = mint()?;
    Some(SectionIntent {
        target_id: target_id.to_owned(),
        action,
        key,
    })
}

pub fn section_terms_changed(
    prev: Option<&SectionIntent>,
    target_id: &str,
    action: &SectionAction,
    uncertain: bool,
) -> bool {
    uncertain
        && prev.is_some_and(|prev| prev.target_id != target_id || prev.action != *action)
}

fn held_section_line(action: &SectionAction) -> String {
    match action {
        SectionAction::TaskCreate { room_id, kind, date } => {
            format!("the original task creation for room {room_id} ({kind}) on {date}")
        }
        SectionAction::TaskAssign { task_id, assignee_id, priority } => {
            format!("the original assignment of task {task_id} to {assignee_id} with priority {priority}")
        }
        SectionAction::TaskStart { task_id, .. } => format!("the original task start for {task_id}"),
        SectionAction::TaskComplete { task_id, notes, .. } => {
            if notes.trim().is_empty() {
                format!("the original task completion for {task_id}")
            } else {
                format!("the original task completion for {task_id} with notes '{}'", notes.trim())
            }
        }
        SectionAction::TaskInspect { task_id } => {
            format!("the original inspection of task {task_id}")
        }
        SectionAction::MaintenanceOpen { room_id, from, to, .. } => {
            format!("the original maintenance opening for room {room_id} from {from} to {to}")
        }
        SectionAction::MaintenanceClose { block_id } => {
            format!("the original maintenance close for {block_id}")
        }
        SectionAction::NightStart => "the original day close start".to_owned(),
        SectionAction::NightResume { night_id } => {
            format!("the original day-close resume for {night_id}")
        }
        SectionAction::ReservationCreate { guest_id, guest, source, rooms, .. } => {
            let who = guest_id.clone().unwrap_or_else(|| {
                guest.as_ref().map(|item| item.name.trim().to_owned()).unwrap_or_default()
            });
            format!(
                "the original reservation creation for {who} via {source} with {} room line(s)",
                rooms.len()
            )
        }
        SectionAction::ReservationCancel { reservation_id, reason } => {
            format!("the original reservation cancellation for {reservation_id} with reason '{}'", reason.trim())
        }
        SectionAction::ReservationNoShow { reservation_id, reason } => {
            format!("the original reservation no-show for {reservation_id} with reason '{}'", reason.trim())
        }
        SectionAction::BlockCreate {
            name,
            type_id,
            from,
            quantity,
            ..
        } => {
            format!(
                "the original group block '{}' for room type {type_id} from {from} for {quantity} room(s)",
                name.trim()
            )
        }
        SectionAction::BlockRelease { block_id } => {
            format!("the original release of group block {block_id}")
        }
        SectionAction::RoomSave { id, number, .. } => match id {
            Some(id) => format!("the original save of room {id} ({})", number.trim()),
            None => format!("the original creation of room '{}'", number.trim()),
        },
        SectionAction::RoomDnd { room_id, dnd } => {
            if *dnd {
                format!("the original do-not-disturb start for room {room_id}")
            } else {
                format!("the original do-not-disturb clear for room {room_id}")
            }
        }
        SectionAction::RoomObserve { room_id, occupied } => {
            if *occupied {
                format!("the original occupied report for room {room_id}")
            } else {
                format!("the original vacant report for room {room_id}")
            }
        }
        SectionAction::RoomTypeSave { id, name, capacity, .. } => match id {
            Some(id) => format!(
                "the original save of room type {id} ('{}') with capacity {capacity}",
                name.trim()
            ),
            None => format!(
                "the original creation of room type '{}' with capacity {capacity}",
                name.trim()
            ),
        },
        SectionAction::RateSave { id, name, from, to, price_minor, .. } => match id {
            Some(id) => format!(
                "the original save of rate {id} ('{}') for {from} to {to} at {price_minor}",
                name.trim()
            ),
            None => format!(
                "the original creation of rate '{}' for {from} to {to} at {price_minor}",
                name.trim()
            ),
        },
        SectionAction::RateCalendar { id, from, to, price_minor, .. } => {
            format!("the original rate calendar change for rate {id} from {from} to {to} at {price_minor}")
        }
        SectionAction::ChargeAdd { account_id, price_minor, description } => {
            format!("the original charge of {price_minor} to guest account {account_id} described as '{}'", description.trim())
        }
        SectionAction::PaymentReceive { account_id, amount_minor, .. } => {
            format!("the original payment of {amount_minor} to guest account {account_id}")
        }
        SectionAction::PaymentDeposit { account_id, amount_minor, .. } => {
            format!("the original deposit of {amount_minor} to guest account {account_id}")
        }
        SectionAction::PaymentApplyDeposit { account_id, amount_minor, .. } => {
            format!("the original deposit application of {amount_minor} on guest account {account_id}")
        }
        SectionAction::PaymentTransferRequest { account_id, amount_minor, reference, kind, .. } => {
            format!("the original {kind} transfer of {amount_minor} to guest account {account_id} with reference '{}'", reference.trim())
        }
        SectionAction::PaymentTransferCancel { transfer_id, .. } => {
            format!("the original cancellation of bank transfer {transfer_id}")
        }
        SectionAction::PaymentTransferVerify { transfer_id, bank_transaction_id, .. } => {
            format!("the original verification of bank transfer {transfer_id} against bank transaction {bank_transaction_id}")
        }
        SectionAction::OtaSettle { account_id, gross_minor, reference, .. } => {
            format!("the original OTA settlement of {gross_minor} on guest account {account_id} with reference '{}'", reference.trim())
        }
        SectionAction::RefundRequest { account_id, amount_minor, pocket, .. } => {
            format!("the original {pocket} refund request of {amount_minor} on guest account {account_id}")
        }
        SectionAction::RefundApprove { refund_id } => {
            format!("the original approval of refund {refund_id}")
        }
        SectionAction::RefundReject { refund_id } => {
            format!("the original rejection of refund {refund_id}")
        }
        SectionAction::RefundPay { refund_id, method, .. } => {
            format!("the original {method} payment of refund {refund_id}")
        }
        SectionAction::GuestAccountCreate { guest_id, reservation_id, name, .. } => {
            if reservation_id.trim().is_empty() {
                format!("the original creation of guest account '{}' for guest {guest_id}", name.trim())
            } else {
                format!("the original creation of guest account '{}' for guest {guest_id} on booking {}", name.trim(), reservation_id.trim())
            }
        }
        SectionAction::GuestAccountUpdate { account_id, name } => {
            format!("the original rename of guest account {account_id} to '{}'", name.trim())
        }
        SectionAction::GuestAccountTransfer { account_id, entry_id, to_account_id, .. } => {
            format!("the original transfer of entry {entry_id} from guest account {account_id} to {to_account_id}")
        }
        SectionAction::GuestAccountClose { account_id } => {
            format!("the original bill issue and close of guest account {account_id}")
        }
        SectionAction::GuestAccountMerge { account_id, to_account_id } => {
            format!("the original merge of guest account {account_id} into {to_account_id}")
        }
        SectionAction::ShiftOpen { name, opening_minor } => {
            format!("the original opening of shift '{name}' with float {opening_minor}")
        }
        SectionAction::CashMove { shift_id, amount_minor, .. } => {
            format!("the original cash movement of {amount_minor} on shift {shift_id}")
        }
        SectionAction::ShiftClose { shift_id, counted_minor, .. } => {
            format!("the original closing of shift {shift_id} with counted cash {counted_minor}")
        }
        SectionAction::ShiftReview { shift_id } => {
            format!("the original review of shift {shift_id}")
        }
        SectionAction::CreditRequest { party_id, limit_minor, terms } => {
            format!("the original credit request for customer {party_id} with limit {limit_minor} over {terms} day(s)")
        }
        SectionAction::CreditApprove { credit_id } => {
            format!("the original approval of credit {credit_id}")
        }
        SectionAction::CreditReject { credit_id } => {
            format!("the original rejection of credit {credit_id}")
        }
        SectionAction::GuestAccountCredit { account_id, credit_id } => {
            format!("the original transfer of guest account {account_id} receivable to approved credit {credit_id}")
        }
        SectionAction::GuestAccountAdjustment {
            account_id,
            original_entry_id,
            description,
            total_minor,
            ..
        } => match original_entry_id {
            Some(original) => {
                format!("the original reversal of entry {original} on guest account {account_id} described as '{}'", description.trim())
            }
            None => {
                format!("the original adjustment of {total_minor} to guest account {account_id} described as '{}'", description.trim())
            }
        },
        SectionAction::ChargeCorrectionRequest { entry_id, reason } => {
            format!("the original charge correction request for entry {entry_id} with reason '{}'", reason.trim())
        }
        SectionAction::ChargeCorrectionReview {
            correction_id,
            approve,
            reason,
            ..
        } => {
            let word = if *approve { "approval" } else { "rejection" };
            format!("the original {word} of charge correction {correction_id} with reason '{}'", reason.trim())
        }
        SectionAction::GuestSave { id, name, .. } => match id {
            Some(id) => format!(
                "the original save of guest {id} ({})",
                name.trim()
            ),
            None => format!("the original creation of guest '{}'", name.trim()),
        },
        SectionAction::ServiceRequest {
            guest_id,
            request_id,
            ..
        } => match request_id {
            Some(request_id) => {
                format!("the original service request update {request_id} for guest {guest_id}")
            }
            None => format!("the original new service request for guest {guest_id}"),
        },
        SectionAction::ItemSave { id, name, kind, .. } => match id {
            Some(id) => format!("the original save of item {id} ({})", name.trim()),
            None => format!(
                "the original creation of {} item '{}'",
                item_kind_label(kind),
                name.trim()
            ),
        },
        SectionAction::MinibarCharge {
            item_id,
            quantity,
            guest_account_id,
            ..
        } => format!(
            "the original minibar charge of {quantity} of item {item_id} to guest account {guest_account_id}"
        ),
        SectionAction::SupplyConsume {
            item_id, quantity, ..
        } => format!("the original supply use of {quantity} of item {item_id}"),
        SectionAction::LinenReceive {
            item_id, quantity, ..
        } => format!("the original linen receipt of {quantity} of item {item_id}"),
        SectionAction::LinenIssue { item_id, quantity, .. } => {
            format!("the original linen issue of {quantity} of item {item_id}")
        }
        SectionAction::LinenReturn {
            item_id, quantity, ..
        } => format!("the original linen return of {quantity} of item {item_id}"),
        SectionAction::LinenWash { item_id, quantity, .. } => {
            format!("the original linen laundry move of {quantity} of item {item_id}")
        }
        SectionAction::LinenClean {
            item_id, quantity, ..
        } => format!("the original linen clean of {quantity} of item {item_id}"),
        SectionAction::LinenLoss {
            item_id, quantity, ..
        } => format!("the original linen loss of {quantity} of item {item_id}"),
        SectionAction::LostSave {
            id, description, ..
        } => match id {
            Some(id) => format!("the original update of lost property {id} ({})", description.trim()),
            None => format!("the original new lost property '{}'", description.trim()),
        },
        SectionAction::LostRelease { id, state, .. } => {
            format!("the original release of lost property {id} as {state}")
        }
        SectionAction::PropertyCreate { name, .. } => {
            format!("the original creation of hotel '{}'", name.trim())
        }
        SectionAction::PropertySave { name, .. } => {
            format!("the original save of hotel '{}'", name.trim())
        }
        SectionAction::PropertyEnable => "the original opening of this hotel".to_owned(),
        SectionAction::AccountingSave { chart_id, .. } => {
            format!("the original accounting save for chart {chart_id}")
        }
        SectionAction::AccountingApprove => {
            "the original accounting approval for this hotel".to_owned()
        }
        SectionAction::AccountingBootstrap { chart_id, .. } => {
            format!("the original accounting preparation for chart {chart_id}")
        }
        SectionAction::BookingFeesPrepare { account } => {
            format!("the original booking-fee preparation with account {account}")
        }
        SectionAction::BookingFeesApprove => "the original booking-fee approval".to_owned(),
        SectionAction::OnlineAccountingPrepare { .. } => {
            "the original online accounting preparation".to_owned()
        }
        SectionAction::OnlineAccountingApprove => {
            "the original online accounting approval".to_owned()
        }
        SectionAction::BookingSave {
            published,
            rate_ids,
            room_content,
            ..
        } => {
            if *published {
                format!(
                    "the original publishing of the booking website with {} public rate(s) and {} room description(s)",
                    rate_ids.len(),
                    room_content.len()
                )
            } else {
                format!(
                    "the original save of booking website settings with {} public rate(s) and {} room description(s)",
                    rate_ids.len(),
                    room_content.len()
                )
            }
        }
        SectionAction::BookingRetryEmail { email_id } => {
            format!("the original retry of booking email {email_id}")
        }
    }
}

fn tile<T>(value: View<T>, of: impl Fn(&T) -> (usize, bool)) -> (String, String) {
    match value {
        View::Wait => ("…".to_owned(), "Loading".to_owned()),
        View::Fail(_) => ("!".to_owned(), "Not available".to_owned()),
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

pub fn home_error<T>(value: Option<&Result<T, PmsError>>) -> Option<PmsError> {
    match view(value) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    }
}

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "pms-head",
            p { class: "pms-eyebrow", "PMS · {slug}" }
            h1 { class: "pms-title", "{title}" }
        }
    }
}

fn fail_block(error: &PmsError, retry: Callback<()>) -> Element {
    if *error == PmsError::Forbidden {
        rsx! {
            div { class: "pms-signin", role: "alert",
                p { class: "pms-signin-title", "Access denied" }
                p { class: "pms-muted", "{error_line(error)}" }
            }
        }
    } else if *error == PmsError::Unauthorized {
        rsx! {
            div { class: "pms-signin", role: "alert",
                p { class: "pms-signin-title", "Sign-in required" }
                p { class: "pms-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "pms-btn pms-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "pms-load-error",
                p { class: "pms-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "pms-btn pms-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

fn room_detail(room: &Room) -> Element {
    let status = if room.active { "Active" } else { "Inactive" };
    let dnd = if room.dnd { "On" } else { "Off" };
    rsx! {
        dl { class: "pms-fields",
            div { class: "pms-field", dt { "Number" } dd { "{room.number}" } }
            div { class: "pms-field", dt { "Building" } dd { "{room.building}" } }
            div { class: "pms-field", dt { "Floor" } dd { "{room.floor}" } }
            div { class: "pms-field", dt { "Room type" } dd { "{room.type_id}" } }
            div { class: "pms-field", dt { "Cleanliness" } dd { "{room.cleanliness}" } }
            div { class: "pms-field", dt { "Status" } dd { "{status}" } }
            div { class: "pms-field", dt { "Do not disturb" } dd { "{dnd}" } }
        }
    }
}

fn stay_detail(stay: &Stay) -> Element {
    let nights = nights_between(&stay.arrival, &stay.departure).filter(|nights| *nights >= 0);
    rsx! {
        dl { class: "pms-fields",
            div { class: "pms-field", dt { "State" } dd { "{stay.state}" } }
            div { class: "pms-field", dt { "Guest" } dd { "{stay.guest_id}" } }
            div { class: "pms-field", dt { "Room" } dd { "{stay.room_id}" } }
            div { class: "pms-field", dt { "Arrival" } dd { "{stay.arrival}" } }
            div { class: "pms-field", dt { "Departure" } dd { "{stay.departure}" } }
            if let Some(nights) = nights {
                div { class: "pms-field", dt { "Nights" } dd { "{nights}" } }
            }
            div { class: "pms-field", dt { "Adults" } dd { "{stay.adults}" } }
            div { class: "pms-field", dt { "Total" } dd { "{money(stay.total_minor, &stay.currency)}" } }
        }
    }
}

fn task_detail(task: &Task, rooms: &[Room], staff: &[StaffOption]) -> Element {
    let checklist = task.checklist.join(", ");
    let checked = task.checked.join(", ");
    rsx! {
        dl { class: "pms-fields",
            div { class: "pms-field", dt { "Room" } dd { "{room_label(rooms, &task.room_id)}" } }
            div { class: "pms-field", dt { "Task" } dd { "{task_kind_label(&task.kind)}" } }
            div { class: "pms-field", dt { "Date" } dd { "{task.date}" } }
            div { class: "pms-field", dt { "State" } dd { "{task_state_label(&task.state)}" } }
            div { class: "pms-field", dt { "Priority" } dd { "{task.priority}" } }
            div { class: "pms-field", dt { "Assigned to" } dd { "{staff_label(staff, &task.assignee_id)}" } }
            if !task.checklist.is_empty() {
                div { class: "pms-field", dt { "Checklist" } dd { "{checklist}" } }
            }
            if !task.checked.is_empty() {
                div { class: "pms-field", dt { "Checked" } dd { "{checked}" } }
            }
            if !task.notes.trim().is_empty() {
                div { class: "pms-field", dt { "Notes" } dd { "{task.notes}" } }
            }
            if !task.completed_by.is_empty() {
                div { class: "pms-field", dt { "Completed by" } dd { "{task.completed_by}" } }
            }
        }
    }
}

fn shift_detail(shift: &Shift, staff: &[StaffOption], currency: &str) -> Element {
    rsx! {
        dl { class: "pms-fields",
            div { class: "pms-field", dt { "Shift" } dd { if shift.name.trim().is_empty() { "{shift.id}" } else { "{shift.name}" } } }
            div { class: "pms-field", dt { "Date" } dd { "{shift.date}" } }
            div { class: "pms-field", dt { "Holder" } dd { "{staff_label(staff, &shift.user_id)}" } }
            div { class: "pms-field", dt { "State" } dd { "{shift_state_label(&shift.state)}" } }
            div { class: "pms-field", dt { "Opening float" } dd { "{money(shift.opening_minor, currency)}" } }
            div { class: "pms-field", dt { "System cash" } dd { "{money(shift.cash_minor, currency)}" } }
            if shift.state != "open" {
                div { class: "pms-field", dt { "Counted cash" } dd { "{money(shift.counted_minor, currency)}" } }
                div { class: "pms-field", dt { "Variance" } dd { "{money(shift.variance_minor, currency)}" } }
            }
            if !shift.handover.trim().is_empty() {
                div { class: "pms-field", dt { "Handover" } dd { "{shift.handover}" } }
            }
            if !shift.reviewed_by.trim().is_empty() {
                div { class: "pms-field", dt { "Reviewed by" } dd { "{staff_label(staff, &shift.reviewed_by)}" } }
            }
        }
    }
}

fn night_detail(night: &Night) -> Element {
    rsx! {
        dl { class: "pms-fields",
            div { class: "pms-field", dt { "Business date" } dd { "{night.date}" } }
            div { class: "pms-field", dt { "State" } dd { "{night_state_label(&night.state)}" } }
            if !night.message.trim().is_empty() {
                div { class: "pms-field", dt { "Message" } dd { "{night.message}" } }
            }
        }
    }
}

fn reservation_fields(reservation: &Reservation) -> Element {
    rsx! {
        dl { class: "pms-fields",
            div { class: "pms-field", dt { "Number" } dd { "{reservation.number}" } }
            div { class: "pms-field", dt { "Guest" } dd { "{reservation.guest_name}" } }
            div { class: "pms-field", dt { "State" } dd { "{reservation_state_label(&reservation.state)}" } }
            if !reservation.source.trim().is_empty() {
                div { class: "pms-field", dt { "Source" } dd { "{reservation.source}" } }
            }
            if !reservation.external_ref.trim().is_empty() {
                div { class: "pms-field", dt { "External reference" } dd { "{reservation.external_ref}" } }
            }
            if !reservation.group_name.trim().is_empty() {
                div { class: "pms-field", dt { "Group" } dd { "{reservation.group_name}" } }
            }
            if !reservation.campaign_code.trim().is_empty() {
                div { class: "pms-field", dt { "Campaign" } dd { "{reservation.campaign_code}" } }
            }
            if !reservation.notes.trim().is_empty() {
                div { class: "pms-field", dt { "Notes" } dd { "{reservation.notes}" } }
            }
        }
    }
}

fn linked_stay_lines(stays: &[Stay], rooms: &[Room]) -> Element {
    rsx! {
        if stays.is_empty() {
            p { class: "pms-muted", "No linked stay is visible in this view." }
        }
        for stay in stays {
            p { key: "{stay.id}", class: "pms-muted",
                "{stay.arrival} → {stay.departure} · {room_label(rooms, &stay.room_id)} · {stay.state}"
            }
        }
    }
}

fn account_fields(account: &GuestAccount) -> Element {
    rsx! {
        dl { class: "pms-fields",
            div { class: "pms-field", dt { "Bill name" } dd { "{account.name}" } }
            div { class: "pms-field", dt { "State" } dd { "{account_state_label(&account.state)}" } }
            if let Some(due) = account.due_minor {
                div { class: "pms-field", dt { "Balance due" } dd { "{money(due, &account.currency)}" } }
            }
            if let Some(advance) = account.advance_minor {
                div { class: "pms-field", dt { "Advance held" } dd { "{money(advance, &account.currency)}" } }
            }
            if let Some(deposit) = account.deposit_minor {
                div { class: "pms-field", dt { "Deposit held" } dd { "{money(deposit, &account.currency)}" } }
            }
        }
    }
}

fn guest_fields(guest: &Guest) -> Element {
    rsx! {
        dl { class: "pms-fields",
            div { class: "pms-field", dt { "Guest name" } dd { "{guest.name}" } }
            if !guest.email.trim().is_empty() {
                div { class: "pms-field", dt { "Email" } dd { "{guest.email}" } }
            }
            if !guest.phone.trim().is_empty() {
                div { class: "pms-field", dt { "Phone" } dd { "{guest.phone}" } }
            }
            if !guest.nationality.trim().is_empty() {
                div { class: "pms-field", dt { "Nationality" } dd { "{guest.nationality}" } }
            }
            if !guest.document_ref.trim().is_empty() {
                div { class: "pms-field", dt { "Document reference" } dd { "{guest.document_ref}" } }
            }
            if !guest.preferred_language.trim().is_empty() {
                div { class: "pms-field", dt { "Preferred language" } dd { "{guest.preferred_language}" } }
            }
            if !guest.room_preference.trim().is_empty() {
                div { class: "pms-field", dt { "Room preference" } dd { "{guest.room_preference}" } }
            }
            if !guest.notes.trim().is_empty() {
                div { class: "pms-field", dt { "Notes" } dd { "{guest.notes}" } }
            }
        }
    }
}

#[derive(Clone, Copy)]
struct SectionSubmit {
    intent: Signal<Option<SectionIntent>>,
    validation: Signal<Option<String>>,
    submit: Resource<Result<Option<serde_json::Value>, PmsError>>,
    queue: Callback<(String, SectionAction)>,
    retry: Callback<()>,
}

fn use_section_submit(port: Arc<dyn PmsPort>) -> SectionSubmit {
    let mut intent = use_signal(|| None::<SectionIntent>);
    let mut validation = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        async move {
            match intent.read().clone() {
                Some(want) => p.section_action(&want).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let queue = Callback::new(move |(target, action): (String, SectionAction)| {
        let prev = intent.read().clone();
        let got_now = submit.read();
        if submit_in_flight(prev.is_some(), (*got_now).as_ref()) {
            let same = prev
                .as_ref()
                .is_some_and(|item| item.target_id == target && item.action == action);
            if !same {
                let held_text = prev
                    .as_ref()
                    .map(|item| held_section_line(&item.action))
                    .unwrap_or_default();
                validation.set(Some(format!(
                    "Those changes were not sent. The earlier result is still unknown, so retry can only resend {held_text}. Reload the record to check whether it landed before changing them."
                )));
            }
            return;
        }
        let uncertain_now = prev.is_some()
            && matches!((*got_now).as_ref(), Some(Err(PmsError::Unavailable(_))));
        if section_terms_changed(prev.as_ref(), &target, &action, uncertain_now) {
            let held_text = prev
                .as_ref()
                .map(|item| held_section_line(&item.action))
                .unwrap_or_default();
            validation.set(Some(format!(
                "Those changes were not sent. The earlier result is still unknown, so retry can only resend {held_text}. Reload the record to check whether it landed before changing them."
            )));
            return;
        }
        match next_section_intent(prev, &target, action, uncertain_now) {
            Some(want) => {
                validation.set(None);
                intent.set(Some(want));
                let mut s = submit;
                s.clear();
                s.restart();
            }
            None => validation.set(Some(
                "This action could not start safely on this device. Reload the page, then try again."
                    .to_owned(),
            )),
        }
    });
    let retry = Callback::new(move |_: ()| {
        if submit_in_flight(intent.read().is_some(), (*submit.read()).as_ref()) {
            return;
        }
        let mut s = submit;
        s.clear();
        s.restart();
    });
    SectionSubmit {
        intent,
        validation,
        submit,
        queue,
        retry,
    }
}

struct SubmitState {
    held: Option<SectionIntent>,
    done_ok: bool,
    submit_error: Option<PmsError>,
    submitting: bool,
    uncertain: bool,
    locked: bool,
}

fn submit_in_flight(
    held: bool,
    got: Option<&Result<Option<serde_json::Value>, PmsError>>,
) -> bool {
    held && (got.is_none() || matches!(got, Some(Ok(None))))
}

fn submit_state(sub: &SectionSubmit) -> SubmitState {
    let held = sub.intent.read().clone();
    let got = sub.submit.read();
    let (done_ok, submit_error) = match ((*got).as_ref(), &held) {
        (Some(Ok(Some(_))), Some(_)) => (true, None),
        (Some(Err(error)), Some(_)) => (false, Some(error.clone())),
        _ => (false, None),
    };
    let submitting = submit_in_flight(held.is_some(), (*got).as_ref());
    let uncertain = matches!(&submit_error, Some(PmsError::Unavailable(_)));
    SubmitState {
        locked: submitting || uncertain,
        held,
        done_ok,
        submit_error,
        submitting,
        uncertain,
    }
}

fn submit_feedback(sub: &SectionSubmit, state: &SubmitState) -> Element {
    let validation_now = sub.validation.read().clone();
    let uncertain_line = if state.uncertain {
        state.held.as_ref().map(|want| {
            format!(
                "Result unknown: retry resends only {} under the same key, so the server will not apply it twice. Terms are locked until this resolves — reload the record to check whether it landed before changing them.",
                held_section_line(&want.action)
            )
        })
    } else {
        None
    };
    rsx! {
        if let Some(message) = &validation_now {
            p { class: "pms-error", role: "alert", "{message}" }
        }
        if let Some(error) = &state.submit_error {
            {fail_block(error, sub.retry)}
        }
        if let Some(line) = &uncertain_line {
            p { class: "pms-error", role: "alert", "{line}" }
        }
        if state.uncertain && uncertain_line.is_none() {
            p { class: "pms-muted", "The connection broke before an answer arrived. Try again sends this same request once — it will not apply twice." }
        }
        if state.submitting {
            p { class: "pms-muted", "Working…" }
        }
        if state.done_ok {
            p { class: "pms-ok", "Done — the record has been refreshed." }
        }
    }
}

fn use_submit_refresh(sub: SectionSubmit, done: Callback<()>) {
    let mut refreshed = use_signal(|| None::<String>);
    use_effect(move || {
        let got = sub.submit.read();
        let key = match ((*got).as_ref(), sub.intent.read().clone()) {
            (Some(Ok(Some(_))), Some(want)) => Some(want.key),
            _ => None,
        };
        if let Some(key) = key {
            if refreshed.read().as_deref() != Some(key.as_str()) {
                refreshed.set(Some(key));
                done.call(());
            }
        }
    });
}

#[allow(non_snake_case)]
pub fn PmsHome(port: Arc<dyn PmsPort>, holding_slug: String) -> Element {
    let scope = night_scope_key(&holding_slug, &port);
    rsx! {
        PmsHomeBodyView { key: "{scope}", port: Port(port), holding_slug: holding_slug }
    }
}

#[component]
fn PmsHomeBodyView(port: Port, holding_slug: String) -> Element {
    PmsHomeBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn PmsHomeBody(port: Arc<dyn PmsPort>, holding_slug: String) -> Element {
    let stamp_now = night_scope_key(&holding_slug, &port);
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let first = port.clone();
    let rooms = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = live_stamp.read().clone();
            (Some(stamp), p.list_rooms(None).await)
        }
    });
    let second = port.clone();
    let stays = use_resource(move || {
        let p = second.clone();
        async move {
            let stamp = live_stamp.read().clone();
            (Some(stamp), p.list_stays(None).await)
        }
    });
    let got_rooms = rooms.read();
    let room_error = home_error(stamped(&stamp_now, (*got_rooms).as_ref()));
    let (room_value, room_caption) =
        tile(view(stamped(&stamp_now, (*got_rooms).as_ref())), |page: &RoomPage| {
            (page.items.len(), page.next_cursor.is_some())
        });
    let got_stays = stays.read();
    let stay_error = home_error(stamped(&stamp_now, (*got_stays).as_ref()));
    let (stay_value, stay_caption) =
        tile(view(stamped(&stamp_now, (*got_stays).as_ref())), |page: &StayPage| {
            (page.items.len(), page.next_cursor.is_some())
        });
    let retry_rooms = Callback::new(move |_: ()| {
        let mut r = rooms;
        r.restart();
    });
    let retry_stays = Callback::new(move |_: ()| {
        let mut r = stays;
        r.restart();
    });
    let retry_both = Callback::new(move |_: ()| {
        let mut r = rooms;
        r.restart();
        let mut s = stays;
        s.restart();
    });
    let same_error = room_error.is_some() && room_error == stay_error;
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("PMS home", &holding_slug)}
            section { class: "pms-tiles", aria_label: "PMS summary",
                div { class: "pms-tile",
                    span { class: "pms-tile-label", "Rooms" }
                    span { class: "pms-tile-value", "{room_value}" }
                    span { class: "pms-tile-caption", "{room_caption}" }
                }
                div { class: "pms-tile",
                    span { class: "pms-tile-label", "Front desk stays" }
                    span { class: "pms-tile-value", "{stay_value}" }
                    span { class: "pms-tile-caption", "{stay_caption}" }
                }
            }
            if same_error {
                if let Some(error) = &room_error {
                    {fail_block(error, retry_both)}
                }
            }
            if !same_error {
                if let Some(error) = &room_error {
                    {fail_block(error, retry_rooms)}
                }
                if let Some(error) = &stay_error {
                    {fail_block(error, retry_stays)}
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrontCompanyChoice {
    pub id: String,
    pub label: String,
    pub holding: String,
    pub slug: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FrontAccess {
    Redirect(String),
    Picker(Vec<FrontCompanyChoice>),
    Denied,
}

pub const FRONT_NO_LOCATION_TEXT: &str =
    "No available locations for this account. Contact your company administrator.";

pub const FRONT_CUSTOMIZE_DENIED_TEXT: &str =
    "Customizing shortcuts is not available in this front. Saved shortcut preferences are not supported here.";

pub const FRONT_ERP_DENIED_TEXT: &str =
    "Back to ERP is not available from this front.";

fn encode_segment(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        let plain = byte.is_ascii_alphanumeric()
            || matches!(byte, b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')');
        if plain {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub fn front_visible_path(holding: &str, slug: &str) -> String {
    format!("/{}/{}", encode_segment(holding), encode_segment(slug))
}

pub fn front_company_href(choice: &FrontCompanyChoice) -> String {
    front_visible_path(&choice.holding, &choice.slug)
}

pub fn front_remembered_allowed(
    remembered: &str,
    choices: &[FrontCompanyChoice],
    locations: &[&str],
) -> bool {
    let parts: Vec<&str> = remembered.split('/').filter(|part| !part.is_empty()).collect();
    parts.len() >= 3
        && choices
            .iter()
            .any(|choice| remembered.starts_with(&format!("{}/", front_company_href(choice))))
        && locations
            .iter()
            .any(|location| remembered.contains(&format!("/{location}/")))
}

pub fn front_access_decision(
    choices: Vec<FrontCompanyChoice>,
    remembered: Option<String>,
    location_paths: &[&str],
    choose: bool,
) -> FrontAccess {
    if !choose {
        if let Some(target) = &remembered {
            if front_remembered_allowed(target, &choices, location_paths) {
                return FrontAccess::Redirect(target.clone());
            }
        }
    }
    if choices.len() == 1 {
        return FrontAccess::Redirect(front_company_href(&choices[0]));
    }
    if choices.is_empty() {
        FrontAccess::Denied
    } else {
        FrontAccess::Picker(choices)
    }
}

pub fn authorized_front_companies(
    choices: &[FrontCompanyChoice],
    allowed_ids: &[String],
) -> Vec<FrontCompanyChoice> {
    choices
        .iter()
        .filter(|choice| allowed_ids.iter().any(|id| id == &choice.id))
        .cloned()
        .collect()
}

pub fn pick_front_company(choices: &[FrontCompanyChoice], id: &str) -> Pick {
    match choices.iter().find(|choice| choice.id == id) {
        Some(choice) => Pick::Show(choice.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrontQuickItem {
    pub id: String,
    pub title: String,
    pub href: String,
}

pub fn front_company_items(choices: &[FrontCompanyChoice]) -> Vec<FrontQuickItem> {
    choices
        .iter()
        .map(|choice| FrontQuickItem {
            id: choice.id.clone(),
            title: choice.label.clone(),
            href: front_company_href(choice),
        })
        .collect()
}

pub fn front_quick_visible(
    choices: &[FrontCompanyChoice],
    preferred: Option<&[String]>,
) -> Vec<FrontQuickItem> {
    let items = front_company_items(choices);
    match preferred {
        None => items.into_iter().take(6).collect(),
        Some(ids) => ids
            .iter()
            .filter_map(|id| items.iter().find(|item| &item.id == id).cloned())
            .take(6)
            .collect(),
    }
}

#[allow(non_snake_case)]
pub fn FrontAccess(
    choices: Vec<FrontCompanyChoice>,
    remembered: Option<String>,
    location_paths: Vec<String>,
    choose: bool,
    error: Option<PmsError>,
) -> Element {
    let paths: Vec<&str> = location_paths.iter().map(|path| path.as_str()).collect();
    let decision = front_access_decision(choices, remembered, &paths, choose);
    let rows_data: Vec<(String, String, String)> = match &decision {
        FrontAccess::Picker(companies) => companies
            .iter()
            .map(|company| {
                (
                    company.id.clone(),
                    company.label.clone(),
                    front_company_href(company),
                )
            })
            .collect(),
        _ => Vec::new(),
    };
    let quick_data: Vec<(String, String, String)> = match &decision {
        FrontAccess::Picker(companies) => front_quick_visible(companies, None)
            .iter()
            .map(|item| (item.id.clone(), item.title.clone(), item.href.clone()))
            .collect(),
        _ => Vec::new(),
    };
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            a { href: "#front-company-list", "Skip to company list" }
            {head("Choose a company to begin", "Hotel operations")}
            p { class: "pms-muted", "Choose a company and location your account can access. This device will remember your last location." }
            if let Some(error) = &error {
                {fail_block(error, Callback::new(|_: ()| {}))}
            }
            if error.is_none() {
                match &decision {
                    FrontAccess::Redirect(href) => rsx! {
                        p { class: "pms-muted",
                            "Continue to "
                            a { href: "{href}", "{href}" }
                        }
                    },
                    FrontAccess::Picker(_) => rsx! {
                        aside { class: "pms-card", aria_label: "Company shortcuts",
                            section { aria_label: "Quick access",
                                div { class: "pms-rows",
                                    for (id, title, href) in quick_data {
                                        a {
                                            key: "{id}",
                                            class: "pms-row",
                                            href: "{href}",
                                            span { class: "pms-row-title", "{title}" }
                                            span { class: "pms-row-sub", "{href}" }
                                        }
                                    }
                                }
                                p { class: "pms-muted", role: "status", "{FRONT_CUSTOMIZE_DENIED_TEXT}" }
                            }
                        }
                        p { class: "pms-muted", role: "status", "{FRONT_ERP_DENIED_TEXT}" }
                        section { class: "pms-card", id: "front-company-list", aria_label: "Available companies",
                            div { class: "pms-rows",
                                for (id, label, href) in rows_data {
                                    a {
                                        key: "{id}",
                                        class: "pms-row",
                                        href: "{href}",
                                        span { class: "pms-row-title", "{label}" }
                                        span { class: "pms-row-sub", "{href}" }
                                    }
                                }
                            }
                        }
                    },
                    FrontAccess::Denied => rsx! {
                        div { class: "pms-empty", id: "front-company-list",
                            p { class: "pms-muted", role: "status", "{FRONT_NO_LOCATION_TEXT}" }
                            p { class: "pms-muted", role: "status", "{FRONT_ERP_DENIED_TEXT}" }
                        }
                    },
                }
            }
        }
    }
}

pub const FRONT_PUSH_DENIED_TEXT: &str =
    "Push notification settings are not available in this front. Open the ERPX Inbox to read the details.";

pub const FRONT_NOTIFICATIONS_PICKER_TEXT: &str =
    "Choose a company and location your account can access to open notification settings.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FrontNotifications {
    Show { back_href: String, inbox_href: String },
    SignIn,
    Picker(Vec<FrontCompanyChoice>),
    Denied,
    Failed(PmsError),
    NotFound,
}

pub fn front_notifications_decision(
    app: &str,
    holding: &str,
    slug: &str,
    choices: &[FrontCompanyChoice],
    location_paths: &[&str],
    error: Option<&PmsError>,
) -> FrontNotifications {
    if app != "pms" {
        return FrontNotifications::NotFound;
    }
    if matches!(error, Some(PmsError::Unauthorized)) {
        return FrontNotifications::SignIn;
    }
    if matches!(error, Some(PmsError::NotFound)) {
        return FrontNotifications::NotFound;
    }
    if let Some(error) = error {
        if !matches!(error, PmsError::Forbidden) {
            return FrontNotifications::Failed(error.clone());
        }
    }
    if choices.is_empty() {
        return FrontNotifications::Denied;
    }
    let Some(choice) = choices
        .iter()
        .find(|choice| choice.holding == holding && choice.slug == slug)
    else {
        return FrontNotifications::NotFound;
    };
    if matches!(error, Some(PmsError::Forbidden)) {
        return FrontNotifications::Picker(choices.to_vec());
    }
    let Some(location_path) = location_paths
        .iter()
        .filter_map(|path| {
            let segments: Vec<&str> = path
                .trim()
                .split('/')
                .filter(|segment| !segment.is_empty())
                .collect();
            if segments.is_empty()
                || segments
                    .iter()
                    .any(|segment| matches!(segment.trim(), "." | ".."))
            {
                return None;
            }
            Some(
                segments
                    .iter()
                    .map(|segment| encode_segment(segment))
                    .collect::<Vec<String>>()
                    .join("/"),
            )
        })
        .next()
    else {
        return FrontNotifications::Picker(choices.to_vec());
    };
    FrontNotifications::Show {
        back_href: format!("{}/{location_path}/", front_company_href(choice)),
        inbox_href: format!("/holdings/{}/inbox?tab=updates", encode_segment(holding)),
    }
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
pub fn FrontNotifications(
    port: Arc<dyn PmsPort>,
    app: String,
    holding: String,
    slug: String,
    choices: Vec<FrontCompanyChoice>,
    location_paths: Vec<String>,
    error: Option<PmsError>,
) -> Element {
    let scope = night_scope_key(&holding, &port);
    rsx! {
        FrontNotificationsBodyView { key: "{scope}", port: Port(port), app: app, holding: holding, slug: slug, choices: choices, location_paths: location_paths, error: error }
    }
}

#[component]
fn FrontNotificationsBodyView(
    port: Port,
    app: String,
    holding: String,
    slug: String,
    choices: Vec<FrontCompanyChoice>,
    location_paths: Vec<String>,
    error: Option<PmsError>,
) -> Element {
    FrontNotificationsBody(port.0, app, holding, slug, choices, location_paths, error)
}

#[allow(non_snake_case)]
fn FrontNotificationsBody(
    port: Arc<dyn PmsPort>,
    app: String,
    holding: String,
    slug: String,
    choices: Vec<FrontCompanyChoice>,
    location_paths: Vec<String>,
    error: Option<PmsError>,
) -> Element {
    let paths: Vec<&str> = location_paths.iter().map(|path| path.as_str()).collect();
    let decision =
        front_notifications_decision(&app, &holding, &slug, &choices, &paths, error.as_ref());
    let rows_data: Vec<(String, String, String)> = match &decision {
        FrontNotifications::Picker(companies) => companies
            .iter()
            .map(|company| {
                (
                    company.id.clone(),
                    company.label.clone(),
                    front_company_href(company),
                )
            })
            .collect(),
        _ => Vec::new(),
    };
    let header = head("Notification settings", &slug);
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {header}
            match &decision {
                FrontNotifications::Show { back_href, inbox_href } => rsx! {
                    a { class: "pms-row", href: "{back_href}",
                        span { class: "pms-row-title", "← Back to PMS" }
                    }
                    p { class: "pms-muted", "Choose whether this browser receives brief work alerts. Open the ERPX Inbox to read details." }
                    div { class: "pms-card",
                        section { aria_label: "Notification settings",
                            FrontPushBodyView { port: Port(port.clone()) }
                        }
                    }
                    a { class: "pms-row", href: "{inbox_href}",
                        span { class: "pms-row-title", "Open work Inbox in ERPX" }
                    }
                },
                FrontNotifications::SignIn => rsx! {
                    div { class: "pms-signin", role: "alert",
                        p { class: "pms-signin-title", "Sign-in required" }
                        p { class: "pms-muted", "{SIGN_IN_TEXT}" }
                    }
                },
                FrontNotifications::Picker(_) => rsx! {
                    p { class: "pms-muted", role: "status", "{FRONT_NOTIFICATIONS_PICKER_TEXT}" }
                    section { class: "pms-card", id: "front-company-list", aria_label: "Available companies",
                        div { class: "pms-rows",
                            for (id, label, href) in rows_data {
                                a {
                                    key: "{id}",
                                    class: "pms-row",
                                    href: "{href}",
                                    span { class: "pms-row-title", "{label}" }
                                    span { class: "pms-row-sub", "{href}" }
                                }
                            }
                        }
                    }
                },
                FrontNotifications::Denied => rsx! {
                    div { class: "pms-empty", id: "front-company-list",
                        p { class: "pms-muted", role: "status", "{FRONT_NO_LOCATION_TEXT}" }
                        p { class: "pms-muted", role: "status", "{FRONT_ERP_DENIED_TEXT}" }
                    }
                },
                FrontNotifications::Failed(error) => rsx! {
                    div { class: "pms-load-error",
                        p { class: "pms-error", role: "alert", "{error_line(error)}" }
                    }
                },
                FrontNotifications::NotFound => rsx! {
                    {not_found("Notification settings")}
                },
            }
        }
    }
}

#[component]
fn FrontPushBodyView(port: Port) -> Element {
    FrontPushBody(port.0)
}

#[allow(non_snake_case)]
fn FrontPushBody(port: Arc<dyn PmsPort>) -> Element {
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
        match view((*got).as_ref()) {
            View::Wait => rsx! { p { class: "pms-muted", "Loading…" } },
            View::Fail(_) => rsx! {
                p { class: "pms-muted", role: "status", "{FRONT_PUSH_DENIED_TEXT}" }
                button {
                    class: "pms-btn pms-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            },
            View::Ready(settings) => rsx! {
                for line in notification_lines(settings) {
                    p { class: "pms-muted", "{line}" }
                }
                if settings.available && settings.preferences.is_none() {
                    button {
                        class: "pms-btn pms-btn-ghost",
                        onclick: move |_| retry2.call(()),
                        "Try again"
                    }
                }
            },
        }
    }
}

pub fn front_login_app_ok(app: &str) -> bool {
    app == "pms"
}

pub fn pms_front_login_denied(app: &str) -> bool {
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
    _port: Arc<dyn PmsPort>,
    app: String,
    next: Option<String>,
    reason: Option<String>,
) -> Element {
    if pms_front_login_denied(&app) {
        return rsx! {
            div { class: "pms-root",
                style { "{CSS}" }
                {head("Staff sign in", &app)}
                section { class: "pms-card", aria_label: "Staff sign in",
                    {not_found("Staff sign in")}
                }
            }
        };
    }
    let safe_next = front_login_next(next.as_deref());
    let expired = front_login_expired(reason.as_deref());
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Staff sign in", &app)}
            section { class: "pms-card", aria_label: "Staff sign in",
                p { class: "pms-eyebrow", "PROPERTY MANAGEMENT" }
                p { class: "pms-muted", "Ready for the next guest today? Sign in with your staff account to pick up work at a location you are authorized to use." }
                if expired {
                    p { class: "pms-muted", role: "status", "Your session has expired. Please sign in again." }
                }
                p { class: "pms-muted", "Staff sign-in is handled by the shared front-access handler." }
                div { class: "pms-actions",
                    a { class: "pms-btn", href: "{safe_next}", "Continue" }
                    a { class: "pms-btn pms-btn-ghost", href: "/forgot-password", "Forgot password?" }
                }
            }
        }
    }
}

pub fn history_app_ok(app: &str) -> bool {
    app == "pos"
}

pub fn pms_history_denied(_app: &str) -> bool {
    true
}

pub fn history_receipt_pos_owned(app: &str, section: &str) -> bool {
    history_app_ok(app) && section == "overview"
}

pub fn pms_history_receipt_denied(app: &str, section: &str) -> bool {
    let _ = (app, section);
    true
}

#[allow(non_snake_case)]
pub fn HistoryReceiptRecordSection(
    _port: Arc<dyn PmsPort>,
    holding_slug: String,
    _app: String,
    _id: String,
    _section: String,
) -> Element {
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Receipt", &holding_slug)}
            section { class: "pms-card", aria_label: "Receipt record",
                {not_found("Receipt not found")}
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn History(_port: Arc<dyn PmsPort>, holding_slug: String) -> Element {
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("History", &holding_slug)}
            section { class: "pms-card", aria_label: "History",
                {not_found("History")}
            }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "pms-empty",
            p { class: "pms-empty-title", "{title}" }
            p { class: "pms-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

fn opt_text(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

fn mint() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(nonce)
    } else {
        None
    }
}

pub fn next_intent(
    prev: Option<StayIntent>,
    stay_id: &str,
    action: StayAction,
    uncertain: bool,
) -> Option<StayIntent> {
    if let Some(prev) = prev {
        if prev.stay_id == stay_id && prev.action.operation() == action.operation() {
            if prev.action == action {
                return Some(prev);
            }
            if uncertain {
                return None;
            }
        }
    }
    let key = mint()?;
    Some(StayIntent {
        stay_id: stay_id.to_owned(),
        action,
        key,
    })
}

pub fn terms_changed(
    prev: Option<&StayIntent>,
    stay_id: &str,
    action: &StayAction,
    uncertain: bool,
) -> bool {
    uncertain
        && prev.is_some_and(|prev| {
            prev.stay_id == stay_id
                && prev.action.operation() == action.operation()
                && prev.action != *action
        })
}

fn room_held(label: &str, room_id: &str, reason: &str) -> String {
    let reason = reason.trim();
    if reason.is_empty() {
        format!("the original {label} to room {room_id}")
    } else {
        format!("the original {label} to room {room_id} with note '{reason}'")
    }
}

fn guest_label(guest: &GuestOption) -> String {
    if guest.name == guest.id {
        guest.name.clone()
    } else {
        format!("{} · {}", guest.name, guest.id)
    }
}

fn held_line(action: &StayAction, currency: &str) -> String {
    match action {
        StayAction::CheckOut {
            late_fee_minor,
            reason,
        } => {
            let fee = money(*late_fee_minor, currency);
            let reason = reason.trim();
            if reason.is_empty() {
                format!("the original check-out with late fee {fee} and no note")
            } else {
                format!("the original check-out with late fee {fee} and note '{reason}'")
            }
        }
        StayAction::Cancel { reason } => {
            format!("the original cancellation with reason '{}'", reason.trim())
        }
        StayAction::NoShow { reason } => {
            format!("the original no-show with reason '{}'", reason.trim())
        }
        StayAction::AssignRoom { room_id, reason } => {
            room_held("room assignment", room_id, reason)
        }
        StayAction::MoveRoom { room_id, reason } => room_held("room move", room_id, reason),
        StayAction::ChangeGuest { guest_id } => {
            format!("the original guest change to guest {guest_id}")
        }
        StayAction::RouteGuestAccount { guest_account_id } => {
            format!("the original billing route to guest account {guest_account_id}")
        }
        StayAction::ChangeDates {
            arrival,
            departure,
            rate_id,
            reason,
        } => {
            format!(
                "the original date change to {arrival} to {departure} on rate {rate_id} with reason '{}'",
                reason.trim()
            )
        }
        StayAction::Upgrade {
            room_id,
            rate_id,
            reason,
        } => {
            format!(
                "the original room upgrade to room {room_id} on rate {rate_id} with reason '{}'",
                reason.trim()
            )
        }
        StayAction::CheckIn => "the original check-in".to_owned(),
        StayAction::PreviewCheckout => "the original checkout preview".to_owned(),
    }
}

pub fn stay_status_label(status: &str) -> &str {
    match status {
        "" => "All stays",
        "arrivals" => "Arrivals",
        "departures" => "Departures",
        "reserved" => "Reserved",
        "in_house" => "In house",
        "checked_out" => "Checked out",
        "cancelled" => "Cancelled",
        "no_show" => "No show",
        "completed" => "Completed",
        other => other,
    }
}

pub fn room_status_label(status: &str) -> &str {
    match status {
        "" => "Any cleanliness",
        "dirty" => "Dirty",
        "clean" => "Clean",
        "inspected" => "Inspected",
        other => other,
    }
}

#[component]
fn StayWithRoomView(port: Port, holding_slug: String, stay: Stay) -> Element {
    StayWithRoom(port.0, holding_slug, stay)
}

#[allow(non_snake_case)]
fn StayWithRoom(port: Arc<dyn PmsPort>, holding_slug: String, stay: Stay) -> Element {
    let stamp_now = format!(
        "{}\u{1f}{}\u{1f}{}",
        night_scope_key(&holding_slug, &port),
        stay.id,
        stay.room_id
    );
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let mut shown = use_signal(|| false);
    let first = port.clone();
    let room_id = stay.room_id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let room_id = room_id.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let value = if !shown.read().clone() || room_id.trim().is_empty() {
                Ok(None)
            } else {
                p.get_room(&room_id).await
            };
            (Some(stamp), value)
        }
    });
    let is_shown = shown.read().clone();
    let got = record.read();
    let fresh = stamped(&stamp_now, (*got).as_ref());
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "pms-room-link",
            if stay.room_id.trim().is_empty() {
                p { class: "pms-muted", "No room assigned yet." }
            } else {
                if !is_shown {
                    button {
                        class: "pms-btn pms-btn-ghost",
                        onclick: move |_| shown.set(true),
                        "View room {stay.room_id}"
                    }
                }
                if is_shown {
                    h3 { class: "pms-h3", "Room {stay.room_id}" }
                    match view(fresh) {
                        View::Wait => rsx! { p { class: "pms-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry),
                        View::Ready(Some(room)) => room_detail(room),
                        View::Ready(None) => not_found("Room not found"),
                    }
                }
            }
        }
    }
}

pub fn folio_due_line(folio: &Folio) -> String {
    let (Some(due), Some(advance), Some(deposit)) =
        (folio.due_minor, folio.advance_minor, folio.deposit_minor)
    else {
        return "Amounts are hidden for your role. A cashier or reports role can see the amount due."
            .to_owned();
    };
    if due > 0 {
        return format!(
            "Amount due {} — settle it before check-out.",
            money(due, &folio.currency)
        );
    }
    let mut held = Vec::new();
    if advance > 0 {
        held.push(format!("advance {}", money(advance, &folio.currency)));
    }
    if deposit > 0 {
        held.push(format!("deposit {}", money(deposit, &folio.currency)));
    }
    if held.is_empty() {
        "No amount is due on this folio.".to_owned()
    } else {
        format!(
            "No amount is due, but {} remains to refund or allocate before check-out.",
            held.join(" and ")
        )
    }
}

fn folio_detail(folio: &Folio) -> Element {
    rsx! {
        dl { class: "pms-fields",
            div { class: "pms-field", dt { "Folio" } dd { "{folio.account_id}" } }
            div { class: "pms-field", dt { "State" } dd { "{folio.state}" } }
            if let Some(due) = folio.due_minor {
                div { class: "pms-field", dt { "Amount due" } dd { "{money(due, &folio.currency)}" } }
            }
            if let Some(advance) = folio.advance_minor {
                div { class: "pms-field", dt { "Advance held" } dd { "{money(advance, &folio.currency)}" } }
            }
            if let Some(deposit) = folio.deposit_minor {
                div { class: "pms-field", dt { "Deposit held" } dd { "{money(deposit, &folio.currency)}" } }
            }
        }
    }
}

#[component]
fn StayFolioView(port: Port, holding_slug: String, stay: Stay) -> Element {
    StayFolio(port.0, holding_slug, stay)
}

#[allow(non_snake_case)]
fn StayFolio(port: Arc<dyn PmsPort>, holding_slug: String, stay: Stay) -> Element {
    let stamp_now = format!(
        "{}\u{1f}{}",
        night_scope_key(&holding_slug, &port),
        stay.id
    );
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let mut shown = use_signal(|| false);
    let first = port.clone();
    let stay_id = stay.id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let stay_id = stay_id.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let value = if !shown.read().clone() {
                Ok(None)
            } else {
                p.get_folio(&stay_id).await
            };
            (Some(stamp), value)
        }
    });
    let is_shown = shown.read().clone();
    let got = record.read();
    let fresh = stamped(&stamp_now, (*got).as_ref());
    let open = Callback::new(move |_: ()| {
        shown.set(true);
        let mut r = record;
        r.restart();
    });
    let close = Callback::new(move |_: ()| {
        shown.set(false);
        let mut r = record;
        r.restart();
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "pms-room-link",
            if !is_shown {
                button {
                    class: "pms-btn pms-btn-ghost",
                    onclick: move |_| open.call(()),
                    "View folio"
                }
            }
            if is_shown {
                h3 { class: "pms-h3", "Folio" }
                match view(fresh) {
                    View::Wait => rsx! { p { class: "pms-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(folio)) => rsx! {
                        {folio_detail(folio)}
                        p { class: "pms-muted", "{folio_due_line(folio)}" }
                    },
                    View::Ready(None) => rsx! {
                        p { class: "pms-muted", "No folio is linked to this stay in the current workspace view." }
                    },
                }
                button {
                    class: "pms-btn pms-btn-ghost",
                    onclick: move |_| close.call(()),
                    "Hide folio"
                }
            }
        }
    }
}

#[component]
fn StayActionsView(port: Port, holding_slug: String, stay: Stay, done: Callback<()>) -> Element {
    StayActions(port.0, holding_slug, stay, done)
}

#[allow(non_snake_case)]
fn StayActions(
    port: Arc<dyn PmsPort>,
    holding_slug: String,
    stay: Stay,
    done: Callback<()>,
) -> Element {
    let stamp_now = format!(
        "{}\u{1f}{}\u{1f}{}",
        night_scope_key(&holding_slug, &port),
        stay.id,
        stay.reservation_id
    );
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.read().clone(), &port) {
        live_port.set(port.clone());
    }
    let mut live_stay = use_signal(|| stay.clone());
    if *live_stay.read() != stay {
        live_stay.set(stay.clone());
    }
    let mut d_cancel = use_signal(String::new);
    let mut d_noshow = use_signal(String::new);
    let mut d_late = use_signal(String::new);
    let mut d_out_reason = use_signal(String::new);
    let mut d_room = use_signal(String::new);
    let mut d_room_reason = use_signal(String::new);
    let mut d_guest = use_signal(String::new);
    let mut d_account = use_signal(String::new);
    let dates_arrival_first = stay.arrival.clone();
    let dates_departure_first = stay.departure.clone();
    let mut d_dates_arrival = use_signal(move || dates_arrival_first);
    let mut d_dates_departure = use_signal(move || dates_departure_first);
    let mut d_dates_rate = use_signal(String::new);
    let mut d_dates_reason = use_signal(String::new);
    let mut d_upgrade_room = use_signal(String::new);
    let mut d_upgrade_rate = use_signal(String::new);
    let mut d_upgrade_reason = use_signal(String::new);
    let mut live_dates_id = use_signal(|| stay.id.clone());
    if *live_dates_id.read() != stay.id {
        live_dates_id.set(stay.id.clone());
        d_dates_arrival.set(stay.arrival.clone());
        d_dates_departure.set(stay.departure.clone());
    }
    let mut intent = use_signal(|| None::<StayIntent>);
    let mut validation = use_signal(|| None::<String>);
    let mut refreshed = use_signal(|| None::<String>);
    let submit = use_resource(move || async move {
        let p = live_port.read().clone();
        match intent.read().clone() {
            Some(want) => p.stay_action(&want).await.map(Some),
            None => Ok(None),
        }
    });
    let frontdesk_ok = can_frontdesk(&stay.permissions);
    let rooms = use_resource(move || async move {
        let stamp = live_stamp.read().clone();
        let p = live_port.read().clone();
        let cur = live_stay.read().clone();
        let value = async {
            if !(can_frontdesk(&cur.permissions)
                && (can_assign_room(&cur.state) || can_move_room(&cur.state)))
            {
                return Ok(None);
            }
            let mut items: Vec<Room> = Vec::new();
            let mut cursor: Option<String> = None;
            for _ in 0..20 {
                let page = p.list_rooms(cursor.as_deref()).await?;
                let done = page.next_cursor.is_none();
                items.extend(page.items);
                if done {
                    break;
                }
                cursor = page.next_cursor;
            }
            Ok(Some(items))
        }
        .await;
        (Some(stamp), value)
    });
    let retry_rooms = Callback::new(move |_: ()| {
        let mut r = rooms;
        r.restart();
    });
    let guests = use_resource(move || async move {
        let stamp = live_stamp.read().clone();
        let p = live_port.read().clone();
        let cur = live_stay.read().clone();
        let value = if !(can_frontdesk(&cur.permissions) && can_change_guest(&cur.state)) {
            Ok(None)
        } else {
            p.list_guests(&cur.id).await.map(Some)
        };
        (Some(stamp), value)
    });
    let retry_guests = Callback::new(move |_: ()| {
        let mut r = guests;
        r.restart();
    });
    let accounts = use_resource(move || async move {
        let stamp = live_stamp.read().clone();
        let p = live_port.read().clone();
        let cur = live_stay.read().clone();
        let value = async {
            if !(can_frontdesk(&cur.permissions) && can_route_guest_account(&cur.state)) {
                return Ok(None);
            }
            let filter = AccountFilter::default();
            let mut items: Vec<GuestAccount> = Vec::new();
            let mut cursor: Option<String> = None;
            for _ in 0..20 {
                let page = p.list_guest_accounts_in(&filter, cursor.as_deref()).await?;
                let done = page.next_cursor.is_none();
                items.extend(page.items);
                if done {
                    break;
                }
                cursor = page.next_cursor;
            }
            Ok(Some(route_account_options(&items, &cur)))
        }
        .await;
        (Some(stamp), value)
    });
    let retry_accounts = Callback::new(move |_: ()| {
        let mut r = accounts;
        r.restart();
    });
    let detail = use_resource(move || async move {
        let stamp = live_stamp.read().clone();
        let p = live_port.read().clone();
        let cur = live_stay.read().clone();
        let gate = can_frontdesk(&cur.permissions)
            && (can_change_dates(&cur.state) || can_upgrade(&cur.state));
        let value = if !gate || cur.reservation_id.trim().is_empty() {
            Ok(None)
        } else {
            p.get_reservation(&cur.reservation_id).await.map(Some)
        };
        (Some(stamp), value)
    });
    let retry_detail = Callback::new(move |_: ()| {
        let mut r = detail;
        r.restart();
    });
    let held = intent
        .read()
        .clone()
        .filter(|want| want.stay_id == stay.id);
    let got_submit = submit.read();
    let (done_ok, submit_error) = match ((*got_submit).as_ref(), &held) {
        (Some(Ok(Some(_))), Some(_)) => (true, None),
        (Some(Err(error)), Some(_)) => (false, Some(error.clone())),
        _ => (false, None),
    };
    let submitting = submit_in_flight(held.is_some(), (*got_submit).as_ref());
    let preview_done = done_ok
        && matches!(
            held.as_ref().map(|want| &want.action),
            Some(StayAction::PreviewCheckout)
        );
    let uncertain = matches!(&submit_error, Some(PmsError::Unavailable(_)));
    let locked = submitting || uncertain;
    let uncertain_line = if uncertain {
        held.as_ref().map(|want| {
            format!(
                "Result unknown: retry resends only {} under the same key, so it cannot charge twice. Terms are locked until this resolves — reload the stay to check whether it landed before changing them.",
                held_line(&want.action, &stay.currency)
            )
        })
    } else {
        None
    };
    let state_ok = can_check_in(&stay.state)
        || can_cancel(&stay.state)
        || can_no_show(&stay.state)
        || can_checkout(&stay.state)
        || can_assign_room(&stay.state)
        || can_move_room(&stay.state)
        || can_change_guest(&stay.state)
        || can_route_guest_account(&stay.state)
        || can_change_dates(&stay.state)
        || can_upgrade(&stay.state);
    let checkin_ok = frontdesk_ok && can_check_in(&stay.state);
    let cancel_ok = frontdesk_ok && can_cancel(&stay.state);
    let noshow_ok = frontdesk_ok && can_no_show(&stay.state);
    let checkout_ok = frontdesk_ok && can_checkout(&stay.state);
    let assign_ok = frontdesk_ok && can_assign_room(&stay.state);
    let move_ok = frontdesk_ok && can_move_room(&stay.state);
    let guest_ok = frontdesk_ok && can_change_guest(&stay.state);
    let route_ok = frontdesk_ok && can_route_guest_account(&stay.state);
    let got_rooms = rooms.read();
    let fresh_rooms = stamped(&stamp_now, (*got_rooms).as_ref());
    let (room_opts, all_rooms, rooms_error, rooms_waiting): (
        Vec<Room>,
        Vec<Room>,
        Option<PmsError>,
        bool,
    ) = match view(fresh_rooms) {
        View::Wait => (Vec::new(), Vec::new(), None, true),
        View::Fail(error) => (Vec::new(), Vec::new(), Some(error.clone()), false),
        View::Ready(Some(list)) => (
            list.iter()
                .filter(|room| {
                    room.active
                        && room.id != stay.room_id
                        && (!move_ok || room.cleanliness == "inspected")
                })
                .cloned()
                .collect(),
            list.clone(),
            None,
            false,
        ),
        View::Ready(None) => (Vec::new(), Vec::new(), None, false),
    };
    let got_guests = guests.read();
    let fresh_guests = stamped(&stamp_now, (*got_guests).as_ref());
    let (guest_opts, guests_error, guests_waiting): (Vec<GuestOption>, Option<PmsError>, bool) =
        match view(fresh_guests) {
            View::Wait => (Vec::new(), None, true),
            View::Fail(error) => (Vec::new(), Some(error.clone()), false),
            View::Ready(Some(list)) => (
                list.iter()
                    .filter(|guest| guest.id != stay.guest_id)
                    .cloned()
                    .collect(),
                None,
                false,
            ),
            View::Ready(None) => (Vec::new(), None, false),
        };
    let got_accounts = accounts.read();
    let fresh_accounts = stamped(&stamp_now, (*got_accounts).as_ref());
    let (account_opts, accounts_error, accounts_waiting): (
        Vec<GuestAccount>,
        Option<PmsError>,
        bool,
    ) = match view(fresh_accounts) {
        View::Wait => (Vec::new(), None, true),
        View::Fail(error) => (Vec::new(), Some(error.clone()), false),
        View::Ready(Some(list)) => (list.clone(), None, false),
        View::Ready(None) => (Vec::new(), None, false),
    };
    let got_detail = detail.read();
    let fresh_detail = stamped(&stamp_now, (*got_detail).as_ref());
    let (detail_view, detail_error, detail_waiting): (
        Option<ReservationDetail>,
        Option<PmsError>,
        bool,
    ) = match view(fresh_detail) {
        View::Wait => (None, None, true),
        View::Fail(error) => (None, Some(error.clone()), false),
        View::Ready(Some(found)) => (found.clone(), None, false),
        View::Ready(None) => (None, None, false),
    };
    let dates_state_ok = frontdesk_ok && can_change_dates(&stay.state);
    let dates_policy = detail_view
        .as_ref()
        .is_some_and(|found| stay.state == "reserved" && found.reservation.has_booking_policy);
    let dates_form_ok = dates_state_ok && detail_view.is_some() && !dates_policy;
    let upgrade_state_ok = frontdesk_ok && can_upgrade(&stay.state);
    let upgrade_form_ok = upgrade_state_ok && detail_view.is_some();
    let business_date_now = detail_view
        .as_ref()
        .map(|found| found.business_date.clone())
        .unwrap_or_default();
    let detail_types = detail_view
        .as_ref()
        .map(|found| found.room_types.clone())
        .unwrap_or_default();
    let current_type = stay_type_id(&all_rooms, &stay).unwrap_or_default();
    let dates_rate_opts = detail_view
        .as_ref()
        .map(|found| rates_for_type(&found.rates, &current_type))
        .unwrap_or_default();
    let upgrade_room_opts = upgrade_room_options(&all_rooms, &stay);
    let upgrade_type = all_rooms
        .iter()
        .find(|room| room.id == d_upgrade_room.read().clone())
        .map(|room| room.type_id.clone())
        .unwrap_or_default();
    let upgrade_rate_opts = detail_view
        .as_ref()
        .map(|found| rates_for_type(&found.rates, &upgrade_type))
        .unwrap_or_default();
    let stay_for_terms = stay.clone();
    let dates_business = business_date_now.clone();
    let account_now = d_account.read().clone();
    let account_btn = if submitting {
        "Working…"
    } else {
        "Route charges"
    };
    let guest_now = d_guest.read().clone();
    let guest_btn = if submitting {
        "Working…"
    } else {
        "Change guest"
    };
    let room_now = d_room.read().clone();
    let room_reason_now = d_room_reason.read().clone();
    let dates_arrival_now = d_dates_arrival.read().clone();
    let dates_departure_now = d_dates_departure.read().clone();
    let dates_rate_now = d_dates_rate.read().clone();
    let dates_reason_now = d_dates_reason.read().clone();
    let upgrade_room_now = d_upgrade_room.read().clone();
    let upgrade_rate_now = d_upgrade_rate.read().clone();
    let upgrade_reason_now = d_upgrade_reason.read().clone();
    let room_btn = if submitting {
        "Working…"
    } else if move_ok {
        "Move room"
    } else {
        "Assign room"
    };
    let cancel_now = d_cancel.read().clone();
    let noshow_now = d_noshow.read().clone();
    let late_now = d_late.read().clone();
    let out_reason_now = d_out_reason.read().clone();
    let validation_now = validation.read().clone();
    let held_currency = stay.currency.clone();
    let queue = Callback::new(move |action: StayAction| {
        let prev = intent.read().clone();
        let got_now = submit.read();
        if submit_in_flight(prev.is_some(), (*got_now).as_ref()) {
            let same = prev
                .as_ref()
                .is_some_and(|item| item.stay_id == stay.id && item.action == action);
            if !same {
                let held_text = prev
                    .as_ref()
                    .map(|item| held_line(&item.action, &held_currency))
                    .unwrap_or_default();
                validation.set(Some(format!(
                    "Those changes were not sent. The earlier result is still unknown, so retry can only resend {held_text}. Reload the stay to check whether it landed, then make any change there."
                )));
            }
            return;
        }
        let uncertain_now = prev.is_some()
            && matches!((*got_now).as_ref(), Some(Err(PmsError::Unavailable(_))));
        if terms_changed(prev.as_ref(), &stay.id, &action, uncertain_now) {
            let held_text = prev
                .as_ref()
                .map(|prev| held_line(&prev.action, &held_currency))
                .unwrap_or_default();
            validation.set(Some(format!(
                "Those changes were not sent. The earlier result is still unknown, so retry can only resend {held_text}. Reload the stay to check whether it landed, then make any change there."
            )));
            return;
        }
        match next_intent(prev, &stay.id, action, uncertain_now) {
            Some(want) => {
                validation.set(None);
                intent.set(Some(want));
                let mut s = submit;
                s.clear();
                s.restart();
            }
            None => validation.set(Some(
                "This action could not start safely on this device. Reload the page, then try again."
                    .to_owned(),
            )),
        }
    });
    let retry_submit = Callback::new(move |_: ()| {
        if submit_in_flight(intent.read().is_some(), (*submit.read()).as_ref()) {
            return;
        }
        let mut s = submit;
        s.clear();
        s.restart();
    });
    use_effect(move || {
        let got = submit.read();
        let key = match ((*got).as_ref(), intent.read().clone()) {
            (Some(Ok(Some(_))), Some(want)) => Some(want.key),
            _ => None,
        };
        if let Some(key) = key {
            if refreshed.read().as_deref() != Some(key.as_str()) {
                refreshed.set(Some(key));
                let dates = live_stay.read().clone();
                d_room.set(String::new());
                d_room_reason.set(String::new());
                d_noshow.set(String::new());
                d_guest.set(String::new());
                d_account.set(String::new());
                d_dates_arrival.set(dates.arrival.clone());
                d_dates_departure.set(dates.departure.clone());
                d_dates_rate.set(String::new());
                d_dates_reason.set(String::new());
                d_upgrade_room.set(String::new());
                d_upgrade_rate.set(String::new());
                d_upgrade_reason.set(String::new());
                done.call(());
            }
        }
    });
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Front-desk actions" }
            if checkin_ok {
                p { class: "pms-muted", "Check-in runs on the arrival business date once payment is confirmed and the room is inspected." }
                button {
                    class: "pms-btn",
                    disabled: submitting || uncertain,
                    onclick: move |_| queue.call(StayAction::CheckIn),
                    if submitting { "Working…" } else { "Check in" }
                }
            }
            if cancel_ok {
                div { class: "pms-action-form",
                    label { class: "pms-form-field", for: "pms-cancel-reason",
                        "Cancellation reason"
                        textarea {
                            id: "pms-cancel-reason",
                            class: "pms-input",
                            value: "{cancel_now}",
                            disabled: locked,
                            oninput: move |event| d_cancel.set(event.value()),
                        }
                    }
                    p { class: "pms-muted", "No cancellation fee is charged here. If a fee applies, finance must handle it separately." }
                    button {
                        class: "pms-btn pms-btn-ghost",
                        disabled: submitting || uncertain,
                        onclick: move |_| {
                            let reason = d_cancel.read().trim().to_owned();
                            if reason.is_empty() || reason.chars().count() > 2000 {
                                validation.set(Some(
                                    "Give a cancellation reason (up to 2000 characters).".to_owned(),
                                ));
                            } else {
                                queue.call(StayAction::Cancel { reason });
                            }
                        },
                        if submitting { "Working…" } else { "Cancel stay" }
                    }
                }
            }
            if noshow_ok {
                div { class: "pms-action-form",
                    label { class: "pms-form-field", for: "pms-noshow-reason",
                        "No-show reason"
                        textarea {
                            id: "pms-noshow-reason",
                            class: "pms-input",
                            value: "{noshow_now}",
                            disabled: locked,
                            oninput: move |event| d_noshow.set(event.value()),
                        }
                    }
                    p { class: "pms-muted", "Use this when the guest did not arrive for {stay.arrival}. The hotel accepts a no-show only once the arrival date has arrived on the business date. No fee is charged here; if a fee applies, finance must handle it separately." }
                    button {
                        class: "pms-btn pms-btn-ghost",
                        disabled: submitting || uncertain,
                        onclick: move |_| {
                            let reason = d_noshow.read().trim().to_owned();
                            if reason.is_empty() || reason.chars().count() > 2000 {
                                validation.set(Some(
                                    "Give a no-show reason (up to 2000 characters).".to_owned(),
                                ));
                            } else {
                                queue.call(StayAction::NoShow { reason });
                            }
                        },
                        if submitting { "Working…" } else { "Mark no-show" }
                    }
                }
            }
            if checkout_ok {
                p { class: "pms-muted", "Preview posts the night charges due so far. Check-out posts any remaining nights, adds any late fee, and needs a settled balance." }
                div { class: "pms-form-actions",
                    button {
                        class: "pms-btn pms-btn-ghost",
                        disabled: submitting || uncertain,
                        onclick: move |_| queue.call(StayAction::PreviewCheckout),
                        if submitting { "Working…" } else { "Preview checkout" }
                    }
                }
                div { class: "pms-action-form",
                    label { class: "pms-form-field", for: "pms-late-fee",
                        "Late fee ({stay.currency}) — leave at 0 for none"
                        input {
                            id: "pms-late-fee",
                            class: "pms-input",
                            r#type: "text",
                            inputmode: "decimal",
                            placeholder: "0.00",
                            value: "{late_now}",
                            disabled: locked,
                            oninput: move |event| d_late.set(event.value()),
                        }
                    }
                    label { class: "pms-form-field", for: "pms-checkout-reason",
                        "Check-out note (optional)"
                        textarea {
                            id: "pms-checkout-reason",
                            class: "pms-input",
                            value: "{out_reason_now}",
                            disabled: locked,
                            oninput: move |event| d_out_reason.set(event.value()),
                        }
                    }
                    button {
                        class: "pms-btn",
                        disabled: submitting || uncertain,
                        onclick: move |_| {
                            let late_text = d_late.read().clone();
                            match parse_minor(&late_text).or_else(|| {
                                if late_text.trim().is_empty() {
                                    Some(0)
                                } else {
                                    None
                                }
                            }) {
                                Some(late_fee_minor) => {
                                    let reason = d_out_reason.read().trim().to_owned();
                                    if reason.chars().count() > 2000 {
                                        validation.set(Some(
                                            "That note is too long (up to 2000 characters).".to_owned(),
                                        ));
                                    } else {
                                        queue.call(StayAction::CheckOut {
                                            late_fee_minor,
                                            reason,
                                        });
                                    }
                                }
                                None => validation.set(Some(
                                    "Enter the late fee as an amount like 250 or 250.50, within the allowed range."
                                        .to_owned(),
                                )),
                            }
                        },
                        if submitting { "Working…" } else { "Check out" }
                    }
                }
            }
            if assign_ok || move_ok {
                div { class: "pms-action-form",
                    if assign_ok {
                        p { class: "pms-muted", "Assigning a room covers {stay.arrival} to {stay.departure}. The hotel checks room type, maintenance blocks and overlapping stays." }
                    }
                    if move_ok {
                        p { class: "pms-muted", "Moving takes effect on the business date through {stay.departure}. The new room must be inspected; the room you leave is marked dirty for housekeeping." }
                    }
                    if rooms_waiting {
                        p { class: "pms-muted", "Loading rooms…" }
                    }
                    if let Some(error) = &rooms_error {
                        {fail_block(error, retry_rooms)}
                    }
                    if !rooms_waiting && rooms_error.is_none() && room_opts.is_empty() {
                        p { class: "pms-muted", "No eligible room is available to choose right now." }
                    }
                    label { class: "pms-form-field", for: "pms-room-choice",
                        "Room"
                        select {
                            id: "pms-room-choice",
                            class: "pms-input",
                            value: "{room_now}",
                            disabled: locked || rooms_waiting || rooms_error.is_some(),
                            onchange: move |event| d_room.set(event.value()),
                            option { key: "pms-room-none", value: "", "Choose a room" }
                            for room in room_opts.clone() {
                                option { key: "{room.id}", value: "{room.id}", "{room.number} · {room.type_id} · {room.cleanliness}" }
                            }
                        }
                    }
                    label { class: "pms-form-field", for: "pms-room-reason",
                        "Note (optional)"
                        textarea {
                            id: "pms-room-reason",
                            class: "pms-input",
                            value: "{room_reason_now}",
                            disabled: locked,
                            oninput: move |event| d_room_reason.set(event.value()),
                        }
                    }
                    button {
                        class: "pms-btn",
                        disabled: submitting || uncertain || rooms_waiting || rooms_error.is_some() || room_opts.is_empty(),
                        onclick: move |_| {
                            let room_id = d_room.read().trim().to_owned();
                            let reason = d_room_reason.read().trim().to_owned();
                            if room_id.is_empty() {
                                validation.set(Some("Choose a room first.".to_owned()));
                            } else if reason.chars().count() > 2000 {
                                validation.set(Some("That note is too long (up to 2000 characters).".to_owned()));
                            } else if move_ok {
                                queue.call(StayAction::MoveRoom { room_id, reason });
                            } else {
                                queue.call(StayAction::AssignRoom { room_id, reason });
                            }
                        },
                        "{room_btn}"
                    }
                }
            }
            if guest_ok {
                div { class: "pms-action-form",
                    p { class: "pms-muted", "Changing the guest reassigns this stay from {stay.guest_id}. Guests from this hotel are listed by name; the hotel confirms the new guest exists before saving." }
                    if guests_waiting {
                        p { class: "pms-muted", "Loading guests…" }
                    }
                    if let Some(error) = &guests_error {
                        {fail_block(error, retry_guests)}
                    }
                    if !guests_waiting && guests_error.is_none() && guest_opts.is_empty() {
                        p { class: "pms-muted", "No other guest is available to choose right now." }
                    }
                    label { class: "pms-form-field", for: "pms-guest-choice",
                        "Guest"
                        select {
                            id: "pms-guest-choice",
                            class: "pms-input",
                            value: "{guest_now}",
                            disabled: locked || guests_waiting || guests_error.is_some(),
                            onchange: move |event| d_guest.set(event.value()),
                            option { key: "pms-guest-none", value: "", "Choose a guest" }
                            for guest in guest_opts.clone() {
                                option { key: "{guest.id}", value: "{guest.id}", "{guest_label(&guest)}" }
                            }
                        }
                    }
                    button {
                        class: "pms-btn",
                        disabled: submitting || uncertain || guests_waiting || guests_error.is_some() || guest_opts.is_empty(),
                        onclick: move |_| {
                            let guest_id = d_guest.read().trim().to_owned();
                            if guest_id.is_empty() {
                                validation.set(Some("Choose a guest first.".to_owned()));
                            } else {
                                queue.call(StayAction::ChangeGuest { guest_id });
                            }
                        },
                        "{guest_btn}"
                    }
                }
            }
            if route_ok {
                div { class: "pms-action-form",
                    p { class: "pms-muted", "Routing moves this stay's charges to another open bill in the same booking. The hotel confirms the bill belongs to this booking before saving." }
                    if accounts_waiting {
                        p { class: "pms-muted", "Loading guest accounts…" }
                    }
                    if let Some(error) = &accounts_error {
                        {fail_block(error, retry_accounts)}
                    }
                    if !accounts_waiting && accounts_error.is_none() && account_opts.is_empty() {
                        p { class: "pms-muted", "No other open bill in this booking is available to route charges to right now." }
                    }
                    label { class: "pms-form-field", for: "pms-route-account",
                        "Guest account"
                        select {
                            id: "pms-route-account",
                            class: "pms-input",
                            value: "{account_now}",
                            disabled: locked || accounts_waiting || accounts_error.is_some(),
                            onchange: move |event| d_account.set(event.value()),
                            option { key: "pms-route-none", value: "", "Choose a guest account" }
                            for account in account_opts.clone() {
                                option { key: "{account.id}", value: "{account.id}", "{route_account_label(&account)}" }
                            }
                        }
                    }
                    button {
                        class: "pms-btn",
                        disabled: submitting || uncertain || accounts_waiting || accounts_error.is_some() || account_opts.is_empty(),
                        onclick: move |_| {
                            let guest_account_id = d_account.read().trim().to_owned();
                            if guest_account_id.is_empty() {
                                validation.set(Some("Choose a guest account first.".to_owned()));
                            } else {
                                queue.call(StayAction::RouteGuestAccount { guest_account_id });
                            }
                        },
                        "{account_btn}"
                    }
                }
            }
            if dates_state_ok {
                div { class: "pms-action-form",
                    if stay.state == "in_house" {
                        p { class: "pms-muted", "Extending the departure reprices the nights from the business date on the rate plan you choose. Arrival stays unchanged while the guest is in house." }
                    }
                    if stay.state != "in_house" {
                        p { class: "pms-muted", "Changing dates reprices the whole stay on the rate plan you choose. The hotel checks capacity and the assigned room's nights before saving." }
                    }
                    if detail_waiting {
                        p { class: "pms-muted", "Loading rate plans…" }
                    }
                    if let Some(error) = &detail_error {
                        {fail_block(error, retry_detail)}
                    }
                    if !detail_waiting && detail_error.is_none() && detail_view.is_none() {
                        p { class: "pms-muted", "No linked booking was found for this stay, so its rate plans cannot be listed. Reload the stay to check again." }
                    }
                    if dates_policy {
                        p { class: "pms-muted", "This booking has an online booking policy, so its dates change through the booking change on the reservation record — the payment difference is reviewed there first." }
                    }
                    if dates_form_ok {
                        label { class: "pms-form-field", for: "pms-change-arrival",
                            "Arrival date"
                            input {
                                id: "pms-change-arrival",
                                class: "pms-input",
                                r#type: "date",
                                value: "{dates_arrival_now}",
                                disabled: locked || stay.state == "in_house",
                                oninput: move |event| d_dates_arrival.set(event.value()),
                            }
                        }
                        label { class: "pms-form-field", for: "pms-change-departure",
                            "Departure date"
                            input {
                                id: "pms-change-departure",
                                class: "pms-input",
                                r#type: "date",
                                value: "{dates_departure_now}",
                                disabled: locked,
                                oninput: move |event| d_dates_departure.set(event.value()),
                            }
                        }
                        if dates_rate_opts.is_empty() {
                            p { class: "pms-muted", "No active rate plan is available for this room type right now." }
                        }
                        label { class: "pms-form-field", for: "pms-change-rate",
                            "Rate plan"
                            select {
                                id: "pms-change-rate",
                                class: "pms-input",
                                value: "{dates_rate_now}",
                                disabled: locked || dates_rate_opts.is_empty(),
                                onchange: move |event| d_dates_rate.set(event.value()),
                                option { key: "pms-change-rate-none", value: "", "Choose a rate plan" }
                                for rate in dates_rate_opts.clone() {
                                    option { key: "{rate.id}", value: "{rate.id}", "{room_type_name(&detail_types, &rate.type_id)} · {rate.name}" }
                                }
                            }
                        }
                        label { class: "pms-form-field", for: "pms-change-reason",
                            "Reason"
                            textarea {
                                id: "pms-change-reason",
                                class: "pms-input",
                                value: "{dates_reason_now}",
                                disabled: locked,
                                oninput: move |event| d_dates_reason.set(event.value()),
                            }
                        }
                        button {
                            class: "pms-btn",
                            disabled: submitting || uncertain || dates_rate_opts.is_empty(),
                            onclick: {
                                let stay_terms = stay_for_terms.clone();
                                let business = dates_business.clone();
                                move |_| {
                                    match change_dates_terms(
                                        &stay_terms,
                                        &business,
                                        &d_dates_arrival.read(),
                                        &d_dates_departure.read(),
                                        &d_dates_rate.read(),
                                        &d_dates_reason.read(),
                                    ) {
                                        Ok((arrival, departure, rate_id, reason)) => {
                                            queue.call(StayAction::ChangeDates {
                                                arrival,
                                                departure,
                                                rate_id,
                                                reason,
                                            });
                                        }
                                        Err(message) => validation.set(Some(message)),
                                    }
                                }
                            },
                            if submitting { "Working…" } else { "Change dates" }
                        }
                    }
                }
            }
            if upgrade_state_ok {
                div { class: "pms-action-form",
                    p { class: "pms-muted", "Upgrading moves this in-house stay to a room of another type from the business date and reprices the remaining nights on the rate plan you choose. The new room must be inspected." }
                    if detail_waiting {
                        p { class: "pms-muted", "Loading rate plans…" }
                    }
                    if let Some(error) = &detail_error {
                        {fail_block(error, retry_detail)}
                    }
                    if !detail_waiting && detail_error.is_none() && detail_view.is_none() {
                        p { class: "pms-muted", "No linked booking was found for this stay, so its rate plans cannot be listed. Reload the stay to check again." }
                    }
                    if rooms_waiting {
                        p { class: "pms-muted", "Loading rooms…" }
                    }
                    if upgrade_form_ok {
                        if upgrade_room_opts.is_empty() {
                            p { class: "pms-muted", "No inspected room of another type is available to upgrade to right now." }
                        }
                        label { class: "pms-form-field", for: "pms-upgrade-room",
                            "Room"
                            select {
                                id: "pms-upgrade-room",
                                class: "pms-input",
                                value: "{upgrade_room_now}",
                                disabled: locked || rooms_waiting || upgrade_room_opts.is_empty(),
                                onchange: move |event| {
                                    d_upgrade_room.set(event.value());
                                    d_upgrade_rate.set(String::new());
                                },
                                option { key: "pms-upgrade-room-none", value: "", "Choose a room" }
                                for room in upgrade_room_opts.clone() {
                                    option { key: "{room.id}", value: "{room.id}", "{room.number} · {room_type_name(&detail_types, &room.type_id)} · {room.cleanliness}" }
                                }
                            }
                        }
                        if upgrade_rate_opts.is_empty() {
                            p { class: "pms-muted", "No active rate plan is available for the chosen room type. Choose another room." }
                        }
                        label { class: "pms-form-field", for: "pms-upgrade-rate",
                            "Rate plan"
                            select {
                                id: "pms-upgrade-rate",
                                class: "pms-input",
                                value: "{upgrade_rate_now}",
                                disabled: locked || upgrade_room_now.is_empty() || upgrade_rate_opts.is_empty(),
                                onchange: move |event| d_upgrade_rate.set(event.value()),
                                option { key: "pms-upgrade-rate-none", value: "", "Choose a rate plan" }
                                for rate in upgrade_rate_opts.clone() {
                                    option { key: "{rate.id}", value: "{rate.id}", "{room_type_name(&detail_types, &rate.type_id)} · {rate.name}" }
                                }
                            }
                        }
                        label { class: "pms-form-field", for: "pms-upgrade-reason",
                            "Reason"
                            textarea {
                                id: "pms-upgrade-reason",
                                class: "pms-input",
                                value: "{upgrade_reason_now}",
                                disabled: locked,
                                oninput: move |event| d_upgrade_reason.set(event.value()),
                            }
                        }
                        button {
                            class: "pms-btn",
                            disabled: submitting || uncertain || upgrade_room_opts.is_empty() || upgrade_rate_opts.is_empty(),
                            onclick: {
                                let stay_terms = stay_for_terms.clone();
                                let business = dates_business.clone();
                                move |_| {
                                    match upgrade_terms(
                                        &stay_terms,
                                        &business,
                                        &d_upgrade_room.read(),
                                        &d_upgrade_rate.read(),
                                        &d_upgrade_reason.read(),
                                    ) {
                                        Ok((room_id, rate_id, reason)) => {
                                            queue.call(StayAction::Upgrade {
                                                room_id,
                                                rate_id,
                                                reason,
                                            });
                                        }
                                        Err(message) => validation.set(Some(message)),
                                    }
                                }
                            },
                            if submitting { "Working…" } else { "Upgrade room" }
                        }
                    }
                }
            }
            if state_ok && !frontdesk_ok {
                p { class: "pms-muted", "Front-desk actions need the front desk permission in this workspace." }
            }
            if !state_ok {
                p { class: "pms-muted", "No front-desk actions are available while this stay is {stay.state}." }
            }
            if let Some(message) = &validation_now {
                p { class: "pms-error", role: "alert", "{message}" }
            }
            if let Some(error) = &submit_error {
                {fail_block(error, retry_submit)}
            }
            if let Some(line) = &uncertain_line {
                p { class: "pms-error", role: "alert", "{line}" }
            }
            if uncertain && uncertain_line.is_none() {
                p { class: "pms-muted", "The connection broke before an answer arrived. Try again sends this same request once — it will not charge twice." }
            }
            if submitting {
                p { class: "pms-muted", "Working…" }
            }
            if done_ok {
                if preview_done {
                    p { class: "pms-ok", "Preview posted the nights due so far. View this stay's folio to see the amount now due." }
                } else {
                    p { class: "pms-ok", "Done — the stay record has been refreshed." }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn RoomList(port: Arc<dyn PmsPort>, holding_slug: String) -> Element {
    let scope = night_scope_key(&holding_slug, &port);
    rsx! {
        RoomListBodyView { key: "{scope}", port: Port(port), holding_slug: holding_slug }
    }
}

#[component]
fn RoomListBodyView(port: Port, holding_slug: String) -> Element {
    RoomListBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn RoomListBody(port: Arc<dyn PmsPort>, holding_slug: String) -> Element {
    let mut d_status = use_signal(|| String::new());
    let mut d_q = use_signal(|| String::new());
    let mut d_building = use_signal(|| String::new());
    let mut d_floor = use_signal(|| String::new());
    let mut d_type = use_signal(|| String::new());
    let mut d_from = use_signal(|| String::new());
    let mut d_to = use_signal(|| String::new());
    let mut applied = use_signal(|| RoomFilter::default());
    let mut form_error = use_signal(|| None::<String>);
    let mut cursor = use_signal(|| None::<String>);
    let stamp_now = night_scope_key(&holding_slug, &port);
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let mut live_pick = use_signal(|| stamp_now.clone());
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let filter = applied.read().clone();
            let cur = cursor.read().clone();
            (Some(stamp), p.list_rooms_in(&filter, cur.as_deref()).await)
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let stamp_rec_now = format!(
        "{}\u{1f}{}",
        stamp_now,
        picked.read().clone().unwrap_or_default()
    );
    if *live_pick.read() != stamp_rec_now {
        live_pick.set(stamp_rec_now.clone());
    }
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let stamp = live_pick.read().clone();
            let want = picked.read().clone();
            match want {
                Some(id) => (Some(stamp), p.get_room(&id).await),
                None => (None, Ok(None)),
            }
        }
    });
    let got = list.read();
    let fresh_list = stamped(&stamp_now, (*got).as_ref());
    let (rows, list_error, next_cursor) = match view(fresh_list) {
        View::Ready(page) => (room_rows(page), None, page.next_cursor.clone()),
        View::Fail(error) => (Vec::new(), Some(error.clone()), None),
        View::Wait => (Vec::new(), None, None),
    };
    let waiting = fresh_list.is_none();
    let is_filtered = !applied.read().is_default();
    let want = picked.read().clone();
    let got_record = record.read();
    let form_message = form_error.read().clone();
    let status_now = d_status.read().clone();
    let q_now = d_q.read().clone();
    let building_now = d_building.read().clone();
    let floor_now = d_floor.read().clone();
    let type_now = d_type.read().clone();
    let from_now = d_from.read().clone();
    let to_now = d_to.read().clone();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let cursor_now = cursor.read().clone();
    let page_now = page_no(cursor_now.as_deref());
    let has_next = next_cursor.is_some();
    let next_now = next_cursor.clone();
    let fresh_record = fresh_record(Some(stamp_rec_now.as_str()), (*got_record).as_ref());
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Rooms", &holding_slug)}
            section { class: "pms-card", aria_label: "Find a room",
                h2 { class: "pms-h2", "Find a room" }
                p { class: "pms-muted", "Filter rooms by dates, cleanliness, building and floor." }
                div { class: "pms-form",
                    label { class: "pms-form-field", for: "pms-room-from",
                        "From"
                        input {
                            id: "pms-room-from",
                            class: "pms-input",
                            r#type: "date",
                            value: "{from_now}",
                            oninput: move |event| d_from.set(event.value()),
                        }
                    }
                    label { class: "pms-form-field", for: "pms-room-to",
                        "To"
                        input {
                            id: "pms-room-to",
                            class: "pms-input",
                            r#type: "date",
                            value: "{to_now}",
                            oninput: move |event| d_to.set(event.value()),
                        }
                    }
                    label { class: "pms-form-field", for: "pms-room-status",
                        "Cleanliness"
                        select {
                            id: "pms-room-status",
                            class: "pms-input",
                            value: "{status_now}",
                            onchange: move |event| d_status.set(event.value()),
                            for status in ROOM_STATUSES {
                                option { key: "{status}", value: "{status}", "{room_status_label(status)}" }
                            }
                        }
                    }
                    label { class: "pms-form-field", for: "pms-room-building",
                        "Building"
                        input {
                            id: "pms-room-building",
                            class: "pms-input",
                            value: "{building_now}",
                            oninput: move |event| d_building.set(event.value()),
                        }
                    }
                    label { class: "pms-form-field", for: "pms-room-floor",
                        "Floor"
                        input {
                            id: "pms-room-floor",
                            class: "pms-input",
                            value: "{floor_now}",
                            oninput: move |event| d_floor.set(event.value()),
                        }
                    }
                    label { class: "pms-form-field", for: "pms-room-type",
                        "Room type"
                        input {
                            id: "pms-room-type",
                            class: "pms-input",
                            value: "{type_now}",
                            oninput: move |event| d_type.set(event.value()),
                        }
                    }
                    label { class: "pms-form-field", for: "pms-room-q",
                        "Search"
                        input {
                            id: "pms-room-q",
                            class: "pms-input",
                            r#type: "search",
                            placeholder: "Room number",
                            value: "{q_now}",
                            oninput: move |event| d_q.set(event.value()),
                        }
                    }
                }
                if let Some(message) = &form_message {
                    p { class: "pms-error", role: "alert", "{message}" }
                }
                div { class: "pms-form-actions",
                    button {
                        class: "pms-btn",
                        onclick: move |_| {
                            match RoomFilter::new(
                                d_status.read().clone(),
                                d_q.read().clone(),
                                d_building.read().clone(),
                                d_floor.read().clone(),
                                opt_text(&d_type.read()),
                                opt_text(&d_from.read()),
                                opt_text(&d_to.read()),
                            ) {
                                Ok(filter) => {
                                    form_error.set(None);
                                    picked.set(None);
                                    cursor.set(None);
                                    applied.set(filter);
                                }
                                Err(error) => form_error.set(Some(error_line(&error))),
                            }
                        },
                        "Show rooms"
                    }
                    if is_filtered || !from_now.is_empty() || !to_now.is_empty() || !q_now.is_empty() || !status_now.is_empty() || !building_now.is_empty() || !floor_now.is_empty() || !type_now.is_empty() {
                        button {
                            class: "pms-btn pms-btn-ghost",
                            onclick: move |_| {
                                d_status.set(String::new());
                                d_q.set(String::new());
                                d_building.set(String::new());
                                d_floor.set(String::new());
                                d_type.set(String::new());
                                d_from.set(String::new());
                                d_to.set(String::new());
                                form_error.set(None);
                                picked.set(None);
                                cursor.set(None);
                                applied.set(RoomFilter::default());
                            },
                            "Clear filters"
                        }
                    }
                }
            }
            section { class: "pms-card", aria_label: "Rooms",
                h2 { class: "pms-h2", "Rooms" }
                if waiting {
                    p { class: "pms-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "pms-empty",
                        if is_filtered {
                            p { class: "pms-empty-title", "No rooms match these filters" }
                            p { class: "pms-muted", "Try another date range or clear the filters." }
                        } else {
                            p { class: "pms-empty-title", "No rooms yet" }
                            p { class: "pms-muted", "New rooms will appear here as soon as they arrive." }
                        }
                    }
                }
                div { class: "pms-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "pms-row pms-row-active" } else { "pms-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "pms-row-title", "{row.title}" }
                                span { class: "pms-row-sub", "{row.sub}" }
                            }
                            span { class: "pms-row-amount", "{row.amount}" }
                        }
                    }
                }
                if !waiting && list_error.is_none() {
                    nav { class: "pms-pager", aria_label: "Rooms pages",
                        button {
                            class: "pms-btn pms-btn-ghost",
                            disabled: cursor_now.is_none(),
                            onclick: move |_| {
                                picked.set(None);
                                let cur = cursor.read().clone();
                                cursor.set(prev_cursor(cur.as_deref()));
                            },
                            "Previous"
                        }
                        span { class: "pms-muted", "Page {page_now}" }
                        button {
                            class: "pms-btn pms-btn-ghost",
                            disabled: !has_next,
                            onclick: move |_| {
                                picked.set(None);
                                cursor.set(next_now.clone());
                            },
                            "Next"
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "pms-card", aria_label: "Room record",
                    h2 { class: "pms-h2", "Room {id}" }
                    match view(fresh_record) {
                        View::Wait => rsx! { p { class: "pms-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(room)) => room_detail(room),
                        View::Ready(None) => not_found("Room not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn RoomRecord(
    port: Arc<dyn PmsPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let scope = format!("{}\u{1f}{id}", night_scope_key(&holding_slug, &port));
    rsx! {
        RoomRecordBodyView { key: "{scope}", port: Port(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn RoomRecordBodyView(port: Port, holding_slug: String, id: String) -> Element {
    RoomRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn RoomRecordBody(
    port: Arc<dyn PmsPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let stamp_now = format!("{}\u{1f}{id}", night_scope_key(&holding_slug, &port));
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let value = if want.is_empty() {
                Ok(None)
            } else {
                p.get_room(&want).await
            };
            (Some(stamp), value)
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Room", &holding_slug)}
            section { class: "pms-card", aria_label: "Room record",
                match view(stamped(&stamp_now, (*got).as_ref())) {
                    View::Wait => rsx! { p { class: "pms-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(room)) => room_detail(room),
                    View::Ready(None) => not_found("Room not found"),
                }
            }
        }
    }
}

pub fn stay_queue_status(queue: &str) -> Option<&'static str> {
    match queue {
        "arrivals" => Some("arrivals"),
        "departures" => Some("departures"),
        _ => None,
    }
}

#[allow(non_snake_case)]
pub fn StayList(port: Arc<dyn PmsPort>, holding_slug: String) -> Element {
    let scope = night_scope_key(&holding_slug, &port);
    rsx! {
        StayListBodyView { key: "{scope}", port: Port(port), holding_slug: holding_slug, initial_status: String::new() }
    }
}

#[allow(non_snake_case)]
pub fn StayListQueued(port: Arc<dyn PmsPort>, holding_slug: String, queue: String) -> Element {
    match stay_queue_status(&queue) {
        Some(status) => {
            let scope = format!("{}\u{1f}{status}", night_scope_key(&holding_slug, &port));
            rsx! {
                StayListBodyView { key: "{scope}", port: Port(port), holding_slug: holding_slug, initial_status: status.to_owned() }
            }
        }
        None => rsx! {
            div { class: "pms-root",
                style { "{CSS}" }
                {head("Front desk stays", &holding_slug)}
                section { class: "pms-card", aria_label: "Front desk stays record",
                    {not_found("Stay queue not found")}
                }
            }
        },
    }
}

#[component]
fn StayListBodyView(port: Port, holding_slug: String, initial_status: String) -> Element {
    StayListBody(port.0, holding_slug, initial_status)
}

#[allow(non_snake_case)]
fn StayListBody(port: Arc<dyn PmsPort>, holding_slug: String, initial_status: String) -> Element {
    let seed = StayFilter::new(initial_status.clone(), String::new(), None, None).unwrap_or_default();
    let mut d_status = use_signal(move || initial_status.clone());
    let mut d_q = use_signal(|| String::new());
    let mut d_from = use_signal(|| String::new());
    let mut d_to = use_signal(|| String::new());
    let mut applied = use_signal(move || seed.clone());
    let mut form_error = use_signal(|| None::<String>);
    let mut cursor = use_signal(|| None::<String>);
    let stamp_now = night_scope_key(&holding_slug, &port);
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let mut live_pick = use_signal(|| stamp_now.clone());
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let filter = applied.read().clone();
            let cur = cursor.read().clone();
            (Some(stamp), p.list_stays_in(&filter, cur.as_deref()).await)
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let stamp_rec_now = format!(
        "{}\u{1f}{}",
        stamp_now,
        picked.read().clone().unwrap_or_default()
    );
    if *live_pick.read() != stamp_rec_now {
        live_pick.set(stamp_rec_now.clone());
    }
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let stamp = live_pick.read().clone();
            let want = picked.read().clone();
            match want {
                Some(id) => (Some(stamp), p.get_stay(&id).await),
                None => (None, Ok(None)),
            }
        }
    });
    let got = list.read();
    let fresh_list = stamped(&stamp_now, (*got).as_ref());
    let (page_data, list_error): (Option<StayPage>, Option<PmsError>) =
        match view(fresh_list) {
            View::Ready(page) => (Some((*page).clone()), None),
            View::Fail(error) => (None, Some(error.clone())),
            View::Wait => (None, None),
        };
    let view_ok = page_data
        .as_ref()
        .map(|page| page.items.is_empty() || can_view_stays(page))
        .unwrap_or(false);
    let denied = !view_ok && page_data.is_some();
    let page_data = if view_ok { page_data } else { None };
    let rows: Vec<Row> = page_data.as_ref().map(stay_rows).unwrap_or_default();
    let next_cursor = page_data.as_ref().and_then(|page| page.next_cursor.clone());
    let waiting = fresh_list.is_none();
    let is_filtered = !applied.read().is_default();
    let want = if view_ok {
        picked.read().clone()
    } else {
        None
    };
    let got_record = record.read();
    let form_message = form_error.read().clone();
    let status_now = d_status.read().clone();
    let q_now = d_q.read().clone();
    let from_now = d_from.read().clone();
    let to_now = d_to.read().clone();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let cursor_now = cursor.read().clone();
    let page_now = page_no(cursor_now.as_deref());
    let has_next = next_cursor.is_some();
    let next_now = next_cursor.clone();
    let refresh_stay = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
    });
    let fresh_record = fresh_record(Some(stamp_rec_now.as_str()), (*got_record).as_ref());
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Reservations & front desk", &holding_slug)}
            if !waiting && !denied {
            section { class: "pms-card", aria_label: "Find a reservation",
                h2 { class: "pms-h2", "Find a reservation" }
                p { class: "pms-muted", "Filter stays by arrival dates and queue, then open a reservation to see its room." }
                div { class: "pms-form",
                    label { class: "pms-form-field", for: "pms-stay-from",
                        "From"
                        input {
                            id: "pms-stay-from",
                            class: "pms-input",
                            r#type: "date",
                            value: "{from_now}",
                            oninput: move |event| d_from.set(event.value()),
                        }
                    }
                    label { class: "pms-form-field", for: "pms-stay-to",
                        "To"
                        input {
                            id: "pms-stay-to",
                            class: "pms-input",
                            r#type: "date",
                            value: "{to_now}",
                            oninput: move |event| d_to.set(event.value()),
                        }
                    }
                    label { class: "pms-form-field", for: "pms-stay-status",
                        "Queue"
                        select {
                            id: "pms-stay-status",
                            class: "pms-input",
                            value: "{status_now}",
                            onchange: move |event| d_status.set(event.value()),
                            for status in STAY_STATUSES {
                                option { key: "{status}", value: "{status}", "{stay_status_label(status)}" }
                            }
                        }
                    }
                    label { class: "pms-form-field", for: "pms-stay-q",
                        "Search"
                        input {
                            id: "pms-stay-q",
                            class: "pms-input",
                            r#type: "search",
                            placeholder: "Guest or stay reference",
                            value: "{q_now}",
                            oninput: move |event| d_q.set(event.value()),
                        }
                    }
                }
                if let Some(message) = &form_message {
                    p { class: "pms-error", role: "alert", "{message}" }
                }
                div { class: "pms-form-actions",
                    button {
                        class: "pms-btn",
                        onclick: move |_| {
                            match StayFilter::new(
                                d_status.read().clone(),
                                d_q.read().clone(),
                                opt_text(&d_from.read()),
                                opt_text(&d_to.read()),
                            ) {
                                Ok(filter) => {
                                    form_error.set(None);
                                    picked.set(None);
                                    cursor.set(None);
                                    applied.set(filter);
                                }
                                Err(error) => form_error.set(Some(error_line(&error))),
                            }
                        },
                        "Show stays"
                    }
                    if is_filtered || !from_now.is_empty() || !to_now.is_empty() || !q_now.is_empty() || !status_now.is_empty() {
                        button {
                            class: "pms-btn pms-btn-ghost",
                            onclick: move |_| {
                                d_status.set(String::new());
                                d_q.set(String::new());
                                d_from.set(String::new());
                                d_to.set(String::new());
                                form_error.set(None);
                                picked.set(None);
                                cursor.set(None);
                                applied.set(StayFilter::default());
                            },
                            "Clear filters"
                        }
                    }
                }
            }
            }
            section { class: "pms-card", aria_label: "Front desk stays",
                h2 { class: "pms-h2", "Front desk stays" }
                if waiting {
                    p { class: "pms-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if denied {
                    {fail_block(&PmsError::Forbidden, retry_list)}
                }
                if !waiting && list_error.is_none() && !denied && rows.is_empty() {
                    div { class: "pms-empty",
                        if is_filtered {
                            p { class: "pms-empty-title", "No stays match these filters" }
                            p { class: "pms-muted", "Try a wider date range, another queue, or clear the filters." }
                        } else {
                            p { class: "pms-empty-title", "No stays yet" }
                            p { class: "pms-muted", "New stays will appear here as soon as they arrive." }
                        }
                    }
                }
                div { class: "pms-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "pms-row pms-row-active" } else { "pms-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "pms-row-title", "{row.title}" }
                                span { class: "pms-row-sub", "{row.sub}" }
                            }
                            span { class: "pms-row-amount", "{row.amount}" }
                        }
                    }
                }
                if !waiting && list_error.is_none() && !denied {
                    nav { class: "pms-pager", aria_label: "Stays pages",
                        button {
                            class: "pms-btn pms-btn-ghost",
                            disabled: cursor_now.is_none(),
                            onclick: move |_| {
                                picked.set(None);
                                let cur = cursor.read().clone();
                                cursor.set(prev_cursor(cur.as_deref()));
                            },
                            "Previous"
                        }
                        span { class: "pms-muted", "Page {page_now}" }
                        button {
                            class: "pms-btn pms-btn-ghost",
                            disabled: !has_next,
                            onclick: move |_| {
                                picked.set(None);
                                cursor.set(next_now.clone());
                            },
                            "Next"
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "pms-card", aria_label: "Stay record",
                    h2 { class: "pms-h2", "Stay {id}" }
                    match view(fresh_record) {
                        View::Wait => rsx! { p { class: "pms-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(stay)) => rsx! {
                            {stay_detail(stay)}
                            StayWithRoomView { port: Port(port.clone()), holding_slug: holding_slug.clone(), stay: stay.clone() }
                            StayFolioView { port: Port(port.clone()), holding_slug: holding_slug.clone(), stay: stay.clone() }
                            StayActionsView { port: Port(port.clone()), holding_slug: holding_slug.clone(), stay: stay.clone(), done: refresh_stay }
                        },
                        View::Ready(None) => not_found("Stay not found"),
                    }
                }
            }
        }
    }
}

pub fn pinned_stay(want: &str, stay: Stay) -> Result<Stay, PmsError> {
    if !want.is_empty() && stay.id == want {
        Ok(stay)
    } else {
        Err(PmsError::Unavailable(
            "mismatched stay id in PMS response".to_owned(),
        ))
    }
}

pub fn pms_record_section_ok(section: &str) -> bool {
    section.is_empty() || section == "overview"
}

#[allow(non_snake_case)]
pub fn StayRecord(
    port: Arc<dyn PmsPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let scope = format!("{}\u{1f}{id}", night_scope_key(&holding_slug, &port));
    rsx! {
        StayRecordBodyView { key: "{scope}", port: Port(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn StayRecordBodyView(port: Port, holding_slug: String, id: String) -> Element {
    StayRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn StayRecordBody(
    port: Arc<dyn PmsPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let stamp_now = format!("{}\u{1f}{id}", night_scope_key(&holding_slug, &port));
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let stamp = live_stamp.read().clone();
            if want.is_empty() {
                return (None, Ok(None));
            }
            let value = match p.get_stay(&want).await {
                Ok(Some(stay)) => pinned_stay(&want, stay).map(Some),
                other => other,
            };
            (Some(stamp), value)
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.clear();
        r.restart();
    });
    let refresh_stay = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let fresh = fresh_record(Some(stamp_now.as_str()), (*got).as_ref());
    let body: Element = if id.is_empty() {
        not_found("Stay not found")
    } else {
        match view(fresh) {
            View::Wait => rsx! { p { class: "pms-muted", "Loading…" } },
            View::Fail(error) => fail_block(error, retry),
            View::Ready(Some(stay)) => rsx! {
                {stay_detail(stay)}
                StayWithRoomView { port: Port(port.clone()), holding_slug: holding_slug.clone(), stay: stay.clone() }
                StayFolioView { port: Port(port.clone()), holding_slug: holding_slug.clone(), stay: stay.clone() }
                StayActionsView { port: Port(port.clone()), holding_slug: holding_slug.clone(), stay: stay.clone(), done: refresh_stay }
            },
            View::Ready(None) => not_found("Stay not found"),
        }
    };
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Stay", &holding_slug)}
            section { class: "pms-card", aria_label: "Stay record",
                {body}
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PmsRecordSection(
    port: Arc<dyn PmsPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if pms_record_section_ok(&section) {
        rsx! {
            { StayRecord(port, holding_slug, id) }
        }
    } else {
        rsx! {
            div { class: "pms-root",
                style { "{CSS}" }
                {head("Stay", &holding_slug)}
                section { class: "pms-card", aria_label: "Stay record",
                    {not_found("Stay not found")}
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoomsRecordTarget {
    Room,
    Entry,
    HotelSources,
    HotelRecord,
}

pub fn rooms_record_target(kind: &str) -> Option<RoomsRecordTarget> {
    match kind {
        "pms_record" => Some(RoomsRecordTarget::Room),
        "pms_entry" => Some(RoomsRecordTarget::Entry),
        "pms_hotel_sources" => Some(RoomsRecordTarget::HotelSources),
        "pms_hotel_record" => Some(RoomsRecordTarget::HotelRecord),
        _ => None,
    }
}

pub fn rooms_record_section_ok(section: &str) -> bool {
    section == "overview"
}

pub fn rooms_record_labels(kind: &str) -> (&'static str, &'static str) {
    match rooms_record_target(kind) {
        Some(RoomsRecordTarget::HotelSources) => ("Hotel sources", "Hotel sources not found"),
        Some(RoomsRecordTarget::HotelRecord) => ("Hotel setup", "Hotel not found"),
        Some(RoomsRecordTarget::Entry) => ("Guest account entry", "Entry not found"),
        _ => ("Room", "Room not found"),
    }
}

pub fn pinned_entry(want: &str, entry: Entry) -> Result<Entry, PmsError> {
    if !want.is_empty() && entry.id == want {
        Ok(entry)
    } else {
        Err(PmsError::Unavailable(
            "mismatched entry id in PMS response".to_owned(),
        ))
    }
}

fn entry_detail(entry: &Entry) -> Element {
    rsx! {
        dl { class: "pms-fields",
            div { class: "pms-field", dt { "Date" } dd { "{entry.date}" } }
            div { class: "pms-field", dt { "Kind" } dd { "{entry.kind}" } }
            div { class: "pms-field", dt { "Description" } dd { "{entry.description}" } }
            div { class: "pms-field", dt { "Reference" } dd { "{entry.reference}" } }
            div { class: "pms-field", dt { "Method" } dd { "{entry.method}" } }
            if !entry.original_id.trim().is_empty() {
                div { class: "pms-field", dt { "Original entry" } dd { "{entry.original_id}" } }
            }
            div { class: "pms-field", dt { "Net" } dd { "{money(entry.net_minor, &entry.currency)}" } }
            div { class: "pms-field", dt { "Service" } dd { "{money(entry.service_minor, &entry.currency)}" } }
            div { class: "pms-field", dt { "Tax" } dd { "{money(entry.tax_minor, &entry.currency)}" } }
            div { class: "pms-field", dt { "Total" } dd { "{money(entry.total_minor, &entry.currency)}" } }
        }
    }
}

#[allow(non_snake_case)]
pub fn EntryRecord(port: Arc<dyn PmsPort>, holding_slug: String, id: String) -> Element {
    let scope = format!("{}\u{1f}{id}", night_scope_key(&holding_slug, &port));
    rsx! {
        EntryRecordBodyView { key: "{scope}", port: Port(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn EntryRecordBodyView(port: Port, holding_slug: String, id: String) -> Element {
    EntryRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn EntryRecordBody(port: Arc<dyn PmsPort>, holding_slug: String, id: String) -> Element {
    let stamp_now = format!("{}\u{1f}{id}", night_scope_key(&holding_slug, &port));
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let stamp = live_stamp.read().clone();
            if want.is_empty() {
                return (None, Ok(None));
            }
            let value = match p.get_entry(&want).await {
                Ok(Some(entry)) => pinned_entry(&want, entry).map(Some),
                other => other,
            };
            (Some(stamp), value)
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.clear();
        r.restart();
    });
    let fresh = fresh_record(Some(stamp_now.as_str()), (*got).as_ref());
    let body: Element = if id.is_empty() {
        not_found("Entry not found")
    } else {
        match view(fresh) {
            View::Wait => rsx! { p { class: "pms-muted", "Loading…" } },
            View::Fail(error) => fail_block(error, retry),
            View::Ready(Some(entry)) => entry_detail(entry),
            View::Ready(None) => not_found("Entry not found"),
        }
    };
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Guest account entry", &holding_slug)}
            section { class: "pms-card", aria_label: "Guest account entry record",
                {body}
            }
        }
    }
}

pub fn front_desk_entry_record_ok(kind: &str, section: &str) -> bool {
    kind == "pms_entry" && section == "overview"
}

pub fn front_desk_stay_record_ok(kind: &str, section: &str) -> bool {
    kind == "pms_record" && section == "overview"
}

pub fn front_desk_entry_labels(kind: &str) -> (&'static str, &'static str) {
    match kind {
        "pms_record" => ("Stay", "Stay not found"),
        "pms_entry" => ("Guest account entry", "Entry not found"),
        _ => ("Front desk record", "Record not found"),
    }
}

#[allow(non_snake_case)]
pub fn FrontDeskRecordSection(
    port: Arc<dyn PmsPort>,
    holding_slug: String,
    id: String,
    record_kind: String,
    section: String,
) -> Element {
    let (fallback_title, fallback_label) = front_desk_entry_labels(&record_kind);
    let fallback_aria = format!("{fallback_title} record");
    if front_desk_stay_record_ok(&record_kind, &section) {
        rsx! {
            { FrontDeskStayRecord(port, holding_slug, id) }
        }
    } else if front_desk_entry_record_ok(&record_kind, &section) {
        rsx! {
            { FrontDeskEntryRecord(port, holding_slug, id) }
        }
    } else {
        rsx! {
            div { class: "pms-root",
                style { "{CSS}" }
                {head(fallback_title, &holding_slug)}
                section { class: "pms-card", aria_label: "{fallback_aria}",
                    {not_found(fallback_label)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn FrontDeskStayRecord(port: Arc<dyn PmsPort>, holding_slug: String, id: String) -> Element {
    let scope = format!("{}\u{1f}{id}", night_scope_key(&holding_slug, &port));
    rsx! {
        FrontDeskStayRecordBodyView { key: "{scope}", port: Port(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn FrontDeskStayRecordBodyView(port: Port, holding_slug: String, id: String) -> Element {
    FrontDeskStayRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn FrontDeskStayRecordBody(
    port: Arc<dyn PmsPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let stamp_now = format!("{}\u{1f}{id}", night_scope_key(&holding_slug, &port));
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let stamp = live_stamp.read().clone();
            if want.is_empty() {
                return (None, Ok(None));
            }
            let value = match p
                .get_front_desk_record("pms", "pms_record", "overview", &want, "", "", "", 0)
                .await
            {
                Ok(Some(FrontDeskRecord::Stay(stay))) => pinned_stay(&want, stay).map(Some),
                Ok(Some(_)) => Err(PmsError::Unavailable(
                    "mismatched front desk record in PMS response".to_owned(),
                )),
                Ok(None) => Ok(None),
                Err(error) => Err(error),
            };
            (Some(stamp), value)
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.clear();
        r.restart();
    });
    let refresh_stay = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let fresh = fresh_record(Some(stamp_now.as_str()), (*got).as_ref());
    let body: Element = if id.is_empty() {
        not_found("Stay not found")
    } else {
        match view(fresh) {
            View::Wait => rsx! { p { class: "pms-muted", "Loading…" } },
            View::Fail(error) => fail_block(error, retry),
            View::Ready(Some(stay)) => rsx! {
                {stay_detail(stay)}
                StayWithRoomView { port: Port(port.clone()), holding_slug: holding_slug.clone(), stay: stay.clone() }
                StayFolioView { port: Port(port.clone()), holding_slug: holding_slug.clone(), stay: stay.clone() }
                StayActionsView { port: Port(port.clone()), holding_slug: holding_slug.clone(), stay: stay.clone(), done: refresh_stay }
            },
            View::Ready(None) => not_found("Stay not found"),
        }
    };
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Stay", &holding_slug)}
            section { class: "pms-card", aria_label: "Stay record",
                {body}
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn FrontDeskEntryRecord(port: Arc<dyn PmsPort>, holding_slug: String, id: String) -> Element {
    let scope = format!("{}\u{1f}{id}", night_scope_key(&holding_slug, &port));
    rsx! {
        FrontDeskEntryRecordBodyView { key: "{scope}", port: Port(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn FrontDeskEntryRecordBodyView(port: Port, holding_slug: String, id: String) -> Element {
    FrontDeskEntryRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn FrontDeskEntryRecordBody(port: Arc<dyn PmsPort>, holding_slug: String, id: String) -> Element {
    let stamp_now = format!("{}\u{1f}{id}", night_scope_key(&holding_slug, &port));
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let stamp = live_stamp.read().clone();
            if want.is_empty() {
                return (None, Ok(None));
            }
            let value = match p
                .get_front_desk_record("pms", "pms_entry", "overview", &want, "", "", "", 0)
                .await
            {
                Ok(Some(FrontDeskRecord::Entry(entry))) => pinned_entry(&want, entry).map(Some),
                Ok(Some(_)) => Err(PmsError::Unavailable(
                    "mismatched front desk record in PMS response".to_owned(),
                )),
                Ok(None) => Ok(None),
                Err(error) => Err(error),
            };
            (Some(stamp), value)
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.clear();
        r.restart();
    });
    let fresh = fresh_record(Some(stamp_now.as_str()), (*got).as_ref());
    let body: Element = if id.is_empty() {
        not_found("Entry not found")
    } else {
        match view(fresh) {
            View::Wait => rsx! { p { class: "pms-muted", "Loading…" } },
            View::Fail(error) => fail_block(error, retry),
            View::Ready(Some(entry)) => entry_detail(entry),
            View::Ready(None) => not_found("Entry not found"),
        }
    };
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Guest account entry", &holding_slug)}
            section { class: "pms-card", aria_label: "Guest account entry record",
                {body}
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn RoomsRecordSection(
    port: Arc<dyn PmsPort>,
    holding_slug: String,
    id: String,
    record_kind: String,
    section: String,
) -> Element {
    let target = if rooms_record_section_ok(&section) {
        rooms_record_target(&record_kind)
    } else {
        None
    };
    let target = match target {
        Some(RoomsRecordTarget::HotelSources) if id.is_empty() => None,
        other => other,
    };
    let (fallback_title, fallback_label) = rooms_record_labels(&record_kind);
    let fallback_aria = format!("{fallback_title} record");
    let body = match target {
        Some(RoomsRecordTarget::Room) => rsx! { { RoomRecord(port, holding_slug, id) } },
        Some(RoomsRecordTarget::Entry) => rsx! { { EntryRecord(port, holding_slug, id) } },
        Some(RoomsRecordTarget::HotelSources) => rsx! { { RoomList(port, holding_slug) } },
        Some(RoomsRecordTarget::HotelRecord) => rsx! { { HotelSetupRecord(port, holding_slug, id) } },
        None => rsx! {
            div { class: "pms-root",
                style { "{CSS}" }
                {head(fallback_title, &holding_slug)}
                section { class: "pms-card", aria_label: "{fallback_aria}",
                    {not_found(fallback_label)}
                }
            }
        },
    };
    rsx! { {body} }
}

#[allow(non_snake_case)]
fn TaskCreateForm(
    port: Arc<dyn PmsPort>,
    rooms: Vec<Room>,
    business_date: String,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let mut d_room = use_signal(String::new);
    let mut d_kind = use_signal(|| "arrival".to_owned());
    let mut d_date = use_signal(String::new);
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let room_now = d_room.read().clone();
    let kind_now = d_kind.read().clone();
    let date_now = d_date.read().clone();
    let eligible: Vec<Room> = rooms.iter().filter(|room| room.active).cloned().collect();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Create housekeeping task" }
            if !allowed {
                p { class: "pms-muted", "Creating tasks needs the housekeeping permission in this workspace." }
            }
            if allowed && eligible.is_empty() {
                p { class: "pms-muted", "No active room is available to choose right now." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "pms-task-room",
                    "Room"
                    select {
                        id: "pms-task-room",
                        class: "pms-input",
                        value: "{room_now}",
                        disabled: state.locked || !allowed,
                        onchange: move |event| d_room.set(event.value()),
                        option { key: "pms-task-room-none", value: "", "Choose a room" }
                        for room in eligible.clone() {
                            option { key: "{room.id}", value: "{room.id}", "{room.number} · {room.type_id}" }
                        }
                    }
                }
                label { class: "pms-form-field", for: "pms-task-kind",
                    "Task type"
                    select {
                        id: "pms-task-kind",
                        class: "pms-input",
                        value: "{kind_now}",
                        disabled: state.locked || !allowed,
                        onchange: move |event| d_kind.set(event.value()),
                        for kind in crate::port::TASK_KINDS {
                            option { key: "{kind}", value: "{kind}", "{task_kind_label(kind)}" }
                        }
                    }
                }
                label { class: "pms-form-field", for: "pms-task-date",
                    "Work date"
                    input {
                        id: "pms-task-date",
                        class: "pms-input",
                        r#type: "date",
                        value: "{date_now}",
                        disabled: state.locked || !allowed,
                        oninput: move |event| d_date.set(event.value()),
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: state.submitting || state.uncertain || !allowed || eligible.is_empty(),
                    onclick: move |_| {
                        let room_id = d_room.read().trim().to_owned();
                        let mut date = d_date.read().trim().to_owned();
                        if date.is_empty() {
                            date = business_date.clone();
                        }
                        if room_id.is_empty() {
                            sub.validation.set(Some("Choose a room first.".to_owned()));
                        } else if crate::port::parse_day(&date).is_none() {
                            sub.validation.set(Some("Choose a valid work date.".to_owned()));
                        } else {
                            sub.queue.call((room_id.clone(), SectionAction::TaskCreate {
                                room_id,
                                kind: d_kind.read().clone(),
                                date,
                            }));
                        }
                    },
                    if state.submitting { "Working…" } else { "Create task" }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn RoomSaveForm(
    port: Arc<dyn PmsPort>,
    existing: Option<Room>,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let mut d_number = use_signal(|| {
        existing
            .as_ref()
            .map(|room| room.number.clone())
            .unwrap_or_default()
    });
    let mut d_type = use_signal(|| {
        existing
            .as_ref()
            .map(|room| room.type_id.clone())
            .unwrap_or_default()
    });
    let mut d_building = use_signal(|| {
        existing
            .as_ref()
            .map(|room| room.building.clone())
            .unwrap_or_default()
    });
    let mut d_floor = use_signal(|| {
        existing
            .as_ref()
            .map(|room| room.floor.clone())
            .unwrap_or_default()
    });
    let mut d_active = use_signal(|| existing.as_ref().map(|room| room.active).unwrap_or(true));
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let number_now = d_number.read().clone();
    let type_now = d_type.read().clone();
    let building_now = d_building.read().clone();
    let floor_now = d_floor.read().clone();
    let active_now = *d_active.read();
    let existing_id = existing.as_ref().map(|room| room.id.clone());
    let is_edit = existing_id.is_some();
    let id_prefix = if is_edit { "pms-room-edit" } else { "pms-room-new" };
    let id_number = format!("{id_prefix}-number");
    let id_type = format!("{id_prefix}-type-id");
    let id_building = format!("{id_prefix}-building");
    let id_floor = format!("{id_prefix}-floor");
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", if is_edit { "Save room" } else { "Add room" } }
            if !allowed {
                p { class: "pms-muted", "Saving rooms needs the configure permission in this workspace." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "{id_number}",
                    "Room number"
                    input {
                        id: "{id_number}",
                        class: "pms-input",
                        r#type: "text",
                        value: "{number_now}",
                        disabled: state.locked || !allowed,
                        oninput: move |event| d_number.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "{id_type}",
                    "Room type ID"
                    input {
                        id: "{id_type}",
                        class: "pms-input",
                        r#type: "text",
                        value: "{type_now}",
                        disabled: state.locked || !allowed,
                        oninput: move |event| d_type.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "{id_building}",
                    "Building"
                    input {
                        id: "{id_building}",
                        class: "pms-input",
                        r#type: "text",
                        value: "{building_now}",
                        disabled: state.locked || !allowed,
                        oninput: move |event| d_building.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "{id_floor}",
                    "Floor"
                    input {
                        id: "{id_floor}",
                        class: "pms-input",
                        r#type: "text",
                        value: "{floor_now}",
                        disabled: state.locked || !allowed,
                        oninput: move |event| d_floor.set(event.value()),
                    }
                }
                label { class: "pms-check",
                    input {
                        r#type: "checkbox",
                        checked: active_now,
                        disabled: state.locked || !allowed,
                        onchange: move |event| d_active.set(event.checked()),
                    }
                    " Active"
                }
                button {
                    class: "pms-btn",
                    disabled: state.submitting || state.uncertain || !allowed,
                    onclick: move |_| {
                        let number = d_number.read().trim().to_owned();
                        let type_id = d_type.read().trim().to_owned();
                        if number.is_empty() || number.chars().count() > 2000 {
                            sub.validation.set(Some("Enter the room number (up to 2000 characters).".to_owned()));
                        } else if type_id.is_empty() || type_id.chars().count() > 128 {
                            sub.validation.set(Some("Enter the room type ID for this room.".to_owned()));
                        } else if d_building.read().trim().chars().count() > 2000 {
                            sub.validation.set(Some("Building is too long (up to 2000 characters).".to_owned()));
                        } else if d_floor.read().trim().chars().count() > 2000 {
                            sub.validation.set(Some("Floor is too long (up to 2000 characters).".to_owned()));
                        } else {
                            sub.queue.call((existing_id.clone().unwrap_or_default(), SectionAction::RoomSave {
                                id: existing_id.clone(),
                                number,
                                type_id,
                                building: d_building.read().clone(),
                                floor: d_floor.read().clone(),
                                active: *d_active.read(),
                            }));
                        }
                    },
                    if state.submitting { "Working…" } else if is_edit { "Save room" } else { "Add room" }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn RoomPanel(
    port: Arc<dyn PmsPort>,
    rooms: Vec<Room>,
    permissions: Vec<String>,
    property_state: String,
    done: Callback<()>,
) -> Element {
    let mut picked = use_signal(|| None::<String>);
    let mut sub = use_section_submit(port.clone());
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let dnd_ok = can_room_dnd(&permissions, &property_state);
    let observe_ok = can_room_observe(&permissions, &property_state);
    let save_ok = can_room_save(&permissions, &property_state);
    let want = picked.read().clone();
    let picked_room = want
        .as_ref()
        .and_then(|id| rooms.iter().find(|room| &room.id == id).cloned());
    let room_rows: Vec<(Room, String)> = rooms
        .iter()
        .map(|room| {
            (
                room.clone(),
                if room.dnd {
                    "Do not disturb".to_owned()
                } else {
                    String::new()
                },
            )
        })
        .collect();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Rooms" }
            if rooms.is_empty() {
                p { class: "pms-muted", "No rooms are loaded right now." }
            }
            if !dnd_ok && !observe_ok {
                p { class: "pms-muted", "Do-not-disturb and occupancy reports need the housekeeping permission while the hotel day is open." }
            }
            div { class: "pms-rows",
                for (room, badge) in room_rows.clone() {
                    div { key: "{room.id}", class: "pms-row",
                        span {
                            span { class: "pms-row-title", "Room {room.number}" }
                            span { class: "pms-row-sub", "{room.cleanliness} · {room.type_id}" }
                        }
                        span { class: "pms-row-amount", "{badge}" }
                        if dnd_ok {
                            button {
                                class: "pms-btn pms-btn-ghost",
                                disabled: state.submitting || state.uncertain,
                                onclick: {
                                    let room_id = room.id.clone();
                                    let next = !room.dnd;
                                    move |_| sub.queue.call((room_id.clone(), SectionAction::RoomDnd {
                                        room_id: room_id.clone(),
                                        dnd: next,
                                    }))
                                },
                                if room.dnd { "Clear do-not-disturb" } else { "Turn on do-not-disturb" }
                            }
                        }
                        if observe_ok {
                            button {
                                class: "pms-btn pms-btn-ghost",
                                disabled: state.submitting || state.uncertain,
                                onclick: {
                                    let room_id = room.id.clone();
                                    move |_| sub.queue.call((room_id.clone(), SectionAction::RoomObserve {
                                        room_id: room_id.clone(),
                                        occupied: true,
                                    }))
                                },
                                "Looks occupied"
                            }
                            button {
                                class: "pms-btn pms-btn-ghost",
                                disabled: state.submitting || state.uncertain,
                                onclick: {
                                    let room_id = room.id.clone();
                                    move |_| sub.queue.call((room_id.clone(), SectionAction::RoomObserve {
                                        room_id: room_id.clone(),
                                        occupied: false,
                                    }))
                                },
                                "Looks vacant"
                            }
                        }
                        button {
                            class: "pms-btn pms-btn-ghost",
                            aria_pressed: if want.as_ref() == Some(&room.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(room.id.clone())),
                            "Edit room"
                        }
                    }
                }
            }
            if let Some(room) = &picked_room {
                div { key: "edit-{room.id}",
                    {RoomSaveForm(port.clone(), Some(room.clone()), save_ok, done)}
                }
            }
            {RoomSaveForm(port.clone(), None, save_ok, done)}
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn TaskActions(
    port: Arc<dyn PmsPort>,
    task: Task,
    staff: Vec<StaffOption>,
    user_id: String,
    permissions: Vec<String>,
    done: Callback<()>,
) -> Element {
    let mut d_assignee = use_signal(String::new);
    let mut d_priority = use_signal(|| "normal".to_owned());
    let mut d_notes = use_signal(String::new);
    let mut d_checked = use_signal(Vec::<String>::new);
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let hk_ok = can_housekeeping(&permissions);
    let inspect_ok = can_inspect(&permissions);
    let assign_ok = inspect_ok && can_task_assign(&task.state);
    let start_ok = hk_ok && can_task_start(&task.state);
    let complete_ok = hk_ok && can_task_complete(&task.state);
    let inspect_gate = can_task_inspect(&task.state, &task.completed_by, &user_id);
    let inspect_ok = inspect_ok && inspect_gate;
    let assignee_now = d_assignee.read().clone();
    let priority_now = d_priority.read().clone();
    let notes_now = d_notes.read().clone();
    let checked_now = d_checked.read().clone();
    let task_id = task.id.clone();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Housekeeping actions" }
            if assign_ok {
                div { class: "pms-action-form",
                    label { class: "pms-form-field", for: "pms-task-assignee",
                        "Staff member"
                        select {
                            id: "pms-task-assignee",
                            class: "pms-input",
                            value: "{assignee_now}",
                            disabled: state.locked || staff.is_empty(),
                            onchange: move |event| d_assignee.set(event.value()),
                            option { key: "pms-task-assignee-none", value: "", "Choose a staff member" }
                            for member in staff.clone() {
                                option { key: "{member.id}", value: "{member.id}", "{member.name}" }
                            }
                        }
                    }
                    label { class: "pms-form-field", for: "pms-task-priority",
                        "Priority"
                        select {
                            id: "pms-task-priority",
                            class: "pms-input",
                            value: "{priority_now}",
                            disabled: state.locked,
                            onchange: move |event| d_priority.set(event.value()),
                            for priority in crate::port::TASK_PRIORITIES {
                                option { key: "{priority}", value: "{priority}", "{priority}" }
                            }
                        }
                    }
                    button {
                        class: "pms-btn pms-btn-ghost",
                        disabled: state.submitting || state.uncertain || staff.is_empty(),
                        onclick: {
                            let task_id = task_id.clone();
                            move |_| {
                                let assignee_id = d_assignee.read().trim().to_owned();
                                if assignee_id.is_empty() {
                                    sub.validation.set(Some("Choose a staff member first.".to_owned()));
                                } else {
                                    sub.queue.call((task_id.clone(), SectionAction::TaskAssign {
                                        task_id: task_id.clone(),
                                        assignee_id,
                                        priority: d_priority.read().clone(),
                                    }));
                                }
                            }
                        },
                        if state.submitting { "Working…" } else { "Assign task" }
                    }
                }
            }
            if start_ok {
                button {
                    class: "pms-btn pms-btn-ghost",
                    disabled: state.submitting || state.uncertain,
                    onclick: {
                        let task_id = task_id.clone();
                        move |_| sub.queue.call((task_id.clone(), SectionAction::TaskStart {
                            task_id: task_id.clone(),
                            checked: Vec::new(),
                            notes: String::new(),
                        }))
                    },
                    if state.submitting { "Working…" } else { "Start task" }
                }
            }
            if complete_ok {
                div { class: "pms-action-form",
                    if !task.checklist.is_empty() {
                        p { class: "pms-muted", "Check every item before marking this task complete." }
                        for item in task.checklist.clone() {
                            label { key: "chk-{item}", class: "pms-check",
                                input {
                                    r#type: "checkbox",
                                    checked: checked_now.contains(&item),
                                    disabled: state.locked,
                                    onchange: move |event| {
                                        let mut list = d_checked.read().clone();
                                        if event.checked() {
                                            if !list.contains(&item) { list.push(item.clone()); }
                                        } else {
                                            list.retain(|entry| entry != &item);
                                        }
                                        d_checked.set(list);
                                    },
                                }
                                " {item}"
                            }
                        }
                    }
                    label { class: "pms-form-field", for: "pms-task-notes",
                        "Notes (optional)"
                        textarea {
                            id: "pms-task-notes",
                            class: "pms-input",
                            value: "{notes_now}",
                            disabled: state.locked,
                            oninput: move |event| d_notes.set(event.value()),
                        }
                    }
                    button {
                        class: "pms-btn",
                        disabled: state.submitting || state.uncertain,
                        onclick: {
                            let task_id = task_id.clone();
                            let checklist = task.checklist.clone();
                            move |_| {
                                let checked = d_checked.read().clone();
                                if !checklist.is_empty() && checklist.iter().any(|item| !checked.contains(item)) {
                                    sub.validation.set(Some("Check every checklist item before completing this task.".to_owned()));
                                } else {
                                    sub.queue.call((task_id.clone(), SectionAction::TaskComplete {
                                        task_id: task_id.clone(),
                                        checked,
                                        notes: d_notes.read().trim().to_owned(),
                                    }));
                                }
                            }
                        },
                        if state.submitting { "Working…" } else { "Mark task complete" }
                    }
                }
            }
            if inspect_ok {
                button {
                    class: "pms-btn",
                    disabled: state.submitting || state.uncertain,
                    onclick: {
                        let task_id = task_id.clone();
                        move |_| sub.queue.call((task_id.clone(), SectionAction::TaskInspect { task_id: task_id.clone() }))
                    },
                    if state.submitting { "Working…" } else { "Inspect task" }
                }
            }
            if !inspect_ok && task.state == "clean" && !inspect_gate && can_inspect(&permissions) {
                p { class: "pms-muted", "Ready for review. Another staff member must inspect this room." }
            }
            if !assign_ok && !start_ok && !complete_ok && !inspect_ok {
                p { class: "pms-muted", "No housekeeping action is available for this task state and role." }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn MaintenancePanel(
    port: Arc<dyn PmsPort>,
    rooms: Vec<Room>,
    blocks: Vec<MaintenanceBlock>,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let mut d_room = use_signal(String::new);
    let mut d_from = use_signal(String::new);
    let mut d_to = use_signal(String::new);
    let mut d_reason = use_signal(String::new);
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let active = active_maintenance(&blocks);
    let eligible: Vec<Room> = rooms.iter().filter(|room| room.active).cloned().collect();
    let room_now = d_room.read().clone();
    let from_now = d_from.read().clone();
    let to_now = d_to.read().clone();
    let reason_now = d_reason.read().clone();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Rooms under maintenance" }
            if active.is_empty() {
                p { class: "pms-muted", "No room is under maintenance." }
            }
            for block in active.clone() {
                dl { key: "{block.id}", class: "pms-fields",
                    div { class: "pms-field",
                        dt { "Room" }
                        dd { "{room_label(&rooms, &block.room_id)}" }
                    }
                    if !block.name.trim().is_empty() {
                        div { class: "pms-field", dt { "Work" } dd { "{block.name}" } }
                    }
                    div { class: "pms-field", dt { "Period" } dd { "{block.from} → {block.to}" } }
                }
                if allowed {
                    button {
                        class: "pms-btn pms-btn-ghost",
                        disabled: state.submitting || state.uncertain,
                        onclick: {
                            let block_id = block.id.clone();
                            move |_| sub.queue.call((block_id.clone(), SectionAction::MaintenanceClose { block_id: block_id.clone() }))
                        },
                        if state.submitting { "Working…" } else { "Reopen room after inspection" }
                    }
                }
            }
            if allowed {
                div { class: "pms-action-form",
                    label { class: "pms-form-field", for: "pms-maint-room",
                        "Room"
                        select {
                            id: "pms-maint-room",
                            class: "pms-input",
                            value: "{room_now}",
                            disabled: state.locked || eligible.is_empty(),
                            onchange: move |event| d_room.set(event.value()),
                            option { key: "pms-maint-room-none", value: "", "Choose a room" }
                            for room in eligible.clone() {
                                option { key: "{room.id}", value: "{room.id}", "{room.number} · {room.type_id}" }
                            }
                        }
                    }
                    label { class: "pms-form-field", for: "pms-maint-from",
                        "From"
                        input {
                            id: "pms-maint-from",
                            class: "pms-input",
                            r#type: "date",
                            value: "{from_now}",
                            disabled: state.locked,
                            oninput: move |event| d_from.set(event.value()),
                        }
                    }
                    label { class: "pms-form-field", for: "pms-maint-to",
                        "To"
                        input {
                            id: "pms-maint-to",
                            class: "pms-input",
                            r#type: "date",
                            value: "{to_now}",
                            disabled: state.locked,
                            oninput: move |event| d_to.set(event.value()),
                        }
                    }
                    label { class: "pms-form-field", for: "pms-maint-reason",
                        "Reason"
                        textarea {
                            id: "pms-maint-reason",
                            class: "pms-input",
                            value: "{reason_now}",
                            disabled: state.locked,
                            oninput: move |event| d_reason.set(event.value()),
                        }
                    }
                    button {
                        class: "pms-btn pms-btn-ghost",
                        disabled: state.submitting || state.uncertain || eligible.is_empty(),
                        onclick: move |_| {
                            let room_id = d_room.read().trim().to_owned();
                            let from = d_from.read().trim().to_owned();
                            let to = d_to.read().trim().to_owned();
                            let reason = d_reason.read().trim().to_owned();
                            if room_id.is_empty() {
                                sub.validation.set(Some("Choose a room first.".to_owned()));
                            } else if crate::port::parse_day(&from).is_none() || crate::port::parse_day(&to).is_none() {
                                sub.validation.set(Some("Choose valid maintenance dates.".to_owned()));
                            } else if reason.is_empty() || reason.chars().count() > 2000 {
                                sub.validation.set(Some("Give a maintenance reason (up to 2000 characters).".to_owned()));
                            } else {
                                sub.queue.call((room_id.clone(), SectionAction::MaintenanceOpen { room_id, from, to, reason }));
                            }
                        },
                        if state.submitting { "Working…" } else { "Open maintenance" }
                    }
                }
            }
            if !allowed {
                p { class: "pms-muted", "Maintenance actions need the maintenance permission in this workspace." }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
pub fn Housekeeping(port: Arc<dyn PmsPort>, holding_slug: String) -> Element {
    let scope = night_scope_key(&holding_slug, &port);
    rsx! {
        HousekeepingBodyView { key: "{scope}", port: Port(port), holding_slug: holding_slug }
    }
}

#[component]
fn HousekeepingBodyView(port: Port, holding_slug: String) -> Element {
    HousekeepingBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn HousekeepingBody(port: Arc<dyn PmsPort>, holding_slug: String) -> Element {
    let mut d_status = use_signal(String::new);
    let mut d_q = use_signal(String::new);
    let mut d_building = use_signal(String::new);
    let mut d_floor = use_signal(String::new);
    let mut d_from = use_signal(String::new);
    let mut d_to = use_signal(String::new);
    let mut d_task_state = use_signal(String::new);
    let mut d_assignee = use_signal(String::new);
    let mut applied = use_signal(|| RoomFilter::default());
    let mut form_error = use_signal(|| None::<String>);
    let mut cursor = use_signal(|| None::<String>);
    let stamp_now = night_scope_key(&holding_slug, &port);
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let mut live_pick = use_signal(|| stamp_now.clone());
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let filter = applied.read().clone();
            let cur = cursor.read().clone();
            (Some(stamp), p.list_tasks_in(&filter, cur.as_deref()).await)
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let stamp_rec_now = format!(
        "{}\u{1f}{}",
        stamp_now,
        picked.read().clone().unwrap_or_default()
    );
    if *live_pick.read() != stamp_rec_now {
        live_pick.set(stamp_rec_now.clone());
    }
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let stamp = live_pick.read().clone();
            let want = picked.read().clone();
            match want {
                Some(id) => {
                    let value = match p.get_task(&id).await {
                        Ok(Some(task)) => pinned_task(&id, task).map(Some),
                        other => other,
                    };
                    (Some(stamp), value)
                }
                None => (None, Ok(None)),
            }
        }
    });
    let got = list.read();
    let fresh_list = stamped(&stamp_now, (*got).as_ref());
    let (page_data, list_error): (Option<HousekeepingPage>, Option<PmsError>) =
        match view(fresh_list) {
            View::Ready(page) => (Some((*page).clone()), None),
            View::Fail(error) => (None, Some(error.clone())),
            View::Wait => (None, None),
        };
    let view_ok = page_data
        .as_ref()
        .map(can_view_housekeeping)
        .unwrap_or(false);
    let denied = !view_ok && page_data.is_some();
    let page_data = if view_ok { page_data } else { None };
    let waiting = fresh_list.is_none();
    let is_filtered = !applied.read().is_default();
    let want = if view_ok {
        picked.read().clone()
    } else {
        None
    };
    let got_record = record.read();
    let form_message = form_error.read().clone();
    let status_now = d_status.read().clone();
    let q_now = d_q.read().clone();
    let building_now = d_building.read().clone();
    let floor_now = d_floor.read().clone();
    let from_now = d_from.read().clone();
    let to_now = d_to.read().clone();
    let task_state_now = d_task_state.read().clone();
    let assignee_now = d_assignee.read().clone();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh_all = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
    });
    let cursor_now = cursor.read().clone();
    let page_now = page_no(cursor_now.as_deref());
    let next_cursor = page_data.as_ref().and_then(|page| page.next_cursor.clone());
    let has_next = next_cursor.is_some();
    let rooms_now: Vec<Room> = page_data.as_ref().map(|page| page.rooms.clone()).unwrap_or_default();
    let staff_now: Vec<StaffOption> = page_data.as_ref().map(|page| page.staff.clone()).unwrap_or_default();
    let blocks_now: Vec<MaintenanceBlock> = page_data.as_ref().map(|page| page.blocks.clone()).unwrap_or_default();
    let permissions_now: Vec<String> = page_data.as_ref().map(|page| page.permissions.clone()).unwrap_or_default();
    let user_now: String = page_data.as_ref().map(|page| page.user_id.clone()).unwrap_or_default();
    let business_now: String = page_data.as_ref().map(|page| page.business_date.clone()).unwrap_or_default();
    let property_now: String = page_data.as_ref().map(|page| page.property_state.clone()).unwrap_or_default();
    let visible_tasks: Vec<Task> = match &page_data {
        Some(page) if view_ok => filter_tasks(&page.items, &task_state_now, &assignee_now),
        _ => Vec::new(),
    };
    let rows: Vec<Row> = visible_tasks
        .iter()
        .map(|task| task_row(task, &rooms_now))
        .collect();
    let fresh_record = fresh_record(Some(stamp_rec_now.as_str()), (*got_record).as_ref());
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Housekeeping", &holding_slug)}
            if !waiting && !denied {
            section { class: "pms-card", aria_label: "Find housekeeping work",
                h2 { class: "pms-h2", "Find housekeeping work" }
                p { class: "pms-muted", "Filter by room dates and cleanliness, then narrow the loaded tasks by state or staff." }
                div { class: "pms-form",
                    label { class: "pms-form-field", for: "pms-hk-from",
                        "From"
                        input { id: "pms-hk-from", class: "pms-input", r#type: "date", value: "{from_now}", oninput: move |event| d_from.set(event.value()) }
                    }
                    label { class: "pms-form-field", for: "pms-hk-to",
                        "To"
                        input { id: "pms-hk-to", class: "pms-input", r#type: "date", value: "{to_now}", oninput: move |event| d_to.set(event.value()) }
                    }
                    label { class: "pms-form-field", for: "pms-hk-status",
                        "Cleanliness"
                        select { id: "pms-hk-status", class: "pms-input", value: "{status_now}", onchange: move |event| d_status.set(event.value()),
                            for status in ROOM_STATUSES {
                                option { key: "{status}", value: "{status}", "{room_status_label(status)}" }
                            }
                        }
                    }
                    label { class: "pms-form-field", for: "pms-hk-building",
                        "Building"
                        input { id: "pms-hk-building", class: "pms-input", value: "{building_now}", oninput: move |event| d_building.set(event.value()) }
                    }
                    label { class: "pms-form-field", for: "pms-hk-floor",
                        "Floor"
                        input { id: "pms-hk-floor", class: "pms-input", value: "{floor_now}", oninput: move |event| d_floor.set(event.value()) }
                    }
                    label { class: "pms-form-field", for: "pms-hk-q",
                        "Search"
                        input { id: "pms-hk-q", class: "pms-input", r#type: "search", placeholder: "Room number", value: "{q_now}", oninput: move |event| d_q.set(event.value()) }
                    }
                    label { class: "pms-form-field", for: "pms-hk-task-state",
                        "Task state"
                        select { id: "pms-hk-task-state", class: "pms-input", value: "{task_state_now}", onchange: move |event| d_task_state.set(event.value()),
                            option { value: "", "Active tasks" }
                            for state in ["pending", "working", "clean", "done"] {
                                option { key: "{state}", value: "{state}", "{task_state_label(state)}" }
                            }
                        }
                    }
                    label { class: "pms-form-field", for: "pms-hk-assignee",
                        "Assigned to"
                        select { id: "pms-hk-assignee", class: "pms-input", value: "{assignee_now}", onchange: move |event| d_assignee.set(event.value()),
                            option { value: "", "All staff" }
                            for member in staff_now.clone() {
                                option { key: "{member.id}", value: "{member.id}", "{member.name}" }
                            }
                        }
                    }
                }
                if let Some(message) = &form_message {
                    p { class: "pms-error", role: "alert", "{message}" }
                }
                div { class: "pms-form-actions",
                    button {
                        class: "pms-btn",
                        onclick: move |_| {
                            match RoomFilter::new(
                                d_status.read().clone(),
                                d_q.read().clone(),
                                d_building.read().clone(),
                                d_floor.read().clone(),
                                None,
                                opt_text(&d_from.read()),
                                opt_text(&d_to.read()),
                            ) {
                                Ok(filter) => {
                                    form_error.set(None);
                                    picked.set(None);
                                    cursor.set(None);
                                    applied.set(filter);
                                }
                                Err(error) => form_error.set(Some(error_line(&error))),
                            }
                        },
                        "Show tasks"
                    }
                    if is_filtered || !task_state_now.is_empty() || !assignee_now.is_empty() {
                        button {
                            class: "pms-btn pms-btn-ghost",
                            onclick: move |_| {
                                d_status.set(String::new());
                                d_q.set(String::new());
                                d_building.set(String::new());
                                d_floor.set(String::new());
                                d_from.set(String::new());
                                d_to.set(String::new());
                                d_task_state.set(String::new());
                                d_assignee.set(String::new());
                                form_error.set(None);
                                picked.set(None);
                                cursor.set(None);
                                applied.set(RoomFilter::default());
                            },
                            "Clear filters"
                        }
                    }
                }
            }
            }
            section { class: "pms-card", aria_label: "Housekeeping tasks",
                h2 { class: "pms-h2", "Housekeeping tasks" }
                if waiting {
                    p { class: "pms-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if denied {
                    {fail_block(&PmsError::Forbidden, retry_list)}
                }
                if !waiting && list_error.is_none() && !denied && rows.is_empty() {
                    div { class: "pms-empty",
                        p { class: "pms-empty-title", "No housekeeping tasks match" }
                        p { class: "pms-muted", "Try another state, staff member, or clear the filters." }
                    }
                }
                div { class: "pms-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "pms-row pms-row-active" } else { "pms-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "pms-row-title", "{row.title}" }
                                span { class: "pms-row-sub", "{row.sub}" }
                            }
                            span { class: "pms-row-amount", "{row.amount}" }
                        }
                    }
                }
                if !waiting && list_error.is_none() && !denied {
                    nav { class: "pms-pager", aria_label: "Housekeeping pages",
                        button {
                            class: "pms-btn pms-btn-ghost",
                            disabled: cursor_now.is_none(),
                            onclick: move |_| {
                                picked.set(None);
                                let cur = cursor.read().clone();
                                cursor.set(prev_cursor(cur.as_deref()));
                            },
                            "Previous"
                        }
                        span { class: "pms-muted", "Page {page_now}" }
                        button {
                            class: "pms-btn pms-btn-ghost",
                            disabled: !has_next,
                            onclick: move |_| {
                                picked.set(None);
                                cursor.set(next_cursor.clone());
                            },
                            "Next"
                        }
                    }
                }
                if page_data.is_some() {
                    {RoomPanel(port.clone(), rooms_now.clone(), permissions_now.clone(), property_now.clone(), refresh_all)}
                    if view_ok {
                        {TaskCreateForm(port.clone(), rooms_now.clone(), business_now.clone(), can_housekeeping(&permissions_now), refresh_all)}
                    }
                    {MaintenancePanel(port.clone(), rooms_now.clone(), blocks_now.clone(), can_maintenance(&permissions_now), refresh_all)}
                }
            }
            if let Some(id) = &want {
                section { class: "pms-card", aria_label: "Housekeeping task record",
                    h2 { class: "pms-h2", "Task {id}" }
                    match view(fresh_record) {
                        View::Wait => rsx! { p { class: "pms-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(task)) => rsx! {
                            {task_detail(task, &rooms_now, &staff_now)}
                            {TaskActions(port.clone(), task.clone(), staff_now.clone(), user_now.clone(), permissions_now.clone(), refresh_all)}
                        },
                        View::Ready(None) => not_found("Task not found"),
                    }
                }
            }
        }
    }
}

pub fn pinned_task(want: &str, task: Task) -> Result<Task, PmsError> {
    if !want.is_empty() && task.id == want {
        Ok(task)
    } else {
        Err(PmsError::Unavailable(
            "mismatched task id in PMS response".to_owned(),
        ))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HousekeepingRecordTarget {
    Task,
    Entry,
    HotelSources,
    HotelRecord,
}

pub fn housekeeping_record_target(kind: &str) -> Option<HousekeepingRecordTarget> {
    match kind {
        "pms_record" => Some(HousekeepingRecordTarget::Task),
        "pms_entry" => Some(HousekeepingRecordTarget::Entry),
        "pms_hotel_sources" => Some(HousekeepingRecordTarget::HotelSources),
        "pms_hotel_record" => Some(HousekeepingRecordTarget::HotelRecord),
        _ => None,
    }
}

pub fn housekeeping_record_section_ok(section: &str) -> bool {
    section == "overview"
}

pub fn housekeeping_record_labels(kind: &str) -> (&'static str, &'static str) {
    match housekeeping_record_target(kind) {
        Some(HousekeepingRecordTarget::HotelSources) => ("Hotel sources", "Hotel sources not found"),
        Some(HousekeepingRecordTarget::HotelRecord) => ("Hotel setup", "Hotel not found"),
        Some(HousekeepingRecordTarget::Entry) => ("Guest account entry", "Entry not found"),
        _ => ("Housekeeping task", "Task not found"),
    }
}

#[allow(non_snake_case)]
pub fn TaskRecord(
    port: Arc<dyn PmsPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let scope = format!("{}\u{1f}{id}", night_scope_key(&holding_slug, &port));
    rsx! {
        TaskRecordBodyView { key: "{scope}", port: Port(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn TaskRecordBodyView(port: Port, holding_slug: String, id: String) -> Element {
    TaskRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn TaskRecordBody(
    port: Arc<dyn PmsPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let stamp_now = format!("{}\u{1f}{id}", night_scope_key(&holding_slug, &port));
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let filter = RoomFilter::default();
            (Some(stamp), p.list_tasks_in(&filter, None).await)
        }
    });
    let second = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = second.clone();
        let want = want.clone();
        async move {
            let stamp = live_stamp.read().clone();
            if want.is_empty() {
                return (None, Ok(None));
            }
            let value = match p.get_task(&want).await {
                Ok(Some(task)) => pinned_task(&want, task).map(Some),
                other => other,
            };
            (Some(stamp), value)
        }
    });
    let got_list = list.read();
    let got_record = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
    });
    let fresh_list = stamped(&stamp_now, (*got_list).as_ref());
    let fresh = fresh_record(Some(stamp_now.as_str()), (*got_record).as_ref());
    let body: Element = if id.is_empty() {
        not_found("Task not found")
    } else {
        match view(fresh_list) {
            View::Wait => rsx! { p { class: "pms-muted", "Loading…" } },
            View::Fail(error) => fail_block(error, retry),
            View::Ready(page) if !can_view_housekeeping(page) => {
                fail_block(&PmsError::Forbidden, retry)
            }
            View::Ready(page) => {
                let rooms_now = page.rooms.clone();
                let staff_now = page.staff.clone();
                let permissions_now = page.permissions.clone();
                let user_now = page.user_id.clone();
                match view(fresh) {
                    View::Wait => rsx! { p { class: "pms-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(task)) => rsx! {
                        {task_detail(task, &rooms_now, &staff_now)}
                        {TaskActions(port.clone(), task.clone(), staff_now.clone(), user_now.clone(), permissions_now.clone(), refresh)}
                    },
                    View::Ready(None) => not_found("Task not found"),
                }
            }
        }
    };
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Housekeeping task", &holding_slug)}
            section { class: "pms-card", aria_label: "Housekeeping task record",
                h2 { class: "pms-h2", "Task {id}" }
                {body}
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn HousekeepingRecordSection(
    port: Arc<dyn PmsPort>,
    holding_slug: String,
    id: String,
    record_kind: String,
    section: String,
) -> Element {
    let target = if housekeeping_record_section_ok(&section) {
        housekeeping_record_target(&record_kind)
    } else {
        None
    };
    let target = match target {
        Some(HousekeepingRecordTarget::HotelSources) if id.is_empty() => None,
        other => other,
    };
    let (fallback_title, fallback_label) = housekeeping_record_labels(&record_kind);
    let fallback_aria = format!("{fallback_title} record");
    let body = match target {
        Some(HousekeepingRecordTarget::Task) => rsx! { { TaskRecord(port, holding_slug, id) } },
        Some(HousekeepingRecordTarget::Entry) => rsx! { { EntryRecord(port, holding_slug, id) } },
        Some(HousekeepingRecordTarget::HotelSources) => {
            rsx! { { Housekeeping(port, holding_slug) } }
        }
        Some(HousekeepingRecordTarget::HotelRecord) => {
            rsx! { { HotelSetupRecord(port, holding_slug, id) } }
        }
        None => rsx! {
            div { class: "pms-root",
                style { "{CSS}" }
                {head(fallback_title, &holding_slug)}
                section { class: "pms-card", aria_label: "{fallback_aria}",
                    {not_found(fallback_label)}
                }
            }
        },
    };
    rsx! { {body} }
}

#[derive(Clone)]
struct Port(Arc<dyn PmsPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[allow(non_snake_case)]
fn NightStartForm(sub: SectionSubmit, page: NightAuditPage, allowed: bool) -> Element {
    let state = submit_state(&sub);
    let blocked = page
        .day_controls
        .as_ref()
        .map(|controls| !controls.blockers.is_empty())
        .unwrap_or(false);
    let controls_ready = night_controls_ready(&page);
    let can_start = allowed && can_start_night(&page) && controls_ready;
    rsx! {
        div { class: "pms-actions",
            p { class: "pms-muted", "Post room charges and start the next day after today's work is complete." }
            if !allowed {
                p { class: "pms-muted", "Day close needs the audit and read permissions in this workspace." }
            }
            if allowed && page.property_state != "open" {
                p { class: "pms-muted", "Day close can start only while the hotel day is open." }
            }
            if allowed && page.property_state == "open" && !can_start_night(&page) {
                p { class: "pms-muted", "A day-close job already exists for {page.business_date}." }
            }
            if blocked {
                p { class: "pms-muted", "Resolve the restaurant day-control blockers above before closing the day." }
            }
            if allowed && can_start_night(&page) && !controls_ready && !blocked {
                p { class: "pms-muted", "Day-close controls for {page.business_date} are not available here, so day close cannot start." }
            }
            button {
                class: "pms-btn",
                disabled: state.submitting || state.uncertain || !can_start,
                onclick: move |_| sub.queue.call((String::new(), SectionAction::NightStart)),
                if state.submitting { "Working…" } else { "Start day close" }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn NightActions(
    sub: SectionSubmit,
    night: Night,
    page: Option<NightAuditPage>,
    allowed: bool,
) -> Element {
    let state = submit_state(&sub);
    let resume_ok =
        allowed && page.as_ref().is_some_and(|page| can_resume_night(page, &night));
    let night_id = night.id.clone();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Day-close actions" }
            if resume_ok {
                button {
                    class: "pms-btn",
                    disabled: state.submitting || state.uncertain,
                    onclick: {
                        let night_id = night_id.clone();
                        move |_| sub.queue.call((night_id.clone(), SectionAction::NightResume { night_id: night_id.clone() }))
                    },
                    if state.submitting { "Working…" } else { "Resume day close" }
                }
                p { class: "pms-muted", "Resuming puts this job back to pending for the day-close worker. The server rechecks hotel setup only; it does not recheck day controls." }
            }
            if !allowed {
                p { class: "pms-muted", "Day-close actions need the audit and read permissions in this workspace." }
            } else if !can_night_resume(&night.state) {
                p { class: "pms-muted", "This day-close job needs no action while it is {night.state}." }
            } else if !resume_ok {
                p { class: "pms-muted", "Day close can resume only for today's job while the hotel day is closing." }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
pub fn NightAudit(port: Arc<dyn PmsPort>, holding_slug: String) -> Element {
    let scope = night_scope_key(&holding_slug, &port);
    rsx! {
        NightAuditBodyView { key: "{scope}", port: Port(port), holding_slug: holding_slug }
    }
}

#[component]
fn NightAuditBodyView(port: Port, holding_slug: String) -> Element {
    NightAuditBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn NightAuditBody(port: Arc<dyn PmsPort>, holding_slug: String) -> Element {
    let mut cursor = use_signal(|| None::<String>);
    let mut picked = use_signal(|| None::<String>);
    let stamp_now = night_scope_key(&holding_slug, &port);
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let mut live_pick = use_signal(|| stamp_now.clone());
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let cur = cursor.read().clone();
            (Some(stamp), p.list_night_audits(cur.as_deref()).await)
        }
    });
    let stamp_rec_now = format!(
        "{}\u{1f}{}",
        stamp_now,
        picked.read().clone().unwrap_or_default()
    );
    if *live_pick.read() != stamp_rec_now {
        live_pick.set(stamp_rec_now.clone());
    }
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let stamp = live_pick.read().clone();
            let want = picked.read().clone();
            match want {
                Some(id) => (Some(stamp), p.get_night(&id).await),
                None => (None, Ok(None)),
            }
        }
    });
    let got = list.read();
    let fresh_list = stamped(&stamp_now, (*got).as_ref());
    let (page_data, list_error): (Option<NightAuditPage>, Option<PmsError>) =
        match view(fresh_list) {
            View::Ready(page) => (Some((*page).clone()), None),
            View::Fail(error) => (None, Some(error.clone())),
            View::Wait => (None, None),
        };
    let waiting = fresh_list.is_none();
    let view_ok = page_data
        .as_ref()
        .map(can_view_night_audit)
        .unwrap_or(false);
    let denied = !view_ok && page_data.is_some();
    let page_data = if view_ok { page_data } else { None };
    let want = if view_ok {
        picked.read().clone()
    } else {
        None
    };
    let got_record = record.read();
    let fetched_id = match (want.as_deref(), (*got_record).as_ref()) {
        (Some(want_id), Some((stamp, _)))
            if stamp.as_deref() == Some(stamp_rec_now.as_str()) =>
        {
            Some(want_id)
        }
        _ => None,
    };
    let fresh = want
        .as_deref()
        .is_some_and(|want_id| record_fresh(want_id, fetched_id));
    let record_night: Option<Night> = match (want.as_deref(), (*got_record).as_ref()) {
        (Some(want_id), Some((stamp, value)))
            if stamp.as_deref() == Some(stamp_rec_now.as_str()) =>
        {
            picked_record(want_id, Some(want_id), value).cloned()
        }
        _ => None,
    };
    let fresh_error: Option<PmsError> = match (fresh, (*got_record).as_ref()) {
        (true, Some((_, Err(error)))) => Some(error.clone()),
        _ => None,
    };
    let fresh_none = fresh && matches!((*got_record).as_ref(), Some((_, Ok(None))));
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh_all = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
    });
    let start_sub = use_section_submit(port.clone());
    use_submit_refresh(start_sub, refresh_all);
    let resume_sub = use_section_submit(port.clone());
    use_submit_refresh(resume_sub, refresh_all);
    let cursor_now = cursor.read().clone();
    let page_now = page_no(cursor_now.as_deref());
    let next_cursor = page_data.as_ref().and_then(|page| page.next_cursor.clone());
    let has_next = next_cursor.is_some();
    let rows: Vec<Row> = page_data.as_ref().map(|page| night_rows(page)).unwrap_or_default();
    let audit_ok = page_data
        .as_ref()
        .map(|page| can_audit_write(&page.permissions))
        .unwrap_or(false);
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Night audit", &holding_slug)}
            if waiting {
                p { class: "pms-muted", "Loading…" }
            }
            if let Some(error) = &list_error {
                {fail_block(error, retry_list)}
            }
            if denied {
                {fail_block(&PmsError::Forbidden, retry_list)}
            }
            if let Some(page) = &page_data {
                section { class: "pms-card", aria_label: "Close business day",
                    h2 { class: "pms-h2", "Close business day {page.business_date}" }
                    p { class: "pms-muted", "Hotel day is {page.property_state}." }
                    if let Some(controls) = &page.day_controls {
                        dl { class: "pms-fields",
                            div { class: "pms-field", dt { "Open bills" } dd { "{controls.open_bills}" } }
                            div { class: "pms-field", dt { "Pending payments" } dd { "{controls.pending_payments}" } }
                            div { class: "pms-field", dt { "Open cash sessions" } dd { "{controls.open_shifts}" } }
                            div { class: "pms-field", dt { "Direct sales" } dd { "{money(controls.direct_sales_minor, &page.currency)}" } }
                            div { class: "pms-field", dt { "Room charges" } dd { "{money(controls.room_charges_minor, &page.currency)}" } }
                            div { class: "pms-field", dt { "Cash received" } dd { "{money(controls.cash_received_minor, &page.currency)}" } }
                            div { class: "pms-field", dt { "Verified transfers" } dd { "{money(controls.verified_transfer_minor, &page.currency)}" } }
                            div { class: "pms-field", dt { "Restaurant stock movement" } dd { "{money(controls.stock_value_minor, &page.currency)}" } }
                            div { class: "pms-field", dt { "Inventory ledger movement" } dd { "{money(controls.stock_ledger_minor, &page.currency)}" } }
                        }
                        if controls.blockers.is_empty() {
                            p { class: "pms-ok", "Restaurant controls are ready for day close." }
                        } else {
                            ul { class: "pms-blockers",
                                for blocker in controls.blockers.clone() {
                                    li { key: "{blocker}", "{blocker}" }
                                }
                            }
                        }
                    }
                    {NightStartForm(start_sub, page.clone(), audit_ok)}
                }
                section { class: "pms-card", aria_label: "Day-close jobs",
                    h2 { class: "pms-h2", "Day-close jobs" }
                    if rows.is_empty() {
                        div { class: "pms-empty",
                            p { class: "pms-empty-title", "No day-close jobs yet" }
                            p { class: "pms-muted", "Jobs will appear here after a day close starts." }
                        }
                    }
                    div { class: "pms-rows",
                        for row in rows.clone() {
                            button {
                                key: "{row.id}",
                                class: if want.as_ref() == Some(&row.id) { "pms-row pms-row-active" } else { "pms-row" },
                                aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                                onclick: move |_| picked.set(Some(row.id.clone())),
                                span {
                                    span { class: "pms-row-title", "{row.title}" }
                                    span { class: "pms-row-sub", "{row.sub}" }
                                }
                                span { class: "pms-row-amount", "{row.amount}" }
                            }
                        }
                    }
                    nav { class: "pms-pager", aria_label: "Night audit pages",
                        button {
                            class: "pms-btn pms-btn-ghost",
                            disabled: cursor_now.is_none(),
                            onclick: move |_| {
                                picked.set(None);
                                let cur = cursor.read().clone();
                                cursor.set(prev_cursor(cur.as_deref()));
                            },
                            "Previous"
                        }
                        span { class: "pms-muted", "Page {page_now}" }
                        button {
                            class: "pms-btn pms-btn-ghost",
                            disabled: !has_next,
                            onclick: move |_| {
                                picked.set(None);
                                cursor.set(next_cursor.clone());
                            },
                            "Next"
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "pms-card", aria_label: "Day-close record",
                    h2 { class: "pms-h2", "Day close {id}" }
                    if let Some(night) = &record_night {
                        {night_detail(night)}
                        {NightActions(resume_sub, night.clone(), page_data.clone(), audit_ok)}
                    }
                    if record_night.is_none() {
                        if let Some(error) = &fresh_error {
                            {fail_block(error, retry_record)}
                        } else if fresh_none {
                            {not_found("Day-close job not found")}
                        } else {
                            p { class: "pms-muted", "Loading…" }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
fn ShiftOpenForm(
    port: Arc<dyn PmsPort>,
    page: CashierPage,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let mut d_name = use_signal(String::new);
    let mut d_opening = use_signal(String::new);
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let name_now = d_name.read().clone();
    let opening_now = d_opening.read().clone();
    let can_open = allowed && can_open_shift(&page);
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Open a shift" }
            p { class: "pms-muted", "Open your cashier shift for {page.business_date} with its opening float." }
            if !allowed {
                p { class: "pms-muted", "Opening a shift needs the cashier permission in this workspace." }
            } else if page.user_id.is_empty() {
                p { class: "pms-muted", "Your signed-in user could not be confirmed, so a shift cannot be opened here." }
            } else if own_open_shift(&page) {
                p { class: "pms-muted", "You already have an open shift. Close it before opening another." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "pms-shift-name",
                    "Shift / till name"
                    input {
                        id: "pms-shift-name",
                        class: "pms-input",
                        r#type: "text",
                        value: "{name_now}",
                        disabled: state.locked || !can_open,
                        oninput: move |event| d_name.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-shift-opening",
                    "Opening float ({page.currency})"
                    input {
                        id: "pms-shift-opening",
                        class: "pms-input",
                        r#type: "text",
                        inputmode: "decimal",
                        placeholder: "0.00",
                        value: "{opening_now}",
                        disabled: state.locked || !can_open,
                        oninput: move |event| d_opening.set(event.value()),
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: state.submitting || state.uncertain || !can_open,
                    onclick: move |_| {
                        let name = d_name.read().trim().to_owned();
                        let opening_text = d_opening.read().clone();
                        match parse_minor(&opening_text).or_else(|| {
                            if opening_text.trim().is_empty() {
                                Some(0)
                            } else {
                                None
                            }
                        }) {
                            Some(opening_minor) if !name.is_empty() && name.chars().count() <= 2000 => {
                                sub.queue.call((String::new(), SectionAction::ShiftOpen {
                                    name,
                                    opening_minor,
                                }));
                            }
                            Some(_) => sub.validation.set(Some("Name this shift (up to 2000 characters).".to_owned())),
                            None => sub.validation.set(Some("Enter the opening float as zero or more, like 500 or 500.00.".to_owned())),
                        }
                    },
                    if state.submitting { "Working…" } else { "Open shift" }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn CashMoveForm(
    port: Arc<dyn PmsPort>,
    shift: Shift,
    currency: String,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let mut d_amount = use_signal(String::new);
    let mut d_reason = use_signal(String::new);
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let amount_now = d_amount.read().clone();
    let reason_now = d_reason.read().clone();
    let can_move = allowed && can_shift_close(&shift.state);
    let shift_id = shift.id.clone();
    let cash_minor = shift.cash_minor;
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Move cash" }
            p { class: "pms-muted", "Record cash in (+) or a bank deposit (−) against system cash {money(shift.cash_minor, &currency)}." }
            if !allowed {
                p { class: "pms-muted", "Moving cash needs the cashier permission in this workspace." }
            } else if !can_shift_close(&shift.state) {
                p { class: "pms-muted", "Cash can move only while this shift is open." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "pms-cash-amount",
                    "Amount"
                    input {
                        id: "pms-cash-amount",
                        class: "pms-input",
                        r#type: "text",
                        inputmode: "decimal",
                        placeholder: "-250.00 or 250.00",
                        value: "{amount_now}",
                        disabled: state.locked || !can_move,
                        oninput: move |event| d_amount.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-cash-reason",
                    "Reason"
                    input {
                        id: "pms-cash-reason",
                        class: "pms-input",
                        r#type: "text",
                        value: "{reason_now}",
                        disabled: state.locked || !can_move,
                        oninput: move |event| d_reason.set(event.value()),
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: state.submitting || state.uncertain || !can_move,
                    onclick: {
                        let shift_id = shift_id.clone();
                        move |_| {
                            let reason = d_reason.read().trim().to_owned();
                            match parse_signed_minor(&d_amount.read()) {
                                Some(amount_minor)
                                    if amount_minor != 0
                                        && amount_minor.unsigned_abs() <= MAX_CASH_MOVE_MINOR as u64
                                        && cash_minor + amount_minor >= 0
                                        && !reason.is_empty()
                                        && reason.chars().count() <= 2000 =>
                                {
                                    sub.queue.call((shift_id.clone(), SectionAction::CashMove {
                                        shift_id: shift_id.clone(),
                                        amount_minor,
                                        reason,
                                    }));
                                }
                                Some(amount_minor) if cash_minor + amount_minor < 0 => {
                                    sub.validation.set(Some("That movement would take shift cash below zero.".to_owned()));
                                }
                                _ => sub.validation.set(Some("Enter an amount other than zero and a reason (up to 2000 characters).".to_owned())),
                            }
                        }
                    },
                    if state.submitting { "Working…" } else { "Move cash" }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn ShiftCloseForm(
    port: Arc<dyn PmsPort>,
    shift: Shift,
    currency: String,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let counted_start = shift.cash_minor;
    let mut d_counted = use_signal(move || minor_plain(counted_start));
    let mut d_handover = use_signal(String::new);
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let counted_now = d_counted.read().clone();
    let handover_now = d_handover.read().clone();
    let can_close = allowed && can_shift_close(&shift.state);
    let shift_id = shift.id.clone();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Close shift" }
            p { class: "pms-muted", "Count the cash in the till and close. A difference from system cash becomes a variance for independent review." }
            if !allowed {
                p { class: "pms-muted", "Closing a shift needs the cashier permission in this workspace." }
            } else if !can_shift_close(&shift.state) {
                p { class: "pms-muted", "This shift can be closed only while it is open." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "pms-shift-counted",
                    "Counted cash ({currency})"
                    input {
                        id: "pms-shift-counted",
                        class: "pms-input",
                        r#type: "text",
                        inputmode: "decimal",
                        value: "{counted_now}",
                        disabled: state.locked || !can_close,
                        oninput: move |event| d_counted.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-shift-handover",
                    "Handover note (optional)"
                    textarea {
                        id: "pms-shift-handover",
                        class: "pms-input",
                        value: "{handover_now}",
                        disabled: state.locked || !can_close,
                        oninput: move |event| d_handover.set(event.value()),
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: state.submitting || state.uncertain || !can_close,
                    onclick: {
                        let shift_id = shift_id.clone();
                        move |_| {
                            let handover = d_handover.read().trim().to_owned();
                            match parse_minor(&d_counted.read()) {
                                Some(counted_minor) if handover.chars().count() <= 2000 && !d_counted.read().trim().is_empty() => {
                                    sub.queue.call((shift_id.clone(), SectionAction::ShiftClose {
                                        shift_id: shift_id.clone(),
                                        counted_minor,
                                        handover,
                                    }));
                                }
                                _ => sub.validation.set(Some("Enter the counted cash (zero or more) and keep the handover note to 2000 characters.".to_owned())),
                            }
                        }
                    },
                    if state.submitting { "Working…" } else { "Close shift" }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn ShiftActions(
    port: Arc<dyn PmsPort>,
    shift: Shift,
    currency: String,
    cashier_ok: bool,
    approve_ok: bool,
    current_user_id: String,
    done: Callback<()>,
) -> Element {
    let mut sub = use_section_submit(port.clone());
    use_submit_refresh(sub, done.clone());
    let state = submit_state(&sub);
    let review_ok = approve_ok && can_shift_review(&shift.state, &shift.user_id, &current_user_id);
    let shift_id = shift.id.clone();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Shift actions" }
            {CashMoveForm(port.clone(), shift.clone(), currency.clone(), cashier_ok, done.clone())}
            {ShiftCloseForm(port.clone(), shift.clone(), currency.clone(), cashier_ok, done.clone())}
            if shift.state == "closed" {
                if review_ok {
                    p { class: "pms-muted", "Reviewing posts any variance and marks this shift reviewed." }
                    button {
                        class: "pms-btn",
                        disabled: state.submitting || state.uncertain,
                        onclick: {
                            let shift_id = shift_id.clone();
                            move |_| sub.queue.call((shift_id.clone(), SectionAction::ShiftReview { shift_id: shift_id.clone() }))
                        },
                        if state.submitting { "Working…" } else { "Review shift" }
                    }
                } else if !approve_ok {
                    p { class: "pms-muted", "Reviewing a closed shift needs the approve permission in this workspace." }
                } else {
                    p { class: "pms-muted", "A different reviewer must review this shift." }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
pub fn Cashier(port: Arc<dyn PmsPort>, holding_slug: String) -> Element {
    let scope = night_scope_key(&holding_slug, &port);
    rsx! {
        CashierBodyView { key: "{scope}", port: Port(port), holding_slug: holding_slug }
    }
}

#[component]
fn CashierBodyView(port: Port, holding_slug: String) -> Element {
    CashierBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn CashierBody(port: Arc<dyn PmsPort>, holding_slug: String) -> Element {
    let mut cursor = use_signal(|| None::<String>);
    let mut picked = use_signal(|| None::<String>);
    let stamp_now = night_scope_key(&holding_slug, &port);
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let mut live_pick = use_signal(|| stamp_now.clone());
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let cur = cursor.read().clone();
            (Some(stamp), p.list_cashier(cur.as_deref()).await)
        }
    });
    let stamp_rec_now = format!(
        "{}\u{1f}{}",
        stamp_now,
        picked.read().clone().unwrap_or_default()
    );
    if *live_pick.read() != stamp_rec_now {
        live_pick.set(stamp_rec_now.clone());
    }
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let stamp = live_pick.read().clone();
            let want = picked.read().clone();
            match want {
                Some(id) => (Some(stamp), p.get_shift(&id).await),
                None => (None, Ok(None)),
            }
        }
    });
    let got = list.read();
    let fresh_list = stamped(&stamp_now, (*got).as_ref());
    let (page_data, list_error): (Option<CashierPage>, Option<PmsError>) =
        match view(fresh_list) {
            View::Ready(page) => (Some((*page).clone()), None),
            View::Fail(error) => (None, Some(error.clone())),
            View::Wait => (None, None),
        };
    let waiting = fresh_list.is_none();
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
    let refresh_all = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
    });
    let cursor_now = cursor.read().clone();
    let page_now = page_no(cursor_now.as_deref());
    let next_cursor = page_data.as_ref().and_then(|page| page.next_cursor.clone());
    let has_next = next_cursor.is_some();
    let rows: Vec<Row> = page_data.as_ref().map(|page| shift_rows(page)).unwrap_or_default();
    let cashier_ok = page_data
        .as_ref()
        .map(|page| can_cashier(&page.permissions))
        .unwrap_or(false);
    let approve_ok = page_data
        .as_ref()
        .map(|page| can_approve(&page.permissions))
        .unwrap_or(false);
    let view_ok = page_data
        .as_ref()
        .map(|page| can_view_shifts(page))
        .unwrap_or(false);
    let denied = !view_ok && page_data.is_some();
    let page_data = if view_ok { page_data } else { None };
    let want = if view_ok { want } else { None };
    let current_user = page_data
        .as_ref()
        .map(|page| page.user_id.clone())
        .unwrap_or_default();
    let currency_now = page_data
        .as_ref()
        .map(|page| page.currency.clone())
        .unwrap_or_default();
    let staff_now = page_data
        .as_ref()
        .map(|page| page.staff.clone())
        .unwrap_or_default();
    let fresh_record = fresh_record(
        want.as_deref().map(|_| stamp_rec_now.as_str()),
        (*got_record).as_ref(),
    );
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Cashier shifts", &holding_slug)}
            if waiting {
                p { class: "pms-muted", "Loading…" }
            }
            if let Some(error) = &list_error {
                {fail_block(error, retry_list)}
            }
            if denied {
                {fail_block(&PmsError::Forbidden, retry_list)}
            }
            if let Some(page) = &page_data {
                section { class: "pms-card", aria_label: "Open shift",
                    h2 { class: "pms-h2", "Cashier shifts" }
                    p { class: "pms-muted", "Business date {page.business_date} · hotel day is {page.property_state}." }
                    {ShiftOpenForm(port.clone(), page.clone(), cashier_ok, refresh_all)}
                }
                section { class: "pms-card", aria_label: "Shifts",
                    h2 { class: "pms-h2", "Shifts" }
                    if rows.is_empty() {
                        div { class: "pms-empty",
                            p { class: "pms-empty-title", "No shifts yet" }
                            p { class: "pms-muted", "Shifts will appear here after one is opened." }
                        }
                    }
                    div { class: "pms-rows",
                        for row in rows.clone() {
                            button {
                                key: "{row.id}",
                                class: if want.as_ref() == Some(&row.id) { "pms-row pms-row-active" } else { "pms-row" },
                                aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                                onclick: move |_| picked.set(Some(row.id.clone())),
                                span {
                                    span { class: "pms-row-title", "{row.title}" }
                                    span { class: "pms-row-sub", "{row.sub}" }
                                }
                                span { class: "pms-row-amount", "{row.amount}" }
                            }
                        }
                    }
                    nav { class: "pms-pager", aria_label: "Cashier pages",
                        button {
                            class: "pms-btn pms-btn-ghost",
                            disabled: cursor_now.is_none(),
                            onclick: move |_| {
                                picked.set(None);
                                let cur = cursor.read().clone();
                                cursor.set(prev_cursor(cur.as_deref()));
                            },
                            "Previous"
                        }
                        span { class: "pms-muted", "Page {page_now}" }
                        button {
                            class: "pms-btn pms-btn-ghost",
                            disabled: !has_next,
                            onclick: move |_| {
                                picked.set(None);
                                cursor.set(next_cursor.clone());
                            },
                            "Next"
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "pms-card", aria_label: "Shift record",
                    h2 { class: "pms-h2", "Shift {id}" }
                    match view(fresh_record) {
                        View::Wait => rsx! { p { class: "pms-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(shift)) => rsx! {
                            {shift_detail(shift, &staff_now, &currency_now)}
                            {ShiftActions(port.clone(), shift.clone(), currency_now.clone(), cashier_ok, approve_ok, current_user.clone(), refresh_all)}
                        },
                        View::Ready(None) => not_found("Shift not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn Today(port: Arc<dyn PmsPort>, holding_slug: String) -> Element {
    let scope = night_scope_key(&holding_slug, &port);
    rsx! {
        TodayBodyView { key: "{scope}", port: Port(port), holding_slug: holding_slug }
    }
}

#[component]
fn TodayBodyView(port: Port, holding_slug: String) -> Element {
    TodayBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn TodayBody(port: Arc<dyn PmsPort>, holding_slug: String) -> Element {
    let stamp_now = night_scope_key(&holding_slug, &port);
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let first = port.clone();
    let data = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = live_stamp.read().clone();
            (Some(stamp), p.today().await)
        }
    });
    let got = data.read();
    let fresh = stamped(&stamp_now, (*got).as_ref());
    let ready_counts = match view(fresh) {
        View::Ready(data) => Some(today_counts(data)),
        _ => None,
    };
    let ready_work = match view(fresh) {
        View::Ready(data) => today_stays(data),
        _ => Vec::new(),
    };
    let retry = Callback::new(move |_: ()| {
        let mut r = data;
        r.restart();
    });
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Today", &holding_slug)}
            match view(fresh) {
                View::Wait => rsx! { p { class: "pms-muted", "Loading…" } },
                View::Fail(error) => fail_block(error, retry),
                View::Ready(view_data) => rsx! {
                        p { class: "pms-muted", "Business date {view_data.business_date} · hotel day is {view_data.property_state}." }
                        if let Some(counts) = &ready_counts {
                        section { class: "pms-tiles", aria_label: "Today summary",
                            div { class: "pms-tile",
                                span { class: "pms-tile-label", "Arrivals waiting" }
                                span { class: "pms-tile-value", "{counts.arrivals_queue}" }
                                span { class: "pms-tile-caption", "Reserved stays due" }
                            }
                            div { class: "pms-tile",
                                span { class: "pms-tile-label", "Departures waiting" }
                                span { class: "pms-tile-value", "{counts.departures_queue}" }
                                span { class: "pms-tile-caption", "In-house stays due out" }
                            }
                            div { class: "pms-tile",
                                span { class: "pms-tile-label", "Rooms to prepare" }
                                span { class: "pms-tile-value", "{counts.open_tasks}" }
                                span { class: "pms-tile-caption", "Open room tasks" }
                            }
                            if let Some(due) = counts.balances_due {
                                div { class: "pms-tile",
                                    span { class: "pms-tile-label", "Balances due" }
                                    span { class: "pms-tile-value", "{due}" }
                                    span { class: "pms-tile-caption", "Guest accounts with a balance" }
                                }
                            }
                            div { class: "pms-tile",
                                span { class: "pms-tile-label", "Guests in house" }
                                span { class: "pms-tile-value", "{counts.guests_in_house}" }
                                span { class: "pms-tile-caption", "{counts.arriving_today} arriving · {counts.departing_today} departing today" }
                            }
                        }
                        }
                        section { class: "pms-card", aria_label: "Room status",
                            h2 { class: "pms-h2", "Room status" }
                            if view_data.rooms.is_empty() {
                                p { class: "pms-muted", "No rooms are available for daily work." }
                            }
                            div { class: "pms-grid",
                                for room in view_data.rooms.clone() {
                                    div { key: "{room.id}", class: "pms-mini",
                                        span { class: "pms-row-title", "{room.number}" }
                                        span { class: "pms-row-sub", if view_data.stays.iter().any(|stay| stay.state == "in_house" && stay.room_id == room.id) { "Occupied" } else { "Vacant" } }
                                        span { class: "pms-badge", "{room_status_label(&room.cleanliness)}" }
                                    }
                                }
                            }
                        }
                        section { class: "pms-card", aria_label: "Today work",
                            h2 { class: "pms-h2", "Today's work" }
                            if ready_work.is_empty() {
                                p { class: "pms-muted", "No arrivals or departures today." }
                            }
                            for stay in ready_work.clone() {
                                div { key: "{stay.id}", class: "pms-field",
                                    dt { "{guest_name_of_id(&view_data.guests, &stay.guest_id)}" }
                                    dd { "{room_label(&view_data.rooms, &stay.room_id)} · {stay.state}" }
                                }
                            }
                        }
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TodayRecordTarget {
    Stay,
    Entry,
    HotelSources,
    HotelRecord,
}

pub fn today_record_target(kind: &str) -> Option<TodayRecordTarget> {
    match kind {
        "pms_record" => Some(TodayRecordTarget::Stay),
        "pms_entry" => Some(TodayRecordTarget::Entry),
        "pms_hotel_sources" => Some(TodayRecordTarget::HotelSources),
        "pms_hotel_record" => Some(TodayRecordTarget::HotelRecord),
        _ => None,
    }
}

pub fn today_record_section_ok(section: &str) -> bool {
    section == "overview"
}

pub fn today_record_labels(kind: &str) -> (&'static str, &'static str) {
    match today_record_target(kind) {
        Some(TodayRecordTarget::HotelSources) => ("Hotel sources", "Hotel sources not found"),
        Some(TodayRecordTarget::HotelRecord) => ("Hotel setup", "Hotel not found"),
        Some(TodayRecordTarget::Entry) => ("Guest account entry", "Entry not found"),
        _ => ("Stay", "Stay not found"),
    }
}

#[allow(non_snake_case)]
pub fn TodayRecordSection(
    port: Arc<dyn PmsPort>,
    holding_slug: String,
    id: String,
    record_kind: String,
    section: String,
) -> Element {
    let target = if today_record_section_ok(&section) {
        today_record_target(&record_kind)
    } else {
        None
    };
    let target = match target {
        Some(TodayRecordTarget::HotelSources) if id.is_empty() => None,
        other => other,
    };
    let (fallback_title, fallback_label) = today_record_labels(&record_kind);
    let fallback_aria = format!("{fallback_title} record");
    let body = match target {
        Some(TodayRecordTarget::Stay) => rsx! { { StayRecord(port, holding_slug, id) } },
        Some(TodayRecordTarget::Entry) => rsx! { { EntryRecord(port, holding_slug, id) } },
        Some(TodayRecordTarget::HotelSources) => rsx! { { Today(port, holding_slug) } },
        Some(TodayRecordTarget::HotelRecord) => {
            rsx! { { HotelSetupRecord(port, holding_slug, id) } }
        }
        None => rsx! {
            div { class: "pms-root",
                style { "{CSS}" }
                {head(fallback_title, &holding_slug)}
                section { class: "pms-card", aria_label: "{fallback_aria}",
                    {not_found(fallback_label)}
                }
            }
        },
    };
    rsx! { {body} }
}

#[allow(non_snake_case)]
fn ChargeAddForm(
    port: Arc<dyn PmsPort>,
    account: GuestAccount,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let mut d_desc = use_signal(String::new);
    let mut d_price = use_signal(String::new);
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let desc_now = d_desc.read().clone();
    let price_now = d_price.read().clone();
    let can_add = allowed && can_charge_add(&account.state);
    let account_id = account.id.clone();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Add service charge" }
            if !allowed {
                p { class: "pms-muted", "Charges need the cashier permission in this workspace." }
            } else if !can_charge_add(&account.state) {
                p { class: "pms-muted", "Charges can be added only while this guest account is open." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "pms-charge-desc",
                    "Item"
                    input {
                        id: "pms-charge-desc",
                        class: "pms-input",
                        r#type: "text",
                        value: "{desc_now}",
                        disabled: state.locked || !can_add,
                        oninput: move |event| d_desc.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-charge-price",
                    "Price ({account.currency})"
                    input {
                        id: "pms-charge-price",
                        class: "pms-input",
                        r#type: "text",
                        inputmode: "decimal",
                        placeholder: "0.00",
                        value: "{price_now}",
                        disabled: state.locked || !can_add,
                        oninput: move |event| d_price.set(event.value()),
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: state.submitting || state.uncertain || !can_add,
                    onclick: {
                        let account_id = account_id.clone();
                        move |_| {
                            let description = d_desc.read().trim().to_owned();
                            match parse_minor(&d_price.read()) {
                                Some(price_minor) if price_minor > 0 => {
                                    if description.is_empty() || description.chars().count() > 2000 {
                                        sub.validation.set(Some("Describe this charge (up to 2000 characters).".to_owned()));
                                    } else {
                                        sub.queue.call((account_id.clone(), SectionAction::ChargeAdd {
                                            account_id: account_id.clone(),
                                            price_minor,
                                            description,
                                        }));
                                    }
                                }
                                _ => sub.validation.set(Some("Enter a charge amount above zero, like 250 or 250.50.".to_owned())),
                            }
                        }
                    },
                    if state.submitting { "Working…" } else { "Add charge" }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

fn AdjustmentForm(
    port: Arc<dyn PmsPort>,
    account: GuestAccount,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let mut d_desc = use_signal(String::new);
    let mut d_net = use_signal(String::new);
    let mut d_service = use_signal(String::new);
    let mut d_tax = use_signal(String::new);
    let mut d_total = use_signal(String::new);
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let desc_now = d_desc.read().clone();
    let net_now = d_net.read().clone();
    let service_now = d_service.read().clone();
    let tax_now = d_tax.read().clone();
    let total_now = d_total.read().clone();
    let can_post = allowed && can_adjustment(&account.state);
    let account_id = account.id.clone();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Posted adjustment" }
            if !allowed {
                p { class: "pms-muted", "Adjustments need the cashier permission in this workspace." }
            } else if !can_adjustment(&account.state) {
                p { class: "pms-muted", "Adjustments can be posted only while this guest account is open." }
            }
            p { class: "pms-muted", "Post a signed entry to this bill. Negative amounts reduce the balance; net, service and tax must add up to the total." }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "pms-acct-adjust-desc",
                    "Description"
                    input {
                        id: "pms-acct-adjust-desc",
                        class: "pms-input",
                        r#type: "text",
                        value: "{desc_now}",
                        disabled: state.locked || !can_post,
                        oninput: move |event| d_desc.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-acct-adjust-net",
                    "Net ({account.currency})"
                    input {
                        id: "pms-acct-adjust-net",
                        class: "pms-input",
                        r#type: "text",
                        inputmode: "decimal",
                        placeholder: "0.00",
                        value: "{net_now}",
                        disabled: state.locked || !can_post,
                        oninput: move |event| d_net.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-acct-adjust-service",
                    "Service ({account.currency})"
                    input {
                        id: "pms-acct-adjust-service",
                        class: "pms-input",
                        r#type: "text",
                        inputmode: "decimal",
                        placeholder: "0.00",
                        value: "{service_now}",
                        disabled: state.locked || !can_post,
                        oninput: move |event| d_service.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-acct-adjust-tax",
                    "Tax ({account.currency})"
                    input {
                        id: "pms-acct-adjust-tax",
                        class: "pms-input",
                        r#type: "text",
                        inputmode: "decimal",
                        placeholder: "0.00",
                        value: "{tax_now}",
                        disabled: state.locked || !can_post,
                        oninput: move |event| d_tax.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-acct-adjust-total",
                    "Total ({account.currency})"
                    input {
                        id: "pms-acct-adjust-total",
                        class: "pms-input",
                        r#type: "text",
                        inputmode: "decimal",
                        placeholder: "-250.00 or 250.00",
                        value: "{total_now}",
                        disabled: state.locked || !can_post,
                        oninput: move |event| d_total.set(event.value()),
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: state.submitting || state.uncertain || !can_post,
                    onclick: {
                        let account_id = account_id.clone();
                        move |_| {
                            let description = d_desc.read().trim().to_owned();
                            let parsed = (
                                parse_signed_minor(&d_net.read()),
                                parse_signed_minor(&d_service.read()),
                                parse_signed_minor(&d_tax.read()),
                                parse_signed_minor(&d_total.read()),
                            );
                            match parsed {
                                (Some(net_minor), Some(service_minor), Some(tax_minor), Some(total_minor)) => {
                                    if description.is_empty() || description.chars().count() > 2000 {
                                        sub.validation.set(Some("Describe this adjustment (up to 2000 characters).".to_owned()));
                                    } else if total_minor == 0 {
                                        sub.validation.set(Some("Enter an adjustment above or below zero.".to_owned()));
                                    } else if net_minor
                                        .checked_add(service_minor)
                                        .and_then(|sum| sum.checked_add(tax_minor))
                                        != Some(total_minor)
                                    {
                                        sub.validation.set(Some("Net, service and tax must add up to the total.".to_owned()));
                                    } else {
                                        sub.queue.call((account_id.clone(), SectionAction::GuestAccountAdjustment {
                                            account_id: account_id.clone(),
                                            original_entry_id: None,
                                            description,
                                            net_minor,
                                            service_minor,
                                            tax_minor,
                                            total_minor,
                                        }));
                                    }
                                }
                                _ => sub.validation.set(Some("Enter each amount like -250, 250 or 250.50.".to_owned())),
                            }
                        }
                    },
                    if state.submitting { "Working…" } else { "Post adjustment" }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

fn ReverseEntryForm(
    port: Arc<dyn PmsPort>,
    account: GuestAccount,
    entries: Vec<Entry>,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let mut d_entry = use_signal(String::new);
    let mut d_desc = use_signal(String::new);
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let busy = state.submitting || state.uncertain;
    let reversible = reversible_entries(&entries);
    let entry_now = d_entry.read().clone();
    let desc_now = d_desc.read().clone();
    let first_entry = reversible.first().map(|item| item.id.clone()).unwrap_or_default();
    let entry_id = if reversible.iter().any(|item| item.id == entry_now) {
        entry_now
    } else {
        first_entry
    };
    let can_reverse = allowed && can_adjustment(&account.state) && !reversible.is_empty();
    let entry_choices = reversible.clone();
    let click_account = account.clone();
    let click_entries = reversible.clone();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Reverse a charge" }
            if !allowed {
                p { class: "pms-muted", "Reversals need the cashier permission in this workspace." }
            } else if !can_adjustment(&account.state) {
                p { class: "pms-muted", "Charges can be reversed only while this guest account is open." }
            } else if reversible.is_empty() {
                p { class: "pms-muted", "This bill has no charge that can be reversed." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "pms-acct-reverse-entry",
                    "Charge"
                    select {
                        id: "pms-acct-reverse-entry",
                        class: "pms-input",
                        value: "{entry_id}",
                        disabled: state.locked || !can_reverse,
                        onchange: move |event| d_entry.set(event.value()),
                        for entry in entry_choices.clone() {
                            option { key: "{entry.id}", value: "{entry.id}", "{entry.description} · {money(entry.total_minor, &entry.currency)}" }
                        }
                    }
                }
                label { class: "pms-form-field", for: "pms-acct-reverse-desc",
                    "Reason"
                    input {
                        id: "pms-acct-reverse-desc",
                        class: "pms-input",
                        r#type: "text",
                        value: "{desc_now}",
                        disabled: state.locked || !can_reverse,
                        oninput: move |event| d_desc.set(event.value()),
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: busy || !can_reverse,
                    onclick: move |_| {
                        let description = d_desc.read().trim().to_owned();
                        let entry = click_entries.iter().find(|item| item.id == entry_id);
                        match entry {
                            Some(entry) => {
                                if description.is_empty() || description.chars().count() > 2000 {
                                    sub.validation.set(Some("Give a reason for this reversal (up to 2000 characters).".to_owned()));
                                } else {
                                    let (net_minor, service_minor, tax_minor, total_minor) =
                                        reversal_components(entry);
                                    sub.queue.call((click_account.id.clone(), SectionAction::GuestAccountAdjustment {
                                        account_id: click_account.id.clone(),
                                        original_entry_id: Some(entry.id.clone()),
                                        description,
                                        net_minor,
                                        service_minor,
                                        tax_minor,
                                        total_minor,
                                    }));
                                }
                            }
                            _ => sub.validation.set(Some("Choose a charge on this bill to reverse.".to_owned())),
                        }
                    },
                    if state.submitting { "Working…" } else { "Reverse charge" }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

fn PaymentForm(
    port: Arc<dyn PmsPort>,
    account: GuestAccount,
    shifts: Vec<Shift>,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let first_shift = shifts.first().map(|shift| shift.id.clone()).unwrap_or_default();
    let mut d_amount = use_signal(String::new);
    let mut d_method = use_signal(|| "cash".to_owned());
    let mut d_reference = use_signal(String::new);
    let mut d_shift = use_signal(|| first_shift.clone());
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let amount_now = d_amount.read().clone();
    let method_now = d_method.read().clone();
    let reference_now = d_reference.read().clone();
    let shift_now = d_shift.read().clone();
    let shift_effective = if shift_now.trim().is_empty() {
        first_shift.clone()
    } else {
        shift_now
    };
    let can_pay = allowed && can_charge_add(&account.state) && !shifts.is_empty();
    let queue = sub.queue;
    let mut validation = sub.validation;
    let account_id = account.id.clone();
    let shift_choices = shifts.clone();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Receive payment or deposit" }
            if !allowed {
                p { class: "pms-muted", "Payments need the cashier permission in this workspace." }
            } else if !can_charge_add(&account.state) {
                p { class: "pms-muted", "Payments can be received only while this guest account is open." }
            } else if shifts.is_empty() {
                p { class: "pms-muted", "Open your cashier shift for the current business date first — payments post to that shift." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "pms-pay-amount",
                    "Amount ({account.currency})"
                    input {
                        id: "pms-pay-amount",
                        class: "pms-input",
                        r#type: "text",
                        inputmode: "decimal",
                        placeholder: "0.00",
                        value: "{amount_now}",
                        disabled: state.locked || !can_pay,
                        oninput: move |event| d_amount.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-pay-method",
                    "How the guest paid"
                    select {
                        id: "pms-pay-method",
                        class: "pms-input",
                        value: "{method_now}",
                        disabled: state.locked || !can_pay,
                        onchange: move |event| d_method.set(event.value()),
                        for method in PAYMENT_METHODS {
                            option { key: "{method}", value: "{method}", "{payment_method_label(method)}" }
                        }
                    }
                }
                label { class: "pms-form-field", for: "pms-pay-reference",
                    "Transfer or EDC reference"
                    input {
                        id: "pms-pay-reference",
                        class: "pms-input",
                        r#type: "text",
                        value: "{reference_now}",
                        disabled: state.locked || !can_pay,
                        oninput: move |event| d_reference.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-pay-shift",
                    "Cashier shift"
                    select {
                        id: "pms-pay-shift",
                        class: "pms-input",
                        value: "{shift_effective}",
                        disabled: state.locked || !can_pay,
                        onchange: move |event| d_shift.set(event.value()),
                        for shift in shift_choices.clone() {
                            option { key: "{shift.id}", value: "{shift.id}", "{shift.name}" }
                        }
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: state.submitting || state.uncertain || !can_pay,
                    onclick: {
                        let account_id = account_id.clone();
                        let shift_effective = shift_effective.clone();
                        move |_| {
                            match payment_terms(&d_amount.read(), &d_method.read(), &d_reference.read(), &shift_effective) {
                                Ok((amount_minor, reference)) => {
                                    let picked = d_shift.read().clone();
                                    let shift_id = if picked.trim().is_empty() { shift_effective.clone() } else { picked };
                                    queue.call((account_id.clone(), SectionAction::PaymentReceive {
                                        account_id: account_id.clone(),
                                        amount_minor,
                                        method: d_method.read().clone(),
                                        reference,
                                        shift_id,
                                    }));
                                }
                                Err(message) => validation.set(Some(message)),
                            }
                        }
                    },
                    if state.submitting { "Working…" } else { "Receive payment" }
                }
                button {
                    class: "pms-btn",
                    disabled: state.submitting || state.uncertain || !can_pay,
                    onclick: {
                        let account_id = account_id.clone();
                        let shift_effective = shift_effective.clone();
                        move |_| {
                            match payment_terms(&d_amount.read(), &d_method.read(), &d_reference.read(), &shift_effective) {
                                Ok((amount_minor, reference)) => {
                                    let picked = d_shift.read().clone();
                                    let shift_id = if picked.trim().is_empty() { shift_effective.clone() } else { picked };
                                    queue.call((account_id.clone(), SectionAction::PaymentDeposit {
                                        account_id: account_id.clone(),
                                        amount_minor,
                                        method: d_method.read().clone(),
                                        reference,
                                        shift_id,
                                    }));
                                }
                                Err(message) => validation.set(Some(message)),
                            }
                        }
                    },
                    if state.submitting { "Working…" } else { "Receive deposit" }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

fn ApplyDepositForm(
    port: Arc<dyn PmsPort>,
    account: GuestAccount,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let mut d_amount = use_signal(String::new);
    let mut d_reason = use_signal(String::new);
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let amount_now = d_amount.read().clone();
    let reason_now = d_reason.read().clone();
    let can_apply = allowed && can_charge_add(&account.state) && can_apply_deposit(&account, 1);
    let click_account = account.clone();
    let account_id = account.id.clone();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Apply deposit to balance due" }
            if !allowed {
                p { class: "pms-muted", "Applying a deposit needs the cashier permission in this workspace." }
            } else if !can_charge_add(&account.state) {
                p { class: "pms-muted", "A deposit can be applied only while this guest account is open." }
            } else if account.deposit_minor.is_none() || account.due_minor.is_none() {
                p { class: "pms-muted", "Deposit and balance figures are not visible in this workspace." }
            } else if !can_apply_deposit(&account, 1) {
                p { class: "pms-muted", "No deposit is held against a balance due on this guest account, so there is nothing to apply." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "pms-dep-amount",
                    "Amount ({account.currency})"
                    input {
                        id: "pms-dep-amount",
                        class: "pms-input",
                        r#type: "text",
                        inputmode: "decimal",
                        placeholder: "0.00",
                        value: "{amount_now}",
                        disabled: state.locked || !can_apply,
                        oninput: move |event| d_amount.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-dep-reason",
                    "Reason"
                    input {
                        id: "pms-dep-reason",
                        class: "pms-input",
                        r#type: "text",
                        value: "{reason_now}",
                        disabled: state.locked || !can_apply,
                        oninput: move |event| d_reason.set(event.value()),
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: state.submitting || state.uncertain || !can_apply,
                    onclick: {
                        let account_id = account_id.clone();
                        move |_| {
                            let reason = d_reason.read().trim().to_owned();
                            match parse_minor(&d_amount.read()).filter(|amount| *amount > 0) {
                                Some(amount_minor) if can_apply_deposit(&click_account, amount_minor) => {
                                    if reason.is_empty() || reason.chars().count() > 2000 {
                                        sub.validation.set(Some("Give a reason for applying the deposit (up to 2000 characters).".to_owned()));
                                    } else {
                                        sub.queue.call((account_id.clone(), SectionAction::PaymentApplyDeposit {
                                            account_id: account_id.clone(),
                                            amount_minor,
                                            reason,
                                        }));
                                    }
                                }
                                Some(_) => sub.validation.set(Some("This cannot exceed the deposit held or the balance due on this guest account.".to_owned())),
                                None => sub.validation.set(Some("Enter an amount above zero, like 250 or 250.50.".to_owned())),
                            }
                        }
                    },
                    if state.submitting { "Working…" } else { "Apply deposit" }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

fn RefundRequestForm(
    port: Arc<dyn PmsPort>,
    account: GuestAccount,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let mut d_pocket = use_signal(|| "advance".to_owned());
    let mut d_amount = use_signal(String::new);
    let mut d_reason = use_signal(String::new);
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let pocket_now = d_pocket.read().clone();
    let amount_now = d_amount.read().clone();
    let reason_now = d_reason.read().clone();
    let can_request = allowed && can_charge_add(&account.state);
    let click_account = account.clone();
    let account_id = account.id.clone();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Request refund" }
            if !allowed {
                p { class: "pms-muted", "Refunds need the cashier permission in this workspace." }
            } else if !can_charge_add(&account.state) {
                p { class: "pms-muted", "A refund can be requested only while this guest account is open." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "pms-refund-pocket",
                    "Fund type"
                    select {
                        id: "pms-refund-pocket",
                        class: "pms-input",
                        value: "{pocket_now}",
                        disabled: state.locked || !can_request,
                        onchange: move |event| d_pocket.set(event.value()),
                        for pocket in REFUND_POCKETS {
                            option { key: "{pocket}", value: "{pocket}", "{pocket}" }
                        }
                    }
                }
                label { class: "pms-form-field", for: "pms-refund-amount",
                    "Amount ({account.currency})"
                    input {
                        id: "pms-refund-amount",
                        class: "pms-input",
                        r#type: "text",
                        inputmode: "decimal",
                        placeholder: "0.00",
                        value: "{amount_now}",
                        disabled: state.locked || !can_request,
                        oninput: move |event| d_amount.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-refund-reason",
                    "Reason"
                    input {
                        id: "pms-refund-reason",
                        class: "pms-input",
                        r#type: "text",
                        value: "{reason_now}",
                        disabled: state.locked || !can_request,
                        oninput: move |event| d_reason.set(event.value()),
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: state.submitting || state.uncertain || !can_request,
                    onclick: {
                        let account_id = account_id.clone();
                        move |_| {
                            let pocket = d_pocket.read().clone();
                            let reason = d_reason.read().trim().to_owned();
                            match parse_minor(&d_amount.read()).filter(|amount| *amount > 0) {
                                Some(amount_minor) if can_refund_request(&click_account, &pocket, amount_minor) => {
                                    if reason.is_empty() || reason.chars().count() > 2000 {
                                        sub.validation.set(Some("Give a reason for this refund (up to 2000 characters).".to_owned()));
                                    } else {
                                        sub.queue.call((account_id.clone(), SectionAction::RefundRequest {
                                            account_id: account_id.clone(),
                                            amount_minor,
                                            pocket: pocket.clone(),
                                            reason,
                                        }));
                                    }
                                }
                                Some(_) => {
                                    let balance = if pocket == "deposit" { click_account.deposit_minor } else { click_account.advance_minor };
                                    if balance.is_none() {
                                        sub.validation.set(Some("Fund balances are not visible in this workspace.".to_owned()));
                                    } else {
                                        sub.validation.set(Some(format!("This exceeds the {pocket} balance held on this guest account.")));
                                    }
                                }
                                None => sub.validation.set(Some("Enter a refund amount above zero, like 250 or 250.50.".to_owned())),
                            }
                        }
                    },
                    if state.submitting { "Working…" } else { "Request refund" }
                }
            }
            p { class: "pms-muted", "A refund is paid only after a different approver approves this request below." }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn RefundDecisionActions(
    port: Arc<dyn PmsPort>,
    refund: Refund,
    currency: String,
    permissions: Vec<String>,
    user_id: String,
    done: Callback<()>,
) -> Element {
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let busy = state.submitting || state.uncertain;
    let decide_ok = can_refund_decide(&refund, &permissions, &user_id);
    let approve_ok = can_approve(&permissions);
    let refund_id = refund.id.clone();
    let row = refund_row(&refund, &currency);
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Refund request" }
            div { class: "pms-field",
                dt { "{row.title}" }
                dd { "{row.sub} · {row.amount}" }
            }
            if !approve_ok {
                p { class: "pms-muted", "Approving or rejecting a refund needs the approve permission in this workspace." }
            } else if refund.state == "requested" && !decide_ok {
                p { class: "pms-muted", "A different approver must decide this refund — the requester cannot approve it." }
            }
            div { class: "pms-action-form",
                button {
                    class: "pms-btn",
                    disabled: busy || !decide_ok,
                    onclick: {
                        let refund_id = refund_id.clone();
                        move |_| sub.queue.call((refund_id.clone(), SectionAction::RefundApprove { refund_id: refund_id.clone() }))
                    },
                    if state.submitting { "Working…" } else { "Approve refund" }
                }
                button {
                    class: "pms-btn pms-btn-ghost",
                    disabled: busy || !decide_ok,
                    onclick: {
                        let refund_id = refund_id.clone();
                        move |_| sub.queue.call((refund_id.clone(), SectionAction::RefundReject { refund_id: refund_id.clone() }))
                    },
                    "Reject refund"
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn RefundPayForm(
    port: Arc<dyn PmsPort>,
    refund: Refund,
    account: GuestAccount,
    shifts: Vec<Shift>,
    permissions: Vec<String>,
    done: Callback<()>,
) -> Element {
    let first_shift = shifts.first().map(|shift| shift.id.clone()).unwrap_or_default();
    let mut d_method = use_signal(|| "cash".to_owned());
    let mut d_reference = use_signal(String::new);
    let mut d_shift = use_signal(|| first_shift.clone());
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let method_now = d_method.read().clone();
    let reference_now = d_reference.read().clone();
    let shift_now = d_shift.read().clone();
    let shift_effective = if shift_now.trim().is_empty() {
        first_shift.clone()
    } else {
        shift_now
    };
    let picked_shift = shifts.iter().find(|shift| shift.id == shift_effective);
    let cashier_ok = can_cashier(&permissions);
    let can_pay = picked_shift.is_some_and(|shift| {
        can_refund_pay(&refund, &account, &permissions, &method_now, Some(shift))
    });
    let cash_short = method_now == "cash"
        && picked_shift.is_some_and(|shift| shift.cash_minor < refund.amount_minor);
    let refund_id = refund.id.clone();
    let shift_choices = shifts.clone();
    let row = refund_row(&refund, &account.currency);
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Pay approved refund" }
            div { class: "pms-field",
                dt { "{row.title}" }
                dd { "{row.sub} · {row.amount}" }
            }
            if !cashier_ok {
                p { class: "pms-muted", "Paying a refund needs the cashier permission in this workspace." }
            } else if !can_charge_add(&account.state) {
                p { class: "pms-muted", "A refund can be paid only while this guest account is open." }
            } else if shifts.is_empty() {
                p { class: "pms-muted", "Open your cashier shift for the current business date first — refunds are paid from that shift." }
            } else if cash_short {
                p { class: "pms-muted", "This shift holds less cash than the refund. Collect cash or pay by transfer or EDC instead." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "pms-refund-pay-method-{refund.id}",
                    "How the refund was paid"
                    select {
                        id: "pms-refund-pay-method-{refund.id}",
                        class: "pms-input",
                        value: "{method_now}",
                        disabled: state.locked || !can_pay,
                        onchange: move |event| d_method.set(event.value()),
                        for method in PAYMENT_METHODS {
                            option { key: "{method}", value: "{method}", "{payment_method_label(method)}" }
                        }
                    }
                }
                label { class: "pms-form-field", for: "pms-refund-pay-reference-{refund.id}",
                    "Transfer or EDC reference"
                    input {
                        id: "pms-refund-pay-reference-{refund.id}",
                        class: "pms-input",
                        r#type: "text",
                        value: "{reference_now}",
                        disabled: state.locked || !can_pay,
                        oninput: move |event| d_reference.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-refund-pay-shift-{refund.id}",
                    "Cashier shift"
                    select {
                        id: "pms-refund-pay-shift-{refund.id}",
                        class: "pms-input",
                        value: "{shift_effective}",
                        disabled: state.locked || !can_pay,
                        onchange: move |event| d_shift.set(event.value()),
                        for shift in shift_choices.clone() {
                            option { key: "{shift.id}", value: "{shift.id}", "{shift.name}" }
                        }
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: state.submitting || state.uncertain || !can_pay,
                    onclick: {
                        let refund_id = refund_id.clone();
                        let shift_effective = shift_effective.clone();
                        move |_| {
                            let reference = d_reference.read().trim().to_owned();
                            let method = d_method.read().clone();
                            let picked = d_shift.read().clone();
                            let shift_id = if picked.trim().is_empty() { shift_effective.clone() } else { picked };
                            if method != "cash" && reference.is_empty() {
                                sub.validation.set(Some("Enter the transfer or EDC reference.".to_owned()));
                            } else if shift_id.trim().is_empty() {
                                sub.validation.set(Some("Choose your open cashier shift.".to_owned()));
                            } else {
                                sub.queue.call((refund_id.clone(), SectionAction::RefundPay {
                                    refund_id: refund_id.clone(),
                                    method,
                                    reference,
                                    shift_id,
                                }));
                            }
                        }
                    },
                    if state.submitting { "Working…" } else { "Pay refund" }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

struct RefundRecordData {
    refund: Option<Refund>,
    counter: Option<CounterRefund>,
    account: Option<GuestAccount>,
    permissions: Vec<String>,
    user_id: String,
    shifts: Vec<Shift>,
    currency: String,
}

fn refund_detail(refund: &Refund, currency: &str) -> Element {
    let amount = money(refund.amount_minor, currency);
    rsx! {
        dl { class: "pms-fields",
            div { class: "pms-field", dt { "State" } dd { "{refund_state_label(&refund.state)}" } }
            div { class: "pms-field", dt { "Fund type" } dd { "{refund.pocket}" } }
            div { class: "pms-field", dt { "Amount" } dd { "{amount}" } }
            div { class: "pms-field", dt { "Guest account" } dd { "{refund.guest_account_id}" } }
            if !refund.reason.trim().is_empty() {
                div { class: "pms-field", dt { "Reason" } dd { "{refund.reason}" } }
            }
            div { class: "pms-field", dt { "Requested by" } dd { "{refund.requested_by}" } }
            if !refund.approved_by.trim().is_empty() {
                div { class: "pms-field", dt { "Approved by" } dd { "{refund.approved_by}" } }
            }
        }
    }
}

fn counter_refund_detail(counter: &CounterRefund) -> Element {
    let amount = money(counter_refund_amount(counter), "THB");
    rsx! {
        dl { class: "pms-fields",
            div { class: "pms-field", dt { "Payment" } dd { "{counter.id}" } }
            div { class: "pms-field", dt { "Amount" } dd { "{amount}" } }
            div { class: "pms-field", dt { "Reason" } dd { "{counter_refund_reason(counter)}" } }
            div { class: "pms-field", dt { "Status" } dd { "{refund_state_label(&counter.refund_state)}" } }
            if let Some(error) = counter.last_error.as_deref().filter(|text| !text.trim().is_empty()) {
                div { class: "pms-field", dt { "Error" } dd { "{error}" } }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PmsRefundRecord(
    port: Arc<dyn PmsPort>,
    holding_slug: String,
    refund_id: String,
) -> Element {
    let scope = format!("{}\u{1f}{refund_id}", night_scope_key(&holding_slug, &port));
    rsx! {
        PmsRefundRecordBodyView { key: "{scope}", port: Port(port), holding_slug: holding_slug, refund_id: refund_id }
    }
}

#[component]
fn PmsRefundRecordBodyView(port: Port, holding_slug: String, refund_id: String) -> Element {
    PmsRefundRecordBody(port.0, holding_slug, refund_id)
}

#[component]
fn RefundDecisionView(
    port: Port,
    refund: Refund,
    currency: String,
    permissions: Vec<String>,
    user_id: String,
    done: Callback<()>,
) -> Element {
    RefundDecisionActions(port.0, refund, currency, permissions, user_id, done)
}

#[component]
fn RefundPayFormView(
    port: Port,
    refund: Refund,
    account: GuestAccount,
    shifts: Vec<Shift>,
    permissions: Vec<String>,
    done: Callback<()>,
) -> Element {
    RefundPayForm(port.0, refund, account, shifts, permissions, done)
}

#[component]
fn RefundPayView(
    port: Port,
    refund: Refund,
    account: Option<GuestAccount>,
    shifts: Vec<Shift>,
    permissions: Vec<String>,
    done: Callback<()>,
) -> Element {
    match account {
        Some(account) => rsx! {
            RefundPayFormView {
                port: port,
                refund: refund,
                account: account,
                shifts: shifts,
                permissions: permissions,
                done: done,
            }
        },
        None => rsx! {
            p { class: "pms-muted", "The guest account details are unavailable — open the guest account to pay this refund." }
        },
    }
}

#[allow(non_snake_case)]
fn PmsRefundRecordBody(
    port: Arc<dyn PmsPort>,
    holding_slug: String,
    refund_id: String,
) -> Element {
    let stamp_now = format!("{}\u{1f}{refund_id}", night_scope_key(&holding_slug, &port));
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let first = port.clone();
    let want = refund_id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let stamp = live_stamp.read().clone();
            if want.is_empty() {
                return (Some(stamp), Ok(None));
            }
            let (guest, list_error) = match p.list_refunds().await {
                Ok(refunds) => (
                    picked_refund(&want, find_refund(&refunds, &want)).cloned(),
                    None,
                ),
                Err(error) => (None, Some(error)),
            };
            let value = match guest {
                Some(refund) => {
                    let cashier: Option<CashierPage> = p.list_cashier(None).await.ok();
                    let account_id = refund.guest_account_id.clone();
                    let account = p
                        .get_guest_account(&account_id)
                        .await
                        .ok()
                        .flatten()
                        .map(|detail| detail.account);
                    let currency = account
                        .as_ref()
                        .map(|item| item.currency.clone())
                        .filter(|item| !item.trim().is_empty())
                        .or_else(|| cashier.as_ref().map(|page| page.currency.clone()))
                        .unwrap_or_default();
                    let permissions = cashier
                        .as_ref()
                        .map(|page| page.permissions.clone())
                        .unwrap_or_default();
                    let user_id = cashier
                        .as_ref()
                        .map(|page| page.user_id.clone())
                        .unwrap_or_default();
                    let shifts = cashier.as_ref().map(own_open_shifts).unwrap_or_default();
                    Ok(Some(RefundRecordData {
                        refund: Some(refund),
                        counter: None,
                        account,
                        permissions,
                        user_id,
                        shifts,
                        currency,
                    }))
                }
                None => {
                    match refund_record_counter_fallback(
                        &want,
                        list_error,
                        p.get_counter_refund(&want).await,
                    ) {
                        Ok(Some(counter)) => Ok(Some(RefundRecordData {
                            refund: None,
                            counter: Some(counter),
                            account: None,
                            permissions: Vec::new(),
                            user_id: String::new(),
                            shifts: Vec::new(),
                            currency: "THB".to_owned(),
                        })),
                        Ok(None) => Ok(None),
                        Err(error) => Err(error),
                    }
                }
            };
            (Some(stamp), value)
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let fresh = match (*got).as_ref() {
        Some((Some(stamp), value)) if *stamp == stamp_now => Some(value),
        _ => None,
    };
    let body: Element = if refund_id.is_empty() {
        not_found("Refund not found")
    } else {
        match view(fresh) {
            View::Wait => rsx! { p { class: "pms-muted", "Loading…" } },
            View::Fail(error) => fail_block(error, retry),
            View::Ready(Some(data)) if data.counter.is_some() => {
                let counter = data.counter.as_ref().expect("counter refund record");
                rsx! {
                    div {
                        {counter_refund_detail(counter)}
                    }
                }
            }
            View::Ready(Some(data)) => {
                let refund = data.refund.as_ref().expect("guest refund record");
                let currency = data.currency.clone();
                let action_view: Element = match refund_record_action(&refund.state) {
                    RefundAction::Decide => rsx! {
                        RefundDecisionView {
                            port: Port(port.clone()),
                            refund: refund.clone(),
                            currency: currency.clone(),
                            permissions: data.permissions.clone(),
                            user_id: data.user_id.clone(),
                            done: refresh,
                        }
                    },
                    RefundAction::Pay => rsx! {
                        RefundPayView {
                            port: Port(port.clone()),
                            refund: refund.clone(),
                            account: data.account.clone(),
                            shifts: data.shifts.clone(),
                            permissions: data.permissions.clone(),
                            done: refresh,
                        }
                    },
                    RefundAction::None => rsx! {},
                };
                rsx! {
                    div {
                        {refund_detail(refund, &currency)}
                        {action_view}
                    }
                }
            }
            View::Ready(None) => not_found("Refund not found"),
        }
    };
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Refund", &holding_slug)}
            section { class: "pms-card", aria_label: "Refund record",
                {body}
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PmsRefundRecordSection(
    port: Arc<dyn PmsPort>,
    holding_slug: String,
    refund_id: String,
    section: String,
) -> Element {
    if refund_record_section_ok(&section) {
        rsx! {
            { PmsRefundRecord(port, holding_slug, refund_id) }
        }
    } else {
        rsx! {
            div { class: "pms-root",
                style { "{CSS}" }
                {head("Refund", &holding_slug)}
                section { class: "pms-card", aria_label: "Refund record",
                    {not_found("Refund not found")}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
fn AccountCreateForm(
    port: Arc<dyn PmsPort>,
    guests: Vec<Guest>,
    reservations: Vec<Reservation>,
    waiting: bool,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let mut d_guest = use_signal(String::new);
    let mut d_res = use_signal(String::new);
    let mut d_name = use_signal(String::new);
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let busy = state.submitting || state.uncertain;
    let guest_now = d_guest.read().clone();
    let res_now = d_res.read().clone();
    let name_now = d_name.read().clone();
    let first_guest = guests.first().map(|guest| guest.id.clone()).unwrap_or_default();
    let guest_id = if guest_now.trim().is_empty() { first_guest.clone() } else { guest_now };
    let res_opts: Vec<Reservation> = reservations
        .iter()
        .filter(|item| item.guest_id == guest_id)
        .cloned()
        .collect();
    let reservation_id = if res_opts.iter().any(|item| item.id == res_now) {
        res_now.clone()
    } else {
        String::new()
    };
    let can_create = allowed && !waiting && !guests.is_empty();
    let guest_choices = guests.clone();
    let res_choices = res_opts.clone();
    rsx! {
        div { class: "pms-actions",
            if !allowed {
                p { class: "pms-muted", "New guest accounts need the cashier permission in this workspace." }
            } else if waiting {
                p { class: "pms-muted", "Guest and booking choices are still loading." }
            } else if guests.is_empty() {
                p { class: "pms-muted", "No guests are available to open a guest account for." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "pms-acct-new-guest",
                    "Guest"
                    select {
                        id: "pms-acct-new-guest",
                        class: "pms-input",
                        value: "{guest_id}",
                        disabled: state.locked || !can_create,
                        onchange: move |event| d_guest.set(event.value()),
                        for guest in guest_choices.clone() {
                            option { key: "{guest.id}", value: "{guest.id}", "{guest.name}" }
                        }
                    }
                }
                label { class: "pms-form-field", for: "pms-acct-new-res",
                    "Booking (optional)"
                    select {
                        id: "pms-acct-new-res",
                        class: "pms-input",
                        value: "{reservation_id}",
                        disabled: state.locked || !can_create,
                        onchange: move |event| d_res.set(event.value()),
                        option { key: "none", value: "", "No booking" }
                        for res in res_choices.clone() {
                            option { key: "{res.id}", value: "{res.id}", "{res.number} · {reservation_state_label(&res.state)}" }
                        }
                    }
                }
                label { class: "pms-form-field", for: "pms-acct-new-name",
                    "Bill name"
                    input {
                        id: "pms-acct-new-name",
                        class: "pms-input",
                        r#type: "text",
                        value: "{name_now}",
                        disabled: state.locked || !can_create,
                        oninput: move |event| d_name.set(event.value()),
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: busy || !can_create,
                    onclick: move |_| {
                        let name = d_name.read().trim().to_owned();
                        let picked_res = d_res.read().clone();
                        let linked = reservations
                            .iter()
                            .find(|item| item.id == picked_res)
                            .is_none_or(|item| item.guest_id == guest_id);
                        if guest_id.trim().is_empty() {
                            sub.validation.set(Some("Choose a guest for this guest account.".to_owned()));
                        } else if !linked {
                            sub.validation.set(Some("That booking belongs to another guest.".to_owned()));
                        } else if name.is_empty() || name.chars().count() > 2000 {
                            sub.validation.set(Some("Enter the guest account name (up to 2000 characters).".to_owned()));
                        } else {
                            let reservation_id = if picked_res.trim().is_empty() { String::new() } else { picked_res };
                            sub.queue.call((String::new(), SectionAction::GuestAccountCreate {
                                guest_id: guest_id.clone(),
                                reservation_id,
                                name,
                            }));
                        }
                    },
                    if state.submitting { "Working…" } else { "Create guest account" }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn AccountRenameForm(
    port: Arc<dyn PmsPort>,
    account: GuestAccount,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let init_name = account.name.clone();
    let mut d_name = use_signal(|| init_name);
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let busy = state.submitting || state.uncertain;
    let name_now = d_name.read().clone();
    let can_rename = allowed && can_account_rename(&account);
    let account_id = account.id.clone();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Bill name" }
            if !allowed {
                p { class: "pms-muted", "Renaming a bill needs the cashier permission in this workspace." }
            } else if !can_account_rename(&account) {
                p { class: "pms-muted", "This guest account is closed, so its name cannot be changed." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "pms-acct-rename-name",
                    "Bill name"
                    input {
                        id: "pms-acct-rename-name",
                        class: "pms-input",
                        r#type: "text",
                        value: "{name_now}",
                        disabled: state.locked || !can_rename,
                        oninput: move |event| d_name.set(event.value()),
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: busy || !can_rename,
                    onclick: {
                        let account_id = account_id.clone();
                        move |_| {
                            let name = d_name.read().trim().to_owned();
                            if name.is_empty() || name.chars().count() > 2000 {
                                sub.validation.set(Some("Enter the guest account name (up to 2000 characters).".to_owned()));
                            } else {
                                sub.queue.call((account_id.clone(), SectionAction::GuestAccountUpdate {
                                    account_id: account_id.clone(),
                                    name,
                                }));
                            }
                        }
                    },
                    if state.submitting { "Working…" } else { "Save bill name" }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn AccountTransferForm(
    port: Arc<dyn PmsPort>,
    account: GuestAccount,
    entries: Vec<Entry>,
    accounts: Vec<GuestAccount>,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let mut d_entry = use_signal(String::new);
    let mut d_dest = use_signal(String::new);
    let mut d_reason = use_signal(String::new);
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let busy = state.submitting || state.uncertain;
    let movable = transferable_entries(&entries);
    let dests: Vec<GuestAccount> = accounts
        .iter()
        .filter(|item| item.id != account.id && can_charge_add(&item.state))
        .cloned()
        .collect();
    let entry_now = d_entry.read().clone();
    let dest_now = d_dest.read().clone();
    let reason_now = d_reason.read().clone();
    let first_entry = movable.first().map(|item| item.id.clone()).unwrap_or_default();
    let entry_id = if movable.iter().any(|item| item.id == entry_now) {
        entry_now
    } else {
        first_entry
    };
    let first_dest = dests.first().map(|item| item.id.clone()).unwrap_or_default();
    let dest_id = if dests.iter().any(|item| item.id == dest_now) {
        dest_now
    } else {
        first_dest
    };
    let can_move = allowed
        && can_charge_add(&account.state)
        && !movable.is_empty()
        && !dests.is_empty();
    let entry_choices = movable.clone();
    let dest_choices = dests.clone();
    let click_account = account.clone();
    let click_entries = movable.clone();
    let click_dests = dests.clone();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Move a charge to another bill" }
            if !allowed {
                p { class: "pms-muted", "Moving a charge needs the cashier permission in this workspace." }
            } else if !can_charge_add(&account.state) {
                p { class: "pms-muted", "Charges can be moved only while this guest account is open." }
            } else if movable.is_empty() {
                p { class: "pms-muted", "This bill has no expense item that can be moved." }
            } else if dests.is_empty() {
                p { class: "pms-muted", "No other open guest account is visible to move a charge into." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "pms-acct-move-entry",
                    "Charge"
                    select {
                        id: "pms-acct-move-entry",
                        class: "pms-input",
                        value: "{entry_id}",
                        disabled: state.locked || !can_move,
                        onchange: move |event| d_entry.set(event.value()),
                        for entry in entry_choices.clone() {
                            option { key: "{entry.id}", value: "{entry.id}", "{entry.description} · {money(entry.total_minor, &entry.currency)}" }
                        }
                    }
                }
                label { class: "pms-form-field", for: "pms-acct-move-dest",
                    "Move to bill"
                    select {
                        id: "pms-acct-move-dest",
                        class: "pms-input",
                        value: "{dest_id}",
                        disabled: state.locked || !can_move,
                        onchange: move |event| d_dest.set(event.value()),
                        for dest in dest_choices.clone() {
                            option { key: "{dest.id}", value: "{dest.id}", "{route_account_label(&dest)}" }
                        }
                    }
                }
                label { class: "pms-form-field", for: "pms-acct-move-reason",
                    "Reason"
                    input {
                        id: "pms-acct-move-reason",
                        class: "pms-input",
                        r#type: "text",
                        value: "{reason_now}",
                        disabled: state.locked || !can_move,
                        oninput: move |event| d_reason.set(event.value()),
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: busy || !can_move,
                    onclick: move |_| {
                        let reason = d_reason.read().trim().to_owned();
                        let entry = click_entries.iter().find(|item| item.id == entry_id);
                        let dest = click_dests.iter().find(|item| item.id == dest_id);
                        match (entry, dest) {
                            (Some(entry), Some(dest)) if can_entry_transfer(&click_account, entry, dest) => {
                                if reason.is_empty() || reason.chars().count() > 2000 {
                                    sub.validation.set(Some("Give a reason for moving this charge (up to 2000 characters).".to_owned()));
                                } else {
                                    sub.queue.call((click_account.id.clone(), SectionAction::GuestAccountTransfer {
                                        account_id: click_account.id.clone(),
                                        entry_id: entry.id.clone(),
                                        to_account_id: dest.id.clone(),
                                        reason,
                                    }));
                                }
                            }
                            _ => sub.validation.set(Some("Only an unpaid expense item can move to a different open bill.".to_owned())),
                        }
                    },
                    if state.submitting { "Working…" } else { "Move charge" }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn AccountMergeForm(
    port: Arc<dyn PmsPort>,
    account: GuestAccount,
    accounts: Vec<GuestAccount>,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let mut d_dest = use_signal(String::new);
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let busy = state.submitting || state.uncertain;
    let dests: Vec<GuestAccount> = accounts
        .iter()
        .filter(|item| can_account_merge(&account, item))
        .cloned()
        .collect();
    let dest_now = d_dest.read().clone();
    let first_dest = dests.first().map(|item| item.id.clone()).unwrap_or_default();
    let dest_id = if dests.iter().any(|item| item.id == dest_now) {
        dest_now
    } else {
        first_dest
    };
    let can_merge = allowed && can_charge_add(&account.state) && !dests.is_empty();
    let dest_choices = dests.clone();
    let click_account = account.clone();
    let click_dests = dests.clone();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Merge into another bill" }
            if !allowed {
                p { class: "pms-muted", "Merging bills needs the cashier permission in this workspace." }
            } else if !can_charge_add(&account.state) {
                p { class: "pms-muted", "Bills can be merged only while this guest account is open." }
            } else if dests.is_empty() {
                p { class: "pms-muted", "No other open bill for the same booking is visible to merge into." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "pms-acct-merge-dest",
                    "Merge into bill"
                    select {
                        id: "pms-acct-merge-dest",
                        class: "pms-input",
                        value: "{dest_id}",
                        disabled: state.locked || !can_merge,
                        onchange: move |event| d_dest.set(event.value()),
                        for dest in dest_choices.clone() {
                            option { key: "{dest.id}", value: "{dest.id}", "{route_account_label(&dest)}" }
                        }
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: busy || !can_merge,
                    onclick: move |_| {
                        match click_dests.iter().find(|item| item.id == dest_id) {
                            Some(dest) if can_account_merge(&click_account, dest) => {
                                sub.queue.call((click_account.id.clone(), SectionAction::GuestAccountMerge {
                                    account_id: click_account.id.clone(),
                                    to_account_id: dest.id.clone(),
                                }));
                            }
                            _ => sub.validation.set(Some("Only different open bills in the same booking can be merged.".to_owned())),
                        }
                    },
                    if state.submitting { "Working…" } else { "Merge bills" }
                }
            }
            p { class: "pms-muted", "Merging moves every charge and stay on this bill into the other bill, then closes this bill." }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn AccountCloseForm(
    port: Arc<dyn PmsPort>,
    account: GuestAccount,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let busy = state.submitting || state.uncertain;
    let can_close = allowed && can_account_close(&account);
    let account_id = account.id.clone();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Issue bill and close" }
            if !allowed {
                p { class: "pms-muted", "Closing a bill needs the cashier permission in this workspace." }
            } else if account.due_minor.is_none() || account.advance_minor.is_none() || account.deposit_minor.is_none() {
                p { class: "pms-muted", "Bill figures are not visible in this workspace." }
            } else if !can_account_close(&account) {
                p { class: "pms-muted", "Settle the balance due and release held advance and deposit funds before issuing this bill. Linked stays must be checked out or cancelled first." }
            }
            div { class: "pms-action-form",
                button {
                    class: "pms-btn",
                    disabled: busy || !can_close,
                    onclick: {
                        let account_id = account_id.clone();
                        move |_| {
                            sub.queue.call((account_id.clone(), SectionAction::GuestAccountClose {
                                account_id: account_id.clone(),
                            }));
                        }
                    },
                    if state.submitting { "Working…" } else { "Issue bill and close" }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn CreditRequestForm(
    port: Arc<dyn PmsPort>,
    parties: Vec<PartyOption>,
    currency: String,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let first_party = parties.first().map(|party| party.id.clone()).unwrap_or_default();
    let mut d_party = use_signal(move || first_party);
    let mut d_limit = use_signal(String::new);
    let mut d_terms = use_signal(|| "30".to_owned());
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let party_now = d_party.read().clone();
    let limit_now = d_limit.read().clone();
    let terms_now = d_terms.read().clone();
    let can_request = allowed && !parties.is_empty();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Request company / agent credit" }
            p { class: "pms-muted", "Ask for a credit limit for a customer. An approver who did not make the request must approve it before it can be used." }
            if !allowed {
                p { class: "pms-muted", "Requesting credit needs the cashier permission in this workspace." }
            } else if parties.is_empty() {
                p { class: "pms-muted", "No customers are available to request credit for." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "pms-credit-party",
                    "Customer"
                    select {
                        id: "pms-credit-party",
                        class: "pms-input",
                        value: "{party_now}",
                        disabled: state.locked || !can_request,
                        onchange: move |event| d_party.set(event.value()),
                        for party in parties.clone() {
                            option { key: "{party.id}", value: "{party.id}", "{party.name}" }
                        }
                    }
                }
                label { class: "pms-form-field", for: "pms-credit-limit",
                    "Credit limit ({currency})"
                    input {
                        id: "pms-credit-limit",
                        class: "pms-input",
                        r#type: "text",
                        inputmode: "decimal",
                        placeholder: "5000.00",
                        value: "{limit_now}",
                        disabled: state.locked || !can_request,
                        oninput: move |event| d_limit.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-credit-terms",
                    "Credit days"
                    input {
                        id: "pms-credit-terms",
                        class: "pms-input",
                        r#type: "text",
                        inputmode: "numeric",
                        value: "{terms_now}",
                        disabled: state.locked || !can_request,
                        oninput: move |event| d_terms.set(event.value()),
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: state.submitting || state.uncertain || !can_request,
                    onclick: move |_| {
                        let party_id = d_party.read().clone();
                        let terms = d_terms.read().trim().parse::<i64>().unwrap_or(0);
                        match parse_minor(&d_limit.read()) {
                            Some(limit_minor)
                                if !party_id.is_empty()
                                    && (1..=crate::port::MAX_CREDIT_LIMIT_MINOR).contains(&limit_minor)
                                    && (1..=365).contains(&terms) =>
                            {
                                sub.queue.call((String::new(), SectionAction::CreditRequest {
                                    party_id,
                                    limit_minor,
                                    terms,
                                }));
                            }
                            _ => sub.validation.set(Some("Choose a customer, enter a credit limit above zero, and a term between 1 and 365 days.".to_owned())),
                        }
                    },
                    if state.submitting { "Working…" } else { "Request credit" }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn CreditDecisionActions(
    port: Arc<dyn PmsPort>,
    credit: Credit,
    parties: Vec<PartyOption>,
    currency: String,
    permissions: Vec<String>,
    user_id: String,
    done: Callback<()>,
) -> Element {
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let busy = state.submitting || state.uncertain;
    let decide_ok = can_credit_decide(&credit, &permissions, &user_id);
    let approve_ok = crate::port::can_approve(&permissions);
    let credit_id = credit.id.clone();
    let row = credit_row(&credit, &parties, &currency);
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Credit request" }
            div { class: "pms-field",
                dt { "{row.title}" }
                dd { "{row.sub} · {row.amount}" }
            }
            if !approve_ok {
                p { class: "pms-muted", "Approving or rejecting credit needs the approve permission in this workspace." }
            } else if credit.state == "requested" && !decide_ok {
                p { class: "pms-muted", "A different approver must decide this request — the requester cannot approve it." }
            }
            div { class: "pms-action-form",
                button {
                    class: "pms-btn",
                    disabled: busy || !decide_ok,
                    onclick: {
                        let credit_id = credit_id.clone();
                        move |_| sub.queue.call((credit_id.clone(), SectionAction::CreditApprove { credit_id: credit_id.clone() }))
                    },
                    if state.submitting { "Working…" } else { "Approve credit" }
                }
                button {
                    class: "pms-btn pms-btn-ghost",
                    disabled: busy || !decide_ok,
                    onclick: {
                        let credit_id = credit_id.clone();
                        move |_| sub.queue.call((credit_id.clone(), SectionAction::CreditReject { credit_id: credit_id.clone() }))
                    },
                    "Reject credit"
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn AccountCreditForm(
    port: Arc<dyn PmsPort>,
    account: GuestAccount,
    credits: Vec<Credit>,
    parties: Vec<PartyOption>,
    currency: String,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let first_credit = credits.first().map(|credit| credit.id.clone()).unwrap_or_default();
    let mut d_credit = use_signal(move || first_credit);
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let credit_now = d_credit.read().clone();
    let picked = credits.iter().find(|credit| credit.id == credit_now);
    let can_apply = allowed
        && picked.is_some_and(|credit| can_credit_apply(&account, credit));
    let account_id = account.id.clone();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Transfer receivable to approved credit" }
            p { class: "pms-muted", "Put this bill on an approved company / agent credit limit instead of settling it from the till." }
            if !allowed {
                p { class: "pms-muted", "Transferring a bill to credit needs the cashier permission in this workspace." }
            } else if credits.is_empty() {
                p { class: "pms-muted", "No approved credit is available. Request credit above and have a different approver approve it first." }
            } else if !can_charge_add(&account.state) {
                p { class: "pms-muted", "A closed bill cannot be transferred to credit." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "pms-account-credit",
                    "Approved credit"
                    select {
                        id: "pms-account-credit",
                        class: "pms-input",
                        value: "{credit_now}",
                        disabled: state.locked || !can_apply,
                        onchange: move |event| d_credit.set(event.value()),
                        for credit in credits.clone() {
                            option { key: "{credit.id}", value: "{credit.id}", "{party_label(&parties, &credit.party_id)} · {money(credit.limit_minor, &currency)} · {credit.terms} days" }
                        }
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: state.submitting || state.uncertain || !can_apply,
                    onclick: {
                        let account_id = account_id.clone();
                        move |_| {
                            let credit_id = d_credit.read().clone();
                            if credit_id.is_empty() {
                                sub.validation.set(Some("Choose an approved credit.".to_owned()));
                            } else {
                                sub.queue.call((account_id.clone(), SectionAction::GuestAccountCredit {
                                    account_id: account_id.clone(),
                                    credit_id,
                                }));
                            }
                        }
                    },
                    if state.submitting { "Working…" } else { "Transfer to credit" }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn CorrectionRequestForm(
    port: Arc<dyn PmsPort>,
    account: GuestAccount,
    entries: Vec<Entry>,
    corrections: Vec<ChargeCorrection>,
    property_state: String,
    permissions: Vec<String>,
    done: Callback<()>,
) -> Element {
    let mut d_entry = use_signal(String::new);
    let mut d_reason = use_signal(String::new);
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let busy = state.submitting || state.uncertain;
    let entry_now = d_entry.read().clone();
    let reason_now = d_reason.read().clone();
    let first_entry = entries.first().map(|entry| entry.id.clone()).unwrap_or_default();
    let entry_id = if entries.iter().any(|entry| entry.id == entry_now) {
        entry_now
    } else {
        first_entry
    };
    let picked = entries.iter().find(|entry| entry.id == entry_id);
    let can_request = picked.is_some_and(|entry| {
        can_correction_request(&permissions, &property_state, &account, entry, &corrections)
    });
    let cashier_ok = can_cashier(&permissions);
    let click_entry_id = entry_id.clone();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Request charge correction" }
            if !cashier_ok {
                p { class: "pms-muted", "Requesting a charge correction needs the cashier permission in this workspace." }
            } else if property_state != "open" {
                p { class: "pms-muted", "Charge corrections need an open hotel day." }
            } else if !can_charge_add(&account.state) {
                p { class: "pms-muted", "A charge on a closed guest account cannot be corrected." }
            } else if entries.is_empty() {
                p { class: "pms-muted", "No charge on this guest account can be corrected. Charges already awaiting review are listed under Charge corrections." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "pms-correction-entry",
                    "Charge"
                    select {
                        id: "pms-correction-entry",
                        class: "pms-input",
                        value: "{entry_id}",
                        disabled: state.locked || !can_request,
                        onchange: move |event| d_entry.set(event.value()),
                        for entry in entries.clone() {
                            option { key: "{entry.id}", value: "{entry.id}", "{entry.description} · {money(entry.total_minor, &entry.currency)}" }
                        }
                    }
                }
                label { class: "pms-form-field", for: "pms-correction-reason",
                    "Reason"
                    input {
                        id: "pms-correction-reason",
                        class: "pms-input",
                        r#type: "text",
                        value: "{reason_now}",
                        disabled: state.locked || !can_request,
                        oninput: move |event| d_reason.set(event.value()),
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: busy || !can_request,
                    onclick: move |_| {
                        let entry_id = click_entry_id.clone();
                        let reason = d_reason.read().trim().to_owned();
                        if entry_id.is_empty() {
                            sub.validation.set(Some("Choose a charge to correct.".to_owned()));
                        } else if reason.chars().count() < 3 || reason.chars().count() > 2000 {
                            sub.validation.set(Some("Give a correction reason of at least 3 characters (up to 2000 characters).".to_owned()));
                        } else {
                            sub.queue.call((String::new(), SectionAction::ChargeCorrectionRequest {
                                entry_id,
                                reason,
                            }));
                        }
                    },
                    if state.submitting { "Working…" } else { "Request correction" }
                }
            }
            p { class: "pms-muted", "This charge is reversed only after a different approver reviews the request under Charge corrections." }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn CorrectionReviewActions(
    port: Arc<dyn PmsPort>,
    correction: ChargeCorrection,
    permissions: Vec<String>,
    property_state: String,
    user_id: String,
    done: Callback<()>,
) -> Element {
    let mut d_reason = use_signal(String::new);
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let busy = state.submitting || state.uncertain;
    let decide_ok = can_correction_review(&correction, &permissions, &property_state, &user_id);
    let approve_ok = can_approve(&permissions);
    let correction_id = correction.id.clone();
    let expected_version = correction.version;
    let row = correction_row(&correction);
    let reason_id = format!("pms-correction-review-reason-{}", correction.id);
    let reason_now = d_reason.read().clone();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Charge correction" }
            div { class: "pms-field",
                dt { "{row.title}" }
                dd { "{row.sub} · {row.amount}" }
            }
            if !approve_ok {
                p { class: "pms-muted", "Reviewing a charge correction needs the approve permission in this workspace." }
            } else if property_state != "open" {
                p { class: "pms-muted", "Charge corrections can be reviewed only on an open hotel day." }
            } else if correction.status == "pending" && !decide_ok {
                p { class: "pms-muted", "A different approver must review this correction — the requester cannot review it." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "{reason_id}",
                    "Review reason"
                    input {
                        id: "{reason_id}",
                        class: "pms-input",
                        r#type: "text",
                        value: "{reason_now}",
                        disabled: state.locked || !decide_ok,
                        oninput: move |event| d_reason.set(event.value()),
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: busy || !decide_ok,
                    onclick: {
                        let correction_id = correction_id.clone();
                        move |_| {
                            let reason = d_reason.read().trim().to_owned();
                            if reason.chars().count() < 3 || reason.chars().count() > 2000 {
                                sub.validation.set(Some("Give a review reason of at least 3 characters (up to 2000 characters).".to_owned()));
                            } else {
                                sub.queue.call((String::new(), SectionAction::ChargeCorrectionReview {
                                    correction_id: correction_id.clone(),
                                    expected_version,
                                    approve: true,
                                    reason,
                                }));
                            }
                        }
                    },
                    if state.submitting { "Working…" } else { "Approve reversal" }
                }
                button {
                    class: "pms-btn pms-btn-ghost",
                    disabled: busy || !decide_ok,
                    onclick: {
                        let correction_id = correction_id.clone();
                        move |_| {
                            let reason = d_reason.read().trim().to_owned();
                            if reason.chars().count() < 3 || reason.chars().count() > 2000 {
                                sub.validation.set(Some("Give a review reason of at least 3 characters (up to 2000 characters).".to_owned()));
                            } else {
                                sub.queue.call((String::new(), SectionAction::ChargeCorrectionReview {
                                    correction_id: correction_id.clone(),
                                    expected_version,
                                    approve: false,
                                    reason,
                                }));
                            }
                        }
                    },
                    "Return request"
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn TransferRequestForm(
    port: Arc<dyn PmsPort>,
    account: GuestAccount,
    shifts: Vec<Shift>,
    property_state: String,
    permissions: Vec<String>,
    done: Callback<()>,
) -> Element {
    let first_shift = shifts.first().map(|shift| shift.id.clone()).unwrap_or_default();
    let mut d_amount = use_signal(String::new);
    let mut d_reference = use_signal(String::new);
    let mut d_kind = use_signal(|| "receipt".to_owned());
    let mut d_shift = use_signal(|| first_shift.clone());
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let busy = state.submitting || state.uncertain;
    let amount_now = d_amount.read().clone();
    let reference_now = d_reference.read().clone();
    let kind_now = d_kind.read().clone();
    let shift_now = d_shift.read().clone();
    let shift_effective = if shift_now.trim().is_empty() {
        first_shift.clone()
    } else {
        shift_now
    };
    let can_request = can_transfer_request(
        &permissions,
        &property_state,
        &account,
        shifts.first(),
    );
    let cashier_ok = can_cashier(&permissions);
    let queue = sub.queue;
    let mut validation = sub.validation;
    let account_id = account.id.clone();
    let shift_choices = shifts.clone();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Record a bank transfer" }
            if !cashier_ok {
                p { class: "pms-muted", "Recording a bank transfer needs the cashier permission in this workspace." }
            } else if property_state != "open" {
                p { class: "pms-muted", "Bank transfers can be recorded only while the hotel day is open." }
            } else if !can_charge_add(&account.state) {
                p { class: "pms-muted", "A closed guest account cannot receive a bank transfer." }
            } else if shifts.is_empty() {
                p { class: "pms-muted", "Open your cashier shift for the current business date first — the transfer is recorded on that shift and stays pending until Finance verifies it." }
            } else {
                p { class: "pms-muted", "The guest account is credited only after a different Finance user verifies the matching bank transaction." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "pms-transfer-amount",
                    "Amount ({account.currency})"
                    input {
                        id: "pms-transfer-amount",
                        class: "pms-input",
                        r#type: "text",
                        inputmode: "decimal",
                        placeholder: "0.00",
                        value: "{amount_now}",
                        disabled: state.locked || !can_request,
                        oninput: move |event| d_amount.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-transfer-reference",
                    "Bank reference"
                    input {
                        id: "pms-transfer-reference",
                        class: "pms-input",
                        r#type: "text",
                        value: "{reference_now}",
                        disabled: state.locked || !can_request,
                        oninput: move |event| d_reference.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-transfer-kind",
                    "Pays toward"
                    select {
                        id: "pms-transfer-kind",
                        class: "pms-input",
                        value: "{kind_now}",
                        disabled: state.locked || !can_request,
                        onchange: move |event| d_kind.set(event.value()),
                        for kind in TRANSFER_KINDS {
                            option { key: "{kind}", value: "{kind}", if *kind == "deposit" { "Deposit" } else { "Bill payment" } }
                        }
                    }
                }
                label { class: "pms-form-field", for: "pms-transfer-shift",
                    "Cashier shift"
                    select {
                        id: "pms-transfer-shift",
                        class: "pms-input",
                        value: "{shift_effective}",
                        disabled: state.locked || !can_request,
                        onchange: move |event| d_shift.set(event.value()),
                        for shift in shift_choices.clone() {
                            option { key: "{shift.id}", value: "{shift.id}", "{shift.name}" }
                        }
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: busy || !can_request,
                    onclick: {
                        let account_id = account_id.clone();
                        let shift_effective = shift_effective.clone();
                        move |_| {
                            match transfer_request_terms(&d_amount.read(), &d_reference.read(), &shift_effective, &d_kind.read()) {
                                Ok((amount_minor, reference, kind)) => {
                                    let picked = d_shift.read().clone();
                                    let shift_id = if picked.trim().is_empty() { shift_effective.clone() } else { picked };
                                    queue.call((account_id.clone(), SectionAction::PaymentTransferRequest {
                                        account_id: account_id.clone(),
                                        shift_id,
                                        amount_minor,
                                        reference,
                                        kind,
                                    }));
                                }
                                Err(message) => validation.set(Some(message)),
                            }
                        }
                    },
                    if state.submitting { "Working…" } else { "Record bank transfer" }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn OtaSettleForm(
    port: Arc<dyn PmsPort>,
    account: GuestAccount,
    shifts: Vec<Shift>,
    property_state: String,
    permissions: Vec<String>,
    done: Callback<()>,
) -> Element {
    let first_shift = shifts.first().map(|shift| shift.id.clone()).unwrap_or_default();
    let due_now = account.due_minor.filter(|due| *due > 0);
    let mut d_gross = use_signal(|| due_now.map(minor_plain).unwrap_or_default());
    let mut d_commission = use_signal(String::new);
    let mut d_fees = use_signal(String::new);
    let mut d_reference = use_signal(String::new);
    let mut d_shift = use_signal(|| first_shift.clone());
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let busy = state.submitting || state.uncertain;
    let gross_now = d_gross.read().clone();
    let commission_now = d_commission.read().clone();
    let fees_now = d_fees.read().clone();
    let reference_now = d_reference.read().clone();
    let shift_now = d_shift.read().clone();
    let shift_effective = if shift_now.trim().is_empty() {
        first_shift.clone()
    } else {
        shift_now
    };
    let can_settle = can_ota_settle(&permissions, &property_state, &account, shifts.first());
    let cashier_ok = can_cashier(&permissions);
    let queue = sub.queue;
    let mut validation = sub.validation;
    let account_id = account.id.clone();
    let settle_account = account.clone();
    let shift_choices = shifts.clone();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "OTA / company settlement" }
            if !cashier_ok {
                p { class: "pms-muted", "Recording an OTA settlement needs the cashier permission in this workspace." }
            } else if property_state != "open" {
                p { class: "pms-muted", "OTA settlements can be recorded only while the hotel day is open." }
            } else if account.state != "credit" {
                p { class: "pms-muted", "Only a guest account on company credit can receive an OTA or company settlement. Use Receive payment for an open guest account." }
            } else if shifts.is_empty() {
                p { class: "pms-muted", "Open your cashier shift for the current business date first — the settlement is recorded on that shift." }
            } else {
                p { class: "pms-muted", "The settled receivable leaves the bill; commission and fees are kept back, so the bank receives the difference." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "pms-ota-gross",
                    "Receivable settled ({account.currency})"
                    input {
                        id: "pms-ota-gross",
                        class: "pms-input",
                        r#type: "text",
                        inputmode: "decimal",
                        placeholder: "0.00",
                        value: "{gross_now}",
                        disabled: state.locked || !can_settle,
                        oninput: move |event| d_gross.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-ota-commission",
                    "Commission ({account.currency})"
                    input {
                        id: "pms-ota-commission",
                        class: "pms-input",
                        r#type: "text",
                        inputmode: "decimal",
                        placeholder: "0.00",
                        value: "{commission_now}",
                        disabled: state.locked || !can_settle,
                        oninput: move |event| d_commission.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-ota-fees",
                    "Fees ({account.currency})"
                    input {
                        id: "pms-ota-fees",
                        class: "pms-input",
                        r#type: "text",
                        inputmode: "decimal",
                        placeholder: "0.00",
                        value: "{fees_now}",
                        disabled: state.locked || !can_settle,
                        oninput: move |event| d_fees.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-ota-reference",
                    "Remittance reference"
                    input {
                        id: "pms-ota-reference",
                        class: "pms-input",
                        r#type: "text",
                        value: "{reference_now}",
                        disabled: state.locked || !can_settle,
                        oninput: move |event| d_reference.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-ota-shift",
                    "Cashier shift"
                    select {
                        id: "pms-ota-shift",
                        class: "pms-input",
                        value: "{shift_effective}",
                        disabled: state.locked || !can_settle,
                        onchange: move |event| d_shift.set(event.value()),
                        for shift in shift_choices.clone() {
                            option { key: "{shift.id}", value: "{shift.id}", "{shift.name}" }
                        }
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: busy || !can_settle,
                    onclick: {
                        let account_id = account_id.clone();
                        let settle_account = settle_account.clone();
                        let shift_effective = shift_effective.clone();
                        move |_| {
                            match ota_settle_terms(
                                &settle_account,
                                &d_gross.read(),
                                &d_commission.read(),
                                &d_fees.read(),
                                &d_reference.read(),
                                &shift_effective,
                            ) {
                                Ok((gross_minor, commission_minor, fees_minor, reference)) => {
                                    let picked = d_shift.read().clone();
                                    let shift_id = if picked.trim().is_empty() { shift_effective.clone() } else { picked };
                                    queue.call((account_id.clone(), SectionAction::OtaSettle {
                                        account_id: account_id.clone(),
                                        gross_minor,
                                        commission_minor,
                                        fees_minor,
                                        reference,
                                        shift_id,
                                    }));
                                }
                                Err(message) => validation.set(Some(message)),
                            }
                        }
                    },
                    if state.submitting { "Working…" } else { "Record OTA settlement" }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn TransferActions(
    port: Arc<dyn PmsPort>,
    transfer: TransferRequest,
    evidence: Vec<BankEvidence>,
    permissions: Vec<String>,
    property_state: String,
    business_date: String,
    user_id: String,
    done: Callback<()>,
) -> Element {
    let matches = matching_evidence(&transfer, &evidence);
    let first_bank = matches.first().map(|row| row.id.clone()).unwrap_or_default();
    let mut d_bank = use_signal(move || first_bank);
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let busy = state.submitting || state.uncertain;
    let cancel_ok = can_transfer_cancel(&transfer, &permissions, &user_id);
    let verify_ok = can_transfer_verify(
        &transfer,
        &permissions,
        &property_state,
        &business_date,
        &user_id,
    );
    let transfer_id = transfer.id.clone();
    let expected_version = transfer.version;
    let row = transfer_row(&transfer);
    let bank_now = d_bank.read().clone();
    let bank_effective = if bank_now.trim().is_empty() {
        matches.first().map(|row| row.id.clone()).unwrap_or_default()
    } else {
        bank_now
    };
    let bank_id = format!("pms-transfer-bank-{}", transfer.id);
    let match_choices: Vec<BankEvidence> = matches.iter().map(|row| (*row).clone()).collect();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Bank transfer" }
            div { class: "pms-field",
                dt { "{row.title}" }
                dd { "{row.sub} · {row.amount}" }
            }
            if transfer.state == "pending" && !cancel_ok && !verify_ok {
                p { class: "pms-muted", "Only the recording cashier, an approver with the cashier permission, or a different Finance user can act on this pending transfer." }
            }
            if verify_ok && match_choices.is_empty() {
                p { class: "pms-muted", "No imported bank transaction matches this amount, reference, currency, and date yet." }
            }
            div { class: "pms-action-form",
                if verify_ok && !match_choices.is_empty() {
                    label { class: "pms-form-field", for: "{bank_id}",
                        "Matching bank transaction"
                        select {
                            id: "{bank_id}",
                            class: "pms-input",
                            value: "{bank_effective}",
                            disabled: state.locked || busy,
                            onchange: move |event| d_bank.set(event.value()),
                            for bank in match_choices.clone() {
                                option { key: "{bank.id}", value: "{bank.id}", "{bank.external_id} · {money(bank.amount_minor, &bank.currency)} · {bank.transaction_date}" }
                            }
                        }
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: busy || !verify_ok || match_choices.is_empty(),
                    onclick: {
                        let transfer_id = transfer_id.clone();
                        let bank_effective = bank_effective.clone();
                        let picked_choices = match_choices.clone();
                        move |_| {
                            let picked = d_bank.read().clone();
                            let picked = if picked.trim().is_empty() { bank_effective.clone() } else { picked };
                            let found = picked_choices.iter().find(|bank| bank.id == picked);
                            match found {
                                Some(bank) => sub.queue.call((String::new(), SectionAction::PaymentTransferVerify {
                                    transfer_id: transfer_id.clone(),
                                    expected_version,
                                    bank_transaction_id: bank.id.clone(),
                                    bank_version: bank.version,
                                })),
                                None => sub.validation.set(Some("Choose the matching bank transaction.".to_owned())),
                            }
                        }
                    },
                    if state.submitting { "Working…" } else { "Verify transfer" }
                }
                button {
                    class: "pms-btn pms-btn-ghost",
                    disabled: busy || !cancel_ok,
                    onclick: {
                        let transfer_id = transfer_id.clone();
                        move |_| sub.queue.call((String::new(), SectionAction::PaymentTransferCancel {
                            transfer_id: transfer_id.clone(),
                            expected_version,
                        }))
                    },
                    "Cancel transfer"
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

pub fn pinned_guest_account(
    want: &str,
    detail: GuestAccountDetail,
) -> Result<GuestAccountDetail, PmsError> {
    if !want.is_empty() && detail.account.id == want {
        Ok(detail)
    } else {
        Err(PmsError::Unavailable(
            "mismatched guest account id in PMS response".to_owned(),
        ))
    }
}

pub fn guest_account_section_ok(section: &str) -> bool {
    section == "overview"
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuestAccountRecordTarget {
    Account,
    Entry,
    HotelSources,
    HotelRecord,
}

pub fn guest_account_record_target(kind: &str) -> Option<GuestAccountRecordTarget> {
    match kind {
        "pms_record" => Some(GuestAccountRecordTarget::Account),
        "pms_entry" => Some(GuestAccountRecordTarget::Entry),
        "pms_hotel_sources" => Some(GuestAccountRecordTarget::HotelSources),
        "pms_hotel_record" => Some(GuestAccountRecordTarget::HotelRecord),
        _ => None,
    }
}

pub fn guest_account_record_labels(kind: &str) -> (&'static str, &'static str) {
    match guest_account_record_target(kind) {
        Some(GuestAccountRecordTarget::HotelSources) => {
            ("Hotel sources", "Hotel sources not found")
        }
        Some(GuestAccountRecordTarget::HotelRecord) => ("Hotel setup", "Hotel not found"),
        Some(GuestAccountRecordTarget::Entry) => ("Guest account entry", "Entry not found"),
        _ => ("Guest account", "Guest account not found"),
    }
}

fn account_detail(detail: &GuestAccountDetail) -> Element {
    rsx! {
        {account_fields(&detail.account)}
        p { class: "pms-muted", "{account_due_line(&detail.account)}" }
        h3 { class: "pms-h3", "Entries" }
        if detail.entries.is_empty() {
            p { class: "pms-muted", "No entries are visible on this guest account." }
        }
        for entry in detail.entries.clone() {
            div { key: "{entry.id}", class: "pms-field",
                dt { "{entry.description} · {entry.kind}" }
                dd { "{money(entry.total_minor, &entry.currency)}" }
            }
            if !entry.date.trim().is_empty() || !entry.reference.trim().is_empty() {
                p { key: "m-{entry.id}", class: "pms-muted", "{entry.date} · {entry.reference}" }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn GuestAccountRecord(
    port: Arc<dyn PmsPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let scope = format!("{}\u{1f}{id}", night_scope_key(&holding_slug, &port));
    rsx! {
        GuestAccountRecordBodyView { key: "{scope}", port: Port(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn GuestAccountRecordBodyView(port: Port, holding_slug: String, id: String) -> Element {
    GuestAccountRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn GuestAccountRecordBody(
    port: Arc<dyn PmsPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let stamp_now = format!("{}\u{1f}{id}", night_scope_key(&holding_slug, &port));
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let stamp = live_stamp.read().clone();
            if want.is_empty() {
                return (None, Ok(None));
            }
            let value = match p.get_guest_account(&want).await {
                Ok(Some(detail)) => pinned_guest_account(&want, detail).map(Some),
                Ok(None) => Ok(None),
                Err(error) => Err(error),
            };
            (Some(stamp), value)
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.clear();
        r.restart();
    });
    let fresh = fresh_record(Some(stamp_now.as_str()), (*got).as_ref());
    let body: Element = if id.is_empty() {
        not_found("Guest account not found")
    } else {
        match view(fresh) {
            View::Wait => rsx! { p { class: "pms-muted", "Loading…" } },
            View::Fail(error) => fail_block(error, retry),
            View::Ready(Some(detail)) => account_detail(detail),
            View::Ready(None) => not_found("Guest account not found"),
        }
    };
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Guest account", &holding_slug)}
            section { class: "pms-card", aria_label: "Guest account record",
                h2 { class: "pms-h2", "Guest account" }
                {body}
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn GuestAccountRecordKindSection(
    port: Arc<dyn PmsPort>,
    holding_slug: String,
    id: String,
    record_kind: String,
    section: String,
) -> Element {
    let target = if guest_account_section_ok(&section) {
        guest_account_record_target(&record_kind)
    } else {
        None
    };
    let target = match target {
        Some(GuestAccountRecordTarget::HotelSources) if id.is_empty() => None,
        other => other,
    };
    let (fallback_title, fallback_label) = guest_account_record_labels(&record_kind);
    let fallback_aria = format!("{fallback_title} record");
    let body = match target {
        Some(GuestAccountRecordTarget::Account) => {
            rsx! { { GuestAccountRecord(port, holding_slug, id) } }
        }
        Some(GuestAccountRecordTarget::Entry) => rsx! { { EntryRecord(port, holding_slug, id) } },
        Some(GuestAccountRecordTarget::HotelSources) => {
            rsx! { { GuestAccounts(port, holding_slug) } }
        }
        Some(GuestAccountRecordTarget::HotelRecord) => {
            rsx! { { HotelSetupRecord(port, holding_slug, id) } }
        }
        None => rsx! {
            div { class: "pms-root",
                style { "{CSS}" }
                {head(fallback_title, &holding_slug)}
                section { class: "pms-card", aria_label: "{fallback_aria}",
                    {not_found(fallback_label)}
                }
            }
        },
    };
    rsx! { {body} }
}

#[allow(non_snake_case)]
pub fn GuestAccountRecordSection(
    port: Arc<dyn PmsPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    GuestAccountRecordKindSection(port, holding_slug, id, "pms_record".to_owned(), section)
}

#[allow(non_snake_case)]
pub fn GuestAccounts(port: Arc<dyn PmsPort>, holding_slug: String) -> Element {
    let scope = night_scope_key(&holding_slug, &port);
    rsx! {
        GuestAccountsBodyView { key: "{scope}", port: Port(port), holding_slug: holding_slug }
    }
}

#[component]
fn GuestAccountsBodyView(port: Port, holding_slug: String) -> Element {
    GuestAccountsBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn GuestAccountsBody(port: Arc<dyn PmsPort>, holding_slug: String) -> Element {
    let mut d_status = use_signal(String::new);
    let mut d_q = use_signal(String::new);
    let mut d_from = use_signal(String::new);
    let mut d_to = use_signal(String::new);
    let mut applied = use_signal(|| AccountFilter::default());
    let mut form_error = use_signal(|| None::<String>);
    let mut cursor = use_signal(|| None::<String>);
    let stamp_now = night_scope_key(&holding_slug, &port);
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let mut live_pick = use_signal(|| stamp_now.clone());
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let filter = applied.read().clone();
            let cur = cursor.read().clone();
            (Some(stamp), p.list_guest_accounts_in(&filter, cur.as_deref()).await)
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let stamp_rec_now = format!(
        "{}\u{1f}{}",
        stamp_now,
        picked.read().clone().unwrap_or_default()
    );
    if *live_pick.read() != stamp_rec_now {
        live_pick.set(stamp_rec_now.clone());
    }
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let stamp = live_pick.read().clone();
            let want = picked.read().clone();
            match want {
                Some(id) => {
                    let value = match p.get_guest_account(&id).await {
                        Ok(Some(detail)) => pinned_guest_account(&id, detail).map(Some),
                        other => other,
                    };
                    (Some(stamp), value)
                }
                None => (None, Ok(None)),
            }
        }
    });
    let third = port.clone();
    let cashier = use_resource(move || {
        let p = third.clone();
        async move {
            let stamp = live_stamp.read().clone();
            (Some(stamp), p.list_cashier(None).await)
        }
    });
    let fourth = port.clone();
    let guest_choices = use_resource(move || {
        let p = fourth.clone();
        async move {
            let stamp = live_stamp.read().clone();
            (
                Some(stamp),
                p.list_guests_in(&GuestFilter::default(), None).await,
            )
        }
    });
    let fifth = port.clone();
    let reservation_choices = use_resource(move || {
        let p = fifth.clone();
        async move {
            let stamp = live_stamp.read().clone();
            (
                Some(stamp),
                p.list_reservations_in(&ReservationFilter::default(), None).await,
            )
        }
    });
    let sixth = port.clone();
    let credits = use_resource(move || {
        let p = sixth.clone();
        async move {
            let stamp = live_stamp.read().clone();
            (Some(stamp), p.list_credits().await)
        }
    });
    let seventh = port.clone();
    let corrections = use_resource(move || {
        let p = seventh.clone();
        async move {
            let stamp = live_stamp.read().clone();
            (Some(stamp), p.list_charge_corrections().await)
        }
    });
    let eighth = port.clone();
    let refunds = use_resource(move || {
        let p = eighth.clone();
        async move {
            let stamp = live_stamp.read().clone();
            (Some(stamp), p.list_refunds().await)
        }
    });
    let ninth = port.clone();
    let transfers = use_resource(move || {
        let p = ninth.clone();
        async move {
            let stamp = live_stamp.read().clone();
            (Some(stamp), p.list_transfers().await)
        }
    });
    let got = list.read();
    let fresh_list = stamped(&stamp_now, (*got).as_ref());
    let (page_data, list_error): (Option<GuestAccountPage>, Option<PmsError>) =
        match view(fresh_list) {
            View::Ready(page) => (Some((*page).clone()), None),
            View::Fail(error) => (None, Some(error.clone())),
            View::Wait => (None, None),
        };
    let view_ok = page_data
        .as_ref()
        .map(can_view_guest_accounts)
        .unwrap_or(false);
    let denied = !view_ok && page_data.is_some();
    let page_data = if view_ok { page_data } else { None };
    let waiting = fresh_list.is_none();
    let is_filtered = !applied.read().is_default();
    let want = if view_ok {
        picked.read().clone()
    } else {
        None
    };
    let got_record = record.read();
    let form_message = form_error.read().clone();
    let status_now = d_status.read().clone();
    let q_now = d_q.read().clone();
    let from_now = d_from.read().clone();
    let to_now = d_to.read().clone();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh_all = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
        let mut c = cashier;
        c.restart();
        let mut g = guest_choices;
        g.restart();
        let mut v = reservation_choices;
        v.restart();
        let mut cr = credits;
        cr.restart();
        let mut co = corrections;
        co.restart();
        let mut rf = refunds;
        rf.restart();
        let mut tr = transfers;
        tr.restart();
    });
    let cursor_now = cursor.read().clone();
    let page_now = page_no(cursor_now.as_deref());
    let next_cursor = page_data.as_ref().and_then(|page| page.next_cursor.clone());
    let has_next = next_cursor.is_some();
    let permissions_now: Vec<String> = page_data.as_ref().map(|page| page.permissions.clone()).unwrap_or_default();
    let got_cashier = cashier.read();
    let payment_shifts: Vec<Shift> =
        match view(stamped(&stamp_now, (*got_cashier).as_ref())) {
        View::Ready(page) => own_open_shifts(page),
        _ => Vec::new(),
    };
    let got_guests = guest_choices.read();
    let (guest_opts, guests_waiting): (Vec<Guest>, bool) =
        match view(stamped(&stamp_now, (*got_guests).as_ref())) {
        View::Ready(page) => (page.items.clone(), false),
        View::Fail(_) => (Vec::new(), false),
        View::Wait => (Vec::new(), true),
    };
    let got_reservations = reservation_choices.read();
    let (reservation_opts, reservations_waiting): (Vec<Reservation>, bool) =
        match view(stamped(&stamp_now, (*got_reservations).as_ref())) {
            View::Ready(page) => (page.items.clone(), false),
            View::Fail(_) => (Vec::new(), false),
            View::Wait => (Vec::new(), true),
        };
    let got_credits = credits.read();
    let (credit_page, credit_error, credits_waiting): (Option<CreditPage>, Option<PmsError>, bool) =
        match view(stamped(&stamp_now, (*got_credits).as_ref())) {
            View::Ready(page) => (Some((*page).clone()), None, false),
            View::Fail(error) => (None, Some(error.clone()), false),
            View::Wait => (None, None, true),
        };
    let retry_credits = Callback::new(move |_: ()| {
        let mut c = credits;
        c.restart();
    });
    let credit_parties: Vec<PartyOption> = credit_page
        .as_ref()
        .map(|page| page.parties.clone())
        .unwrap_or_default();
    let credit_currency: String = credit_page
        .as_ref()
        .map(|page| page.currency.clone())
        .unwrap_or_default();
    let credit_user: String = credit_page
        .as_ref()
        .map(|page| page.user_id.clone())
        .unwrap_or_default();
    let pending_credits: Vec<Credit> = credit_page
        .as_ref()
        .map(|page| requested_credits(page))
        .unwrap_or_default();
    let approved_credit_list: Vec<Credit> = credit_page
        .as_ref()
        .map(|page| approved_credits(page))
        .unwrap_or_default();
    let got_corrections = corrections.read();
    let (correction_page, correction_error, corrections_waiting): (
        Option<ChargeCorrectionPage>,
        Option<PmsError>,
        bool,
    ) = match view(stamped(&stamp_now, (*got_corrections).as_ref())) {
        View::Ready(page) => (Some((*page).clone()), None, false),
        View::Fail(error) => (None, Some(error.clone()), false),
        View::Wait => (None, None, true),
    };
    let retry_corrections = Callback::new(move |_: ()| {
        let mut co = corrections;
        co.restart();
    });
    let correction_items: Vec<ChargeCorrection> = correction_page
        .as_ref()
        .map(|page| pending_corrections(page))
        .unwrap_or_default();
    let correction_permissions: Vec<String> = correction_page
        .as_ref()
        .map(|page| page.permissions.clone())
        .unwrap_or_default();
    let correction_user: String = correction_page
        .as_ref()
        .map(|page| page.user_id.clone())
        .unwrap_or_default();
    let correction_state: String = correction_page
        .as_ref()
        .map(|page| page.property_state.clone())
        .unwrap_or_default();
    let got_refunds = refunds.read();
    let refund_list: Vec<Refund> =
        match view(stamped(&stamp_now, (*got_refunds).as_ref())) {
        View::Ready(list) => (*list).clone(),
        _ => Vec::new(),
    };
    let got_transfers = transfers.read();
    let (transfer_page, transfer_error, transfers_waiting): (
        Option<TransferPage>,
        Option<PmsError>,
        bool,
    ) = match view(stamped(&stamp_now, (*got_transfers).as_ref())) {
        View::Ready(page) => (Some((*page).clone()), None, false),
        View::Fail(error) => (None, Some(error.clone()), false),
        View::Wait => (None, None, true),
    };
    let retry_transfers = Callback::new(move |_: ()| {
        let mut tr = transfers;
        tr.restart();
    });
    let pending_transfer_list: Vec<TransferRequest> = transfer_page
        .as_ref()
        .map(|page| pending_transfers(page))
        .unwrap_or_default();
    let transfer_permissions: Vec<String> = transfer_page
        .as_ref()
        .map(|page| page.permissions.clone())
        .unwrap_or_default();
    let transfer_user: String = transfer_page
        .as_ref()
        .map(|page| page.user_id.clone())
        .unwrap_or_default();
    let transfer_state: String = transfer_page
        .as_ref()
        .map(|page| page.property_state.clone())
        .unwrap_or_default();
    let transfer_business_date: String = transfer_page
        .as_ref()
        .map(|page| page.business_date.clone())
        .unwrap_or_default();
    let transfer_evidence: Vec<BankEvidence> = transfer_page
        .as_ref()
        .map(|page| page.bank_evidence.clone())
        .unwrap_or_default();
    let page_accounts: Vec<GuestAccount> = page_data
        .as_ref()
        .map(|page| page.items.clone())
        .unwrap_or_default();
    let rows: Vec<Row> = page_data
        .as_ref()
        .map(|page| {
            page.items
                .iter()
                .map(|account| account_row(account, ""))
                .collect()
        })
        .unwrap_or_default();
    let fresh_record = fresh_record(Some(stamp_rec_now.as_str()), (*got_record).as_ref());
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Guest accounts", &holding_slug)}
            if !waiting && !denied {
            section { class: "pms-card", aria_label: "Find a guest account",
                h2 { class: "pms-h2", "Find a guest account" }
                div { class: "pms-form",
                    label { class: "pms-form-field", for: "pms-acct-from",
                        "From"
                        input { id: "pms-acct-from", class: "pms-input", r#type: "date", value: "{from_now}", oninput: move |event| d_from.set(event.value()) }
                    }
                    label { class: "pms-form-field", for: "pms-acct-to",
                        "To"
                        input { id: "pms-acct-to", class: "pms-input", r#type: "date", value: "{to_now}", oninput: move |event| d_to.set(event.value()) }
                    }
                    label { class: "pms-form-field", for: "pms-acct-status",
                        "State"
                        select { id: "pms-acct-status", class: "pms-input", value: "{status_now}", onchange: move |event| d_status.set(event.value()),
                            for status in ACCOUNT_STATUSES {
                                option { key: "{status}", value: "{status}", "{account_state_label(status)}" }
                            }
                        }
                    }
                    label { class: "pms-form-field", for: "pms-acct-q",
                        "Search"
                        input { id: "pms-acct-q", class: "pms-input", r#type: "search", placeholder: "Guest or bill name", value: "{q_now}", oninput: move |event| d_q.set(event.value()) }
                    }
                }
                if let Some(message) = &form_message {
                    p { class: "pms-error", role: "alert", "{message}" }
                }
                div { class: "pms-form-actions",
                    button {
                        class: "pms-btn",
                        onclick: move |_| {
                            match AccountFilter::new(
                                d_status.read().clone(),
                                d_q.read().clone(),
                                opt_text(&d_from.read()),
                                opt_text(&d_to.read()),
                            ) {
                                Ok(filter) => {
                                    form_error.set(None);
                                    picked.set(None);
                                    cursor.set(None);
                                    applied.set(filter);
                                }
                                Err(error) => form_error.set(Some(error_line(&error))),
                            }
                        },
                        "Show guest accounts"
                    }
                    if is_filtered {
                        button {
                            class: "pms-btn pms-btn-ghost",
                            onclick: move |_| {
                                d_status.set(String::new());
                                d_q.set(String::new());
                                d_from.set(String::new());
                                d_to.set(String::new());
                                form_error.set(None);
                                picked.set(None);
                                cursor.set(None);
                                applied.set(AccountFilter::default());
                            },
                            "Clear filters"
                        }
                    }
                }
            }
            }
            section { class: "pms-card", aria_label: "Guest accounts",
                h2 { class: "pms-h2", "Guest accounts" }
                if waiting {
                    p { class: "pms-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if denied {
                    {fail_block(&PmsError::Forbidden, retry_list)}
                }
                if !waiting && list_error.is_none() && !denied && rows.is_empty() {
                    div { class: "pms-empty",
                        p { class: "pms-empty-title", "No guest accounts match" }
                        p { class: "pms-muted", "Create one below, or check the filters." }
                    }
                }
                div { class: "pms-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "pms-row pms-row-active" } else { "pms-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "pms-row-title", "{row.title}" }
                                span { class: "pms-row-sub", "{row.sub}" }
                            }
                            span { class: "pms-row-amount", "{row.amount}" }
                        }
                    }
                }
                if !waiting && list_error.is_none() && !denied {
                    nav { class: "pms-pager", aria_label: "Guest account pages",
                        button {
                            class: "pms-btn pms-btn-ghost",
                            disabled: cursor_now.is_none(),
                            onclick: move |_| {
                                picked.set(None);
                                let cur = cursor.read().clone();
                                cursor.set(prev_cursor(cur.as_deref()));
                            },
                            "Previous"
                        }
                        span { class: "pms-muted", "Page {page_now}" }
                        button {
                            class: "pms-btn pms-btn-ghost",
                            disabled: !has_next,
                            onclick: move |_| {
                                picked.set(None);
                                cursor.set(next_cursor.clone());
                            },
                            "Next"
                        }
                    }
                }
            }
            if !waiting && !denied {
            section { class: "pms-card", aria_label: "New guest account",
                h2 { class: "pms-h2", "New guest account" }
                {AccountCreateForm(port.clone(), guest_opts.clone(), reservation_opts.clone(), guests_waiting || reservations_waiting, can_account_create(&permissions_now), refresh_all)}
            }
            }
            if !waiting && !denied {
            section { class: "pms-card", aria_label: "Company credit",
                h2 { class: "pms-h2", "Company credit" }
                if credits_waiting {
                    p { class: "pms-muted", "Loading…" }
                }
                if let Some(error) = &credit_error {
                    {fail_block(error, retry_credits)}
                }
                if !credits_waiting && credit_error.is_none() {
                    {CreditRequestForm(port.clone(), credit_parties.clone(), credit_currency.clone(), can_credit_request(&permissions_now), refresh_all)}
                    h3 { class: "pms-h3", "Awaiting a decision" }
                    if pending_credits.is_empty() {
                        p { class: "pms-muted", "No credit requests are awaiting a decision." }
                    }
                    for credit in pending_credits.clone() {
                        {CreditDecisionActions(port.clone(), credit.clone(), credit_parties.clone(), credit_currency.clone(), permissions_now.clone(), credit_user.clone(), refresh_all)}
                    }
                    if !approved_credit_list.is_empty() {
                        h3 { class: "pms-h3", "Approved credit" }
                        for credit in approved_credit_list.clone() {
                            div { key: "approved-{credit.id}", class: "pms-field",
                                dt { "{party_label(&credit_parties, &credit.party_id)}" }
                                dd { "{credit_state_label(&credit.state)} · {money(credit.limit_minor, &credit_currency)} · {credit.terms} days" }
                            }
                        }
                    }
                }
            }
            }
            if !waiting && !denied {
            section { class: "pms-card", aria_label: "Charge corrections",
                h2 { class: "pms-h2", "Charge corrections" }
                if corrections_waiting {
                    p { class: "pms-muted", "Loading…" }
                }
                if let Some(error) = &correction_error {
                    {fail_block(error, retry_corrections)}
                }
                if !corrections_waiting && correction_error.is_none() {
                    if correction_items.is_empty() {
                        p { class: "pms-muted", "No charge corrections are awaiting review." }
                    }
                    for correction in correction_items.clone() {
                        {CorrectionReviewActions(port.clone(), correction.clone(), correction_permissions.clone(), correction_state.clone(), correction_user.clone(), refresh_all)}
                    }
                }
            }
            }
            if !waiting && !denied {
            section { class: "pms-card", aria_label: "Bank transfers",
                h2 { class: "pms-h2", "Bank transfers" }
                if transfers_waiting {
                    p { class: "pms-muted", "Loading…" }
                }
                if let Some(error) = &transfer_error {
                    {fail_block(error, retry_transfers)}
                }
                if !transfers_waiting && transfer_error.is_none() {
                    if pending_transfer_list.is_empty() {
                        p { class: "pms-muted", "No bank transfers are awaiting verification." }
                    }
                    for transfer in pending_transfer_list.clone() {
                        {TransferActions(port.clone(), transfer.clone(), transfer_evidence.clone(), transfer_permissions.clone(), transfer_state.clone(), transfer_business_date.clone(), transfer_user.clone(), refresh_all)}
                    }
                }
            }
            }
            if let Some(id) = &want {
                section { class: "pms-card", aria_label: "Guest account record",
                    h2 { class: "pms-h2", "Guest account {id}" }
                    match view(fresh_record) {
                        View::Wait => rsx! { p { class: "pms-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! {
                            {account_detail(detail)}
                            {ChargeAddForm(port.clone(), detail.account.clone(), can_cashier(&permissions_now), refresh_all)}
                            {AdjustmentForm(port.clone(), detail.account.clone(), can_cashier(&permissions_now), refresh_all)}
                            {ReverseEntryForm(port.clone(), detail.account.clone(), detail.entries.clone(), can_cashier(&permissions_now), refresh_all)}
                            {PaymentForm(port.clone(), detail.account.clone(), payment_shifts.clone(), can_payment(&permissions_now, &detail.account.state), refresh_all)}
                            {TransferRequestForm(port.clone(), detail.account.clone(), payment_shifts.clone(), transfer_state.clone(), transfer_permissions.clone(), refresh_all)}
                            if !transfers_for_account(&pending_transfer_list, &detail.account.id).is_empty() {
                                h3 { class: "pms-h3", "Pending bank transfers on this guest account" }
                                for transfer in transfers_for_account(&pending_transfer_list, &detail.account.id) {
                                    div { key: "pending-transfer-{transfer.id}", class: "pms-field",
                                        dt { "{transfer_row(&transfer).title}" }
                                        dd { "{transfer_row(&transfer).sub} · {transfer_row(&transfer).amount}" }
                                    }
                                }
                            }
                            {ApplyDepositForm(port.clone(), detail.account.clone(), can_payment(&permissions_now, &detail.account.state), refresh_all)}
                            {RefundRequestForm(port.clone(), detail.account.clone(), can_payment(&permissions_now, &detail.account.state), refresh_all)}
                            h3 { class: "pms-h3", "Refunds" }
                            if refunds_for_account(&refund_list, &detail.account.id).is_empty() {
                                p { class: "pms-muted", "No refunds have been requested on this guest account." }
                            }
                            for refund in refunds_for_account(&refund_list, &detail.account.id) {
                                if refund.state == "requested" {
                                    {RefundDecisionActions(port.clone(), refund.clone(), detail.account.currency.clone(), permissions_now.clone(), credit_user.clone(), refresh_all)}
                                } else if refund.state == "approved" {
                                    {RefundPayForm(port.clone(), refund.clone(), detail.account.clone(), payment_shifts.clone(), permissions_now.clone(), refresh_all)}
                                } else {
                                    div { key: "refund-{refund.id}", class: "pms-field",
                                        dt { "{refund_row(&refund, &detail.account.currency).title}" }
                                        dd { "{refund_row(&refund, &detail.account.currency).sub} · {refund_row(&refund, &detail.account.currency).amount}" }
                                    }
                                }
                            }
                            {AccountCreditForm(port.clone(), detail.account.clone(), approved_credit_list.clone(), credit_parties.clone(), credit_currency.clone(), can_credit_request(&permissions_now), refresh_all)}
                            {OtaSettleForm(port.clone(), detail.account.clone(), payment_shifts.clone(), transfer_state.clone(), transfer_permissions.clone(), refresh_all)}
                            {AccountRenameForm(port.clone(), detail.account.clone(), can_cashier(&permissions_now), refresh_all)}
                            {AccountTransferForm(port.clone(), detail.account.clone(), detail.entries.clone(), page_accounts.clone(), can_cashier(&permissions_now), refresh_all)}
                            {CorrectionRequestForm(port.clone(), detail.account.clone(), correctable_entries(&detail.entries, &correction_items), correction_items.clone(), correction_state.clone(), permissions_now.clone(), refresh_all)}
                            {AccountMergeForm(port.clone(), detail.account.clone(), page_accounts.clone(), can_cashier(&permissions_now), refresh_all)}
                            {AccountCloseForm(port.clone(), detail.account.clone(), can_cashier(&permissions_now), refresh_all)}
                        },
                        View::Ready(None) => rsx! {
                            p { class: "pms-muted", "No guest account is linked to this record in the current workspace view." }
                        },
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
fn GuestSaveForm(
    port: Arc<dyn PmsPort>,
    guest: Option<Guest>,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let init_name = guest.as_ref().map(|item| item.name.clone()).unwrap_or_default();
    let init_email = guest.as_ref().map(|item| item.email.clone()).unwrap_or_default();
    let init_phone = guest.as_ref().map(|item| item.phone.clone()).unwrap_or_default();
    let init_nat = guest.as_ref().map(|item| item.nationality.clone()).unwrap_or_default();
    let init_doc = guest.as_ref().map(|item| item.document_ref.clone()).unwrap_or_default();
    let init_lang = guest.as_ref().map(|item| item.preferred_language.clone()).unwrap_or_default();
    let init_room = guest.as_ref().map(|item| item.room_preference.clone()).unwrap_or_default();
    let init_notes = guest.as_ref().map(|item| item.notes.clone()).unwrap_or_default();
    let guest_id = guest.as_ref().map(|item| item.id.clone());
    let mut d_name = use_signal(|| init_name);
    let mut d_email = use_signal(|| init_email);
    let mut d_phone = use_signal(|| init_phone);
    let mut d_nat = use_signal(|| init_nat);
    let mut d_doc = use_signal(|| init_doc);
    let mut d_lang = use_signal(|| init_lang);
    let mut d_room = use_signal(|| init_room);
    let mut d_notes = use_signal(|| init_notes);
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let name_now = d_name.read().clone();
    let email_now = d_email.read().clone();
    let phone_now = d_phone.read().clone();
    let nat_now = d_nat.read().clone();
    let doc_now = d_doc.read().clone();
    let lang_now = d_lang.read().clone();
    let room_now = d_room.read().clone();
    let notes_now = d_notes.read().clone();
    let locked = state.locked || !allowed;
    let editing = guest_id.is_some();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", if editing { "Edit guest" } else { "New guest" } }
            if !allowed {
                p { class: "pms-muted", "Guest details need the reservations permission while the hotel day is open or in setup." }
            }
            div { class: "pms-form",
                label { class: "pms-form-field", for: "pms-guest-name",
                    "Guest name"
                    input { id: "pms-guest-name", class: "pms-input", r#type: "text", value: "{name_now}", disabled: locked, oninput: move |event| d_name.set(event.value()) }
                }
                label { class: "pms-form-field", for: "pms-guest-email",
                    "Email"
                    input { id: "pms-guest-email", class: "pms-input", r#type: "email", value: "{email_now}", disabled: locked, oninput: move |event| d_email.set(event.value()) }
                }
                label { class: "pms-form-field", for: "pms-guest-phone",
                    "Phone"
                    input { id: "pms-guest-phone", class: "pms-input", r#type: "tel", value: "{phone_now}", disabled: locked, oninput: move |event| d_phone.set(event.value()) }
                }
                label { class: "pms-form-field", for: "pms-guest-nationality",
                    "Nationality"
                    input { id: "pms-guest-nationality", class: "pms-input", r#type: "text", value: "{nat_now}", disabled: locked, oninput: move |event| d_nat.set(event.value()) }
                }
                label { class: "pms-form-field", for: "pms-guest-doc",
                    "Document reference"
                    input { id: "pms-guest-doc", class: "pms-input", r#type: "text", value: "{doc_now}", disabled: locked, oninput: move |event| d_doc.set(event.value()) }
                }
                label { class: "pms-form-field", for: "pms-guest-lang",
                    "Preferred language"
                    input { id: "pms-guest-lang", class: "pms-input", r#type: "text", value: "{lang_now}", disabled: locked, oninput: move |event| d_lang.set(event.value()) }
                }
                label { class: "pms-form-field", for: "pms-guest-room",
                    "Room preference"
                    input { id: "pms-guest-room", class: "pms-input", r#type: "text", value: "{room_now}", disabled: locked, oninput: move |event| d_room.set(event.value()) }
                }
                label { class: "pms-form-field", for: "pms-guest-notes",
                    "Notes"
                    input { id: "pms-guest-notes", class: "pms-input", r#type: "text", value: "{notes_now}", disabled: locked, oninput: move |event| d_notes.set(event.value()) }
                }
            }
            button {
                class: "pms-btn",
                disabled: state.submitting || state.uncertain || !allowed,
                onclick: move |_| {
                    let name = d_name.read().trim().to_owned();
                    let email = d_email.read().trim().to_owned();
                    if name.is_empty() || name.chars().count() > 2000 {
                        sub.validation.set(Some("Enter the guest name (up to 2000 characters).".to_owned()));
                    } else if !email.is_empty() && (email.chars().count() > 254 || !valid_email_ui(&email)) {
                        sub.validation.set(Some("Enter a valid email or leave it empty.".to_owned()));
                    } else {
                        let target = guest_id.clone().unwrap_or_default();
                        sub.queue.call((target, SectionAction::GuestSave {
                            id: guest_id.clone(),
                            name,
                            email,
                            phone: d_phone.read().trim().to_owned(),
                            nationality: d_nat.read().trim().to_owned(),
                            document_ref: d_doc.read().trim().to_owned(),
                            notes: d_notes.read().trim().to_owned(),
                            preferred_language: opt_text(&d_lang.read()),
                            room_preference: opt_text(&d_room.read()),
                        }));
                    }
                },
                if state.submitting { "Working…" } else if editing { "Save guest" } else { "Create guest" }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn ServiceRequestForm(
    port: Arc<dyn PmsPort>,
    guest: Guest,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let mut d_text = use_signal(String::new);
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let text_now = d_text.read().clone();
    let guest_id = guest.id.clone();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "New service request" }
            if !allowed {
                p { class: "pms-muted", "Service requests need the front desk permission while the hotel day is open." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "pms-req-new-text",
                    "Request"
                    input { id: "pms-req-new-text", class: "pms-input", r#type: "text", value: "{text_now}", disabled: state.locked || !allowed, oninput: move |event| d_text.set(event.value()) }
                }
                button {
                    class: "pms-btn",
                    disabled: state.submitting || state.uncertain || !allowed,
                    onclick: move |_| {
                        let text = d_text.read().trim().to_owned();
                        if text.is_empty() || text.chars().count() > 500 {
                            sub.validation.set(Some("Enter a service request (up to 500 characters).".to_owned()));
                        } else {
                            sub.queue.call((guest_id.clone(), SectionAction::ServiceRequest {
                                guest_id: guest_id.clone(),
                                request_id: None,
                                text,
                                state: "open".to_owned(),
                            }));
                        }
                    },
                    if state.submitting { "Working…" } else { "Add request" }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn ServiceRequestEdit(
    port: Arc<dyn PmsPort>,
    guest_id: String,
    request: ServiceRequest,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let init_text = request.text.clone();
    let init_state = request.state.clone();
    let rid = request.id.clone();
    let mut d_text = use_signal(|| init_text);
    let mut d_state = use_signal(|| init_state);
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let text_now = d_text.read().clone();
    let state_now = d_state.read().clone();
    let locked = state.locked || !allowed;
    rsx! {
        div { class: "pms-actions",
            if !allowed {
                p { class: "pms-muted", "Open requests can be updated only with the front desk permission while the hotel day is open." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "pms-req-{rid}-text",
                    "Request"
                    input { id: "pms-req-{rid}-text", class: "pms-input", r#type: "text", value: "{text_now}", disabled: locked, oninput: move |event| d_text.set(event.value()) }
                }
                label { class: "pms-form-field", for: "pms-req-{rid}-state",
                    "State"
                    select { id: "pms-req-{rid}-state", class: "pms-input", value: "{state_now}", disabled: locked, onchange: move |event| d_state.set(event.value()),
                        for item in SERVICE_STATES {
                            option { key: "{item}", value: "{item}", "{request_state_label(item)}" }
                        }
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: state.submitting || state.uncertain || !allowed,
                    onclick: move |_| {
                        let text = d_text.read().trim().to_owned();
                        if text.is_empty() || text.chars().count() > 500 {
                            sub.validation.set(Some("Enter a service request (up to 500 characters).".to_owned()));
                        } else {
                            sub.queue.call((guest_id.clone(), SectionAction::ServiceRequest {
                                guest_id: guest_id.clone(),
                                request_id: Some(rid.clone()),
                                text,
                                state: d_state.read().clone(),
                            }));
                        }
                    },
                    if state.submitting { "Working…" } else { "Save request" }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
pub fn Guests(port: Arc<dyn PmsPort>, holding_slug: String) -> Element {
    let scope = night_scope_key(&holding_slug, &port);
    rsx! {
        GuestsBodyView { key: "{scope}", port: Port(port), holding_slug: holding_slug }
    }
}

#[component]
fn GuestsBodyView(port: Port, holding_slug: String) -> Element {
    GuestsBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn GuestsBody(port: Arc<dyn PmsPort>, holding_slug: String) -> Element {
    let mut d_q = use_signal(String::new);
    let mut applied = use_signal(GuestFilter::default);
    let mut form_error = use_signal(|| None::<String>);
    let mut cursor = use_signal(|| None::<String>);
    let stamp_now = night_scope_key(&holding_slug, &port);
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let mut live_pick = use_signal(|| stamp_now.clone());
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let filter = applied.read().clone();
            let cur = cursor.read().clone();
            (Some(stamp), p.list_guests_in(&filter, cur.as_deref()).await)
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let stamp_rec_now = format!(
        "{}\u{1f}{}",
        stamp_now,
        picked.read().clone().unwrap_or_default()
    );
    if *live_pick.read() != stamp_rec_now {
        live_pick.set(stamp_rec_now.clone());
    }
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let stamp = live_pick.read().clone();
            let want = picked.read().clone();
            match want {
                Some(id) => (Some(stamp), p.get_guest(&id).await),
                None => (None, Ok(None)),
            }
        }
    });
    let got = list.read();
    let fresh_list = stamped(&stamp_now, (*got).as_ref());
    let (page_data, list_error): (Option<GuestPage>, Option<PmsError>) =
        match view(fresh_list) {
            View::Ready(page) => (Some((*page).clone()), None),
            View::Fail(error) => (None, Some(error.clone())),
            View::Wait => (None, None),
        };
    let waiting = fresh_list.is_none();
    let is_filtered = !applied.read().is_default();
    let want = picked.read().clone();
    let got_record = record.read();
    let form_message = form_error.read().clone();
    let q_now = d_q.read().clone();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh_all = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
    });
    let cursor_now = cursor.read().clone();
    let page_now = page_no(cursor_now.as_deref());
    let next_cursor = page_data.as_ref().and_then(|page| page.next_cursor.clone());
    let has_next = next_cursor.is_some();
    let permissions_now: Vec<String> = page_data
        .as_ref()
        .map(|page| page.permissions.clone())
        .unwrap_or_default();
    let property_now = page_data
        .as_ref()
        .map(|page| page.property_state.clone())
        .unwrap_or_default();
    let view_ok = can_guests_view(&permissions_now);
    let save_ok = can_guest_save(&permissions_now, &property_now);
    let svc_ok = can_service_request(&permissions_now, &property_now);
    let rows: Vec<Row> = page_data
        .as_ref()
        .map(|page| page.items.iter().map(guest_row).collect())
        .unwrap_or_default();
    let fresh_record = fresh_record(Some(stamp_rec_now.as_str()), (*got_record).as_ref());
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Guests", &holding_slug)}
            section { class: "pms-card", aria_label: "Find a guest",
                h2 { class: "pms-h2", "Find a guest" }
                div { class: "pms-form",
                    label { class: "pms-form-field", for: "pms-guest-q",
                        "Search"
                        input { id: "pms-guest-q", class: "pms-input", r#type: "search", placeholder: "Guest name, email or phone", value: "{q_now}", oninput: move |event| d_q.set(event.value()) }
                    }
                }
                if let Some(message) = &form_message {
                    p { class: "pms-error", role: "alert", "{message}" }
                }
                div { class: "pms-form-actions",
                    button {
                        class: "pms-btn",
                        onclick: move |_| {
                            match GuestFilter::new(d_q.read().clone()) {
                                Ok(filter) => {
                                    form_error.set(None);
                                    picked.set(None);
                                    cursor.set(None);
                                    applied.set(filter);
                                }
                                Err(error) => form_error.set(Some(error_line(&error))),
                            }
                        },
                        "Show guests"
                    }
                    if is_filtered {
                        button {
                            class: "pms-btn pms-btn-ghost",
                            onclick: move |_| {
                                d_q.set(String::new());
                                form_error.set(None);
                                picked.set(None);
                                cursor.set(None);
                                applied.set(GuestFilter::default());
                            },
                            "Clear filters"
                        }
                    }
                }
            }
            section { class: "pms-card", aria_label: "Guests",
                h2 { class: "pms-h2", "Guests" }
                if waiting {
                    p { class: "pms-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && !view_ok {
                    p { class: "pms-muted", "Guest profiles are hidden for your role. A reservations, front desk, cashier or reports role can see them." }
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "pms-empty",
                        p { class: "pms-empty-title", "No guests match" }
                        p { class: "pms-muted", "Guests are created below, or chosen from a reservation." }
                    }
                }
                div { class: "pms-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "pms-row pms-row-active" } else { "pms-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "pms-row-title", "{row.title}" }
                                span { class: "pms-row-sub", "{row.sub}" }
                            }
                            span { class: "pms-row-amount", "{row.amount}" }
                        }
                    }
                }
                if !waiting && list_error.is_none() {
                    nav { class: "pms-pager", aria_label: "Guest pages",
                        button {
                            class: "pms-btn pms-btn-ghost",
                            disabled: cursor_now.is_none(),
                            onclick: move |_| {
                                picked.set(None);
                                let cur = cursor.read().clone();
                                cursor.set(prev_cursor(cur.as_deref()));
                            },
                            "Previous"
                        }
                        span { class: "pms-muted", "Page {page_now}" }
                        button {
                            class: "pms-btn pms-btn-ghost",
                            disabled: !has_next,
                            onclick: move |_| {
                                picked.set(None);
                                cursor.set(next_cursor.clone());
                            },
                            "Next"
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "pms-card", aria_label: "Guest record",
                    h2 { class: "pms-h2", "Guest {id}" }
                    match view(fresh_record) {
                        View::Wait => rsx! { p { class: "pms-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(guest)) => rsx! {
                            {guest_fields(guest)}
                            div { key: "edit-guest-{guest.id}",
                                {GuestSaveForm(port.clone(), Some(guest.clone()), save_ok, refresh_all)}
                            }
                            h3 { class: "pms-h3", "Service requests" }
                            if guest.requests.is_empty() {
                                p { class: "pms-muted", "No service requests for this guest yet." }
                            }
                            for req in guest.requests.clone() {
                                div { key: "{req.id}", class: "pms-field",
                                    dt { "{req.text}" }
                                    dd { "{request_state_label(&req.state)}" }
                                }
                                if can_edit_request(&req.state) {
                                    div { key: "edit-{req.id}",
                                        {ServiceRequestEdit(port.clone(), guest.id.clone(), req.clone(), svc_ok, refresh_all)}
                                    }
                                }
                            }
                            {ServiceRequestForm(port.clone(), guest.clone(), svc_ok, refresh_all)}
                        },
                        View::Ready(None) => rsx! {
                            p { class: "pms-muted", "No guest is linked to this record in the current workspace view." }
                        },
                    }
                }
            }
            if want.is_none() {
                section { class: "pms-card", aria_label: "New guest",
                    {GuestSaveForm(port.clone(), None, save_ok, refresh_all)}
                }
            }
        }
    }
}

pub const RESERVATION_SOURCES: &[&str] = &[
    "direct",
    "phone",
    "walk_in",
    "Booking.com",
    "Agoda",
    "Expedia",
    "other_ota",
];

pub fn rates_for_type(rates: &[RateOption], type_id: &str) -> Vec<RateOption> {
    rates
        .iter()
        .filter(|rate| rate.active && (type_id.is_empty() || rate.type_id == type_id))
        .cloned()
        .collect()
}

#[allow(non_snake_case)]
fn ReservationCreateForm(
    port: Arc<dyn PmsPort>,
    guests: Vec<GuestOption>,
    room_types: Vec<crate::port::RoomTypeOption>,
    rates: Vec<RateOption>,
    business_date: String,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let mut d_guest = use_signal(String::new);
    let mut d_new_name = use_signal(String::new);
    let mut d_new_email = use_signal(String::new);
    let mut d_new_phone = use_signal(String::new);
    let mut d_source = use_signal(|| "direct".to_owned());
    let mut d_source_name = use_signal(String::new);
    let mut d_type = use_signal(String::new);
    let mut d_rate = use_signal(String::new);
    let mut d_arrival = use_signal(String::new);
    let mut d_departure = use_signal(String::new);
    let mut d_adults = use_signal(|| "2".to_owned());
    let mut d_quantity = use_signal(|| "1".to_owned());
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let type_now = d_type.read().clone();
    let visible_rates = rates_for_type(&rates, &type_now);
    let has_choices = !room_types.is_empty() && !rates.is_empty();
    let guest_now = d_guest.read().clone();
    let name_now = d_new_name.read().clone();
    let email_now = d_new_email.read().clone();
    let phone_now = d_new_phone.read().clone();
    let source_now = d_source.read().clone();
    let source_name_now = d_source_name.read().clone();
    let rate_now = d_rate.read().clone();
    let arrival_now = d_arrival.read().clone();
    let departure_now = d_departure.read().clone();
    let adults_now = d_adults.read().clone();
    let quantity_now = d_quantity.read().clone();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "New reservation" }
            if !allowed {
                p { class: "pms-muted", "Creating reservations needs the reservations permission in this workspace." }
            }
            if allowed && !has_choices {
                p { class: "pms-muted", "Room types and rates are not available in this view yet, so a reservation cannot be started here." }
            }
            if allowed && has_choices {
                p { class: "pms-muted", "Choose an existing guest or enter a new guest, then one room line. The hotel prices the stay from the selected rate when it saves." }
                div { class: "pms-form",
                    label { class: "pms-form-field", for: "pms-res-guest",
                        "Guest profile"
                        select {
                            id: "pms-res-guest",
                            class: "pms-input",
                            value: "{guest_now}",
                            disabled: state.locked,
                            onchange: move |event| d_guest.set(event.value()),
                            option { value: "", "Create a guest with this booking" }
                            for guest in guests.clone() {
                                option { key: "{guest.id}", value: "{guest.id}", "{guest_label(&guest)}" }
                            }
                        }
                    }
                    label { class: "pms-form-field", for: "pms-res-new-name",
                        "New guest name"
                        input { id: "pms-res-new-name", class: "pms-input", r#type: "text", value: "{name_now}", disabled: state.locked || !guest_now.is_empty(), oninput: move |event| d_new_name.set(event.value()) }
                    }
                    label { class: "pms-form-field", for: "pms-res-new-email",
                        "New guest email"
                        input { id: "pms-res-new-email", class: "pms-input", r#type: "email", value: "{email_now}", disabled: state.locked || !guest_now.is_empty(), oninput: move |event| d_new_email.set(event.value()) }
                    }
                    label { class: "pms-form-field", for: "pms-res-new-phone",
                        "New guest phone"
                        input { id: "pms-res-new-phone", class: "pms-input", r#type: "tel", value: "{phone_now}", disabled: state.locked || !guest_now.is_empty(), oninput: move |event| d_new_phone.set(event.value()) }
                    }
                    label { class: "pms-form-field", for: "pms-res-source",
                        "Booking source"
                        select {
                            id: "pms-res-source",
                            class: "pms-input",
                            value: "{source_now}",
                            disabled: state.locked,
                            onchange: move |event| d_source.set(event.value()),
                            for source in RESERVATION_SOURCES {
                                option { key: "{source}", value: "{source}", "{source}" }
                            }
                        }
                    }
                    if source_now == "other_ota" {
                        label { class: "pms-form-field", for: "pms-res-source-name",
                            "OTA name"
                            input { id: "pms-res-source-name", class: "pms-input", r#type: "text", value: "{source_name_now}", disabled: state.locked, oninput: move |event| d_source_name.set(event.value()) }
                        }
                    }
                    label { class: "pms-form-field", for: "pms-res-type",
                        "Room type"
                        select {
                            id: "pms-res-type",
                            class: "pms-input",
                            value: "{type_now}",
                            disabled: state.locked,
                            onchange: move |event| { d_type.set(event.value()); d_rate.set(String::new()); },
                            option { value: "", "Choose a room type" }
                            for room_type in room_types.clone() {
                                option { key: "{room_type.id}", value: "{room_type.id}", "{room_type.name}" }
                            }
                        }
                    }
                    label { class: "pms-form-field", for: "pms-res-rate",
                        "Rate"
                        select {
                            id: "pms-res-rate",
                            class: "pms-input",
                            value: "{rate_now}",
                            disabled: state.locked || visible_rates.is_empty(),
                            onchange: move |event| d_rate.set(event.value()),
                            option { value: "", "Choose a rate" }
                            for rate in visible_rates.clone() {
                                option { key: "{rate.id}", value: "{rate.id}", "{rate.name}" }
                            }
                        }
                    }
                    label { class: "pms-form-field", for: "pms-res-arrival",
                        "Arrival"
                        input { id: "pms-res-arrival", class: "pms-input", r#type: "date", value: "{arrival_now}", disabled: state.locked, oninput: move |event| d_arrival.set(event.value()) }
                    }
                    label { class: "pms-form-field", for: "pms-res-departure",
                        "Departure"
                        input { id: "pms-res-departure", class: "pms-input", r#type: "date", value: "{departure_now}", disabled: state.locked, oninput: move |event| d_departure.set(event.value()) }
                    }
                    label { class: "pms-form-field", for: "pms-res-adults",
                        "Adults"
                        input { id: "pms-res-adults", class: "pms-input", r#type: "text", inputmode: "numeric", value: "{adults_now}", disabled: state.locked, oninput: move |event| d_adults.set(event.value()) }
                    }
                    label { class: "pms-form-field", for: "pms-res-quantity",
                        "Rooms"
                        input { id: "pms-res-quantity", class: "pms-input", r#type: "text", inputmode: "numeric", value: "{quantity_now}", disabled: state.locked, oninput: move |event| d_quantity.set(event.value()) }
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: state.submitting || state.uncertain,
                    onclick: move |_| {
                        let guest_id = d_guest.read().trim().to_owned();
                        let source_raw = d_source.read().clone();
                        let source = if source_raw == "other_ota" { d_source_name.read().trim().to_owned() } else { source_raw };
                        let adults: i64 = d_adults.read().trim().parse().unwrap_or(0);
                        let quantity: i64 = d_quantity.read().trim().parse().unwrap_or(0);
                        let line = ReservationLineInput {
                            type_id: d_type.read().clone(),
                            rate_id: d_rate.read().clone(),
                            arrival: d_arrival.read().trim().to_owned(),
                            departure: d_departure.read().trim().to_owned(),
                            adults,
                            quantity,
                        };
                        let valid_line = !line.type_id.is_empty() && !line.rate_id.is_empty()
                            && crate::port::parse_day(&line.arrival).is_some()
                            && crate::port::parse_day(&line.departure).is_some()
                            && (1..=50).contains(&adults) && (1..=200).contains(&quantity);
                        if source.trim().is_empty() {
                            sub.validation.set(Some("Choose a booking source.".to_owned()));
                        } else if !valid_line {
                            sub.validation.set(Some("Choose a room type and rate, valid dates, adults 1–50 and rooms 1–200.".to_owned()));
                        } else if !guest_id.is_empty() {
                            sub.queue.call((String::new(), SectionAction::ReservationCreate {
                                guest_id: Some(guest_id),
                                guest: None,
                                source,
                                business_date: business_date.clone(),
                                rooms: vec![line],
                            }));
                        } else {
                            let guest = ReservationGuestInput {
                                name: d_new_name.read().trim().to_owned(),
                                email: d_new_email.read().trim().to_owned(),
                                phone: d_new_phone.read().trim().to_owned(),
                            };
                            if guest.name.is_empty() || guest.email.is_empty() || guest.phone.is_empty() {
                                sub.validation.set(Some("Enter the new guest name, email and phone, or choose a guest profile.".to_owned()));
                            } else {
                                sub.queue.call((String::new(), SectionAction::ReservationCreate {
                                    guest_id: None,
                                    guest: Some(guest),
                                    source,
                                    business_date: business_date.clone(),
                                    rooms: vec![line],
                                }));
                            }
                        }
                    },
                    if state.submitting { "Working…" } else { "Create reservation" }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn BlockForm(
    port: Arc<dyn PmsPort>,
    room_types: Vec<crate::port::RoomTypeOption>,
    blocks: Vec<MaintenanceBlock>,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let mut d_name = use_signal(String::new);
    let mut d_type = use_signal(String::new);
    let mut d_from = use_signal(String::new);
    let mut d_to = use_signal(String::new);
    let mut d_release = use_signal(String::new);
    let mut d_quantity = use_signal(|| "1".to_owned());
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let active = group_blocks(&blocks);
    let name_now = d_name.read().clone();
    let type_now = d_type.read().clone();
    let from_now = d_from.read().clone();
    let to_now = d_to.read().clone();
    let release_now = d_release.read().clone();
    let quantity_now = d_quantity.read().clone();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Group blocks" }
            if !allowed {
                p { class: "pms-muted", "Group blocks need the reservations permission while the hotel is open." }
            }
            if active.is_empty() {
                p { class: "pms-muted", "No active group block is held for this hotel." }
            }
            for block in active.clone() {
                div { key: "{block.id}", class: "pms-action-form",
                    p { class: "pms-muted", "{block_row(&block).title} · {block_row(&block).sub} · {block_row(&block).amount}" }
                    if allowed {
                        button {
                            class: "pms-btn pms-btn-ghost",
                            disabled: state.submitting || state.uncertain,
                            onclick: {
                                let block_id = block.id.clone();
                                move |_| sub.queue.call((block_id.clone(), SectionAction::BlockRelease { block_id: block_id.clone() }))
                            },
                            if state.submitting { "Working…" } else { "Release block" }
                        }
                    }
                }
            }
            if allowed && room_types.is_empty() {
                p { class: "pms-muted", "Room types are not available in this view yet, so a group block cannot be started here." }
            }
            if allowed && !room_types.is_empty() {
                div { class: "pms-form",
                    label { class: "pms-form-field", for: "pms-blk-name",
                        "Group name"
                        input { id: "pms-blk-name", class: "pms-input", r#type: "text", value: "{name_now}", disabled: state.locked, oninput: move |event| d_name.set(event.value()) }
                    }
                    label { class: "pms-form-field", for: "pms-blk-type",
                        "Room type"
                        select {
                            id: "pms-blk-type",
                            class: "pms-input",
                            value: "{type_now}",
                            disabled: state.locked,
                            onchange: move |event| d_type.set(event.value()),
                            option { value: "", "Choose a room type" }
                            for room_type in room_types.clone() {
                                option { key: "{room_type.id}", value: "{room_type.id}", "{room_type.name}" }
                            }
                        }
                    }
                    label { class: "pms-form-field", for: "pms-blk-from",
                        "Held from"
                        input { id: "pms-blk-from", class: "pms-input", r#type: "date", value: "{from_now}", disabled: state.locked, oninput: move |event| d_from.set(event.value()) }
                    }
                    label { class: "pms-form-field", for: "pms-blk-to",
                        "Held to"
                        input { id: "pms-blk-to", class: "pms-input", r#type: "date", value: "{to_now}", disabled: state.locked, oninput: move |event| d_to.set(event.value()) }
                    }
                    label { class: "pms-form-field", for: "pms-blk-release",
                        "Return unused rooms by"
                        input { id: "pms-blk-release", class: "pms-input", r#type: "date", value: "{release_now}", disabled: state.locked, oninput: move |event| d_release.set(event.value()) }
                    }
                    label { class: "pms-form-field", for: "pms-blk-qty",
                        "Rooms held"
                        input { id: "pms-blk-qty", class: "pms-input", r#type: "text", inputmode: "numeric", value: "{quantity_now}", disabled: state.locked, oninput: move |event| d_quantity.set(event.value()) }
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: state.submitting || state.uncertain,
                    onclick: move |_| {
                        let name = d_name.read().trim().to_owned();
                        let from = d_from.read().trim().to_owned();
                        let to = d_to.read().trim().to_owned();
                        let release = d_release.read().trim().to_owned();
                        let quantity: i64 = d_quantity.read().trim().parse().unwrap_or(0);
                        let dates_ok = crate::port::parse_day(&from).is_some()
                            && crate::port::parse_day(&to).is_some()
                            && crate::port::parse_day(&release).is_some()
                            && to > from
                            && release <= from;
                        if name.is_empty() || name.chars().count() > 2000 {
                            sub.validation.set(Some("Enter the group name (up to 2000 characters).".to_owned()));
                        } else if d_type.read().trim().is_empty() {
                            sub.validation.set(Some("Choose a room type for this group block.".to_owned()));
                        } else if !dates_ok {
                            sub.validation.set(Some("Choose valid dates: the block must end after it starts, and unused rooms are returned on or before the start.".to_owned()));
                        } else if !(1..=1000).contains(&quantity) {
                            sub.validation.set(Some("Enter rooms held between 1 and 1000.".to_owned()));
                        } else {
                            sub.queue.call((String::new(), SectionAction::BlockCreate {
                                name,
                                type_id: d_type.read().trim().to_owned(),
                                from,
                                to,
                                release_date: release,
                                quantity,
                            }));
                        }
                    },
                    if state.submitting { "Working…" } else { "Hold group block" }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
struct ChangeFromPms(Arc<dyn PmsPort>);

impl crate::booking::ReservationChangePort for ChangeFromPms {
    fn reservation_change<'a>(
        &'a self,
        command: &'a crate::booking::ChangeCommand,
        key: &'a str,
    ) -> crate::port::Fut<'a, crate::booking::ChangeReceipt> {
        self.0.reservation_change(command, key)
    }
}

fn ReservationActions(
    port: Arc<dyn PmsPort>,
    detail: ReservationDetail,
    done: Callback<()>,
) -> Element {
    let change_port: Arc<dyn crate::booking::ReservationChangePort> =
        Arc::new(ChangeFromPms(port.clone()));
    let mut d_cancel = use_signal(String::new);
    let mut d_noshow = use_signal(String::new);
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let reservation = detail.reservation.clone();
    let allowed = can_reservations(&detail.permissions);
    let cancel_ok = allowed && can_reservation_cancel(&reservation.state, reservation.has_booking_policy);
    let noshow_ok = allowed && can_reservation_no_show(&reservation.state);
    let cancel_now = d_cancel.read().clone();
    let noshow_now = d_noshow.read().clone();
    let reservation_id = reservation.id.clone();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Reservation actions" }
            if cancel_ok {
                div { class: "pms-action-form",
                    label { class: "pms-form-field", for: "pms-res-cancel-reason",
                        "Cancellation reason"
                        textarea { id: "pms-res-cancel-reason", class: "pms-input", value: "{cancel_now}", disabled: state.locked, oninput: move |event| d_cancel.set(event.value()) }
                    }
                    p { class: "pms-muted", "No cancellation fee is charged here. If a fee applies, finance must handle it separately." }
                    button {
                        class: "pms-btn pms-btn-ghost",
                        disabled: state.submitting || state.uncertain,
                        onclick: {
                            let reservation_id = reservation_id.clone();
                            move |_| {
                                let reason = d_cancel.read().trim().to_owned();
                                if reason.chars().count() < 3 || reason.chars().count() > 2000 {
                                    sub.validation.set(Some("Give a cancellation reason of at least 3 characters (up to 2000).".to_owned()));
                                } else {
                                    sub.queue.call((reservation_id.clone(), SectionAction::ReservationCancel { reservation_id: reservation_id.clone(), reason }));
                                }
                            }
                        },
                        if state.submitting { "Working…" } else { "Cancel reservation" }
                    }
                }
            }
            if noshow_ok {
                div { class: "pms-action-form",
                    label { class: "pms-form-field", for: "pms-res-noshow-reason",
                        "No-show reason"
                        textarea { id: "pms-res-noshow-reason", class: "pms-input", value: "{noshow_now}", disabled: state.locked, oninput: move |event| d_noshow.set(event.value()) }
                    }
                    p { class: "pms-muted", "No fee is charged here; if a fee applies, finance must handle it separately." }
                    button {
                        class: "pms-btn pms-btn-ghost",
                        disabled: state.submitting || state.uncertain,
                        onclick: {
                            let reservation_id = reservation_id.clone();
                            move |_| {
                                let reason = d_noshow.read().trim().to_owned();
                                if reason.is_empty() || reason.chars().count() > 2000 {
                                    sub.validation.set(Some("Give a no-show reason (up to 2000 characters).".to_owned()));
                                } else {
                                    sub.queue.call((reservation_id.clone(), SectionAction::ReservationNoShow { reservation_id: reservation_id.clone(), reason }));
                                }
                            }
                        },
                        if state.submitting { "Working…" } else { "Record no-show" }
                    }
                }
            }
            {crate::booking::ReservationChangeForm(change_port, detail.clone(), detail.room_types.clone(), detail.rates.clone(), detail.business_date.clone(), detail.property_id.clone(), detail.property_version, detail.reservation_version, done)}
            if !allowed {
                p { class: "pms-muted", "Reservation actions need the reservations permission in this workspace." }
            } else if !cancel_ok && !noshow_ok {
                p { class: "pms-muted", "No reservation action is available while this reservation is {reservation.state}." }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

fn reservation_detail(detail: &ReservationDetail) -> Element {
    rsx! {
        {reservation_fields(&detail.reservation)}
        h3 { class: "pms-h3", "Linked stays" }
        {linked_stay_lines(&detail.stays, &detail.rooms)}
    }
}

pub fn reservation_status_label(status: &str) -> &str {
    match status {
        "" => "All reservations",
        other => reservation_state_label(other),
    }
}

#[allow(non_snake_case)]
pub fn Reservations(port: Arc<dyn PmsPort>, holding_slug: String) -> Element {
    let scope = night_scope_key(&holding_slug, &port);
    rsx! {
        ReservationsBodyView { key: "{scope}", port: Port(port), holding_slug: holding_slug }
    }
}

#[component]
fn ReservationsBodyView(port: Port, holding_slug: String) -> Element {
    ReservationsBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn ReservationsBody(port: Arc<dyn PmsPort>, holding_slug: String) -> Element {
    let mut d_status = use_signal(String::new);
    let mut d_q = use_signal(String::new);
    let mut d_from = use_signal(String::new);
    let mut d_to = use_signal(String::new);
    let mut applied = use_signal(|| ReservationFilter::default());
    let mut form_error = use_signal(|| None::<String>);
    let mut cursor = use_signal(|| None::<String>);
    let stamp_now = night_scope_key(&holding_slug, &port);
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let mut live_pick = use_signal(|| stamp_now.clone());
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let filter = applied.read().clone();
            let cur = cursor.read().clone();
            (
                Some(stamp),
                p.list_reservations_in(&filter, cur.as_deref()).await,
            )
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let stamp_rec_now = format!(
        "{}\u{1f}{}",
        stamp_now,
        picked.read().clone().unwrap_or_default()
    );
    if *live_pick.read() != stamp_rec_now {
        live_pick.set(stamp_rec_now.clone());
    }
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let stamp = live_pick.read().clone();
            let want = picked.read().clone();
            match want {
                Some(id) => (Some(stamp), p.get_reservation(&id).await),
                None => (None, Ok(None)),
            }
        }
    });
    let got = list.read();
    let fresh_list = stamped(&stamp_now, (*got).as_ref());
    let (page_data, list_error): (Option<ReservationPage>, Option<PmsError>) =
        match view(fresh_list) {
            View::Ready(page) => (Some((*page).clone()), None),
            View::Fail(error) => (None, Some(error.clone())),
            View::Wait => (None, None),
        };
    let view_ok = page_data
        .as_ref()
        .map(can_view_reservations)
        .unwrap_or(false);
    let denied = !view_ok && page_data.is_some();
    let page_data = if view_ok { page_data } else { None };
    let waiting = fresh_list.is_none();
    let is_filtered = !applied.read().is_default();
    let want = picked.read().clone();
    let want = if view_ok { want } else { None };
    let got_record = record.read();
    let form_message = form_error.read().clone();
    let status_now = d_status.read().clone();
    let q_now = d_q.read().clone();
    let from_now = d_from.read().clone();
    let to_now = d_to.read().clone();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh_all = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
    });
    let cursor_now = cursor.read().clone();
    let page_now = page_no(cursor_now.as_deref());
    let next_cursor = page_data.as_ref().and_then(|page| page.next_cursor.clone());
    let has_next = next_cursor.is_some();
    let rows: Vec<Row> = page_data.as_ref().map(reservation_rows).unwrap_or_default();
    let guests_now: Vec<GuestOption> = page_data.as_ref().map(|page| page.guests.clone()).unwrap_or_default();
    let types_now: Vec<crate::port::RoomTypeOption> = page_data.as_ref().map(|page| page.room_types.clone()).unwrap_or_default();
    let rates_now: Vec<RateOption> = page_data.as_ref().map(|page| page.rates.clone()).unwrap_or_default();
    let blocks_now: Vec<MaintenanceBlock> = page_data.as_ref().map(|page| page.blocks.clone()).unwrap_or_default();
    let business_now: String = page_data.as_ref().map(|page| page.business_date.clone()).unwrap_or_default();
    let property_state_now: String = page_data.as_ref().map(|page| page.property_state.clone()).unwrap_or_default();
    let permissions_now: Vec<String> = page_data.as_ref().map(|page| page.permissions.clone()).unwrap_or_default();
    let fresh_record = fresh_record(Some(stamp_rec_now.as_str()), (*got_record).as_ref());
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Reservations", &holding_slug)}
            if !denied {
            section { class: "pms-card", aria_label: "Find a reservation",
                h2 { class: "pms-h2", "Find a reservation" }
                div { class: "pms-form",
                    label { class: "pms-form-field", for: "pms-bk-from",
                        "From"
                        input { id: "pms-bk-from", class: "pms-input", r#type: "date", value: "{from_now}", oninput: move |event| d_from.set(event.value()) }
                    }
                    label { class: "pms-form-field", for: "pms-bk-to",
                        "To"
                        input { id: "pms-bk-to", class: "pms-input", r#type: "date", value: "{to_now}", oninput: move |event| d_to.set(event.value()) }
                    }
                    label { class: "pms-form-field", for: "pms-bk-status",
                        "State"
                        select { id: "pms-bk-status", class: "pms-input", value: "{status_now}", onchange: move |event| d_status.set(event.value()),
                            for status in crate::port::RESERVATION_STATUSES {
                                option { key: "{status}", value: "{status}", "{reservation_status_label(status)}" }
                            }
                        }
                    }
                    label { class: "pms-form-field", for: "pms-bk-q",
                        "Search"
                        input { id: "pms-bk-q", class: "pms-input", r#type: "search", placeholder: "Guest name or confirmation number", value: "{q_now}", oninput: move |event| d_q.set(event.value()) }
                    }
                }
                if let Some(message) = &form_message {
                    p { class: "pms-error", role: "alert", "{message}" }
                }
                div { class: "pms-form-actions",
                    button {
                        class: "pms-btn",
                        onclick: move |_| {
                            match ReservationFilter::new(
                                d_status.read().clone(),
                                d_q.read().clone(),
                                opt_text(&d_from.read()),
                                opt_text(&d_to.read()),
                            ) {
                                Ok(filter) => {
                                    form_error.set(None);
                                    picked.set(None);
                                    cursor.set(None);
                                    applied.set(filter);
                                }
                                Err(error) => form_error.set(Some(error_line(&error))),
                            }
                        },
                        "Show reservations"
                    }
                    if is_filtered {
                        button {
                            class: "pms-btn pms-btn-ghost",
                            onclick: move |_| {
                                d_status.set(String::new());
                                d_q.set(String::new());
                                d_from.set(String::new());
                                d_to.set(String::new());
                                form_error.set(None);
                                picked.set(None);
                                cursor.set(None);
                                applied.set(ReservationFilter::default());
                            },
                            "Clear filters"
                        }
                    }
                }
                if page_data.is_some() {
                    {ReservationCreateForm(port.clone(), guests_now.clone(), types_now.clone(), rates_now.clone(), business_now.clone(), can_reservations(&permissions_now), refresh_all)}
                    {BlockForm(port.clone(), types_now.clone(), blocks_now.clone(), can_block(&permissions_now, &property_state_now), refresh_all)}
                }
            }
            }
            section { class: "pms-card", aria_label: "Reservations list",
                h2 { class: "pms-h2", "Reservations" }
                if waiting {
                    p { class: "pms-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if denied {
                    {fail_block(&PmsError::Forbidden, retry_list)}
                }
                if !waiting && list_error.is_none() && !denied && rows.is_empty() {
                    div { class: "pms-empty",
                        p { class: "pms-empty-title", "No reservations match" }
                        p { class: "pms-muted", "Try a wider date range or another state." }
                    }
                }
                div { class: "pms-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "pms-row pms-row-active" } else { "pms-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "pms-row-title", "{row.title}" }
                                span { class: "pms-row-sub", "{row.sub}" }
                            }
                            span { class: "pms-row-amount", "{row.amount}" }
                        }
                    }
                }
                if !waiting && list_error.is_none() && !denied {
                    nav { class: "pms-pager", aria_label: "Reservation pages",
                        button {
                            class: "pms-btn pms-btn-ghost",
                            disabled: cursor_now.is_none(),
                            onclick: move |_| {
                                picked.set(None);
                                let cur = cursor.read().clone();
                                cursor.set(prev_cursor(cur.as_deref()));
                            },
                            "Previous"
                        }
                        span { class: "pms-muted", "Page {page_now}" }
                        button {
                            class: "pms-btn pms-btn-ghost",
                            disabled: !has_next,
                            onclick: move |_| {
                                picked.set(None);
                                cursor.set(next_cursor.clone());
                            },
                            "Next"
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "pms-card", aria_label: "Reservation record",
                    h2 { class: "pms-h2", "Reservation {id}" }
                    match view(fresh_record) {
                        View::Wait => rsx! { p { class: "pms-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) if !can_view_reservation_detail(detail) => {
                            fail_block(&PmsError::Forbidden, retry_record)
                        }
                        View::Ready(Some(detail)) => rsx! {
                            {reservation_detail(detail)}
                            {ReservationActions(port.clone(), detail.clone(), refresh_all)}
                        },
                        View::Ready(None) => not_found("Reservation not found"),
                    }
                }
            }
        }
    }
}

pub fn pinned_reservation(
    want: &str,
    detail: ReservationDetail,
) -> Result<ReservationDetail, PmsError> {
    if !want.is_empty() && detail.reservation.id == want {
        Ok(detail)
    } else {
        Err(PmsError::Unavailable(
            "mismatched reservation id in PMS response".to_owned(),
        ))
    }
}

#[allow(non_snake_case)]
pub fn ReservationRecord(
    port: Arc<dyn PmsPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let scope = format!("{}\u{1f}{id}", night_scope_key(&holding_slug, &port));
    rsx! {
        ReservationRecordBodyView { key: "{scope}", port: Port(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn ReservationRecordBodyView(port: Port, holding_slug: String, id: String) -> Element {
    ReservationRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn ReservationRecordBody(
    port: Arc<dyn PmsPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let stamp_now = format!("{}\u{1f}{id}", night_scope_key(&holding_slug, &port));
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let value = if want.is_empty() {
                Ok(None)
            } else {
                match p.get_reservation(&want).await {
                    Ok(Some(detail)) => pinned_reservation(&want, detail).map(Some),
                    other => other,
                }
            };
            (Some(stamp), value)
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.clear();
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = record;
        r.clear();
        r.restart();
    });
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Reservation", &holding_slug)}
            section { class: "pms-card", aria_label: "Reservation record",
                match view(stamped(&stamp_now, (*got).as_ref())) {
                    View::Wait => rsx! { p { class: "pms-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) if !can_view_reservation_detail(detail) => {
                        fail_block(&PmsError::Forbidden, retry)
                    }
                    View::Ready(Some(detail)) => rsx! {
                        {reservation_detail(detail)}
                        {ReservationActions(port.clone(), detail.clone(), refresh)}
                    },
                    View::Ready(None) => not_found("Reservation not found"),
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReservationsRecordTarget {
    Stay,
    Entry,
    HotelSources,
    HotelRecord,
}

pub fn reservations_record_target(kind: &str) -> Option<ReservationsRecordTarget> {
    match kind {
        "pms_record" => Some(ReservationsRecordTarget::Stay),
        "pms_entry" => Some(ReservationsRecordTarget::Entry),
        "pms_hotel_sources" => Some(ReservationsRecordTarget::HotelSources),
        "pms_hotel_record" => Some(ReservationsRecordTarget::HotelRecord),
        _ => None,
    }
}

pub fn reservations_record_section_ok(section: &str) -> bool {
    section == "overview"
}

pub fn reservations_record_labels(kind: &str) -> (&'static str, &'static str) {
    match kind {
        "pms_hotel_sources" => ("Hotel sources", "Hotel sources not found"),
        "pms_hotel_record" => ("Hotel setup", "Hotel not found"),
        "pms_entry" => ("Guest account entry", "Entry not found"),
        "pms_record" => ("Stay", "Stay not found"),
        _ => ("Record", "Record not found"),
    }
}

#[allow(non_snake_case)]
pub fn ReservationsRecordSection(
    port: Arc<dyn PmsPort>,
    holding_slug: String,
    id: String,
    record_kind: String,
    section: String,
) -> Element {
    let target = if reservations_record_section_ok(&section) {
        reservations_record_target(&record_kind)
    } else {
        None
    };
    let target = match target {
        Some(ReservationsRecordTarget::HotelSources) if id.is_empty() => None,
        other => other,
    };
    let (fallback_title, fallback_label) = reservations_record_labels(&record_kind);
    let fallback_aria = format!("{fallback_title} record");
    let body = match target {
        Some(ReservationsRecordTarget::Stay) => {
            rsx! { { StayRecord(port, holding_slug, id) } }
        }
        Some(ReservationsRecordTarget::Entry) => rsx! { { EntryRecord(port, holding_slug, id) } },
        Some(ReservationsRecordTarget::HotelSources) => {
            rsx! { { Reservations(port, holding_slug) } }
        }
        Some(ReservationsRecordTarget::HotelRecord) => {
            rsx! { { HotelSetupRecord(port, holding_slug, id) } }
        }
        None => rsx! {
            div { class: "pms-root",
                style { "{CSS}" }
                {head(fallback_title, &holding_slug)}
                section { class: "pms-card", aria_label: "{fallback_aria}",
                    {not_found(fallback_label)}
                }
            }
        },
    };
    rsx! { {body} }
}

fn item_detail(item: &Item, currency: &str) -> Element {
    rsx! {
        dl { class: "pms-fields",
            div { class: "pms-field",
                dt { "Type" }
                dd { "{item_kind_label(&item.kind)}" }
            }
            div { class: "pms-field",
                dt { "Stock" }
                dd { "{item_counts_line(item)}" }
            }
            div { class: "pms-field",
                dt { "Price" }
                dd { "{money(item.price_minor, currency)}" }
            }
            div { class: "pms-field",
                dt { "Product" }
                dd { "{item.product_id}" }
            }
            div { class: "pms-field",
                dt { "Warehouse" }
                dd { "{item.warehouse_id}" }
            }
        }
    }
}

#[allow(non_snake_case)]
fn ItemSaveForm(
    port: Arc<dyn PmsPort>,
    existing: Option<Item>,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let mut d_name = use_signal(|| {
        existing
            .as_ref()
            .map(|item| item.name.clone())
            .unwrap_or_default()
    });
    let mut d_kind = use_signal(|| {
        existing
            .as_ref()
            .map(|item| item.kind.clone())
            .unwrap_or_else(|| "minibar".to_owned())
    });
    let mut d_product = use_signal(|| {
        existing
            .as_ref()
            .map(|item| item.product_id.clone())
            .unwrap_or_default()
    });
    let mut d_warehouse = use_signal(|| {
        existing
            .as_ref()
            .map(|item| item.warehouse_id.clone())
            .unwrap_or_default()
    });
    let mut d_price = use_signal(|| {
        existing
            .as_ref()
            .map(|item| minor_plain(item.price_minor))
            .unwrap_or_default()
    });
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let name_now = d_name.read().clone();
    let kind_now = d_kind.read().clone();
    let product_now = d_product.read().clone();
    let warehouse_now = d_warehouse.read().clone();
    let price_now = d_price.read().clone();
    let existing_id = existing.as_ref().map(|item| item.id.clone());
    let is_edit = existing_id.is_some();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", if is_edit { "Save item" } else { "Add item" } }
            if !allowed {
                p { class: "pms-muted", "Saving items needs the configure permission in this workspace." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "pms-item-name",
                    "Name"
                    input {
                        id: "pms-item-name",
                        class: "pms-input",
                        r#type: "text",
                        value: "{name_now}",
                        disabled: state.locked || !allowed,
                        oninput: move |event| d_name.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-item-kind",
                    "Type"
                    select {
                        id: "pms-item-kind",
                        class: "pms-input",
                        value: "{kind_now}",
                        disabled: state.locked || !allowed,
                        onchange: move |event| d_kind.set(event.value()),
                        for kind in ITEM_KINDS {
                            option { key: "{kind}", value: "{kind}", "{item_kind_label(kind)}" }
                        }
                    }
                }
                label { class: "pms-form-field", for: "pms-item-product",
                    "Product ID"
                    input {
                        id: "pms-item-product",
                        class: "pms-input",
                        r#type: "text",
                        value: "{product_now}",
                        disabled: state.locked || !allowed,
                        oninput: move |event| d_product.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-item-warehouse",
                    "Warehouse ID"
                    input {
                        id: "pms-item-warehouse",
                        class: "pms-input",
                        r#type: "text",
                        value: "{warehouse_now}",
                        disabled: state.locked || !allowed,
                        oninput: move |event| d_warehouse.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-item-price",
                    "Price"
                    input {
                        id: "pms-item-price",
                        class: "pms-input",
                        r#type: "text",
                        inputmode: "decimal",
                        placeholder: "0.00",
                        value: "{price_now}",
                        disabled: state.locked || !allowed,
                        oninput: move |event| d_price.set(event.value()),
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: state.submitting || state.uncertain || !allowed,
                    onclick: move |_| {
                        let target = existing_id.clone().unwrap_or_default();
                        let price_text = d_price.read().clone();
                        match parse_minor(&price_text).or_else(|| {
                            if price_text.trim().is_empty() {
                                Some(0)
                            } else {
                                None
                            }
                        }) {
                            Some(price_minor) => {
                                sub.queue.call((target.clone(), SectionAction::ItemSave {
                                    id: existing_id.clone(),
                                    name: d_name.read().clone(),
                                    kind: d_kind.read().clone(),
                                    product_id: d_product.read().clone(),
                                    warehouse_id: d_warehouse.read().clone(),
                                    price_minor,
                                }));
                            }
                            None => sub.validation.set(Some("Enter an item price of zero or more, like 25 or 25.50.".to_owned())),
                        }
                    },
                    if state.submitting { "Working…" } else if is_edit { "Save item" } else { "Add item" }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

fn movement_ops(kind: &str) -> Vec<&'static str> {
    match kind {
        "minibar" => vec!["minibar.charge"],
        "supply" => vec!["supply.consume"],
        "linen" => vec![
            "linen.receive",
            "linen.issue",
            "linen.return",
            "linen.wash",
            "linen.clean",
            "linen.loss",
        ],
        _ => Vec::new(),
    }
}

#[allow(non_snake_case)]
fn MovementForm(
    port: Arc<dyn PmsPort>,
    item: Item,
    rooms: Vec<Room>,
    accounts: Vec<GuestAccount>,
    permissions: Vec<String>,
    property_state: String,
    done: Callback<()>,
) -> Element {
    let ops = movement_ops(&item.kind);
    let mut d_op = use_signal(|| ops.first().copied().unwrap_or_default().to_owned());
    let mut d_qty = use_signal(String::new);
    let mut d_room = use_signal(String::new);
    let mut d_account = use_signal(String::new);
    let mut d_reason = use_signal(String::new);
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let op_now = d_op.read().clone();
    let qty_now = d_qty.read().clone();
    let room_now = d_room.read().clone();
    let account_now = d_account.read().clone();
    let reason_now = d_reason.read().clone();
    let is_minibar = item.kind == "minibar";
    let allowed = if is_minibar {
        can_minibar_charge(&permissions, &property_state)
    } else {
        can_stock_move(&permissions, &property_state)
    };
    let item_id = item.id.clone();
    let open_accounts: Vec<GuestAccount> = accounts
        .iter()
        .filter(|account| can_charge_add(&account.state))
        .cloned()
        .collect();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Move stock" }
            p { class: "pms-muted", "{item_counts_line(&item)}" }
            if !movement_stock_hint(&op_now).is_empty() {
                p { class: "pms-muted", "{movement_stock_hint(&op_now)}" }
            }
            if !allowed {
                p { class: "pms-muted",
                    if is_minibar {
                        "Minibar charges need the cashier permission while the hotel is open."
                    } else {
                        "Stock and linen moves need the housekeeping permission while the hotel is open."
                    }
                }
            }
            if allowed && ops.is_empty() {
                p { class: "pms-muted", "This item type has no stock movement." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "pms-move-op",
                    "Action"
                    select {
                        id: "pms-move-op",
                        class: "pms-input",
                        value: "{op_now}",
                        disabled: state.locked || !allowed || ops.len() <= 1,
                        onchange: move |event| d_op.set(event.value()),
                        for op in ops.clone() {
                            option { key: "{op}", value: "{op}", "{movement_label(op)}" }
                        }
                    }
                }
                label { class: "pms-form-field", for: "pms-move-qty",
                    "Quantity"
                    input {
                        id: "pms-move-qty",
                        class: "pms-input",
                        r#type: "text",
                        inputmode: "numeric",
                        placeholder: "1",
                        value: "{qty_now}",
                        disabled: state.locked || !allowed,
                        oninput: move |event| d_qty.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-move-room",
                    "Room"
                    select {
                        id: "pms-move-room",
                        class: "pms-input",
                        value: "{room_now}",
                        disabled: state.locked || !allowed,
                        onchange: move |event| d_room.set(event.value()),
                        option { key: "pms-move-room-none", value: "", "No room" }
                        for room in rooms.iter().filter(|room| room.active) {
                            option { key: "{room.id}", value: "{room.id}", "{room.number} · {room.type_id}" }
                        }
                    }
                }
                if is_minibar {
                    label { class: "pms-form-field", for: "pms-move-account",
                        "Guest account"
                        select {
                            id: "pms-move-account",
                            class: "pms-input",
                            value: "{account_now}",
                            disabled: state.locked || !allowed,
                            onchange: move |event| d_account.set(event.value()),
                            option { key: "pms-move-account-none", value: "", "Choose a guest account" }
                            for account in open_accounts.iter() {
                                option { key: "{account.id}", value: "{account.id}", "{account.name}" }
                            }
                        }
                    }
                }
                label { class: "pms-form-field", for: "pms-move-reason",
                    if op_now == "linen.loss" { "Reason (required for a loss)" } else { "Reason" }
                    input {
                        id: "pms-move-reason",
                        class: "pms-input",
                        r#type: "text",
                        value: "{reason_now}",
                        disabled: state.locked || !allowed,
                        oninput: move |event| d_reason.set(event.value()),
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: state.submitting || state.uncertain || !allowed || ops.is_empty(),
                    onclick: {
                        let item_id = item_id.clone();
                        move |_| {
                            let quantity = d_qty.read().trim().parse::<i64>().unwrap_or(0);
                            if !(1..=crate::port::MAX_QUANTITY).contains(&quantity) {
                                sub.validation.set(Some("Enter a quantity between 1 and 100000.".to_owned()));
                                return;
                            }
                            let room_id = d_room.read().clone();
                            let guest_account_id = d_account.read().clone();
                            if d_op.read().as_str() == "minibar.charge" && guest_account_id.trim().is_empty() {
                                sub.validation.set(Some("Choose a guest account for this minibar charge.".to_owned()));
                                return;
                            }
                            let reason = d_reason.read().trim().to_owned();
                            if d_op.read().as_str() == "linen.loss" && reason.is_empty() {
                                sub.validation.set(Some("Give the reason for this linen loss.".to_owned()));
                                return;
                            }
                            let action = match d_op.read().as_str() {
                                "minibar.charge" => SectionAction::MinibarCharge { item_id: item_id.clone(), quantity, room_id, guest_account_id, reason },
                                "supply.consume" => SectionAction::SupplyConsume { item_id: item_id.clone(), quantity, room_id, guest_account_id, reason },
                                "linen.receive" => SectionAction::LinenReceive { item_id: item_id.clone(), quantity, room_id, guest_account_id, reason },
                                "linen.issue" => SectionAction::LinenIssue { item_id: item_id.clone(), quantity, room_id, guest_account_id, reason },
                                "linen.return" => SectionAction::LinenReturn { item_id: item_id.clone(), quantity, room_id, guest_account_id, reason },
                                "linen.wash" => SectionAction::LinenWash { item_id: item_id.clone(), quantity, room_id, guest_account_id, reason },
                                "linen.clean" => SectionAction::LinenClean { item_id: item_id.clone(), quantity, room_id, guest_account_id, reason },
                                _ => SectionAction::LinenLoss { item_id: item_id.clone(), quantity, room_id, guest_account_id, reason },
                            };
                            sub.queue.call((item_id.clone(), action));
                        }
                    },
                    if state.submitting { "Working…" } else { "Move stock" }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn LostSaveForm(
    port: Arc<dyn PmsPort>,
    rooms: Vec<Room>,
    guests: Vec<GuestOption>,
    business_date: String,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let mut d_desc = use_signal(String::new);
    let mut d_room = use_signal(String::new);
    let mut d_guest = use_signal(String::new);
    let mut d_location = use_signal(String::new);
    let mut d_notes = use_signal(String::new);
    let mut d_found = use_signal(|| business_date.clone());
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let desc_now = d_desc.read().clone();
    let room_now = d_room.read().clone();
    let guest_now = d_guest.read().clone();
    let location_now = d_location.read().clone();
    let notes_now = d_notes.read().clone();
    let found_now = d_found.read().clone();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Record lost property" }
            if !allowed {
                p { class: "pms-muted", "Recording lost property needs the housekeeping permission in this workspace." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "pms-lost-desc",
                    "Description"
                    input {
                        id: "pms-lost-desc",
                        class: "pms-input",
                        r#type: "text",
                        value: "{desc_now}",
                        disabled: state.locked || !allowed,
                        oninput: move |event| d_desc.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-lost-room",
                    "Room"
                    select {
                        id: "pms-lost-room",
                        class: "pms-input",
                        value: "{room_now}",
                        disabled: state.locked || !allowed,
                        onchange: move |event| d_room.set(event.value()),
                        option { key: "pms-lost-room-none", value: "", "Choose a room" }
                        for room in rooms.iter().filter(|room| room.active) {
                            option { key: "{room.id}", value: "{room.id}", "{room.number} · {room.type_id}" }
                        }
                    }
                }
                label { class: "pms-form-field", for: "pms-lost-guest",
                    "Guest"
                    select {
                        id: "pms-lost-guest",
                        class: "pms-input",
                        value: "{guest_now}",
                        disabled: state.locked || !allowed,
                        onchange: move |event| d_guest.set(event.value()),
                        option { key: "pms-lost-guest-none", value: "", "No guest" }
                        for guest in guests.iter() {
                            option { key: "{guest.id}", value: "{guest.id}", "{guest.name}" }
                        }
                    }
                }
                label { class: "pms-form-field", for: "pms-lost-location",
                    "Found at"
                    input {
                        id: "pms-lost-location",
                        class: "pms-input",
                        r#type: "text",
                        value: "{location_now}",
                        disabled: state.locked || !allowed,
                        oninput: move |event| d_location.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-lost-found",
                    "Found date"
                    input {
                        id: "pms-lost-found",
                        class: "pms-input",
                        r#type: "date",
                        value: "{found_now}",
                        disabled: state.locked || !allowed,
                        oninput: move |event| d_found.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-lost-notes",
                    "Notes"
                    input {
                        id: "pms-lost-notes",
                        class: "pms-input",
                        r#type: "text",
                        value: "{notes_now}",
                        disabled: state.locked || !allowed,
                        oninput: move |event| d_notes.set(event.value()),
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: state.submitting || state.uncertain || !allowed,
                    onclick: move |_| {
                        sub.queue.call((String::new(), SectionAction::LostSave {
                            id: None,
                            description: d_desc.read().clone(),
                            room_id: d_room.read().clone(),
                            guest_id: d_guest.read().clone(),
                            location: d_location.read().clone(),
                            notes: d_notes.read().clone(),
                            found_date: d_found.read().clone(),
                        }));
                    },
                    if state.submitting { "Working…" } else { "Record lost property" }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn LostReleaseForm(
    port: Arc<dyn PmsPort>,
    lost: LostItem,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let mut d_state = use_signal(|| "returned".to_owned());
    let mut d_notes = use_signal(String::new);
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let state_now = d_state.read().clone();
    let notes_now = d_notes.read().clone();
    let lost_id = lost.id.clone();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Release lost property" }
            if !allowed {
                p { class: "pms-muted", "Releasing lost property needs the housekeeping permission while the hotel is open, and the item must still be stored." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "pms-lost-release-{lost.id}",
                    "Outcome"
                    select {
                        id: "pms-lost-release-{lost.id}",
                        class: "pms-input",
                        value: "{state_now}",
                        disabled: state.locked || !allowed,
                        onchange: move |event| d_state.set(event.value()),
                        for release in LOST_RELEASE_STATES {
                            option { key: "{release}", value: "{release}", "{lost_state_label(release)}" }
                        }
                    }
                }
                label { class: "pms-form-field", for: "pms-lost-release-notes-{lost.id}",
                    "Release notes"
                    input {
                        id: "pms-lost-release-notes-{lost.id}",
                        class: "pms-input",
                        r#type: "text",
                        value: "{notes_now}",
                        disabled: state.locked || !allowed,
                        oninput: move |event| d_notes.set(event.value()),
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: state.submitting || state.uncertain || !allowed,
                    onclick: {
                        let lost_id = lost_id.clone();
                        move |_| {
                            sub.queue.call((lost_id.clone(), SectionAction::LostRelease {
                                id: lost_id.clone(),
                                state: d_state.read().clone(),
                                notes: d_notes.read().clone(),
                            }));
                        }
                    },
                    if state.submitting { "Working…" } else { "Release item" }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InventoryRecordTarget {
    Inventory,
    Entry,
}

pub fn inventory_record_target(kind: &str) -> Option<InventoryRecordTarget> {
    match kind {
        "pms_hotel_sources" => Some(InventoryRecordTarget::Inventory),
        "pms_entry" => Some(InventoryRecordTarget::Entry),
        _ => None,
    }
}

pub fn inventory_record_section_ok(section: &str) -> bool {
    section == "overview"
}

pub fn inventory_record_labels(kind: &str) -> (&'static str, &'static str) {
    match inventory_record_target(kind) {
        Some(InventoryRecordTarget::Inventory) => ("Hotel sources", "Hotel sources not found"),
        Some(InventoryRecordTarget::Entry) => ("Guest account entry", "Entry not found"),
        _ => ("Item", "Item not found"),
    }
}

#[allow(non_snake_case)]
pub fn InventoryRecordSection(
    port: Arc<dyn PmsPort>,
    holding_slug: String,
    id: String,
    record_kind: String,
    section: String,
) -> Element {
    let target = if inventory_record_section_ok(&section) {
        inventory_record_target(&record_kind)
    } else {
        None
    };
    let target = match target {
        Some(InventoryRecordTarget::Inventory) if id.is_empty() => None,
        other => other,
    };
    let (fallback_title, fallback_label) = inventory_record_labels(&record_kind);
    let fallback_aria = format!("{fallback_title} record");
    let body = match target {
        Some(InventoryRecordTarget::Inventory) => {
            rsx! { { Inventory(port, holding_slug) } }
        }
        Some(InventoryRecordTarget::Entry) => {
            rsx! { { EntryRecord(port, holding_slug, id) } }
        }
        None => rsx! {
            div { class: "pms-root",
                style { "{CSS}" }
                {head(fallback_title, &holding_slug)}
                section { class: "pms-card", aria_label: "{fallback_aria}",
                    {not_found(fallback_label)}
                }
            }
        },
    };
    rsx! { {body} }
}

#[allow(non_snake_case)]
pub fn Inventory(port: Arc<dyn PmsPort>, holding_slug: String) -> Element {
    let scope = night_scope_key(&holding_slug, &port);
    rsx! {
        InventoryBodyView { key: "{scope}", port: Port(port), holding_slug: holding_slug }
    }
}

#[component]
fn InventoryBodyView(port: Port, holding_slug: String) -> Element {
    InventoryBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn InventoryBody(port: Arc<dyn PmsPort>, holding_slug: String) -> Element {
    let mut d_q = use_signal(String::new);
    let mut applied = use_signal(|| InventoryFilter::default());
    let mut form_error = use_signal(|| None::<String>);
    let mut cursor = use_signal(|| None::<String>);
    let stamp_now = night_scope_key(&holding_slug, &port);
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let mut live_pick = use_signal(|| stamp_now.clone());
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let filter = applied.read().clone();
            let cur = cursor.read().clone();
            (Some(stamp), p.list_inventory_in(&filter, cur.as_deref()).await)
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let stamp_rec_now = format!(
        "{}\u{1f}{}",
        stamp_now,
        picked.read().clone().unwrap_or_default()
    );
    if *live_pick.read() != stamp_rec_now {
        live_pick.set(stamp_rec_now.clone());
    }
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let stamp = live_pick.read().clone();
            let want = picked.read().clone();
            match want {
                Some(id) => {
                    let value = match p.get_item(&id).await {
                        Ok(Some(item)) => pinned_item(&id, item).map(Some),
                        other => other,
                    };
                    (Some(stamp), value)
                }
                None => (None, Ok(None)),
            }
        }
    });
    let got = list.read();
    let fresh_list = stamped(&stamp_now, (*got).as_ref());
    let (page_data, list_error): (Option<InventoryPage>, Option<PmsError>) =
        match view(fresh_list) {
            View::Ready(page) => (Some((*page).clone()), None),
            View::Fail(error) => (None, Some(error.clone())),
            View::Wait => (None, None),
        };
    let waiting = fresh_list.is_none();
    let is_filtered = !applied.read().is_default();
    let want = picked.read().clone();
    let got_record = record.read();
    let form_message = form_error.read().clone();
    let q_now = d_q.read().clone();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh_all = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
    });
    let cursor_now = cursor.read().clone();
    let page_now = page_no(cursor_now.as_deref());
    let next_cursor = page_data.as_ref().and_then(|page| page.next_cursor.clone());
    let has_next = next_cursor.is_some();
    let rooms_now: Vec<Room> = page_data.as_ref().map(|page| page.rooms.clone()).unwrap_or_default();
    let accounts_now: Vec<GuestAccount> =
        page_data.as_ref().map(|page| page.accounts.clone()).unwrap_or_default();
    let guests_now: Vec<GuestOption> =
        page_data.as_ref().map(|page| page.guests.clone()).unwrap_or_default();
    let permissions_now: Vec<String> =
        page_data.as_ref().map(|page| page.permissions.clone()).unwrap_or_default();
    let business_now: String =
        page_data.as_ref().map(|page| page.business_date.clone()).unwrap_or_default();
    let state_now: String =
        page_data.as_ref().map(|page| page.property_state.clone()).unwrap_or_default();
    let currency_now: String =
        page_data.as_ref().map(|page| page.currency.clone()).unwrap_or_default();
    let movements_now: Vec<Movement> =
        page_data.as_ref().map(|page| page.movements.clone()).unwrap_or_default();
    let lost_now: Vec<LostItem> =
        page_data.as_ref().map(|page| page.lost_items.clone()).unwrap_or_default();
    let rows: Vec<Row> = page_data.as_ref().map(item_rows).unwrap_or_default();
    let movement_rows: Vec<Row> = movements_now
        .iter()
        .map(|movement| movement_row(movement, &rooms_now))
        .collect();
    let can_save_item = can_item_save(&permissions_now, &state_now);
    let can_record_lost = can_lost_save(&permissions_now, &state_now);
    let fresh_record = fresh_record(Some(stamp_rec_now.as_str()), (*got_record).as_ref());
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Minibar, linen and lost property", &holding_slug)}
            section { class: "pms-card", aria_label: "Find items",
                h2 { class: "pms-h2", "Find items" }
                p { class: "pms-muted", "Search minibar, supply and linen items by name, then pick one to move stock." }
                div { class: "pms-form",
                    label { class: "pms-form-field", for: "pms-inv-q",
                        "Search"
                        input { id: "pms-inv-q", class: "pms-input", r#type: "search", placeholder: "Item name", value: "{q_now}", oninput: move |event| d_q.set(event.value()) }
                    }
                }
                if let Some(message) = &form_message {
                    p { class: "pms-error", role: "alert", "{message}" }
                }
                div { class: "pms-form-actions",
                    button {
                        class: "pms-btn",
                        onclick: move |_| {
                            match InventoryFilter::new(d_q.read().clone()) {
                                Ok(filter) => {
                                    form_error.set(None);
                                    picked.set(None);
                                    cursor.set(None);
                                    applied.set(filter);
                                }
                                Err(error) => form_error.set(Some(error_line(&error))),
                            }
                        },
                        "Show items"
                    }
                    if is_filtered {
                        button {
                            class: "pms-btn pms-btn-ghost",
                            onclick: move |_| {
                                d_q.set(String::new());
                                form_error.set(None);
                                picked.set(None);
                                cursor.set(None);
                                applied.set(InventoryFilter::default());
                            },
                            "Clear search"
                        }
                    }
                }
            }
            section { class: "pms-card", aria_label: "Items",
                h2 { class: "pms-h2", "Items" }
                if waiting {
                    p { class: "pms-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "pms-empty",
                        p { class: "pms-empty-title", "No items match" }
                        p { class: "pms-muted", "Try another name, or clear the search." }
                    }
                }
                div { class: "pms-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "pms-row pms-row-active" } else { "pms-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "pms-row-title", "{row.title}" }
                                span { class: "pms-row-sub", "{row.sub}" }
                            }
                            span { class: "pms-row-amount", "{row.amount}" }
                        }
                    }
                }
                if !waiting && list_error.is_none() {
                    nav { class: "pms-pager", aria_label: "Item pages",
                        button {
                            class: "pms-btn pms-btn-ghost",
                            disabled: cursor_now.is_none(),
                            onclick: move |_| {
                                picked.set(None);
                                let cur = cursor.read().clone();
                                cursor.set(prev_cursor(cur.as_deref()));
                            },
                            "Previous"
                        }
                        span { class: "pms-muted", "Page {page_now}" }
                        button {
                            class: "pms-btn pms-btn-ghost",
                            disabled: !has_next,
                            onclick: move |_| {
                                picked.set(None);
                                cursor.set(next_cursor.clone());
                            },
                            "Next"
                        }
                    }
                }
                if page_data.is_some() {
                    {ItemSaveForm(port.clone(), None, can_save_item, refresh_all)}
                }
            }
            if let Some(id) = &want {
                section { class: "pms-card", aria_label: "Item record",
                    h2 { class: "pms-h2", "Item {id}" }
                    match view(fresh_record) {
                        View::Wait => rsx! { p { class: "pms-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(item)) => rsx! {
                            {item_detail(item, &currency_now)}
                            {ItemSaveForm(port.clone(), Some(item.clone()), can_save_item, refresh_all)}
                            {MovementForm(port.clone(), item.clone(), rooms_now.clone(), accounts_now.clone(), permissions_now.clone(), state_now.clone(), refresh_all)}
                        },
                        View::Ready(None) => not_found("Item not found"),
                    }
                }
            }
            if page_data.is_some() {
                section { class: "pms-card", aria_label: "Stock movements",
                    h2 { class: "pms-h2", "Recent movements" }
                    if movement_rows.is_empty() {
                        p { class: "pms-muted", "No movements are visible on this page." }
                    }
                    for row in movement_rows.clone() {
                        div { key: "{row.id}", class: "pms-row",
                            span {
                                span { class: "pms-row-title", "{row.title}" }
                                span { class: "pms-row-sub", "{row.sub}" }
                            }
                            span { class: "pms-row-amount", "{row.amount}" }
                        }
                    }
                }
                section { class: "pms-card", aria_label: "Lost property",
                    h2 { class: "pms-h2", "Lost property" }
                    {LostSaveForm(port.clone(), rooms_now.clone(), guests_now.clone(), business_now.clone(), can_record_lost, refresh_all)}
                    if lost_now.is_empty() {
                        p { class: "pms-muted", "No lost property is visible on this page." }
                    }
                    for lost in lost_now.clone() {
                        div { key: "lost-{lost.id}", class: "pms-field",
                            dt { "{lost_row(&lost, &rooms_now).title} · {lost_state_label(&lost.state)}" }
                            dd { "{lost_row(&lost, &rooms_now).sub}" }
                        }
                        if lost.state == "stored" {
                            {LostReleaseForm(port.clone(), lost.clone(), can_lost_release(&permissions_now, &state_now, &lost.state), refresh_all)}
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentBill {
    pub title: String,
    pub property_name: String,
    pub currency: String,
    pub business_date: String,
    pub guest_name: String,
    pub guest_contact: String,
    pub account_name: String,
    pub total_minor: i64,
    pub due_minor: Option<i64>,
    pub entries: Vec<Entry>,
}

pub fn document_title(kind: &str) -> &str {
    match kind {
        "invoice" => "Invoice / expense summary",
        "receipt" => "Receipt",
        "refund" => "Refund evidence",
        "credit_note" => "Credit note",
        "opening" => "Opening balance evidence",
        other => other,
    }
}

fn bill_obj(value: &serde_json::Value) -> Option<&serde_json::Map<String, serde_json::Value>> {
    value.as_object()
}

fn bill_text(
    value: &serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Option<String> {
    value.get(key)?.as_str().map(str::to_owned)
}

fn bill_int(
    value: &serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Option<i64> {
    value.get(key)?.as_i64()
}

fn bill_entry(row: &serde_json::Value, currency: &str) -> Option<Entry> {
    let row = bill_obj(row)?;
    let id = bill_text(row, "id")?;
    let data = bill_obj(row.get("data")?)?;
    let net = bill_int(data, "net")?;
    let service = bill_int(data, "service")?;
    let tax = bill_int(data, "tax")?;
    let total = bill_int(data, "total")?;
    let parts = net.checked_add(service).and_then(|sum| sum.checked_add(tax));
    let amount_only = net == 0 && service == 0 && tax == 0;
    if !amount_only && parts != Some(total) {
        return None;
    }
    Some(Entry {
        id,
        account_id: bill_text(data, "guestAccountId").unwrap_or_default(),
        date: bill_text(data, "date").unwrap_or_default(),
        description: bill_text(data, "description").unwrap_or_default(),
        kind: bill_text(data, "kind")?,
        reference: bill_text(data, "reference").unwrap_or_default(),
        total_minor: total,
        net_minor: net,
        service_minor: service,
        tax_minor: tax,
        method: bill_text(data, "method").unwrap_or_default(),
        original_id: bill_text(data, "originalId").unwrap_or_default(),
        source_key: bill_text(data, "sourceKey").unwrap_or_default(),
        currency: currency.to_owned(),
    })
}

pub fn document_bill(document: &Document) -> Option<DocumentBill> {
    let root: serde_json::Value = serde_json::from_str(&document.snapshot_json).ok()?;
    let root = bill_obj(&root)?;
    let property = bill_obj(root.get("property")?)?;
    let property_name = bill_text(property, "name")?;
    let currency = bill_text(property, "currency")?;
    if property_name.trim().is_empty() || currency.trim().is_empty() {
        return None;
    }
    let guest = bill_obj(root.get("guest")?)?;
    let guest_name = bill_text(guest, "name")?;
    if guest_name.trim().is_empty() {
        return None;
    }
    let guest_contact = join_bits(&[
        &bill_text(guest, "email").unwrap_or_default(),
        &bill_text(guest, "phone").unwrap_or_default(),
    ]);
    let account = bill_obj(root.get("guestAccount")?)?;
    let account_name = bill_text(account, "name")?;
    if account_name.trim().is_empty() {
        return None;
    }
    let due_minor = match account.get("due") {
        None | Some(serde_json::Value::Null) => None,
        _ => bill_int(account, "due"),
    };
    if account.contains_key("due") && !matches!(account.get("due"), None | Some(serde_json::Value::Null)) && due_minor.is_none() {
        return None;
    }
    let total_minor = bill_int(root, "amount")?;
    let business_date = bill_text(root, "businessDate").unwrap_or_default();
    let rows = root.get("entries")?.as_array()?;
    let mut entries = Vec::new();
    for row in rows {
        let entry = bill_entry(row, &currency)?;
        if document.kind != "invoice" || matches!(entry.kind.as_str(), "charge" | "adjustment" | "transfer") {
            entries.push(entry);
        }
    }
    Some(DocumentBill {
        title: document_title(&document.kind).to_owned(),
        property_name,
        currency,
        business_date,
        guest_name,
        guest_contact,
        account_name,
        total_minor,
        due_minor,
        entries,
    })
}

pub fn bill_entry_row(entry: &Entry) -> Row {
    Row {
        id: entry.id.clone(),
        title: if entry.description.trim().is_empty() {
            entry.kind.clone()
        } else {
            entry.description.clone()
        },
        sub: join_bits(&[
            &entry.date,
            &entry.kind,
            &format!("Net {}", money(entry.net_minor, &entry.currency)),
            &format!("Service {}", money(entry.service_minor, &entry.currency)),
            &format!("Tax {}", money(entry.tax_minor, &entry.currency)),
        ]),
        amount: money(entry.total_minor, &entry.currency),
    }
}

fn document_detail(document: &Document) -> Element {
    let finance = document
        .finance_id
        .clone()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "—".to_owned());
    let bill = document_bill(document);
    rsx! {
        if let Some(bill) = &bill {
            section { class: "pms-card", aria_label: "Issued document",
                h3 { class: "pms-h3", "{bill.title}" }
                p { class: "pms-muted", "{bill.property_name} · {bill.business_date}" }
                dl { class: "pms-fields",
                    div { class: "pms-field",
                        dt { "Guest" }
                        dd { "{bill.guest_name}" }
                    }
                    if !bill.guest_contact.is_empty() {
                        div { class: "pms-field",
                            dt { "Contact" }
                            dd { "{bill.guest_contact}" }
                        }
                    }
                    div { class: "pms-field",
                        dt { "Guest account" }
                        dd { "{bill.account_name}" }
                    }
                    div { class: "pms-field",
                        dt { "Total" }
                        dd { "{money(bill.total_minor, &bill.currency)}" }
                    }
                    if let Some(due) = bill.due_minor {
                        div { class: "pms-field",
                            dt { "Balance due at issue" }
                            dd { "{money(due, &bill.currency)}" }
                        }
                    }
                }
                if document.kind == "opening" {
                    p { class: "pms-muted", "Balances carried from the previous system. This evidence records no new cash receipt or historical revenue." }
                }
                if bill.entries.is_empty() {
                    p { class: "pms-muted", "This document lists no entries." }
                }
                div { class: "pms-rows",
                    for entry in bill.entries.clone() {
                        div { key: "{entry.id}", class: "pms-row",
                            span {
                                span { class: "pms-row-title", "{bill_entry_row(&entry).title}" }
                                span { class: "pms-row-sub", "{bill_entry_row(&entry).sub}" }
                            }
                            span { class: "pms-row-amount", "{bill_entry_row(&entry).amount}" }
                        }
                    }
                }
            }
        }
        dl { class: "pms-fields",
            div { class: "pms-field",
                dt { "Type" }
                dd { "{document.kind}" }
            }
            div { class: "pms-field",
                dt { "Hotel" }
                dd { "{document.property_id}" }
            }
            div { class: "pms-field",
                dt { "Guest account" }
                dd { "{document.guest_account_id}" }
            }
            div { class: "pms-field",
                dt { "Finance link" }
                dd { "{finance}" }
            }
            div { class: "pms-field",
                dt { "Created" }
                dd { "{document.created_at}" }
            }
            if bill.is_none() {
                div { class: "pms-field",
                    dt { "Snapshot" }
                    dd { pre { "{document.snapshot_json}" } }
                }
            }
        }
    }
}

pub fn pinned_document(want: &str, document: Document) -> Result<Document, PmsError> {
    if document.id == want {
        Ok(document)
    } else {
        Err(PmsError::Unavailable(
            "mismatched document id in PMS response".to_owned(),
        ))
    }
}

pub fn document_row(document: &DocumentSummary) -> Row {
    Row {
        id: document.id.clone(),
        title: document_title(&document.kind).to_owned(),
        sub: join_bits(&[
            &document.created_at.to_string(),
            &document.guest_account_id,
            &document.property_id,
        ]),
        amount: String::new(),
    }
}

pub fn document_rows(documents: &[DocumentSummary]) -> Vec<Row> {
    documents.iter().map(document_row).collect()
}

pub fn find_document<'a>(
    documents: &'a [DocumentSummary],
    id: &str,
) -> Option<&'a DocumentSummary> {
    documents.iter().find(|document| document.id == id)
}

pub fn pick_document(documents: &[DocumentSummary], id: &str) -> Pick {
    match find_document(documents, id) {
        Some(document) => Pick::Show(document.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn picked_document_summary<'a>(
    want: &str,
    documents: &'a [DocumentSummary],
) -> Option<&'a DocumentSummary> {
    find_document(documents, want)
}

pub fn document_in_scope(summary: &DocumentSummary, document: &Document) -> bool {
    summary.id == document.id && summary.property_id == document.property_id
}

#[allow(non_snake_case)]
pub fn DocumentRecord(
    port: Arc<dyn PmsPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let scope = format!("{}\u{1f}{id}", night_scope_key(&holding_slug, &port));
    rsx! {
        DocumentRecordBodyView { key: "{scope}", port: Port(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn DocumentRecordBodyView(port: Port, holding_slug: String, id: String) -> Element {
    DocumentRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn DocumentRecordBody(
    port: Arc<dyn PmsPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let stamp_now = format!("{}\u{1f}{id}", night_scope_key(&holding_slug, &port));
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let value = async {
                if want.is_empty() {
                    return Ok((None, None));
                }
                match p.get_document(&want).await? {
                    Some(document) => {
                        let document = pinned_document(&want, document)?;
                        let postings = p
                            .list_document_postings(&document.property_id, &document.id)
                            .await?;
                        Ok((Some(document), postings))
                    }
                    None => Ok((None, None)),
                }
            }
            .await;
            (Some(stamp), value)
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.clear();
        r.restart();
    });
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Document", &holding_slug)}
            section { class: "pms-card", aria_label: "Document record",
                match view(stamped(&stamp_now, (*got).as_ref())) {
                    View::Wait => rsx! { p { class: "pms-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready((Some(document), postings)) => rsx! {
                        {document_detail(document)}
                        section { class: "pms-card", aria_label: "Related postings",
                            h2 { class: "pms-h2", "Related postings" }
                            match postings {
                                None => rsx! { p { class: "pms-muted", "Related postings are unavailable in the current scope." } },
                                Some(ids) if ids.is_empty() => rsx! { p { class: "pms-muted", "No journal postings are linked to this document." } },
                                Some(ids) => rsx! {
                                    for journal_id in ids.clone() {
                                        div { key: "{journal_id}", class: "pms-field",
                                            dt { "Journal" }
                                            dd { "{journal_id}" }
                                        }
                                    }
                                },
                            }
                        }
                    },
                    View::Ready((None, _)) => not_found("Document not found"),
                }
            }
        }
    }
}

pub fn document_record_section_ok(section: &str) -> bool {
    section.is_empty() || section == "overview"
}

#[allow(non_snake_case)]
pub fn DocumentRecordSection(
    port: Arc<dyn PmsPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if document_record_section_ok(&section) {
        rsx! {
            { DocumentRecord(port, holding_slug, id) }
        }
    } else {
        rsx! {
            div { class: "pms-root",
                style { "{CSS}" }
                {head("Document", &holding_slug)}
                section { class: "pms-card", aria_label: "Document record",
                    {not_found("Document not found")}
                }
            }
        }
    }
}

pub fn snapshot_entry(document: &Document, entry_id: &str) -> Option<Entry> {
    if entry_id.is_empty() {
        return None;
    }
    let root: serde_json::Value = serde_json::from_str(&document.snapshot_json).ok()?;
    let root = bill_obj(&root)?;
    let currency = root
        .get("property")
        .and_then(bill_obj)
        .and_then(|property| bill_text(property, "currency"))
        .filter(|currency| !currency.trim().is_empty())?;
    let rows = root.get("entries")?.as_array()?;
    let row = rows.iter().find(|row| {
        bill_obj(row).and_then(|row| bill_text(row, "id")).as_deref() == Some(entry_id)
    })?;
    bill_entry(row, &currency)
}

pub fn snapshot_entry_allowed(permissions: &[String]) -> bool {
    (has_perm(permissions, "pms.read") || has_perm(permissions, "finance.read"))
        && can_document_view(permissions)
}

#[allow(non_snake_case)]
pub fn SnapshotEntryRecord(
    port: Arc<dyn PmsPort>,
    holding_slug: String,
    id: String,
    document_id: String,
) -> Element {
    let scope = format!(
        "{}\u{1f}{document_id}\u{1f}{id}",
        night_scope_key(&holding_slug, &port)
    );
    rsx! {
        SnapshotEntryRecordBodyView { key: "{scope}", port: Port(port), holding_slug: holding_slug, id: id, document_id: document_id }
    }
}

#[component]
fn SnapshotEntryRecordBodyView(
    port: Port,
    holding_slug: String,
    id: String,
    document_id: String,
) -> Element {
    SnapshotEntryRecordBody(port.0, holding_slug, id, document_id)
}

#[allow(non_snake_case)]
fn SnapshotEntryRecordBody(
    port: Arc<dyn PmsPort>,
    holding_slug: String,
    id: String,
    document_id: String,
) -> Element {
    let stamp_now = format!(
        "{}\u{1f}{document_id}\u{1f}{id}",
        night_scope_key(&holding_slug, &port)
    );
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let first = port.clone();
    let want = id.clone();
    let doc_want = document_id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        let doc_want = doc_want.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let value = async {
                if want.is_empty() || doc_want.is_empty() {
                    return Ok(None);
                }
                match p.get_document(&doc_want).await? {
                    Some(document) => {
                        let document = pinned_document(&doc_want, document)?;
                        Ok(snapshot_entry(&document, &want))
                    }
                    None => Ok(None),
                }
            }
            .await;
            (Some(stamp), value)
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.clear();
        r.restart();
    });
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Document guest account entry", &holding_slug)}
            section { class: "pms-card", aria_label: "Document guest account entry record",
                match view(stamped(&stamp_now, (*got).as_ref())) {
                    View::Wait => rsx! { p { class: "pms-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(entry)) => rsx! {
                        {entry_detail(entry)}
                        dl { class: "pms-fields",
                            div { class: "pms-field",
                                dt { "Document" }
                                dd { "{document_id}" }
                            }
                        }
                    },
                    View::Ready(None) => not_found("Entry not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn SnapshotEntryRecordSection(
    port: Arc<dyn PmsPort>,
    holding_slug: String,
    id: String,
    document_id: String,
    section: String,
) -> Element {
    if document_record_section_ok(&section) {
        rsx! {
            { SnapshotEntryRecord(port, holding_slug, id, document_id) }
        }
    } else {
        rsx! {
            div { class: "pms-root",
                style { "{CSS}" }
                {head("Document guest account entry", &holding_slug)}
                section { class: "pms-card", aria_label: "Document guest account entry record",
                    {not_found("Entry not found")}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn Documents(port: Arc<dyn PmsPort>, holding_slug: String) -> Element {
    let scope = night_scope_key(&holding_slug, &port);
    rsx! {
        DocumentsBodyView { key: "{scope}", port: Port(port), holding_slug: holding_slug }
    }
}

#[component]
fn DocumentsBodyView(port: Port, holding_slug: String) -> Element {
    DocumentsBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn DocumentsBody(port: Arc<dyn PmsPort>, holding_slug: String) -> Element {
    let mut picked = use_signal(|| None::<String>);
    let stamp_now = night_scope_key(&holding_slug, &port);
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let mut live_pick = use_signal(|| stamp_now.clone());
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let value = async {
                let page = p.get_settings(None).await?;
                let documents = match &page.property {
                    Some(property) => p.list_documents(&property.id).await?,
                    None => Vec::new(),
                };
                Ok((page, documents))
            }
            .await;
            (Some(stamp), value)
        }
    });
    let stamp_rec_now = format!(
        "{}\u{1f}{}",
        stamp_now,
        picked.read().clone().unwrap_or_default()
    );
    if *live_pick.read() != stamp_rec_now {
        live_pick.set(stamp_rec_now.clone());
    }
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let stamp = live_pick.read().clone();
            match picked.read().clone() {
                Some(id) => {
                    let value = match p.get_document(&id).await {
                        Ok(Some(document)) => match pinned_document(&id, document) {
                            Ok(document) => match p
                                .list_document_postings(&document.property_id, &document.id)
                                .await
                            {
                                Ok(postings) => Ok(Some((document, postings))),
                                Err(error) => Err(error),
                            },
                            Err(error) => Err(error),
                        },
                        Ok(None) => Ok(None),
                        Err(error) => Err(error),
                    };
                    (Some(stamp), value)
                }
                None => (None, Ok(None)),
            }
        }
    });
    let got = list.read();
    let fresh_list = stamped(&stamp_now, (*got).as_ref());
    let (page_data, docs_data, list_error): (
        Option<SettingsPage>,
        Option<Vec<DocumentSummary>>,
        Option<PmsError>,
    ) = match view(fresh_list) {
        View::Ready(pair) => (Some(pair.0.clone()), Some(pair.1.clone()), None),
        View::Fail(error) => (None, None, Some(error.clone())),
        View::Wait => (None, None, None),
    };
    let waiting = fresh_list.is_none();
    let want = picked.read().clone();
    let got_record = record.read();
    let fetched_id = match (want.as_deref(), (*got_record).as_ref()) {
        (Some(want_id), Some((stamp, _)))
            if stamp.as_deref() == Some(stamp_rec_now.as_str()) =>
        {
            Some(want_id)
        }
        _ => None,
    };
    let fresh = want
        .as_deref()
        .is_some_and(|want_id| record_fresh(want_id, fetched_id));
    let fresh_doc: Option<(Document, Option<Vec<String>>)> =
        match (want.as_deref(), (*got_record).as_ref()) {
            (Some(_), Some((stamp, Ok(Some(pair)))))
                if stamp.as_deref() == Some(stamp_rec_now.as_str()) =>
            {
                Some(pair.clone())
            }
            _ => None,
        };
    let fresh_error: Option<PmsError> = match (fresh, (*got_record).as_ref()) {
        (true, Some((_, Err(error)))) => Some(error.clone()),
        _ => None,
    };
    let fresh_none = fresh && matches!((*got_record).as_ref(), Some((_, Ok(None))));
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let documents_now: Vec<DocumentSummary> = docs_data.clone().unwrap_or_default();
    let summary_now: Option<DocumentSummary> = want
        .as_deref()
        .and_then(|id| picked_document_summary(id, &documents_now).cloned());
    let stale = want.is_some() && docs_data.is_some() && summary_now.is_none();
    let in_scope = match (&summary_now, &fresh_doc) {
        (Some(summary), Some((document, _))) => document_in_scope(summary, document),
        _ => false,
    };
    let detail_kind: u8 = match (
        stale,
        &fresh_doc,
        summary_now.is_some(),
        &fresh_error,
        fresh_none,
    ) {
        (true, _, _, _, _) => 0,
        (_, Some(_), true, _, _) if in_scope => 1,
        (_, Some(_), true, _, _) => 2,
        (_, Some(_), false, _, _) => 3,
        (_, None, _, Some(_), _) => 4,
        (_, None, _, _, true) => 5,
        _ => 3,
    };
    let rows: Vec<Row> = docs_data
        .as_ref()
        .map(|documents| document_rows(documents))
        .unwrap_or_default();
    let property_name = page_data
        .as_ref()
        .and_then(|page| page.property.as_ref())
        .map(|property| property.name.clone())
        .unwrap_or_default();
    let has_property = page_data
        .as_ref()
        .and_then(|page| page.property.as_ref())
        .is_some();
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Documents", &holding_slug)}
            if waiting {
                p { class: "pms-muted", "Loading…" }
            }
            if let Some(error) = &list_error {
                {fail_block(error, retry_list)}
            }
            if let Some(documents) = &docs_data {
                section { class: "pms-card", aria_label: "Issued documents",
                    h2 { class: "pms-h2",
                        if property_name.is_empty() {
                            "Documents"
                        } else {
                            "Documents · {property_name}"
                        }
                    }
                    if !has_property {
                        div { class: "pms-empty",
                            p { class: "pms-empty-title", "No hotel is selected" }
                            p { class: "pms-muted", "Create or select a hotel in Settings before viewing its documents." }
                        }
                    } else if documents.is_empty() {
                        div { class: "pms-empty",
                            p { class: "pms-empty-title", "No documents yet" }
                            p { class: "pms-muted", "Issued invoices, receipts and other documents for this hotel will appear here." }
                        }
                    }
                    div { class: "pms-rows",
                        for row in rows.clone() {
                            button {
                                key: "{row.id}",
                                class: if want.as_ref() == Some(&row.id) { "pms-row pms-row-active" } else { "pms-row" },
                                aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                                onclick: move |_| picked.set(Some(row.id.clone())),
                                span {
                                    span { class: "pms-row-title", "{row.title}" }
                                    span { class: "pms-row-sub", "{row.sub}" }
                                }
                                span { class: "pms-row-amount", "{row.amount}" }
                            }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "pms-card", aria_label: "Document record",
                    h2 { class: "pms-h2", "Document {id}" }
                    if detail_kind == 0 {
                        p { class: "pms-muted", "That document is no longer in this hotel's list. It may belong to another hotel, or the list has changed since you selected it." }
                        div { class: "pms-form-actions",
                            button {
                                class: "pms-btn pms-btn-ghost",
                                onclick: move |_| picked.set(None),
                                "Back to documents"
                            }
                        }
                    } else if detail_kind == 1 {
                        if let Some((document, postings)) = &fresh_doc {
                            {document_detail(document)}
                            section { class: "pms-card", aria_label: "Related postings",
                                h2 { class: "pms-h2", "Related postings" }
                                match postings {
                                    None => rsx! { p { class: "pms-muted", "Related postings are unavailable in the current scope." } },
                                    Some(ids) if ids.is_empty() => rsx! { p { class: "pms-muted", "No journal postings are linked to this document." } },
                                    Some(ids) => rsx! {
                                        for journal_id in ids.clone() {
                                            div { key: "{journal_id}", class: "pms-field",
                                                dt { "Journal" }
                                                dd { "{journal_id}" }
                                            }
                                        }
                                    },
                                }
                            }
                        }
                    } else if detail_kind == 2 {
                        p { class: "pms-error", role: "alert", "That document does not belong to this hotel's list." }
                        div { class: "pms-form-actions",
                            button {
                                class: "pms-btn pms-btn-ghost",
                                onclick: move |_| picked.set(None),
                                "Back to documents"
                            }
                        }
                    } else if detail_kind == 4 {
                        if let Some(error) = &fresh_error {
                            {fail_block(error, retry_record)}
                        }
                        div { class: "pms-form-actions",
                            button {
                                class: "pms-btn pms-btn-ghost",
                                onclick: move |_| picked.set(None),
                                "Back to documents"
                            }
                        }
                    } else if detail_kind == 5 {
                        {not_found("Document not found")}
                        div { class: "pms-form-actions",
                            button {
                                class: "pms-btn pms-btn-ghost",
                                onclick: move |_| picked.set(None),
                                "Back to documents"
                            }
                        }
                    } else {
                        p { class: "pms-muted", "Loading…" }
                        div { class: "pms-form-actions",
                            button {
                                class: "pms-btn pms-btn-ghost",
                                onclick: move |_| picked.set(None),
                                "Back to documents"
                            }
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
struct ImportSubmit {
    intent: Signal<Option<ImportIntent>>,
    validation: Signal<Option<String>>,
    submit: Resource<Result<Option<serde_json::Value>, PmsError>>,
    queue: Callback<ImportAction>,
    retry: Callback<()>,
}

fn use_import_submit(port: Arc<dyn PmsPort>) -> ImportSubmit {
    let mut intent = use_signal(|| None::<ImportIntent>);
    let mut validation = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        async move {
            match intent.read().clone() {
                Some(want) => p.import_action(&want).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let queue = Callback::new(move |action: ImportAction| {
        let prev = intent.read().clone();
        let got_now = submit.read();
        if submit_in_flight(prev.is_some(), (*got_now).as_ref()) {
            let same = prev.as_ref().is_some_and(|item| item.action == action);
            if !same {
                let held_text = prev
                    .as_ref()
                    .map(|item| held_import_line(&item.action))
                    .unwrap_or_default();
                validation.set(Some(format!(
                    "Those changes were not sent. The earlier result is still unknown, so retry can only resend {held_text}. Reload the batches to check whether it landed before changing them."
                )));
            }
            return;
        }
        let uncertain_now = prev.is_some()
            && matches!((*got_now).as_ref(), Some(Err(PmsError::Unavailable(_))));
        if import_terms_changed(prev.as_ref(), &action, uncertain_now) {
            let held_text = prev
                .as_ref()
                .map(|item| held_import_line(&item.action))
                .unwrap_or_default();
            validation.set(Some(format!(
                "Those changes were not sent. The earlier result is still unknown, so retry can only resend {held_text}. Reload the batches to check whether it landed before changing them."
            )));
            return;
        }
        match next_import_intent(prev, action, uncertain_now) {
            Some(want) => {
                validation.set(None);
                intent.set(Some(want));
                let mut s = submit;
                s.clear();
                s.restart();
            }
            None => validation.set(Some(
                "This action could not start safely on this device. Reload the page, then try again."
                    .to_owned(),
            )),
        }
    });
    let retry = Callback::new(move |_: ()| {
        if submit_in_flight(intent.read().is_some(), (*submit.read()).as_ref()) {
            return;
        }
        let mut s = submit;
        s.clear();
        s.restart();
    });
    ImportSubmit {
        intent,
        validation,
        submit,
        queue,
        retry,
    }
}

struct ImportSubmitState {
    held: Option<ImportIntent>,
    done_ok: bool,
    submit_error: Option<PmsError>,
    submitting: bool,
    uncertain: bool,
    locked: bool,
}

fn import_submit_state(sub: &ImportSubmit) -> ImportSubmitState {
    let held = sub.intent.read().clone();
    let got = sub.submit.read();
    let (done_ok, submit_error) = match ((*got).as_ref(), &held) {
        (Some(Ok(Some(_))), Some(_)) => (true, None),
        (Some(Err(error)), Some(_)) => (false, Some(error.clone())),
        _ => (false, None),
    };
    let submitting = submit_in_flight(held.is_some(), (*got).as_ref());
    let uncertain = matches!(&submit_error, Some(PmsError::Unavailable(_)));
    ImportSubmitState {
        locked: submitting || uncertain,
        held,
        done_ok,
        submit_error,
        submitting,
        uncertain,
    }
}

fn import_submit_feedback(sub: &ImportSubmit, state: &ImportSubmitState) -> Element {
    let validation_now = sub.validation.read().clone();
    let uncertain_line = if state.uncertain {
        state.held.as_ref().map(|want| {
            format!(
                "Result unknown: retry resends only {} under the same key, so the server will not apply it twice. Terms are locked until this resolves — reload the batches to check whether it landed before changing them.",
                held_import_line(&want.action)
            )
        })
    } else {
        None
    };
    rsx! {
        if let Some(message) = &validation_now {
            p { class: "pms-error", role: "alert", "{message}" }
        }
        if let Some(error) = &state.submit_error {
            {fail_block(error, sub.retry)}
        }
        if let Some(line) = &uncertain_line {
            p { class: "pms-error", role: "alert", "{line}" }
        }
        if state.uncertain && uncertain_line.is_none() {
            p { class: "pms-muted", "The connection broke before an answer arrived. Try again sends this same request once — it will not apply twice." }
        }
        if state.submitting {
            p { class: "pms-muted", "Working…" }
        }
        if state.done_ok {
            p { class: "pms-ok", "Done — the batch list has been refreshed." }
        }
    }
}

fn use_import_refresh(sub: ImportSubmit, done: Callback<()>) {
    let mut refreshed = use_signal(|| None::<String>);
    use_effect(move || {
        let got = sub.submit.read();
        let key = match ((*got).as_ref(), sub.intent.read().clone()) {
            (Some(Ok(Some(_))), Some(want)) => Some(want.key),
            _ => None,
        };
        if let Some(key) = key {
            if refreshed.read().as_deref() != Some(key.as_str()) {
                refreshed.set(Some(key));
                done.call(());
            }
        }
    });
}

#[allow(non_snake_case)]
pub fn Import(port: Arc<dyn PmsPort>, holding_slug: String) -> Element {
    let scope = night_scope_key(&holding_slug, &port);
    rsx! {
        ImportBodyView { key: "{scope}", port: Port(port), holding_slug: holding_slug }
    }
}

#[component]
fn ImportBodyView(port: Port, holding_slug: String) -> Element {
    ImportBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn ImportBody(port: Arc<dyn PmsPort>, holding_slug: String) -> Element {
    let stamp_now = night_scope_key(&holding_slug, &port);
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let first = port.clone();
    let data = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let value = async {
                let page = p.get_settings(None).await?;
                let batches = match &page.property {
                    Some(property) => p.list_import_batches(&property.id).await?,
                    None => Vec::new(),
                };
                Ok((page, batches))
            }
            .await;
            (Some(stamp), value)
        }
    });
    let got = data.read();
    let fresh = stamped(&stamp_now, (*got).as_ref());
    let retry = Callback::new(move |_: ()| {
        let mut r = data;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = data;
        r.restart();
    });
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Cutover import", &holding_slug)}
            match view(fresh) {
                View::Wait => rsx! {
                    section { class: "pms-card", aria_label: "Cutover import",
                        p { class: "pms-muted", "Loading…" }
                    }
                },
                View::Fail(error) => rsx! {
                    section { class: "pms-card", aria_label: "Cutover import",
                        {fail_block(error, retry)}
                    }
                },
                View::Ready(page) => rsx! {
                    {import_body(port.clone(), page.0.clone(), page.1.clone(), refresh)}
                },
            }
        }
    }
}

fn import_body(
    port: Arc<dyn PmsPort>,
    page: SettingsPage,
    batches: Vec<ImportBatch>,
    done: Callback<()>,
) -> Element {
    let mut d_body = use_signal(String::new);
    let mut d_journal = use_signal(String::new);
    let mut sub = use_import_submit(port);
    use_import_refresh(sub, done);
    let state = import_submit_state(&sub);
    let permissions = page.permissions.clone();
    let user_id = page.user_id.clone();
    let can_prepare = can_import_prepare(&permissions);
    let can_approve = can_import_approve(&permissions);
    let body_now = d_body.read().clone();
    let journal_now = d_journal.read().clone();
    let property = page.property.clone();
    let has_property = property.is_some();
    let property_id = property
        .as_ref()
        .map(|item| item.id.clone())
        .unwrap_or_default();
    let property_version = property.as_ref().map_or(0, |item| item.version);
    let business_date = property
        .as_ref()
        .map(|item| item.business_date.clone())
        .unwrap_or_default();
    rsx! {
        if has_property {
            section { class: "pms-card", aria_label: "Import preview",
                h2 { class: "pms-h2", "Hotel cutover import" }
                p { class: "pms-muted",
                    "Preview rooms, rates, guests and open stays before saving. Amounts are THB satang. Cutover must match the hotel's business date: "
                    strong { "{business_date}" }
                    ". Finance reviews the guest opening totals against an independently posted opening journal. Applying the approved batch commits all records together; an interrupted attempt can be retried with the same key."
                }
                if can_prepare {
                    div { class: "pms-form-actions",
                        button {
                            class: "pms-btn pms-btn-ghost",
                            disabled: state.locked,
                            onclick: {
                                let template_id = property_id.clone();
                                let template_version = property_version;
                                let template_date = business_date.clone();
                                move |_| {
                                    d_body.set(import_template(&template_id, template_version, &template_date));
                                }
                            },
                            "Start with this hotel's template"
                        }
                    }
                    label { class: "pms-form-field", for: "pms-import-json",
                        "Import JSON"
                        textarea {
                            id: "pms-import-json",
                            class: "pms-input",
                            rows: 12,
                            value: "{body_now}",
                            disabled: state.locked,
                            oninput: move |event| d_body.set(event.value()),
                        }
                    }
                    div { class: "pms-form-actions",
                        button {
                            class: "pms-btn",
                            disabled: state.locked || body_now.trim().is_empty(),
                            onclick: move |_| {
                                let text = d_body.read().clone();
                                match serde_json::from_str::<serde_json::Value>(&text) {
                                    Ok(definition) => {
                                        match validate_import_definition(&definition) {
                                            Ok(definition) => {
                                                sub.queue.call(ImportAction::Preview { definition });
                                            }
                                            Err(error) => {
                                                sub.validation.set(Some(error_line(&error)));
                                            }
                                        }
                                    }
                                    Err(_) => {
                                        sub.validation.set(Some("Enter valid JSON.".to_owned()));
                                    }
                                }
                            },
                            if state.submitting { "Working…" } else { "Preview only" }
                        }
                    }
                } else {
                    p { class: "pms-muted", "Previewing a cutover import needs the configure and reservations permissions in this workspace." }
                }
                if can_approve {
                    label { class: "pms-form-field", for: "pms-import-journal",
                        "Posted opening journal ID"
                        input {
                            id: "pms-import-journal",
                            class: "pms-input",
                            r#type: "text",
                            placeholder: "Leave empty only for a batch with zero opening balances",
                            value: "{journal_now}",
                            disabled: state.locked,
                            oninput: move |event| d_journal.set(event.value()),
                        }
                    }
                } else {
                    p { class: "pms-muted", "Approving a preview needs the accounting approve and finance read permissions, by someone other than the preparer." }
                }
                {import_submit_feedback(&sub, &state)}
            }
            if batches.is_empty() {
                section { class: "pms-card", aria_label: "Import batches",
                    p { class: "pms-muted", "No import batches for this hotel yet." }
                }
            }
            for batch in batches.clone() {
                section { class: "pms-card", aria_label: "Import batch {batch.id}", key: "{batch.id}",
                    h3 { class: "pms-h3", "{batch_row(&batch).title}" }
                    p { class: "pms-muted", "Version {batch.version}" }
                    p { "{import_counts_line(&batch.report)}" }
                    p { "{import_totals_line(&batch.report)}" }
                    if !batch.report.errors.is_empty() {
                        ul {
                            for error in batch.report.errors.clone() {
                                li { key: "{error.row}", strong { "{error.row}" } " · {error.message} ({error.code})" }
                            }
                        }
                    }
                    if let Some(journal_id) = &batch.opening_journal_id {
                        p { class: "pms-muted", "Approved opening journal: {journal_id}" }
                    }
                    if can_approve_batch(&batch, &permissions, &user_id) {
                        div { class: "pms-form-actions",
                            button {
                                class: "pms-btn",
                                disabled: state.locked || !batch.report.can_approve,
                                onclick: {
                                    let batch_id = batch.id.clone();
                                    let expected = batch.version;
                                    move |_| {
                                        let journal = opt_text(&d_journal.read().clone());
                                        sub.queue.call(ImportAction::Approve {
                                            id: batch_id.clone(),
                                            expected_version: expected,
                                            opening_journal_id: journal,
                                        });
                                    }
                                },
                                "Finance: approve this preview"
                            }
                        }
                    }
                    if batch.state == "preview" && can_approve && batch.created_by == user_id {
                        p { class: "pms-muted", "The preparer cannot approve this batch. Another finance approver must review it." }
                    }
                    if can_apply_batch(&batch, &permissions) {
                        div { class: "pms-form-actions",
                            button {
                                class: "pms-btn",
                                disabled: state.locked,
                                onclick: {
                                    let batch_id = batch.id.clone();
                                    let expected = batch.version;
                                    let apply_property_id = property_id.clone();
                                    let apply_property_version = property_version;
                                    move |_| {
                                        sub.queue.call(ImportAction::Apply {
                                            id: batch_id.clone(),
                                            expected_version: expected,
                                            property_id: apply_property_id.clone(),
                                            property_version: apply_property_version,
                                        });
                                    }
                                },
                                "Apply approved batch"
                            }
                        }
                    }
                    if batch.state == "applied" {
                        p { class: "pms-ok", "Applied successfully. Original keys and the approved opening ledger remain linked." }
                    }
                }
            }
        } else {
            section { class: "pms-card", aria_label: "Cutover import",
                p { class: "pms-muted", "No hotel is selected. Create or select a hotel in Settings before importing cutover data." }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn Reports(port: Arc<dyn PmsPort>, holding_slug: String) -> Element {
    let scope = night_scope_key(&holding_slug, &port);
    rsx! {
        ReportsBodyView { key: "{scope}", port: Port(port), holding_slug: holding_slug }
    }
}

#[component]
fn ReportsBodyView(port: Port, holding_slug: String) -> Element {
    ReportsBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn ReportsBody(port: Arc<dyn PmsPort>, holding_slug: String) -> Element {
    let mut d_property = use_signal(String::new);
    let mut d_from = use_signal(String::new);
    let mut d_to = use_signal(String::new);
    let mut d_entry_date = use_signal(String::new);
    let mut applied = use_signal(|| None::<ReportFilter>);
    let mut entry_applied = use_signal(|| None::<ReportEntriesFilter>);
    let mut selected_entry = use_signal(|| None::<String>);
    let mut form_error = use_signal(|| None::<String>);
    let stamp_now = night_scope_key(&holding_slug, &port);
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let first = port.clone();
    let range = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let filter_now = applied.read().clone();
            let value = match filter_now {
                Some(filter) => p.report_range_in(&filter).await.map(Some),
                None => Ok(None),
            };
            (Some(stamp), value)
        }
    });
    let second = port.clone();
    let entries = use_resource(move || {
        let p = second.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let filter_now = entry_applied.read().clone();
            let value = match filter_now {
                Some(filter) => p.report_entries_in(&filter).await.map(Some),
                None => Ok(None),
            };
            (Some(stamp), value)
        }
    });
    let got = range.read();
    let (report_data, range_error): (Option<RangeReport>, Option<PmsError>) =
        match view(stamped(&stamp_now, (*got).as_ref())) {
            View::Ready(Some(report)) => (Some((*report).clone()), None),
            View::Ready(None) => (None, None),
            View::Fail(error) => (None, Some(error.clone())),
            View::Wait => (None, None),
        };
    let got_entries = entries.read();
    let (entry_data, entry_error): (Option<crate::port::ReportEntries>, Option<PmsError>) =
        match view(stamped(&stamp_now, (*got_entries).as_ref())) {
            View::Ready(Some(page)) => (Some((*page).clone()), None),
            View::Ready(None) => (None, None),
            View::Fail(error) => (None, Some(error.clone())),
            View::Wait => (None, None),
        };
    let form_message = form_error.read().clone();
    let property_now = d_property.read().clone();
    let from_now = d_from.read().clone();
    let to_now = d_to.read().clone();
    let entry_date_now = d_entry_date.read().clone();
    let entry_now = entry_applied.read().clone();
    let selected_entry_now = selected_entry.read().clone();
    let drill_property: String = report_data
        .as_ref()
        .map(|report| report.property_id.clone())
        .unwrap_or_default();
    let drill_to: String = report_data
        .as_ref()
        .map(|report| report.to.clone())
        .unwrap_or_default();
    let entry_page = entry_now.as_ref().map_or(1, |filter| filter.page);
    let entry_has_next = entry_data.as_ref().is_some_and(|page| page.has_next);
    let night_line: String = report_data
        .as_ref()
        .map(|report| {
            if report.night_audit.blockers.is_empty() {
                "Ready".to_owned()
            } else {
                report.night_audit.blockers.join(" · ")
            }
        })
        .unwrap_or_default();
    let pace_line_text: String = report_data
        .as_ref()
        .map(|report| {
            match (
                &report.pace.current,
                &report.pace.previous,
                &report.pace.net_pickup,
            ) {
                (Some(current), Some(previous), Some(pickup))
                    if current.covered && previous.covered =>
                {
                    format!(
                        "Now {0} · before {1} · pickup {2} reservations · {3} room nights · {4}",
                        pace_line(current),
                        pace_line(previous),
                        pickup.reservations,
                        pickup.room_nights,
                        money(pickup.quoted_total, "")
                    )
                }
                (Some(current), Some(previous), _) if current.covered && previous.covered => {
                    format!(
                        "Now {0} · before {1}",
                        pace_line(current),
                        pace_line(previous)
                    )
                }
                (Some(current), _, _) if current.covered => {
                    format!("Now {0}", pace_line(current))
                }
                (Some(current), _, _) => pace_line(current),
                _ => "No booking observation window is available.".to_owned(),
            }
        })
        .unwrap_or_default();
    let retry_range = Callback::new(move |_: ()| {
        let mut r = range;
        r.restart();
    });
    let retry_entries = Callback::new(move |_: ()| {
        let mut r = entries;
        r.restart();
    });
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Reports", &holding_slug)}
            section { class: "pms-card", aria_label: "Hotel report",
                h2 { class: "pms-h2", "Hotel report" }
                p { class: "pms-muted", "Occupancy, revenue and balances for one hotel over at most 93 days. Report access is checked for your role by the server." }
                div { class: "pms-form",
                    label { class: "pms-form-field", for: "pms-rpt-property",
                        "Hotel"
                        input { id: "pms-rpt-property", class: "pms-input", r#type: "text", placeholder: "Hotel id", value: "{property_now}", oninput: move |event| d_property.set(event.value()) }
                    }
                    label { class: "pms-form-field", for: "pms-rpt-from",
                        "From"
                        input { id: "pms-rpt-from", class: "pms-input", r#type: "date", value: "{from_now}", oninput: move |event| d_from.set(event.value()) }
                    }
                    label { class: "pms-form-field", for: "pms-rpt-to",
                        "To"
                        input { id: "pms-rpt-to", class: "pms-input", r#type: "date", value: "{to_now}", oninput: move |event| d_to.set(event.value()) }
                    }
                }
                if let Some(message) = &form_message {
                    p { class: "pms-error", role: "alert", "{message}" }
                }
                div { class: "pms-form-actions",
                    button {
                        class: "pms-btn",
                        onclick: move |_| {
                            match ReportFilter::new(
                                d_property.read().clone(),
                                d_from.read().clone(),
                                d_to.read().clone(),
                            ) {
                                Ok(filter) => {
                                    form_error.set(None);
                                    selected_entry.set(None);
                                    entry_applied.set(None);
                                    applied.set(Some(filter));
                                }
                                Err(error) => form_error.set(Some(error_line(&error))),
                            }
                        },
                        "Load report"
                    }
                }
            }
            if let Some(error) = &range_error {
                section { class: "pms-card", aria_label: "Report unavailable",
                    {fail_block(error, retry_range)}
                }
            }
            if let Some(report) = &report_data {
                section { class: "pms-card", aria_label: "Report summary",
                    h2 { class: "pms-h2", "{report.property_name} · {report.from} to {report.to}" }
                    p { class: "pms-muted", "Business date {report.business_date} · hotel is {report.property_state} · as of {report.as_of}" }
                    section { class: "pms-tiles", aria_label: "Report totals",
                        div { class: "pms-tile",
                            span { class: "pms-tile-label", "Occupancy" }
                            span { class: "pms-tile-value", "{occupancy_line(report.totals.occupancy)}" }
                            span { class: "pms-tile-caption", "{report.totals.sold} of {report.totals.capacity} room nights" }
                        }
                        div { class: "pms-tile",
                            span { class: "pms-tile-label", "ADR" }
                            span { class: "pms-tile-value", "{money(report.totals.adr, &report.currency)}" }
                            span { class: "pms-tile-caption", "Average daily rate" }
                        }
                        div { class: "pms-tile",
                            span { class: "pms-tile-label", "RevPAR" }
                            span { class: "pms-tile-value", "{money(report.totals.revpar, &report.currency)}" }
                            span { class: "pms-tile-caption", "Revenue per available room" }
                        }
                        div { class: "pms-tile",
                            span { class: "pms-tile-label", "Room revenue" }
                            span { class: "pms-tile-value", "{money(report.totals.room_revenue, &report.currency)}" }
                            span { class: "pms-tile-caption", "Net revenue {money(report.totals.net_revenue, &report.currency)}" }
                        }
                        div { class: "pms-tile",
                            span { class: "pms-tile-label", "Arrivals" }
                            span { class: "pms-tile-value", "{report.flow.arrivals}" }
                            span { class: "pms-tile-caption", "{report.flow.departures} departures · {report.flow.in_house} in house" }
                        }
                    }
                    dl { class: "pms-fields",
                        div { class: "pms-field",
                            dt { "Guest balances due" }
                            dd { "{money(report.balances.due, &report.currency)} on {report.balances.accounts_with_due} accounts" }
                        }
                        div { class: "pms-field",
                            dt { "Advances and deposits" }
                            dd { "{money(report.balances.advance, &report.currency)} advance · {money(report.balances.deposit, &report.currency)} deposit · {report.balances.open_accounts} open of {report.balances.total_accounts} accounts · {report.balances.credit_accounts} in credit" }
                        }
                        div { class: "pms-field",
                            dt { "Finance balances" }
                            dd { "Receivable {money(report.finance_balances.receivable, &report.currency)} · advance {money(report.finance_balances.advance, &report.currency)} · deposit {money(report.finance_balances.deposit, &report.currency)} · refund payable {money(report.finance_balances.refund_payable, &report.currency)} · unallocated {money(report.finance_balances.unallocated, &report.currency)}" }
                        }
                        div { class: "pms-field",
                            dt { "Night audit" }
                            dd { "{night_line}" }
                        }
                        div { class: "pms-field",
                            dt { "Booking pace" }
                            dd { "{pace_line_text}" }
                        }
                        div { class: "pms-field",
                            dt { "Tax, refunds, cancellations" }
                            dd { "{money(report.totals.tax, &report.currency)} tax · {money(report.totals.refunds, &report.currency)} refunds · {report.totals.cancellations} cancelled · {report.totals.no_shows} no-shows" }
                        }
                    }
                    div { class: "pms-form-actions",
                        a { class: "pms-btn", href: "{report_csv_href(report)}", download: "{report_csv_filename(report)}", "Export CSV" }
                        a { class: "pms-btn", href: "{pace_csv_href(report)}", download: "{pace_csv_filename(report)}", "Export pace CSV" }
                    }
                }
                section { class: "pms-card", aria_label: "Channels",
                    h2 { class: "pms-h2", "Channels" }
                    if report.channels.is_empty() {
                        p { class: "pms-muted", "No channel bookings are visible in this range." }
                    }
                    for channel in report.channels.clone() {
                        div { key: "{channel.source}", class: "pms-row",
                            span {
                                span { class: "pms-row-title", "{channel_row(&channel, &report.currency).title}" }
                                span { class: "pms-row-sub", "{channel_row(&channel, &report.currency).sub}" }
                                span { class: "pms-row-sub", "{channel.cancelled} cancelled · {channel.no_shows} no-shows · {channel.recent_pickup} new in 7 days · {channel.unknown_creation} unknown creation" }
                            }
                            span { class: "pms-row-amount", "{channel_row(&channel, &report.currency).amount}" }
                        }
                    }
                }
                section { class: "pms-card", aria_label: "Daily report",
                    h2 { class: "pms-h2", "Daily report" }
                    p { class: "pms-muted", "Select a date to drill into its entries." }
                    div { class: "pms-rows",
                        for day in report.days.clone() {
                            button {
                                key: "{day.date}",
                                class: "pms-row",
                                onclick: {
                                    let date = day.date.clone();
                                    let property = drill_property.clone();
                                    move |_| {
                                        d_entry_date.set(date.clone());
                                        match ReportEntriesFilter::new(property.clone(), date.clone(), 1) {
                                            Ok(filter) => {
                                                form_error.set(None);
                                                selected_entry.set(None);
                                                entry_applied.set(Some(filter));
                                            }
                                            Err(error) => form_error.set(Some(error_line(&error))),
                                        }
                                    }
                                },
                                span {
                                    span { class: "pms-row-title", "{report_day_row(&day, &report.currency).title}" }
                                    span { class: "pms-row-sub", "{report_day_row(&day, &report.currency).sub}" }
                                    span { class: "pms-row-sub", "Net {money(day.net_revenue, &report.currency)} · tax {money(day.tax, &report.currency)} · refunds {money(day.refunds, &report.currency)} · {day.cancellations} cancelled · {day.no_shows} no-shows" }
                                }
                                span { class: "pms-row-amount", "{report_day_row(&day, &report.currency).amount}" }
                            }
                        }
                    }
                }
                section { class: "pms-card", aria_label: "Entry ledger",
                    h2 { class: "pms-h2", "Entry ledger" }
                    p { class: "pms-muted", "Drill into one business date. Blank uses the report closing date." }
                    div { class: "pms-form",
                        label { class: "pms-form-field", for: "pms-rpt-entry-date",
                            "Date"
                            input { id: "pms-rpt-entry-date", class: "pms-input", r#type: "date", value: "{entry_date_now}", oninput: move |event| d_entry_date.set(event.value()) }
                        }
                    }
                    div { class: "pms-form-actions",
                        button {
                            class: "pms-btn",
                            onclick: move |_| {
                                let date = {
                                    let picked = d_entry_date.read().clone();
                                    if picked.trim().is_empty() {
                                        drill_to.clone()
                                    } else {
                                        picked
                                    }
                                };
                                match ReportEntriesFilter::new(drill_property.clone(), date, 1) {
                                    Ok(filter) => {
                                        form_error.set(None);
                                        selected_entry.set(None);
                                        entry_applied.set(Some(filter));
                                    }
                                    Err(error) => form_error.set(Some(error_line(&error))),
                                }
                            },
                            "Show entries"
                        }
                    }
                    if let Some(error) = &entry_error {
                        {fail_block(error, retry_entries)}
                    }
                    if let Some(page) = &entry_data {
                        if page.rows.is_empty() {
                            p { class: "pms-muted", "No entries are recorded on this date." }
                        }
                        div { class: "pms-rows",
                            for entry in page.rows.clone() {
                                button {
                                    key: "{entry.id}",
                                    class: if selected_entry_now.as_ref() == Some(&entry.id) { "pms-row pms-row-active" } else { "pms-row" },
                                    aria_pressed: if selected_entry_now.as_ref() == Some(&entry.id) { "true" } else { "false" },
                                    onclick: move |_| selected_entry.set(Some(entry.id.clone())),
                                    span {
                                        span { class: "pms-row-title", "{report_entry_row(&entry).title}" }
                                        span { class: "pms-row-sub", "{report_entry_row(&entry).sub}" }
                                    }
                                    span { class: "pms-row-amount", "{report_entry_row(&entry).amount}" }
                                }
                            }
                        }
                        nav { class: "pms-pager", aria_label: "Entry pages",
                            button {
                                class: "pms-btn pms-btn-ghost",
                                disabled: entry_page <= 1,
                                onclick: move |_| {
                                    selected_entry.set(None);
                                    let cur = entry_applied.read().clone();
                                    if let Some(filter) = cur {
                                        entry_applied.set(Some(ReportEntriesFilter {
                                            page: filter.page.saturating_sub(1).max(1),
                                            ..filter
                                        }));
                                    }
                                },
                                "Previous"
                            }
                            span { class: "pms-muted", "Page {entry_page}" }
                            button {
                                class: "pms-btn pms-btn-ghost",
                                disabled: !entry_has_next,
                                onclick: move |_| {
                                    selected_entry.set(None);
                                    let cur = entry_applied.read().clone();
                                    if let Some(filter) = cur {
                                        entry_applied.set(Some(ReportEntriesFilter {
                                            page: filter.page.saturating_add(1),
                                            ..filter
                                        }));
                                    }
                                },
                                "Next"
                            }
                        }
                    }
                    if let Some(entry_id) = &selected_entry_now {
                        { EntryRecord(port.clone(), holding_slug.clone(), entry_id.clone()) }
                    }
                }
            }
        }
    }
}

pub fn property_rows(page: &SettingsPage) -> Vec<Row> {
    page.properties
        .iter()
        .map(|property| Row {
            id: property.id.clone(),
            title: if property.name.trim().is_empty() {
                property.id.clone()
            } else {
                property.name.clone()
            },
            sub: join_bits(&[
                &property.state,
                &property.branch_id,
                &property.business_date,
            ]),
            amount: String::new(),
        })
        .collect()
}

pub fn readiness_line(page: &SettingsPage) -> String {
    match &page.property {
        None => "No hotel yet. Create the hotel to start setup.".to_owned(),
        Some(property) => {
            if page.readiness.is_empty() {
                if property.state == "open" {
                    "Hotel is open and ready.".to_owned()
                } else {
                    "Ready to open. Review the setup, then open the hotel.".to_owned()
                }
            } else {
                format!("Not ready yet: {}", page.readiness.join(" · "))
            }
        }
    }
}

pub fn setup_counts_line(page: &SettingsPage) -> String {
    format!(
        "{} room types · {} rooms · {} rates",
        page.room_types.len(),
        page.rooms.len(),
        page.rates.len()
    )
}

pub fn public_rates(rates: &[RateOption], markets: &[(String, String)]) -> Vec<RateOption> {
    rates
        .iter()
        .filter(|rate| {
            markets
                .iter()
                .any(|(id, market)| id == &rate.id && market == "public")
        })
        .cloned()
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookingRoomDraft {
    pub type_id: String,
    pub name: String,
    pub description: String,
    pub beds: String,
    pub size_text: String,
    pub amenities: String,
}

pub fn booking_room_drafts(
    booking: &BookingSettings,
    room_types: &[RoomTypeOption],
) -> Vec<BookingRoomDraft> {
    room_types
        .iter()
        .map(|room_type| {
            let stored = booking
                .room_content
                .iter()
                .find(|entry| entry.type_id == room_type.id);
            BookingRoomDraft {
                type_id: room_type.id.clone(),
                name: room_type.name.clone(),
                description: stored.map(|entry| entry.description.clone()).unwrap_or_default(),
                beds: stored
                    .and_then(|entry| entry.beds.clone())
                    .unwrap_or_default(),
                size_text: stored
                    .and_then(|entry| entry.size_sqm)
                    .map(|size| size.to_string())
                    .unwrap_or_default(),
                amenities: stored
                    .and_then(|entry| entry.amenities.clone())
                    .unwrap_or_default(),
            }
        })
        .collect()
}

pub fn booking_room_content(
    booking: &BookingSettings,
    drafts: &[BookingRoomDraft],
    rates: &[RateOption],
    rate_ids: &[String],
) -> Result<Vec<BookingRoomContent>, String> {
    let mut selected_types: Vec<String> = Vec::new();
    for rate in rates {
        if rate_ids.iter().any(|id| id == &rate.id)
            && !selected_types.iter().any(|id| id == &rate.type_id)
        {
            selected_types.push(rate.type_id.clone());
        }
    }
    let mut out = Vec::new();
    for draft in drafts {
        let stored = booking
            .room_content
            .iter()
            .find(|entry| entry.type_id == draft.type_id);
        if stored.is_none() && !selected_types.iter().any(|id| id == &draft.type_id) {
            continue;
        }
        let size_text = draft.size_text.trim();
        let size_sqm = if size_text.is_empty() {
            None
        } else {
            match size_text.parse::<f64>() {
                Ok(size) if size.is_finite() && size > 0.0 && size <= 10_000.0 => Some(size),
                _ => {
                    return Err(format!(
                        "Room size for {} must be above zero and at most 10000 square metres.",
                        draft.name
                    ))
                }
            }
        };
        out.push(BookingRoomContent {
            type_id: draft.type_id.clone(),
            description: draft.description.clone(),
            images: stored.map(|entry| entry.images.clone()).unwrap_or_default(),
            beds: Some(draft.beds.clone()),
            size_sqm,
            amenities: Some(draft.amenities.clone()),
        });
    }
    Ok(out)
}

pub fn find_property_summary<'a>(
    properties: &'a [PropertySummary],
    id: &str,
) -> Option<&'a PropertySummary> {
    properties.iter().find(|property| property.id == id)
}

pub fn picked_property_summary<'a>(
    want: &str,
    properties: &'a [PropertySummary],
) -> Option<&'a PropertySummary> {
    if want.is_empty() {
        None
    } else {
        find_property_summary(properties, want)
    }
}

pub fn picked_property<'a>(
    want: &str,
    property: Option<&'a PropertySettings>,
) -> Option<&'a PropertySettings> {
    property.filter(|property| !want.is_empty() && property.id == want)
}

pub fn property_in_scope(summary: &PropertySummary, property: &PropertySettings) -> bool {
    summary.id == property.id
}

pub fn pinned_property(
    want: &str,
    property: PropertySettings,
) -> Result<PropertySettings, PmsError> {
    if !want.is_empty() && property.id == want {
        Ok(property)
    } else {
        Err(PmsError::Unavailable(
            "mismatched hotel id in PMS response".to_owned(),
        ))
    }
}

pub fn scoped_property(
    want: &str,
    page: &SettingsPage,
) -> Result<Option<PropertySettings>, PmsError> {
    if want.is_empty() {
        return Ok(None);
    }
    let summary = picked_property_summary(want, &page.properties);
    if !page.properties.is_empty() && summary.is_none() {
        return Ok(None);
    }
    match &page.property {
        None => Ok(None),
        Some(property) => {
            let property = pinned_property(want, property.clone())?;
            if let Some(summary) = summary {
                if !property_in_scope(summary, &property) {
                    return Ok(None);
                }
            }
            Ok(Some(property))
        }
    }
}

pub fn hotel_setup_section_ok(section: &str) -> bool {
    section.is_empty() || section == "overview"
}

fn property_detail(property: &PropertySettings) -> Element {
    rsx! {
        dl { class: "pms-fields",
            div { class: "pms-field", dt { "Hotel" } dd { "{property.name}" } }
            div { class: "pms-field", dt { "Branch" } dd { "{property.branch_id}" } }
            div { class: "pms-field", dt { "State" } dd { "{property.state}" } }
            div { class: "pms-field", dt { "Business date" } dd { "{property.business_date}" } }
            div { class: "pms-field", dt { "Timezone" } dd { "{property.timezone}" } }
            div { class: "pms-field",
                dt { "Check-in / out" }
                dd { "{property.check_in} / {property.check_out}" }
            }
            div { class: "pms-field", dt { "Currency" } dd { "{property.currency}" } }
            div { class: "pms-field", dt { "Cancellation policy" } dd { "{property.cancellation_policy}" } }
        }
    }
}

#[allow(non_snake_case)]
pub fn HotelSetupRecord(
    port: Arc<dyn PmsPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let scope = format!("{}\u{1f}{id}", night_scope_key(&holding_slug, &port));
    rsx! {
        HotelSetupRecordBodyView { key: "{scope}", port: Port(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn HotelSetupRecordBodyView(port: Port, holding_slug: String, id: String) -> Element {
    HotelSetupRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn HotelSetupRecordBody(
    port: Arc<dyn PmsPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let stamp_now = format!("{}\u{1f}{id}", night_scope_key(&holding_slug, &port));
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let stamp = live_stamp.read().clone();
            if want.is_empty() {
                return (None, Ok(None));
            }
            let value = match p.get_settings(Some(&want)).await {
                Ok(page) => scoped_property(&want, &page),
                Err(error) => Err(error),
            };
            (Some(stamp), value)
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.clear();
        r.restart();
    });
    let fresh = fresh_record(Some(stamp_now.as_str()), (*got).as_ref());
    let body: Element = if id.is_empty() {
        not_found("Hotel not found")
    } else {
        match view(fresh) {
            View::Wait => rsx! { p { class: "pms-muted", "Loading…" } },
            View::Fail(error) => fail_block(error, retry),
            View::Ready(Some(property)) => property_detail(property),
            View::Ready(None) => not_found("Hotel not found"),
        }
    };
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Hotel setup", &holding_slug)}
            section { class: "pms-card", aria_label: "Hotel setup record",
                h2 { class: "pms-h2", "Hotel setup" }
                {body}
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn HotelSetupRecordSection(
    port: Arc<dyn PmsPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if hotel_setup_section_ok(&section) {
        rsx! {
            { HotelSetupRecord(port, holding_slug, id) }
        }
    } else {
        rsx! {
            div { class: "pms-root",
                style { "{CSS}" }
                {head("Hotel setup", &holding_slug)}
                section { class: "pms-card", aria_label: "Hotel setup record",
                    {not_found("Hotel not found")}
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsRecordTarget {
    Settings,
}

pub fn settings_record_target(kind: &str) -> Option<SettingsRecordTarget> {
    match kind {
        "pms_hotel_sources" => Some(SettingsRecordTarget::Settings),
        _ => None,
    }
}

pub fn settings_record_section_ok(section: &str) -> bool {
    section == "overview"
}

pub fn settings_record_labels(kind: &str) -> (&'static str, &'static str) {
    match settings_record_target(kind) {
        Some(SettingsRecordTarget::Settings) => ("Hotel sources", "Hotel sources not found"),
        _ => ("Hotel setup", "Hotel setup not found"),
    }
}

#[allow(non_snake_case)]
pub fn SettingsRecordSection(
    port: Arc<dyn PmsPort>,
    holding_slug: String,
    id: String,
    record_kind: String,
    section: String,
) -> Element {
    let target = if settings_record_section_ok(&section) {
        settings_record_target(&record_kind)
    } else {
        None
    };
    let target = match target {
        Some(SettingsRecordTarget::Settings) if id.is_empty() => None,
        other => other,
    };
    let (fallback_title, fallback_label) = settings_record_labels(&record_kind);
    let fallback_aria = format!("{fallback_title} record");
    let body = match target {
        Some(SettingsRecordTarget::Settings) => {
            rsx! { { Settings(port, holding_slug) } }
        }
        None => rsx! {
            div { class: "pms-root",
                style { "{CSS}" }
                {head(fallback_title, &holding_slug)}
                section { class: "pms-card", aria_label: "{fallback_aria}",
                    {not_found(fallback_label)}
                }
            }
        },
    };
    rsx! { {body} }
}

#[allow(non_snake_case)]
pub fn Settings(port: Arc<dyn PmsPort>, holding_slug: String) -> Element {
    let scope = night_scope_key(&holding_slug, &port);
    rsx! {
        SettingsBodyView { key: "{scope}", port: Port(port), holding_slug: holding_slug }
    }
}

#[component]
fn SettingsBodyView(port: Port, holding_slug: String) -> Element {
    SettingsBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn SettingsBody(port: Arc<dyn PmsPort>, holding_slug: String) -> Element {
    let stamp_now = night_scope_key(&holding_slug, &port);
    let mut live_stamp = use_signal(|| stamp_now.clone());
    if *live_stamp.read() != stamp_now {
        live_stamp.set(stamp_now.clone());
    }
    let first = port.clone();
    let setup = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = live_stamp.read().clone();
            let value = async {
                let page = p.get_settings(None).await?;
                let booking = match &page.property {
                    Some(property) => p.get_booking_settings(Some(&property.id)).await.ok(),
                    None => None,
                };
                let emails = match &page.property {
                    Some(property) => p.list_booking_emails(Some(&property.id)).await.ok(),
                    None => None,
                };
                Ok((page, booking, emails))
            }
            .await;
            (Some(stamp), value)
        }
    });
    let got = setup.read();
    let fresh = stamped(&stamp_now, (*got).as_ref());
    let retry = Callback::new(move |_: ()| {
        let mut r = setup;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = setup;
        r.restart();
    });
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Hotel settings and setup", &holding_slug)}
            match view(fresh) {
                View::Wait => rsx! {
                    section { class: "pms-card", aria_label: "Hotel setup",
                        p { class: "pms-muted", "Loading…" }
                    }
                },
                View::Fail(error) => rsx! {
                    section { class: "pms-card", aria_label: "Hotel setup",
                        {fail_block(error, retry)}
                    }
                },
                View::Ready(page) => rsx! {
                    {settings_body(port.clone(), page.0.clone(), page.1.clone(), page.2.clone(), refresh)}
                },
            }
        }
    }
}

fn settings_body(
    port: Arc<dyn PmsPort>,
    page: SettingsPage,
    booking_page: Option<crate::port::BookingSettingsPage>,
    booking_emails: Option<Vec<BookingEmail>>,
    refresh: Callback<()>,
) -> Element {
    let permissions = page.permissions.clone();
    let hotels = property_rows(&page);
    let ready_line = readiness_line(&page);
    let counts = setup_counts_line(&page);
    let can_create = can_property_create(&permissions);
    match &page.property {
        None => rsx! {
            section { class: "pms-card", aria_label: "Hotel setup",
                h2 { class: "pms-h2", "Hotel setup" }
                p { class: "pms-muted", "{ready_line}" }
                {PropertyCreateForm(port.clone(), page.default_date.clone(), can_create, refresh.clone())}
            }
            if !hotels.is_empty() {
                section { class: "pms-card", aria_label: "Hotels",
                    h2 { class: "pms-h2", "Hotels" }
                    for row in hotels.clone() {
                        div { key: "{row.id}", class: "pms-row",
                            span {
                                span { class: "pms-row-title", "{row.title}" }
                                span { class: "pms-row-sub", "{row.sub}" }
                            }
                        }
                    }
                }
            }
        },
        Some(property) => {
            let state = property.state.clone();
            let save_ok = can_property_save(&permissions, &state);
            let enable_ok = can_property_enable(&permissions, &state) && page.readiness.is_empty();
            let prepare_ok = can_accounting_prepare(&permissions, &state);
            let approve_ok = can_accounting_approve(
                &permissions,
                &state,
                &property.prepared_by,
                &page.user_id,
            );
            let fees_prepare_ok = can_booking_fees_prepare(&permissions, &state);
            let fees_approve_ok = can_booking_fees_approve(
                &permissions,
                &state,
                property.booking_fees_prepared,
                &property.booking_fees_prepared_by,
                &page.user_id,
            );
            let online_prepare_ok = can_online_accounting_prepare(&permissions, &state);
            let online_approve_ok = can_online_accounting_approve(
                &permissions,
                &state,
                property.online_prepared,
                &property.online_prepared_by,
                &page.user_id,
            );
            let room_type_ok = can_room_type_save(&permissions, &state);
            let rate_ok = can_rate_save(&permissions, &state);
            let calendar_ok = can_rate_calendar(&permissions, &state);
            let booking_ok = can_booking_save(&permissions, &state);
            rsx! {
                section { class: "pms-card", aria_label: "Hotel setup",
                    h2 { class: "pms-h2", "Hotel setup" }
                    p { class: "pms-muted", "{ready_line}" }
                    {property_detail(property)}
                    p { class: "pms-muted", "{counts}" }
                    if page.room_types.is_empty() {
                        p { class: "pms-muted", "No room types are set up yet." }
                    }
                    for room_type in page.room_types.clone() {
                        div { key: "type-{room_type.id}", class: "pms-field",
                            dt { "{room_type.name}" }
                            dd { "Capacity {room_type.capacity}" }
                        }
                    }
                    if page.rooms.is_empty() {
                        p { class: "pms-muted", "No rooms are set up yet." }
                    }
                    for room in page.rooms.clone() {
                        div { key: "room-{room.id}", class: "pms-field",
                            dt { "Room {room.number}" }
                            dd { "{room.cleanliness}" }
                        }
                    }
                    if page.rates.is_empty() {
                        p { class: "pms-muted", "No rates are set up yet." }
                    }
                    for rate in page.rates.clone() {
                        div { key: "rate-{rate.id}", class: "pms-field",
                            dt { "{rate.name}" }
                            dd { "{rate.type_id}" }
                        }
                    }
                }
                section { class: "pms-card", aria_label: "Hotels",
                    h2 { class: "pms-h2", "Hotels" }
                    for row in hotels.clone() {
                        div { key: "{row.id}", class: "pms-row",
                            span {
                                span { class: "pms-row-title", "{row.title}" }
                                span { class: "pms-row-sub", "{row.sub}" }
                            }
                        }
                    }
                }
                section { class: "pms-card", aria_label: "Hotel details",
                    {PropertySaveForm(port.clone(), property.clone(), save_ok, refresh.clone())}
                    if state == "setup" {
                        {PropertyEnableForm(port.clone(), enable_ok, page.readiness.is_empty(), refresh.clone())}
                    }
                }
                section { class: "pms-card", aria_label: "Accounting setup",
                    {AccountingForm(port.clone(), property.clone(), prepare_ok, approve_ok, refresh.clone())}
                }
                section { class: "pms-card", aria_label: "Booking fees",
                    {BookingFeesForm(port.clone(), fees_prepare_ok, fees_approve_ok, refresh.clone())}
                }
                section { class: "pms-card", aria_label: "Online accounting",
                    {OnlineAccountingForm(port.clone(), online_prepare_ok, online_approve_ok, refresh.clone())}
                }
                section { class: "pms-card", aria_label: "Booking website",
                    match &booking_page {
                        Some(booking_page) => rsx! {
                            {BookingSettingsForm(port.clone(), booking_page.clone(), page.room_types.clone(), page.rates.clone(), page.booking_readiness.clone(), booking_ok, refresh.clone())}
                        },
                        None => rsx! {
                            div { class: "pms-actions",
                                h3 { class: "pms-h3", "Guest booking website" }
                                p { class: "pms-muted", "Booking website settings are not available in this view yet." }
                            }
                        },
                    }
                }
                section { class: "pms-card", aria_label: "Booking emails",
                    h2 { class: "pms-h2", "Booking emails" }
                    match &booking_emails {
                        None => rsx! {
                            p { class: "pms-muted", "Booking email delivery is not available in this view yet." }
                        },
                        Some(emails) if emails.is_empty() => rsx! {
                            p { class: "pms-muted", "No booking emails are waiting to be sent." }
                        },
                        Some(emails) => rsx! {
                            for email in emails.clone() {
                                div { key: "email-{email.id}",
                                    {BookingEmailRetryForm(port.clone(), email, permissions.clone(), state.clone(), refresh.clone())}
                                }
                            }
                        },
                    }
                }
                section { class: "pms-card", aria_label: "Room types",
                    h2 { class: "pms-h2", "Room types" }
                    {RoomTypeForm(port.clone(), None, room_type_ok, refresh.clone())}
                    for room_type in page.room_types.clone() {
                        div { key: "type-form-{room_type.id}",
                            {RoomTypeForm(port.clone(), Some(room_type), room_type_ok, refresh.clone())}
                        }
                    }
                }
                section { class: "pms-card", aria_label: "Rates",
                    h2 { class: "pms-h2", "Rates" }
                    {RateForm(port.clone(), None, page.room_types.clone(), page.default_date.clone(), rate_ok, refresh.clone())}
                    for rate in page.rates.clone() {
                        div { key: "rate-form-{rate.id}",
                            {RateForm(port.clone(), Some(rate.clone()), page.room_types.clone(), page.default_date.clone(), rate_ok, refresh.clone())}
                            {RateCalendarForm(port.clone(), rate.clone(), page.default_date.clone(), calendar_ok, refresh.clone())}
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
fn BookingSettingsForm(
    port: Arc<dyn PmsPort>,
    booking_page: crate::port::BookingSettingsPage,
    room_types: Vec<RoomTypeOption>,
    rates: Vec<RateOption>,
    readiness: BookingReadiness,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let booking = booking_page.booking.clone();
    let markets = booking_page.rate_markets.clone();
    let mut d_published = use_signal(|| booking.published);
    let mut d_description = use_signal(|| booking.description.clone());
    let mut d_address = use_signal(|| booking.address.clone());
    let mut d_email = use_signal(|| booking.contact_email.clone());
    let mut d_phone = use_signal(|| booking.contact_phone.clone());
    let mut d_days = use_signal(|| booking.cancellation_days.to_string());
    let mut d_time = use_signal(|| {
        if booking.cancellation_time.trim().is_empty() {
            "18:00".to_owned()
        } else {
            booking.cancellation_time.clone()
        }
    });
    let mut d_rates = use_signal(|| booking.rate_ids.clone());
    let mut d_rooms = use_signal(|| booking_room_drafts(&booking, &room_types));
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let published_now = *d_published.read();
    let description_now = d_description.read().clone();
    let address_now = d_address.read().clone();
    let email_now = d_email.read().clone();
    let phone_now = d_phone.read().clone();
    let days_now = d_days.read().clone();
    let time_now = d_time.read().clone();
    let selected_now = d_rates.read().clone();
    let rooms_now = d_rooms.read().clone();
    let public = public_rates(&rates, &markets);
    let hotel_images = booking
        .images
        .iter()
        .map(|image| image.alt.clone())
        .collect::<Vec<String>>()
        .join(", ");
    let ready = |label: &str, ok: bool| {
        if ok {
            format!("{label}: Ready")
        } else {
            format!("{label}: Needs setup")
        }
    };
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Guest booking website" }
            p { class: "pms-muted", "Only the selected public rates and room descriptions below are visible to guests. New hotels start unpublished." }
            if !allowed {
                p { class: "pms-muted", "Booking website settings need the configure permission while the hotel is open or in setup." }
            }
            div { class: "pms-form",
                label { class: "pms-form-field", for: "pms-booking-desc",
                    "Hotel introduction"
                    textarea {
                        id: "pms-booking-desc",
                        class: "pms-input",
                        value: "{description_now}",
                        disabled: state.locked || !allowed,
                        oninput: move |event| d_description.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-booking-address",
                    "Public address"
                    input { id: "pms-booking-address", class: "pms-input", r#type: "text", value: "{address_now}", disabled: state.locked || !allowed, oninput: move |event| d_address.set(event.value()) }
                }
                label { class: "pms-form-field", for: "pms-booking-email",
                    "Guest contact email"
                    input { id: "pms-booking-email", class: "pms-input", r#type: "email", value: "{email_now}", disabled: state.locked || !allowed, oninput: move |event| d_email.set(event.value()) }
                }
                label { class: "pms-form-field", for: "pms-booking-phone",
                    "Guest contact phone"
                    input { id: "pms-booking-phone", class: "pms-input", r#type: "text", value: "{phone_now}", disabled: state.locked || !allowed, oninput: move |event| d_phone.set(event.value()) }
                }
                label { class: "pms-form-field", for: "pms-booking-days",
                    "Free cancellation days before arrival"
                    input { id: "pms-booking-days", class: "pms-input", r#type: "text", inputmode: "numeric", value: "{days_now}", disabled: state.locked || !allowed, oninput: move |event| d_days.set(event.value()) }
                }
                label { class: "pms-form-field", for: "pms-booking-time",
                    "Cancellation deadline in hotel timezone"
                    input { id: "pms-booking-time", class: "pms-input", r#type: "time", value: "{time_now}", disabled: state.locked || !allowed, oninput: move |event| d_time.set(event.value()) }
                }
            }
            if hotel_images.is_empty() {
                p { class: "pms-muted", "No approved hotel images are saved with the booking website yet." }
            } else {
                p { class: "pms-muted", "Saved hotel images: {hotel_images}" }
            }
            h4 { class: "pms-h4", "Public rates" }
            if public.is_empty() {
                p { class: "pms-muted", "No public rates are set up yet. Add a rate with the public market before publishing." }
            }
            for rate in public.clone() {
                label { key: "booking-rate-{rate.id}", class: "pms-check",
                    input {
                        r#type: "checkbox",
                        checked: selected_now.iter().any(|id| id == &rate.id),
                        disabled: state.locked || !allowed,
                        onchange: {
                            let rate_id = rate.id.clone();
                            move |event: FormEvent| {
                                let checked = event.checked();
                                let mut picked = d_rates.write();
                                if checked {
                                    if !picked.iter().any(|id| id == &rate_id) {
                                        picked.push(rate_id.clone());
                                    }
                                } else {
                                    picked.retain(|id| id != &rate_id);
                                }
                            }
                        },
                    }
                    " {rate.name} · {room_type_name(&room_types, &rate.type_id)}"
                }
            }
            h4 { class: "pms-h4", "Room descriptions" }
            if rooms_now.is_empty() {
                p { class: "pms-muted", "No room types are set up yet." }
            }
            for (index, draft) in rooms_now.iter().enumerate() {
                div { key: "booking-room-{draft.type_id}", class: "pms-action-form",
                    label { class: "pms-form-field", for: format!("pms-booking-room-{index}"),
                        "{draft.name}"
                        textarea {
                            id: format!("pms-booking-room-{index}"),
                            class: "pms-input",
                            value: "{draft.description}",
                            disabled: state.locked || !allowed,
                            oninput: {
                                let i = index;
                                move |event: FormEvent| d_rooms.write()[i].description = event.value()
                            },
                        }
                    }
                    label { class: "pms-form-field", for: format!("pms-booking-beds-{index}"),
                        "Bed configuration"
                        input { id: format!("pms-booking-beds-{index}"), class: "pms-input", r#type: "text", value: "{draft.beds}", disabled: state.locked || !allowed, oninput: { let i = index; move |event: FormEvent| d_rooms.write()[i].beds = event.value() } }
                    }
                    label { class: "pms-form-field", for: format!("pms-booking-size-{index}"),
                        "Room size (m²)"
                        input { id: format!("pms-booking-size-{index}"), class: "pms-input", r#type: "text", inputmode: "decimal", value: "{draft.size_text}", disabled: state.locked || !allowed, oninput: { let i = index; move |event: FormEvent| d_rooms.write()[i].size_text = event.value() } }
                    }
                    label { class: "pms-form-field", for: format!("pms-booking-amenities-{index}"),
                        "Amenities"
                        input { id: format!("pms-booking-amenities-{index}"), class: "pms-input", r#type: "text", value: "{draft.amenities}", disabled: state.locked || !allowed, oninput: { let i = index; move |event: FormEvent| d_rooms.write()[i].amenities = event.value() } }
                    }
                }
            }
            label { class: "pms-check",
                input {
                    r#type: "checkbox",
                    checked: published_now,
                    disabled: state.locked || !allowed,
                    onchange: move |event| d_published.set(event.checked()),
                }
                " Publish this hotel for online booking"
            }
            p { class: "pms-muted", "{ready(\"Booking email\", readiness.email)} · {ready(\"Finance setup\", readiness.accounting)} · {ready(\"Online accounting\", readiness.online_accounting)} · {ready(\"Cancellation fees\", readiness.fees)} · {ready(\"Company Connect\", readiness.connect)}" }
            p { class: "pms-muted", "Publishing needs an open hotel, selected public rates, a description for every published room type and configured email delivery." }
            button {
                class: "pms-btn",
                disabled: state.submitting || state.uncertain || !allowed,
                onclick: move |_| {
                    let days: i64 = d_days.read().trim().parse().unwrap_or(-1);
                    if !(0..=365).contains(&days) {
                        sub.validation.set(Some("Free cancellation days must be a whole number from 0 to 365.".to_owned()));
                    } else {
                        match booking_room_content(&booking, &d_rooms.read(), &rates, &d_rates.read()) {
                            Err(message) => sub.validation.set(Some(message)),
                            Ok(room_content) => sub.queue.call((String::new(), SectionAction::BookingSave {
                                published: *d_published.read(),
                                description: d_description.read().clone(),
                                address: d_address.read().clone(),
                                contact_email: d_email.read().clone(),
                                contact_phone: d_phone.read().clone(),
                                cancellation_days: days,
                                cancellation_time: d_time.read().clone(),
                                images: booking.images.clone(),
                                room_content,
                                rate_ids: d_rates.read().clone(),
                            })),
                        }
                    }
                },
                if state.submitting { "Working…" } else { "Save booking website settings" }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

fn room_type_name(room_types: &[RoomTypeOption], type_id: &str) -> String {
    room_types
        .iter()
        .find(|room_type| room_type.id == type_id)
        .map(|room_type| room_type.name.clone())
        .unwrap_or_else(|| type_id.to_owned())
}

#[allow(non_snake_case)]
fn PropertyCreateForm(
    port: Arc<dyn PmsPort>,
    default_date: String,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let mut d_name = use_signal(String::new);
    let mut d_branch = use_signal(String::new);
    let mut d_date = use_signal(|| default_date.clone());
    let sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let name_now = d_name.read().clone();
    let branch_now = d_branch.read().clone();
    let date_now = d_date.read().clone();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Create hotel" }
            if !allowed {
                p { class: "pms-muted", "Creating a hotel needs the configure permission in this workspace." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "pms-prop-create-name",
                    "Hotel name"
                    input {
                        id: "pms-prop-create-name",
                        class: "pms-input",
                        r#type: "text",
                        value: "{name_now}",
                        disabled: state.locked || !allowed,
                        oninput: move |event| d_name.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-prop-create-branch",
                    "Branch ID"
                    input {
                        id: "pms-prop-create-branch",
                        class: "pms-input",
                        r#type: "text",
                        value: "{branch_now}",
                        disabled: state.locked || !allowed,
                        oninput: move |event| d_branch.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-prop-create-date",
                    "Business date"
                    input {
                        id: "pms-prop-create-date",
                        class: "pms-input",
                        r#type: "date",
                        value: "{date_now}",
                        disabled: state.locked || !allowed,
                        oninput: move |event| d_date.set(event.value()),
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: state.submitting || state.uncertain || !allowed,
                    onclick: move |_| {
                        sub.queue.call((String::new(), SectionAction::PropertyCreate {
                            name: d_name.read().clone(),
                            branch_id: d_branch.read().clone(),
                            business_date: d_date.read().clone(),
                        }));
                    },
                    if state.submitting { "Working…" } else { "Create hotel" }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn PropertySaveForm(
    port: Arc<dyn PmsPort>,
    property: PropertySettings,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let mut d_name = use_signal(|| property.name.clone());
    let mut d_country = use_signal(|| property.country.clone());
    let mut d_timezone = use_signal(|| property.timezone.clone());
    let mut d_in = use_signal(|| property.check_in.clone());
    let mut d_out = use_signal(|| property.check_out.clone());
    let mut d_policy = use_signal(|| property.cancellation_policy.clone());
    let sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let name_now = d_name.read().clone();
    let country_now = d_country.read().clone();
    let timezone_now = d_timezone.read().clone();
    let in_now = d_in.read().clone();
    let out_now = d_out.read().clone();
    let policy_now = d_policy.read().clone();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Hotel details" }
            if !allowed {
                p { class: "pms-muted", "Saving hotel details needs the configure permission in this workspace." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "pms-prop-name",
                    "Hotel name"
                    input {
                        id: "pms-prop-name",
                        class: "pms-input",
                        r#type: "text",
                        value: "{name_now}",
                        disabled: state.locked || !allowed,
                        oninput: move |event| d_name.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-prop-country",
                    "Country code"
                    input {
                        id: "pms-prop-country",
                        class: "pms-input",
                        r#type: "text",
                        maxlength: "2",
                        value: "{country_now}",
                        disabled: state.locked || !allowed,
                        oninput: move |event| d_country.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-prop-timezone",
                    "Timezone"
                    input {
                        id: "pms-prop-timezone",
                        class: "pms-input",
                        r#type: "text",
                        value: "{timezone_now}",
                        disabled: state.locked || !allowed,
                        oninput: move |event| d_timezone.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-prop-in",
                    "Check-in time"
                    input {
                        id: "pms-prop-in",
                        class: "pms-input",
                        r#type: "text",
                        placeholder: "14:00",
                        value: "{in_now}",
                        disabled: state.locked || !allowed,
                        oninput: move |event| d_in.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-prop-out",
                    "Check-out time"
                    input {
                        id: "pms-prop-out",
                        class: "pms-input",
                        r#type: "text",
                        placeholder: "12:00",
                        value: "{out_now}",
                        disabled: state.locked || !allowed,
                        oninput: move |event| d_out.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-prop-policy",
                    "Cancellation policy"
                    textarea {
                        id: "pms-prop-policy",
                        class: "pms-input",
                        value: "{policy_now}",
                        disabled: state.locked || !allowed,
                        oninput: move |event| d_policy.set(event.value()),
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: state.submitting || state.uncertain || !allowed,
                    onclick: move |_| {
                        sub.queue.call((String::new(), SectionAction::PropertySave {
                            name: d_name.read().clone(),
                            country: d_country.read().clone(),
                            timezone: d_timezone.read().clone(),
                            check_in: d_in.read().clone(),
                            check_out: d_out.read().clone(),
                            cancellation_policy: d_policy.read().clone(),
                        }));
                    },
                    if state.submitting { "Working…" } else { "Save hotel" }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn BookingEmailRetryForm(
    port: Arc<dyn PmsPort>,
    email: BookingEmail,
    permissions: Vec<String>,
    property_state: String,
    done: Callback<()>,
) -> Element {
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let allowed = can_booking_retry_email(&permissions, &property_state, &email.state);
    let row = booking_email_row(&email);
    let email_id = email.id.clone();
    rsx! {
        div { class: "pms-actions",
            div { class: "pms-field",
                dt { "{row.title}" }
                dd { "{row.sub}" }
            }
            if email.state == "failed" && !allowed {
                if !can_configure(&permissions) {
                    p { class: "pms-muted", "Retrying a booking email needs the configure permission in this workspace." }
                } else {
                    p { class: "pms-muted", "Retrying a booking email is available while the hotel is open." }
                }
            }
            if email.state != "failed" {
                p { class: "pms-muted", "This booking email has not failed, so there is nothing to retry." }
            }
            if email.state == "failed" {
                button {
                    class: "pms-btn",
                    disabled: state.submitting || state.uncertain || !allowed,
                    onclick: move |_| {
                        sub.queue.call((email_id.clone(), SectionAction::BookingRetryEmail { email_id: email_id.clone() }));
                    },
                    if state.submitting { "Working…" } else { "Retry email" }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn PropertyEnableForm(
    port: Arc<dyn PmsPort>,
    allowed: bool,
    ready: bool,
    done: Callback<()>,
) -> Element {
    let sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Open hotel" }
            if !ready {
                p { class: "pms-muted", "Opening stays blocked until every readiness item above is cleared." }
            }
            if !allowed && ready {
                p { class: "pms-muted", "Opening needs the configure permission in this workspace." }
            }
            button {
                class: "pms-btn",
                disabled: state.submitting || state.uncertain || !allowed,
                onclick: move |_| {
                    sub.queue.call((String::new(), SectionAction::PropertyEnable));
                },
                if state.submitting { "Working…" } else { "Open hotel" }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

fn bool_word(value: bool) -> &'static str {
    if value { "true" } else { "false" }
}

fn parse_bps(value: &str) -> Option<i64> {
    value.trim().parse::<i64>().ok()
}

fn control_account_fields(
    mut accounts: Signal<Vec<(String, String)>>,
    locked: bool,
    allowed: bool,
) -> Element {
    let values: Vec<String> = accounts
        .read()
        .iter()
        .map(|pair| pair.1.clone())
        .collect();
    rsx! {
        for (index, key) in ACCOUNT_KEYS.iter().enumerate() {
            label { key: "acct-{key}", class: "pms-form-field", for: "pms-acct-{key}",
                "{key} account ID"
                input {
                    id: "pms-acct-{key}",
                    class: "pms-input",
                    r#type: "text",
                    value: "{values.get(index).cloned().unwrap_or_default()}",
                    disabled: locked || !allowed,
                    oninput: move |event| {
                        let mut list = accounts.read().clone();
                        if index < list.len() {
                            list[index].1 = event.value();
                            accounts.set(list);
                        }
                    },
                }
            }
        }
    }
}

fn bool_field(
    id: &'static str,
    label: &'static str,
    value: bool,
    locked: bool,
    allowed: bool,
    mut set: Signal<bool>,
) -> Element {
    rsx! {
        label { class: "pms-form-field", for: "{id}",
            "{label}"
            select {
                id: "{id}",
                class: "pms-input",
                value: "{bool_word(value)}",
                disabled: locked || !allowed,
                onchange: move |event| set.set(event.value() == "true"),
                option { value: "false", "No" }
                option { value: "true", "Yes" }
            }
        }
    }
}

#[allow(non_snake_case)]
fn AccountingForm(
    port: Arc<dyn PmsPort>,
    property: PropertySettings,
    can_prepare: bool,
    can_approve: bool,
    done: Callback<()>,
) -> Element {
    let mut d_chart = use_signal(|| property.chart_id.clone());
    let d_accounts = use_signal(|| property.accounts.clone());
    let mut d_tax = use_signal(|| property.tax_bps.to_string());
    let mut d_service = use_signal(|| property.service_bps.to_string());
    let d_tax_incl = use_signal(|| property.tax_inclusive);
    let d_advance = use_signal(|| property.advance_tax);
    let d_reviewed = use_signal(|| false);
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let chart_now = d_chart.read().clone();
    let tax_now = d_tax.read().clone();
    let service_now = d_service.read().clone();
    let tax_incl_now = *d_tax_incl.read();
    let advance_now = *d_advance.read();
    let reviewed_now = *d_reviewed.read();
    let locked = state.locked;
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Accounting setup" }
            if !can_prepare {
                p { class: "pms-muted", "Preparing accounting needs the accounting prepare permission in this workspace." }
            }
            if !can_approve {
                p { class: "pms-muted", "Approving needs the accounting approve permission and a different person than the preparer." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "pms-acct-chart",
                    "Finance chart ID"
                    input {
                        id: "pms-acct-chart",
                        class: "pms-input",
                        r#type: "text",
                        value: "{chart_now}",
                        disabled: locked || !can_prepare,
                        oninput: move |event| d_chart.set(event.value()),
                    }
                }
                {control_account_fields(d_accounts, locked, can_prepare)}
                label { class: "pms-form-field", for: "pms-acct-tax",
                    "Tax (basis points)"
                    input {
                        id: "pms-acct-tax",
                        class: "pms-input",
                        r#type: "text",
                        inputmode: "numeric",
                        value: "{tax_now}",
                        disabled: locked || !can_prepare,
                        oninput: move |event| d_tax.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-acct-service",
                    "Service (basis points)"
                    input {
                        id: "pms-acct-service",
                        class: "pms-input",
                        r#type: "text",
                        inputmode: "numeric",
                        value: "{service_now}",
                        disabled: locked || !can_prepare,
                        oninput: move |event| d_service.set(event.value()),
                    }
                }
                {bool_field("pms-acct-taxincl", "Tax inclusive", tax_incl_now, locked, can_prepare, d_tax_incl)}
                {bool_field("pms-acct-advance", "Tax on advances", advance_now, locked, can_prepare, d_advance)}
                {bool_field("pms-acct-reviewed", "Finance reviewed the chart", reviewed_now, locked, can_prepare, d_reviewed)}
                button {
                    class: "pms-btn",
                    disabled: state.submitting || state.uncertain || !can_prepare,
                    onclick: move |_| {
                        match (parse_bps(&d_tax.read()), parse_bps(&d_service.read())) {
                            (Some(tax_bps), Some(service_bps)) => {
                                sub.queue.call((String::new(), SectionAction::AccountingSave {
                                    chart_id: d_chart.read().clone(),
                                    accounts: d_accounts.read().clone(),
                                    tax_bps,
                                    service_bps,
                                    tax_inclusive: *d_tax_incl.read(),
                                    advance_tax: *d_advance.read(),
                                }));
                            }
                            _ => sub.validation.set(Some("Enter tax and service as whole basis points, like 700.".to_owned())),
                        }
                    },
                    if state.submitting { "Working…" } else { "Save accounting setup" }
                }
                button {
                    class: "pms-btn pms-btn-ghost",
                    disabled: state.submitting || state.uncertain || !can_prepare,
                    onclick: move |_| {
                        match (parse_bps(&d_tax.read()), parse_bps(&d_service.read())) {
                            (Some(tax_bps), Some(service_bps)) => {
                                sub.queue.call((String::new(), SectionAction::AccountingBootstrap {
                                    chart_id: d_chart.read().clone(),
                                    accounts: d_accounts.read().clone(),
                                    tax_bps,
                                    service_bps,
                                    tax_inclusive: *d_tax_incl.read(),
                                    advance_tax: *d_advance.read(),
                                    finance_reviewed: *d_reviewed.read(),
                                }));
                            }
                            _ => sub.validation.set(Some("Enter tax and service as whole basis points, like 700.".to_owned())),
                        }
                    },
                    "Prepare accounting from chart"
                }
                button {
                    class: "pms-btn pms-btn-ghost",
                    disabled: state.submitting || state.uncertain || !can_approve,
                    onclick: move |_| {
                        sub.queue.call((String::new(), SectionAction::AccountingApprove));
                    },
                    "Approve accounting setup"
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn BookingFeesForm(
    port: Arc<dyn PmsPort>,
    can_prepare: bool,
    can_approve: bool,
    done: Callback<()>,
) -> Element {
    let mut d_account = use_signal(String::new);
    let sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let account_now = d_account.read().clone();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Cancellation fees" }
            if !can_prepare {
                p { class: "pms-muted", "Preparing booking fees needs the accounting prepare permission in this workspace." }
            }
            if !can_approve {
                p { class: "pms-muted", "Approving booking fees needs the accounting approve permission and a different person than the preparer." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "pms-fees-account",
                    "Cancellation revenue account ID"
                    input {
                        id: "pms-fees-account",
                        class: "pms-input",
                        r#type: "text",
                        value: "{account_now}",
                        disabled: state.locked || !can_prepare,
                        oninput: move |event| d_account.set(event.value()),
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: state.submitting || state.uncertain || !can_prepare,
                    onclick: move |_| {
                        sub.queue.call((String::new(), SectionAction::BookingFeesPrepare {
                            account: d_account.read().clone(),
                        }));
                    },
                    if state.submitting { "Working…" } else { "Prepare booking fees" }
                }
                button {
                    class: "pms-btn pms-btn-ghost",
                    disabled: state.submitting || state.uncertain || !can_approve,
                    onclick: move |_| {
                        sub.queue.call((String::new(), SectionAction::BookingFeesApprove));
                    },
                    "Approve booking fees"
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn OnlineAccountingForm(
    port: Arc<dyn PmsPort>,
    can_prepare: bool,
    can_approve: bool,
    done: Callback<()>,
) -> Element {
    let mut d_refund = use_signal(String::new);
    let mut d_unalloc = use_signal(String::new);
    let sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let refund_now = d_refund.read().clone();
    let unalloc_now = d_unalloc.read().clone();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Online accounting" }
            if !can_prepare {
                p { class: "pms-muted", "Preparing online accounting needs the accounting prepare permission in this workspace." }
            }
            if !can_approve {
                p { class: "pms-muted", "Approving online accounting needs the accounting approve permission and a different person than the preparer." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "pms-online-refund",
                    "Refund payable account ID"
                    input {
                        id: "pms-online-refund",
                        class: "pms-input",
                        r#type: "text",
                        value: "{refund_now}",
                        disabled: state.locked || !can_prepare,
                        oninput: move |event| d_refund.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-online-unalloc",
                    "Unallocated receipts account ID"
                    input {
                        id: "pms-online-unalloc",
                        class: "pms-input",
                        r#type: "text",
                        value: "{unalloc_now}",
                        disabled: state.locked || !can_prepare,
                        oninput: move |event| d_unalloc.set(event.value()),
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: state.submitting || state.uncertain || !can_prepare,
                    onclick: move |_| {
                        sub.queue.call((String::new(), SectionAction::OnlineAccountingPrepare {
                            refund_payable: d_refund.read().clone(),
                            unallocated: d_unalloc.read().clone(),
                        }));
                    },
                    if state.submitting { "Working…" } else { "Prepare online accounting" }
                }
                button {
                    class: "pms-btn pms-btn-ghost",
                    disabled: state.submitting || state.uncertain || !can_approve,
                    onclick: move |_| {
                        sub.queue.call((String::new(), SectionAction::OnlineAccountingApprove));
                    },
                    "Approve online accounting"
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn RoomTypeForm(
    port: Arc<dyn PmsPort>,
    existing: Option<RoomTypeOption>,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let existing_id = existing.as_ref().map(|room_type| room_type.id.clone());
    let is_edit = existing_id.is_some();
    let suffix = existing_id.clone().unwrap_or_else(|| "new".to_owned());
    let mut d_name = use_signal(|| {
        existing
            .as_ref()
            .map(|room_type| room_type.name.clone())
            .unwrap_or_default()
    });
    let mut d_capacity = use_signal(|| {
        existing
            .as_ref()
            .map(|room_type| room_type.capacity.to_string())
            .unwrap_or_default()
    });
    let mut d_amenities = use_signal(String::new);
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let name_now = d_name.read().clone();
    let capacity_now = d_capacity.read().clone();
    let amenities_now = d_amenities.read().clone();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", if is_edit { "Save room type" } else { "Add room type" } }
            if !allowed {
                p { class: "pms-muted", "Saving room types needs the configure permission in this workspace." }
            }
            if is_edit {
                p { class: "pms-muted", "Saving replaces the stored amenities text, so enter the full amenities text." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "pms-roomtype-{suffix}-name",
                    "Room type name"
                    input {
                        id: "pms-roomtype-{suffix}-name",
                        class: "pms-input",
                        r#type: "text",
                        value: "{name_now}",
                        disabled: state.locked || !allowed,
                        oninput: move |event| d_name.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-roomtype-{suffix}-capacity",
                    "Capacity (guests)"
                    input {
                        id: "pms-roomtype-{suffix}-capacity",
                        class: "pms-input",
                        r#type: "text",
                        inputmode: "numeric",
                        value: "{capacity_now}",
                        disabled: state.locked || !allowed,
                        oninput: move |event| d_capacity.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-roomtype-{suffix}-amenities",
                    "Amenities"
                    input {
                        id: "pms-roomtype-{suffix}-amenities",
                        class: "pms-input",
                        r#type: "text",
                        value: "{amenities_now}",
                        disabled: state.locked || !allowed,
                        oninput: move |event| d_amenities.set(event.value()),
                    }
                }
                button {
                    class: "pms-btn",
                    disabled: state.submitting || state.uncertain || !allowed,
                    onclick: move |_| {
                        let name = d_name.read().trim().to_owned();
                        let capacity: i64 = d_capacity.read().trim().parse().unwrap_or(0);
                        let amenities = d_amenities.read().trim().to_owned();
                        if name.is_empty() || name.chars().count() > 2000 {
                            sub.validation.set(Some("Enter the room type name (up to 2000 characters).".to_owned()));
                        } else if !(1..=50).contains(&capacity) {
                            sub.validation.set(Some("Enter a capacity between 1 and 50 guests.".to_owned()));
                        } else if amenities.chars().count() > 2000 {
                            sub.validation.set(Some("Amenities are too long (up to 2000 characters).".to_owned()));
                        } else if is_edit && amenities.is_empty() {
                            sub.validation.set(Some("Enter the amenities text to replace the stored text.".to_owned()));
                        } else {
                            sub.queue.call((existing_id.clone().unwrap_or_default(), SectionAction::RoomTypeSave {
                                id: existing_id.clone(),
                                name,
                                capacity,
                                amenities,
                            }));
                        }
                    },
                    if state.submitting { "Working…" } else if is_edit { "Save room type" } else { "Add room type" }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn RateForm(
    port: Arc<dyn PmsPort>,
    existing: Option<RateOption>,
    room_types: Vec<RoomTypeOption>,
    default_date: String,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let existing_id = existing.as_ref().map(|rate| rate.id.clone());
    let is_edit = existing_id.is_some();
    let suffix = existing_id.clone().unwrap_or_else(|| "new".to_owned());
    let has_types = !room_types.is_empty();
    let mut d_name = use_signal(|| {
        existing
            .as_ref()
            .map(|rate| rate.name.clone())
            .unwrap_or_default()
    });
    let mut d_type = use_signal(|| {
        existing
            .as_ref()
            .map(|rate| rate.type_id.clone())
            .unwrap_or_default()
    });
    let mut d_from = use_signal(|| default_date.clone());
    let mut d_to = use_signal(|| default_date.clone());
    let mut d_price = use_signal(String::new);
    let mut d_extra = use_signal(String::new);
    let mut d_included = use_signal(|| "2".to_owned());
    let mut d_min_nights = use_signal(|| "1".to_owned());
    let mut d_max_nights = use_signal(|| "365".to_owned());
    let mut d_market = use_signal(|| "public".to_owned());
    let mut d_party = use_signal(String::new);
    let mut d_package = use_signal(String::new);
    let mut d_stop_sell = use_signal(|| false);
    let mut d_closed_arrival = use_signal(|| false);
    let mut d_closed_departure = use_signal(|| false);
    let mut d_active = use_signal(|| existing.as_ref().map(|rate| rate.active).unwrap_or(true));
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let name_now = d_name.read().clone();
    let type_now = d_type.read().clone();
    let from_now = d_from.read().clone();
    let to_now = d_to.read().clone();
    let price_now = d_price.read().clone();
    let extra_now = d_extra.read().clone();
    let included_now = d_included.read().clone();
    let min_now = d_min_nights.read().clone();
    let max_now = d_max_nights.read().clone();
    let market_now = d_market.read().clone();
    let party_now = d_party.read().clone();
    let package_now = d_package.read().clone();
    let stop_sell_now = *d_stop_sell.read();
    let closed_arrival_now = *d_closed_arrival.read();
    let closed_departure_now = *d_closed_departure.read();
    let active_now = *d_active.read();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", if is_edit { "Save rate" } else { "Add rate" } }
            if !allowed {
                p { class: "pms-muted", "Saving rates needs the configure permission in this workspace." }
            }
            if allowed && !has_types {
                p { class: "pms-muted", "Add a room type first, then a rate can be created for it." }
            }
            if is_edit {
                p { class: "pms-muted", "Saving sets the rate period, price and night rules entered below." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "pms-rate-{suffix}-name",
                    "Rate name"
                    input {
                        id: "pms-rate-{suffix}-name",
                        class: "pms-input",
                        r#type: "text",
                        value: "{name_now}",
                        disabled: state.locked || !allowed || !has_types,
                        oninput: move |event| d_name.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-rate-{suffix}-type",
                    "Room type"
                    select {
                        id: "pms-rate-{suffix}-type",
                        class: "pms-input",
                        value: "{type_now}",
                        disabled: state.locked || !allowed || !has_types,
                        onchange: move |event| d_type.set(event.value()),
                        option { value: "", "Choose a room type" }
                        for room_type in room_types.clone() {
                            option { key: "{room_type.id}", value: "{room_type.id}", "{room_type.name}" }
                        }
                    }
                }
                label { class: "pms-form-field", for: "pms-rate-{suffix}-from",
                    "Rate from"
                    input {
                        id: "pms-rate-{suffix}-from",
                        class: "pms-input",
                        r#type: "date",
                        value: "{from_now}",
                        disabled: state.locked || !allowed || !has_types,
                        oninput: move |event| d_from.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-rate-{suffix}-to",
                    "Rate to"
                    input {
                        id: "pms-rate-{suffix}-to",
                        class: "pms-input",
                        r#type: "date",
                        value: "{to_now}",
                        disabled: state.locked || !allowed || !has_types,
                        oninput: move |event| d_to.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-rate-{suffix}-price",
                    "Nightly price"
                    input {
                        id: "pms-rate-{suffix}-price",
                        class: "pms-input",
                        r#type: "text",
                        inputmode: "decimal",
                        value: "{price_now}",
                        disabled: state.locked || !allowed || !has_types,
                        oninput: move |event| d_price.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-rate-{suffix}-extra",
                    "Extra adult charge"
                    input {
                        id: "pms-rate-{suffix}-extra",
                        class: "pms-input",
                        r#type: "text",
                        inputmode: "decimal",
                        value: "{extra_now}",
                        disabled: state.locked || !allowed || !has_types,
                        oninput: move |event| d_extra.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-rate-{suffix}-included",
                    "Included guests"
                    input {
                        id: "pms-rate-{suffix}-included",
                        class: "pms-input",
                        r#type: "text",
                        inputmode: "numeric",
                        value: "{included_now}",
                        disabled: state.locked || !allowed || !has_types,
                        oninput: move |event| d_included.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-rate-{suffix}-min-nights",
                    "Minimum nights"
                    input {
                        id: "pms-rate-{suffix}-min-nights",
                        class: "pms-input",
                        r#type: "text",
                        inputmode: "numeric",
                        value: "{min_now}",
                        disabled: state.locked || !allowed || !has_types,
                        oninput: move |event| d_min_nights.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-rate-{suffix}-max-nights",
                    "Maximum nights"
                    input {
                        id: "pms-rate-{suffix}-max-nights",
                        class: "pms-input",
                        r#type: "text",
                        inputmode: "numeric",
                        value: "{max_now}",
                        disabled: state.locked || !allowed || !has_types,
                        oninput: move |event| d_max_nights.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-rate-{suffix}-market",
                    "Market"
                    select {
                        id: "pms-rate-{suffix}-market",
                        class: "pms-input",
                        value: "{market_now}",
                        disabled: state.locked || !allowed || !has_types,
                        onchange: move |event| d_market.set(event.value()),
                        for market in RATE_MARKETS {
                            option { key: "{market}", value: "{market}", "{market}" }
                        }
                    }
                }
                label { class: "pms-form-field", for: "pms-rate-{suffix}-party",
                    "Party ID"
                    input {
                        id: "pms-rate-{suffix}-party",
                        class: "pms-input",
                        r#type: "text",
                        value: "{party_now}",
                        disabled: state.locked || !allowed || !has_types,
                        oninput: move |event| d_party.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-rate-{suffix}-package",
                    "Package"
                    input {
                        id: "pms-rate-{suffix}-package",
                        class: "pms-input",
                        r#type: "text",
                        value: "{package_now}",
                        disabled: state.locked || !allowed || !has_types,
                        oninput: move |event| d_package.set(event.value()),
                    }
                }
                label { class: "pms-check",
                    input {
                        r#type: "checkbox",
                        checked: stop_sell_now,
                        disabled: state.locked || !allowed || !has_types,
                        onchange: move |event| d_stop_sell.set(event.checked()),
                    }
                    " Stop sell"
                }
                label { class: "pms-check",
                    input {
                        r#type: "checkbox",
                        checked: closed_arrival_now,
                        disabled: state.locked || !allowed || !has_types,
                        onchange: move |event| d_closed_arrival.set(event.checked()),
                    }
                    " Closed arrival"
                }
                label { class: "pms-check",
                    input {
                        r#type: "checkbox",
                        checked: closed_departure_now,
                        disabled: state.locked || !allowed || !has_types,
                        onchange: move |event| d_closed_departure.set(event.checked()),
                    }
                    " Closed departure"
                }
                label { class: "pms-check",
                    input {
                        r#type: "checkbox",
                        checked: active_now,
                        disabled: state.locked || !allowed || !has_types,
                        onchange: move |event| d_active.set(event.checked()),
                    }
                    " Active"
                }
                button {
                    class: "pms-btn",
                    disabled: state.submitting || state.uncertain || !allowed || !has_types,
                    onclick: move |_| {
                        let name = d_name.read().trim().to_owned();
                        let type_id = d_type.read().trim().to_owned();
                        let from = d_from.read().trim().to_owned();
                        let to = d_to.read().trim().to_owned();
                        let price = parse_minor(d_price.read().trim());
                        let extra_text = d_extra.read().trim().to_owned();
                        let extra = if extra_text.is_empty() { Some(0) } else { parse_minor(&extra_text) };
                        let included: i64 = d_included.read().trim().parse().unwrap_or(0);
                        let min_nights: i64 = d_min_nights.read().trim().parse().unwrap_or(0);
                        let max_nights: i64 = d_max_nights.read().trim().parse().unwrap_or(0);
                        let party_id = d_party.read().trim().to_owned();
                        let package = d_package.read().trim().to_owned();
                        let from_day = parse_day(&from);
                        let to_day = parse_day(&to);
                        if name.is_empty() || name.chars().count() > 2000 {
                            sub.validation.set(Some("Enter the rate name (up to 2000 characters).".to_owned()));
                        } else if type_id.is_empty() {
                            sub.validation.set(Some("Choose a room type for this rate.".to_owned()));
                        } else if from_day.is_none() || to_day.is_none() {
                            sub.validation.set(Some("Choose valid rate dates.".to_owned()));
                        } else if to_day < from_day {
                            sub.validation.set(Some("The rate end date is before the start date.".to_owned()));
                        } else if !price.is_some_and(|value| value > 0) {
                            sub.validation.set(Some("Enter a nightly price above zero.".to_owned()));
                        } else if !extra.is_some_and(|value| value >= 0) {
                            sub.validation.set(Some("Enter an extra adult charge of zero or more.".to_owned()));
                        } else if !(1..=50).contains(&included) {
                            sub.validation.set(Some("Included guests must be between 1 and 50.".to_owned()));
                        } else if !(1..=730).contains(&min_nights) || !(1..=730).contains(&max_nights) {
                            sub.validation.set(Some("Minimum and maximum nights must be between 1 and 730.".to_owned()));
                        } else if max_nights < min_nights {
                            sub.validation.set(Some("Maximum nights is below minimum nights.".to_owned()));
                        } else if party_id.chars().count() > 2000 || package.chars().count() > 2000 {
                            sub.validation.set(Some("Party and package are too long (up to 2000 characters).".to_owned()));
                        } else {
                            sub.queue.call((existing_id.clone().unwrap_or_default(), SectionAction::RateSave {
                                id: existing_id.clone(),
                                name,
                                type_id,
                                from,
                                to,
                                price_minor: price.unwrap_or(0),
                                extra_adult_minor: extra.unwrap_or(0),
                                included_guests: included,
                                min_nights,
                                max_nights,
                                stop_sell: *d_stop_sell.read(),
                                closed_arrival: *d_closed_arrival.read(),
                                closed_departure: *d_closed_departure.read(),
                                market: d_market.read().clone(),
                                party_id,
                                package,
                                active: *d_active.read(),
                            }));
                        }
                    },
                    if state.submitting { "Working…" } else if is_edit { "Save rate" } else { "Add rate" }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn RateCalendarForm(
    port: Arc<dyn PmsPort>,
    rate: RateOption,
    default_date: String,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let rate_id = rate.id.clone();
    let suffix = rate.id.clone();
    let mut d_from = use_signal(|| default_date.clone());
    let mut d_to = use_signal(|| default_date.clone());
    let mut d_price = use_signal(String::new);
    let mut d_stop_sell = use_signal(|| false);
    let mut d_closed_arrival = use_signal(|| false);
    let mut d_closed_departure = use_signal(|| false);
    let mut sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let from_now = d_from.read().clone();
    let to_now = d_to.read().clone();
    let price_now = d_price.read().clone();
    let stop_sell_now = *d_stop_sell.read();
    let closed_arrival_now = *d_closed_arrival.read();
    let closed_departure_now = *d_closed_departure.read();
    rsx! {
        div { class: "pms-actions",
            h3 { class: "pms-h3", "Calendar price for {rate.name}" }
            if !allowed {
                p { class: "pms-muted", "Setting calendar prices needs the configure permission in this workspace while the hotel is open." }
            }
            div { class: "pms-action-form",
                label { class: "pms-form-field", for: "pms-ratecal-{suffix}-from",
                    "Calendar from"
                    input {
                        id: "pms-ratecal-{suffix}-from",
                        class: "pms-input",
                        r#type: "date",
                        value: "{from_now}",
                        disabled: state.locked || !allowed,
                        oninput: move |event| d_from.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-ratecal-{suffix}-to",
                    "Calendar to"
                    input {
                        id: "pms-ratecal-{suffix}-to",
                        class: "pms-input",
                        r#type: "date",
                        value: "{to_now}",
                        disabled: state.locked || !allowed,
                        oninput: move |event| d_to.set(event.value()),
                    }
                }
                label { class: "pms-form-field", for: "pms-ratecal-{suffix}-price",
                    "Nightly price"
                    input {
                        id: "pms-ratecal-{suffix}-price",
                        class: "pms-input",
                        r#type: "text",
                        inputmode: "decimal",
                        value: "{price_now}",
                        disabled: state.locked || !allowed,
                        oninput: move |event| d_price.set(event.value()),
                    }
                }
                label { class: "pms-check",
                    input {
                        r#type: "checkbox",
                        checked: stop_sell_now,
                        disabled: state.locked || !allowed,
                        onchange: move |event| d_stop_sell.set(event.checked()),
                    }
                    " Stop sell"
                }
                label { class: "pms-check",
                    input {
                        r#type: "checkbox",
                        checked: closed_arrival_now,
                        disabled: state.locked || !allowed,
                        onchange: move |event| d_closed_arrival.set(event.checked()),
                    }
                    " Closed arrival"
                }
                label { class: "pms-check",
                    input {
                        r#type: "checkbox",
                        checked: closed_departure_now,
                        disabled: state.locked || !allowed,
                        onchange: move |event| d_closed_departure.set(event.checked()),
                    }
                    " Closed departure"
                }
                button {
                    class: "pms-btn",
                    disabled: state.submitting || state.uncertain || !allowed,
                    onclick: move |_| {
                        let from = d_from.read().trim().to_owned();
                        let to = d_to.read().trim().to_owned();
                        let price = parse_minor(d_price.read().trim());
                        let from_day = parse_day(&from);
                        let to_day = parse_day(&to);
                        if from_day.is_none() || to_day.is_none() {
                            sub.validation.set(Some("Choose valid calendar dates.".to_owned()));
                        } else if to_day < from_day {
                            sub.validation.set(Some("The calendar end date is before the start date.".to_owned()));
                        } else if to_day.unwrap_or(0) - from_day.unwrap_or(0) + 1 > 730 {
                            sub.validation.set(Some("A calendar change covers at most 730 days.".to_owned()));
                        } else if !price.is_some_and(|value| value > 0) {
                            sub.validation.set(Some("Enter a nightly price above zero.".to_owned()));
                        } else {
                            sub.queue.call((rate_id.clone(), SectionAction::RateCalendar {
                                id: rate_id.clone(),
                                from,
                                to,
                                price_minor: price.unwrap_or(0),
                                stop_sell: *d_stop_sell.read(),
                                closed_arrival: *d_closed_arrival.read(),
                                closed_departure: *d_closed_departure.read(),
                            }));
                        }
                    },
                    if state.submitting { "Working…" } else { "Set calendar price" }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[cfg(test)]
mod document_bill_tests {
    use super::*;

    fn doc(kind: &str, snapshot_json: &str) -> Document {
        Document {
            id: "doc1".to_owned(),
            property_id: "prop1".to_owned(),
            guest_account_id: "ga1".to_owned(),
            kind: kind.to_owned(),
            finance_id: None,
            snapshot_json: snapshot_json.to_owned(),
            created_at: 1767225600000,
        }
    }

    fn snapshot(entries: &str, amount: i64) -> String {
        format!(
            "{{\"property\":{{\"name\":\"Riverside\",\"currency\":\"THB\"}},\"guest\":{{\"name\":\"Ana\",\"email\":\"ana@example.test\",\"phone\":\"081\"}},\"guestAccount\":{{\"name\":\"Ana — room 101\",\"due\":2500}},\"amount\":{amount},\"businessDate\":\"2026-01-01\",\"entries\":[{entries}]}}"
        )
    }

    #[test]
    fn invoice_bill_keeps_only_bill_entries() {
        let entries = concat!(
            "{\"id\":\"e1\",\"data\":{\"date\":\"2026-01-01\",\"description\":\"Room\",\"kind\":\"charge\",\"guestAccountId\":\"ga1\",\"net\":10000,\"service\":1000,\"tax\":700,\"total\":11700}},",
            "{\"id\":\"e2\",\"data\":{\"date\":\"2026-01-01\",\"description\":\"Card\",\"kind\":\"payment\",\"guestAccountId\":\"ga1\",\"net\":5000,\"service\":0,\"tax\":0,\"total\":5000}}"
        );
        let bill = document_bill(&doc("invoice", &snapshot(entries, 11700))).expect("bill");
        assert_eq!(bill.title, "Invoice / expense summary");
        assert_eq!(bill.property_name, "Riverside");
        assert_eq!(bill.guest_name, "Ana");
        assert_eq!(bill.guest_contact, "ana@example.test · 081");
        assert_eq!(bill.account_name, "Ana — room 101");
        assert_eq!(bill.total_minor, 11700);
        assert_eq!(bill.due_minor, Some(2500));
        assert_eq!(bill.entries.len(), 1);
        assert_eq!(bill.entries[0].id, "e1");
        let row = bill_entry_row(&bill.entries[0]);
        assert_eq!(row.title, "Room");
        assert!(row.sub.contains("Net 100.00 THB"), "{}", row.sub);
        assert!(row.sub.contains("Service 10.00 THB"), "{}", row.sub);
        assert!(row.sub.contains("Tax 7.00 THB"), "{}", row.sub);
        assert_eq!(row.amount, "117.00 THB");
    }

    #[test]
    fn receipt_bill_keeps_every_entry() {
        let entries = "{\"id\":\"e1\",\"data\":{\"date\":\"2026-01-01\",\"description\":\"Card\",\"kind\":\"payment\",\"guestAccountId\":\"ga1\",\"net\":5000,\"service\":0,\"tax\":0,\"total\":5000}}";
        let bill = document_bill(&doc("receipt", &snapshot(entries, 5000))).expect("bill");
        assert_eq!(bill.title, "Receipt");
        assert_eq!(bill.entries.len(), 1);
    }

    #[test]
    fn receipt_payment_entry_without_components_keeps_total() {
        let entries = "{\"id\":\"e1\",\"data\":{\"date\":\"2026-01-01\",\"description\":\"Room payment\",\"kind\":\"payment\",\"guestAccountId\":\"ga1\",\"net\":0,\"service\":0,\"tax\":0,\"total\":5000}}";
        let bill = document_bill(&doc("receipt", &snapshot(entries, 5000))).expect("bill");
        assert_eq!(bill.title, "Receipt");
        assert_eq!(bill.total_minor, 5000);
        assert_eq!(bill.entries.len(), 1);
        assert_eq!(bill.entries[0].total_minor, 5000);
        assert_eq!(bill.entries[0].net_minor, 0);
        assert_eq!(bill_entry_row(&bill.entries[0]).amount, "50.00 THB");
        let refund = "{\"id\":\"e2\",\"data\":{\"date\":\"2026-01-01\",\"description\":\"Guest left early\",\"kind\":\"refund\",\"guestAccountId\":\"ga1\",\"net\":0,\"service\":0,\"tax\":0,\"total\":-5000}}";
        let bill = document_bill(&doc("refund", &snapshot(refund, 5000))).expect("bill");
        assert_eq!(bill.entries[0].total_minor, -5000);
    }

    #[test]
    fn malformed_snapshots_yield_no_bill() {
        assert!(document_bill(&doc("receipt", "{\"total\":1500}")).is_none());
        assert!(document_bill(&doc("receipt", "not json")).is_none());
        let bad_total = "{\"id\":\"e1\",\"data\":{\"date\":\"2026-01-01\",\"description\":\"Room\",\"kind\":\"charge\",\"guestAccountId\":\"ga1\",\"net\":10000,\"service\":1000,\"tax\":700,\"total\":99999}}";
        assert!(document_bill(&doc("invoice", &snapshot(bad_total, 11700))).is_none());
        let bad_due = "{\"property\":{\"name\":\"Riverside\",\"currency\":\"THB\"},\"guest\":{\"name\":\"Ana\"},\"guestAccount\":{\"name\":\"Ana\",\"due\":\"2500\"},\"amount\":100,\"businessDate\":\"2026-01-01\",\"entries\":[]}";
        assert!(document_bill(&doc("receipt", bad_due)).is_none());
    }

    #[test]
    fn titles_fall_back_to_kind() {
        assert_eq!(document_title("credit_note"), "Credit note");
        assert_eq!(document_title("opening"), "Opening balance evidence");
        assert_eq!(document_title("other_kind"), "other_kind");
    }

    #[test]
    fn pinned_document_rejects_foreign_reply() {
        let kept = pinned_document("doc1", doc("receipt", "{}")).expect("pinned");
        assert_eq!(kept.id, "doc1");
        let mut foreign = doc("receipt", "{}");
        foreign.id = "doc-other".to_owned();
        let err = pinned_document("doc1", foreign).expect_err("foreign id");
        assert_eq!(
            err,
            PmsError::Unavailable("mismatched document id in PMS response".to_owned())
        );
        assert!(retryable(&err));
        assert!(pinned_document("", doc("receipt", "{}")).is_err());
    }

    fn summary(id: &str, property_id: &str, kind: &str) -> DocumentSummary {
        DocumentSummary {
            id: id.to_owned(),
            property_id: property_id.to_owned(),
            guest_account_id: "ga1".to_owned(),
            kind: kind.to_owned(),
            created_at: 1767225600000,
        }
    }

    #[test]
    fn document_index_rows_pick_and_scope() {
        let documents = vec![
            summary("doc1", "prop1", "receipt"),
            summary("doc2", "prop1", "invoice"),
        ];
        let rows = document_rows(&documents);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, "doc1");
        assert_eq!(rows[0].title, "Receipt");
        assert_eq!(rows[0].sub, "1767225600000 · ga1 · prop1");
        assert_eq!(rows[1].title, "Invoice / expense summary");
        assert_eq!(
            pick_document(&documents, "doc2"),
            Pick::Show("doc2".to_owned())
        );
        assert_eq!(
            pick_document(&documents, "doc9"),
            Pick::Missing("doc9".to_owned())
        );
        assert!(picked_document_summary("doc9", &documents).is_none());
        assert_eq!(
            picked_document_summary("doc1", &documents).map(|item| item.id.as_str()),
            Some("doc1")
        );
        let own = doc("receipt", "{}");
        assert!(document_in_scope(&documents[0], &own));
        let mut foreign_property = doc("receipt", "{}");
        foreign_property.property_id = "prop2".to_owned();
        assert!(!document_in_scope(&documents[0], &foreign_property));
        let mut foreign_id = doc("receipt", "{}");
        foreign_id.id = "doc2".to_owned();
        assert!(!document_in_scope(&documents[0], &foreign_id));
    }

    #[test]
    fn document_record_section_allows_only_overview() {
        assert!(document_record_section_ok(""));
        assert!(document_record_section_ok("overview"));
        assert!(!document_record_section_ok("history"));
        assert!(!document_record_section_ok("documents"));
        assert!(!document_record_section_ok("postings"));
        assert!(!document_record_section_ok("Overview"));
        assert!(!document_record_section_ok(" overview"));
        assert!(!document_record_section_ok("overview "));
    }

    #[test]
    fn document_record_denied_shows_access_denied_without_retry() {
        let denied: Result<(Option<Document>, Option<Vec<String>>), PmsError> =
            Err(PmsError::Forbidden);
        match view(Some(&denied)) {
            View::Fail(error) => {
                assert_eq!(*error, PmsError::Forbidden);
                assert_eq!(
                    error_line(error),
                    "Access denied — Your role cannot do this."
                );
                assert!(!retryable(error));
            }
            _ => panic!("denied document record must fail closed"),
        }
        let stale_denied: (Option<String>, Result<(Option<Document>, Option<Vec<String>>), PmsError>) =
            (Some("doc-other".to_owned()), Err(PmsError::Forbidden));
        assert!(stamped("doc1", Some(&stale_denied)).is_none());
    }

    #[test]
    fn snapshot_entry_resolves_any_retained_entry() {
        let entries = concat!(
            "{\"id\":\"e1\",\"data\":{\"date\":\"2026-01-01\",\"description\":\"Room\",\"kind\":\"charge\",\"guestAccountId\":\"ga1\",\"net\":10000,\"service\":1000,\"tax\":700,\"total\":11700}},",
            "{\"id\":\"e2\",\"data\":{\"date\":\"2026-01-01\",\"description\":\"Card\",\"kind\":\"payment\",\"guestAccountId\":\"ga1\",\"net\":5000,\"service\":0,\"tax\":0,\"total\":5000}}"
        );
        let invoice = doc("invoice", &snapshot(entries, 11700));
        let bill = document_bill(&invoice).expect("bill");
        assert_eq!(bill.entries.len(), 1);
        let payment = snapshot_entry(&invoice, "e2").expect("retained payment entry");
        assert_eq!(payment.id, "e2");
        assert_eq!(payment.kind, "payment");
        assert_eq!(payment.description, "Card");
        assert_eq!(payment.total_minor, 5000);
        assert_eq!(payment.currency, "THB");
        assert_eq!(bill_entry_row(&payment).amount, "50.00 THB");
        let charge = snapshot_entry(&invoice, "e1").expect("charge entry");
        assert_eq!(charge.net_minor, 10000);
        assert_eq!(charge.service_minor, 1000);
        assert_eq!(charge.tax_minor, 700);
        assert!(document_record_section_ok("overview"));
        assert!(!document_record_section_ok("history"));
    }

    #[test]
    fn snapshot_entry_missing_malformed_or_inconsistent_is_none() {
        let entries = "{\"id\":\"e1\",\"data\":{\"date\":\"2026-01-01\",\"description\":\"Room\",\"kind\":\"charge\",\"guestAccountId\":\"ga1\",\"net\":10000,\"service\":1000,\"tax\":700,\"total\":11700}}";
        let invoice = doc("invoice", &snapshot(entries, 11700));
        assert!(snapshot_entry(&invoice, "").is_none());
        assert!(snapshot_entry(&invoice, "e9").is_none());
        assert!(snapshot_entry(&doc("receipt", "not json"), "e1").is_none());
        assert!(snapshot_entry(&doc("receipt", "{\"entries\":[]}"), "e1").is_none());
        let bad_total = "{\"id\":\"e1\",\"data\":{\"date\":\"2026-01-01\",\"description\":\"Room\",\"kind\":\"charge\",\"guestAccountId\":\"ga1\",\"net\":10000,\"service\":1000,\"tax\":700,\"total\":99999}}";
        assert!(snapshot_entry(&doc("invoice", &snapshot(bad_total, 11700)), "e1").is_none());
        let no_kind = "{\"id\":\"e1\",\"data\":{\"date\":\"2026-01-01\",\"description\":\"Room\",\"guestAccountId\":\"ga1\",\"net\":100,\"service\":0,\"tax\":0,\"total\":100}}";
        assert!(snapshot_entry(&doc("receipt", &snapshot(no_kind, 100)), "e1").is_none());
        let no_property = format!("{{\"entries\":[{entries}]}}");
        assert!(snapshot_entry(&doc("receipt", &no_property), "e1").is_none());
        let blank_currency =
            format!("{{\\\"property\\\":{{\\\"currency\\\":\\\" \\\"}},\\\"entries\\\":[{entries}]}}");
        assert!(snapshot_entry(&doc("receipt", &blank_currency), "e1").is_none());
    }

    #[test]
    fn snapshot_entry_allowed_mirrors_server_permission_gate() {
        let perms = |list: &[&str]| list.iter().map(|item| item.to_string()).collect::<Vec<String>>();
        assert!(snapshot_entry_allowed(&perms(&["pms.read", "pms.cashier"])));
        assert!(snapshot_entry_allowed(&perms(&["finance.read", "pms.reports"])));
        assert!(snapshot_entry_allowed(&perms(&["pms.read", "pms.reports"])));
        assert!(snapshot_entry_allowed(&perms(&["finance.read", "pms.cashier"])));
        assert!(!snapshot_entry_allowed(&perms(&["pms.read"])));
        assert!(!snapshot_entry_allowed(&perms(&["finance.read"])));
        assert!(!snapshot_entry_allowed(&perms(&["pms.cashier"])));
        assert!(!snapshot_entry_allowed(&perms(&["pms.reports"])));
        assert!(!snapshot_entry_allowed(&perms(&[])));
        assert!(!snapshot_entry_allowed(&perms(&["pms.frontdesk", "pms.housekeeping"])));
    }

    #[test]
    fn snapshot_entry_denied_and_failure_retry_semantics() {
        let denied: Result<Option<Entry>, PmsError> = Err(PmsError::Forbidden);
        match view(Some(&denied)) {
            View::Fail(error) => {
                assert_eq!(*error, PmsError::Forbidden);
                assert_eq!(error_line(error), "Access denied — Your role cannot do this.");
                assert!(!retryable(error));
            }
            _ => panic!("denied snapshot entry must fail closed"),
        }
        let down: Result<Option<Entry>, PmsError> =
            Err(PmsError::Unavailable("down".to_owned()));
        match view(Some(&down)) {
            View::Fail(error) => assert!(retryable(error)),
            _ => panic!("unavailable snapshot entry must be retryable"),
        }
        let stale: (Option<String>, Result<Option<Entry>, PmsError>) =
            (Some("doc1\u{1f}e9".to_owned()), Err(PmsError::Forbidden));
        assert!(stamped("doc1\u{1f}e1", Some(&stale)).is_none());
    }
}

#[cfg(test)]
mod pending_submit_tests {
    use super::*;

    #[test]
    fn in_flight_held_intent_blocks_new_dispatch() {
        assert!(submit_in_flight(true, None));
        assert!(submit_in_flight(true, Some(&Ok(None))));
        assert!(!submit_in_flight(
            true,
            Some(&Ok(Some(serde_json::Value::Null)))
        ));
        assert!(!submit_in_flight(
            true,
            Some(&Err(PmsError::Unavailable("down".to_owned())))
        ));
        assert!(!submit_in_flight(false, None));
        assert!(!submit_in_flight(false, Some(&Ok(None))));
    }

    #[test]
    fn stale_picked_completion_rejected_data_error_and_none() {
        let found: (Option<String>, Result<Option<String>, PmsError>) =
            (Some("a".to_owned()), Ok(Some("old".to_owned())));
        let failed: (Option<String>, Result<Option<String>, PmsError>) =
            (Some("a".to_owned()), Err(PmsError::Forbidden));
        let missing: (Option<String>, Result<Option<String>, PmsError>) =
            (Some("a".to_owned()), Ok(None));
        assert!(fresh_record(Some("b"), Some(&found)).is_none());
        assert!(fresh_record(Some("b"), Some(&failed)).is_none());
        assert!(fresh_record(Some("b"), Some(&missing)).is_none());
        assert_eq!(fresh_record(Some("a"), Some(&found)), Some(&found.1));
        assert!(fresh_record(Some("a"), Some(&failed)).is_some());
        assert!(fresh_record(Some("a"), Some(&missing)).is_some());
        assert!(fresh_record(Some(""), Some(&found)).is_none());
        assert!(fresh_record(None, Some(&found)).is_none());
        assert!(
            fresh_record(
                Some("a"),
                None::<&(Option<String>, Result<Option<String>, PmsError>)>
            )
            .is_none()
        );
    }
}

#[cfg(test)]
mod refund_record_tests {
    use super::*;

    fn refund(id: &str) -> Refund {
        Refund {
            id: id.to_owned(),
            guest_account_id: "ga1".to_owned(),
            amount_minor: 300,
            pocket: "advance".to_owned(),
            reason: "Guest left early".to_owned(),
            state: "requested".to_owned(),
            requested_by: "u2".to_owned(),
            approved_by: String::new(),
        }
    }

    #[test]
    fn picked_refund_rejects_wrong_and_empty_records() {
        let refunds = vec![refund("rf1"), refund("rf2")];
        assert_eq!(
            find_refund(&refunds, "rf2").map(|item| item.id.as_str()),
            Some("rf2")
        );
        assert!(find_refund(&refunds, "rf9").is_none());
        assert_eq!(
            picked_refund("rf1", find_refund(&refunds, "rf1")).map(|item| item.id.as_str()),
            Some("rf1")
        );
        assert!(picked_refund("rf9", find_refund(&refunds, "rf1")).is_none());
        assert!(picked_refund("", find_refund(&refunds, "rf1")).is_none());
    }

    fn counter(id: &str) -> CounterRefund {
        CounterRefund {
            id: id.to_owned(),
            property_id: "prop1".to_owned(),
            guest_account_id: "ga1".to_owned(),
            amount_minor: 1200,
            refund_amount_minor: None,
            refund_state: "requested".to_owned(),
            last_error: None,
            refund_reason: None,
            payer_email: None,
        }
    }

    #[test]
    fn refund_record_section_allows_only_overview() {
        assert!(refund_record_section_ok(""));
        assert!(refund_record_section_ok("overview"));
        assert!(!refund_record_section_ok("history"));
        assert!(!refund_record_section_ok("evidence"));
        assert!(!refund_record_section_ok("Overview"));
    }

    #[test]
    fn picked_counter_refund_pins_id() {
        assert_eq!(
            picked_counter_refund("cf1", Some(counter("cf1"))).map(|item| item.id),
            Some("cf1".to_owned())
        );
        assert!(picked_counter_refund("cf9", Some(counter("cf1"))).is_none());
        assert!(picked_counter_refund("", Some(counter("cf1"))).is_none());
        assert!(picked_counter_refund("cf1", None).is_none());
    }

    #[test]
    fn counter_refund_amount_and_reason_fallbacks() {
        let mut item = counter("cf1");
        assert_eq!(counter_refund_amount(&item), 1200);
        item.refund_amount_minor = Some(900);
        assert_eq!(counter_refund_amount(&item), 900);
        assert_eq!(counter_refund_reason(&item), "—");
        item.refund_reason = Some("  ".to_owned());
        assert_eq!(counter_refund_reason(&item), "—");
        item.refund_reason = Some("Duplicate charge".to_owned());
        assert_eq!(counter_refund_reason(&item), "Duplicate charge");
    }

    #[test]
    fn counter_refund_miss_maps_invalid_and_parse_errors() {
        assert!(is_counter_refund_miss(&PmsError::Invalid("missing".to_owned())));
        assert!(is_counter_refund_miss(&PmsError::Unavailable(
            "booking refund is not a counter refund".to_owned()
        )));
        assert!(is_counter_refund_miss(&PmsError::Unavailable(
            "malformed counter refund in PMS response".to_owned()
        )));
        assert!(is_counter_refund_miss(&PmsError::Unavailable(
            "missing id in PMS response".to_owned()
        )));
        assert!(!is_counter_refund_miss(&PmsError::Forbidden));
        assert!(!is_counter_refund_miss(&PmsError::Unauthorized));
        assert!(!is_counter_refund_miss(&PmsError::NotFound));
        assert!(!is_counter_refund_miss(&PmsError::Unavailable("down".to_owned())));
    }

    #[test]
    fn refund_record_fallback_recovers_counter_and_preserves_list_failure() {
        let down = PmsError::Unavailable("down".to_owned());
        assert_eq!(
            refund_record_counter_fallback("cf1", Some(down.clone()), Ok(Some(counter("cf1"))))
                .map(|found| found.map(|item| item.id)),
            Ok(Some("cf1".to_owned()))
        );
        assert_eq!(
            refund_record_counter_fallback("cf1", Some(down.clone()), Ok(None)),
            Err(down.clone())
        );
        assert_eq!(
            refund_record_counter_fallback("cf1", Some(down.clone()), Ok(Some(counter("cf9")))),
            Err(down.clone())
        );
        assert_eq!(
            refund_record_counter_fallback(
                "cf1",
                Some(down.clone()),
                Err(PmsError::Invalid("missing".to_owned()))
            ),
            Err(down.clone())
        );
        assert_eq!(
            refund_record_counter_fallback("cf1", Some(down), Err(PmsError::Forbidden)),
            Err(PmsError::Forbidden)
        );
        assert_eq!(
            refund_record_counter_fallback("cf1", None, Err(PmsError::Forbidden)),
            Err(PmsError::Forbidden)
        );
        assert_eq!(
            refund_record_counter_fallback("cf1", None, Err(PmsError::NotFound)),
            Ok(None)
        );
        assert_eq!(
            refund_record_counter_fallback(
                "cf1",
                Some(PmsError::Forbidden),
                Err(PmsError::Unavailable("down".to_owned()))
            ),
            Err(PmsError::Forbidden)
        );
        assert_eq!(
            refund_record_counter_fallback(
                "cf1",
                Some(PmsError::Unauthorized),
                Err(PmsError::Unavailable("down".to_owned()))
            ),
            Err(PmsError::Unauthorized)
        );
        assert_eq!(
            refund_record_counter_fallback("cf1", None, Ok(Some(counter("cf9")))),
            Ok(None)
        );
        assert_eq!(
            refund_record_counter_fallback("cf1", None, Ok(None)),
            Ok(None)
        );
    }

    #[test]
    fn refund_record_action_gates_decide_and_pay() {
        assert_eq!(refund_record_action("requested"), RefundAction::Decide);
        assert_eq!(refund_record_action("approved"), RefundAction::Pay);
        assert_eq!(refund_record_action("paid"), RefundAction::None);
        assert_eq!(refund_record_action("rejected"), RefundAction::None);
        assert_eq!(refund_record_action(""), RefundAction::None);
    }
}

#[cfg(test)]
mod hotel_setup_record_tests {
    use super::*;

    fn summary(id: &str) -> PropertySummary {
        PropertySummary {
            id: id.to_owned(),
            name: "Seaside Hotel".to_owned(),
            branch_id: "b1".to_owned(),
            state: "setup".to_owned(),
            business_date: "2026-01-01".to_owned(),
        }
    }

    fn property(id: &str) -> PropertySettings {
        PropertySettings {
            id: id.to_owned(),
            branch_id: "b1".to_owned(),
            name: "Seaside Hotel".to_owned(),
            business_date: "2026-01-01".to_owned(),
            state: "setup".to_owned(),
            version: 3,
            country: "TH".to_owned(),
            currency: "THB".to_owned(),
            timezone: "Asia/Bangkok".to_owned(),
            check_in: "14:00".to_owned(),
            check_out: "12:00".to_owned(),
            cancellation_policy: "Free cancellation".to_owned(),
            chart_id: "chart1".to_owned(),
            accounts: Vec::new(),
            tax_bps: 700,
            service_bps: 1000,
            tax_inclusive: false,
            advance_tax: true,
            prepared_by: "preparer1".to_owned(),
            approved_by: None,
            booking_fees_prepared: false,
            booking_fees_prepared_by: String::new(),
            online_prepared: false,
            online_prepared_by: String::new(),
        }
    }

    fn page(properties: Vec<PropertySummary>, property: Option<PropertySettings>) -> SettingsPage {
        SettingsPage {
            properties,
            property,
            room_types: Vec::new(),
            rooms: Vec::new(),
            rates: Vec::new(),
            readiness: Vec::new(),
            booking_readiness: BookingReadiness {
                email: false,
                accounting: false,
                online_accounting: false,
                fees: false,
                connect: false,
            },
            can_manage_setup: false,
            permissions: Vec::new(),
            user_id: "u1".to_owned(),
            default_date: "2026-01-01".to_owned(),
        }
    }

    #[test]
    fn picked_hotel_rejects_wrong_and_empty_records() {
        let properties = vec![summary("prop1"), summary("prop2")];
        assert_eq!(
            find_property_summary(&properties, "prop2").map(|item| item.id.as_str()),
            Some("prop2")
        );
        assert!(find_property_summary(&properties, "prop9").is_none());
        assert_eq!(
            picked_property_summary("prop1", &properties).map(|item| item.id.as_str()),
            Some("prop1")
        );
        assert!(picked_property_summary("prop9", &properties).is_none());
        assert!(picked_property_summary("", &properties).is_none());
        let own = property("prop1");
        assert_eq!(
            picked_property("prop1", Some(&own)).map(|item| item.id.as_str()),
            Some("prop1")
        );
        assert!(picked_property("prop9", Some(&own)).is_none());
        assert!(picked_property("", Some(&own)).is_none());
        assert!(property_in_scope(&properties[0], &own));
        assert!(!property_in_scope(&properties[1], &own));
    }

    #[test]
    fn pinned_hotel_rejects_foreign_reply() {
        let kept = pinned_property("prop1", property("prop1")).expect("pinned");
        assert_eq!(kept.id, "prop1");
        let err = pinned_property("prop1", property("prop2")).expect_err("foreign id");
        assert_eq!(
            err,
            PmsError::Unavailable("mismatched hotel id in PMS response".to_owned())
        );
        assert!(retryable(&err));
        assert!(pinned_property("", property("prop1")).is_err());
    }

    #[test]
    fn scoped_hotel_requires_owner_summary_and_pinned_detail() {
        let own = page(vec![summary("prop1")], Some(property("prop1")));
        assert_eq!(
            scoped_property("prop1", &own).expect("scoped").map(|item| item.id),
            Some("prop1".to_owned())
        );
        let foreign_list = page(vec![summary("prop2")], Some(property("prop1")));
        assert!(scoped_property("prop1", &foreign_list)
            .expect("scoped")
            .is_none());
        let no_list = page(Vec::new(), Some(property("prop1")));
        assert!(scoped_property("prop1", &no_list)
            .expect("scoped")
            .is_some());
        let missing = page(vec![summary("prop1")], None);
        assert!(scoped_property("prop1", &missing).expect("scoped").is_none());
        assert!(scoped_property("", &own).expect("scoped").is_none());
        let foreign_detail = page(vec![summary("prop1"), summary("prop2")], Some(property("prop2")));
        assert!(scoped_property("prop1", &foreign_detail).is_err());
    }

    #[test]
    fn hotel_setup_record_section_allows_only_overview() {
        assert!(hotel_setup_section_ok(""));
        assert!(hotel_setup_section_ok("overview"));
        assert!(!hotel_setup_section_ok("history"));
        assert!(!hotel_setup_section_ok("settings"));
        assert!(!hotel_setup_section_ok("Overview"));
        assert!(!hotel_setup_section_ok(" overview"));
        assert!(!hotel_setup_section_ok("overview "));
    }

    #[test]
    fn late_hotel_completion_is_not_fresh_but_fresh_denied_is_kept() {
        let done: (Option<String>, Result<Option<PropertySettings>, PmsError>) =
            (Some("prop2".to_owned()), Ok(Some(property("prop2"))));
        assert!(fresh_record(Some("prop1"), Some(&done)).is_none());
        assert!(fresh_record(Some(""), Some(&done)).is_none());
        assert!(fresh_record(None, Some(&done)).is_none());
        assert_eq!(
            fresh_record(Some("prop2"), Some(&done)).map(|value| value
                .as_ref()
                .expect("record")
                .as_ref()
                .expect("hotel")
                .id
                .as_str()),
            Some("prop2")
        );
        let denied: (Option<String>, Result<Option<PropertySettings>, PmsError>) =
            (Some("prop1".to_owned()), Err(PmsError::Forbidden));
        let stale_denied: (Option<String>, Result<Option<PropertySettings>, PmsError>) =
            (Some("prop2".to_owned()), Err(PmsError::Forbidden));
        assert!(fresh_record(Some("prop1"), Some(&stale_denied)).is_none());
        assert_eq!(fresh_record(Some("prop1"), Some(&denied)), Some(&denied.1));
        assert_eq!(
            error_line(&PmsError::Forbidden),
            "Access denied — Your role cannot do this."
        );
        assert!(!retryable(&PmsError::Forbidden));
    }
}

#[cfg(test)]
mod guest_account_record_tests {
    use super::*;

    fn detail(id: &str) -> GuestAccountDetail {
        GuestAccountDetail {
            account: GuestAccount {
                id: id.to_owned(),
                name: "Ana".to_owned(),
                guest_id: "g1".to_owned(),
                reservation_id: String::new(),
                state: "open".to_owned(),
                due_minor: Some(2500),
                advance_minor: None,
                deposit_minor: None,
                currency: "THB".to_owned(),
            },
            entries: Vec::new(),
        }
    }

    #[test]
    fn pinned_guest_account_rejects_foreign_reply() {
        let kept = pinned_guest_account("ga1", detail("ga1")).expect("pinned");
        assert_eq!(kept.account.id, "ga1");
        let err = pinned_guest_account("ga1", detail("ga2")).expect_err("foreign id");
        assert_eq!(
            err,
            PmsError::Unavailable("mismatched guest account id in PMS response".to_owned())
        );
        assert!(retryable(&err));
        assert!(pinned_guest_account("", detail("ga1")).is_err());
    }

    #[test]
    fn guest_account_record_section_allows_only_overview() {
        assert!(!guest_account_section_ok(""));
        assert!(guest_account_section_ok("overview"));
        assert!(!guest_account_section_ok("history"));
        assert!(!guest_account_section_ok("entries"));
        assert!(!guest_account_section_ok("Overview"));
        assert!(!guest_account_section_ok(" overview"));
        assert!(!guest_account_section_ok("overview "));
    }

    #[test]
    fn guest_account_record_target_maps_legacy_kinds() {
        assert_eq!(
            guest_account_record_target("pms_record"),
            Some(GuestAccountRecordTarget::Account)
        );
        assert_eq!(
            guest_account_record_target("pms_entry"),
            Some(GuestAccountRecordTarget::Entry)
        );
        assert_eq!(
            guest_account_record_target("pms_hotel_record"),
            Some(GuestAccountRecordTarget::HotelRecord)
        );
        assert_eq!(
            guest_account_record_target("pms_hotel_sources"),
            Some(GuestAccountRecordTarget::HotelSources)
        );
        assert_eq!(guest_account_record_target(""), None);
        assert_eq!(guest_account_record_target(" pms_hotel_sources"), None);
        assert_eq!(guest_account_record_target("pms_hotel_sources "), None);
        assert_eq!(guest_account_record_target("PMS_RECORD"), None);
        assert_eq!(guest_account_record_target("bogus"), None);
        assert_eq!(
            guest_account_record_labels("pms_entry"),
            ("Guest account entry", "Entry not found")
        );
        assert_eq!(
            guest_account_record_labels("pms_hotel_record"),
            ("Hotel setup", "Hotel not found")
        );
        assert_eq!(
            guest_account_record_labels("pms_record"),
            ("Guest account", "Guest account not found")
        );
        assert_eq!(
            guest_account_record_labels("pms_hotel_sources"),
            ("Hotel sources", "Hotel sources not found")
        );
        assert_eq!(
            guest_account_record_labels("bogus"),
            ("Guest account", "Guest account not found")
        );
    }

    #[test]
    fn late_guest_account_completion_is_not_fresh() {
        let done: (Option<String>, Result<Option<GuestAccountDetail>, PmsError>) =
            (Some("ga2".to_owned()), Ok(Some(detail("ga2"))));
        assert!(fresh_record(Some("ga1"), Some(&done)).is_none());
        assert!(fresh_record(Some(""), Some(&done)).is_none());
        assert!(fresh_record(None, Some(&done)).is_none());
        assert_eq!(
            fresh_record(Some("ga2"), Some(&done)).map(|value| value
                .as_ref()
                .expect("record")
                .as_ref()
                .expect("detail")
                .account
                .id
                .as_str()),
            Some("ga2")
        );
    }
}

#[cfg(test)]
mod front_access_tests {
    use super::*;

    fn choice(id: &str, label: &str, holding: &str, slug: &str) -> FrontCompanyChoice {
        FrontCompanyChoice {
            id: id.to_owned(),
            label: label.to_owned(),
            holding: holding.to_owned(),
            slug: slug.to_owned(),
        }
    }

    #[test]
    fn visible_path_encodes_segments() {
        assert_eq!(front_visible_path("acme", "north"), "/acme/north");
        assert_eq!(
            front_visible_path("acme co", "north/star"),
            "/acme%20co/north%2Fstar"
        );
        assert_eq!(
            front_company_href(&choice("company:acme:north", "North", "acme", "north")),
            "/acme/north"
        );
    }

    #[test]
    fn remembered_requires_three_parts_and_location_match() {
        let north = choice("company:acme:north", "North", "acme", "north");
        let choices = vec![north];
        assert!(front_remembered_allowed(
            "/acme/north/branches/main/",
            &choices,
            &["branches/main"]
        ));
        assert!(!front_remembered_allowed(
            "/acme/north",
            &choices,
            &["branches/main"]
        ));
        assert!(!front_remembered_allowed(
            "/acme/north/holding/",
            &choices,
            &["branches/main"]
        ));
        assert!(!front_remembered_allowed(
            "/acme/north/branches/main/",
            &choices,
            &[]
        ));
        assert!(!front_remembered_allowed(
            "/acme/south/branches/main/",
            &choices,
            &["branches/main"]
        ));
        assert!(!front_remembered_allowed(
            "/acme/northstar/branches/main/",
            &choices,
            &["branches/main"]
        ));
        assert!(!front_remembered_allowed(
            "/acme/north/branches/main/",
            &[],
            &["branches/main"]
        ));
    }

    #[test]
    fn decision_remembered_then_single_then_picker_then_denied() {
        let north = choice("company:acme:north", "North", "acme", "north");
        let south = choice("company:acme:south", "South", "acme", "south");
        assert_eq!(
            front_access_decision(
                vec![north.clone(), south.clone()],
                Some("/acme/north/branches/main/".to_owned()),
                &["branches/main"],
                false
            ),
            FrontAccess::Redirect("/acme/north/branches/main/".to_owned())
        );
        assert_eq!(
            front_access_decision(
                vec![north.clone(), south.clone()],
                Some("/acme/north/branches/main/".to_owned()),
                &["branches/main"],
                true
            ),
            FrontAccess::Picker(vec![north.clone(), south.clone()])
        );
        assert_eq!(
            front_access_decision(
                vec![north.clone()],
                Some("/acme/south/branches/main/".to_owned()),
                &["branches/main"],
                false
            ),
            FrontAccess::Redirect("/acme/north".to_owned())
        );
        assert_eq!(
            front_access_decision(
                vec![
                    north.clone(),
                    choice("company:acme:east", "East", "acme", "east")
                ],
                Some("/acme/south/branches/main/".to_owned()),
                &["branches/main"],
                false
            ),
            FrontAccess::Picker(vec![
                north.clone(),
                choice("company:acme:east", "East", "acme", "east")
            ])
        );
        assert_eq!(
            front_access_decision(vec![north.clone()], None, &[], false),
            FrontAccess::Redirect("/acme/north".to_owned())
        );
        assert_eq!(
            front_access_decision(Vec::new(), None, &[], false),
            FrontAccess::Denied
        );
        assert_eq!(
            FRONT_NO_LOCATION_TEXT,
            "No available locations for this account. Contact your company administrator."
        );
    }

    #[test]
    fn pick_and_authorized_scope_reject_foreign_company() {
        let choices = vec![
            choice("company:acme:north", "North", "acme", "north"),
            choice("company:acme:south", "South", "acme", "south"),
        ];
        assert_eq!(
            pick_front_company(&choices, "company:acme:south"),
            Pick::Show("company:acme:south".to_owned())
        );
        assert_eq!(
            pick_front_company(&choices, "company:acme:other"),
            Pick::Missing("company:acme:other".to_owned())
        );
        assert_eq!(
            authorized_front_companies(&choices, &["company:acme:north".to_owned()])
                .iter()
                .map(|choice| choice.id.as_str())
                .collect::<Vec<&str>>(),
            vec!["company:acme:north"]
        );
        assert!(authorized_front_companies(&choices, &[]).is_empty());
    }

    #[test]
    fn quick_items_default_first_six_and_pinned_order() {
        let choices: Vec<FrontCompanyChoice> = (0..8)
            .map(|index| {
                choice(
                    &format!("company:acme:c{index}"),
                    &format!("Company {index}"),
                    "acme",
                    &format!("c{index}"),
                )
            })
            .collect();
        let items = front_company_items(&choices);
        assert_eq!(items.len(), 8);
        assert_eq!(
            items[0],
            FrontQuickItem {
                id: "company:acme:c0".to_owned(),
                title: "Company 0".to_owned(),
                href: "/acme/c0".to_owned(),
            }
        );
        assert_eq!(
            front_quick_visible(&choices, None)
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<&str>>(),
            vec![
                "company:acme:c0",
                "company:acme:c1",
                "company:acme:c2",
                "company:acme:c3",
                "company:acme:c4",
                "company:acme:c5",
            ]
        );
        assert_eq!(
            front_quick_visible(
                &choices,
                Some(&[
                    "company:acme:c7".to_owned(),
                    "company:acme:other".to_owned(),
                    "company:acme:c2".to_owned(),
                ])
            )
            .iter()
            .map(|item| item.id.as_str())
            .collect::<Vec<&str>>(),
            vec!["company:acme:c7", "company:acme:c2"]
        );
        assert!(front_quick_visible(&choices, Some(&[])).is_empty());
        assert_eq!(
            front_quick_visible(
                &choices,
                Some(
                    &choices
                        .iter()
                        .map(|choice| choice.id.clone())
                        .collect::<Vec<String>>()
                )
            )
            .len(),
            6
        );
        assert!(front_company_items(&[]).is_empty());
        assert!(front_quick_visible(&[], None).is_empty());
    }

    #[test]
    fn unsupported_sections_have_explicit_denial_text() {
        assert_eq!(
            FRONT_CUSTOMIZE_DENIED_TEXT,
            "Customizing shortcuts is not available in this front. Saved shortcut preferences are not supported here."
        );
        assert_eq!(
            FRONT_ERP_DENIED_TEXT,
            "Back to ERP is not available from this front."
        );
    }

    #[test]
    fn holding_notifications_show_only_for_assigned_pms_actor() {
        let north = choice("company:acme:north", "North", "acme", "north");
        let choices = vec![north.clone()];
        assert_eq!(
            front_notifications_decision("pms", "acme", "north", &choices, &["holding"], None),
            FrontNotifications::Show {
                back_href: "/acme/north/holding/".to_owned(),
                inbox_href: "/holdings/acme/inbox?tab=updates".to_owned(),
            }
        );
        assert_eq!(
            front_notifications_decision(
                "pms",
                "acme",
                "north",
                &choices,
                &["branches/main"],
                None
            ),
            FrontNotifications::Show {
                back_href: "/acme/north/branches/main/".to_owned(),
                inbox_href: "/holdings/acme/inbox?tab=updates".to_owned(),
            }
        );
        assert_eq!(
            FRONT_PUSH_DENIED_TEXT,
            "Push notification settings are not available in this front. Open the ERPX Inbox to read the details."
        );
    }

    #[test]
    fn front_notification_lines_report_devices_preferences_and_quiet_hours() {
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
    fn holding_notifications_denied_state_never_shows_settings() {
        let north = choice("company:acme:north", "North", "acme", "north");
        let south = choice("company:acme:south", "South", "acme", "south");
        let choices = vec![north.clone(), south.clone()];
        assert_eq!(
            front_notifications_decision(
                "pms",
                "acme",
                "north",
                &choices,
                &["branches/main"],
                Some(&PmsError::Forbidden)
            ),
            FrontNotifications::Picker(vec![north.clone(), south.clone()])
        );
        assert_eq!(
            front_notifications_decision(
                "pms",
                "acme",
                "north",
                &choices,
                &["holding"],
                Some(&PmsError::Forbidden)
            ),
            FrontNotifications::Picker(vec![north.clone(), south.clone()])
        );
        assert_eq!(
            front_notifications_decision(
                "pms",
                "acme",
                "north",
                &choices,
                &["branches/main"],
                Some(&PmsError::NotFound)
            ),
            FrontNotifications::NotFound
        );
        assert_eq!(
            front_notifications_decision(
                "pms",
                "acme",
                "north",
                &choices,
                &["branches/main"],
                Some(&PmsError::Unavailable("down".to_owned()))
            ),
            FrontNotifications::Failed(PmsError::Unavailable("down".to_owned()))
        );
        assert_eq!(
            front_notifications_decision("pms", "acme", "north", &[], &[], None),
            FrontNotifications::Denied
        );
        assert_eq!(
            front_notifications_decision(
                "pms",
                "acme",
                "north",
                &[],
                &[],
                Some(&PmsError::Forbidden)
            ),
            FrontNotifications::Denied
        );
        assert_eq!(
            front_notifications_decision(
                "pms",
                "acme",
                "north",
                &[],
                &["branches/main"],
                Some(&PmsError::Unavailable("down".to_owned()))
            ),
            FrontNotifications::Failed(PmsError::Unavailable("down".to_owned()))
        );
        assert_eq!(
            front_notifications_decision(
                "pms",
                "other",
                "north",
                &choices,
                &["holding"],
                Some(&PmsError::Unavailable("down".to_owned()))
            ),
            FrontNotifications::Failed(PmsError::Unavailable("down".to_owned()))
        );
        for location in ["/", ".", "..", "branches/..", "../branches/main"] {
            assert_eq!(
                front_notifications_decision("pms", "acme", "north", &choices, &[location], None),
                FrontNotifications::Picker(vec![north.clone(), south.clone()])
            );
        }
        assert_eq!(
            front_notifications_decision(
                "pms",
                "acme",
                "north",
                &choices,
                &["..", "branches/main"],
                None
            ),
            FrontNotifications::Show {
                back_href: "/acme/north/branches/main/".to_owned(),
                inbox_href: "/holdings/acme/inbox?tab=updates".to_owned(),
            }
        );
        assert_eq!(
            front_notifications_decision(
                "pms",
                "acme",
                "north",
                &[north.clone()],
                &[],
                None
            ),
            FrontNotifications::Picker(vec![north.clone()])
        );
        assert_eq!(
            front_notifications_decision(
                "pms",
                "acme",
                "north",
                &[north.clone()],
                &["  "],
                None
            ),
            FrontNotifications::Picker(vec![north])
        );
        assert_eq!(
            FRONT_NOTIFICATIONS_PICKER_TEXT,
            "Choose a company and location your account can access to open notification settings."
        );
    }

    #[test]
    fn holding_notifications_signin_and_not_found_precede_settings() {
        let north = choice("company:acme:north", "North", "acme", "north");
        let choices = vec![north];
        assert_eq!(
            front_notifications_decision(
                "pms",
                "acme",
                "north",
                &choices,
                &["holding"],
                Some(&PmsError::Unauthorized)
            ),
            FrontNotifications::SignIn
        );
        assert_eq!(
            front_notifications_decision(
                "pos",
                "acme",
                "north",
                &choices,
                &["holding"],
                Some(&PmsError::Unauthorized)
            ),
            FrontNotifications::NotFound
        );
        assert_eq!(
            front_notifications_decision("pms", "other", "north", &choices, &["holding"], None),
            FrontNotifications::NotFound
        );
        assert_eq!(
            front_notifications_decision("pms", "acme", "south", &choices, &["holding"], None),
            FrontNotifications::NotFound
        );
    }
}

#[cfg(test)]
mod shift_view_tests {
    use super::*;

    fn page(perms: &[&str], user_id: &str, items: Vec<Shift>) -> CashierPage {
        CashierPage {
            items,
            next_cursor: None,
            permissions: perms.iter().map(|perm| perm.to_string()).collect(),
            user_id: user_id.to_owned(),
            business_date: "2026-01-01".to_owned(),
            property_state: "open".to_owned(),
            currency: "THB".to_owned(),
            staff: Vec::new(),
        }
    }

    fn shift(user_id: &str, state: &str) -> Shift {
        Shift {
            id: "sh1".to_owned(),
            name: "Front till".to_owned(),
            user_id: user_id.to_owned(),
            date: "2026-01-01".to_owned(),
            state: state.to_owned(),
            opening_minor: 0,
            cash_minor: 0,
            counted_minor: 0,
            variance_minor: 0,
            handover: String::new(),
            reviewed_by: String::new(),
        }
    }

    #[test]
    fn shifts_visible_only_to_cashier_approver_or_auditor() {
        assert!(can_view_shifts(&page(&["pms.cashier"], "u1", vec![])));
        assert!(can_view_shifts(&page(&["pms.approve"], "u1", vec![])));
        assert!(can_view_shifts(&page(&["pms.audit"], "u1", vec![])));
        assert!(!can_view_shifts(&page(&["pms.frontdesk"], "u1", vec![])));
        assert!(!can_view_shifts(&page(&["pms.read"], "u1", vec![])));
        assert!(!can_view_shifts(&page(&[], "u1", vec![])));
    }

    #[test]
    fn view_gate_does_not_widen_shift_opening() {
        let own = page(&["pms.audit"], "u1", vec![shift("u2", "open")]);
        assert!(can_view_shifts(&own));
        assert!(!can_open_shift(&own));
        let cashier = page(&["pms.cashier"], "u1", vec![shift("u1", "open")]);
        assert!(!can_open_shift(&cashier));
        let fresh = page(&["pms.cashier"], "u1", vec![shift("u2", "open")]);
        assert!(can_open_shift(&fresh));
    }
}

#[cfg(test)]
mod pms_record_section_tests {
    use super::*;

    fn stay(id: &str) -> Stay {
        Stay {
            id: id.to_owned(),
            state: "in_house".to_owned(),
            guest_id: "g1".to_owned(),
            reservation_id: "res1".to_owned(),
            room_id: "room1".to_owned(),
            arrival: "2026-06-08".to_owned(),
            departure: "2026-06-12".to_owned(),
            adults: 2,
            total_minor: 500_000,
            currency: "THB".to_owned(),
            permissions: vec!["pms.frontdesk".to_owned()],
        }
    }

    #[test]
    fn pms_record_section_allows_only_overview() {
        assert!(pms_record_section_ok(""));
        assert!(pms_record_section_ok("overview"));
        assert!(!pms_record_section_ok("history"));
        assert!(!pms_record_section_ok("folio"));
        assert!(!pms_record_section_ok("Overview"));
        assert!(!pms_record_section_ok(" overview"));
        assert!(!pms_record_section_ok("overview "));
    }

    #[test]
    fn pms_history_stays_denied_and_pos_owned() {
        assert!(history_app_ok("pos"));
        for app in ["pms", "", "POS", "pos ", "erp", "history"] {
            assert!(!history_app_ok(app));
            assert!(pms_history_denied(app));
        }
        assert!(pms_history_denied("pos"));
        assert!(history_receipt_pos_owned("pos", "overview"));
        for (app, section) in [
            ("pms", "overview"),
            ("pos", "history"),
            ("pos", ""),
            ("pos", "Overview"),
            ("pos", " overview"),
            ("POS", "overview"),
            ("pos ", "overview"),
            ("", "overview"),
            ("erp", "overview"),
        ] {
            assert!(!history_receipt_pos_owned(app, section));
        }
        for app in ["pos", "pms", "", "POS", "pos "] {
            for section in ["overview", "history", ""] {
                assert!(pms_history_receipt_denied(app, section));
            }
        }
        assert!(!pms_record_section_ok("history"));
        assert!(!rooms_record_section_ok("history"));
        assert!(!guest_account_section_ok("history"));
        assert!(!document_record_section_ok("history"));
        assert!(!hotel_setup_section_ok("history"));
    }

    fn entry(id: &str) -> Entry {
        Entry {
            id: id.to_owned(),
            account_id: "a1".to_owned(),
            date: "2026-06-08".to_owned(),
            description: "Room charge".to_owned(),
            kind: "charge".to_owned(),
            reference: "r1".to_owned(),
            total_minor: 1070,
            net_minor: 1000,
            service_minor: 0,
            tax_minor: 70,
            method: "cash".to_owned(),
            original_id: String::new(),
            source_key: String::new(),
            currency: "THB".to_owned(),
        }
    }

    #[test]
    fn transferable_entries_exclude_opening() {
        let mut opening_charge = entry("e2");
        opening_charge.method = "opening".to_owned();
        let mut opening_transfer = entry("e3");
        opening_transfer.kind = "transfer".to_owned();
        opening_transfer.method = "opening".to_owned();
        let mut plain_transfer = entry("e4");
        plain_transfer.kind = "transfer".to_owned();
        let mut referencing = entry("e5");
        referencing.kind = "adjustment".to_owned();
        referencing.total_minor = -1070;
        referencing.original_id = "e1".to_owned();
        let entries = vec![
            entry("e1"),
            opening_charge,
            opening_transfer,
            plain_transfer,
            referencing,
        ];
        let kept = transferable_entries(&entries);
        assert_eq!(
            kept.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(),
            vec!["e4"]
        );
    }

    #[test]
    fn correctable_entries_exclude_reversed() {
        let mut reversal = entry("e3");
        reversal.kind = "adjustment".to_owned();
        reversal.total_minor = -1070;
        reversal.original_id = "e2".to_owned();
        let mut opening_charge = entry("e4");
        opening_charge.method = "opening".to_owned();
        let entries = vec![entry("e1"), entry("e2"), reversal, opening_charge];
        let kept = correctable_entries(&entries, &[]);
        assert_eq!(
            kept.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(),
            vec!["e1"]
        );
    }

    #[test]
    fn rooms_record_target_maps_only_typed_kinds() {
        assert_eq!(rooms_record_target("pms_record"), Some(RoomsRecordTarget::Room));
        assert_eq!(rooms_record_target("pms_entry"), Some(RoomsRecordTarget::Entry));
        assert_eq!(
            rooms_record_target("pms_hotel_sources"),
            Some(RoomsRecordTarget::HotelSources)
        );
        assert_eq!(rooms_record_target("pms_hotel_sources "), None);
        assert_eq!(rooms_record_target(" pms_hotel_sources"), None);
        assert_eq!(
            rooms_record_target("pms_hotel_record"),
            Some(RoomsRecordTarget::HotelRecord)
        );
        assert_eq!(rooms_record_target(""), None);
        assert_eq!(rooms_record_target("PMS_RECORD"), None);
        assert_eq!(rooms_record_target(" pms_record"), None);
    }

    #[test]
    fn rooms_hotel_record_requires_exact_overview_section() {
        assert!(rooms_record_section_ok("overview"));
        assert!(!rooms_record_section_ok(""));
        assert!(!rooms_record_section_ok("history"));
        assert!(!rooms_record_section_ok("Overview"));
        assert!(!rooms_record_section_ok(" overview"));
        assert!(!rooms_record_section_ok("overview "));
        assert_eq!(
            rooms_record_labels("pms_hotel_record"),
            ("Hotel setup", "Hotel not found")
        );
        assert_eq!(
            rooms_record_labels("pms_entry"),
            ("Guest account entry", "Entry not found")
        );
        assert_eq!(
            rooms_record_labels("pms_record"),
            ("Room", "Room not found")
        );
        assert_eq!(
            rooms_record_labels("pms_hotel_sources"),
            ("Hotel sources", "Hotel sources not found")
        );
    }

    #[test]
    fn pinned_entry_rejects_foreign_reply() {
        let kept = pinned_entry("e1", entry("e1")).expect("pinned");
        assert_eq!(kept.id, "e1");
        let err = pinned_entry("e1", entry("e2")).expect_err("foreign id");
        assert_eq!(
            err,
            PmsError::Unavailable("mismatched entry id in PMS response".to_owned())
        );
        assert!(retryable(&err));
        assert!(pinned_entry("", entry("e1")).is_err());
    }

    #[test]
    fn pinned_stay_rejects_foreign_reply() {
        let kept = pinned_stay("s1", stay("s1")).expect("pinned");
        assert_eq!(kept.id, "s1");
        let err = pinned_stay("s1", stay("s2")).expect_err("foreign id");
        assert_eq!(
            err,
            PmsError::Unavailable("mismatched stay id in PMS response".to_owned())
        );
        assert!(retryable(&err));
        assert!(pinned_stay("", stay("s1")).is_err());
    }

    fn task(id: &str) -> Task {
        Task {
            id: id.to_owned(),
            room_id: "r1".to_owned(),
            kind: "departure".to_owned(),
            date: "2026-06-08".to_owned(),
            state: "pending".to_owned(),
            priority: "urgent".to_owned(),
            assignee_id: "u2".to_owned(),
            checklist: vec!["Bathroom".to_owned()],
            checked: Vec::new(),
            notes: String::new(),
            completed_by: String::new(),
        }
    }

    fn housekeeping_page(perms: &[&str]) -> HousekeepingPage {
        HousekeepingPage {
            items: vec![task("t1")],
            next_cursor: None,
            rooms: Vec::new(),
            blocks: Vec::new(),
            staff: Vec::new(),
            permissions: perms.iter().map(|perm| perm.to_string()).collect(),
            user_id: "u1".to_owned(),
            business_date: "2026-01-01".to_owned(),
            property_state: "open".to_owned(),
        }
    }

    #[test]
    fn housekeeping_visible_only_with_housekeeping_or_inspect_permission() {
        assert!(can_view_housekeeping(&housekeeping_page(&["pms.housekeeping"])));
        assert!(can_view_housekeeping(&housekeeping_page(&["pms.inspect"])));
        assert!(can_view_housekeeping(&housekeeping_page(&[
            "pms.read",
            "pms.inspect"
        ])));
        assert!(!can_view_housekeeping(&housekeeping_page(&["pms.read"])));
        assert!(!can_view_housekeeping(&housekeeping_page(&["pms.maintenance"])));
        assert!(!can_view_housekeeping(&housekeeping_page(&["pms.frontdesk"])));
        assert!(!can_view_housekeeping(&housekeeping_page(&[])));
    }

    #[test]
    fn pinned_task_rejects_foreign_reply() {
        let kept = pinned_task("t1", task("t1")).expect("pinned");
        assert_eq!(kept.id, "t1");
        let err = pinned_task("t1", task("t2")).expect_err("foreign id");
        assert_eq!(
            err,
            PmsError::Unavailable("mismatched task id in PMS response".to_owned())
        );
        assert!(retryable(&err));
        assert!(pinned_task("", task("t1")).is_err());
    }

    #[test]
    fn housekeeping_record_target_maps_only_typed_kinds() {
        assert_eq!(
            housekeeping_record_target("pms_record"),
            Some(HousekeepingRecordTarget::Task)
        );
        assert_eq!(
            housekeeping_record_target("pms_entry"),
            Some(HousekeepingRecordTarget::Entry)
        );
        assert_eq!(
            housekeeping_record_target("pms_hotel_sources"),
            Some(HousekeepingRecordTarget::HotelSources)
        );
        assert_eq!(
            housekeeping_record_target("pms_hotel_record"),
            Some(HousekeepingRecordTarget::HotelRecord)
        );
        assert_eq!(housekeeping_record_target(""), None);
        assert_eq!(housekeeping_record_target("PMS_RECORD"), None);
        assert_eq!(housekeeping_record_target(" pms_record"), None);
    }

    #[test]
    fn housekeeping_record_requires_exact_overview_section() {
        assert!(housekeeping_record_section_ok("overview"));
        assert!(!housekeeping_record_section_ok(""));
        assert!(!housekeeping_record_section_ok("history"));
        assert!(!housekeeping_record_section_ok("Overview"));
        assert!(!housekeeping_record_section_ok(" overview"));
        assert!(!housekeeping_record_section_ok("overview "));
        assert_eq!(
            housekeeping_record_labels("pms_hotel_record"),
            ("Hotel setup", "Hotel not found")
        );
        assert_eq!(
            housekeeping_record_labels("pms_entry"),
            ("Guest account entry", "Entry not found")
        );
        assert_eq!(
            housekeeping_record_labels("pms_record"),
            ("Housekeeping task", "Task not found")
        );
        assert_eq!(
            housekeeping_record_labels("pms_hotel_sources"),
            ("Hotel sources", "Hotel sources not found")
        );
    }

    fn item(id: &str) -> Item {
        Item {
            id: id.to_owned(),
            name: "Cola".to_owned(),
            kind: "minibar".to_owned(),
            product_id: "prod-cola".to_owned(),
            warehouse_id: "wh1".to_owned(),
            price_minor: 5_000,
            clean: 10,
            issued: 0,
            laundry: 0,
            lost_count: 0,
        }
    }

    #[test]
    fn pinned_item_rejects_foreign_reply() {
        let kept = pinned_item("i1", item("i1")).expect("pinned");
        assert_eq!(kept.id, "i1");
        let err = pinned_item("i1", item("i2")).expect_err("foreign id");
        assert_eq!(
            err,
            PmsError::Unavailable("mismatched item id in PMS response".to_owned())
        );
        assert!(retryable(&err));
        assert!(pinned_item("", item("i1")).is_err());
    }

    #[test]
    fn late_stay_completion_is_not_fresh_but_fresh_denied_is_kept() {
        let done: (Option<String>, Result<Option<Stay>, PmsError>) =
            (Some("s2".to_owned()), Ok(Some(stay("s2"))));
        assert!(fresh_record(Some("s1"), Some(&done)).is_none());
        assert!(fresh_record(Some(""), Some(&done)).is_none());
        assert!(fresh_record(None, Some(&done)).is_none());
        assert_eq!(
            fresh_record(Some("s2"), Some(&done)).map(|value| value
                .as_ref()
                .expect("record")
                .as_ref()
                .expect("stay")
                .id
                .as_str()),
            Some("s2")
        );
        let denied: (Option<String>, Result<Option<Stay>, PmsError>) =
            (Some("s1".to_owned()), Err(PmsError::Forbidden));
        let stale_denied: (Option<String>, Result<Option<Stay>, PmsError>) =
            (Some("s2".to_owned()), Err(PmsError::Forbidden));
        assert!(fresh_record(Some("s1"), Some(&stale_denied)).is_none());
        assert_eq!(fresh_record(Some("s1"), Some(&denied)), Some(&denied.1));
        assert_eq!(
            error_line(&PmsError::Forbidden),
            "Access denied — Your role cannot do this."
        );
        assert!(!retryable(&PmsError::Forbidden));
    }

    #[test]
    fn pms_record_denied_shows_access_denied_without_retry() {
        let denied: (Option<String>, Result<Option<Stay>, PmsError>) =
            (Some("s1".to_owned()), Err(PmsError::Forbidden));
        match view(fresh_record(Some("s1"), Some(&denied))) {
            View::Fail(error) => {
                assert_eq!(*error, PmsError::Forbidden);
                assert_eq!(
                    error_line(error),
                    "Access denied — Your role cannot do this."
                );
                assert!(!retryable(error));
            }
            _ => panic!("denied stay record must fail closed"),
        }
        let stale_denied: (Option<String>, Result<Option<Stay>, PmsError>) =
            (Some("s2".to_owned()), Err(PmsError::Forbidden));
        assert!(fresh_record(Some("s1"), Some(&stale_denied)).is_none());
    }
}

#[cfg(test)]
mod housekeeping_render_tests {
    use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
    use dioxus::prelude::{Element, VirtualDom};

    use super::*;
    use crate::port::Fut;

    struct StubPort {
        permissions: Vec<String>,
        board_forbidden: bool,
    }

    impl PmsPort for StubPort {
        fn list_rooms<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, RoomPage> {
            Box::pin(async move {
                Ok(RoomPage {
                    items: Vec::new(),
                    next_cursor: None,
                })
            })
        }

        fn get_room<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Room>> {
            Box::pin(async move { Ok(None) })
        }

        fn list_stays<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, StayPage> {
            let permissions = self.permissions.clone();
            Box::pin(async move {
                Ok(StayPage {
                    items: vec![Stay {
                        id: "s1".to_owned(),
                        state: "in_house".to_owned(),
                        guest_id: "g1".to_owned(),
                        reservation_id: "res1".to_owned(),
                        room_id: "r1".to_owned(),
                        arrival: "2026-01-01".to_owned(),
                        departure: "2026-01-03".to_owned(),
                        adults: 2,
                        total_minor: 397_800,
                        currency: "THB".to_owned(),
                        permissions,
                    }],
                    next_cursor: None,
                })
            })
        }

        fn get_stay<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Stay>> {
            Box::pin(async move { Ok(None) })
        }

        fn list_guest_accounts_in<'a>(
            &'a self,
            _filter: &'a AccountFilter,
            _cursor: Option<&'a str>,
        ) -> Fut<'a, GuestAccountPage> {
            let permissions = self.permissions.clone();
            Box::pin(async move {
                Ok(GuestAccountPage {
                    items: vec![GuestAccount {
                        id: "ga1".to_owned(),
                        name: "Ada bill".to_owned(),
                        guest_id: "g1".to_owned(),
                        reservation_id: "res1".to_owned(),
                        state: "open".to_owned(),
                        due_minor: Some(1500),
                        advance_minor: Some(0),
                        deposit_minor: Some(0),
                        currency: "THB".to_owned(),
                    }],
                    next_cursor: None,
                    permissions,
                })
            })
        }

        fn list_tasks_in<'a>(
            &'a self,
            _filter: &'a RoomFilter,
            _cursor: Option<&'a str>,
        ) -> Fut<'a, HousekeepingPage> {
            let permissions = self.permissions.clone();
            let board_forbidden = self.board_forbidden;
            Box::pin(async move {
                if board_forbidden {
                    return Err(PmsError::Forbidden);
                }
                Ok(HousekeepingPage {
                    items: vec![Task {
                        id: "t1".to_owned(),
                        room_id: "r1".to_owned(),
                        kind: "departure".to_owned(),
                        date: "2026-06-08".to_owned(),
                        state: "pending".to_owned(),
                        priority: "urgent".to_owned(),
                        assignee_id: "u2".to_owned(),
                        checklist: Vec::new(),
                        checked: Vec::new(),
                        notes: String::new(),
                        completed_by: String::new(),
                    }],
                    next_cursor: None,
                    rooms: Vec::new(),
                    blocks: Vec::new(),
                    staff: Vec::new(),
                    permissions,
                    user_id: "u1".to_owned(),
                    business_date: "2026-01-01".to_owned(),
                    property_state: "open".to_owned(),
                })
            })
        }

        fn get_task<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Task>> {
            let owned = id.to_owned();
            Box::pin(async move {
                Ok(if owned == "t1" {
                    Some(Task {
                        id: "t1".to_owned(),
                        room_id: "r1".to_owned(),
                        kind: "departure".to_owned(),
                        date: "2026-06-08".to_owned(),
                        state: "pending".to_owned(),
                        priority: "urgent".to_owned(),
                        assignee_id: "u2".to_owned(),
                        checklist: vec!["Bathroom".to_owned()],
                        checked: Vec::new(),
                        notes: String::new(),
                        completed_by: String::new(),
                    })
                } else {
                    None
                })
            })
        }
    }

    #[derive(Clone)]
    struct RootProps {
        port: Arc<dyn PmsPort>,
        slug: String,
    }

    fn root(props: RootProps) -> Element {
        Housekeeping(props.port, props.slug)
    }

    fn mutation_text(mutations: &Mutations) -> String {
        let mut out = String::new();
        for edit in &mutations.edits {
            match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    if !value.starts_with(".pms-root") {
                        out.push_str(value);
                        out.push('\n');
                    }
                }
                Mutation::SetAttribute {
                    value: AttributeValue::Text(value),
                    ..
                } => {
                    out.push_str(value);
                    out.push('\n');
                }
                _ => {}
            }
        }
        out
    }

    fn render_text(mut dom: VirtualDom) -> String {
        let mut out = String::new();
        out.push_str(&mutation_text(&dom.rebuild_to_vec()));
        for _ in 0..48 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            out.push_str(&mutation_text(&mutations));
            if done {
                break;
            }
        }
        out
    }

    fn housekeeping_text(permissions: &[&str]) -> String {
        let port: Arc<dyn PmsPort> = Arc::new(StubPort {
            permissions: permissions.iter().map(|perm| perm.to_string()).collect(),
            board_forbidden: false,
        });
        render_text(VirtualDom::new_with_props(
            root,
            RootProps {
                port,
                slug: "acme".to_owned(),
            },
        ))
    }

    #[test]
    fn rendered_housekeeping_denied_hides_tasks_and_find_without_retry() {
        let text = housekeeping_text(&["pms.read"]);
        assert!(text.contains("Access denied"), "{text}");
        assert!(!text.contains("Find housekeeping work"), "{text}");
        assert!(!text.contains("After check-out"), "{text}");
        assert!(!text.contains("No rooms are loaded right now."), "{text}");
        assert!(!text.contains("Rooms under maintenance"), "{text}");
        assert!(!text.contains("Maintenance actions need"), "{text}");
        assert!(!text.contains("Try again"), "{text}");
    }

    #[test]
    fn rendered_housekeeping_allowed_shows_tasks_and_find() {
        let text = housekeeping_text(&["pms.housekeeping"]);
        assert!(text.contains("Find housekeeping work"), "{text}");
        assert!(text.contains("After check-out"), "{text}");
        assert!(text.contains("Rooms under maintenance"), "{text}");
        assert!(!text.contains("Access denied"), "{text}");
    }

    #[derive(Clone)]
    struct ListRootProps {
        port: Arc<dyn PmsPort>,
        slug: String,
    }

    fn stay_root(props: ListRootProps) -> Element {
        StayList(props.port, props.slug)
    }

    fn accounts_root(props: ListRootProps) -> Element {
        GuestAccounts(props.port, props.slug)
    }

    fn stay_text(permissions: &[&str]) -> String {
        let port: Arc<dyn PmsPort> = Arc::new(StubPort {
            permissions: permissions.iter().map(|perm| perm.to_string()).collect(),
            board_forbidden: false,
        });
        render_text(VirtualDom::new_with_props(
            stay_root,
            ListRootProps {
                port,
                slug: "acme".to_owned(),
            },
        ))
    }

    fn guest_accounts_text(permissions: &[&str]) -> String {
        let port: Arc<dyn PmsPort> = Arc::new(StubPort {
            permissions: permissions.iter().map(|perm| perm.to_string()).collect(),
            board_forbidden: false,
        });
        render_text(VirtualDom::new_with_props(
            accounts_root,
            ListRootProps {
                port,
                slug: "acme".to_owned(),
            },
        ))
    }

    #[test]
    fn rendered_stay_list_denied_hides_stays_and_find_without_retry() {
        let text = stay_text(&["pms.read"]);
        assert!(text.contains("Access denied"), "{text}");
        assert!(!text.contains("2026-01-01 · 2026-01-03"), "{text}");
        assert!(!text.contains("3,978.00 THB"), "{text}");
        assert!(!text.contains("Try again"), "{text}");
    }

    #[test]
    fn rendered_stay_list_allowed_shows_stays_and_find() {
        let text = stay_text(&["pms.frontdesk"]);
        assert!(text.contains("Front desk stays"), "{text}");
        assert!(text.contains("2026-01-01 · 2026-01-03"), "{text}");
        assert!(text.contains("3,978.00 THB"), "{text}");
        assert!(!text.contains("Access denied"), "{text}");
    }

    #[test]
    fn rendered_guest_accounts_denied_hides_accounts_and_sections_without_retry() {
        let text = guest_accounts_text(&["pms.read"]);
        assert!(text.contains("Access denied"), "{text}");
        assert!(!text.contains("Ada bill"), "{text}");
        assert!(!text.contains("Try again"), "{text}");
    }

    #[test]
    fn rendered_guest_accounts_allowed_shows_accounts() {
        let text = guest_accounts_text(&["pms.cashier"]);
        assert!(text.contains("Find a guest account"), "{text}");
        assert!(text.contains("Ada bill"), "{text}");
        assert!(text.contains("15.00 THB"), "{text}");
        assert!(!text.contains("Access denied"), "{text}");
    }

    #[derive(Clone)]
    struct RecordRootProps {
        port: Arc<dyn PmsPort>,
        slug: String,
        id: String,
        kind: String,
        section: String,
    }

    fn record_root(props: RecordRootProps) -> Element {
        HousekeepingRecordSection(props.port, props.slug, props.id, props.kind, props.section)
    }

    fn record_text(permissions: &[&str], id: &str, kind: &str, section: &str) -> String {
        let port: Arc<dyn PmsPort> = Arc::new(StubPort {
            permissions: permissions.iter().map(|perm| perm.to_string()).collect(),
            board_forbidden: false,
        });
        render_text(VirtualDom::new_with_props(
            record_root,
            RecordRootProps {
                port,
                slug: "acme".to_owned(),
                id: id.to_owned(),
                kind: kind.to_owned(),
                section: section.to_owned(),
            },
        ))
    }

    #[test]
    fn rendered_housekeeping_task_record_allowed_shows_detail() {
        let text = record_text(&["pms.housekeeping"], "t1", "pms_record", "overview");
        assert!(text.contains("Bathroom"), "{text}");
        assert!(text.contains("After check-out"), "{text}");
        assert!(text.contains("Housekeeping actions"), "{text}");
        assert!(!text.contains("Access denied"), "{text}");
        assert!(!text.contains("Task not found"), "{text}");
    }

    fn record_text_board_forbidden(permissions: &[&str], id: &str) -> String {
        let port: Arc<dyn PmsPort> = Arc::new(StubPort {
            permissions: permissions.iter().map(|perm| perm.to_string()).collect(),
            board_forbidden: true,
        });
        render_text(VirtualDom::new_with_props(
            record_root,
            RecordRootProps {
                port,
                slug: "acme".to_owned(),
                id: id.to_owned(),
                kind: "pms_record".to_owned(),
                section: "overview".to_owned(),
            },
        ))
    }

    #[test]
    fn rendered_housekeeping_task_record_read_denied_hides_detail_without_retry() {
        let text = record_text(&["pms.read"], "t1", "pms_record", "overview");
        assert!(text.contains("Access denied"), "{text}");
        assert!(!text.contains("Bathroom"), "{text}");
        assert!(!text.contains("After check-out"), "{text}");
        assert!(!text.contains("Housekeeping actions"), "{text}");
        assert!(!text.contains("Start task"), "{text}");
        assert!(!text.contains("Mark task complete"), "{text}");
        assert!(!text.contains("Inspect task"), "{text}");
        assert!(!text.contains("Assign task"), "{text}");
        assert!(!text.contains("Find housekeeping work"), "{text}");
        assert!(!text.contains("Try again"), "{text}");
    }

    #[test]
    fn rendered_housekeeping_task_record_board_list_forbidden_denied_hides_detail() {
        let text = record_text_board_forbidden(&["pms.read"], "t1");
        assert!(text.contains("Access denied"), "{text}");
        assert!(!text.contains("Bathroom"), "{text}");
        assert!(!text.contains("After check-out"), "{text}");
        assert!(!text.contains("Housekeeping actions"), "{text}");
        assert!(!text.contains("Start task"), "{text}");
        assert!(!text.contains("Mark task complete"), "{text}");
        assert!(!text.contains("Inspect task"), "{text}");
        assert!(!text.contains("Assign task"), "{text}");
        assert!(!text.contains("Find housekeeping work"), "{text}");
        assert!(!text.contains("Try again"), "{text}");
    }

    #[test]
    fn rendered_housekeeping_task_record_without_read_denied_hides_detail_without_retry() {
        let text = record_text(&[], "t1", "pms_record", "overview");
        assert!(text.contains("Access denied"), "{text}");
        assert!(!text.contains("Bathroom"), "{text}");
        assert!(!text.contains("After check-out"), "{text}");
        assert!(!text.contains("Housekeeping actions"), "{text}");
        assert!(!text.contains("Try again"), "{text}");
    }

    #[test]
    fn rendered_housekeeping_task_record_missing_shows_not_found() {
        let text = record_text(&["pms.housekeeping"], "t9", "pms_record", "overview");
        assert!(text.contains("Task not found"), "{text}");
        assert!(!text.contains("Bathroom"), "{text}");
    }

    #[test]
    fn rendered_housekeeping_record_wrong_section_shows_not_found() {
        let text = record_text(&["pms.housekeeping"], "t1", "pms_record", "history");
        assert!(text.contains("Task not found"), "{text}");
        assert!(!text.contains("Bathroom"), "{text}");
    }

    #[test]
    fn rendered_housekeeping_record_wrong_kind_shows_not_found() {
        let text = record_text(&["pms.housekeeping"], "t1", "bogus", "overview");
        assert!(text.contains("Task not found"), "{text}");
        assert!(!text.contains("Bathroom"), "{text}");
    }
}

#[cfg(test)]
mod front_desk_entry_record_tests {
    use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
    use dioxus::prelude::{Element, VirtualDom};

    use super::*;
    use crate::port::Fut;

    struct StubPort {
        permissions: Vec<String>,
        calls: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl PmsPort for StubPort {
        fn list_rooms<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, RoomPage> {
            Box::pin(async move {
                Ok(RoomPage {
                    items: Vec::new(),
                    next_cursor: None,
                })
            })
        }

        fn get_room<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Room>> {
            Box::pin(async move { Ok(None) })
        }

        fn list_stays<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, StayPage> {
            Box::pin(async move {
                Ok(StayPage {
                    items: Vec::new(),
                    next_cursor: None,
                })
            })
        }

        fn get_stay<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Stay>> {
            Box::pin(async move { Ok(None) })
        }

        fn get_front_desk_record<'a>(
            &'a self,
            _app: &'a str,
            kind: &'a str,
            _section: &'a str,
            id: &'a str,
            _property: &'a str,
            _metric: &'a str,
            _business_date: &'a str,
            _page: i64,
        ) -> Fut<'a, Option<FrontDeskRecord>> {
            let permissions = self.permissions.clone();
            let calls = self.calls.clone();
            let owned = id.to_owned();
            let kind = kind.to_owned();
            Box::pin(async move {
                calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Ok(if kind == "pms_record" && owned == "s1" && can_frontdesk(&permissions) {
                    Some(FrontDeskRecord::Stay(Stay {
                        id: "s1".to_owned(),
                        state: "checked_out".to_owned(),
                        guest_id: "g-frontdesk".to_owned(),
                        reservation_id: String::new(),
                        room_id: "room9".to_owned(),
                        arrival: "2026-06-08".to_owned(),
                        departure: "2026-06-10".to_owned(),
                        adults: 2,
                        total_minor: 1000,
                        currency: "THB".to_owned(),
                        permissions: vec!["pms.frontdesk".to_owned()],
                    }))
                } else if kind == "pms_entry" && owned == "e1" && can_frontdesk(&permissions) {
                    Some(FrontDeskRecord::Entry(Entry {
                        id: "e1".to_owned(),
                        account_id: "ga1".to_owned(),
                        date: "2026-06-08".to_owned(),
                        description: "Minibar charge".to_owned(),
                        kind: "charge".to_owned(),
                        reference: "r1".to_owned(),
                        total_minor: 1053,
                        net_minor: 900,
                        service_minor: 90,
                        tax_minor: 63,
                        method: String::new(),
                        original_id: String::new(),
                        source_key: String::new(),
                        currency: "THB".to_owned(),
                    }))
                } else {
                    None
                })
            })
        }
    }

    #[derive(Clone)]
    struct RootProps {
        port: Arc<dyn PmsPort>,
        slug: String,
        id: String,
        kind: String,
        section: String,
    }

    fn root(props: RootProps) -> Element {
        FrontDeskRecordSection(props.port, props.slug, props.id, props.kind, props.section)
    }

    fn mutation_text(mutations: &Mutations) -> String {
        let mut out = String::new();
        for edit in &mutations.edits {
            match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    if !value.starts_with(".pms-root") {
                        out.push_str(value);
                        out.push('\n');
                    }
                }
                Mutation::SetAttribute {
                    value: AttributeValue::Text(value),
                    ..
                } => {
                    out.push_str(value);
                    out.push('\n');
                }
                _ => {}
            }
        }
        out
    }

    fn render_text(mut dom: VirtualDom) -> String {
        let mut out = String::new();
        out.push_str(&mutation_text(&dom.rebuild_to_vec()));
        for _ in 0..48 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            out.push_str(&mutation_text(&mutations));
            if done {
                break;
            }
        }
        out
    }

    fn record_text(
        permissions: &[&str],
        id: &str,
        kind: &str,
        section: &str,
    ) -> (String, Arc<std::sync::atomic::AtomicUsize>) {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let port: Arc<dyn PmsPort> = Arc::new(StubPort {
            permissions: permissions.iter().map(|perm| perm.to_string()).collect(),
            calls: calls.clone(),
        });
        let text = render_text(VirtualDom::new_with_props(
            root,
            RootProps {
                port,
                slug: "acme".to_owned(),
                id: id.to_owned(),
                kind: kind.to_owned(),
                section: section.to_owned(),
            },
        ));
        (text, calls)
    }

    #[test]
    fn rendered_front_desk_entry_allowed_shows_detail() {
        let (text, calls) = record_text(&["pms.frontdesk"], "e1", "pms_entry", "overview");
        assert!(text.contains("Minibar charge"), "{text}");
        assert!(!text.contains("Entry not found"), "{text}");
        assert!(
            calls.load(std::sync::atomic::Ordering::SeqCst) > 0,
            "front desk record not fetched"
        );
    }

    #[test]
    fn rendered_front_desk_entry_denied_hides_detail() {
        let (text, _) = record_text(&["pms.cashier"], "e1", "pms_entry", "overview");
        assert!(text.contains("Entry not found"), "{text}");
        assert!(!text.contains("Minibar charge"), "{text}");
    }

    #[test]
    fn rendered_front_desk_entry_wrong_section_not_found_without_fetch() {
        let (text, calls) = record_text(&["pms.frontdesk"], "e1", "pms_entry", "history");
        assert!(text.contains("Entry not found"), "{text}");
        assert!(!text.contains("Minibar charge"), "{text}");
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    #[test]
    fn rendered_front_desk_entry_wrong_kind_not_found_without_fetch() {
        let (text, calls) = record_text(&["pms.frontdesk"], "e1", "pms_receipt", "overview");
        assert!(text.contains("Record not found"), "{text}");
        assert!(!text.contains("Minibar charge"), "{text}");
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    #[test]
    fn rendered_front_desk_stay_allowed_shows_detail() {
        let (text, calls) = record_text(&["pms.frontdesk"], "s1", "pms_record", "overview");
        assert!(text.contains("g-frontdesk"), "{text}");
        assert!(text.contains("2026-06-08"), "{text}");
        assert!(!text.contains("Stay not found"), "{text}");
        assert!(
            calls.load(std::sync::atomic::Ordering::SeqCst) > 0,
            "front desk stay not fetched"
        );
    }

    #[test]
    fn rendered_front_desk_stay_denied_hides_detail() {
        let (text, _) = record_text(&["pms.cashier"], "s1", "pms_record", "overview");
        assert!(text.contains("Stay not found"), "{text}");
        assert!(!text.contains("g-frontdesk"), "{text}");
    }

    #[test]
    fn rendered_front_desk_stay_wrong_section_not_found_without_fetch() {
        let (text, calls) = record_text(&["pms.frontdesk"], "s1", "pms_record", "history");
        assert!(text.contains("Stay not found"), "{text}");
        assert!(!text.contains("g-frontdesk"), "{text}");
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 0);
    }
}

#[cfg(test)]
mod pms_home_tests {
    use super::*;

    #[test]
    fn home_error_surfaces_failed_reads_for_recovery() {
        let ready: Result<RoomPage, PmsError> = Ok(RoomPage {
            items: Vec::new(),
            next_cursor: None,
        });
        assert_eq!(home_error(Some(&ready)), None);
        assert_eq!(home_error::<RoomPage>(None), None);
        let expired: Result<RoomPage, PmsError> = Err(PmsError::Unauthorized);
        assert_eq!(home_error(Some(&expired)), Some(PmsError::Unauthorized));
        assert!(retryable(&PmsError::Unauthorized));
        let down: Result<RoomPage, PmsError> = Err(PmsError::Unavailable("down".to_owned()));
        assert_eq!(
            tile(view(Some(&down)), |_: &RoomPage| (0, false)),
            ("!".to_owned(), "Not available".to_owned())
        );
        assert_eq!(
            home_error(Some(&down)),
            Some(PmsError::Unavailable("down".to_owned()))
        );
        assert!(retryable(&PmsError::Unavailable("down".to_owned())));
        let denied: Result<RoomPage, PmsError> = Err(PmsError::Forbidden);
        assert_eq!(home_error(Some(&denied)), Some(PmsError::Forbidden));
        assert!(!retryable(&PmsError::Forbidden));
        assert_eq!(
            home_error(Some(&denied)).map(|error| error_line(&error)),
            Some("Access denied — Your role cannot do this.".to_owned())
        );
    }
}

#[cfg(test)]
mod reservation_view_tests {
    use super::*;

    fn page(perms: &[&str]) -> ReservationPage {
        ReservationPage {
            items: vec![Reservation {
                id: "res1".to_owned(),
                number: "BK-1".to_owned(),
                guest_id: "g1".to_owned(),
                guest_name: "Guest One".to_owned(),
                source: "direct".to_owned(),
                state: "confirmed".to_owned(),
                external_ref: String::new(),
                group_name: String::new(),
                campaign_code: String::new(),
                notes: String::new(),
                has_booking_policy: false,
            }],
            next_cursor: None,
            stays: Vec::new(),
            guests: Vec::new(),
            room_types: Vec::new(),
            rates: Vec::new(),
            blocks: Vec::new(),
            permissions: perms.iter().map(|perm| perm.to_string()).collect(),
            business_date: "2026-01-01".to_owned(),
            property_state: "open".to_owned(),
        }
    }

    #[test]
    fn reservations_visible_only_with_reservations_permission() {
        assert!(can_view_reservations(&page(&["pms.reservations"])));
        assert!(!can_view_reservations(&page(&["pms.read"])));
        assert!(!can_view_reservations(&page(&["pms.frontdesk"])));
        assert!(!can_view_reservations(&page(&["pms.cashier"])));
        assert!(!can_view_reservations(&page(&[])));
    }

    #[test]
    fn denied_reservations_page_shows_access_denied_without_retry() {
        let denied = page(&[]);
        assert!(!denied.items.is_empty());
        assert!(!can_view_reservations(&denied));
        assert!(!retryable(&PmsError::Forbidden));
        assert_eq!(
            error_line(&PmsError::Forbidden),
            "Access denied — Your role cannot do this.".to_owned()
        );
    }

    fn detail(perms: &[&str]) -> ReservationDetail {
        ReservationDetail {
            reservation: page(&["pms.reservations"]).items[0].clone(),
            stays: Vec::new(),
            rooms: Vec::new(),
            permissions: perms.iter().map(|perm| perm.to_string()).collect(),
            property_id: "prop1".to_owned(),
            property_version: 1,
            reservation_version: Some(3),
            business_date: "2026-01-01".to_owned(),
            room_types: Vec::new(),
            rates: Vec::new(),
        }
    }

    #[test]
    fn reservation_detail_visible_only_with_reservations_permission() {
        assert!(can_view_reservation_detail(&detail(&["pms.reservations"])));
        assert!(!can_view_reservation_detail(&detail(&["pms.read"])));
        assert!(!can_view_reservation_detail(&detail(&["pms.frontdesk"])));
        assert!(!can_view_reservation_detail(&detail(&["pms.cashier"])));
        assert!(!can_view_reservation_detail(&detail(&[])));
    }

    #[test]
    fn denied_reservation_detail_shows_access_denied_without_retry() {
        let denied = detail(&[]);
        assert!(!can_view_reservation_detail(&denied));
        assert!(!retryable(&PmsError::Forbidden));
        assert_eq!(
            error_line(&PmsError::Forbidden),
            "Access denied — Your role cannot do this.".to_owned()
        );
    }

    #[test]
    fn failed_reservation_detail_is_retryable_failure() {
        let failed: Result<Option<ReservationDetail>, PmsError> =
            Err(PmsError::Unavailable("loading failed".to_owned()));
        match view(Some(&failed)) {
            View::Fail(error) => assert!(retryable(error)),
            _ => panic!("failed reservation detail must fail closed"),
        }
    }

    #[test]
    fn reservations_record_target_maps_only_typed_kinds() {
        assert_eq!(
            reservations_record_target("pms_record"),
            Some(ReservationsRecordTarget::Stay)
        );
        assert_eq!(
            reservations_record_target("pms_entry"),
            Some(ReservationsRecordTarget::Entry)
        );
        assert_eq!(
            reservations_record_target("pms_hotel_sources"),
            Some(ReservationsRecordTarget::HotelSources)
        );
        assert_eq!(
            reservations_record_target("pms_hotel_record"),
            Some(ReservationsRecordTarget::HotelRecord)
        );
        assert_eq!(reservations_record_target(""), None);
        assert_eq!(reservations_record_target("PMS_RECORD"), None);
        assert_eq!(reservations_record_target(" pms_record"), None);
    }

    #[test]
    fn reservations_record_requires_exact_overview_section() {
        assert!(reservations_record_section_ok("overview"));
        assert!(!reservations_record_section_ok(""));
        assert!(!reservations_record_section_ok("history"));
        assert!(!reservations_record_section_ok("Overview"));
        assert!(!reservations_record_section_ok(" overview"));
        assert!(!reservations_record_section_ok("overview "));
        assert_eq!(
            reservations_record_labels("pms_hotel_record"),
            ("Hotel setup", "Hotel not found")
        );
        assert_eq!(
            reservations_record_labels("pms_entry"),
            ("Guest account entry", "Entry not found")
        );
        assert_eq!(
            reservations_record_labels("pms_record"),
            ("Stay", "Stay not found")
        );
        assert_eq!(
            reservations_record_labels("pms_hotel_sources"),
            ("Hotel sources", "Hotel sources not found")
        );
        assert_eq!(
            reservations_record_labels("bogus"),
            ("Record", "Record not found")
        );
    }

    #[test]
    fn pinned_reservation_rejects_foreign_reply() {
        let mut kept_detail = detail(&["pms.reservations"]);
        kept_detail.reservation.id = "res1".to_owned();
        let kept = pinned_reservation("res1", kept_detail).expect("pinned");
        assert_eq!(kept.reservation.id, "res1");
        let mut foreign = detail(&["pms.reservations"]);
        foreign.reservation.id = "res2".to_owned();
        let err = pinned_reservation("res1", foreign).expect_err("foreign id");
        assert_eq!(
            err,
            PmsError::Unavailable("mismatched reservation id in PMS response".to_owned())
        );
        assert!(retryable(&err));
        assert!(pinned_reservation("", detail(&["pms.reservations"])).is_err());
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
    Fail(&'a PmsError),
    Redirect(String),
    Ready(&'a WorkRoleChoices),
}

const MAX_SAFE_VERSION: i64 = erpx_client::legal_wire::SAFE_INT;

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
    result: Option<&'a Result<WorkRoleChoices, PmsError>>,
) -> WorkRoleView<'a> {
    if !valid_input {
        return WorkRoleView::Denied;
    }
    match result {
        None => WorkRoleView::Wait,
        Some(Err(PmsError::Unauthorized)) => WorkRoleView::SignIn,
        Some(Err(PmsError::Forbidden | PmsError::NotFound)) => WorkRoleView::Empty,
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
    choices: Option<Result<WorkRoleChoices, PmsError>>,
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
        WorkRoleView::Denied => (Some(error_line(&PmsError::NotFound)), None, None),
        WorkRoleView::Wait => (Some("Loading…".to_owned()), None, None),
        WorkRoleView::SignIn => (Some(SIGN_IN_TEXT.to_owned()), None, None),
        WorkRoleView::Empty => (Some(none_text.to_owned()), None, None),
        WorkRoleView::Fail(error) => (Some(error_line(error)), None, None),
        WorkRoleView::Redirect(path) => (None, Some(path), None),
        WorkRoleView::Ready(choices) => (None, None, Some(choices.clone())),
    };
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head(heading, &audience)}
            if let Some(text) = &state_text {
                p { class: "pms-muted", role: "alert", "{text}" }
            }
            if is_sign_in {
                a { class: "pms-btn pms-btn-ghost", href: "{sign_in_path}", "{sign_in_text}" }
            }
            if is_empty && !apps_href.is_empty() {
                a { class: "pms-btn pms-btn-ghost", href: "{apps_href}", "Apps" }
            }
            if let Some(choices_now) = &choices_now {
                p { class: "pms-muted", "{choices_now.company_name} · {product_label}" }
                p { class: "pms-muted", "{instruction}" }
                if notice_access_changed {
                    p { class: "pms-muted", role: "alert", "{changed_text}" }
                }
                for option in work_role_visible(choices_now, &company_id) {
                    form {
                        key: "{option.assignment_id}",
                        method: "post",
                        action: "{launch_action}",
                        strong { "{option.label}" }
                        if let Some(detail) = work_role_access_label(&option.purchase_purpose, option.source_record, th) {
                            span { class: "pms-muted", " {detail}" }
                        }
                        input { type: "hidden", name: "companyId", value: "{company_id}" }
                        input { type: "hidden", name: "next", value: "{target}" }
                        input { type: "hidden", name: "assignmentId", value: "{option.assignment_id}" }
                        input { type: "hidden", name: "assignmentVersion", value: "{option.assignment_version}" }
                        input { type: "hidden", name: "revision", value: "{choices_now.revision}" }
                        div {
                            button { class: "pms-btn", type: "submit", "{submit_text}" }
                        }
                    }
                }
            }
            if let Some(path) = &redirect_now {
                meta { http_equiv: "refresh", content: "0;url={path}" }
                a { class: "pms-btn", href: "{path}", "Continue" }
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
                option("asg-1", 3, "Front desk"),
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
            work_role_view(false, false, "co1", "/holdings/acme/pms", Some(&ready)),
            WorkRoleView::Denied
        ));
        for error in [PmsError::Forbidden, PmsError::NotFound] {
            let denied = Err(error);
            assert!(matches!(
                work_role_view(true, false, "co1", "/holdings/acme/pms", Some(&denied)),
                WorkRoleView::Empty
            ));
        }
        let signed_out = Err(PmsError::Unauthorized);
        assert!(matches!(
            work_role_view(true, false, "co1", "/holdings/acme/pms", Some(&signed_out)),
            WorkRoleView::SignIn
        ));
        let foreign = Ok(choices("co-other", None));
        assert!(matches!(
            work_role_view(true, false, "co1", "/holdings/acme/pms", Some(&foreign)),
            WorkRoleView::Empty
        ));
        assert!(matches!(
            work_role_view(true, false, "co1", "/holdings/acme/pms", None),
            WorkRoleView::Wait
        ));
        let down = Err(PmsError::Unavailable("lookup down".to_owned()));
        assert!(matches!(
            work_role_view(true, false, "co1", "/holdings/acme/pms", Some(&down)),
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
        let mut over_revision = choices("co1", Some("/holdings/acme/pms".to_owned()));
        over_revision.revision = MAX_SAFE_VERSION + 1;
        assert!(work_role_visible(&over_revision, "co1").is_empty());
        let over_revision = Ok(over_revision);
        assert!(matches!(
            work_role_view(true, false, "co1", "/holdings/acme/pms", Some(&over_revision)),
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
        let live = Ok(choices("co1", Some("/holdings/acme/pms".to_owned())));
        match work_role_view(true, false, "co1", "/holdings/acme/pms", Some(&live)) {
            WorkRoleView::Redirect(path) => {
                assert_eq!(path, "/launch?companyId=co1&next=%2Fholdings%2Facme%2Fpms")
            }
            _ => panic!("expected redirect"),
        }
        assert!(matches!(
            work_role_view(true, true, "co1", "/holdings/acme/pms", Some(&live)),
            WorkRoleView::Ready(_)
        ));
        let foreign_live = Ok(choices("co-other", Some("/holdings/acme/pms".to_owned())));
        assert!(matches!(
            work_role_view(true, false, "co1", "/holdings/acme/pms", Some(&foreign_live)),
            WorkRoleView::Empty
        ));
        let mut stale = choices("co1", Some("/holdings/acme/pms".to_owned()));
        stale.revision = -1;
        let stale_live = Ok(stale);
        assert!(matches!(
            work_role_view(true, false, "co1", "/holdings/acme/pms", Some(&stale_live)),
            WorkRoleView::Empty
        ));
        let unchosen = Ok(choices("co1", None));
        assert!(matches!(
            work_role_view(true, false, "co1", "/holdings/acme/pms", Some(&unchosen)),
            WorkRoleView::Ready(_)
        ));
    }

    #[test]
    fn work_role_paths_and_access_labels_follow_owner_contract() {
        assert_eq!(
            work_role_sign_in_path("co1", "/holdings/acme/pms"),
            "/sso/start?next=%2Flaunch%3FcompanyId%3Dco1%26next%3D%252Fholdings%252Facme%252Fpms"
        );
        assert_eq!(work_role_launch_action(true, "pms"), "/launch?app=pms");
        assert_eq!(work_role_launch_action(false, "pms"), "/launch");
        assert_eq!(work_role_launch_action(true, " "), "/launch");
        assert_eq!(
            work_role_choose_path("co1", "/holdings/acme/pms", true),
            "/choose-work-role?companyId=co1&next=%2Fholdings%2Facme%2Fpms&notice=access-changed"
        );
        assert_eq!(
            work_role_choose_path("co1", "/holdings/acme/pms", false),
            "/choose-work-role?companyId=co1&next=%2Fholdings%2Facme%2Fpms"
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
mod night_audit_view_tests {
    use super::*;

    fn page(perms: &[&str]) -> NightAuditPage {
        NightAuditPage {
            items: vec![Night {
                id: "n1".to_owned(),
                date: "2026-01-01".to_owned(),
                state: "blocked".to_owned(),
                message: String::new(),
            }],
            next_cursor: None,
            business_date: "2026-01-01".to_owned(),
            property_state: "open".to_owned(),
            currency: "THB".to_owned(),
            permissions: perms.iter().map(|perm| perm.to_string()).collect(),
            day_controls: None,
        }
    }

    #[test]
    fn night_audit_visible_only_with_audit_permission() {
        assert!(can_view_night_audit(&page(&["pms.audit"])));
        assert!(can_view_night_audit(&page(&["pms.audit", "pms.read"])));
        assert!(!can_view_night_audit(&page(&["pms.read"])));
        assert!(!can_view_night_audit(&page(&["pms.cashier"])));
        assert!(!can_view_night_audit(&page(&[])));
    }

    #[test]
    fn denied_night_audit_page_shows_access_denied_without_retry() {
        let denied = page(&["pms.read"]);
        assert!(!denied.items.is_empty());
        assert!(!can_view_night_audit(&denied));
        assert!(!can_audit_write(&denied.permissions));
        assert!(!retryable(&PmsError::Forbidden));
        assert_eq!(
            error_line(&PmsError::Forbidden),
            "Access denied — Your role cannot do this.".to_owned()
        );
    }

    #[test]
    fn audit_without_read_views_but_cannot_write_night_audit() {
        let page = page(&["pms.audit"]);
        assert!(can_view_night_audit(&page));
        assert!(!can_audit_write(&page.permissions));
    }
}

#[cfg(test)]
mod today_record_tests {
    use super::*;

    #[test]
    fn today_record_target_maps_only_typed_kinds() {
        assert_eq!(
            today_record_target("pms_record"),
            Some(TodayRecordTarget::Stay)
        );
        assert_eq!(
            today_record_target("pms_entry"),
            Some(TodayRecordTarget::Entry)
        );
        assert_eq!(
            today_record_target("pms_hotel_record"),
            Some(TodayRecordTarget::HotelRecord)
        );
        assert_eq!(
            today_record_target("pms_hotel_sources"),
            Some(TodayRecordTarget::HotelSources)
        );
        assert_eq!(today_record_target(""), None);
        assert_eq!(today_record_target(" pms_record"), None);
        assert_eq!(today_record_target("pms_record "), None);
        assert_eq!(today_record_target("PMS_RECORD"), None);
    }

    #[test]
    fn today_record_requires_exact_overview_section() {
        assert!(today_record_section_ok("overview"));
        assert!(!today_record_section_ok(""));
        assert!(!today_record_section_ok("history"));
        assert!(!today_record_section_ok("Overview"));
        assert!(!today_record_section_ok(" overview"));
        assert!(!today_record_section_ok("overview "));
    }

    #[test]
    fn today_record_labels_match_targets() {
        assert_eq!(
            today_record_labels("pms_entry"),
            ("Guest account entry", "Entry not found")
        );
        assert_eq!(
            today_record_labels("pms_hotel_record"),
            ("Hotel setup", "Hotel not found")
        );
        assert_eq!(today_record_labels("pms_record"), ("Stay", "Stay not found"));
        assert_eq!(
            today_record_labels("pms_hotel_sources"),
            ("Hotel sources", "Hotel sources not found")
        );
    }
}

#[cfg(test)]
mod stay_queue_tests {
    use super::*;

    #[test]
    fn stay_queue_status_maps_only_supported_queues() {
        assert_eq!(stay_queue_status("arrivals"), Some("arrivals"));
        assert_eq!(stay_queue_status("departures"), Some("departures"));
        for queue in ["", "arrival", "departure", "groups", "Arrivals", " arrivals", "arrivals "] {
            assert_eq!(stay_queue_status(queue), None, "{queue}");
        }
        for status in [
            stay_queue_status("arrivals").unwrap(),
            stay_queue_status("departures").unwrap(),
        ] {
            assert!(STAY_STATUSES.contains(&status));
            assert!(StayFilter::new(status.to_owned(), String::new(), None, None).is_ok());
        }
    }
}

#[cfg(test)]
mod front_login_tests {
    use super::*;

    #[test]
    fn front_login_allows_pms_host_and_safe_front_return() {
        assert!(front_login_app_ok("pms"));
        assert!(!pms_front_login_denied("pms"));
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
            (Some("/acme/north/../pms"), "/acme/pms"),
            (Some("/acme/north?tab=rooms"), "/acme/north?tab=rooms"),
            (Some("/acme/north?tab=rooms#top"), "/acme/north?tab=rooms"),
        ] {
            assert_eq!(front_login_next(given), want, "{given:?}");
        }
    }

    #[test]
    fn front_login_denies_other_hosts_and_unsafe_return() {
        for app in ["pos", "", "PMS", "pms ", "erp"] {
            assert!(!front_login_app_ok(app));
            assert!(pms_front_login_denied(app));
        }
        for given in [
            None,
            Some(""),
            Some("https://evil.example/acme/north"),
            Some("//evil.example/acme/north"),
            Some("/holdings/acme/pms"),
            Some("/platform/admin/users"),
            Some("/api/v1/front-access/quick-access"),
            Some("/front/acme/north/pms"),
            Some("/front-access/login"),
            Some("/acme"),
            Some("/acme/%2e%2e/north"),
            Some("/acme/north\\pms"),
            Some("/acme/north\rpms"),
            Some("/acme/north pms"),
            Some("/acme/north%20pms"),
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
}

#[cfg(test)]
mod inventory_record_tests {
    use super::*;

    #[test]
    fn inventory_record_target_maps_hotel_sources_and_entry() {
        assert_eq!(
            inventory_record_target("pms_hotel_sources"),
            Some(InventoryRecordTarget::Inventory)
        );
        assert_eq!(inventory_record_target("pms_record"), None);
        assert_eq!(
            inventory_record_target("pms_entry"),
            Some(InventoryRecordTarget::Entry)
        );
        assert_eq!(inventory_record_target("pms_hotel_record"), None);
        assert_eq!(inventory_record_target(""), None);
        assert_eq!(inventory_record_target("PMS_HOTEL_SOURCES"), None);
        assert_eq!(inventory_record_target(" pms_hotel_sources"), None);
        assert_eq!(inventory_record_target("pms_hotel_sources "), None);
    }

    #[test]
    fn inventory_record_requires_exact_overview_section() {
        assert!(inventory_record_section_ok("overview"));
        assert!(!inventory_record_section_ok(""));
        assert!(!inventory_record_section_ok("history"));
        assert!(!inventory_record_section_ok("Overview"));
        assert!(!inventory_record_section_ok(" overview"));
        assert!(!inventory_record_section_ok("overview "));
    }

    #[test]
    fn inventory_record_labels_match_targets() {
        assert_eq!(
            inventory_record_labels("pms_hotel_sources"),
            ("Hotel sources", "Hotel sources not found")
        );
        assert_eq!(
            inventory_record_labels("pms_entry"),
            ("Guest account entry", "Entry not found")
        );
        assert_eq!(inventory_record_labels("pms_record"), ("Item", "Item not found"));
        assert_eq!(inventory_record_labels("bogus"), ("Item", "Item not found"));
        assert_eq!(inventory_record_labels(""), ("Item", "Item not found"));
    }
}

#[cfg(test)]
mod settings_record_tests {
    use super::*;

    #[test]
    fn settings_record_target_maps_only_hotel_sources() {
        assert_eq!(
            settings_record_target("pms_hotel_sources"),
            Some(SettingsRecordTarget::Settings)
        );
        assert_eq!(settings_record_target("pms_record"), None);
        assert_eq!(settings_record_target("pms_entry"), None);
        assert_eq!(settings_record_target("pms_hotel_record"), None);
        assert_eq!(settings_record_target(""), None);
        assert_eq!(settings_record_target("PMS_HOTEL_SOURCES"), None);
        assert_eq!(settings_record_target(" pms_hotel_sources"), None);
        assert_eq!(settings_record_target("pms_hotel_sources "), None);
    }

    #[test]
    fn settings_record_requires_exact_overview_section() {
        assert!(settings_record_section_ok("overview"));
        assert!(!settings_record_section_ok(""));
        assert!(!settings_record_section_ok("history"));
        assert!(!settings_record_section_ok("Overview"));
        assert!(!settings_record_section_ok(" overview"));
        assert!(!settings_record_section_ok("overview "));
    }

    #[test]
    fn settings_record_labels_match_targets() {
        assert_eq!(
            settings_record_labels("pms_hotel_sources"),
            ("Hotel sources", "Hotel sources not found")
        );
        assert_eq!(
            settings_record_labels("pms_record"),
            ("Hotel setup", "Hotel setup not found")
        );
        assert_eq!(
            settings_record_labels("bogus"),
            ("Hotel setup", "Hotel setup not found")
        );
        assert_eq!(
            settings_record_labels(""),
            ("Hotel setup", "Hotel setup not found")
        );
    }
}

#[cfg(test)]
mod list_view_permission_tests {
    use super::*;

    fn stay_page(perms: &[&str]) -> StayPage {
        StayPage {
            items: vec![Stay {
                id: "s1".to_owned(),
                state: "in_house".to_owned(),
                guest_id: "g1".to_owned(),
                reservation_id: "res1".to_owned(),
                room_id: "r1".to_owned(),
                arrival: "2026-01-01".to_owned(),
                departure: "2026-01-03".to_owned(),
                adults: 2,
                total_minor: 397_800,
                currency: "THB".to_owned(),
                permissions: perms.iter().map(|perm| perm.to_string()).collect(),
            }],
            next_cursor: None,
        }
    }

    fn guest_account_page(perms: &[&str]) -> GuestAccountPage {
        GuestAccountPage {
            items: vec![GuestAccount {
                id: "ga1".to_owned(),
                name: "Ada bill".to_owned(),
                guest_id: "g1".to_owned(),
                reservation_id: "res1".to_owned(),
                state: "open".to_owned(),
                due_minor: Some(1500),
                advance_minor: Some(0),
                deposit_minor: Some(0),
                currency: "THB".to_owned(),
            }],
            next_cursor: None,
            permissions: perms.iter().map(|perm| perm.to_string()).collect(),
        }
    }

    #[test]
    fn stays_visible_only_with_frontdesk_permission() {
        assert!(can_view_stays(&stay_page(&["pms.frontdesk"])));
        assert!(!can_view_stays(&stay_page(&["pms.read"])));
        assert!(!can_view_stays(&stay_page(&["pms.reservations"])));
        assert!(!can_view_stays(&stay_page(&["pms.cashier"])));
        assert!(!can_view_stays(&stay_page(&[])));
        assert!(!can_view_stays(&StayPage {
            items: Vec::new(),
            next_cursor: None,
        }));
    }

    #[test]
    fn denied_stays_page_shows_access_denied_without_retry() {
        let denied = stay_page(&[]);
        assert!(!denied.items.is_empty());
        assert!(!can_view_stays(&denied));
        assert!(!retryable(&PmsError::Forbidden));
        assert_eq!(
            error_line(&PmsError::Forbidden),
            "Access denied — Your role cannot do this.".to_owned()
        );
    }

    #[test]
    fn guest_accounts_visible_with_cashier_frontdesk_or_approve_permission() {
        assert!(can_view_guest_accounts(&guest_account_page(&["pms.cashier"])));
        assert!(!can_view_guest_accounts(&guest_account_page(&["pms.read"])));
        assert!(can_view_guest_accounts(&guest_account_page(&["pms.frontdesk"])));
        assert!(!can_view_guest_accounts(&guest_account_page(&["pms.reports"])));
        assert!(can_view_guest_accounts(&guest_account_page(&["pms.approve"])));
        assert!(!can_view_guest_accounts(&guest_account_page(&[])));
    }

    #[test]
    fn denied_guest_accounts_page_shows_access_denied_without_retry() {
        let denied = guest_account_page(&[]);
        assert!(!denied.items.is_empty());
        assert!(!can_view_guest_accounts(&denied));
        assert!(!retryable(&PmsError::Forbidden));
        assert_eq!(
            error_line(&PmsError::Forbidden),
            "Access denied — Your role cannot do this.".to_owned()
        );
    }
}
