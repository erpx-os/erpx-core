use std::sync::Arc;

use dioxus::prelude::*;
use serde_json::Value;

use crate::port::{CustomerError, CustomerPort, stale_org_error};
use crate::screens::{
    View, error_line, fail_block, mint_key, org_changed, retryable, view,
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
        Some(_) => return Err(bad_view()),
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
        let _ = intent;
        return match result {
            None => NoteCreateView::Sending,
            Some(Ok(Some(outcome))) => NoteCreateView::Recorded(outcome.clone()),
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
        if intent.input.id == note.id && intent.input.expected_version == note.version {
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
        return NoteChangeView::Hidden;
    }
    if note.can_change && open {
        NoteChangeView::Ready
    } else {
        NoteChangeView::Hidden
    }
}

pub fn note_create_key() -> Option<String> {
    mint_key("note")
}

pub fn note_change_key() -> Option<String> {
    mint_key("chg")
}
