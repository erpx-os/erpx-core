use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Folio, GuestOption, PmsError, PmsPort, ROOM_STATUSES, Room, RoomFilter, RoomPage, STAY_STATUSES, Stay,
    StayAction, StayFilter, StayIntent, StayPage, can_assign_room, can_cancel, can_check_in,
    can_change_guest, can_checkout, can_frontdesk, can_move_room, can_no_show,
    nights_between, page_no, parse_minor, prev_cursor,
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
        || can_change_guest(&stay.state);
    let checkin_ok = frontdesk_ok && can_check_in(&stay.state);
    let cancel_ok = frontdesk_ok && can_cancel(&stay.state);
    let noshow_ok = frontdesk_ok && can_no_show(&stay.state);
    let checkout_ok = frontdesk_ok && can_checkout(&stay.state);
    let assign_ok = frontdesk_ok && can_assign_room(&stay.state);
    let move_ok = frontdesk_ok && can_move_room(&stay.state);
    let guest_ok = frontdesk_ok && can_change_guest(&stay.state);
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
