//! Pure validation and wire shapes for Holding template publish,
//! adoption preview and adoption. No I/O here.
//!
//! Parity notes (lead decisions in the lane REPORT):
//! - Zod objects strip unknown keys and apply defaults; the parsers
//!   below do the same and emit structs in zod shape order, so
//!   `serde_json::to_string` reproduces `JSON.stringify` of the parsed
//!   TS value (byte order matters for the iam receipt digest and for
//!   the stored definition binds).
//! - String length limits count Unicode scalar values here; zod counts
//!   UTF-16 code units. Only astral-plane characters diverge.
//! - Validation failures are 422 VALIDATION_FAILED with the first
//!   zod-style message; exact zod wording is approximated per field
//!   (the retained route maps ZodError the same way via
//!   errorResponse).

use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

pub const PUBLISH_OPERATION: &str = "people.template.publish";
pub const ADOPT_OPERATION: &str = "people.template.adopt";
pub const ADOPT_MESSAGE: &str =
    "Existing values and personal grants are retained. New templates affect future HR/IT work.";

const ATTRIBUTE_TYPES: [&str; 6] = [
    "text",
    "number",
    "date",
    "checkbox",
    "single-select",
    "multi-select",
];
const TARGET_KINDS: [&str; 3] = ["person", "group", "unit"];

pub fn validation(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

pub fn holding_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "HOLDING_REQUIRED",
        "Choose a Company within a Holding.",
    )
}

pub fn company_scope_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_SCOPE_REQUIRED",
        "Choose an authorized company scope for this operation.",
    )
}

pub fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

pub fn template_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "TEMPLATE_CHANGED",
        "Review the latest template before publishing.",
    )
}

pub fn template_revision_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "TEMPLATE_CHANGED",
        "Choose the current Holding template revision.",
    )
}

pub fn template_preview_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "TEMPLATE_PREVIEW_CHANGED",
        "The Company configuration changed after preview.",
    )
}

pub fn attribute_role_invalid() -> BusinessError {
    BusinessError::invalid(
        "ATTRIBUTE_ROLE_INVALID",
        "This Company must have the field's owner and access roles before adoption.",
    )
}

pub fn template_field_in_use() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "TEMPLATE_FIELD_IN_USE",
        "Update active group rules before changing this template field.",
    )
}

pub fn template_field_incompatible() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "TEMPLATE_FIELD_INCOMPATIBLE",
        "Retain the field type, target and existing choices when updating a shared template.",
    )
}

pub fn idempotency_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This key belongs to another request.",
    )
}

pub fn last_recovery_administrator() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "LAST_RECOVERY_ADMINISTRATOR",
        "The final recovery administrator must retain active access.",
    )
}

fn too_short(min: usize) -> &'static str {
    match min {
        1 => "String must contain at least 1 character(s)",
        2 => "String must contain at least 2 character(s)",
        3 => "String must contain at least 3 character(s)",
        _ => "String is too short.",
    }
}

fn too_long(max: usize) -> &'static str {
    match max {
        100 => "String must contain at most 100 character(s)",
        120 => "String must contain at most 120 character(s)",
        180 => "String must contain at most 180 character(s)",
        300 => "String must contain at most 300 character(s)",
        500 => "String must contain at most 500 character(s)",
        1000 => "String must contain at most 1000 character(s)",
        _ => "String is too long.",
    }
}

fn short(value: &str, min: usize, max: usize) -> Result<String, BusinessError> {
    let count = value.chars().count();
    if count < min {
        return Err(validation(too_short(min)));
    }
    if count > max {
        return Err(validation(too_long(max)));
    }
    Ok(value.to_owned())
}

fn trimmed(value: &Value, _field: &str, min: usize, max: usize) -> Result<String, BusinessError> {
    let raw = value
        .as_str()
        .ok_or_else(|| validation("Expected string."))?;
    short(raw.trim(), min, max)
}

fn untrimmed(value: &Value, _field: &str, min: usize, max: usize) -> Result<String, BusinessError> {
    let raw = value
        .as_str()
        .ok_or_else(|| validation("Expected string."))?;
    short(raw, min, max)
}

