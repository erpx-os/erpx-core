use erpx_platform_shared_server::public::BusinessError;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const MAX_ID_LEN: usize = 180;
const MAX_TITLE_LEN: usize = 200;
const MAX_LABEL_LEN: usize = 120;
const MAX_NAME_LEN: usize = 64;
const MAX_BINDING_LEN: usize = 80;
const MAX_FIELDS: usize = 100;
const MAX_AUDIENCE: usize = 8;
const MAX_AUDIENCE_LEN: usize = 64;

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("MENU_DEFINITION_INVALID", message)
}

fn core_binding() -> BusinessError {
    BusinessError::invalid(
        "MENU_DEFINITION_CORE_BINDING",
        "A supplementary menu may reference only approved extension fields and its own extension collection, never a Core screen, command, or table.",
    )
}

fn unapproved_field() -> BusinessError {
    BusinessError::invalid(
        "MENU_DEFINITION_UNAPPROVED_FIELD",
        "A supplementary menu field is not an approved extension field.",
    )
}

fn bounded(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.len() <= max && !value.chars().any(char::is_control)
}

fn identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_NAME_LEN
        && value.as_bytes()[0].is_ascii_lowercase()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

fn binding(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_BINDING_LEN
        && value.as_bytes()[0].is_ascii_lowercase()
        && !matches!(value.chars().next_back(), Some('.' | '_' | '-'))
        && !value.contains("..")
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase()
                || byte.is_ascii_digit()
                || byte == b'_'
                || byte == b'.'
                || byte == b'-'
        })
}

pub(crate) fn core_reference(value: &str) -> bool {
    value.split(['.', '_', '-']).next() == Some("core")
}

fn default_matches(kind: MenuFieldKind, value: &Value) -> bool {
    match kind {
        MenuFieldKind::Text | MenuFieldKind::Date => value.is_string(),
        MenuFieldKind::Number | MenuFieldKind::Money => value.as_i64().is_some(),
        MenuFieldKind::Boolean => value.is_boolean(),
    }
}

fn canonical(value: Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(key, value)| (key, canonical(value)))
                .collect::<BTreeMap<_, _>>()
                .into_iter()
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.into_iter().map(canonical).collect()),
        value => value,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MenuFieldKind {
    Text,
    Number,
    Money,
    Boolean,
    Date,
}

impl MenuFieldKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Number => "number",
            Self::Money => "money",
            Self::Boolean => "boolean",
            Self::Date => "date",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MenuDefinitionState {
    #[default]
    Draft,
    Published,
}

