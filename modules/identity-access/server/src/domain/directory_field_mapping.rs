//! Portable Directory field-sync validation and planning.
//!
//! Mirrors the retained TypeScript `fieldSyncInput` schema,
//! `mappedFieldChange` and the mapping `plan` in
//! `application/directory-field-mapping.ts`: Company-scope and
//! `iam.directory.manage` authority are enforced by the caller before
//! planning; connector state, identity, person, stored values and
//! attribute rows are supplied as facts. Nothing here reads a database,
//! request or clock. Preview/save/submit effects stay behind the caller.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt::Write;

pub const MAX_REASON_CHARS: usize = 1_000;
pub const MAX_TEXT_CHARS: usize = 2_000;
pub const AUTHORIZE_OPERATION: &str = "directory.mapping.authorize";

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

pub fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "FIELD_SYNC_REQUEST_INVALID",
        "Review the field sync request and try again.",
    )
}

fn fact_invalid() -> BusinessError {
    BusinessError::invalid("FIELD_FACT_INVALID", "Directory field facts were invalid.")
}

pub fn company_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_REQUIRED",
        "Choose a Company.",
    )
}

pub fn directory_test_required() -> BusinessError {
    conflict(
        "DIRECTORY_TEST_REQUIRED",
        "Read the current connector schema.",
    )
}

pub fn verified_identity_required() -> BusinessError {
    conflict(
        "VERIFIED_IDENTITY_REQUIRED",
        "Choose a person with one explicitly verified account for this connector.",
    )
}

pub fn directory_object_missing() -> BusinessError {
    conflict(
        "DIRECTORY_OBJECT_MISSING",
        "Refresh the linked directory account.",
    )
}

pub fn person_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PERSON_NOT_FOUND",
        "Person not found.",
    )
}

pub fn mapping_empty() -> BusinessError {
    BusinessError::invalid(
        "MAPPING_EMPTY",
        "Configure fields for this direction first.",
    )
}

pub fn mapping_field_changed() -> BusinessError {
    conflict("MAPPING_FIELD_CHANGED", "A mapped field changed.")
}

pub fn attribute_write_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ATTRIBUTE_WRITE_FORBIDDEN",
        "Your role cannot synchronize this owned field.",
    )
}

pub fn mapping_schema_changed() -> BusinessError {
    conflict(
        "MAPPING_SCHEMA_CHANGED",
        "The connector no longer supports the mapping.",
    )
}

pub fn mapping_preview_changed() -> BusinessError {
    conflict(
        "MAPPING_PREVIEW_CHANGED",
        "Review the latest field changes.",
    )
}

pub fn mapping_preview_changed_after_recheck() -> BusinessError {
    conflict("MAPPING_PREVIEW_CHANGED", "Directory mappings changed.")
}

fn field_required() -> BusinessError {
    BusinessError::invalid("FIELD_VALUE_INVALID", "This field is required.")
}

fn field_invalid_value() -> BusinessError {
    BusinessError::invalid(
        "FIELD_VALUE_INVALID",
        "Choose a valid value for this field.",
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldDirection {
    Read,
    Write,
}

impl FieldDirection {
    pub fn as_str(self) -> &'static str {
        match self {
            FieldDirection::Read => "read",
            FieldDirection::Write => "write",
        }
    }
}

/// zod `fieldSyncInput`: unknown keys are stripped, `reason` is trimmed,
/// `previewToken` is an optional bare string (empty allowed).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldSyncInput {
    pub connection_id: String,
    pub person_id: String,
    pub direction: FieldDirection,
    pub reason: String,
    pub preview_token: Option<String>,
}

fn required_id(object: &Map<String, Value>, key: &str) -> Result<String, BusinessError> {
    let text = object
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(request_invalid)?;
    if text.is_empty() {
        return Err(request_invalid());
    }
    Ok(text.to_owned())
}

