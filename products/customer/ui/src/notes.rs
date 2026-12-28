use std::sync::Arc;

use dioxus::prelude::*;
use serde_json::Value;

use crate::port::{CustomerError, CustomerPort, stale_org_error};
use crate::screens::{
    View, error_line, fail_block, mint_key, org_changed, refreshable, retryable, scoped_stamp,
    view,
};
use crate::tickets::format_day;

pub const NOTE_CHANNELS: [&str; 4] = ["phone", "email", "meeting", "other"];
pub const NOTE_ACTIONS: [&str; 2] = ["correct", "archive"];
const MAX_SAFE: i64 = 9_007_199_254_740_991;
const MAX_NOTES: usize = 500;
const MAX_HISTORY: usize = 1000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteSource {
    pub id: String,
    pub name: String,
    pub code: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteOrder {
    pub id: String,
    pub party_id: String,
    pub party_name: String,
    pub number: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteRow {
    pub id: String,
    pub customer_id: String,
    pub order_id: Option<String>,
    pub channel: String,
    pub occurred_at: i64,
    pub body: String,
    pub status: String,
    pub version: i64,
    pub created_by: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub can_change: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteHistory {
    pub id: String,
    pub note_id: String,
    pub version: i64,
    pub action: String,
    pub body: String,
    pub reason: String,
    pub actor_id: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotesView {
    pub customer: NoteSource,
    pub order: Option<NoteOrder>,
    pub notes: Vec<NoteRow>,
    pub history: Vec<NoteHistory>,
    pub can_create: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteResult {
    pub id: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteCreateInput {
    pub customer_id: Option<String>,
    pub order_id: Option<String>,
    pub expected_version: i64,
    pub channel: String,
    pub occurred_at: i64,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteChangeInput {
    pub id: String,
    pub expected_version: i64,
    pub action: String,
    pub body: String,
    pub reason: String,
}

impl NotesView {
    pub fn create_source(&self) -> (Option<String>, Option<String>, i64) {
        match &self.order {
            Some(order) => (None, Some(order.id.clone()), order.version),
            None => (
                Some(self.customer.id.clone()),
                None,
                self.customer.version,
            ),
        }
    }
}

pub fn note_history<'a>(view: &'a NotesView, note_id: &str) -> Vec<&'a NoteHistory> {
    view.history
        .iter()
        .filter(|row| row.note_id == note_id)
        .collect()
}

fn bad_view() -> CustomerError {
    CustomerError::Unavailable("invalid customer contact notes".into())
}

fn bad_result() -> CustomerError {
    CustomerError::Unavailable("invalid contact note result".into())
}

fn stale_change_error() -> CustomerError {
    CustomerError::Conflict("Refresh the contact note before changing it.".into())
}

fn note_change_retryable(error: &CustomerError) -> bool {
    !matches!(error, CustomerError::Conflict(_)) && retryable(error)
}

fn keep_change_draft(ch_note: Option<&str>, id: &str, draft: &str) -> bool {
    ch_note == Some(id) && !draft.is_empty()
}

fn valid_id(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 200 && !value.chars().any(char::is_control)
}

fn text_req(row: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| row.get(*key))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn int_req(row: &Value, keys: &[&str]) -> Option<i64> {
    keys.iter()
        .find_map(|key| row.get(*key))
        .and_then(Value::as_i64)
}

fn bool_req(row: &Value, keys: &[&str]) -> Option<bool> {
    keys.iter()
        .find_map(|key| row.get(*key))
        .and_then(Value::as_bool)
}

fn bounded_note_text(value: &str) -> bool {
    let count = value.chars().count();
    (3..=4000).contains(&count) && !value.chars().any(char::is_control)
}

fn source_of(row: &Value) -> Option<NoteSource> {
    let customer = NoteSource {
        id: text_req(row, &["id"])?,
        name: text_req(row, &["name"])?,
        code: text_req(row, &["code"])?,
        version: int_req(row, &["version"])?,
    };
    (valid_id(&customer.id) && customer.version >= 1).then_some(customer)
}

fn order_of(row: &Value) -> Option<NoteOrder> {
    let order = NoteOrder {
        id: text_req(row, &["id"])?,
        party_id: text_req(row, &["partyId", "party_id"])?,
        party_name: text_req(row, &["partyName", "party_name"])?,
        number: text_req(row, &["number"])?,
        version: int_req(row, &["version"])?,
    };
    (valid_id(&order.id) && valid_id(&order.party_id) && order.version >= 1).then_some(order)
}

fn note_of(row: &Value, customer_id: &str) -> Option<NoteRow> {
    let note = NoteRow {
        id: text_req(row, &["id"])?,
        customer_id: text_req(row, &["customerId", "customer_id"])?,
        order_id: match row.get("orderId").or_else(|| row.get("order_id")) {
            Some(Value::String(value)) => Some(value.clone()),
            Some(Value::Null) | None => None,
            Some(_) => return None,
        },
        channel: text_req(row, &["channel"])?,
        occurred_at: int_req(row, &["occurredAt", "occurred_at"])?,
        body: text_req(row, &["body"])?,
        status: text_req(row, &["status"])?,
        version: int_req(row, &["version"])?,
        created_by: text_req(row, &["createdBy", "created_by"])?,
        created_at: int_req(row, &["createdAt", "created_at"])?,
        updated_at: int_req(row, &["updatedAt", "updated_at"])?,
        can_change: bool_req(row, &["canChange", "can_change"])?,
    };
    if !valid_id(&note.id)
        || note.customer_id != customer_id
        || note
            .order_id
            .as_deref()
            .is_some_and(|id| !valid_id(id))
        || !NOTE_CHANNELS.contains(&note.channel.as_str())
        || !(0..=MAX_SAFE).contains(&note.occurred_at)
        || !bounded_note_text(&note.body)
        || note.status.is_empty()
        || note.status.chars().count() > 64
        || note.status.chars().any(char::is_control)
        || note.version < 1
        || !valid_id(&note.created_by)
        || note.created_at < 0
        || note.updated_at < 0
    {
        return None;
    }
    Some(note)
}

fn history_of(row: &Value) -> Option<NoteHistory> {
    let entry = NoteHistory {
        id: text_req(row, &["id"])?,
        note_id: text_req(row, &["noteId", "note_id"])?,
        version: int_req(row, &["version"])?,
        action: text_req(row, &["action"])?,
        body: text_req(row, &["body"])?,
        reason: text_req(row, &["reason"])?,
        actor_id: text_req(row, &["actorId", "actor_id"])?,
        created_at: int_req(row, &["createdAt", "created_at"])?,
    };
    if !valid_id(&entry.id)
        || !valid_id(&entry.note_id)
        || entry.version < 1
        || entry.action.is_empty()
        || entry.action.chars().count() > 64
        || entry.action.chars().any(char::is_control)
        || !bounded_note_text(&entry.body)
        || !bounded_note_text(&entry.reason)
        || !valid_id(&entry.actor_id)
        || entry.created_at < 0
    {
        return None;
    }
    Some(entry)
}

pub(crate) fn notes_view_of(data: &Value, customer_id: &str) -> Result<NotesView, CustomerError> {
    let customer = data
        .get("customer")
        .and_then(source_of)
        .filter(|source| source.id == customer_id)
        .ok_or_else(bad_view)?;
    let order = match data.get("order") {
        Some(Value::Null) | None => None,
        Some(row) => Some(order_of(row).ok_or_else(bad_view)?),
    };
    let note_rows = data
        .get("notes")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= MAX_NOTES)
        .ok_or_else(bad_view)?;
    let mut notes = Vec::new();
    for row in note_rows {
        let note = note_of(row, &customer.id).ok_or_else(bad_view)?;
        if notes.iter().any(|seen: &NoteRow| seen.id == note.id) {
            return Err(bad_view());
        }
        notes.push(note);
    }
    let history_rows = data
        .get("history")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= MAX_HISTORY)
        .ok_or_else(bad_view)?;
    let mut history = Vec::new();
    for row in history_rows {
        let entry = history_of(row).ok_or_else(bad_view)?;
        if history
            .iter()
            .any(|seen: &NoteHistory| seen.id == entry.id)
        {
            return Err(bad_view());
        }
        history.push(entry);
    }
    let can_create = bool_req(data, &["canCreate", "can_create"]).ok_or_else(bad_view)?;
    Ok(NotesView {
        customer,
        order,
        notes,
        history,
        can_create,
    })
}

pub(crate) fn notes_view_for_order_of(
    data: &Value,
    order_id: &str,
) -> Result<NotesView, CustomerError> {
    if !valid_id(order_id) {
        return Err(bad_view());
    }
    let customer_id = data
        .get("customer")
        .and_then(source_of)
        .map(|source| source.id)
        .ok_or_else(bad_view)?;
    let view = notes_view_of(data, &customer_id)?;
    match &view.order {
        Some(order) if order.id == order_id && order.party_id == view.customer.id => {}
        _ => return Err(bad_view()),
    }
    if view
        .notes
        .iter()
        .any(|note| note.order_id.as_deref() != Some(order_id))
    {
        return Err(bad_view());
    }
    Ok(view)
}

pub(crate) fn note_result_of(data: &Value) -> Result<NoteResult, CustomerError> {
    let result = NoteResult {
        id: text_req(data, &["id"]).ok_or_else(bad_result)?,
        version: int_req(data, &["version"]).ok_or_else(bad_result)?,
        status: text_req(data, &["status"]).ok_or_else(bad_result)?,
    };
    if !valid_id(&result.id)
        || result.version < 1
        || result.status.is_empty()
        || result.status.chars().count() > 64
        || result.status.chars().any(char::is_control)
    {
        return Err(bad_result());
    }
    Ok(result)
}

pub fn note_body_error(body: &str) -> Option<String> {
    if bounded_note_text(body) {
        None
    } else {
        Some("Record a contact summary between 3 and 4000 characters.".to_owned())
    }
}

pub fn note_change_error(body: &str, reason: &str) -> Option<String> {
    if bounded_note_text(body) && bounded_note_text(reason) {
        None
    } else {
        Some("Record a summary and reason between 3 and 4000 characters.".to_owned())
    }
}

pub fn channel_label(channel: &str) -> &str {
    match channel {
        "phone" => "Phone",
        "email" => "Email",
        "meeting" => "Meeting",
        "other" => "Other",
        _ => channel,
    }
}

pub fn create_note_body(input: &NoteCreateInput) -> Result<String, CustomerError> {
    let invalid = |message: &str| CustomerError::Invalid(message.to_owned());
    if input.order_id.is_some() == input.customer_id.is_some() {
        return Err(invalid("Choose exactly one order or customer source."));
    }
    let source = input.order_id.as_deref().or(input.customer_id.as_deref()).unwrap_or_default();
    if !valid_id(source) {
        return Err(invalid("Choose an available source."));
    }
    if !(1..=MAX_SAFE).contains(&input.expected_version) {
        return Err(invalid(
            "Refresh the Customer 360 record before recording a note.",
        ));
    }
    if !NOTE_CHANNELS.contains(&input.channel.as_str()) {
        return Err(invalid("Choose an available contact channel."));
    }
    if !(0..=MAX_SAFE).contains(&input.occurred_at) {
        return Err(invalid("Record a contact that already happened."));
    }
    if !bounded_note_text(&input.body) {
        return Err(invalid(
            "Record a contact summary between 3 and 4000 characters.",
        ));
    }
    let mut body = serde_json::json!({
        "expectedVersion": input.expected_version,
        "channel": input.channel,
        "occurredAt": input.occurred_at,
        "body": input.body,
    });
    if let Some(customer_id) = &input.customer_id {
        body["customerId"] = Value::String(customer_id.clone());
    }
    if let Some(order_id) = &input.order_id {
        body["orderId"] = Value::String(order_id.clone());
    }
    Ok(body.to_string())
}

pub fn change_note_body(input: &NoteChangeInput) -> Result<String, CustomerError> {
    let invalid = |message: &str| CustomerError::Invalid(message.to_owned());
    if !valid_id(&input.id) {
        return Err(invalid("Choose an available contact note."));
    }
    if !(1..=MAX_SAFE).contains(&input.expected_version) {
        return Err(invalid("Refresh the contact note before changing it."));
    }
    if !NOTE_ACTIONS.contains(&input.action.as_str()) {
        return Err(invalid("Choose correct or archive."));
    }
    if !bounded_note_text(&input.body) || !bounded_note_text(&input.reason) {
        return Err(invalid(
            "Record a summary and reason between 3 and 4000 characters.",
        ));
    }
    Ok(serde_json::json!({
        "id": input.id,
        "expectedVersion": input.expected_version,
        "action": input.action,
        "body": input.body,
        "reason": input.reason,
    })
    .to_string())
}

fn leap(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let shifted = if month <= 2 { year - 1 } else { year };
    let era = if shifted >= 0 { shifted } else { shifted - 399 } / 400;
    let yoe = shifted - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

pub fn occurred_ms(text: &str) -> Option<i64> {
    let text = text.trim();
    let bytes = text.as_bytes();
    if !matches!(bytes.len(), 16 | 19)
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || (bytes.len() == 19 && bytes[16] != b':')
    {
        return None;
    }
    for (index, byte) in bytes.iter().enumerate() {
        if !matches!(index, 4 | 7 | 10 | 13 | 16) && !byte.is_ascii_digit() {
            return None;
        }
    }
    let year: i64 = text[0..4].parse().ok()?;
    let month: i64 = text[5..7].parse().ok()?;
    let day: i64 = text[8..10].parse().ok()?;
    let hour: i64 = text[11..13].parse().ok()?;
    let minute: i64 = text[14..16].parse().ok()?;
    let second: i64 = if bytes.len() == 19 {
        text[17..19].parse().ok()?
    } else {
        0
    };
    if !(1..=12).contains(&month) || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let month_days = [
        31,
        if leap(year) { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if day < 1 || day > month_days[(month - 1) as usize] {
        return None;
    }
    let ms = ((days_from_civil(year, month, day) * 24 + hour) * 60 + minute) * 60_000
        + second * 1000;
    ((0..=MAX_SAFE).contains(&ms)).then_some(ms)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteCreateIntent {
    pub input: NoteCreateInput,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoteCreateView {
    Hidden,
    Ready,
    Sending,
    Recorded(NoteResult),
    Failed(CustomerError),
}

pub fn note_create_view_for(
    can_create: bool,
    intent: Option<&NoteCreateIntent>,
    result: Option<&Result<Option<NoteResult>, CustomerError>>,
) -> NoteCreateView {
    if let Some(intent) = intent {
        return match result {
            None => NoteCreateView::Sending,
            Some(Ok(Some(outcome))) => {
                if outcome.id == format!("contact-{}", intent.key)
                    && outcome.version == 1
                    && outcome.status == "active"
                {
                    NoteCreateView::Recorded(outcome.clone())
                } else {
                    NoteCreateView::Failed(bad_result())
                }
            }
            Some(Ok(None)) => NoteCreateView::Sending,
            Some(Err(error)) => NoteCreateView::Failed(error.clone()),
        };
    }
    if can_create {
        NoteCreateView::Ready
    } else {
        NoteCreateView::Hidden
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteChangeIntent {
    pub input: NoteChangeInput,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoteChangeView {
    Hidden,
    Ready,
    Sending,
    Recorded(NoteResult),
    Failed(CustomerError),
}

pub fn note_change_view_for(
    note: &NoteRow,
    open: bool,
    intent: Option<&NoteChangeIntent>,
    result: Option<&Result<Option<NoteResult>, CustomerError>>,
) -> NoteChangeView {
    if let Some(intent) = intent {
        if intent.input.id == note.id {
            if intent.input.expected_version == note.version {
                return match result {
                    None => NoteChangeView::Sending,
                    Some(Ok(Some(outcome))) => {
                        if outcome.id == note.id {
                            NoteChangeView::Recorded(outcome.clone())
                        } else {
                            NoteChangeView::Failed(bad_result())
                        }
                    }
                    Some(Ok(None)) => NoteChangeView::Sending,
                    Some(Err(error)) => NoteChangeView::Failed(error.clone()),
                };
            }
            return match result {
                Some(Ok(Some(outcome)))
                    if outcome.id == note.id
                        && outcome.version == intent.input.expected_version + 1 =>
                {
                    NoteChangeView::Recorded(outcome.clone())
                }
                Some(Ok(Some(_))) => NoteChangeView::Failed(bad_result()),
                Some(Err(error)) => NoteChangeView::Failed(error.clone()),
                _ => NoteChangeView::Failed(stale_change_error()),
            };
        }
        return NoteChangeView::Hidden;
    }
    if note_changeable(note) && open {
        NoteChangeView::Ready
    } else {
        NoteChangeView::Hidden
    }
}

pub fn note_changeable(note: &NoteRow) -> bool {
    note.can_change && note.status == "active"
}

pub fn note_archived(note: &NoteRow) -> bool {
    note.status == "archived"
}

fn outcome_stale(
    org_before: &Option<String>,
    org_now: &Option<String>,
    stamp_before: &str,
    stamp_now: &str,
) -> bool {
    org_changed(org_before, org_now) || stamp_before != stamp_now
}

fn source_key(customer: &Option<String>, order: &Option<String>) -> String {
    match (customer, order) {
        (Some(id), None) => format!("customer:{id}"),
        (None, Some(id)) => format!("order:{id}"),
        _ => "invalid".to_owned(),
    }
}

fn result_stale(
    org_before: &Option<String>,
    org_now: &Option<String>,
    stamp_before: &str,
    stamp_now: &str,
    source_before: &str,
    source_now: &str,
) -> bool {
    outcome_stale(org_before, org_now, stamp_before, stamp_now) || source_before != source_now
}

pub fn recorded_readback_marker(
    stamp: &str,
    create: &NoteCreateView,
    changes: &[NoteChangeView],
) -> Option<String> {
    if let NoteCreateView::Recorded(outcome) = create {
        return Some(format!("{stamp}|create:{}@{}", outcome.id, outcome.version));
    }
    changes.iter().find_map(|change| match change {
        NoteChangeView::Recorded(outcome) => {
            Some(format!("{stamp}|change:{}@{}", outcome.id, outcome.version))
        }
        _ => None,
    })
}

pub fn notes_revoked(create: &NoteCreateView, changes: &[NoteChangeView]) -> bool {
    matches!(create, NoteCreateView::Failed(CustomerError::Unauthorized))
        || changes
            .iter()
            .any(|change| matches!(change, NoteChangeView::Failed(CustomerError::Unauthorized)))
}

pub fn note_create_key() -> Option<String> {
    mint_key("note")
}

pub fn note_change_key() -> Option<String> {
    mint_key("chg")
}

fn channel_options(current: &str, on_pick: Callback<String>, disabled: bool) -> Element {
    rsx! {
        select {
            class: "cus-input",
            disabled,
            onchange: move |event| on_pick.call(event.value()),
            for channel in NOTE_CHANNELS {
                option {
                    key: "{channel}",
                    value: "{channel}",
                    selected: current == channel,
                    "{channel_label(channel)}"
                }
            }
        }
    }
}

fn create_section(
    state: &NoteCreateView,
    chan: &str,
    when_text: &str,
    text: &str,
    on_chan: Callback<String>,
    on_when: Callback<String>,
    on_text: Callback<String>,
    on_submit: Callback<()>,
    on_retry: Callback<()>,
    on_refresh: Callback<()>,
) -> Element {
    match state {
        NoteCreateView::Hidden => rsx! {
            span {}
        },
        NoteCreateView::Ready => rsx! {
            div { class: "cus-ack",
                p { class: "cus-muted", "Record a contact with this customer. Your permission is checked again when the note is saved." }
                label { class: "cus-support-label", r#for: "cus-note-channel", "Channel" }
                {channel_options(chan, on_chan, false)}
                label { class: "cus-support-label", r#for: "cus-note-when", "Contact time" }
                input {
                    id: "cus-note-when",
                    class: "cus-input",
                    r#type: "datetime-local",
                    value: "{when_text}",
                    oninput: move |event| on_when.call(event.value()),
                }
                label { class: "cus-support-label", r#for: "cus-note-body", "Contact summary" }
                textarea {
                    id: "cus-note-body",
                    class: "cus-input",
                    rows: "3",
                    value: "{text}",
                    placeholder: "Summarize the contact",
                    oninput: move |event| on_text.call(event.value()),
                }
                if note_body_error(text).is_some() && !text.is_empty() {
                    p { class: "cus-error", role: "alert", "{note_body_error(text).unwrap_or_default()}" }
                }
                div { class: "cus-ack-actions",
                    button {
                        class: "cus-btn",
                        type: "button",
                        disabled: note_body_error(text).is_some() || occurred_ms(when_text).is_none(),
                        onclick: move |_| on_submit.call(()),
                        "Save internal note"
                    }
                }
            }
        },
        NoteCreateView::Sending => rsx! {
            div { class: "cus-ack",
                p { class: "cus-muted", role: "status", "Saving contact note…" }
                {channel_options(chan, on_chan.clone(), true)}
                input {
                    class: "cus-input",
                    r#type: "datetime-local",
                    value: "{when_text}",
                    disabled: true,
                }
                textarea {
                    class: "cus-input",
                    rows: "3",
                    value: "{text}",
                    disabled: true,
                }
                div { class: "cus-ack-actions",
                    button {
                        class: "cus-btn",
                        type: "button",
                        disabled: true,
                        "Saving…"
                    }
                }
            }
        },
        NoteCreateView::Recorded(outcome) => rsx! {
            div { class: "cus-ack", role: "status",
                p { class: "cus-empty-title", "Contact note saved" }
                p { class: "cus-muted", "Note recorded {outcome.id} ({outcome.status}). Reload the notes to review the updated record." }
                div { class: "cus-ack-actions",
                    button {
                        class: "cus-btn cus-btn-ghost",
                        type: "button",
                        onclick: move |_| on_refresh.call(()),
                        "Reload notes"
                    }
                }
            }
        },
        NoteCreateView::Failed(error) => rsx! {
            div { class: "cus-ack",
                textarea {
                    class: "cus-input",
                    rows: "3",
                    value: "{text}",
                    disabled: true,
                }
                div { class: "cus-load-error",
                    p { class: "cus-error", role: "alert", "{error_line(error)}" }
                    div { class: "cus-ack-actions",
                        if retryable(error) {
                            button {
                                class: "cus-btn cus-btn-ghost",
                                type: "button",
                                onclick: move |_| on_retry.call(()),
                                "Try again"
                            }
                        }
                        if refreshable(error) {
                            button {
                                class: "cus-btn cus-btn-ghost",
                                type: "button",
                                onclick: move |_| on_refresh.call(()),
                                "Refresh notes"
                            }
                        }
                    }
                }
            }
        },
    }
}

fn change_section(
    note: &NoteRow,
    state: &NoteChangeView,
    action: &str,
    text: &str,
    reason: &str,
    on_action: Callback<String>,
    on_text: Callback<String>,
    on_reason: Callback<String>,
    on_open: Callback<String>,
    on_submit: Callback<()>,
    on_retry: Callback<()>,
    on_refresh: Callback<()>,
) -> Element {
    match state {
        NoteChangeView::Hidden => {
            if note_changeable(note) {
                let id = note.id.clone();
                rsx! {
                    div { class: "cus-ack-actions",
                        button {
                            class: "cus-btn cus-btn-ghost",
                            type: "button",
                            onclick: move |_| on_open.call(id.clone()),
                            "Correct or archive"
                        }
                    }
                }
            } else {
                rsx! {
                    span {}
                }
            }
        }
        NoteChangeView::Ready => rsx! {
            div { class: "cus-ack",
                label { class: "cus-support-label", "Action" }
                select {
                    class: "cus-input",
                    onchange: move |event| on_action.call(event.value()),
                    option { value: "correct", selected: action == "correct", "Correct note" }
                    option { value: "archive", selected: action == "archive", "Archive note" }
                }
                label { class: "cus-support-label", "Corrected summary" }
                textarea {
                    class: "cus-input",
                    rows: "3",
                    value: "{text}",
                    oninput: move |event| on_text.call(event.value()),
                }
                label { class: "cus-support-label", "Reason" }
                textarea {
                    class: "cus-input",
                    rows: "2",
                    value: "{reason}",
                    placeholder: "Why is this change being made",
                    oninput: move |event| on_reason.call(event.value()),
                }
                if note_change_error(text, reason).is_some() && !reason.is_empty() {
                    p { class: "cus-error", role: "alert", "{note_change_error(text, reason).unwrap_or_default()}" }
                }
                div { class: "cus-ack-actions",
                    button {
                        class: "cus-btn",
                        type: "button",
                        disabled: note_change_error(text, reason).is_some(),
                        onclick: move |_| on_submit.call(()),
                        "Save with history"
                    }
                }
            }
        },
        NoteChangeView::Sending => rsx! {
            div { class: "cus-ack",
                p { class: "cus-muted", role: "status", "Saving contact note…" }
                textarea {
                    class: "cus-input",
                    rows: "3",
                    value: "{text}",
                    disabled: true,
                }
                div { class: "cus-ack-actions",
                    button {
                        class: "cus-btn",
                        type: "button",
                        disabled: true,
                        "Saving…"
                    }
                }
            }
        },
        NoteChangeView::Recorded(outcome) => rsx! {
            div { class: "cus-ack", role: "status",
                p { class: "cus-empty-title", "Contact note updated" }
                p { class: "cus-muted", "Note recorded {outcome.id} ({outcome.status}). Reload the notes to review the updated record." }
                div { class: "cus-ack-actions",
                    button {
                        class: "cus-btn cus-btn-ghost",
                        type: "button",
                        onclick: move |_| on_refresh.call(()),
                        "Reload notes"
                    }
                }
            }
        },
        NoteChangeView::Failed(error) => rsx! {
            div { class: "cus-ack",
                textarea {
                    class: "cus-input",
                    rows: "3",
                    value: "{text}",
                    disabled: true,
                }
                div { class: "cus-load-error",
                    p { class: "cus-error", role: "alert", "{error_line(error)}" }
                    div { class: "cus-ack-actions",
                        if note_change_retryable(error) {
                            button {
                                class: "cus-btn cus-btn-ghost",
                                type: "button",
                                onclick: move |_| on_retry.call(()),
                                "Try again"
                            }
                        }
                        if refreshable(error) {
                            button {
                                class: "cus-btn cus-btn-ghost",
                                type: "button",
                                onclick: move |_| on_refresh.call(()),
                                "Refresh notes"
                            }
                        }
                    }
                }
            }
        },
    }
}

fn history_block(
    view: &NotesView,
    note: &NoteRow,
    open: bool,
    on_toggle: Callback<String>,
) -> Element {
    let rows = note_history(view, &note.id);
    if rows.is_empty() {
        return rsx! {
            span {}
        };
    }
    let id = note.id.clone();
    let count = rows.len();
    rsx! {
        div { class: "cus-ack-actions",
            button {
                class: "cus-btn cus-btn-ghost",
                type: "button",
                aria_pressed: if open { "true" } else { "false" },
                onclick: move |_| on_toggle.call(id.clone()),
                "Change history ({count})"
            }
        }
        if open {
            div {
                for entry in rows {
                    div { key: "{entry.id}", class: "cus-note-history",
                        p { class: "cus-note-meta",
                            "Version {entry.version} · {entry.action} · {entry.actor_id} · {entry.reason}"
                        }
                        p { class: "cus-note-body", "{entry.body}" }
                    }
                }
            }
        }
    }
}

fn local_create_view(
    loaded: &NotesView,
    intent: Option<&NoteCreateIntent>,
    local: Option<&CustomerError>,
    result: Option<&Result<Option<NoteResult>, CustomerError>>,
) -> NoteCreateView {
    if intent.is_none() {
        if let Some(error) = local {
            return NoteCreateView::Failed(error.clone());
        }
    }
    note_create_view_for(loaded.can_create, intent, result)
}

fn local_change_view(
    note: &NoteRow,
    open: bool,
    intent: Option<&NoteChangeIntent>,
    local: Option<&CustomerError>,
    result: Option<&Result<Option<NoteResult>, CustomerError>>,
) -> NoteChangeView {
    let matches = intent.is_some_and(|seen| {
        seen.input.id == note.id && seen.input.expected_version == note.version
    });
    if !matches && open {
        if let Some(error) = local {
            return NoteChangeView::Failed(error.clone());
        }
    }
    note_change_view_for(note, open, intent, result)
}

#[allow(non_snake_case)]
pub fn CustomerNotes(port: Arc<dyn CustomerPort>, customer_id: String) -> Element {
    notes_body(port, Some(customer_id), None)
}

#[allow(non_snake_case)]
pub fn CustomerOrderNotes(port: Arc<dyn CustomerPort>, order_id: String) -> Element {
    notes_body(port, None, Some(order_id))
}

fn notes_body(
    port: Arc<dyn CustomerPort>,
    customer_id: Option<String>,
    order_id: Option<String>,
) -> Element {
    let want_source = source_key(&customer_id, &order_id);
    let scope = use_signal(|| (port.clone(), scoped_stamp(&port), want_source.clone()));
    let want_customer = customer_id.clone();
    let want_order = order_id.clone();
    let load = use_resource(move || {
        let want_customer = want_customer.clone();
        let want_order = want_order.clone();
        async move {
            let (p, stamp, source) = scope.read().clone();
            let org = p.active_organization();
            let outcome = match (&want_order, &want_customer) {
                (Some(order), None) => p.list_notes_for_order(order).await,
                (None, Some(customer)) => p.list_notes(customer).await,
                _ => Err(CustomerError::Invalid(
                    "Choose exactly one order or customer source.".into(),
                )),
            };
            let now = scope.read().clone();
            let outcome = if result_stale(
                &org,
                &p.active_organization(),
                &stamp,
                &scoped_stamp(&p),
                &source,
                &now.2,
            ) {
                Err(stale_org_error())
            } else {
                outcome
            };
            (stamp, source, outcome)
        }
    });
    let mut create_intent = use_signal(|| None::<NoteCreateIntent>);
    let mut create_local = use_signal(|| None::<CustomerError>);
    let mut chan = use_signal(|| "phone".to_owned());
    let mut when = use_signal(String::new);
    let mut draft = use_signal(String::new);
    let create_port = port.clone();
    let create_submit = use_resource(move || {
        let p = create_port.clone();
        async move {
            match create_intent.read().clone() {
                Some(intent) => {
                    let org = p.active_organization();
                    let stamp = scoped_stamp(&p);
                    let source = scope.read().2.clone();
                    let outcome = p.create_note(&intent.input, &intent.key).await.map(Some);
                    if result_stale(
                        &org,
                        &p.active_organization(),
                        &stamp,
                        &scoped_stamp(&p),
                        &source,
                        &scope.read().2.clone(),
                    ) {
                        Err(stale_org_error())
                    } else {
                        outcome
                    }
                }
                None => Ok(None),
            }
        }
    });
    let mut change_intent = use_signal(|| None::<NoteChangeIntent>);
    let mut change_local = use_signal(|| None::<CustomerError>);
    let mut open_note = use_signal(|| None::<String>);
    let mut ch_action = use_signal(|| "correct".to_owned());
    let mut ch_draft = use_signal(String::new);
    let mut ch_reason = use_signal(String::new);
    let mut ch_note = use_signal(|| None::<String>);
    let change_port = port.clone();
    let change_submit = use_resource(move || {
        let p = change_port.clone();
        async move {
            match change_intent.read().clone() {
                Some(intent) => {
                    let org = p.active_organization();
                    let stamp = scoped_stamp(&p);
                    let source = scope.read().2.clone();
                    let outcome = p.change_note(&intent.input, &intent.key).await.map(Some);
                    if result_stale(
                        &org,
                        &p.active_organization(),
                        &stamp,
                        &scoped_stamp(&p),
                        &source,
                        &scope.read().2.clone(),
                    ) {
                        Err(stale_org_error())
                    } else {
                        outcome
                    }
                }
                None => Ok(None),
            }
        }
    });
    let mut open_history = use_signal(|| None::<String>);
    let got = load.read();
    let got_create = create_submit.read();
    let got_change = change_submit.read();
    {
        let current_stamp = scoped_stamp(&port);
        let current_source = source_key(&customer_id, &order_id);
        let seen_scope = scope.read().clone();
        if !Arc::ptr_eq(&seen_scope.0, &port)
            || seen_scope.1 != current_stamp
            || seen_scope.2 != current_source
        {
            let mut next_scope = scope;
            *next_scope.write() = (port.clone(), current_stamp, current_source);
            let mut next_create_intent = create_intent;
            next_create_intent.set(None);
            let mut next_create_local = create_local;
            next_create_local.set(None);
            let mut next_change_intent = change_intent;
            next_change_intent.set(None);
            let mut next_change_local = change_local;
            next_change_local.set(None);
            let mut next_open_note = open_note;
            next_open_note.set(None);
            let mut next_open_history = open_history;
            next_open_history.set(None);
            let mut next_ch_action = ch_action;
            next_ch_action.set("correct".to_owned());
            let mut next_ch_draft = ch_draft;
            next_ch_draft.set(String::new());
            let mut next_ch_reason = ch_reason;
            next_ch_reason.set(String::new());
            let mut next_ch_note = ch_note;
            next_ch_note.set(None);
        }
    }
    let want_source_now = source_key(&customer_id, &order_id);
    let fresh_load = match (*got).as_ref() {
        Some((seen_stamp, seen_source, outcome))
            if *seen_stamp == scoped_stamp(&port) && *seen_source == want_source_now =>
        {
            Some(outcome)
        }
        _ => None,
    };
    let retry_load = Callback::new(move |_: ()| {
        let mut r = load;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        create_intent.set(None);
        create_local.set(None);
        change_intent.set(None);
        change_local.set(None);
        open_note.set(None);
        let mut c = create_submit;
        c.restart();
        let mut h = change_submit;
        h.restart();
        let mut r = load;
        r.restart();
    });
    let retry_create = Callback::new(move |_: ()| {
        let mut c = create_submit;
        c.restart();
    });
    let retry_change = Callback::new(move |_: ()| {
        let mut h = change_submit;
        h.restart();
    });
    let readback_source = source_key(&customer_id, &order_id);
    let mut readback_done = use_signal(|| None::<String>);
    let readback_port = port.clone();
    use_effect(move || {
        let (seen_stamp, loaded) = {
            let got_load = load.read();
            match (*got_load).as_ref() {
                Some((seen_stamp, seen_source, Ok(loaded)))
                    if *seen_stamp == scoped_stamp(&readback_port)
                        && *seen_source == readback_source =>
                {
                    (seen_stamp.clone(), loaded.clone())
                }
                _ => return,
            }
        };
        let got_create = create_submit.read();
        let got_change = change_submit.read();
        let create_state = local_create_view(
            &loaded,
            create_intent.read().as_ref(),
            create_local.read().as_ref(),
            (*got_create).as_ref(),
        );
        let open_now = open_note.read().clone();
        let intent_now = change_intent.read().clone();
        let local_now = change_local.read().clone();
        let changes: Vec<NoteChangeView> = loaded
            .notes
            .iter()
            .map(|note| {
                let open = open_now.as_deref() == Some(note.id.as_str());
                local_change_view(
                    note,
                    open,
                    intent_now.as_ref(),
                    local_now.as_ref(),
                    (*got_change).as_ref(),
                )
            })
            .collect();
        let Some(marker) = recorded_readback_marker(&seen_stamp, &create_state, &changes) else {
            return;
        };
        if readback_done.read().as_deref() == Some(marker.as_str()) {
            return;
        }
        drop(got_create);
        drop(got_change);
        let mut done = readback_done;
        done.set(Some(marker));
        create_intent.set(None);
        create_local.set(None);
        change_intent.set(None);
        change_local.set(None);
        open_note.set(None);
        ch_action.set("correct".to_owned());
        ch_draft.set(String::new());
        ch_reason.set(String::new());
        ch_note.set(None);
        let mut c = create_submit;
        c.restart();
        let mut h = change_submit;
        h.restart();
        let mut r = load;
        r.restart();
    });
    match view(fresh_load) {
        View::Wait => rsx! {
            div { class: "cus-notes",
                p { class: "cus-muted", "Loading contact notes…" }
            }
        },
        View::Fail(error) => rsx! {
            div { class: "cus-notes",
                {fail_block(error, retry_load)}
            }
        },
        View::Ready(loaded) => {
            let loaded = loaded.clone();
            let create_state = local_create_view(
                &loaded,
                create_intent.read().as_ref(),
                create_local.read().as_ref(),
                (*got_create).as_ref(),
            );
            let open_now = open_note.read().clone();
            let intent_now = change_intent.read().clone();
            let local_now = change_local.read().clone();
            let rows: Vec<(NoteRow, NoteChangeView, bool)> = loaded
                .notes
                .iter()
                .map(|note| {
                    let open = open_now.as_deref() == Some(note.id.as_str());
                    let state = local_change_view(
                        note,
                        open,
                        intent_now.as_ref(),
                        local_now.as_ref(),
                        (*got_change).as_ref(),
                    );
                    let hist_open = open_history.read().as_deref() == Some(note.id.as_str());
                    (note.clone(), state, hist_open)
                })
                .collect();
            let change_states: Vec<NoteChangeView> =
                rows.iter().map(|row| row.1.clone()).collect();
            if notes_revoked(&create_state, &change_states) {
                return rsx! {
                    div { class: "cus-notes",
                        {fail_block(&CustomerError::Unauthorized, refresh)}
                    }
                };
            }
            let chan_now = chan.read().clone();
            let when_now = when.read().clone();
            let draft_now = draft.read().clone();
            let action_now = ch_action.read().clone();
            let ch_text_now = ch_draft.read().clone();
            let reason_now = ch_reason.read().clone();
            let on_chan = Callback::new(move |text: String| chan.set(text));
            let on_when = Callback::new(move |text: String| when.set(text));
            let on_text = Callback::new(move |text: String| {
                draft.set(text);
                create_local.set(None);
            });
            let source_view = loaded.clone();
            let on_create = Callback::new(move |_: ()| {
                let at = occurred_ms(&when.read());
                let text = draft.read().clone();
                match (at, note_body_error(&text)) {
                    (None, _) => create_local.set(Some(CustomerError::Invalid(
                        "Choose a valid contact time.".to_owned(),
                    ))),
                    (_, Some(message)) => {
                        create_local.set(Some(CustomerError::Invalid(message)))
                    }
                    (Some(at), None) => {
                        let (customer_id, order_id, version) = source_view.create_source();
                        let input = NoteCreateInput {
                            customer_id,
                            order_id,
                            expected_version: version,
                            channel: chan.read().clone(),
                            occurred_at: at,
                            body: text,
                        };
                        let key = match create_intent.read().as_ref() {
                            Some(old) if old.input == input => Some(old.key.clone()),
                            _ => note_create_key(),
                        };
                        match key {
                            Some(key) => {
                                create_local.set(None);
                                create_intent.set(Some(NoteCreateIntent { input, key }));
                                let mut c = create_submit;
                                c.restart();
                            }
                            None => {
                                create_local
                                    .set(Some(crate::screens::entropy_error()))
                            }
                        }
                    }
                }
            });
            let open_view = loaded.clone();
            let on_open = Callback::new(move |id: String| {
                if open_note.read().as_deref() == Some(id.as_str()) {
                    open_note.set(None);
                } else {
                    let current = ch_note.read().clone();
                    if !keep_change_draft(current.as_deref(), &id, &ch_draft.read()) {
                        if let Some(note) = open_view.notes.iter().find(|note| note.id == id) {
                            ch_draft.set(note.body.clone());
                        }
                        ch_action.set("correct".to_owned());
                        ch_reason.set(String::new());
                    }
                    ch_note.set(Some(id.clone()));
                    change_local.set(None);
                    open_note.set(Some(id));
                }
            });
            let on_toggle_history = Callback::new(move |id: String| {
                if open_history.read().as_deref() == Some(id.as_str()) {
                    open_history.set(None);
                } else {
                    open_history.set(Some(id));
                }
            });
            let change_view = loaded.clone();
            let on_change = Callback::new(move |id: String| {
                let note = change_view.notes.iter().find(|note| note.id == id).cloned();
                let Some(note) = note else { return };
                let text = ch_draft.read().clone();
                let reason = ch_reason.read().clone();
                match note_change_error(&text, &reason) {
                    Some(message) => {
                        change_local.set(Some(CustomerError::Invalid(message)))
                    }
                    None => {
                        let input = NoteChangeInput {
                            id: note.id.clone(),
                            expected_version: note.version,
                            action: ch_action.read().clone(),
                            body: text,
                            reason,
                        };
                        let key = match change_intent.read().as_ref() {
                            Some(old) if old.input == input => Some(old.key.clone()),
                            _ => note_change_key(),
                        };
                        match key {
                            Some(key) => {
                                change_local.set(None);
                                change_intent.set(Some(NoteChangeIntent { input, key }));
                                let mut h = change_submit;
                                h.restart();
                            }
                            None => {
                                change_local
                                    .set(Some(crate::screens::entropy_error()))
                            }
                        }
                    }
                }
            });
            let on_ch_action = Callback::new(move |text: String| ch_action.set(text));
            let on_ch_text = Callback::new(move |text: String| {
                ch_draft.set(text);
                change_local.set(None);
            });
            let on_ch_reason = Callback::new(move |text: String| {
                ch_reason.set(text);
                change_local.set(None);
            });
            rsx! {
                div { class: "cus-notes",
                    {create_section(&create_state, &chan_now, &when_now, &draft_now, on_chan, on_when, on_text, on_create, retry_create, refresh)}
                    if rows.is_empty() {
                        p { class: "cus-muted", "No contact notes for this customer yet." }
                    }
                    div {
                        for row in rows {
                            div { key: "{row.0.id}", class: "cus-note-item",
                                p { class: "cus-note-meta",
                                    "{channel_label(&row.0.channel)} · {format_day(row.0.occurred_at)} · {row.0.status}"
                                }
                                p { class: "cus-note-body", "{row.0.body}" }
                                if note_archived(&row.0) {
                                    p { class: "cus-muted", "Archived record — read-only. Change history is preserved." }
                                }
                                {change_section(&row.0, &row.1, &action_now, &ch_text_now, &reason_now, on_ch_action.clone(), on_ch_text.clone(), on_ch_reason.clone(), on_open.clone(), {
                                    let id = row.0.id.clone();
                                    Callback::new(move |_: ()| on_change.call(id.clone()))
                                }, retry_change, refresh)}
                                {history_block(&loaded, &row.0, row.2, on_toggle_history.clone())}
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::HttpCustomerPort;
    use erpx_client::{Context, Transport, TransportResponse};
    use std::collections::VecDeque;
    use std::future::Future;
    use std::sync::Mutex;
    use std::task::{Context as TaskContext, Poll, Waker};

    const KEY: &str = "note-test-key-0001";

    fn run<T>(future: impl Future<Output = T>) -> T {
        let mut future = Box::pin(future);
        let waker = Waker::noop();
        let mut cx = TaskContext::from_waker(&waker);
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    #[derive(Clone, Default)]
    struct Rec {
        replies: Arc<Mutex<VecDeque<(u16, String)>>>,
        calls: Arc<Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
    }

    impl Rec {
        fn push(&self, status: u16, body: &str) {
            self.replies
                .lock()
                .unwrap()
                .push_back((status, body.to_owned()));
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
            self.calls.lock().unwrap().clone()
        }

        fn next(
            &self,
            method: &str,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.calls.lock().unwrap().push((
                method.to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            let (status, reply) = self
                .replies
                .lock()
                .unwrap()
                .pop_front()
                .ok_or_else(|| "no reply queued".to_owned())?;
            Ok(TransportResponse {
                status,
                body: reply,
            })
        }
    }

    impl Transport for Rec {
        fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
            self.next("GET", url, headers, "")
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.next("POST", url, headers, body)
        }

        fn patch(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.next("PATCH", url, headers, body)
        }
    }

    fn view_json() -> Value {
        serde_json::json!({
            "customer": {"id": "c1", "name": "Acme", "code": "ACM-1", "version": 3},
            "notes": [{
                "id": "contact-1",
                "company_id": "co1",
                "customer_id": "c1",
                "order_id": null,
                "channel": "phone",
                "occurred_at": 1709251140000_i64,
                "body": "Bounded note",
                "status": "active",
                "version": 2,
                "created_by": "user-1",
                "created_at": 1709251200000_i64,
                "updated_at": 1709251200000_i64,
                "canChange": true
            }],
            "history": [{
                "id": "contact-event-1",
                "note_id": "contact-1",
                "version": 1,
                "action": "create",
                "body": "Bounded note",
                "reason": "Initial contact record",
                "actor_id": "user-1",
                "created_at": 1709251200000_i64
            }],
            "canCreate": true
        })
    }

    fn view_body() -> String {
        serde_json::json!({"data": view_json()}).to_string()
    }

    fn order_view_json() -> Value {
        let mut view = view_json();
        view["order"] = serde_json::json!({
            "id": "o1",
            "partyId": "c1",
            "partyName": "Acme",
            "number": "SO-1",
            "version": 7
        });
        view["notes"][0]["order_id"] = Value::String("o1".to_owned());
        view
    }

    fn sample_view() -> NotesView {
        notes_view_of(&view_json(), "c1").expect("fixture view")
    }

    fn create_input() -> NoteCreateInput {
        NoteCreateInput {
            customer_id: Some("c1".to_owned()),
            order_id: None,
            expected_version: 3,
            channel: "phone".to_owned(),
            occurred_at: 1709251140000,
            body: "Bounded note".to_owned(),
        }
    }

    fn change_input() -> NoteChangeInput {
        NoteChangeInput {
            id: "contact-1".to_owned(),
            expected_version: 2,
            action: "archive".to_owned(),
            body: "Bounded note".to_owned(),
            reason: "Retire note".to_owned(),
        }
    }

    fn port(rec: Rec) -> HttpCustomerPort<Rec> {
        HttpCustomerPort::new(
            "https://api.example.test",
            "acme",
            vec![("host".to_owned(), "acme.example.test".to_owned())],
            rec,
        )
    }

    fn err_body(message: &str) -> String {
        serde_json::json!({"error": {"code": "X", "message": message}}).to_string()
    }

    fn header_value<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(seen, _)| seen.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    #[test]
    fn view_parses_fixture_and_groups_history() {
        let view = sample_view();
        assert_eq!(view.customer.id, "c1");
        assert_eq!(view.customer.version, 3);
        assert!(view.can_create);
        assert_eq!(view.notes.len(), 1);
        assert!(view.notes[0].can_change);
        assert_eq!(view.notes[0].occurred_at, 1709251140000);
        let history = note_history(&view, "contact-1");
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].action, "create");
        assert!(note_history(&view, "missing").is_empty());
        let (customer, order, version) = view.create_source();
        assert_eq!(customer.as_deref(), Some("c1"));
        assert_eq!(order, None);
        assert_eq!(version, 3);
    }

    #[test]
    fn view_rejects_bad_rows() {
        let bad = CustomerError::Unavailable("invalid customer contact notes".to_owned());
        let mut wrong_customer = view_json();
        wrong_customer["notes"][0]["customer_id"] = Value::String("c2".to_owned());
        assert_eq!(notes_view_of(&wrong_customer, "c1"), Err(bad.clone()));
        assert_eq!(notes_view_of(&view_json(), "c2"), Err(bad.clone()));
        let mut missing_flag = view_json();
        missing_flag
            .as_object_mut()
            .expect("object")
            .remove("canCreate");
        assert_eq!(notes_view_of(&missing_flag, "c1"), Err(bad.clone()));
        let mut duplicate = view_json();
        let row = duplicate["notes"][0].clone();
        duplicate["notes"].as_array_mut().expect("rows").push(row);
        assert_eq!(notes_view_of(&duplicate, "c1"), Err(bad.clone()));
        let mut bad_channel = view_json();
        bad_channel["notes"][0]["channel"] = Value::String("fax".to_owned());
        assert_eq!(notes_view_of(&bad_channel, "c1"), Err(bad.clone()));
        let mut short_body = view_json();
        short_body["notes"][0]["body"] = Value::String("x".to_owned());
        assert_eq!(notes_view_of(&short_body, "c1"), Err(bad.clone()));
        let mut no_change_flag = view_json();
        no_change_flag["notes"][0]
            .as_object_mut()
            .expect("row")
            .remove("canChange");
        assert_eq!(notes_view_of(&no_change_flag, "c1"), Err(bad));
    }

    #[test]
    fn create_body_exact_for_customer_and_order_sources() {
        let body: Value =
            serde_json::from_str(&create_note_body(&create_input()).expect("body")).expect("json");
        assert_eq!(
            body,
            serde_json::json!({
                "customerId": "c1",
                "expectedVersion": 3,
                "channel": "phone",
                "occurredAt": 1709251140000_i64,
                "body": "Bounded note"
            })
        );
        let mut order_input = create_input();
        order_input.customer_id = None;
        order_input.order_id = Some("o1".to_owned());
        order_input.expected_version = 7;
        let body: Value =
            serde_json::from_str(&create_note_body(&order_input).expect("body")).expect("json");
        assert_eq!(body["orderId"], "o1");
        assert_eq!(body.get("customerId"), None);
        assert_eq!(body["expectedVersion"], 7);
    }

    #[test]
    fn create_body_rejects_invalid_inputs() {
        let mut both = create_input();
        both.order_id = Some("o1".to_owned());
        assert!(matches!(
            create_note_body(&both),
            Err(CustomerError::Invalid(_))
        ));
        let mut neither = create_input();
        neither.customer_id = None;
        assert!(create_note_body(&neither).is_err());
        let mut stale = create_input();
        stale.expected_version = 0;
        assert!(create_note_body(&stale).is_err());
        let mut fax = create_input();
        fax.channel = "fax".to_owned();
        assert!(create_note_body(&fax).is_err());
        let mut short = create_input();
        short.body = "x".to_owned();
        assert!(create_note_body(&short).is_err());
        let mut control = create_input();
        control.body = "line\nbreak".to_owned();
        assert!(create_note_body(&control).is_err());
        let mut past = create_input();
        past.occurred_at = -1;
        assert!(create_note_body(&past).is_err());
        let mut empty_source = create_input();
        empty_source.customer_id = Some(String::new());
        assert!(create_note_body(&empty_source).is_err());
    }

    #[test]
    fn change_body_exact_and_rejects_invalid() {
        let body: Value =
            serde_json::from_str(&change_note_body(&change_input()).expect("body")).expect("json");
        assert_eq!(
            body,
            serde_json::json!({
                "id": "contact-1",
                "expectedVersion": 2,
                "action": "archive",
                "body": "Bounded note",
                "reason": "Retire note"
            })
        );
        let mut deleted = change_input();
        deleted.action = "delete".to_owned();
        assert!(change_note_body(&deleted).is_err());
        let mut short_reason = change_input();
        short_reason.reason = "no".to_owned();
        assert!(change_note_body(&short_reason).is_err());
        let mut stale = change_input();
        stale.expected_version = 0;
        assert!(change_note_body(&stale).is_err());
    }

    #[test]
    fn occurred_ms_vectors() {
        assert_eq!(occurred_ms("2024-02-29T23:59"), Some(1709251140000));
        assert_eq!(occurred_ms("2024-02-29T23:59:05"), Some(1709251145000));
        assert_eq!(occurred_ms("1970-01-01T00:00"), Some(0));
        assert_eq!(occurred_ms("2023-02-29T10:00"), None);
        assert_eq!(occurred_ms("2024-13-01T10:00"), None);
        assert_eq!(occurred_ms("2024-01-01T24:00"), None);
        assert_eq!(occurred_ms("2024-01-01"), None);
        assert_eq!(occurred_ms("2024-01-01 10:00"), None);
        assert_eq!(occurred_ms("garbage"), None);
        assert_eq!(occurred_ms(""), None);
    }

    #[test]
    fn http_list_sends_scoped_get_and_parses() {
        let rec = Rec::default();
        rec.push(200, &view_body());
        let context = Context::new("co1", "asg1", 7, 3, None, None).expect("context");
        let port = port(rec.clone()).with_context(context);
        let view = run(port.list_notes("c1")).expect("notes read");
        assert_eq!(view.notes.len(), 1);
        assert!(view.can_create);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "https://api.example.test/api/v1/holdings/acme/customer-notes?customerId=c1"
        );
        assert_eq!(
            header_value(&calls[0].2, "x-erpx-context-company"),
            Some("co1")
        );
    }

    #[test]
    fn http_list_for_order_sends_scoped_get_and_parses() {
        let rec = Rec::default();
        rec.push(
            200,
            &serde_json::json!({"data": order_view_json()}).to_string(),
        );
        let view = run(port(rec.clone()).list_notes_for_order("o1")).expect("order notes read");
        assert_eq!(view.order.as_ref().expect("order").id, "o1");
        assert_eq!(view.notes.len(), 1);
        assert_eq!(view.notes[0].order_id.as_deref(), Some("o1"));
        assert_eq!(
            view.create_source(),
            (None, Some("o1".to_owned()), 7)
        );
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "https://api.example.test/api/v1/holdings/acme/customer-notes?orderId=o1"
        );
        let rec = Rec::default();
        assert!(run(port(rec.clone()).list_notes_for_order("")).is_err());
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn order_view_rejects_mismatched_order_and_note() {
        assert!(notes_view_for_order_of(&order_view_json(), "o2").is_err());
        assert!(notes_view_for_order_of(&view_json(), "o1").is_err());
        let mut null_note = order_view_json();
        null_note["notes"][0]["order_id"] = Value::Null;
        assert!(notes_view_for_order_of(&null_note, "o1").is_err());
        let mut other_note = order_view_json();
        other_note["notes"][0]["order_id"] = Value::String("o2".to_owned());
        assert!(notes_view_for_order_of(&other_note, "o1").is_err());
    }

    #[test]
    fn http_order_create_posts_order_id_with_key() {
        let rec = Rec::default();
        rec.push(
            200,
            "{\"data\":{\"id\":\"contact-2\",\"version\":1,\"status\":\"active\"}}",
        );
        let mut input = create_input();
        input.customer_id = None;
        input.order_id = Some("o1".to_owned());
        input.expected_version = 7;
        let result = run(port(rec.clone()).create_note(&input, KEY)).expect("order create");
        assert_eq!(result.id, "contact-2");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["orderId"], "o1");
        assert_eq!(sent.get("customerId"), None);
        assert_eq!(sent["expectedVersion"], 7);
    }

    #[test]
    fn http_list_denied_malformed_and_down() {
        let denied = Rec::default();
        denied.push(403, &err_body("The author or a sales manager must correct this contact record."));
        assert_eq!(
            run(port(denied).list_notes("c1")),
            Err(CustomerError::Unauthorized)
        );
        let malformed = Rec::default();
        malformed.push(
            200,
            "{\"data\":{\"customer\":{\"id\":\"c1\",\"name\":\"Acme\",\"code\":\"ACM-1\",\"version\":3},\"canCreate\":true}}",
        );
        assert_eq!(
            run(port(malformed).list_notes("c1")),
            Err(CustomerError::Unavailable(
                "invalid customer contact notes".to_owned()
            ))
        );
        assert_eq!(
            run(port(Rec::default()).list_notes("c1")),
            Err(CustomerError::Unavailable("no reply queued".to_owned()))
        );
        let missing = Rec::default();
        missing.push(404, &err_body("Customer is not available in this workspace."));
        assert_eq!(
            run(port(missing).list_notes("c1")),
            Err(CustomerError::NotFound)
        );
        let rec = Rec::default();
        assert!(run(port(rec.clone()).list_notes("")).is_err());
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_create_posts_exact_body_with_key_and_parses() {
        let rec = Rec::default();
        rec.push(
            200,
            "{\"data\":{\"id\":\"contact-2\",\"version\":1,\"status\":\"active\"}}",
        );
        let result = run(port(rec.clone()).create_note(&create_input(), KEY)).expect("create");
        assert_eq!(result.id, "contact-2");
        assert_eq!(result.version, 1);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "https://api.example.test/api/v1/holdings/acme/customer-notes"
        );
        assert_eq!(
            header_value(&calls[0].2, "idempotency-key"),
            Some(KEY)
        );
        assert_eq!(
            header_value(&calls[0].2, "content-type"),
            Some("application/json")
        );
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["customerId"], "c1");
        assert_eq!(sent["expectedVersion"], 3);
    }

    #[test]
    fn http_create_conflict_bad_key_and_bad_input() {
        let conflict = Rec::default();
        conflict.push(
            409,
            &err_body("Refresh the Customer 360 record before recording a note."),
        );
        assert_eq!(
            run(port(conflict).create_note(&create_input(), KEY)),
            Err(CustomerError::Conflict(
                "Refresh the Customer 360 record before recording a note.".to_owned()
            ))
        );
        let rec = Rec::default();
        assert!(matches!(
            run(port(rec.clone()).create_note(&create_input(), "x")),
            Err(CustomerError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
        let mut fax = create_input();
        fax.channel = "fax".to_owned();
        assert!(matches!(
            run(port(rec.clone()).create_note(&fax, KEY)),
            Err(CustomerError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_change_owner_gate_result_binding_and_ok() {
        let denied = Rec::default();
        denied.push(
            403,
            &err_body("The author or a sales manager must correct this contact record."),
        );
        assert_eq!(
            run(port(denied).change_note(&change_input(), KEY)),
            Err(CustomerError::Unauthorized)
        );
        let wrong = Rec::default();
        wrong.push(
            200,
            "{\"data\":{\"id\":\"contact-9\",\"version\":3,\"status\":\"archived\"}}",
        );
        assert_eq!(
            run(port(wrong).change_note(&change_input(), KEY)),
            Err(CustomerError::Unavailable(
                "invalid contact note result".to_owned()
            ))
        );
        let rec = Rec::default();
        rec.push(
            200,
            "{\"data\":{\"id\":\"contact-1\",\"version\":3,\"status\":\"archived\"}}",
        );
        let result = run(port(rec.clone()).change_note(&change_input(), KEY)).expect("change");
        assert_eq!(result.version, 3);
        let calls = rec.calls();
        assert_eq!(calls[0].0, "POST");
        assert_eq!(header_value(&calls[0].2, "idempotency-key"), Some(KEY));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["action"], "archive");
        assert_eq!(sent["reason"], "Retire note");
    }

    #[test]
    fn view_helpers_apply_role_gates() {
        assert_eq!(note_create_view_for(false, None, None), NoteCreateView::Hidden);
        assert_eq!(note_create_view_for(true, None, None), NoteCreateView::Ready);
        let create_intent = NoteCreateIntent {
            input: create_input(),
            key: KEY.to_owned(),
        };
        assert_eq!(
            note_create_view_for(true, Some(&create_intent), None),
            NoteCreateView::Sending
        );
        let recorded = NoteResult {
            id: format!("contact-{KEY}"),
            version: 1,
            status: "active".to_owned(),
        };
        assert_eq!(
            note_create_view_for(
                true,
                Some(&create_intent),
                Some(&Ok(Some(recorded.clone())))
            ),
            NoteCreateView::Recorded(recorded.clone())
        );
        let failed = NoteCreateView::Failed(CustomerError::Unavailable(
            "invalid contact note result".to_owned(),
        ));
        let mut wrong_id = recorded.clone();
        wrong_id.id = "contact-2".to_owned();
        assert_eq!(
            note_create_view_for(true, Some(&create_intent), Some(&Ok(Some(wrong_id)))),
            failed
        );
        let mut wrong_version = recorded.clone();
        wrong_version.version = 2;
        assert_eq!(
            note_create_view_for(
                true,
                Some(&create_intent),
                Some(&Ok(Some(wrong_version)))
            ),
            failed
        );
        let mut wrong_status = recorded;
        wrong_status.status = "archived".to_owned();
        assert_eq!(
            note_create_view_for(true, Some(&create_intent), Some(&Ok(Some(wrong_status)))),
            failed
        );
        let mut note = sample_view().notes[0].clone();
        assert_eq!(
            note_change_view_for(&note, true, None, None),
            NoteChangeView::Ready
        );
        assert_eq!(
            note_change_view_for(&note, false, None, None),
            NoteChangeView::Hidden
        );
        note.can_change = false;
        assert_eq!(
            note_change_view_for(&note, true, None, None),
            NoteChangeView::Hidden
        );
        note.can_change = true;
        note.status = "archived".to_owned();
        assert!(!note_changeable(&note));
        assert!(note_archived(&note));
        assert_eq!(
            note_change_view_for(&note, true, None, None),
            NoteChangeView::Hidden
        );
        note.can_change = false;
        assert!(note_archived(&note));
        note.can_change = true;
        note.status = "active".to_owned();
        assert!(!note_archived(&note));
        assert!(note_changeable(&note));
        let change_intent = NoteChangeIntent {
            input: change_input(),
            key: KEY.to_owned(),
        };
        assert_eq!(
            note_change_view_for(&note, true, Some(&change_intent), None),
            NoteChangeView::Sending
        );
        let wrong = NoteResult {
            id: "contact-9".to_owned(),
            version: 3,
            status: "archived".to_owned(),
        };
        assert_eq!(
            note_change_view_for(&note, true, Some(&change_intent), Some(&Ok(Some(wrong)))),
            NoteChangeView::Failed(CustomerError::Unavailable(
                "invalid contact note result".to_owned()
            ))
        );
        let mut stale = change_intent.clone();
        stale.input.expected_version = 99;
        assert_eq!(
            note_change_view_for(&note, true, Some(&stale), None),
            NoteChangeView::Failed(CustomerError::Conflict(
                "Refresh the contact note before changing it.".to_owned()
            ))
        );
    }

    #[test]
    fn archive_stale_attempt_refused_and_other_note_intent_hidden() {
        let intent = NoteChangeIntent {
            input: change_input(),
            key: KEY.to_owned(),
        };
        assert_eq!(intent.input.action, "archive");
        let mut moved = sample_view().notes[0].clone();
        moved.version = 3;
        moved.status = "archived".to_owned();
        moved.can_change = false;
        let stale = NoteChangeView::Failed(CustomerError::Conflict(
            "Refresh the contact note before changing it.".to_owned(),
        ));
        assert_eq!(
            note_change_view_for(&moved, true, Some(&intent), None),
            stale
        );
        assert_eq!(
            note_change_view_for(&moved, false, Some(&intent), None),
            stale
        );
        assert!(!crate::screens::retryable(&CustomerError::Conflict(
            "Refresh the contact note before changing it.".to_owned()
        )));
        assert!(crate::screens::refreshable(&CustomerError::Conflict(
            "Refresh the contact note before changing it.".to_owned()
        )));
        assert_eq!(
            note_change_view_for(
                &moved,
                true,
                Some(&intent),
                Some(&Err(CustomerError::Conflict(
                    "Refresh the Customer 360 record before recording a note.".to_owned()
                )))
            ),
            NoteChangeView::Failed(CustomerError::Conflict(
                "Refresh the Customer 360 record before recording a note.".to_owned()
            ))
        );
        assert_eq!(
            note_change_view_for(
                &moved,
                true,
                Some(&intent),
                Some(&Err(CustomerError::Unauthorized))
            ),
            NoteChangeView::Failed(CustomerError::Unauthorized)
        );
        let ours = NoteResult {
            id: "contact-1".to_owned(),
            version: 3,
            status: "archived".to_owned(),
        };
        assert_eq!(
            note_change_view_for(&moved, true, Some(&intent), Some(&Ok(Some(ours.clone())))),
            NoteChangeView::Recorded(ours)
        );
        let mut other = intent.clone();
        other.input.id = "contact-9".to_owned();
        assert_eq!(
            note_change_view_for(&moved, true, Some(&other), None),
            NoteChangeView::Hidden
        );
        assert_eq!(
            note_change_view_for(&moved, true, None, None),
            NoteChangeView::Hidden
        );
    }

    #[test]
    fn http_change_archive_stale_conflict_maps_to_conflict() {
        let rec = Rec::default();
        rec.push(
            409,
            &err_body("Refresh the Customer 360 record before recording a note."),
        );
        let error = run(port(rec.clone()).change_note(&change_input(), KEY))
            .expect_err("stale archive");
        assert_eq!(
            error,
            CustomerError::Conflict(
                "Refresh the Customer 360 record before recording a note.".to_owned()
            )
        );
        assert!(!crate::screens::retryable(&error));
        assert!(crate::screens::refreshable(&error));
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["action"], "archive");
        assert_eq!(sent["expectedVersion"], 2);
    }

    #[test]
    fn inflight_outcome_stale_on_stamp_or_org_change() {
        let org = Some("acme".to_owned());
        let other = Some("northstar".to_owned());
        assert!(!outcome_stale(&org, &org, "stamp", "stamp"));
        assert!(outcome_stale(&org, &org, "stamp", "stamp2"));
        assert!(outcome_stale(&org, &other, "stamp", "stamp"));
        assert!(outcome_stale(&None, &org, "stamp", "stamp"));
        assert!(!outcome_stale(&None, &None, "stamp", "stamp"));
    }

    #[test]
    fn inflight_result_stale_on_customer_order_or_company_switch() {
        let org = Some("acme".to_owned());
        let other = Some("northstar".to_owned());
        let cust_a = source_key(&Some("c1".to_owned()), &None);
        let cust_b = source_key(&Some("c2".to_owned()), &None);
        let order_a = source_key(&None, &Some("o1".to_owned()));
        assert_eq!(cust_a, "customer:c1");
        assert_eq!(order_a, "order:o1");
        assert_ne!(source_key(&Some("x1".to_owned()), &None), source_key(&None, &Some("x1".to_owned())));
        assert_eq!(source_key(&None, &None), "invalid");
        assert_eq!(source_key(&Some("c1".to_owned()), &Some("o1".to_owned())), "invalid");
        assert!(!result_stale(&org, &org, "stamp", "stamp", &cust_a, &cust_a));
        assert!(result_stale(&org, &org, "stamp", "stamp", &cust_a, &cust_b));
        assert!(result_stale(&org, &org, "stamp", "stamp", &cust_a, &order_a));
        assert!(result_stale(&org, &org, "stamp", "stamp", &order_a, &cust_a));
        assert!(result_stale(&org, &org, "stamp", "stamp2", &cust_a, &cust_a));
        assert!(result_stale(&org, &other, "stamp", "stamp", &cust_a, &cust_a));
        assert!(!result_stale(&org, &org, "stamp", "stamp", &cust_b, &cust_b));
    }

    #[test]
    fn recorded_readback_marker_scoped_to_active_stamp() {
        let created = NoteResult {
            id: format!("contact-{KEY}"),
            version: 1,
            status: "active".to_owned(),
        };
        assert_eq!(
            recorded_readback_marker(
                "branch-bkk|dept-ops",
                &NoteCreateView::Recorded(created.clone()),
                &[]
            ),
            Some(format!(
                "branch-bkk|dept-ops|create:{}@{}",
                created.id, created.version
            ))
        );
        let changed = NoteResult {
            id: created.id.clone(),
            version: 2,
            status: "active".to_owned(),
        };
        assert_eq!(
            recorded_readback_marker(
                "branch-bkk|dept-ops",
                &NoteCreateView::Ready,
                &[NoteChangeView::Sending, NoteChangeView::Recorded(changed.clone())]
            ),
            Some(format!(
                "branch-bkk|dept-ops|change:{}@{}",
                changed.id, changed.version
            ))
        );
        assert_ne!(
            recorded_readback_marker(
                "branch-bkk|dept-ops",
                &NoteCreateView::Recorded(created.clone()),
                &[]
            ),
            recorded_readback_marker(
                "branch-chi|dept-ops",
                &NoteCreateView::Recorded(created),
                &[]
            )
        );
        assert_eq!(
            recorded_readback_marker(
                "branch-bkk|dept-ops",
                &NoteCreateView::Sending,
                &[NoteChangeView::Failed(CustomerError::Unauthorized)]
            ),
            None
        );
    }

    #[test]
    fn notes_revoked_only_on_unauthorized_write_rejection() {
        let ready = NoteCreateView::Ready;
        let hidden = vec![NoteChangeView::Hidden];
        assert!(!notes_revoked(&ready, &hidden));
        assert!(!notes_revoked(
            &NoteCreateView::Failed(CustomerError::Unavailable("down".to_owned())),
            &hidden
        ));
        assert!(notes_revoked(
            &NoteCreateView::Failed(CustomerError::Unauthorized),
            &hidden
        ));
        assert!(notes_revoked(
            &ready,
            &[NoteChangeView::Failed(CustomerError::Unauthorized)]
        ));
        assert!(!notes_revoked(
            &ready,
            &[NoteChangeView::Failed(CustomerError::Unavailable(
                "down".to_owned()
            ))]
        ));
    }

    #[test]
    fn conflict_change_is_refresh_only_and_keeps_scoped_permissions() {
        let intent = NoteChangeIntent {
            input: change_input(),
            key: KEY.to_owned(),
        };
        assert_eq!(intent.input.action, "archive");
        let note = sample_view().notes[0].clone();
        let server_conflict = CustomerError::Conflict(
            "Refresh the contact note before changing it.".to_owned(),
        );
        assert_eq!(
            note_change_view_for(
                &note,
                true,
                Some(&intent),
                Some(&Err(server_conflict.clone()))
            ),
            NoteChangeView::Failed(server_conflict.clone())
        );
        assert!(!note_change_retryable(&server_conflict));
        assert!(crate::screens::refreshable(&server_conflict));
        assert!(note_change_retryable(&CustomerError::Unavailable(
            "down".to_owned()
        )));
        assert!(!notes_revoked(
            &NoteCreateView::Ready,
            &[NoteChangeView::Failed(server_conflict)]
        ));
        assert_eq!(intent.input.expected_version, note.version);
    }

    #[test]
    fn change_draft_kept_for_same_note_after_conflict_refresh() {
        assert!(keep_change_draft(
            Some("contact-1"),
            "contact-1",
            "Corrected by this user"
        ));
        assert!(!keep_change_draft(
            Some("contact-1"),
            "contact-9",
            "Corrected by this user"
        ));
        assert!(!keep_change_draft(None, "contact-1", "Corrected by this user"));
        assert!(!keep_change_draft(Some("contact-1"), "contact-1", ""));
    }

    #[test]
    fn stale_intent_unauthorized_through_local_change_view_revokes_notes() {
        let intent = NoteChangeIntent {
            input: change_input(),
            key: KEY.to_owned(),
        };
        let mut moved = sample_view().notes[0].clone();
        moved.version = 3;
        let denied = Err(CustomerError::Unauthorized);
        let view = local_change_view(&moved, true, Some(&intent), None, Some(&denied));
        assert_eq!(view, NoteChangeView::Failed(CustomerError::Unauthorized));
        assert!(notes_revoked(&NoteCreateView::Ready, &[view]));
        let invalid = CustomerError::Invalid("draft".to_owned());
        let masked = local_change_view(
            &moved,
            true,
            Some(&intent),
            Some(&invalid),
            Some(&denied),
        );
        assert_eq!(
            masked,
            NoteChangeView::Failed(CustomerError::Invalid("draft".to_owned()))
        );
        assert!(!notes_revoked(&NoteCreateView::Ready, &[masked]));
        let closed = local_change_view(
            &moved,
            false,
            Some(&intent),
            Some(&invalid),
            Some(&denied),
        );
        assert_eq!(closed, NoteChangeView::Failed(CustomerError::Unauthorized));
        assert!(notes_revoked(&NoteCreateView::Ready, &[closed]));
    }

    #[test]
    fn create_source_prefers_order_when_present() {
        let mut view = sample_view();
        view.order = Some(NoteOrder {
            id: "o1".to_owned(),
            party_id: "c1".to_owned(),
            party_name: "Acme".to_owned(),
            number: "1001".to_owned(),
            version: 7,
        });
        let (customer, order, version) = view.create_source();
        assert_eq!(customer, None);
        assert_eq!(order.as_deref(), Some("o1"));
        assert_eq!(version, 7);
    }
}
