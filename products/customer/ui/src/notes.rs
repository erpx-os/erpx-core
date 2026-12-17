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
