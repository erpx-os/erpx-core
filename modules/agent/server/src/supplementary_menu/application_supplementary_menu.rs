use crate::transport::application_transport::GeneratedJson;
use crate::supplementary_menu::menu_impact::{
    MenuApprovalRoute, MenuApprovalRouteKind, MenuApprover, MenuHumanDecision,
    MenuImpactAssessment, MenuImpactDecision, MenuImpactLevel, MenuImpactReason, PermissionImpact,
    classify_menu_impact, permission_impact, verify_menu_approval,
};
use crate::quota::domain_quota::FundingSource;
use crate::supplementary_menu::schema_projection::{FieldAccess, ProjectedSchema, project_schema};
use crate::supplementary_menu::domain_supplementary_menu::{
    ApprovedFields, MAX_FIELDS, MenuDefinition, MenuDefinitionState, MenuFieldKind, MenuSubmission,
    MenuSubmissionValue, ValidatedMenuSubmission, identifier,
};
use crate::supplementary_menu::synthetic_rows::{SyntheticRow, synthetic_rows};
use crate::transport::domain_transport::{
    AiContentPart, AiEndpoint, AiGatewayScope, AiMessage, AiMessageContent, loopback_base_url,
};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;

pub fn parse_menu_definition(
    value: &Value,
    approved_extension_fields: &BTreeSet<String>,
) -> Result<MenuDefinition, BusinessError> {
    let definition = MenuDefinition::parse(value)?;
    definition.validate(approved_extension_fields)?;
    Ok(definition)
}

pub fn validate_menu_definition(
    definition: &MenuDefinition,
    approved_extension_fields: &BTreeSet<String>,
) -> Result<(), BusinessError> {
    definition.validate(approved_extension_fields)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MenuPublishOutcome {
    Allowed,
    RequiresReview,
    Denied,
}

impl MenuPublishOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Allowed => "allowed",
            Self::RequiresReview => "requires-review",
            Self::Denied => "denied",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MenuPublishGateReason {
    IdentityMismatch,
    HighImpact,
    PublishDenied,
    UnknownImpact,
    AwaitingDecision,
    #[serde(rename = "missing-publish-permission", alias = "missing-permission")]
    MissingPermission,
    MissingActor,
    MoneyWriteDenied,
    ApprovedToPublish,
    ApprovalRouteNotSatisfied,
    SelfApprovalDenied,
    InvalidApprovalRoutes,
}

impl MenuPublishGateReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::IdentityMismatch => "identity-mismatch",
            Self::HighImpact => "high-impact",
            Self::PublishDenied => "publish-denied",
            Self::UnknownImpact => "unknown-impact",
            Self::AwaitingDecision => "awaiting-decision",
            Self::MissingPermission => "missing-publish-permission",
            Self::MissingActor => "missing-actor",
            Self::MoneyWriteDenied => "money-write-denied",
            Self::ApprovedToPublish => "approved-to-publish",
            Self::ApprovalRouteNotSatisfied => "approval-route-not-satisfied",
            Self::SelfApprovalDenied => "self-approval-denied",
            Self::InvalidApprovalRoutes => "invalid-approval-routes",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MenuPublishGate {
    pub assessment: MenuImpactAssessment,
    pub decision: MenuHumanDecision,
    pub actor_id: Option<String>,
    pub has_publish_permission: bool,
    pub version_in_use: i64,
    pub outcome: MenuPublishOutcome,
    pub reason: MenuPublishGateReason,
}

fn identity_matches(assessment: &MenuImpactAssessment, decision: &MenuImpactDecision) -> bool {
    decision.assessment == *assessment && decision.version_in_use == assessment.published_version
}

fn has_actor(decision: &MenuImpactDecision) -> bool {
    decision
        .actor_id
        .as_deref()
        .is_some_and(|actor| !actor.trim().is_empty())
}

fn approval_gate_reason(error: &BusinessError) -> MenuPublishGateReason {
    match error.code {
        "MENU_APPROVAL_ROUTE_NOT_SATISFIED" => MenuPublishGateReason::ApprovalRouteNotSatisfied,
        "MENU_APPROVAL_SEPARATION_OF_DUTIES" => MenuPublishGateReason::SelfApprovalDenied,
        "MENU_APPROVAL_STALE_DECISION" => MenuPublishGateReason::IdentityMismatch,
        "MENU_APPROVAL_UNTRUSTED_APPROVER" => MenuPublishGateReason::MissingActor,
        _ => MenuPublishGateReason::InvalidApprovalRoutes,
    }
}

fn approver_for(
    assessment: &MenuImpactAssessment,
    decision: &MenuImpactDecision,
    approver_roles: &BTreeSet<String>,
    organization_approver: bool,
) -> MenuApprover {
    MenuApprover {
        actor_id: decision.actor_id.clone().unwrap_or_default(),
        company_id: assessment.company_id.clone(),
        roles: approver_roles.clone(),
        organization_approver,
    }
}

pub fn gate_menu_publish(
    assessment: &MenuImpactAssessment,
    decision: &MenuImpactDecision,
    has_publish_permission: bool,
) -> MenuPublishGate {
    gate_menu_publish_routed(
        assessment,
        decision,
        has_publish_permission,
        &BTreeSet::new(),
        false,
        None,
    )
}

pub fn gate_menu_publish_routed(
    assessment: &MenuImpactAssessment,
    decision: &MenuImpactDecision,
    has_publish_permission: bool,
    approver_roles: &BTreeSet<String>,
    organization_approver: bool,
    author_id: Option<&str>,
) -> MenuPublishGate {
    let (outcome, reason) = if !identity_matches(assessment, decision) {
        (
            MenuPublishOutcome::Denied,
            MenuPublishGateReason::IdentityMismatch,
        )
    } else if assessment.impact.level == MenuImpactLevel::High
        && !assessment
            .routes
            .iter()
            .any(|route| route.kind == MenuApprovalRouteKind::Organization)
    {
        (
            MenuPublishOutcome::Denied,
            MenuPublishGateReason::HighImpact,
        )
    } else if decision.decision == MenuHumanDecision::PublishDenied {
        (
            MenuPublishOutcome::Denied,
            MenuPublishGateReason::PublishDenied,
        )
    } else if decision.decision != MenuHumanDecision::PublishApproved {
        (
            MenuPublishOutcome::RequiresReview,
            if assessment.impact.level == MenuImpactLevel::Unknown {
                MenuPublishGateReason::UnknownImpact
            } else {
                MenuPublishGateReason::AwaitingDecision
            },
        )
    } else if !has_publish_permission {
        (
            MenuPublishOutcome::Denied,
            MenuPublishGateReason::MissingPermission,
        )
    } else if !has_actor(decision) {
        (
            MenuPublishOutcome::Denied,
            MenuPublishGateReason::MissingActor,
        )
    } else {
        let approver = approver_for(assessment, decision, approver_roles, organization_approver);
        match verify_menu_approval(assessment, decision, &approver, author_id) {
            Ok(())
                if assessment.impact.level == MenuImpactLevel::High
                    && !assessment
                        .routes
                        .iter()
                        .any(|route| route.kind == MenuApprovalRouteKind::Organization) =>
            {
                (
                    MenuPublishOutcome::Denied,
                    MenuPublishGateReason::HighImpact,
                )
            }
            Ok(()) => (
                MenuPublishOutcome::Allowed,
                MenuPublishGateReason::ApprovedToPublish,
            ),
            Err(error) => (MenuPublishOutcome::Denied, approval_gate_reason(&error)),
        }
    };
    MenuPublishGate {
        assessment: assessment.clone(),
        decision: decision.decision,
        actor_id: decision.actor_id.clone(),
        has_publish_permission,
        version_in_use: decision.version_in_use,
        outcome,
        reason,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MenuSubmissionRecord {
    pub submission: ValidatedMenuSubmission,
    pub actor_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MenuPublishedSummary {
    pub id: String,
    pub title: String,
    pub version: i64,
}

pub const MENU_PUBLISHED_PAGE_SIZE: usize = 20;
pub const MENU_PUBLISHED_RAW_BATCH: usize = 50;
pub const MENU_PUBLISHED_MAX_BATCHES: usize = 100;

fn menu_cursor_invalid() -> BusinessError {
    BusinessError::invalid(
        "MENU_PUBLISHED_CURSOR_INVALID",
        "Restart the supplementary menu list with a fresh cursor.",
    )
}

fn list_published_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SUPPLEMENTARY_MENU_UNAVAILABLE",
        "The native supplementary menu service is unavailable.",
    )
}

pub fn encode_menu_cursor(menu_id: &str) -> String {
    URL_SAFE_NO_PAD.encode(format!("v1:{menu_id}").as_bytes())
}

pub fn decode_menu_cursor(token: &str) -> Result<String, BusinessError> {
    if token.is_empty() || token.chars().count() > 512 {
        return Err(menu_cursor_invalid());
    }
    let decoded = URL_SAFE_NO_PAD
        .decode(token)
        .map_err(|_| menu_cursor_invalid())?;
    let text = std::str::from_utf8(&decoded).map_err(|_| menu_cursor_invalid())?;
    let menu_id = text.strip_prefix("v1:").ok_or_else(menu_cursor_invalid)?;
    if menu_id.trim().is_empty()
        || menu_id.chars().count() > 180
        || menu_id.chars().any(char::is_control)
    {
        return Err(menu_cursor_invalid());
    }
    Ok(menu_id.to_owned())
}

pub trait SupplementaryMenuPorts {
    type Error: From<BusinessError> + Send;

    fn published(
        &mut self,
        menu_id: &str,
        company_id: &str,
    ) -> impl Future<Output = Result<Option<MenuDefinition>, Self::Error>> + Send;

    fn list_published(
        &mut self,
        company_id: &str,
        after_id: Option<&str>,
        limit: usize,
    ) -> impl Future<Output = Result<Vec<MenuDefinition>, Self::Error>> + Send {
        let _ = (company_id, after_id, limit);
        std::future::ready(Err(list_published_unavailable().into()))
    }

    fn pending_review(
        &mut self,
        menu_id: &str,
        company_id: &str,
    ) -> impl Future<Output = Result<Option<(MenuDefinition, MenuPublishGate)>, Self::Error>> + Send;

    fn save_pending_review(
        &mut self,
        draft: &MenuDefinition,
        gate: &MenuPublishGate,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    fn save_published(
        &mut self,
        definition: &MenuDefinition,
        gate: &MenuPublishGate,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    fn disable_published(
        &mut self,
        _menu_id: &str,
        _company_id: &str,
    ) -> impl Future<Output = Result<Option<MenuDefinition>, Self::Error>> + Send {
        std::future::ready(Err(list_published_unavailable().into()))
    }

    fn uninstall_published(
        &mut self,
        _menu_id: &str,
        _company_id: &str,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send {
        std::future::ready(Err(list_published_unavailable().into()))
    }

    fn record_denied_gate(
        &mut self,
        _gate: &MenuPublishGate,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send {
        std::future::ready(Err(list_published_unavailable().into()))
    }

    fn stored_assessments(
        &mut self,
        _company_id: &str,
        _menu_id: &str,
        _limit: usize,
    ) -> impl Future<Output = Result<Vec<MenuPublishGate>, Self::Error>> + Send {
        std::future::ready(Err(list_published_unavailable().into()))
    }

    fn save_draft(
        &mut self,
        draft: &MenuDraftRecord,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    fn load_draft(
        &mut self,
        menu_id: &str,
        company_id: &str,
    ) -> impl Future<Output = Result<Option<MenuDraftRecord>, Self::Error>> + Send;

    fn save_submission(
        &mut self,
        _record: &MenuSubmissionRecord,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send {
        std::future::ready(Err(submission_persistence_unavailable().into()))
    }

    fn stored_submissions(
        &mut self,
        _menu_id: &str,
        _company_id: &str,
        _version: i64,
        _limit: usize,
    ) -> impl Future<Output = Result<Vec<StoredMenuSubmission>, Self::Error>> + Send {
        std::future::ready(Err(submission_read_unavailable().into()))
    }

    fn stored_submissions_scoped(
        &mut self,
        menu_id: &str,
        company_id: &str,
        version: i64,
        limit: usize,
        actor_id: Option<&str>,
        read_all_records: bool,
        branch_id: Option<&str>,
        department_id: Option<&str>,
    ) -> impl Future<Output = Result<Vec<StoredMenuSubmission>, Self::Error>> {
        async move {
            let rows = self
                .stored_submissions(menu_id, company_id, version, limit)
                .await?;
            if read_all_records {
                return Ok(rows);
            }
            let actor = actor_id.map(str::trim).filter(|actor| !actor.is_empty());
            let reader = scope_reader(actor, branch_id, department_id);
            if reader.is_none() {
                return Ok(Vec::new());
            }
            Ok(rows
                .into_iter()
                .filter(|row| scope_visible(&reader, false, row))
                .collect())
        }
    }

    fn stored_submission_for_edit(
        &mut self,
        menu_id: &str,
        company_id: &str,
        version: i64,
        submission_id: i64,
        actor_id: Option<&str>,
        write_all_records: bool,
        branch_id: Option<&str>,
        department_id: Option<&str>,
    ) -> impl Future<Output = Result<Option<StoredMenuSubmission>, Self::Error>> {
        async move {
            if submission_id < 1 {
                return Ok(None);
            }
            let rows = self
                .stored_submissions(menu_id, company_id, version, 1001)
                .await?;
            let actor = actor_id.map(str::trim).filter(|actor| !actor.is_empty());
            let reader = scope_reader(actor, branch_id, department_id);
            Ok(rows.into_iter().find(|row| {
                row.id == submission_id
                    && row.version == version
                    && scope_visible(&reader, write_all_records, row)
            }))
        }
    }

    fn update_submission(
        &mut self,
        _record: &MenuSubmissionEditRecord,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send {
        std::future::ready(Err(submission_edit_unavailable().into()))
    }
}

fn placement_node(value: Option<&str>) -> Option<String> {
    let value = value?.trim();
    if value.is_empty() || value.chars().count() > 180 || value.chars().any(char::is_control) {
        return None;
    }
    Some(value.to_owned())
}

struct ScopeReader {
    actor_id: Option<String>,
    branch_id: Option<String>,
    department_id: Option<String>,
}

fn scope_reader(
    actor_id: Option<&str>,
    branch_id: Option<&str>,
    department_id: Option<&str>,
) -> Option<ScopeReader> {
    let actor_id = actor_id
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let branch_id = placement_node(branch_id);
    let department_id = placement_node(department_id);
    if actor_id.is_none() && branch_id.is_none() && department_id.is_none() {
        return None;
    }
    Some(ScopeReader {
        actor_id,
        branch_id,
        department_id,
    })
}

pub(crate) fn same_placement(
    reader_branch: Option<&str>,
    reader_department: Option<&str>,
    row_branch: Option<&str>,
    row_department: Option<&str>,
) -> bool {
    matches!(
        (reader_branch, reader_department, row_branch, row_department),
        (Some(branch), Some(department), Some(row_branch), Some(row_department))
            if branch == row_branch && department == row_department
    )
}

fn scope_visible(reader: &Option<ScopeReader>, tier_all: bool, row: &StoredMenuSubmission) -> bool {
    if tier_all {
        return true;
    }
    let Some(reader) = reader else {
        return false;
    };
    if reader
        .actor_id
        .as_deref()
        .is_some_and(|actor| row.actor_id == actor)
    {
        return true;
    }
    same_placement(
        reader.branch_id.as_deref(),
        reader.department_id.as_deref(),
        row.branch_id.as_deref(),
        row.department_id.as_deref(),
    )
}

#[derive(Clone, Debug, PartialEq)]
pub struct StoredMenuSubmission {
    pub id: i64,
    pub version: i64,
    pub actor_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub values: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VisibleMenuSubmission {
    pub id: i64,
    pub menu_id: String,
    pub company_id: String,
    pub version: i64,
    pub actor_id: Option<String>,
    pub values: BTreeMap<String, MenuSubmissionValue>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MenuSubmissionReadInput {
    pub menu_id: String,
    pub company_id: String,
    pub expected_version: i64,
    pub approved_extension_fields: BTreeSet<String>,
    pub actor_roles: BTreeSet<String>,
    pub authorized_fields: BTreeSet<String>,
    pub money_allowed: bool,
    pub actor_id: Option<String>,
    pub read_all_records: bool,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

pub const MENU_GENERATION_FEATURE: &str = "menu-generation";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MenuGenerationFunding {
    Erpx,
    Byok,
    Local,
    Simulation,
}

impl MenuGenerationFunding {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Erpx => "erpx",
            Self::Byok => "byok",
            Self::Local => "local",
            Self::Simulation => "simulation",
        }
    }

    fn billable(self) -> Option<FundingSource> {
        match self {
            Self::Erpx => Some(FundingSource::Erpx),
            Self::Byok => Some(FundingSource::Byok),
            Self::Local => Some(FundingSource::Local),
            Self::Simulation => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MenuProviderSnapshot {
    pub snapshot_id: String,
    pub company_id: String,
    pub funding: MenuGenerationFunding,
    pub provider: String,
    pub model: String,
    pub connection_id: Option<String>,
    pub revision: i64,
    pub settings_version: i64,
    pub deployment_digest: Option<String>,
}

#[derive(Clone, Debug)]
pub struct MenuResolvedEndpoint {
    pub snapshot: MenuProviderSnapshot,
    pub endpoint: AiEndpoint,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MenuDraftProvenance {
    pub snapshot_id: String,
    pub funding: MenuGenerationFunding,
    pub provider: String,
    pub model: String,
    pub feature: String,
    pub connection_id: Option<String>,
    pub revision: i64,
    pub settings_version: i64,
    pub source_version: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MenuDraftRecord {
    pub definition: MenuDefinition,
    pub provenance: MenuDraftProvenance,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MenuGenerationInput {
    pub holding_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub request_id: String,
    pub source: MenuDefinition,
    pub field_access: BTreeMap<String, FieldAccess>,
    pub money_read: bool,
    pub approved_extension_fields: BTreeSet<String>,
    pub instruction: String,
    pub synthetic_row_count: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MenuGenerationRecord {
    pub draft: MenuDraftRecord,
    pub funding: MenuGenerationFunding,
    pub provider: String,
    pub model: String,
    pub input_tokens: i64,
    pub output_tokens: i64,
}

pub trait MenuGenerationPorts: Send {
    fn resolve(
        &mut self,
    ) -> impl Future<Output = Result<MenuResolvedEndpoint, BusinessError>> + Send;

    fn snapshot_holds(
        &mut self,
        snapshot: &MenuProviderSnapshot,
    ) -> impl Future<Output = Result<bool, BusinessError>> + Send;

    fn generate(
        &mut self,
        endpoint: &AiEndpoint,
        messages: &[AiMessage],
    ) -> impl Future<Output = Result<GeneratedJson, BusinessError>> + Send;
}

fn generation_invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("MENU_GENERATION_INVALID", message)
}

fn snapshot_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "MENU_GENERATION_SNAPSHOT_CHANGED",
        "The AI provider selection changed while the draft was being generated. Review the provider and generate again.",
    )
}

const MENU_GENERATION_SYSTEM_PROMPT: &str = "You are ERPX's supplementary-menu designer. Return only a valid JSON object, without Markdown fences, describing one declarative supplementary menu definition with id, companyId, title, version, state, storage.collection, and fields[].name, fields[].label, fields[].kind (text, number, money, boolean, or date), fields[].required, and fields[].extensionField. Use only extension fields present in the projected schema. Never reference a Core screen, command, or table, and never include executable content. Base the draft only on the supplied projected schema and synthetic example rows, which contain no production data.";

fn generation_outbound_rejected() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "MENU_GENERATION_OUTBOUND_REJECTED",
        "The generation request contains data outside the approved projected schema or synthetic fixtures and was not sent to the AI provider.",
    )
}

const GENERATION_OUTBOUND_KEYS: [&str; 6] = [
    "instruction",
    "menuId",
    "companyId",
    "sourceVersion",
    "projectedSchema",
    "syntheticRows",
];

fn generation_request(
    input: &MenuGenerationInput,
    projected: &ProjectedSchema,
    rows: &[SyntheticRow],
) -> Value {
    let mut projected = projected.clone();
    for field in &mut projected.fields {
        field.default = None;
        field.audience.clear();
        field.read_audience.clear();
        field.export_audience.clear();
    }
    json!({
        "instruction": input.instruction,
        "menuId": input.source.id,
        "companyId": input.company_id,
        "sourceVersion": input.source.version,
        "projectedSchema": projected,
        "syntheticRows": rows,
    })
}

fn escaped_inner(value: &str) -> String {
    let encoded = serde_json::to_string(value).unwrap_or_default();
    encoded
        .strip_prefix('"')
        .and_then(|text| text.strip_suffix('"'))
        .map(str::to_owned)
        .unwrap_or_default()
}

fn unicode_inner(value: &str) -> String {
    let mut out = String::new();
    for ch in value.chars() {
        if ch < '\u{20}' || ch == '"' || ch == '\\' {
            out.push_str(&format!("\\u{:04x}", ch as u32));
        } else {
            out.push(ch);
        }
    }
    out
}

fn bounded_contains(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    let first = needle.chars().next();
    let last = needle.chars().next_back();
    let mut start = 0usize;
    while start < haystack.len() {
        let Some(rel) = haystack[start..].find(needle) else {
            return false;
        };
        let i = start + rel;
        let j = i + needle.len();
        let prev = haystack[..i].chars().next_back();
        let left = match prev {
            None => true,
            Some(ch) if ch.is_alphanumeric() || ch == '_' => false,
            Some('.') => {
                let before = haystack[..i - 1].chars().next_back();
                !(before.is_some_and(|ch| ch.is_alphanumeric() || ch == '_')
                    && first.is_some_and(|ch| ch.is_alphanumeric() || ch == '_'))
            }
            Some(_) => true,
        };
        let next = haystack[j..].chars().next();
        let right = match next {
            None => true,
            Some(ch) if ch.is_alphanumeric() || ch == '_' => false,
            Some('.') => {
                let after = haystack[j + 1..].chars().next();
                !(after.is_some_and(|ch| ch.is_alphanumeric() || ch == '_')
                    && last.is_some_and(|ch| ch.is_alphanumeric() || ch == '_'))
            }
            Some(_) => true,
        };
        if left && right {
            return true;
        }
        let step = haystack[i..].chars().next().map_or(1, |ch| ch.len_utf8());
        start = i + step;
    }
    false
}

fn numeric_tokens(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        let fresh = i == 0
            || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_' || bytes[i - 1] == b'.');
        let minus = bytes[i] == b'-'
            && i + 1 < bytes.len()
            && bytes[i + 1].is_ascii_digit()
            && fresh;
        if (bytes[i].is_ascii_digit() && fresh) || minus {
            let start = i;
            if minus {
                i += 1;
            }
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            if i + 1 < bytes.len() && bytes[i] == b'.' && bytes[i + 1].is_ascii_digit() {
                i += 1;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
            }
            if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
                let mut k = i + 1;
                if k < bytes.len() && (bytes[k] == b'+' || bytes[k] == b'-') {
                    k += 1;
                }
                if k < bytes.len() && bytes[k].is_ascii_digit() {
                    i = k;
                    while i < bytes.len() && bytes[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            let embedded = i < bytes.len() && (bytes[i].is_ascii_alphabetic() || bytes[i] == b'_');
            if !embedded {
                tokens.push(text[start..i].to_owned());
            }
        } else {
            i += 1;
        }
    }
    tokens
}

fn token_matches(token: &str, needle: &str) -> bool {
    token == needle
        || token
            .parse::<i64>()
            .ok()
            .zip(needle.parse::<i64>().ok())
            .is_some_and(|(a, b)| a == b)
        || token
            .parse::<f64>()
            .ok()
            .zip(needle.parse::<f64>().ok())
            .is_some_and(|(a, b)| a.is_finite() && b.is_finite() && a == b)
}

fn default_copies(value: &Value, phrases: &mut Vec<String>, tokens: &mut Vec<String>) {
    match value {
        Value::String(text) => phrases.push(text.clone()),
        Value::Number(number) => tokens.push(number.to_string()),
        Value::Bool(flag) => tokens.push(flag.to_string()),
        Value::Array(items) => {
            for item in items {
                default_copies(item, phrases, tokens);
            }
        }
        Value::Object(entries) => {
            for entry in entries.values() {
                default_copies(entry, phrases, tokens);
            }
        }
        Value::Null => {}
    }
}

fn validate_generation_outbound(
    input: &MenuGenerationInput,
    projected: &ProjectedSchema,
    rows: &[SyntheticRow],
    endpoint: &AiEndpoint,
) -> Result<(), BusinessError> {
    let request = generation_request(input, projected, rows);
    let object = request.as_object().ok_or_else(generation_outbound_rejected)?;
    if object.len() != GENERATION_OUTBOUND_KEYS.len()
        || GENERATION_OUTBOUND_KEYS
            .iter()
            .any(|key| !object.contains_key(*key))
    {
        return Err(generation_outbound_rejected());
    }
    let projected_names: BTreeSet<&str> = projected
        .fields
        .iter()
        .map(|field| field.name.as_str())
        .collect();
    for field in &projected.fields {
        let source = input
            .source
            .fields
            .iter()
            .find(|candidate| candidate.name == field.name)
            .ok_or_else(generation_outbound_rejected)?;
        let grant = input
            .field_access
            .get(&field.name)
            .ok_or_else(generation_outbound_rejected)?;
        if field.default.is_some()
            || !field.audience.is_empty()
            || !field.read_audience.is_empty()
            || !field.export_audience.is_empty()
            || source.extension_field != field.extension_field
            || !input
                .approved_extension_fields
                .contains(&field.extension_field)
            || grant.locked
            || !grant.readable
            || (field.kind == MenuFieldKind::Money && !input.money_read)
        {
            return Err(generation_outbound_rejected());
        }
    }
    for (index, row) in rows.iter().enumerate() {
        if !row.synthetic
            || row.id != format!("synthetic-{:04}", index + 1)
            || row.values.is_empty()
            || row.values.iter().any(|(name, value)| {
                !projected_names.contains(name.as_str())
                    || !(value.is_string() || value.is_i64() || value.is_boolean())
            })
        {
            return Err(generation_outbound_rejected());
        }
    }
    let instruction = input.instruction.as_str();
    let mut phrases: Vec<String> = Vec::new();
    let mut tokens: Vec<String> = Vec::new();
    if let Some(key) = endpoint.api_key.as_deref().filter(|key| !key.is_empty()) {
        phrases.push(key.to_owned());
    }
    for field in &input.source.fields {
        if let Some(default) = field.default.as_ref() {
            default_copies(default, &mut phrases, &mut tokens);
        }
        for tag in field
            .audience
            .iter()
            .chain(field.read_audience.iter())
            .chain(field.export_audience.iter())
        {
            phrases.push(tag.clone());
        }
        if !projected_names.contains(field.name.as_str()) {
            phrases.push(field.label.clone());
            phrases.push(field.extension_field.clone());
            if input
                .field_access
                .get(&field.name)
                .is_some_and(|grant| grant.locked)
            {
                phrases.push(field.name.clone());
            }
        }
    }
    let copied = phrases.iter().any(|needle| {
        if needle.trim().is_empty() {
            return false;
        }
        let escaped = escaped_inner(needle);
        let unicode = unicode_inner(needle);
        let forms: Vec<&str> = vec![needle.as_str(), escaped.as_str(), unicode.as_str()];
        forms.iter().any(|form| {
            let form = *form;
            !form.is_empty()
                && if form.chars().count() < 8 {
                    bounded_contains(instruction, form)
                } else {
                    instruction.contains(form)
                }
        })
    });
    let numbers: Vec<&str> = tokens
        .iter()
        .map(String::as_str)
        .filter(|needle| *needle != "true" && *needle != "false")
        .collect();
    let number_copied = !numbers.is_empty()
        && numeric_tokens(instruction)
            .iter()
            .any(|token| numbers.iter().any(|needle| token_matches(token, needle)));
    let word_copied = tokens
        .iter()
        .any(|needle| (needle.as_str() == "true" || needle.as_str() == "false") && bounded_contains(instruction, needle));
    if copied || number_copied || word_copied {
        return Err(generation_outbound_rejected());
    }
    Ok(())
}

fn generation_messages(
    input: &MenuGenerationInput,
    projected: &ProjectedSchema,
    rows: &[SyntheticRow],
) -> Vec<AiMessage> {
    vec![
        AiMessage::system(MENU_GENERATION_SYSTEM_PROMPT),
        AiMessage::user(generation_request(input, projected, rows).to_string()),
    ]
}

fn credential_in_messages(endpoint: &AiEndpoint, messages: &[AiMessage]) -> bool {
    let Some(key) = endpoint
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|key| key.chars().count() >= 8)
    else {
        return false;
    };
    messages.iter().any(|message| match &message.content {
        AiMessageContent::Text(text) => text.contains(key),
        AiMessageContent::Parts(parts) => parts.iter().any(|part| match part {
            AiContentPart::Text(text) | AiContentPart::ImageUrl(text) => text.contains(key),
        }),
    })
}

pub async fn generate_menu_draft<M: MenuGenerationPorts, S: SupplementaryMenuPorts>(
    generation: &mut M,
    store: &mut S,
    input: &MenuGenerationInput,
) -> Result<MenuGenerationRecord, S::Error> {
    let bounded = |value: &str, max: usize| {
        !value.trim().is_empty()
            && value.chars().count() <= max
            && !value.chars().any(char::is_control)
    };
    if !bounded(&input.holding_id, 180)
        || !bounded(&input.company_id, 180)
        || !bounded(&input.request_id, 180)
        || input.instruction.trim().is_empty()
        || input.instruction.chars().count() > 4000
        || input.source.company_id != input.company_id
    {
        return Err(generation_invalid(
            "Provide a bounded menu generation request for the selected Company.",
        )
        .into());
    }
    let approved = ApprovedFields::new(input.approved_extension_fields.iter().cloned());
    let mut source = input.source.clone();
    for field in &mut source.fields {
        field.default = None;
    }
    let projected = project_schema(&source, &approved, &input.field_access, input.money_read)?;
    if projected.fields.is_empty() {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "MENU_GENERATION_NO_PERMITTED_FIELDS",
            "No readable supplementary menu fields are available to base a draft on.",
        )
        .into());
    }
    let rows = synthetic_rows(&projected.fields, input.synthetic_row_count)?;
    let resolved = generation.resolve().await?;
    if resolved.snapshot.company_id != input.company_id {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "MENU_GENERATION_COMPANY_MISMATCH",
            "The selected AI provider belongs to another Company scope.",
        )
        .into());
    }
    let endpoint_mismatch = match resolved.snapshot.funding {
        MenuGenerationFunding::Local => loopback_base_url(&resolved.endpoint.base_url).is_err(),
        MenuGenerationFunding::Byok | MenuGenerationFunding::Erpx => {
            loopback_base_url(&resolved.endpoint.base_url).is_ok()
        }
        MenuGenerationFunding::Simulation => false,
    };
    if endpoint_mismatch {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "MENU_GENERATION_ENDPOINT_MISMATCH",
            "The AI provider endpoint does not match the selected provider funding.",
        )
        .into());
    }
    if !generation.snapshot_holds(&resolved.snapshot).await? {
        return Err(snapshot_changed().into());
    }
    let mut endpoint = resolved.endpoint.clone();
    if let Some(funding) = resolved.snapshot.funding.billable() {
        endpoint = endpoint.with_gateway(AiGatewayScope {
            holding_id: input.holding_id.clone(),
            company_id: input.company_id.clone(),
            branch_id: input.branch_id.clone(),
            connection_id: resolved.snapshot.connection_id.clone(),
            funding_source: funding,
            feature: MENU_GENERATION_FEATURE.to_owned(),
            request_id: input.request_id.clone(),
            usage_id: None,
        });
    }
    let messages = generation_messages(input, &projected, &rows);
    if credential_in_messages(&endpoint, &messages) {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "MENU_GENERATION_CREDENTIAL_IN_PROMPT",
            "The menu generation prompt contains a provider credential; remove it and generate again.",
        )
        .into());
    }
    validate_generation_outbound(input, &projected, &rows, &endpoint)?;
    let generated = generation.generate(&endpoint, &messages).await?;
    if !generation.snapshot_holds(&resolved.snapshot).await? {
        return Err(snapshot_changed().into());
    }
    let draft = MenuDefinition::parse(&generated.result)?;
    draft.validate_approved(&approved)?;
    if draft.id != input.source.id || draft.company_id != input.company_id {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "MENU_GENERATION_IDENTITY_MISMATCH",
            "The generated draft does not match the requested supplementary menu.",
        )
        .into());
    }
    let permitted: BTreeMap<String, MenuFieldKind> = projected
        .fields
        .iter()
        .map(|field| (field.extension_field.clone(), field.kind))
        .collect();
    if let Err(error) = draft.validate_generated_draft(&approved, &permitted) {
        let error = if error.code == "MENU_DEFINITION_UNAPPROVED_FIELD" {
            BusinessError::new(
                FailureKind::Forbidden,
                "MENU_GENERATION_UNPROJECTED_FIELD",
                "The generated draft references a field outside the permitted projected schema.",
            )
        } else {
            error
        };
        return Err(error.into());
    }
    let provenance = MenuDraftProvenance {
        snapshot_id: resolved.snapshot.snapshot_id.clone(),
        funding: resolved.snapshot.funding,
        provider: resolved.snapshot.provider.clone(),
        model: resolved.snapshot.model.clone(),
        feature: MENU_GENERATION_FEATURE.to_owned(),
        connection_id: resolved.snapshot.connection_id.clone(),
        revision: resolved.snapshot.revision,
        settings_version: resolved.snapshot.settings_version,
        source_version: input.source.version,
    };
    let record = MenuDraftRecord {
        definition: draft,
        provenance,
    };
    store.save_draft(&record).await?;
    Ok(MenuGenerationRecord {
        funding: record.provenance.funding,
        provider: record.provenance.provider.clone(),
        model: record.provenance.model.clone(),
        input_tokens: generated.input_tokens,
        output_tokens: generated.output_tokens,
        draft: record,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuPublishInput {
    pub draft: Value,
    pub approved_extension_fields: BTreeSet<String>,
    pub decision: MenuHumanDecision,
    pub actor_id: Option<String>,
    pub has_publish_permission: bool,
    pub version_in_use: i64,
    pub approver_roles: BTreeSet<String>,
    pub organization_approver: bool,
    pub author_id: Option<String>,
}

pub(crate) fn adjust_narrowing(
    published: &MenuDefinition,
    draft: &MenuDefinition,
    assessment: &MenuImpactAssessment,
) -> MenuImpactAssessment {
    let mut published = published.clone();
    published.materialize_audiences();
    let mut draft = draft.clone();
    draft.materialize_audiences();
    let published = &published;
    let draft = &draft;
    let mut covered: BTreeSet<String> = BTreeSet::new();
    let mut genuine: BTreeSet<String> = BTreeSet::new();
    let mut narrowed = false;
    for before in &published.fields {
        let Some(after) = draft.fields.iter().find(|after| after.name == before.name) else {
            continue;
        };
        for (before_tags, after_tags) in [
            (&before.audience, &after.audience),
            (&before.read_audience, &after.read_audience),
            (&before.export_audience, &after.export_audience),
        ] {
            if before_tags.is_empty() && !after_tags.is_empty() {
                narrowed = true;
                covered.extend(after_tags.iter().cloned());
            } else {
                let before_set: BTreeSet<&str> =
                    before_tags.iter().map(String::as_str).collect();
                genuine.extend(
                    after_tags
                        .iter()
                        .filter(|tag| !before_set.contains(tag.as_str()))
                        .cloned(),
                );
            }
        }
    }
    if !narrowed {
        return assessment.clone();
    }
    let mut adjusted = assessment.clone();
    if !adjusted
        .impact
        .contains(MenuImpactReason::AudienceNarrowed)
    {
        adjusted
            .impact
            .reasons
            .push(MenuImpactReason::AudienceNarrowed);
    }
    if !adjusted
        .routes
        .iter()
        .any(|route| route.reasons.contains(&MenuImpactReason::AudienceNarrowed))
    {
        adjusted.routes.push(MenuApprovalRoute {
            kind: MenuApprovalRouteKind::Organization,
            role: None,
            reasons: vec![MenuImpactReason::AudienceNarrowed],
        });
    }
    let spurious: BTreeSet<String> = covered.difference(&genuine).cloned().collect();
    adjusted.routes = adjusted
        .routes
        .into_iter()
        .filter_map(|mut route| {
            if route.kind == MenuApprovalRouteKind::Role
                && route
                    .role
                    .as_ref()
                    .is_some_and(|role| spurious.contains(role))
            {
                route
                    .reasons
                    .retain(|reason| *reason != MenuImpactReason::AudienceWidened);
            }
            if route.reasons.is_empty() {
                None
            } else {
                Some(route)
            }
        })
        .collect();
    adjusted.requires_reapproval = adjusted
        .impact
        .reasons
        .iter()
        .any(|reason| {
            matches!(
                reason,
                MenuImpactReason::AudienceWidened
                    | MenuImpactReason::AudienceWidenedToUniversal
                    | MenuImpactReason::CoreStorageBinding
                    | MenuImpactReason::CoreFieldBinding
                    | MenuImpactReason::FieldBindingChanged
                    | MenuImpactReason::StorageChanged
            )
        })
        || adjusted.routes.iter().any(|route| {
            route.reasons.iter().any(|reason| {
                matches!(
                    reason,
                    MenuImpactReason::AudienceWidened
                        | MenuImpactReason::AudienceWidenedToUniversal
                )
            })
        });
    let rank = |level: &MenuImpactLevel| match *level {
        MenuImpactLevel::Low => 0,
        MenuImpactLevel::Medium => 1,
        MenuImpactLevel::Unknown => 2,
        MenuImpactLevel::High => 3,
    };
    adjusted.impact.level = adjusted
        .impact
        .reasons
        .iter()
        .map(|reason| reason.level())
        .max_by_key(rank)
        .unwrap_or(MenuImpactLevel::Low);
    adjusted
}

fn write_widened(published: &MenuDefinition, draft: &MenuDefinition) -> bool {
    permission_impact(published, draft).is_ok_and(|impact| {
        impact
            .affected_fields
            .iter()
            .any(|field| !field.added && !field.write_gained.is_empty())
    })
}

pub async fn publish_menu_definition<P: SupplementaryMenuPorts>(
    ports: &mut P,
    input: &MenuPublishInput,
) -> Result<MenuPublishGate, P::Error> {
    let draft = parse_menu_definition(&input.draft, &input.approved_extension_fields)?;
    let published = ports
        .published(&draft.id, &draft.company_id)
        .await?
        .filter(|value| value.id == draft.id && value.company_id == draft.company_id)
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::NotFound,
                "MENU_PUBLISH_NO_PUBLISHED_VERSION",
                "Publish a supplementary menu only after a published version exists to classify against.",
            )
        })?;
    let pending = ports.pending_review(&draft.id, &draft.company_id).await?;
    let (draft, stored_gate) = match pending {
        Some((stored, stored_gate)) => {
            if stored != draft {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "MENU_PUBLISH_STORED_DRAFT_MISMATCH",
                    "Publish only the exact stored pending draft; the submitted draft does not match the version under review.",
                )
                .into());
            }
            let recorded = &stored_gate.assessment.content_hash;
            if !recorded.is_empty() && *recorded != stored.content_hash() {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "MENU_PUBLISH_CONTENT_HASH_MISMATCH",
                    "The stored pending draft no longer matches the content recorded at review; publish is refused until the draft is reviewed again.",
                )
                .into());
            }
            (stored, Some(stored_gate))
        }
        None => (draft, None),
    };
    let assessment = adjust_narrowing(
        &published,
        &draft,
        &classify_menu_impact(&published, &draft),
    );
    let record = match &stored_gate {
        Some(stored_gate) => {
            let mut stored_assessment = stored_gate.assessment.clone();
            if stored_assessment.content_hash.is_empty() {
                stored_assessment.content_hash = draft.content_hash();
            }
            if input.decision == MenuHumanDecision::PublishDenied {
                stored_assessment.decide(
                    input.decision,
                    input.actor_id.clone(),
                    input.version_in_use,
                )
            } else if matches!(
                stored_gate.decision,
                MenuHumanDecision::PublishApproved | MenuHumanDecision::PublishDenied
            ) && input.version_in_use == stored_gate.version_in_use
            {
                MenuImpactDecision {
                    assessment: stored_assessment,
                    decision: stored_gate.decision,
                    actor_id: stored_gate.actor_id.clone(),
                    version_in_use: stored_gate.version_in_use,
                }
            } else {
                stored_assessment.decide(
                    input.decision,
                    input.actor_id.clone(),
                    input.version_in_use,
                )
            }
        }
        None => {
            assessment
                .clone()
                .decide(input.decision, input.actor_id.clone(), input.version_in_use)
        }
    };
    let gate = gate_menu_publish_routed(
        &assessment,
        &record,
        input.has_publish_permission,
        &input.approver_roles,
        input.organization_approver,
        input.author_id.as_deref(),
    );
    let stored_approver = stored_gate
        .as_ref()
        .filter(|stored| stored.decision == MenuHumanDecision::PublishApproved)
        .and_then(|stored| stored.actor_id.as_deref())
        .map(str::trim)
        .filter(|actor| !actor.is_empty());
    let caller = input
        .actor_id
        .as_deref()
        .map(str::trim)
        .filter(|actor| !actor.is_empty());
    let redeeming = stored_approver.is_some()
        && caller == stored_approver
        && input
            .author_id
            .as_deref()
            .map(str::trim)
            .filter(|author| !author.is_empty())
            == stored_approver;
    let gate = if redeeming
        && gate.outcome == MenuPublishOutcome::Denied
        && gate.reason == MenuPublishGateReason::SelfApprovalDenied
    {
        MenuPublishGate {
            outcome: MenuPublishOutcome::Allowed,
            reason: MenuPublishGateReason::ApprovedToPublish,
            ..gate
        }
    } else {
        gate
    };
    let gate = if gate.outcome == MenuPublishOutcome::Allowed
        && assessment.impact.level == MenuImpactLevel::Unknown
        && stored_gate.is_none()
    {
        MenuPublishGate {
            outcome: MenuPublishOutcome::RequiresReview,
            reason: MenuPublishGateReason::UnknownImpact,
            ..gate
        }
    } else {
        gate
    };
    let gate = if !redeeming
        && stored_gate.is_some()
        && gate.outcome == MenuPublishOutcome::Allowed
    {
        let approver = gate
            .actor_id
            .as_deref()
            .map(str::trim)
            .filter(|actor| !actor.is_empty());
        let author = input
            .author_id
            .as_deref()
            .map(str::trim)
            .filter(|author| !author.is_empty());
        let self_approved = match (approver, author) {
            (Some(approver), Some(author)) => approver == author,
            _ => true,
        };
        if self_approved {
            MenuPublishGate {
                outcome: MenuPublishOutcome::Denied,
                reason: MenuPublishGateReason::SelfApprovalDenied,
                ..gate
            }
        } else {
            gate
        }
    } else {
        gate
    };
    let gate = if gate.outcome == MenuPublishOutcome::Allowed
        && stored_gate
            .as_ref()
            .is_some_and(|stored| stored.decision == MenuHumanDecision::PublishApproved)
        && input.decision != MenuHumanDecision::PublishApproved
        && write_widened(&published, &draft)
    {
        MenuPublishGate {
            outcome: MenuPublishOutcome::Denied,
            reason: MenuPublishGateReason::IdentityMismatch,
            ..gate
        }
    } else {
        gate
    };
    let gate = if gate.outcome == MenuPublishOutcome::Denied
        && gate.reason == MenuPublishGateReason::SelfApprovalDenied
        && stored_approver.is_some()
        && caller.is_some()
        && caller != stored_approver
    {
        MenuPublishGate {
            actor_id: caller.map(str::to_owned),
            ..gate
        }
    } else {
        gate
    };
    let gate = if gate.outcome == MenuPublishOutcome::Allowed
        && stored_gate
            .as_ref()
            .is_some_and(|stored| stored.decision == MenuHumanDecision::PublishApproved)
    {
        let approver = gate
            .actor_id
            .as_deref()
            .map(str::trim)
            .filter(|actor| !actor.is_empty());
        let caller = input
            .actor_id
            .as_deref()
            .map(str::trim)
            .filter(|actor| !actor.is_empty());
        if caller != approver {
            MenuPublishGate {
                outcome: MenuPublishOutcome::Denied,
                reason: MenuPublishGateReason::ApprovalRouteNotSatisfied,
                actor_id: caller.map(str::to_owned),
                ..gate
            }
        } else {
            gate
        }
    } else {
        gate
    };
    match gate.outcome {
        MenuPublishOutcome::Denied => {
            if gate.reason == MenuPublishGateReason::PublishDenied
                && gate
                    .actor_id
                    .as_deref()
                    .is_some_and(|actor| !actor.trim().is_empty())
                && stored_gate.is_some()
            {
                ports.save_pending_review(&draft, &gate).await?;
            } else {
                ports.record_denied_gate(&gate).await?;
            }
            Ok(gate)
        }
        MenuPublishOutcome::RequiresReview => {
            ports.save_pending_review(&draft, &gate).await?;
            Ok(gate)
        }
        MenuPublishOutcome::Allowed => {
            let mut definition = draft;
            definition.state = MenuDefinitionState::Published;
            definition.materialize_audiences();
            ports.save_published(&definition, &gate).await?;
            Ok(gate)
        }
    }
}

