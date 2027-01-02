use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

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

pub(crate) const OUTCOMES: [&str; 3] = ["allowed", "requires-review", "denied"];

pub(crate) const GATE_REASONS: [&str; 12] = [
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

pub(crate) const IMPACT_LEVELS: [&str; 4] = ["low", "medium", "high", "unknown"];

pub(crate) const IMPACT_REASONS: [&str; 23] = [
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

pub(crate) const ACCESS_ACTIONS: [&str; 3] = ["read", "write", "export"];

pub(crate) const FIELD_KINDS: [&str; 5] = ["text", "number", "money", "boolean", "date"];

pub(crate) const DEFINITION_STATES: [&str; 3] = ["draft", "published", "disabled"];

pub(crate) const MAX_ID_CHARS: usize = 180;

pub(crate) const MAX_TITLE_CHARS: usize = 200;

pub(crate) const MAX_LABEL_CHARS: usize = 120;

pub(crate) const MAX_NAME_CHARS: usize = 64;

pub(crate) const MAX_BINDING_CHARS: usize = 80;

pub(crate) const MAX_FIELDS: usize = 100;

pub(crate) const MAX_AUDIENCE: usize = 8;

pub(crate) const MAX_AUDIENCE_CHARS: usize = 64;

pub(crate) const MAX_SUBMISSION_ROWS: usize = 50;

pub(crate) const SAFE_INT: i64 = 9_007_199_254_740_991;

pub const WORKSPACE_GENERATION_FEATURE: &str = "workspace-generation";

pub(crate) const MAX_PAGES: usize = 20;

pub(crate) const MAX_NODES: usize = 200;

pub(crate) const MAX_DEPTH: usize = 8;

pub(crate) const MAX_CHILDREN: usize = 20;

pub(crate) const MAX_PROPS: usize = 16;

pub(crate) const MAX_TEXT_CHARS: usize = 4000;

pub(crate) const MAX_ROUTE_CHARS: usize = 180;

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

pub(crate) fn unavailable(message: &str) -> MenuEditorError {
    MenuEditorError::Unavailable(message.to_owned())
}

pub(crate) fn stale_submission() -> MenuEditorError {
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
