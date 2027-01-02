use std::sync::Arc;

use dioxus::prelude::*;
use serde_json::Value;

use crate::intent_keys::{entropy_error, mint_key, org_changed, scoped_stamp};
use crate::port::{CustomerError, CustomerPort, stale_org_error};
use crate::view_state::{View, error_line, fail_block, retryable, view};

pub const ACCESS_ACTIONS: [&str; 3] = ["approve", "reject", "revoke"];
pub const INVITE_ACTIONS: [&str; 2] = ["invite", "resend"];
const ACCESS_STATUSES: [&str; 4] = ["pending", "approved", "rejected", "revoked"];
const ACTIVE_INVITATIONS: [&str; 2] = ["queued", "sent"];
const MAX_SAFE: i64 = 9_007_199_254_740_991;
const MAX_ROWS: usize = 200;
const MAX_SOURCES: usize = 250;
const MAX_EVENTS: usize = 500;
const MAX_READS: usize = 100;
const MAX_INVITATIONS: usize = 200;
const MAX_INV_EVENTS: usize = 500;
const MAX_REASON: usize = 2_000;
const MAX_EMAIL: usize = 254;
const DAY_MS: i64 = 86_400_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessRow {
    pub id: String,
    pub company_id: String,
    pub order_id: String,
    pub customer_id: String,
    pub email: String,
    pub expires_at: i64,
    pub status: String,
    pub reason: String,
    pub created_by: String,
    pub approved_by: Option<String>,
    pub reviewed_at: Option<i64>,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub number: String,
    pub order_state: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub reviewers: i64,
    pub can_review: bool,
    pub can_reject: bool,
    pub can_revoke: bool,
    pub can_invite: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessSource {
    pub id: String,
    pub number: String,
    pub name: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessEvent {
    pub version: i64,
    pub action: String,
    pub actor_id: String,
    pub reason: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessRead {
    pub binding_version: i64,
    pub user_id: String,
    pub read_at: i64,
    pub projection_version: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvitationRow {
    pub id: String,
    pub binding_id: String,
    pub generation: i64,
    pub holding_slug: String,
    pub email: String,
    pub state: String,
    pub token_expires_at: i64,
    pub attempts: i64,
    pub next_attempt_at: i64,
    pub last_error: Option<String>,
    pub created_by: String,
    pub created_at: i64,
    pub sent_at: Option<i64>,
    pub accepted_at: Option<i64>,
    pub accepted_user_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvitationEventRow {
    pub id: String,
    pub invitation_id: String,
    pub action: String,
    pub actor_id: String,
    pub reason: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessWorkspace {
    pub rows: Vec<AccessRow>,
    pub sources: Vec<AccessSource>,
    pub can_create: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessDetail {
    pub binding: AccessRow,
    pub events: Vec<AccessEvent>,
    pub reads: Vec<AccessRead>,
    pub invitations: Vec<InvitationRow>,
    pub invitation_events: Vec<InvitationEventRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvitationReceipt {
    pub id: String,
    pub binding_id: String,
    pub invitation_id: String,
    pub generation: i64,
    pub version: i64,
    pub state: String,
    pub expires_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessRequestInput {
    pub order_id: String,
    pub source_version: i64,
    pub email: String,
    pub expires_at: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessChangeInput {
    pub binding_id: String,
    pub action: String,
    pub expected_version: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InviteInput {
    pub binding_id: String,
    pub action: String,
    pub expected_version: i64,
    pub reason: String,
}

pub fn access_allowed_actions(row: &AccessRow) -> Vec<&'static str> {
    let mut out = Vec::new();
    if row.can_review && row.status == "pending" {
        out.push("approve");
    }
    if row.can_reject && row.status == "pending" {
        out.push("reject");
    }
    if row.can_revoke && matches!(row.status.as_str(), "pending" | "approved") {
        out.push("revoke");
    }
    out
}

pub fn access_invite_action(
    row: &AccessRow,
    invitations: &[InvitationRow],
) -> Option<&'static str> {
    if !row.can_invite {
        return None;
    }
    let active = invitations
        .iter()
        .filter(|seen| seen.binding_id == row.id)
        .max_by_key(|seen| seen.generation)
        .is_some_and(|latest| ACTIVE_INVITATIONS.contains(&latest.state.as_str()));
    Some(if active { "resend" } else { "invite" })
}

pub fn access_action_status(action: &str) -> Option<&'static str> {
    match action {
        "approve" => Some("approved"),
        "reject" => Some("rejected"),
        "revoke" => Some("revoked"),
        _ => None,
    }
}

pub fn access_action_label(action: &str) -> &'static str {
    match action {
        "approve" => "Approve access",
        "reject" => "Reject access",
        "revoke" => "Revoke access",
        "invite" => "Send portal invitation",
        "resend" => "Resend portal invitation",
        _ => "Decision",
    }
}

pub(crate) fn bad_access() -> CustomerError {
    CustomerError::Unavailable("invalid customer access review".into())
}

pub(crate) fn bad_access_receipt() -> CustomerError {
    CustomerError::Unavailable("invalid customer access result".into())
}

fn valid_id(value: &str) -> bool {
    !value.is_empty() && value.encode_utf16().count() <= 200 && !value.chars().any(char::is_control)
}

fn bounded_text(value: &str, min: usize, max: usize) -> bool {
    let count = value.chars().count();
    (min..=max).contains(&count) && !value.chars().any(char::is_control)
}

fn reason_text(value: &str) -> Option<String> {
    let reason = value.trim();
    bounded_text(reason, 3, MAX_REASON).then(|| reason.to_owned())
}

pub fn access_reason_error(reason: &str) -> Option<String> {
    (reason_text(reason).is_none())
        .then(|| "Record a reason between 3 and 2000 characters.".to_owned())
}

fn invalid(message: &str) -> CustomerError {
    CustomerError::Invalid(message.to_owned())
}

pub fn normalize_access_email(value: &str) -> Option<String> {
    let email = value.trim().to_ascii_lowercase();
    let (local, domain) = email.split_once('@')?;
    let valid = !local.is_empty()
        && !domain.is_empty()
        && !domain.contains('@')
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && email.chars().count() <= MAX_EMAIL
        && !email.chars().any(char::is_whitespace)
        && !email.chars().any(char::is_control);
    valid.then_some(email)
}

pub fn access_email_error(email: &str) -> Option<String> {
    (normalize_access_email(email).is_none()).then(|| "Record a valid recipient email.".to_owned())
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let shifted = if month <= 2 { year - 1 } else { year };
    let era = if shifted >= 0 { shifted } else { shifted - 399 } / 400;
    let year_of_era = shifted - era * 400;
    let month_prime = (month + 9) % 12;
    let day_of_year = (153 * month_prime + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

pub fn expiry_ms_from_date(value: &str) -> Option<i64> {
    let mut parts = value.trim().split('-');
    let year_text = parts.next()?;
    let month_text = parts.next()?;
    let day_text = parts.next()?;
    if parts.next().is_some()
        || year_text.len() != 4
        || month_text.len() != 2
        || day_text.len() != 2
        || [year_text, month_text, day_text]
            .iter()
            .any(|part| !part.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return None;
    }
    let year: i64 = year_text.parse().ok()?;
    let month: i64 = month_text.parse().ok()?;
    let day: i64 = day_text.parse().ok()?;
    if !(1970..=9999).contains(&year) || !(1..=12).contains(&month) {
        return None;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let month_days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if leap => 29,
        _ => 28,
    };
    if day < 1 || day > month_days {
        return None;
    }
    days_from_civil(year, month, day)
        .checked_mul(DAY_MS)
        .and_then(|start| start.checked_add(DAY_MS - 1))
        .filter(|expires| *expires >= 1)
}

pub fn access_request_body(input: &AccessRequestInput) -> Result<String, CustomerError> {
    if !valid_id(&input.order_id) {
        return Err(invalid("Choose an eligible customer document."));
    }
    if !(1..=MAX_SAFE).contains(&input.source_version) {
        return Err(invalid(
            "Refresh the document list before requesting access.",
        ));
    }
    let email = normalize_access_email(&input.email)
        .ok_or_else(|| invalid("Record a valid recipient email."))?;
    if input.expires_at < 1 || input.expires_at > MAX_SAFE {
        return Err(invalid("Choose an access expiry date."));
    }
    let reason = reason_text(&input.reason)
        .ok_or_else(|| invalid("Record a reason between 3 and 2000 characters."))?;
    Ok(serde_json::json!({
        "orderId": input.order_id,
        "sourceVersion": input.source_version,
        "email": email,
        "expiresAt": input.expires_at,
        "reason": reason,
    })
    .to_string())
}

pub fn access_change_input_for(
    row: &AccessRow,
    action: &str,
    reason: &str,
) -> Result<AccessChangeInput, CustomerError> {
    if !access_allowed_actions(row).contains(&action) {
        return Err(invalid(
            "Refresh the access review before recording a decision.",
        ));
    }
    if !(1..=MAX_SAFE).contains(&row.version) {
        return Err(invalid(
            "Refresh the access review before recording a decision.",
        ));
    }
    let reason = reason_text(reason)
        .ok_or_else(|| invalid("Record a reason between 3 and 2000 characters."))?;
    Ok(AccessChangeInput {
        binding_id: row.id.clone(),
        action: action.to_owned(),
        expected_version: row.version,
        reason,
    })
}

pub fn invite_input_for(
    row: &AccessRow,
    invitations: &[InvitationRow],
    reason: &str,
) -> Result<InviteInput, CustomerError> {
    let action = access_invite_action(row, invitations)
        .ok_or_else(|| invalid("Refresh the access review before sending an invitation."))?;
    if !(1..=MAX_SAFE).contains(&row.version) {
        return Err(invalid(
            "Refresh the access review before sending an invitation.",
        ));
    }
    let reason = reason_text(reason)
        .ok_or_else(|| invalid("Record a reason between 3 and 2000 characters."))?;
    Ok(InviteInput {
        binding_id: row.id.clone(),
        action: action.to_owned(),
        expected_version: row.version,
        reason,
    })
}

pub fn access_change_body(input: &AccessChangeInput) -> Result<String, CustomerError> {
    if !valid_id(&input.binding_id) {
        return Err(invalid("Choose an available access review."));
    }
    if !ACCESS_ACTIONS.contains(&input.action.as_str()) {
        return Err(invalid("Choose an available access decision."));
    }
    if !(1..=MAX_SAFE).contains(&input.expected_version) {
        return Err(invalid(
            "Refresh the access review before recording a decision.",
        ));
    }
    let reason = reason_text(&input.reason)
        .ok_or_else(|| invalid("Record a reason between 3 and 2000 characters."))?;
    Ok(serde_json::json!({
        "action": input.action,
        "expectedVersion": input.expected_version,
        "reason": reason,
    })
    .to_string())
}

pub fn invite_body(input: &InviteInput) -> Result<String, CustomerError> {
    if !valid_id(&input.binding_id) {
        return Err(invalid("Choose an available access review."));
    }
    if !INVITE_ACTIONS.contains(&input.action.as_str()) {
        return Err(invalid("Choose an available invitation action."));
    }
    if !(1..=MAX_SAFE).contains(&input.expected_version) {
        return Err(invalid(
            "Refresh the access review before sending an invitation.",
        ));
    }
    let reason = reason_text(&input.reason)
        .ok_or_else(|| invalid("Record a reason between 3 and 2000 characters."))?;
    Ok(serde_json::json!({
        "action": input.action,
        "expectedVersion": input.expected_version,
        "reason": reason,
    })
    .to_string())
}

pub fn access_request_key() -> Option<String> {
    mint_key("acreq")
}

pub fn access_change_key() -> Option<String> {
    mint_key("acchg")
}

pub fn invite_key() -> Option<String> {
    mint_key("acinv")
}

fn text_req(row: &Value, key: &str) -> Option<String> {
    row.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn int_req(row: &Value, key: &str) -> Option<i64> {
    row.get(key).and_then(Value::as_i64)
}

fn bool_req(row: &Value, key: &str) -> Option<bool> {
    row.get(key).and_then(Value::as_bool)
}

fn opt_text(row: &Value, key: &str) -> Option<Option<String>> {
    match row.get(key) {
        Some(Value::Null) | None => Some(None),
        Some(Value::String(value)) => Some(Some(value.clone())),
        _ => None,
    }
}

fn opt_stamp(row: &Value, key: &str) -> Option<Option<i64>> {
    match row.get(key) {
        Some(Value::Null) | None => Some(None),
        Some(value) => value
            .as_i64()
            .filter(|at| (0..=MAX_SAFE).contains(at))
            .map(Some),
    }
}

fn stamp_req(row: &Value, key: &str) -> Option<i64> {
    int_req(row, key).filter(|at| (0..=MAX_SAFE).contains(at))
}

fn email_row_ok(value: &str) -> bool {
    bounded_text(value, 3, MAX_EMAIL)
        && !value.chars().any(char::is_whitespace)
        && normalize_access_email(value).is_some_and(|normalized| normalized == value)
}

fn row_of(row: &Value) -> Option<AccessRow> {
    let parsed = AccessRow {
        id: text_req(row, "id")?,
        company_id: text_req(row, "company_id")?,
        order_id: text_req(row, "order_id")?,
        customer_id: text_req(row, "customer_id")?,
        email: text_req(row, "email")?,
        expires_at: stamp_req(row, "expires_at")?,
        status: text_req(row, "status")?,
        reason: text_req(row, "reason")?,
        created_by: text_req(row, "created_by")?,
        approved_by: opt_text(row, "approved_by")?,
        reviewed_at: opt_stamp(row, "reviewed_at")?,
        version: int_req(row, "version")?,
        created_at: stamp_req(row, "created_at")?,
        updated_at: stamp_req(row, "updated_at")?,
        number: text_req(row, "number")?,
        order_state: text_req(row, "order_state")?,
        branch_id: opt_text(row, "branch_id")?,
        department_id: opt_text(row, "department_id")?,
        reviewers: int_req(row, "reviewers")?,
        can_review: bool_req(row, "canReview")?,
        can_reject: bool_req(row, "canReject")?,
        can_revoke: bool_req(row, "canRevoke")?,
        can_invite: bool_req(row, "canInvite")?,
    };
    let opt_id_ok = |value: &Option<String>| value.as_deref().is_none_or(valid_id);
    if !valid_id(&parsed.id)
        || !valid_id(&parsed.company_id)
        || !valid_id(&parsed.order_id)
        || !valid_id(&parsed.customer_id)
        || !email_row_ok(&parsed.email)
        || parsed.expires_at < 1
        || !ACCESS_STATUSES.contains(&parsed.status.as_str())
        || !bounded_text(&parsed.reason, 3, MAX_REASON)
        || !valid_id(&parsed.created_by)
        || !opt_id_ok(&parsed.approved_by)
        || !(1..=MAX_SAFE).contains(&parsed.version)
        || !bounded_text(&parsed.number, 1, 200)
        || !bounded_text(&parsed.order_state, 1, 100)
        || !opt_id_ok(&parsed.branch_id)
        || !opt_id_ok(&parsed.department_id)
        || !(0..=MAX_SAFE).contains(&parsed.reviewers)
        || (parsed.can_review && parsed.status != "pending")
        || (parsed.can_reject && parsed.status != "pending")
        || (parsed.can_revoke && !matches!(parsed.status.as_str(), "pending" | "approved"))
    {
        return None;
    }
    Some(parsed)
}

fn source_of(row: &Value) -> Option<AccessSource> {
    let parsed = AccessSource {
        id: text_req(row, "id")?,
        number: text_req(row, "number")?,
        name: text_req(row, "name")?,
        version: int_req(row, "version")?,
    };
    (valid_id(&parsed.id)
        && bounded_text(&parsed.number, 1, 200)
        && bounded_text(&parsed.name, 1, 300)
        && (1..=MAX_SAFE).contains(&parsed.version))
    .then_some(parsed)
}

fn event_of(row: &Value) -> Option<AccessEvent> {
    let parsed = AccessEvent {
        version: int_req(row, "version")?,
        action: text_req(row, "action")?,
        actor_id: text_req(row, "actor_id")?,
        reason: text_req(row, "reason")?,
        created_at: stamp_req(row, "created_at")?,
    };
    ((1..=1_000_000).contains(&parsed.version)
        && bounded_text(&parsed.action, 1, 200)
        && parsed.action.trim() == parsed.action
        && valid_id(&parsed.actor_id)
        && bounded_text(&parsed.reason, 3, MAX_REASON)
        && parsed.reason.trim() == parsed.reason)
        .then_some(parsed)
}

fn read_of(row: &Value) -> Option<AccessRead> {
    let parsed = AccessRead {
        binding_version: int_req(row, "binding_version")?,
        user_id: text_req(row, "user_id")?,
        read_at: stamp_req(row, "read_at")?,
        projection_version: text_req(row, "projection_version")?,
    };
    ((1..=MAX_SAFE).contains(&parsed.binding_version)
        && valid_id(&parsed.user_id)
        && bounded_text(&parsed.projection_version, 1, 200))
    .then_some(parsed)
}

fn invitation_of(row: &Value) -> Option<InvitationRow> {
    let parsed = InvitationRow {
        id: text_req(row, "id")?,
        binding_id: text_req(row, "binding_id")?,
        generation: int_req(row, "generation")?,
        holding_slug: text_req(row, "holding_slug")?,
        email: text_req(row, "email")?,
        state: text_req(row, "state")?,
        token_expires_at: stamp_req(row, "token_expires_at")?,
        attempts: int_req(row, "attempts")?,
        next_attempt_at: stamp_req(row, "next_attempt_at")?,
        last_error: opt_text(row, "last_error")?,
        created_by: text_req(row, "created_by")?,
        created_at: stamp_req(row, "created_at")?,
        sent_at: opt_stamp(row, "sent_at")?,
        accepted_at: opt_stamp(row, "accepted_at")?,
        accepted_user_id: opt_text(row, "accepted_user_id")?,
    };
    let opt_text_ok = |value: &Option<String>, max: usize| {
        value
            .as_deref()
            .is_none_or(|text| bounded_text(text, 0, max))
    };
    (valid_id(&parsed.id)
        && valid_id(&parsed.binding_id)
        && (1..=MAX_SAFE).contains(&parsed.generation)
        && bounded_text(&parsed.holding_slug, 1, 200)
        && email_row_ok(&parsed.email)
        && bounded_text(&parsed.state, 1, 100)
        && parsed.token_expires_at >= 1
        && (0..=MAX_SAFE).contains(&parsed.attempts)
        && opt_text_ok(&parsed.last_error, 500)
        && valid_id(&parsed.created_by)
        && opt_text_ok(&parsed.accepted_user_id, 200))
    .then_some(parsed)
}

fn invitation_event_of(row: &Value) -> Option<InvitationEventRow> {
    let parsed = InvitationEventRow {
        id: text_req(row, "id")?,
        invitation_id: text_req(row, "invitation_id")?,
        action: text_req(row, "action")?,
        actor_id: text_req(row, "actor_id")?,
        reason: text_req(row, "reason")?,
        created_at: stamp_req(row, "created_at")?,
    };
    (valid_id(&parsed.id)
        && valid_id(&parsed.invitation_id)
        && bounded_text(&parsed.action, 1, 200)
        && valid_id(&parsed.actor_id)
        && bounded_text(&parsed.reason, 0, MAX_REASON))
    .then_some(parsed)
}

pub(crate) fn access_workspace_of(data: &Value) -> Result<AccessWorkspace, CustomerError> {
    let row_rows = data
        .get("rows")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= MAX_ROWS)
        .ok_or_else(bad_access)?;
    let mut rows = Vec::new();
    for row in row_rows {
        let parsed = row_of(row).ok_or_else(bad_access)?;
        if rows.iter().any(|seen: &AccessRow| seen.id == parsed.id) {
            return Err(bad_access());
        }
        rows.push(parsed);
    }
    let source_rows = data
        .get("sources")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= MAX_SOURCES)
        .ok_or_else(bad_access)?;
    let mut sources = Vec::new();
    for row in source_rows {
        let parsed = source_of(row).ok_or_else(bad_access)?;
        if sources
            .iter()
            .any(|seen: &AccessSource| seen.id == parsed.id)
        {
            return Err(bad_access());
        }
        sources.push(parsed);
    }
    let can_create = !sources.is_empty();
    Ok(AccessWorkspace {
        rows,
        sources,
        can_create,
    })
}

pub(crate) fn access_detail_of(
    data: &Value,
    binding_id: &str,
) -> Result<AccessDetail, CustomerError> {
    let binding = data
        .get("binding")
        .and_then(row_of)
        .filter(|parsed| parsed.id == binding_id)
        .ok_or_else(bad_access)?;
    let event_rows = data
        .get("events")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= MAX_EVENTS)
        .ok_or_else(bad_access)?;
    let mut events = Vec::new();
    let mut previous = 0i64;
    for entry in event_rows {
        let parsed = event_of(entry).ok_or_else(bad_access)?;
        if parsed.version <= previous {
            return Err(bad_access());
        }
        previous = parsed.version;
        events.push(parsed);
    }
    let read_rows = data
        .get("reads")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= MAX_READS)
        .ok_or_else(bad_access)?;
    let mut reads = Vec::new();
    for entry in read_rows {
        reads.push(read_of(entry).ok_or_else(bad_access)?);
    }
    let invitation_rows = data
        .get("invitations")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= MAX_INVITATIONS)
        .ok_or_else(bad_access)?;
    let mut invitations = Vec::new();
    for entry in invitation_rows {
        let parsed = invitation_of(entry).ok_or_else(bad_access)?;
        if parsed.binding_id != binding_id
            || invitations
                .iter()
                .any(|seen: &InvitationRow| seen.id == parsed.id)
        {
            return Err(bad_access());
        }
        invitations.push(parsed);
    }
    let inv_event_rows = data
        .get("invitationEvents")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= MAX_INV_EVENTS)
        .ok_or_else(bad_access)?;
    let mut invitation_events = Vec::new();
    for entry in inv_event_rows {
        let parsed = invitation_event_of(entry).ok_or_else(bad_access)?;
        if !invitations
            .iter()
            .any(|seen: &InvitationRow| seen.id == parsed.invitation_id)
            || invitation_events
                .iter()
                .any(|seen: &InvitationEventRow| seen.id == parsed.id)
        {
            return Err(bad_access());
        }
        invitation_events.push(parsed);
    }
    Ok(AccessDetail {
        binding,
        events,
        reads,
        invitations,
        invitation_events,
    })
}

pub(crate) fn access_receipt_of(data: &Value) -> Result<AccessReceipt, CustomerError> {
    let object = data.as_object().ok_or_else(bad_access_receipt)?;
    if object
        .keys()
        .any(|key| !["id", "status", "version"].contains(&key.as_str()))
    {
        return Err(bad_access_receipt());
    }
    let receipt = AccessReceipt {
        id: text_req(data, "id").ok_or_else(bad_access_receipt)?,
        status: text_req(data, "status").ok_or_else(bad_access_receipt)?,
        version: int_req(data, "version").ok_or_else(bad_access_receipt)?,
    };
    if !valid_id(&receipt.id)
        || !ACCESS_STATUSES.contains(&receipt.status.as_str())
        || !(1..=MAX_SAFE).contains(&receipt.version)
    {
        return Err(bad_access_receipt());
    }
    Ok(receipt)
}

pub(crate) fn invitation_receipt_of(data: &Value) -> Result<InvitationReceipt, CustomerError> {
    let object = data.as_object().ok_or_else(bad_access_receipt)?;
    let allowed = [
        "id",
        "bindingId",
        "invitationId",
        "generation",
        "version",
        "state",
        "expiresAt",
    ];
    if object.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(bad_access_receipt());
    }
    let receipt = InvitationReceipt {
        id: text_req(data, "id").ok_or_else(bad_access_receipt)?,
        binding_id: text_req(data, "bindingId").ok_or_else(bad_access_receipt)?,
        invitation_id: text_req(data, "invitationId").ok_or_else(bad_access_receipt)?,
        generation: int_req(data, "generation").ok_or_else(bad_access_receipt)?,
        version: int_req(data, "version").ok_or_else(bad_access_receipt)?,
        state: text_req(data, "state").ok_or_else(bad_access_receipt)?,
        expires_at: int_req(data, "expiresAt").ok_or_else(bad_access_receipt)?,
    };
    if !valid_id(&receipt.id)
        || !valid_id(&receipt.binding_id)
        || !valid_id(&receipt.invitation_id)
        || !(1..=MAX_SAFE).contains(&receipt.generation)
        || !(1..=MAX_SAFE).contains(&receipt.version)
        || receipt.state != "queued"
        || !(1..=MAX_SAFE).contains(&receipt.expires_at)
    {
        return Err(bad_access_receipt());
    }
    Ok(receipt)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessRequestIntent {
    pub input: AccessRequestInput,
    pub key: String,
    pub stamp: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccessRequestView {
    Hidden,
    Ready,
    Sending,
    Recorded(AccessReceipt),
    Failed(CustomerError),
}

pub fn access_request_view_for(
    can_create: bool,
    intent: Option<&AccessRequestIntent>,
    result: Option<&Result<Option<AccessReceipt>, CustomerError>>,
) -> AccessRequestView {
    if let Some(intent) = intent {
        return match result {
            None => AccessRequestView::Sending,
            Some(Ok(Some(outcome))) => {
                if outcome.status == "pending"
                    && outcome.version == 1
                    && outcome.id == format!("customer-access-{}", intent.key)
                {
                    AccessRequestView::Recorded(outcome.clone())
                } else {
                    AccessRequestView::Failed(bad_access_receipt())
                }
            }
            Some(Ok(None)) => AccessRequestView::Sending,
            Some(Err(error)) => AccessRequestView::Failed(error.clone()),
        };
    }
    if can_create {
        AccessRequestView::Ready
    } else {
        AccessRequestView::Hidden
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessChangeIntent {
    pub input: AccessChangeInput,
    pub key: String,
    pub stamp: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccessChangeView {
    Hidden,
    Ready,
    Sending,
    Recorded(AccessReceipt),
    Failed(CustomerError),
}

pub fn access_change_view_for(
    row: &AccessRow,
    intent: Option<&AccessChangeIntent>,
    result: Option<&Result<Option<AccessReceipt>, CustomerError>>,
) -> AccessChangeView {
    if let Some(intent) = intent {
        if intent.input.binding_id == row.id
            && intent.input.expected_version == row.version
            && access_allowed_actions(row).contains(&intent.input.action.as_str())
        {
            return match result {
                None => AccessChangeView::Sending,
                Some(Ok(Some(outcome))) => {
                    let status_ok =
                        access_action_status(&intent.input.action) == Some(outcome.status.as_str());
                    if outcome.id == row.id && status_ok && outcome.version == row.version + 1 {
                        AccessChangeView::Recorded(outcome.clone())
                    } else {
                        AccessChangeView::Failed(bad_access_receipt())
                    }
                }
                Some(Ok(None)) => AccessChangeView::Sending,
                Some(Err(error)) => AccessChangeView::Failed(error.clone()),
            };
        }
        return AccessChangeView::Hidden;
    }
    if access_allowed_actions(row).is_empty() {
        AccessChangeView::Hidden
    } else {
        AccessChangeView::Ready
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InviteIntent {
    pub input: InviteInput,
    pub key: String,
    pub stamp: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InviteView {
    Hidden,
    Ready(&'static str),
    Sending,
    Recorded(InvitationReceipt),
    Failed(CustomerError),
}

pub fn invite_view_for(
    row: &AccessRow,
    invitations: &[InvitationRow],
    intent: Option<&InviteIntent>,
    result: Option<&Result<Option<InvitationReceipt>, CustomerError>>,
) -> InviteView {
    let action = access_invite_action(row, invitations);
    if let Some(intent) = intent {
        let expected = action.filter(|valid| *valid == intent.input.action.as_str());
        if intent.input.binding_id == row.id
            && intent.input.expected_version == row.version
            && expected.is_some()
        {
            return match result {
                None => InviteView::Sending,
                Some(Ok(Some(outcome))) => {
                    if outcome.id == row.id
                        && outcome.binding_id == row.id
                        && outcome.state == "queued"
                        && outcome.version == row.version
                        && outcome.generation >= 1
                    {
                        InviteView::Recorded(outcome.clone())
                    } else {
                        InviteView::Failed(bad_access_receipt())
                    }
                }
                Some(Ok(None)) => InviteView::Sending,
                Some(Err(error)) => InviteView::Failed(error.clone()),
            };
        }
        return InviteView::Hidden;
    }
    match action {
        Some(action) => InviteView::Ready(action),
        None => InviteView::Hidden,
    }
}

fn local_request_state(
    can_create: bool,
    intent: Option<&AccessRequestIntent>,
    local: Option<&CustomerError>,
    result: Option<&Result<Option<AccessReceipt>, CustomerError>>,
    current_stamp: &str,
) -> AccessRequestView {
    let intent = intent.filter(|seen| intent_fresh(&seen.stamp, current_stamp));
    if intent.is_none() {
        if let Some(error) = local {
            return AccessRequestView::Failed(error.clone());
        }
    }
    access_request_view_for(can_create, intent, result)
}

fn intent_fresh(stamp: &str, current: &str) -> bool {
    stamp == current
}

fn local_change_state(
    row: &AccessRow,
    intent: Option<&AccessChangeIntent>,
    local: Option<&CustomerError>,
    result: Option<&Result<Option<AccessReceipt>, CustomerError>>,
    current_stamp: &str,
) -> AccessChangeView {
    let intent = intent.filter(|seen| intent_fresh(&seen.stamp, current_stamp));
    if intent.is_none() {
        if let Some(error) = local {
            if !access_allowed_actions(row).is_empty() {
                return AccessChangeView::Failed(error.clone());
            }
        }
    }
    access_change_view_for(row, intent, result)
}

fn local_invite_state(
    row: &AccessRow,
    invitations: &[InvitationRow],
    intent: Option<&InviteIntent>,
    local: Option<&CustomerError>,
    result: Option<&Result<Option<InvitationReceipt>, CustomerError>>,
    current_stamp: &str,
) -> InviteView {
    let intent = intent.filter(|seen| intent_fresh(&seen.stamp, current_stamp));
    if intent.is_none() {
        if let Some(error) = local {
            if access_invite_action(row, invitations).is_some() {
                return InviteView::Failed(error.clone());
            }
        }
    }
    invite_view_for(row, invitations, intent, result)
}

pub fn access_change_readback_marker(
    stamp: &str,
    row: &AccessRow,
    state: &AccessChangeView,
) -> Option<String> {
    match state {
        AccessChangeView::Recorded(outcome)
            if outcome.id == row.id
                && (outcome.version != row.version || outcome.status != row.status) =>
        {
            Some(format!("{stamp}|change:{}@{}", outcome.id, outcome.version))
        }
        _ => None,
    }
}

#[allow(non_snake_case)]
pub fn AccessReview(
    port: Arc<dyn CustomerPort>,
    binding_id: String,
    on_refresh: Callback<()>,
) -> Element {
    let scope = use_signal(|| (port.clone(), scoped_stamp(&port)));
    let want = binding_id.clone();
    let load = use_resource(move || {
        let want = want.clone();
        async move {
            let (p, stamp) = scope.read().clone();
            let org = p.active_organization();
            let outcome = p.get_access(&want).await;
            let outcome = if org_changed(&org, &p.active_organization())
                || scoped_stamp(&p) != stamp
            {
                Err(stale_org_error())
            } else {
                outcome
            };
            (stamp, outcome)
        }
    });
    let mut change_intent = use_signal(|| None::<AccessChangeIntent>);
    let mut change_local = use_signal(|| None::<CustomerError>);
    let mut ch_action = use_signal(String::new);
    let mut ch_reason = use_signal(String::new);
    let change_submit = use_resource(move || async move {
        match change_intent.read().clone() {
            Some(intent) => {
                let (p, stamp) = scope.read().clone();
                if !intent_fresh(&intent.stamp, &stamp)
                    || !intent_fresh(&intent.stamp, &scoped_stamp(&p))
                {
                    return Err(stale_org_error());
                }
                let org = p.active_organization();
                let outcome = p.change_access(&intent.input, &intent.key).await.map(Some);
                let (now_port, now_stamp) = scope.read().clone();
                if org_changed(&org, &p.active_organization())
                    || !intent_fresh(&intent.stamp, &scoped_stamp(&p))
                    || !intent_fresh(&intent.stamp, &now_stamp)
                    || !Arc::ptr_eq(&now_port, &p)
                {
                    Err(stale_org_error())
                } else {
                    outcome
                }
            }
            None => Ok(None),
        }
    });
    let mut invite_intent = use_signal(|| None::<InviteIntent>);
    let mut invite_local = use_signal(|| None::<CustomerError>);
    let mut inv_reason = use_signal(String::new);
    let invite_submit = use_resource(move || async move {
        match invite_intent.read().clone() {
            Some(intent) => {
                let (p, stamp) = scope.read().clone();
                if !intent_fresh(&intent.stamp, &stamp)
                    || !intent_fresh(&intent.stamp, &scoped_stamp(&p))
                {
                    return Err(stale_org_error());
                }
                let org = p.active_organization();
                let outcome = p.issue_invitation(&intent.input, &intent.key).await.map(Some);
                let (now_port, now_stamp) = scope.read().clone();
                if org_changed(&org, &p.active_organization())
                    || !intent_fresh(&intent.stamp, &scoped_stamp(&p))
                    || !intent_fresh(&intent.stamp, &now_stamp)
                    || !Arc::ptr_eq(&now_port, &p)
                {
                    Err(stale_org_error())
                } else {
                    outcome
                }
            }
            None => Ok(None),
        }
    });
    let got = load.read();
    let got_change = change_submit.read();
    let got_invite = invite_submit.read();
    {
        let current_stamp = scoped_stamp(&port);
        let seen_scope = scope.read().clone();
        if !Arc::ptr_eq(&seen_scope.0, &port) || seen_scope.1 != current_stamp {
            let mut next_scope = scope;
            *next_scope.write() = (port.clone(), current_stamp);
            let mut next_change_intent = change_intent;
            next_change_intent.set(None);
            let mut next_change_local = change_local;
            next_change_local.set(None);
            let mut next_ch_action = ch_action;
            next_ch_action.set(String::new());
            let mut next_ch_reason = ch_reason;
            next_ch_reason.set(String::new());
            let mut next_invite_intent = invite_intent;
            next_invite_intent.set(None);
            let mut next_invite_local = invite_local;
            next_invite_local.set(None);
            let mut next_inv_reason = inv_reason;
            next_inv_reason.set(String::new());
        }
    }
    let mut readback_done = use_signal(|| None::<String>);
    let readback_port = port.clone();
    use_effect(move || {
        let (seen_stamp, detail) = {
            let got_load = load.read();
            match (*got_load).as_ref() {
                Some((seen_stamp, Ok(Some(detail))))
                    if *seen_stamp == scoped_stamp(&readback_port) =>
                {
                    (seen_stamp.clone(), detail.clone())
                }
                _ => return,
            }
        };
        let got_change = change_submit.read();
        let state = local_change_state(
            &detail.binding,
            change_intent.read().as_ref(),
            change_local.read().as_ref(),
            (*got_change).as_ref(),
            &seen_stamp,
        );
        let Some(marker) =
            access_change_readback_marker(&seen_stamp, &detail.binding, &state)
        else {
            return;
        };
        if readback_done.read().as_deref() == Some(marker.as_str()) {
            return;
        }
        drop(got_change);
        let mut done = readback_done;
        done.set(Some(marker));
        change_intent.set(None);
        change_local.set(None);
        ch_action.set(String::new());
        ch_reason.set(String::new());
        let mut c = change_submit;
        c.restart();
        let mut r = load;
        r.restart();
    });
    let fresh_load = match (*got).as_ref() {
        Some((seen_stamp, outcome)) if *seen_stamp == scoped_stamp(&port) => Some(outcome),
        _ => None,
    };
    let retry_load = Callback::new(move |_: ()| {
        let mut r = load;
        r.restart();
    });
    let retry_change = Callback::new(move |_: ()| {
        let mut c = change_submit;
        c.restart();
    });
    let retry_invite = Callback::new(move |_: ()| {
        let mut c = invite_submit;
        c.restart();
    });
    match view(fresh_load) {
        View::Wait => rsx! {
            div { class: "cus-ack",
                p { class: "cus-muted", "Loading access review…" }
            }
        },
        View::Fail(error) => rsx! {
            div { class: "cus-ack",
                { fail_block(error, retry_load) }
            }
        },
        View::Ready(None) => rsx! {
            div { class: "cus-ack",
                p { class: "cus-muted", "That access review was not found." }
            }
        },
        View::Ready(Some(detail)) => {
            let detail = detail.clone();
            let row = detail.binding.clone();
            let allowed = access_allowed_actions(&row);
            let picked_action = ch_action.read().clone();
            let action_now = if allowed.contains(&picked_action.as_str()) {
                picked_action.clone()
            } else {
                allowed.first().copied().unwrap_or_default().to_owned()
            };
            let reason_now = ch_reason.read().clone();
            let stamp_now = scoped_stamp(&port);
            let change_state = local_change_state(
                &row,
                change_intent.read().as_ref(),
                change_local.read().as_ref(),
                (*got_change).as_ref(),
                &stamp_now,
            );
            let inv_reason_now = inv_reason.read().clone();
            let invite_state = local_invite_state(
                &row,
                &detail.invitations,
                invite_intent.read().as_ref(),
                invite_local.read().as_ref(),
                (*got_invite).as_ref(),
                &stamp_now,
            );
            let row_now = row.clone();
            let on_action = Callback::new(move |text: String| {
                ch_action.set(text);
                change_local.set(None);
            });
            let on_text = Callback::new(move |text: String| {
                ch_reason.set(text);
                change_local.set(None);
            });
            let on_invite_text = Callback::new(move |text: String| {
                inv_reason.set(text);
                invite_local.set(None);
            });
            let submit_stamp = stamp_now.clone();
            let on_submit = Callback::new(move |_: ()| {
                let action = ch_action.read().clone();
                let allowed_now = access_allowed_actions(&row_now);
                let action = if allowed_now.contains(&action.as_str()) {
                    action
                } else {
                    allowed_now.first().copied().unwrap_or_default().to_owned()
                };
                match access_change_input_for(&row_now, &action, &ch_reason.read()) {
                    Err(error) => change_local.set(Some(error)),
                    Ok(input) => {
                        let key = match change_intent.read().as_ref() {
                            Some(old)
                                if old.input == input
                                    && intent_fresh(&old.stamp, &submit_stamp) =>
                            {
                                Some(old.key.clone())
                            }
                            _ => access_change_key(),
                        };
                        match key {
                            Some(key) => {
                                change_local.set(None);
                                change_intent.set(Some(AccessChangeIntent {
                                    input,
                                    key,
                                    stamp: submit_stamp.clone(),
                                }));
                                let mut c = change_submit;
                                c.restart();
                            }
                            None => change_local.set(Some(entropy_error())),
                        }
                    }
                }
            });
            let row_invite = row.clone();
            let invitations_invite = detail.invitations.clone();
            let invite_stamp = stamp_now.clone();
            let on_invite = Callback::new(move |_: ()| {
                match invite_input_for(&row_invite, &invitations_invite, &inv_reason.read()) {
                    Err(error) => invite_local.set(Some(error)),
                    Ok(input) => {
                        let key = match invite_intent.read().as_ref() {
                            Some(old)
                                if old.input == input
                                    && intent_fresh(&old.stamp, &invite_stamp) =>
                            {
                                Some(old.key.clone())
                            }
                            _ => invite_key(),
                        };
                        match key {
                            Some(key) => {
                                invite_local.set(None);
                                invite_intent.set(Some(InviteIntent {
                                    input,
                                    key,
                                    stamp: invite_stamp.clone(),
                                }));
                                let mut c = invite_submit;
                                c.restart();
                            }
                            None => invite_local.set(Some(entropy_error())),
                        }
                    }
                }
            });
            rsx! {
                div { class: "cus-ack",
                    p { class: "cus-note-meta", "{row.number} · {row.order_state} · {row.email}" }
                    p { class: "cus-note-body", "{row.reason}" }
                    p { class: "cus-muted", "Status {row.status} · version {row.version} · requested by {row.created_by}" }
                    if let Some(approver) = &row.approved_by {
                        p { class: "cus-muted", "Approved by {approver}" }
                    }
                    p { class: "cus-muted", "Independent reviewers {row.reviewers}" }
                    if !detail.events.is_empty() {
                        div {
                            for entry in detail.events.iter() {
                                div { key: "ev-{entry.version}", class: "cus-note-history",
                                    p { class: "cus-note-meta",
                                        "Version {entry.version} · {entry.action} · {entry.actor_id} · {entry.reason}"
                                    }
                                }
                            }
                        }
                    }
                    if !detail.reads.is_empty() {
                        div {
                            for entry in detail.reads.iter() {
                                p { key: "rd-{entry.binding_version}-{entry.user_id}", class: "cus-note-meta",
                                    "Read at version {entry.binding_version} by {entry.user_id}"
                                }
                            }
                        }
                    }
                    { access_change_section(&row, &change_state, &action_now, &reason_now, on_action, on_text, on_submit, retry_change, on_refresh) }
                    { invite_section(&row, &detail.invitations, &detail.invitation_events, &invite_state, &inv_reason_now, on_invite_text, on_invite, retry_invite, on_refresh) }
                }
            }
        }
    }
}

fn access_change_section(
    row: &AccessRow,
    state: &AccessChangeView,
    action_now: &str,
    reason_now: &str,
    on_action: Callback<String>,
    on_text: Callback<String>,
    on_submit: Callback<()>,
    on_retry: Callback<()>,
    on_refresh: Callback<()>,
) -> Element {
    let allowed = access_allowed_actions(row);
    let blocked = access_reason_error(reason_now).is_some() || action_now.is_empty();
    match state {
        AccessChangeView::Hidden => rsx! {
            span {}
        },
        AccessChangeView::Ready => rsx! {
            div { class: "cus-ack",
                label { class: "cus-support-label", "Decision" }
                div { class: "cus-ack-actions",
                    for action in allowed {
                        button {
                            key: "act-{action}",
                            class: if action == action_now { "cus-btn" } else { "cus-btn cus-btn-ghost" },
                            type: "button",
                            aria_pressed: if action == action_now { "true" } else { "false" },
                            onclick: move |_| on_action.call(action.to_owned()),
                            "{access_action_label(action)}"
                        }
                    }
                }
                label { class: "cus-support-label", "Reason" }
                textarea {
                    class: "cus-input",
                    rows: "3",
                    value: "{reason_now}",
                    placeholder: "Why is this decision being recorded",
                    oninput: move |event| on_text.call(event.value()),
                }
                if !reason_now.is_empty() {
                    if let Some(message) = access_reason_error(reason_now) {
                        p { class: "cus-error", role: "alert", "{message}" }
                    }
                }
                div { class: "cus-ack-actions",
                    button {
                        class: "cus-btn",
                        type: "button",
                        disabled: blocked,
                        onclick: move |_| on_submit.call(()),
                        "{access_action_label(action_now)}"
                    }
                }
            }
        },
        AccessChangeView::Sending => rsx! {
            div { class: "cus-ack",
                p { class: "cus-muted", role: "status", "Recording decision…" }
            }
        },
        AccessChangeView::Recorded(outcome) => rsx! {
            div { class: "cus-ack", role: "status",
                p { class: "cus-empty-title", "Access decision recorded" }
                p { class: "cus-muted", "Access {outcome.status} at version {outcome.version}. Reloading the review to show the persisted decision." }
                div { class: "cus-ack-actions",
                    button {
                        class: "cus-btn cus-btn-ghost",
                        type: "button",
                        onclick: move |_| on_refresh.call(()),
                        "Reload review"
                    }
                }
            }
        },
        AccessChangeView::Failed(error) => rsx! {
            div { class: "cus-ack",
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
                        if matches!(error, CustomerError::Conflict(_) | CustomerError::Invalid(_)) {
                            button {
                                class: "cus-btn cus-btn-ghost",
                                type: "button",
                                onclick: move |_| on_refresh.call(()),
                                "Reload review"
                            }
                        }
                    }
                }
            }
        },
    }
}

fn invite_section(
    row: &AccessRow,
    invitations: &[InvitationRow],
    invitation_events: &[InvitationEventRow],
    state: &InviteView,
    reason_now: &str,
    on_text: Callback<String>,
    on_submit: Callback<()>,
    on_retry: Callback<()>,
    on_refresh: Callback<()>,
) -> Element {
    let blocked = access_reason_error(reason_now).is_some();
    rsx! {
        if !invitations.is_empty() {
            div {
                for entry in invitations.iter() {
                    div { key: "inv-{entry.id}", class: "cus-note-history",
                        p { class: "cus-note-meta",
                            "Invitation generation {entry.generation} · {entry.state} · {entry.email}"
                        }
                        if entry.attempts > 0 {
                            p { class: "cus-note-meta", "Delivery attempts {entry.attempts}" }
                        }
                        if let Some(error) = &entry.last_error {
                            p { class: "cus-note-meta", "Last delivery error {error}" }
                        }
                    }
                }
                for entry in invitation_events.iter() {
                    p { key: "iev-{entry.id}", class: "cus-note-meta",
                        "{entry.action} · {entry.actor_id} · {entry.reason}"
                    }
                }
            }
        }
        match state {
            InviteView::Hidden => rsx! {
                span {}
            },
            InviteView::Ready(action) => rsx! {
                    div { class: "cus-ack",
                        p { class: "cus-muted", "Send the portal invitation for this approved access. The recipient accepts it from their own sign-in." }
                        label { class: "cus-support-label", "Reason" }
                        textarea {
                            class: "cus-input",
                            rows: "3",
                            value: "{reason_now}",
                            placeholder: "Why is this invitation being sent",
                            oninput: move |event| on_text.call(event.value()),
                        }
                        if !reason_now.is_empty() {
                            if let Some(message) = access_reason_error(reason_now) {
                                p { class: "cus-error", role: "alert", "{message}" }
                            }
                        }
                        div { class: "cus-ack-actions",
                            button {
                                class: "cus-btn",
                                type: "button",
                                disabled: blocked,
                                onclick: move |_| on_submit.call(()),
                                "{access_action_label(action)}"
                            }
                        }
                    }
                },
            InviteView::Sending => rsx! {
                div { class: "cus-ack",
                    p { class: "cus-muted", role: "status", "Sending invitation…" }
                }
            },
            InviteView::Recorded(outcome) => rsx! {
                div { class: "cus-ack", role: "status",
                    p { class: "cus-empty-title", "Portal invitation queued" }
                    p { class: "cus-muted", "Invitation generation {outcome.generation} is queued for {row.email}. Reload the review to see delivery state." }
                    div { class: "cus-ack-actions",
                        button {
                            class: "cus-btn cus-btn-ghost",
                            type: "button",
                            onclick: move |_| on_refresh.call(()),
                            "Reload review"
                        }
                    }
                }
            },
            InviteView::Failed(error) => rsx! {
                div { class: "cus-ack",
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
                            if matches!(error, CustomerError::Conflict(_) | CustomerError::Invalid(_)) {
                                button {
                                    class: "cus-btn cus-btn-ghost",
                                    type: "button",
                                    onclick: move |_| on_refresh.call(()),
                                    "Reload review"
                                }
                            }
                        }
                    }
                }
            },
        }
        span {}
    }
}

fn access_body(
    port: Arc<dyn CustomerPort>,
    holding_slug: Option<String>,
    only_customer: Option<String>,
) -> Element {
    let scope = use_signal(|| (port.clone(), scoped_stamp(&port)));
    let load = use_resource(move || async move {
        let (p, stamp) = scope.read().clone();
        let org = p.active_organization();
        let outcome = p.list_access().await;
        let outcome = if org_changed(&org, &p.active_organization()) {
            Err(stale_org_error())
        } else {
            outcome
        };
        (stamp, outcome)
    });
    let mut picked = use_signal(|| None::<String>);
    let mut request_intent = use_signal(|| None::<AccessRequestIntent>);
    let mut request_local = use_signal(|| None::<CustomerError>);
    let mut req_source = use_signal(String::new);
    let mut req_email = use_signal(String::new);
    let mut req_date = use_signal(String::new);
    let mut req_reason = use_signal(String::new);
    let request_submit = use_resource(move || async move {
        match request_intent.read().clone() {
            Some(intent) => {
                let (p, stamp) = scope.read().clone();
                if !intent_fresh(&intent.stamp, &stamp)
                    || !intent_fresh(&intent.stamp, &scoped_stamp(&p))
                {
                    return Err(stale_org_error());
                }
                let org = p.active_organization();
                let outcome = p.request_access(&intent.input, &intent.key).await.map(Some);
                let (now_port, now_stamp) = scope.read().clone();
                if org_changed(&org, &p.active_organization())
                    || !intent_fresh(&intent.stamp, &scoped_stamp(&p))
                    || !intent_fresh(&intent.stamp, &now_stamp)
                    || !Arc::ptr_eq(&now_port, &p)
                {
                    Err(stale_org_error())
                } else {
                    outcome
                }
            }
            None => Ok(None),
        }
    });
    let got = load.read();
    let got_request = request_submit.read();
    {
        let current_stamp = scoped_stamp(&port);
        let seen_scope = scope.read().clone();
        if !Arc::ptr_eq(&seen_scope.0, &port) || seen_scope.1 != current_stamp {
            let mut next_scope = scope;
            *next_scope.write() = (port.clone(), current_stamp);
            let mut next_picked = picked;
            next_picked.set(None);
            let mut next_request_intent = request_intent;
            next_request_intent.set(None);
            let mut next_request_local = request_local;
            next_request_local.set(None);
            let mut next_req_source = req_source;
            next_req_source.set(String::new());
            let mut next_req_email = req_email;
            next_req_email.set(String::new());
            let mut next_req_date = req_date;
            next_req_date.set(String::new());
            let mut next_req_reason = req_reason;
            next_req_reason.set(String::new());
        }
    }
    let fresh_load = match (*got).as_ref() {
        Some((seen_stamp, outcome)) if *seen_stamp == scoped_stamp(&port) => Some(outcome),
        _ => None,
    };
    let retry_load = Callback::new(move |_: ()| {
        let mut r = load;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        picked.set(None);
        request_intent.set(None);
        request_local.set(None);
        let mut s = request_submit;
        s.restart();
        let mut r = load;
        r.restart();
    });
    let retry_request = Callback::new(move |_: ()| {
        let mut s = request_submit;
        s.restart();
    });
    match view(fresh_load) {
        View::Wait => rsx! {
            div { class: "cus-notes",
                p { class: "cus-muted", "Loading access reviews…" }
            }
        },
        View::Fail(error) => rsx! {
            div { class: "cus-notes",
                { fail_block(error, retry_load) }
            }
        },
        View::Ready(loaded) => {
            let loaded = loaded.clone();
            let fixed = only_customer.clone();
            let rows_now: Vec<AccessRow> = loaded
                .rows
                .iter()
                .filter(|row| fixed.as_deref().is_none_or(|id| row.customer_id == id))
                .cloned()
                .collect();
            let can_create = loaded.can_create && fixed.is_none();
            let stamp_now = scoped_stamp(&port);
            let state = local_request_state(
                can_create,
                request_intent.read().as_ref(),
                request_local.read().as_ref(),
                (*got_request).as_ref(),
                &stamp_now,
            );
            let source_picked = req_source.read().clone();
            let source_now = if loaded
                .sources
                .iter()
                .any(|source| source.id == source_picked)
            {
                source_picked.clone()
            } else {
                loaded
                    .sources
                    .first()
                    .map(|source| source.id.clone())
                    .unwrap_or_default()
            };
            let sources_now = loaded.sources.clone();
            let picked_now = picked.read().clone();
            let email_now = req_email.read().clone();
            let date_now = req_date.read().clone();
            let reason_now = req_reason.read().clone();
            let on_source = Callback::new(move |text: String| {
                req_source.set(text);
                request_local.set(None);
            });
            let on_email = Callback::new(move |text: String| {
                req_email.set(text);
                request_local.set(None);
            });
            let on_date = Callback::new(move |text: String| {
                req_date.set(text);
                request_local.set(None);
            });
            let on_reason = Callback::new(move |text: String| {
                req_reason.set(text);
                request_local.set(None);
            });
            let sources_submit = sources_now.clone();
            let submit_stamp = stamp_now.clone();
            let on_submit = Callback::new(move |_: ()| {
                let Some(source) = sources_submit
                    .iter()
                    .find(|source| source.id == *req_source.read())
                    .cloned()
                    .or_else(|| sources_submit.first().cloned())
                else {
                    request_local.set(Some(invalid("Choose an eligible customer document.")));
                    return;
                };
                let Some(expires_at) = expiry_ms_from_date(&req_date.read()) else {
                    request_local.set(Some(invalid("Choose an access expiry date.")));
                    return;
                };
                let input = AccessRequestInput {
                    order_id: source.id.clone(),
                    source_version: source.version,
                    email: req_email.read().clone(),
                    expires_at,
                    reason: req_reason.read().clone(),
                };
                if let Err(error) = access_request_body(&input) {
                    request_local.set(Some(error));
                    return;
                }
                let key = match request_intent.read().as_ref() {
                    Some(old)
                        if old.input == input && intent_fresh(&old.stamp, &submit_stamp) =>
                    {
                        Some(old.key.clone())
                    }
                    _ => access_request_key(),
                };
                match key {
                    Some(key) => {
                        request_local.set(None);
                        request_intent.set(Some(AccessRequestIntent {
                            input,
                            key,
                            stamp: submit_stamp.clone(),
                        }));
                        let mut s = request_submit;
                        s.restart();
                    }
                    None => request_local.set(Some(entropy_error())),
                }
            });
            let on_pick = Callback::new(move |id: String| {
                picked.set(Some(id));
            });
            let detail_port = port.clone();
            let empty_text = if fixed.is_some() {
                "No portal access for this customer yet."
            } else {
                "No access reviews yet"
            };
            rsx! {
                div { class: "cus-notes",
                    if let Some(slug) = &holding_slug {
                        div { class: "cus-head",
                            p { class: "cus-eyebrow", "Customer access reviews" }
                            p { class: "cus-muted", "{slug}" }
                        }
                    }
                    if rows_now.is_empty() {
                        div { class: "cus-empty",
                            p { class: "cus-empty-title", "{empty_text}" }
                            p { class: "cus-muted", "Access requested for this company will appear here." }
                        }
                    }
                    div { class: "cus-rows",
                        for row in rows_now.clone() {
                            button {
                                key: "{row.id}",
                                class: if picked_now.as_deref() == Some(row.id.as_str()) { "cus-row cus-row-active" } else { "cus-row" },
                                aria_pressed: if picked_now.as_deref() == Some(row.id.as_str()) { "true" } else { "false" },
                                onclick: move |_| on_pick.call(row.id.clone()),
                                span {
                                    span { class: "cus-row-title", "{row.number} · {row.email}" }
                                    span { class: "cus-row-sub", "{row.status} · {row.order_state}" }
                                }
                                span { class: "cus-row-amount", "v{row.version}" }
                            }
                        }
                    }
                    if let Some(binding_id) = &picked_now {
                        if rows_now.iter().any(|row| &row.id == binding_id) {
                            div { key: "ac-{binding_id}",
                                { AccessReview(detail_port.clone(), binding_id.clone(), refresh) }
                            }
                        }
                    }
                    { access_request_section(&state, &sources_now, &source_now, &email_now, &date_now, &reason_now, on_source, on_email, on_date, on_reason, on_submit, retry_request, refresh) }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CustomerAccess(port: Arc<dyn CustomerPort>, holding_slug: String) -> Element {
    access_body(port, Some(holding_slug), None)
}

#[allow(non_snake_case)]
pub fn CustomerAccessFor(port: Arc<dyn CustomerPort>, customer_id: String) -> Element {
    access_body(port, None, Some(customer_id))
}

fn source_options(
    sources: &[AccessSource],
    current: &str,
    on_pick: Callback<String>,
    disabled: bool,
) -> Element {
    rsx! {
        select {
            class: "cus-input",
            disabled,
            onchange: move |event| on_pick.call(event.value()),
            option { value: "", selected: current.is_empty(), "Choose a document" }
            for source in sources {
                option {
                    key: "{source.id}",
                    value: "{source.id}",
                    selected: current == source.id,
                    "{source.number} · {source.name}"
                }
            }
        }
    }
}

fn access_request_section(
    state: &AccessRequestView,
    sources: &[AccessSource],
    source_now: &str,
    email_now: &str,
    date_now: &str,
    reason_now: &str,
    on_source: Callback<String>,
    on_email: Callback<String>,
    on_date: Callback<String>,
    on_reason: Callback<String>,
    on_submit: Callback<()>,
    on_retry: Callback<()>,
    on_refresh: Callback<()>,
) -> Element {
    let blocked = source_now.is_empty()
        || normalize_access_email(email_now).is_none()
        || expiry_ms_from_date(date_now).is_none()
        || access_reason_error(reason_now).is_some();
    match state {
        AccessRequestView::Hidden => rsx! {
            span {}
        },
        AccessRequestView::Ready => rsx! {
            div { class: "cus-ack",
                p { class: "cus-muted", "Request portal access for an eligible document. An independent sales manager reviews the request before any invitation is sent." }
                label { class: "cus-support-label", "Document" }
                { source_options(sources, source_now, on_source, false) }
                label { class: "cus-support-label", "Recipient email" }
                input {
                    class: "cus-input",
                    type: "email",
                    value: "{email_now}",
                    placeholder: "customer@example.com",
                    oninput: move |event| on_email.call(event.value()),
                }
                if !email_now.is_empty() {
                    if let Some(message) = access_email_error(email_now) {
                        p { class: "cus-error", role: "alert", "{message}" }
                    }
                }
                label { class: "cus-support-label", "Access expires" }
                input {
                    class: "cus-input",
                    type: "date",
                    value: "{date_now}",
                    onchange: move |event| on_date.call(event.value()),
                }
                label { class: "cus-support-label", "Reason" }
                textarea {
                    class: "cus-input",
                    rows: "3",
                    value: "{reason_now}",
                    placeholder: "Why is this access being requested",
                    oninput: move |event| on_reason.call(event.value()),
                }
                if !reason_now.is_empty() {
                    if let Some(message) = access_reason_error(reason_now) {
                        p { class: "cus-error", role: "alert", "{message}" }
                    }
                }
                div { class: "cus-ack-actions",
                    button {
                        class: "cus-btn",
                        type: "button",
                        disabled: blocked,
                        onclick: move |_| on_submit.call(()),
                        "Request access"
                    }
                }
            }
        },
        AccessRequestView::Sending => rsx! {
            div { class: "cus-ack",
                p { class: "cus-muted", role: "status", "Requesting access…" }
                { source_options(sources, source_now, on_source.clone(), true) }
            }
        },
        AccessRequestView::Recorded(outcome) => rsx! {
            div { class: "cus-ack", role: "status",
                p { class: "cus-empty-title", "Access requested" }
                p { class: "cus-muted", "Access request {outcome.id} is pending independent review. Reload the reviews to see the new request." }
                div { class: "cus-ack-actions",
                    button {
                        class: "cus-btn cus-btn-ghost",
                        type: "button",
                        onclick: move |_| on_refresh.call(()),
                        "Reload reviews"
                    }
                }
            }
        },
        AccessRequestView::Failed(error) => rsx! {
            div { class: "cus-ack",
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
                        if matches!(error, CustomerError::Conflict(_) | CustomerError::Invalid(_)) {
                            button {
                                class: "cus-btn cus-btn-ghost",
                                type: "button",
                                onclick: move |_| on_refresh.call(()),
                                "Reload reviews"
                            }
                        }
                    }
                }
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::future::Future;
    use std::sync::{Arc, Mutex};
    use std::task::{Context as TaskContext, Poll, Waker};

    use erpx_client::{Context, Transport, TransportResponse};

    use super::*;
    use crate::port::HttpCustomerPort;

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

    #[derive(Clone)]
    struct Rec {
        log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
        queue: Arc<Mutex<VecDeque<(u16, String)>>>,
    }

    impl Rec {
        fn queued(replies: &[(u16, &str)]) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                queue: Arc::new(Mutex::new(
                    replies
                        .iter()
                        .map(|(status, body)| (*status, body.to_string()))
                        .collect(),
                )),
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
            self.log.lock().expect("log lock").clone()
        }

        fn next(
            &self,
            method: &str,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                method.to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            self.queue
                .lock()
                .expect("queue lock")
                .pop_front()
                .map(|(status, body)| TransportResponse { status, body })
                .ok_or_else(|| "no reply queued".to_owned())
        }
    }

    impl Transport for Rec {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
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
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("unused".to_owned())
        }
    }

    fn http(transport: Rec) -> HttpCustomerPort<Rec> {
        HttpCustomerPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            transport,
        )
        .with_context(
            Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context"),
        )
    }

    fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    fn envelope(data: Value) -> String {
        serde_json::json!({ "data": data, "context": {} }).to_string()
    }

    fn row_json(
        status: &str,
        can_review: bool,
        can_reject: bool,
        can_revoke: bool,
        can_invite: bool,
        version: i64,
    ) -> Value {
        serde_json::json!({
            "id": "bind-1",
            "company_id": "co-1",
            "order_id": "ord-1",
            "customer_id": "c1",
            "email": "ops@acme.example",
            "expires_at": 1893456000000_i64,
            "status": status,
            "reason": "Customer needs portal access for order",
            "created_by": "u-requester",
            "approved_by": Value::Null,
            "reviewed_at": Value::Null,
            "version": version,
            "created_at": 1700000000000_i64,
            "updated_at": 1700000001000_i64,
            "number": "INV-9",
            "order_state": "fulfilled",
            "branch_id": Value::Null,
            "department_id": Value::Null,
            "reviewers": 1,
            "canReview": can_review,
            "canReject": can_reject,
            "canRevoke": can_revoke,
            "canInvite": can_invite,
        })
    }

    fn source_json() -> Value {
        serde_json::json!({
            "id": "ord-1",
            "number": "INV-9",
            "name": "Acme invoice",
            "version": 4,
        })
    }

    fn invitation_json(state: &str, generation: i64) -> Value {
        serde_json::json!({
            "id": format!("inv-{generation}"),
            "binding_id": "bind-1",
            "generation": generation,
            "holding_slug": "acme",
            "email": "ops@acme.example",
            "state": state,
            "token_expires_at": 1893456000000_i64,
            "attempts": 1,
            "next_attempt_at": 1700000002000_i64,
            "last_error": Value::Null,
            "created_by": "u-requester",
            "created_at": 1700000001000_i64,
            "sent_at": Value::Null,
            "accepted_at": Value::Null,
            "accepted_user_id": Value::Null,
        })
    }

    fn workspace_data() -> Value {
        serde_json::json!({
            "rows": [row_json("approved", false, false, true, true, 2)],
            "sources": [source_json()],
        })
    }

    fn detail_data() -> Value {
        serde_json::json!({
            "binding": row_json("approved", false, false, true, true, 2),
            "events": [{
                "version": 1,
                "action": "request",
                "actor_id": "u-requester",
                "reason": "Customer needs portal access for order",
                "created_at": 1700000000000_i64,
            }],
            "reads": [{
                "binding_version": 2,
                "user_id": "u-reader",
                "read_at": 1700000003000_i64,
                "projection_version": "p1",
            }],
            "invitations": [invitation_json("queued", 1)],
            "invitationEvents": [{
                "id": "iev-1",
                "invitation_id": "inv-1",
                "action": "invite",
                "actor_id": "u-requester",
                "reason": "Customer needs portal access",
                "created_at": 1700000001000_i64,
            }],
        })
    }

    fn row(
        status: &str,
        can_review: bool,
        can_reject: bool,
        can_revoke: bool,
        can_invite: bool,
        version: i64,
    ) -> AccessRow {
        row_of(&row_json(
            status, can_review, can_reject, can_revoke, can_invite, version,
        ))
        .expect("valid row")
    }

    fn invitation(state: &str, generation: i64) -> InvitationRow {
        invitation_of(&invitation_json(state, generation)).expect("valid invitation")
    }

    fn request_input() -> AccessRequestInput {
        AccessRequestInput {
            order_id: "ord-1".to_owned(),
            source_version: 4,
            email: "  Ops@Acme.Example  ".to_owned(),
            expires_at: 1893542399999,
            reason: "  Customer needs portal access for order  ".to_owned(),
        }
    }

    const KEY: &str = "access-test-key-0001";

    #[test]
    fn expiry_dates_convert_to_end_of_day() {
        assert_eq!(expiry_ms_from_date("1970-01-01"), Some(86_399_999));
        assert_eq!(expiry_ms_from_date("1970-01-02"), Some(172_799_999));
        assert!(expiry_ms_from_date("2024-02-29").is_some());
        assert_eq!(expiry_ms_from_date("2023-02-29"), None);
        assert_eq!(expiry_ms_from_date("2024-13-01"), None);
        assert_eq!(expiry_ms_from_date("2024-04-31"), None);
        assert_eq!(expiry_ms_from_date("24-01-01"), None);
        assert_eq!(expiry_ms_from_date("1969-12-31"), None);
        assert_eq!(expiry_ms_from_date(""), None);
    }

    #[test]
    fn request_body_normalizes_and_rejects_invalid() {
        let body: Value =
            serde_json::from_str(&access_request_body(&request_input()).expect("body"))
                .expect("json body");
        assert_eq!(
            body,
            serde_json::json!({
                "orderId": "ord-1",
                "sourceVersion": 4,
                "email": "ops@acme.example",
                "expiresAt": 1893542399999_i64,
                "reason": "Customer needs portal access for order",
            })
        );
        let mut bad_email = request_input();
        bad_email.email = "ops@acme".to_owned();
        assert!(matches!(
            access_request_body(&bad_email),
            Err(CustomerError::Invalid(_))
        ));
        let mut short = request_input();
        short.reason = "no".to_owned();
        assert!(access_request_body(&short).is_err());
        let mut stale = request_input();
        stale.source_version = 0;
        assert!(access_request_body(&stale).is_err());
        let mut no_doc = request_input();
        no_doc.order_id = String::new();
        assert!(access_request_body(&no_doc).is_err());
    }

    #[test]
    fn change_and_invite_bodies_exact_per_action() {
        for action in ACCESS_ACTIONS {
            let input = AccessChangeInput {
                binding_id: "bind-1".to_owned(),
                action: action.to_owned(),
                expected_version: 2,
                reason: "Verified evidence supports this decision".to_owned(),
            };
            let body: Value =
                serde_json::from_str(&access_change_body(&input).expect("body")).expect("json");
            assert_eq!(
                body,
                serde_json::json!({
                    "action": action,
                    "expectedVersion": 2,
                    "reason": "Verified evidence supports this decision",
                })
            );
        }
        for action in INVITE_ACTIONS {
            let input = InviteInput {
                binding_id: "bind-1".to_owned(),
                action: action.to_owned(),
                expected_version: 2,
                reason: "Customer asked for portal sign-in".to_owned(),
            };
            let body: Value =
                serde_json::from_str(&invite_body(&input).expect("body")).expect("json");
            assert_eq!(
                body,
                serde_json::json!({
                    "action": action,
                    "expectedVersion": 2,
                    "reason": "Customer asked for portal sign-in",
                })
            );
        }
        let bad = AccessChangeInput {
            binding_id: "bind-1".to_owned(),
            action: "delete".to_owned(),
            expected_version: 2,
            reason: "Verified evidence supports this decision".to_owned(),
        };
        assert!(access_change_body(&bad).is_err());
        let bad_invite = InviteInput {
            binding_id: "bind-1".to_owned(),
            action: "revoke".to_owned(),
            expected_version: 2,
            reason: "Customer asked for portal sign-in".to_owned(),
        };
        assert!(invite_body(&bad_invite).is_err());
    }

    #[test]
    fn allowed_actions_follow_server_flags() {
        let pending = row("pending", true, true, true, false, 1);
        assert_eq!(
            access_allowed_actions(&pending),
            vec!["approve", "reject", "revoke"]
        );
        let approved = row("approved", false, false, true, true, 2);
        assert_eq!(access_allowed_actions(&approved), vec!["revoke"]);
        assert_eq!(access_invite_action(&approved, &[]), Some("invite"));
        assert_eq!(
            access_invite_action(&approved, &[invitation("queued", 1)]),
            Some("resend")
        );
        assert_eq!(
            access_invite_action(&approved, &[invitation("expired", 1)]),
            Some("invite")
        );
        let rejected = row("rejected", false, false, false, false, 2);
        assert!(access_allowed_actions(&rejected).is_empty());
        assert_eq!(access_invite_action(&rejected, &[]), None);
        assert!(access_change_input_for(&rejected, "approve", "Verified evidence here").is_err());
        let change = access_change_input_for(&pending, "approve", "  Verified evidence here  ")
            .expect("change input");
        assert_eq!(change.expected_version, 1);
        assert_eq!(change.reason, "Verified evidence here");
        let invite = invite_input_for(&approved, &[invitation("sent", 1)], "Customer asked again")
            .expect("invite input");
        assert_eq!(invite.action, "resend");
        assert_eq!(invite.expected_version, 2);
    }

    #[test]
    fn workspace_parse_populated_and_failclosed() {
        let workspace = access_workspace_of(&workspace_data()).expect("workspace");
        assert_eq!(workspace.rows.len(), 1);
        assert_eq!(workspace.rows[0].number, "INV-9");
        assert!(workspace.rows[0].can_invite);
        assert_eq!(workspace.sources.len(), 1);
        assert!(workspace.can_create);
        let mut dup = workspace_data();
        dup["rows"]
            .as_array_mut()
            .expect("rows")
            .push(row_json("approved", false, false, true, true, 2));
        assert!(access_workspace_of(&dup).is_err());
        let mut bad_flag = workspace_data();
        bad_flag["rows"][0]["canReview"] = Value::Bool(true);
        assert!(access_workspace_of(&bad_flag).is_err());
        let mut bad_status = workspace_data();
        bad_status["rows"][0]["status"] = Value::String("unknown".to_owned());
        assert!(access_workspace_of(&bad_status).is_err());
        let mut missing = workspace_data();
        missing.as_object_mut().expect("object").remove("sources");
        assert!(access_workspace_of(&missing).is_err());
    }

    #[test]
    fn detail_parse_and_failclosed() {
        let detail = access_detail_of(&detail_data(), "bind-1").expect("detail");
        assert_eq!(detail.binding.email, "ops@acme.example");
        assert_eq!(detail.events.len(), 1);
        assert_eq!(detail.reads.len(), 1);
        assert_eq!(detail.invitations.len(), 1);
        assert_eq!(detail.invitation_events.len(), 1);
        assert!(access_detail_of(&detail_data(), "bind-2").is_err());
        let mut wrong_binding = detail_data();
        wrong_binding["invitations"][0]["binding_id"] = Value::String("bind-2".to_owned());
        assert!(access_detail_of(&wrong_binding, "bind-1").is_err());
        let mut orphan_event = detail_data();
        orphan_event["invitationEvents"][0]["invitation_id"] = Value::String("inv-9".to_owned());
        assert!(access_detail_of(&orphan_event, "bind-1").is_err());
        let mut disordered = detail_data();
        disordered["events"]
            .as_array_mut()
            .expect("events")
            .push(serde_json::json!({
                "version": 1,
                "action": "request",
                "actor_id": "u-requester",
                "reason": "Customer needs portal access for order",
                "created_at": 1700000002000_i64,
            }));
        assert!(access_detail_of(&disordered, "bind-1").is_err());
    }

    #[test]
    fn receipt_parse_strict() {
        let access = access_receipt_of(&serde_json::json!({
            "id": "bind-1", "status": "approved", "version": 3,
        }))
        .expect("access receipt");
        assert_eq!(access.version, 3);
        assert!(
            access_receipt_of(&serde_json::json!({
                "id": "bind-1", "status": "approved", "version": 3, "extra": true,
            }))
            .is_err()
        );
        assert!(
            access_receipt_of(&serde_json::json!({
                "id": "bind-1", "status": "queued", "version": 3,
            }))
            .is_err()
        );
        let invite = invitation_receipt_of(&serde_json::json!({
            "id": "bind-1",
            "bindingId": "bind-1",
            "invitationId": "inv-1",
            "generation": 1,
            "version": 2,
            "state": "queued",
            "expiresAt": 1893456000000_i64,
        }))
        .expect("invitation receipt");
        assert_eq!(invite.generation, 1);
        assert!(
            invitation_receipt_of(&serde_json::json!({
                "id": "bind-1",
                "bindingId": "bind-1",
                "invitationId": "inv-1",
                "generation": 1,
                "version": 2,
                "state": "sent",
                "expiresAt": 1893456000000_i64,
            }))
            .is_err()
        );
    }

    #[test]
    fn view_transitions_match_receipts() {
        let pending = row("pending", true, true, true, false, 1);
        let approved = row("approved", false, false, true, true, 2);
        let request_intent = AccessRequestIntent {
            input: request_input(),
            key: KEY.to_owned(),
            stamp: "stamp-a".to_owned(),
        };
        let recorded = AccessReceipt {
            id: format!("customer-access-{KEY}"),
            status: "pending".to_owned(),
            version: 1,
        };
        assert!(matches!(
            access_request_view_for(
                true,
                Some(&request_intent),
                Some(&Ok(Some(recorded.clone())))
            ),
            AccessRequestView::Recorded(_)
        ));
        let mut wrong = recorded;
        wrong.id = "customer-access-other".to_owned();
        assert!(matches!(
            access_request_view_for(true, Some(&request_intent), Some(&Ok(Some(wrong)))),
            AccessRequestView::Failed(_)
        ));
        assert!(matches!(
            access_request_view_for(false, None, None),
            AccessRequestView::Hidden
        ));
        let change_intent = AccessChangeIntent {
            input: access_change_input_for(&pending, "approve", "Verified evidence here")
                .expect("change"),
            key: KEY.to_owned(),
            stamp: "stamp-a".to_owned(),
        };
        let outcome = AccessReceipt {
            id: "bind-1".to_owned(),
            status: "approved".to_owned(),
            version: 2,
        };
        assert!(matches!(
            access_change_view_for(&pending, Some(&change_intent), Some(&Ok(Some(outcome)))),
            AccessChangeView::Recorded(_)
        ));
        let invite_intent = InviteIntent {
            input: InviteInput {
                binding_id: "bind-1".to_owned(),
                action: "invite".to_owned(),
                expected_version: 2,
                reason: "Customer asked for portal sign-in".to_owned(),
            },
            key: KEY.to_owned(),
            stamp: "stamp-a".to_owned(),
        };
        let queued = InvitationReceipt {
            id: "bind-1".to_owned(),
            binding_id: "bind-1".to_owned(),
            invitation_id: "inv-1".to_owned(),
            generation: 1,
            version: 2,
            state: "queued".to_owned(),
            expires_at: 1893456000000,
        };
        assert!(matches!(
            invite_view_for(
                &approved,
                &[],
                Some(&invite_intent),
                Some(&Ok(Some(queued)))
            ),
            InviteView::Recorded(_)
        ));
        assert!(matches!(
            invite_view_for(&approved, &[], None, None),
            InviteView::Ready("invite")
        ));
        assert!(matches!(
            invite_view_for(&pending, &[], None, None),
            InviteView::Hidden
        ));
    }

    #[test]
    fn readback_marker_only_when_persisted_decision_missing() {
        let pending = row("pending", true, true, true, false, 1);
        let recorded = AccessChangeView::Recorded(AccessReceipt {
            id: "bind-1".to_owned(),
            status: "approved".to_owned(),
            version: 2,
        });
        assert_eq!(
            access_change_readback_marker("stamp-a", &pending, &recorded).as_deref(),
            Some("stamp-a|change:bind-1@2")
        );
        assert_ne!(
            access_change_readback_marker("stamp-b", &pending, &recorded),
            access_change_readback_marker("stamp-a", &pending, &recorded)
        );
        let persisted = row("approved", false, false, true, true, 2);
        assert_eq!(
            access_change_readback_marker("stamp-a", &persisted, &recorded),
            None
        );
        assert_eq!(
            access_change_readback_marker("stamp-a", &pending, &AccessChangeView::Ready),
            None
        );
        let intent = AccessChangeIntent {
            input: access_change_input_for(&pending, "approve", "Verified evidence here")
                .expect("change"),
            key: KEY.to_owned(),
            stamp: "stamp-a".to_owned(),
        };
        assert!(matches!(
            access_change_view_for(&persisted, Some(&intent), None),
            AccessChangeView::Hidden
        ));
        let no_longer_allowed = row("pending", false, false, true, false, 1);
        assert!(matches!(
            access_change_view_for(&no_longer_allowed, Some(&intent), None),
            AccessChangeView::Hidden
        ));
    }

    #[test]
    fn stale_scope_intents_and_results_rejected_after_scope_change() {
        let pending = row("pending", true, true, true, false, 1);
        let approved = row("approved", false, false, true, true, 2);
        let change_intent = AccessChangeIntent {
            input: access_change_input_for(&pending, "approve", "Verified evidence here")
                .expect("change"),
            key: KEY.to_owned(),
            stamp: "stamp-a".to_owned(),
        };
        let outcome = AccessReceipt {
            id: "bind-1".to_owned(),
            status: "approved".to_owned(),
            version: 2,
        };
        assert!(matches!(
            local_change_state(
                &pending,
                Some(&change_intent),
                None,
                Some(&Ok(Some(outcome.clone()))),
                "stamp-a",
            ),
            AccessChangeView::Recorded(_)
        ));
        assert!(matches!(
            local_change_state(
                &pending,
                Some(&change_intent),
                None,
                Some(&Ok(Some(outcome.clone()))),
                "stamp-b",
            ),
            AccessChangeView::Ready
        ));
        assert!(matches!(
            local_change_state(
                &pending,
                Some(&change_intent),
                None,
                Some(&Err(stale_org_error())),
                "stamp-b",
            ),
            AccessChangeView::Ready
        ));
        assert!(matches!(
            local_change_state(&pending, Some(&change_intent), None, None, "stamp-b"),
            AccessChangeView::Ready
        ));
        let invite_intent = InviteIntent {
            input: InviteInput {
                binding_id: "bind-1".to_owned(),
                action: "invite".to_owned(),
                expected_version: 2,
                reason: "Customer asked for portal sign-in".to_owned(),
            },
            key: KEY.to_owned(),
            stamp: "stamp-a".to_owned(),
        };
        let queued = InvitationReceipt {
            id: "bind-1".to_owned(),
            binding_id: "bind-1".to_owned(),
            invitation_id: "inv-1".to_owned(),
            generation: 1,
            version: 2,
            state: "queued".to_owned(),
            expires_at: 1893456000000,
        };
        assert!(matches!(
            local_invite_state(
                &approved,
                &[],
                Some(&invite_intent),
                None,
                Some(&Ok(Some(queued.clone()))),
                "stamp-a",
            ),
            InviteView::Recorded(_)
        ));
        assert!(matches!(
            local_invite_state(
                &approved,
                &[],
                Some(&invite_intent),
                None,
                Some(&Ok(Some(queued))),
                "stamp-b",
            ),
            InviteView::Ready("invite")
        ));
        assert!(intent_fresh("stamp-a", "stamp-a"));
        assert!(!intent_fresh("stamp-a", "stamp-b"));
    }

    #[test]
    fn http_list_workspace_shape() {
        let rec = Rec::queued(&[(200, &envelope(workspace_data()))]);
        let port = http(rec.clone());
        let workspace = run(port.list_access()).expect("workspace");
        assert_eq!(workspace.rows.len(), 1);
        assert!(workspace.can_create);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(
            calls[0]
                .1
                .ends_with("/api/v1/holdings/acme/customer-access")
        );
    }

    #[test]
    fn http_detail_history_and_missing() {
        let rec = Rec::queued(&[(200, &envelope(detail_data()))]);
        let port = http(rec.clone());
        let detail = run(port.get_access("bind-1"))
            .expect("detail")
            .expect("present");
        assert_eq!(detail.invitations.len(), 1);
        assert_eq!(detail.invitations[0].state, "queued");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(
            calls[0]
                .1
                .ends_with("/customer-access/bind-1/detail-history")
        );
        let rec = Rec::queued(&[(404, "{}")]);
        let port = http(rec);
        assert!(matches!(run(port.get_access("bind-9")), Ok(None)));
    }

    #[test]
    fn http_request_exact_replay_and_receipt() {
        let reply = envelope(serde_json::json!({
            "id": format!("customer-access-{KEY}"),
            "status": "pending",
            "version": 1,
        }));
        let rec = Rec::queued(&[(200, &reply), (200, &reply)]);
        let port = http(rec.clone());
        let first = run(port.request_access(&request_input(), KEY)).expect("first");
        let second = run(port.request_access(&request_input(), KEY)).expect("replay");
        assert_eq!(first, second);
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "POST");
        assert!(
            calls[0]
                .1
                .ends_with("/api/v1/holdings/acme/customer-access")
        );
        assert_eq!(header(&calls[0].2, "idempotency-key"), Some(KEY));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent body");
        assert_eq!(calls[0].3, calls[1].3);
        assert_eq!(sent["email"], "ops@acme.example");
        assert_eq!(sent["orderId"], "ord-1");
        let rec = Rec::queued(&[(
            200,
            &envelope(serde_json::json!({
                "id": "customer-access-other",
                "status": "pending",
                "version": 1,
            })),
        )]);
        let port = http(rec);
        assert!(matches!(
            run(port.request_access(&request_input(), KEY)),
            Err(CustomerError::Unavailable(_))
        ));
    }

    #[test]
    fn http_change_approve_exact_and_mismatch() {
        let input = AccessChangeInput {
            binding_id: "bind-1".to_owned(),
            action: "approve".to_owned(),
            expected_version: 1,
            reason: "Verified evidence supports this decision".to_owned(),
        };
        let reply = envelope(serde_json::json!({
            "id": "bind-1", "status": "approved", "version": 2,
        }));
        let rec = Rec::queued(&[(200, &reply)]);
        let port = http(rec.clone());
        let receipt = run(port.change_access(&input, KEY)).expect("change");
        assert_eq!(receipt.version, 2);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].1.ends_with("/customer-access/bind-1"));
        assert_eq!(header(&calls[0].2, "idempotency-key"), Some(KEY));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent body");
        assert_eq!(
            sent,
            serde_json::json!({
                "action": "approve",
                "expectedVersion": 1,
                "reason": "Verified evidence supports this decision",
            })
        );
        let rec = Rec::queued(&[(
            200,
            &envelope(serde_json::json!({
                "id": "bind-1", "status": "rejected", "version": 2,
            })),
        )]);
        let port = http(rec);
        assert!(run(port.change_access(&input, KEY)).is_err());
    }

    #[test]
    fn http_invite_and_resend_exact_and_mismatch() {
        for action in INVITE_ACTIONS {
            let input = InviteInput {
                binding_id: "bind-1".to_owned(),
                action: action.to_owned(),
                expected_version: 2,
                reason: "Customer asked for portal sign-in".to_owned(),
            };
            let reply = envelope(serde_json::json!({
                "id": "bind-1",
                "bindingId": "bind-1",
                "invitationId": "inv-2",
                "generation": 2,
                "version": 2,
                "state": "queued",
                "expiresAt": 1893456000000_i64,
            }));
            let rec = Rec::queued(&[(200, &reply)]);
            let port = http(rec.clone());
            let receipt = run(port.issue_invitation(&input, KEY)).expect("invite");
            assert_eq!(receipt.generation, 2);
            let calls = rec.calls();
            assert_eq!(calls.len(), 1);
            assert!(calls[0].1.ends_with("/customer-access/bind-1/invitations"));
            assert_eq!(header(&calls[0].2, "idempotency-key"), Some(KEY));
            let sent: Value = serde_json::from_str(&calls[0].3).expect("sent body");
            assert_eq!(sent["action"], action);
        }
        let bad = InviteInput {
            binding_id: "bind-1".to_owned(),
            action: "invite".to_owned(),
            expected_version: 2,
            reason: "Customer asked for portal sign-in".to_owned(),
        };
        let rec = Rec::queued(&[(
            200,
            &envelope(serde_json::json!({
                "id": "bind-1",
                "bindingId": "bind-2",
                "invitationId": "inv-2",
                "generation": 2,
                "version": 2,
                "state": "queued",
                "expiresAt": 1893456000000_i64,
            })),
        )]);
        let port = http(rec);
        assert!(run(port.issue_invitation(&bad, KEY)).is_err());
        let rec = Rec::queued(&[(
            409,
            "{\"error\":{\"message\":\"invitation already active\"}}",
        )]);
        let port = http(rec);
        assert!(matches!(
            run(port.issue_invitation(&bad, KEY)),
            Err(CustomerError::Conflict(_))
        ));
    }

    #[test]
    fn http_validation_never_reaches_transport() {
        let rec = Rec::queued(&[]);
        let port = http(rec.clone());
        let mut bad_email = request_input();
        bad_email.email = "not-an-email".to_owned();
        assert!(matches!(
            run(port.request_access(&bad_email, KEY)),
            Err(CustomerError::Invalid(_))
        ));
        let bad_change = AccessChangeInput {
            binding_id: "bind-1".to_owned(),
            action: "approve".to_owned(),
            expected_version: 1,
            reason: "no".to_owned(),
        };
        assert!(run(port.change_access(&bad_change, KEY)).is_err());
        let bad_invite = InviteInput {
            binding_id: "bind-1".to_owned(),
            action: "invite".to_owned(),
            expected_version: 0,
            reason: "Customer asked for portal sign-in".to_owned(),
        };
        assert!(run(port.issue_invitation(&bad_invite, KEY)).is_err());
        assert!(run(port.get_access("")).is_err());
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_forbidden_maps_to_unauthorized() {
        let rec = Rec::queued(&[(403, "{}"), (403, "{}"), (403, "{}")]);
        let port = http(rec.clone());
        assert!(matches!(
            run(port.list_access()),
            Err(CustomerError::Unauthorized)
        ));
        let input = AccessChangeInput {
            binding_id: "bind-1".to_owned(),
            action: "approve".to_owned(),
            expected_version: 1,
            reason: "Verified evidence supports this decision".to_owned(),
        };
        assert!(matches!(
            run(port.change_access(&input, KEY)),
            Err(CustomerError::Unauthorized)
        ));
        let invite = InviteInput {
            binding_id: "bind-1".to_owned(),
            action: "invite".to_owned(),
            expected_version: 2,
            reason: "Customer asked for portal sign-in".to_owned(),
        };
        assert!(matches!(
            run(port.issue_invitation(&invite, "access-test-key-0002")),
            Err(CustomerError::Unauthorized)
        ));
        assert_eq!(rec.calls().len(), 3);
    }
}