impl FieldSyncInput {
    pub fn parse(raw: &Value) -> Result<Self, BusinessError> {
        let object = raw.as_object().ok_or_else(request_invalid)?;
        let connection_id = required_id(object, "connectionId")?;
        let person_id = required_id(object, "personId")?;
        let direction = match object.get("direction").and_then(Value::as_str) {
            Some("read") => FieldDirection::Read,
            Some("write") => FieldDirection::Write,
            _ => return Err(request_invalid()),
        };
        let reason_raw = object
            .get("reason")
            .and_then(Value::as_str)
            .ok_or_else(request_invalid)?;
        let reason = reason_raw.trim().to_owned();
        if reason.chars().count() < 3 || reason.chars().count() > MAX_REASON_CHARS {
            return Err(request_invalid());
        }
        let preview_token = match object.get("previewToken") {
            None => None,
            Some(Value::String(text)) => Some(text.clone()),
            Some(_) => return Err(request_invalid()),
        };
        Ok(Self {
            connection_id,
            person_id,
            direction,
            reason,
            preview_token,
        })
    }

    /// The token-bound input image: TS hashes `{...input, previewToken: undefined}`.
    pub fn token_image(&self) -> Value {
        serde_json::json!({
            "connectionId": self.connection_id,
            "personId": self.person_id,
            "direction": self.direction.as_str(),
            "reason": self.reason,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttributeType {
    Text,
    Number,
    Date,
    Checkbox,
    SingleSelect,
    MultiSelect,
}

/// The `AttributeDefinition` subset field sync reads. Zod defaults from
/// `attributeInput` apply (`required`/`archived` false, `options` empty);
/// rows arrive pre-validated from the native management snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttributeDef {
    pub label: String,
    pub attr_type: AttributeType,
    pub required: bool,
    pub options: Vec<String>,
    pub archived: bool,
    pub read_roles: Vec<String>,
    pub write_roles: Vec<String>,
    pub branch_override: Option<bool>,
}

fn string_list(object: &Map<String, Value>, key: &str) -> Result<Vec<String>, BusinessError> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(item.as_str().ok_or_else(fact_invalid)?.to_owned());
            }
            Ok(out)
        }
        Some(_) => Err(fact_invalid()),
    }
}

fn bool_field(object: &Map<String, Value>, key: &str) -> Result<bool, BusinessError> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(value) => value.as_bool().ok_or_else(fact_invalid),
    }
}

impl AttributeDef {
    pub fn parse(raw: &Value) -> Result<Self, BusinessError> {
        let object = raw.as_object().ok_or_else(fact_invalid)?;
        let label = object
            .get("label")
            .and_then(Value::as_str)
            .ok_or_else(fact_invalid)?
            .to_owned();
        let attr_type = match object.get("type").and_then(Value::as_str) {
            Some("text") => AttributeType::Text,
            Some("number") => AttributeType::Number,
            Some("date") => AttributeType::Date,
            Some("checkbox") => AttributeType::Checkbox,
            Some("single-select") => AttributeType::SingleSelect,
            Some("multi-select") => AttributeType::MultiSelect,
            _ => return Err(fact_invalid()),
        };
        let branch_override = match object.get("branchOverride") {
            None | Some(Value::Null) => None,
            Some(value) => Some(value.as_bool().ok_or_else(fact_invalid)?),
        };
        Ok(Self {
            label,
            attr_type,
            required: bool_field(object, "required")?,
            options: string_list(object, "options")?,
            archived: bool_field(object, "archived")?,
            read_roles: string_list(object, "readRoles")?,
            write_roles: string_list(object, "writeRoles")?,
            branch_override,
        })
    }
}

/// One native attribute row: definition plus identity and version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttributeRow {
    pub id: String,
    pub version: i64,
    pub definition: AttributeDef,
}