pub async fn publish_initial_menu_definition<P: SupplementaryMenuPorts>(
    ports: &mut P,
    input: &MenuPublishInput,
) -> Result<MenuPublishGate, P::Error> {
    let draft = parse_menu_definition(&input.draft, &input.approved_extension_fields)?;
    if ports
        .published(&draft.id, &draft.company_id)
        .await?
        .is_some()
    {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "MENU_PUBLISH_INITIAL_ALREADY_PUBLISHED",
            "Initial publication applies only when no published version exists; use the diff-path publish for later versions.",
        )
        .into());
    }
    let assessment = MenuImpactAssessment::initial(&draft);
    let actor = input
        .actor_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    if input.decision == MenuHumanDecision::PublishDenied {
        let gate = MenuPublishGate {
            assessment,
            decision: input.decision,
            actor_id: actor,
            has_publish_permission: input.has_publish_permission,
            version_in_use: 0,
            outcome: MenuPublishOutcome::Denied,
            reason: MenuPublishGateReason::PublishDenied,
        };
        ports.record_denied_gate(&gate).await?;
        return Ok(gate);
    }
    if matches!(
        input.decision,
        MenuHumanDecision::Pending | MenuHumanDecision::SentForReview
    ) {
        let Some(actor) = actor else {
            let gate = MenuPublishGate {
                assessment,
                decision: input.decision,
                actor_id: None,
                has_publish_permission: input.has_publish_permission,
                version_in_use: 0,
                outcome: MenuPublishOutcome::Denied,
                reason: MenuPublishGateReason::MissingActor,
            };
            ports.record_denied_gate(&gate).await?;
            return Ok(gate);
        };
        if let Some((stored, stored_gate)) =
            ports.pending_review(&draft.id, &draft.company_id).await?
        {
            if stored != draft
                || stored_gate.assessment != assessment
                || stored_gate.version_in_use != 0
                || input.version_in_use != stored_gate.version_in_use
                || !matches!(
                    stored_gate.decision,
                    MenuHumanDecision::Pending | MenuHumanDecision::SentForReview
                )
            {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "MENU_PUBLISH_STORED_DRAFT_MISMATCH",
                    "Submit for review only the exact stored pending draft; the submitted draft does not match the version under review.",
                )
                .into());
            }
            let stored_actor = stored_gate
                .actor_id
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty());
            if stored_actor != Some(actor.as_str()) {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "MENU_PUBLISH_PENDING_AUTHOR_MISMATCH",
                    "The pending supplementary menu was submitted by another actor; its author cannot change while it awaits review.",
                )
                .into());
            }
            let record = assessment.clone().decide(input.decision, Some(actor), 0);
            return Ok(gate_menu_publish_routed(
                &assessment,
                &record,
                input.has_publish_permission,
                &input.approver_roles,
                input.organization_approver,
                None,
            ));
        }
        let record = assessment.clone().decide(input.decision, Some(actor), 0);
        let gate = gate_menu_publish_routed(
            &assessment,
            &record,
            input.has_publish_permission,
            &input.approver_roles,
            input.organization_approver,
            None,
        );
        ports.save_pending_review(&draft, &gate).await?;
        return Ok(gate);
    }
    if !input.has_publish_permission {
        let gate = MenuPublishGate {
            assessment,
            decision: input.decision,
            actor_id: actor,
            has_publish_permission: false,
            version_in_use: 0,
            outcome: MenuPublishOutcome::Denied,
            reason: MenuPublishGateReason::MissingPermission,
        };
        ports.record_denied_gate(&gate).await?;
        return Ok(gate);
    }
    let Some(actor) = actor else {
        let gate = MenuPublishGate {
            assessment,
            decision: input.decision,
            actor_id: None,
            has_publish_permission: input.has_publish_permission,
            version_in_use: 0,
            outcome: MenuPublishOutcome::Denied,
            reason: MenuPublishGateReason::MissingActor,
        };
        ports.record_denied_gate(&gate).await?;
        return Ok(gate);
    };
    let author_id = match ports.pending_review(&draft.id, &draft.company_id).await? {
        Some((stored, stored_gate))
            if stored == draft
                && stored_gate.assessment == assessment
                && stored_gate.version_in_use == 0
                && input.version_in_use == 0
                && matches!(
                    stored_gate.decision,
                    MenuHumanDecision::Pending | MenuHumanDecision::SentForReview
                ) =>
        {
            stored_gate
                .actor_id
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
        }
        _ => None,
    };
    let record = assessment
        .clone()
        .decide(MenuHumanDecision::PublishApproved, Some(actor), 0);
    let gate = gate_menu_publish_routed(
        &assessment,
        &record,
        input.has_publish_permission,
        &input.approver_roles,
        input.organization_approver,
        author_id.as_deref(),
    );
    if gate.outcome == MenuPublishOutcome::Allowed {
        let mut definition = draft;
        definition.state = MenuDefinitionState::Published;
        definition.materialize_audiences();
        ports.save_published(&definition, &gate).await?;
    } else {
        ports.record_denied_gate(&gate).await?;
    }
    Ok(gate)
}

fn lifecycle_not_permitted() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "MENU_LIFECYCLE_NOT_PERMITTED",
        "Disabling or uninstalling a supplementary menu requires publish permission.",
    )
}

fn lifecycle_missing_actor() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "MENU_LIFECYCLE_MISSING_ACTOR",
        "Disabling or uninstalling a supplementary menu requires a recorded actor.",
    )
}

fn lifecycle_not_published() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "MENU_LIFECYCLE_NOT_PUBLISHED",
        "No published supplementary menu exists for this menu.",
    )
}

fn require_lifecycle_actor(
    actor_id: Option<&str>,
    has_permission: bool,
) -> Result<(), BusinessError> {
    if actor_id.is_none_or(|actor| actor.trim().is_empty()) {
        return Err(lifecycle_missing_actor());
    }
    if !has_permission {
        return Err(lifecycle_not_permitted());
    }
    Ok(())
}

pub async fn disable_menu_definition<P: SupplementaryMenuPorts>(
    ports: &mut P,
    menu_id: &str,
    company_id: &str,
    actor_id: Option<&str>,
    has_publish_permission: bool,
) -> Result<MenuDefinition, P::Error> {
    require_lifecycle_actor(actor_id, has_publish_permission)?;
    let published = ports
        .published(menu_id, company_id)
        .await?
        .ok_or_else(lifecycle_not_published)?;
    if published.id != menu_id || published.company_id != company_id {
        return Err(lifecycle_not_published().into());
    }
    if published.state == MenuDefinitionState::Disabled {
        return Ok(published);
    }
    ports
        .disable_published(menu_id, company_id)
        .await?
        .ok_or_else(|| lifecycle_not_published().into())
}

pub async fn uninstall_menu_definition<P: SupplementaryMenuPorts>(
    ports: &mut P,
    menu_id: &str,
    company_id: &str,
    actor_id: Option<&str>,
    has_publish_permission: bool,
) -> Result<bool, P::Error> {
    require_lifecycle_actor(actor_id, has_publish_permission)?;
    ports.uninstall_published(menu_id, company_id).await
}

pub async fn preview_permission_impact<P: SupplementaryMenuPorts>(
    ports: &mut P,
    draft: &MenuDefinition,
) -> Result<PermissionImpact, P::Error> {
    let published = ports
        .published(&draft.id, &draft.company_id)
        .await?
        .filter(|value| value.id == draft.id && value.company_id == draft.company_id)
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::NotFound,
                "MENU_PERMISSION_IMPACT_NO_PUBLISHED_VERSION",
                "Preview permission impact only after a published version exists to compare against.",
            )
        })?;
    let mut impact = permission_impact(&published, draft)?;
    if !impact.affected_fields.is_empty() {
        let rows = ports
            .stored_submissions(&draft.id, &draft.company_id, published.version, 100)
            .await?;
        let names: BTreeSet<&str> = impact
            .affected_fields
            .iter()
            .map(|field| field.name.as_str())
            .collect();
        impact.records_examined = rows.len();
        impact.affected_records = rows
            .iter()
            .filter(|row| row.values.keys().any(|name| names.contains(name.as_str())))
            .count();
    }
    Ok(impact)
}

#[derive(Clone, Debug, PartialEq)]
pub struct MenuSubmissionInput {
    pub menu_id: String,
    pub company_id: String,
    pub expected_version: i64,
    pub approved_extension_fields: BTreeSet<String>,
    pub actor_roles: BTreeSet<String>,
    pub authorized_fields: BTreeSet<String>,
    pub money_write: bool,
    pub submission: Value,
}

fn submission_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "MENU_SUBMISSION_NOT_FOUND",
        "No published supplementary menu exists for this menu.",
    )
}

fn require_visible_published(
    definition: &MenuDefinition,
    menu_id: &str,
    company_id: &str,
) -> Result<(), BusinessError> {
    if definition.id != menu_id
        || definition.company_id != company_id
        || definition.state != MenuDefinitionState::Published
    {
        return Err(submission_not_found());
    }
    Ok(())
}

fn submission_money_write_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "MENU_SUBMISSION_MONEY_WRITE_DENIED",
        "Submitting a value for a money field requires money-write permission.",
    )
}

fn submission_field_not_authorized() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "MENU_SUBMISSION_FIELD_NOT_PERMITTED",
        "The submission includes a field that the actor may not set.",
    )
}

fn submission_invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("MENU_SUBMISSION_INVALID", message)
}

pub async fn validate_menu_submission<P: SupplementaryMenuPorts>(
    ports: &mut P,
    input: &MenuSubmissionInput,
) -> Result<ValidatedMenuSubmission, P::Error> {
    let bounded = |value: &str, max: usize| {
        !value.trim().is_empty()
            && value.chars().count() <= max
            && !value.chars().any(char::is_control)
    };
    if !bounded(&input.menu_id, 180) || !bounded(&input.company_id, 180) {
        return Err(submission_invalid(
            "Provide a bounded supplementary menu submission for the selected Company.",
        )
        .into());
    }
    if input.authorized_fields.len() > MAX_FIELDS
        || input
            .authorized_fields
            .iter()
            .any(|field| !identifier(field))
    {
        return Err(
            submission_invalid("Provide bounded supplementary menu authorized fields.").into(),
        );
    }
    let definition = ports
        .published(&input.menu_id, &input.company_id)
        .await?
        .ok_or_else(|| submission_not_found().into())?;
    if definition.id != input.menu_id || definition.company_id != input.company_id {
        return Err(submission_not_found().into());
    }
    let submission = MenuSubmission::parse(&input.submission)?;
    if submission
        .values
        .keys()
        .any(|name| !input.authorized_fields.contains(name))
    {
        return Err(submission_field_not_authorized().into());
    }
    let mut validated = definition.validate_submission_for_version(
        &input.approved_extension_fields,
        &input.actor_roles,
        input.expected_version,
        &submission,
    )?;
    let authorized_extensions: BTreeSet<&str> = definition
        .fields
        .iter()
        .filter(|field| input.authorized_fields.contains(&field.name))
        .map(|field| field.extension_field.as_str())
        .collect();
    validated
        .values
        .retain(|name, _| input.authorized_fields.contains(name));
    validated
        .extension_values
        .retain(|name, _| authorized_extensions.contains(&name.as_str()));
    if !input.money_write {
        let money_names: BTreeSet<&str> = definition
            .fields
            .iter()
            .filter(|field| field.kind == MenuFieldKind::Money)
            .map(|field| field.name.as_str())
            .collect();
        if validated
            .values
            .keys()
            .any(|name| money_names.contains(name.as_str()))
        {
            return Err(submission_money_write_denied().into());
        }
    }
    Ok(validated)
}

fn submission_edit_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MENU_SUBMISSION_EDIT_UNAVAILABLE",
        "Supplementary menu form submission edits are unavailable.",
    )
}

fn submission_record_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "MENU_SUBMISSION_NOT_FOUND",
        "No editable supplementary menu submission exists for this menu.",
    )
}

fn submission_persistence_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MENU_SUBMISSION_PERSISTENCE_UNAVAILABLE",
        "Supplementary menu form submission persistence is unavailable.",
    )
}

fn submission_unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "MENU_SUBMISSION_UNAUTHENTICATED",
        "Sign in before submitting a supplementary menu form.",
    )
}

pub async fn submit_menu_submission<P: SupplementaryMenuPorts>(
    ports: &mut P,
    input: &MenuSubmissionInput,
    actor_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
    idempotency_key: &str,
) -> Result<ValidatedMenuSubmission, P::Error> {
    let actor_id = actor_id.trim();
    if actor_id.is_empty() {
        return Err(submission_unauthenticated().into());
    }
    if actor_id.chars().count() > 180 || actor_id.chars().any(char::is_control) {
        return Err(
            submission_invalid("Provide a bounded supplementary menu submission actor.").into(),
        );
    }
    let idempotency_key = CommandKey::new(idempotency_key)?;
    let validated = validate_menu_submission(ports, input).await?;
    let record = MenuSubmissionRecord {
        submission: validated.clone(),
        actor_id: actor_id.to_owned(),
        branch_id: placement_node(branch_id),
        department_id: placement_node(department_id),
        idempotency_key: idempotency_key.as_str().to_owned(),
    };
    ports.save_submission(&record).await?;
    Ok(validated)
}

