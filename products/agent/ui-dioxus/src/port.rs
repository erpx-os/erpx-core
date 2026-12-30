use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use erpx_client::wire::{
    command_key, error_code, error_message, escape, public_headers, valid_command_key,
};
use erpx_client::workspace_submission as ws;
use erpx_client::{Context, HttpError, Transport, TransportResponse};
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
const GATE_REASONS: [&str; 12] = [
    "identity-mismatch",
    "high-impact",
    "publish-denied",
    "unknown-impact",
    "awaiting-decision",
    "missing-publish-permission",
    "missing-actor",
    "money-write-denied",
    "approved-to-publish",
    "approval-route-not-satisfied",
    "self-approval-denied",
    "invalid-approval-routes",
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
pub const WORKSPACE_GENERATION_FEATURE: &str = "workspace-generation";
const MAX_PAGES: usize = 20;
const MAX_NODES: usize = 200;
const MAX_DEPTH: usize = 8;
const MAX_CHILDREN: usize = 20;
const MAX_PROPS: usize = 16;
const MAX_TEXT_CHARS: usize = 4000;
const MAX_ROUTE_CHARS: usize = 180;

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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WorkspacePropValue {
    Text(String),
    Number(i64),
    Boolean(bool),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkspaceNode {
    pub id: String,
    pub component: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub props: BTreeMap<String, WorkspacePropValue>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<WorkspaceNode>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkspacePage {
    pub id: String,
    pub title: String,
    pub route: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<WorkspaceNode>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkspaceDocument {
    pub id: String,
    pub company_id: String,
    pub title: String,
    #[serde(default)]
    pub version: i64,
    #[serde(default)]
    pub state: String,
    pub menu_id: String,
    pub pages: Vec<WorkspacePage>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkspaceDraftProvenance {
    pub snapshot_id: String,
    pub funding: String,
    pub provider: String,
    pub model: String,
    pub feature: String,
    pub connection_id: Option<String>,
    pub revision: i64,
    pub settings_version: i64,
    pub source_version: i64,
    pub menu_version: i64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkspaceDraftRecord {
    pub definition: WorkspaceDocument,
    pub provenance: WorkspaceDraftProvenance,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceGenerationRecord {
    pub draft: WorkspaceDraftRecord,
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
pub struct WorkspaceGenerateInput {
    pub source: Value,
    pub workspace_draft: Value,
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
pub struct WorkspaceSubmissionInput {
    pub workspace: String,
    pub form: String,
    pub expected_menu_version: i64,
    pub expected_document_version: i64,
    pub values: Value,
    pub nonce: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspacePublicationInput {
    pub workspace: String,
    pub candidate_version: i64,
    pub expected_pointer_version: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspacePublicationReceipt {
    pub company_id: String,
    pub workspace_id: String,
    pub menu_id: String,
    pub candidate_version: i64,
    pub candidate_hash: String,
    pub baseline_version: i64,
    pub baseline_hash: String,
    pub pointer_version: i64,
    pub actor_id: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceReopenInput {
    pub workspace: String,
    pub candidate_version: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceDraftReopen {
    pub company_id: String,
    pub workspace_id: String,
    pub menu_id: String,
    pub version: i64,
    pub document: WorkspaceDocument,
    pub created_by: String,
    pub created_at: i64,
    pub actor_id: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceDraftPreview {
    pub version: i64,
    pub wire: String,
}

#[derive(Clone, Debug, Default)]
pub struct SubmissionGuard {
    epoch: Arc<AtomicU64>,
}

impl SubmissionGuard {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn stamp(&self) -> u64 {
        self.epoch.load(Ordering::SeqCst)
    }

    pub fn invalidate(&self) {
        self.epoch.fetch_add(1, Ordering::SeqCst);
    }

    pub fn is_current(&self, stamp: u64) -> bool {
        self.stamp() == stamp
    }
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

pub const MAX_INVOCATIONS: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvocationEvidence {
    pub id: String,
    pub turn_id: String,
    pub outcome: String,
    pub created_at: i64,
    pub agent_version_id: Option<String>,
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

fn stale_submission() -> MenuEditorError {
    unavailable("stale or malformed submission receipt")
}

pub const PUBLISHED_WORKSPACE_UNAVAILABLE: &str =
    "Published supplementary workspace is not available for this workspace.";

pub trait MenuEditorPort: Send + Sync {
    fn generate<'a>(&'a self, _input: &'a GenerateInput) -> Fut<'a, GenerationRecord> {
        Box::pin(async move {
            Err(unavailable(
                "Menu generation is not available in this workspace.",
            ))
        })
    }

    fn generate_workspace<'a>(
        &'a self,
        _input: &'a WorkspaceGenerateInput,
    ) -> Fut<'a, WorkspaceGenerationRecord> {
        Box::pin(async move {
            Err(unavailable(
                "Workspace menu generation is not available in this workspace.",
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

    fn submit_workspace_form<'a>(
        &'a self,
        _input: &'a WorkspaceSubmissionInput,
    ) -> Fut<'a, SubmissionReceipt> {
        Box::pin(async move {
            Err(unavailable(
                "Workspace form submissions are not available in this workspace.",
            ))
        })
    }

    fn submit_workspace_form_if_current<'a>(
        &'a self,
        input: &'a WorkspaceSubmissionInput,
        guard: &'a SubmissionGuard,
        stamp: u64,
    ) -> Fut<'a, SubmissionReceipt> {
        Box::pin(async move {
            if !guard.is_current(stamp) {
                return Err(stale_submission());
            }
            let receipt = self.submit_workspace_form(input).await?;
            if !guard.is_current(stamp) {
                return Err(stale_submission());
            }
            Ok(receipt)
        })
    }

    fn publish_workspace<'a>(
        &'a self,
        _input: &'a WorkspacePublicationInput,
    ) -> Fut<'a, WorkspacePublicationReceipt> {
        Box::pin(async move {
            Err(unavailable(
                "Workspace publication is not available in this workspace.",
            ))
        })
    }

    fn rollback_workspace<'a>(
        &'a self,
        _input: &'a WorkspacePublicationInput,
    ) -> Fut<'a, WorkspacePublicationReceipt> {
        Box::pin(async move {
            Err(unavailable(
                "Workspace rollback is not available in this workspace.",
            ))
        })
    }

    fn publish_workspace_if_current<'a>(
        &'a self,
        input: &'a WorkspacePublicationInput,
        guard: &'a SubmissionGuard,
        stamp: u64,
    ) -> Fut<'a, WorkspacePublicationReceipt> {
        Box::pin(async move {
            if !guard.is_current(stamp) {
                return Err(stale_submission());
            }
            let receipt = self.publish_workspace(input).await?;
            if !guard.is_current(stamp) {
                return Err(stale_submission());
            }
            Ok(receipt)
        })
    }

    fn rollback_workspace_if_current<'a>(
        &'a self,
        input: &'a WorkspacePublicationInput,
        guard: &'a SubmissionGuard,
        stamp: u64,
    ) -> Fut<'a, WorkspacePublicationReceipt> {
        Box::pin(async move {
            if !guard.is_current(stamp) {
                return Err(stale_submission());
            }
            let receipt = self.rollback_workspace(input).await?;
            if !guard.is_current(stamp) {
                return Err(stale_submission());
            }
            Ok(receipt)
        })
    }

    fn workspace_preview<'a>(
        &'a self,
        _menu_id: &'a str,
        _version: i64,
    ) -> Fut<'a, WorkspaceDraftPreview> {
        Box::pin(async move {
            Err(unavailable(
                "Workspace draft preview is not available in this workspace.",
            ))
        })
    }

    fn workspace_preview_if_current<'a>(
        &'a self,
        menu_id: &'a str,
        version: i64,
        guard: &'a SubmissionGuard,
        stamp: u64,
    ) -> Fut<'a, WorkspaceDraftPreview> {
        Box::pin(async move {
            if !guard.is_current(stamp) {
                return Err(stale_submission());
            }
            let preview = self.workspace_preview(menu_id, version).await?;
            if !guard.is_current(stamp) {
                return Err(stale_submission());
            }
            Ok(preview)
        })
    }

    fn reopen_workspace_draft<'a>(
        &'a self,
        _input: &'a WorkspaceReopenInput,
    ) -> Fut<'a, WorkspaceDraftReopen> {
        Box::pin(async move {
            Err(unavailable(
                "Workspace draft reopen is not available in this workspace.",
            ))
        })
    }

    fn reopen_workspace_draft_if_current<'a>(
        &'a self,
        input: &'a WorkspaceReopenInput,
        guard: &'a SubmissionGuard,
        stamp: u64,
    ) -> Fut<'a, WorkspaceDraftReopen> {
        Box::pin(async move {
            if !guard.is_current(stamp) {
                return Err(stale_submission());
            }
            let reopened = self.reopen_workspace_draft(input).await?;
            if !guard.is_current(stamp) {
                return Err(stale_submission());
            }
            Ok(reopened)
        })
    }

    fn submission_guard(&self) -> SubmissionGuard {
        SubmissionGuard::new()
    }

    fn invalidate_submissions(&self) {}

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

    fn invocation_evidence<'a>(&'a self) -> Fut<'a, Vec<InvocationEvidence>> {
        Box::pin(async move {
            Err(unavailable(
                "Invocation evidence is not available in this workspace.",
            ))
        })
    }

    fn published_workspace(&self, _menu_id: &str) -> Result<String, String> {
        Err(PUBLISHED_WORKSPACE_UNAVAILABLE.to_owned())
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
    value.split('.').enumerate().any(|(index, segment)| {
        segment == "core"
            || (index == 0 && segment.split(['_', '-']).next() == Some("core"))
    })
}

