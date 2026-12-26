use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const MAX_ID_LEN: usize = 180;
const MAX_TITLE_LEN: usize = 200;
const MAX_LABEL_LEN: usize = 120;
const MAX_NAME_LEN: usize = 64;
const MAX_BINDING_LEN: usize = 80;
pub(crate) const MAX_FIELDS: usize = 100;
const MAX_AUDIENCE: usize = 8;
const MAX_AUDIENCE_LEN: usize = 64;
pub const MAX_APPROVED_FIELDS: usize = 100;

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

fn not_draft() -> BusinessError {
    BusinessError::invalid(
        "MENU_DEFINITION_NOT_DRAFT",
        "A generated supplementary menu draft must remain in draft state.",
    )
}

fn bounded(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
}

pub(crate) fn identifier(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_NAME_LEN
        && value.as_bytes()[0].is_ascii_lowercase()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

fn binding(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_BINDING_LEN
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

fn pct(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or("");
            if let Ok(byte) = u8::from_str_radix(hex, 16) {
                out.push(byte);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn ent_char(body: &str) -> Option<char> {
    if let Some(hex) = body
        .strip_prefix("#x")
        .or_else(|| body.strip_prefix("#X"))
    {
        return u32::from_str_radix(hex, 16).ok().and_then(char::from_u32);
    }
    if let Some(decimal) = body.strip_prefix('#') {
        return decimal.parse::<u32>().ok().and_then(char::from_u32);
    }
    match body.to_ascii_lowercase().as_str() {
        "colon" => Some(':'),
        "tab" => Some('\t'),
        "newline" => Some('\n'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "amp" => Some('&'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "sol" => Some('/'),
        "bsol" => Some('\\'),
        "lbrace" => Some('{'),
        "rbrace" => Some('}'),
        "percnt" => Some('%'),
        "semi" => Some(';'),
        "period" => Some('.'),
        "dash" => Some('-'),
        "quest" => Some('?'),
        "num" => Some('#'),
        "commat" => Some('@'),
        _ => None,
    }
}

fn ent(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    let mut out = String::with_capacity(value.len());
    let mut index = 0;
    while index < chars.len() {
        if chars[index] != '&' {
            out.push(chars[index]);
            index += 1;
            continue;
        }
        let mut end = index + 1;
        while end < chars.len() && end - index <= 10 && chars[end] != ';' {
            end += 1;
        }
        if end >= chars.len() || chars[end] != ';' || end == index + 1 {
            out.push('&');
            index += 1;
            continue;
        }
        let body: String = chars[index + 1..end].iter().collect();
        match ent_char(&body) {
            Some(character) => {
                out.push(character);
                index = end + 1;
            }
            None => {
                out.push('&');
                index += 1;
            }
        }
    }
    out
}

fn folded(value: &str) -> String {
    value
        .to_lowercase()
        .chars()
        .map(|c| {
            if ('\u{ff01}'..='\u{ff5e}').contains(&c) {
                char::from_u32(c as u32 - 0xfee0).unwrap_or(c)
            } else if c == '\u{3000}' {
                ' '
            } else {
                c
            }
        })
        .collect()
}

fn norm(value: &str) -> String {
    let mut text = folded(value);
    loop {
        let decoded = ent(&pct(&text));
        if decoded == text {
            break;
        }
        text = decoded;
    }
    folded(&text)
        .chars()
        .map(|c| if c == '\\' || c == '/' { '.' } else { c })
        .collect()
}

pub(crate) fn core_reference(value: &str) -> bool {
    norm(value).split('.').any(|segment| {
        segment
            .split(|c: char| !c.is_alphanumeric())
            .find(|token| !token.is_empty())
            == Some("core")
    })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ApprovedFields {
    fields: BTreeSet<String>,
}

impl ApprovedFields {
    pub fn new(fields: impl IntoIterator<Item = String>) -> Self {
        let fields: BTreeSet<String> = fields
            .into_iter()
            .filter(|field| binding(field) && !core_reference(field))
            .collect();
        Self {
            fields: if fields.len() > MAX_APPROVED_FIELDS {
                BTreeSet::new()
            } else {
                fields
            },
        }
    }

    pub fn contains(&self, field: &str) -> bool {
        self.fields.contains(field)
    }

    pub fn is_empty(&self) -> bool {
        self.fields.is_empty()
    }

    pub fn len(&self) -> usize {
        self.fields.len()
    }

    pub fn fields(&self) -> &BTreeSet<String> {
        &self.fields
    }
}

pub(crate) fn rule_valid(rule: &MenuFieldRule) -> bool {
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
    !negative && !inverted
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
    Disabled,
}

impl MenuDefinitionState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Published => "published",
            Self::Disabled => "disabled",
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub read_audience: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub export_audience: Vec<String>,
    pub extension_field: String,
}

impl MenuField {
    pub fn write_permitted(&self, roles: &BTreeSet<String>) -> bool {
        self.audience.is_empty() || self.audience.iter().any(|tag| roles.contains(tag))
    }

    pub fn read_permitted(&self, roles: &BTreeSet<String>) -> bool {
        self.read_audience.is_empty()
            || self.read_audience.iter().any(|tag| roles.contains(tag))
    }

    pub fn export_permitted(&self, roles: &BTreeSet<String>) -> bool {
        self.export_audience.is_empty()
            || self
                .export_audience
                .iter()
                .any(|tag| roles.contains(tag))
    }

    pub fn materialize_audiences(&mut self) {
        if self.read_audience.is_empty() {
            self.read_audience = self.audience.clone();
        }
        if self.export_audience.is_empty() {
            self.export_audience = self.read_audience.clone();
        }
    }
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
        self.validate_fields(|field| approved_extension_fields.contains(field))
    }

    pub fn validate_approved(&self, approved: &ApprovedFields) -> Result<(), BusinessError> {
        self.validate_fields(|field| approved.contains(field))
    }

    pub fn validate_generated_draft(
        &self,
        approved: &ApprovedFields,
        permitted: &BTreeMap<String, MenuFieldKind>,
    ) -> Result<(), BusinessError> {
        self.validate_approved(approved)?;
        if self.state != MenuDefinitionState::Draft {
            return Err(not_draft());
        }
        for field in &self.fields {
            if permitted.get(&field.extension_field) != Some(&field.kind) {
                return Err(unapproved_field());
            }
        }
        Ok(())
    }

    fn validate_fields(
        &self,
        approved: impl Fn(&str) -> bool,
    ) -> Result<(), BusinessError> {
        if !bounded(&self.id, MAX_ID_LEN)
            || !bounded(&self.company_id, MAX_ID_LEN)
            || !bounded(&self.title, MAX_TITLE_LEN)
        {
            return Err(invalid(
                "Provide a supplementary menu id, Company scope, and title.",
            ));
        }
        if core_reference(&self.id) {
            return Err(core_binding());
        }
        if self.version < 1 {
            return Err(invalid(
                "Provide a supplementary menu version of at least 1.",
            ));
        }
        if core_reference(&self.storage.collection) {
            return Err(core_binding());
        }
        if !binding(&self.storage.collection) {
            return Err(invalid("Provide an extension collection name."));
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
            if core_reference(&field.extension_field) {
                return Err(core_binding());
            }
            if !binding(&field.extension_field) {
                return Err(invalid(
                    "Provide an approved extension field for every supplementary menu field.",
                ));
            }
            if !approved(&field.extension_field) {
                return Err(unapproved_field());
            }
            if !bindings.insert(field.extension_field.as_str()) {
                return Err(invalid(
                    "Supplementary menu fields must bind distinct extension fields.",
                ));
            }
            for tags in [
                &field.audience,
                &field.read_audience,
                &field.export_audience,
            ] {
                if tags.len() > MAX_AUDIENCE {
                    return Err(invalid(
                        "Provide at most eight audience tags per supplementary menu field.",
                    ));
                }
                let mut audience: BTreeSet<&str> = BTreeSet::new();
                for tag in tags {
                    if !bounded(tag, MAX_AUDIENCE_LEN) {
                        return Err(invalid("Provide bounded supplementary menu audience tags."));
                    }
                    if !audience.insert(tag.as_str()) {
                        return Err(invalid("Supplementary menu audience tags must be unique."));
                    }
                }
            }
            if let Some(rule) = &field.validation {
                if !rule_valid(rule) {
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

    pub fn materialize_audiences(&mut self) {
        for field in &mut self.fields {
            field.materialize_audiences();
        }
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

const MAX_SUBMISSION_TEXT_LEN: usize = 4000;
const MAX_SUBMISSION_ROLES: usize = 64;

fn submission_invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("MENU_SUBMISSION_INVALID", message)
}

fn not_published() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "MENU_SUBMISSION_NOT_PUBLISHED",
        "Submit only against a published supplementary menu version.",
    )
}

fn version_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "MENU_SUBMISSION_VERSION_MISMATCH",
        "Submit only against the current published supplementary menu version.",
    )
}

fn unknown_field() -> BusinessError {
    BusinessError::invalid(
        "MENU_SUBMISSION_UNKNOWN_FIELD",
        "The submission includes a field that is not in the published supplementary menu.",
    )
}

fn field_not_permitted() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "MENU_SUBMISSION_FIELD_NOT_PERMITTED",
        "The submission includes a field that the actor role may not set.",
    )
}

fn type_mismatch() -> BusinessError {
    BusinessError::invalid(
        "MENU_SUBMISSION_TYPE_MISMATCH",
        "A submission value does not match the published field type.",
    )
}

fn value_invalid() -> BusinessError {
    BusinessError::invalid(
        "MENU_SUBMISSION_VALUE_INVALID",
        "A submission value violates the published field constraints.",
    )
}

fn required_missing() -> BusinessError {
    BusinessError::invalid(
        "MENU_SUBMISSION_REQUIRED_MISSING",
        "A required field for the actor role is missing from the submission.",
    )
}

fn valid_date(value: &str) -> bool {
    let chars: Vec<char> = value.chars().collect();
    if chars.len() != 10 || chars[4] != '-' || chars[7] != '-' {
        return false;
    }
    if !chars
        .iter()
        .enumerate()
        .all(|(index, character)| index == 4 || index == 7 || character.is_ascii_digit())
    {
        return false;
    }
    let year_text: String = chars[..4].iter().collect();
    let month_text: String = chars[5..7].iter().collect();
    let day_text: String = chars[8..].iter().collect();
    let year: i64 = year_text.parse().unwrap_or(0);
    let month: u32 = month_text.parse().unwrap_or(0);
    let day: u32 = day_text.parse().unwrap_or(0);
    if year < 1 || !(1..=12).contains(&month) || day < 1 {
        return false;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if leap {
                29
            } else {
                28
            }
        }
    };
    day <= days
}

#[derive(Clone, Debug, PartialEq)]
pub enum MenuSubmissionValue {
    Text(String),
    Number(i64),
    Money(i64),
    Boolean(bool),
    Date(String),
}

impl MenuSubmissionValue {
    pub fn kind(&self) -> MenuFieldKind {
        match self {
            Self::Text(_) => MenuFieldKind::Text,
            Self::Number(_) => MenuFieldKind::Number,
            Self::Money(_) => MenuFieldKind::Money,
            Self::Boolean(_) => MenuFieldKind::Boolean,
            Self::Date(_) => MenuFieldKind::Date,
        }
    }

    pub fn as_json(&self) -> Value {
        match self {
            Self::Text(value) | Self::Date(value) => Value::String(value.clone()),
            Self::Number(value) | Self::Money(value) => Value::from(*value),
            Self::Boolean(value) => Value::from(*value),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MenuSubmission {
    pub values: BTreeMap<String, Value>,
}

impl MenuSubmission {
    pub fn parse(value: &Value) -> Result<Self, BusinessError> {
        let object = value
            .as_object()
            .ok_or_else(|| submission_invalid("Provide a supplementary menu submission object."))?;
        if object.len() > MAX_FIELDS {
            return Err(submission_invalid(
                "Provide at most 100 supplementary menu submission fields.",
            ));
        }
        for name in object.keys() {
            if !identifier(name) {
                return Err(submission_invalid(
                    "Provide snake_case supplementary menu submission field names.",
                ));
            }
        }
        Ok(Self {
            values: object
                .iter()
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect(),
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ValidatedMenuSubmission {
    pub menu_id: String,
    pub company_id: String,
    pub version: i64,
    pub collection: String,
    pub values: BTreeMap<String, MenuSubmissionValue>,
    pub extension_values: BTreeMap<String, MenuSubmissionValue>,
}

fn field_permitted(field: &MenuField, roles: &BTreeSet<String>) -> bool {
    field.write_permitted(roles)
}

fn length_ok(field: &MenuField, value: &str) -> bool {
    let Some(rule) = &field.validation else {
        return true;
    };
    let len = value.chars().count() as i64;
    !(rule.min_length.is_some_and(|min| len < min) || rule.max_length.is_some_and(|max| len > max))
}

fn numeric_ok(field: &MenuField, value: i64) -> bool {
    let Some(rule) = &field.validation else {
        return true;
    };
    !(rule.min_value.is_some_and(|min| value < min)
        || rule.max_value.is_some_and(|max| value > max))
}

fn typed_value(field: &MenuField, value: &Value) -> Result<MenuSubmissionValue, BusinessError> {
    match field.kind {
        MenuFieldKind::Text => {
            let text = value.as_str().ok_or_else(type_mismatch)?;
            if text.chars().count() > MAX_SUBMISSION_TEXT_LEN
                || text.chars().any(|character| {
                    character.is_control() && character != '\n' && character != '\t'
                })
                || !length_ok(field, text)
            {
                return Err(value_invalid());
            }
            Ok(MenuSubmissionValue::Text(text.to_owned()))
        }
        MenuFieldKind::Date => {
            let text = value.as_str().ok_or_else(type_mismatch)?;
            if !valid_date(text) || !length_ok(field, text) {
                return Err(value_invalid());
            }
            Ok(MenuSubmissionValue::Date(text.to_owned()))
        }
        MenuFieldKind::Number => {
            let number = value.as_i64().ok_or_else(type_mismatch)?;
            if !numeric_ok(field, number) {
                return Err(value_invalid());
            }
            Ok(MenuSubmissionValue::Number(number))
        }
        MenuFieldKind::Money => {
            let number = value.as_i64().ok_or_else(type_mismatch)?;
            if !numeric_ok(field, number) {
                return Err(value_invalid());
            }
            Ok(MenuSubmissionValue::Money(number))
        }
        MenuFieldKind::Boolean => {
            let flag = value.as_bool().ok_or_else(type_mismatch)?;
            Ok(MenuSubmissionValue::Boolean(flag))
        }
    }
}

impl MenuDefinition {
    pub fn validate_submission(
        &self,
        approved_extension_fields: &BTreeSet<String>,
        actor_roles: &BTreeSet<String>,
        submission: &MenuSubmission,
    ) -> Result<ValidatedMenuSubmission, BusinessError> {
        self.validate(approved_extension_fields)?;
        if self.state != MenuDefinitionState::Published {
            return Err(not_published());
        }
        if actor_roles.len() > MAX_SUBMISSION_ROLES
            || actor_roles
                .iter()
                .any(|role| !bounded(role, MAX_AUDIENCE_LEN))
        {
            return Err(submission_invalid(
                "Provide bounded supplementary menu actor roles.",
            ));
        }
        if submission.values.len() > MAX_FIELDS {
            return Err(submission_invalid(
                "Provide at most 100 supplementary menu submission fields.",
            ));
        }
        let fields: BTreeMap<&str, &MenuField> = self
            .fields
            .iter()
            .map(|field| (field.name.as_str(), field))
            .collect();
        for name in submission.values.keys() {
            if !identifier(name) {
                return Err(submission_invalid(
                    "Provide snake_case supplementary menu submission field names.",
                ));
            }
            let field = fields.get(name.as_str()).ok_or_else(unknown_field)?;
            if !field_permitted(field, actor_roles) {
                return Err(field_not_permitted());
            }
        }
        let mut values = BTreeMap::new();
        let mut extension_values = BTreeMap::new();
        for field in &self.fields {
            if !field_permitted(field, actor_roles) {
                continue;
            }
            let submitted = submission
                .values
                .get(&field.name)
                .filter(|value| !value.is_null());
            let raw = match submitted {
                Some(value) => Some(value.clone()),
                None if field.required => return Err(required_missing()),
                None => field.default.clone(),
            };
            if let Some(raw) = raw {
                let typed = typed_value(field, &raw)?;
                values.insert(field.name.clone(), typed.clone());
                extension_values.insert(field.extension_field.clone(), typed);
            }
        }
        Ok(ValidatedMenuSubmission {
            menu_id: self.id.clone(),
            company_id: self.company_id.clone(),
            version: self.version,
            collection: self.storage.collection.clone(),
            values,
            extension_values,
        })
    }

    pub fn validate_submission_value(
        &self,
        approved_extension_fields: &BTreeSet<String>,
        actor_roles: &BTreeSet<String>,
        value: &Value,
    ) -> Result<ValidatedMenuSubmission, BusinessError> {
        let submission = MenuSubmission::parse(value)?;
        self.validate_submission(approved_extension_fields, actor_roles, &submission)
    }

    pub fn validate_submission_for_version(
        &self,
        approved_extension_fields: &BTreeSet<String>,
        actor_roles: &BTreeSet<String>,
        expected_version: i64,
        submission: &MenuSubmission,
    ) -> Result<ValidatedMenuSubmission, BusinessError> {
        self.validate(approved_extension_fields)?;
        if expected_version < 1 || expected_version != self.version {
            return Err(version_mismatch());
        }
        self.validate_submission(approved_extension_fields, actor_roles, submission)
    }

    pub fn validate_submission_value_for_version(
        &self,
        approved_extension_fields: &BTreeSet<String>,
        actor_roles: &BTreeSet<String>,
        expected_version: i64,
        value: &Value,
    ) -> Result<ValidatedMenuSubmission, BusinessError> {
        let submission = MenuSubmission::parse(value)?;
        self.validate_submission_for_version(
            approved_extension_fields,
            actor_roles,
            expected_version,
            &submission,
        )
    }

    pub fn visible_values(
        &self,
        approved_extension_fields: &BTreeSet<String>,
        actor_roles: &BTreeSet<String>,
        authorized_fields: &BTreeSet<String>,
        money_allowed: bool,
        export: bool,
        stored: &BTreeMap<String, Value>,
    ) -> Result<BTreeMap<String, MenuSubmissionValue>, BusinessError> {
        self.validate(approved_extension_fields)?;
        let mut visible = BTreeMap::new();
        for field in &self.fields {
            if !authorized_fields.contains(&field.name) {
                continue;
            }
            let permitted = if export {
                field.export_permitted(actor_roles)
            } else {
                field.read_permitted(actor_roles)
            };
            if !permitted {
                continue;
            }
            if field.kind == MenuFieldKind::Money && !money_allowed {
                continue;
            }
            let Some(raw) = stored.get(&field.name) else {
                continue;
            };
            if let Ok(typed) = typed_value(field, raw) {
                visible.insert(field.name.clone(), typed);
            }
        }
        Ok(visible)
    }

    pub fn form_fields(
        &self,
        approved_extension_fields: &BTreeSet<String>,
        actor_roles: &BTreeSet<String>,
        authorized_fields: &BTreeSet<String>,
        money_allowed: bool,
    ) -> Result<Vec<MenuField>, BusinessError> {
        self.validate(approved_extension_fields)?;
        Ok(self
            .fields
            .iter()
            .filter(|field| {
                authorized_fields.contains(&field.name) && field.write_permitted(actor_roles)
            })
            .map(|field| {
                let show_default = field.read_permitted(actor_roles)
                    && (field.kind != MenuFieldKind::Money || money_allowed);
                MenuField {
                    name: field.name.clone(),
                    label: field.label.clone(),
                    kind: field.kind,
                    required: field.required,
                    validation: field.validation.clone(),
                    default: if show_default {
                        field.default.clone()
                    } else {
                        None
                    },
                    audience: field.audience.clone(),
                    read_audience: field.read_audience.clone(),
                    export_audience: field.export_audience.clone(),
                    extension_field: field.extension_field.clone(),
                }
            })
            .collect())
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
            read_audience: Vec::new(),
            export_audience: Vec::new(),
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
        definition
            .fields
            .push(field("note", MenuFieldKind::Text, "shift.hours"));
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
        assert!(
            left.content_hash()
                .chars()
                .all(|character| character.is_ascii_hexdigit())
        );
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
    fn roles(tags: &[&str]) -> BTreeSet<String> {
        tags.iter().map(|tag| tag.to_string()).collect()
    }

    fn published() -> MenuDefinition {
        let mut definition = valid();
        definition.state = MenuDefinitionState::Published;
        definition.fields[0].required = true;
        definition.fields[0].audience = vec!["managers".to_owned()];
        definition.fields[0].validation = Some(MenuFieldRule {
            min_length: Some(1),
            max_length: Some(200),
            min_value: None,
            max_value: None,
        });
        definition.fields[1].validation = Some(MenuFieldRule {
            min_length: None,
            max_length: None,
            min_value: Some(0),
            max_value: Some(24),
        });
        definition.fields[1].default = Some(json!(0));
        definition.fields[2].validation = Some(MenuFieldRule {
            min_length: None,
            max_length: None,
            min_value: Some(0),
            max_value: None,
        });
        definition.fields[3].default = Some(json!(false));
        definition
    }

    #[test]
    fn accepts_a_published_submission_and_maps_extension_values() {
        let definition = published();
        let submission = json!({
            "note": "Morning shift",
            "hours": 8,
            "amount": 1250,
            "starts_on": "2024-02-29"
        });
        let validated = definition
            .validate_submission_value(&approved(), &roles(&["managers"]), &submission)
            .unwrap();
        assert_eq!(validated.menu_id, "menu-shift-record");
        assert_eq!(validated.company_id, "company");
        assert_eq!(validated.version, 1);
        assert_eq!(validated.collection, "ext_shift_records");
        assert_eq!(
            validated.values.get("note"),
            Some(&MenuSubmissionValue::Text("Morning shift".to_owned()))
        );
        assert_eq!(
            validated.values.get("starts_on"),
            Some(&MenuSubmissionValue::Date("2024-02-29".to_owned()))
        );
        assert_eq!(
            validated.values.get("reviewed"),
            Some(&MenuSubmissionValue::Boolean(false))
        );
        assert_eq!(
            validated.extension_values.get("shift.note"),
            Some(&MenuSubmissionValue::Text("Morning shift".to_owned()))
        );
        assert_eq!(
            validated.extension_values.get("shift.hours"),
            Some(&MenuSubmissionValue::Number(8))
        );
        assert_eq!(
            validated.extension_values.get("shift.amount"),
            Some(&MenuSubmissionValue::Money(1250))
        );
        assert_eq!(
            validated
                .extension_values
                .get("shift.hours")
                .unwrap()
                .kind(),
            MenuFieldKind::Number
        );
        assert_eq!(
            validated
                .extension_values
                .get("shift.hours")
                .unwrap()
                .as_json(),
            json!(8)
        );
        assert!(
            validated
                .extension_values
                .keys()
                .all(|key| !core_reference(key))
        );
        assert!(!core_reference(&validated.collection));
    }

    #[test]
    fn rejects_draft_and_unapproved_or_core_definitions_for_submission() {
        let draft = valid();
        assert_eq!(
            draft
                .validate_submission_value(&approved(), &roles(&[]), &json!({"hours": 8}))
                .unwrap_err()
                .code,
            "MENU_SUBMISSION_NOT_PUBLISHED"
        );
        let mut unapproved = approved();
        unapproved.remove("shift.note");
        assert_eq!(
            published()
                .validate_submission_value(
                    &unapproved,
                    &roles(&["managers"]),
                    &json!({"note": "x"})
                )
                .unwrap_err()
                .code,
            "MENU_DEFINITION_UNAPPROVED_FIELD"
        );
        let mut core = published();
        core.storage.collection = "core_shift_records".to_owned();
        assert_eq!(
            core.validate_submission_value(
                &approved(),
                &roles(&["managers"]),
                &json!({"note": "x"})
            )
            .unwrap_err()
            .code,
            "MENU_DEFINITION_CORE_BINDING"
        );
    }

    #[test]
    fn constrains_fields_by_actor_role_audience() {
        let definition = published();
        let staff = definition
            .validate_submission_value(&approved(), &roles(&["staff"]), &json!({"hours": 8}))
            .unwrap();
        assert!(!staff.values.contains_key("note"));
        assert!(!staff.extension_values.contains_key("shift.note"));
        let err = definition
            .validate_submission_value(
                &approved(),
                &roles(&["staff"]),
                &json!({"note": "x", "hours": 8}),
            )
            .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_FIELD_NOT_PERMITTED");
        assert_eq!(err.kind, FailureKind::Forbidden);
        let err = definition
            .validate_submission_value(&approved(), &roles(&["managers"]), &json!({"hours": 8}))
            .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_REQUIRED_MISSING");
        let open = definition
            .validate_submission_value(&approved(), &roles(&[]), &json!({"hours": 8}))
            .unwrap();
        assert_eq!(
            open.values.get("hours"),
            Some(&MenuSubmissionValue::Number(8))
        );
    }

    #[test]
    fn rejects_unknown_malformed_and_null_required_submissions() {
        let definition = published();
        assert_eq!(
            definition
                .validate_submission_value(
                    &approved(),
                    &roles(&["managers"]),
                    &json!({"note": "x", "bogus": 1})
                )
                .unwrap_err()
                .code,
            "MENU_SUBMISSION_UNKNOWN_FIELD"
        );
        for value in [json!(["note"]), json!({"Note": "x"}), json!("note")] {
            assert_eq!(
                definition
                    .validate_submission_value(&approved(), &roles(&["managers"]), &value)
                    .unwrap_err()
                    .code,
                "MENU_SUBMISSION_INVALID",
                "{value}"
            );
        }
        assert_eq!(
            definition
                .validate_submission_value(
                    &approved(),
                    &roles(&["managers"]),
                    &json!({"note": null})
                )
                .unwrap_err()
                .code,
            "MENU_SUBMISSION_REQUIRED_MISSING"
        );
        let bad_roles = roles(&[" "]);
        assert_eq!(
            definition
                .validate_submission_value(&approved(), &bad_roles, &json!({"note": "x"}))
                .unwrap_err()
                .code,
            "MENU_SUBMISSION_INVALID"
        );
    }

    #[test]
    fn rejects_values_with_the_wrong_published_type() {
        let definition = published();
        let manager = roles(&["managers"]);
        for value in [
            json!({"note": "x", "hours": "8"}),
            json!({"note": "x", "hours": 1.5}),
            json!({"note": "x", "amount": 12.5}),
            json!({"note": 5}),
            json!({"note": "x", "reviewed": "yes"}),
            json!({"note": "x", "starts_on": 20260101}),
        ] {
            assert_eq!(
                definition
                    .validate_submission_value(&approved(), &manager, &value)
                    .unwrap_err()
                    .code,
                "MENU_SUBMISSION_TYPE_MISMATCH",
                "{value}"
            );
        }
    }

    #[test]
    fn rejects_values_outside_published_constraints() {
        let definition = published();
        let manager = roles(&["managers"]);
        for value in [
            json!({"note": ""}),
            json!({"note": "x".repeat(201)}),
            json!({"note": "bad\u{1}text"}),
            json!({"note": "x", "hours": -1}),
            json!({"note": "x", "hours": 25}),
            json!({"note": "x", "amount": -5}),
            json!({"note": "x", "starts_on": "2023-02-29"}),
            json!({"note": "x", "starts_on": "2026-02-30"}),
            json!({"note": "x", "starts_on": "2026-13-01"}),
            json!({"note": "x", "starts_on": "2026-1-01"}),
        ] {
            assert_eq!(
                definition
                    .validate_submission_value(&approved(), &manager, &value)
                    .unwrap_err()
                    .code,
                "MENU_SUBMISSION_VALUE_INVALID",
                "{value}"
            );
        }
        let overlong_text = "x".repeat(MAX_SUBMISSION_TEXT_LEN) + "x";
        let overlong = json!({"note": overlong_text});
        let mut wide = published();
        wide.fields[0].validation = None;
        assert_eq!(
            wide.validate_submission_value(&approved(), &manager, &overlong)
                .unwrap_err()
                .code,
            "MENU_SUBMISSION_VALUE_INVALID"
        );
    }

    #[test]
    fn required_field_is_not_satisfied_by_its_default() {
        let mut definition = published();
        definition.fields[1].required = true;
        assert_eq!(
            definition
                .validate_submission_value(
                    &approved(),
                    &roles(&["managers"]),
                    &json!({"note": "x"})
                )
                .unwrap_err()
                .code,
            "MENU_SUBMISSION_REQUIRED_MISSING"
        );
        let validated = definition
            .validate_submission_value(
                &approved(),
                &roles(&["managers"]),
                &json!({"note": "x", "hours": 8}),
            )
            .unwrap();
        assert_eq!(
            validated.extension_values.get("shift.hours"),
            Some(&MenuSubmissionValue::Number(8))
        );
    }

    #[test]
    fn submission_revision_must_match_the_published_version() {
        let definition = published();
        let manager = roles(&["managers"]);
        for expected in [0, -1, 2] {
            let err = definition
                .validate_submission_value_for_version(
                    &approved(),
                    &manager,
                    expected,
                    &json!({"note": "x"}),
                )
                .unwrap_err();
            assert_eq!(err.code, "MENU_SUBMISSION_VERSION_MISMATCH", "{expected}");
            assert_eq!(err.kind, FailureKind::Conflict);
        }
        let validated = definition
            .validate_submission_value_for_version(
                &approved(),
                &manager,
                1,
                &json!({"note": "x", "hours": 8}),
            )
            .unwrap();
        assert_eq!(validated.version, 1);
    }

    #[test]
    fn read_and_export_audiences_are_independent() {
        let mut definition = published();
        definition.fields[2].read_audience = vec!["auditors".to_owned()];
        definition.fields[2].export_audience = vec!["directors".to_owned()];
        assert!(definition.fields[2].write_permitted(&roles(&[])));
        assert!(!definition.fields[2].read_permitted(&roles(&["managers"])));
        assert!(definition.fields[2].read_permitted(&roles(&["auditors"])));
        assert!(!definition.fields[2].export_permitted(&roles(&["auditors"])));
        assert!(definition.fields[2].export_permitted(&roles(&["directors"])));
        assert!(!definition.fields[0].write_permitted(&roles(&["staff"])));
        assert!(definition.fields[0].read_permitted(&roles(&["staff"])));
        assert!(definition.fields[0].export_permitted(&roles(&["directors"])));
        definition.materialize_audiences();
        assert!(definition.fields[0].read_permitted(&roles(&["managers"])));
        assert!(!definition.fields[0].read_permitted(&roles(&["staff"])));
        assert!(definition.fields[0].export_permitted(&roles(&["managers"])));
        assert!(!definition.fields[0].export_permitted(&roles(&["directors"])));
        assert!(definition.fields[2].read_permitted(&roles(&["auditors"])));
        assert!(definition.fields[2].export_permitted(&roles(&["directors"])));
    }

    #[test]
    fn rejects_duplicate_and_overlong_read_and_export_audiences() {
        let mut definition = valid();
        definition.fields[0].read_audience = vec!["auditors".to_owned(), "auditors".to_owned()];
        assert_eq!(
            definition.validate(&approved()).unwrap_err().code,
            "MENU_DEFINITION_INVALID"
        );
        let mut definition = valid();
        definition.fields[0].export_audience = vec!["x".repeat(65)];
        assert_eq!(
            definition.validate(&approved()).unwrap_err().code,
            "MENU_DEFINITION_INVALID"
        );
        let mut definition = valid();
        definition.fields[0].read_audience = (0..9).map(|index| format!("role{index}")).collect();
        assert_eq!(
            definition.validate(&approved()).unwrap_err().code,
            "MENU_DEFINITION_INVALID"
        );
    }

    #[test]
    fn visible_values_split_read_export_and_money() {
        let mut definition = published();
        definition.fields[2].read_audience = vec!["auditors".to_owned()];
        definition.fields[2].export_audience = vec!["directors".to_owned()];
        definition.materialize_audiences();
        let stored: BTreeMap<String, Value> = [
            ("note".to_owned(), json!("Morning shift")),
            ("hours".to_owned(), json!(8)),
            ("amount".to_owned(), json!(1250)),
            ("bogus".to_owned(), json!(1)),
        ]
        .into_iter()
        .collect();
        let all: BTreeSet<String> = ["note", "hours", "amount"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        let manager = definition
            .visible_values(&approved(), &roles(&["managers"]), &all, true, false, &stored)
            .unwrap();
        assert_eq!(manager.len(), 2);
        assert!(manager.contains_key("note"));
        assert!(!manager.contains_key("amount"));
        let auditor = definition
            .visible_values(&approved(), &roles(&["auditors"]), &all, true, false, &stored)
            .unwrap();
        assert_eq!(auditor.len(), 2);
        assert_eq!(
            auditor.get("amount"),
            Some(&MenuSubmissionValue::Money(1250))
        );
        let no_money = definition
            .visible_values(&approved(), &roles(&["auditors"]), &all, false, false, &stored)
            .unwrap();
        assert!(!no_money.contains_key("amount"));
        assert_eq!(no_money.len(), 1);
        let director_export = definition
            .visible_values(&approved(), &roles(&["directors"]), &all, true, true, &stored)
            .unwrap();
        assert_eq!(director_export.len(), 2);
        assert!(director_export.contains_key("amount"));
        let staff_export = definition
            .visible_values(&approved(), &roles(&["staff"]), &all, true, true, &stored)
            .unwrap();
        assert_eq!(staff_export.len(), 1);
        assert!(staff_export.contains_key("hours"));
        let narrow: BTreeSet<String> = ["hours".to_owned()].into_iter().collect();
        let narrowed = definition
            .visible_values(&approved(), &roles(&["auditors"]), &narrow, true, false, &stored)
            .unwrap();
        assert_eq!(narrowed.len(), 1);
    }

    #[test]
    fn materialize_audiences_chains_read_then_export() {
        let mut definition = published();
        definition.fields[0].read_audience = vec!["auditors".to_owned()];
        definition.materialize_audiences();
        assert_eq!(definition.fields[0].read_audience, vec!["auditors".to_owned()]);
        assert_eq!(
            definition.fields[0].export_audience,
            vec!["auditors".to_owned()]
        );
        assert!(!definition.fields[0].export_permitted(&roles(&["staff"])));
        assert!(definition.fields[1].read_audience.is_empty());
        assert!(definition.fields[1].export_audience.is_empty());
        assert!(definition.fields[1].read_permitted(&roles(&[])));
        assert!(definition.fields[1].export_permitted(&roles(&[])));
    }

    #[test]
    fn visible_values_do_not_infer_read_from_write() {
        let definition = published();
        let stored: BTreeMap<String, Value> =
            [("note".to_owned(), json!("Morning shift"))]
                .into_iter()
                .collect();
        let all: BTreeSet<String> = ["note".to_owned()].into_iter().collect();
        let staff = definition
            .visible_values(&approved(), &roles(&["staff"]), &all, true, false, &stored)
            .unwrap();
        assert!(staff.contains_key("note"));
        let mut materialized = definition.clone();
        materialized.materialize_audiences();
        let staff = materialized
            .visible_values(&approved(), &roles(&["staff"]), &all, true, false, &stored)
            .unwrap();
        assert!(!staff.contains_key("note"));
        let managers = materialized
            .visible_values(
                &approved(),
                &roles(&["managers"]),
                &all,
                true,
                false,
                &stored,
            )
            .unwrap();
        assert!(managers.contains_key("note"));
    }

    #[test]
    fn direct_caller_fallback_until_materialized() {
        let mut definition = published();
        assert!(definition.fields[0].read_permitted(&roles(&["staff"])));
        assert!(definition.fields[0].export_permitted(&roles(&["staff"])));
        assert!(definition.fields[0].export_permitted(&roles(&[])));
        definition.fields[0].read_audience = vec!["auditors".to_owned()];
        assert!(!definition.fields[0].read_permitted(&roles(&["staff"])));
        assert!(definition.fields[0].export_permitted(&roles(&["staff"])));
        definition.materialize_audiences();
        assert_eq!(
            definition.fields[0].read_audience,
            vec!["auditors".to_owned()]
        );
        assert_eq!(
            definition.fields[0].export_audience,
            vec!["auditors".to_owned()]
        );
        assert!(!definition.fields[0].export_permitted(&roles(&["staff"])));
        assert!(!definition.fields[0].export_permitted(&roles(&["managers"])));
        assert!(definition.fields[0].export_permitted(&roles(&["auditors"])));
        let stored: BTreeMap<String, Value> = [("note".to_owned(), json!("Morning shift"))]
            .into_iter()
            .collect();
        let all: BTreeSet<String> = ["note".to_owned()].into_iter().collect();
        let mut fresh = published();
        let direct = fresh
            .visible_values(&approved(), &roles(&["staff"]), &all, true, true, &stored)
            .unwrap();
        assert!(direct.contains_key("note"));
        fresh.materialize_audiences();
        let materialized = fresh
            .visible_values(&approved(), &roles(&["staff"]), &all, true, true, &stored)
            .unwrap();
        assert!(!materialized.contains_key("note"));
    }

    #[test]
    fn form_fields_show_only_writable_fields_and_gate_defaults() {
        let mut definition = published();
        definition.fields[2].default = Some(json!(0));
        definition.fields[2].read_audience = vec!["auditors".to_owned()];
        let all: BTreeSet<String> = ["note", "hours", "amount"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        let staff = definition
            .form_fields(&approved(), &roles(&["staff"]), &all, true)
            .unwrap();
        let names: Vec<&str> = staff.iter().map(|field| field.name.as_str()).collect();
        assert_eq!(names, ["hours", "amount"]);
        assert!(staff[1].default.is_none());
        let auditor = definition
            .form_fields(&approved(), &roles(&["auditors"]), &all, true)
            .unwrap();
        assert_eq!(auditor[1].default, Some(json!(0)));
        let no_money = definition
            .form_fields(&approved(), &roles(&["auditors"]), &all, false)
            .unwrap();
        assert!(no_money[1].default.is_none());
    }

    fn registry() -> ApprovedFields {
        ApprovedFields::new(approved())
    }

    fn permitted() -> BTreeMap<String, MenuFieldKind> {
        BTreeMap::from([
            ("shift.note".to_owned(), MenuFieldKind::Text),
            ("shift.hours".to_owned(), MenuFieldKind::Number),
            ("shift.amount".to_owned(), MenuFieldKind::Money),
            ("shift.reviewed".to_owned(), MenuFieldKind::Boolean),
            ("shift.starts_on".to_owned(), MenuFieldKind::Date),
        ])
    }

    #[test]
    fn approved_registry_drops_core_malformed_and_duplicate_entries() {
        let registry = ApprovedFields::new([
            "shift.note".to_owned(),
            "shift.note".to_owned(),
            "core.shift.note".to_owned(),
            "shift.core.note".to_owned(),
            "Shift.note".to_owned(),
            "shift..note".to_owned(),
            "shift.note-".to_owned(),
            " shift.hours".to_owned(),
            "shift.hours".to_owned(),
        ]);
        assert_eq!(registry.len(), 2);
        assert!(registry.contains("shift.note"));
        assert!(registry.contains("shift.hours"));
        assert!(!registry.contains("core.shift.note"));
        assert!(!registry.contains("shift.core.note"));
        assert!(!registry.contains("shift.other"));
    }

    #[test]
    fn approved_registry_over_the_cap_fails_closed() {
        let fields: Vec<String> = (0..=MAX_APPROVED_FIELDS)
            .map(|index| format!("shift.f{index}"))
            .collect();
        let registry = ApprovedFields::new(fields);
        assert!(registry.is_empty());
        assert_eq!(
            valid().validate_approved(&registry).unwrap_err().code,
            "MENU_DEFINITION_UNAPPROVED_FIELD"
        );
        assert_eq!(
            valid()
                .validate_generated_draft(&registry, &permitted())
                .unwrap_err()
                .code,
            "MENU_DEFINITION_UNAPPROVED_FIELD"
        );
    }

    #[test]
    fn generated_draft_allows_registered_permitted_custom_fields() {
        let mut definition = valid();
        definition.fields[0].required = true;
        definition.fields[0].validation = Some(MenuFieldRule {
            min_length: Some(1),
            max_length: Some(200),
            min_value: None,
            max_value: None,
        });
        definition.fields[0].default = Some(json!("n/a"));
        definition.fields[0].audience = vec!["managers".to_owned()];
        definition.fields[0].read_audience = vec!["auditors".to_owned()];
        definition.fields[1].default = Some(json!(0));
        definition
            .validate_generated_draft(&registry(), &permitted())
            .unwrap();
        definition.validate_approved(&registry()).unwrap();
    }

    #[test]
    fn generated_draft_rejects_arbitrary_unpermitted_and_mismatched_fields() {
        let mut arbitrary = valid();
        arbitrary.fields[0].extension_field = "shift.other".to_owned();
        let mut wide_permitted = permitted();
        wide_permitted.insert("shift.other".to_owned(), MenuFieldKind::Text);
        assert_eq!(
            arbitrary
                .validate_generated_draft(&registry(), &wide_permitted)
                .unwrap_err()
                .code,
            "MENU_DEFINITION_UNAPPROVED_FIELD"
        );
        let wide_registry = ApprovedFields::new(
            approved()
                .into_iter()
                .chain(std::iter::once("shift.extra".to_owned())),
        );
        let mut unpermitted = valid();
        unpermitted.fields[0].extension_field = "shift.extra".to_owned();
        assert_eq!(
            unpermitted
                .validate_generated_draft(&wide_registry, &permitted())
                .unwrap_err()
                .code,
            "MENU_DEFINITION_UNAPPROVED_FIELD"
        );
        let mut mismatched = valid();
        mismatched.fields[1].kind = MenuFieldKind::Text;
        assert_eq!(
            mismatched
                .validate_generated_draft(&registry(), &permitted())
                .unwrap_err()
                .code,
            "MENU_DEFINITION_UNAPPROVED_FIELD"
        );
        let mut shrunk = permitted();
        shrunk.remove("shift.note");
        assert_eq!(
            valid()
                .validate_generated_draft(&registry(), &shrunk)
                .unwrap_err()
                .code,
            "MENU_DEFINITION_UNAPPROVED_FIELD"
        );
    }

    #[test]
    fn generated_draft_rejects_non_draft_states() {
        for state in [MenuDefinitionState::Published, MenuDefinitionState::Disabled] {
            let mut definition = valid();
            definition.state = state;
            assert_eq!(
                definition
                    .validate_generated_draft(&registry(), &permitted())
                    .unwrap_err()
                    .code,
                "MENU_DEFINITION_NOT_DRAFT"
            );
        }
    }

    #[test]
    fn core_segment_anywhere_in_a_field_binding_is_rejected() {
        for extension_field in ["shift.core.note", "shift.note.core"] {
            let mut definition = valid();
            definition.fields[0].extension_field = extension_field.to_owned();
            let mut approved = approved();
            approved.insert(extension_field.to_owned());
            assert_eq!(
                definition.validate(&approved).unwrap_err().code,
                "MENU_DEFINITION_CORE_BINDING",
                "{extension_field}"
            );
            assert_eq!(
                definition
                    .validate_generated_draft(
                        &ApprovedFields::new(approved.clone()),
                        &permitted(),
                    )
                    .unwrap_err()
                    .code,
                "MENU_DEFINITION_CORE_BINDING",
                "{extension_field}"
            );
        }
        let mut definition = valid();
        definition.storage.collection = "records.core".to_owned();
        assert_eq!(
            definition.validate(&approved()).unwrap_err().code,
            "MENU_DEFINITION_CORE_BINDING"
        );
        let mut definition = valid();
        definition.storage.collection = "ext_core_records".to_owned();
        definition.validate(&approved()).unwrap();
        definition
            .validate_generated_draft(&registry(), &permitted())
            .unwrap();
    }

    #[test]
    fn rejects_malformed_core_route_ids_through_normalization() {
        for id in [
            "core",
            "CORE",
            " Core ",
            "/core",
            "core/",
            "/core/shift",
            "core/shift",
            "core.shift",
            "core_shift",
            "core-shift",
            "core..shift",
            "core//shift",
            "..//core",
            "core.",
            ".core",
            "core_",
            "core-",
            "%63ore",
            "core%2fshift",
            "%2563ore",
            "ｃｏｒｅ",
            "core\\shift",
        ] {
            let mut definition = valid();
            definition.id = id.to_owned();
            assert_eq!(
                definition.validate(&approved()).unwrap_err().code,
                "MENU_DEFINITION_CORE_BINDING",
                "{id}"
            );
        }
        for id in ["score-board", "menu-core-shift"] {
            let mut definition = valid();
            definition.id = id.to_owned();
            definition.validate(&approved()).unwrap();
        }
    }

    #[test]
    fn rejects_deeply_and_entity_encoded_core_ids_through_normalization() {
        for id in [
            "%25252563ore",
            "%25252563%6f%72%65",
            "&#99;ore",
            "&#x63;ore",
            "&#X43;ore",
            "&Tab;core",
            "&sol;core",
            "%26%2399%3bore",
            "&#37;63ore",
            "&amp;#99;ore",
            "％63ore",
        ] {
            let mut definition = valid();
            definition.id = id.to_owned();
            assert_eq!(
                definition.validate(&approved()).unwrap_err().code,
                "MENU_DEFINITION_CORE_BINDING",
                "{id}"
            );
        }
        let mut definition = valid();
        definition.storage.collection = "records.&#99;ore_shift".to_owned();
        assert_eq!(
            definition.validate(&approved()).unwrap_err().code,
            "MENU_DEFINITION_CORE_BINDING"
        );
        let mut definition = valid();
        definition.fields[0].extension_field = "shift.%26%2399%3bore".to_owned();
        let mut approved = approved();
        approved.insert(definition.fields[0].extension_field.clone());
        assert_eq!(
            definition.validate(&approved).unwrap_err().code,
            "MENU_DEFINITION_CORE_BINDING"
        );
    }

    #[test]
    fn rejects_malformed_core_bindings_through_normalization() {
        for collection in [
            "records.core_shift",
            "records.core-shift",
            "records.CORE",
            "CORE_shift_records",
            " records.core ",
            "/records.core",
            "records.%63ore",
            "records.core_shift_records",
        ] {
            let mut definition = valid();
            definition.storage.collection = collection.to_owned();
            assert_eq!(
                definition.validate(&approved()).unwrap_err().code,
                "MENU_DEFINITION_CORE_BINDING",
                "{collection}"
            );
        }
        for extension_field in [
            "shift.core_note",
            "shift.core-note",
            "shift.CORE.note",
            "Shift.core.note",
            "shift/core/note",
            "shift%2ecore%2enote",
            "shift..core..note",
            "shift.core_shift",
        ] {
            let mut definition = valid();
            definition.fields[0].extension_field = extension_field.to_owned();
            let mut approved = approved();
            approved.insert(extension_field.to_owned());
            assert_eq!(
                definition.validate(&approved).unwrap_err().code,
                "MENU_DEFINITION_CORE_BINDING",
                "{extension_field}"
            );
        }
        assert!(ApprovedFields::new(["shift.core_note".to_owned()]).is_empty());
        assert!(ApprovedFields::new(["CORE.shift.note".to_owned()]).is_empty());
    }

    #[test]
    fn localized_labels_with_core_words_are_preserved() {
        let mut definition = valid();
        definition.title = "งานหลัก Core duties".to_owned();
        definition.fields[0].label = "Core หมายเหตุ".to_owned();
        definition.fields[1].label = "ｃｏｒｅ ชั่วโมง".to_owned();
        definition.fields[2].label = "Core/shift amount จำนวนเงิน".to_owned();
        definition.validate(&approved()).unwrap();
    }
}
