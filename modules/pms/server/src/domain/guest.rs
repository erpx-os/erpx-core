//! PMS guest directory commands.
//!
//! These rules are the retained `guest.save` and `guest.service_request`
//! transitions (`modules/pms/ui/src/lib/pms-engine.ts`) reduced to owner
//! facts: the property row and, when the command names one, the target
//! `guest` record (including its embedded `serviceRequests`). They never
//! read a Finance journal or a People projection. A command result is a
//! property receipt version, never a permission proof.
use super::pms_workspace_command::permission;
use super::room_board::{
    PmsBoardActor, PmsPropertyRow, PmsRecord, cp_len, ecma_trim, not_found, parse_date,
    record_not_found,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Retained `idField` limit (never trimmed) and `textField` limit (trimmed).
pub const MAX_ID: usize = 128;
pub const MAX_TEXT: usize = 2_000;
/// Owner email bound, mirroring the retained `guestInputSchema` (`max(254)`).
pub const MAX_EMAIL: usize = 254;
/// Retained `preferredLanguage` / `roomPreference` trimmed limits.
pub const MAX_LANGUAGE: usize = 40;
pub const MAX_ROOM_PREFERENCE: usize = 200;
/// Retained service-request `text` trimmed limit.
pub const MAX_REQUEST_TEXT: usize = 500;
/// Retained embedded service requests per guest record.
pub const MAX_SERVICE_REQUESTS: usize = 100;

/// The retained guest directory command family.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PmsGuestOperation {
    GuestSave,
    ServiceRequest,
}

impl PmsGuestOperation {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "guest.save" => Some(Self::GuestSave),
            "guest.service_request" => Some(Self::ServiceRequest),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::GuestSave => "guest.save",
            Self::ServiceRequest => "guest.service_request",
        }
    }

    /// Retained receipt, audit and outbox operation (`pms.${op}`).
    pub fn receipt_operation(self) -> &'static str {
        match self {
            Self::GuestSave => "pms.guest.save",
            Self::ServiceRequest => "pms.guest.service_request",
        }
    }

    /// Retained `operationPermission` for this operation.
    pub fn permission(self) -> &'static str {
        permission(self.as_str())
    }

    /// Record family written by the command.
    pub fn aggregate(self) -> &'static str {
        "guest"
    }
}

/// Retained service-request `state` enum.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PmsServiceRequestState {
    Open,
    Completed,
    Cancelled,
}

impl PmsServiceRequestState {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "open" => Some(Self::Open),
            "completed" => Some(Self::Completed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
        }
    }
}

/// Retained `guest.save` input. Text fields arrive post-Zod: absent
/// defaulted texts are `""`; absent optionals are `None`.
#[derive(Clone, Debug)]
pub struct PmsGuestSaveInput {
    pub id: Option<String>,
    pub name: String,
    pub email: String,
    pub phone: String,
    pub nationality: String,
    pub document_ref: String,
    pub notes: String,
    pub preferred_language: Option<String>,
    pub room_preference: Option<String>,
}

/// Retained `guest.service_request` input.
#[derive(Clone, Debug)]
pub struct PmsServiceRequestInput {
    pub guest_id: String,
    pub request_id: Option<String>,
    pub text: String,
    pub state: PmsServiceRequestState,
}

/// One typed input per operation. The variant must match
/// [`PmsGuestCommand::operation`].
#[derive(Clone, Debug)]
pub enum PmsGuestInput {
    Save(PmsGuestSaveInput),
    ServiceRequest(PmsServiceRequestInput),
}

impl PmsGuestInput {
    /// Guest record id this command names, when the retained input names one.
    pub fn target_id(&self) -> Option<&str> {
        match self {
            Self::Save(input) => input.id.as_deref(),
            Self::ServiceRequest(input) => Some(&input.guest_id),
        }
    }
}

/// One retained guest directory command against the current property snapshot.
#[derive(Clone, Debug)]
pub struct PmsGuestCommand {
    pub operation: PmsGuestOperation,
    pub property_id: String,
    /// Current `pms_properties.version`. Required: this family never
    /// accepts a stale property snapshot.
    pub expected_version: i64,
    pub input: PmsGuestInput,
}

impl PmsGuestCommand {
    pub fn operation(&self) -> PmsGuestOperation {
        self.operation
    }