pub fn menu_id_ok(value: &str) -> bool {
    bounded(value, MAX_ID_CHARS)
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

pub(crate) fn definition_value(value: &Value) -> Option<MenuDefinition> {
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

fn core_segment(segment: &str) -> bool {
    segment == "core"
        || segment.starts_with("core_")
        || segment.starts_with("core-")
        || segment.starts_with("core.")
        || segment.ends_with(".core")
        || segment.contains(".core.")
}

fn plain_text(value: &str, max: usize) -> bool {
    let lower = value.to_lowercase();
    !value.trim().is_empty()
        && value.chars().count() <= max
        && !value.contains(['<', '>', '\\'])
        && !value.contains("{{")
        && !value.contains("}}")
        && !value.contains("://")
        && !lower.contains("javascript:")
        && !lower.contains("vbscript:")
        && !lower.contains("data:text/html")
        && !value
            .chars()
            .any(|character| character.is_control() && !matches!(character, '\n' | '\t'))
}

fn workspace_route_ok(route: &str) -> bool {
    !route.is_empty()
        && route.chars().count() <= MAX_ROUTE_CHARS
        && !route.starts_with('/')
        && !route.ends_with('/')
        && !route.contains("//")
        && !route.contains("..")
        && !core_ref(&route.replace('/', "."))
        && route.split('/').all(|segment| {
            !segment.is_empty()
                && !core_segment(segment)
                && segment.bytes().all(|byte| {
                    byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'
                })
        })
}

fn workspace_nodes_ok(
    nodes: &[WorkspaceNode],
    fields: &BTreeSet<String>,
    ids: &mut BTreeSet<String>,
    count: &mut usize,
    depth: usize,
) -> bool {
    if depth > MAX_DEPTH && !nodes.is_empty() {
        return false;
    }
    if nodes.len() > MAX_CHILDREN {
        return false;
    }
    for node in nodes {
        *count += 1;
        if *count > MAX_NODES
            || !bounded(&node.id, MAX_ID_CHARS)
            || !ids.insert(node.id.clone())
            || !identifier(&node.component)
            || core_ref(&node.component)
            || core_segment(&node.component)
        {
            return false;
        }
        if let Some(field) = &node.field {
            if !identifier(field)
                || core_ref(field)
                || core_segment(field)
                || !fields.contains(field)
            {
                return false;
            }
        }
        if node.label.as_deref().is_some_and(|label| !plain_text(label, MAX_LABEL_CHARS)) {
            return false;
        }
        if node.text.as_deref().is_some_and(|text| !plain_text(text, MAX_TEXT_CHARS)) {
            return false;
        }
        if node.props.len() > MAX_PROPS {
            return false;
        }
        for (name, value) in &node.props {
            if !identifier(name) || core_ref(name) || core_segment(name) {
                return false;
            }
            if name == "field"
                && let WorkspacePropValue::Text(text) = value
                && (core_ref(text) || core_segment(text))
            {
                return false;
            }
        }
        if !workspace_nodes_ok(&node.children, fields, ids, count, depth + 1) {
            return false;
        }
    }
    true
}

pub fn validate_workspace_document(
    document: &WorkspaceDocument,
    menu: &MenuDefinition,
) -> Result<(), MenuEditorError> {
    let invalid = |message: &str| MenuEditorError::Invalid(message.to_owned());
    if !bounded(&document.id, MAX_ID_CHARS)
        || !bounded(&document.company_id, MAX_ID_CHARS)
        || !bounded(&document.title, MAX_TITLE_CHARS)
    {
        return Err(invalid(
            "Provide a supplementary workspace document id, Company scope, and title.",
        ));
    }
    if document.version < 1 {
        return Err(invalid(
            "Provide a supplementary workspace document version of at least 1.",
        ));
    }
    if !DEFINITION_STATES.contains(&document.state.as_str()) {
        return Err(invalid("Provide a valid workspace document state."));
    }
    if !bounded(&document.menu_id, MAX_ID_CHARS) || core_ref(&document.menu_id) {
        return Err(invalid(
            "Provide the supplementary menu id this workspace document extends.",
        ));
    }
    if document.menu_id != menu.id || document.company_id != menu.company_id {
        return Err(invalid(
            "Bind a supplementary workspace document only to its own Company menu.",
        ));
    }
    if document.id.eq_ignore_ascii_case(&document.menu_id) {
        return Err(invalid(
            "Provide distinct ids for a supplementary workspace document, its menu, pages, and nodes.",
        ));
    }
    if document.pages.is_empty() || document.pages.len() > MAX_PAGES {
        return Err(invalid(
            "Provide between 1 and 20 pages in a supplementary workspace document.",
        ));
    }
    let fields: BTreeSet<String> = menu.fields.iter().map(|field| field.name.clone()).collect();
    let mut ids: BTreeSet<String> = BTreeSet::from([document.id.clone(), document.menu_id.clone()]);
    let mut routes: BTreeSet<String> = BTreeSet::new();
    let mut count = 0usize;
    for page in &document.pages {
        if !bounded(&page.id, MAX_ID_CHARS)
            || !ids.insert(page.id.clone())
            || !bounded(&page.title, MAX_TITLE_CHARS)
            || !workspace_route_ok(&page.route)
            || !routes.insert(page.route.clone())
            || page.children.is_empty()
            || !workspace_nodes_ok(&page.children, &fields, &mut ids, &mut count, 1)
        {
            return Err(invalid(
                "Provide unique bounded pages, routes, and nodes for the supplementary workspace document.",
            ));
        }
    }
    Ok(())
}

pub(crate) fn workspace_value(value: &Value) -> Option<WorkspaceDocument> {
    let mut document: WorkspaceDocument = serde_json::from_value(value.clone()).ok()?;
    if document.state.is_empty() {
        document.state = "draft".to_owned();
    }
    Some(document)
}

pub fn parse_workspace_document(
    value: &Value,
    menu: &MenuDefinition,
) -> Result<WorkspaceDocument, MenuEditorError> {
    let document = workspace_value(value).ok_or_else(|| {
        MenuEditorError::Invalid(
            "Provide a declarative supplementary workspace document without executable content."
                .to_owned(),
        )
    })?;
    validate_workspace_document(&document, menu)?;
    Ok(document)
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

pub fn workspace_generate_body(
    input: &WorkspaceGenerateInput,
) -> Result<Value, MenuEditorError> {
    let menu = parse_definition(&input.source)?;
    let document = parse_workspace_document(&input.workspace_draft, &menu)?;
    let mut body = generate_body(&GenerateInput {
        source: input.source.clone(),
        instruction: input.instruction.clone(),
        synthetic_row_count: input.synthetic_row_count,
    })?;
    body["workspaceDraft"] = serde_json::to_value(&document).map_err(|_| {
        MenuEditorError::Invalid(
            "Provide a valid supplementary workspace document.".to_owned(),
        )
    })?;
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

pub fn workspace_generate_key(body: &str) -> String {
    command_key("agent-menu-generate-workspace", &[body])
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

pub fn workspace_submission_key(
    holding: &str,
    workspace: &str,
    form: &str,
    nonce: &str,
    body: &str,
) -> String {
    ws::key_for(holding, workspace, form, &format!("{nonce}\n{body}"))
}

fn publication_segment_ok(value: &str) -> bool {
    !value.is_empty()
        && value.trim() == value
        && value.chars().count() <= MAX_ID_CHARS
        && !value
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
        && !value.contains(['/', '?', '#', '\\'])
}

pub fn workspace_publication_body(
    input: &WorkspacePublicationInput,
) -> Result<Value, MenuEditorError> {
    let invalid = |message: &str| MenuEditorError::Invalid(message.to_owned());
    if !publication_segment_ok(&input.workspace) {
        return Err(invalid("Provide a valid supplementary workspace id."));
    }
    if !(1..=SAFE_INT).contains(&input.candidate_version) {
        return Err(invalid(
            "Provide a workspace publication candidate version.",
        ));
    }
    if !(0..=SAFE_INT).contains(&input.expected_pointer_version) {
        return Err(invalid("Provide a workspace publication pointer version."));
    }
    Ok(serde_json::json!({
        "candidateVersion": input.candidate_version,
        "expectedPointerVersion": input.expected_pointer_version,
    }))
}

pub fn workspace_publication_key(
    rollback: bool,
    holding: &str,
    workspace: &str,
    body: &str,
) -> String {
    command_key(
        if rollback {
            "agent-workspace-rollback"
        } else {
            "agent-workspace-publish"
        },
        &[holding, workspace, body],
    )
}

pub fn workspace_reopen_body(
    input: &WorkspaceReopenInput,
) -> Result<Value, MenuEditorError> {
    let invalid = |message: &str| MenuEditorError::Invalid(message.to_owned());
    if !publication_segment_ok(&input.workspace) {
        return Err(invalid("Provide a valid supplementary workspace id."));
    }
    if !(1..=SAFE_INT).contains(&input.candidate_version) {
        return Err(invalid("Provide a workspace draft reopen version."));
    }
    Ok(serde_json::json!({
        "candidateVersion": input.candidate_version,
    }))
}

pub fn workspace_reopen_key(holding: &str, workspace: &str, body: &str) -> String {
    command_key("agent-workspace-reopen", &[holding, workspace, body])
}

fn workspace_error(fail: ws::Fail) -> MenuEditorError {
    let key = fail.key.clone();
    let unknown = fail.unknown();
    match fail.error {
        HttpError::SessionExpired { code, message, .. } if unknown => {
            MenuEditorError::Unavailable(format!("{code}: {message} (idempotency-key {key})"))
        }
        HttpError::SessionExpired { .. } => MenuEditorError::Unauthorized,
        HttpError::Status {
            status: 403,
            code,
            message,
        } => MenuEditorError::Forbidden(format!("{code}: {message} (idempotency-key {key})")),
        HttpError::Status {
            status: 404, ..
        } => MenuEditorError::NotFound,
        HttpError::Status {
            status: 409,
            code,
            message,
        } => MenuEditorError::Conflict(format!("{code}: {message} (idempotency-key {key})")),
        HttpError::Status {
            status: 400 | 422,
            code,
            message,
        } => MenuEditorError::Invalid(format!("{code}: {message} (idempotency-key {key})")),
        HttpError::Status { message, .. } => {
            MenuEditorError::Unavailable(format!("{message} (idempotency-key {key})"))
        }
        HttpError::Transport(message) => {
            MenuEditorError::Unavailable(format!("{message} (idempotency-key {key})"))
        }
        HttpError::Malformed(message) => {
            MenuEditorError::Unavailable(format!("{message} (idempotency-key {key})"))
        }
        HttpError::Invalid(message) => MenuEditorError::Invalid(message),
        HttpError::Blocked(message) => MenuEditorError::Unavailable(message),
    }
}

fn workspace_receipt(receipt: ws::Receipt) -> SubmissionReceipt {
    SubmissionReceipt {
        menu_id: receipt.menu_id,
        company_id: receipt.company_id,
        version: receipt.version,
        collection: receipt.collection,
        values: Value::Object(receipt.values.into_iter().collect()),
        extension_values: Value::Object(receipt.extension_values.into_iter().collect()),
    }
}

fn stale_publication(key: &str) -> MenuEditorError {
    unavailable(&format!(
        "stale or malformed submission receipt (idempotency-key {key})"
    ))
}

fn malformed_publication(key: &str) -> MenuEditorError {
    unavailable(&format!(
        "malformed row in menu editor response (idempotency-key {key})"
    ))
}

fn publication_http_error(status: u16, body: &str, key: &str) -> MenuEditorError {
    let code = error_code(body);
    let message = error_message(body).unwrap_or_else(|| format!("http {status}"));
    let coded = coded(&code, &message);
    match status {
        401 => MenuEditorError::Unauthorized,
        403 => MenuEditorError::Forbidden(format!("{coded} (idempotency-key {key})")),
        404 => MenuEditorError::NotFound,
        409 => MenuEditorError::Conflict(format!("{coded} (idempotency-key {key})")),
        400 | 422 => MenuEditorError::Invalid(format!("{coded} (idempotency-key {key})")),
        503 if code.as_deref() == Some("SESSION_EXPIRED") => {
            MenuEditorError::Unavailable(format!("{coded} (idempotency-key {key})"))
        }
        _ => MenuEditorError::Unavailable(format!("{message} (idempotency-key {key})")),
    }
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
    workspace_context: Option<Context>,
    workspace_actor: Option<String>,
    submit_guard: SubmissionGuard,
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
            workspace_context: None,
            workspace_actor: None,
            submit_guard: SubmissionGuard::new(),
        }
    }

    pub fn with_workspace_actor(
        mut self,
        context: Context,
        actor: impl Into<String>,
    ) -> Self {
        self.workspace_context = Some(context);
        self.workspace_actor = Some(actor.into());
        self
    }

    pub fn with_submission_guard(mut self, guard: SubmissionGuard) -> Self {
        self.submit_guard = guard;
        self
    }

    fn company_scope(&self) -> Option<String> {
        self.headers
            .iter()
            .rev()
            .find(|(name, _)| name.eq_ignore_ascii_case("x-erpx-requested-company"))
            .map(|(_, value)| value.clone())
            .filter(|value| !value.trim().is_empty())
    }

    fn check_slug(&self) -> Result<(), MenuEditorError> {
        if erpx_client::slug(&self.slug) {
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

    fn agents_url(&self) -> String {
        format!(
            "{}/api/v1/holdings/{}/agents?view=evidence",
            self.base,
            escape(&self.slug)
        )
    }

    fn publication_url(&self, workspace: &str, rollback: bool) -> String {
        format!(
            "{}/api/v1/holdings/{}/workspaces/{}/{}",
            self.base,
            escape(&self.slug),
            escape(workspace),
            if rollback {
                "rollbacks"
            } else {
                "publications"
            },
        )
    }

    fn publication_headers(
        &self,
        context: &Context,
        actor: &str,
        key: &str,
    ) -> Option<Vec<(String, String)>> {
        let mut stored: Vec<(String, String)> = self
            .headers
            .iter()
            .filter(|(name, _)| {
                let lower = name.to_ascii_lowercase();
                !lower.starts_with("x-erpx-context-")
                    && lower != "origin"
                    && lower != "content-type"
                    && lower != "idempotency-key"
                    && lower != "x-erpx-receipt-version"
                    && lower != "x-erpx-workspace-branch"
                    && lower != "x-erpx-workspace-department"
            })
            .cloned()
            .collect();
        if let Some(last) = stored
            .iter()
            .rposition(|(name, _)| name.eq_ignore_ascii_case("x-erpx-requested-company"))
        {
            let mut index = 0;
            stored.retain(|(name, _)| {
                let keep = index == last
                    || !name.eq_ignore_ascii_case("x-erpx-requested-company");
                index += 1;
                keep
            });
        }
        let mut out = ws::send_headers(&stored, context, actor, key)?;
        out.retain(|(name, _)| !name.eq_ignore_ascii_case("x-erpx-receipt-version"));
        if let Some(origin) = origin_of_base(&self.base) {
            out.push(("origin".to_owned(), origin));
        }
        Some(out)
    }

    fn publication_post(
        &self,
        input: &WorkspacePublicationInput,
        rollback: bool,
    ) -> Result<WorkspacePublicationReceipt, MenuEditorError> {
        self.check_slug()?;
        let unconfigured = if rollback {
            "Workspace rollback is not configured for this workspace."
        } else {
            "Workspace publication is not configured for this workspace."
        };
        let Some(context) = self.workspace_context.as_ref() else {
            return Err(unavailable(unconfigured));
        };
        let Some(actor) = self.workspace_actor.as_ref() else {
            return Err(unavailable(unconfigured));
        };
        if actor.trim().is_empty() || actor.trim() != actor.as_str() || actor.len() > 256 {
            return Err(MenuEditorError::Invalid(
                "Provide the exact current actor.".to_owned(),
            ));
        }
        let scope = self.company_scope();
        if scope
            .as_deref()
            .is_some_and(|held| held != context.company())
        {
            return Err(MenuEditorError::Invalid(
                "Workspace company scope does not match the current context.".to_owned(),
            ));
        }
        let body = workspace_publication_body(input)?.to_string();
        let key = workspace_publication_key(rollback, &self.slug, &input.workspace, &body);
        if !valid_command_key(&key) {
            return Err(MenuEditorError::Invalid(
                "a valid request key is required".into(),
            ));
        }
        let Some(headers) = self.publication_headers(context, actor, &key) else {
            return Err(MenuEditorError::Invalid(
                "Provide the exact current actor.".to_owned(),
            ));
        };
        let stamp = self.submit_guard.stamp();
        if !self.submit_guard.is_current(stamp) {
            return Err(stale_publication(&key));
        }
        let url = self.publication_url(&input.workspace, rollback);
        let reply = match self.transport.post(&url, &headers, &body) {
            Ok(reply) => reply,
            Err(message) => {
                if !self.submit_guard.is_current(stamp) {
                    return Err(stale_publication(&key));
                }
                return Err(unavailable(&format!(
                    "{message} (idempotency-key {key})"
                )));
            }
        };
        if !self.submit_guard.is_current(stamp) {
            return Err(stale_publication(&key));
        }
        if reply.body.len() > MAX_RESPONSE_BYTES {
            return Err(unavailable(&format!(
                "menu editor response is too large (idempotency-key {key})"
            )));
        }
        if !(200..300).contains(&reply.status) {
            return Err(publication_http_error(reply.status, &reply.body, &key));
        }
        let data = data_of(&reply.body).map_err(|_| malformed_publication(&key))?;
        let receipt = workspace_publication_of(
            &data,
            input,
            context.company(),
            actor,
            scope.as_deref(),
        )
        .ok_or_else(|| malformed_publication(&key))?;
        if !self.submit_guard.is_current(stamp) {
            return Err(stale_publication(&key));
        }
        Ok(receipt)
    }

    fn workspace_session(
        &self,
        unconfigured: &str,
    ) -> Result<(&Context, &String, Option<String>), MenuEditorError> {
        let Some(context) = self.workspace_context.as_ref() else {
            return Err(unavailable(unconfigured));
        };
        let Some(actor) = self.workspace_actor.as_ref() else {
            return Err(unavailable(unconfigured));
        };
        if actor.trim().is_empty() || actor.trim() != actor.as_str() || actor.len() > 256 {
            return Err(MenuEditorError::Invalid(
                "Provide the exact current actor.".to_owned(),
            ));
        }
        let scope = self.company_scope();
        if scope
            .as_deref()
            .is_some_and(|held| held != context.company())
        {
            return Err(MenuEditorError::Invalid(
                "Workspace company scope does not match the current context.".to_owned(),
            ));
        }
        Ok((context, actor, scope))
    }

    fn draft_reopen_url(&self, workspace: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/workspaces/{}/reopens",
            self.base,
            escape(&self.slug),
            escape(workspace),
        )
    }

    fn draft_reopen_post(
        &self,
        input: &WorkspaceReopenInput,
    ) -> Result<WorkspaceDraftReopen, MenuEditorError> {
        self.check_slug()?;
        let (context, actor, scope) = self.workspace_session(
            "Workspace draft reopen is not configured for this workspace.",
        )?;
        let body = workspace_reopen_body(input)?.to_string();
        let key = workspace_reopen_key(&self.slug, &input.workspace, &body);
        if !valid_command_key(&key) {
            return Err(MenuEditorError::Invalid(
                "a valid request key is required".into(),
            ));
        }
        let Some(headers) = self.publication_headers(context, actor, &key) else {
            return Err(MenuEditorError::Invalid(
                "Provide the exact current actor.".to_owned(),
            ));
        };
        let stamp = self.submit_guard.stamp();
        if !self.submit_guard.is_current(stamp) {
            return Err(stale_publication(&key));
        }
        let url = self.draft_reopen_url(&input.workspace);
        let reply = match self.transport.post(&url, &headers, &body) {
            Ok(reply) => reply,
            Err(message) => {
                if !self.submit_guard.is_current(stamp) {
                    return Err(stale_publication(&key));
                }
                return Err(unavailable(&format!(
                    "{message} (idempotency-key {key})"
                )));
            }
        };
        if !self.submit_guard.is_current(stamp) {
            return Err(stale_publication(&key));
        }
        if reply.body.len() > MAX_RESPONSE_BYTES {
            return Err(unavailable(&format!(
                "menu editor response is too large (idempotency-key {key})"
            )));
        }
        if !(200..300).contains(&reply.status) {
            return Err(publication_http_error(reply.status, &reply.body, &key));
        }
        let data = data_of(&reply.body).map_err(|_| malformed_publication(&key))?;
        let reopened = workspace_draft_reopen_of(
            &data,
            input,
            context.company(),
            actor,
            scope.as_deref(),
        )
        .ok_or_else(|| malformed_publication(&key))?;
        if !self.submit_guard.is_current(stamp) {
            return Err(stale_publication(&key));
        }
        Ok(reopened)
    }

    fn draft_preview_get(
        &self,
        menu_id: &str,
        version: i64,
    ) -> Result<WorkspaceDraftPreview, MenuEditorError> {
        self.check_menu(menu_id)?;
        if !(1..=SAFE_INT).contains(&version) {
            return Err(MenuEditorError::Invalid(
                "Provide a workspace draft preview version.".to_owned(),
            ));
        }
        self.workspace_session(
            "Workspace draft preview is not configured for this workspace.",
        )?;
        let stamp = self.submit_guard.stamp();
        if !self.submit_guard.is_current(stamp) {
            return Err(stale_submission());
        }
        let suffix = format!("/{}/workspace-preview?version={}", escape(menu_id), version);
        let reply = self.fetch(&suffix, None, None)?;
        if !self.submit_guard.is_current(stamp) {
            return Err(stale_submission());
        }
        let data = data_of(&reply.body)?;
        workspace_preview_of(&data, version).ok_or_else(malformed)
    }

    fn send_headers(&self) -> Vec<(String, String)> {
        let mut out = public_headers(
            &self.headers,
            &[
                "origin",
                "content-type",
                "idempotency-key",
                "x-erpx-workspace-branch",
                "x-erpx-workspace-department",
            ],
        );
        out.retain(|(name, _)| !name.to_ascii_lowercase().starts_with("x-erpx-context-"));
        if let Some(last) = out
            .iter()
            .rposition(|(name, _)| name.eq_ignore_ascii_case("x-erpx-requested-company"))
        {
            let mut index = 0;
            out.retain(|(name, _)| {
                let keep = index == last
                    || !name.eq_ignore_ascii_case("x-erpx-requested-company");
                index += 1;
                keep
            });
        }
        if let Some(origin) = origin_of_base(&self.base) {
            out.push(("origin".to_owned(), origin));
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
        let url = self.url(suffix);
        self.fetch_url(&url, key, body)
    }

    fn fetch_url(
        &self,
        url: &str,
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
                    .post(url, &headers, body)
                    .map_err(FetchError::Transport)
            }
            None => self
                .transport
                .get(url, &headers)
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

fn published_workspace_of(data: &Value) -> Option<String> {
    let object = data.as_object()?;
    if !object
        .keys()
        .all(|key| matches!(key.as_str(), "menuVersion" | "pageId" | "document"))
    {
        return None;
    }
    if safe_int(data, "menuVersion").is_none_or(|value| value < 1) {
        return None;
    }
    let page_id = text_of(data, "pageId")?;
    if !bounded(&page_id, MAX_ID_CHARS) {
        return None;
    }
    let document = data.get("document")?;
    let document_object = document.as_object()?;
    if !document_object
        .keys()
        .all(|key| matches!(key.as_str(), "id" | "title" | "version" | "pages"))
    {
        return None;
    }
    let document_id = text_of(document, "id")?;
    let document_title = text_of(document, "title")?;
    if !bounded(&document_id, MAX_ID_CHARS)
        || !bounded(&document_title, MAX_TITLE_CHARS)
        || safe_int(document, "version").is_none_or(|value| value < 1)
    {
        return None;
    }
    let pages = document_object.get("pages")?.as_array()?;
    if pages.is_empty()
        || !pages
            .iter()
            .any(|page| text_of(page, "id").as_deref() == Some(page_id.as_str()))
    {
        return None;
    }
    Some(data.to_string())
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
    scope: Option<&str>,
) -> Result<GenerationRecord, MenuEditorError> {
    let draft_value = data.get("draft").ok_or_else(malformed)?;
    let draft: MenuDraftRecord =
        serde_json::from_value(draft_value.clone()).map_err(|_| malformed())?;
    let definition = draft.definition.clone();
    validate_definition(&definition).map_err(|_| malformed())?;
    if definition.id != source.id
        || definition.company_id != source.company_id
        || scope.is_some_and(|held| held != definition.company_id)
    {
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

fn workspace_draft_of(
    data: &Value,
    menu: &MenuDefinition,
    source: &WorkspaceDocument,
    scope: Option<&str>,
) -> Result<WorkspaceGenerationRecord, MenuEditorError> {
    let draft_value = data.get("workspaceDraft").ok_or_else(malformed)?;
    let mut record: WorkspaceDraftRecord =
        serde_json::from_value(draft_value.clone()).map_err(|_| malformed())?;
    if record.definition.state.is_empty() {
        record.definition.state = "draft".to_owned();
    }
    let definition = &record.definition;
    if definition.state != "draft"
        || definition.id != source.id
        || definition.company_id != source.company_id
        || definition.company_id != menu.company_id
        || definition.menu_id != menu.id
        || definition.version != source.version
        || scope.is_some_and(|held| held != definition.company_id)
    {
        return Err(malformed());
    }
    validate_workspace_document(definition, menu).map_err(|_| malformed())?;
    let provenance = &record.provenance;
    if !FUNDINGS.contains(&provenance.funding.as_str())
        || !bounded(&provenance.snapshot_id, MAX_ID_CHARS)
        || !bounded(&provenance.provider, MAX_ID_CHARS)
        || !bounded(&provenance.model, MAX_ID_CHARS)
        || provenance.feature != WORKSPACE_GENERATION_FEATURE
        || provenance.source_version != source.version
        || provenance.menu_version != menu.version
        || provenance
            .connection_id
            .as_deref()
            .is_some_and(|value| !bounded(value, MAX_ID_CHARS))
    {
        return Err(malformed());
    }
    Ok(WorkspaceGenerationRecord { draft: record })
}

fn gate_of(
    data: &Value,
    menu_id: &str,
    company: Option<&str>,
    scope: Option<&str>,
) -> Result<PublishGate, MenuEditorError> {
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
    let assessed_company = text_of(assessment, "companyId");
    if text_of(assessment, "menuId").as_deref() != Some(menu_id)
        || assessed_company
            .as_deref()
            .is_none_or(|value| !bounded(value, MAX_ID_CHARS))
        || company.is_some_and(|held| Some(held) != assessed_company.as_deref())
        || scope.is_some_and(|held| Some(held) != assessed_company.as_deref())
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
    if outcome == "allowed"
        && (reason != "approved-to-publish"
            || decision != "publish-approved"
            || !has_publish_permission
            || actor_id
                .as_deref()
                .is_none_or(|actor| actor.trim().is_empty())
            || version_in_use != published_version)
    {
        return Err(malformed());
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

fn pending_of(
    data: &Value,
    menu_id: &str,
    scope: Option<&str>,
) -> Result<PendingReview, MenuEditorError> {
    let definition_row = data.get("definition").ok_or_else(malformed)?;
    let definition = response_definition(definition_row)?;
    if definition.id != menu_id
        || scope.is_some_and(|held| held != definition.company_id)
    {
        return Err(malformed());
    }
    let gate_row = data.get("gate").ok_or_else(malformed)?;
    let gate = gate_of(gate_row, menu_id, Some(&definition.company_id), scope)?;
    Ok(PendingReview { definition, gate })
}

fn receipt_of(
    data: &Value,
    menu_id: &str,
    expected_version: i64,
    scope: Option<&str>,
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
        || scope.is_some_and(|held| held != company_id)
        || !binding(&collection)
        || core_ref(&collection)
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

fn workspace_publication_of(
    data: &Value,
    input: &WorkspacePublicationInput,
    company: &str,
    actor: &str,
    scope: Option<&str>,
) -> Option<WorkspacePublicationReceipt> {
    let object = data.as_object()?;
    let keys: BTreeSet<&str> = object.keys().map(String::as_str).collect();
    if keys
        != BTreeSet::from([
            "actorId",
            "baselineHash",
            "baselineVersion",
            "candidateHash",
            "candidateVersion",
            "companyId",
            "menuId",
            "pointerVersion",
            "workspaceId",
        ])
    {
        return None;
    }
    let company_id = text_of(data, "companyId")?;
    let workspace_id = text_of(data, "workspaceId")?;
    let menu_id = text_of(data, "menuId")?;
    let actor_id = text_of(data, "actorId")?;
    let candidate_hash = text_of(data, "candidateHash")?;
    let baseline_hash = text_of(data, "baselineHash")?;
    let candidate_version = safe_int(data, "candidateVersion")?;
    let baseline_version = safe_int(data, "baselineVersion")?;
    let pointer_version = safe_int(data, "pointerVersion")?;
    if !bounded(&company_id, MAX_ID_CHARS)
        || company_id != company
        || scope.is_some_and(|held| held != company_id)
        || workspace_id != input.workspace
        || !bounded(&menu_id, MAX_ID_CHARS)
        || actor_id != actor
        || !bounded(&candidate_hash, MAX_ID_CHARS)
        || !bounded(&baseline_hash, MAX_ID_CHARS)
        || candidate_version != input.candidate_version
        || input
            .expected_pointer_version
            .checked_add(1)
            .is_none_or(|expected| pointer_version != expected)
    {
        return None;
    }
    Some(WorkspacePublicationReceipt {
        company_id,
        workspace_id,
        menu_id,
        candidate_version,
        candidate_hash,
        baseline_version,
        baseline_hash,
        pointer_version,
        actor_id,
    })
}

fn workspace_preview_of(data: &Value, version: i64) -> Option<WorkspaceDraftPreview> {
    let object = data.as_object()?;
    let keys: BTreeSet<&str> = object.keys().map(String::as_str).collect();
    if keys != BTreeSet::from(["id", "title", "version", "pages"]) {
        return None;
    }
    let document_id = text_of(data, "id")?;
    let title = text_of(data, "title")?;
    if !bounded(&document_id, MAX_ID_CHARS)
        || !bounded(&title, MAX_TITLE_CHARS)
        || safe_int(data, "version") != Some(version)
    {
        return None;
    }
    let pages = data.get("pages")?.as_array()?;
    if pages.is_empty() || pages.len() > MAX_PAGES {
        return None;
    }
    let mut page_ids = BTreeSet::new();
    for page in pages {
        let page_object = page.as_object()?;
        let page_keys: BTreeSet<&str> = page_object.keys().map(String::as_str).collect();
        if page_keys != BTreeSet::from(["id", "title", "route", "nodes"]) {
            return None;
        }
        let page_id = text_of(page, "id")?;
        let page_title = text_of(page, "title")?;
        let route = text_of(page, "route")?;
        let nodes = page.get("nodes")?.as_array()?;
        if !bounded(&page_id, MAX_ID_CHARS)
            || !page_ids.insert(page_id)
            || !bounded(&page_title, MAX_TITLE_CHARS)
            || !bounded(&route, MAX_ROUTE_CHARS)
            || nodes.is_empty()
            || nodes.len() > MAX_NODES
        {
            return None;
        }
    }
    Some(WorkspaceDraftPreview {
        version,
        wire: data.to_string(),
    })
}

fn workspace_draft_reopen_of(
    data: &Value,
    input: &WorkspaceReopenInput,
    company: &str,
    actor: &str,
    scope: Option<&str>,
) -> Option<WorkspaceDraftReopen> {
    let object = data.as_object()?;
    let keys: BTreeSet<&str> = object.keys().map(String::as_str).collect();
    if keys
        != BTreeSet::from([
            "actorId",
            "companyId",
            "createdAt",
            "createdBy",
            "document",
            "menuId",
            "version",
            "workspaceId",
        ])
    {
        return None;
    }
    let company_id = text_of(data, "companyId")?;
    let workspace_id = text_of(data, "workspaceId")?;
    let menu_id = text_of(data, "menuId")?;
    let created_by = text_of(data, "createdBy")?;
    let actor_id = text_of(data, "actorId")?;
    let version = safe_int(data, "version")?;
    let created_at = safe_int(data, "createdAt")?;
    if !bounded(&company_id, MAX_ID_CHARS)
        || company_id != company
        || scope.is_some_and(|held| held != company_id)
        || workspace_id != input.workspace
        || !bounded(&menu_id, MAX_ID_CHARS)
        || created_by != actor
        || actor_id != actor
        || version != input.candidate_version
        || version < 1
        || created_at < 1
    {
        return None;
    }
    let document = workspace_value(data.get("document")?)?;
    if document.state != "draft"
        || document.id != workspace_id
        || document.company_id != company_id
        || document.menu_id != menu_id
        || document.version != version
        || !bounded(&document.title, MAX_TITLE_CHARS)
        || document.pages.is_empty()
        || document.pages.len() > MAX_PAGES
        || document
            .pages
            .iter()
            .any(|page| !bounded(&page.id, MAX_ID_CHARS) || !bounded(&page.route, MAX_ROUTE_CHARS))
    {
        return None;
    }
    Some(WorkspaceDraftReopen {
        company_id,
        workspace_id,
        menu_id,
        version,
        document,
        created_by,
        created_at,
        actor_id,
    })
}

fn submission_rows_of(
    data: &Value,
    menu_id: &str,
    expected_version: i64,
    scope: Option<&str>,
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
            || scope.is_some_and(|held| held != company_id)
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

fn impact_of(
    data: &Value,
    menu_id: &str,
    company: &str,
    scope: Option<&str>,
) -> Result<PermissionImpact, MenuEditorError> {
    let got_menu = text_of(data, "menuId").ok_or_else(malformed)?;
    let company_id = text_of(data, "companyId").ok_or_else(malformed)?;
    if got_menu != menu_id
        || !bounded(&company_id, MAX_ID_CHARS)
        || company_id != company
        || scope.is_some_and(|held| held != company_id)
    {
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

fn invocations_of(data: &Value, scope: Option<&str>) -> Result<Vec<InvocationEvidence>, MenuEditorError> {
    let rows = data
        .get("invocations")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if rows.len() > MAX_INVOCATIONS {
        return Err(malformed());
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        if !row.is_object() {
            return Err(malformed());
        }
        let id = text_of(row, "id").ok_or_else(malformed)?;
        let turn_id = text_of(row, "turn_id").ok_or_else(malformed)?;
        let outcome = text_of(row, "outcome").ok_or_else(malformed)?;
        if !bounded(&id, 200)
            || !bounded(&turn_id, 200)
            || !matches!(outcome.as_str(), "succeeded" | "failed")
            || !seen.insert(id.clone())
        {
            return Err(malformed());
        }
        if let Some(held) = scope {
            if text_of(row, "company_id").as_deref() != Some(held) {
                return Err(malformed());
            }
        }
        let created_at = safe_int(row, "created_at").ok_or_else(malformed)?;
        let agent_version_id = match row.get("agent_version_id") {
            None | Some(Value::Null) => None,
            Some(Value::String(value)) if bounded(value, 200) => Some(value.clone()),
            _ => return Err(malformed()),
        };
        out.push(InvocationEvidence {
            id,
            turn_id,
            outcome,
            created_at,
            agent_version_id,
        });
    }
    Ok(out)
}

impl<T: Transport + Send + Sync> MenuEditorPort for HttpMenuEditorPort<T> {
    fn generate<'a>(&'a self, input: &'a GenerateInput) -> Fut<'a, GenerationRecord> {
        Box::pin(async move {
            self.check_slug()?;
            let source = parse_definition(&input.source)?;
            let scope = self.company_scope();
            let body = generate_body(input)?.to_string();
            let key = generate_key(&body);
            let reply = self.fetch("/generate", Some(&key), Some(&body))?;
            let data = data_of(&reply.body)?;
            generation_of(&data, &source, scope.as_deref())
        })
    }

    fn generate_workspace<'a>(
        &'a self,
        input: &'a WorkspaceGenerateInput,
    ) -> Fut<'a, WorkspaceGenerationRecord> {
        Box::pin(async move {
            self.check_slug()?;
            let menu = parse_definition(&input.source)?;
            let document = parse_workspace_document(&input.workspace_draft, &menu)?;
            let scope = self.company_scope();
            if scope
                .as_deref()
                .is_some_and(|held| held != document.company_id.as_str())
            {
                return Err(MenuEditorError::Invalid(
                    "The supplementary workspace document belongs to another Company scope."
                        .to_owned(),
                ));
            }
            let body = workspace_generate_body(input)?.to_string();
            let key = workspace_generate_key(&body);
            if !valid_command_key(&key) {
                return Err(MenuEditorError::Invalid(
                    "a valid request key is required".into(),
                ));
            }
            let reply = self.fetch("/generate", Some(&key), Some(&body))?;
            let data = data_of(&reply.body)?;
            workspace_draft_of(&data, &menu, &document, scope.as_deref())
        })
    }

    fn publish_initial<'a>(&'a self, input: &'a PublishInput) -> Fut<'a, PublishGate> {
        Box::pin(async move {
            self.check_slug()?;
            let draft = parse_definition(&input.draft)?;
            let scope = self.company_scope();
            let body = publish_body(input, true)?.to_string();
            let key = publish_key(true, &body);
            let reply = self.fetch("/publish-initial", Some(&key), Some(&body))?;
            let data = data_of(&reply.body)?;
            gate_of(&data, &draft.id, Some(&draft.company_id), scope.as_deref())
        })
    }

    fn publish<'a>(&'a self, input: &'a PublishInput) -> Fut<'a, PublishGate> {
        Box::pin(async move {
            self.check_slug()?;
            let draft = parse_definition(&input.draft)?;
            let scope = self.company_scope();
            let body = publish_body(input, false)?.to_string();
            let key = publish_key(false, &body);
            let reply = self.fetch("/publish", Some(&key), Some(&body))?;
            let data = data_of(&reply.body)?;
            gate_of(&data, &draft.id, Some(&draft.company_id), scope.as_deref())
        })
    }

    fn invocation_evidence<'a>(&'a self) -> Fut<'a, Vec<InvocationEvidence>> {
        Box::pin(async move {
            self.check_slug()?;
            let scope = self.company_scope();
            let url = self.agents_url();
            let reply = self.fetch_url(&url, None, None)?;
            let data = data_of(&reply.body)?;
            invocations_of(&data, scope.as_deref())
        })
    }

    fn pending_review<'a>(&'a self, menu_id: &'a str) -> Fut<'a, PendingReview> {
        Box::pin(async move {
            self.check_menu(menu_id)?;
            let scope = self.company_scope();
            let suffix = format!("/{}/pending-review", escape(menu_id));
            let reply = self.fetch(&suffix, None, None)?;
            let data = data_of(&reply.body)?;
            pending_of(&data, menu_id, scope.as_deref())
        })
    }

    fn review_decision<'a>(
        &'a self,
        menu_id: &'a str,
        input: &'a ReviewInput,
    ) -> Fut<'a, PublishGate> {
        Box::pin(async move {
            self.check_menu(menu_id)?;
            let scope = self.company_scope();
            let body = review_body(input)?.to_string();
            let key = review_key(menu_id, &body);
            let suffix = format!("/{}/pending-review/decisions", escape(menu_id));
            let reply = self.fetch(&suffix, Some(&key), Some(&body))?;
            let data = data_of(&reply.body)?;
            gate_of(&data, menu_id, None, scope.as_deref())
        })
    }

    fn permission_impact<'a>(
        &'a self,
        menu_id: &'a str,
        input: &'a PermissionImpactInput,
    ) -> Fut<'a, PermissionImpact> {
        Box::pin(async move {
            self.check_menu(menu_id)?;
            let definition = parse_definition(&input.definition)?;
            let scope = self.company_scope();
            let body = permission_impact_body(input)?.to_string();
            let key = permission_impact_key(menu_id, &body);
            let suffix = format!("/{}/permission-impact", escape(menu_id));
            let reply = self.fetch(&suffix, Some(&key), Some(&body))?;
            let data = data_of(&reply.body)?;
            impact_of(&data, menu_id, &definition.company_id, scope.as_deref())
        })
    }

    fn submit<'a>(
        &'a self,
        menu_id: &'a str,
        input: &'a SubmissionInput,
    ) -> Fut<'a, SubmissionReceipt> {
        Box::pin(async move {
            self.check_menu(menu_id)?;
            let scope = self.company_scope();
            let body = submission_body(input)?.to_string();
            let key = submission_key(menu_id, &body);
            let suffix = format!("/{}/submissions", escape(menu_id));
            let reply = self.fetch(&suffix, Some(&key), Some(&body))?;
            let data = data_of(&reply.body)?;
            receipt_of(&data, menu_id, input.expected_version, scope.as_deref())
        })
    }

    fn submit_workspace_form<'a>(
        &'a self,
        input: &'a WorkspaceSubmissionInput,
    ) -> Fut<'a, SubmissionReceipt> {
        Box::pin(async move {
            self.check_slug()?;
            let Some(context) = self.workspace_context.as_ref() else {
                return Err(unavailable(
                    "Workspace form submissions are not configured for this workspace.",
                ));
            };
            let Some(actor) = self.workspace_actor.as_ref() else {
                return Err(unavailable(
                    "Workspace form submissions are not configured for this workspace.",
                ));
            };
            if actor.trim().is_empty() || actor.trim() != actor.as_str() || actor.len() > 256 {
                return Err(MenuEditorError::Invalid(
                    "Provide the exact current actor.".to_owned(),
                ));
            }
            if let Some(scope) = self.company_scope() {
                if scope != context.company() {
                    return Err(MenuEditorError::Invalid(
                        "Workspace company scope does not match the current context.".to_owned(),
                    ));
                }
            }
            if !bounded(&input.nonce, MAX_ID_CHARS) {
                return Err(MenuEditorError::Invalid(
                    "Provide a valid workspace submission nonce.".to_owned(),
                ));
            }
            let placeholder = ws::key_for(
                &self.slug,
                &input.workspace,
                &input.form,
                &input.nonce,
            );
            let Some(prelim) = ws::Req::new(
                self.slug.clone(),
                input.workspace.clone(),
                input.form.clone(),
                input.expected_menu_version,
                input.expected_document_version,
                input.values.clone(),
                placeholder,
            ) else {
                return Err(MenuEditorError::Invalid(
                    "Provide a valid workspace form submission.".to_owned(),
                ));
            };
            let Some(body) = ws::body(&prelim) else {
                return Err(MenuEditorError::Invalid(
                    "Provide a valid workspace form submission.".to_owned(),
                ));
            };
            let key = workspace_submission_key(
                &self.slug,
                &input.workspace,
                &input.form,
                &input.nonce,
                &body,
            );
            if !valid_command_key(&key) {
                return Err(MenuEditorError::Invalid(
                    "Provide a valid workspace submission nonce.".to_owned(),
                ));
            }
            let Some(req) = ws::Req::new(
                self.slug.clone(),
                input.workspace.clone(),
                input.form.clone(),
                input.expected_menu_version,
                input.expected_document_version,
                input.values.clone(),
                key,
            ) else {
                return Err(MenuEditorError::Invalid(
                    "Provide a valid workspace form submission.".to_owned(),
                ));
            };
            let headers = self.send_headers();
            let stamp = self.submit_guard.stamp();
            let guard = self.submit_guard.clone();
            let current = move || guard.is_current(stamp);
            let receipt = ws::submit_if_current(
                &self.transport,
                &self.base,
                &headers,
                context,
                actor,
                &req,
                &current,
            )
            .map_err(workspace_error)?;
            if receipt.company_id != context.company()
                || receipt.version != input.expected_menu_version
                || !binding(&receipt.collection)
                || core_ref(&receipt.collection)
            {
                return Err(MenuEditorError::Unavailable(format!(
                    "malformed row in menu editor response (idempotency-key {})",
                    req.key()
                )));
            }
            Ok(workspace_receipt(receipt))
        })
    }

    fn publish_workspace<'a>(
        &'a self,
        input: &'a WorkspacePublicationInput,
    ) -> Fut<'a, WorkspacePublicationReceipt> {
        Box::pin(async move { self.publication_post(input, false) })
    }

    fn rollback_workspace<'a>(
        &'a self,
        input: &'a WorkspacePublicationInput,
    ) -> Fut<'a, WorkspacePublicationReceipt> {
        Box::pin(async move { self.publication_post(input, true) })
    }

    fn workspace_preview<'a>(
        &'a self,
        menu_id: &'a str,
        version: i64,
    ) -> Fut<'a, WorkspaceDraftPreview> {
        Box::pin(async move { self.draft_preview_get(menu_id, version) })
    }

    fn reopen_workspace_draft<'a>(
        &'a self,
        input: &'a WorkspaceReopenInput,
    ) -> Fut<'a, WorkspaceDraftReopen> {
        Box::pin(async move { self.draft_reopen_post(input) })
    }

    fn submission_guard(&self) -> SubmissionGuard {
        self.submit_guard.clone()
    }

    fn invalidate_submissions(&self) {
        self.submit_guard.invalidate();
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
            let scope = self.company_scope();
            let suffix = format!(
                "/{}/submissions?version={}",
                escape(menu_id),
                expected_version
            );
            let reply = self.fetch(&suffix, None, None)?;
            let data = data_of(&reply.body)?;
            submission_rows_of(&data, menu_id, expected_version, scope.as_deref())
        })
    }

    fn published_workspace(&self, menu_id: &str) -> Result<String, String> {
        let unavailable = || PUBLISHED_WORKSPACE_UNAVAILABLE.to_owned();
        self.check_menu(menu_id).map_err(|_| unavailable())?;
        let Some(context) = self.workspace_context.as_ref() else {
            return Err(unavailable());
        };
        let Some(actor) = self.workspace_actor.as_ref() else {
            return Err(unavailable());
        };
        if actor.trim().is_empty() || actor.trim() != actor.as_str() || actor.len() > 256 {
            return Err(unavailable());
        }
        if let Some(scope) = self.company_scope() {
            if scope != context.company() {
                return Err(unavailable());
            }
        }
        let suffix = format!("/{}/published/workspace", escape(menu_id));
        let reply = self.fetch(&suffix, None, None).map_err(|_| unavailable())?;
        let data = data_of(&reply.body).map_err(|_| unavailable())?;
        published_workspace_of(&data).ok_or_else(unavailable)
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

    struct Flip {
        guard: SubmissionGuard,
        calls: Arc<Mutex<Vec<String>>>,
        body: String,
    }

    impl Transport for Flip {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            Err("unused".to_owned())
        }

        fn post(
            &self,
            url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            self.calls.lock().expect("calls lock").push(url.to_owned());
            self.guard.invalidate();
            Ok(TransportResponse {
                status: 200,
                body: self.body.clone(),
            })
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
                    "company".to_owned(),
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
        assert_eq!(header(headers, "x-erpx-requested-company"), Some("company"));
        assert_eq!(header(headers, "cookie"), Some("session=1"));
        assert_eq!(header(headers, "origin"), Some("http://127.0.0.1:4100"));
    }

    #[test]
    fn send_headers_strip_stale_workspace_scope_and_dedupe_requested_company() {
        let stub = Stub::new(vec![reply(200, &generation_reply())]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("x-erpx-workspace-branch".to_owned(), "stale-branch".to_owned()),
                (
                    "X-ERPX-Workspace-Department".to_owned(),
                    "stale-department".to_owned(),
                ),
                (
                    "x-erpx-requested-company".to_owned(),
                    "stale-co".to_owned(),
                ),
                ("authorization".to_owned(), "Bearer token".to_owned()),
                ("cookie".to_owned(), "session=1".to_owned()),
                (
                    "x-erpx-requested-company".to_owned(),
                    "company".to_owned(),
                ),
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
        assert_eq!(header(headers, "x-erpx-workspace-branch"), None);
        assert_eq!(header(headers, "x-erpx-workspace-department"), None);
        let requested: Vec<&str> = headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-requested-company"))
            .map(|(_, value)| value.as_str())
            .collect();
        assert_eq!(requested, vec!["company"]);
        assert_eq!(header(headers, "authorization"), Some("Bearer token"));
        assert_eq!(header(headers, "cookie"), Some("session=1"));
    }

    #[test]
    fn send_headers_strip_stale_context_record_on_get_and_post() {
        let held = || {
            vec![
                ("X-ERPX-CONTEXT-RECORD".to_owned(), "stale-1".to_owned()),
                ("x-erpx-context-record".to_owned(), "stale-2".to_owned()),
                ("X-ErPx-CoNtExT-ReCoRd".to_owned(), "stale-3".to_owned()),
                ("x-erpx-context-company".to_owned(), "forged".to_owned()),
                ("authorization".to_owned(), "Bearer token".to_owned()),
                ("cookie".to_owned(), "session=1".to_owned()),
                ("x-erpx-requested-company".to_owned(), "stale-co".to_owned()),
                ("x-erpx-requested-company".to_owned(), "company".to_owned()),
            ]
        };
        fn records<'a>(headers: &'a [(String, String)]) -> Vec<&'a str> {
            headers
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-record"))
                .map(|(_, value)| value.as_str())
                .collect()
        }
        let assert_clean = |headers: &[(String, String)]| {
            assert_eq!(records(headers), Vec::<&str>::new());
            assert!(headers
                .iter()
                .all(|(name, _)| !name.to_ascii_lowercase().starts_with("x-erpx-context-")));
            assert_eq!(header(headers, "authorization"), Some("Bearer token"));
            assert_eq!(header(headers, "cookie"), Some("session=1"));
            assert_eq!(header(headers, "x-erpx-requested-company"), Some("company"));
            assert_eq!(header(headers, "origin"), Some("http://127.0.0.1:4100"));
        };
        let stub = Stub::new(vec![reply(200, &generation_reply())]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", held(), stub);
        run(port.generate(&GenerateInput {
            source: source(),
            instruction: "Draft".to_owned(),
            synthetic_row_count: None,
        }))
        .expect("generation record");
        let calls = seen.calls.lock().expect("calls");
        assert_eq!(calls[0].0, "POST");
        assert_clean(&calls[0].2);
        assert!(header(&calls[0].2, "idempotency-key").is_some());
        drop(calls);
        let pending = r#"{"data":{"definition":{"id":"shift-record","companyId":"company","title":"Shift record","version":3,"state":"draft","storage":{"collection":"ext_shift_records"},"fields":[{"name":"note","label":"Note","kind":"text","required":true,"extensionField":"shift.note"}]},"gate":{"assessment":{"menuId":"shift-record","companyId":"company","publishedVersion":2,"draftVersion":3,"impact":{"level":"low","reasons":["title-changed"]},"contentHash":"abc"},"decision":"pending","actorId":null,"hasPublishPermission":true,"versionInUse":2,"outcome":"requires-review","reason":"awaiting-decision"}}}"#;
        let stub = Stub::new(vec![reply(200, pending)]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", held(), stub);
        run(port.pending_review("shift-record")).expect("pending review");
        let calls = seen.calls.lock().expect("calls");
        assert_eq!(calls[0].0, "GET");
        assert_clean(&calls[0].2);
        assert_eq!(header(&calls[0].2, "idempotency-key"), None);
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
    fn publish_gate_rejects_allowed_without_approval_proof() {
        let publish = |body: String| {
            let stub = Stub::new(vec![reply(200, &body)]);
            let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
            run(port.publish(&PublishInput {
                draft: source(),
                decision: "publish-approved".to_owned(),
                version_in_use: Some(2),
            }))
        };
        for body in [
            gate_reply().replace("\"approved-to-publish\"", "\"publish-denied\""),
            gate_reply().replace("\"decision\":\"publish-approved\"", "\"decision\":\"pending\""),
            gate_reply().replace(
                "\"hasPublishPermission\":true",
                "\"hasPublishPermission\":false",
            ),
            gate_reply().replace("\"actorId\":\"actor-1\"", "\"actorId\":null"),
            gate_reply().replace("\"actorId\":\"actor-1\"", "\"actorId\":\"  \""),
            gate_reply().replace("\"versionInUse\":2", "\"versionInUse\":9"),
        ] {
            let error = publish(body).expect_err("allowed without approval proof rejected");
            assert!(
                matches!(error, MenuEditorError::Unavailable(_)),
                "{error:?}"
            );
        }
        for reason in [
            "approval-route-not-satisfied",
            "self-approval-denied",
            "invalid-approval-routes",
        ] {
            let denied_reason = format!("\"{reason}\"");
            let body = gate_reply()
                .replace("\"allowed\"", "\"denied\"")
                .replace("\"approved-to-publish\"", denied_reason.as_str());
            let gate = publish(body).expect("approval-route denial parsed");
            assert_eq!(gate.outcome, "denied");
            assert_eq!(gate.reason, reason);
        }
    }

    #[test]
    fn reply_from_other_company_never_enters_scope() {
        let held = || {
            vec![
                ("x-erpx-requested-company".to_owned(), "other-company".to_owned()),
                ("x-erpx-requested-company".to_owned(), "company".to_owned()),
            ]
        };
        let input = || PublishInput {
            draft: source(),
            decision: "publish-approved".to_owned(),
            version_in_use: Some(2),
        };
        let stub = Stub::new(vec![reply(200, &gate_reply())]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", held(), stub);
        assert!(run(port.publish(&input())).is_ok());
        for body in [
            gate_reply().replace("\"companyId\":\"company\"", "\"companyId\":\"other-company\""),
            gate_reply().replace("\"menuId\":\"shift-record\"", "\"menuId\":\"other-menu\""),
        ] {
            let stub = Stub::new(vec![reply(200, &body)]);
            let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", held(), stub);
            let error = run(port.publish(&input())).expect_err("foreign gate rejected");
            assert!(matches!(error, MenuEditorError::Unavailable(_)), "{error:?}");
            assert!(!error.to_string().contains("other-company"));
        }
        let pending = r#"{"data":{"definition":{"id":"shift-record","companyId":"company","title":"Shift record","version":3,"state":"draft","storage":{"collection":"ext_shift_records"},"fields":[{"name":"note","label":"Note","kind":"text","required":true,"extensionField":"shift.note"}]},"gate":{"assessment":{"menuId":"shift-record","companyId":"company","publishedVersion":2,"draftVersion":3,"impact":{"level":"low","reasons":["title-changed"]},"contentHash":"abc"},"decision":"pending","actorId":null,"hasPublishPermission":true,"versionInUse":2,"outcome":"requires-review","reason":"awaiting-decision"}}}"#;
        let foreign_pending = pending.replace("\"companyId\":\"company\"", "\"companyId\":\"other-company\"");
        let stub = Stub::new(vec![reply(200, &foreign_pending)]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", held(), stub);
        let error = run(port.pending_review("shift-record")).expect_err("foreign pending rejected");
        assert!(matches!(error, MenuEditorError::Unavailable(_)), "{error:?}");
        assert!(!error.to_string().contains("other-company"));
        let receipt = r#"{"data":{"menuId":"shift-record","companyId":"company","version":2,"collection":"ext_shift_records","values":{"note":"done"},"extensionValues":{"shift.note":"done"}}}"#;
        let foreign_receipt = receipt.replace("\"companyId\":\"company\"", "\"companyId\":\"other-company\"");
        let stub = Stub::new(vec![reply(200, &foreign_receipt)]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", held(), stub);
        let error = run(port.submit(
            "shift-record",
            &SubmissionInput {
                expected_version: 2,
                values: serde_json::json!({"note": "done"}),
            },
        ))
        .expect_err("foreign receipt rejected");
        assert!(matches!(error, MenuEditorError::Unavailable(_)), "{error:?}");
        let rows = r#"{"data":{"items":[{"id":7,"menuId":"shift-record","companyId":"company","version":2,"actorId":"actor-1","values":{"note":"done"}}]}}"#;
        let foreign_rows = rows.replace("\"companyId\":\"company\"", "\"companyId\":\"other-company\"");
        let stub = Stub::new(vec![reply(200, &foreign_rows)]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", held(), stub);
        let error = run(port.list_submissions("shift-record", 2)).expect_err("foreign rows rejected");
        assert!(matches!(error, MenuEditorError::Unavailable(_)), "{error:?}");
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
        let core_bound = body.replace(
            "\"collection\":\"ext_shift_records\"",
            "\"collection\":\"records.core\"",
        );
        let stub = Stub::new(vec![reply(200, &core_bound)]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let error = run(port.submit(
            "shift-record",
            &SubmissionInput {
                expected_version: 2,
                values: serde_json::json!({"note": "done"}),
            },
        ))
        .expect_err("core collection receipt");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
    }

    fn workspace_context() -> Context {
        Context::new("company", "assignment-1", 1, 1, Some("main".to_owned()), None)
            .expect("workspace context")
    }

    fn workspace_input() -> WorkspaceSubmissionInput {
        WorkspaceSubmissionInput {
            workspace: "hr".to_owned(),
            form: "leave-form".to_owned(),
            expected_menu_version: 3,
            expected_document_version: 7,
            values: serde_json::json!({"note": "done", "days": 2}),
            nonce: "nonce-1".to_owned(),
        }
    }

    #[test]
    fn workspace_submission_unconfigured_writes_nothing() {
        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let error = run(port.submit_workspace_form(&workspace_input()))
            .expect_err("unconfigured workspace submission");
        assert!(matches!(error, MenuEditorError::Unavailable(_)), "{error:?}");
        assert!(seen.calls.lock().expect("calls").is_empty());
    }

    #[test]
    fn workspace_submission_posts_exact_wire_shape_and_actor() {
        let body = r#"{"data":{"menuId":"leave-menu","companyId":"company","version":3,"collection":"ext_leave","workspaceId":"hr","formId":"leave-form","actorId":"actor-1"}}"#;
        let stub = Stub::new(vec![reply(200, body)]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("x-erpx-requested-company".to_owned(), "company".to_owned()),
                ("x-erpx-context-company".to_owned(), "forged".to_owned()),
                ("x-erpx-receipt-version".to_owned(), "1".to_owned()),
                ("cookie".to_owned(), "session=1".to_owned()),
            ],
            stub,
        )
        .with_workspace_actor(workspace_context(), "actor-1");
        let receipt = run(port.submit_workspace_form(&workspace_input())).expect("receipt");
        assert_eq!(receipt.menu_id, "leave-menu");
        assert_eq!(receipt.company_id, "company");
        assert_eq!(receipt.version, 3);
        assert_eq!(receipt.collection, "ext_leave");
        assert!(receipt
            .values
            .as_object()
            .is_some_and(|values| values.is_empty()));
        assert!(receipt
            .extension_values
            .as_object()
            .is_some_and(|values| values.is_empty()));
        let calls = seen.calls.lock().expect("calls");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/workspaces/hr/forms/leave-form/submissions"
        );
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent body");
        assert_eq!(
            keys_of(&sent),
            BTreeSet::from([
                "expectedDocumentVersion".to_owned(),
                "expectedMenuVersion".to_owned(),
                "values".to_owned(),
            ])
        );
        assert_eq!(sent["expectedMenuVersion"], 3);
        assert_eq!(sent["expectedDocumentVersion"], 7);
        assert_eq!(sent["values"]["days"], 2);
        let headers = &calls[0].2;
        assert_eq!(
            header(headers, "idempotency-key"),
            Some(
                workspace_submission_key("acme", "hr", "leave-form", "nonce-1", &calls[0].3)
                    .as_str()
            )
        );
        assert_eq!(
            headers
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-receipt-version"))
                .map(|(_, value)| value.as_str())
                .collect::<Vec<_>>(),
            vec!["2"]
        );
        assert_eq!(header(headers, "x-erpx-context-user"), Some("actor-1"));
        assert_eq!(header(headers, "x-erpx-context-company"), Some("company"));
        assert_eq!(header(headers, "x-erpx-context-assignment"), Some("assignment-1"));
        assert_eq!(header(headers, "x-erpx-workspace-branch"), Some("main"));
        assert_eq!(header(headers, "cookie"), Some("session=1"));
    }

    #[test]
    fn workspace_submission_rejects_scope_version_and_conflict_without_write() {
        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let scoped = HttpMenuEditorPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("x-erpx-requested-company".to_owned(), "other".to_owned())],
            stub,
        )
        .with_workspace_actor(workspace_context(), "actor-1");
        let error = run(scoped.submit_workspace_form(&workspace_input()))
            .expect_err("company scope mismatch");
        assert!(matches!(error, MenuEditorError::Invalid(_)), "{error:?}");
        assert!(seen.calls.lock().expect("calls").is_empty());
        drop(seen);

        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let mut bad = workspace_input();
        bad.expected_document_version = 0;
        let error = run(port.submit_workspace_form(&bad)).expect_err("bad document version");
        assert!(matches!(error, MenuEditorError::Invalid(_)), "{error:?}");
        assert!(seen.calls.lock().expect("calls").is_empty());
        drop(seen);

        let stub = Stub::new(vec![reply(
            409,
            r#"{"error":{"code":"VERSION_CONFLICT","message":"stale"}}"#,
        )]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let error = run(port.submit_workspace_form(&workspace_input()))
            .expect_err("conflicting workspace submission");
        assert!(matches!(error, MenuEditorError::Conflict(_)), "{error:?}");

        let stale = r#"{"data":{"menuId":"leave-menu","companyId":"company","version":9,"collection":"ext_leave","workspaceId":"hr","formId":"leave-form","actorId":"actor-1"}}"#;
        let stub = Stub::new(vec![reply(200, stale)]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let error = run(port.submit_workspace_form(&workspace_input()))
            .expect_err("stale receipt version");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );

        for stale in [
            r#"{"data":{"menuId":"leave-menu","companyId":"company","version":3,"collection":"ext_leave","workspaceId":"other","formId":"leave-form","actorId":"actor-1"}}"#,
            r#"{"data":{"menuId":"leave-menu","companyId":"company","version":3,"collection":"ext_leave","workspaceId":"hr","formId":"other-form","actorId":"actor-1"}}"#,
            r#"{"data":{"menuId":"leave-menu","companyId":"other-company","version":3,"collection":"ext_leave","workspaceId":"hr","formId":"leave-form","actorId":"actor-1"}}"#,
        ] {
            let stub = Stub::new(vec![reply(200, stale)]);
            let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
                .with_workspace_actor(workspace_context(), "actor-1");
            let error = run(port.submit_workspace_form(&workspace_input()))
                .expect_err("stale receipt scope");
            assert!(
                matches!(error, MenuEditorError::Unavailable(_)),
                "{error:?}"
            );
        }
    }

    #[test]
    fn workspace_submission_key_binds_payload_and_rejects_blank_nonce() {
        let ok = r#"{"data":{"menuId":"leave-menu","companyId":"company","version":3,"collection":"ext_leave","workspaceId":"hr","formId":"leave-form","actorId":"actor-1"}}"#;
        let stub = Stub::new(vec![reply(200, ok), reply(200, ok), reply(200, ok)]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        run(port.submit_workspace_form(&workspace_input())).expect("first receipt");
        run(port.submit_workspace_form(&workspace_input())).expect("retry receipt");
        let mut edited = workspace_input();
        edited.values = serde_json::json!({"note": "done", "days": 3});
        run(port.submit_workspace_form(&edited)).expect("edited receipt");
        let calls = seen.calls.lock().expect("calls");
        assert_eq!(calls.len(), 3);
        let keys: Vec<Option<String>> = calls
            .iter()
            .map(|call| header(&call.2, "idempotency-key").map(str::to_owned))
            .collect();
        assert_eq!(keys[0], keys[1]);
        assert_ne!(keys[0], keys[2]);
        drop(calls);
        for nonce in ["", "  "] {
            let mut blank = workspace_input();
            blank.nonce = nonce.to_owned();
            let error = run(port.submit_workspace_form(&blank)).expect_err("blank nonce");
            assert!(matches!(error, MenuEditorError::Invalid(_)), "{error:?}");
        }
        assert_eq!(seen.calls.lock().expect("calls").len(), 3);
        drop(seen);

        let stale = r#"{"data":{"menuId":"leave-menu","companyId":"company","version":9,"collection":"ext_leave","workspaceId":"hr","formId":"leave-form","actorId":"actor-1"}}"#;
        let stub = Stub::new(vec![reply(200, stale)]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let error = run(port.submit_workspace_form(&workspace_input()))
            .expect_err("malformed success");
        let sent = serde_json::json!({
            "expectedDocumentVersion": 7,
            "expectedMenuVersion": 3,
            "values": serde_json::json!({"note": "done", "days": 2}),
        })
        .to_string();
        let key = workspace_submission_key("acme", "hr", "leave-form", "nonce-1", &sent);
        let needle = format!("idempotency-key {key}");
        assert!(
            matches!(&error, MenuEditorError::Unavailable(message) if message.contains(needle.as_str())),
            "{error:?}"
        );
    }

    #[test]
    fn workspace_submission_rejects_malformed_proof_without_downgrade() {
        let sent = serde_json::json!({
            "expectedDocumentVersion": 7,
            "expectedMenuVersion": 3,
            "values": serde_json::json!({"note": "done", "days": 2}),
        })
        .to_string();
        let key = workspace_submission_key("acme", "hr", "leave-form", "nonce-1", &sent);
        let needle = format!("idempotency-key {key}");
        for malformed in [
            r#"{"data":{"menuId":"leave-menu","companyId":"company","version":3,"collection":"ext_leave","workspaceId":"hr","formId":"leave-form"}}"#,
            r#"{"data":{"menuId":"leave-menu","companyId":"company","version":3,"collection":"ext_leave","workspaceId":"hr","formId":"leave-form","actorId":"actor-2"}}"#,
            r#"{"data":{"menuId":"leave-menu","companyId":"company","version":3,"collection":"ext_leave","workspaceId":"hr","formId":"leave-form","actorId":"actor-1","unexpected":true}}"#,
            r#"{"data":{"menuId":"leave-menu","companyId":"company","version":3,"collection":"records.core","workspaceId":"hr","formId":"leave-form","actorId":"actor-1"}}"#,
            r#"{"data":{"menuId":"leave-menu","companyId":"company","version":3,"collection":"_core_records","workspaceId":"hr","formId":"leave-form","actorId":"actor-1"}}"#,
            r#"{"data":{"menuId":"leave-menu","companyId":"company","version":3,"collection":"Ext_Leave","workspaceId":"hr","formId":"leave-form","actorId":"actor-1"}}"#,
        ] {
            let stub = Stub::new(vec![reply(200, malformed)]);
            let seen = stub.clone();
            let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
                .with_workspace_actor(workspace_context(), "actor-1");
            let error = run(port.submit_workspace_form(&workspace_input()))
                .expect_err("malformed proof rejected");
            assert!(
                matches!(&error, MenuEditorError::Unavailable(message) if message.contains(needle.as_str())),
                "{error:?}"
            );
            let calls = seen.calls.lock().expect("calls");
            assert_eq!(calls.len(), 1);
            assert_eq!(
                header(&calls[0].2, "x-erpx-receipt-version"),
                Some("2")
            );
            drop(calls);
        }
    }

    #[test]
    fn workspace_submission_failure_returns_no_receipt() {
        let sent = serde_json::json!({
            "expectedDocumentVersion": 7,
            "expectedMenuVersion": 3,
            "values": serde_json::json!({"note": "done", "days": 2}),
        })
        .to_string();
        let key = workspace_submission_key("acme", "hr", "leave-form", "nonce-1", &sent);
        let needle = format!("idempotency-key {key}");
        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let error = run(port.submit_workspace_form(&workspace_input()))
            .expect_err("transport failure yields no receipt");
        assert!(
            matches!(&error, MenuEditorError::Unavailable(message) if message.contains(needle.as_str())),
            "{error:?}"
        );
        assert_eq!(seen.calls.lock().expect("calls").len(), 1);
        drop(seen);
        let stub = Stub::new(vec![reply(
            422,
            r#"{"error":{"code":"VALIDATION_FAILED","message":"bad values"}}"#,
        )]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let error = run(port.submit_workspace_form(&workspace_input()))
            .expect_err("invalid submission yields no receipt");
        assert!(
            matches!(&error, MenuEditorError::Invalid(message) if message.contains(needle.as_str())),
            "{error:?}"
        );
        assert_eq!(seen.calls.lock().expect("calls").len(), 1);
    }

    #[test]
    fn workspace_submission_unknown_session_expiry_keeps_outcome_unknown() {
        let sent = serde_json::json!({
            "expectedDocumentVersion": 7,
            "expectedMenuVersion": 3,
            "values": serde_json::json!({"note": "done", "days": 2}),
        })
        .to_string();
        let key = workspace_submission_key("acme", "hr", "leave-form", "nonce-1", &sent);
        let needle = format!("idempotency-key {key}");
        let stub = Stub::new(vec![reply(
            503,
            r#"{"error":{"code":"SESSION_EXPIRED","message":"session gone"}}"#,
        )]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let error = run(port.submit_workspace_form(&workspace_input()))
            .expect_err("unknown session expiry after write attempt");
        assert!(
            matches!(&error, MenuEditorError::Unavailable(message) if message.contains(needle.as_str())),
            "{error:?}"
        );
        assert_eq!(seen.calls.lock().expect("calls").len(), 1);
        drop(seen);
        let stub = Stub::new(vec![reply(
            401,
            r#"{"error":{"code":"SESSION_EXPIRED","message":"session gone"}}"#,
        )]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let error = run(port.submit_workspace_form(&workspace_input()))
            .expect_err("rejected session expiry");
        assert!(
            matches!(error, MenuEditorError::Unauthorized),
            "{error:?}"
        );
        assert_eq!(seen.calls.lock().expect("calls").len(), 1);
    }

    #[test]
    fn workspace_submission_guard_blocks_stale_and_allows_current() {
        let ok = r#"{"data":{"menuId":"leave-menu","companyId":"company","version":3,"collection":"ext_leave","workspaceId":"hr","formId":"leave-form","actorId":"actor-1"}}"#;
        let stub = Stub::new(vec![reply(200, ok)]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let guard = port.submission_guard();
        let stamp = guard.stamp();
        assert!(guard.is_current(stamp));
        let receipt = run(port.submit_workspace_form_if_current(
            &workspace_input(),
            &guard,
            stamp,
        ))
        .expect("current guarded receipt");
        assert_eq!(receipt.version, 3);
        assert_eq!(seen.calls.lock().expect("calls").len(), 1);
        drop(seen);
        let before = guard.stamp();
        port.invalidate_submissions();
        assert_ne!(guard.stamp(), before);
        assert!(!guard.is_current(before));

        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let guard = port.submission_guard();
        let stamp = guard.stamp();
        guard.invalidate();
        let error = run(port.submit_workspace_form_if_current(
            &workspace_input(),
            &guard,
            stamp,
        ))
        .expect_err("stale guarded submission");
        assert!(
            matches!(&error, MenuEditorError::Unavailable(message) if message.contains("stale or malformed submission receipt")),
            "{error:?}"
        );
        assert!(seen.calls.lock().expect("calls").is_empty());
    }

    #[test]
    fn workspace_submission_guard_rejects_response_after_invalidation_during_post() {
        let ok = r#"{"data":{"menuId":"leave-menu","companyId":"company","version":3,"collection":"ext_leave","workspaceId":"hr","formId":"leave-form","actorId":"actor-1"}}"#;
        let guard = SubmissionGuard::new();
        let calls = Arc::new(Mutex::new(Vec::new()));
        let flip = Flip {
            guard: guard.clone(),
            calls: calls.clone(),
            body: ok.to_owned(),
        };
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], flip)
            .with_workspace_actor(workspace_context(), "actor-1")
            .with_submission_guard(guard.clone());
        let error = run(port.submit_workspace_form(&workspace_input()))
            .expect_err("response after invalidation rejected");
        let sent = serde_json::json!({
            "expectedDocumentVersion": 7,
            "expectedMenuVersion": 3,
            "values": serde_json::json!({"note": "done", "days": 2}),
        })
        .to_string();
        let key = workspace_submission_key("acme", "hr", "leave-form", "nonce-1", &sent);
        let needle = format!("idempotency-key {key}");
        assert!(
            matches!(&error, MenuEditorError::Unavailable(message) if message.contains("stale or malformed submission receipt") && message.contains(needle.as_str())),
            "{error:?}"
        );
        assert_eq!(calls.lock().expect("calls").len(), 1);
    }

    #[test]
    fn published_workspace_gets_scoped_envelope_url_and_fails_closed() {
        let envelope = r#"{"menuVersion":3,"pageId":"page-main","document":{"id":"workspace-shift","title":"Shift workspace","version":1,"pages":[{"id":"page-main","title":"Main","route":"ext/shift-record","nodes":[{"kind":"form","id":"node-form","label":"Shift note","fieldIds":["note"]}]}]}}"#;
        let body = format!("{{\"data\":{envelope}}}");
        let stub = Stub::new(vec![reply(200, &body)]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("x-erpx-requested-company".to_owned(), "company".to_owned()),
                ("x-erpx-context-company".to_owned(), "forged".to_owned()),
                ("cookie".to_owned(), "session=1".to_owned()),
            ],
            stub,
        )
        .with_workspace_actor(workspace_context(), "actor-1");
        let wire = port
            .published_workspace("shift-record")
            .expect("published workspace");
        assert_eq!(
            serde_json::from_str::<Value>(&wire).expect("wire value"),
            serde_json::from_str::<Value>(envelope).expect("envelope value")
        );
        let calls = seen.calls.lock().expect("calls");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/agent/supplementary-menus/shift-record/published/workspace"
        );
        assert_eq!(
            header(&calls[0].2, "x-erpx-requested-company"),
            Some("company")
        );
        assert_eq!(header(&calls[0].2, "cookie"), Some("session=1"));
        assert_eq!(
            header(&calls[0].2, "origin"),
            Some("http://127.0.0.1:4100")
        );
        assert_eq!(header(&calls[0].2, "idempotency-key"), None);
        assert!(calls[0]
            .2
            .iter()
            .all(|(name, _)| !name.to_ascii_lowercase().starts_with("x-erpx-context-")));
        drop(calls);
        drop(seen);

        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![(
                "x-erpx-requested-company".to_owned(),
                "company".to_owned(),
            )],
            stub,
        );
        assert_eq!(
            port.published_workspace("shift-record"),
            Err(PUBLISHED_WORKSPACE_UNAVAILABLE.to_owned())
        );
        assert!(seen.calls.lock().expect("calls").is_empty());
        drop(seen);

        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![(
                "x-erpx-requested-company".to_owned(),
                "other-company".to_owned(),
            )],
            stub,
        )
        .with_workspace_actor(workspace_context(), "actor-1");
        assert_eq!(
            port.published_workspace("shift-record"),
            Err(PUBLISHED_WORKSPACE_UNAVAILABLE.to_owned())
        );
        assert!(seen.calls.lock().expect("calls").is_empty());
        drop(seen);

        let stub = Stub::new(vec![reply(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"denied"}}"#,
        )]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        assert_eq!(
            port.published_workspace("shift-record"),
            Err(PUBLISHED_WORKSPACE_UNAVAILABLE.to_owned())
        );

        let absent = envelope.replace("\"pageId\":\"page-main\"", "\"pageId\":\"page-absent\"");
        let stub = Stub::new(vec![reply(200, &format!("{{\"data\":{absent}}}"))]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        assert_eq!(
            port.published_workspace("shift-record"),
            Err(PUBLISHED_WORKSPACE_UNAVAILABLE.to_owned())
        );

        assert_eq!(
            Down.published_workspace("shift-record"),
            Err(PUBLISHED_WORKSPACE_UNAVAILABLE.to_owned())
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
        for extension_field in ["shift.core.note", "shift.note.core"] {
            let mut nested = source();
            nested["fields"][0]["extensionField"] = serde_json::json!(extension_field);
            assert!(parse_definition(&nested).is_err(), "{extension_field}");
        }
        let mut nested_collection = source();
        nested_collection["storage"]["collection"] = serde_json::json!("records.core");
        assert!(parse_definition(&nested_collection).is_err());
        let mut ext_collection = source();
        ext_collection["storage"]["collection"] = serde_json::json!("ext_core_records");
        assert!(parse_definition(&ext_collection).is_ok());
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

    fn workspace_document() -> Value {
        serde_json::json!({
            "id": "shift-workspace",
            "companyId": "company",
            "title": "Shift workspace",
            "version": 1,
            "state": "draft",
            "menuId": "shift-record",
            "pages": [{
                "id": "shift-main",
                "title": "Main",
                "route": "shifts/main",
                "children": [{
                    "id": "node-note",
                    "component": "menu_field_value",
                    "field": "note",
                    "label": "Note",
                    "children": [{
                        "id": "node-text",
                        "component": "text",
                        "text": "Shift notes"
                    }]
                }]
            }]
        })
    }

    fn workspace_generate_input() -> WorkspaceGenerateInput {
        WorkspaceGenerateInput {
            source: source(),
            workspace_draft: workspace_document(),
            instruction: "Draft a shift workspace".to_owned(),
            synthetic_row_count: None,
        }
    }

    fn workspace_reply() -> String {
        r#"{"data":{"workspaceDraft":{"definition":{"id":"shift-workspace","companyId":"company","title":"Shift workspace","version":1,"state":"draft","menuId":"shift-record","pages":[{"id":"shift-main","title":"Main","route":"shifts/main","children":[{"id":"node-note","component":"menu_field_value","field":"note","label":"Note"}]}]},"provenance":{"snapshotId":"snap-1","funding":"byok","provider":"prov","model":"m1","feature":"workspace-generation","connectionId":null,"revision":3,"settingsVersion":1,"sourceVersion":1,"menuVersion":2}}}}"#
            .to_owned()
    }

    #[test]
    fn workspace_generate_body_is_closed_and_requires_draft() {
        let body = workspace_generate_body(&workspace_generate_input()).expect("workspace body");
        assert_eq!(
            keys_of(&body),
            BTreeSet::from([
                "instruction".to_owned(),
                "source".to_owned(),
                "workspaceDraft".to_owned()
            ])
        );
        assert_eq!(body["workspaceDraft"]["id"], "shift-workspace");
        assert_eq!(body["workspaceDraft"]["pages"][0]["route"], "shifts/main");
        let counted = workspace_generate_body(&WorkspaceGenerateInput {
            synthetic_row_count: Some(3),
            ..workspace_generate_input()
        })
        .expect("workspace body with count");
        assert_eq!(counted["syntheticRowCount"], 3);
        for claim in ["actorId", "companyId", "hasPublishPermission", "funding"] {
            assert!(body.get(claim).is_none(), "closed body leaked {claim}");
        }
        let mut unknown = workspace_document();
        unknown["actorId"] = serde_json::json!("forged");
        assert!(
            workspace_generate_body(&WorkspaceGenerateInput {
                workspace_draft: unknown,
                ..workspace_generate_input()
            })
            .is_err()
        );
        let mut unbound = workspace_document();
        unbound["pages"][0]["children"][0]["field"] = serde_json::json!("amount");
        assert!(
            workspace_generate_body(&WorkspaceGenerateInput {
                workspace_draft: unbound,
                ..workspace_generate_input()
            })
            .is_err()
        );
        let mut core_route = workspace_document();
        core_route["pages"][0]["route"] = serde_json::json!("core/main");
        assert!(
            workspace_generate_body(&WorkspaceGenerateInput {
                workspace_draft: core_route,
                ..workspace_generate_input()
            })
            .is_err()
        );
        let mut wrong_menu = workspace_document();
        wrong_menu["menuId"] = serde_json::json!("other-menu");
        assert!(
            workspace_generate_body(&WorkspaceGenerateInput {
                workspace_draft: wrong_menu,
                ..workspace_generate_input()
            })
            .is_err()
        );
        let mut raw_props = workspace_document();
        raw_props["pages"][0]["children"][0]["props"] =
            serde_json::json!({"rows": [{"note": "secret"}]});
        assert!(
            workspace_generate_body(&WorkspaceGenerateInput {
                workspace_draft: raw_props,
                ..workspace_generate_input()
            })
            .is_err()
        );
    }

    #[test]
    fn workspace_generate_posts_and_parses() {
        let stub = Stub::new(vec![reply(200, &workspace_reply())]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let record = run(port.generate_workspace(&workspace_generate_input())).expect("workspace draft");
        assert_eq!(record.draft.definition.id, "shift-workspace");
        assert_eq!(record.draft.definition.state, "draft");
        assert_eq!(record.draft.provenance.feature, WORKSPACE_GENERATION_FEATURE);
        assert_eq!(record.draft.provenance.funding, "byok");
        let calls = seen.calls.lock().expect("calls");
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/agent/supplementary-menus/generate"
        );
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some(workspace_generate_key(&calls[0].3).as_str())
        );
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent body");
        assert_eq!(
            keys_of(&sent),
            BTreeSet::from([
                "instruction".to_owned(),
                "source".to_owned(),
                "workspaceDraft".to_owned()
            ])
        );
        drop(calls);
        for forged in [
            workspace_reply().replace("\"state\":\"draft\"", "\"state\":\"published\""),
            workspace_reply().replace("\"version\":1,\"state\":\"draft\"", "\"version\":9,\"state\":\"draft\""),
            workspace_reply().replace("\"menuId\":\"shift-record\"", "\"menuId\":\"other\""),
            workspace_reply().replace("\"funding\":\"byok\"", "\"funding\":\"stolen\""),
            workspace_reply().replace(
                "\"feature\":\"workspace-generation\"",
                "\"feature\":\"menu-generation\""
            ),
            workspace_reply().replace("\"sourceVersion\":1", "\"sourceVersion\":7"),
            generation_reply(),
        ] {
            let stub = Stub::new(vec![reply(200, &forged)]);
            let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
            let error = run(port.generate_workspace(&workspace_generate_input()))
                .expect_err("invalid workspace draft rejected");
            assert!(
                matches!(error, MenuEditorError::Unavailable(_)),
                "{error:?}"
            );
        }
    }

    fn evidence_reply() -> String {
        serde_json::json!({
            "data": {
                "invocations": [{
                    "id": "ai-1",
                    "session_id": "as-1",
                    "turn_id": "turn-1",
                    "company_id": "company",
                    "user_id": "user-1",
                    "agent_version_id": "av-1",
                    "question_digest": "q".repeat(64),
                    "sources_digest": "s".repeat(64),
                    "outcome": "succeeded",
                    "input_tokens": 12,
                    "output_tokens": 3,
                    "error": null,
                    "created_at": 1700000000000i64
                }, {
                    "id": "ai-2",
                    "turn_id": "turn-2",
                    "company_id": "company",
                    "agent_version_id": null,
                    "outcome": "failed",
                    "created_at": 1700000001000i64
                }],
                "sessions": []
            }
        })
        .to_string()
    }

    #[test]
    fn invocation_evidence_gets_scoped_url_and_parses_rows() {
        let stub = Stub::new(vec![reply(200, &evidence_reply())]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("x-erpx-requested-company".to_owned(), "company".to_owned())],
            stub,
        );
        let rows = run(port.invocation_evidence()).expect("evidence rows");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, "ai-1");
        assert_eq!(rows[0].outcome, "succeeded");
        assert_eq!(rows[0].turn_id, "turn-1");
        assert_eq!(rows[0].created_at, 1700000000000);
        assert_eq!(rows[0].agent_version_id.as_deref(), Some("av-1"));
        assert_eq!(rows[1].agent_version_id, None);
        let calls = seen.calls.lock().expect("calls");
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/agents?view=evidence"
        );
        assert_eq!(header(&calls[0].2, "origin"), Some("http://127.0.0.1:4100"));
    }

    #[test]
    fn invocation_evidence_rejects_bad_outcome_scope_and_overflow() {
        for forged in [
            evidence_reply().replace("\"succeeded\"", "\"cancelled\""),
            evidence_reply().replace("\"company\"", "\"other\""),
            evidence_reply().replace("\"ai-1\"", "\"ai-2\""),
        ] {
            let stub = Stub::new(vec![reply(200, &forged)]);
            let port = HttpMenuEditorPort::new(
                "http://127.0.0.1:4100",
                "acme",
                vec![("x-erpx-requested-company".to_owned(), "company".to_owned())],
                stub,
            );
            let error = run(port.invocation_evidence()).expect_err("malformed evidence rejected");
            assert!(matches!(error, MenuEditorError::Unavailable(_)), "{error:?}");
        }
        let many: Vec<Value> = (0..=MAX_INVOCATIONS)
            .map(|n| serde_json::json!({"id": format!("ai-{n}"), "turn_id": "t", "company_id": "company", "agent_version_id": null, "outcome": "failed", "created_at": 1}))
            .collect();
        let body = serde_json::json!({"data": {"invocations": many}}).to_string();
        let stub = Stub::new(vec![reply(200, &body)]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert!(run(port.invocation_evidence()).is_err());
    }

    #[test]
    fn default_invocation_evidence_is_unavailable() {
        let port = Down;
        let error = run(port.invocation_evidence()).expect_err("unavailable");
        assert!(matches!(error, MenuEditorError::Unavailable(_)), "{error:?}");
    }

    #[test]
    fn default_workspace_generate_is_unavailable() {
        let port = Down;
        let error = run(port.generate_workspace(&workspace_generate_input())).expect_err("unavailable");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
    }

    fn publication_input() -> WorkspacePublicationInput {
        WorkspacePublicationInput {
            workspace: "hr".to_owned(),
            candidate_version: 3,
            expected_pointer_version: 2,
        }
    }

    fn publication_reply() -> String {
        r#"{"data":{"companyId":"company","workspaceId":"hr","menuId":"leave-menu","candidateVersion":3,"candidateHash":"candidate-hash","baselineVersion":2,"baselineHash":"baseline-hash","pointerVersion":3,"actorId":"actor-1"}}"#
            .to_owned()
    }

    fn publication_key_for(input: &WorkspacePublicationInput, rollback: bool) -> String {
        let body = workspace_publication_body(input)
            .expect("publication body")
            .to_string();
        workspace_publication_key(rollback, "acme", &input.workspace, &body)
    }

    #[test]
    fn workspace_publication_body_is_closed_and_bounded() {
        let body = workspace_publication_body(&publication_input()).expect("body");
        assert_eq!(
            keys_of(&body),
            BTreeSet::from([
                "candidateVersion".to_owned(),
                "expectedPointerVersion".to_owned()
            ])
        );
        assert_eq!(body["candidateVersion"], 3);
        assert_eq!(body["expectedPointerVersion"], 2);
        for claim in ["actorId", "companyId", "workspaceId", "rollback"] {
            assert!(body.get(claim).is_none(), "closed body leaked {claim}");
        }
        let mut edge = publication_input();
        edge.candidate_version = SAFE_INT;
        edge.expected_pointer_version = SAFE_INT;
        assert!(workspace_publication_body(&edge).is_ok());
        for candidate_version in [0, -1, SAFE_INT + 1] {
            let mut bad = publication_input();
            bad.candidate_version = candidate_version;
            assert!(
                workspace_publication_body(&bad).is_err(),
                "candidate {candidate_version}"
            );
        }
        for expected_pointer_version in [-1, SAFE_INT + 1] {
            let mut bad = publication_input();
            bad.expected_pointer_version = expected_pointer_version;
            assert!(
                workspace_publication_body(&bad).is_err(),
                "pointer {expected_pointer_version}"
            );
        }
        for workspace in ["", "  ", "hr ", "a/b", "a b", "a?b"] {
            let mut bad = publication_input();
            bad.workspace = workspace.to_owned();
            assert!(
                workspace_publication_body(&bad).is_err(),
                "workspace {workspace:?}"
            );
        }
        let mut long = publication_input();
        long.workspace = "x".repeat(MAX_ID_CHARS + 1);
        assert!(workspace_publication_body(&long).is_err());
    }

    #[test]
    fn workspace_publication_key_binds_operation_holding_workspace_and_body() {
        let input = publication_input();
        let body = workspace_publication_body(&input).expect("body").to_string();
        let key = workspace_publication_key(false, "acme", &input.workspace, &body);
        assert_eq!(key, workspace_publication_key(false, "acme", "hr", &body));
        assert!(valid_command_key(&key));
        assert_ne!(
            key,
            workspace_publication_key(true, "acme", &input.workspace, &body)
        );
        assert_ne!(
            key,
            workspace_publication_key(false, "other", &input.workspace, &body)
        );
        assert_ne!(
            key,
            workspace_publication_key(false, "acme", "other", &body)
        );
        assert_ne!(key, workspace_publication_key(false, "acme", "hr", "{}"));
    }

    #[test]
    fn publish_workspace_posts_exact_contract_and_parses_receipt() {
        let input = publication_input();
        let stub = Stub::new(vec![reply(200, &publication_reply())]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("x-erpx-requested-company".to_owned(), "company".to_owned()),
                ("x-erpx-context-company".to_owned(), "forged".to_owned()),
                ("x-erpx-context-user".to_owned(), "forged".to_owned()),
                ("origin".to_owned(), "https://evil.example".to_owned()),
                ("x-erpx-receipt-version".to_owned(), "1".to_owned()),
                (
                    "x-erpx-workspace-branch".to_owned(),
                    "stale-branch".to_owned(),
                ),
                ("cookie".to_owned(), "session=1".to_owned()),
            ],
            stub,
        )
        .with_workspace_actor(workspace_context(), "actor-1");
        let receipt = run(port.publish_workspace(&input)).expect("publication receipt");
        assert_eq!(receipt.company_id, "company");
        assert_eq!(receipt.workspace_id, "hr");
        assert_eq!(receipt.menu_id, "leave-menu");
        assert_eq!(receipt.candidate_version, 3);
        assert_eq!(receipt.candidate_hash, "candidate-hash");
        assert_eq!(receipt.baseline_version, 2);
        assert_eq!(receipt.baseline_hash, "baseline-hash");
        assert_eq!(receipt.pointer_version, 3);
        assert_eq!(receipt.actor_id, "actor-1");
        let calls = seen.calls.lock().expect("calls");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/workspaces/hr/publications"
        );
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent body");
        assert_eq!(
            keys_of(&sent),
            BTreeSet::from([
                "candidateVersion".to_owned(),
                "expectedPointerVersion".to_owned()
            ])
        );
        assert_eq!(sent["candidateVersion"], 3);
        assert_eq!(sent["expectedPointerVersion"], 2);
        let headers = &calls[0].2;
        assert_eq!(
            header(headers, "idempotency-key"),
            Some(publication_key_for(&input, false).as_str())
        );
        assert_eq!(header(headers, "content-type"), Some("application/json"));
        assert_eq!(header(headers, "origin"), Some("http://127.0.0.1:4100"));
        assert_eq!(header(headers, "x-erpx-receipt-version"), None);
        assert_eq!(
            headers
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-company"))
                .map(|(_, value)| value.as_str())
                .collect::<Vec<_>>(),
            vec!["company"]
        );
        assert_eq!(header(headers, "x-erpx-context-user"), Some("actor-1"));
        assert_eq!(header(headers, "x-erpx-context-assignment"), Some("assignment-1"));
        assert_eq!(header(headers, "x-erpx-workspace-branch"), Some("main"));
        assert_eq!(header(headers, "cookie"), Some("session=1"));
    }

    #[test]
    fn rollback_workspace_posts_to_rollbacks_and_parses_receipt() {
        let input = WorkspacePublicationInput {
            workspace: "hr".to_owned(),
            candidate_version: 1,
            expected_pointer_version: 2,
        };
        let body = r#"{"data":{"companyId":"company","workspaceId":"hr","menuId":"leave-menu","candidateVersion":1,"candidateHash":"baseline-hash","baselineVersion":2,"baselineHash":"candidate-hash","pointerVersion":3,"actorId":"actor-1"}}"#;
        let stub = Stub::new(vec![reply(200, body)]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let receipt = run(port.rollback_workspace(&input)).expect("rollback receipt");
        assert_eq!(receipt.candidate_version, 1);
        assert_eq!(receipt.baseline_version, 2);
        assert_eq!(receipt.pointer_version, 3);
        assert_eq!(receipt.workspace_id, "hr");
        let calls = seen.calls.lock().expect("calls");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/workspaces/hr/rollbacks"
        );
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some(publication_key_for(&input, true).as_str())
        );
    }

    #[test]
    fn workspace_publication_unconfigured_scope_and_input_write_nothing() {
        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        for rollback in [false, true] {
            let error = if rollback {
                run(port.rollback_workspace(&publication_input()))
            } else {
                run(port.publish_workspace(&publication_input()))
            }
            .expect_err("unconfigured publication");
            assert!(matches!(error, MenuEditorError::Unavailable(_)), "{error:?}");
        }
        assert!(seen.calls.lock().expect("calls").is_empty());
        drop(seen);

        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let scoped = HttpMenuEditorPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("x-erpx-requested-company".to_owned(), "other".to_owned())],
            stub,
        )
        .with_workspace_actor(workspace_context(), "actor-1");
        let error = run(scoped.publish_workspace(&publication_input()))
            .expect_err("company scope mismatch");
        assert!(matches!(error, MenuEditorError::Invalid(_)), "{error:?}");
        assert!(seen.calls.lock().expect("calls").is_empty());
        drop(seen);

        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let padded = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), " actor-1");
        let error = run(padded.publish_workspace(&publication_input()))
            .expect_err("padded actor");
        assert!(matches!(error, MenuEditorError::Invalid(_)), "{error:?}");
        assert!(seen.calls.lock().expect("calls").is_empty());
        drop(seen);

        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let mut bad_version = publication_input();
        bad_version.candidate_version = 0;
        let error = run(port.publish_workspace(&bad_version)).expect_err("bad candidate");
        assert!(matches!(error, MenuEditorError::Invalid(_)), "{error:?}");
        let mut bad_workspace = publication_input();
        bad_workspace.workspace = "a/b".to_owned();
        let error = run(port.rollback_workspace(&bad_workspace)).expect_err("bad workspace");
        assert!(matches!(error, MenuEditorError::Invalid(_)), "{error:?}");
        assert!(seen.calls.lock().expect("calls").is_empty());
    }

    #[test]
    fn workspace_publication_rejects_stale_receipts_without_leaking() {
        let input = publication_input();
        let needle = format!("idempotency-key {}", publication_key_for(&input, false));
        let good = publication_reply();
        for stale in [
            good.replace("\"workspaceId\":\"hr\"", "\"workspaceId\":\"other\""),
            good.replace("\"companyId\":\"company\"", "\"companyId\":\"other\""),
            good.replace("\"actorId\":\"actor-1\"", "\"actorId\":\"actor-2\""),
            good.replace("\"candidateVersion\":3", "\"candidateVersion\":2"),
            good.replace("\"pointerVersion\":3", "\"pointerVersion\":4"),
            good.replace(
                "\"candidateHash\":\"candidate-hash\"",
                "\"candidateHash\":\" \"",
            ),
            good.replace(
                "\"actorId\":\"actor-1\"}}",
                "\"actorId\":\"actor-1\",\"unexpected\":true}}",
            ),
        ] {
            let stub = Stub::new(vec![reply(200, &stale)]);
            let seen = stub.clone();
            let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
                .with_workspace_actor(workspace_context(), "actor-1");
            let error = run(port.publish_workspace(&input)).expect_err("stale receipt");
            assert!(
                matches!(&error, MenuEditorError::Unavailable(message) if message.contains(needle.as_str())),
                "{error:?}"
            );
            assert_eq!(seen.calls.lock().expect("calls").len(), 1);
            drop(seen);
        }
    }

    #[test]
    fn workspace_publication_error_mapping_keeps_code_and_key() {
        let input = publication_input();
        let needle = format!("idempotency-key {}", publication_key_for(&input, false));
        for (status, body, kind, code) in [
            (
                403,
                r#"{"error":{"code":"WORKSPACE_PUBLICATION_ACTOR_FORBIDDEN","message":"Use the authenticated user."}}"#,
                "forbidden",
                "WORKSPACE_PUBLICATION_ACTOR_FORBIDDEN",
            ),
            (
                403,
                r#"{"error":{"code":"WORKSPACE_PUBLICATION_SCOPE_REQUIRED","message":"Use the current Company."}}"#,
                "forbidden",
                "WORKSPACE_PUBLICATION_SCOPE_REQUIRED",
            ),
            (
                409,
                r#"{"error":{"code":"WORK_CONTEXT_CHANGED","message":"Your work role changed."}}"#,
                "conflict",
                "WORK_CONTEXT_CHANGED",
            ),
            (
                422,
                r#"{"error":{"code":"WORKSPACE_PUBLICATION_HTTP_INVALID","message":"Provide bounded workspace publication versions."}}"#,
                "invalid",
                "WORKSPACE_PUBLICATION_HTTP_INVALID",
            ),
            (
                404,
                r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
                "not-found",
                "NOT_FOUND",
            ),
            (
                401,
                r#"{"error":{"code":"SESSION_EXPIRED","message":"session gone"}}"#,
                "unauthorized",
                "SESSION_EXPIRED",
            ),
            (
                503,
                r#"{"error":{"code":"SESSION_EXPIRED","message":"session gone"}}"#,
                "unavailable",
                "SESSION_EXPIRED",
            ),
        ] {
            let stub = Stub::new(vec![reply(status, body)]);
            let seen = stub.clone();
            let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
                .with_workspace_actor(workspace_context(), "actor-1");
            let error = run(port.publish_workspace(&input)).expect_err("publication error");
            match kind {
                "forbidden" => assert!(
                    matches!(&error, MenuEditorError::Forbidden(message) if message.contains(code) && message.contains(needle.as_str())),
                    "{error:?}"
                ),
                "conflict" => assert!(
                    matches!(&error, MenuEditorError::Conflict(message) if message.contains(code) && message.contains(needle.as_str())),
                    "{error:?}"
                ),
                "invalid" => assert!(
                    matches!(&error, MenuEditorError::Invalid(message) if message.contains(code) && message.contains(needle.as_str())),
                    "{error:?}"
                ),
                "not-found" => {
                    assert!(matches!(error, MenuEditorError::NotFound), "{error:?}")
                }
                "unauthorized" => {
                    assert!(matches!(error, MenuEditorError::Unauthorized), "{error:?}")
                }
                _ => assert!(
                    matches!(&error, MenuEditorError::Unavailable(message) if message.contains(code) && message.contains(needle.as_str())),
                    "{error:?}"
                ),
            }
            assert_eq!(seen.calls.lock().expect("calls").len(), 1);
            drop(seen);
        }
        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let error = run(port.publish_workspace(&input)).expect_err("transport failure");
        assert!(
            matches!(&error, MenuEditorError::Unavailable(message) if message.contains(needle.as_str())),
            "{error:?}"
        );
        assert_eq!(seen.calls.lock().expect("calls").len(), 1);
    }

    #[test]
    fn workspace_publication_guard_blocks_stale_and_allows_current() {
        let input = publication_input();
        let stub = Stub::new(vec![reply(200, &publication_reply())]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let guard = port.submission_guard();
        let stamp = guard.stamp();
        let receipt = run(port.publish_workspace_if_current(&input, &guard, stamp))
            .expect("current guarded receipt");
        assert_eq!(receipt.pointer_version, 3);
        assert_eq!(seen.calls.lock().expect("calls").len(), 1);
        drop(seen);
        let stub = Stub::new(vec![reply(
            200,
            &publication_reply().replace("\"candidateVersion\":3", "\"candidateVersion\":1"),
        )]);
        let seen = stub.clone();
        let rollback_input = WorkspacePublicationInput {
            workspace: "hr".to_owned(),
            candidate_version: 1,
            expected_pointer_version: 2,
        };
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let guard = port.submission_guard();
        let stamp = guard.stamp();
        let receipt = run(port.rollback_workspace_if_current(&rollback_input, &guard, stamp))
            .expect("current guarded rollback");
        assert_eq!(receipt.candidate_version, 1);
        assert_eq!(seen.calls.lock().expect("calls").len(), 1);
        drop(seen);
        let before = guard.stamp();
        port.invalidate_submissions();
        assert_ne!(guard.stamp(), before);
        assert!(!guard.is_current(before));

        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let guard = port.submission_guard();
        let stamp = guard.stamp();
        guard.invalidate();
        let error = run(port.publish_workspace_if_current(&input, &guard, stamp))
            .expect_err("stale guarded publication");
        assert!(
            matches!(&error, MenuEditorError::Unavailable(message) if message.contains("stale or malformed submission receipt")),
            "{error:?}"
        );
        let error = run(port.rollback_workspace_if_current(&input, &guard, stamp))
            .expect_err("stale guarded rollback");
        assert!(
            matches!(&error, MenuEditorError::Unavailable(message) if message.contains("stale or malformed submission receipt")),
            "{error:?}"
        );
        assert!(seen.calls.lock().expect("calls").is_empty());
    }

    #[test]
    fn workspace_publication_guard_rejects_response_after_invalidation_during_post() {
        let input = publication_input();
        let guard = SubmissionGuard::new();
        let calls = Arc::new(Mutex::new(Vec::new()));
        let flip = Flip {
            guard: guard.clone(),
            calls: calls.clone(),
            body: publication_reply(),
        };
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], flip)
            .with_workspace_actor(workspace_context(), "actor-1")
            .with_submission_guard(guard.clone());
        let error = run(port.publish_workspace(&input))
            .expect_err("response after invalidation rejected");
        let needle = format!("idempotency-key {}", publication_key_for(&input, false));
        assert!(
            matches!(&error, MenuEditorError::Unavailable(message) if message.contains("stale or malformed submission receipt") && message.contains(needle.as_str())),
            "{error:?}"
        );
        assert_eq!(calls.lock().expect("calls").len(), 1);
    }

    #[test]
    fn default_workspace_publication_methods_are_unavailable() {
        let port = Down;
        let error = run(port.publish_workspace(&publication_input())).expect_err("unavailable");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
        let error = run(port.rollback_workspace(&publication_input())).expect_err("unavailable");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
    }

    fn reopen_input() -> WorkspaceReopenInput {
        WorkspaceReopenInput {
            workspace: "hr".to_owned(),
            candidate_version: 2,
        }
    }

    fn reopen_reply() -> String {
        r#"{"data":{"companyId":"company","workspaceId":"hr","menuId":"leave-menu","version":2,"document":{"id":"hr","companyId":"company","title":"HR workspace","version":2,"state":"draft","menuId":"leave-menu","pages":[{"id":"page-main","title":"Main","route":"ext/hr","children":[{"id":"node-1","component":"section","label":"Details"}]}]},"createdBy":"actor-1","createdAt":10,"actorId":"actor-1"}}"#
            .to_owned()
    }

    fn reopen_key_for(input: &WorkspaceReopenInput) -> String {
        let body = workspace_reopen_body(input).expect("reopen body").to_string();
        workspace_reopen_key("acme", &input.workspace, &body)
    }

    fn preview_envelope() -> &'static str {
        r#"{"id":"hr","title":"HR workspace","version":2,"pages":[{"id":"page-main","title":"Main","route":"ext/hr","nodes":[{"kind":"text","id":"node-1","label":"Details","text":"Shift note"}]}]}"#
    }

    #[test]
    fn workspace_reopen_body_is_closed_and_bounded() {
        let body = workspace_reopen_body(&reopen_input()).expect("reopen body");
        assert_eq!(
            keys_of(&body),
            BTreeSet::from(["candidateVersion".to_owned()])
        );
        assert_eq!(body["candidateVersion"], 2);
        for claim in ["actorId", "companyId", "workspaceId", "expectedPointerVersion"] {
            assert!(body.get(claim).is_none(), "closed body leaked {claim}");
        }
        let key = workspace_reopen_key("acme", "hr", &body.to_string());
        assert!(valid_command_key(&key));
        assert_ne!(key, workspace_reopen_key("other", "hr", &body.to_string()));
        assert_ne!(key, workspace_reopen_key("acme", "other", &body.to_string()));
        assert_ne!(key, workspace_reopen_key("acme", "hr", "{}"));
        for candidate_version in [0, -1, SAFE_INT + 1] {
            let mut bad = reopen_input();
            bad.candidate_version = candidate_version;
            assert!(
                workspace_reopen_body(&bad).is_err(),
                "candidate {candidate_version}"
            );
        }
        for workspace in ["", "  ", "hr ", "a/b", "a b", "a?b"] {
            let mut bad = reopen_input();
            bad.workspace = workspace.to_owned();
            assert!(workspace_reopen_body(&bad).is_err(), "workspace {workspace:?}");
        }
        let mut edge = reopen_input();
        edge.candidate_version = SAFE_INT;
        assert!(workspace_reopen_body(&edge).is_ok());
    }

    #[test]
    fn reopen_workspace_draft_posts_exact_contract_and_parses_document() {
        let input = reopen_input();
        let stub = Stub::new(vec![reply(200, &reopen_reply())]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("x-erpx-requested-company".to_owned(), "company".to_owned()),
                ("x-erpx-context-company".to_owned(), "forged".to_owned()),
                ("origin".to_owned(), "https://evil.example".to_owned()),
                ("x-erpx-receipt-version".to_owned(), "1".to_owned()),
                (
                    "x-erpx-workspace-branch".to_owned(),
                    "stale-branch".to_owned(),
                ),
                ("cookie".to_owned(), "session=1".to_owned()),
            ],
            stub,
        )
        .with_workspace_actor(workspace_context(), "actor-1");
        let reopened = run(port.reopen_workspace_draft(&input)).expect("reopened draft");
        assert_eq!(reopened.company_id, "company");
        assert_eq!(reopened.workspace_id, "hr");
        assert_eq!(reopened.menu_id, "leave-menu");
        assert_eq!(reopened.version, 2);
        assert_eq!(reopened.created_by, "actor-1");
        assert_eq!(reopened.created_at, 10);
        assert_eq!(reopened.actor_id, "actor-1");
        assert_eq!(reopened.document.id, "hr");
        assert_eq!(reopened.document.state, "draft");
        assert_eq!(reopened.document.version, 2);
        assert_eq!(reopened.document.pages[0].route, "ext/hr");
        let calls = seen.calls.lock().expect("calls");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/workspaces/hr/reopens"
        );
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent body");
        assert_eq!(keys_of(&sent), BTreeSet::from(["candidateVersion".to_owned()]));
        assert_eq!(sent["candidateVersion"], 2);
        let headers = &calls[0].2;
        assert_eq!(
            header(headers, "idempotency-key"),
            Some(reopen_key_for(&input).as_str())
        );
        assert_eq!(header(headers, "content-type"), Some("application/json"));
        assert_eq!(header(headers, "origin"), Some("http://127.0.0.1:4100"));
        assert_eq!(header(headers, "x-erpx-receipt-version"), None);
        assert_eq!(
            headers
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-company"))
                .map(|(_, value)| value.as_str())
                .collect::<Vec<_>>(),
            vec!["company"]
        );
        assert_eq!(header(headers, "x-erpx-context-user"), Some("actor-1"));
        assert_eq!(header(headers, "x-erpx-context-assignment"), Some("assignment-1"));
        assert_eq!(header(headers, "x-erpx-workspace-branch"), Some("main"));
        assert_eq!(header(headers, "cookie"), Some("session=1"));
    }

    #[test]
    fn workspace_preview_gets_versioned_url_and_returns_wire() {
        let body = format!("{{\"data\":{}}}", preview_envelope());
        let stub = Stub::new(vec![reply(200, &body)]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("x-erpx-requested-company".to_owned(), "company".to_owned()),
                ("x-erpx-context-company".to_owned(), "forged".to_owned()),
                ("cookie".to_owned(), "session=1".to_owned()),
            ],
            stub,
        )
        .with_workspace_actor(workspace_context(), "actor-1");
        let preview = run(port.workspace_preview("leave-menu", 2)).expect("draft preview");
        assert_eq!(preview.version, 2);
        assert_eq!(
            serde_json::from_str::<Value>(&preview.wire).expect("preview wire"),
            serde_json::from_str::<Value>(preview_envelope()).expect("preview envelope")
        );
        let calls = seen.calls.lock().expect("calls");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/agent/supplementary-menus/leave-menu/workspace-preview?version=2"
        );
        assert_eq!(calls[0].3, "");
        assert_eq!(header(&calls[0].2, "idempotency-key"), None);
        assert_eq!(
            header(&calls[0].2, "x-erpx-requested-company"),
            Some("company")
        );
        assert_eq!(header(&calls[0].2, "cookie"), Some("session=1"));
        assert_eq!(header(&calls[0].2, "origin"), Some("http://127.0.0.1:4100"));
        assert!(calls[0]
            .2
            .iter()
            .all(|(name, _)| !name.to_ascii_lowercase().starts_with("x-erpx-context-")));
    }

    #[test]
    fn draft_preview_and_reopen_unconfigured_scope_and_input_write_nothing() {
        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let error = run(port.reopen_workspace_draft(&reopen_input()))
            .expect_err("unconfigured reopen");
        assert!(matches!(error, MenuEditorError::Unavailable(_)), "{error:?}");
        let error = run(port.workspace_preview("leave-menu", 2)).expect_err("unconfigured preview");
        assert!(matches!(error, MenuEditorError::Unavailable(_)), "{error:?}");
        assert!(seen.calls.lock().expect("calls").is_empty());
        drop(seen);

        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let scoped = HttpMenuEditorPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("x-erpx-requested-company".to_owned(), "other".to_owned())],
            stub,
        )
        .with_workspace_actor(workspace_context(), "actor-1");
        let error = run(scoped.reopen_workspace_draft(&reopen_input()))
            .expect_err("reopen scope mismatch");
        assert!(matches!(error, MenuEditorError::Invalid(_)), "{error:?}");
        let error = run(scoped.workspace_preview("leave-menu", 2))
            .expect_err("preview scope mismatch");
        assert!(matches!(error, MenuEditorError::Invalid(_)), "{error:?}");
        assert!(seen.calls.lock().expect("calls").is_empty());
        drop(seen);

        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let padded = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), " actor-1");
        let error = run(padded.reopen_workspace_draft(&reopen_input()))
            .expect_err("reopen padded actor");
        assert!(matches!(error, MenuEditorError::Invalid(_)), "{error:?}");
        let error = run(padded.workspace_preview("leave-menu", 2))
            .expect_err("preview padded actor");
        assert!(matches!(error, MenuEditorError::Invalid(_)), "{error:?}");
        assert!(seen.calls.lock().expect("calls").is_empty());
        drop(seen);

        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        for version in [0, -1, SAFE_INT + 1] {
            let error = run(port.workspace_preview("leave-menu", version))
                .expect_err("bad preview version");
            assert!(matches!(error, MenuEditorError::Invalid(_)), "{error:?}");
        }
        let mut bad_version = reopen_input();
        bad_version.candidate_version = 0;
        let error = run(port.reopen_workspace_draft(&bad_version)).expect_err("bad reopen");
        assert!(matches!(error, MenuEditorError::Invalid(_)), "{error:?}");
        let mut bad_workspace = reopen_input();
        bad_workspace.workspace = "a/b".to_owned();
        let error = run(port.reopen_workspace_draft(&bad_workspace)).expect_err("bad workspace");
        assert!(matches!(error, MenuEditorError::Invalid(_)), "{error:?}");
        assert!(seen.calls.lock().expect("calls").is_empty());
    }

    #[test]
    fn workspace_reopen_rejects_stale_receipts_without_leaking() {
        let input = reopen_input();
        let needle = format!("idempotency-key {}", reopen_key_for(&input));
        let good = reopen_reply();
        for stale in [
            good.replace("\"workspaceId\":\"hr\"", "\"workspaceId\":\"other\""),
            good.replace("\"companyId\":\"company\"", "\"companyId\":\"other\""),
            good.replace("\"createdBy\":\"actor-1\"", "\"createdBy\":\"actor-2\""),
            good.replace("\"actorId\":\"actor-1\"", "\"actorId\":\"actor-2\""),
            good.replace("\"version\":2,\"document\"", "\"version\":3,\"document\""),
            good.replace("\"createdAt\":10", "\"createdAt\":0"),
            good.replace("\"state\":\"draft\"", "\"state\":\"published\""),
            good.replace(
                "\"menuId\":\"leave-menu\",\"pages\"",
                "\"menuId\":\"other-menu\",\"pages\"",
            ),
            good.replace(
                "\"actorId\":\"actor-1\"}}",
                "\"actorId\":\"actor-1\",\"unexpected\":true}}",
            ),
        ] {
            let stub = Stub::new(vec![reply(200, &stale)]);
            let seen = stub.clone();
            let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
                .with_workspace_actor(workspace_context(), "actor-1");
            let error = run(port.reopen_workspace_draft(&input)).expect_err("stale reopen");
            assert!(
                matches!(&error, MenuEditorError::Unavailable(message) if message.contains(needle.as_str())),
                "{error:?}"
            );
            assert_eq!(seen.calls.lock().expect("calls").len(), 1);
            drop(seen);
        }
    }

    #[test]
    fn workspace_reopen_error_mapping_keeps_code_and_key() {
        let input = reopen_input();
        let needle = format!("idempotency-key {}", reopen_key_for(&input));
        for (status, body, kind, code) in [
            (
                403,
                r#"{"error":{"code":"WORKSPACE_DRAFT_ACTOR_FORBIDDEN","message":"Reopen only your own saved draft."}}"#,
                "forbidden",
                "WORKSPACE_DRAFT_ACTOR_FORBIDDEN",
            ),
            (
                409,
                r#"{"error":{"code":"WORKSPACE_DRAFT_NOT_REOPENABLE","message":"Reopen only a saved draft."}}"#,
                "conflict",
                "WORKSPACE_DRAFT_NOT_REOPENABLE",
            ),
            (
                422,
                r#"{"error":{"code":"WORKSPACE_PUBLICATION_HTTP_INVALID","message":"Provide a bounded workspace draft version."}}"#,
                "invalid",
                "WORKSPACE_PUBLICATION_HTTP_INVALID",
            ),
            (
                404,
                r#"{"error":{"code":"WORKSPACE_DRAFT_NOT_FOUND","message":"Not found."}}"#,
                "not-found",
                "WORKSPACE_DRAFT_NOT_FOUND",
            ),
            (
                401,
                r#"{"error":{"code":"SESSION_EXPIRED","message":"session gone"}}"#,
                "unauthorized",
                "SESSION_EXPIRED",
            ),
        ] {
            let stub = Stub::new(vec![reply(status, body)]);
            let seen = stub.clone();
            let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
                .with_workspace_actor(workspace_context(), "actor-1");
            let error = run(port.reopen_workspace_draft(&input)).expect_err("reopen error");
            match kind {
                "forbidden" => assert!(
                    matches!(&error, MenuEditorError::Forbidden(message) if message.contains(code) && message.contains(needle.as_str())),
                    "{error:?}"
                ),
                "conflict" => assert!(
                    matches!(&error, MenuEditorError::Conflict(message) if message.contains(code) && message.contains(needle.as_str())),
                    "{error:?}"
                ),
                "invalid" => assert!(
                    matches!(&error, MenuEditorError::Invalid(message) if message.contains(code) && message.contains(needle.as_str())),
                    "{error:?}"
                ),
                "not-found" => {
                    assert!(matches!(error, MenuEditorError::NotFound), "{error:?}")
                }
                _ => {
                    assert!(matches!(error, MenuEditorError::Unauthorized), "{error:?}")
                }
            }
            assert_eq!(seen.calls.lock().expect("calls").len(), 1);
            drop(seen);
        }
    }

    #[test]
    fn workspace_preview_rejects_stale_version_and_maps_not_found() {
        let envelope = preview_envelope();
        for stale in [
            envelope.replace("\"version\":2", "\"version\":3"),
            envelope.replace("\"id\":\"hr\"", "\"id\":\"\""),
            envelope.replace(
                "\"version\":2,\"pages\"",
                "\"version\":2,\"unexpected\":true,\"pages\"",
            ),
        ] {
            let stub = Stub::new(vec![reply(200, &format!("{{\"data\":{stale}}}"))]);
            let seen = stub.clone();
            let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
                .with_workspace_actor(workspace_context(), "actor-1");
            let error = run(port.workspace_preview("leave-menu", 2)).expect_err("stale preview");
            assert!(
                matches!(error, MenuEditorError::Unavailable(_)),
                "{error:?}"
            );
            assert_eq!(seen.calls.lock().expect("calls").len(), 1);
            drop(seen);
        }
        let stub = Stub::new(vec![reply(
            404,
            r#"{"error":{"code":"MENU_WORKSPACE_PREVIEW_NOT_FOUND","message":"Not found."}}"#,
        )]);
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let error = run(port.workspace_preview("leave-menu", 2)).expect_err("preview not found");
        assert!(matches!(error, MenuEditorError::NotFound), "{error:?}");
    }

    #[test]
    fn draft_preview_and_reopen_guards_block_stale_and_allow_current() {
        let input = reopen_input();
        let stub = Stub::new(vec![reply(200, &reopen_reply())]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let guard = port.submission_guard();
        let stamp = guard.stamp();
        let reopened = run(port.reopen_workspace_draft_if_current(&input, &guard, stamp))
            .expect("current guarded reopen");
        assert_eq!(reopened.version, 2);
        assert_eq!(seen.calls.lock().expect("calls").len(), 1);
        drop(seen);

        let stub = Stub::new(vec![reply(
            200,
            &format!("{{\"data\":{}}}", preview_envelope()),
        )]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let guard = port.submission_guard();
        let stamp = guard.stamp();
        let preview = run(port.workspace_preview_if_current("leave-menu", 2, &guard, stamp))
            .expect("current guarded preview");
        assert_eq!(preview.version, 2);
        assert_eq!(seen.calls.lock().expect("calls").len(), 1);
        drop(seen);

        let stub = Stub::new(vec![]);
        let seen = stub.clone();
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
            .with_workspace_actor(workspace_context(), "actor-1");
        let guard = port.submission_guard();
        let stamp = guard.stamp();
        guard.invalidate();
        let error = run(port.reopen_workspace_draft_if_current(&input, &guard, stamp))
            .expect_err("stale guarded reopen");
        assert!(
            matches!(&error, MenuEditorError::Unavailable(message) if message.contains("stale or malformed submission receipt")),
            "{error:?}"
        );
        let error = run(port.workspace_preview_if_current("leave-menu", 2, &guard, stamp))
            .expect_err("stale guarded preview");
        assert!(
            matches!(&error, MenuEditorError::Unavailable(message) if message.contains("stale or malformed submission receipt")),
            "{error:?}"
        );
        assert!(seen.calls.lock().expect("calls").is_empty());
    }

    #[test]
    fn workspace_reopen_guard_rejects_response_after_invalidation_during_post() {
        let input = reopen_input();
        let guard = SubmissionGuard::new();
        let calls = Arc::new(Mutex::new(Vec::new()));
        let flip = Flip {
            guard: guard.clone(),
            calls: calls.clone(),
            body: reopen_reply(),
        };
        let port = HttpMenuEditorPort::new("http://127.0.0.1:4100", "acme", vec![], flip)
            .with_workspace_actor(workspace_context(), "actor-1")
            .with_submission_guard(guard.clone());
        let error = run(port.reopen_workspace_draft(&input))
            .expect_err("reopen response after invalidation rejected");
        let needle = format!("idempotency-key {}", reopen_key_for(&input));
        assert!(
            matches!(&error, MenuEditorError::Unavailable(message) if message.contains("stale or malformed submission receipt") && message.contains(needle.as_str())),
            "{error:?}"
        );
        assert_eq!(calls.lock().expect("calls").len(), 1);
    }

    #[test]
    fn default_workspace_preview_and_reopen_are_unavailable() {
        let port = Down;
        let error = run(port.workspace_preview("leave-menu", 2)).expect_err("unavailable");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
        let error = run(port.reopen_workspace_draft(&reopen_input())).expect_err("unavailable");
        assert!(
            matches!(error, MenuEditorError::Unavailable(_)),
            "{error:?}"
        );
    }
}