impl MenuDefinitionState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Published => "published",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MenuFieldRule {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_length: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_length: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_value: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_value: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MenuStorageBinding {
    pub collection: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MenuField {
    pub name: String,
    pub label: String,
    pub kind: MenuFieldKind,
    #[serde(default)]
    pub required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub validation: Option<MenuFieldRule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub audience: Vec<String>,
    pub extension_field: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MenuDefinition {
    pub id: String,
    pub company_id: String,
    pub title: String,
    #[serde(default)]
    pub version: i64,
    #[serde(default)]
    pub state: MenuDefinitionState,
    pub storage: MenuStorageBinding,
    pub fields: Vec<MenuField>,
}

impl MenuDefinition {
    pub fn parse(value: &Value) -> Result<Self, BusinessError> {
        serde_json::from_value(value.clone()).map_err(|_| {
            invalid(
                "Provide a declarative supplementary menu definition without executable content.",
            )
        })
    }

    pub fn validate(
        &self,
        approved_extension_fields: &BTreeSet<String>,
    ) -> Result<(), BusinessError> {
        if !bounded(&self.id, MAX_ID_LEN)
            || !bounded(&self.company_id, MAX_ID_LEN)
            || !bounded(&self.title, MAX_TITLE_LEN)
        {
            return Err(invalid(
                "Provide a supplementary menu id, Company scope, and title.",
            ));
        }
        if self.version < 1 {
            return Err(invalid("Provide a supplementary menu version of at least 1."));
        }
        if !binding(&self.storage.collection) {
            return Err(invalid("Provide an extension collection name."));
        }
        if core_reference(&self.storage.collection) {
            return Err(core_binding());
        }
        if self.fields.is_empty() || self.fields.len() > MAX_FIELDS {
            return Err(invalid(
                "Provide between 1 and 100 supplementary menu fields.",
            ));
        }
        let mut names: BTreeSet<&str> = BTreeSet::new();
        let mut bindings: BTreeSet<&str> = BTreeSet::new();
        for field in &self.fields {
            if !identifier(&field.name) {
                return Err(invalid(
                    "Provide snake_case supplementary menu field names.",
                ));
            }
            if !names.insert(field.name.as_str()) {
                return Err(invalid("Supplementary menu field names must be unique."));
            }
            if !bounded(&field.label, MAX_LABEL_LEN) {
                return Err(invalid(
                    "Provide a label for every supplementary menu field.",
                ));
            }
            if !binding(&field.extension_field) {
                return Err(invalid(
                    "Provide an approved extension field for every supplementary menu field.",
                ));
            }
            if core_reference(&field.extension_field) {
                return Err(core_binding());
            }
            if !approved_extension_fields.contains(&field.extension_field) {
                return Err(unapproved_field());
            }
            if !bindings.insert(field.extension_field.as_str()) {
                return Err(invalid(
                    "Supplementary menu fields must bind distinct extension fields.",
                ));
            }
            if field.audience.len() > MAX_AUDIENCE {
                return Err(invalid(
                    "Provide at most eight audience tags per supplementary menu field.",
                ));
            }
            let mut audience: BTreeSet<&str> = BTreeSet::new();
            for tag in &field.audience {
                if !bounded(tag, MAX_AUDIENCE_LEN) {
                    return Err(invalid(
                        "Provide bounded supplementary menu audience tags.",
                    ));
                }
                if !audience.insert(tag.as_str()) {
                    return Err(invalid(
                        "Supplementary menu audience tags must be unique.",
                    ));
                }
            }
            if let Some(rule) = &field.validation {
                let negative = [rule.min_length, rule.max_length, rule.min_value, rule.max_value]
                    .into_iter()
                    .flatten()
                    .any(|value| value < 0);
                let inverted = rule
                    .min_length
                    .zip(rule.max_length)
                    .is_some_and(|(min, max)| min > max)
                    || rule
                        .min_value
                        .zip(rule.max_value)
                        .is_some_and(|(min, max)| min > max);
                if negative || inverted {
                    return Err(invalid(
                        "Provide valid supplementary menu field validation bounds.",
                    ));
                }
            }
            if let Some(default) = &field.default {
                if !default_matches(field.kind, default) {
                    return Err(invalid(
                        "Provide a default value matching the supplementary menu field kind.",
                    ));
                }
            }
        }
        Ok(())
    }

    pub fn content_hash(&self) -> String {
        let value =
            serde_json::to_value(self).expect("menu definition must serialize for content hashing");
        let bytes = serde_json::to_vec(&canonical(value))
            .expect("canonical menu definition must serialize for content hashing");
        ring::digest::digest(&ring::digest::SHA256, &bytes)
            .as_ref()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn approved() -> BTreeSet<String> {
        [
            "shift.note",
            "shift.hours",
            "shift.amount",
            "shift.reviewed",
            "shift.starts_on",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect()
    }

    fn field(name: &str, kind: MenuFieldKind, extension_field: &str) -> MenuField {
        MenuField {
            name: name.to_owned(),
            label: name.to_owned(),
            kind,
            required: false,
            validation: None,
            default: None,
            audience: Vec::new(),
            extension_field: extension_field.to_owned(),
        }
    }

    fn valid() -> MenuDefinition {
        MenuDefinition {
            id: "menu-shift-record".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift record".to_owned(),
            version: 1,
            state: MenuDefinitionState::Draft,
            storage: MenuStorageBinding {
                collection: "ext_shift_records".to_owned(),
            },
            fields: vec![
                field("note", MenuFieldKind::Text, "shift.note"),
                field("hours", MenuFieldKind::Number, "shift.hours"),
                field("amount", MenuFieldKind::Money, "shift.amount"),
                field("reviewed", MenuFieldKind::Boolean, "shift.reviewed"),
                field("starts_on", MenuFieldKind::Date, "shift.starts_on"),
            ],
        }
    }

    #[test]
    fn accepts_a_valid_definition_from_json_and_from_values() {
        let value = json!({
            "id": "menu-shift-record",
            "companyId": "company",
            "title": "Shift record",
            "version": 1,
            "state": "draft",
            "storage": {"collection": "ext_shift_records"},
            "fields": [
                {"name": "note", "label": "Note", "kind": "text", "required": true,
                 "validation": {"minLength": 1, "maxLength": 200},
                 "extensionField": "shift.note", "audience": ["managers"]},
                {"name": "hours", "label": "Hours", "kind": "number", "default": 0,
                 "extensionField": "shift.hours"},
                {"name": "amount", "label": "Amount", "kind": "money",
                 "extensionField": "shift.amount"},
                {"name": "reviewed", "label": "Reviewed", "kind": "boolean", "default": false,
                 "extensionField": "shift.reviewed"},
                {"name": "starts_on", "label": "Starts on", "kind": "date",
                 "extensionField": "shift.starts_on"}
            ]
        });
        let parsed = MenuDefinition::parse(&value).unwrap();
        assert_eq!(parsed.fields.len(), 5);
        assert_eq!(parsed.fields[0].kind, MenuFieldKind::Text);
        assert_eq!(parsed.state, MenuDefinitionState::Draft);
        parsed.validate(&approved()).unwrap();
        valid().validate(&approved()).unwrap();
    }

    #[test]
    fn rejects_duplicate_field_names_and_bindings() {
        let mut definition = valid();
        definition.fields.push(field("note", MenuFieldKind::Text, "shift.hours"));
        assert_eq!(
            definition.validate(&approved()).unwrap_err().code,
            "MENU_DEFINITION_INVALID"
        );
        let mut definition = valid();
        definition.fields[1].extension_field = "shift.note".to_owned();
        assert_eq!(
            definition.validate(&approved()).unwrap_err().code,
            "MENU_DEFINITION_INVALID"
        );
    }

    #[test]
    fn rejects_unapproved_extension_fields() {
        let mut definition = valid();
        definition.fields[1].extension_field = "shift.other".to_owned();
        assert_eq!(
            definition.validate(&approved()).unwrap_err().code,
            "MENU_DEFINITION_UNAPPROVED_FIELD"
        );
    }

    #[test]
    fn rejects_core_references_with_a_typed_error() {
        let mut definition = valid();
        definition.storage.collection = "core_shift_records".to_owned();
        assert_eq!(
            definition.validate(&approved()).unwrap_err().code,
            "MENU_DEFINITION_CORE_BINDING"
        );
        let mut definition = valid();
        definition.fields[0].extension_field = "core.shift.note".to_owned();
        assert_eq!(
            definition.validate(&approved()).unwrap_err().code,
            "MENU_DEFINITION_CORE_BINDING"
        );
    }

    #[test]
    fn rejects_executable_content_at_parse() {
        for value in [
            json!({"id": "m", "companyId": "c", "title": "T", "version": 1,
                   "storage": {"collection": "ext_x"}, "script": "alert(1)",
                   "fields": [{"name": "note", "label": "Note", "kind": "text",
                               "extensionField": "shift.note"}]}),
            json!({"id": "m", "companyId": "c", "title": "T", "version": 1,
                   "storage": {"collection": "ext_x"},
                   "fields": [{"name": "note", "label": "Note", "kind": "text",
                               "html": "<b>x</b>", "extensionField": "shift.note"}]}),
            json!({"id": "m", "companyId": "c", "title": "T", "version": 1,
                   "storage": {"collection": "ext_x", "url": "https://example.com"},
                   "fields": [{"name": "note", "label": "Note", "kind": "text",
                               "extensionField": "shift.note"}]}),
        ] {
            assert_eq!(
                MenuDefinition::parse(&value).unwrap_err().code,
                "MENU_DEFINITION_INVALID",
                "{value}"
            );
        }
    }

    #[test]
    fn rejects_missing_required_facts() {
        let mut definition = valid();
        definition.title = " ".to_owned();
        assert!(definition.validate(&approved()).is_err());
        let mut definition = valid();
        definition.version = 0;
        assert!(definition.validate(&approved()).is_err());
        let mut definition = valid();
        definition.fields.clear();
        assert!(definition.validate(&approved()).is_err());
        let mut definition = valid();
        definition.fields[0].label = String::new();
        assert!(definition.validate(&approved()).is_err());
    }

    #[test]
    fn rejects_bad_field_names_defaults_and_rules() {
        for name in ["Note", "1note", "note-text", "note text"] {
            let mut definition = valid();
            definition.fields[0].name = name.to_owned();
            assert!(definition.validate(&approved()).is_err(), "{name}");
        }
        let mut definition = valid();
        definition.fields[1].default = Some(json!("8"));
        assert!(definition.validate(&approved()).is_err());
        let mut definition = valid();
        definition.fields[0].validation = Some(MenuFieldRule {
            min_length: Some(5),
            max_length: Some(2),
            min_value: None,
            max_value: None,
        });
        assert!(definition.validate(&approved()).is_err());
        let mut definition = valid();
        definition.fields[0].audience = vec!["managers".to_owned(), "managers".to_owned()];
        assert!(definition.validate(&approved()).is_err());
    }

    #[test]
    fn content_hash_is_stable_across_json_key_order() {
        let first = json!({
            "id": "menu-shift-record",
            "companyId": "company",
            "title": "Shift record",
            "version": 1,
            "state": "draft",
            "storage": {"collection": "ext_shift_records"},
            "fields": [
                {"name": "note", "label": "Note", "kind": "text", "required": true,
                 "extensionField": "shift.note", "audience": ["managers"]}
            ]
        });
        let reordered = json!({
            "fields": [
                {"audience": ["managers"], "extensionField": "shift.note",
                 "required": true, "kind": "text", "label": "Note", "name": "note"}
            ],
            "storage": {"collection": "ext_shift_records"},
            "state": "draft",
            "version": 1,
            "title": "Shift record",
            "companyId": "company",
            "id": "menu-shift-record"
        });
        let left = MenuDefinition::parse(&first).unwrap();
        let right = MenuDefinition::parse(&reordered).unwrap();
        assert_eq!(left, right);
        assert_eq!(left.content_hash(), right.content_hash());
        assert_eq!(left.content_hash().len(), 64);
        assert!(left
            .content_hash()
            .chars()
            .all(|character| character.is_ascii_hexdigit()));
        let mut left_nested = left.clone();
        left_nested.fields[0].default = Some(json!({"b": 1, "a": 2}));
        let mut right_nested = right.clone();
        right_nested.fields[0].default = Some(json!({"a": 2, "b": 1}));
        assert_eq!(left_nested.content_hash(), right_nested.content_hash());
    }

    #[test]
    fn content_hash_changes_with_any_content_change() {
        let base = valid().content_hash();
        let mut title = valid();
        title.title = "Shift notes".to_owned();
        assert_ne!(title.content_hash(), base);
        let mut version = valid();
        version.version = 2;
        assert_ne!(version.content_hash(), base);
        let mut default = valid();
        default.fields[1].default = Some(json!(8));
        assert_ne!(default.content_hash(), base);
        let mut audience = valid();
        audience.fields[0].audience = vec!["auditors".to_owned(), "managers".to_owned()];
        assert_ne!(audience.content_hash(), base);
        let mut reordered_audience = valid();
        reordered_audience.fields[0].audience = vec!["managers".to_owned(), "auditors".to_owned()];
        assert_ne!(reordered_audience.content_hash(), audience.content_hash());
    }
}