    /// Retained `.trim()` boundaries for texts and requests. Ids and the
    /// email (which has no retained trim) are never trimmed.
    pub fn normalize(&mut self) {
        match &mut self.input {
            PmsGuestInput::Save(input) => {
                input.name = ecma_trim(&input.name).to_owned();
                input.phone = ecma_trim(&input.phone).to_owned();
                input.nationality = ecma_trim(&input.nationality).to_owned();
                input.document_ref = ecma_trim(&input.document_ref).to_owned();
                input.notes = ecma_trim(&input.notes).to_owned();
                if let Some(value) = &mut input.preferred_language {
                    *value = ecma_trim(value).to_owned();
                }
                if let Some(value) = &mut input.room_preference {
                    *value = ecma_trim(value).to_owned();
                }
            }
            PmsGuestInput::ServiceRequest(input) => {
                input.text = ecma_trim(&input.text).to_owned();
            }
        }
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        let matches = matches!(
            (self.operation, &self.input),
            (PmsGuestOperation::GuestSave, PmsGuestInput::Save(_))
                | (
                    PmsGuestOperation::ServiceRequest,
                    PmsGuestInput::ServiceRequest(_)
                )
        );
        if !matches || !valid_id(&self.property_id) || self.expected_version < 1 {
            return Err(invalid());
        }
        match &self.input {
            PmsGuestInput::Save(input) => {
                if input.id.as_deref().is_some_and(|id| !valid_id(id))
                    || !valid_text(&input.name)
                    || !(input.email.is_empty()
                        || (cp_len(&input.email) <= MAX_EMAIL && valid_email(&input.email)))
                    || cp_len(ecma_trim(&input.phone)) > MAX_TEXT
                    || cp_len(ecma_trim(&input.nationality)) > MAX_TEXT
                    || cp_len(ecma_trim(&input.document_ref)) > MAX_TEXT
                    || cp_len(ecma_trim(&input.notes)) > MAX_TEXT
                    || input
                        .preferred_language
                        .as_deref()
                        .is_some_and(|value| cp_len(ecma_trim(value)) > MAX_LANGUAGE)
                    || input
                        .room_preference
                        .as_deref()
                        .is_some_and(|value| cp_len(ecma_trim(value)) > MAX_ROOM_PREFERENCE)
                {
                    return Err(invalid());
                }
            }
            PmsGuestInput::ServiceRequest(input) => {
                if !valid_id(&input.guest_id)
                    || input.request_id.as_deref().is_some_and(|id| !valid_id(id))
                    || !(1..=MAX_REQUEST_TEXT).contains(&cp_len(ecma_trim(&input.text)))
                {
                    return Err(invalid());
                }
            }
        }
        Ok(())
    }
}

fn valid_id(value: &str) -> bool {
    !value.is_empty() && cp_len(value) <= MAX_ID && !value.chars().any(char::is_control)
}

fn valid_text(value: &str) -> bool {
    (1..=MAX_TEXT).contains(&cp_len(ecma_trim(value)))
}

/// Retained `z.email()` boundary is wider than this ASCII check; the
/// retained mandatory shape (one local part, one domain label with a dot,
/// no whitespace or control characters) is enforced, mirroring
/// `domain/reservation.rs::valid_email`. The stored value is untrimmed,
/// exactly as the retained schema keeps it.
fn valid_email(value: &str) -> bool {
    let mut parts = value.split('@');
    let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    !local.is_empty()
        && !domain.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !value.chars().any(|c| c.is_whitespace() || c.is_control())
}

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "PMS_GUEST_REQUEST_INVALID",
        "Use one bounded guest action with the current hotel version.",
    )
}

pub fn record_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_GUEST_RECORD_INVALID",
        "The guest record could not be read safely.",
    )
}

pub fn read_limit(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, "PMS_GUEST_READ_LIMIT", message)
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn version_conflict() -> BusinessError {
    conflict(
        "PMS_VERSION_CONFLICT",
        "Hotel data changed. Load the latest version and review again.",
    )
}

/// Owner command context. The board actor supplies Company/branch scope,
/// permissions, module and work-context expiry; the assignment facts are
/// retained receipt evidence without granting anything.
#[derive(Clone, Debug)]
pub struct PmsGuestActor {
    pub board: PmsBoardActor,
    pub assignment_id: String,
    pub role: String,
    pub revision: i64,
    pub assignment_version: i64,
}

