use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    PmsError, PmsPort, ROOM_STATUSES, Room, RoomFilter, RoomPage, STAY_STATUSES, Stay,
    StayFilter, StayPage, nights_between, page_no, prev_cursor,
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
                    },
                    View::Ready(None) => not_found("Stay not found"),
                }
            }
        }
    }
}