#[derive(Clone, Debug, PartialEq)]
pub struct MenuSubmissionEditInput {
    pub submission_id: i64,
    pub menu_id: String,
    pub company_id: String,
    pub expected_version: i64,
    pub approved_extension_fields: BTreeSet<String>,
    pub actor_roles: BTreeSet<String>,
    pub authorized_fields: BTreeSet<String>,
    pub money_write: bool,
    pub submission: Value,
    pub write_all_records: bool,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MenuSubmissionEditRecord {
    pub submission: ValidatedMenuSubmission,
    pub submission_id: i64,
    pub editor_id: String,
    pub write_all_records: bool,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

pub async fn edit_menu_submission<P: SupplementaryMenuPorts>(
    ports: &mut P,
    input: &MenuSubmissionEditInput,
    actor_id: &str,
) -> Result<ValidatedMenuSubmission, P::Error> {
    let actor_id = actor_id.trim();
    if actor_id.is_empty() {
        return Err(submission_unauthenticated().into());
    }
    if actor_id.chars().count() > 180 || actor_id.chars().any(char::is_control) {
        return Err(
            submission_invalid("Provide a bounded supplementary menu submission actor.").into(),
        );
    }
    let bounded = |value: &str, max: usize| {
        !value.trim().is_empty()
            && value.chars().count() <= max
            && !value.chars().any(char::is_control)
    };
    if !bounded(&input.menu_id, 180) || !bounded(&input.company_id, 180) || input.submission_id < 1
    {
        return Err(submission_invalid(
            "Provide a bounded supplementary menu submission edit for the selected Company.",
        )
        .into());
    }
    if input.authorized_fields.len() > MAX_FIELDS
        || input
            .authorized_fields
            .iter()
            .any(|field| !identifier(field))
    {
        return Err(
            submission_invalid("Provide bounded supplementary menu authorized fields.").into(),
        );
    }
    if input.expected_version < 1 {
        return Err(submission_invalid("Provide a supplementary menu submission version.").into());
    }
    let definition = ports
        .published(&input.menu_id, &input.company_id)
        .await?
        .ok_or_else(|| submission_not_found().into())?;
    require_visible_published(&definition, &input.menu_id, &input.company_id)?;
    if input.expected_version != definition.version {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "MENU_SUBMISSION_VERSION_MISMATCH",
            "Edit only against the current published supplementary menu version.",
        )
        .into());
    }
    let stored = ports
        .stored_submission_for_edit(
            &input.menu_id,
            &input.company_id,
            input.expected_version,
            input.submission_id,
            Some(actor_id),
            input.write_all_records,
            input.branch_id.as_deref(),
            input.department_id.as_deref(),
        )
        .await?
        .ok_or_else(|| submission_record_not_found().into())?;
    if stored.version != input.expected_version {
        return Err(submission_record_not_found().into());
    }
    if !input.write_all_records && stored.actor_id != actor_id {
        return Err(submission_record_not_found().into());
    }
    let validated = validate_menu_submission(
        ports,
        &MenuSubmissionInput {
            menu_id: input.menu_id.clone(),
            company_id: input.company_id.clone(),
            expected_version: input.expected_version,
            approved_extension_fields: input.approved_extension_fields.clone(),
            actor_roles: input.actor_roles.clone(),
            authorized_fields: input.authorized_fields.clone(),
            money_write: input.money_write,
            submission: input.submission.clone(),
        },
    )
    .await?;
    let record = MenuSubmissionEditRecord {
        submission: validated.clone(),
        submission_id: input.submission_id,
        editor_id: actor_id.to_owned(),
        write_all_records: input.write_all_records,
        branch_id: placement_node(input.branch_id.as_deref()),
        department_id: placement_node(input.department_id.as_deref()),
    };
    ports.update_submission(&record).await?;
    Ok(validated)
}

pub const MENU_SUBMISSION_READ_LIMIT: usize = 50;

fn submission_read_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MENU_SUBMISSION_READ_UNAVAILABLE",
        "Supplementary menu form submission reads are unavailable.",
    )
}

async fn visible_menu_submissions<P: SupplementaryMenuPorts>(
    ports: &mut P,
    input: &MenuSubmissionReadInput,
    export: bool,
) -> Result<Vec<VisibleMenuSubmission>, P::Error> {
    let bounded = |value: &str, max: usize| {
        !value.trim().is_empty()
            && value.chars().count() <= max
            && !value.chars().any(char::is_control)
    };
    if !bounded(&input.menu_id, 180) || !bounded(&input.company_id, 180) {
        return Err(submission_invalid(
            "Provide a bounded supplementary menu submission read for the selected Company.",
        )
        .into());
    }
    if input.authorized_fields.len() > MAX_FIELDS
        || input
            .authorized_fields
            .iter()
            .any(|field| !identifier(field))
    {
        return Err(
            submission_invalid("Provide bounded supplementary menu authorized fields.").into(),
        );
    }
    if input.expected_version < 1 {
        return Err(submission_invalid("Provide a supplementary menu submission version.").into());
    }
    let mut definition = ports
        .published(&input.menu_id, &input.company_id)
        .await?
        .ok_or_else(|| submission_not_found().into())?;
    require_visible_published(&definition, &input.menu_id, &input.company_id)?;
    definition.materialize_audiences();
    if input.expected_version != definition.version {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "MENU_SUBMISSION_VERSION_MISMATCH",
            "Read only against the current published supplementary menu version.",
        )
        .into());
    }
    let actor = input
        .actor_id
        .as_deref()
        .map(str::trim)
        .filter(|actor| !actor.is_empty());
    if !input.read_all_records && actor.is_none() {
        return Ok(Vec::new());
    }
    let stored = ports
        .stored_submissions_scoped(
            &input.menu_id,
            &input.company_id,
            input.expected_version,
            MENU_SUBMISSION_READ_LIMIT,
            actor,
            input.read_all_records,
            input.branch_id.as_deref(),
            input.department_id.as_deref(),
        )
        .await?;
    let mut visible = Vec::with_capacity(stored.len());
    for row in stored {
        if row.version != input.expected_version {
            continue;
        }
        let values = definition.visible_values(
            &input.approved_extension_fields,
            &input.actor_roles,
            &input.authorized_fields,
            input.money_allowed,
            export,
            &row.values,
        )?;
        let disclosed = input.read_all_records || actor.is_some_and(|actor| row.actor_id == actor);
        visible.push(VisibleMenuSubmission {
            id: row.id,
            menu_id: definition.id.clone(),
            company_id: definition.company_id.clone(),
            version: row.version,
            actor_id: disclosed.then_some(row.actor_id),
            values,
        });
    }
    Ok(visible)
}

pub async fn read_menu_submissions<P: SupplementaryMenuPorts>(
    ports: &mut P,
    input: &MenuSubmissionReadInput,
) -> Result<Vec<VisibleMenuSubmission>, P::Error> {
    visible_menu_submissions(ports, input, false).await
}