impl PmsGuestActor {
    /// Mirror of the retained workspace gate (read permission, module,
    /// branch area, unexpired work context) followed by the retained
    /// `operationPermission` for this operation.
    pub fn require_command(
        &self,
        operation: PmsGuestOperation,
        now: i64,
    ) -> Result<(), BusinessError> {
        let board = &self.board;
        if !board.has("pms.read") {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "PERMISSION_REQUIRED",
                "Your selected role does not grant this permission.",
            ));
        }
        if !board.modules.iter().any(|module| module == "pms") {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "MODULE_FORBIDDEN",
                "Hotels are unavailable to the selected role.",
            ));
        }
        if board.department_id.is_some() {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "PMS_BRANCH_REQUIRED",
                "Select a company or branch area.",
            ));
        }
        if now >= board.expires_at {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "WORK_CONTEXT_CHANGED",
                "Your selected work context changed. Review the current workspace and role.",
            ));
        }
        if !board.has(operation.permission()) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "PERMISSION_REQUIRED",
                "Your selected role does not grant this permission.",
            ));
        }
        if self.assignment_id.is_empty()
            || cp_len(&self.assignment_id) > 200
            || self.assignment_id.chars().any(char::is_control)
            || self.role.is_empty()
            || cp_len(&self.role) > 200
            || self.role.chars().any(char::is_control)
            || self.revision < 0
            || self.assignment_version < 1
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "PMS_COMMAND_CONTEXT_INVALID",
                "Your selected work context cannot submit this hotel action.",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PmsGuestResult {
    /// Guest record id (`guest.save`) or service-request id
    /// (`guest.service_request`), matching retained `resultId`.
    pub id: String,
    pub property_id: String,
    pub version: i64,
}

/// Authoritative owner snapshot loaded under the property row lock.
#[derive(Clone, Debug)]
pub struct PmsGuestFacts {
    pub property: PmsPropertyRow,
    /// Target guest record, when the command names one.
    pub guest: Option<PmsRecord>,
}