fn integer(value: &Value, _field: &str) -> Result<i64, BusinessError> {
    let number = value
        .as_number()
        .filter(|n| n.is_i64() || n.is_u64())
        .ok_or_else(|| validation("Expected integer."))?;
    number
        .as_i64()
        .ok_or_else(|| validation("Expected integer."))
}

fn string_list(
    value: &Value,
    _field: &str,
    min_len: usize,
    max_len: usize,
    max_items: usize,
    trim: bool,
) -> Result<Vec<String>, BusinessError> {
    let items = value
        .as_array()
        .ok_or_else(|| validation("Expected array."))?;
    if items.len() > max_items {
        return Err(validation("Array contains too many elements."));
    }
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let raw = item
            .as_str()
            .ok_or_else(|| validation("Expected string."))?;
        let text = if trim { raw.trim() } else { raw };
        out.push(short(text, min_len, max_len)?);
    }
    Ok(out)
}

fn role_list(value: &Value, _field: &str) -> Result<Vec<String>, BusinessError> {
    let items = value
        .as_array()
        .ok_or_else(|| validation("Expected array."))?;
    if items.len() > 100 {
        return Err(validation("Array must contain at most 100 element(s)"));
    }
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let raw = item
            .as_str()
            .ok_or_else(|| validation("Expected string."))?;
        out.push(short(raw, 1, 180)?);
    }
    Ok(out)
}

/// One shared custom field. Field order is the zod shape order after
/// `attributeInput.omit({id, expectedVersion, reason}).extend({key})`:
/// label, help, target, type, required, options, archived, ownerRole,
/// readRoles, writeRoles, branchOverride, key.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct TemplateField {
    pub label: String,
    pub help: String,
    pub target: String,
    #[serde(rename = "type")]
    pub field_type: String,
    pub required: bool,
    pub options: Vec<String>,
    pub archived: bool,
    #[serde(rename = "ownerRole", skip_serializing_if = "Option::is_none")]
    pub owner_role: Option<String>,
    #[serde(rename = "readRoles", skip_serializing_if = "Option::is_none")]
    pub read_roles: Option<Vec<String>>,
    #[serde(rename = "writeRoles", skip_serializing_if = "Option::is_none")]
    pub write_roles: Option<Vec<String>>,
    #[serde(rename = "branchOverride", skip_serializing_if = "Option::is_none")]
    pub branch_override: Option<bool>,
    pub key: String,
}

impl TemplateField {
    /// Stored attribute config: the field without its stable `key`
    /// (TS `{ key: stableKey, ...config }` destructure), serialized in
    /// shape order. Absent optionals stay absent; defaults are present.
    pub fn config_json(&self) -> String {
        #[derive(Serialize)]
        struct Config<'a> {
            label: &'a str,
            help: &'a str,
            target: &'a str,
            #[serde(rename = "type")]
            field_type: &'a str,
            required: bool,
            options: &'a [String],
            archived: bool,
            #[serde(rename = "ownerRole", skip_serializing_if = "Option::is_none")]
            owner_role: Option<&'a str>,
            #[serde(rename = "readRoles", skip_serializing_if = "Option::is_none")]
            read_roles: Option<&'a [String]>,
            #[serde(rename = "writeRoles", skip_serializing_if = "Option::is_none")]
            write_roles: Option<&'a [String]>,
            #[serde(rename = "branchOverride", skip_serializing_if = "Option::is_none")]
            branch_override: Option<bool>,
        }
        serde_json::to_string(&Config {
            label: &self.label,
            help: &self.help,
            target: &self.target,
            field_type: &self.field_type,
            required: self.required,
            options: &self.options,
            archived: self.archived,
            owner_role: self.owner_role.as_deref(),
            read_roles: self.read_roles.as_deref(),
            write_roles: self.write_roles.as_deref(),
            branch_override: self.branch_override,
        })
        .unwrap_or_default()
    }

    pub fn roles(&self) -> Vec<String> {
        let mut roles: Vec<String> = Vec::new();
        for role in self
            .read_roles
            .iter()
            .flat_map(|list| list.iter())
            .chain(self.write_roles.iter().flat_map(|list| list.iter()))
        {
            if !roles.contains(role) {
                roles.push(role.clone());
            }
        }
        if let Some(owner) = &self.owner_role {
            if !roles.contains(owner) {
                roles.push(owner.clone());
            }
        }
        roles
    }
}

