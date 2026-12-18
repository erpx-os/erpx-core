use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    ACCOUNT_STATUSES, AccountFilter, CashierPage, Folio, Guest, GuestAccount, GuestAccountDetail,
    GuestAccountPage, GuestFilter, GuestOption, GuestPage, HousekeepingPage, MaintenanceBlock,
    Night, NightAuditPage, PmsError, PmsPort, RateOption, Reservation, ReservationDetail,
    ReservationFilter, ReservationGuestInput, ReservationLineInput, ReservationPage,
    ROOM_STATUSES, Room, RoomFilter, RoomPage, SERVICE_STATES, SectionAction, SectionIntent,
    ServiceRequest, Shift, StaffOption, STAY_STATUSES, Stay, StayAction, StayFilter, StayIntent,
    StayPage, Task, TodayView, can_approve, can_assign_room, can_audit, can_cancel, can_cashier,
    can_charge_add, can_check_in, can_change_guest, can_checkout, can_edit_request, can_financial,
    can_frontdesk, can_guest_save, can_guests_view, can_housekeeping, can_inspect, can_maintenance,
    can_maintenance_close, can_move_room, can_night_resume, can_no_show,
    can_reservation_cancel, can_reservation_no_show, can_reservations,
    can_route_guest_account, can_service_request, can_shift_close, can_shift_review,
    can_task_assign, can_task_complete, can_task_inspect, can_task_start, nights_between, page_no,
    parse_minor, parse_signed_minor, prev_cursor, valid_email_ui, MAX_CASH_MOVE_MINOR,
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
        PmsError::NotFound => "That record was not found.".to_owned(),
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

pub fn find_task<'a>(page: &'a HousekeepingPage, id: &str) -> Option<&'a Task> {
    page.items.iter().find(|task| task.id == id)
}