impl PmsGuestFacts {
    pub fn empty(property: PmsPropertyRow) -> Self {
        Self {
            property,
            guest: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct PmsGuestPlan {
    pub result: PmsGuestResult,
    /// Updated guest record (never also a created record).
    pub record: Option<PmsRecord>,
    /// New guest record this command created.
    pub new_record: Option<PmsRecord>,
    /// Property version after this command. Audit/outbox rows use this.
    pub property_version: i64,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
struct ServiceRequestFacts {
    id: String,
    text: String,
    state: PmsServiceRequestState,
    created_at: i64,
    created_by: String,
    updated_at: i64,
    updated_by: String,
}

impl ServiceRequestFacts {
    fn read(value: &serde_json::Value) -> Result<Self, BusinessError> {
        let data = value.as_object().ok_or_else(record_invalid)?;
        let text = data
            .get("text")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(record_invalid)?;
        if !(1..=MAX_REQUEST_TEXT).contains(&cp_len(ecma_trim(text))) {
            return Err(record_invalid());
        }
        let state = data
            .get("state")
            .and_then(serde_json::Value::as_str)
            .and_then(PmsServiceRequestState::parse)
            .ok_or_else(record_invalid)?;
        Ok(Self {
            id: text_field(data, "id")?,
            text: text.to_owned(),
            state,
            created_at: int_field(data, "createdAt")?,
            created_by: text_field(data, "createdBy")?,
            updated_at: int_field(data, "updatedAt")?,
            updated_by: text_field(data, "updatedBy")?,
        })
    }
}

fn text_field(
    data: &serde_json::Map<String, serde_json::Value>,
    key: &'static str,
) -> Result<String, BusinessError> {
    let value = data
        .get(key)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(record_invalid)?;
    if value.is_empty() || cp_len(value) > 200 || value.chars().any(char::is_control) {
        return Err(record_invalid());
    }
    Ok(value.to_owned())
}

fn int_field(
    data: &serde_json::Map<String, serde_json::Value>,
    key: &'static str,
) -> Result<i64, BusinessError> {
    data.get(key)
        .and_then(serde_json::Value::as_i64)
        .ok_or_else(record_invalid)
}

/// Bounded embedded service requests of one guest record, each validated.
fn requests(record: &PmsRecord) -> Result<Vec<serde_json::Value>, BusinessError> {
    if record.kind != "guest" {
        return Err(record_invalid());
    }
    let data = record.data.as_object().ok_or_else(record_invalid)?;
    let Some(value) = data.get("serviceRequests") else {
        return Ok(Vec::new());
    };
    let entries = value.as_array().ok_or_else(record_invalid)?;
    if entries.len() > MAX_SERVICE_REQUESTS {
        return Err(read_limit(
            "The guest has more service requests than this command can read.",
        ));
    }
    for entry in entries {
        ServiceRequestFacts::read(entry)?;
    }
    Ok(entries.clone())
}

fn guest_object(
    record: &mut PmsRecord,
) -> Result<&mut serde_json::Map<String, serde_json::Value>, BusinessError> {
    if record.kind != "guest" {
        return Err(record_invalid());
    }
    record.data.as_object_mut().ok_or_else(record_invalid)
}

fn touch(record: &mut PmsRecord, now: i64) {
    record.version += 1;
    record.updated_at = now;
}

/// Deterministic identity for a record this family creates. The retained
/// engine mints a UUID; deriving it from the retained command key keeps
/// one key on one record.
fn created_record_id(
    prefix: &'static str,
    key: &CommandKey,
    property_id: &str,
    scope: &str,
) -> String {
    let digest = Sha256::digest(
        format!("pms-{prefix}-create:{}:{property_id}:{scope}", key.as_str()).as_bytes(),
    );
    format!("pms-{prefix}-{}", hex::encode(&digest[..16]))
}

/// Plan one retained guest directory command. The property row is already
/// locked and `command.expected_version` must match it. Every stored fact
/// is validated before any row is written.
pub fn plan_guest(
    actor: &PmsGuestActor,
    key: &CommandKey,
    facts: &PmsGuestFacts,
    command: &PmsGuestCommand,
    now: i64,
) -> Result<PmsGuestPlan, BusinessError> {
    let mut command = command.clone();
    command.normalize();
    command.validate()?;
    let command = &command;
    if facts.property.id != command.property_id
        || facts.property.company_id != actor.board.company_id
        || actor
            .board
            .branch_id
            .as_ref()
            .is_some_and(|branch| branch != &facts.property.branch_id)
        || facts.property.business_date.chars().count() != 10
        || parse_date(&facts.property.business_date).is_none()
        || facts.property.version < 1
    {
        return Err(not_found());
    }
    if facts.property.version != command.expected_version {
        return Err(version_conflict());
    }
    // Retained pre-switch gates: day close blocks every operation here;
    // hotel setup blocks every operation except `*.save`.
    match facts.property.state.as_str() {
        "open" => {}
        "closing" => {
            return Err(conflict(
                "PMS_DAY_CLOSING",
                "Day close is in progress. Please wait for it to finish",
            ));
        }
        "setup" if command.operation == PmsGuestOperation::GuestSave => {}
        "setup" => {
            return Err(conflict(
                "PMS_SETUP_REQUIRED",
                "Review readiness and open the hotel first",
            ));
        }
        _ => return Err(record_invalid()),
    }
    let property_version = facts.property.version + 1;
    let mut plan = PmsGuestPlan {
        result: PmsGuestResult {
            id: String::new(),
            property_id: facts.property.id.clone(),
            version: property_version,
        },
        record: None,
        new_record: None,
        property_version,
    };
    match &command.input {
        PmsGuestInput::Save(input) if input.id.is_none() => {
            let id = created_record_id("guest", key, &facts.property.id, &input.name);
            let mut data = serde_json::json!({
                "name": input.name,
                "email": input.email,
                "phone": input.phone,
                "nationality": input.nationality,
                "documentRef": input.document_ref,
                "notes": input.notes,
            });
            if let Some(language) = &input.preferred_language {
                data["preferredLanguage"] = serde_json::json!(language);
            }
            if let Some(preference) = &input.room_preference {
                data["roomPreference"] = serde_json::json!(preference);
            }
            plan.new_record = Some(PmsRecord {
                id: id.clone(),
                kind: "guest".to_owned(),
                version: 1,
                updated_at: now,
                data,
            });
            plan.result.id = id;
        }
        PmsGuestInput::Save(input) => {
            let mut record = facts.guest.clone().ok_or_else(record_not_found)?;
            let guest_id = record.id.clone();
            // Retained update spreads the parsed input over stored data:
            // defaulted fields reset, unknown keys (serviceRequests)
            // survive, absent optionals drop their key, and the parsed
            // `id` lands in data as well.
            {
                let data = guest_object(&mut record)?;
                data.insert("name".into(), serde_json::json!(input.name));
                data.insert("email".into(), serde_json::json!(input.email));
                data.insert("phone".into(), serde_json::json!(input.phone));
                data.insert("nationality".into(), serde_json::json!(input.nationality));
                data.insert("documentRef".into(), serde_json::json!(input.document_ref));
                data.insert("notes".into(), serde_json::json!(input.notes));
                match &input.preferred_language {
                    Some(language) => {
                        data.insert("preferredLanguage".into(), serde_json::json!(language));
                    }
                    None => {
                        data.remove("preferredLanguage");
                    }
                }
                match &input.room_preference {
                    Some(preference) => {
                        data.insert("roomPreference".into(), serde_json::json!(preference));
                    }
                    None => {
                        data.remove("roomPreference");
                    }
                }
                data.insert("id".into(), serde_json::json!(guest_id));
            }
            touch(&mut record, now);
            plan.result.id = record.id.clone();
            plan.record = Some(record);
        }
        PmsGuestInput::ServiceRequest(input) => {
            let mut record = facts.guest.clone().ok_or_else(record_not_found)?;
            let mut entries = requests(&record)?;
            if let Some(request_id) = &input.request_id {
                let entry = entries
                    .iter_mut()
                    .find(|entry| {
                        entry
                            .get("id")
                            .and_then(serde_json::Value::as_str)
                            .is_some_and(|id| id == request_id)
                    })
                    .ok_or_else(|| {
                        conflict(
                            "PMS_REQUEST_NOT_FOUND",
                            "Service request not found for this guest",
                        )
                    })?;
                let existing = ServiceRequestFacts::read(entry)?;
                if existing.state != PmsServiceRequestState::Open {
                    return Err(conflict(
                        "PMS_REQUEST_CLOSED",
                        "Closed requests cannot be rewritten",
                    ));
                }
                let data = entry.as_object_mut().ok_or_else(record_invalid)?;
                data.insert("text".into(), serde_json::json!(input.text));
                data.insert("state".into(), serde_json::json!(input.state.as_str()));
                data.insert("updatedAt".into(), serde_json::json!(now));
                data.insert("updatedBy".into(), serde_json::json!(actor.board.user_id));
                plan.result.id = request_id.clone();
            } else {
                if input.state != PmsServiceRequestState::Open {
                    return Err(conflict(
                        "PMS_REQUEST_INVALID_STATE",
                        "New service requests start open",
                    ));
                }
                if entries.len() >= MAX_SERVICE_REQUESTS {
                    return Err(conflict(
                        "PMS_REQUEST_LIMIT",
                        "Export and review this guest's requests before adding more",
                    ));
                }
                let id =
                    created_record_id("guest-request", key, &facts.property.id, &input.guest_id);
                entries.push(serde_json::json!({
                    "id": id,
                    "text": input.text,
                    "state": input.state.as_str(),
                    "createdAt": now,
                    "createdBy": actor.board.user_id,
                    "updatedAt": now,
                    "updatedBy": actor.board.user_id,
                }));
                plan.result.id = id;
            }
            {
                let data = guest_object(&mut record)?;
                data.insert("serviceRequests".into(), serde_json::Value::Array(entries));
            }
            touch(&mut record, now);
            plan.record = Some(record);
        }
    }
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const NOW: i64 = 5_000;

    fn actor(user: &str) -> PmsGuestActor {
        PmsGuestActor {
            board: PmsBoardActor {
                user_id: user.into(),
                company_id: "company".into(),
                branch_id: Some("north".into()),
                department_id: None,
                permissions: vec![
                    "pms.read".into(),
                    "pms.reservations".into(),
                    "pms.frontdesk".into(),
                ],
                modules: vec!["pms".into()],
                expires_at: 10_000,
            },
            assignment_id: "assignment".into(),
            role: "frontdesk".into(),
            revision: 1,
            assignment_version: 1,
        }
    }

    fn property(state: &str) -> PmsPropertyRow {
        PmsPropertyRow {
            id: "property".into(),
            company_id: "company".into(),
            branch_id: "north".into(),
            name: "Hotel".into(),
            business_date: "2026-11-04".into(),
            state: state.into(),
            config_json: json!({ "approvedBy": "reviewer" }).to_string(),
            version: 1,
        }
    }

    fn key() -> CommandKey {
        CommandKey::new("guest-command-0001").unwrap()
    }

    fn guest_record(requests: Vec<serde_json::Value>) -> PmsRecord {
        PmsRecord {
            id: "guest-1".into(),
            kind: "guest".into(),
            version: 3,
            updated_at: 1,
            data: json!({
                "name": "Ada", "email": "ada@example.com", "phone": "123",
                "nationality": "TH", "documentRef": "P1", "notes": "",
                "preferredLanguage": "th", "roomPreference": "high floor",
                "serviceRequests": requests,
            }),
        }
    }

    fn request(id: &str, state: &str) -> serde_json::Value {
        json!({
            "id": id, "text": "Extra towels", "state": state,
            "createdAt": 10, "createdBy": "desk", "updatedAt": 10,
            "updatedBy": "desk",
        })
    }

    fn save_input(id: Option<&str>) -> PmsGuestSaveInput {
        PmsGuestSaveInput {
            id: id.map(str::to_owned),
            name: " Ada Lovelace ".into(),
            email: "ada@example.com".into(),
            phone: " 555 ".into(),
            nationality: "TH".into(),
            document_ref: "P1".into(),
            notes: "VIP".into(),
            preferred_language: Some(" en ".into()),
            room_preference: None,
        }
    }

    fn command(operation: PmsGuestOperation, input: PmsGuestInput) -> PmsGuestCommand {
        PmsGuestCommand {
            operation,
            property_id: "property".into(),
            expected_version: 1,
            input,
        }
    }

    fn service_command(request_id: Option<&str>, state: PmsServiceRequestState) -> PmsGuestCommand {
        command(
            PmsGuestOperation::ServiceRequest,
            PmsGuestInput::ServiceRequest(PmsServiceRequestInput {
                guest_id: "guest-1".into(),
                request_id: request_id.map(str::to_owned),
                text: " Wake-up call ".into(),
                state,
            }),
        )
    }

    #[test]
    fn save_create_trims_and_omits_absent_optionals() {
        let facts = PmsGuestFacts::empty(property("open"));
        let plan = plan_guest(
            &actor("desk"),
            &key(),
            &facts,
            &command(
                PmsGuestOperation::GuestSave,
                PmsGuestInput::Save(save_input(None)),
            ),
            NOW,
        )
        .unwrap();
        let record = plan.new_record.unwrap();
        assert_eq!(record.kind, "guest");
        assert_eq!(record.data["name"], "Ada Lovelace");
        assert_eq!(record.data["phone"], "555");
        assert_eq!(record.data["preferredLanguage"], "en");
        assert!(record.data.get("roomPreference").is_none());
        assert!(plan.result.id.starts_with("pms-guest-"));
        assert!(plan.record.is_none());
    }

    #[test]
    fn save_update_merges_resets_and_preserves_requests() {
        let mut facts = PmsGuestFacts::empty(property("open"));
        facts.guest = Some(guest_record(vec![request("req-1", "open")]));
        let mut input = save_input(Some("guest-1"));
        input.phone = String::new();
        let plan = plan_guest(
            &actor("desk"),
            &key(),
            &facts,
            &command(PmsGuestOperation::GuestSave, PmsGuestInput::Save(input)),
            NOW,
        )
        .unwrap();
        let record = plan.record.unwrap();
        assert_eq!(record.version, 4);
        assert_eq!(record.data["name"], "Ada Lovelace");
        assert_eq!(record.data["phone"], "");
        assert_eq!(record.data["preferredLanguage"], "en");
        assert!(record.data.get("roomPreference").is_none());
        assert_eq!(record.data["id"], "guest-1");
        assert_eq!(record.data["serviceRequests"][0]["id"], "req-1");
        assert_eq!(plan.result.id, "guest-1");
    }

    #[test]
    fn service_request_create_and_update() {
        let mut facts = PmsGuestFacts::empty(property("open"));
        facts.guest = Some(guest_record(vec![request("req-1", "open")]));
        let created = plan_guest(
            &actor("desk"),
            &key(),
            &facts,
            &service_command(None, PmsServiceRequestState::Open),
            NOW,
        )
        .unwrap();
        assert!(created.result.id.starts_with("pms-guest-request-"));
        let record = created.record.unwrap();
        assert_eq!(record.data["serviceRequests"].as_array().unwrap().len(), 2);
        let appended = &record.data["serviceRequests"][1];
        assert_eq!(appended["text"], "Wake-up call");
        assert_eq!(appended["createdBy"], "desk");
        let updated = plan_guest(
            &actor("desk"),
            &key(),
            &facts,
            &service_command(Some("req-1"), PmsServiceRequestState::Completed),
            NOW,
        )
        .unwrap();
        assert_eq!(updated.result.id, "req-1");
        let record = updated.record.unwrap();
        assert_eq!(record.data["serviceRequests"][0]["state"], "completed");
        assert_eq!(record.data["serviceRequests"][0]["updatedAt"], NOW);
        assert_eq!(record.data["serviceRequests"][0]["updatedBy"], "desk");
    }

    #[test]
    fn service_request_guards() {
        let mut facts = PmsGuestFacts::empty(property("open"));
        facts.guest = Some(guest_record(vec![
            request("req-1", "completed"),
            request("req-2", "open"),
        ]));
        let closed = plan_guest(
            &actor("desk"),
            &key(),
            &facts,
            &service_command(Some("req-1"), PmsServiceRequestState::Open),
            NOW,
        )
        .unwrap_err();
        assert_eq!(closed.code, "PMS_REQUEST_CLOSED");
        let missing = plan_guest(
            &actor("desk"),
            &key(),
            &facts,
            &service_command(Some("req-9"), PmsServiceRequestState::Open),
            NOW,
        )
        .unwrap_err();
        assert_eq!(missing.code, "PMS_REQUEST_NOT_FOUND");
        let bad_create = plan_guest(
            &actor("desk"),
            &key(),
            &facts,
            &service_command(None, PmsServiceRequestState::Completed),
            NOW,
        )
        .unwrap_err();
        assert_eq!(bad_create.code, "PMS_REQUEST_INVALID_STATE");
        facts.guest = Some(guest_record(
            (0..100)
                .map(|n| request(&format!("req-{n}"), "open"))
                .collect(),
        ));
        let full = plan_guest(
            &actor("desk"),
            &key(),
            &facts,
            &service_command(None, PmsServiceRequestState::Open),
            NOW,
        )
        .unwrap_err();
        assert_eq!(full.code, "PMS_REQUEST_LIMIT");
    }

    #[test]
    fn bounds_gates_and_permissions() {
        assert_eq!(
            PmsGuestOperation::GuestSave.permission(),
            "pms.reservations"
        );
        assert_eq!(
            PmsGuestOperation::ServiceRequest.permission(),
            "pms.frontdesk"
        );
        let mut bad_email = save_input(None);
        bad_email.email = "not-an-email".into();
        assert!(
            command(PmsGuestOperation::GuestSave, PmsGuestInput::Save(bad_email),)
                .validate()
                .is_err()
        );
        let mut empty_email = save_input(None);
        empty_email.email = String::new();
        assert!(
            command(
                PmsGuestOperation::GuestSave,
                PmsGuestInput::Save(empty_email),
            )
            .validate()
            .is_ok()
        );
        let mut blank_name = save_input(None);
        blank_name.name = "  ".into();
        assert!(
            command(
                PmsGuestOperation::GuestSave,
                PmsGuestInput::Save(blank_name),
            )
            .validate()
            .is_err()
        );
        let setup = PmsGuestFacts::empty(property("setup"));
        assert!(
            plan_guest(
                &actor("desk"),
                &key(),
                &setup,
                &command(
                    PmsGuestOperation::GuestSave,
                    PmsGuestInput::Save(save_input(None)),
                ),
                NOW,
            )
            .is_ok()
        );
        let blocked = plan_guest(
            &actor("desk"),
            &key(),
            &setup,
            &service_command(None, PmsServiceRequestState::Open),
            NOW,
        )
        .unwrap_err();
        assert_eq!(blocked.code, "PMS_SETUP_REQUIRED");
        let closing = PmsGuestFacts::empty(property("closing"));
        let closing_save = plan_guest(
            &actor("desk"),
            &key(),
            &closing,
            &command(
                PmsGuestOperation::GuestSave,
                PmsGuestInput::Save(save_input(None)),
            ),
            NOW,
        )
        .unwrap_err();
        assert_eq!(closing_save.code, "PMS_DAY_CLOSING");
    }
}
