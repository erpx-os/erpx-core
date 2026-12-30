use crate::intent_keys::mint_key;
use crate::port::Doc;

pub(crate) const ACK_STATES: [&str; 4] = ["confirmed", "converted", "partially_fulfilled", "fulfilled"];

pub const SUPPORT_ACTION: &str = "request_support";

pub fn supportable(doc: &Doc) -> bool {
    !doc.id.is_empty()
        && doc.binding_version >= 1
        && ACK_STATES.contains(&doc.state.as_str())
        && !doc.actions.iter().any(|action| action == SUPPORT_ACTION)
}

pub fn support_note_error(note: &str) -> Option<String> {
    let note = note.trim();
    if note.is_empty() {
        Some("Write a short note describing the help you need.".to_owned())
    } else if note.chars().count() > 500 || note.chars().any(char::is_control) {
        Some("Record a note of at most 500 characters.".to_owned())
    } else {
        None
    }
}

pub fn support_key() -> Option<String> {
    mint_key("sup")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SupportIntent {
    pub doc: Doc,
    pub note: String,
    pub sets: Vec<String>,
    pub key: String,
}