fn parse_field(value: &Value) -> Result<TemplateField, BusinessError> {
    let object = value
        .as_object()
        .ok_or_else(|| validation("Expected object at attributes"))?;
    let get = |name: &str| object.get(name);
    let label = match get("label") {
        Some(v) => trimmed(v, "label", 2, 100)?,
        None => return Err(validation("Required at label")),
    };
    let help = match get("help") {
        Some(v) => {
            let raw = v
                .as_str()
                .ok_or_else(|| validation("Expected string at help"))?;
            if raw.chars().count() > 500 {
                return Err(validation("String must contain at most 500 character(s)"));
            }
            raw.to_owned()
        }
        None => String::new(),
    };
    let target = match get("target") {
        Some(v) => {
            let raw = v
                .as_str()
                .ok_or_else(|| validation("Expected string at target"))?;
            if !TARGET_KINDS.contains(&raw) {
                return Err(validation("Invalid enum value at target"));
            }
            raw.to_owned()
        }
        None => return Err(validation("Required at target")),
    };
    let field_type = match get("type") {
        Some(v) => {
            let raw = v
                .as_str()
                .ok_or_else(|| validation("Expected string at type"))?;
            if !ATTRIBUTE_TYPES.contains(&raw) {
                return Err(validation("Invalid enum value at type"));
            }
            raw.to_owned()
        }
        None => return Err(validation("Required at type")),
    };
    let required = match get("required") {
        Some(v) => v
            .as_bool()
            .ok_or_else(|| validation("Expected boolean at required"))?,
        None => false,
    };
    let options = match get("options") {
        Some(v) => string_list(v, "options", 1, 100, 100, true)?,
        None => Vec::new(),
    };
    let archived = match get("archived") {
        Some(v) => v
            .as_bool()
            .ok_or_else(|| validation("Expected boolean at archived"))?,
        None => false,
    };
    let owner_role = match get("ownerRole") {
        Some(v) => Some(short(
            v.as_str()
                .ok_or_else(|| validation("Expected string at ownerRole"))?,
            1,
            180,
        )?),
        None => None,
    };
    let read_roles = match get("readRoles") {
        Some(v) => Some(role_list(v, "readRoles")?),
        None => None,
    };
    let write_roles = match get("writeRoles") {
        Some(v) => Some(role_list(v, "writeRoles")?),
        None => None,
    };
    let branch_override = match get("branchOverride") {
        Some(v) => Some(
            v.as_bool()
                .ok_or_else(|| validation("Expected boolean at branchOverride"))?,
        ),
        None => None,
    };
    if field_type.ends_with("select") {
        let mut seen = std::collections::BTreeSet::new();
        if options.is_empty() || options.iter().any(|o| !seen.insert(o.as_str())) {
            return Err(validation("Provide distinct choices for this field."));
        }
    }
    let key = match get("key") {
        Some(v) => {
            let raw = v
                .as_str()
                .ok_or_else(|| validation("Expected string at key"))?;
            let valid = raw.len() >= 2
                && raw.len() <= 61
                && raw
                    .as_bytes()
                    .first()
                    .is_some_and(|b| b.is_ascii_lowercase())
                && raw.bytes().all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-'
                });
            if !valid {
                return Err(validation(
                    "String must match pattern ^[a-z][a-z0-9_-]{1,60}$",
                ));
            }
            raw.to_owned()
        }
        None => return Err(validation("Required at key")),
    };
    Ok(TemplateField {
        label,
        help,
        target,
        field_type,
        required,
        options,
        archived,
        owner_role,
        read_roles,
        write_roles,
        branch_override,
        key,
    })
}