impl AttributeRow {
    pub fn parse(raw: &Value) -> Result<Self, BusinessError> {
        let object = raw.as_object().ok_or_else(fact_invalid)?;
        let id = object
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(fact_invalid)?
            .to_owned();
        let version = object
            .get("version")
            .and_then(Value::as_i64)
            .ok_or_else(fact_invalid)?;
        if version < 0 {
            return Err(fact_invalid());
        }
        Ok(Self {
            id,
            version,
            definition: AttributeDef::parse(raw)?,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttributeAccess {
    pub can_view: bool,
    pub can_edit: bool,
}

/// TS `attributeAccess`: field ACLs narrow existing permissions.
pub fn attribute_access(def: &AttributeDef, role: &str, scope_kind: &str) -> AttributeAccess {
    let can_view = def.read_roles.is_empty() || def.read_roles.iter().any(|r| r == role);
    AttributeAccess {
        can_view,
        can_edit: can_view
            && (def.write_roles.is_empty() || def.write_roles.iter().any(|r| r == role))
            && (scope_kind == "holding" || def.branch_override != Some(false)),
    }
}

fn valid_date(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digit = |at: usize| bytes.get(at).is_some_and(|b| b.is_ascii_digit());
    if ![0, 1, 2, 3, 5, 6, 8, 9].iter().all(|&at| digit(at)) {
        return false;
    }
    let number = |from: usize, to: usize| text[from..to].parse::<i64>().unwrap_or(-1);
    let (year, month, day) = (number(0, 4), number(5, 7), number(8, 10));
    if !(1..=12).contains(&month) {
        return false;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (1..=days).contains(&day)
}

/// TS `validateAttributeValue`: empty means absent, null, `""` or `[]`;
/// empty yields `null` unless the field is required.
pub fn validate_attribute_value(def: &AttributeDef, value: &Value) -> Result<Value, BusinessError> {
    let empty = matches!(value, Value::Null)
        || matches!(value, Value::String(text) if text.is_empty())
        || matches!(value, Value::Array(items) if items.is_empty());
    if empty {
        return if def.required {
            Err(field_required())
        } else {
            Ok(Value::Null)
        };
    }
    let valid = match def.attr_type {
        AttributeType::Text => {
            matches!(value, Value::String(text) if text.chars().count() <= MAX_TEXT_CHARS)
        }
        AttributeType::Number => value.is_number() && value.as_f64().is_some_and(f64::is_finite),
        AttributeType::Checkbox => value.is_boolean(),
        AttributeType::Date => matches!(value, Value::String(text) if valid_date(text)),
        AttributeType::SingleSelect => {
            matches!(value, Value::String(text) if def.options.iter().any(|option| option == text))
        }
        AttributeType::MultiSelect => match value {
            Value::Array(items) => {
                let texts: Vec<Option<&str>> = items.iter().map(Value::as_str).collect();
                let distinct =
                    texts.iter().collect::<std::collections::HashSet<_>>().len() == texts.len();
                distinct
                    && texts
                        .iter()
                        .all(|text| text.is_some_and(|t| def.options.iter().any(|o| o == t)))
            }
            _ => false,
        },
    };
    if valid {
        Ok(value.clone())
    } else {
        Err(field_invalid_value())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FieldChange {
    pub label: String,
    pub from: Value,
    pub to: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MappedField {
    pub attribute_id: String,
    pub checked: Value,
    pub change: FieldChange,
}

fn inventory_supports(inventory: &Value, field: &str, direction: FieldDirection) -> bool {
    let key = match direction {
        FieldDirection::Read => "read",
        FieldDirection::Write => "write",
    };
    inventory
        .get("fields")
        .and_then(Value::as_array)
        .is_some_and(|fields| {
            fields.iter().any(|candidate| {
                candidate.get("name").and_then(Value::as_str) == Some(field)
                    && candidate.get(key).and_then(Value::as_bool) == Some(true)
            })
        })
}

pub struct MappedFieldInput<'a> {
    pub role: &'a str,
    pub scope_kind: &'a str,
    pub direction: FieldDirection,
    pub field: &'a str,
    pub attribute_id: &'a str,
    pub inventory: &'a Value,
    pub external_properties: &'a Value,
    pub stored: Option<&'a Value>,
    pub attribute: Option<&'a AttributeRow>,
}

/// TS `mappedFieldChange`. `stored` is the person's stored definition
/// object (or `None`); missing values arrive as `Value::Null`.
/// Access quirk preserved: `canEdit` is required only for the read
/// direction; write sync needs view access to the stored person value.
pub fn mapped_field_change(
    input: MappedFieldInput<'_>,
) -> Result<MappedField, BusinessError> {
    let MappedFieldInput {
        role,
        scope_kind,
        direction,
        field,
        attribute_id,
        inventory,
        external_properties,
        stored,
        attribute,
    } = input;
    let row = attribute.ok_or_else(mapping_field_changed)?;
    if row.definition.archived {
        return Err(mapping_field_changed());
    }
    let access = attribute_access(&row.definition, role, scope_kind);
    if !access.can_view || (direction == FieldDirection::Read && !access.can_edit) {
        return Err(attribute_write_forbidden());
    }
    if !inventory_supports(inventory, field, direction) {
        return Err(mapping_schema_changed());
    }
    let external = external_properties
        .get(field)
        .cloned()
        .unwrap_or(Value::Null);
    let stored_value = stored
        .and_then(|definition| definition.get(attribute_id))
        .cloned()
        .unwrap_or(Value::Null);
    let (from, previous) = match direction {
        FieldDirection::Read => (external, stored_value),
        FieldDirection::Write => (stored_value, external),
    };
    let checked = validate_attribute_value(&row.definition, &from)?;
    Ok(MappedField {
        attribute_id: row.id.clone(),
        checked: checked.clone(),
        change: FieldChange {
            label: row.definition.label.clone(),
            from: previous,
            to: checked,
        },
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldMapping {
    pub direction: FieldDirection,
    pub field: String,
    pub attribute_id: String,
}

/// Connector state fact (`pc_directory_field_state` row image). Inventory
/// and definition may arrive as JSON text; both are decoded here, mirroring
/// the retained adapter's `iamJsonFields` projection.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldState {
    pub version: i64,
    pub connection_version: i64,
    pub tested_version: i64,
    pub inventory: Option<Value>,
    pub mappings: Vec<FieldMapping>,
}

fn json_or_value(value: &Value) -> Result<Value, BusinessError> {
    match value {
        Value::String(text) => serde_json::from_str(text).map_err(|_| fact_invalid()),
        other => Ok(other.clone()),
    }
}

fn int_field(object: &Map<String, Value>, key: &str) -> Result<i64, BusinessError> {
    object
        .get(key)
        .and_then(Value::as_i64)
        .ok_or_else(fact_invalid)
}

impl FieldState {
    pub fn parse(raw: &Value) -> Result<Self, BusinessError> {
        let object = raw.as_object().ok_or_else(fact_invalid)?;
        let inventory = match object.get("inventory") {
            None | Some(Value::Null) => None,
            Some(value) => Some(json_or_value(value)?),
        };
        let mut mappings = Vec::new();
        if let Some(definition) = object.get("definition") {
            let definition = json_or_value(definition)?;
            if let Some(items) = definition.get("mappings").and_then(Value::as_array) {
                for item in items {
                    let direction = match item.get("direction").and_then(Value::as_str) {
                        Some("read") => FieldDirection::Read,
                        Some("write") => FieldDirection::Write,
                        _ => return Err(fact_invalid()),
                    };
                    mappings.push(FieldMapping {
                        direction,
                        field: item
                            .get("field")
                            .and_then(Value::as_str)
                            .ok_or_else(fact_invalid)?
                            .to_owned(),
                        attribute_id: item
                            .get("attributeId")
                            .and_then(Value::as_str)
                            .ok_or_else(fact_invalid)?
                            .to_owned(),
                    });
                }
            }
        }
        Ok(Self {
            version: int_field(object, "version")?,
            connection_version: int_field(object, "connection_version")?,
            tested_version: int_field(object, "tested_version")?,
            inventory,
            mappings,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldIdentity {
    pub id: String,
    pub external_id: String,
}

impl FieldIdentity {
    pub fn parse(raw: &Value) -> Result<Self, BusinessError> {
        let object = raw.as_object().ok_or_else(fact_invalid)?;
        Ok(Self {
            id: object
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(fact_invalid)?
                .to_owned(),
            external_id: object
                .get("external_id")
                .and_then(Value::as_str)
                .ok_or_else(fact_invalid)?
                .to_owned(),
        })
    }
}

/// Stored person values fact: version plus the definition object.
#[derive(Clone, Debug, PartialEq)]
pub struct StoredValues {
    pub version: i64,
    pub definition: Value,
}

impl StoredValues {
    pub fn parse(raw: &Value) -> Result<Self, BusinessError> {
        let object = raw.as_object().ok_or_else(fact_invalid)?;
        let version = int_field(object, "version")?;
        if version < 0 {
            return Err(fact_invalid());
        }
        Ok(Self {
            version,
            definition: object.get("definition").cloned().ok_or_else(fact_invalid)?,
        })
    }

    fn token_image(&self) -> Value {
        serde_json::json!({"version": self.version, "definition": self.definition})
    }
}

/// Actor facts planning needs. Company scope and `iam.directory.manage`
/// are enforced by the caller (`assertCompanyScope` / `requirePermission`
/// in TS) before planning.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldSyncActor {
    pub platform: bool,
    pub role: String,
    pub scope_kind: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PreparedFieldSync {
    pub token: String,
    pub person_name: String,
    pub changes: Vec<FieldChange>,
    /// Read direction: attribute id to checked value.
    pub values: Map<String, Value>,
    /// Write direction: connector field to string or bool value.
    pub fields: Map<String, Value>,
    pub values_version: i64,
    pub external_id: String,
    pub connection_version: i64,
}

fn sha256_hex(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    let mut out = String::with_capacity(64);
    for byte in digest {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// TS mapping `plan`: fold the supplied facts for one direction into the
/// prepared sync. The preview token binds the input image, state version,
/// inventory, identity, stored values and changes (SHA-256 of the JSON
/// image, as retained); generation and verification both run here once
/// composition supplies facts from the same snapshot rules.
pub fn plan_field_sync(
    actor: &FieldSyncActor,
    input: &FieldSyncInput,
    state: Option<&FieldState>,
    identities: &[FieldIdentity],
    person_name: Option<&str>,
    stored: Option<&StoredValues>,
    attributes: &BTreeMap<String, AttributeRow>,
) -> Result<PreparedFieldSync, BusinessError> {
    if actor.platform {
        return Err(company_required());
    }
    let state = state.ok_or_else(directory_test_required)?;
    let inventory = state
        .inventory
        .as_ref()
        .filter(|_| state.tested_version == state.connection_version)
        .ok_or_else(directory_test_required)?;
    if identities.len() != 1 {
        return Err(verified_identity_required());
    }
    let identity = &identities[0];
    let empty = Value::Object(Map::new());
    // TS matches the linked external object by the identity row's external id.
    let external = inventory
        .get("objects")
        .and_then(Value::as_array)
        .and_then(|objects| {
            objects.iter().find(|object| {
                object.get("id").and_then(Value::as_str) == Some(&identity.external_id)
            })
        })
        .ok_or_else(directory_object_missing)?;
    let person_name = person_name.ok_or_else(person_not_found)?;
    let properties = external.get("properties").unwrap_or(&empty);
    let stored_definition = stored.map(|values| &values.definition);
    let mut changes = Vec::new();
    let mut values = Map::new();
    let mut fields = Map::new();
    for mapping in &state.mappings {
        if mapping.direction != input.direction {
            continue;
        }
        let mapped = mapped_field_change(MappedFieldInput {
            role: &actor.role,
            scope_kind: &actor.scope_kind,
            direction: input.direction,
            field: &mapping.field,
            attribute_id: &mapping.attribute_id,
            inventory,
            external_properties: properties,
            stored: stored_definition,
            attribute: attributes.get(&mapping.attribute_id),
        })?;
        match input.direction {
            FieldDirection::Read => {
                values.insert(mapped.attribute_id.clone(), mapped.checked.clone());
            }
            FieldDirection::Write => {
                let field_value = if mapped.checked.is_null() {
                    Value::String(String::new())
                } else if mapped.checked.is_string() || mapped.checked.is_boolean() {
                    mapped.checked.clone()
                } else {
                    return Err(field_invalid_value());
                };
                fields.insert(mapping.field.clone(), field_value);
            }
        }
        changes.push(mapped.change);
    }
    if changes.is_empty() {
        return Err(mapping_empty());
    }
    let token_image = serde_json::json!({
        "input": input.token_image(),
        "stateVersion": state.version,
        "inventory": inventory,
        "identity": identity.id,
        "stored": stored.map(StoredValues::token_image).unwrap_or(Value::Null),
        "changes": changes
            .iter()
            .map(|change| serde_json::json!({
                "label": change.label,
                "from": change.from,
                "to": change.to,
            }))
            .collect::<Vec<_>>(),
    });
    let token = sha256_hex(&token_image.to_string());
    Ok(PreparedFieldSync {
        token,
        person_name: person_name.to_owned(),
        changes,
        values,
        fields,
        values_version: stored.map_or(0, |values| values.version),
        external_id: external
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        connection_version: state.connection_version,
    })
}

/// TS preview reply for `fields/preview`.
pub fn preview_field_sync(prepared: &PreparedFieldSync) -> Value {
    serde_json::json!({
        "previewToken": prepared.token,
        "personName": prepared.person_name,
        "changes": prepared
            .changes
            .iter()
            .map(|change| serde_json::json!({
                "label": change.label,
                "from": change.from,
                "to": change.to,
            }))
            .collect::<Vec<_>>(),
    })
}

/// Sync gate: the reviewed token must equal the freshly planned token.
pub fn require_preview_token(
    input: &FieldSyncInput,
    planned_token: &str,
) -> Result<(), BusinessError> {
    if input.preview_token.as_deref() == Some(planned_token) {
        Ok(())
    } else {
        Err(mapping_preview_changed())
    }
}

/// Read-direction user-management change image (TS `operation: "values"`).
/// The caller still previews and saves it through the native ports.
pub fn read_values_change(input: &FieldSyncInput, prepared: &PreparedFieldSync) -> Value {
    serde_json::json!({
        "operation": "values",
        "input": {
            "target": "person",
            "objectId": input.person_id,
            "expectedVersion": prepared.values_version,
            "values": Value::Object(prepared.values.clone()),
            "reason": input.reason,
        },
    })
}

/// Write-direction Directory change image (TS `account.update` through
/// `directoryChangeInput` defaults). The caller still previews and submits
/// it through the native Directory ports.
pub fn write_directory_change(input: &FieldSyncInput, prepared: &PreparedFieldSync) -> Value {
    serde_json::json!({
        "connectionId": input.connection_id,
        "expectedVersion": prepared.connection_version,
        "reason": input.reason,
        "action": {
            "kind": "account.update",
            "objectId": prepared.external_id,
            "fields": Value::Object(prepared.fields.clone()),
        },
        "additionalActions": [],
        "affectedCompanyIds": [],
    })
}