pub fn pick_task(page: &HousekeepingPage, id: &str) -> Pick {
    match find_task(page, id) {
        Some(task) => Pick::Show(task.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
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

pub fn can_open_shift(page: &CashierPage) -> bool {
    can_cashier(&page.permissions) && !page.user_id.is_empty() && !own_open_shift(page)
}

fn minor_plain(minor: i64) -> String {
    let sign = if minor < 0 { "-" } else { "" };
    let abs = minor.unsigned_abs();
    format!("{sign}{}.{:02}", abs / 100, abs % 100)
}

pub fn can_start_night(page: &NightAuditPage) -> bool {
    page.property_state == "open"
        && !page.business_date.is_empty()
        && !page
            .items
            .iter()
            .any(|night| night.date == page.business_date)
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
        SectionAction::ReservationCreate { guest_id, guest, source, rooms } => {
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
        SectionAction::ChargeAdd { account_id, price_minor, description } => {
            format!("the original charge of {price_minor} to guest account {account_id} described as '{}'", description.trim())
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
        div { class: "pms-head",
            p { class: "pms-eyebrow", "PMS · {slug}" }
            h1 { class: "pms-title", "{title}" }
        }
    }
}

fn fail_block(error: &PmsError, retry: Callback<()>) -> Element {
    if *error == PmsError::Unauthorized {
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
    rsx! {
        dl { class: "pms-fields",
            div { class: "pms-field", dt { "Number" } dd { "{room.number}" } }
            div { class: "pms-field", dt { "Building" } dd { "{room.building}" } }
            div { class: "pms-field", dt { "Floor" } dd { "{room.floor}" } }
            div { class: "pms-field", dt { "Room type" } dd { "{room.type_id}" } }
            div { class: "pms-field", dt { "Cleanliness" } dd { "{room.cleanliness}" } }
            div { class: "pms-field", dt { "Status" } dd { "{status}" } }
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
                s.restart();
            }
            None => validation.set(Some(
                "This action could not start safely on this device. Reload the page, then try again."
                    .to_owned(),
            )),
        }
    });
    let retry = Callback::new(move |_: ()| {
        let mut s = submit;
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

fn submit_state(sub: &SectionSubmit) -> SubmitState {
    let held = sub.intent.read().clone();
    let got = sub.submit.read();
    let (done_ok, submit_error) = match ((*got).as_ref(), &held) {
        (Some(Ok(Some(_))), Some(_)) => (true, None),
        (Some(Err(error)), Some(_)) => (false, Some(error.clone())),
        _ => (false, None),
    };
    let submitting = held.is_some() && (*got).is_none();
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
    let first = port.clone();
    let rooms = use_resource(move || {
        let p = first.clone();
        async move { p.list_rooms(None).await }
    });
    let second = port.clone();
    let stays = use_resource(move || {
        let p = second.clone();
        async move { p.list_stays(None).await }
    });
    let got_rooms = rooms.read();
    let (room_value, room_caption) = tile(view((*got_rooms).as_ref()), |page: &RoomPage| {
        (page.items.len(), page.next_cursor.is_some())
    });
    let got_stays = stays.read();
    let (stay_value, stay_caption) = tile(view((*got_stays).as_ref()), |page: &StayPage| {
        (page.items.len(), page.next_cursor.is_some())
    });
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

#[allow(non_snake_case)]
fn StayWithRoom(port: Arc<dyn PmsPort>, stay: Stay) -> Element {
    let mut shown = use_signal(|| false);
    let first = port.clone();
    let room_id = stay.room_id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let room_id = room_id.clone();
        async move {
            if !shown.read().clone() || room_id.trim().is_empty() {
                Ok(None)
            } else {
                p.get_room(&room_id).await
            }
        }
    });
    let is_shown = shown.read().clone();
    let got = record.read();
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
                    match view((*got).as_ref()) {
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

#[allow(non_snake_case)]
fn StayFolio(port: Arc<dyn PmsPort>, stay: Stay) -> Element {
    let mut shown = use_signal(|| false);
    let first = port.clone();
    let stay_id = stay.id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let stay_id = stay_id.clone();
        async move {
            if !shown.read().clone() {
                Ok(None)
            } else {
                p.get_folio(&stay_id).await
            }
        }
    });
    let is_shown = shown.read().clone();
    let got = record.read();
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
                match view((*got).as_ref()) {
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

#[allow(non_snake_case)]
fn StayActions(port: Arc<dyn PmsPort>, stay: Stay, done: Callback<()>) -> Element {
    let mut d_cancel = use_signal(String::new);
    let mut d_noshow = use_signal(String::new);
    let mut d_late = use_signal(String::new);
    let mut d_out_reason = use_signal(String::new);
    let mut d_room = use_signal(String::new);
    let mut d_room_reason = use_signal(String::new);
    let mut d_guest = use_signal(String::new);
    let mut d_account = use_signal(String::new);
    let mut intent = use_signal(|| None::<StayIntent>);
    let mut validation = use_signal(|| None::<String>);
    let mut refreshed = use_signal(|| None::<String>);
    let second = port.clone();
    let submit = use_resource(move || {
        let p = second.clone();
        async move {
            match intent.read().clone() {
                Some(want) => p.stay_action(&want).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let frontdesk_ok = can_frontdesk(&stay.permissions);
    let room_gate = frontdesk_ok && (can_assign_room(&stay.state) || can_move_room(&stay.state));
    let third = port.clone();
    let rooms = use_resource(move || {
        let p = third.clone();
        async move {
            if !room_gate {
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
    });
    let retry_rooms = Callback::new(move |_: ()| {
        let mut r = rooms;
        r.restart();
    });
    let guest_gate = frontdesk_ok && can_change_guest(&stay.state);
    let fourth = port.clone();
    let guest_stay_id = stay.id.clone();
    let guests = use_resource(move || {
        let p = fourth.clone();
        let guest_stay_id = guest_stay_id.clone();
        async move {
            if !guest_gate {
                return Ok(None);
            }
            p.list_guests(&guest_stay_id).await.map(Some)
        }
    });
    let retry_guests = Callback::new(move |_: ()| {
        let mut r = guests;
        r.restart();
    });
    let route_gate = frontdesk_ok && can_route_guest_account(&stay.state);
    let fifth = port.clone();
    let route_stay = stay.clone();
    let accounts = use_resource(move || {
        let p = fifth.clone();
        let route_stay = route_stay.clone();
        async move {
            if !route_gate {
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
            Ok(Some(route_account_options(&items, &route_stay)))
        }
    });
    let retry_accounts = Callback::new(move |_: ()| {
        let mut r = accounts;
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
    let submitting = held.is_some() && (*got_submit).is_none();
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
        || can_route_guest_account(&stay.state);
    let checkin_ok = frontdesk_ok && can_check_in(&stay.state);
    let cancel_ok = frontdesk_ok && can_cancel(&stay.state);
    let noshow_ok = frontdesk_ok && can_no_show(&stay.state);
    let checkout_ok = frontdesk_ok && can_checkout(&stay.state);
    let assign_ok = frontdesk_ok && can_assign_room(&stay.state);
    let move_ok = frontdesk_ok && can_move_room(&stay.state);
    let guest_ok = frontdesk_ok && can_change_guest(&stay.state);
    let route_ok = frontdesk_ok && can_route_guest_account(&stay.state);
    let got_rooms = rooms.read();
    let (room_opts, rooms_error, rooms_waiting): (Vec<Room>, Option<PmsError>, bool) =
        match view((*got_rooms).as_ref()) {
            View::Wait => (Vec::new(), None, true),
            View::Fail(error) => (Vec::new(), Some(error.clone()), false),
            View::Ready(Some(list)) => (
                list.iter()
                    .filter(|room| {
                        room.active
                            && room.id != stay.room_id
                            && (!move_ok || room.cleanliness == "inspected")
                    })
                    .cloned()
                    .collect(),
                None,
                false,
            ),
            View::Ready(None) => (Vec::new(), None, false),
        };
    let got_guests = guests.read();
    let (guest_opts, guests_error, guests_waiting): (Vec<GuestOption>, Option<PmsError>, bool) =
        match view((*got_guests).as_ref()) {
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
    let (account_opts, accounts_error, accounts_waiting): (
        Vec<GuestAccount>,
        Option<PmsError>,
        bool,
    ) = match view((*got_accounts).as_ref()) {
        View::Wait => (Vec::new(), None, true),
        View::Fail(error) => (Vec::new(), Some(error.clone()), false),
        View::Ready(Some(list)) => (list.clone(), None, false),
        View::Ready(None) => (Vec::new(), None, false),
    };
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
                s.restart();
            }
            None => validation.set(Some(
                "This action could not start safely on this device. Reload the page, then try again."
                    .to_owned(),
            )),
        }
    });
    let retry_submit = Callback::new(move |_: ()| {
        let mut s = submit;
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
                d_room.set(String::new());
                d_room_reason.set(String::new());
                d_noshow.set(String::new());
                d_guest.set(String::new());
                d_account.set(String::new());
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
                            match parse_minor(&d_late.read()) {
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
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let filter = applied.read().clone();
            let cur = cursor.read().clone();
            p.list_rooms_in(&filter, cur.as_deref()).await
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_room(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error, next_cursor) = match view((*got).as_ref()) {
        View::Ready(page) => (room_rows(page), None, page.next_cursor.clone()),
        View::Fail(error) => (Vec::new(), Some(error.clone()), None),
        View::Wait => (Vec::new(), None, None),
    };
    let waiting = (*got).is_none();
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
                    match view((*got_record).as_ref()) {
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
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_room(&want).await
            }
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
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "pms-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(room)) => room_detail(room),
                    View::Ready(None) => not_found("Room not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn StayList(port: Arc<dyn PmsPort>, holding_slug: String) -> Element {
    let mut d_status = use_signal(|| String::new());
    let mut d_q = use_signal(|| String::new());
    let mut d_from = use_signal(|| String::new());
    let mut d_to = use_signal(|| String::new());
    let mut applied = use_signal(|| StayFilter::default());
    let mut form_error = use_signal(|| None::<String>);
    let mut cursor = use_signal(|| None::<String>);
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let filter = applied.read().clone();
            let cur = cursor.read().clone();
            p.list_stays_in(&filter, cur.as_deref()).await
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_stay(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error, next_cursor) = match view((*got).as_ref()) {
        View::Ready(page) => (stay_rows(page), None, page.next_cursor.clone()),
        View::Fail(error) => (Vec::new(), Some(error.clone()), None),
        View::Wait => (Vec::new(), None, None),
    };
    let waiting = (*got).is_none();
    let is_filtered = !applied.read().is_default();
    let want = picked.read().clone();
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
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Reservations & front desk", &holding_slug)}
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
            section { class: "pms-card", aria_label: "Front desk stays",
                h2 { class: "pms-h2", "Front desk stays" }
                if waiting {
                    p { class: "pms-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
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
                if !waiting && list_error.is_none() {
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
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "pms-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(stay)) => rsx! {
                            {stay_detail(stay)}
                            {StayWithRoom(port.clone(), stay.clone())}
                            {StayFolio(port.clone(), stay.clone())}
                            {StayActions(port.clone(), stay.clone(), refresh_stay)}
                        },
                        View::Ready(None) => not_found("Stay not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn StayRecord(
    port: Arc<dyn PmsPort>,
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
                p.get_stay(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh_stay = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Stay", &holding_slug)}
            section { class: "pms-card", aria_label: "Stay record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "pms-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(stay)) => rsx! {
                        {stay_detail(stay)}
                        {StayWithRoom(port.clone(), stay.clone())}
                        {StayFolio(port.clone(), stay.clone())}
                        {StayActions(port.clone(), stay.clone(), refresh_stay)}
                    },
                    View::Ready(None) => not_found("Stay not found"),
                }
            }
        }
    }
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
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let filter = applied.read().clone();
            let cur = cursor.read().clone();
            p.list_tasks_in(&filter, cur.as_deref()).await
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_task(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (page_data, list_error): (Option<HousekeepingPage>, Option<PmsError>) =
        match view((*got).as_ref()) {
            View::Ready(page) => (Some((*page).clone()), None),
            View::Fail(error) => (None, Some(error.clone())),
            View::Wait => (None, None),
        };
    let waiting = (*got).is_none();
    let is_filtered = !applied.read().is_default();
    let want = picked.read().clone();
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
    let visible_tasks: Vec<Task> = match &page_data {
        Some(page) => filter_tasks(&page.items, &task_state_now, &assignee_now),
        None => Vec::new(),
    };
    let rows: Vec<Row> = visible_tasks
        .iter()
        .map(|task| task_row(task, &rooms_now))
        .collect();
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Housekeeping", &holding_slug)}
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
            section { class: "pms-card", aria_label: "Housekeeping tasks",
                h2 { class: "pms-h2", "Housekeeping tasks" }
                if waiting {
                    p { class: "pms-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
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
                if !waiting && list_error.is_none() {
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
                    {TaskCreateForm(port.clone(), rooms_now.clone(), business_now.clone(), can_housekeeping(&permissions_now), refresh_all)}
                    {MaintenancePanel(port.clone(), rooms_now.clone(), blocks_now.clone(), can_maintenance(&permissions_now), refresh_all)}
                }
            }
            if let Some(id) = &want {
                section { class: "pms-card", aria_label: "Housekeeping task record",
                    h2 { class: "pms-h2", "Task {id}" }
                    match view((*got_record).as_ref()) {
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

#[allow(non_snake_case)]
fn NightStartForm(
    port: Arc<dyn PmsPort>,
    page: NightAuditPage,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let blocked = page
        .day_controls
        .as_ref()
        .map(|controls| !controls.blockers.is_empty())
        .unwrap_or(false);
    let can_start = allowed && can_start_night(&page) && !blocked;
    rsx! {
        div { class: "pms-actions",
            p { class: "pms-muted", "Post room charges and start the next day after today's work is complete." }
            if !allowed {
                p { class: "pms-muted", "Day close needs the audit permission in this workspace." }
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
    port: Arc<dyn PmsPort>,
    night: Night,
    allowed: bool,
    done: Callback<()>,
) -> Element {
    let sub = use_section_submit(port);
    use_submit_refresh(sub, done);
    let state = submit_state(&sub);
    let resume_ok = allowed && can_night_resume(&night.state);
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
                    if state.submitting { "Working…" } else { "Resolve and continue" }
                }
            }
            if !allowed {
                p { class: "pms-muted", "Day-close actions need the audit permission in this workspace." }
            } else if !resume_ok {
                p { class: "pms-muted", "This day-close job needs no action while it is {night.state}." }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
pub fn NightAudit(port: Arc<dyn PmsPort>, holding_slug: String) -> Element {
    let mut cursor = use_signal(|| None::<String>);
    let mut picked = use_signal(|| None::<String>);
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let cur = cursor.read().clone();
            p.list_night_audits(cur.as_deref()).await
        }
    });
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_night(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (page_data, list_error): (Option<NightAuditPage>, Option<PmsError>) =
        match view((*got).as_ref()) {
            View::Ready(page) => (Some((*page).clone()), None),
            View::Fail(error) => (None, Some(error.clone())),
            View::Wait => (None, None),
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
    let rows: Vec<Row> = page_data.as_ref().map(|page| night_rows(page)).unwrap_or_default();
    let audit_ok = page_data
        .as_ref()
        .map(|page| can_audit(&page.permissions))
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
                    {NightStartForm(port.clone(), page.clone(), audit_ok, refresh_all)}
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
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "pms-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(night)) => rsx! {
                            {night_detail(night)}
                            {NightActions(port.clone(), night.clone(), audit_ok, refresh_all)}
                        },
                        View::Ready(None) => not_found("Day-close job not found"),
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
                        match parse_minor(&d_opening.read()) {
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
    let mut cursor = use_signal(|| None::<String>);
    let mut picked = use_signal(|| None::<String>);
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let cur = cursor.read().clone();
            p.list_cashier(cur.as_deref()).await
        }
    });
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
    let (page_data, list_error): (Option<CashierPage>, Option<PmsError>) =
        match view((*got).as_ref()) {
            View::Ready(page) => (Some((*page).clone()), None),
            View::Fail(error) => (None, Some(error.clone())),
            View::Wait => (None, None),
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
                    match view((*got_record).as_ref()) {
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
    let first = port.clone();
    let data = use_resource(move || {
        let p = first.clone();
        async move { p.today().await }
    });
    let got = data.read();
    let ready_counts = match view((*got).as_ref()) {
        View::Ready(data) => Some(today_counts(data)),
        _ => None,
    };
    let ready_work = match view((*got).as_ref()) {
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
            match view((*got).as_ref()) {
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
            p { class: "pms-muted", "Payments, deposits, transfers and refunds are not offered by the hotel server on this path yet, so they cannot be started here." }
            {submit_feedback(&sub, &state)}
        }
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
pub fn GuestAccounts(port: Arc<dyn PmsPort>, holding_slug: String) -> Element {
    let mut d_status = use_signal(String::new);
    let mut d_q = use_signal(String::new);
    let mut d_from = use_signal(String::new);
    let mut d_to = use_signal(String::new);
    let mut applied = use_signal(|| AccountFilter::default());
    let mut form_error = use_signal(|| None::<String>);
    let mut cursor = use_signal(|| None::<String>);
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let filter = applied.read().clone();
            let cur = cursor.read().clone();
            p.list_guest_accounts_in(&filter, cur.as_deref()).await
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_guest_account(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (page_data, list_error): (Option<GuestAccountPage>, Option<PmsError>) =
        match view((*got).as_ref()) {
            View::Ready(page) => (Some((*page).clone()), None),
            View::Fail(error) => (None, Some(error.clone())),
            View::Wait => (None, None),
        };
    let waiting = (*got).is_none();
    let is_filtered = !applied.read().is_default();
    let want = picked.read().clone();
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
    let permissions_now: Vec<String> = page_data.as_ref().map(|page| page.permissions.clone()).unwrap_or_default();
    let rows: Vec<Row> = page_data
        .as_ref()
        .map(|page| {
            page.items
                .iter()
                .map(|account| account_row(account, ""))
                .collect()
        })
        .unwrap_or_default();
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Guest accounts", &holding_slug)}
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
            section { class: "pms-card", aria_label: "Guest accounts",
                h2 { class: "pms-h2", "Guest accounts" }
                if waiting {
                    p { class: "pms-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "pms-empty",
                        p { class: "pms-empty-title", "No guest accounts match" }
                        p { class: "pms-muted", "A guest account is created when a reservation is confirmed." }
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
            if let Some(id) = &want {
                section { class: "pms-card", aria_label: "Guest account record",
                    h2 { class: "pms-h2", "Guest account {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "pms-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! {
                            {account_detail(detail)}
                            {ChargeAddForm(port.clone(), detail.account.clone(), can_cashier(&permissions_now), refresh_all)}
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
    let mut d_q = use_signal(String::new);
    let mut applied = use_signal(GuestFilter::default);
    let mut form_error = use_signal(|| None::<String>);
    let mut cursor = use_signal(|| None::<String>);
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let filter = applied.read().clone();
            let cur = cursor.read().clone();
            p.list_guests_in(&filter, cur.as_deref()).await
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_guest(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (page_data, list_error): (Option<GuestPage>, Option<PmsError>) =
        match view((*got).as_ref()) {
            View::Ready(page) => (Some((*page).clone()), None),
            View::Fail(error) => (None, Some(error.clone())),
            View::Wait => (None, None),
        };
    let waiting = (*got).is_none();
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
                    match view((*got_record).as_ref()) {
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
                                    rooms: vec![line],
                                }));
                            }
                        }
                        let _ = &business_date;
                    },
                    if state.submitting { "Working…" } else { "Create reservation" }
                }
            }
            {submit_feedback(&sub, &state)}
        }
    }
}

#[allow(non_snake_case)]
fn ReservationActions(
    port: Arc<dyn PmsPort>,
    detail: ReservationDetail,
    done: Callback<()>,
) -> Element {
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
    let mut d_status = use_signal(String::new);
    let mut d_q = use_signal(String::new);
    let mut d_from = use_signal(String::new);
    let mut d_to = use_signal(String::new);
    let mut applied = use_signal(|| ReservationFilter::default());
    let mut form_error = use_signal(|| None::<String>);
    let mut cursor = use_signal(|| None::<String>);
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let filter = applied.read().clone();
            let cur = cursor.read().clone();
            p.list_reservations_in(&filter, cur.as_deref()).await
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_reservation(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (page_data, list_error): (Option<ReservationPage>, Option<PmsError>) =
        match view((*got).as_ref()) {
            View::Ready(page) => (Some((*page).clone()), None),
            View::Fail(error) => (None, Some(error.clone())),
            View::Wait => (None, None),
        };
    let waiting = (*got).is_none();
    let is_filtered = !applied.read().is_default();
    let want = picked.read().clone();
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
    let business_now: String = page_data.as_ref().map(|page| page.business_date.clone()).unwrap_or_default();
    let permissions_now: Vec<String> = page_data.as_ref().map(|page| page.permissions.clone()).unwrap_or_default();
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Reservations", &holding_slug)}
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
                if !waiting && list_error.is_none() && rows.is_empty() {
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
                if !waiting && list_error.is_none() {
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
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "pms-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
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

#[allow(non_snake_case)]
pub fn ReservationRecord(
    port: Arc<dyn PmsPort>,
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
                p.get_reservation(&want).await
            }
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
    rsx! {
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Reservation", &holding_slug)}
            section { class: "pms-card", aria_label: "Reservation record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "pms-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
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
