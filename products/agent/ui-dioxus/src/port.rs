use std::collections::BTreeSet;
use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::wire::{command_key, error_code, error_message, escape, valid_command_key};
use erpx_client::{Transport, TransportResponse};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const MAX_RESPONSE_BYTES: usize = 1_000_000;
pub const MAX_INSTRUCTION_CHARS: usize = 4000;
pub const MAX_SYNTHETIC_ROWS: i64 = 100;
pub const DEFAULT_SYNTHETIC_ROWS: i64 = 2;
pub const DECISIONS: [&str; 4] = [
    "pending",
    "publish-approved",
    "publish-denied",
    "sent-for-review",
];
pub const REVIEW_DECISIONS: [&str; 2] = ["publish-approved", "publish-denied"];
pub const FUNDINGS: [&str; 4] = ["erpx", "byok", "local", "simulation"];
const OUTCOMES: [&str; 3] = ["allowed", "requires-review", "denied"];
const GATE_REASONS: [&str; 9] = [
    "identity-mismatch",
    "high-impact",
    "publish-denied",
    "unknown-impact",
    "awaiting-decision",
    "missing-publish-permission",
    "missing-actor",
    "money-write-denied",
    "approved-to-publish",
];
const IMPACT_LEVELS: [&str; 4] = ["low", "medium", "high", "unknown"];
const IMPACT_REASONS: [&str; 23] = [
    "no-change",
    "title-changed",
    "field-label-changed",
    "field-order-changed",
    "field-added",
    "audience-widened",
    "audience-widened-to-universal",
    "core-storage-binding",
    "core-field-binding",
    "field-removed",
    "field-kind-changed",
    "money-field-changed",
    "field-required-changed",
    "field-validation-changed",
    "field-default-changed",
    "field-binding-changed",
    "audience-narrowed",
    "storage-changed",
    "menu-mismatch",
    "company-mismatch",
    "version-not-advancing",
    "malformed-definition",
    "initial-publication-no-baseline",
];
const ACCESS_ACTIONS: [&str; 3] = ["read", "write", "export"];
const FIELD_KINDS: [&str; 5] = ["text", "number", "money", "boolean", "date"];
const DEFINITION_STATES: [&str; 3] = ["draft", "published", "disabled"];
const MAX_ID_CHARS: usize = 180;
const MAX_TITLE_CHARS: usize = 200;
const MAX_LABEL_CHARS: usize = 120;
const MAX_NAME_CHARS: usize = 64;
const MAX_BINDING_CHARS: usize = 80;
const MAX_FIELDS: usize = 100;
const MAX_AUDIENCE: usize = 8;
const MAX_AUDIENCE_CHARS: usize = 64;
const MAX_SUBMISSION_ROWS: usize = 50;
const SAFE_INT: i64 = 9_007_199_254_740_991;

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
pub struct MenuField {
    pub name: String,
    pub label: String,
    pub kind: String,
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MenuStorage {
    pub collection: String,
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
    pub state: String,
    pub storage: MenuStorage,
    pub fields: Vec<MenuField>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MenuDraftProvenance {
    pub snapshot_id: String,
    pub funding: String,
    pub provider: String,
    pub model: String,
    pub feature: String,
    pub connection_id: Option<String>,
    pub revision: i64,
    pub settings_version: i64,
    pub source_version: i64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MenuDraftRecord {
    pub definition: MenuDefinition,
    pub provenance: MenuDraftProvenance,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GenerationRecord {
    pub draft: MenuDraftRecord,
    pub funding: String,
    pub provider: String,
    pub model: String,
    pub input_tokens: i64,
    pub output_tokens: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PublishGate {
    pub outcome: String,
    pub reason: String,
    pub decision: String,
    pub version_in_use: i64,
    pub has_publish_permission: bool,
    pub actor_id: Option<String>,
    pub published_version: i64,
    pub draft_version: i64,
    pub impact_level: String,
    pub reasons: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PendingReview {
    pub definition: MenuDefinition,
    pub gate: PublishGate,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SubmissionReceipt {
    pub menu_id: String,
    pub company_id: String,
    pub version: i64,
    pub collection: String,
    pub values: Value,
    pub extension_values: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SubmissionRow {
    pub id: i64,
    pub menu_id: String,
    pub company_id: String,
    pub version: i64,
    pub actor_id: String,
    pub values: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GenerateInput {
    pub source: Value,
    pub instruction: String,
    pub synthetic_row_count: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PublishInput {
    pub draft: Value,
    pub decision: String,
    pub version_in_use: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReviewInput {
    pub decision: String,
    pub version_in_use: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SubmissionInput {
    pub expected_version: i64,
    pub values: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PermissionImpactInput {
    pub definition: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AffectedField {
    pub name: String,
    pub sensitive: bool,
    pub added: bool,
    pub removed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PermissionImpactChange {
    pub field: String,
    pub action: String,
    pub sensitive: bool,
    pub tags: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PermissionImpact {
    pub menu_id: String,
    pub company_id: String,
    pub published_version: i64,
    pub draft_version: i64,
    pub impact_level: String,
    pub reasons: Vec<String>,
    pub affected_fields: Vec<AffectedField>,
    pub denied_by_change: Vec<PermissionImpactChange>,
    pub gained_by_change: Vec<PermissionImpactChange>,
    pub affected_records: i64,
    pub records_examined: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuEditorError {
    Unauthorized,
    Forbidden(String),
    NotFound,
    Conflict(String),
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for MenuEditorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MenuEditorError::Unauthorized => write!(f, "unauthorized"),
            MenuEditorError::Forbidden(message) => write!(f, "forbidden: {message}"),
            MenuEditorError::NotFound => write!(f, "not found"),
            MenuEditorError::Conflict(message) => write!(f, "conflict: {message}"),
            MenuEditorError::Unavailable(message) => write!(f, "unavailable: {message}"),
            MenuEditorError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for MenuEditorError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, MenuEditorError>> + Send + 'a>>;

fn unavailable(message: &str) -> MenuEditorError {
    MenuEditorError::Unavailable(message.to_owned())
}

pub trait MenuEditorPort: Send + Sync {
    fn generate<'a>(&'a self, _input: &'a GenerateInput) -> Fut<'a, GenerationRecord> {
        Box::pin(async move {
            Err(unavailable(
                "Menu generation is not available in this workspace.",
            ))
        })
    }

    fn publish_initial<'a>(&'a self, _input: &'a PublishInput) -> Fut<'a, PublishGate> {
        Box::pin(async move {
            Err(unavailable(
                "Menu publishing is not available in this workspace.",
            ))
        })
    }

    fn publish<'a>(&'a self, _input: &'a PublishInput) -> Fut<'a, PublishGate> {
        Box::pin(async move {
            Err(unavailable(
                "Menu publishing is not available in this workspace.",
            ))
        })
    }

    fn pending_review<'a>(&'a self, _menu_id: &'a str) -> Fut<'a, PendingReview> {
        Box::pin(async move {
            Err(unavailable(
                "Menu review is not available in this workspace.",
            ))
        })
    }

    fn review_decision<'a>(
        &'a self,
        _menu_id: &'a str,
        _input: &'a ReviewInput,
    ) -> Fut<'a, PublishGate> {
        Box::pin(async move {
            Err(unavailable(
                "Menu review is not available in this workspace.",
            ))
        })
    }

    fn permission_impact<'a>(
        &'a self,
        _menu_id: &'a str,
        _input: &'a PermissionImpactInput,
    ) -> Fut<'a, PermissionImpact> {
        Box::pin(async move {
            Err(unavailable(
                "Menu permission impact is not available in this workspace.",
            ))
        })
    }

    fn submit<'a>(
        &'a self,
        _menu_id: &'a str,
        _input: &'a SubmissionInput,
    ) -> Fut<'a, SubmissionReceipt> {
        Box::pin(async move {
            Err(unavailable(
                "Menu submissions are not available in this workspace.",
            ))
        })
    }

    fn list_submissions<'a>(
        &'a self,
        _menu_id: &'a str,
        _expected_version: i64,
    ) -> Fut<'a, Vec<SubmissionRow>> {
        Box::pin(async move {
            Err(unavailable(
                "Menu submissions are not available in this workspace.",
            ))
        })
    }
}

fn bounded(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
}

fn identifier(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_NAME_CHARS
        && value.as_bytes()[0].is_ascii_lowercase()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

fn binding(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_BINDING_CHARS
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

fn core_ref(value: &str) -> bool {
    value.split(['.', '_', '-']).next() == Some("core")
}

pub fn menu_id_ok(value: &str) -> bool {
    bounded(value, MAX_ID_CHARS)
}

fn slug_ok(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 128
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

fn default_matches(kind: &str, value: &Value) -> bool {
    match kind {
        "text" | "date" => value.is_string(),
        "number" | "money" => value.as_i64().is_some(),
        "boolean" => value.is_boolean(),
        _ => false,
    }
}

fn audience_ok(tags: &[String]) -> bool {
    if tags.len() > MAX_AUDIENCE {
        return false;
    }
    let mut seen = BTreeSet::new();
    tags.iter()
        .all(|tag| bounded(tag, MAX_AUDIENCE_CHARS) && seen.insert(tag.as_str()))
}

pub fn validate_definition(definition: &MenuDefinition) -> Result<(), MenuEditorError> {
    let invalid = |message: &str| MenuEditorError::Invalid(message.to_owned());
    if !bounded(&definition.id, MAX_ID_CHARS)
        || !bounded(&definition.company_id, MAX_ID_CHARS)
        || !bounded(&definition.title, MAX_TITLE_CHARS)
    {
        return Err(invalid(
            "Provide a supplementary menu id, Company scope, and title.",
        ));
    }
    if definition.version < 1 {
        return Err(invalid(
            "Provide a supplementary menu version of at least 1.",
        ));
    }
    if !DEFINITION_STATES.contains(&definition.state.as_str()) {
        return Err(invalid("Provide a valid menu state."));
    }
    if !binding(&definition.storage.collection) || core_ref(&definition.storage.collection) {
        return Err(invalid("Provide an extension collection name."));
    }
    if definition.fields.is_empty() || definition.fields.len() > MAX_FIELDS {
        return Err(invalid(
            "Provide between 1 and 100 supplementary menu fields.",
        ));
    }
    let mut names = BTreeSet::new();
    let mut bindings = BTreeSet::new();
    for field in &definition.fields {
        if !identifier(&field.name) || !names.insert(field.name.as_str()) {
            return Err(invalid(
                "Provide unique snake_case supplementary menu field names.",
            ));
        }
        if !bounded(&field.label, MAX_LABEL_CHARS) {
            return Err(invalid(
                "Provide a label for every supplementary menu field.",
            ));
        }
        if !FIELD_KINDS.contains(&field.kind.as_str()) {
            return Err(invalid(
                "Provide a supported supplementary menu field kind.",
            ));
        }
        if !binding(&field.extension_field)
            || core_ref(&field.extension_field)
            || !bindings.insert(field.extension_field.as_str())
        {
            return Err(invalid(
                "Provide a distinct extension field for every supplementary menu field.",
            ));
        }
        if !audience_ok(&field.audience)
            || !audience_ok(&field.read_audience)
            || !audience_ok(&field.export_audience)
        {
            return Err(invalid(
                "Provide at most eight unique bounded audience tags per supplementary menu field.",
            ));
        }
        if let Some(rule) = &field.validation {
            let values = [
                rule.min_length,
                rule.max_length,
                rule.min_value,
                rule.max_value,
            ];
            if values.iter().flatten().any(|value| *value < 0) {
                return Err(invalid(
                    "Provide valid supplementary menu field validation bounds.",
                ));
            }
            let inverted = rule
                .min_length
                .zip(rule.max_length)
                .is_some_and(|(min, max)| min > max)
                || rule
                    .min_value
                    .zip(rule.max_value)
                    .is_some_and(|(min, max)| min > max);
            if inverted {
                return Err(invalid(
                    "Provide valid supplementary menu field validation bounds.",
                ));
            }
        }
        if let Some(default) = &field.default {
            if !default_matches(&field.kind, default) {
                return Err(invalid(
                    "Provide a default value matching the supplementary menu field kind.",
                ));
            }
        }
    }
    Ok(())
}

fn definition_value(value: &Value) -> Option<MenuDefinition> {
    let mut definition: MenuDefinition = serde_json::from_value(value.clone()).ok()?;
    if definition.state.is_empty() {
        definition.state = "draft".to_owned();
    }
    Some(definition)
}

pub fn parse_definition(value: &Value) -> Result<MenuDefinition, MenuEditorError> {
    let definition = definition_value(value).ok_or_else(|| {
        MenuEditorError::Invalid(
            "Provide a declarative supplementary menu definition without executable content."
                .to_owned(),
        )
    })?;
    validate_definition(&definition)?;
    Ok(definition)
}

fn instruction_ok(instruction: &str) -> bool {
    !instruction.trim().is_empty() && instruction.chars().count() <= MAX_INSTRUCTION_CHARS
}

pub fn generate_body(input: &GenerateInput) -> Result<Value, MenuEditorError> {
    let invalid = |message: &str| MenuEditorError::Invalid(message.to_owned());
    let source = parse_definition(&input.source)?;
    if !instruction_ok(&input.instruction) {
        return Err(invalid(
            "Provide a bounded generation instruction of at most 4000 characters.",
        ));
    }
    if let Some(count) = input.synthetic_row_count {
        if !(0..=MAX_SYNTHETIC_ROWS).contains(&count) {
            return Err(invalid("Provide at most 100 synthetic rows."));
        }
    }
    let mut body = serde_json::json!({
        "source": serde_json::to_value(&source).map_err(|_| {
            MenuEditorError::Invalid("Provide a valid source menu definition.".to_owned())
        })?,
        "instruction": input.instruction.trim(),
    });
    if let Some(count) = input.synthetic_row_count {
        body["syntheticRowCount"] = Value::from(count);
    }
    Ok(body)
}

pub fn publish_body(input: &PublishInput, initial: bool) -> Result<Value, MenuEditorError> {
    let invalid = |message: &str| MenuEditorError::Invalid(message.to_owned());
    let draft = parse_definition(&input.draft)?;
    if !DECISIONS.contains(&input.decision.as_str()) {
        return Err(invalid("Provide a supported menu publish decision."));
    }
    let version = match input.version_in_use {
        Some(version) => Some(version),
        None if initial => None,
        None => return Err(invalid("Provide the menu version in use.")),
    };
    if version.is_some_and(|value| value < 0) {
        return Err(invalid("Provide a menu version in use of at least 0."));
    }
    let mut body = serde_json::json!({
        "draft": serde_json::to_value(&draft).map_err(|_| {
            MenuEditorError::Invalid("Provide a valid menu draft definition.".to_owned())
        })?,
        "decision": input.decision,
    });
    if let Some(version) = version {
        body["versionInUse"] = Value::from(version);
    }
    Ok(body)
}

pub fn review_body(input: &ReviewInput) -> Result<Value, MenuEditorError> {
    if !REVIEW_DECISIONS.contains(&input.decision.as_str()) {
        return Err(MenuEditorError::Invalid(
            "Provide a publish-approved or publish-denied review decision.".to_owned(),
        ));
    }
    if input.version_in_use < 0 {
        return Err(MenuEditorError::Invalid(
            "Provide a menu version in use of at least 0.".to_owned(),
        ));
    }
    Ok(serde_json::json!({
        "decision": input.decision,
        "versionInUse": input.version_in_use,
    }))
}

pub fn submission_body(input: &SubmissionInput) -> Result<Value, MenuEditorError> {
    let invalid = |message: &str| MenuEditorError::Invalid(message.to_owned());
    if input.expected_version < 1 {
        return Err(invalid("Provide the published supplementary menu version."));
    }
    let Some(object) = input.values.as_object() else {
        return Err(invalid("Provide supplementary menu submission values."));
    };
    if object.len() > MAX_FIELDS || object.keys().any(|name| !identifier(name)) {
        return Err(invalid(
            "Provide at most 100 snake_case supplementary menu submission fields.",
        ));
    }
    let mut values = serde_json::Map::new();
    for (name, value) in object {
        values.insert(name.clone(), value.clone());
    }
    Ok(serde_json::json!({
        "expectedVersion": input.expected_version,
        "values": Value::Object(values),
    }))
}

pub fn generate_key(body: &str) -> String {
    command_key("agent-menu-generate", &[body])
}

pub fn publish_key(initial: bool, body: &str) -> String {
    command_key(
        if initial {
            "agent-menu-publish-initial"
        } else {
            "agent-menu-publish"
        },
        &[body],
    )
}

pub fn review_key(menu_id: &str, body: &str) -> String {
    command_key("agent-menu-review-decision", &[menu_id, body])
}

pub fn submission_key(menu_id: &str, body: &str) -> String {
    command_key("agent-menu-submit", &[menu_id, body])
}

pub fn permission_impact_body(input: &PermissionImpactInput) -> Result<Value, MenuEditorError> {
    let definition = parse_definition(&input.definition)?;
    Ok(serde_json::json!({
        "definition": serde_json::to_value(&definition).map_err(|_| {
            MenuEditorError::Invalid("Provide a valid menu draft definition.".to_owned())
        })?,
    }))
}

pub fn permission_impact_key(menu_id: &str, body: &str) -> String {
    command_key("agent-menu-permission-impact", &[menu_id, body])
}

enum FetchError {
    Transport(String),
    Http {
        status: u16,
        code: Option<String>,
        message: String,
    },
    Invalid(String),
}

fn coded(code: &Option<String>, message: &str) -> String {
    match code {
        Some(code) => format!("{code}: {message}"),
        None => message.to_owned(),
    }
}

impl FetchError {
    fn into_error(self) -> MenuEditorError {
        match self {
            FetchError::Transport(message) => MenuEditorError::Unavailable(message),
            FetchError::Invalid(message) => MenuEditorError::Invalid(message),
            FetchError::Http {
                status,
                code,
                message,
            } => match status {
                401 => MenuEditorError::Unauthorized,
                403 => MenuEditorError::Forbidden(coded(&code, &message)),
                404 => MenuEditorError::NotFound,
                409 => MenuEditorError::Conflict(coded(&code, &message)),
                400 | 422 => MenuEditorError::Invalid(coded(&code, &message)),
                _ => MenuEditorError::Unavailable(message),
            },
        }
    }
}

fn malformed() -> MenuEditorError {
    unavailable("malformed row in menu editor response")
}

fn origin_of_base(base: &str) -> Option<String> {
    let (scheme, rest) = base.split_once("://")?;
    let mut scheme_chars = scheme.chars();
    if !scheme_chars
        .next()
        .is_some_and(|ch| ch.is_ascii_alphabetic())
    {
        return None;
    }
    if !scheme
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.'))
    {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    Some(format!("{scheme}://{authority}"))
}

pub struct HttpMenuEditorPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    transport: T,
}

impl<T: Transport> HttpMenuEditorPort<T> {
    pub fn new(
        base_url: impl Into<String>,
        holding_slug: impl Into<String>,
        headers: Vec<(String, String)>,
        transport: T,
    ) -> Self {
        Self {
            base: base_url.into().trim_end_matches('/').to_owned(),
            slug: holding_slug.into(),
            headers,
            transport,
        }
    }

    fn check_slug(&self) -> Result<(), MenuEditorError> {
        if slug_ok(&self.slug) {
            Ok(())
        } else {
            Err(MenuEditorError::Invalid("holding slug is required".into()))
        }
    }

    fn check_menu(&self, menu_id: &str) -> Result<(), MenuEditorError> {
        self.check_slug()?;
        if menu_id_ok(menu_id) {
            Ok(())
        } else {
            Err(MenuEditorError::Invalid("menu id is required".into()))
        }
    }

    fn url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/agent/supplementary-menus{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn send_headers(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = self
            .headers
            .iter()
            .filter(|(name, _)| {
                !name.eq_ignore_ascii_case("origin")
                    && !name.eq_ignore_ascii_case("content-type")
                    && !name.eq_ignore_ascii_case("idempotency-key")
                    && !name.to_ascii_lowercase().starts_with("x-erpx-context-")
            })
            .cloned()
            .collect();
        if let Some(origin) = origin_of_base(&self.base) {
            out.push(("origin".to_owned(), origin));
        }
        if !out
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("accept"))
        {
            out.push(("accept".to_owned(), "application/json".to_owned()));
        }
        out
    }

    fn bounded(reply: TransportResponse) -> Result<TransportResponse, MenuEditorError> {
        if reply.body.len() > MAX_RESPONSE_BYTES {
            return Err(unavailable("menu editor response is too large"));
        }
        Ok(reply)
    }

    fn fetch(
        &self,
        suffix: &str,
        key: Option<&str>,
        body: Option<&str>,
    ) -> Result<TransportResponse, MenuEditorError> {
        self.check_slug()?;
        let mut headers = self.send_headers();
        let reply = match body {
            Some(body) => {
                let key = key.ok_or_else(|| {
                    MenuEditorError::Invalid("a valid request key is required".into())
                })?;
                if !valid_command_key(key) {
                    return Err(MenuEditorError::Invalid(
                        "a valid request key is required".into(),
                    ));
                }
                headers.push(("content-type".to_owned(), "application/json".to_owned()));
                headers.push(("idempotency-key".to_owned(), key.to_owned()));
                self.transport
                    .post(&self.url(suffix), &headers, body)
                    .map_err(FetchError::Transport)
            }
            None => self
                .transport
                .get(&self.url(suffix), &headers)
                .map_err(FetchError::Transport),
        };
        let reply = Self::bounded(reply.map_err(FetchError::into_error)?)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let status = reply.status;
        Err(FetchError::Http {
            status,
            code: error_code(&reply.body),
            message: error_message(&reply.body).unwrap_or_else(|| format!("http {status}")),
        }
        .into_error())
    }
}

fn data_of(body: &str) -> Result<Value, MenuEditorError> {
    let root: Value = serde_json::from_str(body).map_err(|_| malformed())?;
    let data = root.get("data").ok_or_else(malformed)?;
    if !data.is_object() {
        return Err(malformed());
    }
    Ok(data.clone())
}

fn text_of(row: &Value, key: &str) -> Option<String> {
    row.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn int_of(row: &Value, key: &str) -> Option<i64> {
    row.get(key).and_then(Value::as_i64)
}

fn safe_int(row: &Value, key: &str) -> Option<i64> {
    int_of(row, key).filter(|value| (0..=SAFE_INT).contains(value))
}

fn response_definition(row: &Value) -> Result<MenuDefinition, MenuEditorError> {
    let definition = definition_value(row).ok_or_else(malformed)?;
    validate_definition(&definition).map_err(|_| malformed())?;
    Ok(definition)
}

fn generation_of(
    data: &Value,
    source: &MenuDefinition,
) -> Result<GenerationRecord, MenuEditorError> {
    let draft_value = data.get("draft").ok_or_else(malformed)?;
    let draft: MenuDraftRecord =
        serde_json::from_value(draft_value.clone()).map_err(|_| malformed())?;
    let definition = draft.definition.clone();
    validate_definition(&definition).map_err(|_| malformed())?;
    if definition.id != source.id || definition.company_id != source.company_id {
        return Err(malformed());
    }
    let provenance = &draft.provenance;
    if !FUNDINGS.contains(&provenance.funding.as_str())
        || !bounded(&provenance.provider, MAX_ID_CHARS)
        || !bounded(&provenance.model, MAX_ID_CHARS)
        || !bounded(&provenance.feature, MAX_ID_CHARS)
        || provenance.source_version < 1
    {
        return Err(malformed());
    }
    let funding = text_of(data, "funding").ok_or_else(malformed)?;
    let provider = text_of(data, "provider").ok_or_else(malformed)?;
    let model = text_of(data, "model").ok_or_else(malformed)?;
    if funding != provenance.funding || provider != provenance.provider || model != provenance.model
    {
        return Err(malformed());
    }
    let input_tokens = safe_int(data, "inputTokens").ok_or_else(malformed)?;
    let output_tokens = safe_int(data, "outputTokens").ok_or_else(malformed)?;
    Ok(GenerationRecord {
        draft,
        funding,
        provider,
        model,
        input_tokens,
        output_tokens,
    })
}

fn gate_of(data: &Value) -> Result<PublishGate, MenuEditorError> {
    let outcome = text_of(data, "outcome").ok_or_else(malformed)?;
    let reason = text_of(data, "reason").ok_or_else(malformed)?;
    let decision = text_of(data, "decision").ok_or_else(malformed)?;
    if !OUTCOMES.contains(&outcome.as_str())
        || !GATE_REASONS.contains(&reason.as_str())
        || !DECISIONS.contains(&decision.as_str())
    {
        return Err(malformed());
    }
    let version_in_use = safe_int(data, "versionInUse").ok_or_else(malformed)?;
    let has_publish_permission = data
        .get("hasPublishPermission")
        .and_then(Value::as_bool)
        .ok_or_else(malformed)?;
    let actor_id = match data.get("actorId") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) => Some(value.clone()),
        Some(_) => return Err(malformed()),
    };
    let assessment = data.get("assessment").ok_or_else(malformed)?;
    let published_version = safe_int(assessment, "publishedVersion").ok_or_else(malformed)?;
    let draft_version = safe_int(assessment, "draftVersion").ok_or_else(malformed)?;
    if draft_version < 1 {
        return Err(malformed());
    }
    let impact = assessment.get("impact").ok_or_else(malformed)?;
    let impact_level = text_of(impact, "level").ok_or_else(malformed)?;
    if !IMPACT_LEVELS.contains(&impact_level.as_str()) {
        return Err(malformed());
    }
    let reason_rows = impact
        .get("reasons")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if reason_rows.len() > IMPACT_REASONS.len() {
        return Err(malformed());
    }
    let mut reasons = Vec::new();
    for row in reason_rows {
        let reason = row.as_str().ok_or_else(malformed)?;
        if !IMPACT_REASONS.contains(&reason) {
            return Err(malformed());
        }
        reasons.push(reason.to_owned());
    }
    Ok(PublishGate {
        outcome,
        reason,
        decision,
        version_in_use,
        has_publish_permission,
        actor_id,
        published_version,
        draft_version,
        impact_level,
        reasons,
    })
}

fn pending_of(data: &Value, menu_id: &str) -> Result<PendingReview, MenuEditorError> {
    let definition_row = data.get("definition").ok_or_else(malformed)?;
    let definition = response_definition(definition_row)?;
    if definition.id != menu_id {
        return Err(malformed());
    }
    let gate_row = data.get("gate").ok_or_else(malformed)?;
    let gate = gate_of(gate_row)?;
    Ok(PendingReview { definition, gate })
}

fn receipt_of(
    data: &Value,
    menu_id: &str,
    expected_version: i64,
) -> Result<SubmissionReceipt, MenuEditorError> {
    let got_menu = text_of(data, "menuId").ok_or_else(malformed)?;
    let company_id = text_of(data, "companyId").ok_or_else(malformed)?;
    let collection = text_of(data, "collection").ok_or_else(malformed)?;
    let version = int_of(data, "version").ok_or_else(malformed)?;
    let values = data.get("values").cloned().ok_or_else(malformed)?;
    let extension_values = data.get("extensionValues").cloned().ok_or_else(malformed)?;
    let values_ok = values
        .as_object()
        .is_some_and(|row| row.len() <= MAX_FIELDS);
    let extension_ok = extension_values
        .as_object()
        .is_some_and(|row| row.len() <= MAX_FIELDS);
    if got_menu != menu_id
        || version != expected_version
        || !bounded(&company_id, MAX_ID_CHARS)
        || !binding(&collection)
        || !values_ok
        || !extension_ok
    {
        return Err(malformed());
    }
    Ok(SubmissionReceipt {
        menu_id: got_menu,
        company_id,
        version,
        collection,
        values,
        extension_values,
    })
}

fn submission_rows_of(
    data: &Value,
    menu_id: &str,
    expected_version: i64,
) -> Result<Vec<SubmissionRow>, MenuEditorError> {
    let rows = data
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if rows.len() > MAX_SUBMISSION_ROWS {
        return Err(malformed());
    }
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for row in rows {
        let id = int_of(row, "id").ok_or_else(malformed)?;
        let got_menu = text_of(row, "menuId").ok_or_else(malformed)?;
        let company_id = text_of(row, "companyId").ok_or_else(malformed)?;
        let version = int_of(row, "version").ok_or_else(malformed)?;
        let actor_id = text_of(row, "actorId").ok_or_else(malformed)?;
        let values = row.get("values").cloned().ok_or_else(malformed)?;
        let values_ok = values
            .as_object()
            .is_some_and(|map| map.len() <= MAX_FIELDS);
        if got_menu != menu_id
            || version != expected_version
            || !bounded(&company_id, MAX_ID_CHARS)
            || actor_id.trim().is_empty()
            || !values_ok
            || !seen.insert(id)
        {
            return Err(malformed());
        }
        out.push(SubmissionRow {
            id,
            menu_id: got_menu,
            company_id,
            version,
            actor_id,
            values,
        });
    }
    Ok(out)
}

fn impact_of(data: &Value, menu_id: &str) -> Result<PermissionImpact, MenuEditorError> {
    let got_menu = text_of(data, "menuId").ok_or_else(malformed)?;
    let company_id = text_of(data, "companyId").ok_or_else(malformed)?;
    if got_menu != menu_id || !bounded(&company_id, MAX_ID_CHARS) {
        return Err(malformed());
    }
    let assessment = data.get("assessment").ok_or_else(malformed)?;
    if text_of(assessment, "menuId").as_deref() != Some(menu_id)
        || text_of(assessment, "companyId") != Some(company_id.clone())
    {
        return Err(malformed());
    }
    let published_version = safe_int(assessment, "publishedVersion").ok_or_else(malformed)?;
    let draft_version = safe_int(assessment, "draftVersion").ok_or_else(malformed)?;
    if draft_version < 1 {
        return Err(malformed());
    }
    let impact = assessment.get("impact").ok_or_else(malformed)?;
    let impact_level = text_of(impact, "level").ok_or_else(malformed)?;
    if !IMPACT_LEVELS.contains(&impact_level.as_str()) {
        return Err(malformed());
    }
    let reason_rows = impact
        .get("reasons")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if reason_rows.len() > IMPACT_REASONS.len() {
        return Err(malformed());
    }
    let mut reasons = Vec::new();
    for row in reason_rows {
        let reason = row.as_str().ok_or_else(malformed)?;
        if !IMPACT_REASONS.contains(&reason) {
            return Err(malformed());
        }
        reasons.push(reason.to_owned());
    }
    let field_rows = data
        .get("affectedFields")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if field_rows.len() > 200 {
        return Err(malformed());
    }
    let mut affected_fields = Vec::new();
    let mut seen = BTreeSet::new();
    for row in field_rows {
        let name = text_of(row, "name").ok_or_else(malformed)?;
        let sensitive = row
            .get("sensitive")
            .and_then(Value::as_bool)
            .ok_or_else(malformed)?;
        let added = row
            .get("added")
            .and_then(Value::as_bool)
            .ok_or_else(malformed)?;
        let removed = row
            .get("removed")
            .and_then(Value::as_bool)
            .ok_or_else(malformed)?;
        if !bounded(&name, MAX_NAME_CHARS) || !seen.insert(name.clone()) {
            return Err(malformed());
        }
        affected_fields.push(AffectedField {
            name,
            sensitive,
            added,
            removed,
        });
    }
    let changes_of = |key: &str| -> Result<Vec<PermissionImpactChange>, MenuEditorError> {
        let rows = data
            .get(key)
            .and_then(Value::as_array)
            .ok_or_else(malformed)?;
        if rows.len() > 600 {
            return Err(malformed());
        }
        let mut out = Vec::new();
        for row in rows {
            let field = text_of(row, "field").ok_or_else(malformed)?;
            let action = text_of(row, "action").ok_or_else(malformed)?;
            let sensitive = row
                .get("sensitive")
                .and_then(Value::as_bool)
                .ok_or_else(malformed)?;
            let tag_rows = row
                .get("tags")
                .and_then(Value::as_array)
                .ok_or_else(malformed)?;
            if !bounded(&field, MAX_NAME_CHARS)
                || !ACCESS_ACTIONS.contains(&action.as_str())
                || tag_rows.len() > 64
            {
                return Err(malformed());
            }
            let mut tags = Vec::new();
            for tag in tag_rows {
                let tag = tag.as_str().ok_or_else(malformed)?;
                if !bounded(tag, MAX_AUDIENCE_CHARS) {
                    return Err(malformed());
                }
                tags.push(tag.to_owned());
            }
            out.push(PermissionImpactChange {
                field,
                action,
                sensitive,
                tags,
            });
        }
        Ok(out)
    };
    let denied_by_change = changes_of("deniedByChange")?;
    let gained_by_change = changes_of("gainedByChange")?;
    let affected_records = safe_int(data, "affectedRecords").ok_or_else(malformed)?;
    let records_examined = safe_int(data, "recordsExamined").ok_or_else(malformed)?;
    if affected_records > records_examined {
        return Err(malformed());
    }
    Ok(PermissionImpact {
        menu_id: got_menu,
        company_id,
        published_version,
        draft_version,
        impact_level,
        reasons,
        affected_fields,
        denied_by_change,
        gained_by_change,
        affected_records,
        records_examined,
    })
}

impl<T: Transport + Send + Sync> MenuEditorPort for HttpMenuEditorPort<T> {
    fn generate<'a>(&'a self, input: &'a GenerateInput) -> Fut<'a, GenerationRecord> {
        Box::pin(async move {
            self.check_slug()?;
            let source = parse_definition(&input.source)?;
            let body = generate_body(input)?.to_string();
            let key = generate_key(&body);
            let reply = self.fetch("/generate", Some(&key), Some(&body))?;
            let data = data_of(&reply.body)?;
            generation_of(&data, &source)
        })
    }

    fn publish_initial<'a>(&'a self, input: &'a PublishInput) -> Fut<'a, PublishGate> {
        Box::pin(async move {
            self.check_slug()?;
            let body = publish_body(input, true)?.to_string();
            let key = publish_key(true, &body);
            let reply = self.fetch("/publish-initial", Some(&key), Some(&body))?;
            let data = data_of(&reply.body)?;
            gate_of(&data)
        })
    }

    fn publish<'a>(&'a self, input: &'a PublishInput) -> Fut<'a, PublishGate> {
        Box::pin(async move {
            self.check_slug()?;
            let body = publish_body(input, false)?.to_string();
            let key = publish_key(false, &body);
            let reply = self.fetch("/publish", Some(&key), Some(&body))?;
            let data = data_of(&reply.body)?;
            gate_of(&data)
        })
    }

    fn pending_review<'a>(&'a self, menu_id: &'a str) -> Fut<'a, PendingReview> {
        Box::pin(async move {
            self.check_menu(menu_id)?;
            let suffix = format!("/{}/pending-review", escape(menu_id));
            let reply = self.fetch(&suffix, None, None)?;
            let data = data_of(&reply.body)?;
            pending_of(&data, menu_id)
        })
    }

    fn review_decision<'a>(
        &'a self,
        menu_id: &'a str,
        input: &'a ReviewInput,
    ) -> Fut<'a, PublishGate> {
        Box::pin(async move {
            self.check_menu(menu_id)?;
            let body = review_body(input)?.to_string();
            let key = review_key(menu_id, &body);
            let suffix = format!("/{}/pending-review/decisions", escape(menu_id));
            let reply = self.fetch(&suffix, Some(&key), Some(&body))?;
            let data = data_of(&reply.body)?;
            gate_of(&data)
        })
    }

    fn permission_impact<'a>(
        &'a self,
        menu_id: &'a str,
        input: &'a PermissionImpactInput,
    ) -> Fut<'a, PermissionImpact> {
        Box::pin(async move {
            self.check_menu(menu_id)?;
            let body = permission_impact_body(input)?.to_string();
            let key = permission_impact_key(menu_id, &body);
            let suffix = format!("/{}/permission-impact", escape(menu_id));
            let reply = self.fetch(&suffix, Some(&key), Some(&body))?;
            let data = data_of(&reply.body)?;
            impact_of(&data, menu_id)
        })
    }

    fn submit<'a>(
        &'a self,
        menu_id: &'a str,
        input: &'a SubmissionInput,
    ) -> Fut<'a, SubmissionReceipt> {
        Box::pin(async move {
            self.check_menu(menu_id)?;
            let body = submission_body(input)?.to_string();
            let key = submission_key(menu_id, &body);
            let suffix = format!("/{}/submissions", escape(menu_id));
            let reply = self.fetch(&suffix, Some(&key), Some(&body))?;
            let data = data_of(&reply.body)?;
            receipt_of(&data, menu_id, input.expected_version)
        })
    }

    fn list_submissions<'a>(
        &'a self,
        menu_id: &'a str,
        expected_version: i64,
    ) -> Fut<'a, Vec<SubmissionRow>> {
        Box::pin(async move {
            self.check_menu(menu_id)?;
            if expected_version < 1 {
                return Err(MenuEditorError::Invalid(
                    "Provide the published supplementary menu version.".to_owned(),
                ));
            }
            let suffix = format!(
                "/{}/submissions?version={}",
                escape(menu_id),
                expected_version
            );
            let reply = self.fetch(&suffix, None, None)?;
            let data = data_of(&reply.body)?;
            submission_rows_of(&data, menu_id, expected_version)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_client::wire::valid_command_key;
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};
    use std::task::{Context as TaskContext, Poll, Waker};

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
    struct Stub {
        calls: Arc<Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
        replies: Arc<Mutex<VecDeque<TransportResponse>>>,
    }

    impl Stub {
        fn new(replies: Vec<TransportResponse>) -> Self {
            Self {
                calls: Arc::new(Mutex::new(Vec::new())),
                replies: Arc::new(Mutex::new(replies.into_iter().collect())),
            }
        }

        fn next(
            &self,
            method: &str,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.calls.lock().expect("calls lock").push((
                method.to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            self.replies
                .lock()
                .expect("replies lock")
                .pop_front()
                .ok_or_else(|| "no stub reply".to_owned())
        }
    }

    impl Transport for Stub {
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
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.next("PATCH", url, headers, body)
        }
    }

    fn reply(status: u16, body: &str) -> TransportResponse {
        TransportResponse {
            status,
            body: body.to_owned(),
        }
    }

    fn source() -> Value {
        serde_json::json!({
            "id": "shift-record",
            "companyId": "company",
            "title": "Shift record",
            "version": 2,
            "state": "draft",
            "storage": {"collection": "ext_shift_records"},
            "fields": [
                {"name": "note", "label": "Note", "kind": "text", "required": true, "extensionField": "shift.note"},
                {"name": "hours", "label": "Hours", "kind": "number", "required": false, "extensionField": "shift.hours"}
            ]
        })
    }

    fn keys_of(body: &Value) -> BTreeSet<String> {
        body.as_object()
            .expect("body object")
            .keys()
            .cloned()
            .collect()
    }

    fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(seen, _)| seen.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    #[test]
    fn generate_body_is_closed_and_trims_instruction() {
        let omitted = generate_body(&GenerateInput {
            source: source(),
            instruction: "  Draft a shift record menu  ".to_owned(),
            synthetic_row_count: None,
        })
        .expect("generate body");
        assert_eq!(
            keys_of(&omitted),
            BTreeSet::from(["instruction".to_owned(), "source".to_owned()])
        );
        assert_eq!(omitted["instruction"], "Draft a shift record menu");
        let counted = generate_body(&GenerateInput {
            source: source(),
            instruction: "Draft".to_owned(),
            synthetic_row_count: Some(5),
        })
        .expect("generate body with count");
        assert_eq!(
            keys_of(&counted),
            BTreeSet::from([
                "instruction".to_owned(),
                "source".to_owned(),
                "syntheticRowCount".to_owned()
            ])
        );
        assert_eq!(counted["syntheticRowCount"], 5);
        for claim in ["actorId", "companyId", "hasPublishPermission", "funding"] {
            assert!(omitted.get(claim).is_none(), "closed body leaked {claim}");
        }
    }

    #[test]
    fn generate_body_rejects_blank_instruction_and_count_overflow() {
        for instruction in ["", "   "] {
            let error = generate_body(&GenerateInput {
                source: source(),
                instruction: instruction.to_owned(),
                synthetic_row_count: None,
            })
            .expect_err("blank instruction rejected");
            assert!(matches!(error, MenuEditorError::Invalid(_)));
        }
        let long = "x".repeat(MAX_INSTRUCTION_CHARS + 1);
        assert!(
            generate_body(&GenerateInput {
                source: source(),
                instruction: long,
                synthetic_row_count: None,
            })
            .is_err()
        );
        for count in [-1, MAX_SYNTHETIC_ROWS + 1] {
            assert!(
                generate_body(&GenerateInput {
                    source: source(),
                    instruction: "Draft".to_owned(),
                    synthetic_row_count: Some(count),
                })
                .is_err()
            );
        }
        for count in [0, MAX_SYNTHETIC_ROWS] {
            assert!(
                generate_body(&GenerateInput {
                    source: source(),
                    instruction: "Draft".to_owned(),
                    synthetic_row_count: Some(count),
                })
                .is_ok()
            );
        }
    }

    #[test]
    fn publish_and_review_bodies_are_closed() {
        let initial = publish_body(
            &PublishInput {
                draft: source(),
                decision: "publish-approved".to_owned(),
                version_in_use: None,
            },
            true,
        )
        .expect("initial body");
        assert_eq!(
            keys_of(&initial),
            BTreeSet::from(["decision".to_owned(), "draft".to_owned()])
        );
        assert!(
            publish_body(
                &PublishInput {
                    draft: source(),
                    decision: "publish-approved".to_owned(),
                    version_in_use: None,
                },
                false,
            )
            .is_err()
        );
        let publish = publish_body(
            &PublishInput {
                draft: source(),
                decision: "sent-for-review".to_owned(),
                version_in_use: Some(2),
            },
            false,
        )
        .expect("publish body");
        assert_eq!(
            keys_of(&publish),
            BTreeSet::from([
                "decision".to_owned(),
                "draft".to_owned(),
                "versionInUse".to_owned()
            ])
        );
        assert_eq!(publish["versionInUse"], 2);
        assert!(
            publish_body(
                &PublishInput {
                    draft: source(),
                    decision: "approved".to_owned(),
                    version_in_use: Some(2),
                },
                false,
            )
            .is_err()
        );
        assert!(
            publish_body(
                &PublishInput {
                    draft: source(),
                    decision: "pending".to_owned(),
                    version_in_use: Some(-1),
                },
                false,
            )
            .is_err()
        );
        let review = review_body(&ReviewInput {
            decision: "publish-denied".to_owned(),
            version_in_use: 2,
        })
        .expect("review body");
        assert_eq!(
            keys_of(&review),
            BTreeSet::from(["decision".to_owned(), "versionInUse".to_owned()])
        );
        for decision in ["pending", "sent-for-review"] {
            assert!(
                review_body(&ReviewInput {
                    decision: decision.to_owned(),
                    version_in_use: 2,
                })
                .is_err()
            );
        }
    }

    #[test]
    fn submission_body_is_closed_and_bounded() {
        let body = submission_body(&SubmissionInput {
            expected_version: 2,
            values: serde_json::json!({"note": "done", "hours": 4}),
        })
        .expect("submission body");
        assert_eq!(
            keys_of(&body),
            BTreeSet::from(["expectedVersion".to_owned(), "values".to_owned()])
        );
        assert_eq!(body["expectedVersion"], 2);
        assert!(
            submission_body(&SubmissionInput {
                expected_version: 0,
                values: serde_json::json!({"note": "done"}),
            })
            .is_err()
        );
        assert!(
            submission_body(&SubmissionInput {
                expected_version: 2,
                values: serde_json::json!({"Bad Name": "done"}),
            })
            .is_err()
        );
        assert!(
            submission_body(&SubmissionInput {
                expected_version: 2,
                values: serde_json::json!(["note"]),
            })
            .is_err()
        );
    }

    #[test]
    fn keys_hold_across_retry_and_separate_bodies() {
        let body = generate_body(&GenerateInput {
            source: source(),
            instruction: "Draft".to_owned(),
            synthetic_row_count: Some(2),
        })
        .expect("body")
        .to_string();
        let first = generate_key(&body);
        assert_eq!(first, generate_key(&body));
        assert!(valid_command_key(&first));
        let other = generate_body(&GenerateInput {
            source: source(),
            instruction: "Draft a different menu".to_owned(),
            synthetic_row_count: Some(2),
        })
        .expect("other body")
        .to_string();
        assert_ne!(first, generate_key(&other));
        assert_eq!(publish_key(true, &body), publish_key(true, &body));
        assert_ne!(publish_key(true, &body), publish_key(false, &body));
        assert_eq!(
            review_key("shift-record", &body),
            review_key("shift-record", &body)
        );
        assert_ne!(
            review_key("shift-record", &body),
            review_key("other-menu", &body)
        );
        assert_eq!(
            submission_key("shift-record", &body),
            submission_key("shift-record", &body)
        );
    }

    fn generation_reply() -> String {
        r#"{"data":{"draft":{"definition":{"id":"shift-record","companyId":"company","title":"Shift record","version":2,"state":"draft","storage":{"collection":"ext_shift_records"},"fields":[{"name":"note","label":"Note","kind":"text","required":true,"extensionField":"shift.note"},{"name":"hours","label":"Hours","kind":"number","required":false,"extensionField":"shift.hours"}]},"provenance":{"snapshotId":"snap-1","funding":"byok","provider":"prov","model":"m1","feature":"menu-generation","connectionId":null,"revision":3,"settingsVersion":1,"sourceVersion":2}},"funding":"byok","provider":"prov","model":"m1","inputTokens":120,"outputTokens":45}}"#
            .to_owned()
    }

    fn gate_reply() -> String {
        r#"{"data":{"assessment":{"menuId":"shift-record","companyId":"company","publishedVersion":2,"draftVersion":3,"impact":{"level":"medium","reasons":["field-added"]},"contentHash":"abc"},"decision":"publish-approved","actorId":"actor-1","hasPublishPermission":true,"versionInUse":2,"outcome":"allowed","reason":"approved-to-publish"}}"#
            .to_owned()
    }

    #[test]
    fn generate_posts_origin_key_and_checks_receipt() {
        let stub = Stub::new(vec![reply(200, &generation_reply())]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let record = run(port.generate(&GenerateInput {
            source: source(),
            instruction: "Draft".to_owned(),
            synthetic_row_count: Some(2),
        }))
        .expect("generation record");
        assert_eq!(record.funding, "byok");
        assert_eq!(record.provider, "prov");
        assert_eq!(record.model, "m1");
        assert_eq!(record.input_tokens, 120);
        assert_eq!(record.output_tokens, 45);
        assert_eq!(record.draft.definition.id, "shift-record");
        assert_eq!(record.draft.definition.fields.len(), 2);
        assert_eq!(record.draft.provenance.source_version, 2);
        let calls = seen.calls.lock().expect("calls");
        assert_eq!(calls.len(), 1);
        let (method, url, headers, body) = &calls[0];
        assert_eq!(method, "POST");
        assert_eq!(
            url,
            "http://127.0.0.1:4100/api/v1/holdings/acme/agent/supplementary-menus/generate"
        );
        assert_eq!(header(headers, "origin"), Some("http://127.0.0.1:4100"));
        assert_eq!(
            header(headers, "idempotency-key"),
            Some(generate_key(body).as_str())
        );
        assert!(valid_command_key(
            header(headers, "idempotency-key").expect("key")
        ));
    }

    #[test]
    fn send_headers_strip_context_claims_but_keep_selector_cookie_and_derived_origin() {
        let stub = Stub::new(vec![reply(200, &generation_reply())]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("x-erpx-context-company".to_owned(), "forged".to_owned()),
                ("X-ERPX-Context-Actor".to_owned(), "forged".to_owned()),
                (
                    "x-erpx-requested-company".to_owned(),
                    "co-acme".to_owned(),
                ),
                ("cookie".to_owned(), "session=1".to_owned()),
                ("origin".to_owned(), "https://evil.example".to_owned()),
            ],
            stub,
        );
        run(port.generate(&GenerateInput {
            source: source(),
            instruction: "Draft".to_owned(),
            synthetic_row_count: None,
        }))
        .expect("generation record");
        let calls = seen.calls.lock().expect("calls");
        let headers = &calls[0].2;
        assert!(headers
            .iter()
            .all(|(name, _)| !name.to_ascii_lowercase().starts_with("x-erpx-context-")));
        assert_eq!(header(headers, "x-erpx-requested-company"), Some("co-acme"));
        assert_eq!(header(headers, "cookie"), Some("session=1"));
        assert_eq!(header(headers, "origin"), Some("http://127.0.0.1:4100"));
    }

    #[test]
    fn generate_denial_surfaces_permission_code() {
        let denied = r#"{"error":{"code":"MENU_GENERATION_PUBLISH_PERMISSION_REQUIRED","message":"Generating a supplementary menu draft requires menu publish permission."}}"#;
        let stub = Stub::new(vec![reply(403, denied)]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let error = run(port.generate(&GenerateInput {
            source: source(),
            instruction: "Draft".to_owned(),
            synthetic_row_count: None,
        }))
        .expect_err("denial");
        assert!(matches!(error, MenuEditorError::Forbidden(_)), "{error:?}");
        assert!(
            error
                .to_string()
                .contains("MENU_GENERATION_PUBLISH_PERMISSION_REQUIRED")
        );
        assert!(
            error
                .to_string()
                .contains("requires menu publish permission")
        );
    }

    #[test]
    fn publish_gate_parsed_and_unknown_outcome_rejected() {
        let stub = Stub::new(vec![reply(200, &gate_reply())]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let gate = run(port.publish(&PublishInput {
            draft: source(),
            decision: "publish-approved".to_owned(),
            version_in_use: Some(2),
        }))
        .expect("gate");
        assert_eq!(gate.outcome, "allowed");
        assert_eq!(gate.reason, "approved-to-publish");
        assert_eq!(gate.published_version, 2);
        assert_eq!(gate.draft_version, 3);
        assert_eq!(gate.reasons, vec!["field-added".to_owned()]);
        let calls = seen.calls.lock().expect("calls");
        assert!(calls[0].1.ends_with("/agent/supplementary-menus/publish"));
        assert_eq!(header(&calls[0].2, "origin"), Some("http://127.0.0.1:4100"));
        drop(calls);
        let bogus = gate_reply().replace("\"allowed\"", "\"published\"");
        let stub = Stub::new(vec![reply(200, &bogus)]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let error = run(port.publish(&PublishInput {
            draft: source(),
            decision: "publish-approved".to_owned(),
            version_in_use: Some(2),
        }))
        .expect_err("unknown outcome");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
    }

    #[test]
    fn publish_gate_parses_money_write_denied_reason() {
        let body = gate_reply()
            .replace("\"allowed\"", "\"denied\"")
            .replace("\"approved-to-publish\"", "\"money-write-denied\"");
        let stub = Stub::new(vec![reply(200, &body)]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let gate = run(port.publish(&PublishInput {
            draft: source(),
            decision: "publish-approved".to_owned(),
            version_in_use: Some(2),
        }))
        .expect("money denied gate");
        assert_eq!(gate.outcome, "denied");
        assert_eq!(gate.reason, "money-write-denied");
    }

    #[test]
    fn pending_review_parses_definition_and_gate() {
        let body = r#"{"data":{"definition":{"id":"shift-record","companyId":"company","title":"Shift record","version":3,"state":"draft","storage":{"collection":"ext_shift_records"},"fields":[{"name":"note","label":"Note","kind":"text","required":true,"extensionField":"shift.note"}]},"gate":{"assessment":{"menuId":"shift-record","companyId":"company","publishedVersion":2,"draftVersion":3,"impact":{"level":"low","reasons":["title-changed"]},"contentHash":"abc"},"decision":"pending","actorId":null,"hasPublishPermission":true,"versionInUse":2,"outcome":"requires-review","reason":"awaiting-decision"}}}"#;
        let stub = Stub::new(vec![reply(200, body)]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let pending = run(port.pending_review("shift-record")).expect("pending review");
        assert_eq!(pending.definition.version, 3);
        assert_eq!(pending.definition.fields.len(), 1);
        assert_eq!(pending.gate.outcome, "requires-review");
        assert_eq!(pending.gate.version_in_use, 2);
        let calls = seen.calls.lock().expect("calls");
        assert_eq!(calls[0].0, "GET");
        assert!(calls[0].1.ends_with("/shift-record/pending-review"));
        assert_eq!(header(&calls[0].2, "origin"), Some("http://127.0.0.1:4100"));
        assert_eq!(header(&calls[0].2, "idempotency-key"), None);
    }

    #[test]
    fn pending_review_parses_disabled_definition_state() {
        let body = r#"{"data":{"definition":{"id":"shift-record","companyId":"company","title":"Shift record","version":3,"state":"disabled","storage":{"collection":"ext_shift_records"},"fields":[{"name":"note","label":"Note","kind":"text","required":true,"extensionField":"shift.note"}]},"gate":{"assessment":{"menuId":"shift-record","companyId":"company","publishedVersion":2,"draftVersion":3,"impact":{"level":"low","reasons":["title-changed"]},"contentHash":"abc"},"decision":"pending","actorId":null,"hasPublishPermission":true,"versionInUse":2,"outcome":"requires-review","reason":"awaiting-decision"}}}"#;
        let stub = Stub::new(vec![reply(200, body)]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let pending = run(port.pending_review("shift-record")).expect("pending review");
        assert_eq!(pending.definition.state, "disabled");
    }

    #[test]
    fn submission_posts_and_checks_receipt() {
        let body = r#"{"data":{"menuId":"shift-record","companyId":"company","version":2,"collection":"ext_shift_records","values":{"note":"done","hours":4},"extensionValues":{"shift.note":"done","shift.hours":4}}}"#;
        let stub = Stub::new(vec![reply(200, body)]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let receipt = run(port.submit(
            "shift-record",
            &SubmissionInput {
                expected_version: 2,
                values: serde_json::json!({"note": "done", "hours": 4}),
            },
        ))
        .expect("receipt");
        assert_eq!(receipt.version, 2);
        assert_eq!(receipt.collection, "ext_shift_records");
        assert_eq!(receipt.values["note"], "done");
        let calls = seen.calls.lock().expect("calls");
        assert!(calls[0].1.ends_with("/shift-record/submissions"));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent body");
        assert_eq!(sent["expectedVersion"], 2);
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some(submission_key("shift-record", &calls[0].3).as_str())
        );
        drop(calls);
        let mismatched = body.replace("\"version\":2", "\"version\":3");
        let stub = Stub::new(vec![reply(200, &mismatched)]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let error = run(port.submit(
            "shift-record",
            &SubmissionInput {
                expected_version: 2,
                values: serde_json::json!({"note": "done"}),
            },
        ))
        .expect_err("version mismatch");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
    }

    #[test]
    fn submission_rows_checked_against_version() {
        let body = r#"{"data":{"items":[{"id":7,"menuId":"shift-record","companyId":"company","version":2,"actorId":"actor-1","values":{"note":"done"}}]}}"#;
        let stub = Stub::new(vec![reply(200, body)]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let rows = run(port.list_submissions("shift-record", 2)).expect("rows");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, 7);
        assert_eq!(rows[0].actor_id, "actor-1");
        let calls = seen.calls.lock().expect("calls");
        assert!(calls[0].1.ends_with("/shift-record/submissions?version=2"));
        drop(calls);
        let wrong = body.replace("\"version\":2", "\"version\":9");
        let stub = Stub::new(vec![reply(200, &wrong)]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let error =
            run(port.list_submissions("shift-record", 2)).expect_err("row version mismatch");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
        assert!(run(port.list_submissions("shift-record", 0)).is_err());
    }

    #[test]
    fn parse_definition_rejects_core_bindings() {
        let mut core_collection = source();
        core_collection["storage"]["collection"] = serde_json::json!("core_shift_records");
        assert!(parse_definition(&core_collection).is_err());
        let mut core_field = source();
        core_field["fields"][0]["extensionField"] = serde_json::json!("core.note");
        assert!(parse_definition(&core_field).is_err());
        let mut bad_kind = source();
        bad_kind["fields"][0]["kind"] = serde_json::json!("richtext");
        assert!(parse_definition(&bad_kind).is_err());
        let mut duplicate = source();
        duplicate["fields"][1]["name"] = serde_json::json!("note");
        assert!(parse_definition(&duplicate).is_err());
        assert!(parse_definition(&source()).is_ok());
    }

    #[test]
    fn duplicate_binding_copy_omits_approved() {
        let mut duplicate = source();
        duplicate["fields"][1]["extensionField"] = serde_json::json!("shift.note");
        let error = parse_definition(&duplicate).expect_err("duplicate binding rejected");
        match error {
            MenuEditorError::Invalid(message) => {
                assert_eq!(
                    message,
                    "Provide a distinct extension field for every supplementary menu field."
                );
                assert!(!message.contains("approved"));
            }
            other => panic!("unexpected error {other:?}"),
        }
        let mut deferred = source();
        deferred["fields"][0]["extensionField"] = serde_json::json!("custom.note");
        assert!(parse_definition(&deferred).is_ok());
    }

    struct Down;

    impl MenuEditorPort for Down {}

    #[test]
    fn default_port_methods_are_unavailable() {
        let port = Down;
        let error = run(port.generate(&GenerateInput {
            source: source(),
            instruction: "Draft".to_owned(),
            synthetic_row_count: None,
        }))
        .expect_err("unavailable");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
        let error = run(port.pending_review("shift-record")).expect_err("unavailable");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
        let error = run(port.permission_impact(
            "shift-record",
            &PermissionImpactInput {
                definition: source(),
            },
        ))
        .expect_err("unavailable");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
    }

    fn impact_reply() -> String {
        r#"{"data":{"menuId":"shift-record","companyId":"company","assessment":{"menuId":"shift-record","companyId":"company","publishedVersion":2,"draftVersion":3,"impact":{"level":"high","reasons":["audience-narrowed"]},"contentHash":"abc"},"affectedFields":[{"name":"note","sensitive":false,"added":false,"removed":false,"readLost":["*"],"readGained":["managers"],"writeLost":["*"],"writeGained":["managers"],"exportLost":["*"],"exportGained":["managers"]},{"name":"amount","sensitive":true,"added":true,"removed":false,"readLost":[],"readGained":["managers"],"writeLost":[],"writeGained":["managers"],"exportLost":[],"exportGained":["managers"]}],"deniedByChange":[{"field":"note","action":"write","sensitive":false,"tags":["*"]}],"gainedByChange":[{"field":"note","action":"write","sensitive":false,"tags":["managers"]},{"field":"amount","action":"write","sensitive":true,"tags":["managers"]}],"affectedRecords":1,"recordsExamined":2}}"#
            .to_owned()
    }

    #[test]
    fn permission_impact_body_is_closed() {
        let body = permission_impact_body(&PermissionImpactInput {
            definition: source(),
        })
        .expect("impact body");
        assert_eq!(keys_of(&body), BTreeSet::from(["definition".to_owned()]));
        assert_eq!(body["definition"]["id"], "shift-record");
        let mut forged = source();
        forged["actorId"] = serde_json::json!("forged");
        assert!(permission_impact_body(&PermissionImpactInput {
            definition: forged,
        })
        .is_err());
    }

    #[test]
    fn permission_impact_posts_and_parses() {
        let stub = Stub::new(vec![reply(200, &impact_reply())]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let impact = run(port.permission_impact(
            "shift-record",
            &PermissionImpactInput {
                definition: source(),
            },
        ))
        .expect("impact");
        assert_eq!(impact.menu_id, "shift-record");
        assert_eq!(impact.company_id, "company");
        assert_eq!(impact.published_version, 2);
        assert_eq!(impact.draft_version, 3);
        assert_eq!(impact.impact_level, "high");
        assert_eq!(impact.reasons, vec!["audience-narrowed".to_owned()]);
        assert_eq!(impact.affected_fields.len(), 2);
        assert!(impact.affected_fields[1].sensitive && impact.affected_fields[1].added);
        assert_eq!(impact.denied_by_change[0].tags, vec!["*".to_owned()]);
        assert_eq!(impact.gained_by_change[1].field, "amount");
        assert!(impact.gained_by_change[1].sensitive);
        assert_eq!(impact.affected_records, 1);
        assert_eq!(impact.records_examined, 2);
        let calls = seen.calls.lock().expect("calls");
        assert_eq!(calls[0].0, "POST");
        assert!(calls[0].1.ends_with("/shift-record/permission-impact"));
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some(permission_impact_key("shift-record", &calls[0].3).as_str())
        );
        assert_eq!(header(&calls[0].2, "origin"), Some("http://127.0.0.1:4100"));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent body");
        assert_eq!(keys_of(&sent), BTreeSet::from(["definition".to_owned()]));
        drop(calls);
        let wrong_menu = impact_reply().replace("\"menuId\":\"shift-record\"", "\"menuId\":\"other\"");
        let stub = Stub::new(vec![reply(200, &wrong_menu)]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let error = run(port.permission_impact(
            "shift-record",
            &PermissionImpactInput {
                definition: source(),
            },
        ))
        .expect_err("menu mismatch");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
        let bogus_action = impact_reply().replace("\"action\":\"write\"", "\"action\":\"publish\"");
        let stub = Stub::new(vec![reply(200, &bogus_action)]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let error = run(port.permission_impact(
            "shift-record",
            &PermissionImpactInput {
                definition: source(),
            },
        ))
        .expect_err("unknown action");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
    }
}