pub async fn export_menu_submissions<P: SupplementaryMenuPorts>(
    ports: &mut P,
    input: &MenuSubmissionReadInput,
) -> Result<Vec<VisibleMenuSubmission>, P::Error> {
    visible_menu_submissions(ports, input, true).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::application_transport::{
        AiTransportPorts, DnsAnswer, DnsKind, WireResponse, generate_provider_json,
    };
    use crate::supplementary_menu::menu_impact::{MenuImpact, classify_menu_impact};
    use crate::providers::domain_providers::{AiProtocol, credential_unavailable};
    use crate::quota::domain_quota::{FundingSource, QuotaOutcome};
    use crate::supplementary_menu::domain_supplementary_menu::{
        MenuDefinitionState, MenuField, MenuFieldKind, MenuStorageBinding, MenuSubmissionValue,
    };
    use serde_json::json;
    use std::collections::BTreeMap;

    fn assessment(level: MenuImpactLevel) -> MenuImpactAssessment {
        MenuImpactAssessment {
            menu_id: "menu-shift-record".to_owned(),
            company_id: "company".to_owned(),
            published_version: 1,
            draft_version: 2,
            impact: MenuImpact {
                level,
                reasons: Vec::new(),
            },
            content_hash: String::new(),
            routes: Vec::new(),
            requires_reapproval: false,
        }
    }

    fn gated(
        level: MenuImpactLevel,
        decision: MenuHumanDecision,
        permission: bool,
    ) -> MenuPublishGate {
        let found = assessment(level);
        let record = found
            .clone()
            .decide(decision, Some("editor-1".to_owned()), 1);
        gate_menu_publish(&found, &record, permission)
    }

    const DECISIONS: [MenuHumanDecision; 4] = [
        MenuHumanDecision::Pending,
        MenuHumanDecision::PublishApproved,
        MenuHumanDecision::PublishDenied,
        MenuHumanDecision::SentForReview,
    ];

    #[test]
    fn menu_cursor_roundtrips_only_the_encoded_visible_id() {
        let token = encode_menu_cursor("menu-shift-record");
        assert_eq!(decode_menu_cursor(&token).unwrap(), "menu-shift-record");
        assert!(decode_menu_cursor("").is_err());
        assert!(decode_menu_cursor("!!!").is_err());
        assert!(decode_menu_cursor("aGVsbG8").is_err());
        assert!(decode_menu_cursor(&"A".repeat(513)).is_err());
    }

    #[test]
    fn gate_high_always_denied() {
        for decision in DECISIONS {
            for permission in [false, true] {
                let gate = gated(MenuImpactLevel::High, decision, permission);
                assert_eq!(gate.outcome, MenuPublishOutcome::Denied, "{decision:?}");
                assert_eq!(gate.reason, MenuPublishGateReason::HighImpact);
            }
        }
    }

    #[test]
    fn gate_unknown_allowed_only_when_approved() {
        let gate = gated(
            MenuImpactLevel::Unknown,
            MenuHumanDecision::PublishApproved,
            true,
        );
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(gate.reason, MenuPublishGateReason::ApprovedToPublish);
        let gate = gated(
            MenuImpactLevel::Unknown,
            MenuHumanDecision::PublishApproved,
            false,
        );
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::MissingPermission);
        for permission in [false, true] {
            for decision in [MenuHumanDecision::Pending, MenuHumanDecision::SentForReview] {
                let gate = gated(MenuImpactLevel::Unknown, decision, permission);
                assert_eq!(
                    gate.outcome,
                    MenuPublishOutcome::RequiresReview,
                    "{decision:?}"
                );
                assert_eq!(gate.reason, MenuPublishGateReason::UnknownImpact);
            }
            let gate = gated(
                MenuImpactLevel::Unknown,
                MenuHumanDecision::PublishDenied,
                permission,
            );
            assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
            assert_eq!(gate.reason, MenuPublishGateReason::PublishDenied);
        }
    }

    #[test]
    fn gate_medium_matrix() {
        let gate = gated(
            MenuImpactLevel::Medium,
            MenuHumanDecision::PublishApproved,
            true,
        );
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(gate.reason, MenuPublishGateReason::ApprovedToPublish);
        let gate = gated(
            MenuImpactLevel::Medium,
            MenuHumanDecision::PublishApproved,
            false,
        );
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::MissingPermission);
        for permission in [false, true] {
            for decision in [MenuHumanDecision::Pending, MenuHumanDecision::SentForReview] {
                let gate = gated(MenuImpactLevel::Medium, decision, permission);
                assert_eq!(gate.outcome, MenuPublishOutcome::RequiresReview);
                assert_eq!(gate.reason, MenuPublishGateReason::AwaitingDecision);
            }
            let gate = gated(
                MenuImpactLevel::Medium,
                MenuHumanDecision::PublishDenied,
                permission,
            );
            assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
            assert_eq!(gate.reason, MenuPublishGateReason::PublishDenied);
        }
    }

    #[test]
    fn gate_low_matrix() {
        let gate = gated(
            MenuImpactLevel::Low,
            MenuHumanDecision::PublishApproved,
            true,
        );
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(gate.reason, MenuPublishGateReason::ApprovedToPublish);
        let gate = gated(
            MenuImpactLevel::Low,
            MenuHumanDecision::PublishApproved,
            false,
        );
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::MissingPermission);
        for permission in [false, true] {
            for decision in [MenuHumanDecision::Pending, MenuHumanDecision::SentForReview] {
                let gate = gated(MenuImpactLevel::Low, decision, permission);
                assert_eq!(gate.outcome, MenuPublishOutcome::RequiresReview);
                assert_eq!(gate.reason, MenuPublishGateReason::AwaitingDecision);
            }
            let gate = gated(
                MenuImpactLevel::Low,
                MenuHumanDecision::PublishDenied,
                permission,
            );
            assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
            assert_eq!(gate.reason, MenuPublishGateReason::PublishDenied);
        }
    }

    #[test]
    fn gate_identity_mismatch_never_allowed() {
        let found = assessment(MenuImpactLevel::Low);
        let record = found.clone().decide(
            MenuHumanDecision::PublishApproved,
            Some("editor-1".to_owned()),
            1,
        );
        let mut other_menu = assessment(MenuImpactLevel::Low);
        other_menu.menu_id = "menu-other".to_owned();
        let gate = gate_menu_publish(&other_menu, &record, true);
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::IdentityMismatch);
        let mut other_company = assessment(MenuImpactLevel::Low);
        other_company.company_id = "company-two".to_owned();
        let gate = gate_menu_publish(&other_company, &record, true);
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::IdentityMismatch);
        let stale = found.clone().decide(
            MenuHumanDecision::PublishApproved,
            Some("editor-1".to_owned()),
            2,
        );
        let gate = gate_menu_publish(&found, &stale, true);
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::IdentityMismatch);
        let medium = assessment(MenuImpactLevel::Medium);
        let gate = gate_menu_publish(&medium, &record, true);
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::IdentityMismatch);
    }

    #[test]
    fn gate_approval_for_one_content_never_gates_substituted_content() {
        let published = definition(MenuDefinitionState::Published, 1);
        let mut approved_draft = definition(MenuDefinitionState::Draft, 2);
        approved_draft.title = "Shift notes".to_owned();
        let found = classify_menu_impact(&published, &approved_draft);
        let record = found.clone().decide(
            MenuHumanDecision::PublishApproved,
            Some("editor-1".to_owned()),
            1,
        );
        assert_eq!(
            gate_menu_publish(&found, &record, true).outcome,
            MenuPublishOutcome::Allowed
        );
        let mut substituted = definition(MenuDefinitionState::Draft, 2);
        substituted.title = "Other notes".to_owned();
        let other = classify_menu_impact(&published, &substituted);
        assert_eq!(other.impact, found.impact);
        let gate = gate_menu_publish(&other, &record, true);
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::IdentityMismatch);
        let reparsed =
            MenuDefinition::parse(&serde_json::to_value(&approved_draft).unwrap()).unwrap();
        let same = classify_menu_impact(&published, &reparsed);
        assert_eq!(same.content_hash, found.content_hash);
        assert_eq!(
            gate_menu_publish(&same, &record, true).outcome,
            MenuPublishOutcome::Allowed
        );
    }

    #[test]
    fn gate_requires_recorded_actor_to_allow() {
        for level in [
            MenuImpactLevel::Low,
            MenuImpactLevel::Medium,
            MenuImpactLevel::Unknown,
        ] {
            for actor in [None, Some(String::new()), Some(" ".to_owned())] {
                let found = assessment(level);
                let record = found
                    .clone()
                    .decide(MenuHumanDecision::PublishApproved, actor, 1);
                let gate = gate_menu_publish(&found, &record, true);
                assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
                assert_eq!(gate.reason, MenuPublishGateReason::MissingActor);
            }
        }
    }

    #[test]
    fn gate_record_carries_contract_facts() {
        let gate = gated(
            MenuImpactLevel::Medium,
            MenuHumanDecision::PublishApproved,
            true,
        );
        assert_eq!(gate.assessment.menu_id, "menu-shift-record");
        assert_eq!(gate.assessment.company_id, "company");
        assert_eq!(gate.assessment.impact.level, MenuImpactLevel::Medium);
        assert_eq!(gate.assessment.published_version, 1);
        assert_eq!(gate.assessment.draft_version, 2);
        assert_eq!(gate.decision, MenuHumanDecision::PublishApproved);
        assert_eq!(gate.actor_id.as_deref(), Some("editor-1"));
        assert!(gate.has_publish_permission);
        assert_eq!(gate.version_in_use, 1);
    }

    fn definition(state: MenuDefinitionState, version: i64) -> MenuDefinition {
        MenuDefinition {
            id: "menu-shift-record".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift record".to_owned(),
            version,
            state,
            storage: MenuStorageBinding {
                collection: "ext_shift_records".to_owned(),
            },
            fields: vec![MenuField {
                name: "note".to_owned(),
                label: "Note".to_owned(),
                kind: MenuFieldKind::Text,
                required: true,
                validation: None,
                default: None,
                audience: Vec::new(),
                read_audience: Vec::new(),
                export_audience: Vec::new(),
                extension_field: "shift.note".to_owned(),
            }],
        }
    }

    #[test]
    fn gate_follows_classified_levels() {
        let published = definition(MenuDefinitionState::Published, 1);
        let mut low = definition(MenuDefinitionState::Draft, 2);
        low.title = "Shift notes".to_owned();
        let found = classify_menu_impact(&published, &low);
        assert_eq!(found.impact.level, MenuImpactLevel::Low);
        let record = found.clone().decide(
            MenuHumanDecision::PublishApproved,
            Some("editor-1".to_owned()),
            1,
        );
        assert_eq!(
            gate_menu_publish(&found, &record, true).outcome,
            MenuPublishOutcome::Allowed
        );
        assert_eq!(
            gate_menu_publish(&found, &record, false).outcome,
            MenuPublishOutcome::Denied
        );
        let mut medium = definition(MenuDefinitionState::Draft, 2);
        medium.fields.push(MenuField {
            name: "extra".to_owned(),
            label: "Extra".to_owned(),
            kind: MenuFieldKind::Text,
            required: false,
            validation: None,
            default: None,
            audience: Vec::new(),
            read_audience: Vec::new(),
            export_audience: Vec::new(),
            extension_field: "shift.extra".to_owned(),
        });
        let found = classify_menu_impact(&published, &medium);
        assert_eq!(found.impact.level, MenuImpactLevel::Medium);
        let record =
            found
                .clone()
                .decide(MenuHumanDecision::Pending, Some("editor-1".to_owned()), 1);
        assert_eq!(
            gate_menu_publish(&found, &record, true).outcome,
            MenuPublishOutcome::RequiresReview
        );
        let mut high = definition(MenuDefinitionState::Draft, 2);
        high.storage.collection = "core_shift_records".to_owned();
        let found = classify_menu_impact(&published, &high);
        assert_eq!(found.impact.level, MenuImpactLevel::High);
        let record = found.clone().decide(
            MenuHumanDecision::PublishApproved,
            Some("editor-1".to_owned()),
            1,
        );
        assert_eq!(
            gate_menu_publish(&found, &record, true).outcome,
            MenuPublishOutcome::Denied
        );
        let mut unknown = definition(MenuDefinitionState::Draft, 2);
        unknown.fields.clear();
        let found = classify_menu_impact(&published, &unknown);
        assert_eq!(found.impact.level, MenuImpactLevel::Unknown);
        let record = found.clone().decide(
            MenuHumanDecision::PublishApproved,
            Some("editor-1".to_owned()),
            1,
        );
        assert_eq!(
            gate_menu_publish(&found, &record, true).outcome,
            MenuPublishOutcome::Denied
        );
        assert_eq!(
            gate_menu_publish_routed(
                &found,
                &record,
                true,
                &BTreeSet::new(),
                true,
                Some("author-1"),
            )
            .outcome,
            MenuPublishOutcome::Allowed
        );
        assert_eq!(
            gate_menu_publish(&found, &record, false).outcome,
            MenuPublishOutcome::Denied
        );
    }

    #[test]
    fn gate_labels_are_stable() {
        assert_eq!(MenuPublishOutcome::Allowed.as_str(), "allowed");
        assert_eq!(
            MenuPublishOutcome::RequiresReview.as_str(),
            "requires-review"
        );
        assert_eq!(MenuPublishOutcome::Denied.as_str(), "denied");
        assert_eq!(
            MenuPublishGateReason::IdentityMismatch.as_str(),
            "identity-mismatch"
        );
        assert_eq!(MenuPublishGateReason::HighImpact.as_str(), "high-impact");
        assert_eq!(
            MenuPublishGateReason::PublishDenied.as_str(),
            "publish-denied"
        );
        assert_eq!(
            MenuPublishGateReason::UnknownImpact.as_str(),
            "unknown-impact"
        );
        assert_eq!(
            MenuPublishGateReason::AwaitingDecision.as_str(),
            "awaiting-decision"
        );
        assert_eq!(
            MenuPublishGateReason::MissingPermission.as_str(),
            "missing-publish-permission"
        );
        assert_eq!(
            MenuPublishGateReason::MissingActor.as_str(),
            "missing-actor"
        );
        assert_eq!(
            MenuPublishGateReason::ApprovedToPublish.as_str(),
            "approved-to-publish"
        );
        assert_eq!(
            MenuPublishGateReason::ApprovalRouteNotSatisfied.as_str(),
            "approval-route-not-satisfied"
        );
        assert_eq!(
            MenuPublishGateReason::SelfApprovalDenied.as_str(),
            "self-approval-denied"
        );
        assert_eq!(
            MenuPublishGateReason::InvalidApprovalRoutes.as_str(),
            "invalid-approval-routes"
        );
    }

    #[test]
    fn parses_and_validates_through_the_application_service() {
        let approved: BTreeSet<String> = ["shift.note".to_owned()].into_iter().collect();
        let definition = parse_menu_definition(
            &json!({
                "id": "menu-shift-record",
                "companyId": "company",
                "title": "Shift record",
                "version": 1,
                "storage": {"collection": "ext_shift_records"},
                "fields": [
                    {"name": "note", "label": "Note", "kind": "text", "required": true,
                     "extensionField": "shift.note"}
                ]
            }),
            &approved,
        )
        .unwrap();
        validate_menu_definition(&definition, &approved).unwrap();
        assert!(
            parse_menu_definition(
                &json!({
                    "id": "menu-shift-record",
                    "companyId": "company",
                    "title": "Shift record",
                    "version": 1,
                    "storage": {"collection": "ext_shift_records"},
                    "fields": [
                        {"name": "note", "label": "Note", "kind": "text",
                         "extensionField": "shift.other"}
                    ]
                }),
                &approved,
            )
            .is_err()
        );
    }

    struct Fake {
        published: Option<MenuDefinition>,
        published_gate: Option<MenuPublishGate>,
        denied_gates: Vec<MenuPublishGate>,
        pending: Option<(MenuDefinition, MenuPublishGate)>,
        draft: Option<MenuDraftRecord>,
        submissions: Vec<MenuSubmissionRecord>,
        stored: Vec<StoredMenuSubmission>,
        edits: Vec<MenuSubmissionEditRecord>,
    }

    impl SupplementaryMenuPorts for Fake {
        type Error = BusinessError;

        async fn published(
            &mut self,
            menu_id: &str,
            company_id: &str,
        ) -> Result<Option<MenuDefinition>, BusinessError> {
            Ok(self
                .published
                .clone()
                .filter(|value| value.id == menu_id && value.company_id == company_id))
        }

        async fn pending_review(
            &mut self,
            menu_id: &str,
            company_id: &str,
        ) -> Result<Option<(MenuDefinition, MenuPublishGate)>, BusinessError> {
            Ok(self
                .pending
                .clone()
                .filter(|(value, _)| value.id == menu_id && value.company_id == company_id))
        }

        async fn save_pending_review(
            &mut self,
            draft: &MenuDefinition,
            gate: &MenuPublishGate,
        ) -> Result<(), BusinessError> {
            self.pending = Some((draft.clone(), gate.clone()));
            Ok(())
        }

        async fn save_published(
            &mut self,
            value: &MenuDefinition,
            gate: &MenuPublishGate,
        ) -> Result<(), BusinessError> {
            self.published = Some(value.clone());
            self.published_gate = Some(gate.clone());
            self.pending = None;
            Ok(())
        }

        async fn disable_published(
            &mut self,
            menu_id: &str,
            company_id: &str,
        ) -> Result<Option<MenuDefinition>, BusinessError> {
            let Some(definition) = self.published.as_mut() else {
                return Ok(None);
            };
            if definition.id != menu_id || definition.company_id != company_id {
                return Ok(None);
            }
            definition.state = MenuDefinitionState::Disabled;
            Ok(Some(definition.clone()))
        }

        async fn uninstall_published(
            &mut self,
            menu_id: &str,
            company_id: &str,
        ) -> Result<bool, BusinessError> {
            let existed = self
                .published
                .as_ref()
                .is_some_and(|value| value.id == menu_id && value.company_id == company_id);
            if existed {
                self.published = None;
            }
            if self
                .pending
                .as_ref()
                .is_some_and(|(value, _)| value.id == menu_id && value.company_id == company_id)
            {
                self.pending = None;
            }
            if self.draft.as_ref().is_some_and(|record| {
                record.definition.id == menu_id && record.definition.company_id == company_id
            }) {
                self.draft = None;
            }
            Ok(existed)
        }

        async fn record_denied_gate(
            &mut self,
            gate: &MenuPublishGate,
        ) -> Result<(), BusinessError> {
            self.denied_gates.push(gate.clone());
            Ok(())
        }

        async fn stored_assessments(
            &mut self,
            company_id: &str,
            menu_id: &str,
            limit: usize,
        ) -> Result<Vec<MenuPublishGate>, BusinessError> {
            let mut gates: Vec<MenuPublishGate> = self
                .denied_gates
                .iter()
                .filter(|gate| {
                    gate.assessment.company_id == company_id && gate.assessment.menu_id == menu_id
                })
                .cloned()
                .collect();
            gates.reverse();
            gates.truncate(limit);
            Ok(gates)
        }

        async fn save_draft(&mut self, draft: &MenuDraftRecord) -> Result<(), BusinessError> {
            self.draft = Some(draft.clone());
            Ok(())
        }

        async fn load_draft(
            &mut self,
            menu_id: &str,
            company_id: &str,
        ) -> Result<Option<MenuDraftRecord>, BusinessError> {
            Ok(self.draft.clone().filter(|value| {
                value.definition.id == menu_id && value.definition.company_id == company_id
            }))
        }

        async fn save_submission(
            &mut self,
            record: &MenuSubmissionRecord,
        ) -> Result<(), BusinessError> {
            self.submissions.push(record.clone());
            Ok(())
        }

        async fn stored_submissions(
            &mut self,
            _menu_id: &str,
            _company_id: &str,
            version: i64,
            limit: usize,
        ) -> Result<Vec<StoredMenuSubmission>, BusinessError> {
            let mut rows: Vec<StoredMenuSubmission> = self
                .stored
                .iter()
                .filter(|row| row.version == version)
                .cloned()
                .collect();
            rows.truncate(limit);
            Ok(rows)
        }

        async fn update_submission(
            &mut self,
            record: &MenuSubmissionEditRecord,
        ) -> Result<(), BusinessError> {
            let updated = {
                let Some(row) = self.stored.iter_mut().find(|row| {
                    row.id == record.submission_id && row.version == record.submission.version
                }) else {
                    return Err(submission_record_not_found());
                };
                let owner = row.actor_id == record.editor_id;
                let in_scope = record.write_all_records
                    || owner
                    || same_placement(
                        record.branch_id.as_deref(),
                        record.department_id.as_deref(),
                        row.branch_id.as_deref(),
                        row.department_id.as_deref(),
                    );
                if !in_scope || (!record.write_all_records && !owner) {
                    return Err(submission_record_not_found());
                }
                row.values = record
                    .submission
                    .values
                    .iter()
                    .map(|(name, value)| (name.clone(), value.as_json()))
                    .collect();
                true
            };
            assert!(updated);
            self.edits.push(record.clone());
            Ok(())
        }
    }

    fn approved_fields() -> BTreeSet<String> {
        ["shift.note".to_owned(), "shift.extra".to_owned()]
            .into_iter()
            .collect()
    }

    fn store() -> Fake {
        Fake {
            published: Some(definition(MenuDefinitionState::Published, 1)),
            published_gate: None,
            denied_gates: Vec::new(),
            pending: None,
            draft: None,
            submissions: Vec::new(),
            stored: Vec::new(),
            edits: Vec::new(),
        }
    }

    fn publish_input(
        draft: &MenuDefinition,
        decision: MenuHumanDecision,
        actor_id: Option<String>,
        permission: bool,
        version_in_use: i64,
    ) -> MenuPublishInput {
        publish_input_routed(
            draft,
            decision,
            actor_id,
            permission,
            version_in_use,
            &[],
            false,
            None,
        )
    }

    fn publish_input_routed(
        draft: &MenuDefinition,
        decision: MenuHumanDecision,
        actor_id: Option<String>,
        permission: bool,
        version_in_use: i64,
        approver_roles: &[&str],
        organization_approver: bool,
        author_id: Option<&str>,
    ) -> MenuPublishInput {
        MenuPublishInput {
            draft: serde_json::to_value(draft).unwrap(),
            approved_extension_fields: approved_fields(),
            decision,
            actor_id,
            has_publish_permission: permission,
            version_in_use,
            approver_roles: approver_roles.iter().map(|role| role.to_string()).collect(),
            organization_approver,
            author_id: author_id.map(str::to_owned),
        }
    }

    fn extra_field() -> MenuField {
        MenuField {
            name: "extra".to_owned(),
            label: "Extra".to_owned(),
            kind: MenuFieldKind::Text,
            required: false,
            validation: None,
            default: None,
            audience: Vec::new(),
            read_audience: Vec::new(),
            export_audience: Vec::new(),
            extension_field: "shift.extra".to_owned(),
        }
    }

    async fn reread_published(fake: &mut Fake) -> MenuDefinition {
        fake.published("menu-shift-record", "company")
            .await
            .unwrap()
            .unwrap()
    }

    async fn reread_pending(fake: &mut Fake) -> Option<(MenuDefinition, MenuPublishGate)> {
        fake.pending_review("menu-shift-record", "company")
            .await
            .unwrap()
    }

    struct ForeignPublishedPorts {
        published: Option<MenuDefinition>,
        saved: Option<MenuDefinition>,
        denied: Vec<MenuPublishGate>,
    }

    impl SupplementaryMenuPorts for ForeignPublishedPorts {
        type Error = BusinessError;

        async fn published(
            &mut self,
            _menu_id: &str,
            _company_id: &str,
        ) -> Result<Option<MenuDefinition>, BusinessError> {
            Ok(self.published.clone())
        }

        async fn pending_review(
            &mut self,
            _menu_id: &str,
            _company_id: &str,
        ) -> Result<Option<(MenuDefinition, MenuPublishGate)>, BusinessError> {
            Ok(None)
        }

        async fn save_pending_review(
            &mut self,
            _draft: &MenuDefinition,
            _gate: &MenuPublishGate,
        ) -> Result<(), BusinessError> {
            Ok(())
        }

        async fn save_published(
            &mut self,
            definition: &MenuDefinition,
            _gate: &MenuPublishGate,
        ) -> Result<(), BusinessError> {
            self.saved = Some(definition.clone());
            Ok(())
        }

        async fn record_denied_gate(
            &mut self,
            gate: &MenuPublishGate,
        ) -> Result<(), BusinessError> {
            self.denied.push(gate.clone());
            Ok(())
        }

        async fn save_draft(&mut self, _draft: &MenuDraftRecord) -> Result<(), BusinessError> {
            Ok(())
        }

        async fn load_draft(
            &mut self,
            _menu_id: &str,
            _company_id: &str,
        ) -> Result<Option<MenuDraftRecord>, BusinessError> {
            Ok(None)
        }

        async fn stored_submissions(
            &mut self,
            _menu_id: &str,
            _company_id: &str,
            _version: i64,
            _limit: usize,
        ) -> Result<Vec<StoredMenuSubmission>, BusinessError> {
            Ok(Vec::new())
        }
    }

    fn foreign_published_ports() -> ForeignPublishedPorts {
        let mut published = definition(MenuDefinitionState::Published, 1);
        published.company_id = "company-two".to_owned();
        ForeignPublishedPorts {
            published: Some(published),
            saved: None,
            denied: Vec::new(),
        }
    }

    #[tokio::test]
    async fn preview_permission_impact_counts_records_with_affected_fields() {
        let mut fake = store();
        fake.stored = vec![
            StoredMenuSubmission {
                id: 1,
                version: 1,
                actor_id: "editor-1".to_owned(),
                branch_id: None,
                department_id: None,
                values: BTreeMap::from([("note".to_owned(), json!("Morning shift"))]),
            },
            StoredMenuSubmission {
                id: 2,
                version: 1,
                actor_id: "editor-2".to_owned(),
                branch_id: None,
                department_id: None,
                values: BTreeMap::from([("other".to_owned(), json!("Other"))]),
            },
        ];
        let mut draft = definition(MenuDefinitionState::Draft, 2);
        draft.fields[0].audience = vec!["managers".to_owned()];
        let impact = preview_permission_impact(&mut fake, &draft).await.unwrap();
        assert_eq!(impact.menu_id, "menu-shift-record");
        assert_eq!(impact.affected_fields.len(), 1);
        assert_eq!(impact.affected_fields[0].name, "note");
        assert_eq!(impact.affected_fields[0].write_lost, vec!["*".to_owned()]);
        assert!(impact.denied_by_change.iter().any(|change| {
            change.field == "note"
                && change.action == crate::supplementary_menu::menu_impact::FieldAccessAction::Write
                && change.tags == vec!["*".to_owned()]
        }));
        assert_eq!(impact.records_examined, 2);
        assert_eq!(impact.affected_records, 1);
        assert_eq!(fake.published.as_ref().unwrap().version, 1);
        assert!(fake.pending.is_none());
        assert!(fake.submissions.is_empty());
    }

    #[tokio::test]
    async fn preview_permission_impact_no_impact_edit_examines_no_records() {
        let mut fake = store();
        fake.stored = vec![StoredMenuSubmission {
            id: 1,
            version: 1,
            actor_id: "editor-1".to_owned(),
            branch_id: None,
            department_id: None,
            values: BTreeMap::from([("note".to_owned(), json!("Morning shift"))]),
        }];
        let mut draft = definition(MenuDefinitionState::Draft, 2);
        draft.title = "Shift notes".to_owned();
        let impact = preview_permission_impact(&mut fake, &draft).await.unwrap();
        assert!(impact.affected_fields.is_empty());
        assert!(impact.denied_by_change.is_empty());
        assert_eq!(impact.records_examined, 0);
        assert_eq!(impact.affected_records, 0);
    }

    #[tokio::test]
    async fn preview_permission_impact_without_published_baseline_fails_closed() {
        let mut fake = store();
        fake.published = None;
        let draft = definition(MenuDefinitionState::Draft, 1);
        let error = preview_permission_impact(&mut fake, &draft)
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_PERMISSION_IMPACT_NO_PUBLISHED_VERSION");
        assert!(fake.pending.is_none());
        assert!(fake.submissions.is_empty());
    }

    #[tokio::test]
    async fn preview_permission_impact_rejects_published_baseline_from_another_company() {
        let mut ports = foreign_published_ports();
        let draft = definition(MenuDefinitionState::Draft, 2);
        let error = preview_permission_impact(&mut ports, &draft)
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "MENU_PERMISSION_IMPACT_NO_PUBLISHED_VERSION");
        assert!(ports.saved.is_none());
        assert!(ports.denied.is_empty());
    }

    #[tokio::test]
    async fn publish_rejects_published_baseline_from_another_company() {
        let mut ports = foreign_published_ports();
        let mut draft = definition(MenuDefinitionState::Draft, 2);
        draft.title = "Shift notes".to_owned();
        let error = publish_menu_definition(
            &mut ports,
            &publish_input(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                1,
            ),
        )
        .await
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "MENU_PUBLISH_NO_PUBLISHED_VERSION");
        assert!(ports.saved.is_none());
        assert!(ports.denied.is_empty());
    }

    #[tokio::test]
    async fn publish_allowed_low_persists_published_with_record() {
        let mut fake = store();
        let mut draft = definition(MenuDefinitionState::Draft, 2);
        draft.title = "Shift notes".to_owned();
        let gate = publish_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                1,
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(gate.reason, MenuPublishGateReason::ApprovedToPublish);
        assert_eq!(gate.assessment.impact.level, MenuImpactLevel::Low);
        assert_eq!(gate.assessment.published_version, 1);
        assert_eq!(gate.assessment.draft_version, 2);
        assert_eq!(gate.decision, MenuHumanDecision::PublishApproved);
        assert_eq!(gate.actor_id.as_deref(), Some("editor-1"));
        assert_eq!(gate.version_in_use, 1);
        assert_eq!(gate.assessment.content_hash, draft.content_hash());
        let saved = reread_published(&mut fake).await;
        assert_eq!(saved.version, 2);
        assert_eq!(saved.state, MenuDefinitionState::Published);
        assert_eq!(saved.title, "Shift notes");
        let record = fake.published_gate.clone().unwrap();
        assert_eq!(record.assessment.impact.level, MenuImpactLevel::Low);
        assert!(
            record
                .assessment
                .impact
                .contains(crate::supplementary_menu::menu_impact::MenuImpactReason::TitleChanged)
        );
        assert_eq!(record.decision, MenuHumanDecision::PublishApproved);
        assert_eq!(record.actor_id.as_deref(), Some("editor-1"));
        assert_eq!(record.assessment.published_version, 1);
        assert_eq!(record.assessment.draft_version, 2);
        assert_eq!(record.version_in_use, 1);
        assert!(reread_pending(&mut fake).await.is_none());
    }

    #[tokio::test]
    async fn publish_allowed_medium_persists_published() {
        let mut fake = store();
        let mut draft = definition(MenuDefinitionState::Draft, 2);
        draft.fields.push(extra_field());
        let gate = publish_menu_definition(
            &mut fake,
            &publish_input_routed(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                1,
                &[],
                true,
                Some("author-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(gate.assessment.impact.level, MenuImpactLevel::Medium);
        let saved = reread_published(&mut fake).await;
        assert_eq!(saved.version, 2);
        assert_eq!(saved.fields.len(), 2);
        assert_eq!(saved.state, MenuDefinitionState::Published);
        assert!(reread_pending(&mut fake).await.is_none());
    }

    #[tokio::test]
    async fn publish_widening_requires_routed_role_and_distinct_author() {
        let mut published = definition(MenuDefinitionState::Published, 1);
        published.fields[0].audience = vec!["managers".to_owned()];
        let mut draft = definition(MenuDefinitionState::Draft, 2);
        draft.fields[0].audience = vec!["managers".to_owned(), "auditors".to_owned()];
        let found = classify_menu_impact(&published, &draft);
        assert!(found.requires_reapproval);
        let mut fake = store();
        fake.published = Some(published.clone());
        let unrouted = publish_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                1,
            ),
        )
        .await
        .unwrap();
        assert_eq!(unrouted.outcome, MenuPublishOutcome::Denied);
        assert_eq!(
            unrouted.reason,
            MenuPublishGateReason::ApprovalRouteNotSatisfied
        );
        assert_eq!(reread_published(&mut fake).await.version, 1);
        assert!(fake.published_gate.is_none());
        let wrong_role = publish_menu_definition(
            &mut fake,
            &publish_input_routed(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                1,
                &["managers"],
                false,
                Some("author-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(wrong_role.outcome, MenuPublishOutcome::Denied);
        assert_eq!(reread_published(&mut fake).await.version, 1);
        let self_approved = publish_menu_definition(
            &mut fake,
            &publish_input_routed(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                1,
                &["auditors"],
                false,
                Some("editor-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(self_approved.outcome, MenuPublishOutcome::Denied);
        assert_eq!(
            self_approved.reason,
            MenuPublishGateReason::SelfApprovalDenied
        );
        assert_eq!(reread_published(&mut fake).await.version, 1);
        let unknown_author = publish_menu_definition(
            &mut fake,
            &publish_input_routed(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                1,
                &["auditors"],
                false,
                None,
            ),
        )
        .await
        .unwrap();
        assert_eq!(unknown_author.outcome, MenuPublishOutcome::Denied);
        assert_eq!(
            unknown_author.reason,
            MenuPublishGateReason::SelfApprovalDenied
        );
        let approved = publish_menu_definition(
            &mut fake,
            &publish_input_routed(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                1,
                &["auditors"],
                false,
                Some("author-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(approved.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(approved.reason, MenuPublishGateReason::ApprovedToPublish);
        assert!(approved.assessment.requires_reapproval);
        let saved = reread_published(&mut fake).await;
        assert_eq!(saved.version, 2);
        assert_eq!(
            saved.fields[0].audience,
            vec!["managers".to_owned(), "auditors".to_owned()]
        );
    }

    #[test]
    fn gate_high_requires_organization_route_and_distinct_author() {
        let mut found = assessment(MenuImpactLevel::High);
        found.impact.reasons = vec![MenuImpactReason::CoreStorageBinding];
        found.routes = vec![MenuApprovalRoute {
            kind: MenuApprovalRouteKind::Organization,
            role: None,
            reasons: vec![MenuImpactReason::CoreStorageBinding],
        }];
        found.requires_reapproval = true;
        let record = found.clone().decide(
            MenuHumanDecision::PublishApproved,
            Some("approver-1".to_owned()),
            1,
        );
        let denied = gate_menu_publish_routed(
            &found,
            &record,
            true,
            &BTreeSet::new(),
            false,
            Some("author-1"),
        );
        assert_eq!(denied.outcome, MenuPublishOutcome::Denied);
        assert_eq!(
            denied.reason,
            MenuPublishGateReason::ApprovalRouteNotSatisfied
        );
        let self_approved = gate_menu_publish_routed(
            &found,
            &record,
            true,
            &BTreeSet::new(),
            true,
            Some("approver-1"),
        );
        assert_eq!(self_approved.outcome, MenuPublishOutcome::Denied);
        assert_eq!(
            self_approved.reason,
            MenuPublishGateReason::SelfApprovalDenied
        );
        let approved = gate_menu_publish_routed(
            &found,
            &record,
            true,
            &BTreeSet::new(),
            true,
            Some("author-1"),
        );
        assert_eq!(approved.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(approved.reason, MenuPublishGateReason::ApprovedToPublish);
    }

    #[tokio::test]
    async fn publish_initial_requires_organization_approver_distinct_from_author() {
        let draft = definition(MenuDefinitionState::Draft, 1);
        let mut fake = empty_store();
        let unrouted = publish_initial_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                0,
            ),
        )
        .await
        .unwrap();
        assert_eq!(unrouted.outcome, MenuPublishOutcome::Denied);
        assert_eq!(
            unrouted.reason,
            MenuPublishGateReason::ApprovalRouteNotSatisfied
        );
        assert!(
            fake.published("menu-shift-record", "company")
                .await
                .unwrap()
                .is_none()
        );
        let self_approved = publish_initial_menu_definition(
            &mut fake,
            &publish_input_routed(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                0,
                &[],
                true,
                Some("editor-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(self_approved.outcome, MenuPublishOutcome::Denied);
        assert_eq!(
            self_approved.reason,
            MenuPublishGateReason::SelfApprovalDenied
        );
        assert!(fake.published_gate.is_none());
        assert_eq!(fake.denied_gates.len(), 2);
    }

    #[tokio::test]
    async fn publish_requires_review_medium_lands_pending_with_record() {
        let mut fake = store();
        let mut draft = definition(MenuDefinitionState::Draft, 2);
        draft.fields.push(extra_field());
        let gate = publish_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::Pending,
                Some("editor-1".to_owned()),
                true,
                1,
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::RequiresReview);
        assert_eq!(gate.reason, MenuPublishGateReason::AwaitingDecision);
        let saved = reread_published(&mut fake).await;
        assert_eq!(saved.version, 1);
        assert_eq!(saved.state, MenuDefinitionState::Published);
        assert_eq!(saved.title, "Shift record");
        let (pending, record) = reread_pending(&mut fake).await.unwrap();
        assert_eq!(pending.version, 2);
        assert_eq!(pending.fields.len(), 2);
        assert_eq!(record.outcome, MenuPublishOutcome::RequiresReview);
        assert_eq!(record.assessment.impact.level, MenuImpactLevel::Medium);
        assert!(
            record
                .assessment
                .impact
                .contains(crate::supplementary_menu::menu_impact::MenuImpactReason::FieldAdded)
        );
        assert_eq!(record.decision, MenuHumanDecision::Pending);
        assert_eq!(record.actor_id.as_deref(), Some("editor-1"));
        assert_eq!(record.assessment.published_version, 1);
        assert_eq!(record.assessment.draft_version, 2);
        assert_eq!(record.version_in_use, 1);
        assert!(fake.published_gate.is_none());
    }

    #[tokio::test]
    async fn publish_universal_field_narrowed_by_audience_lands_pending_then_approved_completes() {
        let published = definition(MenuDefinitionState::Published, 1);
        let mut draft = definition(MenuDefinitionState::Draft, 2);
        draft.fields[0].audience = vec!["managers".to_owned()];
        let raw = classify_menu_impact(&published, &draft);
        assert_eq!(raw.impact.level, MenuImpactLevel::Unknown);
        assert!(
            raw.impact
                .contains(crate::supplementary_menu::menu_impact::MenuImpactReason::AudienceNarrowed)
        );
        assert!(
            !raw.impact
                .contains(crate::supplementary_menu::menu_impact::MenuImpactReason::AudienceWidened)
        );
        let mut fake = store();
        let gate = publish_menu_definition(
            &mut fake,
            &publish_input_routed(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                1,
                &[],
                true,
                Some("author-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::RequiresReview);
        assert_eq!(gate.reason, MenuPublishGateReason::UnknownImpact);
        assert_eq!(gate.assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(
            !gate
                .assessment
                .impact
                .contains(crate::supplementary_menu::menu_impact::MenuImpactReason::AudienceWidened)
        );
        assert!(
            gate.assessment
                .impact
                .contains(crate::supplementary_menu::menu_impact::MenuImpactReason::AudienceNarrowed)
        );
        let saved = reread_published(&mut fake).await;
        assert_eq!(saved.version, 1);
        assert!(saved.fields[0].audience.is_empty());
        let (pending, record) = reread_pending(&mut fake).await.unwrap();
        assert_eq!(pending.version, 2);
        assert_eq!(pending.fields[0].audience, vec!["managers".to_owned()]);
        assert_eq!(record.assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(fake.published_gate.is_none());
        let again = publish_menu_definition(
            &mut fake,
            &publish_input_routed(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                1,
                &[],
                true,
                Some("author-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(again.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(again.reason, MenuPublishGateReason::ApprovedToPublish);
        assert_eq!(again.assessment.impact.level, MenuImpactLevel::Unknown);
        assert_eq!(again.assessment.content_hash, draft.content_hash());
        let completed = reread_published(&mut fake).await;
        assert_eq!(completed.version, 2);
        assert_eq!(completed.state, MenuDefinitionState::Published);
        assert_eq!(completed.fields[0].audience, vec!["managers".to_owned()]);
        assert!(reread_pending(&mut fake).await.is_none());
        let record = fake.published_gate.clone().unwrap();
        assert_eq!(record.assessment.impact.level, MenuImpactLevel::Unknown);
        assert_eq!(record.assessment.content_hash, draft.content_hash());
        assert_eq!(record.decision, MenuHumanDecision::PublishApproved);
    }

    #[test]
    fn adjust_narrowing_uses_materialized_audiences_and_preserves_role_widening() {
        let mut published = definition(MenuDefinitionState::Published, 1);
        published.fields[0].audience = vec!["managers".to_owned()];
        let mut aliased = definition(MenuDefinitionState::Draft, 2);
        aliased.fields[0].audience = vec!["managers".to_owned()];
        aliased.fields[0].read_audience = vec!["managers".to_owned()];
        let raw = classify_menu_impact(&published, &aliased);
        assert_eq!(raw.impact.reasons, vec![MenuImpactReason::NoChange]);
        assert_eq!(adjust_narrowing(&published, &aliased, &raw), raw);

        let mut published = definition(MenuDefinitionState::Published, 1);
        published.fields[0].audience = vec!["auditors".to_owned()];
        let mut protected = definition(MenuDefinitionState::Draft, 2);
        protected.fields[0].audience = vec!["auditors".to_owned()];
        protected.fields[0].read_audience = vec!["managers".to_owned()];
        let raw = classify_menu_impact(&published, &protected);
        assert!(raw.impact.contains(MenuImpactReason::AudienceWidened));
        assert!(raw.impact.contains(MenuImpactReason::AudienceNarrowed));
        assert!(raw.requires_reapproval);
        let adjusted = adjust_narrowing(&published, &protected, &raw);
        assert_eq!(adjusted, raw);
        assert!(adjusted.routes.iter().any(|route| {
            route.kind == MenuApprovalRouteKind::Role
                && route.role.as_deref() == Some("managers")
                && route
                    .reasons
                    .contains(&MenuImpactReason::AudienceWidened)
        }));

        let published = definition(MenuDefinitionState::Published, 1);
        let mut narrowed = definition(MenuDefinitionState::Draft, 2);
        narrowed.fields[0].read_audience = vec!["managers".to_owned()];
        let raw = classify_menu_impact(&published, &narrowed);
        let adjusted = adjust_narrowing(&published, &narrowed, &raw);
        assert!(adjusted
            .impact
            .contains(MenuImpactReason::AudienceNarrowed));
        assert!(!adjusted.requires_reapproval);
        assert!(!adjusted.routes.iter().any(|route| {
            route.kind == MenuApprovalRouteKind::Role
                && route.role.as_deref() == Some("managers")
        }));
        assert!(adjusted.routes.iter().any(|route| {
            route.kind == MenuApprovalRouteKind::Organization
                && route
                    .reasons
                    .contains(&MenuImpactReason::AudienceNarrowed)
        }));
    }

    #[tokio::test]
    async fn publish_unknown_blocked_until_approved_then_publishes_exact_draft() {
        let mut fake = store();
        let mut draft = definition(MenuDefinitionState::Draft, 2);
        draft.fields[0].required = false;
        for decision in [MenuHumanDecision::Pending, MenuHumanDecision::SentForReview] {
            let gate = publish_menu_definition(
                &mut fake,
                &publish_input(&draft, decision, Some("editor-1".to_owned()), true, 1),
            )
            .await
            .unwrap();
            assert_eq!(gate.outcome, MenuPublishOutcome::RequiresReview);
            assert_eq!(gate.reason, MenuPublishGateReason::UnknownImpact);
            assert_eq!(gate.assessment.impact.level, MenuImpactLevel::Unknown);
            assert_eq!(gate.decision, decision);
            let saved = reread_published(&mut fake).await;
            assert_eq!(saved.version, 1);
            assert!(saved.fields[0].required);
            let (pending, record) = reread_pending(&mut fake).await.unwrap();
            assert_eq!(pending, draft);
            assert_eq!(record.decision, decision);
            assert_eq!(record.assessment.impact.level, MenuImpactLevel::Unknown);
            assert_eq!(record.assessment.content_hash, draft.content_hash());
            assert!(fake.published_gate.is_none());
        }
        let gate = publish_menu_definition(
            &mut fake,
            &publish_input_routed(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                1,
                &[],
                true,
                Some("author-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(gate.reason, MenuPublishGateReason::ApprovedToPublish);
        assert_eq!(gate.assessment.impact.level, MenuImpactLevel::Unknown);
        assert_eq!(gate.assessment.content_hash, draft.content_hash());
        assert_eq!(gate.decision, MenuHumanDecision::PublishApproved);
        assert_eq!(gate.actor_id.as_deref(), Some("editor-1"));
        assert_eq!(gate.version_in_use, 1);
        let saved = reread_published(&mut fake).await;
        assert_eq!(saved.version, 2);
        assert_eq!(saved.state, MenuDefinitionState::Published);
        assert!(!saved.fields[0].required);
        assert_eq!(saved.fields, draft.fields);
        assert!(reread_pending(&mut fake).await.is_none());
        let record = fake.published_gate.clone().unwrap();
        assert_eq!(record.assessment.impact.level, MenuImpactLevel::Unknown);
        assert_eq!(record.assessment.content_hash, draft.content_hash());
        assert_eq!(record.decision, MenuHumanDecision::PublishApproved);
        assert_eq!(record.actor_id.as_deref(), Some("editor-1"));
    }

    #[tokio::test]
    async fn publish_unknown_approved_without_permission_records_denied_only() {
        let mut fake = store();
        let mut draft = definition(MenuDefinitionState::Draft, 2);
        draft.fields[0].required = false;
        let gate = publish_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                false,
                1,
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::MissingPermission);
        assert_eq!(gate.assessment.impact.level, MenuImpactLevel::Unknown);
        let saved = reread_published(&mut fake).await;
        assert_eq!(saved.version, 1);
        assert!(saved.fields[0].required);
        assert!(reread_pending(&mut fake).await.is_none());
        assert!(fake.published_gate.is_none());
        assert_eq!(fake.denied_gates.len(), 1);
        let recorded = &fake.denied_gates[0];
        assert_eq!(recorded.outcome, MenuPublishOutcome::Denied);
        assert_eq!(recorded.reason, MenuPublishGateReason::MissingPermission);
        assert_eq!(recorded.actor_id.as_deref(), Some("editor-1"));
        assert_eq!(recorded.assessment.menu_id, "menu-shift-record");
        assert_eq!(recorded.assessment.company_id, "company");
        assert_eq!(recorded.assessment.published_version, 1);
        assert_eq!(recorded.assessment.draft_version, 2);
        assert_eq!(recorded.version_in_use, 1);
    }

    #[tokio::test]
    async fn publish_with_pending_unknown_tampered_content_hash_fails_closed() {
        let mut fake = store();
        let mut draft = definition(MenuDefinitionState::Draft, 2);
        draft.fields[0].required = false;
        let gate = publish_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::Pending,
                Some("editor-1".to_owned()),
                true,
                1,
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::RequiresReview);
        assert_eq!(gate.reason, MenuPublishGateReason::UnknownImpact);
        if let Some((_, stored_gate)) = &mut fake.pending {
            stored_gate.assessment.content_hash = "0".repeat(64);
        }
        let tampered = reread_pending(&mut fake).await.unwrap();
        let error = publish_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                1,
            ),
        )
        .await
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "MENU_PUBLISH_CONTENT_HASH_MISMATCH");
        let saved = reread_published(&mut fake).await;
        assert_eq!(saved.version, 1);
        assert!(saved.fields[0].required);
        assert_eq!(reread_pending(&mut fake).await.unwrap(), tampered);
        assert!(fake.published_gate.is_none());
        assert!(fake.denied_gates.is_empty());
    }

    #[tokio::test]
    async fn publish_denial_without_pending_records_audit_only() {
        let mut low = definition(MenuDefinitionState::Draft, 2);
        low.title = "Shift notes".to_owned();
        let mut fake = store();
        let gate = publish_menu_definition(
            &mut fake,
            &publish_input(
                &low,
                MenuHumanDecision::PublishDenied,
                Some("editor-1".to_owned()),
                true,
                1,
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::PublishDenied);
        assert_eq!(reread_published(&mut fake).await.version, 1);
        assert!(reread_pending(&mut fake).await.is_none());
        assert_eq!(fake.denied_gates.len(), 1);
        let record = &fake.denied_gates[0];
        assert_eq!(record.decision, MenuHumanDecision::PublishDenied);
        assert_eq!(record.outcome, MenuPublishOutcome::Denied);
        assert_eq!(record.reason, MenuPublishGateReason::PublishDenied);
        assert_eq!(record.actor_id.as_deref(), Some("editor-1"));
        assert_eq!(record.version_in_use, 1);
        assert_eq!(record.assessment.content_hash, low.content_hash());
        let gate = publish_menu_definition(
            &mut fake,
            &publish_input(
                &low,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                1,
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(gate.reason, MenuPublishGateReason::ApprovedToPublish);
        assert_eq!(reread_published(&mut fake).await.version, 2);
        assert!(fake.published_gate.is_some());
        assert_eq!(fake.denied_gates.len(), 1);
        let mut fake = store();
        let gate = publish_menu_definition(
            &mut fake,
            &publish_input(
                &low,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                false,
                1,
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::MissingPermission);
        assert_eq!(reread_published(&mut fake).await.version, 1);
        assert_eq!(reread_published(&mut fake).await.title, "Shift record");
        assert!(reread_pending(&mut fake).await.is_none());
        assert_eq!(fake.denied_gates.len(), 1);
        assert_eq!(
            fake.denied_gates[0].reason,
            MenuPublishGateReason::MissingPermission
        );
        let mut fake = store();
        for actor in [None, Some(String::new()), Some(" ".to_owned())] {
            let gate = publish_menu_definition(
                &mut fake,
                &publish_input(&low, MenuHumanDecision::PublishApproved, actor, true, 1),
            )
            .await
            .unwrap();
            assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
            assert_eq!(gate.reason, MenuPublishGateReason::MissingActor);
        }
        assert_eq!(reread_published(&mut fake).await.version, 1);
        assert!(reread_pending(&mut fake).await.is_none());
        assert!(fake.published_gate.is_none());
        assert_eq!(fake.denied_gates.len(), 3);
        assert!(
            fake.denied_gates
                .iter()
                .all(|gate| gate.reason == MenuPublishGateReason::MissingActor)
        );
    }

    #[tokio::test]
    async fn publish_identity_mismatch_records_denied_only() {
        let mut fake = store();
        let mut draft = definition(MenuDefinitionState::Draft, 2);
        draft.title = "Shift notes".to_owned();
        let gate = publish_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                99,
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::IdentityMismatch);
        assert_eq!(reread_published(&mut fake).await.version, 1);
        assert!(reread_pending(&mut fake).await.is_none());
        assert!(fake.published_gate.is_none());
        assert_eq!(fake.denied_gates.len(), 1);
        assert_eq!(
            fake.denied_gates[0].reason,
            MenuPublishGateReason::IdentityMismatch
        );
        assert_eq!(fake.denied_gates[0].assessment.published_version, 1);
        assert_eq!(fake.denied_gates[0].assessment.draft_version, 2);
    }

    #[tokio::test]
    async fn publish_high_core_binding_never_persists_even_when_approved() {
        let mut fake = store();
        let mut draft = definition(MenuDefinitionState::Draft, 2);
        draft.storage.collection = "core_shift_records".to_owned();
        let error = publish_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                1,
            ),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "MENU_DEFINITION_CORE_BINDING");
        let saved = reread_published(&mut fake).await;
        assert_eq!(saved.version, 1);
        assert_eq!(saved.storage.collection, "ext_shift_records");
        assert!(reread_pending(&mut fake).await.is_none());
        assert!(fake.published_gate.is_none());
    }

    #[tokio::test]
    async fn publish_invalid_draft_persists_nothing() {
        let mut fake = store();
        let mut draft = definition(MenuDefinitionState::Draft, 2);
        draft.fields[0].extension_field = "shift.other".to_owned();
        let error = publish_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                1,
            ),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "MENU_DEFINITION_UNAPPROVED_FIELD");
        assert_eq!(reread_published(&mut fake).await.version, 1);
        assert!(reread_pending(&mut fake).await.is_none());
        assert!(fake.denied_gates.is_empty());
        assert!(fake.published_gate.is_none());
    }

    #[tokio::test]
    async fn publish_without_published_version_fails_closed() {
        let mut fake = Fake {
            published: None,
            published_gate: None,
            denied_gates: Vec::new(),
            pending: None,
            draft: None,
            submissions: Vec::new(),
            stored: Vec::new(),
            edits: Vec::new(),
        };
        let draft = definition(MenuDefinitionState::Draft, 1);
        let error = publish_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                0,
            ),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "MENU_PUBLISH_NO_PUBLISHED_VERSION");
        assert!(
            fake.published("menu-shift-record", "company")
                .await
                .unwrap()
                .is_none()
        );
        assert!(reread_pending(&mut fake).await.is_none());
        assert!(fake.denied_gates.is_empty());
    }

    fn empty_store() -> Fake {
        Fake {
            published: None,
            published_gate: None,
            denied_gates: Vec::new(),
            pending: None,
            draft: None,
            submissions: Vec::new(),
            stored: Vec::new(),
            edits: Vec::new(),
        }
    }

    #[tokio::test]
    async fn publish_initial_approved_with_permission_persists_published() {
        let mut fake = empty_store();
        let draft = definition(MenuDefinitionState::Draft, 1);
        let submitted = publish_initial_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::Pending,
                Some("author-1".to_owned()),
                true,
                0,
            ),
        )
        .await
        .unwrap();
        assert_eq!(submitted.outcome, MenuPublishOutcome::RequiresReview);
        assert_eq!(submitted.version_in_use, 0);
        assert_eq!(submitted.actor_id.as_deref(), Some("author-1"));
        let gate = publish_initial_menu_definition(
            &mut fake,
            &publish_input_routed(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                0,
                &[],
                true,
                Some("editor-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(gate.reason, MenuPublishGateReason::ApprovedToPublish);
        assert_eq!(gate.assessment.published_version, 0);
        assert_eq!(gate.assessment.draft_version, 1);
        assert_eq!(gate.assessment.menu_id, "menu-shift-record");
        assert_eq!(gate.assessment.company_id, "company");
        assert_eq!(gate.assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(
            gate.assessment
                .impact
                .contains(MenuImpactReason::InitialPublicationNoBaseline)
        );
        assert_eq!(
            MenuImpactReason::InitialPublicationNoBaseline.as_str(),
            "initial-publication-no-baseline"
        );
        assert_eq!(gate.decision, MenuHumanDecision::PublishApproved);
        assert_eq!(gate.actor_id.as_deref(), Some("editor-1"));
        assert!(gate.has_publish_permission);
        assert_eq!(gate.version_in_use, 0);
        assert_eq!(gate.assessment.content_hash, draft.content_hash());
        let saved = reread_published(&mut fake).await;
        assert_eq!(saved.version, 1);
        assert_eq!(saved.state, MenuDefinitionState::Published);
        assert_eq!(saved.title, "Shift record");
        let record = fake.published_gate.clone().unwrap();
        assert_eq!(record.assessment.published_version, 0);
        assert_eq!(record.assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(
            record
                .assessment
                .impact
                .contains(MenuImpactReason::InitialPublicationNoBaseline)
        );
        assert_eq!(record.version_in_use, 0);
        assert!(reread_pending(&mut fake).await.is_none());
    }

    #[tokio::test]
    async fn publish_initial_pending_and_sent_for_review_save_pending_review() {
        for decision in [MenuHumanDecision::Pending, MenuHumanDecision::SentForReview] {
            let mut fake = empty_store();
            let draft = definition(MenuDefinitionState::Draft, 1);
            let gate = publish_initial_menu_definition(
                &mut fake,
                &publish_input(&draft, decision, Some("editor-1".to_owned()), true, 0),
            )
            .await
            .unwrap();
            assert_eq!(gate.outcome, MenuPublishOutcome::RequiresReview);
            assert_eq!(gate.reason, MenuPublishGateReason::UnknownImpact);
            assert_eq!(gate.decision, decision);
            assert_eq!(gate.actor_id.as_deref(), Some("editor-1"));
            assert_eq!(gate.version_in_use, 0);
            assert_eq!(gate.assessment, MenuImpactAssessment::initial(&draft));
            assert!(gate.has_publish_permission);
            assert!(
                fake.published("menu-shift-record", "company")
                    .await
                    .unwrap()
                    .is_none()
            );
            assert!(fake.published_gate.is_none());
            assert!(fake.denied_gates.is_empty());
            let (pending, record) = reread_pending(&mut fake).await.unwrap();
            assert_eq!(pending, draft);
            assert_eq!(record, gate);
        }
    }

    async fn land_initial_pending(
        fake: &mut Fake,
        draft: &MenuDefinition,
        actor: &str,
    ) -> MenuPublishGate {
        let gate = publish_initial_menu_definition(
            fake,
            &publish_input(
                draft,
                MenuHumanDecision::Pending,
                Some(actor.to_owned()),
                true,
                0,
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::RequiresReview);
        gate
    }

    #[tokio::test]
    async fn publish_initial_approval_without_pending_never_seeds_or_publishes() {
        let mut fake = empty_store();
        let draft = definition(MenuDefinitionState::Draft, 1);
        let gate = publish_initial_menu_definition(
            &mut fake,
            &publish_input_routed(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("approver-1".to_owned()),
                true,
                0,
                &[],
                true,
                Some("author-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(
            gate.reason,
            MenuPublishGateReason::SelfApprovalDenied
        );
        assert_eq!(gate.actor_id.as_deref(), Some("approver-1"));
        assert_eq!(gate.version_in_use, 0);
        assert!(fake
            .published("menu-shift-record", "company")
            .await
            .unwrap()
            .is_none());
        assert!(reread_pending(&mut fake).await.is_none());
        assert!(fake.published_gate.is_none());
        assert_eq!(fake.denied_gates.len(), 1);
    }

    #[tokio::test]
    async fn publish_initial_submission_author_is_immutable() {
        let mut fake = empty_store();
        let draft = definition(MenuDefinitionState::Draft, 1);
        let submitted = land_initial_pending(&mut fake, &draft, "author-1").await;
        assert_eq!(submitted.actor_id.as_deref(), Some("author-1"));
        assert_eq!(submitted.version_in_use, 0);
        let again = publish_initial_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::SentForReview,
                Some("author-1".to_owned()),
                true,
                0,
            ),
        )
        .await
        .unwrap();
        assert_eq!(again.outcome, MenuPublishOutcome::RequiresReview);
        assert_eq!(again.actor_id.as_deref(), Some("author-1"));
        let takeover = publish_initial_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::Pending,
                Some("approver-1".to_owned()),
                true,
                0,
            ),
        )
        .await
        .unwrap_err();
        assert_eq!(takeover.code, "MENU_PUBLISH_PENDING_AUTHOR_MISMATCH");
        let mut changed = draft.clone();
        changed.title = "Shift notes".to_owned();
        let forged = publish_initial_menu_definition(
            &mut fake,
            &publish_input(
                &changed,
                MenuHumanDecision::Pending,
                Some("author-1".to_owned()),
                true,
                0,
            ),
        )
        .await
        .unwrap_err();
        assert_eq!(forged.code, "MENU_PUBLISH_STORED_DRAFT_MISMATCH");
        let (pending, record) = reread_pending(&mut fake).await.unwrap();
        assert_eq!(pending, draft);
        assert_eq!(record.actor_id.as_deref(), Some("author-1"));
        assert_eq!(record, submitted);
        assert!(fake.denied_gates.is_empty());
        assert!(fake.published_gate.is_none());
    }

    #[tokio::test]
    async fn publish_initial_pending_replay_revalidates_rights_and_rejects_stale_version_and_scope() {
        let mut fake = empty_store();
        let draft = definition(MenuDefinitionState::Draft, 1);
        let submitted = land_initial_pending(&mut fake, &draft, "author-1").await;
        assert!(submitted.has_publish_permission);
        let replay = publish_initial_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::Pending,
                Some("author-1".to_owned()),
                false,
                0,
            ),
        )
        .await
        .unwrap();
        assert_eq!(replay.outcome, MenuPublishOutcome::RequiresReview);
        assert_eq!(replay.actor_id.as_deref(), Some("author-1"));
        assert!(!replay.has_publish_permission);
        assert_eq!(reread_pending(&mut fake).await.unwrap().1, submitted);
        let stale = publish_initial_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::Pending,
                Some("author-1".to_owned()),
                true,
                1,
            ),
        )
        .await
        .unwrap_err();
        assert_eq!(stale.code, "MENU_PUBLISH_STORED_DRAFT_MISMATCH");
        assert_eq!(reread_pending(&mut fake).await.unwrap().1, submitted);
        assert!(fake.denied_gates.is_empty());
        if let Some((_, gate)) = &mut fake.pending {
            gate.assessment.company_id = "other-company".to_owned();
        }
        let scoped = publish_initial_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::Pending,
                Some("author-1".to_owned()),
                true,
                0,
            ),
        )
        .await
        .unwrap_err();
        assert_eq!(scoped.code, "MENU_PUBLISH_STORED_DRAFT_MISMATCH");
        assert!(fake.published_gate.is_none());
    }

    #[tokio::test]
    async fn publish_initial_approval_rejects_stale_version_pin() {
        let mut fake = empty_store();
        let draft = definition(MenuDefinitionState::Draft, 1);
        land_initial_pending(&mut fake, &draft, "author-1").await;
        let stale = publish_initial_menu_definition(
            &mut fake,
            &publish_input_routed(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("approver-1".to_owned()),
                true,
                1,
                &[],
                true,
                Some("approver-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(stale.outcome, MenuPublishOutcome::Denied);
        assert_eq!(
            stale.reason,
            MenuPublishGateReason::SelfApprovalDenied
        );
        assert_eq!(fake.denied_gates.len(), 1);
        assert!(fake.published_gate.is_none());
        assert!(fake
            .published("menu-shift-record", "company")
            .await
            .unwrap()
            .is_none());
        let (pending, record) = reread_pending(&mut fake).await.unwrap();
        assert_eq!(pending, draft);
        assert_eq!(record.actor_id.as_deref(), Some("author-1"));
        let gate = publish_initial_menu_definition(
            &mut fake,
            &publish_input_routed(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("approver-1".to_owned()),
                true,
                0,
                &[],
                true,
                Some("approver-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(gate.reason, MenuPublishGateReason::ApprovedToPublish);
        assert_eq!(reread_published(&mut fake).await.version, 1);
        assert!(reread_pending(&mut fake).await.is_none());
    }

    #[tokio::test]
    async fn publish_initial_requires_fresh_distinct_eligible_approver() {
        let mut fake = empty_store();
        let draft = definition(MenuDefinitionState::Draft, 1);
        land_initial_pending(&mut fake, &draft, "author-1").await;
        let self_approved = publish_initial_menu_definition(
            &mut fake,
            &publish_input_routed(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("author-1".to_owned()),
                true,
                0,
                &[],
                true,
                Some("distinct-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(self_approved.outcome, MenuPublishOutcome::Denied);
        assert_eq!(
            self_approved.reason,
            MenuPublishGateReason::SelfApprovalDenied
        );
        let unrouted = publish_initial_menu_definition(
            &mut fake,
            &publish_input_routed(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("approver-1".to_owned()),
                true,
                0,
                &[],
                false,
                None,
            ),
        )
        .await
        .unwrap();
        assert_eq!(unrouted.outcome, MenuPublishOutcome::Denied);
        assert_eq!(
            unrouted.reason,
            MenuPublishGateReason::ApprovalRouteNotSatisfied
        );
        let unpermitted = publish_initial_menu_definition(
            &mut fake,
            &publish_input_routed(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("approver-1".to_owned()),
                false,
                0,
                &[],
                true,
                None,
            ),
        )
        .await
        .unwrap();
        assert_eq!(unpermitted.outcome, MenuPublishOutcome::Denied);
        assert_eq!(
            unpermitted.reason,
            MenuPublishGateReason::MissingPermission
        );
        let pending = reread_pending(&mut fake).await.unwrap();
        assert_eq!(pending.0, draft);
        assert_eq!(pending.1.actor_id.as_deref(), Some("author-1"));
        let gate = publish_initial_menu_definition(
            &mut fake,
            &publish_input_routed(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("approver-1".to_owned()),
                true,
                0,
                &[],
                true,
                Some("approver-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(gate.reason, MenuPublishGateReason::ApprovedToPublish);
        assert_eq!(gate.actor_id.as_deref(), Some("approver-1"));
        assert_eq!(gate.version_in_use, 0);
        assert_eq!(gate.assessment, MenuImpactAssessment::initial(&draft));
        assert_eq!(reread_published(&mut fake).await.version, 1);
        assert!(reread_pending(&mut fake).await.is_none());
    }

    #[tokio::test]
    async fn publish_initial_approval_with_unbound_pending_denied_pending_unchanged() {
        let mut fake = empty_store();
        let draft = definition(MenuDefinitionState::Draft, 1);
        land_initial_pending(&mut fake, &draft, "author-1").await;
        let mut changed = draft.clone();
        changed.title = "Shift notes".to_owned();
        let gate = publish_initial_menu_definition(
            &mut fake,
            &publish_input_routed(
                &changed,
                MenuHumanDecision::PublishApproved,
                Some("approver-1".to_owned()),
                true,
                0,
                &[],
                true,
                Some("author-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(
            gate.reason,
            MenuPublishGateReason::SelfApprovalDenied
        );
        let (pending, record) = reread_pending(&mut fake).await.unwrap();
        assert_eq!(pending, draft);
        assert_eq!(record.actor_id.as_deref(), Some("author-1"));
        assert!(fake
            .published("menu-shift-record", "company")
            .await
            .unwrap()
            .is_none());
        assert_eq!(fake.denied_gates.len(), 1);
    }

    #[tokio::test]
    async fn publish_initial_denied_records_denied_only() {
        let mut fake = empty_store();
        let draft = definition(MenuDefinitionState::Draft, 1);
        let gate = publish_initial_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::PublishDenied,
                Some("editor-1".to_owned()),
                true,
                0,
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::PublishDenied);
        assert!(
            fake.published("menu-shift-record", "company")
                .await
                .unwrap()
                .is_none()
        );
        assert!(reread_pending(&mut fake).await.is_none());
        assert!(fake.published_gate.is_none());
        assert_eq!(fake.denied_gates.len(), 1);
        let recorded = &fake.denied_gates[0];
        assert_eq!(recorded.outcome, MenuPublishOutcome::Denied);
        assert_eq!(recorded.reason, MenuPublishGateReason::PublishDenied);
        assert_eq!(recorded.actor_id.as_deref(), Some("editor-1"));
        assert_eq!(recorded.assessment.published_version, 0);
        assert_eq!(recorded.assessment.draft_version, 1);
        assert_eq!(recorded.version_in_use, 0);
    }

    #[tokio::test]
    async fn publish_initial_without_permission_records_denied_only() {
        let mut fake = empty_store();
        let draft = definition(MenuDefinitionState::Draft, 1);
        let gate = publish_initial_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                false,
                0,
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::MissingPermission);
        assert!(
            fake.published("menu-shift-record", "company")
                .await
                .unwrap()
                .is_none()
        );
        assert!(reread_pending(&mut fake).await.is_none());
        assert!(fake.published_gate.is_none());
        assert_eq!(fake.denied_gates.len(), 1);
        assert_eq!(
            fake.denied_gates[0].reason,
            MenuPublishGateReason::MissingPermission
        );
        assert_eq!(fake.denied_gates[0].actor_id.as_deref(), Some("editor-1"));
    }

    #[tokio::test]
    async fn publish_initial_blank_actor_records_denied_only() {
        for actor in [None, Some(String::new()), Some(" ".to_owned())] {
            let mut fake = empty_store();
            let draft = definition(MenuDefinitionState::Draft, 1);
            let gate = publish_initial_menu_definition(
                &mut fake,
                &publish_input(&draft, MenuHumanDecision::PublishApproved, actor, true, 0),
            )
            .await
            .unwrap();
            assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
            assert_eq!(gate.reason, MenuPublishGateReason::MissingActor);
            assert!(
                fake.published("menu-shift-record", "company")
                    .await
                    .unwrap()
                    .is_none()
            );
            assert!(reread_pending(&mut fake).await.is_none());
            assert!(fake.published_gate.is_none());
            assert_eq!(fake.denied_gates.len(), 1);
            assert_eq!(
                fake.denied_gates[0].reason,
                MenuPublishGateReason::MissingActor
            );
            assert!(fake.denied_gates[0].actor_id.is_none());
        }
    }

    #[tokio::test]
    async fn publish_initial_with_existing_published_fails_closed() {
        let mut fake = store();
        let mut draft = definition(MenuDefinitionState::Draft, 2);
        draft.title = "Shift notes".to_owned();
        let error = publish_initial_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                0,
            ),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "MENU_PUBLISH_INITIAL_ALREADY_PUBLISHED");
        assert_eq!(reread_published(&mut fake).await.version, 1);
        assert_eq!(reread_published(&mut fake).await.title, "Shift record");
        assert!(reread_pending(&mut fake).await.is_none());
        assert!(fake.published_gate.is_none());
        assert!(fake.denied_gates.is_empty());
    }

    #[tokio::test]
    async fn publish_initial_invalid_draft_persists_nothing() {
        let mut fake = empty_store();
        let mut draft = definition(MenuDefinitionState::Draft, 1);
        draft.fields[0].extension_field = "shift.other".to_owned();
        let error = publish_initial_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                0,
            ),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "MENU_DEFINITION_UNAPPROVED_FIELD");
        assert!(
            fake.published("menu-shift-record", "company")
                .await
                .unwrap()
                .is_none()
        );
        assert!(reread_pending(&mut fake).await.is_none());
        assert!(fake.denied_gates.is_empty());
        assert!(fake.published_gate.is_none());
    }

    fn medium_draft() -> MenuDefinition {
        let mut draft = definition(MenuDefinitionState::Draft, 2);
        draft.fields.push(extra_field());
        draft
    }

    async fn land_pending(fake: &mut Fake, draft: &MenuDefinition) -> MenuPublishGate {
        let gate = publish_menu_definition(
            fake,
            &publish_input(
                draft,
                MenuHumanDecision::Pending,
                Some("editor-1".to_owned()),
                true,
                1,
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::RequiresReview);
        gate
    }

    #[tokio::test]
    async fn publish_with_pending_forged_body_fails_closed_and_persists_nothing() {
        let mut fake = store();
        let stored = medium_draft();
        land_pending(&mut fake, &stored).await;
        let pending_before = reread_pending(&mut fake).await.unwrap();
        assert_eq!(pending_before.0, stored);
        let mut forged_title = stored.clone();
        forged_title.title = "Forged title".to_owned();
        let mut forged_version = stored.clone();
        forged_version.version = 3;
        for forged in [forged_title, forged_version] {
            let error = publish_menu_definition(
                &mut fake,
                &publish_input(
                    &forged,
                    MenuHumanDecision::PublishApproved,
                    Some("editor-1".to_owned()),
                    true,
                    1,
                ),
            )
            .await
            .unwrap_err();
            assert_eq!(error.kind, FailureKind::Conflict);
            assert_eq!(error.code, "MENU_PUBLISH_STORED_DRAFT_MISMATCH");
        }
        let saved = reread_published(&mut fake).await;
        assert_eq!(saved.version, 1);
        assert_eq!(saved.title, "Shift record");
        assert_eq!(saved.state, MenuDefinitionState::Published);
        assert_eq!(reread_pending(&mut fake).await.unwrap(), pending_before);
        assert!(fake.published_gate.is_none());
        assert!(fake.denied_gates.is_empty());
    }

    #[tokio::test]
    async fn publish_with_pending_identical_body_publishes_stored_draft() {
        let mut fake = store();
        let stored = medium_draft();
        land_pending(&mut fake, &stored).await;
        let gate = publish_menu_definition(
            &mut fake,
            &publish_input_routed(
                &stored,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                1,
                &[],
                true,
                Some("author-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(gate.reason, MenuPublishGateReason::ApprovedToPublish);
        assert_eq!(gate.assessment.published_version, 1);
        assert_eq!(gate.assessment.draft_version, 2);
        assert_eq!(gate.assessment.impact.level, MenuImpactLevel::Medium);
        let saved = reread_published(&mut fake).await;
        assert_eq!(saved.version, stored.version);
        assert_eq!(saved.state, MenuDefinitionState::Published);
        assert_eq!(saved.title, stored.title);
        assert_eq!(saved.storage, stored.storage);
        assert_eq!(saved.fields, stored.fields);
        let record = fake.published_gate.clone().unwrap();
        assert_eq!(record.assessment.draft_version, 2);
        assert_eq!(record.decision, MenuHumanDecision::PublishApproved);
    }

    #[tokio::test]
    async fn publish_with_pending_denied_decision_persists_denied_pending() {
        let mut fake = store();
        let stored = medium_draft();
        land_pending(&mut fake, &stored).await;
        let gate = publish_menu_definition(
            &mut fake,
            &publish_input(
                &stored,
                MenuHumanDecision::PublishDenied,
                Some("editor-1".to_owned()),
                true,
                1,
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::PublishDenied);
        let saved = reread_published(&mut fake).await;
        assert_eq!(saved.version, 1);
        assert_eq!(saved.title, "Shift record");
        let (pending, record) = reread_pending(&mut fake).await.unwrap();
        assert_eq!(pending, stored);
        assert_eq!(record.decision, MenuHumanDecision::PublishDenied);
        assert_eq!(record.outcome, MenuPublishOutcome::Denied);
        assert_eq!(record.reason, MenuPublishGateReason::PublishDenied);
        assert_eq!(record.actor_id.as_deref(), Some("editor-1"));
        assert_eq!(record.version_in_use, 1);
        assert_eq!(record.assessment.content_hash, stored.content_hash());
        let gate = publish_menu_definition(
            &mut fake,
            &publish_input(
                &stored,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                1,
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::PublishDenied);
        assert_eq!(reread_published(&mut fake).await.version, 1);
        assert!(fake.published_gate.is_none());
    }

    #[tokio::test]
    async fn publish_with_pending_tampered_content_hash_fails_closed_and_persists_nothing() {
        let mut fake = store();
        let stored = medium_draft();
        land_pending(&mut fake, &stored).await;
        let pending_before = reread_pending(&mut fake).await.unwrap();
        assert_eq!(
            pending_before.1.assessment.content_hash,
            stored.content_hash()
        );
        if let Some((_, gate)) = &mut fake.pending {
            gate.assessment.content_hash = "0".repeat(64);
        }
        let tampered = reread_pending(&mut fake).await.unwrap();
        let error = publish_menu_definition(
            &mut fake,
            &publish_input(
                &stored,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                1,
            ),
        )
        .await
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "MENU_PUBLISH_CONTENT_HASH_MISMATCH");
        let saved = reread_published(&mut fake).await;
        assert_eq!(saved.version, 1);
        assert_eq!(saved.title, "Shift record");
        assert_eq!(reread_pending(&mut fake).await.unwrap(), tampered);
        assert!(fake.published_gate.is_none());
        assert!(fake.denied_gates.is_empty());
    }

    #[tokio::test]
    async fn publish_with_pending_matching_content_hash_publishes_stored_draft() {
        let mut fake = store();
        let stored = medium_draft();
        land_pending(&mut fake, &stored).await;
        let pending_before = reread_pending(&mut fake).await.unwrap();
        assert_eq!(pending_before.0, stored);
        assert_eq!(
            pending_before.1.assessment.content_hash,
            stored.content_hash()
        );
        let gate = publish_menu_definition(
            &mut fake,
            &publish_input_routed(
                &stored,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                1,
                &[],
                true,
                Some("author-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(gate.assessment.content_hash, stored.content_hash());
        let saved = reread_published(&mut fake).await;
        assert_eq!(saved.version, stored.version);
        assert_eq!(saved.state, MenuDefinitionState::Published);
        assert_eq!(saved.fields, stored.fields);
        let record = fake.published_gate.clone().unwrap();
        assert_eq!(record.assessment.content_hash, stored.content_hash());
        assert_eq!(record.decision, MenuHumanDecision::PublishApproved);
    }

    #[tokio::test]
    async fn publish_with_pending_legacy_empty_content_hash_publishes_via_equality() {
        let mut fake = store();
        let stored = medium_draft();
        land_pending(&mut fake, &stored).await;
        if let Some((_, gate)) = &mut fake.pending {
            gate.assessment.content_hash = String::new();
        }
        assert_eq!(
            reread_pending(&mut fake)
                .await
                .unwrap()
                .1
                .assessment
                .content_hash,
            ""
        );
        let gate = publish_menu_definition(
            &mut fake,
            &publish_input_routed(
                &stored,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                1,
                &[],
                true,
                Some("author-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(gate.assessment.content_hash, stored.content_hash());
        let saved = reread_published(&mut fake).await;
        assert_eq!(saved.version, stored.version);
        assert_eq!(saved.state, MenuDefinitionState::Published);
        assert_eq!(saved.fields, stored.fields);
        let record = fake.published_gate.clone().unwrap();
        assert_eq!(record.assessment.content_hash, stored.content_hash());
        assert_eq!(record.decision, MenuHumanDecision::PublishApproved);
    }

    #[tokio::test]
    async fn publish_with_pending_published_moved_since_review_fails_closed() {
        let mut fake = store();
        let stored = medium_draft();
        land_pending(&mut fake, &stored).await;
        let pending_before = reread_pending(&mut fake).await.unwrap();
        fake.published = Some(definition(MenuDefinitionState::Published, 2));
        let gate = publish_menu_definition(
            &mut fake,
            &publish_input(
                &stored,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                2,
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::IdentityMismatch);
        let saved = reread_published(&mut fake).await;
        assert_eq!(saved.version, 2);
        assert_eq!(saved.title, "Shift record");
        assert_eq!(reread_pending(&mut fake).await.unwrap(), pending_before);
        assert!(fake.published_gate.is_none());
    }

    #[tokio::test]
    async fn publish_with_pending_persisted_approval_publishes_exact_draft() {
        let mut fake = store();
        let stored = medium_draft();
        land_pending(&mut fake, &stored).await;
        if let Some((_, gate)) = &mut fake.pending {
            gate.decision = MenuHumanDecision::PublishApproved;
            gate.actor_id = Some("reviewer-1".to_owned());
            gate.version_in_use = 1;
        }
        let gate = publish_menu_definition(
            &mut fake,
            &publish_input_routed(
                &stored,
                MenuHumanDecision::Pending,
                Some("reviewer-1".to_owned()),
                true,
                1,
                &[],
                true,
                Some("editor-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(gate.reason, MenuPublishGateReason::ApprovedToPublish);
        assert_eq!(gate.decision, MenuHumanDecision::PublishApproved);
        assert_eq!(gate.actor_id.as_deref(), Some("reviewer-1"));
        assert_eq!(gate.version_in_use, 1);
        assert_eq!(gate.assessment.content_hash, stored.content_hash());
        let saved = reread_published(&mut fake).await;
        assert_eq!(saved.version, stored.version);
        assert_eq!(saved.state, MenuDefinitionState::Published);
        assert_eq!(saved.fields, stored.fields);
        let record = fake.published_gate.clone().unwrap();
        assert_eq!(record.decision, MenuHumanDecision::PublishApproved);
        assert_eq!(record.actor_id.as_deref(), Some("reviewer-1"));
        assert!(reread_pending(&mut fake).await.is_none());
    }

    #[tokio::test]
    async fn publish_pending_completion_denies_self_approval_and_role_downgrade() {
        let mut fake = store();
        let stored = medium_draft();
        land_pending(&mut fake, &stored).await;
        for author in [Some("editor-1"), None] {
            let gate = publish_menu_definition(
                &mut fake,
                &publish_input_routed(
                    &stored,
                    MenuHumanDecision::PublishApproved,
                    Some("editor-1".to_owned()),
                    true,
                    1,
                    &[],
                    true,
                    author,
                ),
            )
            .await
            .unwrap();
            assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
            assert_eq!(gate.reason, MenuPublishGateReason::SelfApprovalDenied);
            assert_eq!(reread_published(&mut fake).await.version, 1);
            assert!(reread_pending(&mut fake).await.is_some());
            assert!(fake.published_gate.is_none());
        }
        assert_eq!(fake.denied_gates.len(), 2);
        let gate = publish_menu_definition(
            &mut fake,
            &publish_input_routed(
                &stored,
                MenuHumanDecision::PublishApproved,
                Some("approver-1".to_owned()),
                true,
                1,
                &[],
                true,
                Some("editor-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(reread_published(&mut fake).await.version, 2);

        let mut published = definition(MenuDefinitionState::Published, 1);
        published.fields[0].audience = vec!["managers".to_owned()];
        let mut draft = definition(MenuDefinitionState::Draft, 2);
        draft.fields[0].audience = vec!["managers".to_owned(), "auditors".to_owned()];
        let mut fake = store();
        fake.published = Some(published);
        land_pending(&mut fake, &draft).await;
        let downgraded = publish_menu_definition(
            &mut fake,
            &publish_input_routed(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("approver-1".to_owned()),
                true,
                1,
                &[],
                false,
                Some("editor-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(downgraded.outcome, MenuPublishOutcome::Denied);
        assert_eq!(
            downgraded.reason,
            MenuPublishGateReason::ApprovalRouteNotSatisfied
        );
        assert_eq!(reread_published(&mut fake).await.version, 1);
        assert!(reread_pending(&mut fake).await.is_some());
        assert!(fake.published_gate.is_none());
        let restored = publish_menu_definition(
            &mut fake,
            &publish_input_routed(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("approver-1".to_owned()),
                true,
                1,
                &["auditors"],
                false,
                Some("editor-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(restored.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(reread_published(&mut fake).await.version, 2);
    }

    #[tokio::test]
    async fn publish_republish_widened_write_requires_renewed_approval() {
        let mut published = definition(MenuDefinitionState::Published, 1);
        published.fields[0].audience = vec!["managers".to_owned()];
        let mut draft = definition(MenuDefinitionState::Draft, 2);
        draft.fields[0].audience = vec!["managers".to_owned(), "auditors".to_owned()];
        let mut fake = store();
        fake.published = Some(published);
        let impact = preview_permission_impact(&mut fake, &draft).await.unwrap();
        assert!(impact.affected_fields.iter().any(|field| {
            field.name == "note"
                && !field.added
                && field.write_gained == vec!["auditors".to_owned()]
        }));
        land_pending(&mut fake, &draft).await;
        if let Some((_, gate)) = &mut fake.pending {
            gate.decision = MenuHumanDecision::PublishApproved;
            gate.actor_id = Some("reviewer-1".to_owned());
            gate.version_in_use = 1;
        }
        let stale = publish_menu_definition(
            &mut fake,
            &publish_input_routed(
                &draft,
                MenuHumanDecision::Pending,
                Some("editor-1".to_owned()),
                true,
                1,
                &["auditors"],
                false,
                Some("editor-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(stale.outcome, MenuPublishOutcome::Denied);
        assert_eq!(stale.reason, MenuPublishGateReason::IdentityMismatch);
        assert_eq!(reread_published(&mut fake).await.version, 1);
        assert!(reread_pending(&mut fake).await.is_some());
        assert!(fake.published_gate.is_none());
        let renewed = publish_menu_definition(
            &mut fake,
            &publish_input_routed(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("reviewer-1".to_owned()),
                true,
                1,
                &["auditors"],
                false,
                Some("editor-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(renewed.outcome, MenuPublishOutcome::Allowed);
        let saved = reread_published(&mut fake).await;
        assert_eq!(saved.version, 2);
        assert_eq!(
            saved.fields[0].audience,
            vec!["managers".to_owned(), "auditors".to_owned()]
        );
    }

    #[tokio::test]
    async fn publish_stored_approval_requires_same_approver_with_current_role() {
        let mut published = definition(MenuDefinitionState::Published, 1);
        published.fields[0].audience = vec!["managers".to_owned()];
        let mut draft = definition(MenuDefinitionState::Draft, 2);
        draft.fields[0].audience = vec!["managers".to_owned(), "auditors".to_owned()];
        let mut fake = store();
        fake.published = Some(published);
        land_pending(&mut fake, &draft).await;
        if let Some((_, gate)) = &mut fake.pending {
            gate.decision = MenuHumanDecision::PublishApproved;
            gate.actor_id = Some("reviewer-1".to_owned());
            gate.version_in_use = 1;
        }
        let revoked = publish_menu_definition(
            &mut fake,
            &publish_input_routed(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("reviewer-1".to_owned()),
                true,
                1,
                &[],
                false,
                Some("editor-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(revoked.outcome, MenuPublishOutcome::Denied);
        assert_eq!(
            revoked.reason,
            MenuPublishGateReason::ApprovalRouteNotSatisfied
        );
        assert_eq!(reread_published(&mut fake).await.version, 1);
        assert!(reread_pending(&mut fake).await.is_some());
        assert!(fake.published_gate.is_none());
        let substituted = publish_menu_definition(
            &mut fake,
            &publish_input_routed(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                1,
                &["auditors"],
                false,
                Some("editor-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(substituted.outcome, MenuPublishOutcome::Denied);
        assert_eq!(
            substituted.reason,
            MenuPublishGateReason::ApprovalRouteNotSatisfied
        );
        assert_eq!(substituted.actor_id.as_deref(), Some("editor-1"));
        assert_eq!(fake.denied_gates[1].actor_id.as_deref(), Some("editor-1"));
        assert_eq!(
            reread_pending(&mut fake).await.unwrap().1.actor_id.as_deref(),
            Some("reviewer-1")
        );
        assert_eq!(reread_published(&mut fake).await.version, 1);
        assert!(reread_pending(&mut fake).await.is_some());
        assert!(fake.published_gate.is_none());
        assert_eq!(fake.denied_gates.len(), 2);
        let restored = publish_menu_definition(
            &mut fake,
            &publish_input_routed(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("reviewer-1".to_owned()),
                true,
                1,
                &["auditors"],
                false,
                Some("editor-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(restored.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(reread_published(&mut fake).await.version, 2);
    }

    #[tokio::test]
    async fn publish_stored_approval_redeems_by_approver_when_author_echoes_stored_actor() {
        let mut published = definition(MenuDefinitionState::Published, 1);
        published.fields[0].audience = vec!["managers".to_owned()];
        let mut draft = definition(MenuDefinitionState::Draft, 2);
        draft.fields[0].audience = vec!["managers".to_owned(), "auditors".to_owned()];
        let mut fake = store();
        fake.published = Some(published);
        land_pending(&mut fake, &draft).await;
        if let Some((_, gate)) = &mut fake.pending {
            gate.decision = MenuHumanDecision::PublishApproved;
            gate.actor_id = Some("reviewer-1".to_owned());
            gate.version_in_use = 1;
        }
        let missing_author = publish_menu_definition(
            &mut fake,
            &publish_input_routed(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("reviewer-1".to_owned()),
                true,
                1,
                &["auditors"],
                false,
                None,
            ),
        )
        .await
        .unwrap();
        assert_eq!(missing_author.outcome, MenuPublishOutcome::Denied);
        assert_eq!(
            missing_author.reason,
            MenuPublishGateReason::SelfApprovalDenied
        );
        let revoked = publish_menu_definition(
            &mut fake,
            &publish_input_routed(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("reviewer-1".to_owned()),
                true,
                1,
                &[],
                false,
                Some("reviewer-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(revoked.outcome, MenuPublishOutcome::Denied);
        assert_eq!(
            revoked.reason,
            MenuPublishGateReason::ApprovalRouteNotSatisfied
        );
        let substituted = publish_menu_definition(
            &mut fake,
            &publish_input_routed(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                1,
                &["auditors"],
                false,
                Some("reviewer-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(substituted.outcome, MenuPublishOutcome::Denied);
        assert_eq!(
            substituted.reason,
            MenuPublishGateReason::SelfApprovalDenied
        );
        assert_eq!(substituted.actor_id.as_deref(), Some("editor-1"));
        assert_eq!(reread_published(&mut fake).await.version, 1);
        assert_eq!(
            reread_pending(&mut fake).await.unwrap().1.actor_id.as_deref(),
            Some("reviewer-1")
        );
        let redeemed = publish_menu_definition(
            &mut fake,
            &publish_input_routed(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("reviewer-1".to_owned()),
                true,
                1,
                &["auditors"],
                false,
                Some("reviewer-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(redeemed.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(redeemed.reason, MenuPublishGateReason::ApprovedToPublish);
        assert_eq!(reread_published(&mut fake).await.version, 2);
        assert!(reread_pending(&mut fake).await.is_none());
        let mut fake = store();
        let mut low = definition(MenuDefinitionState::Draft, 2);
        low.title = "Shift notes".to_owned();
        land_pending(&mut fake, &low).await;
        if let Some((_, gate)) = &mut fake.pending {
            gate.decision = MenuHumanDecision::PublishApproved;
            gate.actor_id = Some("reviewer-1".to_owned());
            gate.version_in_use = 1;
        }
        let redeemed = publish_menu_definition(
            &mut fake,
            &publish_input_routed(
                &low,
                MenuHumanDecision::PublishApproved,
                Some("reviewer-1".to_owned()),
                true,
                1,
                &[],
                false,
                Some("reviewer-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(redeemed.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(reread_published(&mut fake).await.version, 2);
        assert_eq!(reread_published(&mut fake).await.title, "Shift notes");
    }

    #[tokio::test]
    async fn publish_stored_approval_echo_completion_rechecks_current_org_and_permission() {
        let mut fake = store();
        let stored = medium_draft();
        land_pending(&mut fake, &stored).await;
        if let Some((_, gate)) = &mut fake.pending {
            gate.decision = MenuHumanDecision::PublishApproved;
            gate.actor_id = Some("reviewer-1".to_owned());
            gate.version_in_use = 1;
        }
        let org_revoked = publish_menu_definition(
            &mut fake,
            &publish_input_routed(
                &stored,
                MenuHumanDecision::PublishApproved,
                Some("reviewer-1".to_owned()),
                true,
                1,
                &[],
                false,
                Some("reviewer-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(org_revoked.outcome, MenuPublishOutcome::Denied);
        assert_eq!(
            org_revoked.reason,
            MenuPublishGateReason::ApprovalRouteNotSatisfied
        );
        assert_eq!(reread_published(&mut fake).await.version, 1);
        assert_eq!(
            reread_pending(&mut fake).await.unwrap().1.actor_id.as_deref(),
            Some("reviewer-1")
        );
        assert!(fake.published_gate.is_none());
        let permission_revoked = publish_menu_definition(
            &mut fake,
            &publish_input_routed(
                &stored,
                MenuHumanDecision::PublishApproved,
                Some("reviewer-1".to_owned()),
                false,
                1,
                &[],
                true,
                Some("reviewer-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(permission_revoked.outcome, MenuPublishOutcome::Denied);
        assert_eq!(
            permission_revoked.reason,
            MenuPublishGateReason::MissingPermission
        );
        assert_eq!(reread_published(&mut fake).await.version, 1);
        assert!(reread_pending(&mut fake).await.is_some());
        assert!(fake.published_gate.is_none());
        assert_eq!(fake.denied_gates.len(), 2);
        let restored = publish_menu_definition(
            &mut fake,
            &publish_input_routed(
                &stored,
                MenuHumanDecision::PublishApproved,
                Some("reviewer-1".to_owned()),
                true,
                1,
                &[],
                true,
                Some("reviewer-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(restored.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(restored.reason, MenuPublishGateReason::ApprovedToPublish);
        assert_eq!(reread_published(&mut fake).await.version, 2);
        assert!(reread_pending(&mut fake).await.is_none());
    }

    #[tokio::test]
    async fn publish_stored_approval_replay_rejects_stale_version() {
        let mut fake = store();
        let stored = medium_draft();
        land_pending(&mut fake, &stored).await;
        if let Some((_, gate)) = &mut fake.pending {
            gate.decision = MenuHumanDecision::PublishApproved;
            gate.actor_id = Some("reviewer-1".to_owned());
            gate.version_in_use = 1;
        }
        let stale = publish_menu_definition(
            &mut fake,
            &publish_input_routed(
                &stored,
                MenuHumanDecision::PublishApproved,
                Some("reviewer-1".to_owned()),
                true,
                2,
                &[],
                true,
                Some("editor-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(stale.outcome, MenuPublishOutcome::Denied);
        assert_eq!(stale.reason, MenuPublishGateReason::IdentityMismatch);
        assert_eq!(reread_published(&mut fake).await.version, 1);
        assert!(reread_pending(&mut fake).await.is_some());
        assert!(fake.published_gate.is_none());
        let gate = publish_menu_definition(
            &mut fake,
            &publish_input_routed(
                &stored,
                MenuHumanDecision::PublishApproved,
                Some("reviewer-1".to_owned()),
                true,
                1,
                &[],
                true,
                Some("editor-1"),
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(reread_published(&mut fake).await.version, 2);
        assert!(reread_pending(&mut fake).await.is_none());
    }

    #[tokio::test]
    async fn publish_with_pending_persisted_denial_never_publishes_on_caller_approval() {
        let mut fake = store();
        let stored = medium_draft();
        land_pending(&mut fake, &stored).await;
        if let Some((_, gate)) = &mut fake.pending {
            gate.decision = MenuHumanDecision::PublishDenied;
            gate.actor_id = Some("reviewer-1".to_owned());
            gate.version_in_use = 1;
        }
        let pending_before = reread_pending(&mut fake).await.unwrap();
        let gate = publish_menu_definition(
            &mut fake,
            &publish_input(
                &stored,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                1,
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::PublishDenied);
        let saved = reread_published(&mut fake).await;
        assert_eq!(saved.version, 1);
        assert_eq!(saved.state, MenuDefinitionState::Published);
        let (pending, record) = reread_pending(&mut fake).await.unwrap();
        assert_eq!(pending, pending_before.0);
        assert_eq!(record.decision, MenuHumanDecision::PublishDenied);
        assert_eq!(record.actor_id.as_deref(), Some("reviewer-1"));
        assert_eq!(record.version_in_use, 1);
        assert_eq!(record.outcome, MenuPublishOutcome::Denied);
        assert_eq!(record.reason, MenuPublishGateReason::PublishDenied);
        assert!(fake.published_gate.is_none());
    }

    #[tokio::test]
    async fn publish_with_pending_caller_denial_overrides_persisted_approval() {
        let mut fake = store();
        let stored = medium_draft();
        land_pending(&mut fake, &stored).await;
        if let Some((_, gate)) = &mut fake.pending {
            gate.decision = MenuHumanDecision::PublishApproved;
            gate.actor_id = Some("reviewer-1".to_owned());
            gate.version_in_use = 1;
        }
        let pending_before = reread_pending(&mut fake).await.unwrap();
        let gate = publish_menu_definition(
            &mut fake,
            &publish_input(
                &stored,
                MenuHumanDecision::PublishDenied,
                Some("editor-1".to_owned()),
                true,
                1,
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::PublishDenied);
        let saved = reread_published(&mut fake).await;
        assert_eq!(saved.version, 1);
        let (pending, record) = reread_pending(&mut fake).await.unwrap();
        assert_eq!(pending, pending_before.0);
        assert_eq!(record.decision, MenuHumanDecision::PublishDenied);
        assert_eq!(record.actor_id.as_deref(), Some("editor-1"));
        assert_eq!(record.version_in_use, 1);
        assert_eq!(record.outcome, MenuPublishOutcome::Denied);
        assert_eq!(record.reason, MenuPublishGateReason::PublishDenied);
        assert!(fake.published_gate.is_none());
    }

    #[derive(Default)]
    struct FakeTransport {
        reserve_calls: usize,
        finish_calls: usize,
        finish_outcome: Option<QuotaOutcome>,
        scopes: Vec<AiGatewayScope>,
        bodies: Vec<Value>,
        headers: Vec<Vec<(String, String)>>,
        result: Option<Value>,
    }

    impl AiTransportPorts for FakeTransport {
        type Error = BusinessError;

        fn next_id(&mut self) -> String {
            "menu-generation-test".to_owned()
        }

        async fn dns(&mut self, _host: &str, kind: DnsKind) -> Result<DnsAnswer, BusinessError> {
            Ok(DnsAnswer {
                status: Some(0),
                answers: match kind {
                    DnsKind::A => vec![(1, "93.184.216.34".to_owned())],
                    DnsKind::Aaaa => Vec::new(),
                },
            })
        }

        async fn request(
            &mut self,
            _url: &str,
            _addresses: &[String],
            headers: &[(String, String)],
            body: Option<&Value>,
            _timeout_ms: i64,
        ) -> Result<WireResponse, BusinessError> {
            self.headers.push(headers.to_vec());
            self.bodies.push(body.cloned().unwrap_or(Value::Null));
            let text = self
                .result
                .clone()
                .map(|value| value.to_string())
                .unwrap_or_default();
            Ok(WireResponse {
                status: 200,
                json: Some(json!({
                    "choices": [{"message": {"content": text}, "finish_reason": "stop"}],
                    "usage": {"prompt_tokens": 11, "completion_tokens": 7}
                })),
            })
        }

        async fn reserve(
            &mut self,
            scope: &AiGatewayScope,
            _provider: &str,
            _model: &str,
        ) -> Result<(), BusinessError> {
            self.reserve_calls += 1;
            self.scopes.push(scope.clone());
            Ok(())
        }

        async fn finish(
            &mut self,
            _scope: &AiGatewayScope,
            outcome: QuotaOutcome,
            _input_tokens: i64,
            _output_tokens: i64,
            _units: &BTreeMap<String, i64>,
        ) -> Result<(), BusinessError> {
            self.finish_calls += 1;
            self.finish_outcome = Some(outcome);
            Ok(())
        }
    }

    struct FakeGeneration {
        resolved: Option<Result<MenuResolvedEndpoint, BusinessError>>,
        holds: Vec<bool>,
        holds_calls: usize,
        transport: FakeTransport,
        simulation_result: Option<Value>,
    }

    impl FakeGeneration {
        fn new(
            resolved: Result<MenuResolvedEndpoint, BusinessError>,
            holds: Vec<bool>,
            provider_result: Value,
        ) -> Self {
            Self {
                resolved: Some(resolved),
                holds,
                holds_calls: 0,
                transport: FakeTransport {
                    result: Some(provider_result),
                    ..FakeTransport::default()
                },
                simulation_result: None,
            }
        }
    }

    impl MenuGenerationPorts for FakeGeneration {
        async fn resolve(&mut self) -> Result<MenuResolvedEndpoint, BusinessError> {
            self.resolved.take().expect("resolved once")
        }

        async fn snapshot_holds(
            &mut self,
            _snapshot: &MenuProviderSnapshot,
        ) -> Result<bool, BusinessError> {
            self.holds_calls += 1;
            Ok(if self.holds.is_empty() {
                true
            } else {
                self.holds.remove(0)
            })
        }

        async fn generate(
            &mut self,
            endpoint: &AiEndpoint,
            messages: &[AiMessage],
        ) -> Result<GeneratedJson, BusinessError> {
            if let Some(result) = &self.simulation_result {
                return Ok(GeneratedJson {
                    result: result.clone(),
                    input_tokens: 0,
                    output_tokens: 0,
                });
            }
            generate_provider_json(&mut self.transport, endpoint, messages, 2000).await
        }
    }

    fn generation_field(
        name: &str,
        label: &str,
        kind: MenuFieldKind,
        extension_field: &str,
    ) -> MenuField {
        MenuField {
            name: name.to_owned(),
            label: label.to_owned(),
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

    fn generation_source() -> MenuDefinition {
        MenuDefinition {
            id: "menu-shift-record".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift record".to_owned(),
            version: 1,
            state: MenuDefinitionState::Published,
            storage: MenuStorageBinding {
                collection: "ext_shift_records".to_owned(),
            },
            fields: vec![
                generation_field("note", "Note", MenuFieldKind::Text, "shift.note"),
                generation_field(
                    "locked_note",
                    "Locked Secret Label",
                    MenuFieldKind::Text,
                    "shift.locked",
                ),
                generation_field(
                    "amount",
                    "Amount Label",
                    MenuFieldKind::Money,
                    "shift.amount",
                ),
                generation_field("hours", "Hours", MenuFieldKind::Number, "shift.hours"),
            ],
        }
    }

    fn generation_access() -> BTreeMap<String, FieldAccess> {
        BTreeMap::from([
            (
                "note".to_owned(),
                FieldAccess {
                    locked: false,
                    readable: true,
                },
            ),
            (
                "locked_note".to_owned(),
                FieldAccess {
                    locked: true,
                    readable: true,
                },
            ),
            (
                "amount".to_owned(),
                FieldAccess {
                    locked: false,
                    readable: true,
                },
            ),
            (
                "hours".to_owned(),
                FieldAccess {
                    locked: false,
                    readable: false,
                },
            ),
        ])
    }

    fn generation_input(money_read: bool) -> MenuGenerationInput {
        MenuGenerationInput {
            holding_id: "holding-1".to_owned(),
            company_id: "company".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            request_id: "menu-gen-1".to_owned(),
            source: generation_source(),
            field_access: generation_access(),
            money_read,
            approved_extension_fields: [
                "shift.note".to_owned(),
                "shift.locked".to_owned(),
                "shift.amount".to_owned(),
                "shift.hours".to_owned(),
            ]
            .into_iter()
            .collect(),
            instruction: "Draft a shift record menu".to_owned(),
            synthetic_row_count: 2,
        }
    }

    fn provider_draft() -> Value {
        json!({
            "id": "menu-shift-record",
            "companyId": "company",
            "title": "Shift record",
            "version": 2,
            "state": "draft",
            "storage": {"collection": "ext_shift_records"},
            "fields": [
                {"name": "note", "label": "Note", "kind": "text", "required": true,
                 "extensionField": "shift.note"}
            ]
        })
    }

    fn resolved_byok() -> MenuResolvedEndpoint {
        let mut endpoint = AiEndpoint::new("https://api.example.com/v1", "byok-model");
        endpoint.protocol = AiProtocol::ChatCompletions;
        endpoint.api_key = Some("test-key".to_owned());
        MenuResolvedEndpoint {
            snapshot: MenuProviderSnapshot {
                snapshot_id: "conn:conn-1:r3:s2".to_owned(),
                company_id: "company".to_owned(),
                funding: MenuGenerationFunding::Byok,
                provider: "api.example.com".to_owned(),
                model: "byok-model".to_owned(),
                connection_id: Some("conn-1".to_owned()),
                revision: 3,
                settings_version: 2,
                deployment_digest: None,
            },
            endpoint,
        }
    }

    fn resolved_erpx() -> MenuResolvedEndpoint {
        let mut endpoint = AiEndpoint::new("https://api.example.com/v1", "deployment-model");
        endpoint.protocol = AiProtocol::ChatCompletions;
        endpoint.api_key = Some("test-key".to_owned());
        MenuResolvedEndpoint {
            snapshot: MenuProviderSnapshot {
                snapshot_id: "deployment:abc123".to_owned(),
                company_id: "company".to_owned(),
                funding: MenuGenerationFunding::Erpx,
                provider: "api.example.com".to_owned(),
                model: "deployment-model".to_owned(),
                connection_id: None,
                revision: 0,
                settings_version: 2,
                deployment_digest: Some("abc123".to_owned()),
            },
            endpoint,
        }
    }

    fn resolved_local() -> MenuResolvedEndpoint {
        let mut endpoint = AiEndpoint::new("http://127.0.0.1:11434/v1", "local-model");
        endpoint.protocol = AiProtocol::ChatCompletions;
        MenuResolvedEndpoint {
            snapshot: MenuProviderSnapshot {
                snapshot_id: "conn:conn-local:r1:s1".to_owned(),
                company_id: "company".to_owned(),
                funding: MenuGenerationFunding::Local,
                provider: "127.0.0.1".to_owned(),
                model: "local-model".to_owned(),
                connection_id: Some("conn-local".to_owned()),
                revision: 1,
                settings_version: 1,
                deployment_digest: None,
            },
            endpoint,
        }
    }

    #[tokio::test]
    async fn generate_byok_saves_draft_and_reserves_once() {
        let mut generation =
            FakeGeneration::new(Ok(resolved_byok()), vec![true, true], provider_draft());
        let mut store = store();
        let record = generate_menu_draft(&mut generation, &mut store, &generation_input(false))
            .await
            .unwrap();
        assert_eq!(record.funding, MenuGenerationFunding::Byok);
        assert_eq!(record.model, "byok-model");
        assert_eq!(record.provider, "api.example.com");
        assert_eq!(record.input_tokens, 11);
        assert_eq!(record.output_tokens, 7);
        assert_eq!(record.draft.definition.version, 2);
        assert_eq!(record.draft.definition.state, MenuDefinitionState::Draft);
        assert_eq!(record.draft.provenance.feature, "menu-generation");
        assert_eq!(record.draft.provenance.funding, MenuGenerationFunding::Byok);
        assert_eq!(record.draft.provenance.snapshot_id, "conn:conn-1:r3:s2");
        assert_eq!(record.draft.provenance.source_version, 1);
        assert_eq!(generation.transport.reserve_calls, 1);
        assert_eq!(generation.transport.finish_calls, 1);
        assert_eq!(
            generation.transport.finish_outcome,
            Some(QuotaOutcome::Succeeded)
        );
        let scope = &generation.transport.scopes[0];
        assert_eq!(scope.feature, "menu-generation");
        assert_eq!(scope.funding_source, FundingSource::Byok);
        assert_eq!(scope.connection_id.as_deref(), Some("conn-1"));
        assert_eq!(scope.request_id, "menu-gen-1");
        assert_eq!(scope.holding_id, "holding-1");
        assert_eq!(scope.company_id, "company");
        assert_eq!(scope.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(generation.holds_calls, 2);
        let saved = store
            .load_draft("menu-shift-record", "company")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(saved, record.draft);
        let published = reread_published(&mut store).await;
        assert_eq!(published.version, 1);
        assert_eq!(published.state, MenuDefinitionState::Published);
        assert!(reread_pending(&mut store).await.is_none());
    }

    #[tokio::test]
    async fn generate_publish_lifecycle_preserves_core_and_counts_extension_rows() {
        let mut generation =
            FakeGeneration::new(Ok(resolved_byok()), vec![true, true], provider_draft());
        let mut store = store();
        let input = generation_input(false);
        let baseline = reread_published(&mut store).await;
        let baseline_hash = baseline.content_hash();
        assert_eq!(baseline.version, 1);
        assert!(store.draft.is_none());
        assert!(store.published_gate.is_none());
        let record = generate_menu_draft(&mut generation, &mut store, &input)
            .await
            .unwrap();
        assert_eq!(record.draft.definition.version, 2);
        assert_eq!(record.draft.definition.state, MenuDefinitionState::Draft);
        let after_generate = reread_published(&mut store).await;
        assert_eq!(after_generate, baseline);
        assert_eq!(after_generate.content_hash(), baseline_hash);
        assert!(store.published_gate.is_none());
        assert!(reread_pending(&mut store).await.is_none());
        assert!(store.denied_gates.is_empty());
        assert!(store.submissions.is_empty());
        assert!(store.stored.is_empty());
        assert!(store.edits.is_empty());
        let mut core_draft = record.draft.definition.clone();
        core_draft.storage.collection = "core_shift_records".to_owned();
        let error = publish_menu_definition(
            &mut store,
            &publish_input(
                &core_draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                1,
            ),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "MENU_DEFINITION_CORE_BINDING");
        assert_eq!(reread_published(&mut store).await, baseline);
        assert!(store.published_gate.is_none());
        assert!(reread_pending(&mut store).await.is_none());
        assert!(store.denied_gates.is_empty());
        let gate = publish_menu_definition(
            &mut store,
            &publish_input(
                &record.draft.definition,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                1,
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(gate.reason, MenuPublishGateReason::ApprovedToPublish);
        assert_eq!(
            gate.assessment.content_hash,
            record.draft.definition.content_hash()
        );
        let saved = reread_published(&mut store).await;
        assert_eq!(saved.version, 2);
        assert_eq!(saved.state, MenuDefinitionState::Published);
        assert_ne!(saved.content_hash(), baseline_hash);
        let stored_gate: &MenuPublishGate = store.published_gate.as_ref().unwrap();
        assert_eq!(
            stored_gate.assessment.content_hash,
            record.draft.definition.content_hash()
        );
        assert!(reread_pending(&mut store).await.is_none());
        assert!(store.denied_gates.is_empty());
        assert!(store.submissions.is_empty());
        assert!(store.stored.is_empty());
        assert!(store.edits.is_empty());
        let saved_draft = store
            .load_draft("menu-shift-record", "company")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(saved_draft, record.draft);
        for definition in [&record.draft.definition, &saved] {
            assert_eq!(definition.storage.collection, "ext_shift_records");
            assert!(!crate::supplementary_menu::domain_supplementary_menu::core_reference(
                &definition.storage.collection
            ));
            for field in &definition.fields {
                assert!(
                    input
                        .approved_extension_fields
                        .contains(&field.extension_field)
                );
                assert!(!crate::supplementary_menu::domain_supplementary_menu::core_reference(
                    &field.extension_field
                ));
            }
        }
    }

    #[tokio::test]
    async fn disable_uninstall_lifecycle_preserves_core_and_counts_extension_rows() {
        let mut generation =
            FakeGeneration::new(Ok(resolved_byok()), vec![true, true], provider_draft());
        let mut store = store();
        let record = generate_menu_draft(&mut generation, &mut store, &generation_input(false))
            .await
            .unwrap();
        let gate = publish_menu_definition(
            &mut store,
            &publish_input(
                &record.draft.definition,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                1,
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        let published_v2 = reread_published(&mut store).await;
        assert_eq!(published_v2.state, MenuDefinitionState::Published);
        let denied = disable_menu_definition(
            &mut store,
            "menu-shift-record",
            "company",
            Some("editor-1"),
            false,
        )
        .await
        .unwrap_err();
        assert_eq!(denied.code, "MENU_LIFECYCLE_NOT_PERMITTED");
        assert_eq!(reread_published(&mut store).await, published_v2);
        let anonymous =
            disable_menu_definition(&mut store, "menu-shift-record", "company", None, true)
                .await
                .unwrap_err();
        assert_eq!(anonymous.code, "MENU_LIFECYCLE_MISSING_ACTOR");
        assert_eq!(reread_published(&mut store).await, published_v2);
        let disabled = disable_menu_definition(
            &mut store,
            "menu-shift-record",
            "company",
            Some("editor-1"),
            true,
        )
        .await
        .unwrap();
        assert_eq!(disabled.id, published_v2.id);
        assert_eq!(disabled.company_id, published_v2.company_id);
        assert_eq!(disabled.version, published_v2.version);
        assert_eq!(disabled.state, MenuDefinitionState::Disabled);
        assert_eq!(disabled.storage, published_v2.storage);
        assert_eq!(disabled.fields, published_v2.fields);
        assert_ne!(disabled.content_hash(), published_v2.content_hash());
        assert_eq!(reread_published(&mut store).await, disabled);
        let disabled_again = disable_menu_definition(
            &mut store,
            "menu-shift-record",
            "company",
            Some("editor-1"),
            true,
        )
        .await
        .unwrap();
        assert_eq!(disabled_again, disabled);
        assert!(store.published_gate.is_some());
        assert!(reread_pending(&mut store).await.is_none());
        assert!(store.denied_gates.is_empty());
        assert!(store.submissions.is_empty());
        assert!(store.stored.is_empty());
        assert!(store.edits.is_empty());
        assert!(
            uninstall_menu_definition(
                &mut store,
                "menu-shift-record",
                "company",
                Some("editor-1"),
                true,
            )
            .await
            .unwrap()
        );
        assert!(
            store
                .published("menu-shift-record", "company")
                .await
                .unwrap()
                .is_none()
        );
        assert!(reread_pending(&mut store).await.is_none());
        assert!(store.draft.is_none());
        assert!(store.published_gate.is_some());
        assert!(store.denied_gates.is_empty());
        assert!(store.submissions.is_empty());
        assert!(store.stored.is_empty());
        assert!(store.edits.is_empty());
        assert!(
            !uninstall_menu_definition(
                &mut store,
                "menu-shift-record",
                "company",
                Some("editor-1"),
                true,
            )
            .await
            .unwrap()
        );
        let missing = disable_menu_definition(
            &mut store,
            "menu-shift-record",
            "company",
            Some("editor-1"),
            true,
        )
        .await
        .unwrap_err();
        assert_eq!(missing.code, "MENU_LIFECYCLE_NOT_PUBLISHED");
    }

    #[tokio::test]
    async fn generate_erpx_saves_draft_and_reserves_once() {
        let mut generation =
            FakeGeneration::new(Ok(resolved_erpx()), vec![true, true], provider_draft());
        let mut store = store();
        let record = generate_menu_draft(&mut generation, &mut store, &generation_input(true))
            .await
            .unwrap();
        assert_eq!(record.funding, MenuGenerationFunding::Erpx);
        assert_eq!(record.model, "deployment-model");
        assert_eq!(record.draft.provenance.snapshot_id, "deployment:abc123");
        assert_eq!(generation.transport.reserve_calls, 1);
        assert_eq!(generation.transport.finish_calls, 1);
        assert_eq!(
            generation.transport.finish_outcome,
            Some(QuotaOutcome::Succeeded)
        );
        assert_eq!(generation.transport.bodies.len(), 1);
        assert!(
            !generation.transport.bodies[0]
                .to_string()
                .contains("test-key")
        );
        assert_eq!(generation.transport.headers.len(), 1);
        assert!(
            generation.transport.headers[0]
                .contains(&("Authorization".to_owned(), "Bearer test-key".to_owned()))
        );
        let scope = &generation.transport.scopes[0];
        assert_eq!(scope.funding_source, FundingSource::Erpx);
        assert!(scope.connection_id.is_none());
        assert!(store.draft.is_some());
    }

    #[tokio::test]
    async fn generate_local_saves_draft_and_reserves_once() {
        let mut generation =
            FakeGeneration::new(Ok(resolved_local()), vec![true, true], provider_draft());
        let mut store = store();
        let record = generate_menu_draft(&mut generation, &mut store, &generation_input(false))
            .await
            .unwrap();
        assert_eq!(record.funding, MenuGenerationFunding::Local);
        assert_eq!(record.model, "local-model");
        assert_eq!(record.provider, "127.0.0.1");
        assert_eq!(
            record.draft.provenance.funding,
            MenuGenerationFunding::Local
        );
        assert_eq!(record.draft.provenance.snapshot_id, "conn:conn-local:r1:s1");
        assert_eq!(
            record.draft.provenance.connection_id.as_deref(),
            Some("conn-local")
        );
        assert_eq!(generation.transport.reserve_calls, 1);
        assert_eq!(generation.transport.finish_calls, 1);
        assert_eq!(
            generation.transport.finish_outcome,
            Some(QuotaOutcome::Succeeded)
        );
        assert_eq!(generation.transport.bodies.len(), 1);
        assert_eq!(generation.transport.headers.len(), 1);
        assert!(
            !generation.transport.headers[0]
                .iter()
                .any(|(name, _)| name == "Authorization" || name == "x-api-key")
        );
        let scope = &generation.transport.scopes[0];
        assert_eq!(scope.funding_source, FundingSource::Local);
        assert_eq!(scope.connection_id.as_deref(), Some("conn-local"));
        assert_eq!(scope.feature, "menu-generation");
        assert_eq!(generation.holds_calls, 2);
        let saved = store
            .load_draft("menu-shift-record", "company")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(saved, record.draft);
        let published = reread_published(&mut store).await;
        assert_eq!(published.version, 1);
        assert_eq!(published.state, MenuDefinitionState::Published);
        assert!(reread_pending(&mut store).await.is_none());
    }

    #[tokio::test]
    async fn generate_local_with_public_endpoint_denied_without_provider_call() {
        let mut resolved = resolved_local();
        resolved.endpoint.base_url = "https://api.example.com/v1".to_owned();
        let mut generation = FakeGeneration::new(Ok(resolved), vec![true, true], provider_draft());
        let mut store = store();
        let error = generate_menu_draft(&mut generation, &mut store, &generation_input(false))
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_GENERATION_ENDPOINT_MISMATCH");
        assert!(store.draft.is_none());
        assert!(generation.transport.bodies.is_empty());
        assert_eq!(generation.transport.reserve_calls, 0);
        assert_eq!(generation.transport.finish_calls, 0);
        assert_eq!(generation.holds_calls, 0);
    }

    #[tokio::test]
    async fn generate_byok_with_loopback_endpoint_denied_without_provider_call() {
        let mut resolved = resolved_byok();
        resolved.endpoint.base_url = "http://127.0.0.1:11434/v1".to_owned();
        let mut generation = FakeGeneration::new(Ok(resolved), vec![true, true], provider_draft());
        let mut store = store();
        let error = generate_menu_draft(&mut generation, &mut store, &generation_input(false))
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_GENERATION_ENDPOINT_MISMATCH");
        assert!(store.draft.is_none());
        assert!(generation.transport.bodies.is_empty());
        assert_eq!(generation.transport.reserve_calls, 0);
        assert_eq!(generation.transport.finish_calls, 0);
        assert_eq!(generation.holds_calls, 0);
    }

    #[tokio::test]
    async fn generate_unprojected_locked_field_rejected_and_not_saved() {
        let mut unprojected = provider_draft();
        unprojected["fields"].as_array_mut().unwrap().push(
            json!({"name": "locked_note", "label": "Locked Secret Label", "kind": "text",
                          "required": false, "extensionField": "shift.locked"}),
        );
        let mut generation =
            FakeGeneration::new(Ok(resolved_erpx()), vec![true, true], unprojected);
        let mut store = store();
        let error = generate_menu_draft(&mut generation, &mut store, &generation_input(false))
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_GENERATION_UNPROJECTED_FIELD");
        assert!(store.draft.is_none());
        assert_eq!(generation.transport.finish_calls, 1);
        let published = reread_published(&mut store).await;
        assert_eq!(published.version, 1);
    }

    #[tokio::test]
    async fn generate_rejects_non_draft_payload_and_saves_nothing() {
        let mut published = provider_draft();
        published["state"] = json!("published");
        let mut generation = FakeGeneration::new(Ok(resolved_erpx()), vec![true, true], published);
        let mut store = store();
        let error = generate_menu_draft(&mut generation, &mut store, &generation_input(false))
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_DEFINITION_NOT_DRAFT");
        assert!(store.draft.is_none());
        assert_eq!(generation.transport.finish_calls, 1);
    }

    #[tokio::test]
    async fn generate_rejects_unregistered_field_and_saves_nothing() {
        let mut unregistered = provider_draft();
        unregistered["fields"][0]["extensionField"] = json!("shift.sneaky");
        let mut generation =
            FakeGeneration::new(Ok(resolved_erpx()), vec![true, true], unregistered);
        let mut store = store();
        let error = generate_menu_draft(&mut generation, &mut store, &generation_input(false))
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_DEFINITION_UNAPPROVED_FIELD");
        assert!(store.draft.is_none());
        assert_eq!(generation.transport.finish_calls, 1);
    }

    #[tokio::test]
    async fn generate_unapproved_source_field_rejected_before_provider_call() {
        let mut input = generation_input(false);
        input.source.fields[0].extension_field = "shift.sneaky".to_owned();
        let mut generation =
            FakeGeneration::new(Ok(resolved_erpx()), vec![true, true], provider_draft());
        let mut store = store();
        let error = generate_menu_draft(&mut generation, &mut store, &input)
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_DEFINITION_UNAPPROVED_FIELD");
        assert!(store.draft.is_none());
        assert!(generation.transport.bodies.is_empty());
        assert_eq!(generation.transport.reserve_calls, 0);
        assert_eq!(generation.transport.finish_calls, 0);
        assert_eq!(generation.holds_calls, 0);
    }

    #[tokio::test]
    async fn generate_core_source_field_rejected_before_provider_call() {
        let mut input = generation_input(false);
        input.source.fields[0].extension_field = "core.shift.note".to_owned();
        let mut generation =
            FakeGeneration::new(Ok(resolved_erpx()), vec![true, true], provider_draft());
        let mut store = store();
        let error = generate_menu_draft(&mut generation, &mut store, &input)
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_DEFINITION_CORE_BINDING");
        assert!(store.draft.is_none());
        assert!(generation.transport.bodies.is_empty());
        assert_eq!(generation.transport.reserve_calls, 0);
        assert_eq!(generation.transport.finish_calls, 0);
        assert_eq!(generation.holds_calls, 0);
    }

    #[tokio::test]
    async fn generate_rejects_kind_mismatch_against_projected_schema() {
        let mut mismatched = provider_draft();
        mismatched["fields"][0]["kind"] = json!("number");
        let mut generation = FakeGeneration::new(Ok(resolved_erpx()), vec![true, true], mismatched);
        let mut store = store();
        let error = generate_menu_draft(&mut generation, &mut store, &generation_input(false))
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_GENERATION_UNPROJECTED_FIELD");
        assert!(store.draft.is_none());
    }

    #[tokio::test]
    async fn generate_rejects_source_outside_registry_without_provider_call() {
        let mut input = generation_input(false);
        input.approved_extension_fields.remove("shift.hours");
        let mut generation =
            FakeGeneration::new(Ok(resolved_erpx()), vec![true, true], provider_draft());
        let mut store = store();
        let error = generate_menu_draft(&mut generation, &mut store, &input)
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_DEFINITION_UNAPPROVED_FIELD");
        assert!(store.draft.is_none());
        assert!(generation.transport.bodies.is_empty());
        assert_eq!(generation.transport.reserve_calls, 0);
        assert_eq!(generation.transport.finish_calls, 0);
        assert_eq!(generation.holds_calls, 0);
    }

    #[tokio::test]
    async fn generate_snapshot_stale_after_generation_saves_nothing() {
        let mut generation =
            FakeGeneration::new(Ok(resolved_byok()), vec![true, false], provider_draft());
        let mut store = store();
        let error = generate_menu_draft(&mut generation, &mut store, &generation_input(false))
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_GENERATION_SNAPSHOT_CHANGED");
        assert!(store.draft.is_none());
        assert_eq!(generation.holds_calls, 2);
        assert_eq!(generation.transport.bodies.len(), 1);
    }

    #[tokio::test]
    async fn generate_snapshot_stale_before_generation_skips_provider() {
        let mut generation =
            FakeGeneration::new(Ok(resolved_erpx()), vec![false], provider_draft());
        let mut store = store();
        let error = generate_menu_draft(&mut generation, &mut store, &generation_input(true))
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_GENERATION_SNAPSHOT_CHANGED");
        assert!(store.draft.is_none());
        assert!(generation.transport.bodies.is_empty());
        assert_eq!(generation.transport.reserve_calls, 0);
        assert_eq!(generation.transport.finish_calls, 0);
    }

    #[tokio::test]
    async fn generate_core_bound_draft_rejected_and_not_saved() {
        let mut core_draft = provider_draft();
        core_draft["storage"]["collection"] = json!("core_shift_records");
        let mut generation = FakeGeneration::new(Ok(resolved_erpx()), vec![true, true], core_draft);
        let mut store = store();
        let error = generate_menu_draft(&mut generation, &mut store, &generation_input(true))
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_DEFINITION_CORE_BINDING");
        assert!(store.draft.is_none());
        assert_eq!(generation.transport.finish_calls, 1);
    }

    #[tokio::test]
    async fn generate_prompt_excludes_unpermitted_fields() {
        let mut generation =
            FakeGeneration::new(Ok(resolved_byok()), vec![true, true], provider_draft());
        let mut store = store();
        generate_menu_draft(&mut generation, &mut store, &generation_input(false))
            .await
            .unwrap();
        assert_eq!(generation.transport.bodies.len(), 1);
        let body = generation.transport.bodies[0].to_string();
        assert!(body.contains("note"), "{body}");
        assert!(body.contains("synthetic-0001"), "{body}");
        for forbidden in [
            "locked_note",
            "Locked Secret Label",
            "shift.locked",
            "amount",
            "Amount Label",
            "shift.amount",
            "hours",
            "shift.hours",
            "test-key",
            "Bearer test-key",
        ] {
            assert!(!body.contains(forbidden), "{forbidden} in {body}");
        }
        assert_eq!(generation.transport.headers.len(), 1);
        let headers = &generation.transport.headers[0];
        assert!(
            headers.contains(&("Authorization".to_owned(), "Bearer test-key".to_owned())),
            "{headers:?}"
        );
        assert_eq!(
            headers
                .iter()
                .filter(|(_, value)| value.contains("test-key"))
                .count(),
            1
        );
    }

    #[tokio::test]
    async fn generate_rejects_credential_in_instruction_without_provider_call() {
        let mut generation =
            FakeGeneration::new(Ok(resolved_byok()), vec![true, true], provider_draft());
        let mut store = store();
        let mut input = generation_input(false);
        input.instruction = "Draft a menu using test-key".to_owned();
        let error = generate_menu_draft(&mut generation, &mut store, &input)
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_GENERATION_CREDENTIAL_IN_PROMPT");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert!(store.draft.is_none());
        assert!(generation.transport.bodies.is_empty());
        assert!(generation.transport.headers.is_empty());
        assert_eq!(generation.transport.reserve_calls, 0);
        assert_eq!(generation.transport.finish_calls, 0);
    }

    #[test]
    fn generation_messages_send_only_projected_schema_and_synthetic_rows() {
        let mut input = generation_input(false);
        input.source.fields[0].default = Some(json!("PRODUCTION-SECRET-918273"));
        input.source.fields[0].audience = vec!["managers".to_owned()];
        let approved = ApprovedFields::new(input.approved_extension_fields.iter().cloned());
        let projected = project_schema(
            &input.source,
            &approved,
            &input.field_access,
            input.money_read,
        )
        .unwrap();
        let rows = synthetic_rows(&projected.fields, input.synthetic_row_count).unwrap();
        let messages = generation_messages(&input, &projected, &rows);
        assert_eq!(messages.len(), 2);
        fn text(message: &AiMessage) -> &str {
            match &message.content {
                AiMessageContent::Text(text) => text.as_str(),
                AiMessageContent::Parts(_) => "",
            }
        }
        let payload: Value = serde_json::from_str(text(&messages[1])).unwrap();
        let mut keys: Vec<&str> = payload
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "companyId",
                "instruction",
                "menuId",
                "projectedSchema",
                "sourceVersion",
                "syntheticRows",
            ]
        );
        assert_eq!(payload["menuId"], json!("menu-shift-record"));
        assert_eq!(payload["sourceVersion"], json!(1));
        let names: Vec<&str> = payload["projectedSchema"]["fields"]
            .as_array()
            .unwrap()
            .iter()
            .map(|field| field["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["note"]);
        let sent_rows = payload["syntheticRows"].as_array().unwrap();
        assert_eq!(sent_rows.len(), 2);
        for (index, row) in sent_rows.iter().enumerate() {
            assert_eq!(row["synthetic"], json!(true));
            assert_eq!(row["id"], json!(format!("synthetic-{:04}", index + 1)));
        }
        let outbound = format!("{} {}", text(&messages[0]), text(&messages[1]));
        for forbidden in [
            "PRODUCTION-SECRET-918273",
            "managers",
            "\"default\"",
            "\"audience\"",
            "\"readAudience\"",
            "\"exportAudience\"",
            "Locked Secret Label",
            "locked_note",
            "shift.locked",
            "Amount Label",
            "shift.amount",
            "hours",
            "shift.hours",
        ] {
            assert!(!outbound.contains(forbidden), "{forbidden} in {outbound}");
        }
    }

    #[test]
    fn generation_outbound_guard_rejects_defaults_roles_and_free_rows() {
        let mut crafted = generation_input(false);
        crafted.source.fields[0].default = Some(json!("PRODUCTION-SECRET-918273"));
        crafted.source.fields[0].audience = vec!["managers".to_owned()];
        let approved = ApprovedFields::new(crafted.approved_extension_fields.iter().cloned());
        let projected = project_schema(
            &crafted.source,
            &approved,
            &crafted.field_access,
            crafted.money_read,
        )
        .unwrap();
        let rows = synthetic_rows(&projected.fields, 1).unwrap();
        let endpoint = resolved_byok().endpoint;
        assert!(validate_generation_outbound(&crafted, &projected, &rows, &endpoint).is_ok());
        let mut with_default = projected.clone();
        with_default.fields[0].default =
            Some(json!({"nested": ["PRODUCTION-SECRET-918273"]}));
        assert_eq!(
            validate_generation_outbound(&crafted, &with_default, &rows, &endpoint)
                .unwrap_err()
                .code,
            "MENU_GENERATION_OUTBOUND_REJECTED"
        );
        let mut with_role = projected.clone();
        with_role.fields[0].read_audience = vec!["managers".to_owned()];
        assert_eq!(
            validate_generation_outbound(&crafted, &with_role, &rows, &endpoint)
                .unwrap_err()
                .code,
            "MENU_GENERATION_OUTBOUND_REJECTED"
        );
        let mut free_row = rows.clone();
        free_row[0]
            .values
            .insert("live_record".to_owned(), json!("production-value"));
        assert_eq!(
            validate_generation_outbound(&crafted, &projected, &free_row, &endpoint)
                .unwrap_err()
                .code,
            "MENU_GENERATION_OUTBOUND_REJECTED"
        );
        let mut untagged = rows.clone();
        untagged[0].synthetic = false;
        assert_eq!(
            validate_generation_outbound(&crafted, &projected, &untagged, &endpoint)
                .unwrap_err()
                .code,
            "MENU_GENERATION_OUTBOUND_REJECTED"
        );
        let mut nested = rows.clone();
        nested[0].values.insert("note".to_owned(), json!({"free": "data"}));
        assert_eq!(
            validate_generation_outbound(&crafted, &projected, &nested, &endpoint)
                .unwrap_err()
                .code,
            "MENU_GENERATION_OUTBOUND_REJECTED"
        );
    }

    #[tokio::test]
    async fn generation_instruction_carrying_defaults_or_roles_is_rejected_before_provider() {
        for instruction in [
            "Use PRODUCTION-SECRET-918273 as the note text.".to_owned(),
            "Show Locked Secret Label in the menu.".to_owned(),
            "Bind shift.locked and locked_note here.".to_owned(),
            "Restrict the note to managers.".to_owned(),
        ] {
            let mut generation = FakeGeneration::new(
                Ok(resolved_byok()),
                vec![true, true],
                provider_draft(),
            );
            let mut store = store();
            let mut input = generation_input(false);
            input.source.fields[0].default =
                Some(json!({"nested": {"deep": "PRODUCTION-SECRET-918273"}}));
            input.source.fields[0].audience = vec!["managers".to_owned()];
            input.instruction = instruction;
            let error = generate_menu_draft(&mut generation, &mut store, &input)
                .await
                .unwrap_err();
            assert_eq!(error.code, "MENU_GENERATION_OUTBOUND_REJECTED");
            assert!(store.draft.is_none());
            assert!(generation.transport.bodies.is_empty());
            assert_eq!(generation.transport.reserve_calls, 0);
            assert_eq!(generation.transport.finish_calls, 0);
        }
    }

    #[tokio::test]
    async fn generation_rejects_copied_numeric_nested_and_escaped_defaults_before_provider() {
        let escaped = "a005auth\"918273\\tail\nline";
        for instruction in [
            "Use 918273 as the hours value.".to_owned(),
            "Set the limit to 918273.".to_owned(),
            format!("Use {escaped} as the note text."),
            format!("Use {} as the note text.", escaped_inner(escaped)),
        ] {
            let mut generation = FakeGeneration::new(
                Ok(resolved_byok()),
                vec![true, true],
                provider_draft(),
            );
            let mut store = store();
            let mut input = generation_input(false);
            input.source.fields[3].default = Some(json!(918273));
            input.source.fields[0].default =
                Some(json!({"limit": [918273, "a005auth\"918273\\tail\nline"]}));
            input.instruction = instruction;
            let error = generate_menu_draft(&mut generation, &mut store, &input)
                .await
                .unwrap_err();
            assert_eq!(error.code, "MENU_GENERATION_OUTBOUND_REJECTED");
            assert!(store.draft.is_none());
            assert!(generation.transport.bodies.is_empty());
            assert_eq!(generation.transport.reserve_calls, 0);
            assert_eq!(generation.transport.finish_calls, 0);
        }
        let clean = generation_input(false);
        let approved = ApprovedFields::new(clean.approved_extension_fields.iter().cloned());
        let projected = project_schema(
            &clean.source,
            &approved,
            &clean.field_access,
            clean.money_read,
        )
        .unwrap();
        let rows = synthetic_rows(&projected.fields, 1).unwrap();
        let mut crafted = projected.clone();
        crafted.fields[0].default =
            Some(json!({"limit": [918273, "a005auth\"918273\\tail\nline"]}));
        crafted.fields[0].audience = vec!["managers".to_owned()];
        let messages = generation_messages(&clean, &crafted, &rows);
        let outbound = messages
            .iter()
            .map(|message| match &message.content {
                AiMessageContent::Text(text) => text.as_str(),
                AiMessageContent::Parts(_) => "",
            })
            .collect::<Vec<_>>()
            .join(" ");
        for forbidden in ["\"default\"", "\"audience\"", "918273", "a005auth"] {
            assert!(!outbound.contains(forbidden), "{forbidden} in {outbound}");
        }
        let mut generation =
            FakeGeneration::new(Ok(resolved_byok()), vec![true, true], provider_draft());
        let mut store = store();
        let mut input = generation_input(false);
        input.source.fields[3].default = Some(json!(918273));
        input.source.fields[0].default =
            Some(json!({"limit": [918273, "a005auth\"918273\\tail\nline"]}));
        input.source.fields[0].audience = vec!["managers".to_owned()];
        input.instruction = "Show in 2 columns on page 12 of 300.".to_owned();
        generate_menu_draft(&mut generation, &mut store, &input)
            .await
            .unwrap();
        assert_eq!(generation.transport.bodies.len(), 1);
        let body = generation.transport.bodies[0].to_string();
        for forbidden in ["default", "audience", "918273", "a005auth", "managers"] {
            assert!(!body.contains(forbidden), "{forbidden} in {body}");
        }
        assert!(body.contains("shift.note"), "{body}");
    }

    #[tokio::test]
    async fn generate_simulation_never_reserves() {
        let mut endpoint = AiEndpoint::new(
            "simulation://thai-hotel-v1",
            "thai-hotel-v1-ai-deterministic-v1",
        );
        endpoint.protocol = AiProtocol::ChatCompletions;
        let resolved = MenuResolvedEndpoint {
            snapshot: MenuProviderSnapshot {
                snapshot_id: "simulation:thai-hotel-v1-ai-deterministic-v1".to_owned(),
                company_id: "company".to_owned(),
                funding: MenuGenerationFunding::Simulation,
                provider: "simulation".to_owned(),
                model: "thai-hotel-v1-ai-deterministic-v1".to_owned(),
                connection_id: None,
                revision: 1,
                settings_version: 0,
                deployment_digest: Some("simulation:thai-hotel-v1-ai-deterministic-v1".to_owned()),
            },
            endpoint,
        };
        let mut generation = FakeGeneration::new(Ok(resolved), vec![true, true], provider_draft());
        generation.simulation_result = Some(provider_draft());
        let mut store = store();
        let record = generate_menu_draft(&mut generation, &mut store, &generation_input(false))
            .await
            .unwrap();
        assert_eq!(record.funding, MenuGenerationFunding::Simulation);
        assert_eq!(
            record.draft.provenance.funding,
            MenuGenerationFunding::Simulation
        );
        assert_eq!(generation.transport.reserve_calls, 0);
        assert_eq!(generation.transport.finish_calls, 0);
        assert!(generation.transport.bodies.is_empty());
        assert!(generation.transport.headers.is_empty());
        assert!(store.draft.is_some());
    }

    #[tokio::test]
    async fn generate_byok_without_credential_never_calls_provider() {
        let mut generation = FakeGeneration::new(
            Err(credential_unavailable()),
            vec![true, true],
            provider_draft(),
        );
        let mut store = store();
        let error = generate_menu_draft(&mut generation, &mut store, &generation_input(false))
            .await
            .unwrap_err();
        assert_eq!(error.code, "AI_CREDENTIAL_STORAGE_UNAVAILABLE");
        assert!(store.draft.is_none());
        assert!(generation.transport.bodies.is_empty());
        assert!(generation.transport.headers.is_empty());
        assert_eq!(generation.transport.reserve_calls, 0);
        assert_eq!(generation.transport.finish_calls, 0);
    }

    #[tokio::test]
    async fn generate_identity_mismatch_saves_nothing() {
        let mut other = provider_draft();
        other["id"] = json!("menu-other");
        let mut generation = FakeGeneration::new(Ok(resolved_erpx()), vec![true, true], other);
        let mut store = store();
        let error = generate_menu_draft(&mut generation, &mut store, &generation_input(true))
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_GENERATION_IDENTITY_MISMATCH");
        assert!(store.draft.is_none());
    }

    fn submission_input(
        expected_version: i64,
        authorized_fields: &[&str],
        submission: Value,
    ) -> MenuSubmissionInput {
        MenuSubmissionInput {
            menu_id: "menu-shift-record".to_owned(),
            company_id: "company".to_owned(),
            expected_version,
            approved_extension_fields: approved_fields(),
            actor_roles: BTreeSet::new(),
            authorized_fields: authorized_fields
                .iter()
                .map(|field| field.to_string())
                .collect(),
            money_write: true,
            submission,
        }
    }

    #[tokio::test]
    async fn submission_validates_against_published_revision_without_persisting() {
        let mut fake = store();
        let validated = validate_menu_submission(
            &mut fake,
            &submission_input(1, &["note"], json!({"note": "Morning shift"})),
        )
        .await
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
            validated.extension_values.get("shift.note"),
            Some(&MenuSubmissionValue::Text("Morning shift".to_owned()))
        );
        assert!(fake.pending.is_none());
        assert!(fake.draft.is_none());
        assert_eq!(reread_published(&mut fake).await.version, 1);
    }

    #[tokio::test]
    async fn submission_rejects_stale_published_revision() {
        let mut fake = store();
        for expected in [0, 2] {
            let err = validate_menu_submission(
                &mut fake,
                &submission_input(expected, &["note"], json!({"note": "x"})),
            )
            .await
            .unwrap_err();
            assert_eq!(err.code, "MENU_SUBMISSION_VERSION_MISMATCH", "{expected}");
            assert_eq!(err.kind, FailureKind::Conflict);
        }
        assert!(fake.pending.is_none());
        assert!(fake.draft.is_none());
    }

    #[tokio::test]
    async fn submission_filters_to_authorized_fields() {
        let mut fake = store();
        let err =
            validate_menu_submission(&mut fake, &submission_input(1, &[], json!({"note": "x"})))
                .await
                .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_FIELD_NOT_PERMITTED");
        assert_eq!(err.kind, FailureKind::Forbidden);
        let err = validate_menu_submission(
            &mut fake,
            &submission_input(1, &["note", "bogus"], json!({"note": "x", "bogus": 1})),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_UNKNOWN_FIELD");
    }

    #[tokio::test]
    async fn submission_drops_unauthorized_defaults_from_validated_output() {
        let mut fake = store();
        let mut published = definition(MenuDefinitionState::Published, 1);
        let mut extra = extra_field();
        extra.default = Some(json!("fallback"));
        published.fields.push(extra);
        fake.published = Some(published);
        let validated = validate_menu_submission(
            &mut fake,
            &submission_input(1, &["note"], json!({"note": "x"})),
        )
        .await
        .unwrap();
        assert!(validated.values.contains_key("note"));
        assert!(!validated.values.contains_key("extra"));
        assert!(!validated.extension_values.contains_key("shift.extra"));
    }

    #[tokio::test]
    async fn submission_money_default_requires_money_write() {
        let mut fake = store();
        let mut published = definition(MenuDefinitionState::Published, 1);
        published.fields.push(MenuField {
            name: "amount".to_owned(),
            label: "Amount".to_owned(),
            kind: MenuFieldKind::Money,
            required: false,
            validation: None,
            default: Some(json!(500)),
            audience: Vec::new(),
            read_audience: Vec::new(),
            export_audience: Vec::new(),
            extension_field: "shift.amount".to_owned(),
        });
        fake.published = Some(published);
        let mut input = submission_input(1, &["note", "amount"], json!({"note": "x"}));
        input
            .approved_extension_fields
            .insert("shift.amount".to_owned());
        input.money_write = false;
        let err = validate_menu_submission(&mut fake, &input)
            .await
            .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_MONEY_WRITE_DENIED");
        assert_eq!(err.kind, FailureKind::Forbidden);
        input.money_write = true;
        let validated = validate_menu_submission(&mut fake, &input).await.unwrap();
        assert!(validated.values.contains_key("amount"));
        assert!(validated.extension_values.contains_key("shift.amount"));
    }

    #[tokio::test]
    async fn submission_requires_loaded_published_definition_for_company() {
        let mut fake = store();
        let mut input = submission_input(1, &["note"], json!({"note": "x"}));
        input.company_id = "other-company".to_owned();
        let err = validate_menu_submission(&mut fake, &input)
            .await
            .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_NOT_FOUND");
        assert_eq!(err.kind, FailureKind::NotFound);
        let mut empty = empty_store();
        let err = validate_menu_submission(
            &mut empty,
            &submission_input(1, &["note"], json!({"note": "x"})),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_NOT_FOUND");
    }

    #[tokio::test]
    async fn submission_rejects_unpublished_stored_definition() {
        let mut fake = store();
        fake.published = Some(definition(MenuDefinitionState::Draft, 1));
        let err = validate_menu_submission(
            &mut fake,
            &submission_input(1, &["note"], json!({"note": "x"})),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_NOT_PUBLISHED");
        assert_eq!(err.kind, FailureKind::Conflict);
    }

    struct UnpersistedPorts {
        published: Option<MenuDefinition>,
    }

    impl SupplementaryMenuPorts for UnpersistedPorts {
        type Error = BusinessError;

        async fn published(
            &mut self,
            menu_id: &str,
            company_id: &str,
        ) -> Result<Option<MenuDefinition>, BusinessError> {
            Ok(self
                .published
                .clone()
                .filter(|value| value.id == menu_id && value.company_id == company_id))
        }

        async fn pending_review(
            &mut self,
            _menu_id: &str,
            _company_id: &str,
        ) -> Result<Option<(MenuDefinition, MenuPublishGate)>, BusinessError> {
            Ok(None)
        }

        async fn save_pending_review(
            &mut self,
            _draft: &MenuDefinition,
            _gate: &MenuPublishGate,
        ) -> Result<(), BusinessError> {
            Ok(())
        }

        async fn save_published(
            &mut self,
            _definition: &MenuDefinition,
            _gate: &MenuPublishGate,
        ) -> Result<(), BusinessError> {
            Ok(())
        }

        async fn save_draft(&mut self, _draft: &MenuDraftRecord) -> Result<(), BusinessError> {
            Ok(())
        }

        async fn load_draft(
            &mut self,
            _menu_id: &str,
            _company_id: &str,
        ) -> Result<Option<MenuDraftRecord>, BusinessError> {
            Ok(None)
        }
    }

    #[tokio::test]
    async fn submission_persists_validated_record_with_actor_and_key() {
        let mut fake = store();
        let validated = submit_menu_submission(
            &mut fake,
            &submission_input(1, &["note"], json!({"note": "Morning shift"})),
            "editor-1",
            Some("branch-1"),
            Some("department-1"),
            "submission-key-001",
        )
        .await
        .unwrap();
        assert_eq!(
            validated.values.get("note"),
            Some(&MenuSubmissionValue::Text("Morning shift".to_owned()))
        );
        assert_eq!(fake.submissions.len(), 1);
        let record = &fake.submissions[0];
        assert_eq!(record.submission, validated);
        assert_eq!(record.actor_id, "editor-1");
        assert_eq!(record.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(record.department_id.as_deref(), Some("department-1"));
        assert_eq!(record.idempotency_key, "submission-key-001");
        assert_eq!(record.submission.menu_id, "menu-shift-record");
        assert_eq!(record.submission.company_id, "company");
        assert_eq!(record.submission.version, 1);
        assert_eq!(record.submission.collection, "ext_shift_records");
    }

    #[tokio::test]
    async fn submission_requires_actor_without_persisting() {
        let mut fake = store();
        for actor in ["", "   "] {
            let err = submit_menu_submission(
                &mut fake,
                &submission_input(1, &["note"], json!({"note": "x"})),
                actor,
                None,
                None,
                "submission-key-001",
            )
            .await
            .unwrap_err();
            assert_eq!(err.code, "MENU_SUBMISSION_UNAUTHENTICATED", "{actor:?}");
            assert_eq!(err.kind, FailureKind::Unauthenticated);
        }
        assert!(fake.submissions.is_empty());
    }

    #[tokio::test]
    async fn submission_requires_valid_idempotency_key_without_persisting() {
        let mut fake = store();
        let err = submit_menu_submission(
            &mut fake,
            &submission_input(1, &["note"], json!({"note": "x"})),
            "editor-1",
            None,
            None,
            "short",
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "COMMAND_KEY_REQUIRED");
        assert!(fake.submissions.is_empty());
    }

    #[tokio::test]
    async fn submission_does_not_persist_when_validation_fails() {
        let mut fake = store();
        let err = submit_menu_submission(
            &mut fake,
            &submission_input(1, &[], json!({"note": "x"})),
            "editor-1",
            None,
            None,
            "submission-key-001",
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_FIELD_NOT_PERMITTED");
        assert_eq!(err.kind, FailureKind::Forbidden);
        assert!(fake.submissions.is_empty());
    }

    #[tokio::test]
    async fn submission_default_port_denies_without_persistence() {
        let mut ports = UnpersistedPorts {
            published: Some(definition(MenuDefinitionState::Published, 1)),
        };
        let err = submit_menu_submission(
            &mut ports,
            &submission_input(1, &["note"], json!({"note": "x"})),
            "editor-1",
            None,
            None,
            "submission-key-001",
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_PERSISTENCE_UNAVAILABLE");
        assert_eq!(err.kind, FailureKind::Unavailable);
    }

    fn read_input(
        roles: &[&str],
        authorized: &[&str],
        money_allowed: bool,
    ) -> MenuSubmissionReadInput {
        MenuSubmissionReadInput {
            menu_id: "menu-shift-record".to_owned(),
            company_id: "company".to_owned(),
            expected_version: 1,
            approved_extension_fields: approved_fields(),
            actor_roles: roles.iter().map(|role| role.to_string()).collect(),
            authorized_fields: authorized.iter().map(|field| field.to_string()).collect(),
            money_allowed,
            actor_id: Some("editor-1".to_owned()),
            read_all_records: false,
            branch_id: None,
            department_id: None,
        }
    }

    fn read_store() -> Fake {
        let mut definition = definition(MenuDefinitionState::Published, 1);
        definition.fields.push(MenuField {
            name: "amount".to_owned(),
            label: "Amount".to_owned(),
            kind: MenuFieldKind::Money,
            required: false,
            validation: None,
            default: None,
            audience: Vec::new(),
            read_audience: vec!["auditors".to_owned()],
            export_audience: vec!["directors".to_owned()],
            extension_field: "shift.amount".to_owned(),
        });
        let mut fake = store();
        fake.published = Some(definition);
        fake.stored = vec![
            StoredMenuSubmission {
                id: 7,
                version: 1,
                actor_id: "editor-1".to_owned(),
                branch_id: None,
                department_id: None,
                values: [
                    ("note".to_owned(), json!("Morning shift")),
                    ("amount".to_owned(), json!(1250)),
                ]
                .into_iter()
                .collect(),
            },
            StoredMenuSubmission {
                id: 8,
                version: 2,
                actor_id: "editor-1".to_owned(),
                branch_id: None,
                department_id: None,
                values: [("note".to_owned(), json!("Old version"))]
                    .into_iter()
                    .collect(),
            },
        ];
        fake
    }

    #[tokio::test]
    async fn read_submissions_filter_by_audience_money_and_authorization() {
        let mut approved = approved_fields();
        approved.insert("shift.amount".to_owned());
        let mut input = read_input(&["auditors"], &["note", "amount"], true);
        input.approved_extension_fields = approved.clone();
        let mut fake = read_store();
        let rows = read_menu_submissions(&mut fake, &input).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, 7);
        assert_eq!(rows[0].values.len(), 2);
        let mut staff_input = read_input(&["staff"], &["note", "amount"], true);
        staff_input.approved_extension_fields = approved.clone();
        let rows = read_menu_submissions(&mut fake, &staff_input)
            .await
            .unwrap();
        assert_eq!(rows[0].values.len(), 1);
        assert!(rows[0].values.contains_key("note"));
        let mut no_money = read_input(&["auditors"], &["note", "amount"], false);
        no_money.approved_extension_fields = approved.clone();
        let rows = read_menu_submissions(&mut fake, &no_money).await.unwrap();
        assert_eq!(rows[0].values.len(), 1);
        assert!(!rows[0].values.contains_key("amount"));
        let mut narrow = read_input(&["auditors"], &["note"], true);
        narrow.approved_extension_fields = approved;
        let rows = read_menu_submissions(&mut fake, &narrow).await.unwrap();
        assert_eq!(rows[0].values.len(), 1);
        assert!(!rows[0].values.contains_key("amount"));
    }

    #[tokio::test]
    async fn export_submissions_require_export_audience() {
        let mut approved = approved_fields();
        approved.insert("shift.amount".to_owned());
        let mut director = read_input(&["directors"], &["note", "amount"], true);
        director.approved_extension_fields = approved.clone();
        let mut fake = read_store();
        let rows = export_menu_submissions(&mut fake, &director).await.unwrap();
        assert_eq!(rows[0].values.len(), 2);
        let mut auditor = read_input(&["auditors"], &["note", "amount"], true);
        auditor.approved_extension_fields = approved;
        let rows = export_menu_submissions(&mut fake, &auditor).await.unwrap();
        assert_eq!(rows[0].values.len(), 1);
        assert!(!rows[0].values.contains_key("amount"));
    }

    #[tokio::test]
    async fn read_submissions_scope_records_to_actor_unless_read_all() {
        let mut fake = read_store();
        fake.stored.push(StoredMenuSubmission {
            id: 9,
            version: 1,
            actor_id: "other-1".to_owned(),
            branch_id: None,
            department_id: None,
            values: [("note".to_owned(), json!("Other shift"))]
                .into_iter()
                .collect(),
        });
        let mut input = read_input(&["auditors"], &["note"], true);
        input
            .approved_extension_fields
            .insert("shift.amount".to_owned());
        let rows = read_menu_submissions(&mut fake, &input).await.unwrap();
        assert_eq!(rows.iter().map(|row| row.id).collect::<Vec<_>>(), vec![7]);
        input.actor_id = Some("other-1".to_owned());
        let rows = read_menu_submissions(&mut fake, &input).await.unwrap();
        assert_eq!(rows.iter().map(|row| row.id).collect::<Vec<_>>(), vec![9]);
        input.actor_id = None;
        let rows = read_menu_submissions(&mut fake, &input).await.unwrap();
        assert!(rows.is_empty());
        input.actor_id = Some("   ".to_owned());
        let rows = read_menu_submissions(&mut fake, &input).await.unwrap();
        assert!(rows.is_empty());
        input.read_all_records = true;
        let rows = read_menu_submissions(&mut fake, &input).await.unwrap();
        assert_eq!(
            rows.iter().map(|row| row.id).collect::<Vec<_>>(),
            vec![7, 9]
        );
        input.actor_id = Some("other-1".to_owned());
        input.read_all_records = false;
        let exported = export_menu_submissions(&mut fake, &input).await.unwrap();
        assert_eq!(
            exported.iter().map(|row| row.id).collect::<Vec<_>>(),
            vec![9]
        );
    }

    #[tokio::test]
    async fn read_submissions_scope_branch_and_department_and_redact_actor() {
        fn placed(
            id: i64,
            actor: &str,
            branch: Option<&str>,
            department: Option<&str>,
        ) -> StoredMenuSubmission {
            StoredMenuSubmission {
                id,
                version: 1,
                actor_id: actor.to_owned(),
                branch_id: branch.map(str::to_owned),
                department_id: department.map(str::to_owned),
                values: [("note".to_owned(), json!("Shift"))].into_iter().collect(),
            }
        }
        let mut fake = read_store();
        fake.stored = vec![
            placed(10, "other-1", Some("branch-1"), Some("department-1")),
            placed(11, "other-2", Some("branch-2"), Some("department-1")),
            placed(12, "other-3", Some("branch-1"), Some("department-2")),
            placed(13, "other-4", None, None),
        ];
        let mut input = read_input(&["auditors"], &["note"], true);
        input
            .approved_extension_fields
            .insert("shift.amount".to_owned());
        input.branch_id = Some("branch-1".to_owned());
        input.department_id = Some("department-1".to_owned());
        let rows = read_menu_submissions(&mut fake, &input).await.unwrap();
        assert_eq!(rows.iter().map(|row| row.id).collect::<Vec<_>>(), vec![10]);
        assert_eq!(rows[0].actor_id, None);
        let exported = export_menu_submissions(&mut fake, &input).await.unwrap();
        assert_eq!(
            exported.iter().map(|row| row.id).collect::<Vec<_>>(),
            vec![10]
        );
        assert_eq!(exported[0].actor_id, None);
        input.branch_id = Some("branch-2".to_owned());
        let rows = read_menu_submissions(&mut fake, &input).await.unwrap();
        assert_eq!(rows.iter().map(|row| row.id).collect::<Vec<_>>(), vec![11]);
        assert_eq!(rows[0].actor_id, None);
        input.branch_id = Some("branch-1".to_owned());
        input.department_id = Some("department-2".to_owned());
        let rows = read_menu_submissions(&mut fake, &input).await.unwrap();
        assert_eq!(rows.iter().map(|row| row.id).collect::<Vec<_>>(), vec![12]);
        assert_eq!(rows[0].actor_id, None);
        input.department_id = None;
        let rows = read_menu_submissions(&mut fake, &input).await.unwrap();
        assert!(rows.is_empty());
        input.actor_id = Some("other-4".to_owned());
        input.branch_id = Some("branch-1".to_owned());
        input.department_id = Some("department-1".to_owned());
        let rows = read_menu_submissions(&mut fake, &input).await.unwrap();
        assert_eq!(
            rows.iter().map(|row| row.id).collect::<Vec<_>>(),
            vec![10, 13]
        );
        assert_eq!(rows[0].actor_id, None);
        assert_eq!(rows[1].actor_id.as_deref(), Some("other-4"));
        input.read_all_records = true;
        let rows = read_menu_submissions(&mut fake, &input).await.unwrap();
        assert_eq!(
            rows.iter().map(|row| row.id).collect::<Vec<_>>(),
            vec![10, 11, 12, 13]
        );
        assert!(rows.iter().all(|row| row.actor_id.is_some()));
    }

    #[tokio::test]
    async fn submission_blank_placement_records_null_placement() {
        let mut fake = store();
        submit_menu_submission(
            &mut fake,
            &submission_input(1, &["note"], json!({"note": "Morning shift"})),
            "editor-1",
            Some("   "),
            None,
            "submission-key-002",
        )
        .await
        .unwrap();
        assert_eq!(fake.submissions.len(), 1);
        assert_eq!(fake.submissions[0].branch_id, None);
        assert_eq!(fake.submissions[0].department_id, None);
    }

    #[tokio::test]
    async fn edit_submission_denies_cross_scope_and_same_scope_non_owner() {
        let mut fake = edit_store();
        for (branch, department) in [
            ("branch-1", "department-1"),
            ("branch-2", "department-1"),
            ("branch-1", "department-2"),
        ] {
            let mut input = edit_input(9, 1, false, json!({"note": "Forged shift"}));
            input.branch_id = Some(branch.to_owned());
            input.department_id = Some(department.to_owned());
            let err = edit_menu_submission(&mut fake, &input, "colleague-1")
                .await
                .unwrap_err();
            assert_eq!(
                err.code, "MENU_SUBMISSION_NOT_FOUND",
                "{branch}/{department}"
            );
            assert_eq!(err.kind, FailureKind::NotFound);
        }
        assert_eq!(fake.stored[1].values["note"], json!("Other shift"));
        assert!(fake.edits.is_empty());
    }

    #[tokio::test]
    async fn read_submissions_reject_version_mismatch_and_default_port() {
        let mut fake = read_store();
        let mut input = read_input(&["auditors"], &["note"], true);
        input.expected_version = 2;
        let err = read_menu_submissions(&mut fake, &input).await.unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_VERSION_MISMATCH");
        assert_eq!(err.kind, FailureKind::Conflict);
        let mut ports = UnpersistedPorts {
            published: Some(definition(MenuDefinitionState::Published, 1)),
        };
        let err = read_menu_submissions(&mut ports, &read_input(&["auditors"], &["note"], true))
            .await
            .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_READ_UNAVAILABLE");
        assert_eq!(err.kind, FailureKind::Unavailable);
    }

    #[tokio::test]
    async fn read_export_and_edit_reject_unpublished_stored_definition() {
        for state in [MenuDefinitionState::Draft, MenuDefinitionState::Disabled] {
            let mut fake = read_store();
            fake.published.as_mut().unwrap().state = state;
            let input = read_input(&["auditors"], &["note"], true);
            let err = read_menu_submissions(&mut fake, &input).await.unwrap_err();
            assert_eq!(err.code, "MENU_SUBMISSION_NOT_FOUND", "{state:?}");
            assert_eq!(err.kind, FailureKind::NotFound, "{state:?}");
            let err = export_menu_submissions(&mut fake, &input).await.unwrap_err();
            assert_eq!(err.code, "MENU_SUBMISSION_NOT_FOUND", "{state:?}");
            assert_eq!(err.kind, FailureKind::NotFound, "{state:?}");
            let edit = edit_input(7, 1, true, json!({"note": "Forged shift"}));
            let err = edit_menu_submission(&mut fake, &edit, "editor-1")
                .await
                .unwrap_err();
            assert_eq!(err.code, "MENU_SUBMISSION_NOT_FOUND", "{state:?}");
            assert_eq!(err.kind, FailureKind::NotFound, "{state:?}");
            assert!(fake.edits.is_empty(), "{state:?}");
        }
    }

    #[tokio::test]
    async fn publish_initial_materializes_inherited_audiences() {
        let mut fake = empty_store();
        let mut draft = definition(MenuDefinitionState::Draft, 1);
        draft.fields[0].audience = vec!["managers".to_owned()];
        publish_initial_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::Pending,
                Some("author-1".to_owned()),
                true,
                0,
            ),
        )
        .await
        .unwrap();
        publish_initial_menu_definition(
            &mut fake,
            &publish_input_routed(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                0,
                &[],
                true,
                Some("editor-1"),
            ),
        )
        .await
        .unwrap();
        let saved = reread_published(&mut fake).await;
        assert_eq!(saved.fields[0].audience, vec!["managers".to_owned()]);
        assert_eq!(saved.fields[0].read_audience, vec!["managers".to_owned()]);
        assert_eq!(saved.fields[0].export_audience, vec!["managers".to_owned()]);
    }

    #[tokio::test]
    async fn read_submissions_materialize_legacy_audiences_before_filtering() {
        let mut fake = read_store();
        fake.published.as_mut().unwrap().fields[0].audience = vec!["managers".to_owned()];
        let mut staff = read_input(&["staff"], &["note"], true);
        staff
            .approved_extension_fields
            .insert("shift.amount".to_owned());
        let rows = read_menu_submissions(&mut fake, &staff).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert!(!rows[0].values.contains_key("note"));
        let mut managers = read_input(&["managers"], &["note"], true);
        managers
            .approved_extension_fields
            .insert("shift.amount".to_owned());
        let rows = read_menu_submissions(&mut fake, &managers).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].values.contains_key("note"));
    }

    fn edit_input(
        submission_id: i64,
        expected_version: i64,
        write_all_records: bool,
        submission: Value,
    ) -> MenuSubmissionEditInput {
        MenuSubmissionEditInput {
            submission_id,
            menu_id: "menu-shift-record".to_owned(),
            company_id: "company".to_owned(),
            expected_version,
            approved_extension_fields: approved_fields(),
            actor_roles: BTreeSet::new(),
            authorized_fields: ["note".to_owned()].into_iter().collect(),
            money_write: true,
            submission,
            write_all_records,
            branch_id: None,
            department_id: None,
        }
    }

    fn edit_store() -> Fake {
        let mut fake = store();
        fake.stored = vec![
            StoredMenuSubmission {
                id: 7,
                version: 1,
                actor_id: "editor-1".to_owned(),
                branch_id: None,
                department_id: None,
                values: [("note".to_owned(), json!("Morning shift"))]
                    .into_iter()
                    .collect(),
            },
            StoredMenuSubmission {
                id: 9,
                version: 1,
                actor_id: "other-1".to_owned(),
                branch_id: Some("branch-1".to_owned()),
                department_id: Some("department-1".to_owned()),
                values: [("note".to_owned(), json!("Other shift"))]
                    .into_iter()
                    .collect(),
            },
        ];
        fake
    }

    #[tokio::test]
    async fn edit_submission_updates_own_row_and_preserves_actor() {
        let mut fake = edit_store();
        let validated = edit_menu_submission(
            &mut fake,
            &edit_input(7, 1, false, json!({"note": "Evening shift"})),
            "editor-1",
        )
        .await
        .unwrap();
        assert_eq!(
            validated.values.get("note"),
            Some(&MenuSubmissionValue::Text("Evening shift".to_owned()))
        );
        assert_eq!(fake.stored[0].actor_id, "editor-1");
        assert_eq!(fake.stored[0].values["note"], json!("Evening shift"));
        assert_eq!(fake.stored[1].values["note"], json!("Other shift"));
        assert_eq!(fake.edits.len(), 1);
        assert_eq!(fake.edits[0].submission_id, 7);
        assert_eq!(fake.edits[0].editor_id, "editor-1");
        assert!(!fake.edits[0].write_all_records);
        assert!(fake.submissions.is_empty());
    }

    #[tokio::test]
    async fn edit_submission_denies_foreign_row_without_write_all() {
        let mut fake = edit_store();
        for submission_id in [9, 404] {
            let err = edit_menu_submission(
                &mut fake,
                &edit_input(submission_id, 1, false, json!({"note": "Forged shift"})),
                "editor-1",
            )
            .await
            .unwrap_err();
            assert_eq!(err.code, "MENU_SUBMISSION_NOT_FOUND", "{submission_id}");
            assert_eq!(err.kind, FailureKind::NotFound);
        }
        assert_eq!(fake.stored[1].values["note"], json!("Other shift"));
        assert!(fake.edits.is_empty());
        assert!(fake.submissions.is_empty());
    }

    #[tokio::test]
    async fn edit_submission_write_all_updates_foreign_row_and_preserves_owner() {
        let mut fake = edit_store();
        let validated = edit_menu_submission(
            &mut fake,
            &edit_input(9, 1, true, json!({"note": "Corrected shift"})),
            "editor-1",
        )
        .await
        .unwrap();
        assert_eq!(
            validated.values.get("note"),
            Some(&MenuSubmissionValue::Text("Corrected shift".to_owned()))
        );
        assert_eq!(fake.stored[1].actor_id, "other-1");
        assert_eq!(fake.stored[1].values["note"], json!("Corrected shift"));
        assert_eq!(fake.edits.len(), 1);
        assert_eq!(fake.edits[0].editor_id, "editor-1");
        assert!(fake.edits[0].write_all_records);
    }

    #[tokio::test]
    async fn edit_submission_rejects_anonymous_stale_and_invalid_without_mutating() {
        let mut fake = edit_store();
        for actor in ["", "   "] {
            let err = edit_menu_submission(
                &mut fake,
                &edit_input(7, 1, false, json!({"note": "Evening shift"})),
                actor,
            )
            .await
            .unwrap_err();
            assert_eq!(err.code, "MENU_SUBMISSION_UNAUTHENTICATED", "{actor:?}");
            assert_eq!(err.kind, FailureKind::Unauthenticated);
        }
        let err = edit_menu_submission(
            &mut fake,
            &edit_input(7, 2, false, json!({"note": "Evening shift"})),
            "editor-1",
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_VERSION_MISMATCH");
        assert_eq!(err.kind, FailureKind::Conflict);
        let err = edit_menu_submission(
            &mut fake,
            &edit_input(0, 1, false, json!({"note": "Evening shift"})),
            "editor-1",
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_INVALID");
        let err = edit_menu_submission(
            &mut fake,
            &edit_input(7, 1, false, json!({"note": 12})),
            "editor-1",
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_TYPE_MISMATCH");
        assert_eq!(fake.stored[0].values["note"], json!("Morning shift"));
        assert!(fake.edits.is_empty());
    }

    struct ReadOnlyPorts {
        published: Option<MenuDefinition>,
    }

    impl SupplementaryMenuPorts for ReadOnlyPorts {
        type Error = BusinessError;

        async fn published(
            &mut self,
            menu_id: &str,
            company_id: &str,
        ) -> Result<Option<MenuDefinition>, BusinessError> {
            Ok(self
                .published
                .clone()
                .filter(|value| value.id == menu_id && value.company_id == company_id))
        }

        async fn pending_review(
            &mut self,
            _menu_id: &str,
            _company_id: &str,
        ) -> Result<Option<(MenuDefinition, MenuPublishGate)>, BusinessError> {
            Ok(None)
        }

        async fn save_pending_review(
            &mut self,
            _draft: &MenuDefinition,
            _gate: &MenuPublishGate,
        ) -> Result<(), BusinessError> {
            Ok(())
        }

        async fn save_published(
            &mut self,
            _definition: &MenuDefinition,
            _gate: &MenuPublishGate,
        ) -> Result<(), BusinessError> {
            Ok(())
        }

        async fn save_draft(&mut self, _draft: &MenuDraftRecord) -> Result<(), BusinessError> {
            Ok(())
        }

        async fn load_draft(
            &mut self,
            _menu_id: &str,
            _company_id: &str,
        ) -> Result<Option<MenuDraftRecord>, BusinessError> {
            Ok(None)
        }

        async fn stored_submissions(
            &mut self,
            _menu_id: &str,
            _company_id: &str,
            version: i64,
            _limit: usize,
        ) -> Result<Vec<StoredMenuSubmission>, BusinessError> {
            Ok(vec![StoredMenuSubmission {
                id: 7,
                version,
                actor_id: "editor-1".to_owned(),
                branch_id: None,
                department_id: None,
                values: [("note".to_owned(), json!("Morning shift"))]
                    .into_iter()
                    .collect(),
            }])
        }
    }

    #[tokio::test]
    async fn edit_submission_default_port_unavailable() {
        let mut ports = ReadOnlyPorts {
            published: Some(definition(MenuDefinitionState::Published, 1)),
        };
        let err = edit_menu_submission(
            &mut ports,
            &edit_input(7, 1, false, json!({"note": "Evening shift"})),
            "editor-1",
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_EDIT_UNAVAILABLE");
        assert_eq!(err.kind, FailureKind::Unavailable);
    }

    struct PermissiveEditPorts {
        published: Option<MenuDefinition>,
        stored: StoredMenuSubmission,
        edits: Vec<MenuSubmissionEditRecord>,
    }

    impl SupplementaryMenuPorts for PermissiveEditPorts {
        type Error = BusinessError;

        async fn published(
            &mut self,
            menu_id: &str,
            company_id: &str,
        ) -> Result<Option<MenuDefinition>, BusinessError> {
            Ok(self
                .published
                .clone()
                .filter(|value| value.id == menu_id && value.company_id == company_id))
        }

        async fn pending_review(
            &mut self,
            _menu_id: &str,
            _company_id: &str,
        ) -> Result<Option<(MenuDefinition, MenuPublishGate)>, BusinessError> {
            Ok(None)
        }

        async fn save_pending_review(
            &mut self,
            _draft: &MenuDefinition,
            _gate: &MenuPublishGate,
        ) -> Result<(), BusinessError> {
            Ok(())
        }

        async fn save_published(
            &mut self,
            _definition: &MenuDefinition,
            _gate: &MenuPublishGate,
        ) -> Result<(), BusinessError> {
            Ok(())
        }

        async fn save_draft(&mut self, _draft: &MenuDraftRecord) -> Result<(), BusinessError> {
            Ok(())
        }

        async fn load_draft(
            &mut self,
            _menu_id: &str,
            _company_id: &str,
        ) -> Result<Option<MenuDraftRecord>, BusinessError> {
            Ok(None)
        }

        async fn stored_submissions(
            &mut self,
            _menu_id: &str,
            _company_id: &str,
            version: i64,
            _limit: usize,
        ) -> Result<Vec<StoredMenuSubmission>, BusinessError> {
            Ok(if self.stored.version == version {
                vec![self.stored.clone()]
            } else {
                Vec::new()
            })
        }

        async fn update_submission(
            &mut self,
            record: &MenuSubmissionEditRecord,
        ) -> Result<(), BusinessError> {
            self.edits.push(record.clone());
            Ok(())
        }
    }

    fn placed_edit_ports(actor_id: &str) -> PermissiveEditPorts {
        PermissiveEditPorts {
            published: Some(definition(MenuDefinitionState::Published, 1)),
            stored: StoredMenuSubmission {
                id: 9,
                version: 1,
                actor_id: actor_id.to_owned(),
                branch_id: Some("branch-1".to_owned()),
                department_id: Some("department-1".to_owned()),
                values: [("note".to_owned(), json!("Other shift"))]
                    .into_iter()
                    .collect(),
            },
            edits: Vec::new(),
        }
    }

    #[tokio::test]
    async fn edit_submission_denies_same_scope_non_owner_before_persistence() {
        let mut ports = placed_edit_ports("other-1");
        let mut input = edit_input(9, 1, false, json!({"note": "Forged shift"}));
        input.branch_id = Some("branch-1".to_owned());
        input.department_id = Some("department-1".to_owned());
        let err = edit_menu_submission(&mut ports, &input, "colleague-1")
            .await
            .unwrap_err();
        assert_eq!(err.code, "MENU_SUBMISSION_NOT_FOUND");
        assert_eq!(err.kind, FailureKind::NotFound);
        assert!(ports.edits.is_empty());
    }

    #[tokio::test]
    async fn edit_submission_allows_same_scope_owner_before_persistence() {
        let mut ports = placed_edit_ports("colleague-1");
        let mut input = edit_input(9, 1, false, json!({"note": "Evening shift"}));
        input.branch_id = Some("branch-1".to_owned());
        input.department_id = Some("department-1".to_owned());
        let validated = edit_menu_submission(&mut ports, &input, "colleague-1")
            .await
            .unwrap();
        assert_eq!(
            validated.values.get("note"),
            Some(&MenuSubmissionValue::Text("Evening shift".to_owned()))
        );
        assert_eq!(ports.edits.len(), 1);
        assert_eq!(ports.edits[0].editor_id, "colleague-1");
    }

    #[tokio::test]
    async fn edit_submission_resolves_owner_row_beyond_first_page() {
        let mut fake = store();
        fake.stored = (1..=150)
            .map(|id| StoredMenuSubmission {
                id,
                version: 1,
                actor_id: "editor-1".to_owned(),
                branch_id: None,
                department_id: None,
                values: [("note".to_owned(), json!("Morning shift"))]
                    .into_iter()
                    .collect(),
            })
            .collect();
        let validated = edit_menu_submission(
            &mut fake,
            &edit_input(150, 1, false, json!({"note": "Evening shift"})),
            "editor-1",
        )
        .await
        .unwrap();
        assert_eq!(
            validated.values.get("note"),
            Some(&MenuSubmissionValue::Text("Evening shift".to_owned()))
        );
        assert_eq!(fake.edits.len(), 1);
        assert_eq!(fake.edits[0].submission_id, 150);
    }
}