/// `holdingTemplateDefinition` parse. Field-shape failures inside one
/// attribute surface as the outer superRefine issue, mirroring the TS
/// `attributeInput.safeParse` catch in `people-templates.ts`.
pub fn parse_definition(value: &Value) -> Result<TemplateDefinition, BusinessError> {
    let object = value
        .as_object()
        .ok_or_else(|| validation("Expected object at definition"))?;
    let onboarding = match object.get("onboardingTasks") {
        Some(v) => string_list(v, "onboardingTasks", 2, 300, 50, true)?,
        None => return Err(validation("Required at onboardingTasks")),
    };
    let offboarding = match object.get("offboardingTasks") {
        Some(v) => string_list(v, "offboardingTasks", 2, 300, 50, true)?,
        None => return Err(validation("Required at offboardingTasks")),
    };
    let raw_attributes = match object.get("attributes") {
        Some(v) => v
            .as_array()
            .ok_or_else(|| validation("Expected array at attributes"))?,
        None => return Err(validation("Required at attributes")),
    };
    if raw_attributes.len() > 50 {
        return Err(validation("Array must contain at most 50 element(s)"));
    }
    let mut attributes = Vec::with_capacity(raw_attributes.len());
    for raw in raw_attributes {
        match parse_field(raw) {
            Ok(field) => attributes.push(field),
            Err(_) => return Err(validation("Provide valid field options and access rules.")),
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    if attributes.iter().any(|f| !seen.insert(f.key.as_str())) {
        return Err(validation("Use each stable field key once."));
    }
    for field in &attributes {
        if let (Some(read), Some(write)) = (&field.read_roles, &field.write_roles) {
            if !read.is_empty() && write.iter().any(|role| !read.contains(role)) {
                return Err(validation(
                    "Every field editor must also be able to view it.",
                ));
            }
        }
    }
    Ok(TemplateDefinition {
        onboarding_tasks: onboarding,
        offboarding_tasks: offboarding,
        attributes,
    })
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct TemplateDefinition {
    #[serde(rename = "onboardingTasks")]
    pub onboarding_tasks: Vec<String>,
    #[serde(rename = "offboardingTasks")]
    pub offboarding_tasks: Vec<String>,
    pub attributes: Vec<TemplateField>,
}

impl TemplateDefinition {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

/// `holdingTemplateInput` parse (publish body; the retained route
/// passes the raw body and the application parses it, so validation
/// runs after scope checks and before the command transaction).
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PublishInput {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(rename = "expectedVersion")]
    pub expected_version: i64,
    pub name: String,
    pub definition: TemplateDefinition,
    pub reason: String,
}

pub fn parse_publish_input(value: &Value) -> Result<PublishInput, BusinessError> {
    let object = value
        .as_object()
        .ok_or_else(|| validation("Expected object"))?;
    let id = match object.get("id") {
        Some(v) => Some(
            v.as_str()
                .ok_or_else(|| validation("Expected string at id"))?
                .to_owned(),
        ),
        None => None,
    };
    let expected_version = match object.get("expectedVersion") {
        Some(v) => {
            let n = integer(v, "expectedVersion")?;
            if n < 0 {
                return Err(validation("Number must be greater than or equal to 0"));
            }
            n
        }
        None => return Err(validation("Required at expectedVersion")),
    };
    let name = match object.get("name") {
        Some(v) => trimmed(v, "name", 2, 120)?,
        None => return Err(validation("Required at name")),
    };
    let definition = match object.get("definition") {
        Some(v) => parse_definition(v)?,
        None => return Err(validation("Required at definition")),
    };
    let reason = match object.get("reason") {
        Some(v) => trimmed(v, "reason", 3, 1000)?,
        None => return Err(validation("Required at reason")),
    };
    Ok(PublishInput {
        id,
        expected_version,
        name,
        definition,
        reason,
    })
}

impl PublishInput {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

/// `adoptTemplateInput` parse (preview and adopt bodies).
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct AdoptInput {
    #[serde(rename = "templateId")]
    pub template_id: String,
    pub revision: i64,
    pub reason: String,
    #[serde(rename = "previewToken", skip_serializing_if = "Option::is_none")]
    pub preview_token: Option<String>,
}

pub fn parse_adopt_input(value: &Value) -> Result<AdoptInput, BusinessError> {
    let object = value
        .as_object()
        .ok_or_else(|| validation("Expected object"))?;
    let template_id = match object.get("templateId") {
        Some(v) => untrimmed(v, "templateId", 1, usize::MAX)?,
        None => return Err(validation("Required at templateId")),
    };
    let revision = match object.get("revision") {
        Some(v) => {
            let n = integer(v, "revision")?;
            if n < 1 {
                return Err(validation("Number must be greater than 0"));
            }
            n
        }
        None => return Err(validation("Required at revision")),
    };
    let reason = match object.get("reason") {
        Some(v) => trimmed(v, "reason", 3, 1000)?,
        None => return Err(validation("Required at reason")),
    };
    let preview_token = match object.get("previewToken") {
        Some(v) => Some(
            v.as_str()
                .ok_or_else(|| validation("Expected string at previewToken"))?
                .to_owned(),
        ),
        None => None,
    };
    Ok(AdoptInput {
        template_id,
        revision,
        reason,
        preview_token,
    })
}

impl AdoptInput {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

/// Publish result literal: `{ id, version }`.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct PublishResult {
    pub id: String,
    pub version: i64,
}

/// Preview/adopt result literal, in retained key order.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct AdoptResult {
    #[serde(rename = "previewToken")]
    pub preview_token: String,
    #[serde(rename = "onboardingTasks")]
    pub onboarding_tasks: Vec<String>,
    #[serde(rename = "offboardingTasks")]
    pub offboarding_tasks: Vec<String>,
    pub attributes: Vec<String>,
    pub message: String,
}

/// Template row as selected in table-column order (migration
/// 0029_people_directory_operations.sql). Field order is the stamp
/// order; see `preview_stamp`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct TemplateStampRow {
    pub id: String,
    pub holding_id: String,
    pub version: i64,
    pub name: String,
    pub definition: Value,
    pub created_by: String,
    pub updated_at: i64,
}

/// Settings row (migration 0026_people_lifecycle.sql), table order.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SettingsStampRow {
    pub company_id: String,
    pub version: i64,
    pub definition: Value,
}

/// Lane-12 attribute row projection `{id, version, definition}`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct AttributeStampRow {
    pub id: String,
    pub version: i64,
    pub definition: Value,
}

