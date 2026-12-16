use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{PmsError, PmsPort, Room, RoomPage, Stay, StayPage};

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
    rsx! {
        dl { class: "pms-fields",
            div { class: "pms-field", dt { "State" } dd { "{stay.state}" } }
            div { class: "pms-field", dt { "Guest" } dd { "{stay.guest_id}" } }
            div { class: "pms-field", dt { "Room" } dd { "{stay.room_id}" } }
            div { class: "pms-field", dt { "Arrival" } dd { "{stay.arrival}" } }
            div { class: "pms-field", dt { "Departure" } dd { "{stay.departure}" } }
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

#[allow(non_snake_case)]
pub fn RoomList(port: Arc<dyn PmsPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_rooms(None).await }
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
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (room_rows(page), None),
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
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Rooms", &holding_slug)}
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
                        p { class: "pms-empty-title", "No rooms yet" }
                        p { class: "pms-muted", "New rooms will appear here as soon as they arrive." }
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
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_stays(None).await }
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
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (stay_rows(page), None),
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
        div { class: "pms-root",
            style { "{CSS}" }
            {head("Front desk stays", &holding_slug)}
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
                        p { class: "pms-empty-title", "No stays yet" }
                        p { class: "pms-muted", "New stays will appear here as soon as they arrive." }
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
            if let Some(id) = &want {
                section { class: "pms-card", aria_label: "Stay record",
                    h2 { class: "pms-h2", "Stay {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "pms-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(stay)) => stay_detail(stay),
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
                    View::Ready(Some(stay)) => stay_detail(stay),
                    View::Ready(None) => not_found("Stay not found"),
                }
            }
        }
    }
}