fn sha256_hex(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Adoption preview stamp: sha256 of the JSON image of template,
/// settings and attributes. Drafted choice (REPORT decision S1):
/// canonical Rust serialization of the typed rows above. A missing
/// settings row omits the `settings` key, mirroring `JSON.stringify`
/// dropping an `undefined` value. This stamp is self-consistent
/// between the Rust preview and adopt calls; it does not reproduce
/// the retained TS stamp byte-for-byte (pg jsonb key order and JS
/// row key order differ), so a token minted before cutover fails
/// closed at adopt with TEMPLATE_PREVIEW_CHANGED.
pub fn preview_stamp(
    template: &TemplateStampRow,
    settings: Option<&SettingsStampRow>,
    attributes: &[AttributeStampRow],
) -> String {
    let mut image = Map::new();
    image.insert(
        "template".to_owned(),
        serde_json::to_value(template).unwrap_or(Value::Null),
    );
    if let Some(settings) = settings {
        image.insert(
            "settings".to_owned(),
            serde_json::to_value(settings).unwrap_or(Value::Null),
        );
    }
    image.insert(
        "attributes".to_owned(),
        serde_json::to_value(attributes).unwrap_or(Value::Null),
    );
    sha256_hex(&Value::Object(image).to_string())
}

/// Retained iamCommand receipt digest: sha256 of
/// `JSON.stringify({actor, assignment, company, operation, payload})`.
/// `payload_json` must already be the parsed-input serialization in
/// schema order (see `PublishInput::to_json` / `AdoptInput::to_json`).
pub fn iam_digest(
    user_id: &str,
    assignment_id: &str,
    company_id: &str,
    operation: &str,
    payload_json: &str,
) -> String {
    let text = format!(
        "{{\"actor\":{},\"assignment\":{},\"company\":{},\"operation\":{},\"payload\":{}}}",
        serde_json::to_string(user_id).unwrap_or_default(),
        serde_json::to_string(assignment_id).unwrap_or_default(),
        serde_json::to_string(company_id).unwrap_or_default(),
        serde_json::to_string(operation).unwrap_or_default(),
        payload_json,
    );
    sha256_hex(&text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn publish_parse_applies_defaults_and_strips_unknown_keys() {
        let input = parse_publish_input(&json!({
            "expectedVersion": 0,
            "name": "  HR template ",
            "definition": {
                "onboardingTasks": ["Setup laptop"],
                "offboardingTasks": [],
                "attributes": [{
                    "key": "badge_id",
                    "label": "Badge",
                    "target": "person",
                    "type": "text",
                    "unknown": true
                }]
            },
            "reason": "Initial revision",
            "surprise": 1
        }))
        .unwrap();
        assert_eq!(input.id, None);
        assert_eq!(input.name, "HR template");
        let field = &input.definition.attributes[0];
        assert_eq!(field.help, "");
        assert!(!field.required);
        assert_eq!(field.options, Vec::<String>::new());
        assert_eq!(
            field.config_json(),
            "{\"label\":\"Badge\",\"help\":\"\",\"target\":\"person\",\"type\":\"text\",\"required\":false,\"options\":[],\"archived\":false}"
        );
        assert_eq!(
            input.to_json(),
            "{\"expectedVersion\":0,\"name\":\"HR template\",\"definition\":{\"onboardingTasks\":[\"Setup laptop\"],\"offboardingTasks\":[],\"attributes\":[{\"label\":\"Badge\",\"help\":\"\",\"target\":\"person\",\"type\":\"text\",\"required\":false,\"options\":[],\"archived\":false,\"key\":\"badge_id\"}]},\"reason\":\"Initial revision\"}"
        );
    }

    #[test]
    fn adopt_parse_and_digest_are_stable() {
        let input = parse_adopt_input(&json!({
            "templateId": "t-1",
            "revision": 2,
            "reason": "Adopt reviewed Holding template",
            "previewToken": "abc"
        }))
        .unwrap();
        assert_eq!(
            input.to_json(),
            "{\"templateId\":\"t-1\",\"revision\":2,\"reason\":\"Adopt reviewed Holding template\",\"previewToken\":\"abc\"}"
        );
        let digest = iam_digest("u-1", "a-1", "c-1", ADOPT_OPERATION, &input.to_json());
        assert_eq!(digest.len(), 64);
        assert_eq!(
            digest,
            iam_digest("u-1", "a-1", "c-1", ADOPT_OPERATION, &input.to_json())
        );
    }

    #[test]
    fn stamp_omits_missing_settings_key() {
        let template = TemplateStampRow {
            id: "t-1".into(),
            holding_id: "h-1".into(),
            version: 1,
            name: "HR".into(),
            definition: json!({"attributes": []}),
            created_by: "u-1".into(),
            updated_at: 7,
        };
        let with = preview_stamp(&template, None, &[]);
        let settings = SettingsStampRow {
            company_id: "c-1".into(),
            version: 1,
            definition: json!({"itAssigneeId": null}),
        };
        assert_ne!(with, preview_stamp(&template, Some(&settings), &[]));
        assert_eq!(with, preview_stamp(&template, None, &[]));
    }

    #[test]
    fn duplicate_keys_and_editor_subset_are_rejected() {
        let definition = json!({
            "onboardingTasks": [],
            "offboardingTasks": [],
            "attributes": [
                {"key": "aa", "label": "Aa", "target": "person", "type": "text"},
                {"key": "aa", "label": "Again", "target": "person", "type": "text"}
            ]
        });
        assert_eq!(
            parse_definition(&definition).unwrap_err().code,
            "VALIDATION_FAILED"
        );
        let subset = json!({
            "onboardingTasks": [],
            "offboardingTasks": [],
            "attributes": [{
                "key": "aa", "label": "Aa", "target": "person", "type": "text",
                "readRoles": ["viewer"], "writeRoles": ["editor"]
            }]
        });
        assert_eq!(
            parse_definition(&subset).unwrap_err().message,
            "Every field editor must also be able to view it."
        );
    }
}
